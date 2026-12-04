//! One PDH query per visible settings session. CPU is machine-normalized,
//! GPU is the busiest engine summed across this process family.
use std::{collections::HashMap, mem::size_of, time::Instant};
const MIB: f64 = 1048576.;
type Handle = usize;
#[repr(C)]
#[derive(Default)]
struct Memory {
    size: u32,
    faults: u32,
    peak: usize,
    working_set: usize,
    other: [usize; 6],
}
#[repr(C)]
struct Item {
    name: *const u16,
    status: u32,
    value: f64,
}
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn GetProcessTimes(
        h: Handle,
        start: *mut u64,
        end: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn K32GetProcessMemoryInfo(h: Handle, mem: *mut Memory, size: u32) -> i32;
    fn GetActiveProcessorCount(group: u16) -> u32;
}
#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(src: *const u16, userdata: usize, query: *mut Handle) -> u32;
    fn PdhCloseQuery(query: Handle) -> u32;
    fn PdhAddEnglishCounterW(
        query: Handle,
        pattern: *const u16,
        data: usize,
        counter: *mut Handle,
    ) -> u32;
    fn PdhCollectQueryData(query: Handle) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: Handle,
        format: u32,
        size: *mut u32,
        n: *mut u32,
        data: *mut Item,
    ) -> u32;
}
fn process(pid: u32) -> Option<(u64, u64, usize)> {
    unsafe {
        let h = OpenProcess(0x1000, 0, pid);
        if h == 0 {
            return None;
        }
        let mut mem = Memory::default();
        let (mut birth, mut end, mut kernel, mut user) = (0, 0, 0, 0);
        let ok = GetProcessTimes(h, &mut birth, &mut end, &mut kernel, &mut user) != 0
            && end == 0
            && K32GetProcessMemoryInfo(h, &mut mem, size_of::<Memory>() as u32) != 0;
        CloseHandle(h);
        ok.then_some((birth, kernel + user, mem.working_set))
    }
}
struct Query {
    handle: Handle,
    counters: [Handle; 2],
    buf: Vec<u64>,
}
impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}
impl Query {
    fn open() -> Option<Self> {
        let mut handle = 0;
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut handle) != 0 {
                return None;
            }
            let mut q = Self {
                handle,
                counters: [0; 2],
                buf: vec![],
            };
            for (slot, path) in q.counters.iter_mut().zip([
                r"\GPU Engine(*)\Utilization Percentage",
                r"\GPU Process Memory(*)\Dedicated Usage",
            ]) {
                let name: Vec<_> = path.encode_utf16().chain([0]).collect();
                if PdhAddEnglishCounterW(handle, name.as_ptr(), 0, slot) != 0 {
                    return None;
                }
            }
            PdhCollectQueryData(handle);
            Some(q)
        }
    }
    fn value(&mut self, kind: usize, pids: &[u32]) -> Option<f64> {
        let mut count = 0;
        for _ in 0..3 {
            let mut size = (self.buf.len() * 8) as u32;
            let ptr = if size == 0 {
                std::ptr::null_mut()
            } else {
                self.buf.as_mut_ptr().cast::<Item>()
            };
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(self.counters[kind], 0x200, &mut size, &mut count, ptr)
            };
            if rc == 0x800007d2 && size < 32 * 1024 * 1024 {
                self.buf.resize(size as usize / 8 + 2048, 0);
                continue;
            }
            if rc != 0 || count == 0 || count as usize * size_of::<Item>() > self.buf.len() * 8 {
                return None;
            }
            // PDH writes the structures and their terminated UTF-16 names together.
            let items = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
            let mut engines = HashMap::new();
            let mut bytes = 0.;
            let prefixes: Vec<_> = pids
                .iter()
                .map(|id| format!("pid_{id}_").encode_utf16().collect::<Vec<_>>())
                .collect();
            let end = self.buf.as_ptr() as usize + self.buf.len() * 8;
            for item in items {
                let addr = item.name as usize;
                if addr < ptr as usize || addr >= end || addr % 2 != 0 {
                    continue;
                }
                let name =
                    unsafe { std::slice::from_raw_parts(item.name, ((end - addr) / 2).min(512)) };
                let Some(prefix) = prefixes.iter().find(|prefix| name.starts_with(prefix)) else {
                    continue;
                };
                if item.status > 1 || !item.value.is_finite() {
                    return None;
                }
                if kind == 0 {
                    let len = name.iter().position(|ch| *ch == 0)?;
                    *engines.entry(&name[prefix.len()..len]).or_insert(0.) += item.value;
                } else {
                    bytes += item.value
                }
            }
            return Some(if kind == 0 {
                engines.into_values().fold(0., f64::max).clamp(0., 100.)
            } else {
                bytes / MIB
            });
        }
        None
    }
}
pub struct Monitor {
    gpu: Option<Query>,
    last: Instant,
    cores: f64,
    times: HashMap<(u32, u64), u64>,
}
impl Monitor {
    pub fn new() -> Self {
        Self {
            gpu: Query::open(),
            last: Instant::now(),
            cores: unsafe { GetActiveProcessorCount(u16::MAX) }.max(1) as f64,
            times: HashMap::new(),
        }
    }
    pub fn sample(&mut self, pids: &[u32]) -> String {
        let mut ids = vec![std::process::id()];
        for &pid in pids {
            if pid != 0 && !ids.contains(&pid) {
                ids.push(pid)
            }
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        let mut ticks = 0;
        let mut ram = 0;
        let mut next = HashMap::new();
        let mut baseline = false;
        ids.retain(|&id| {
            let Some((birth, time, ws)) = process(id) else {
                return false;
            };
            if let Some(&old) = self.times.get(&(id, birth)) {
                ticks += time.saturating_sub(old);
                baseline = true;
            }
            next.insert((id, birth), time);
            ram += ws;
            true
        });
        self.times = next;
        let cpu = if baseline && elapsed > 0. {
            format!(
                "{:.1}%",
                (ticks as f64 / 100000. / elapsed / self.cores).clamp(0., 100.)
            )
        } else {
            "—".into()
        };
        let ram = if ids.is_empty() {
            "—".into()
        } else {
            format!("{:.0} MiB", ram as f64 / MIB)
        };
        let (mut gpu, mut vram) = ("—".to_owned(), "—".to_owned());
        if let Some(q) = &mut self.gpu {
            if unsafe { PdhCollectQueryData(q.handle) } == 0 {
                if let Some(x) = q.value(0, &ids) {
                    gpu = format!("{x:.1}%")
                }
                if let Some(x) = q.value(1, &ids) {
                    vram = format!("{x:.0} MiB")
                }
            }
        }
        format!("CPU {cpu}   RAM {ram}   GPU {gpu}   VRAM {vram}")
    }
}
