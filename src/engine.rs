//! Local inference workers. Call from the background thread only.
use serde_json::{json, Value};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{sync_channel, Receiver},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
pub const MODEL: &str = "models/Hy-MT2-1.8B-Q4_K_M.gguf";
const NO_WINDOW: u32 = 0x0800_0000;
const DEADLINE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Block {
    pub rect: [i32; 4],
    pub text: String,
}

pub fn home() -> PathBuf {
    env::var_os("GLOSIDE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Gloside")))
        .unwrap_or_default()
}

// Keeping the only job handle here also closes the worker on abrupt UI exit.
fn worker_job(child: &Child) -> Result<OwnedHandle> {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // The job is unnamed and non-inheritable. Both handles stay live until assignment completes.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err("Cannot create worker job.".into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(info).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err("Cannot supervise local inference process.".into());
        }
        Ok(job)
    }
}

struct Worker {
    child: Child,
    _job: OwnedHandle,
    gpu: bool,
}

impl Worker {
    fn spawn(cmd: &mut Command, gpu: bool) -> Result<Self> {
        let mut child = cmd
            .creation_flags(NO_WINDOW)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Cannot start local inference worker. Check the runtime installation.")?;
        let job = worker_job(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        Ok(Self {
            child,
            _job: job,
            gpu,
        })
    }
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Ocr {
    worker: Worker,
    responses: Receiver<String>,
}

impl Ocr {
    fn start(base: &Path, gpu: bool) -> Result<Self> {
        let exe = env::current_exe()
            .map_err(|_| "Application location unavailable")?
            .with_file_name("gloside-ocr.exe");
        if !exe.is_file()
            || !base.join("ocr/onnxruntime.dll").is_file()
            || !base.join("ocr/chars.txt").is_file()
            || !["small_det", "small_rec"].iter().all(|k| {
                base.join("ocr/models")
                    .join(k)
                    .join("inference.onnx")
                    .is_file()
            })
        {
            return Err("Missing local OCR worker, runtime or models.".into());
        }
        let mut worker = Worker::spawn(
            Command::new(exe)
                .env("GLOSIDE_HOME", base)
                .arg(if gpu { "gpu" } else { "cpu" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
            gpu,
        )?;
        let stdout = worker.child.stdout.take().ok_or("OCR output unavailable")?;
        let (tx, responses) = sync_channel(1);
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        if responses.recv_timeout(DEADLINE).as_deref() != Ok("READY") {
            return Err("OCR initialization failed.".into());
        }
        Ok(Self { worker, responses })
    }
    fn request(&mut self, bmp: &[u8]) -> Result<Vec<Block>> {
        let input = self
            .worker
            .child
            .stdin
            .as_mut()
            .ok_or("OCR input unavailable")?;
        writeln!(input, "{}", bmp.len())
            .and_then(|_| input.write_all(bmp))
            .and_then(|_| input.flush())
            .map_err(|_| "OCR worker stopped")?;
        let line = self
            .responses
            .recv_timeout(DEADLINE)
            .map_err(|_| "OCR worker stopped or timed out")?;
        parse_blocks(&line)
    }
}

fn parse_blocks(line: &str) -> Result<Vec<Block>> {
    let data: Value = serde_json::from_str(line).map_err(|_| "Invalid OCR response")?;
    data.as_array()
        .ok_or("Cannot recognize this image")?
        .iter()
        .map(|b| {
            let rect: [i32; 4] =
                serde_json::from_value(b["rect"].clone()).map_err(|_| "Invalid OCR coordinates")?;
            let text = b["text"]
                .as_str()
                .ok_or("Missing OCR text")?
                .trim()
                .to_owned();
            if rect[0] >= rect[2] || rect[1] >= rect[3] || text.is_empty() {
                return Err("Invalid OCR block".into());
            }
            Ok(Block { rect, text })
        })
        .collect()
}

// Pass a short-lived, locally generated secret only to this worker's environment.
fn session_key() -> Result<String> {
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(
            handle: *mut std::ffi::c_void,
            buf: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
    }
    let mut bytes = [0u8; 32];
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG permits a null algorithm handle.
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            2,
        )
    } != 0
    {
        return Err("Could not initialize the local translation session.".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// One Vulkan worker shares the model across bounded screen translation requests.
// Each slot retains the same context limit as the serial CPU worker.
pub const GPU_SLOTS: usize = 4;
pub const MAX_BLOCK_BYTES: usize = 1100;
const SLOT_CONTEXT: usize = 2048;
struct Translator {
    worker: Worker,
    addr: SocketAddr,
    key: String,
}

impl Translator {
    fn start(base: &Path, gpu: bool) -> Result<Self> {
        let dir = base.join("mt");
        let exe = dir.join("llama-server.exe");
        let model = base.join(MODEL);
        if !exe.is_file() || !model.is_file() {
            return Err("Missing offline translation runtime or model.".into());
        }
        if gpu && !dir.join("ggml-vulkan.dll").is_file() {
            return Err("Missing Vulkan backend".into());
        }
        let addr = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|s| s.local_addr())
            .map_err(|_| "No local port available")?;
        let key = session_key()?;
        let mut c = Command::new(exe);
        let threads = if gpu {
            4
        } else {
            thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(1, 8))
        }
        .to_string();
        let slots = if gpu { GPU_SLOTS } else { 1 };
        let context = (slots * SLOT_CONTEXT).to_string();
        let slots = slots.to_string();
        c.current_dir(&dir)
            .env("LLAMA_API_KEY", &key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .arg("-m")
            .arg(model)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &addr.port().to_string(),
                "-t",
                &threads,
                "-tb",
                &threads,
                "-np",
                &slots,
                "-c",
                &context,
                "--poll",
                "0",
                "--cache-ram",
                "0",
                "--no-cache-prompt",
                "--no-cache-idle-slots",
                "--no-webui",
                "--no-slots",
                "--log-disable",
                "--no-context-shift",
            ]);
        if gpu {
            c.args(["--device", "Vulkan0", "-ngl", "all"]);
        } else {
            c.args([
                "--device",
                "none",
                "-ngl",
                "0",
                "--no-op-offload",
                "--no-kv-offload",
                "--no-repack",
            ]);
        }
        let mut t = Self {
            worker: Worker::spawn(&mut c, gpu)?,
            addr,
            key,
        };
        let start = Instant::now();
        while start.elapsed() < DEADLINE && t.worker.alive() {
            if t.http("GET", "/health", "", Duration::from_secs(1)).is_ok() {
                return Ok(t);
            }
            thread::sleep(Duration::from_millis(80));
        }
        Err("Offline translation model could not start.".into())
    }

    fn http(&self, method: &str, path: &str, body: &str, timeout: Duration) -> Result<Value> {
        let mut s = TcpStream::connect_timeout(&self.addr, Duration::from_millis(400))
            .map_err(|_| "Local worker unavailable")?;
        s.set_read_timeout(Some(timeout))
            .and_then(|_| s.set_write_timeout(Some(timeout)))
            .map_err(|_| "Cannot set local timeout")?;
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.addr, self.key, body.len()
        ).map_err(|_| "Local request failed")?;
        let mut buf = String::new();
        s.take(2 * 1024 * 1024)
            .read_to_string(&mut buf)
            .map_err(|_| "Translation worker did not respond")?;
        let (headers, data) = buf
            .split_once("\r\n\r\n")
            .ok_or("Malformed local response")?;
        if headers.split_ascii_whitespace().nth(1) != Some("200") {
            return Err("Local translation request failed.".into());
        }
        serde_json::from_str(data).map_err(|_| "Malformed local translation result".into())
    }

    fn batch(&self, lines: &[String], english: bool) -> Result<Vec<String>> {
        if english && lines.iter().any(|s| crate::english::label(s).is_some()) {
            let pending: Vec<_> = lines
                .iter()
                .filter(|s| crate::english::label(s).is_none())
                .cloned()
                .collect();
            let mut inferred = if pending.is_empty() {
                Vec::new()
            } else {
                self.batch(&pending, true)?
            }
            .into_iter();
            return lines
                .iter()
                .map(|s| {
                    crate::english::label(s)
                        .map(String::from)
                        .or_else(|| inferred.next())
                        .ok_or_else(|| "Missing translation".into())
                })
                .collect();
        }
        let prompt = if english {
            crate::english::prompt(lines)
        } else {
            let lang = "简体中文";
            format!(
                "将以下软件界面文本逐行翻译为{lang}。每行对应一个译文，保持原有换行和顺序，\
             准确保留文件名、数值、错误码和快捷键，只输出译文，不要解释：\n{}",
                lines.join("\n")
            )
        };
        let body = json!({
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0,
            "seed": 42,
            "max_tokens": 768,
            "cache_prompt": false,
            "stream": false
        })
        .to_string();
        let response = self.http("POST", "/v1/chat/completions", &body, DEADLINE)?;
        let answer = &response["choices"][0];
        if answer["finish_reason"] == "length" {
            if lines.len() > 1 {
                return self.split_batch(lines, english);
            }
            if lines[0].len() >= 96 {
                let (left, right) = split_text(&lines[0], lines[0].len() / 2);
                if !left.trim().is_empty() && !right.trim().is_empty() {
                    let parts = [left.trim().to_owned(), right.trim().to_owned()];
                    return Ok(vec![self.split_batch(&parts, english)?.join(" ")]);
                }
            }
        }
        if answer["finish_reason"] != "stop" {
            return Err("Incomplete translation.".into());
        }
        let text = answer["message"]["content"]
            .as_str()
            .ok_or("Missing translation")?
            .trim();
        // Some models use blank lines as paragraph separators. Keep the
        // strict one-result-per-source check before associating any text.
        let mut out: Vec<_> = text
            .lines()
            .map(str::trim)
            .filter(|s| !english || !s.is_empty())
            .map(str::to_owned)
            .collect();
        if out.len() == lines.len() && out.iter().all(|s| !s.is_empty()) {
            if english && lines.len() > 1 {
                for (source, answer) in lines.iter().zip(&mut out) {
                    if crate::english::suspect(source, answer, lines) {
                        if let Ok(mut single) = self.batch(std::slice::from_ref(source), true) {
                            if !crate::english::suspect(source, &single[0], lines) {
                                *answer = single.remove(0);
                            }
                        }
                    }
                }
            }
            return Ok(out);
        }
        if lines.len() == 1 {
            return Err("Unexpected translation line count.".into());
        }
        self.split_batch(lines, english)
    }

    fn split_batch(&self, lines: &[String], english: bool) -> Result<Vec<String>> {
        let mid = lines.len() / 2;
        let mut result = self.batch(&lines[..mid], english)?;
        result.extend(self.batch(&lines[mid..], english)?);
        Ok(result)
    }
}

// One schedule per model. Only an incoming job may start a worker.
#[derive(Default)]
struct GpuRetry {
    next: Option<Instant>,
    failures: u8,
}

impl GpuRetry {
    fn failed(&mut self) {
        const DELAYS: [u64; 5] = [30, 60, 120, 240, 300];
        let delay = DELAYS[usize::from(self.failures).min(DELAYS.len() - 1)];
        self.failures = self.failures.saturating_add(1);
        self.next = Some(Instant::now() + Duration::from_secs(delay));
    }

    fn ensure<T>(
        &mut self,
        slot: &mut Option<T>,
        prefer_gpu: bool,
        device: impl FnOnce(&mut T) -> Option<bool>,
        mut start: impl FnMut(bool) -> Result<T>,
    ) -> Result<()> {
        let running = slot.as_mut().and_then(device);
        if running.is_none() || !prefer_gpu && running == Some(true) {
            *slot = None;
        }
        if !prefer_gpu || running == Some(true) {
            *self = Self::default();
        } else if self.next.is_none_or(|at| Instant::now() >= at) {
            // Keep the current CPU process until the new one has reported ready.
            match start(true) {
                Ok(gpu) => {
                    *slot = Some(gpu);
                    *self = Self::default();
                }
                Err(_) => {
                    self.failed();
                }
            }
        }
        if slot.is_none() {
            *slot = Some(start(false)?);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Engine {
    ocr: Option<Ocr>,
    mt: Option<Translator>,
    ocr_retry: GpuRetry,
    mt_retry: GpuRetry,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }
    // Manual unload permits a fresh GPU attempt on the next request.
    pub fn release(&mut self) {
        *self = Self::default();
    }
    pub fn release_idle(&mut self) {
        self.ocr = None;
        self.mt = None;
    }
    pub fn devices(&self) -> (Option<bool>, Option<bool>) {
        (
            self.ocr.as_ref().map(|o| o.worker.gpu),
            self.mt.as_ref().map(|t| t.worker.gpu),
        )
    }
    pub fn pids(&self) -> Vec<u32> {
        [
            self.ocr.as_ref().map(|o| o.worker.child.id()),
            self.mt.as_ref().map(|t| t.worker.child.id()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
    pub fn recognize_bytes(&mut self, bmp: &[u8], gpu: bool) -> Result<Vec<Block>> {
        if !bmp.starts_with(b"BM") || bmp.len() > 256 * 1024 * 1024 {
            return Err("Invalid BMP input.".into());
        }
        let base = home();
        if !base.is_absolute() {
            return Err("Local model directory unavailable.".into());
        }
        let mut first = None;
        self.ocr_retry.ensure(
            &mut self.ocr,
            gpu,
            |o| o.worker.alive().then_some(o.worker.gpu),
            |use_gpu| {
                let mut o = Ocr::start(&base, use_gpu)?;
                // Drivers can accept device creation but fail on the first dispatch.
                // Don't discard a working CPU process until real inference succeeds.
                if use_gpu {
                    first = Some(o.request(bmp)?);
                }
                Ok(o)
            },
        )?;
        if let Some(blocks) = first {
            return Ok(blocks);
        }
        let worker = self.ocr.as_mut().unwrap();
        let mut result = worker.request(bmp);
        if result.is_err() && worker.worker.gpu {
            self.ocr_retry.failed();
            self.ocr = None;
            let mut cpu = Ocr::start(&base, false)?;
            result = cpu.request(bmp);
            self.ocr = Some(cpu);
        }
        if result.is_err() {
            self.ocr = None;
        }
        result
    }

    fn ensure_translation(&mut self, gpu: bool) -> Result<()> {
        let base = home();
        if !base.is_absolute() {
            return Err("Local model directory unavailable.".into());
        }
        self.mt_retry.ensure(
            &mut self.mt,
            gpu,
            |t| t.worker.alive().then_some(t.worker.gpu),
            |gpu| Translator::start(&base, gpu),
        )
    }

    // Overlap the two independent cold starts. Cached translations must
    // remain usable without launching a translation worker.
    pub fn screen_ocr(
        &mut self,
        bmp: &[u8],
        ocr_gpu: bool,
        mt_gpu: bool,
        preload: bool,
    ) -> Result<(Vec<Block>, u128)> {
        let start = Instant::now();
        if !preload || self.mt.is_some() || self.ocr.is_some() {
            return self
                .recognize_bytes(bmp, ocr_gpu)
                .map(|v| (v, start.elapsed().as_millis()));
        }
        thread::scope(|scope| {
            let mut mt = Engine {
                mt_retry: std::mem::take(&mut self.mt_retry),
                ..Engine::default()
            };
            let loading = scope.spawn(move || {
                let loaded = mt.ensure_translation(mt_gpu);
                (mt, loaded)
            });
            let result = self.recognize_bytes(bmp, ocr_gpu);
            let ocr_ms = start.elapsed().as_millis();
            let (mt, loaded) = loading.join().map_err(|_| "Translation worker failed")?;
            self.mt_retry = mt.mt_retry;
            let blocks = result?;
            if !blocks.is_empty() {
                loaded?;
                self.mt = mt.mt;
            }
            Ok((blocks, ocr_ms))
        })
    }
    fn translate_batch(&mut self, lines: &[String], english: bool) -> Result<Vec<String>> {
        let mt = self.mt.as_mut().unwrap();
        let reply = mt.batch(lines, english);
        // Only retry a stopped GPU worker. A translation format error by itself
        // does not indicate device loss.
        if reply.is_err() && mt.worker.gpu && !mt.worker.alive() {
            self.mt_retry.failed();
            self.mt = None;
            let cpu = Translator::start(&home(), false)?;
            let reply = cpu.batch(lines, english);
            self.mt = Some(cpu);
            return reply;
        }
        reply
    }
    pub fn translate(
        &mut self,
        lines: &[String],
        to_english: bool,
        gpu: bool,
    ) -> Result<Vec<String>> {
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        if lines.iter().any(|s| s.len() > MAX_BLOCK_BYTES) {
            let mut parts = Vec::new();
            let mut ranges = Vec::with_capacity(lines.len());
            for line in lines {
                let start = parts.len();
                let mut rest = line.trim();
                while rest.len() > MAX_BLOCK_BYTES {
                    let (part, tail) = split_text(rest, MAX_BLOCK_BYTES);
                    parts.push(part.trim_end().to_owned());
                    rest = tail.trim_start();
                }
                parts.push(rest.to_owned());
                ranges.push(start..parts.len());
            }
            // Keep the original paragraph and rectangle associated with one
            // result even if inference needs multiple requests to translate it.
            let answers = self.translate(&parts, to_english, gpu)?;
            return Ok(ranges.into_iter().map(|r| answers[r].join(" ")).collect());
        }
        let batches = split_batches(lines, to_english)?;
        if to_english {
            if let Some(labels) = lines
                .iter()
                .map(|s| crate::english::label(s).map(String::from))
                .collect::<Option<Vec<_>>>()
            {
                return Ok(labels);
            }
        }
        self.ensure_translation(gpu)?;
        let mut out = Vec::with_capacity(lines.len());
        for group in batches.chunks(GPU_SLOTS) {
            let mt = self.mt.as_ref().unwrap();
            if group.len() > 1 && mt.worker.gpu {
                // Join in input order. HTTP completions may arrive out of order.
                let result = thread::scope(|scope| {
                    let jobs: Vec<_> = group
                        .iter()
                        .map(|batch| scope.spawn(move || mt.batch(batch, to_english)))
                        .collect();
                    jobs.into_iter()
                        .map(|job| job.join().map_err(|_| "Translation thread failed")?)
                        .collect::<Result<Vec<_>>>()
                });
                match result {
                    Ok(rows) => {
                        out.extend(rows.into_iter().flatten());
                        continue;
                    }
                    Err(err) if self.mt.as_mut().unwrap().worker.alive() => return Err(err),
                    Err(_) => {
                        self.mt_retry.failed();
                        self.mt = None;
                        self.mt = Some(Translator::start(&home(), false)?);
                    }
                }
            }
            for batch in group {
                out.extend(self.translate_batch(batch, to_english)?);
            }
        }
        Ok(out)
    }
}

fn split_text(text: &str, limit: usize) -> (&str, &str) {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut whitespace = None;
    let mut sentence = None;
    for (i, ch) in text[..end].char_indices() {
        if i < end / 2 {
            continue;
        }
        if ch.is_whitespace() {
            whitespace = Some(i);
        }
        let after = i + ch.len_utf8();
        if matches!(ch, '。' | '！' | '？')
            || matches!(ch, '.' | '!' | '?') && text[after..].starts_with(char::is_whitespace)
        {
            sentence = Some(after);
        }
    }
    text.split_at(sentence.or(whitespace).unwrap_or(end))
}

fn split_batches(lines: &[String], to_english: bool) -> Result<Vec<Vec<String>>> {
    let mut groups = Vec::new();
    let mut batch = Vec::new();
    let mut bytes = 0;
    for line in lines {
        let s = line.replace(['\r', '\n'], " ");
        if s.trim().is_empty() || s.len() > MAX_BLOCK_BYTES {
            return Err("Empty or oversized text block.".into());
        }
        // A long paragraph can absorb its neighbours into a single output.
        // Give it a separate slot while keeping short UI strings together.
        let separate = to_english && crate::english::standalone(&s);
        if !batch.is_empty() && (separate || batch.len() == 6 || bytes + s.len() > MAX_BLOCK_BYTES) {
            groups.push(std::mem::take(&mut batch));
            bytes = 0;
        }
        if separate {
            groups.push(vec![s]);
            continue;
        }
        bytes += s.len();
        batch.push(s);
    }
    if !batch.is_empty() {
        groups.push(batch);
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlong_input_splits_at_sentence_or_valid_unicode_boundary() {
        let prior = "This is the first sentence. ";
        let source = format!("{prior}Follow the instructions");
        let (left, right) = split_text(&source, 35);
        assert_eq!(left, prior.trim_end());
        assert_eq!(right.trim_start(), "Follow the instructions");
        let source = "字".repeat(400);
        let (left, right) = split_text(&source, MAX_BLOCK_BYTES);
        assert_eq!(left.len(), 1098);
        assert_eq!(format!("{left}{right}"), source);
    }
    #[test]
    fn preserve_order_at_paragraph_boundaries() {
        let list = vec![
            "短标题".into(),
            "长".repeat(96),
            format!("3、{}", "文".repeat(62)),
            "结束".into(),
        ];
        let batches = split_batches(&list, true).unwrap();
        assert_eq!(batches.len(), 4);
        assert_eq!(batches.concat(), list);
        assert_eq!(split_batches(&list, false).unwrap(), vec![list]);
    }

    #[test]
    fn local_controls_need_no_worker_and_keep_duplicates() {
        let mut e = Engine::new();
        let labels = ["双语字幕".into(), "重试".into(), "双语字幕".into()];
        assert_eq!(
            e.translate(&labels, true, true).unwrap(),
            ["Bilingual subtitles", "Retry", "Bilingual subtitles"]
        );
        assert_eq!(e.devices().1, None);
    }
    #[test]
    fn batches_preserve_order_and_byte_limits() {
        let mut lines: Vec<String> = (0..96).map(|i| format!("Item {i}")).collect();
        lines[7] = "字".repeat(365);
        let batches = split_batches(&lines, true).unwrap();
        assert!(batches.iter().all(|b| !b.is_empty()
            && b.len() <= 6
            && b.iter().map(String::len).sum::<usize>() <= 1100));
        assert_eq!(batches.into_iter().flatten().collect::<Vec<_>>(), lines);
        assert!(split_batches(&["字".repeat(367)], true).is_err());
    }

    #[test]
    fn failed_retry_preserves_cpu_until_gpu_is_ready() {
        let mut retry = GpuRetry::default();
        let mut slot = None;
        let mut attempts = vec![];
        let mut fail = |gpu| {
            attempts.push(gpu);
            if gpu {
                Err("GPU unavailable".into())
            } else {
                Ok(false)
            }
        };
        let device = |g: &mut bool| Some(*g);
        retry.ensure(&mut slot, true, device, &mut fail).unwrap();
        assert_eq!(slot, Some(false));
        retry
            .ensure(&mut slot, true, device, |_| panic!("early retry"))
            .unwrap();
        retry.next = Some(Instant::now());
        retry.ensure(&mut slot, true, device, &mut fail).unwrap();
        assert_eq!(attempts, [true, false, true]);
        assert_eq!(slot, Some(false));
        assert_eq!(retry.failures, 2);
        retry.next = Some(Instant::now());
        retry.ensure(&mut slot, true, device, Ok).unwrap();
        assert_eq!(slot, Some(true));
        assert!(retry.next.is_none());
        assert_eq!(retry.failures, 0);
        retry
            .ensure(&mut slot, true, device, |_| panic!("restarted healthy GPU"))
            .unwrap();
    }

    #[test]
    fn explicit_cpu_skips_gpu_and_cancels_retry() {
        let mut retry = GpuRetry::default();
        let mut slot = Some(true);
        let device = |g: &mut bool| Some(*g);
        retry
            .ensure(&mut slot, false, device, |gpu| {
                assert!(!gpu);
                Ok(gpu)
            })
            .unwrap();
        assert_eq!(slot, Some(false));
        retry
            .ensure(&mut slot, true, device, |_| Err("failed".into()))
            .unwrap();
        assert!(retry.next.is_some());
        retry
            .ensure(&mut slot, false, device, |_| {
                panic!("CPU was already running")
            })
            .unwrap();
        assert!(retry.next.is_none());
        retry.ensure(&mut slot, true, device, Ok).unwrap();
        assert_eq!(slot, Some(true));
    }

    #[test]
    fn independent_schedules_survive_idle_but_not_manual_unload() {
        let mut engine = Engine::new();
        let mut slot = None;
        let device = |g: &mut bool| Some(*g);
        for delay in [30, 60, 120, 240, 300, 300] {
            engine.ocr_retry.next = Some(Instant::now());
            let before = Instant::now();
            engine
                .ocr_retry
                .ensure(&mut slot, true, device, |gpu| {
                    if gpu {
                        Err("failed".into())
                    } else {
                        Ok(false)
                    }
                })
                .unwrap();
            let at = engine.ocr_retry.next.unwrap();
            assert!(at >= before + Duration::from_secs(delay));
            assert!(at <= Instant::now() + Duration::from_secs(delay));
        }
        engine.release_idle();
        assert!(engine.mt_retry.next.is_none());
        slot = None;
        engine
            .ocr_retry
            .ensure(&mut slot, true, device, |gpu| {
                assert!(!gpu);
                Ok(false)
            })
            .unwrap();
        assert_eq!(slot, Some(false));
        engine.release();
        engine
            .ocr_retry
            .ensure(&mut slot, true, device, Ok)
            .unwrap();
        assert_eq!(slot, Some(true));
    }

    #[test]
    fn validate_ocr() {
        assert_eq!(
            parse_blocks(r#"[{"rect":[0,0,4,5],"text":"菜单"}]"#).unwrap()[0].text,
            "菜单"
        );
        for bad in [
            r#"{"error":"bad"}"#,
            r#"[{"rect":[0,5,4,5],"text":"x"}]"#,
            "",
        ] {
            assert!(parse_blocks(bad).is_err());
        }
    }
    #[test]
    fn empty_input_is_idle() {
        let mut engine = Engine::new();
        assert!(engine.translate(&[], true, true).unwrap().is_empty());
        assert!(engine.pids().is_empty());
    }
}
