//! Native desktop layout. All geometry is in device-independent pixels.
use crate::{bitmap::*, scaled, t, App};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

mod about;
pub(crate) mod palette;
use crate::fonts;
use crate::theme::{desktop_line, glyph, rgb, round};
pub(super) use about::pages as license_pages;
use palette::{Palette, PALETTES};
pub const W: i32 = 1032;
pub const H: i32 = 692;

struct Canvas {
    theme: usize,
    p: &'static Palette,
    origin: (i32, i32),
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
        scaled(rect(x + self.origin.0, y + self.origin.1, w, h), self.s)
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
        let latin = s.is_ascii();
        let face = unsafe { fonts::label_face(self.dc, latin, bold) };
        let spacing = if !latin && bold && px == 17 {
            0.25 / 17.
        } else {
            0.
        };
        unsafe {
            desktop_line(
                self.dc,
                self.at(x, y, w, h),
                s,
                self.px(px),
                c,
                face,
                align,
                spacing,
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
                let gap = self.px(3);
                crate::theme::outline(
                    self.dc,
                    rect(
                        r.left - gap,
                        r.top - gap,
                        r.right - r.left + 2 * gap,
                        r.bottom - r.top + 2 * gap,
                    ),
                    self.px(10),
                    self.px(2).max(1),
                    self.p.focus,
                );
            }
        }
    }
    fn art(&self, x: i32, y: i32, w: i32, h: i32, name: &str) {
        unsafe { crate::art::paint(self.dc, self.at(x, y, w, h), self.theme, name) }
    }
    fn serif(&self, x: i32, y: i32, w: i32, h: i32, s: &str, size: i32, color: u32, bold: bool) {
        let f = unsafe { fonts::families(self.dc) };
        let (name, spacing) = match (s.is_ascii(), bold) {
            (true, false) => (f.latin_serif, -0.35 / 23.),
            (true, true) => (f.latin_serif, 0.),
            (false, true) => (f.serif, 0.5 / 33.),
            (false, false) => (f.medium, 0.3 / 17.),
        };
        unsafe {
            desktop_line(
                self.dc,
                self.at(x, y, w, h),
                s,
                self.px(size),
                color,
                Typeface {
                    name,
                    weight: if bold { 700 } else { 400 },
                },
                DT_LEFT,
                spacing,
            )
        }
    }
    fn slab(&self, x: i32, y: i32, w: i32, h: i32, r: i32, bg: u32) {
        self.box_at(x, y, w, h, r, bg, bg)
    }
    fn segments(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        first: usize,
        selected: usize,
        labels: &[&str],
    ) {
        let p = self.p;
        self.slab(x, y, width, 40, 10, p.switch);
        for (i, label) in labels.iter().enumerate() {
            let at = |n: usize| x + 3 + (width - 6) * n as i32 / labels.len() as i32;
            let (l, w, id) = (at(i), at(i + 1) - at(i), first + i);
            self.hit(id, l, y + 3, w, 34);
            if selected == i || self.hot(id) {
                self.slab(
                    l,
                    y + 3,
                    w,
                    34,
                    8,
                    if selected == i { p.chosen } else { p.hover },
                );
            }
            self.text(
                l,
                y + 3,
                w,
                34,
                label,
                14,
                if selected == i { p.choice } else { p.inactive },
                selected == i,
                DT_CENTER,
            );
        }
    }
    // A small, soft contact shadow on raised surfaces only. The backdrop
    // is a flat palette colour, so no full-window blur or extra framebuffer.
    fn lift(&self, x: i32, y: i32, w: i32, h: i32, r: i32, base: u32, ink: u32) {
        if self.theme == 2 {
            return;
        }
        for (spread, alpha) in [(4, 5), (3, 9), (2, 14), (1, 19), (0, 23)] {
            let blend = |shift: u32| {
                ((((base >> shift) & 255) * (255u32 - alpha)
                    + ((ink >> shift) & 255) * alpha
                    + 127)
                    / 255)
                    << shift
            };
            let tint = blend(0) | blend(8) | blend(16);
            // Keep the top edge clear and concentrate weight near the base.
            self.slab(
                x - spread,
                y + 3,
                w + spread * 2,
                h + spread,
                r + spread,
                tint,
            );
        }
    }
    fn keys(&self, mut right: i32, y: i32, s: &str, primary: bool) -> i32 {
        let p = self.p;
        let blend = |alpha: u32| {
            let mut out = 0u32;
            for shift in [0, 8, 16] {
                out |= ((((p.main >> shift) & 255u32) * (255 - alpha)
                    + ((p.primary_text >> shift) & 255u32) * alpha)
                    / 255)
                    << shift;
            }
            out
        };
        for key in s.split(" + ").collect::<Vec<_>>().into_iter().rev() {
            let w = match key {
                "Ctrl" | "Win" => 38,
                "Shift" => 43,
                "Alt" => 33,
                _ if key.len() > 2 => 36,
                _ => 31,
            };
            right -= w;
            self.box_at(
                right,
                y,
                w,
                27,
                6,
                if primary { blend(18) } else { p.key },
                if primary { blend(65) } else { p.keyline },
            );
            self.text(
                right,
                y,
                w,
                27,
                key,
                13,
                if primary { p.primary_text } else { p.keyink },
                true,
                DT_CENTER,
            );
            right -= 4;
        }
        right
    }
    fn header(&mut self, app: &App, zh: bool) {
        let p = self.p;
        let (cw, ch) = app.viewport;
        self.slab(0, 0, cw, ch, 0, p.paper);
        self.slab(0, 79, cw, 1, 0, p.line);
        self.art(37, 21, 37, 37, "logo");
        unsafe {
            desktop_line(
                self.dc,
                self.at(84, 14, 111, 51),
                "Gloside",
                self.px(26),
                p.brand,
                Typeface {
                    name: fonts::families(self.dc).display,
                    weight: 700,
                },
                DT_LEFT,
                -0.95 / 26.,
            )
        };
        let tw = if zh { 70 } else { 80 };
        self.box_at(200, 21, tw * 3 + 5, 38, 11, p.tray, p.trayline);
        for (i, (icon, label)) in [
            ("leaf", t(zh, "纸间", "Paper")),
            ("sun", t(zh, "纯白", "White")),
            ("moon", t(zh, "暗色", "Dark")),
        ]
        .into_iter()
        .enumerate()
        {
            let (x, id) = (204 + tw * i as i32, 50 + i);
            self.hit(id, x, 25, tw - 3, 30);
            let active = i == self.theme;
            if active || self.hot(id) {
                self.slab(
                    x,
                    25,
                    tw - 3,
                    30,
                    8,
                    if active { p.chosen } else { p.hover },
                )
            }
            self.art(x + 9, 32, 16, 16, icon);
            self.text(
                x + 31,
                25,
                tw - 33,
                30,
                label,
                13,
                if active { p.choice } else { p.inactive },
                active,
                DT_LEFT,
            );
        }
        for (id, x, icon, title, w) in [
            (21, cw - 360, "kbd", t(zh, "快捷键", "Shortcuts"), 102),
            (22, cw - 253, "gear", t(zh, "设置", "Settings"), 96),
        ] {
            self.hit(id, x, 19, w, 42);
            if self.hot(id) || app.page == id {
                self.slab(x, 19, w, 42, 10, p.soft)
            }
            let l = x + if zh { 16 } else { 6 };
            self.art(l, 30, 20, 20, icon);
            self.text(l + 28, 19, w - 32, 42, title, 14, p.nav, false, DT_LEFT);
        }
        self.slab(cw - 151, 28, 1, 24, 0, p.border);
        for (i, name) in ["minus", "max", "close"].iter().enumerate() {
            let (x, id) = (cw - 136 + i as i32 * 39, 61 + i);
            self.hit(id, x, 18, 39, 44);
            if self.hot(id) {
                self.slab(
                    x + 1,
                    21,
                    37,
                    38,
                    8,
                    if id == 63 {
                        if self.theme == 2 {
                            rgb(0x784443)
                        } else {
                            rgb(0xffdfda)
                        }
                    } else {
                        p.hover
                    },
                )
            }
            if id == 62 && unsafe { IsZoomed(app.main) } != 0 {
                self.icon(x + 4, 24, 32, 0xe923, 12, p.nav)
            } else {
                self.art(x + 11, 32, 16, 16, name)
            }
        }
    }
    fn reading(&mut self, app: &App, zh: bool) {
        let p = self.p;
        self.box_at(520, 119, 468, 468, 20, p.tray, p.trayline);
        self.art(545, 151, 18, 18, "book");
        self.text(
            571,
            143,
            150,
            34,
            t(zh, "阅读预览", "Reading preview"),
            15,
            p.ink,
            true,
            DT_LEFT,
        );
        let w = if zh { 54 } else { 77 };
        let left = 963 - (w * 3 + 6);
        self.slab(left, 143, w * 3 + 6, 34, 10, p.switch);
        for (i, (mode, label)) in [
            (1, t(zh, "原文", "Original")),
            (0, t(zh, "双语", "Bilingual")),
            (2, t(zh, "译文", "Translated")),
        ]
        .into_iter()
        .enumerate()
        {
            let x = left + 3 + i as i32 * w;
            let active = app.reading_mode == mode;
            self.hit(53 + mode, x, 146, w, 28);
            if active || self.hot(53 + mode) {
                self.slab(x, 146, w, 28, 7, if active { p.chosen } else { p.hover })
            }
            self.text(
                x,
                146,
                w,
                28,
                label,
                13,
                if active { p.choice } else { p.inactive },
                active,
                DT_CENTER,
            );
        }
        self.lift(545, 195, 418, 329, 12, p.tray, p.status);
        self.box_at(
            545,
            195,
            418,
            329,
            12,
            if self.theme == 2 {
                rgb(0x202d34)
            } else {
                p.surface
            },
            p.pageedge,
        );
        self.art(546, 196, 416, 159, "coast");
        let (first, second, cn) = [
            (
                "Just past the last station, the sea",
                "comes into view.",
                "驶过最后一站，大海便映入眼帘。",
            ),
            (
                "The ocean carries a little of the",
                "evening light.",
                "海面上，留着一抹薄暮的光。",
            ),
            (
                "An old train follows the curve",
                "of the shore.",
                "一列旧电车沿着海岸缓缓前行。",
            ),
        ][app.slide];
        let dual = app.reading_mode == 0;
        let english = |y| {
            self.serif(571, y, 368, 32, first, 23, p.english, false);
            self.serif(571, y + 31, 368, 32, second, 23, p.english, false);
        };
        let chinese = |y| {
            self.serif(
                571,
                y,
                368,
                34,
                cn,
                if dual { 17 } else { 20 },
                p.chinese,
                false,
            )
        };
        if dual {
            if app.cfg.english {
                chinese(377);
                english(436)
            } else {
                english(375);
                chinese(466)
            }
            self.slab(
                571,
                if app.cfg.english { 423 } else { 453 },
                366,
                1,
                0,
                p.rule,
            );
        } else if (app.reading_mode == 1) == app.cfg.english {
            chinese(418)
        } else {
            english(402)
        }
        for (x, id, name) in [(689, 56, "prev"), (791, 57, "next")] {
            self.hit(id, x, 540, 28, 28);
            if self.hot(id) {
                self.slab(x, 540, 28, 28, 7, p.arrowbg)
            }
            self.art(x + 6, 546, 16, 16, name);
        }
        let mut x = 724;
        for i in 0..3 {
            let w = if i == app.slide { 17 } else { 6 };
            self.hit(58 + i, x - 5, 541, w + 10, 26);
            self.slab(
                x,
                551,
                w,
                6,
                3,
                if i == app.slide || self.hot(58 + i) {
                    p.active_dot
                } else {
                    p.inactive_dot
                },
            );
            x += w + 11;
        }
    }
    fn home(&mut self, app: &App, zh: bool, ready: bool) {
        let p = self.p;
        let tr = |a, b| t(zh, a, b);
        self.serif(
            44,
            118,
            288,
            49,
            tr("屏幕翻译", "Screen translation"),
            if zh { 33 } else { 28 },
            p.heading,
            true,
        );
        let x = if zh { 351 } else { 340 };
        self.slab(x - 4, 136, 16, 16, 8, if ready { p.halo } else { p.soft });
        self.slab(x, 140, 8, 8, 4, if ready { p.dot } else { p.alert });
        self.text(
            x + 13,
            124,
            455 - x,
            40,
            if app.cfg.microsoft && ready {
                tr("微软翻译", "Microsoft")
            } else if app.cfg.microsoft {
                tr("缺少 OCR", "OCR missing")
            } else if ready {
                tr("本地模型已就绪", "Models ready")
            } else {
                tr("缺少本地模型", "Models missing")
            },
            13,
            if ready { p.status } else { p.alert },
            false,
            DT_LEFT,
        );
        self.hit(2, 44, 192, 422, 60);
        self.box_at(
            44,
            192,
            422,
            60,
            13,
            p.surface,
            if self.hot(2) { p.hoverline } else { p.border },
        );
        self.slab(
            238,
            205,
            34,
            34,
            17,
            if self.hot(2) { p.hover } else { p.soft },
        );
        self.art(245, 212, 20, 20, "swap");
        for i in 0..2 {
            let label = if (i == 0) == app.cfg.english {
                tr("简体中文", "Chinese (Simplified)")
            } else {
                "English"
            };
            self.text(
                44 + i * 235,
                192,
                187,
                60,
                label,
                17,
                p.ink,
                label.is_ascii(),
                DT_CENTER,
            );
        }
        for (i, (id, key, icon, title)) in actions(zh).into_iter().enumerate() {
            let (y, h) = [(281, 83), (376, 77), (465, 77)][i];
            self.hit(id, 44, y, 422, h);
            let primary = i == 0;
            let bg = match (primary, self.hot(id)) {
                (true, true) => p.mainhover,
                (true, false) => p.main,
                (false, true) => p.soft,
                _ => p.surface,
            };
            if primary {
                self.lift(44, y, 422, h, 14, p.paper, p.main);
            }
            self.box_at(
                44,
                y,
                422,
                h,
                14,
                bg,
                if primary {
                    bg
                } else if self.hot(id) {
                    p.hoverline
                } else {
                    p.outline
                },
            );
            self.art(71, y + (h - 23) / 2, 23, 23, icon);
            let left = self.keys(446, y + (h - 27) / 2, &app.cfg.keys[key].name(), primary);
            self.text(
                116,
                y,
                left - 120,
                h,
                title,
                if left < 265 { 14 } else { 17 },
                if primary { p.primary_text } else { p.ink },
                true,
                DT_LEFT,
            );
        }
        if ready {
            self.art(44, 565, 16, 16, "info");
            self.text(
                67,
                555,
                402,
                36,
                tr(
                    "截图后可复制文本、复制原图或手动翻译。",
                    "After capture, copy text, copy the image or translate.",
                ),
                13,
                p.hint,
                false,
                DT_LEFT,
            );
        } else {
            self.setup_button(
                crate::setup::OPEN,
                44,
                554,
                422,
                39,
                tr("配置翻译", "Set up translation"),
                false,
            );
        }
        self.reading(app, zh);
    }
    fn setup_button(
        &mut self,
        id: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        primary: bool,
    ) {
        let p = self.p;
        self.hit(id, x, y, w, h);
        let (bg, edge, ink) = if primary {
            let color = if self.hot(id) { p.mainhover } else { p.main };
            (color, color, p.primary_text)
        } else {
            (
                if self.hot(id) { p.hover } else { p.surface },
                p.border,
                p.choice,
            )
        };
        self.box_at(x, y, w, h, 9, bg, edge);
        self.text(x, y, w, h, label, 15, ink, true, DT_CENTER);
    }
    fn setup(&mut self, app: &App, zh: bool) {
        use crate::setup::{self, Mode};
        let tr = |a, b| t(zh, a, b);
        let p = self.p;
        self.serif(
            44,
            120,
            944,
            54,
            tr("配置翻译", "Set up translation"),
            35,
            p.heading,
            true,
        );
        self.text(
            44,
            174,
            940,
            42,
            tr(
                "选择翻译方式。稍后可在偏好设置中切换。",
                "Choose how Gloside translates. You can switch in Settings.",
            ),
            16,
            p.muted,
            false,
            DT_LEFT,
        );
        if let Some(job) = &app.setup_job {
            let (done, verify) = job.progress();
            let ratio = (done as f64 / job.total.max(1) as f64).clamp(0., 1.);
            let title = if job.mode == Mode::Offline {
                tr("本地离线翻译", "Offline translation")
            } else {
                tr("屏幕文字识别", "Screen text recognition")
            };
            self.box_at(44, 232, 944, 238, 18, p.surface, p.border);
            self.text(72, 255, 890, 40, title, 22, p.ink, true, DT_LEFT);
            let status = if job.stopping() {
                tr("正在暂停…", "Pausing…")
            } else if verify {
                tr("正在校验和安装文件…", "Verifying and installing files…")
            } else {
                tr("正在下载组件…", "Downloading components…")
            };
            self.text(72, 301, 690, 40, status, 16, p.muted, false, DT_LEFT);
            let size = format!(
                "{:.0}%  ·  {} / {}",
                ratio * 100.,
                setup::size_label(done),
                setup::size_label(job.total)
            );
            self.text(636, 301, 324, 40, &size, 15, p.choice, true, DT_RIGHT);
            self.slab(72, 353, 888, 10, 5, p.soft);
            let span = (888. * ratio).round() as i32;
            if span > 0 {
                self.slab(72, 353, span, 10, 5.min(span / 2), p.main);
            }
            if !job.stopping() {
                self.setup_button(
                    setup::STOP,
                    72,
                    390,
                    164,
                    44,
                    tr("暂停下载", "Pause download"),
                    false,
                );
            }
        } else {
            let base = crate::engine::home();
            let ocr = setup::size(&base, false);
            let offline = setup::size(&base, true);
            let offline_size = if offline == 0 {
                tr("已就绪", "Ready").into()
            } else {
                format!(
                    "{} {}",
                    tr("下载约", "Download"),
                    setup::size_label(offline)
                )
            };
            let ocr_size = if ocr == 0 {
                tr("OCR 已就绪", "OCR ready").into()
            } else {
                format!(
                    "{} {}",
                    tr("OCR 下载约", "OCR download"),
                    setup::size_label(ocr)
                )
            };
            for (x, heading, size, line1, line2) in [
                (
                    44,
                    tr("本地离线翻译", "Offline translation"),
                    offline_size,
                    tr(
                        "OCR 和 Q4 翻译均在这台电脑上运行。",
                        "OCR and Q4 translation run on this PC.",
                    ),
                    tr(
                        "下载完成后可断网使用。",
                        "Works without an internet connection after setup.",
                    ),
                ),
                (
                    526,
                    tr("微软翻译", "Microsoft Translator"),
                    ocr_size,
                    tr(
                        "使用自己的 Azure 翻译密钥。",
                        "Use your own Azure Translator API key.",
                    ),
                    tr(
                        "识别在本机完成，文字发往微软翻译。",
                        "OCR runs locally. Microsoft receives the text.",
                    ),
                ),
            ] {
                self.box_at(x, 232, 462, 242, 18, p.surface, p.border);
                self.text(x + 24, 250, 414, 42, heading, 21, p.ink, true, DT_LEFT);
                self.text(x + 24, 296, 414, 32, line1, 15, p.muted, false, DT_LEFT);
                self.text(x + 24, 328, 414, 32, line2, 15, p.muted, false, DT_LEFT);
                self.text(x + 24, 366, 414, 30, &size, 14, p.choice, true, DT_LEFT);
            }
            self.setup_button(
                setup::OFFLINE,
                68,
                404,
                414,
                46,
                if offline == 0 {
                    tr("使用本地翻译", "Use offline translation")
                } else {
                    tr("下载并使用本地翻译", "Download and use offline")
                },
                true,
            );
            if app.cfg.microsoft && ocr > 0 {
                self.setup_button(
                    setup::OCR_ONLY,
                    550,
                    404,
                    190,
                    46,
                    tr("下载 OCR", "Download OCR"),
                    true,
                );
                self.setup_button(
                    setup::MICROSOFT,
                    750,
                    404,
                    214,
                    46,
                    tr("使用微软翻译", "Use Microsoft"),
                    false,
                );
            } else {
                self.setup_button(
                    setup::MICROSOFT,
                    550,
                    404,
                    414,
                    46,
                    tr("使用微软翻译", "Use Microsoft"),
                    false,
                );
            }
        }
        if let Some((message, alert)) = &app.setup_feedback {
            self.text(
                44,
                492,
                944,
                42,
                message,
                15,
                if *alert { p.alert } else { p.choice },
                false,
                DT_LEFT,
            );
        }
        self.setup_button(
            setup::LATER,
            44,
            546,
            176,
            44,
            if app.cfg.setup_seen || app.setup_job.is_some() {
                tr("返回首页", "Back to home")
            } else {
                tr("暂时跳过", "Skip for now")
            },
            false,
        );
    }
    fn toggle(&self, checked: bool) {
        let p = self.p;
        let hot = self.hot(12);
        let track = match (checked, hot) {
            (true, true) => p.mainhover,
            (true, false) => p.main,
            (false, true) => p.nav,
            (false, false) => p.muted,
        };
        // Resolve the thumb in physical pixels once, so it stays circular at
        // fractional Windows scaling and has the same inset on both sides.
        let r = self.at(911, 448, 52, 28);
        let height = r.bottom - r.top;
        let inset = self.px(4).max(2);
        let size = height - inset * 2;
        let thumb = rect(
            if checked {
                r.right - size - inset
            } else {
                r.left + inset
            },
            r.top + inset,
            size,
            size,
        );
        unsafe {
            round(self.dc, r, height, track, track);
            round(self.dc, thumb, size, p.primary_text, p.primary_text);
        }
    }
    fn subpage(&mut self, app: &App, zh: bool) {
        let tr = |a, b| t(zh, a, b);
        let p = self.p;
        self.hit(20, 44, 111, 108, 40);
        if self.hot(20) {
            self.slab(44, 111, 108, 40, 9, p.soft)
        }
        self.art(48, 122, 18, 18, "prev");
        self.text(
            73,
            111,
            80,
            40,
            tr("返回首页", "Home"),
            15,
            p.choice,
            true,
            DT_LEFT,
        );
        if app.page == 23 {
            self.about(app, zh);
            return;
        }
        let shortcuts = app.page == 21;
        self.serif(
            44,
            167,
            281,
            48,
            if shortcuts {
                tr("快捷键", "Shortcuts")
            } else {
                tr("偏好设置", "Settings")
            },
            32,
            p.heading,
            true,
        );
        let hints = if shortcuts {
            [
                tr("点击要修改的快捷键，", "Select a shortcut, then press"),
                tr("然后按下新的组合键。", "a new key combination."),
                tr("按 Esc 可以取消。", "Press Esc to cancel."),
            ]
        } else if app.cfg.microsoft {
            [
                tr("截图与文字识别在本机完成。", "OCR runs on this PC."),
                tr("识别结果和网页文字将发送给", "Screen and web text goes to"),
                tr("微软翻译，可能产生费用。", "Microsoft. Charges may apply."),
            ]
        } else {
            [
                tr("更改会自动保存到本机。", "Changes are saved locally."),
                tr(
                    "GPU 不可用时会切换到 CPU，",
                    "If the GPU is unavailable, Gloside",
                ),
                tr("后续任务会自动重试。", "uses the CPU and retries later."),
            ]
        };
        for (i, hint) in hints.iter().enumerate() {
            self.text(
                44,
                234 + i as i32 * 27,
                266,
                27,
                hint,
                14,
                p.muted,
                false,
                DT_LEFT,
            )
        }
        if shortcuts {
            self.box_at(329, 119, 659, 234, 15, p.surface, p.border);
            for (i, (_, key, _, title)) in actions(zh).into_iter().enumerate() {
                let y = 120 + 77 * i as i32;
                let id = [7, 8, 14][key];
                if i != 0 {
                    self.slab(351, y, 615, 1, 0, p.line)
                }
                self.hit(id, 337, y + 5, 643, 67);
                let recording = app.record == Some(key);
                if recording || self.hot(id) {
                    self.slab(337, y + 5, 643, 67, 10, p.soft)
                }
                self.text(355, y, 232, 77, title, 17, p.ink, true, DT_LEFT);
                if recording {
                    self.text(
                        590,
                        y,
                        360,
                        77,
                        tr("请按新组合键…", "Press new shortcut…"),
                        16,
                        p.choice,
                        true,
                        DT_RIGHT,
                    );
                } else {
                    self.keys(911, y + 25, &app.cfg.keys[key].name(), false);
                    let conflict = !app.demo && app.cfg.ids[key] == 0;
                    self.icon(
                        928,
                        y + 23,
                        32,
                        if conflict { 0xe7ba } else { 0xe70f },
                        16,
                        if conflict { p.alert } else { p.muted },
                    );
                }
            }
            self.text(
                329,
                380,
                400,
                36,
                tr("预览操作", "Preview controls"),
                18,
                p.heading,
                true,
                DT_LEFT,
            );
            for (i, (key, label)) in [
                (
                    "1 / 2 / 3",
                    tr("原文、双语、替换原文", "Original, bilingual, replace"),
                ),
                ("Tab", tr("切换视图", "Cycle views")),
                ("T", tr("手动翻译", "Translate capture")),
                ("P", tr("展开对照栏", "Toggle panel")),
                ("Enter", tr("复制当前图片", "Copy image")),
                ("Esc", tr("取消截图", "Cancel capture")),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 329 + (i % 2) as i32 * 335;
                let y = 434 + (i / 2) as i32 * 53;
                self.box_at(x, y, 72, 32, 7, p.key, p.keyline);
                self.text(x, y, 72, 32, key, 14, p.keyink, true, DT_CENTER);
                self.text(x + 88, y, 229, 32, label, 15, p.ink, false, DT_LEFT);
            }
        } else {
            self.box_at(329, 119, 659, 465, 16, p.surface, p.border);
            for (i, title) in [
                tr("翻译服务", "Translation service"),
                tr("界面语言", "Interface language"),
                tr("文字识别", "Text recognition"),
                tr("本地翻译设备", "Local translation"),
                tr("空闲后释放模型", "Unload when idle"),
                tr("翻译缓存", "Translation cache"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 132 + i as i32 * 62;
                if i != 0 {
                    self.slab(353, y - 11, 611, 1, 0, p.line)
                }
                self.text(353, y, 218, 40, title, 16, p.ink, true, DT_LEFT);
            }
            self.segments(
                579,
                132,
                268,
                66,
                app.cfg.microsoft as usize,
                &[tr("本地离线", "Offline"), tr("微软翻译", "Microsoft")],
            );
            self.hit(68, 857, 132, 106, 40);
            self.box_at(
                857,
                132,
                106,
                40,
                10,
                if self.hot(68) { p.hover } else { p.key },
                p.keyline,
            );
            self.text(
                857,
                132,
                106,
                40,
                tr("配置密钥", "API key"),
                14,
                p.choice,
                true,
                DT_CENTER,
            );
            self.segments(
                579,
                194,
                384,
                30,
                app.cfg.lang,
                &[tr("跟随系统", "System"), "简体中文", "English"],
            );
            let devices = ["CPU", tr("GPU 优先", "Prefer GPU")];
            self.segments(579, 256, 384, 33, app.cfg.ocr as usize, &devices);
            if app.cfg.microsoft {
                self.text(
                    579,
                    318,
                    384,
                    40,
                    tr(
                        "使用微软翻译时不加载本地翻译模型",
                        "Offline model is not used with Microsoft",
                    ),
                    14,
                    p.muted,
                    false,
                    DT_RIGHT,
                );
            } else {
                self.segments(579, 318, 384, 35, app.cfg.mt as usize, &devices);
            }
            self.segments(
                579,
                380,
                384,
                37,
                crate::IDLE
                    .iter()
                    .position(|&v| v == app.cfg.idle)
                    .unwrap_or(1),
                &[
                    tr("15 秒", "15 sec"),
                    tr("1 分钟", "1 min"),
                    tr("3 分钟", "3 min"),
                    tr("不释放", "Never"),
                ],
            );
            self.hit(12, 840, 442, 123, 40);
            self.text(
                840,
                442,
                58,
                40,
                if app.cfg.cache {
                    tr("开启", "On")
                } else {
                    tr("关闭", "Off")
                },
                14,
                p.muted,
                false,
                DT_RIGHT,
            );
            self.toggle(app.cfg.cache);
            self.text(
                353,
                494,
                609,
                28,
                tr(
                    "开启后，原文和译文会暂存在本机内存中，加快重复翻译。",
                    "Keep source text and translations in memory to speed up repeat requests.",
                ),
                14,
                p.muted,
                false,
                DT_LEFT,
            );
            self.text(
                353,
                522,
                609,
                28,
                tr(
                    "关闭缓存或退出应用时清空。",
                    "Turning this off or quitting clears the cache.",
                ),
                14,
                p.muted,
                false,
                DT_LEFT,
            );
            self.setup_button(
                crate::chrome_setup::ACTION,
                570,
                548,
                200,
                30,
                tr("安装 Chrome 扩展", "Install Chrome extension"),
                false,
            );
            self.setup_button(
                crate::setup::OPEN,
                782,
                548,
                181,
                30,
                tr("模型与配置", "Models & setup"),
                false,
            );
            let dev = |v| match v {
                Some(true) => "GPU",
                Some(false) => "CPU",
                None => tr("空闲", "Idle"),
            };
            self.text(
                44,
                357,
                270,
                34,
                &format!(
                    "OCR  {}    ·    {}  {}",
                    dev(app.devices.0),
                    tr("翻译", "MT"),
                    if app.cfg.microsoft {
                        "Microsoft"
                    } else {
                        dev(app.devices.1)
                    }
                ),
                14,
                p.muted,
                false,
                DT_LEFT,
            );
            self.text(
                44,
                316,
                278,
                30,
                if unsafe { fonts::families(self.dc).noto_sans } {
                    tr("界面字体  ·  Noto Sans SC", "UI font  ·  Noto Sans SC")
                } else {
                    tr("界面字体  ·  系统备用字体", "UI font  ·  System fallback")
                },
                14,
                p.choice,
                true,
                DT_LEFT,
            );
            for (id, y, label) in [
                (69, 394, tr("术语中心", "Term center")),
                (9, 445, tr("释放模型", "Unload models")),
                (23, 496, tr("关于与第三方许可", "About & licenses")),
                (10, 547, tr("退出应用", "Quit Gloside")),
            ] {
                self.hit(id, 44, y, 213, 41);
                self.box_at(
                    44,
                    y,
                    213,
                    41,
                    10,
                    if self.hot(id) { p.hover } else { p.surface },
                    p.border,
                );
                self.text(
                    44,
                    y,
                    213,
                    41,
                    label,
                    15,
                    if id == 10 { p.alert } else { p.choice },
                    true,
                    DT_CENTER,
                );
            }
        }
    }
    fn meters(&self, app: &App, zh: bool) {
        let tr = |a, b| t(zh, a, b);
        let p = self.p;
        let (cw, ch) = app.viewport;
        let y = ch - 56;
        let mut right = cw - 43;
        for (i, label) in ["CPU", tr("内存", "RAM"), "GPU", tr("显存", "VRAM")]
            .into_iter()
            .enumerate()
            .rev()
        {
            let value = if app.metrics[i].is_empty() {
                "—"
            } else {
                &app.metrics[i]
            };
            let w = match value.len() {
                0..=4 => 36,
                5..=6 => 48,
                7..=8 => 60,
                _ => 70,
            };
            self.text(right - w, y, w, 50, value, 13, p.data, true, DT_RIGHT);
            right -= w + 6;
            let label_w = if i == 3 && !zh { 44 } else { 32 };
            self.text(
                right - label_w,
                y,
                label_w,
                50,
                label,
                13,
                p.footer,
                false,
                DT_RIGHT,
            );
            right -= if i == 3 && !zh { 62 } else { 51 };
        }
    }
    fn footer(&self, app: &App, zh: bool, ready: bool) {
        let (cw, ch) = app.viewport;
        let y = ch - 62;
        let p = self.p;
        let tr = |a, b| t(zh, a, b);
        self.slab(0, y, cw, 1, 0, p.line);
        let fallback = (app.cfg.ocr && app.devices.0 == Some(false))
            || (!app.cfg.microsoft && app.cfg.mt && app.devices.1 == Some(false));
        let msg = if !app.notice.is_empty() {
            app.notice.as_str()
        } else if app.page == crate::setup::PAGE {
            ""
        } else if !app.demo && app.cfg.ids.contains(&0) {
            tr(
                "快捷键冲突，请在「快捷键」页修改标记的组合键。",
                "Shortcut conflict. Change the marked binding under Shortcuts.",
            )
        } else if !ready && app.cfg.microsoft {
            tr(
                "屏幕翻译需要本地 OCR。",
                "Screen translation requires local OCR.",
            )
        } else if !ready {
            tr(
                "先配置翻译方式和本地模型。",
                "Set up a provider and local models.",
            )
        } else if fallback {
            tr(
                "已回退到 CPU，后续任务会自动重试 GPU。",
                "Using CPU fallback. Gloside will retry the GPU automatically.",
            )
        } else {
            ""
        };
        if !msg.is_empty() {
            self.art(44, y + 23, 17, 17, "info");
            self.text(71, y, cw - 578, 62, msg, 14, p.alert, false, DT_LEFT);
        } else if app.page != crate::setup::PAGE {
            self.art(44, y + 23, 17, 17, "footer");
            let w = if zh {
                64
            } else if app.cfg.microsoft {
                142
            } else {
                116
            };
            self.text(
                71,
                y,
                w,
                62,
                if app.cfg.microsoft {
                    tr("微软翻译", "Microsoft Translator")
                } else {
                    tr("离线翻译", "Offline translation")
                },
                13,
                p.data,
                true,
                DT_LEFT,
            );
            self.text(
                71 + w,
                y,
                340,
                62,
                if app.cfg.microsoft {
                    tr(
                        "·    文字发送给微软，截图留在本机",
                        "·    Text sent to Microsoft. Images stay local.",
                    )
                } else {
                    tr("·    内容仅在本机处理", "·    Content stays on this device")
                },
                13,
                p.footer,
                false,
                DT_LEFT,
            );
        }
        if app.page == 20 {
            self.meters(app, zh);
        } else {
            let hint = if app.page == 21 {
                tr(
                    "按住空格可临时查看原图。",
                    "Hold Space to peek at the original.",
                )
            } else {
                concat!("Gloside  v", env!("CARGO_PKG_VERSION"))
            };
            self.text(cw - 400, y, 356, 62, hint, 13, p.muted, false, DT_RIGHT);
        }
    }
}
fn actions(zh: bool) -> [(usize, usize, &'static str, &'static str); 3] {
    [
        (1, 1, "crop", t(zh, "框选翻译", "Translate region")),
        (0, 0, "screen", t(zh, "全屏翻译", "Translate screen")),
        (13, 2, "cam", t(zh, "截图", "Capture")),
    ]
}
impl App {
    fn canvas(&self, dc: HDC) -> Canvas {
        let theme = self.cfg.theme;
        Canvas {
            dc,
            s: self.scale,
            origin: (0, 0),
            theme,
            p: &PALETTES[theme],
            hover: self.hover,
            focus: self.keyboard.then_some(self.focus),
            hits: vec![],
        }
    }
    pub(super) fn meter_bounds(&self) -> RECT {
        let (w, h) = self.viewport;
        // Exclude the outer stroke and the rounded bottom-right corner.
        scaled(rect(w - 500, h - 60, 480, 56), self.scale)
    }
    // Usage updates should not repaint the illustration, text or controls.
    pub(super) unsafe fn paint_meters(&self, dc: HDC, dirty: RECT) -> bool {
        let r = self.meter_bounds();
        if self.page != 20
            || dirty.left < r.left
            || dirty.top < r.top
            || dirty.right > r.right
            || dirty.bottom > r.bottom
        {
            return false;
        }
        let Ok(buf) = Image::new(r.right - r.left, r.bottom - r.top) else {
            return false;
        };
        let c = self.canvas(buf.dc);
        fill(buf.dc, rect(0, 0, buf.w, buf.h), c.p.paper);
        SetViewportOrgEx(buf.dc, -r.left, -r.top, std::ptr::null_mut());
        c.meters(self, self.cfg.zh());
        SetViewportOrgEx(buf.dc, 0, 0, std::ptr::null_mut());
        BitBlt(dc, r.left, r.top, buf.w, buf.h, buf.dc, 0, 0, SRCCOPY) != 0
    }
    pub(super) unsafe fn draw(&mut self, dc: HDC) {
        let zh = self.cfg.zh();
        let mut c = self.canvas(dc);
        let home = crate::engine::home();
        let ready = if self.cfg.microsoft {
            crate::setup::ready_ocr(&home)
        } else {
            crate::setup::ready_offline(&home)
        };
        c.header(self, zh);
        c.origin = ((self.viewport.0 - W) / 2, (self.viewport.1 - H) / 2);
        if self.page == 20 {
            c.home(self, zh, ready)
        } else if self.page == crate::setup::PAGE {
            c.setup(self, zh)
        } else {
            c.subpage(self, zh)
        }
        c.origin = (0, 0);
        c.footer(self, zh, ready);
        c.focus_ring();
        // The backing bitmap has the exact physical size, including any
        // fractional-DPI remainder left by logical viewport rounding.
        let mut clip = std::mem::zeroed();
        if GetClipBox(dc, &mut clip) > 0 {
            let maximized = !self.main.is_null() && IsZoomed(self.main) != 0;
            let radius = if maximized { 0 } else { c.px(8) };
            crate::theme::outline(dc, clip, radius, 1, c.p.frame);
        }
        self.buttons = c.hits;
    }
}
