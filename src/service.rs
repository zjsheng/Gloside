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
    ExtractText {
        ticket: usize,
        bmp: Vec<u8>,
        ocr_gpu: bool,
        tiled: bool,
    },
    Screen {
        ticket: usize,
        epoch: usize,
        bmp: Vec<u8>,
        english: bool,
        ocr_gpu: bool,
        tiled: bool,
    },
    Browser(Vec<String>, bool, usize, SyncSender<Reply>),
    Release,
    SettingsChanged,
}
pub type Sources = Arc<[[i32; 4]]>;

// Preserve all OCR blocks, including numbers, URLs and both languages. Use
// vertical overlap rather than exact top coordinates for fragments on a line.
fn capture_text(mut blocks: Vec<crate::engine::Block>) -> String {
    blocks.sort_by_key(|b| (b.rect[1], b.rect[0]));
    let mut lines = Vec::new();
    let mut remaining = blocks.as_mut_slice();
    while let Some(first) = remaining.first() {
        let [_, top, _, bottom] = first.rect;
        let count = remaining.partition_point(|b| b.rect[1] < top + (bottom - top + 1) / 2);
        let (line, rest) = remaining.split_at_mut(count.max(1));
        line.sort_by_key(|b| b.rect[0]);
        lines.push(
            line.iter()
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        );
        remaining = rest;
    }
    lines.join("\r\n")
}

#[test]
fn capture_text_keeps_mixed_languages_and_numeric_fields() {
    use crate::engine::Block;
    let block = |x, y, s: &str| Block {
        rect: [x, y, x + 40, y + 16],
        text: s.into(),
    };
    assert_eq!(
        capture_text(vec![
            block(2, 31, "https://example.org"),
            block(82, 1, "123"),
            block(1, 3, "编号 ID")
        ]),
        "编号 ID 123\r\nhttps://example.org"
    );
    assert!(capture_text(vec![]).is_empty());
}

// Never reinterpret queued text under a new provider or account. The HTTP
// transport checks active() before each request, including split batches.
fn dispatch(
    cache: &crate::cache::Cache,
    epoch: usize,
    scope: (bool, bool, bool),
    input: &[String],
    valid: impl Fn() -> bool,
    mut local: impl FnMut(&[String]) -> Reply,
    mut cloud: impl FnMut(&[String], &dyn Fn() -> bool) -> Reply,
) -> Reply {
    let online = cache.microsoft(epoch)?;
    let active = || valid() && cache.epoch() == epoch;
    let (browser, english, gpu) = scope;
    let output = cache.run(epoch, (browser, english, !online && gpu), input, || {
        if !active() {
            return Err("Cancelled".into());
        }
        let answers = cache
            .glossary()
            .translate(input, english, browser, |prepared| {
                if !active() {
                    return Err("Cancelled".into());
                }
                if online {
                    cloud(prepared, &active)
                } else {
                    local(prepared)
                }
            })?;
        if answers.len() != input.len() {
            return Err("Incomplete translation".into());
        }
        Ok(answers)
    })?;
    if !active() {
        return Err("Cancelled".into());
    }
    Ok(output)
}

// An answer can have the right number of lines but still drop a deadline
// or leave part of a Chinese sentence untranslated.
fn suspect_english(source: &str, answer: &str) -> bool {
    let han = |c: char| ('\u{3400}'..='\u{9fff}').contains(&c);
    if source.chars().filter(|&c| han(c)).take(8).count() < 8 {
        return false;
    }
    answer.chars().any(han)
        || source.split('年').rev().skip(1).any(|prefix| {
            let digits = prefix
                .trim_end()
                .rsplit(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap_or("");
            digits.len() == 4 && !answer.contains(digits)
        })
}

#[cfg(test)]
#[test]
fn article_retry_ignores_short_labels_and_accepts_reformatted_dates() {
    let source = "请在2026 年12月1日前完成申请。";
    assert!(suspect_english(source, "Please apply soon."));
    assert!(suspect_english(source, "请 apply by December 1, 2026."));
    assert!(!suspect_english(
        source,
        "Please apply by December 1, 2026."
    ));
    assert!(!suspect_english("产品A", "产品A"));
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn routes_screen_and_browser_without_cross_provider_reuse() {
        let cache = crate::cache::Cache::default();
        let input = vec!["Open".into()];
        cache.set(true);
        for (step, online) in [false, true, false].into_iter().enumerate() {
            if step != 0 {
                cache.set_microsoft(online);
            }
            for browser in [true, false] {
                let scope = (browser, false, true);
                let expected = if online { "cloud" } else { "local" };
                let output = dispatch(
                    &cache,
                    cache.epoch(),
                    scope,
                    &input,
                    || true,
                    |_| {
                        assert!(!online);
                        Ok(vec!["local".into()])
                    },
                    |_, active| {
                        assert!(online && active());
                        Ok(vec!["cloud".into()])
                    },
                )
                .unwrap();
                assert_eq!(output, [expected]);
                assert_eq!(
                    dispatch(
                        &cache,
                        cache.epoch(),
                        scope,
                        &input,
                        || true,
                        |_| panic!("expected cache hit"),
                        |_, _| panic!("expected cache hit")
                    )
                    .unwrap(),
                    output
                );
            }
        }
    }

    #[test]
    fn changes_cancel_queued_and_in_flight_work_even_without_reuse() {
        let cache = crate::cache::Cache::default();
        let input = vec!["Never send".into()];
        let scope = (true, true, false);
        let old = cache.epoch();
        cache.set_microsoft(true);
        assert!(dispatch(
            &cache,
            old,
            scope,
            &input,
            || true,
            |_| panic!("stale job"),
            |_, _| panic!("offline job went online")
        )
        .is_err());
        assert!(dispatch(
            &cache,
            cache.epoch(),
            scope,
            &input,
            || true,
            |_| panic!("unexpected fallback"),
            |_, active| {
                assert!(active());
                cache.set_microsoft(false);
                assert!(!active());
                Ok(vec!["discard".into()])
            }
        )
        .is_err());
        cache.set_microsoft(true);
        let old_account = cache.epoch();
        cache.set_microsoft(true);
        assert!(cache.microsoft(old_account).is_err());
        assert!(dispatch(
            &cache,
            cache.epoch(),
            scope,
            &input,
            || false,
            |_| panic!("cancelled job"),
            |_, _| panic!("cancelled job")
        )
        .is_err());
    }

    #[test]
    fn cloud_failure_neither_falls_back_nor_poison_cache() {
        let cache = crate::cache::Cache::default();
        cache.set_microsoft(true);
        cache.set(true);
        let input = vec!["Test".into()];
        for error in [Err("API unavailable".into()), Ok(vec![])] {
            assert!(dispatch(
                &cache,
                cache.epoch(),
                (false, false, false),
                &input,
                || true,
                |_| panic!("unexpected local fallback"),
                |_, _| error.clone()
            )
            .is_err());
        }
        assert_eq!(
            dispatch(
                &cache,
                cache.epoch(),
                (false, false, false),
                &input,
                || true,
                |_| panic!("unexpected local fallback"),
                |_, _| Ok(vec!["OK".into()])
            )
            .unwrap(),
            ["OK"]
        );
    }
}
pub struct Timing {
    pub original: String,
    pub sources: Sources,
    pub ocr_ms: u128,
    pub total_ms: u128,
    pub ocr_cpu_fallback: bool,
    pub mt_cpu_fallback: bool,
}
pub enum Update {
    Extracted(usize, Result<String, String>),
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
    release_pending: Arc<AtomicBool>,
}
impl Service {
    pub fn set_microsoft(&self, enabled: bool) {
        self.cancel();
        self.cache.set_microsoft(enabled);
        if enabled {
            // If the queue is full, the worker is already awake. The flag
            // makes sure it still unloads the local model before the next job.
            self.release_pending.store(true, Ordering::Release);
        }
        let _ = self.tx.try_send(Work::SettingsChanged);
    }
    pub fn cancel(&self) -> usize {
        self.ticket.fetch_add(1, Ordering::SeqCst) + 1
    }
    #[cfg(test)]
    pub fn browser(&self, lines: Vec<String>, english: bool) -> Reply {
        self.browser_at(lines, english, self.cache.epoch())
    }
    pub(crate) fn browser_at(&self, lines: Vec<String>, english: bool, epoch: usize) -> Reply {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .try_send(Work::Browser(lines, english, epoch, tx))
            .map_err(|_| "Translator busy")?;
        rx.recv_timeout(Duration::from_secs(120))
            .map_err(|_| "Translator timed out")?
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
            release_pending: Arc::new(AtomicBool::new(false)),
        };
        let cache = s.cache.clone();
        let ticket = s.ticket.clone();
        let gpu = s.gpu.clone();
        let idle = s.idle.clone();
        let release_pending = s.release_pending.clone();
        thread::spawn(move || {
            let mut engine = Engine::new();
            let mut cloud = crate::microsoft::Client::default();
            loop {
                let timeout = idle.load(Ordering::Relaxed) as u64;
                let job = if engine.pids().is_empty() || timeout == 0 {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else {
                    rx.recv_timeout(Duration::from_secs(timeout))
                };
                if release_pending.swap(false, Ordering::AcqRel) && engine.devices().1.is_some() {
                    engine.release();
                }
                if matches!(
                    job,
                    Ok(Work::SettingsChanged | Work::Release) | Err(RecvTimeoutError::Timeout)
                ) {
                    cloud = crate::microsoft::Client::default();
                }
                match job {
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => engine.release_idle(),
                    Ok(Work::Release) => engine.release(),
                    Ok(Work::SettingsChanged) => {}
                    Ok(Work::Browser(lines, en, epoch, reply)) => {
                        let g = gpu.load(Ordering::Relaxed);
                        let _ = reply.send(dispatch(
                            &cache,
                            epoch,
                            (true, en, g),
                            &lines,
                            || true,
                            |prepared| engine.translate(prepared, en, g),
                            |prepared, active| cloud.translate_checked(prepared, en, active),
                        ));
                    }
                    Ok(Work::ExtractText {
                        ticket: id,
                        bmp,
                        ocr_gpu,
                        tiled,
                    }) => {
                        if ticket.load(Ordering::SeqCst) != id {
                            continue;
                        }
                        // Never prewarm translation or send the text to a provider.
                        let mut recognize = |frame: &[u8]| {
                            if ticket.load(Ordering::SeqCst) != id {
                                return Err("Cancelled".into());
                            }
                            engine.recognize_bytes(frame, ocr_gpu)
                        };
                        let result = if tiled {
                            crate::screen_tiles::recognize(&bmp, recognize)
                        } else {
                            recognize(&bmp)
                        }.map(capture_text);
                        if ticket.load(Ordering::SeqCst) == id {
                            let _ = out.send(Update::Extracted(id, result));
                        }
                    }
                    Ok(Work::Screen {
                        ticket: id,
                        epoch,
                        bmp,
                        english,
                        ocr_gpu,
                        tiled,
                    }) => {
                        let valid = || ticket.load(Ordering::SeqCst) == id;
                        if !valid() {
                            continue;
                        }
                        let started = std::time::Instant::now();
                        let mut ocr_ms = 0;
                        let mut original = String::new();
                        let mut sources: Sources = Arc::from([]);
                        let g = gpu.load(Ordering::Relaxed);
                        let mut used_mt = false;
                        let result = (|| {
                            let online = cache.microsoft(epoch)?;
                            let mut recognize = |frame: &[u8]| {
                                if !valid() {
                                    return Err("Cancelled".into());
                                }
                                let (blocks, elapsed) =
                                    engine.screen_ocr(frame, ocr_gpu, g, !online && !cache.enabled())?;
                                ocr_ms += elapsed;
                                Ok(blocks)
                            };
                            let mut blocks = if tiled {
                                crate::screen_tiles::recognize(&bmp, recognize)?
                            } else {
                                recognize(&bmp)?
                            };
                            drop(bmp);
                            original = capture_text(blocks.clone());
                            sources = blocks.iter().map(|b| b.rect).collect();
                            blocks.sort_by_key(|b| (b.rect[1], b.rect[0]));
                            let chinese_document = tiled && english;
                            blocks = if chinese_document {
                                crate::paragraph::group_chinese_document(blocks)
                            } else {
                                crate::paragraph::group(blocks, english)
                            };
                            let glossary = cache.glossary();
                            blocks.retain(|b| {
                                crate::filter::should_translate(&b.text, english)
                                    || glossary.contains(&b.text, english)
                            });
                            let mut translated = Vec::new();
                            // Split just the first group to show a quick preview without
                            // moving every subsequent line into a different context.
                            // Keep a document heading with its introduction so
                            // the model sees the sense of ambiguous terms.
                            let article = !online
                                && english
                                && blocks
                                    .iter()
                                    .filter(|b| b.text.chars().count() >= 36)
                                    .take(2)
                                    .count()
                                    == 2;
                            // Keep cloud paragraphs intact and let the API client
                            // batch by its real limits instead of Q4's context size.
                            let lead = usize::from(!online && blocks.len() > 6 && !article);
                            let first = if online {
                                blocks.len()
                            } else {
                                blocks.len().min(6)
                            };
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
                                // Each paragraph keeps one OCR rectangle. Translate long
                                // Chinese passages in smaller units, then put them back
                                // together before publishing even a partial preview.
                                let mut input = Vec::new();
                                let mut ranges = Vec::with_capacity(batch.len());
                                for b in batch {
                                    let start = input.len();
                                    // Preserve conditions and their subject together when
                                    // the paragraph fits a dedicated inference slot.
                                    let intact = !online
                                        && english
                                        && crate::english::standalone(&b.text)
                                        && b.text.chars().count() <= 200;
                                    if !online && chinese_document {
                                        input.extend(glossary.sentences(&b.text));
                                    } else if !online && english && !intact && b.text.len() > 105 {
                                        input.extend(glossary.clauses(&b.text));
                                    } else {
                                        input.push(b.text.clone());
                                    }
                                    ranges.push(start..input.len());
                                }
                                let answers = dispatch(
                                    &cache,
                                    epoch,
                                    (false, english, g),
                                    &input,
                                    valid,
                                    |prepared| {
                                        used_mt = true;
                                        let mut answers = engine.translate(prepared, english, g)?;
                                        if article {
                                            for (src, dst) in prepared.iter().zip(&mut answers) {
                                                if !valid() {
                                                    return Err("Cancelled".into());
                                                }
                                                if !suspect_english(src, dst) {
                                                    continue;
                                                }
                                                // One isolated retry. Keep the original result
                                                // if retrying fails or remains suspect.
                                                if let Ok(mut retry) = engine.translate(
                                                    std::slice::from_ref(src),
                                                    true,
                                                    g,
                                                ) {
                                                    if let Some(candidate) = retry
                                                        .pop()
                                                        .filter(|t| !suspect_english(src, t))
                                                    {
                                                        *dst = candidate;
                                                    }
                                                }
                                            }
                                        }
                                        Ok(answers)
                                    },
                                    |prepared, active| {
                                        cloud.translate_checked(prepared, english, active)
                                    },
                                )?;
                                if answers.len() != input.len() {
                                    return Err("Incomplete translation".into());
                                }
                                translated.extend(batch.iter().zip(ranges).map(|(b, range)| {
                                    (b.rect, b.text.clone(), answers[range].join(" "))
                                }));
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
                            // Repeated sidebar controls can receive different
                            // wording across model batches. Normalize within
                            // this selection only, independent of the cache.
                            if crate::sidebar::is_list(translated.iter().map(|l| l.0)) {
                                let mut labels = std::collections::HashMap::new();
                                for (_, src, dst) in &mut translated {
                                    let choice =
                                        labels.entry(src.as_str()).or_insert_with(|| dst.clone());
                                    if choice != dst {
                                        dst.clone_from(choice);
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
                                    original,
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
