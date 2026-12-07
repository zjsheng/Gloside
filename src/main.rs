#![windows_subsystem = "windows"]
#![cfg(windows)]
mod art;
mod bitmap;
mod brand;
mod bridge;
mod cache;
mod chrome_setup;
mod credentials;
mod document;
mod engine;
mod english;
mod filter;
mod fonts;
mod glossary;
mod glossary_dialog;
mod microsoft;
mod monitor;
mod overlay;
mod pack_download;
mod packs;
mod paragraph;
mod provider_dialog;
mod reading;
mod replacement;
mod screen_tiles;
mod service;
mod settings;
mod setup;
mod sidebar;
mod term_io;
mod theme;
mod ui;
use bitmap::*;
use overlay::{Action, Overlay, View};
use service::{Service, Update};
use settings::{tray, Settings, Shortcut};
use std::{
    cell::RefCell,
    mem::zeroed,
    ptr::{null, null_mut},
    sync::{atomic::Ordering, mpsc::Receiver},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY: u32 = WM_APP + 6;
const DO: u32 = WM_APP + 7;
const CONFIGURE: u32 = WM_APP + 24;
const IDLE: [usize; 4] = [15, 60, 180, 0];
const MOUSE_LEAVE: u32 = 0x02a3;
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
struct App {
    main: HWND,
    layer: HWND,
    cfg: Settings,
    service: Service,
    inbox: Receiver<Update>,
    current: Option<Overlay>,
    record: Option<usize>,
    buttons: Vec<(RECT, usize)>,
    focus: usize,
    notice: String,
    devices: (Option<bool>, Option<bool>),
    metrics: [String; 4],
    page: usize,
    hover: Option<usize>,
    keyboard: bool,
    license_page: usize,
    reading_mode: usize,
    slide: usize,
    viewport: (i32, i32),
    scale: f32,
    demo: bool,
    setup_job: Option<setup::Job>,
    setup_feedback: Option<(String, bool)>,
}
fn t<'a>(zh: bool, a: &'a str, b: &'a str) -> &'a str {
    if zh {
        a
    } else {
        b
    }
}
unsafe fn redraw(hw: HWND) {
    InvalidateRect(hw, null(), 0);
}
unsafe fn show(hw: HWND) {
    ShowWindow(
        hw,
        if IsIconic(hw) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        },
    );
    SetForegroundWindow(hw);
    SetFocus(hw);
    redraw(hw);
}
fn scaled(r: RECT, s: f32) -> RECT {
    let f = |v: i32| (v as f32 * s).round() as i32;
    RECT {
        left: f(r.left),
        top: f(r.top),
        right: f(r.right),
        bottom: f(r.bottom),
    }
}
impl App {
    fn fit_viewport(&mut self, width: i32, height: i32) {
        self.scale = fit_scale(width, height);
        self.viewport = (
            (width as f32 / self.scale).ceil() as i32,
            (height as f32 / self.scale).ceil() as i32,
        );
    }
    unsafe fn finish(&mut self) {
        self.service.cancel();
        ReleaseCapture();
        ShowWindow(self.layer, SW_HIDE);
        self.current = None;
        // Stay in the tray after closing the preview. Only an explicit user action reopens settings.
    }
    unsafe fn begin(&mut self, area: bool, manual: bool) {
        if !self.demo {
            let base = engine::home();
            let ready = if manual || self.cfg.microsoft {
                setup::ready_ocr(&base)
            } else {
                setup::ready_offline(&base)
            };
            // The manual screenshot tool can still copy an image without OCR.
            if !ready && !manual {
                self.open_setup();
                show(self.main);
                return;
            }
        }
        if self.current.is_some() {
            self.finish();
            return;
        }
        self.record = None;
        // Suppress the hide animation before taking a snapshot. DwmFlush alone
        // can return while an animation still shows the old window.
        const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
        DwmSetWindowAttribute(self.main, DWMWA_TRANSITIONS_FORCEDISABLED, &1, 4);
        ShowWindow(self.main, SW_HIDE);
        let mut r = overlay::monitor();
        let screen = if self.demo {
            r = rect(r.left + 24, r.top + 24, 850, 530);
            sample()
        } else {
            // Wait until DWM has composed the hidden settings window.
            DwmFlush();
            Image::capture(r)
        };
        let screen = match screen {
            Ok(im) => im,
            Err(e) => {
                self.notice = e;
                show(self.main);
                return;
            }
        };
        let mut state = Overlay::new(screen, area);
        state.theme = self.cfg.theme;
        state.manual = manual;
        if !area {
            state.submit(
                rect(0, 0, state.screen.w, state.screen.h),
                &self.service,
                &self.cfg,
            )
        }
        self.current = Some(state);
        SetWindowPos(
            self.layer,
            HWND_TOPMOST,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_SHOWWINDOW,
        );
        if let Some(state) = &mut self.current {
            state.scale = (GetDpiForWindow(self.layer) as f32 / 96.).max(1.);
        }
        self.hover = None;
        SetForegroundWindow(self.layer);
        SetFocus(self.layer);
        redraw(self.layer);
    }
    unsafe fn persist(&mut self) {
        self.service.cache.set(self.cfg.cache);
        self.service.gpu.store(self.cfg.mt, Ordering::SeqCst);
        self.service.idle.store(self.cfg.idle, Ordering::SeqCst);
        if !self.demo && !self.cfg.save() {
            self.notice = t(self.cfg.zh(), "无法保存偏好设置", "Could not save settings").into()
        }
        redraw(self.main)
    }
    unsafe fn open_setup(&mut self) {
        self.page = setup::PAGE;
        self.focus = setup::OFFLINE;
        self.hover = None;
        self.buttons.clear();
        PostMessageW(self.main, WM_APP + 18, 0, 0);
        redraw(self.main);
    }
    unsafe fn setup_complete(&mut self) {
        self.cfg.setup_seen = true;
        if self.page == setup::PAGE {
            self.action(20);
        }
        self.notice = t(self.cfg.zh(), "翻译已就绪", "Translation is ready").into();
        self.persist();
    }
    unsafe fn start_setup(&mut self, mode: setup::Mode) {
        let base = engine::home();
        let offline = mode == setup::Mode::Offline;
        self.setup_feedback = None;
        let job = if setup::size(&base, offline) == 0 {
            None
        } else {
            match setup::Job::start(self.main as isize, mode, base) {
                Ok(job) => Some(job),
                Err(error) => {
                    self.setup_feedback =
                        Some((setup::Failure::from(error).message(self.cfg.zh()), true));
                    redraw(self.main);
                    return;
                }
            }
        };
        if offline && self.cfg.microsoft {
            self.cfg.microsoft = false;
            self.service.set_microsoft(false);
            self.persist();
        }
        if let Some(job) = job {
            self.setup_job = Some(job);
            self.focus = setup::STOP;
            SetTimer(self.main, setup::TIMER, 200, None);
            redraw(self.main);
        } else {
            self.setup_complete();
        }
    }
    unsafe fn finish_setup(&mut self) {
        let Some(result) = self
            .setup_job
            .as_ref()
            .and_then(|job| job.result.try_recv().ok())
        else {
            return;
        };
        self.setup_job.take();
        KillTimer(self.main, setup::TIMER);
        match result {
            Ok(()) => self.setup_complete(),
            Err(error) => {
                let alert = !matches!(error, setup::Failure::Cancelled);
                self.setup_feedback = Some((error.message(self.cfg.zh()), alert));
                self.focus = if self.cfg.microsoft {
                    setup::OCR_ONLY
                } else {
                    setup::OFFLINE
                };
                redraw(self.main);
            }
        }
    }
    unsafe fn action(&mut self, id: usize) {
        self.notice.clear();
        self.record = None;
        match id {
            setup::OPEN => {
                self.open_setup();
                return;
            }
            setup::OFFLINE | setup::OCR_ONLY => {
                if self.page == setup::PAGE && self.setup_job.is_none() && !self.demo {
                    self.start_setup(if id == setup::OFFLINE {
                        setup::Mode::Offline
                    } else {
                        setup::Mode::Ocr
                    });
                }
                return;
            }
            setup::MICROSOFT => {
                if self.page == setup::PAGE && self.setup_job.is_none() && !self.demo {
                    PostMessageW(self.main, CONFIGURE, setup::MICROSOFT, 0);
                }
                return;
            }
            setup::LATER => {
                if self.page == setup::PAGE {
                    self.cfg.setup_seen = true;
                    self.action(20);
                    self.persist();
                }
                return;
            }
            setup::STOP => {
                if let Some(job) = &self.setup_job {
                    job.stop();
                    redraw(self.main);
                }
                return;
            }
            66 => {
                if self.cfg.microsoft {
                    self.cfg.microsoft = false;
                    self.service.set_microsoft(false);
                    self.persist();
                }
                redraw(self.main);
                return;
            }
            67..=69 | chrome_setup::ACTION => {
                // Run the dialog outside APP's mutable borrow. Its nested message
                // loop must be able to repaint the owner and drain worker messages.
                if !self.demo {
                    PostMessageW(self.main, CONFIGURE, id, 0);
                }
                return;
            }
            0 | 1 | 13 => {
                self.begin(id != 0, id == 13);
                return;
            }
            12 => self.cfg.cache = !self.cfg.cache,
            2 => self.cfg.english = !self.cfg.english,
            50..=52 => self.cfg.theme = id - 50,
            53..=60 => {
                match id {
                    53..=55 => self.reading_mode = id - 53,
                    56 => self.slide = (self.slide + 2) % 3,
                    57 => self.slide = (self.slide + 1) % 3,
                    _ => self.slide = id - 58,
                }
                redraw(self.main);
                return;
            }
            61..=63 => {
                let cmd = match id {
                    61 => SC_MINIMIZE,
                    62 if IsZoomed(self.main) != 0 => SC_RESTORE,
                    62 => SC_MAXIMIZE,
                    _ => SC_CLOSE,
                };
                self.hover = None;
                PostMessageW(self.main, WM_SYSCOMMAND, cmd as usize, 0);
                return;
            }
            64 | 65 => {
                let dc = GetDC(self.main);
                if dc.is_null() {
                    return;
                }
                let pages = ui::license_pages(dc);
                ReleaseDC(self.main, dc);
                self.license_page =
                    (self.license_page + if id == 64 { pages - 1 } else { 1 }) % pages;
                redraw(self.main);
                return;
            }
            20..=23 => {
                self.license_page = 0;
                self.page = id;
                self.focus = match id {
                    20 => 1,
                    23 => 65,
                    _ => id,
                };
                PostMessageW(self.main, WM_APP + 18, 0, 0);
                self.hover = None;
                self.buttons.clear();
                redraw(self.main);
                return;
            }
            30..=32 => self.cfg.lang = id - 30,
            33..=34 => self.cfg.ocr = id == 34,
            35..=36 => self.cfg.mt = id == 36,
            37..=40 => {
                let idle = IDLE[id - 37];
                if self.cfg.idle != idle {
                    self.cfg.idle = idle;
                    let _ = self.service.tx.try_send(service::Work::Release);
                }
            }
            7 | 8 | 14 => {
                self.record = Some(if id == 14 { 2 } else { id - 7 });
                self.notice = t(
                    self.cfg.zh(),
                    "按下新组合键，Esc 取消。",
                    "Press a shortcut, or Esc to cancel.",
                )
                .into()
            }
            9 => {
                if self.current.is_some() {
                    self.finish()
                }
                if self.service.tx.try_send(service::Work::Release).is_err() {
                    self.notice = "Busy".into()
                }
            }
            10 => {
                self.service.cancel();
                tray(self.main, NIM_DELETE);
                for i in self.cfg.ids {
                    if i != 0 {
                        UnregisterHotKey(self.main, i);
                    }
                }
                PostQuitMessage(0);
                return;
            }
            11 => {
                if self.current.is_some() {
                    self.finish()
                }
                self.page = if self.demo || self.cfg.setup_seen {
                    20
                } else {
                    setup::PAGE
                };
                self.focus = if self.page == setup::PAGE {
                    setup::OFFLINE
                } else {
                    1
                };
                self.keyboard = false;
                show(self.main);
                PostMessageW(self.main, WM_APP + 18, 0, 0);
                return;
            }
            _ => return,
        }
        self.persist()
    }
    unsafe fn preview_action(&mut self, action: Action) {
        let Some(state) = &mut self.current else {
            return;
        };
        let zh = self.cfg.zh();
        if state.scrolling() {
            match action {
                Action::Copy if state.copy_scroll() => {
                    self.notice = t(zh, "长图已复制", "Long image copied").into();
                    self.finish();
                    return;
                }
                Action::Translate if state.translate_scroll(&self.service, &self.cfg) => {
                    SetForegroundWindow(self.layer);
                    SetFocus(self.layer);
                }
                Action::Cancel => {
                    self.finish();
                    return;
                }
                _ => {}
            }
            redraw(self.layer);
            return;
        }
        if matches!(action, Action::Panel | Action::Reverse | Action::View(_)) {
            state.copy_choices = false;
            if state.dragging_text() {
                ReleaseCapture();
            }
            state.clear_text();
        }
        match action {
            Action::ScrollCapture => state.start_scroll(self.layer, zh),
            Action::Reverse if state.can_reverse() => {
                let Some(r) = state.selection else { return };
                let mut cfg = self.cfg.clone();
                cfg.english = !state.to_english;
                // Always translate the original pixels. Drop the old preview before
                // accepting another copy command or a partial reply.
                state.reverse_pending |= state.view == View::Replacement;
                state.translated = None;
                state.replacement = None;
                state.unreplaced = 0;
                state.omitted = 0;
                state.lines.clear();
                state.sources = Default::default();
                state.panel = false;
                state.offset = 0;
                state.hover = None;
                state.view = View::Original;
                state.submit(r, &self.service, &cfg);
            }
            Action::CopyText if state.waiting => state.extract_text(&self.service, &self.cfg),
            Action::CopyText if !state.partial && state.has_results() => {
                state.copy_choices = true;
                state.hover = None;
            }
            Action::Back => {
                state.copy_choices = false;
                state.hover = None;
            }
            Action::CopySource | Action::CopyTranslation => {
                let Some(content) = state.copy_content(action) else {
                    return;
                };
                if copy_unicode(self.layer, &content) {
                    self.notice = t(zh, "文本已复制", "Text copied").into();
                    self.finish();
                    return;
                }

                state.copy_choices = false;
                state.view = View::Bilingual;
                state.status = t(
                    zh,
                    "无法写入剪贴板，请重试",
                    "Clipboard unavailable · try again",
                )
                .into();
            }
            Action::Translate if state.waiting && !state.extracting => {
                if let Some(r) = state.selection {
                    let mut cfg = self.cfg.clone();
                    cfg.english = state.to_english;
                    state.submit(r, &self.service, &cfg);
                }
            }
            Action::View(v) => {
                if state.has_results()
                    && !(state.partial && matches!(v, View::Replacement | View::Long))
                {
                    state.reverse_pending = false;
                }
                state.choose(v, zh)
            }
            Action::Panel if state.has_results() => {
                state.reverse_pending = false;
                if !state.panel && state.view != View::Bilingual {
                    state.choose(View::Bilingual, zh);
                }
                state.panel = !state.panel;
            }
            Action::Cancel => {
                self.finish();
                return;
            }
            Action::Copy if state.partial && state.view != View::Original => {
                state.status = t(
                    zh,
                    "译文尚未完成，可切换原图复制",
                    "Still translating · switch to original to copy",
                )
                .into()
            }
            Action::Copy if state.selection.is_some() => {
                if state.copy(self.layer) {
                    self.notice = t(zh, "图片已复制", "Image copied").into();
                    self.finish();
                    return;
                }
                state.status = t(
                    zh,
                    "无法写入剪贴板，请重试",
                    "Clipboard unavailable · try again",
                )
                .into()
            }
            _ => {}
        }
        redraw(self.layer)
    }
    unsafe fn key(&mut self, code: u32) {
        if let Some(panel) = self.current.as_mut() {
            if panel.scrolling() {
                match code {
                    27 => self.finish(),
                    13 => self.preview_action(Action::Copy),
                    84 => self.preview_action(Action::Translate),
                    _ => {}
                }
                return;
            }
            if panel.panel_visible()
                && GetKeyState(VK_CONTROL as i32) < 0
                && matches!(code, 65 | 67)
            {
                if code == 65 {
                    panel.select_all_text()
                } else {
                    panel.copy_selection(self.layer);
                }
                redraw(self.layer);
                return;
            }
            match code {
                27 if panel.copy_choices => self.preview_action(Action::Back),
                13 if panel.copy_choices => return,
                27 => self.finish(),
                13 => self.preview_action(Action::Copy),
                9 => {
                    let o = self.current.as_ref().unwrap();
                    let next = match o.view {
                        View::Bilingual => View::Original,
                        View::Original if !o.partial => View::Replacement,
                        _ => View::Bilingual,
                    };
                    self.preview_action(Action::View(next))
                }
                49 => self.preview_action(Action::View(View::Original)),
                50 => self.preview_action(Action::View(View::Bilingual)),
                51 => self.preview_action(Action::View(View::Replacement)),
                84 => self.preview_action(Action::Translate),
                32 => {
                    self.current.as_mut().unwrap().peek = true;
                    redraw(self.layer)
                }
                80 => self.preview_action(Action::Panel),
                33 | 34 | 36 | 35 => {
                    let o = self.current.as_mut().unwrap();
                    let delta = match code {
                        33 => -1,
                        34 => 1,
                        36 => i32::MIN,
                        _ => i32::MAX,
                    };
                    if o.scroll_document(delta, true) {
                        redraw(self.layer);
                    }
                }
                _ => {}
            }
        } else if let Some(i) = self.record {
            if code == 27 {
                self.record = None;
                self.notice.clear()
            } else if let Some(key) = Shortcut::current(code) {
                if self.cfg.bind(self.main, i, key) {
                    self.record = None;
                    self.notice.clear()
                } else {
                    self.notice = t(
                        self.cfg.zh(),
                        "快捷键已占用，保留原设置。",
                        "Shortcut unavailable. Previous binding kept.",
                    )
                    .into()
                }
            }
            self.persist()
        } else {
            match code {
                9 => {
                    self.keyboard = true;
                    let n = self.buttons.len();
                    if n != 0 {
                        let current = self
                            .buttons
                            .iter()
                            .position(|e| e.1 == self.focus)
                            .unwrap_or(0);
                        self.focus = self.buttons[(current
                            + if GetKeyState(VK_SHIFT as i32) < 0 {
                                n - 1
                            } else {
                                1
                            })
                            % n]
                            .1;
                    }
                    redraw(self.main)
                }
                37 | 39 if matches!(self.focus, 50..=55 | 58..=60) => {
                    let order = match self.focus {
                        50..=52 => [50, 51, 52],
                        53..=55 => [54, 53, 55], // Original, bilingual, translated
                        _ => [58, 59, 60],
                    };
                    self.keyboard = true;
                    let current = order.iter().position(|&id| id == self.focus).unwrap_or(0);
                    self.focus = order[(current + if code == 39 { 1 } else { 2 }) % 3];
                    self.action(self.focus);
                }
                13 | 32 => self.action(self.focus),
                27 if self.page == 23 => self.action(22),
                37 | 33 if self.page == 23 => self.action(64),
                39 | 34 if self.page == 23 => self.action(65),
                27 if self.page == setup::PAGE => self.action(setup::LATER),
                27 if self.page != 20 => self.action(20),
                27 => {
                    ShowWindow(self.main, SW_HIDE);
                }
                _ => {}
            }
        }
    }
    unsafe fn event(&mut self, hw: HWND, msg: u32, w: usize, l: isize) {
        let x = l as i16 as i32;
        let y = (l >> 16) as i16 as i32;
        match msg {
            setup::DONE if hw == self.main => self.finish_setup(),
            WM_TIMER if hw == self.layer && w == overlay::SCROLL_TIMER => {
                if self.current.as_mut().is_some_and(|o| o.update_scroll()) {
                    redraw(hw)
                }
            }
            WM_TIMER if hw == self.main && w == setup::TIMER && self.page == setup::PAGE => {
                redraw(hw)
            }
            service::READY => {
                while let Ok(u) = self.inbox.try_recv() {
                    match u {
                        Update::Extracted(id, result) => {
                            let Some(o) = self.current.as_mut().filter(|o| {
                                o.extracting
                                    && o.ticket == id
                                    && self.service.ticket.load(Ordering::SeqCst) == id
                            }) else {
                                continue;
                            };
                            o.extracting = false;
                            let zh = self.cfg.zh();
                            o.status = match result {
                                Ok(s) if s.trim().is_empty() => t(
                                    zh,
                                    "未识别到文字，可复制原图",
                                    "No text found · try Copy original",
                                ),
                                Ok(s) if copy_unicode(self.layer, &s) => {
                                    self.notice = t(zh, "文本已复制", "Text copied").into();
                                    self.finish();
                                    continue;
                                }
                                Ok(_) => t(
                                    zh,
                                    "无法写入剪贴板，请重试",
                                    "Clipboard unavailable · try again",
                                ),
                                Err(_) => t(
                                    zh,
                                    "识别失败，请检查本地 OCR 模型",
                                    "Check the local OCR model and retry",
                                ),
                            }
                            .into();
                            redraw(self.layer);
                        }
                        Update::Partial(id, lines, total, sources) => {
                            if let Some(o) = self.current.as_mut().filter(|o| o.ticket == id) {
                                let zh = self.cfg.zh();
                                let n = lines.len();
                                o.sources = sources;
                                o.update_lines(Ok(lines), zh, true);
                                o.status =
                                    format!("{}  {n}/{total}", t(zh, "正在翻译", "Translating"));
                                redraw(self.layer)
                            }
                        }
                        Update::Done(id, r, timing) => {
                            if let Some(o) = &mut self.current {
                                if o.ticket == id {
                                    o.original = timing.original;
                                    o.sources = timing.sources;
                                    o.finish(
                                        r.map_err(|e| provider_dialog::friendly(self.cfg.zh(), &e)),
                                        self.cfg.zh(),
                                    );
                                    if o.has_results() {
                                        if std::mem::take(&mut o.reverse_pending) {
                                            o.choose(View::Replacement, self.cfg.zh());
                                        }
                                        let fallback =
                                            match (timing.ocr_cpu_fallback, timing.mt_cpu_fallback)
                                            {
                                                (true, true) => t(
                                                    self.cfg.zh(),
                                                    "两项回退 CPU",
                                                    "Both on CPU fallback",
                                                ),
                                                (true, false) => t(
                                                    self.cfg.zh(),
                                                    "识别回退 CPU",
                                                    "OCR on CPU fallback",
                                                ),
                                                (false, true) => t(
                                                    self.cfg.zh(),
                                                    "翻译回退 CPU",
                                                    "MT on CPU fallback",
                                                ),
                                                _ => "",
                                            };
                                        let total = timing.total_ms as f64 / 1000.;
                                        let ocr = timing.ocr_ms as f64 / 1000.;
                                        if !fallback.is_empty() {
                                            o.status =
                                                format!("{fallback} · {total:.2}s · {}", o.status);
                                        } else {
                                            o.status.push_str(&format!(
                                                " · OCR {ocr:.2}s · {} {total:.2}s",
                                                t(self.cfg.zh(), "总计", "total")
                                            ));
                                        }
                                    }
                                    redraw(self.layer)
                                }
                            }
                        }
                        Update::Metrics(s) => {
                            if self.metrics != s {
                                self.metrics = s;
                                if self.page == 20 {
                                    InvalidateRect(self.main, &self.meter_bounds(), 0);
                                }
                            }
                        }
                        Update::Devices(a, b) => {
                            self.devices = (a, b);
                            redraw(self.main)
                        }
                    }
                }
            }
            DO => self.action(w),
            WM_HOTKEY if hw == self.layer && w == overlay::SCROLL_CANCEL_KEY as usize => {
                if self.current.as_ref().is_some_and(|o| o.scrolling()) {
                    self.finish();
                }
            }
            WM_HOTKEY => {
                if let Some(i) = self.cfg.ids.iter().position(|id| *id == w as i32) {
                    if self.record.is_none() {
                        self.begin(i != 0, i == 2)
                    }
                }
            }
            WM_CLOSE => {
                if hw == self.layer {
                    if self.current.is_some() {
                        self.finish()
                    }
                } else {
                    self.record = None;
                    ShowWindow(hw, SW_HIDE);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if l & (1 << 30) == 0 => self.key(w as u32),
            WM_KEYUP if w == 32 => {
                if let Some(state) = &mut self.current {
                    state.peek = false;
                    redraw(self.layer)
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if hw == self.main => {
                if let Some((_, id)) = self.buttons.iter().copied().find(|(r, _)| inside(*r, x, y))
                {
                    self.keyboard = false;
                    self.focus = id;
                    self.action(id)
                }
            }
            WM_LBUTTONDOWN => {
                if let Some(state) = &mut self.current {
                    if state.selection.is_none() {
                        state.anchor = Some((x, y));
                        state.cursor = (x, y);
                        SetCapture(hw);
                    } else if let Some(action) = state.hit_test(x, y) {
                        self.preview_action(action)
                    } else if state.panel_visible() {
                        if state.start_text(x, y) {
                            SetCapture(hw);
                        }
                        redraw(hw)
                    }
                }
            }
            MOUSE_LEAVE => {
                self.hover = None;
                if let Some(o) = &mut self.current {
                    o.hover = None;
                }
                redraw(hw);
            }
            WM_MOUSEMOVE if hw == self.main => {
                let hover = self
                    .buttons
                    .iter()
                    .find(|(r, _)| inside(*r, x, y))
                    .map(|x| x.1);
                if self.hover != hover {
                    if hover.is_some() {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hw,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                    }
                    self.hover = hover;
                    redraw(hw);
                }
                SetCursor(LoadCursorW(
                    null_mut(),
                    if hover.is_some() { IDC_HAND } else { IDC_ARROW },
                ));
            }
            WM_MOUSEMOVE if hw == self.layer => {
                if let Some(state) = &mut self.current {
                    if state.selection.is_some() {
                        if state.dragging_text() {
                            SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
                            if state.move_text(x, y) {
                                redraw(hw)
                            }
                            return;
                        }
                        let hover = state.hit_test(x, y);
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if hover.is_some() {
                                IDC_HAND
                            } else if state.panel_text_at(x, y) {
                                IDC_IBEAM
                            } else {
                                IDC_ARROW
                            },
                        ));
                        if state.hover != hover {
                            state.hover = hover;
                            redraw(hw);
                        }
                    } else {
                        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                    }
                    if state.anchor.is_some() {
                        state.cursor = (x, y);
                        redraw(hw)
                    }
                }
            }
            WM_LBUTTONUP if hw == self.layer => {
                if let Some(o) = &mut self.current {
                    if o.dragging_text() {
                        o.move_text(x, y);
                        o.stop_text();
                        ReleaseCapture();
                        redraw(hw);
                    } else if let Some(a) = o.anchor.take() {
                        ReleaseCapture();
                        let r = overlay::pick(a, (x, y), o.screen.w, o.screen.h);
                        if r.right - r.left >= 4 && r.bottom - r.top >= 4 {
                            o.select(r, &self.service, &self.cfg)
                        }
                        redraw(hw)
                    } else if GetCapture() == hw {
                        // A partial translation update may have invalidated the selection.
                        ReleaseCapture();
                    }
                }
            }
            WM_MOUSEWHEEL => {
                if let Some(o) = &mut self.current {
                    if o.panel_visible() {
                        o.scroll_panel((w >> 16) as i16 > 0);
                        redraw(self.layer)
                    } else if o.scroll_document(-((w >> 16) as i16 as i32).signum(), false) {
                        redraw(self.layer)
                    }
                }
            }
            WM_CAPTURECHANGED if hw == self.layer => {
                if let Some(o) = self.current.as_mut() {
                    o.stop_text()
                }
            }
            WM_RBUTTONDOWN if hw == self.layer => {
                if let Some(o) = self.current.as_mut().filter(|o| o.panel_text_at(x, y)) {
                    if o.copy_selection(hw) {
                        redraw(hw)
                    }
                } else {
                    self.finish()
                }
            }
            WM_DISPLAYCHANGE if self.current.is_some() => self.finish(),
            TRAY if l as u32 == WM_LBUTTONUP => self.action(11),
            TRAY if l as u32 == WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                let zh = self.cfg.zh();
                for (id, s) in [
                    (12, t(zh, "打开 Gloside", "Open Gloside")),
                    (1, t(zh, "全屏翻译", "Translate screen")),
                    (2, t(zh, "框选翻译", "Translate region")),
                    (14, t(zh, "截图", "Capture first")),
                    (10, t(zh, "释放模型", "Unload models")),
                    (11, t(zh, "退出", "Quit")),
                ] {
                    AppendMenuW(menu, MF_STRING, id, wide(s).as_ptr());
                }
                let mut q: POINT = zeroed();
                GetCursorPos(&mut q);
                SetForegroundWindow(hw);
                let id = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    q.x,
                    q.y,
                    0,
                    hw,
                    null(),
                );
                DestroyMenu(menu);
                if id > 0 {
                    self.action(id as usize - 1)
                }
            }
            _ => {}
        }
    }
}
unsafe fn sample() -> Result<Image, String> {
    let im = Image::new(850, 530)?;
    fill(im.dc, rect(0, 0, 850, 530), 0xffffff);
    for (i, s) in [
        "Open settings",
        "Check for updates",
        "Save changes",
        "Network status",
        "Privacy options",
    ]
    .iter()
    .enumerate()
    {
        label(
            im.dc,
            rect(36, 30 + i as i32 * 65, 400, 45),
            s,
            22,
            theme::rgb(0x17243a),
            false,
        );
    }
    Ok(im)
}
// Keep a normal Windows frame for native move, snap and resize behaviour. The
// entire frame is drawable client area, including the custom caption buttons.
#[link(name = "dwmapi")]
extern "system" {
    fn DwmFlush() -> i32;
    fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const i32, size: u32) -> i32;
    fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const [i32; 4]) -> i32;
}
unsafe fn style_dialog(hw: HWND, theme: usize) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    DwmSetWindowAttribute(hw, DWMWA_USE_IMMERSIVE_DARK_MODE, &i32::from(theme == 2), 4);
}
unsafe fn style_frame(hw: HWND) {
    // Use the system compositor for the shadow and clipping. No window
    // region or layered capture window, which would disable native rounding.
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: i32 = 2;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_COLOR_NONE: i32 = -2;
    DwmExtendFrameIntoClientArea(hw, &[1, 1, 1, 1]);
    // Unsupported attributes on older Windows leave the in-client stroke.
    DwmSetWindowAttribute(hw, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND, 4);
    DwmSetWindowAttribute(hw, DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE, 4);
}
unsafe fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
}
fn fit_scale(width: i32, height: i32) -> f32 {
    (width as f32 / ui::W as f32).min(height as f32 / ui::H as f32)
}
fn normal_bounds(work: RECT, dpi: u32) -> RECT {
    let width = work.right - work.left;
    let height = work.bottom - work.top;
    let scale = (dpi as f32 / 96.)
        .min(fit_scale(width - 16, height - 16))
        .max(0.1);
    let size = scaled(rect(0, 0, ui::W, ui::H), scale);
    rect(
        work.left + (width - size.right) / 2,
        work.top + (height - size.bottom) / 2,
        size.right,
        size.bottom,
    )
}
unsafe fn frame_hit(hw: HWND, l: isize) -> u32 {
    let mut p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    ScreenToClient(hw, &mut p);
    if IsZoomed(hw) == 0 {
        let mut bounds = zeroed();
        GetClientRect(hw, &mut bounds);
        let edge = (GetDpiForWindow(hw) as i32 * 5 / 96).max(4);
        let horizontal = if p.x < edge {
            -1
        } else if p.x >= bounds.right - edge {
            1
        } else {
            0
        };
        let vertical = if p.y < edge {
            -1
        } else if p.y >= bounds.bottom - edge {
            1
        } else {
            0
        };
        match (horizontal, vertical) {
            (-1, -1) => return HTTOPLEFT,
            (1, -1) => return HTTOPRIGHT,
            (-1, 1) => return HTBOTTOMLEFT,
            (1, 1) => return HTBOTTOMRIGHT,
            (-1, _) => return HTLEFT,
            (1, _) => return HTRIGHT,
            (_, -1) => return HTTOP,
            (_, 1) => return HTBOTTOM,
            _ => {}
        }
    }
    APP.with(|slot| {
        if let Ok(a) = slot.try_borrow() {
            if let Some(app) = a.as_ref() {
                if p.y < (79. * app.scale).round() as i32
                    && !app.buttons.iter().any(|(r, _)| inside(*r, p.x, p.y))
                {
                    return HTCAPTION;
                }
            }
        }
        HTCLIENT
    })
}
unsafe extern "system" fn proc(hw: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == CONFIGURE {
        let language = APP.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            let a = slot.as_ref()?;
            (a.main == hw
                && (a.page == 22 || (a.page == setup::PAGE && w == setup::MICROSOFT))
                && !a.demo
                && a.current.is_none()
                && IsWindowEnabled(hw) != 0)
                .then(|| (a.cfg.zh(), a.cfg.theme))
        });
        if let Some((zh, theme)) = language {
            if w == chrome_setup::ACTION {
                chrome_setup::show(hw, zh);
                return 0;
            }
            if w == 69 {
                let result = glossary::edit(hw, zh, theme);
                APP.with(|slot| {
                    if let Some(a) = slot.borrow_mut().as_mut() {
                        match result {
                            Ok(Some(book)) => {
                                a.service.cancel();
                                a.service.cache.set_glossary(book);
                                a.notice = t(zh, "术语库已保存", "Glossary saved").into();
                            }
                            Ok(None) => (),
                            Err(message) => a.notice = message,
                        }
                        redraw(hw);
                    }
                });
                return 0;
            }
            let from_setup = w == setup::MICROSOFT;
            let choice = provider_dialog::open(hw, zh, theme, w == 67 || from_setup);
            APP.with(|slot| {
                if let Some(a) = slot.borrow_mut().as_mut() {
                    if a.configure(choice) && from_setup && a.setup_job.is_none() {
                        a.start_setup(setup::Mode::Ocr);
                    }
                }
            });
        }
        return 0;
    }
    if matches!(msg, WM_HOTKEY | TRAY | DO) && IsWindowEnabled(hw) == 0 {
        return 0;
    }
    // Identify the desktop window even before APP is initialized. The capture
    // overlay shares this class and must keep its borderless popup behaviour.
    if matches!(
        msg,
        WM_NCCALCSIZE | WM_NCHITTEST | WM_GETMINMAXINFO | WM_NCACTIVATE
    ) && GetWindowLongW(hw, GWL_STYLE) as u32 & WS_THICKFRAME != 0
    {
        match msg {
            WM_NCCALCSIZE => return 0,
            WM_NCHITTEST => return frame_hit(hw, l) as isize,
            WM_NCACTIVATE => return DefWindowProcW(hw, msg, w, -1),
            WM_GETMINMAXINFO if l != 0 => {
                if let Some(m) = monitor_info(MonitorFromWindow(hw, MONITOR_DEFAULTTONEAREST)) {
                    let info = &mut *(l as *mut MINMAXINFO);
                    let work = m.rcWork;
                    info.ptMaxPosition.x = work.left - m.rcMonitor.left;
                    info.ptMaxPosition.y = work.top - m.rcMonitor.top;
                    info.ptMaxSize.x = work.right - work.left;
                    info.ptMaxSize.y = work.bottom - work.top;
                    let min = normal_bounds(work, 72);
                    info.ptMinTrackSize.x = min.right - min.left;
                    info.ptMinTrackSize.y = min.bottom - min.top;
                    return 0;
                }
            }
            _ => {}
        }
    }
    if msg == WM_ACTIVATEAPP && w == 0 {
        APP.with(|slot| {
            if let Ok(a) = slot.try_borrow() {
                if let Some(app) = a.as_ref() {
                    if app.current.is_some() {
                        PostMessageW(app.layer, WM_CLOSE, 0, 0);
                    }
                }
            }
        });
    }
    if msg == WM_DPICHANGED && l != 0 {
        let suggested = *(l as *const RECT);
        let dpi = (w & 0xffff) as u32;
        let main = APP.with(|slot| {
            let Ok(mut slot) = slot.try_borrow_mut() else {
                return false;
            };
            let Some(app) = slot.as_mut() else {
                return false;
            };
            if hw != app.main {
                return false;
            }
            let Some(info) = monitor_info(MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST))
            else {
                return false;
            };
            let work = info.rcWork;
            let normal = normal_bounds(work, dpi);
            let bounds = if IsZoomed(hw) != 0 { work } else { normal };
            let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
            let x = suggested.left.min(work.right - width).max(work.left);
            let y = suggested.top.min(work.bottom - height).max(work.top);
            SetWindowPos(
                hw,
                null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            redraw(hw);
            true
        });
        if main {
            return 0;
        }
    }
    if msg == WM_SHOWWINDOW || msg == WM_SIZE {
        PostMessageW(hw, WM_APP + 18, 0, 0);
        if msg == WM_SIZE && w != SIZE_MINIMIZED as usize {
            redraw(hw);
        }
    }
    if msg == WM_APP + 18 {
        APP.with(|slot| {
            if let Ok(a) = slot.try_borrow() {
                if let Some(app) = a.as_ref() {
                    if hw == app.main {
                        let _ = app
                            .service
                            .usage
                            .send(app.page == 20 && IsWindowVisible(hw) != 0 && IsIconic(hw) == 0);
                    }
                }
            }
        });
        return 0;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hw, &mut ps);
        APP.with(|slot| {
            if let Ok(mut a) = slot.try_borrow_mut() {
                if let Some(app) = a.as_mut() {
                    let mut r: RECT = zeroed();
                    GetClientRect(hw, &mut r);
                    if r.right <= 0 || r.bottom <= 0 {
                        return;
                    }
                    if hw == app.main {
                        app.fit_viewport(r.right, r.bottom);
                        if app.paint_meters(dc, ps.rcPaint) {
                            return;
                        }
                    } else if let Some(o) = app.current.as_ref().filter(|o| o.scrolling()) {
                        o.paint(dc, app.cfg.zh());
                        return;
                    }
                    if let Ok(buf) = Image::new(r.right, r.bottom) {
                        if hw == app.main {
                            app.draw(buf.dc)
                        } else if let Some(o) = &app.current {
                            o.paint(buf.dc, app.cfg.zh())
                        }
                        BitBlt(dc, 0, 0, buf.w, buf.h, buf.dc, 0, 0, SRCCOPY);
                    }
                }
            }
        });
        EndPaint(hw, &ps);
        return 0;
    }
    if msg == WM_SYSKEYDOWN && w == VK_F4 as usize && l & (1 << 29) != 0 {
        return DefWindowProcW(hw, msg, w, l);
    }
    if matches!(
        msg,
        WM_CLOSE
            | WM_HOTKEY
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_LBUTTONUP
            | MOUSE_LEAVE
            | WM_MOUSEMOVE
            | WM_MOUSEWHEEL
            | WM_TIMER
            | WM_RBUTTONDOWN
            | WM_CAPTURECHANGED
            | WM_DISPLAYCHANGE
            | TRAY
            | DO
            | service::READY
            | setup::DONE
    ) {
        APP.with(|s| {
            if let Ok(mut slot) = s.try_borrow_mut() {
                if let Some(a) = slot.as_mut() {
                    a.event(hw, msg, w, l)
                }
            }
        });
        return 0;
    }
    DefWindowProcW(hw, msg, w, l)
}
unsafe fn desktop(demo: bool) -> Result<(), String> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let class = wide(if demo {
        "Gloside.Demo"
    } else {
        "Gloside.Desktop"
    });
    let title = wide(if demo { "Gloside · Demo" } else { "Gloside" });
    let prev = FindWindowW(class.as_ptr(), title.as_ptr());
    if !prev.is_null() {
        PostMessageW(prev, DO, 11, 0);
        return Ok(());
    }
    let _fonts = fonts::PrivateFonts::load();
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    if RegisterClassW(&wc) == 0 {
        return Err("Window class unavailable".into());
    }
    let work = monitor_info(MonitorFromPoint(
        POINT { x: 0, y: 0 },
        MONITOR_DEFAULTTOPRIMARY,
    ))
    .ok_or("Cannot determine monitor work area")?
    .rcWork;
    let bounds = normal_bounds(work, GetDpiForSystem());
    let scale = fit_scale(bounds.right - bounds.left, bounds.bottom - bounds.top);
    let style = WS_OVERLAPPEDWINDOW;
    let main = CreateWindowExW(
        0,
        class.as_ptr(),
        title.as_ptr(),
        style,
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    let layer = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class.as_ptr(),
        wide("Gloside · Preview").as_ptr(),
        WS_POPUP,
        0,
        0,
        10,
        10,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if main.is_null() || layer.is_null() {
        return Err("Cannot create Gloside windows".into());
    }
    style_frame(main);
    let logo = brand::icon((38. * scale).round() as i32);
    let small = brand::icon(GetSystemMetrics(SM_CXSMICON));
    SendMessageW(main, WM_SETICON, ICON_SMALL as _, small as isize);
    SendMessageW(main, WM_SETICON, ICON_BIG as _, logo as isize);
    let (service, inbox) = Service::start(main as isize);
    let mut cfg = Settings::load();
    if demo {
        cfg.microsoft = false;
    }
    service.cache.set(cfg.cache);
    service.gpu.store(cfg.mt, Ordering::Relaxed);
    service.idle.store(cfg.idle, Ordering::Relaxed);
    if cfg.microsoft {
        service.set_microsoft(true);
    }
    let mut notice = String::new();
    if !demo {
        match glossary::load(cfg.zh()) {
            Ok(book) => service.cache.set_glossary(book),
            Err(message) => notice = message,
        }
        let shared = service.clone();
        if let Err(e) = bridge::listen(shared.cache.clone(), move |lines, en, epoch| {
            shared.browser_at(lines, en, epoch)
        }) {
            notice = e;
        }
        for i in 0..cfg.keys.len() {
            let key = cfg.keys[i];
            if !cfg.bind(main, i, key) {
                notice = t(
                    cfg.zh(),
                    "快捷键冲突，请在「快捷键」页修改标记的组合键",
                    "Change the marked binding under Shortcuts.",
                )
                .into()
            }
        }
    } else {
        cfg.english = false;
        notice = "Demo · Synthetic image only".into()
    }
    let page = if !demo && !cfg.setup_seen {
        setup::PAGE
    } else {
        20
    };
    APP.with(|s| {
        *s.borrow_mut() = Some(App {
            main,
            layer,
            cfg,
            service,
            inbox,
            current: None,
            record: None,
            buttons: Vec::new(),
            focus: if page == setup::PAGE {
                setup::OFFLINE
            } else {
                1
            },
            notice,
            devices: (None, None),
            metrics: Default::default(),
            page,
            hover: None,
            keyboard: false,
            license_page: 0,
            reading_mode: 0,
            slide: 0,
            viewport: (ui::W, ui::H),
            scale,
            demo,
            setup_job: None,
            setup_feedback: None,
        })
    });
    tray(main, NIM_ADD);
    show(main);
    #[cfg(test)]
    if demo {
        integration::window_checks(main, layer);
    }
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    APP.with(|s| {
        s.borrow_mut().take();
    });
    DestroyWindow(layer);
    DestroyWindow(main);
    DestroyIcon(small);
    DestroyIcon(logo);
    Ok(())
}
fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg.starts_with("chrome-extension://") {
        if bridge::host(&arg).is_err() {
            std::process::exit(1)
        }
        return;
    }
    unsafe {
        if let Err(e) = desktop(arg == "--demo") {
            MessageBoxW(
                null_mut(),
                wide(&e).as_ptr(),
                wide("Gloside").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use std::time::Duration;
    #[test]
    fn fit_work_area() {
        for (w, h, dpi) in [
            (800, 600, 120),
            (1024, 720, 144),
            (1920, 1040, 120),
            (3840, 2100, 192),
        ] {
            let work = rect(-w, 48, w, h);
            let r = normal_bounds(work, dpi);
            assert!(r.left >= work.left && r.right <= work.right);
            assert!(r.top >= work.top && r.bottom <= work.bottom);
            assert!((r.left + r.right - work.left - work.right).abs() <= 1);
            assert!((r.top + r.bottom - work.top - work.bottom).abs() <= 1);
        }
    }
    #[test]
    #[ignore = "renders the native desktop offscreen without loading translation models"]
    fn desktop_layout() {
        let _fonts = fonts::PrivateFonts::load();
        unsafe {
            let (service, inbox) = Service::start(0);
            let mut app = App {
                main: null_mut(),
                layer: null_mut(),
                cfg: Settings::from_json(&serde_json::json!({"toEnglish":false})),
                service,
                inbox,
                current: None,
                record: None,
                buttons: vec![],
                focus: 1,
                notice: String::new(),
                devices: (None, None),
                metrics: Default::default(),
                page: 20,
                hover: None,
                keyboard: false,
                license_page: 0,
                reading_mode: 0,
                slide: 0,
                viewport: (ui::W, ui::H),
                scale: 1.,
                demo: true,
                setup_job: None,
                setup_feedback: None,
            };
            let output = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT").map(std::path::PathBuf::from);
            if let Some(dir) = &output {
                std::fs::create_dir_all(dir).unwrap();
            }
            for (w, h) in [
                (ui::W, ui::H),
                (784, 584),
                (1290, 865),
                (1536, 864),
                (1032, 900),
            ] {
                app.fit_viewport(w, h);
                let canvas = Image::new(w, h).unwrap();
                for theme in 0..3 {
                    app.cfg.theme = theme;
                    for lang in [1, 2] {
                        app.cfg.lang = lang;
                        for page in 20..=setup::PAGE {
                            app.page = page;
                            app.cfg.setup_seen = page != setup::PAGE;
                            if page == 22 || page == 20 {
                                app.cfg.microsoft = true;
                                app.draw(canvas.dc);
                                if page == 22 {
                                    for id in [66, 67, 68, 69, chrome_setup::ACTION] {
                                        assert!(app.buttons.iter().any(|b| b.1 == id));
                                    }
                                    assert!(!app.buttons.iter().any(|b| matches!(b.1, 35 | 36)));
                                }
                                if let Some(dir) = &output {
                                    if w == ui::W && h == ui::H {
                                        GdiFlush();
                                        std::fs::write(
                                            dir.join(format!("ms-{theme}-{lang}-{page}.bmp")),
                                            canvas.bmp(),
                                        )
                                        .unwrap();
                                    }
                                }
                                app.cfg.microsoft = false;
                            }
                            app.draw(canvas.dc);
                            if page == 22 {
                                assert!(app.buttons.iter().any(|b| b.1 == chrome_setup::ACTION));
                            }
                            if page == setup::PAGE {
                                for id in [setup::OFFLINE, setup::MICROSOFT, setup::LATER] {
                                    assert!(app.buttons.iter().any(|(_, action)| *action == id));
                                }
                            }
                            let color = ui::palette::PALETTES[theme].frame;
                            for (x, y) in [(w / 2, 0), (w / 2, h - 1), (0, h / 2), (w - 1, h / 2)] {
                                assert_eq!(
                                    GetPixel(canvas.dc, x, y),
                                    color,
                                    "missing outer border at {x},{y}"
                                );
                            }
                            if page == 22 && lang == 1 {
                                let (view, scale) = (app.viewport, app.scale);
                                let sx = |x: i32| {
                                    ((x + (view.0 - ui::W) / 2) as f32 * scale).round() as i32
                                };
                                let sy = |y: i32| {
                                    ((y + (view.1 - ui::H) / 2) as f32 * scale).round() as i32
                                };
                                let p = &ui::palette::PALETTES[theme];
                                assert_eq!(GetPixel(canvas.dc, sx(925), sy(462)), p.primary_text);
                                app.cfg.cache = true;
                                app.draw(canvas.dc);
                                assert_eq!(GetPixel(canvas.dc, sx(949), sy(462)), p.primary_text);
                                assert_eq!(GetPixel(canvas.dc, sx(925), sy(462)), p.main);
                                if let Some(dir) = &output {
                                    if theme == 0 && (w == ui::W || w == 1290) && h <= 865 {
                                        std::fs::write(
                                            dir.join(format!("switch-on-{w}.bmp")),
                                            canvas.bmp(),
                                        )
                                        .unwrap();
                                    }
                                }
                                app.cfg.cache = false;
                                app.draw(canvas.dc);
                            }
                            if let Some(dir) = &output {
                                if w == ui::W && h == ui::H {
                                    GdiFlush();
                                    std::fs::write(
                                        dir.join(format!("ui-{theme}-{lang}-{page}.bmp")),
                                        canvas.bmp(),
                                    )
                                    .unwrap();
                                }
                            }
                            if page == 20 {
                                app.metrics =
                                    ["12.3%", "12345 MiB", "100.0%", "1234 MiB"].map(String::from);
                                assert!(app.paint_meters(canvas.dc, app.meter_bounds()));
                                let partial = canvas.bmp();
                                app.draw(canvas.dc);
                                assert!(
                                    partial == canvas.bmp(),
                                    "meter refresh must match full draw"
                                );
                                app.metrics = Default::default();
                            }
                            for (i, (r, id)) in app.buttons.iter().enumerate() {
                                assert!(
                                    r.left >= 0 && r.top >= 0 && r.right <= w && r.bottom <= h,
                                    "{w}x{h} page {page} button {id} out of bounds"
                                );
                                for (other, j) in &app.buttons[..i] {
                                    assert!(
                                        id != j
                                            && (r.left >= other.right
                                                || r.right <= other.left
                                                || r.top >= other.bottom
                                                || r.bottom <= other.top),
                                        "{w}x{h} page {page} buttons {id} and {j} collide"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn partial_preview_preserves_original_and_clears_failed_results() {
        unsafe {
            let mut o = Overlay::new(sample().unwrap(), true);
            o.selection = Some(rect(20, 18, 720, 330));
            let lines = vec![(
                [16, 12, 165, 40],
                "Open settings".to_string(),
                "打开设置".to_string(),
            )];
            o.finish(Ok(lines.clone()), true);
            o.partial = true;
            assert!(o.view == View::Bilingual && o.translated.is_some());
            o.view = View::Original;
            o.finish(Ok(lines), true);
            assert!(o.view == View::Original && !o.partial);
            o.partial = true;
            o.finish(Err("test failure".into()), true);
            assert!(o.translated.is_none() && o.lines.is_empty() && o.view == View::Original);
        }
    }
    #[test]
    #[ignore = "opens the native demo window on an interactive Windows desktop"]
    fn window_flow() {
        unsafe { desktop(true).unwrap() }
    }
    pub unsafe fn window_checks(main: HWND, layer: HWND) {
        use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
        let seq = GetClipboardSequenceNumber();
        let coords = |x: isize, y: isize| x | (y << 16);
        UpdateWindow(main);
        assert!(IsWindowVisible(main) != 0);
        let click_main = |button: usize| {
            UpdateWindow(main);
            let r = APP.with(|slot| {
                let a = slot.borrow();
                a.as_ref()
                    .unwrap()
                    .buttons
                    .iter()
                    .find(|(_, id)| *id == button)
                    .unwrap()
                    .0
            });
            SendMessageW(
                main,
                WM_LBUTTONDOWN,
                1,
                coords(
                    ((r.left + r.right) / 2) as isize,
                    ((r.top + r.bottom) / 2) as isize,
                ),
            );
        };
        // Exercise navigation and controls without changing saved settings.
        let hit = |x: f32, y: f32| {
            let scale = APP.with(|s| s.borrow().as_ref().unwrap().scale);
            let mut point = POINT {
                x: (x * scale) as i32,
                y: (y * scale) as i32,
            };
            ClientToScreen(main, &mut point);
            SendMessageW(
                main,
                WM_NCHITTEST,
                0,
                coords(point.x as isize & 0xffff, point.y as isize),
            ) as u32
        };
        assert_eq!(hit(480., 40.), HTCAPTION);
        assert_eq!(hit(234., 40.), HTCLIENT);
        assert_eq!(hit(1., 1.), HTTOPLEFT);
        for (theme, mode) in [(1, 1), (2, 2), (0, 0)] {
            click_main(53 + mode);
            click_main(57);
            click_main(50 + theme);
            APP.with(|slot| {
                let state = slot.borrow();
                let app = state.as_ref().unwrap();
                assert_eq!(
                    (app.cfg.theme, app.reading_mode, app.slide),
                    (theme, mode, mode)
                );
            });
        }
        click_main(56);
        APP.with(|slot| assert_eq!(slot.borrow().as_ref().unwrap().slide, 2));
        click_main(58);
        APP.with(|slot| assert_eq!(slot.borrow().as_ref().unwrap().slide, 0));
        click_main(2);
        APP.with(|slot| assert!(slot.borrow().as_ref().unwrap().cfg.english));
        click_main(2);
        click_main(21);
        click_main(14);
        APP.with(|slot| assert_eq!(slot.borrow().as_ref().unwrap().record, Some(2)));
        SendMessageW(main, WM_KEYDOWN, 27, 0);
        click_main(22);
        for id in [32, 33, 36, 31] {
            click_main(id);
        }
        APP.with(|slot| {
            let a = slot.borrow();
            let a = a.as_ref().unwrap();
            assert_eq!(a.page, 22);
            assert_eq!(a.cfg.lang, 1);
            assert!(!a.cfg.ocr && a.cfg.mt && a.record.is_none());
        });
        click_main(23);
        click_main(65);
        APP.with(|slot| assert_eq!(slot.borrow().as_ref().unwrap().license_page, 1));
        click_main(64);
        click_main(22);
        click_main(34);
        click_main(20);
        UpdateWindow(main);
        SendMessageW(main, WM_KEYDOWN, 9, 0);
        APP.with(|slot| assert!(slot.borrow().as_ref().unwrap().keyboard));
        click_main(1);
        assert!(IsWindowVisible(layer) != 0 && IsWindowVisible(main) == 0);
        SendMessageW(layer, WM_LBUTTONDOWN, 1, coords(740, 348));
        SendMessageW(layer, WM_MOUSEMOVE, 1, coords(20, 18));
        SendMessageW(layer, WM_LBUTTONUP, 0, coords(20, 18));
        APP.with(|slot| {
            let a = slot.borrow();
            let r = a
                .as_ref()
                .unwrap()
                .current
                .as_ref()
                .unwrap()
                .selection
                .unwrap();
            assert_eq!([r.left, r.top, r.right, r.bottom], [20, 18, 740, 348]);
        });
        SendMessageW(layer, WM_KEYDOWN, 27, 0);
        assert!(IsWindowVisible(main) == 0 && IsWindowVisible(layer) == 0);
        SendMessageW(main, DO, 11, 0);
        assert!(IsWindowVisible(main) != 0);
        click_main(0);
        assert!(IsWindowVisible(main) == 0 && IsWindowVisible(layer) != 0);
        SendMessageW(layer, WM_KEYDOWN, 27, 0);
        SendMessageW(main, DO, 11, 0);
        let ticket = || {
            APP.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .service
                    .ticket
                    .load(Ordering::SeqCst)
            })
        };
        let before = ticket();
        click_main(13);
        assert!(IsWindowVisible(main) == 0 && IsWindowVisible(layer) != 0);
        SendMessageW(layer, WM_LBUTTONDOWN, 1, coords(20, 18));
        SendMessageW(layer, WM_MOUSEMOVE, 1, coords(740, 348));
        SendMessageW(layer, WM_LBUTTONUP, 0, coords(740, 348));
        assert_eq!(ticket(), before);
        APP.with(|slot| {
            let a = slot.borrow();
            let o = a.as_ref().unwrap().current.as_ref().unwrap();
            assert!(o.waiting && o.ticket == 0 && o.lines.is_empty() && o.view == View::Original);
        });
        let click_tool = |action| {
            let r = APP.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .current
                    .as_ref()
                    .unwrap()
                    .buttons()
                    .into_iter()
                    .find(|(_, a)| *a == action)
                    .unwrap()
                    .0
            });
            SendMessageW(
                layer,
                WM_LBUTTONDOWN,
                1,
                coords(
                    ((r.left + r.right) / 2) as isize,
                    ((r.top + r.bottom) / 2) as isize,
                ),
            );
        };
        click_tool(Action::Translate);
        let started = ticket();
        assert_ne!(before, started);
        SendMessageW(layer, WM_KEYDOWN, 84, 0);
        assert_eq!(ticket(), started);
        let until = std::time::Instant::now() + Duration::from_secs(90);
        let mut msg: MSG = zeroed();
        loop {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if APP.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .current
                    .as_ref()
                    .is_some_and(|o| o.lines.len() == 5)
            }) {
                break;
            }
            assert!(std::time::Instant::now() < until, "Preview timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
        click_tool(Action::CopyText);
        APP.with(|slot| {
            let a = slot.borrow();
            let o = a.as_ref().unwrap().current.as_ref().unwrap();
            assert!(o.copy_choices);
            assert!(o
                .copy_content(Action::CopySource)
                .unwrap()
                .contains("Open settings"));
            assert_eq!(
                o.copy_content(Action::CopyTranslation)
                    .unwrap()
                    .lines()
                    .count(),
                5
            );
        });
        click_tool(Action::Back);
        assert_eq!(ticket(), started);
        click_tool(Action::Panel);
        UpdateWindow(layer);
        let row = APP.with(|slot| {
            slot.borrow()
                .as_ref()
                .unwrap()
                .current
                .as_ref()
                .unwrap()
                .first_text_row()
        });
        let y = (row.top + 2) as isize;
        SendMessageW(layer, WM_LBUTTONDOWN, 1, coords(row.left as isize, y));
        SendMessageW(layer, WM_MOUSEMOVE, 1, coords((row.right - 1) as isize, y));
        SendMessageW(layer, WM_LBUTTONUP, 0, coords((row.right - 1) as isize, y));
        APP.with(|slot| {
            let a = slot.borrow();
            let o = a.as_ref().unwrap().current.as_ref().unwrap();
            let copied = o.selected_text().unwrap();
            assert!(!copied.is_empty() && o.lines[0].1.starts_with(&copied));
            assert!(!o.dragging_text());
        });
        assert_ne!(GetCapture(), layer);
        click_tool(Action::Panel);
        click_tool(Action::View(View::Long));
        APP.with(|slot| {
            let a = slot.borrow();
            let o = a.as_ref().unwrap().current.as_ref().unwrap();
            let original = o.screen.crop(o.selection.unwrap()).unwrap();
            let long = o.active_image().unwrap();
            assert_eq!(o.view, View::Long);
            assert!(!o.panel_visible() && long.h > original.h);
            let x = (long.w - original.w) / 2;
            assert_eq!(
                long.crop(rect(x, 0, original.w, original.h)).unwrap().bmp(),
                original.bmp()
            );
        });
        click_tool(Action::View(View::Replacement));
        APP.with(|slot| {
            let a = slot.borrow();
            let o = a.as_ref().unwrap().current.as_ref().unwrap();
            assert_eq!(o.view, View::Replacement);
            let original = o.screen.crop(o.selection.unwrap()).unwrap();
            let replaced = o.active_image().unwrap();
            assert_eq!((original.w, original.h), (replaced.w, replaced.h));
            assert_ne!(original.bmp(), replaced.bmp());
        });
        // Reverse an English-only selection, then recover from the empty
        // result without recapturing the desktop or changing preferences.
        for reverse in [true, false] {
            let chip = APP.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .current
                    .as_ref()
                    .unwrap()
                    .direction_rect()
            });
            SendMessageW(
                layer,
                WM_LBUTTONDOWN,
                1,
                coords(
                    ((chip.left + chip.right) / 2) as isize,
                    ((chip.top + chip.bottom) / 2) as isize,
                ),
            );
            APP.with(|slot| {
                let app = slot.borrow();
                let app = app.as_ref().unwrap();
                let o = app.current.as_ref().unwrap();
                assert!(!app.cfg.english && o.to_english == reverse);
                assert!(o.active_image().is_none() && o.replacement.is_none());
                assert!(!o.can_reverse());
            });
            loop {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if APP.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .unwrap()
                        .current
                        .as_ref()
                        .unwrap()
                        .can_reverse()
                }) {
                    break;
                }
                assert!(std::time::Instant::now() < until, "Reverse timed out");
                std::thread::sleep(Duration::from_millis(20));
            }
            APP.with(|slot| {
                let app = slot.borrow();
                let o = app.as_ref().unwrap().current.as_ref().unwrap();
                assert_eq!(o.lines.len(), if reverse { 0 } else { 5 });
                if !reverse {
                    assert_eq!(o.view, View::Replacement);
                }
            });
        }
        let started = ticket();
        SendMessageW(layer, WM_KEYDOWN, 50, 0);
        assert_eq!(ticket(), started);
        SendMessageW(layer, WM_KEYDOWN, 9, 0);
        APP.with(|slot| {
            assert!(
                slot.borrow()
                    .as_ref()
                    .unwrap()
                    .current
                    .as_ref()
                    .unwrap()
                    .view
                    == View::Original
            )
        });
        SendMessageW(layer, WM_KEYDOWN, 27, 0);
        assert_eq!(seq, GetClipboardSequenceNumber());
        assert!(IsWindowVisible(main) == 0 && IsWindowVisible(layer) == 0);
        SendMessageW(main, DO, 11, 0);
        assert!(IsWindowVisible(main) != 0);
        SendMessageW(main, DO, 10, 0);
    }
    #[test]
    #[ignore = "requires staged OCR worker and models"]
    fn screenshot_text_uses_only_local_ocr() {
        unsafe {
            let _fonts = fonts::PrivateFonts::load();
            let (service, inbox) = Service::start(0);
            service.cache.set_microsoft(true);
            let mut cfg = Settings::load();
            cfg.microsoft = true;
            let mut o = Overlay::new(sample().unwrap(), true);
            o.manual = true;
            o.select(rect(20, 18, 720, 330), &service, &cfg);
            let (r, _) = o
                .buttons()
                .into_iter()
                .find(|(_, a)| *a == Action::CopyText)
                .unwrap();
            assert_eq!(o.hit_test(r.left + 5, r.top + 5), Some(Action::CopyText));
            o.extract_text(&service, &cfg);
            let id = o.ticket;
            o.extract_text(&service, &cfg);
            assert!(o.extracting && id == o.ticket);
            let timeout = Duration::from_secs(50);
            let Update::Extracted(ticket, answer) = inbox.recv_timeout(timeout).unwrap() else {
                panic!("missing OCR")
            };
            assert_eq!(ticket, id);
            assert_eq!(answer.unwrap(),"Open settings\r\nCheck for updates\r\nSave changes\r\nNetwork status\r\nPrivacy options");
            assert!(matches!(
                inbox.recv_timeout(timeout),
                Ok(Update::Devices(Some(_), None))
            ));
        }
    }
    #[test]
    #[ignore = "requires staged models and the OCR worker next to the test binary"]
    fn synthetic_preview() {
        let _fonts = fonts::PrivateFonts::load();
        unsafe {
            let mut cfg = Settings::load();
            cfg.lang = 1;
            cfg.english = false;
            cfg.ocr = true;
            cfg.mt = true;
            let (service, inbox) = Service::start(0);
            service.idle.store(2, Ordering::Relaxed);
            let mut o = Overlay::new(sample().unwrap(), true);
            o.submit(rect(20, 18, 720, 330), &service, &cfg);
            let timeout = Duration::from_secs(120);
            let Update::Done(id, r, _) = inbox.recv_timeout(timeout).unwrap() else {
                panic!("missing response")
            };
            assert_eq!(id, o.ticket);
            let lines = r.unwrap();
            assert_eq!(lines.len(), 5);
            assert_eq!(lines[0].1, "Open settings");
            assert!(lines
                .iter()
                .all(|(_, _, tr)| tr.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))));
            o.finish(Ok(lines), true);
            assert_eq!(o.omitted, 0);
            let Update::Devices(a, b) = inbox.recv_timeout(timeout).unwrap() else {
                panic!()
            };
            assert!(a.is_some() && b.is_some());
            let reply = bridge::test_with_model(service.clone());
            assert!(reply[0].to_lowercase().contains("setting"));
            let _ = inbox.recv_timeout(timeout).unwrap();
            assert!(matches!(
                inbox.recv_timeout(Duration::from_secs(6)),
                Ok(Update::Devices(None, None))
            ));
            let mut app = App {
                main: null_mut(),
                layer: null_mut(),
                cfg,
                service,
                inbox,
                current: None,
                record: None,
                buttons: vec![],
                focus: 1,
                notice: String::new(),
                devices: (a, b),
                metrics: Default::default(),
                page: 20,
                hover: None,
                keyboard: false,
                license_page: 0,
                reading_mode: 0,
                slide: 0,
                viewport: (ui::W, ui::H),
                scale: 1.,
                demo: true,
                setup_job: None,
                setup_feedback: None,
            };
            let buf = Image::new(ui::W, ui::H).unwrap();
            app.draw(buf.dc);
            for id in [
                0, 1, 2, 13, 21, 22, 50, 51, 52, 53, 54, 55, 56, 57, 61, 62, 63,
            ] {
                assert!(app.buttons.iter().any(|(_, action)| *action == id));
            }
            for scale in [0.8, 1., 1.25, 1.5, 2.] {
                app.scale = scale;
                let bounds = scaled(rect(0, 0, ui::W, ui::H), scale);
                let canvas = Image::new(bounds.right, bounds.bottom).unwrap();
                for page in 20..=23 {
                    app.page = page;
                    app.draw(canvas.dc);
                    for (i, (r, id)) in app.buttons.iter().enumerate() {
                        assert!(
                            r.left >= 0
                                && r.top >= 0
                                && r.right <= canvas.w
                                && r.bottom <= canvas.h
                        );
                        assert!(app.buttons[..i].iter().all(|(other, j)| id != j
                            && (r.left >= other.right
                                || r.right <= other.left
                                || r.top >= other.bottom
                                || r.bottom <= other.top)));
                    }
                }
            }
            app.page = 20;
            app.scale = 1.;
            app.draw(buf.dc);
            let frame = Image::new(850, 530).unwrap();
            o.paint(frame.dc, true);
            if let Some(dir) = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT") {
                let d = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&d).unwrap();
                let now = std::time::Instant::now();
                for _ in 0..30 {
                    app.draw(buf.dc);
                    GdiFlush();
                }
                eprintln!(
                    "draw ms {:.3}, {} {}",
                    now.elapsed().as_secs_f64() * 1000. / 30.,
                    fonts::label_face(buf.dc, false, true).name,
                    fonts::label_face(buf.dc, true, true).name
                );
                std::fs::write(d.join("settings.bmp"), buf.bmp()).unwrap();
                std::fs::write(d.join("preview.bmp"), frame.bmp()).unwrap();
                for lang in [1, 2] {
                    app.cfg.lang = lang;
                    for page in 20..=23 {
                        app.page = page;
                        app.draw(buf.dc);
                        std::fs::write(d.join(format!("ui-{lang}-{page}.bmp")), buf.bmp()).unwrap();
                    }
                }
                app.cfg.lang = 1;
                app.page = 20;
                app.scale = 1.5;
                let high = Image::new(ui::W * 3 / 2, ui::H * 3 / 2).unwrap();
                app.draw(high.dc);
                std::fs::write(d.join("ui-high.bmp"), high.bmp()).unwrap();
            }
        }
    }
}
