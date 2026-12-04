//! Native desktop layout. All geometry is in device-independent pixels.
use crate::{bitmap::*, scaled, t, App};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub const W: i32 = 844;
pub const H: i32 = 610;
use crate::theme::{glyph, rgb, round, type_line};
const INK: u32 = rgb(0x17243a);
const MUTED: u32 = rgb(0x54677e);
const BLUE: u32 = rgb(0x2858db);
const PALE: u32 = rgb(0xeaf0ff);
const EDGE: u32 = rgb(0xdce4ef);
const SURFACE: u32 = rgb(0xf5f8fd);
const WHITE: u32 = 0xffffff;
const ALERT: u32 = rgb(0x9c470a);
struct Canvas {
    dc: HDC,
    s: f32,
    hover: Option<usize>,
    focus: Option<usize>,
    hits: Vec<(RECT, usize)>,
}
impl Canvas {
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.s).round() as i32
    }
    fn at(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        scaled(rect(x, y, w, h), self.s)
    }
    fn box_at(&self, x: i32, y: i32, w: i32, h: i32, r: i32, bg: u32, edge: u32) {
        unsafe {
            let area = self.at(x, y, w, h);
            if r > 0 {
                round(self.dc, area, self.px(r), bg, edge)
            } else {
                fill(self.dc, area, bg)
            }
        }
    }
    fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: &str,
        px: i32,
        c: u32,
        bold: bool,
        align: u32,
    ) {
        let face = if s.chars().any(|c| ('一'..='鿿').contains(&c)) {
            "Microsoft YaHei UI"
        } else {
            "Segoe UI"
        };
        unsafe {
            type_line(
                self.dc,
                self.at(x, y, w, h),
                s,
                self.px(px),
                c,
                if bold { 600 } else { 400 },
                align,
                face,
            )
        }
    }
    fn icon(&self, x: i32, y: i32, side: i32, code: u32, px: i32, color: u32) {
        unsafe { glyph(self.dc, self.at(x, y, side, side), code, self.px(px), color) }
    }
    fn hit(&mut self, id: usize, x: i32, y: i32, w: i32, h: i32) {
        self.hits.push((self.at(x, y, w, h), id));
    }
    fn hot(&self, id: usize) -> bool {
        self.hover == Some(id)
    }
    fn focus_ring(&self) {
        if let Some((r, _)) = self.hits.iter().find(|(_, id)| Some(*id) == self.focus) {
            unsafe {
                let brush = GetStockObject(NULL_BRUSH);
                let prev = SelectObject(self.dc, brush);
                let pen = CreatePen(PS_SOLID, self.px(2), BLUE);
                let p = SelectObject(self.dc, pen);
                let gap = self.px(3);
                let d = self.px(17);
                RoundRect(
                    self.dc,
                    r.left - gap,
                    r.top - gap,
                    r.right + gap,
                    r.bottom + gap,
                    d,
                    d,
                );
                SelectObject(self.dc, p);
                DeleteObject(pen);
                SelectObject(self.dc, prev);
            }
        }
    }
    fn segments(&mut self, y: i32, first: usize, selected: usize, labels: &[&str]) {
        let x = 462;
        let width = 346;
        self.box_at(x, y, width, 42, 10, SURFACE, EDGE);
        for (i, title) in labels.iter().enumerate() {
            let l = x + 3 + (width - 6) * i as i32 / labels.len() as i32;
            let w = x + 3 + (width - 6) * (i + 1) as i32 / labels.len() as i32 - l;
            let id = first + i;
            let active = i == selected;
            self.hit(id, l, y + 3, w, 36);
            if active || self.hot(id) {
                self.box_at(
                    l,
                    y + 3,
                    w,
                    36,
                    8,
                    if active { WHITE } else { PALE },
                    if active { rgb(0xc5d4ee) } else { PALE },
                );
            }
            self.text(
                l,
                y + 3,
                w,
                36,
                title,
                14,
                if active { BLUE } else { MUTED },
                active,
                DT_CENTER,
            );
        }
    }
    fn keycaps(&self, right: i32, y: i32, s: &str, primary: bool) {
        let mut x = right;
        let keys: Vec<_> = s.split(" + ").collect();
        for key in keys.iter().rev() {
            let w = match *key {
                "Ctrl" | "Win" => 44,
                "Shift" => 49,
                "Alt" => 37,
                _ if key.len() >= 3 => 40,
                _ => 33,
            };
            x -= w;
            self.box_at(
                x,
                y,
                w,
                28,
                6,
                if primary { rgb(0x416ce2) } else { SURFACE },
                if primary { rgb(0x7998f4) } else { EDGE },
            );
            self.text(
                x,
                y,
                w,
                28,
                key,
                13,
                if primary { WHITE } else { rgb(0x364862) },
                true,
                DT_CENTER,
            );
            x -= 5;
        }
    }
}
impl App {
    pub(super) unsafe fn draw(&mut self, dc: HDC) {
        let zh = self.cfg.zh();
        let tr = |a, b| t(zh, a, b);
        let mut c = Canvas {
            dc,
            s: self.scale,
            hover: self.hover,
            focus: self.keyboard.then_some(self.focus),
            hits: vec![],
        };
        c.box_at(0, 0, W, H, 0, WHITE, WHITE);
        c.box_at(0, 0, 190, H, 0, SURFACE, SURFACE);
        c.box_at(189, 0, 1, H, 0, EDGE, EDGE);
        let logo = c.at(22, 28, 38, 38);
        DrawIconEx(
            dc,
            logo.left,
            logo.top,
            self.logo,
            c.px(38),
            c.px(38),
            0,
            std::ptr::null_mut(),
            DI_NORMAL,
        );
        c.text(70, 25, 115, 42, "Gloside", 24, INK, true, DT_LEFT);
        let nav = [
            (20, 0xe7f8, tr("屏幕翻译", "Translate")),
            (21, 0xe765, tr("快捷键", "Shortcuts")),
            (22, 0xe713, tr("偏好设置", "Preferences")),
        ];
        for (i, (id, icon, title)) in nav.into_iter().enumerate() {
            let y = 102 + i as i32 * 52;
            let active = self.page == id;
            let color = if active { BLUE } else { rgb(0x41556f) };
            c.hit(id, 14, y, 162, 44);
            if active || c.hot(id) {
                let bg = if active { rgb(0xe2ebff) } else { rgb(0xeaf0f8) };
                c.box_at(14, y, 162, 44, 10, bg, bg);
            }
            c.icon(24, y + 4, 36, icon, 18, color);
            c.text(65, y, 110, 44, title, 15, color, active, DT_LEFT);
        }
        c.hit(10, 14, 510, 162, 42);
        if c.hot(10) {
            c.box_at(14, 510, 162, 42, 9, rgb(0xffebe7), rgb(0xffebe7));
        }
        let quit = if c.hot(10) { rgb(0xb93825) } else { MUTED };
        c.icon(23, 513, 36, 0xe7e8, 17, quit);
        c.text(
            65,
            510,
            110,
            42,
            tr("退出应用", "Quit Gloside"),
            14,
            quit,
            false,
            DT_LEFT,
        );
        c.box_at(25, 561, 139, 1, 0, EDGE, EDGE);
        c.text(
            28,
            567,
            152,
            34,
            concat!("v", env!("CARGO_PKG_VERSION")),
            13,
            MUTED,
            false,
            DT_LEFT,
        );
        let home = crate::engine::home();
        let ready = home.join("models/Hy-MT2-1.8B-Q4_K_M.gguf").is_file()
            && home.join("ocr/onnxruntime.dll").is_file();
        let heading = match self.page {
            21 => tr("快捷键", "Shortcuts"),
            22 => tr("偏好设置", "Preferences"),
            _ => tr("屏幕翻译", "Screen translation"),
        };
        c.text(226, 23, 395, 44, heading, 26, INK, true, DT_LEFT);
        let (status, bg, fg) = if ready {
            (
                tr("本地模型已安装", "Models installed"),
                rgb(0xe7f7f1),
                rgb(0x106949),
            )
        } else {
            (tr("缺少本地模型", "Models required"), rgb(0xfff2df), ALERT)
        };
        c.box_at(655, 30, 153, 32, 16, bg, bg);
        c.box_at(669, 42, 8, 8, 4, fg, fg);
        c.text(686, 30, 119, 32, status, 13, fg, true, DT_LEFT);
        let actions = [
            (
                1,
                1,
                0xe8b0,
                tr("框选翻译", "Translate region"),
                tr(
                    "拖动选取，松开后自动翻译",
                    "Drag to select and translate immediately",
                ),
            ),
            (
                0,
                0,
                0xe740,
                tr("全屏翻译", "Translate screen"),
                tr(
                    "翻译鼠标所在的整个屏幕",
                    "Capture the monitor under your pointer",
                ),
            ),
            (
                13,
                2,
                0xe722,
                tr("截图", "Capture first"),
                tr(
                    "先截图，再选择复制或翻译",
                    "Copy the original or translate when ready",
                ),
            ),
        ];
        match self.page {
            21 => {
                c.text(
                    226,
                    72,
                    580,
                    28,
                    tr(
                        "点击要修改的快捷键，然后按下新的组合键。",
                        "Select a shortcut and press a new key combination.",
                    ),
                    15,
                    MUTED,
                    false,
                    DT_LEFT,
                );
                c.box_at(226, 120, 582, 222, 14, WHITE, EDGE);
                for (i, (_, key, icon, title, _)) in actions.iter().copied().enumerate() {
                    let id = [7, 8, 14][key];
                    let y = 120 + i as i32 * 74;
                    if i > 0 {
                        c.box_at(246, y, 542, 1, 0, EDGE, EDGE);
                    }
                    c.hit(id, 236, y + 7, 562, 60);
                    let recording = self.record == Some(key);
                    if recording || c.hot(id) {
                        c.box_at(
                            236,
                            y + 7,
                            562,
                            60,
                            9,
                            if recording { PALE } else { SURFACE },
                            if recording { PALE } else { SURFACE },
                        );
                    }
                    c.icon(240, y + 17, 40, icon, 21, BLUE);
                    c.text(289, y, 193, 74, title, 16, INK, true, DT_LEFT);
                    if recording {
                        c.text(
                            475,
                            y,
                            305,
                            74,
                            tr("请按新组合键…", "Press new shortcut…"),
                            15,
                            BLUE,
                            true,
                            DT_RIGHT,
                        );
                    } else {
                        c.keycaps(749, y + 23, &self.cfg.keys[key].name(), false);
                        let conflict = !self.demo && self.cfg.ids[key] == 0;
                        c.icon(
                            759,
                            y + 21,
                            32,
                            if conflict { 0xe7ba } else { 0xe70f },
                            16,
                            if conflict { ALERT } else { MUTED },
                        );
                    }
                }
                c.text(
                    226,
                    365,
                    570,
                    32,
                    tr("预览操作", "Preview controls"),
                    17,
                    INK,
                    true,
                    DT_LEFT,
                );
                let controls = [
                    (
                        "1 / 2 / 3",
                        tr("原文、双语、替换原文", "Original, bilingual, replace"),
                    ),
                    ("Tab", tr("切换视图", "Cycle views")),
                    ("T", tr("手动翻译", "Translate capture")),
                    ("P", tr("展开对照栏", "Toggle panel")),
                    ("Enter", tr("复制当前图片", "Copy image")),
                    ("Esc", tr("取消截图", "Cancel capture")),
                ];
                for (i, (key, desc)) in controls.iter().enumerate() {
                    let x = 226 + (i as i32 % 2) * 319;
                    let y = 408 + (i as i32 / 2) * 43;
                    c.box_at(x, y, 68, 30, 6, SURFACE, EDGE);
                    c.text(x, y, 68, 30, key, 14, INK, true, DT_CENTER);
                    c.text(x + 80, y, 225, 30, desc, 14, MUTED, false, DT_LEFT);
                }
            }
            22 => {
                let labels = [
                    tr("界面语言", "Interface language"),
                    tr("文字识别", "Text recognition"),
                    tr("离线翻译", "Offline translation"),
                    tr("空闲后释放模型", "Unload when idle"),
                ];
                for (i, title) in labels.iter().enumerate() {
                    let y = 95 + i as i32 * 70;
                    c.text(226, y, 229, 42, title, 16, INK, true, DT_LEFT);
                    if i > 0 {
                        c.box_at(226, y - 14, 582, 1, 0, EDGE, EDGE);
                    }
                }
                c.segments(
                    95,
                    30,
                    self.cfg.lang,
                    &[tr("跟随系统", "System"), "简体中文", "English"],
                );
                let devices = ["CPU", tr("GPU 优先", "Prefer GPU")];
                c.segments(165, 33, self.cfg.ocr as usize, &devices);
                c.segments(235, 35, self.cfg.mt as usize, &devices);
                c.segments(
                    305,
                    37,
                    crate::IDLE
                        .iter()
                        .position(|v| *v == self.cfg.idle)
                        .unwrap_or(1),
                    &[
                        tr("15 秒", "15 sec"),
                        tr("1 分钟", "1 min"),
                        tr("3 分钟", "3 min"),
                        tr("不释放", "Never"),
                    ],
                );
                c.box_at(226, 361, 582, 1, 0, EDGE, EDGE);
                c.text(
                    226,
                    376,
                    221,
                    42,
                    tr("翻译缓存", "Translation cache"),
                    16,
                    INK,
                    true,
                    DT_LEFT,
                );
                c.hit(12, 678, 376, 130, 42);
                c.text(
                    680,
                    376,
                    65,
                    42,
                    if self.cfg.cache {
                        tr("开启", "On")
                    } else {
                        tr("关闭", "Off")
                    },
                    14,
                    MUTED,
                    false,
                    DT_RIGHT,
                );
                let track = match (self.cfg.cache, c.hot(12)) {
                    (true, true) => rgb(0x1642be),
                    (true, false) => BLUE,
                    (false, true) => rgb(0x6a7d97),
                    _ => rgb(0x8797ae),
                };
                c.box_at(758, 384, 50, 26, 13, track, track);
                c.box_at(
                    if self.cfg.cache { 785 } else { 761 },
                    387,
                    20,
                    20,
                    10,
                    WHITE,
                    WHITE,
                );
                c.text(
                    226,
                    419,
                    582,
                    24,
                    tr(
                        "开启后，原文和译文会暂存在本机内存中，加快重复翻译。",
                        "Keep source text and translations in memory to speed up repeat requests.",
                    ),
                    14,
                    MUTED,
                    false,
                    DT_LEFT,
                );
                c.text(
                    226,
                    444,
                    582,
                    24,
                    tr(
                        "关闭缓存或退出应用时清空。",
                        "Turning this off or quitting clears the cache.",
                    ),
                    14,
                    MUTED,
                    false,
                    DT_LEFT,
                );
                c.box_at(226, 490, 582, 54, 10, SURFACE, SURFACE);
                c.icon(237, 499, 36, 0xe946, 17, BLUE);
                c.text(
                    280,
                    490,
                    518,
                    54,
                    tr(
                        "GPU 不可用时会自动切换到 CPU，后续翻译将重试 GPU。",
                        "If the GPU is unavailable, Gloside uses the CPU and retries later.",
                    ),
                    14,
                    MUTED,
                    false,
                    DT_LEFT,
                );
            }
            _ => {
                c.hit(2, 226, 85, 582, 62);
                c.box_at(
                    226,
                    85,
                    582,
                    62,
                    13,
                    if c.hot(2) { PALE } else { SURFACE },
                    if c.hot(2) { rgb(0xbacdfb) } else { EDGE },
                );
                let langs = if self.cfg.english {
                    ["简体中文", "English"]
                } else {
                    ["English", "简体中文"]
                };
                for (i, s) in langs.iter().enumerate() {
                    c.text(
                        231 + 322 * i as i32,
                        85,
                        250,
                        62,
                        s,
                        18,
                        INK,
                        true,
                        DT_CENTER,
                    );
                }
                c.box_at(497, 96, 40, 40, 20, WHITE, EDGE);
                c.icon(497, 96, 40, 0xe8ab, 20, BLUE);
                for (i, (id, key, icon, title, sub)) in actions.iter().copied().enumerate() {
                    let y = 167 + 93 * i as i32;
                    let primary = i == 0;
                    let bg = match (primary, c.hot(id)) {
                        (true, true) => rgb(0x1949c9),
                        (true, false) => BLUE,
                        (false, true) => SURFACE,
                        _ => WHITE,
                    };
                    let fg = if primary { WHITE } else { INK };
                    c.hit(id, 226, y, 582, 82);
                    c.box_at(
                        226,
                        y,
                        582,
                        82,
                        14,
                        bg,
                        if primary {
                            bg
                        } else if c.hot(id) {
                            rgb(0xa8bff9)
                        } else {
                            EDGE
                        },
                    );
                    let tile = if primary { rgb(0x416ce2) } else { PALE };
                    c.box_at(244, y + 17, 48, 48, 12, tile, tile);
                    c.icon(
                        244,
                        y + 17,
                        48,
                        icon,
                        23,
                        if primary { WHITE } else { BLUE },
                    );
                    c.text(307, y + 12, 292, 30, title, 18, fg, true, DT_LEFT);
                    c.text(
                        307,
                        y + 42,
                        298,
                        26,
                        sub,
                        14,
                        if primary { rgb(0xe5edff) } else { MUTED },
                        false,
                        DT_LEFT,
                    );
                    let key_name = self.cfg.keys[key].name();
                    if !self.demo && self.cfg.ids[key] == 0 {
                        c.text(
                            606,
                            y,
                            179,
                            82,
                            tr("快捷键冲突", "Shortcut conflict"),
                            14,
                            if primary { WHITE } else { ALERT },
                            true,
                            DT_RIGHT,
                        );
                    } else if key_name.split(" + ").count() > 4 {
                        c.text(
                            590,
                            y,
                            198,
                            82,
                            &key_name.replace(" + ", "+"),
                            13,
                            fg,
                            true,
                            DT_RIGHT,
                        );
                    } else {
                        c.keycaps(786, y + 27, &key_name, primary);
                    }
                }
                let dev = |v| match v {
                    Some(true) => "GPU",
                    Some(false) => "CPU",
                    None => tr("空闲", "Idle"),
                };
                c.text(
                    226,
                    453,
                    110,
                    36,
                    tr("资源占用", "Resources"),
                    16,
                    INK,
                    true,
                    DT_LEFT,
                );
                c.text(
                    338,
                    453,
                    310,
                    36,
                    &format!(
                        "OCR  {}     ·     {}  {}",
                        dev(self.devices.0),
                        tr("翻译", "MT"),
                        dev(self.devices.1)
                    ),
                    13,
                    MUTED,
                    false,
                    DT_LEFT,
                );
                c.hit(9, 660, 451, 148, 40);
                if c.hot(9) {
                    c.box_at(660, 451, 148, 40, 8, PALE, PALE);
                }
                c.text(
                    664,
                    451,
                    139,
                    40,
                    tr("释放模型", "Unload models"),
                    14,
                    BLUE,
                    true,
                    DT_RIGHT,
                );
                for (i, key) in ["CPU", tr("内存", "RAM"), "GPU", tr("显存", "VRAM")]
                    .iter()
                    .enumerate()
                {
                    let x = 226 + i as i32 * 149;
                    if i > 0 {
                        c.box_at(x - 17, 502, 1, 42, 0, EDGE, EDGE);
                    }
                    c.text(x, 496, 128, 21, key, 13, MUTED, false, DT_LEFT);
                    let val = &self.metrics[i];
                    c.text(
                        x,
                        517,
                        132,
                        31,
                        if val.is_empty() { "—" } else { val },
                        19,
                        INK,
                        true,
                        DT_LEFT,
                    );
                }
            }
        }
        let fallback = (self.cfg.ocr && self.devices.0 == Some(false))
            || (self.cfg.mt && self.devices.1 == Some(false));
        let (msg, warn) = if !self.notice.is_empty() {
            (self.notice.as_str(), self.record.is_none())
        } else if !ready {
            (
                tr(
                    "请按 docs/engine.md 配置本地模型。",
                    "See docs/engine.md to set up local models.",
                ),
                true,
            )
        } else if !self.demo && self.cfg.ids.contains(&0) {
            (
                tr(
                    "快捷键冲突，请在「快捷键」页修改标记的组合键。",
                    "Choose a new binding for the marked shortcut under Shortcuts.",
                ),
                true,
            )
        } else if fallback {
            (
                tr(
                    "当前已回退到 CPU，后续任务会自动重试 GPU。",
                    "Running on CPU. Gloside will retry the GPU on future jobs.",
                ),
                true,
            )
        } else {
            (
                match self.page {
                    21 => tr(
                        "按住空格可临时查看原图。",
                        "Hold Space to peek at the original.",
                    ),
                    22 => tr(
                        "设置会自动保存到本机。",
                        "Changes are saved on this device.",
                    ),
                    _ => tr(
                        "关闭窗口后，Gloside 将继续在系统托盘运行。",
                        "Gloside keeps running in the system tray when you close this window.",
                    ),
                },
                false,
            )
        };
        c.box_at(226, 562, 582, 1, 0, EDGE, EDGE);
        c.text(
            226,
            566,
            582,
            39,
            msg,
            13,
            if warn { ALERT } else { MUTED },
            false,
            DT_LEFT,
        );
        c.focus_ring();
        self.buttons = c.hits;
    }
}
