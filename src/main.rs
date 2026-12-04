#![windows_subsystem = "windows"]
#![cfg(windows)]
mod bitmap;
mod bridge;
mod cache;
mod engine;
mod filter;
mod monitor;
mod overlay;
mod paragraph;
mod reading;
mod replacement;
mod service;
mod settings;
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
const BLUE: u32 = 0x00cc5a15;
const INK: u32 = 0x00432b17;
const MUTED: u32 = 0x00765d48;
const BG: u32 = 0x00fcf8f4;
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
    metrics: String,
    scale: f32,
    demo: bool,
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
    ShowWindow(hw, SW_SHOWNORMAL);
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
    unsafe fn draw(&mut self, dc: HDC) {
        let zh = self.cfg.zh();
        let scale = self.scale;
        let boxat = |x, y, w, h| scaled(rect(x, y, w, h), scale);
        let txt = |x, y, w, h, s: &str, size: i32, color, bold| {
            label(
                dc,
                boxat(x, y, w, h),
                s,
                (size as f32 * scale).round() as i32,
                color,
                bold,
            )
        };
        fill(dc, boxat(0, 0, 660, 698), BG);
        fill(dc, boxat(0, 0, 660, 80), 0xffffff);
        fill(dc, boxat(26, 20, 40, 40), BLUE);
        txt(35, 18, 30, 42, "G", 27, 0xffffff, true);
        txt(78, 12, 210, 34, "Gloside", 23, INK, true);
        txt(
            79,
            44,
            325,
            23,
            t(
                zh,
                "本机离线翻译   /   开发预览",
                "Local translation   /   Developer preview",
            ),
            13,
            MUTED,
            false,
        );
        let home = engine::home();
        let ready = home.join("models/Hy-MT2-1.8B-Q4_K_M.gguf").is_file()
            && home.join("ocr/onnxruntime.dll").is_file();
        txt(
            463,
            22,
            178,
            36,
            if ready {
                t(zh, "●   本地模型已安装", "●   Models installed")
            } else {
                t(zh, "缺少本地模型", "Models required")
            },
            14,
            if ready { 0x00677710 } else { 0x003665aa },
            true,
        );
        self.buttons.clear();
        let mut button = |id: usize, x, y, w, h, title: &str, primary: bool| {
            let r = boxat(x, y, w, h);
            let focus = self.focus == id;
            fill(dc, r, if focus { 0x00e39952 } else { 0x00ebe1d5 });
            fill(
                dc,
                boxat(x + 2, y + 2, w - 4, h - 4),
                if primary { BLUE } else { 0xffffff },
            );
            txt(
                x + 12,
                y,
                w - 20,
                h,
                title,
                15,
                if primary { 0xffffff } else { INK },
                true,
            );
            self.buttons.push((r, id));
        };
        button(
            0,
            26,
            96,
            194,
            52,
            t(zh, "全屏翻译", "Translate screen"),
            true,
        );
        button(
            1,
            232,
            96,
            194,
            52,
            t(zh, "框选翻译", "Translate region"),
            false,
        );
        button(
            13,
            438,
            96,
            196,
            52,
            t(zh, "截图后手动翻译", "Capture first"),
            false,
        );
        let titles = [
            t(zh, "翻译方向", "Translation direction"),
            t(zh, "界面语言", "Interface language"),
            t(zh, "文字识别设备", "OCR device"),
            t(zh, "离线翻译设备", "Translation device"),
            t(zh, "空闲后释放模型", "Unload after idle"),
            t(zh, "全屏快捷键", "Screen shortcut"),
            t(zh, "框选快捷键", "Region shortcut"),
            t(zh, "截图快捷键 · 手动翻译", "Capture first shortcut"),
        ];
        let gpu = |g| {
            if g {
                t(zh, "GPU 优先", "Prefer GPU")
            } else {
                "CPU"
            }
        };
        let bind = |i: usize| {
            if self.record == Some(i) {
                t(zh, "请按新组合键…", "Press a shortcut…").to_string()
            } else {
                format!(
                    "{}{}",
                    self.cfg.keys[i].name(),
                    if !self.demo && self.cfg.ids[i] == 0 {
                        "  !"
                    } else {
                        ""
                    }
                )
            }
        };
        let opts = [
            if self.cfg.english {
                "简体中文  →  English"
            } else {
                "English  →  简体中文"
            }
            .to_string(),
            [
                t(zh, "跟随 Windows", "Follow Windows"),
                "简体中文",
                "English",
            ][self.cfg.lang]
                .to_string(),
            gpu(self.cfg.ocr).into(),
            gpu(self.cfg.mt).into(),
            if self.cfg.idle == 0 {
                t(zh, "保持载入", "Keep loaded").to_string()
            } else {
                format!("{} s", self.cfg.idle)
            },
            bind(0),
            bind(1),
            bind(2),
        ];
        for i in 0..8 {
            let y = 159 + i as i32 * 39;
            txt(29, y, 272, 36, titles[i], 15, INK, false);
            button(
                if i == 7 { 14 } else { i + 2 },
                335,
                y,
                299,
                34,
                &opts[i],
                false,
            );
        }
        txt(
            29,
            472,
            270,
            36,
            t(zh, "翻译缓存", "Translation cache"),
            15,
            INK,
            false,
        );
        button(
            12,
            335,
            472,
            299,
            36,
            match (zh, self.cfg.cache) {
                (true, false) => "关闭",
                (true, true) => "开启",
                (false, false) => "Off",
                (false, true) => "On",
            },
            self.cfg.cache,
        );
        txt(
            29,
            509,
            612,
            27,
            t(
                zh,
                "开启后，原文和译文暂存在本机内存中以加快重复翻译。关闭或退出时清空。",
                "Reuses text and translations in memory. Turning this off or quitting clears them.",
            ),
            13,
            MUTED,
            false,
        );
        txt(29, 537, 605, 30, &self.metrics, 14, INK, true);
        let dev = |x| match x {
            Some(true) => "GPU",
            Some(false) => "CPU",
            None => "–",
        };
        txt(
            28,
            575,
            395,
            28,
            &format!(
                "OCR  {}    /    {}  {}     ·    {}",
                dev(self.devices.0),
                t(zh, "翻译", "MT"),
                dev(self.devices.1),
                t(zh, "实际设备", "Active devices")
            ),
            14,
            MUTED,
            false,
        );
        button(
            9,
            441,
            571,
            193,
            36,
            t(zh, "立即释放", "Unload models"),
            false,
        );
        let msg = if !self.notice.is_empty() {
            self.notice.as_str()
        } else if (self.cfg.ocr && self.devices.0 == Some(false))
            || (self.cfg.mt && self.devices.1 == Some(false))
        {
            t(
                zh,
                "正在使用 CPU 回退。后续任务自动重试 GPU，立即释放可重置等待。",
                "CPU fallback. Future jobs retry GPU automatically. Unload to retry sooner.",
            )
        } else if !ready {
            t(
                zh,
                "请按 docs/engine.md 配置模型。",
                "See docs/engine.md for setup.",
            )
        } else {
            t(
                zh,
                "点击选项切换设置。按 Esc 退出翻译，按住空格查看原图。",
                "Click to change options. Esc closes the overlay. Hold Space to peek. ",
            )
        };
        txt(28, 612, 610, 28, msg, 14, INK, false);
        txt(
            28,
            647,
            375,
            30,
            t(
                zh,
                "关闭窗口后仍可从系统托盘使用",
                "Closing hides this window in the tray.",
            ),
            13,
            MUTED,
            false,
        );
        button(
            10,
            441,
            643,
            193,
            36,
            t(zh, "退出 Gloside", "Quit Gloside"),
            false,
        );
    }
    unsafe fn finish(&mut self) {
        self.service.cancel();
        self.current = None;
        ReleaseCapture();
        ShowWindow(self.layer, SW_HIDE);
        // Stay in the tray after closing the preview. Only an explicit user action reopens settings.
    }
    unsafe fn begin(&mut self, area: bool, manual: bool) {
        if self.current.is_some() {
            self.finish();
            return;
        }
        self.record = None;
        // Suppress the hide animation before taking a snapshot. DwmFlush alone
        // can return while an animation still shows the old window.
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const i32, size: u32) -> i32;
        }
        const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
        DwmSetWindowAttribute(self.main, DWMWA_TRANSITIONS_FORCEDISABLED, &1, 4);
        ShowWindow(self.main, SW_HIDE);
        let mut r = overlay::monitor();
        let screen = if self.demo {
            r = rect(r.left + 24, r.top + 24, 850, 530);
            sample()
        } else {
            // Wait until DWM has composed the hidden settings window.
            #[link(name = "dwmapi")]
            extern "system" {
                fn DwmFlush() -> i32;
            }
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
    unsafe fn action(&mut self, id: usize) {
        self.notice.clear();
        self.record = None;
        match id {
            0 | 1 | 13 => {
                self.begin(id != 0, id == 13);
                return;
            }
            12 => self.cfg.cache = !self.cfg.cache,
            2 => self.cfg.english = !self.cfg.english,
            3 => self.cfg.lang = (self.cfg.lang + 1) % 3,
            4 => self.cfg.ocr = !self.cfg.ocr,
            5 => self.cfg.mt = !self.cfg.mt,
            6 => {
                self.cfg.idle = match self.cfg.idle {
                    15 => 60,
                    60 => 180,
                    180 => 0,
                    _ => 15,
                };
                let _ = self.service.tx.try_send(service::Work::Release);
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
                show(self.main);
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
        match action {
            Action::Translate if state.waiting => {
                if let Some(r) = state.selection {
                    state.submit(r, &self.service, &self.cfg);
                }
            }
            Action::View(v) => state.choose(v, zh),
            Action::Panel if state.translated.is_some() => {
                state.panel = !state.panel;
                if state.panel {
                    state.view = View::Bilingual;
                }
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
        if self.current.is_some() {
            match code {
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
                13 | 32 => self.action(self.focus),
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
            service::READY => {
                while let Ok(u) = self.inbox.try_recv() {
                    match u {
                        Update::Partial(id, lines, total, sources) => {
                            if let Some(o) = self.current.as_mut().filter(|o| o.ticket == id) {
                                let zh = self.cfg.zh();
                                let n = lines.len();
                                o.sources = sources;
                                o.finish(Ok(lines), zh);
                                o.partial = true;
                                o.status =
                                    format!("{}  {n}/{total}", t(zh, "正在翻译", "Translating"));
                                redraw(self.layer)
                            }
                        }
                        Update::Done(id, r, timing) => {
                            if let Some(o) = &mut self.current {
                                if o.ticket == id {
                                    o.sources = timing.sources;
                                    o.finish(r, self.cfg.zh());
                                    if o.translated.is_some() {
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
                            self.metrics = s;
                            redraw(self.main)
                        }
                        Update::Devices(a, b) => {
                            self.devices = (a, b);
                            redraw(self.main)
                        }
                    }
                }
            }
            DO => self.action(w),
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
            WM_LBUTTONDOWN if hw == self.main => {
                if let Some((_, id)) = self.buttons.iter().copied().find(|(r, _)| inside(*r, x, y))
                {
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
                    } else if let Some((_, action)) =
                        state.buttons().into_iter().find(|(r, _)| inside(*r, x, y))
                    {
                        self.preview_action(action)
                    }
                }
            }
            WM_MOUSEMOVE if hw == self.layer => {
                if let Some(state) = &mut self.current {
                    if state.anchor.is_some() {
                        state.cursor = (x, y);
                        redraw(hw)
                    }
                }
            }
            WM_LBUTTONUP if hw == self.layer => {
                if let Some(o) = &mut self.current {
                    if let Some(a) = o.anchor.take() {
                        ReleaseCapture();
                        let r = overlay::pick(a, (x, y), o.screen.w, o.screen.h);
                        if r.right - r.left >= 4 && r.bottom - r.top >= 4 {
                            o.select(r, &self.service, &self.cfg)
                        }
                        redraw(hw)
                    }
                }
            }
            WM_MOUSEWHEEL => {
                if let Some(o) = &mut self.current {
                    if o.panel {
                        o.offset = if (w >> 16) as i16 > 0 {
                            o.offset.saturating_sub(1)
                        } else {
                            (o.offset + 1).min(o.lines.len().saturating_sub(1))
                        };
                        redraw(self.layer)
                    }
                }
            }
            WM_RBUTTONDOWN if hw == self.layer => self.finish(),
            WM_DISPLAYCHANGE if self.current.is_some() => self.finish(),
            TRAY if l as u32 == WM_LBUTTONUP => self.action(11),
            TRAY if l as u32 == WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                let zh = self.cfg.zh();
                for (id, s) in [
                    (12, t(zh, "打开设置", "Settings")),
                    (1, t(zh, "全屏翻译", "Translate screen")),
                    (2, t(zh, "框选翻译", "Translate region")),
                    (14, t(zh, "截图后手动翻译", "Capture first")),
                    (10, t(zh, "立即释放", "Unload models")),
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
            INK,
            false,
        );
    }
    Ok(im)
}
unsafe extern "system" fn proc(hw: HWND, msg: u32, w: usize, l: isize) -> isize {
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
    if msg == WM_SHOWWINDOW || msg == WM_SIZE {
        PostMessageW(hw, WM_APP + 18, 0, 0);
    }
    if msg == WM_APP + 18 {
        APP.with(|slot| {
            if let Ok(a) = slot.try_borrow() {
                if let Some(app) = a.as_ref() {
                    if hw == app.main {
                        let _ = app
                            .service
                            .usage
                            .send(IsWindowVisible(hw) != 0 && IsIconic(hw) == 0);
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
            | WM_LBUTTONUP
            | WM_MOUSEMOVE
            | WM_MOUSEWHEEL
            | WM_RBUTTONDOWN
            | WM_DISPLAYCHANGE
            | TRAY
            | DO
            | service::READY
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
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    if RegisterClassW(&wc) == 0 {
        return Err("Window class unavailable".into());
    }
    let scale = (GetDpiForSystem() as f32 / 96.)
        .min((GetSystemMetrics(SM_CYSCREEN) - 95) as f32 / 698.)
        .clamp(0.8, 3.0);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut bounds = scaled(rect(0, 0, 660, 698), scale);
    AdjustWindowRectExForDpi(&mut bounds, style, 0, 0, GetDpiForSystem());
    let main = CreateWindowExW(
        0,
        class.as_ptr(),
        title.as_ptr(),
        style,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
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
    let (service, inbox) = Service::start(main as isize);
    let mut cfg = Settings::load();
    let mut notice = String::new();
    if !demo {
        let shared = service.clone();
        if let Err(e) = bridge::listen(move |lines, en| shared.browser(lines, en)) {
            notice = e;
        }
        for i in 0..cfg.keys.len() {
            let key = cfg.keys[i];
            if !cfg.bind(main, i, key) {
                notice = t(
                    cfg.zh(),
                    "快捷键冲突，请点击带 ! 的快捷键更换",
                    "Choose a new shortcut for entries marked !",
                )
                .into()
            }
        }
    } else {
        cfg.english = false;
        notice = "Demo · Synthetic image only".into()
    }
    service.gpu.store(cfg.mt, Ordering::Relaxed);
    service.cache.set(cfg.cache);
    service.idle.store(cfg.idle, Ordering::Relaxed);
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
            focus: 0,
            notice,
            devices: (None, None),
            metrics: String::new(),
            scale,
            demo,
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
        let click_translate = |button: usize| {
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
        click_translate(1);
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
        click_translate(0);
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
        click_translate(13);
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
    #[ignore = "requires staged models and the OCR worker next to the test binary"]
    fn synthetic_preview() {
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
                focus: 0,
                notice: String::new(),
                devices: (a, b),
                metrics: String::new(),
                scale: 1.,
                demo: true,
            };
            let buf = Image::new(660, 698).unwrap();
            app.draw(buf.dc);
            assert_eq!(app.buttons.len(), 14);
            let frame = Image::new(850, 530).unwrap();
            o.paint(frame.dc, true);
            if let Some(dir) = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT") {
                let d = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("settings.bmp"), buf.bmp()).unwrap();
                std::fs::write(d.join("preview.bmp"), frame.bmp()).unwrap();
            }
        }
    }
}
