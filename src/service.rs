use crate::{bitmap::Line, engine::Engine};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
pub const READY: u32 = WM_APP + 12;
pub type Reply = Result<Vec<String>, String>;
pub enum Work {
    Screen {
        ticket: usize,
        epoch: usize,
        bmp: Vec<u8>,
        english: bool,
        ocr_gpu: bool,
    },
    Browser(Vec<String>, bool, usize, SyncSender<Reply>),
    Release,
}
pub type Sources = Arc<[[i32; 4]]>;
pub struct Timing {
    pub sources: Sources,
    pub ocr_ms: u128,
    pub total_ms: u128,
    pub ocr_cpu_fallback: bool,
    pub mt_cpu_fallback: bool,
}
pub enum Update {
    Partial(usize, Vec<Line>, usize, Sources),
    Done(usize, Result<Vec<Line>, String>, Timing),
    Devices(Option<bool>, Option<bool>),
    Metrics([String; 4]),
}
#[derive(Clone)]
pub struct Service {
    pub cache: crate::cache::Cache,
    pub usage: mpsc::Sender<bool>,
    pub tx: SyncSender<Work>,
    pub ticket: Arc<AtomicUsize>,
    pub gpu: Arc<AtomicBool>,
    pub idle: Arc<AtomicUsize>,
}
impl Service {
    pub fn cancel(&self) -> usize {
        self.ticket.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn browser(&self, lines: Vec<String>, english: bool) -> Reply {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .try_send(Work::Browser(lines, english, self.cache.epoch(), tx))
            .map_err(|_| "Translator busy")?;
        rx.recv_timeout(Duration::from_secs(120))
            .map_err(|_| "Local translator timed out")?
    }
    pub fn start(hwnd: isize) -> (Self, Receiver<Update>) {
        let (tx, rx) = mpsc::sync_channel(4);
        let (out, inbox) = mpsc::channel();
        let (usage, visible) = mpsc::channel();
        let pids = Arc::new(std::sync::Mutex::new(Vec::<u32>::new()));
        if hwnd != 0 {
            let sender = out.clone();
            let children = pids.clone();
            thread::spawn(move || {
                let mut active = false;
                let mut monitor = None;
                loop {
                    if !active {
                        monitor = None;
                        match visible.recv() {
                            Ok(v) => active = v,
                            Err(_) => break,
                        };
                        continue;
                    }
                    let meter = monitor.get_or_insert_with(crate::monitor::Monitor::new);
                    let ids = children.lock().unwrap().clone();
                    let row = meter.sample(&ids);
                    if sender.send(Update::Metrics(row)).is_err() {
                        break;
                    }
                    unsafe {
                        PostMessageW(hwnd as _, READY, 0, 0);
                    }
                    match visible.recv_timeout(Duration::from_secs(1)) {
                        Ok(v) => active = v,
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(_) => {}
                    }
                }
            });
        }
        let s = Self {
            usage,
            cache: Default::default(),
            tx,
            ticket: Arc::new(AtomicUsize::new(0)),
            gpu: Arc::new(AtomicBool::new(true)),
            idle: Arc::new(AtomicUsize::new(60)),
        };
        let cache = s.cache.clone();
        let ticket = s.ticket.clone();
        let gpu = s.gpu.clone();
        let idle = s.idle.clone();
        thread::spawn(move || {
            let mut engine = Engine::new();
            loop {
                let timeout = idle.load(Ordering::Relaxed) as u64;
                let job = if engine.pids().is_empty() || timeout == 0 {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else {
                    rx.recv_timeout(Duration::from_secs(timeout))
                };
                match job {
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => engine.release_idle(),
                    Ok(Work::Release) => engine.release(),
                    Ok(Work::Browser(lines, en, epoch, reply)) => {
                        let _ = reply.send({
                            let g = gpu.load(Ordering::Relaxed);
                            cache.run(epoch, (true, en, g), &lines, || {
                                engine.translate(&lines, en, g)
                            })
                        });
                    }
                    Ok(Work::Screen {
                        ticket: id,
                        epoch,
                        bmp,
                        english,
                        ocr_gpu,
                    }) => {
                        let valid = || ticket.load(Ordering::SeqCst) == id;
                        if !valid() {
                            continue;
                        }
                        let started = std::time::Instant::now();
                        let mut ocr_ms = 0;
                        let mut sources: Sources = Arc::from([]);
                        let g = gpu.load(Ordering::Relaxed);
                        let mut used_mt = false;
                        let result = (|| {
                            let (mut blocks, elapsed) =
                                engine.screen_ocr(&bmp, ocr_gpu, g, !cache.enabled())?;
                            ocr_ms = elapsed;
                            drop(bmp);
                            sources = blocks.iter().map(|b| b.rect).collect();
                            blocks.sort_by_key(|b| (b.rect[1], b.rect[0]));
                            blocks = crate::paragraph::group(blocks, english);
                            blocks.retain(|b| crate::filter::should_translate(&b.text, english));
                            let mut translated = Vec::new();
                            // Split just the first group to show a quick preview without
                            // moving every subsequent line into a different context.
                            let lead = if blocks.len() > 6 { 1 } else { 0 };
                            let first = blocks.len().min(6);
                            let width = if engine.devices().1 == Some(true) && blocks.len() >= 18 {
                                6 * crate::engine::GPU_SLOTS
                            } else {
                                6
                            };
                            for batch in [&blocks[..lead], &blocks[lead..first]]
                                .into_iter()
                                .chain(blocks[first..].chunks(width))
                                .filter(|b| !b.is_empty())
                            {
                                if !valid() {
                                    return Err("Cancelled".into());
                                }
                                let input =
                                    batch.iter().map(|b| b.text.clone()).collect::<Vec<_>>();
                                let answers =
                                    cache.run(epoch, (false, english, g), &input, || {
                                        used_mt = true;
                                        engine.translate(&input, english, g)
                                    })?;
                                if answers.len() != batch.len() {
                                    return Err("Incomplete translation".into());
                                }
                                translated.extend(
                                    batch
                                        .iter()
                                        .zip(answers)
                                        .map(|(b, t)| (b.rect, b.text.clone(), t)),
                                );
                                if valid()
                                    && translated.len() < blocks.len()
                                    && (translated.len() <= 6
                                        || (translated.len() - 6) % (6 * crate::engine::GPU_SLOTS)
                                            == 0)
                                {
                                    let _ = out.send(Update::Partial(
                                        id,
                                        translated.clone(),
                                        blocks.len(),
                                        sources.clone(),
                                    ));
                                    if hwnd != 0 {
                                        unsafe {
                                            PostMessageW(hwnd as _, READY, 0, 0);
                                        }
                                    }
                                }
                            }
                            Ok(translated)
                        })();
                        if valid() {
                            let (a, b) = engine.devices();
                            let _ = out.send(Update::Done(
                                id,
                                result,
                                Timing {
                                    sources,
                                    ocr_ms,
                                    total_ms: started.elapsed().as_millis(),
                                    ocr_cpu_fallback: ocr_gpu && a == Some(false),
                                    mt_cpu_fallback: used_mt && g && b == Some(false),
                                },
                            ));
                        }
                    }
                }
                *pids.lock().unwrap() = engine.pids();
                let (a, b) = engine.devices();
                if out.send(Update::Devices(a, b)).is_err() {
                    break;
                }
                unsafe {
                    PostMessageW(hwnd as _, READY, 0, 0);
                }
            }
        });
        (s, inbox)
    }
}
