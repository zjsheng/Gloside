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
pub enum Update {
    Done(usize, Result<Vec<Line>, String>),
    Devices(Option<bool>, Option<bool>),
    Metrics(String),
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
                    Err(RecvTimeoutError::Timeout) | Ok(Work::Release) => engine.release(),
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
                        let result = (|| {
                            let mut blocks = engine.recognize_bytes(&bmp, ocr_gpu)?;
                            drop(bmp);
                            blocks.retain(|b| !b.text.trim().is_empty());
                            blocks.sort_by_key(|b| (b.rect[1], b.rect[0]));
                            let mut translated = Vec::new();
                            for batch in blocks.chunks(6) {
                                if !valid() {
                                    return Err("Cancelled".into());
                                }
                                let input =
                                    batch.iter().map(|b| b.text.clone()).collect::<Vec<_>>();
                                let g = gpu.load(Ordering::Relaxed);
                                let answers =
                                    cache.run(epoch, (false, english, g), &input, || {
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
                            }
                            Ok(translated)
                        })();
                        if valid() {
                            let _ = out.send(Update::Done(id, result));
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
