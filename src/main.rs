#![windows_subsystem = "windows"]
#![cfg(windows)]
mod bitmap;
mod brand;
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
    logo: HICON,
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
            20..=22 => {
                self.page = id;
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
                self.page = 20;
                self.focus = 1;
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
                    } else if let Some((_, action)) =
                        state.buttons().into_iter().find(|(r, _)| inside(*r, x, y))
                    {
                        self.preview_action(action)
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
                        let hover = state
                            .buttons()
                            .into_iter()
                            .find(|(r, _)| inside(*r, x, y))
                            .map(|x| x.1);
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if hover.is_some() { IDC_HAND } else { IDC_ARROW },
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
            let mut info: MONITORINFO = zeroed();
            info.cbSize = std::mem::size_of_val(&info) as u32;
            if GetMonitorInfoW(
                MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) == 0
            {
                return false;
            }
            let work = info.rcWork;
            let mut frame = rect(0, 0, 0, 0);
            let style = GetWindowLongW(hw, GWL_STYLE) as u32;
            AdjustWindowRectExForDpi(&mut frame, style, 0, 0, dpi);
            let extra_w = frame.right - frame.left;
            let extra_h = frame.bottom - frame.top;
            app.scale = (dpi as f32 / 96.)
                .min((work.right - work.left - extra_w) as f32 / ui::W as f32)
                .min((work.bottom - work.top - extra_h) as f32 / ui::H as f32)
                .clamp(0.65, 3.);
            let client = scaled(rect(0, 0, ui::W, ui::H), app.scale);
            let (width, height) = (client.right + extra_w, client.bottom + extra_h);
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
            | MOUSE_LEAVE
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
        .min((GetSystemMetrics(SM_CYSCREEN) - 95) as f32 / ui::H as f32)
        .min((GetSystemMetrics(SM_CXSCREEN) - 32) as f32 / ui::W as f32)
        .clamp(0.65, 3.0);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut bounds = scaled(rect(0, 0, ui::W, ui::H), scale);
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
    let logo = brand::icon((38. * scale).round() as i32);
    let small = brand::icon(GetSystemMetrics(SM_CXSMICON));
    SendMessageW(main, WM_SETICON, ICON_SMALL as _, small as isize);
    SendMessageW(main, WM_SETICON, ICON_BIG as _, logo as isize);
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
            focus: 1,
            notice,
            devices: (None, None),
            metrics: Default::default(),
            page: 20,
            hover: None,
            keyboard: false,
            logo,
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
            let logo = brand::icon(38);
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
                logo,
                scale: 1.,
                demo: true,
            };
            let buf = Image::new(ui::W, ui::H).unwrap();
            app.draw(buf.dc);
            assert_eq!(app.buttons.len(), 9);
            for scale in [0.8, 1., 1.25, 1.5, 2.] {
                app.scale = scale;
                let bounds = scaled(rect(0, 0, ui::W, ui::H), scale);
                let canvas = Image::new(bounds.right, bounds.bottom).unwrap();
                for page in 20..=22 {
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
                std::fs::write(d.join("settings.bmp"), buf.bmp()).unwrap();
                std::fs::write(d.join("preview.bmp"), frame.bmp()).unwrap();
                for lang in [1, 2] {
                    app.cfg.lang = lang;
                    for page in 20..=22 {
                        app.page = page;
                        app.draw(buf.dc);
                        std::fs::write(d.join(format!("ui-{lang}-{page}.bmp")), buf.bmp()).unwrap();
                    }
                }
                app.cfg.lang = 1;
                app.page = 20;
                app.scale = 1.5;
                app.logo = brand::icon(57);
                let high = Image::new(ui::W * 3 / 2, ui::H * 3 / 2).unwrap();
                app.draw(high.dc);
                std::fs::write(d.join("ui-high.bmp"), high.bmp()).unwrap();
                DestroyIcon(app.logo);
            }
            DestroyIcon(logo);
        }
    }
}
