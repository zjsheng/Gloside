mod selection;
use crate::{
    bitmap::*,
    fonts::{label_face, HARMONY},
    service::{Service, Work},
    settings::Settings,
    theme::{desktop_line, rgb, round},
    ui::palette::{Palette, PALETTES},
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Original,
    Bilingual,
    Replacement,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    View(View),
    Reverse,
    Panel,
    Cancel,
    Copy,
    CopyText,
    Back,
    CopySource,
    CopyTranslation,
    Translate,
}
pub struct Overlay {
    pub screen: Image,
    pub theme: usize,
    pub hover: Option<Action>,
    pub scale: f32,
    pub selection: Option<RECT>,
    pub anchor: Option<(i32, i32)>,
    pub cursor: (i32, i32),
    pub translated: Option<Image>,
    pub view: View,
    pub manual: bool,
    // Snapshot the translation direction separately from the UI language.
    pub to_english: bool,
    pub reverse_pending: bool,
    pub waiting: bool,
    pub extracting: bool,
    pub replacement: Option<Image>,
    pub unreplaced: usize,
    pub peek: bool,
    pub lines: Vec<Line>,
    pub original: String,
    pub copy_choices: bool,
    pub sources: crate::service::Sources,
    pub status: String,
    pub partial: bool,
    pub ticket: usize,
    pub panel: bool,
    text_selection: selection::Selection,
    pub offset: usize,
    document: bool,
    scroll_y: i32,
    pub omitted: usize,
    pub area: bool,
}
pub fn pick(a: (i32, i32), b: (i32, i32), w: i32, h: i32) -> RECT {
    let x = a.0.min(b.0).clamp(0, w);
    let y = a.1.min(b.1).clamp(0, h);
    rect(
        x,
        y,
        a.0.max(b.0).clamp(0, w) - x,
        a.1.max(b.1).clamp(0, h) - y,
    )
}
pub unsafe fn monitor() -> RECT {
    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    let m = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    GetMonitorInfoW(m, &mut info);
    info.rcMonitor
}
fn text<'a>(zh: bool, a: &'a str, b: &'a str) -> &'a str {
    if zh {
        a
    } else {
        b
    }
}
unsafe fn ui_label(dc: HDC, r: RECT, s: &str, px: i32, ink: u32, strong: bool) {
    caption(dc, r, s, px, ink, strong, DT_LEFT)
}
unsafe fn caption(dc: HDC, mut r: RECT, s: &str, px: i32, ink: u32, strong: bool, align: u32) {
    let face = label_face(dc, s.is_ascii(), strong);
    if face.name == HARMONY {
        let dy = (px + 8) / 16;
        r.top += dy;
        r.bottom += dy;
    }
    desktop_line(dc, r, s, px, ink, face, align, 0.)
}
unsafe fn symbol(dc: HDC, r: RECT, code: u32, px: i32, ink: u32) {
    if let Some(c) = char::from_u32(code) {
        desktop_line(
            dc,
            r,
            &c.to_string(),
            px,
            ink,
            Typeface {
                name: "Segoe MDL2 Assets",
                weight: 400,
            },
            DT_CENTER,
            0.,
        )
    }
}
impl Overlay {
    fn palette(&self) -> &'static Palette {
        &PALETTES[self.theme]
    }
    pub fn new(screen: Image, area: bool) -> Self {
        Self {
            screen,
            theme: 0,
            hover: None,
            scale: 1.,
            selection: None,
            anchor: None,
            cursor: (0, 0),
            translated: None,
            view: View::Original,
            manual: false,
            to_english: false,
            reverse_pending: false,
            waiting: false,
            extracting: false,
            replacement: None,
            unreplaced: 0,
            peek: false,
            lines: vec![],
            original: String::new(),
            copy_choices: false,
            sources: Default::default(),
            status: String::new(),
            partial: false,
            ticket: 0,
            panel: false,
            text_selection: Default::default(),
            offset: 0,
            document: false,
            scroll_y: 0,
            omitted: 0,
            area,
        }
    }
    pub unsafe fn extract_text(&mut self, service: &Service, cfg: &Settings) {
        if !self.waiting || self.extracting {
            return;
        }
        let Some(r) = self.selection else { return };
        let zh = cfg.zh();
        let Ok(img) = self.screen.crop(r) else {
            self.status = text(zh, "截图不可用，请重试", "Capture unavailable").into();
            return;
        };
        self.ticket = service.cancel();
        self.extracting = service
            .tx
            .try_send(Work::ExtractText {
                ticket: self.ticket,
                bmp: img.bmp(),
                ocr_gpu: cfg.ocr,
            })
            .is_ok();
        self.status = if self.extracting {
            text(zh, "正在本机识别文字…", "Reading text locally…")
        } else {
            text(zh, "任务繁忙，请重试", "Busy · try again")
        }
        .into();
    }
    pub unsafe fn submit(&mut self, r: RECT, service: &Service, cfg: &Settings) {
        self.copy_choices = false;
        self.original.clear();
        self.document = false;
        self.scroll_y = 0;
        self.to_english = cfg.english;
        self.waiting = false;
        self.selection = Some(r);
        self.anchor = None;
        self.ticket = service.cancel();
        let zh = cfg.zh();
        self.status = if cfg.microsoft {
            text(zh, "正在使用微软翻译…", "Translating with Microsoft…")
        } else {
            text(zh, "正在本机翻译…", "Translating locally…")
        }
        .into();
        let Ok(img) = self.screen.crop(r) else {
            self.waiting = true;
            self.status = "Capture unavailable".into();
            return;
        };
        if service
            .tx
            .try_send(Work::Screen {
                ticket: self.ticket,
                epoch: service.cache.epoch(),
                bmp: img.bmp(),
                english: self.to_english,
                ocr_gpu: cfg.ocr,
            })
            .is_err()
        {
            self.waiting = true;
            self.status = text(zh, "任务繁忙，请重试", "Busy · try again").into()
        }
    }
    pub unsafe fn finish(&mut self, res: Result<Vec<Line>, String>, zh: bool) {
        self.update_lines(res, zh, false)
    }
    pub unsafe fn update_lines(&mut self, res: Result<Vec<Line>, String>, zh: bool, partial: bool) {
        self.document = false;
        self.scroll_y = 0;
        self.clear_text();
        let keep_source = self.partial && self.view == View::Original;
        self.replacement = None;
        self.unreplaced = 0;
        let panel = self.panel;
        let offset = self.offset;
        if self.partial {
            self.translated = None;
            self.lines.clear();
            self.panel = false;
            self.view = View::Original;
            self.offset = 0;
        }
        self.partial = false;
        let lines = match res {
            Err(e) => {
                self.waiting = true;
                self.status = e;
                return;
            }
            Ok(v) => v,
        };
        if lines.is_empty() {
            self.status = text(zh, "未找到需要翻译的文字", "No text to translate").into();
            return;
        }
        let Ok(im) = self.screen.crop(self.selection.unwrap()) else {
            self.status = "Preview unavailable".into();
            return;
        };
        self.partial = partial;
        let sheet = if self.area && !partial {
            crate::sidebar::render(&im, &lines, self.screen.w, false)
                .or_else(|| crate::document::reflow(&im, &lines, &self.sources, true))
        } else {
            None
        };
        self.document = sheet.is_some();
        let (im, omitted) = match sheet {
            Some(out) => (
                out,
                lines
                    .iter()
                    .filter(|(_, s, t)| s.trim() == t.trim())
                    .count(),
            ),
            None => crate::reading::bilingual(im, &lines, &self.sources, self.area),
        };
        self.omitted = omitted;
        // Avoid covering the original with a panel while results are arriving.
        self.panel = panel;
        self.offset = offset.min(lines.len() - 1);
        self.status = if omitted > 0 {
            format!(
                "{} / {}  {}",
                lines.len() - omitted,
                lines.len(),
                text(
                    zh,
                    "已放入图中 · 其余按 P 查看，不复制",
                    "in image · P for extras (not copied)"
                )
            )
        } else {
            format!("{}  {}", lines.len(), text(zh, "处译文", "translations"))
        };
        self.lines = lines;
        self.translated = Some(im);
        self.view = if keep_source {
            View::Original
        } else {
            View::Bilingual
        };
    }
    pub unsafe fn select(&mut self, r: RECT, service: &Service, cfg: &Settings) {
        if self.manual {
            self.to_english = cfg.english;
            self.anchor = None;
            self.selection = Some(r);
            self.waiting = true;
            self.status = format!("{} × {} px", r.right - r.left, r.bottom - r.top);
        } else {
            self.submit(r, service, cfg);
        }
    }
    pub unsafe fn choose(&mut self, view: View, zh: bool) {
        if self.translated.is_none() || (view == View::Replacement && self.partial) {
            return;
        }
        if view == View::Replacement && self.replacement.is_none() {
            let Some(im) = self.selection.and_then(|r| self.screen.crop(r).ok()) else {
                self.status = text(zh, "无法创建替换预览", "Preview unavailable").into();
                return;
            };
            self.replacement =
                if self.document && self.translated.as_ref().is_some_and(|v| v.w > im.w) {
                    crate::sidebar::replace(&im, &self.lines, &self.sources, self.screen.w)
                } else if self.document {
                    crate::document::reflow(&im, &self.lines, &self.sources, false)
                } else {
                    None
                };
            if self.replacement.is_some() {
                self.unreplaced = self.omitted;
            } else {
                self.unreplaced = crate::replacement::render(&im, &self.lines, &self.sources).len();
                self.replacement = Some(im);
            }
        }
        if self.view != view {
            self.scroll_y = 0;
        }
        self.panel = false;
        self.view = view;
    }
    pub fn active_image(&self) -> Option<&Image> {
        match self.view {
            View::Original => None,
            View::Bilingual => self.translated.as_ref(),
            View::Replacement => self.replacement.as_ref(),
        }
    }
    pub unsafe fn copy(&self, hw: HWND) -> bool {
        if self.view != View::Original {
            return !self.partial
                && self
                    .active_image()
                    .is_some_and(|im| im.copy_to_clipboard(hw));
        }
        self.selection
            .and_then(|r| self.screen.crop(r).ok())
            .is_some_and(|im| im.copy_to_clipboard(hw))
    }
    fn scroll_limit(&self) -> i32 {
        if !self.document {
            return 0;
        }
        let r = self.bounds();
        self.active_image()
            .map_or(0, |im| (im.h - (r.bottom - r.top)).max(0))
    }
    pub fn scroll_document(&mut self, delta: i32, page: bool) -> bool {
        if !self.document || self.panel || self.peek {
            return false;
        }
        let r = self.bounds();
        let step = if page {
            (r.bottom - r.top - self.px(48)).max(1)
        } else {
            self.px(84)
        };
        let next = self
            .scroll_y
            .saturating_add(delta.saturating_mul(step))
            .clamp(0, self.scroll_limit());
        let moved = next != self.scroll_y;
        self.scroll_y = next;
        moved
    }
    // Anchor all three modes to the largest preview, so their controls
    // do not jump under the pointer when switching views.
    fn bounds(&self) -> RECT {
        let r = self
            .selection
            .unwrap_or(rect(0, 0, self.screen.w, self.screen.h));
        let Some(im) = &self.translated else { return r };
        if self.document {
            let available = (self.screen.h - self.px(122)).max(1);
            let h =
                im.h.max(self.replacement.as_ref().map_or(0, |v| v.h))
                    .min(available);
            return rect(
                r.left.min(self.screen.w - im.w),
                r.top.clamp(0, available - h),
                im.w,
                h,
            );
        }
        if im.w == r.right - r.left && im.h == r.bottom - r.top {
            return r;
        }
        let available = (self.screen.h - self.px(122)).max(1);
        let scale = (available as f64 / im.h as f64)
            .min(self.screen.w as f64 / im.w as f64)
            .min(1.);
        let w = ((im.w as f64 * scale) as i32).max(1);
        let h = ((im.h as f64 * scale) as i32).max(1);
        rect(
            ((r.left + r.right - w) / 2).clamp(0, self.screen.w - w),
            r.top.clamp(0, available - h),
            w,
            h,
        )
    }
    // Measure the toolbar once in logical units. Painting and hit testing
    // share these coordinates, including on small or high-DPI displays.
    fn px(&self, n: i32) -> i32 {
        let scale = self
            .scale
            .clamp(0.8, 3.0)
            .min(self.screen.w as f32 / 766.)
            .min(self.screen.h as f32 / 180.);
        (n as f32 * scale).round() as i32
    }
    pub fn copy_content(&self, action: Action) -> Option<String> {
        if self.partial || (!self.copy_choices && self.translated.is_some()) {
            return None;
        }
        let s = match action {
            Action::CopySource => self.original.clone(),
            Action::CopyTranslation => self
                .lines
                .iter()
                .map(|(_, _, dst)| dst.as_str())
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\r\n"),
            _ => return None,
        };
        (!s.trim().is_empty()).then_some(s)
    }
    pub fn buttons(&self) -> Vec<(RECT, Action)> {
        let r = self.bounds();
        let items: &[(i32, Action)] = if self.waiting {
            &[
                (110, Action::Translate),
                (114, Action::CopyText),
                (82, Action::Cancel),
                (148, Action::Copy),
            ]
        } else if self.translated.is_none() {
            if self.original.is_empty() {
                &[(128, Action::Cancel), (190, Action::Copy)]
            } else {
                &[
                    (128, Action::Cancel),
                    (114, Action::CopySource),
                    (190, Action::Copy),
                ]
            }
        } else if self.copy_choices {
            &[
                (84, Action::View(View::Original)),
                (87, Action::View(View::Bilingual)),
                (101, Action::View(View::Replacement)),
                (108, Action::Panel),
                (83, Action::Back),
                (124, Action::CopySource),
                (138, Action::CopyTranslation),
            ]
        } else {
            &[
                (84, Action::View(View::Original)),
                (87, Action::View(View::Bilingual)),
                (101, Action::View(View::Replacement)),
                (108, Action::Panel),
                (83, Action::Cancel),
                (114, Action::CopyText),
                (148, Action::Copy),
            ]
        };
        let p = |n| self.px(n);
        let width = p(items.iter().map(|x| x.0).sum());
        let ideal = if r.right - r.left < width + p(24) {
            (r.left + r.right - width) / 2
        } else {
            r.right - width - p(12)
        };
        let left = ideal.clamp(p(19), (self.screen.w - width - p(19)).max(p(19)));
        let y = if r.bottom + p(122) <= self.screen.h {
            r.bottom + p(59)
        } else if r.top >= p(122) {
            r.top - p(69)
        } else {
            (self.screen.h - p(69)).max(p(48))
        };
        let mut offset = 0;
        items
            .iter()
            .map(|&(size, action)| {
                let x = left + p(offset);
                offset += size;
                (rect(x, y, left + p(offset) - x, p(44)), action)
            })
            .collect()
    }
    unsafe fn surface(&self, dc: HDC, r: RECT) {
        let p = |n| self.px(n);
        let palette = self.palette();
        // The edge follows the current surface colour, even above dark images.
        round(dc, r, p(16), palette.surface, palette.border);
    }
    fn toolbar_rect(&self, btn: &[(RECT, Action)]) -> RECT {
        let p = |n| self.px(n);
        let first = btn[0].0;
        let last = btn.last().unwrap().0;
        RECT {
            left: first.left - p(12),
            top: first.top - p(48),
            right: last.right + p(12),
            bottom: first.bottom + p(11),
        }
    }
    pub fn can_reverse(&self) -> bool {
        self.selection.is_some()
            && !self.waiting
            && !self.partial
            && (self.translated.is_some() || (self.ticket != 0 && !self.sources.is_empty()))
    }
    fn chip(&self, first: RECT) -> RECT {
        let p = |n| self.px(n);
        rect(
            first.left + p(34),
            first.top - p(40),
            p(if self.can_reverse() { 96 } else { 76 }),
            p(28),
        )
    }
    #[cfg(test)]
    pub fn direction_rect(&self) -> RECT {
        self.chip(self.buttons()[0].0)
    }
    pub fn hit_test(&self, x: i32, y: i32) -> Option<Action> {
        let buttons = self.buttons();
        if self.can_reverse() && inside(self.chip(buttons[0].0), x, y) {
            return Some(Action::Reverse);
        }
        buttons
            .into_iter()
            .find(|(r, _)| inside(*r, x, y))
            .map(|(_, a)| a)
    }
    fn direction(&self, zh: bool) -> &'static str {
        if self.to_english {
            text(zh, "中 → EN", "ZH → EN")
        } else {
            text(zh, "EN → 中", "EN → ZH")
        }
    }
    fn replacement_status(&self, zh: bool) -> String {
        let total = self.lines.len();
        let kept = self.unreplaced;
        let replaced = total.saturating_sub(kept);
        match (zh, kept) {
            (true, 0) => format!("已替换 {total}/{total}  ·  按住空格查看原图"),
            (false, 0) => format!("{total}/{total} replaced  ·  Hold Space for original"),
            (true, _) => format!("已替换 {replaced}/{total}  ·  按 P 查看全部译文"),
            (false, _) => format!("{replaced}/{total} replaced  ·  P for all translations"),
        }
    }
    unsafe fn toolbar(&self, dc: HDC, zh: bool) {
        let p = |n| self.px(n);
        let palette = self.palette();
        let btn = self.buttons();
        let x = btn[0].0.left;
        let y = btn[0].0.top;
        let w = btn.last().unwrap().0.right - x;
        self.surface(dc, self.toolbar_rect(&btn));
        let manual = self.waiting && self.ticket == 0;
        let reversible = self.can_reverse();
        let reverse_hover = reversible && self.hover == Some(Action::Reverse);
        let summary = if self.copy_choices {
            text(zh, "选择要复制的文本", "Choose text to copy").into()
        } else if reverse_hover {
            text(zh, "切换方向并重新翻译", "Reverse and translate").into()
        } else if reversible && self.translated.is_none() {
            text(zh, "无匹配文字，可切换方向", "No match · try reversing").into()
        } else if manual {
            self.status.clone()
        } else if self.document
            && self.view != View::Original
            && !self.panel
            && self.scroll_limit() > 0
        {
            let total = self.lines.len();
            let count = total.saturating_sub(if self.view == View::Replacement {
                self.unreplaced
            } else {
                self.omitted
            });
            let mode = if self.view == View::Replacement {
                text(zh, "已替换", "replaced")
            } else {
                text(zh, "双语", "bilingual")
            };
            format!(
                "{count}/{total} {mode}  ·  {}",
                text(
                    zh,
                    "滚轮阅读 · 复制整张长图",
                    "Scroll to read · Copy saves full image"
                )
            )
        } else if self.view == View::Replacement {
            self.replacement_status(zh)
        } else if self.view == View::Original && self.translated.is_some() && !self.partial {
            text(
                zh,
                "原始截图   ·   按 Tab 切换视图",
                "Original capture   ·   Tab switches views",
            )
            .into()
        } else {
            self.status.clone()
        };
        let done = self.translated.is_some() && !self.partial;
        let warn = (reversible && self.translated.is_none())
            || (self.waiting && !manual && !self.extracting)
            || (self.view == View::Replacement && self.unreplaced > 0)
            || (self.view == View::Bilingual && self.omitted > 0);
        let ink = if warn { palette.alert } else { palette.choice };
        let badge = rect(x + p(4), y - p(37), p(22), p(22));
        if manual {
            crate::art::paint(
                dc,
                rect(x + p(5), y - p(36), p(20), p(20)),
                self.theme,
                "cam",
            );
            let key_x = x + w - p(if zh { 104 } else { 114 });
            caption(
                dc,
                rect(key_x, y - p(45), p(23), p(38)),
                text(zh, "按", ""),
                p(13),
                palette.muted,
                false,
                DT_CENTER,
            );
            let key = rect(key_x + p(25), y - p(37), p(24), p(22));
            round(dc, key, p(6), palette.key, palette.keyline);
            caption(dc, key, "T", p(13), palette.keyink, true, DT_CENTER);
            ui_label(
                dc,
                rect(key.right + p(7), y - p(45), p(60), p(38)),
                text(zh, "翻译", "Translate"),
                p(13),
                palette.muted,
                false,
            );
        } else if warn || done {
            round(dc, badge, p(11), palette.soft, palette.soft);
            symbol(dc, badge, if warn { 0xe946 } else { 0xe73e }, p(13), ink);
        } else {
            round(dc, badge, p(11), palette.soft, palette.soft);
            round(dc, rect(x + p(11), y - p(30), p(8), p(8)), p(4), ink, ink);
        }
        let chip = self.chip(btn[0].0);
        let (bg, edge) = if reverse_hover {
            (palette.hover, palette.hoverline)
        } else if reversible {
            (palette.soft, palette.trayline)
        } else {
            (palette.soft, palette.soft)
        };
        round(dc, chip, p(8), bg, edge);
        let mut direction = chip;
        if reversible {
            direction.right -= p(20);
            crate::art::paint(
                dc,
                rect(chip.right - p(23), y - p(34), p(16), p(16)),
                self.theme,
                "swap",
            );
        }
        caption(
            dc,
            direction,
            self.direction(zh),
            p(13),
            palette.choice,
            true,
            DT_CENTER,
        );
        let start = chip.right + p(10);
        let end = x + w - p(if manual { 114 } else { 4 });
        ui_label(
            dc,
            rect(start, y - p(45), end - start, p(38)),
            &summary,
            p(14),
            if warn {
                palette.alert
            } else if manual {
                palette.ink
            } else {
                palette.nav
            },
            manual,
        );
        fill(
            dc,
            rect(x + p(3), y - p(6), w - p(6), p(1).max(1)),
            palette.line,
        );
        if self.translated.is_some() {
            round(
                dc,
                rect(x, y, btn[2].0.right - x, p(44)),
                p(11),
                palette.switch,
                palette.switch,
            );
            fill(
                dc,
                rect(btn[3].0.right, y + p(12), p(1).max(1), p(20)),
                palette.line,
            );
        }
        for (r, action) in btn {
            let active =
                action == Action::View(self.view) || (action == Action::Panel && self.panel);
            let disabled = (self.extracting
                && matches!(action, Action::Translate | Action::CopyText))
                || self.partial
                    && (action == Action::View(View::Replacement)
                        || action == Action::CopyText
                        || (action == Action::Copy && self.view != View::Original));
            let primary = (matches!(action, Action::Translate | Action::CopyTranslation)
                && !disabled)
                || (action == Action::Copy && !self.waiting && !disabled);
            let hover = self.hover == Some(action) && !disabled;
            let name = match action {
                Action::Reverse => unreachable!("direction is in the status row"),
                Action::View(View::Original) => text(zh, "原文", "Original"),
                Action::View(View::Bilingual) => text(zh, "双语", "Bilingual"),
                Action::View(View::Replacement) => text(zh, "替换原文", "Replace"),
                Action::Translate => text(zh, "翻译", "Translate"),
                Action::Back => text(zh, "返回", "Back"),
                Action::CopySource if self.translated.is_none() => {
                    text(zh, "复制文本", "Copy text")
                }
                Action::CopySource => text(zh, "复制原文", "Copy source"),
                Action::CopyTranslation => text(zh, "复制译文", "Copy translation"),
                Action::CopyText if self.extracting => text(zh, "识别中…", "Reading…"),
                Action::CopyText => text(zh, "复制文本", "Copy text"),
                Action::Cancel => text(zh, "取消", "Cancel"),
                Action::Panel => text(zh, "对照栏", "Panel"),
                Action::Copy if disabled => text(zh, "翻译中…", "Working…"),
                Action::Copy if self.view == View::Original => {
                    text(zh, "复制原图", "Copy original")
                }
                Action::Copy => text(zh, "复制图片", "Copy image"),
            };
            let mut body = rect(
                r.left + p(3),
                r.top + p(3),
                r.right - r.left - 2 * p(3),
                p(38),
            );
            let bg = if primary {
                Some(if hover {
                    palette.mainhover
                } else {
                    palette.main
                })
            } else if active {
                Some(palette.chosen)
            } else if hover {
                Some(palette.hover)
            } else if disabled || matches!(action, Action::Copy | Action::CopyText) {
                Some(palette.soft)
            } else {
                None
            };
            if let Some(bg) = bg {
                let edge = if active {
                    palette.border
                } else if !primary && action == Action::Copy {
                    palette.trayline
                } else {
                    bg
                };
                round(dc, body, p(if active { 8 } else { 10 }), bg, edge);
            }
            let ink = if disabled {
                palette.muted
            } else if primary {
                palette.primary_text
            } else if active || hover || matches!(action, Action::Copy | Action::CopyText) {
                palette.choice
            } else if matches!(action, Action::View(_)) {
                palette.inactive
            } else {
                palette.ink
            };
            let px = p(if zh { 15 } else { 14 });
            let strong =
                active || primary || matches!(action, Action::Copy | Action::CopyText) && !disabled;
            if action == Action::Panel || (action == Action::Copy && !disabled) {
                let old = select_type(dc, px, label_face(dc, name.is_ascii(), strong));
                let mut size: SIZE = std::mem::zeroed();
                let value = wide(name);
                GetTextExtentPoint32W(dc, value.as_ptr(), value.len() as i32 - 1, &mut size);
                unfont(dc, old);
                let margin = (body.right - body.left - size.cx - p(24)) / 2;
                if margin >= p(4) {
                    let left = body.left + margin;
                    let top = (body.top + body.bottom - p(17)) / 2;
                    if action == Action::Panel {
                        crate::art::paint(dc, rect(left, top, p(17), p(17)), self.theme, "book");
                    } else {
                        let back = rect(left + p(1), top + p(1), p(11), p(11));
                        let front = rect(left + p(5), top + p(5), p(11), p(11));
                        let stroke = p(1).max(1);
                        crate::theme::outline(dc, back, p(3), stroke, ink);
                        let base = bg.unwrap_or(palette.surface);
                        round(dc, front, p(3), base, base);
                        crate::theme::outline(dc, front, p(3), stroke, ink);
                    }
                    body.left += p(24);
                }
            }
            if action == Action::CopyText && !self.waiting {
                body.right -= p(15);
                symbol(
                    dc,
                    rect(body.right - p(6), body.top, p(14), body.bottom - body.top),
                    0xe76c,
                    p(11),
                    ink,
                );
            }
            caption(dc, body, name, px, ink, strong, DT_CENTER);
        }
    }
    unsafe fn guide(&self, dc: HDC, zh: bool, area: Option<RECT>) {
        let p = |n| self.px(n);
        let palette = self.palette();
        let (w, h) = (self.screen.w, self.screen.h);
        if let Some(r) = area {
            // Keep the dimensions outside the selection whenever space permits.
            let width = p(160);
            let left = r.left.clamp(p(5), (w - width - p(5)).max(p(5)));
            let top = if r.top >= p(44) {
                r.top - p(41)
            } else {
                (r.bottom + p(8)).min(h - p(38))
            };
            let badge = rect(left, top, width, p(32));
            round(dc, badge, p(9), palette.main, palette.main);
            let msg = format!("{} × {} px", r.right - r.left, r.bottom - r.top);
            caption(
                dc,
                badge,
                &msg,
                p(14),
                palette.primary_text,
                true,
                DT_CENTER,
            );
            return;
        }
        let message = if self.manual {
            text(
                zh,
                "拖动截图，松开后可选择翻译",
                "Drag to capture, then choose Translate",
            )
        } else {
            text(
                zh,
                "拖动框选需要翻译的区域",
                "Drag to select a region to translate",
            )
        };
        let width = p(if zh { 370 } else { 469 });
        let x = (w - width) / 2;
        let y = p(24);
        self.surface(dc, rect(x, y, width, p(54)));
        round(
            dc,
            rect(x + p(11), y + p(11), p(32), p(32)),
            p(9),
            palette.soft,
            palette.soft,
        );
        crate::art::paint(
            dc,
            rect(x + p(17), y + p(17), p(20), p(20)),
            self.theme,
            "cam",
        );
        ui_label(
            dc,
            rect(x + p(54), y, width - p(153), p(54)),
            message,
            p(15),
            palette.ink,
            true,
        );
        let k = x + width - p(90);
        round(
            dc,
            rect(k, y + p(15), p(37), p(24)),
            p(5),
            palette.key,
            palette.keyline,
        );
        ui_label(
            dc,
            rect(k + p(7), y, p(34), p(54)),
            "Esc",
            p(13),
            palette.muted,
            true,
        );
        ui_label(
            dc,
            rect(k + p(44), y, p(44), p(54)),
            text(zh, "取消", "Exit"),
            p(13),
            palette.muted,
            false,
        );
    }
    unsafe fn comparison(&self, dc: HDC, zh: bool) {
        let p = |n| self.px(n);
        let palette = self.palette();
        let (w, h) = (self.screen.w, self.screen.h);
        let area = self.bounds();
        let mut pw = p(502).min(w - p(32));
        let mut x = if area.left >= w - area.right {
            p(16)
        } else {
            w - p(16) - pw
        };
        // Reserve the toolbar only where it actually overlaps the panel.
        let bar = self.toolbar_rect(&self.buttons());
        let mut top = p(16);
        let mut limit = h - p(16);
        if x < bar.right + p(8) && x + pw > bar.left - p(8) {
            if bar.left >= pw + p(24) {
                x = p(16)
            } else if w - bar.right >= pw + p(24) {
                x = w - p(16) - pw
            } else if bar.top >= h - bar.bottom {
                limit = bar.top - p(8)
            } else {
                top = bar.bottom + p(8)
            }
        }
        let k = 2;
        let measure = |s: &str, size, strong, width| selection::wrap(dc, s, width, size, strong);
        // On small monitors place a compact panel in the empty space below
        // the selection. Prefer the side next to the toolbar so both stay
        // visible. If there is no room for a complete pair, keep the wider
        // floating panel above instead.
        if x < area.right && x + pw > area.left && area.bottom + p(12) > top {
            let start = area.bottom + p(11);
            let free_left = bar.left - p(24);
            let free_right = w - bar.right - p(24);
            let side = free_left.max(free_right);
            let (candidate_x, start, width) = if bar.bottom <= start {
                (x, start, pw)
            } else if side >= p(308) {
                let width = pw.min(side);
                (
                    if free_left >= free_right {
                        p(16)
                    } else {
                        w - p(16) - width
                    },
                    start,
                    width,
                )
            } else {
                (x, start.max(bar.bottom + p(10)), pw)
            };
            if start + p(140) <= h - p(16)
                && self.lines.get(self.offset).is_some_and(|(_, src, dst)| {
                    let tw = width - p(48);
                    let need =
                        measure(src, p(15), false, tw).2 + measure(dst, p(17), true, tw).2 + p(96);
                    start + need <= h - p(16)
                })
            {
                x = candidate_x;
                top = start;
                limit = h - p(16);
                pw = width;
            }
        }
        let mut rows = Vec::new();
        let mut y = top + p(68);
        let text_width = pw - p(48);
        let mut skip = self.text_selection.skip;
        self.text_selection.more.set(false);
        for (index, (_, source, translation)) in self.lines.iter().enumerate().skip(self.offset) {
            let mut next = y;
            let mut pair = Vec::with_capacity(2);
            for (s, size, strong, ink) in [
                (source, p(15), false, palette.nav),
                (translation, p(17), true, palette.ink),
            ] {
                let (mut val, face, mut height) = measure(s, size, strong, text_width);
                if index == self.offset && skip > 0 {
                    let count = skip.min(val.len());
                    skip -= count;
                    val.drain(..count);
                    let shift = val.first().map_or(height, |row| row.bounds.top);
                    for row in &mut val {
                        OffsetRect(&mut row.bounds, 0, -shift);
                    }
                    height -= shift;
                }
                let visible = height.min((limit - next - p(12)).max(0));
                if index == self.offset && visible < height {
                    self.text_selection.more.set(true);
                }
                pair.push((
                    index * 2 + usize::from(strong),
                    s,
                    val,
                    rect(x + p(24), next, text_width, visible),
                    size,
                    face,
                    ink,
                ));
                next += height + p(6);
            }
            if next > limit - p(12) && !rows.is_empty() {
                break;
            }
            rows.extend(pair);
            y = next + p(20);
        }
        let bottom = (y - p(6)).min(limit);
        self.surface(dc, rect(x, top, pw, bottom - top));
        crate::art::paint(
            dc,
            rect(x + p(21), top + p(16), p(19), p(19)),
            self.theme,
            "book",
        );
        ui_label(
            dc,
            rect(x + p(49), top, p(164), p(51)),
            text(zh, "双语对照", "Bilingual view"),
            p(17),
            palette.heading,
            true,
        );
        let meta = if let Some(ok) = self.text_selection.copied {
            if ok {
                text(zh, "文字已复制", "Text copied")
            } else {
                text(zh, "复制失败，请重试", "Copy failed")
            }
            .to_string()
        } else if self.text_selection.range_active() {
            text(zh, "Ctrl+C 复制", "Ctrl+C to copy").to_string()
        } else if pw < p(380) {
            format!("{} / {}", self.offset + 1, self.lines.len())
        } else {
            format!(
                "{}   ·   {} / {}",
                text(zh, "拖选文字 · Ctrl+C", "Select · Ctrl+C"),
                self.offset + 1,
                self.lines.len()
            )
        };
        caption(
            dc,
            rect(x + pw - p(236), top, p(214), p(51)),
            &meta,
            p(13),
            palette.muted,
            false,
            DT_RIGHT,
        );
        let mut hits = self.text_selection.rows.borrow_mut();
        hits.clear();
        for (i, (field, s, mut visual, bounds, size, face, ink)) in rows.into_iter().enumerate() {
            let height = bounds.bottom - bounds.top;
            if height <= 0 {
                continue;
            }
            if i % 2 == 0 {
                fill(
                    dc,
                    rect(x + p(22), bounds.top - p(14), pw - p(44), p(1).max(1)),
                    palette.line,
                );
            }
            visual.retain(|r| r.bounds.bottom <= height);
            for row in &mut visual {
                row.field = field;
            }
            let draw = |target: HDC, r: RECT, scale, color| {
                let old = select_type(target, size * scale, face);
                SetTextColor(target, color);
                SetBkMode(target, TRANSPARENT as i32);
                for row in &visual {
                    let val = wide(&s[row.stops[0].0..row.stops.last().unwrap().0]);
                    ExtTextOutW(
                        target,
                        r.left,
                        r.top + row.bounds.top * scale,
                        ETO_CLIPPED,
                        &r,
                        val.as_ptr(),
                        (val.len() - 1) as u32,
                        std::ptr::null(),
                    );
                }
                unfont(target, old);
            };
            let highlighted = |row: &selection::Row| {
                if let Some(mut r) = self.text_selection.highlight(row) {
                    OffsetRect(&mut r, bounds.left, bounds.top);
                    fill(
                        dc,
                        r,
                        if self.theme == 2 {
                            rgb(0x265977)
                        } else {
                            rgb(0xb9dfff)
                        },
                    );
                }
            };
            for row in &visual {
                highlighted(row)
            }
            let blended = if let Ok(mut buf) = Image::new(text_width * k, height * k) {
                let full = rect(0, 0, buf.w, buf.h);
                fill(buf.dc, full, 0);
                draw(buf.dc, full, k, 0xffffff);
                buf.blend_mask(dc, bounds, k, ink)
            } else {
                false
            };
            if !blended {
                draw(dc, bounds, 1, ink)
            }
            for mut row in visual {
                OffsetRect(&mut row.bounds, bounds.left, bounds.top);
                hits.push(row);
            }
        }
    }
    pub unsafe fn paint(&self, dc: HDC, zh: bool) {
        let w = self.screen.w;
        let h = self.screen.h;
        BitBlt(dc, 0, 0, w, h, self.screen.dc, 0, 0, SRCCOPY);
        if self.peek {
            return;
        }
        let r = self
            .selection
            .or_else(|| self.anchor.map(|a| pick(a, self.cursor, w, h)));
        if self.area {
            let blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 112,
                AlphaFormat: 0,
            };
            if let Ok(shade) = Image::new(1, 1) {
                fill(shade.dc, rect(0, 0, 1, 1), rgb(0x15262d));
                GdiAlphaBlend(dc, 0, 0, w, h, shade.dc, 0, 0, 1, 1, blend);
            }
            if let Some(r) = r.filter(|_| self.translated.is_none()) {
                BitBlt(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    self.screen.dc,
                    r.left,
                    r.top,
                    SRCCOPY,
                );
                let pen = CreateSolidBrush(self.palette().main);
                let pad = self.px(2).max(1);
                for d in 1..=pad {
                    FrameRect(
                        dc,
                        &rect(
                            r.left - d,
                            r.top - d,
                            r.right - r.left + 2 * d,
                            r.bottom - r.top + 2 * d,
                        ),
                        pen,
                    );
                }
                DeleteObject(pen);
            }
        }
        if self.selection.is_none() {
            self.guide(dc, zh, r);
            return;
        }
        if let Some(sheet) = &self.translated {
            let sel = self.selection.unwrap();
            let dest = self.bounds();
            let (dw, dh) = (dest.right - dest.left, dest.bottom - dest.top);
            let (src, sx, sy, sw, sh) = match self.active_image() {
                Some(im) => (im.dc, 0, 0, im.w, im.h),
                None => (
                    self.screen.dc,
                    sel.left,
                    sel.top,
                    sel.right - sel.left,
                    sel.bottom - sel.top,
                ),
            };
            if self.document && self.view == View::Original {
                BitBlt(dc, sel.left, sel.top, sw, sh, src, sx, sy, SRCCOPY);
            } else if self.document {
                let left = sel.left.min(self.screen.w - sw);
                let offset = self.scroll_y.min(self.scroll_limit());
                BitBlt(
                    dc,
                    left,
                    dest.top,
                    sw,
                    sh.min(dh),
                    src,
                    sx,
                    sy + offset,
                    SRCCOPY,
                );
                if sh > dh {
                    let track = self.px(4).max(2);
                    let thumb = ((dh as i64 * dh as i64 / sh as i64) as i32)
                        .max(self.px(24))
                        .min(dh);
                    let y = dest.top
                        + (i64::from(dh - thumb) * i64::from(offset) / i64::from(sh - dh)) as i32;
                    let color = self.palette().main;
                    round(
                        dc,
                        rect(left + sw - track - 1, y, track, thumb),
                        track / 2,
                        color,
                        color,
                    );
                }
            } else {
                // Keep the original part of a reading sheet aligned even when
                // the selection is against the bottom edge of the monitor.
                let rw = (sw * dw / sheet.w).max(1);
                let rh = (sh * dh / sheet.h).max(1);
                let left = dest.left + (dw - rw) / 2;
                if rw == sw && rh == sh {
                    BitBlt(dc, left, dest.top, rw, rh, src, sx, sy, SRCCOPY);
                } else {
                    SetStretchBltMode(dc, HALFTONE);
                    StretchBlt(dc, left, dest.top, rw, rh, src, sx, sy, sw, sh, SRCCOPY);
                }
            }
        }
        if self.panel && self.view != View::Original {
            self.comparison(dc, zh);
        }
        self.toolbar(dc, zh);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scroll_reads_the_final_row_without_cropping_the_copy() {
        unsafe {
            let mut o = Overlay::new(Image::new(900, 510).unwrap(), true);
            o.selection = Some(rect(60, 40, 540, 300));
            o.document = true;
            o.view = View::Bilingual;
            let sheet = Image::new(540, 1280).unwrap();
            fill(sheet.dc, rect(0, 0, 540, 1280), 0xffffff);
            fill(sheet.dc, rect(0, 1279, 540, 1), 0x123456);
            let before = sheet.bmp();
            o.translated = Some(sheet);
            let viewport = o.bounds();
            let canvas = Image::new(900, 510).unwrap();
            assert!(o.scroll_document(1, false));
            assert!(o.scroll_document(i32::MAX, true));
            assert!(!o.scroll_document(1, true));
            o.paint(canvas.dc, true);
            assert_eq!(
                GetPixel(canvas.dc, viewport.left + 10, viewport.bottom - 1),
                0x123456
            );
            assert_eq!(o.active_image().unwrap().bmp(), before);
            o.choose(View::Original, true);
            assert_eq!(o.scroll_y, 0);
            assert!(!o.scroll_document(1, false));
            assert!(o.active_image().is_none());
        }
    }
    #[test]
    fn direction_is_independent_of_locale_and_only_reversible_when_ready() {
        unsafe {
            let mut o = Overlay::new(Image::new(480, 320).unwrap(), true);
            o.selection = Some(rect(5, 30, 100, 60));
            assert_eq!(o.direction(false), "EN → ZH");
            o.to_english = true;
            assert_eq!(o.direction(true), "中 → EN");
            assert_eq!(o.direction(false), "ZH → EN");
            let hit = |o: &Overlay| {
                let r = o.direction_rect();
                o.hit_test((r.left + r.right) / 2, (r.top + r.bottom) / 2)
            };
            o.ticket = 1;
            assert_eq!(hit(&o), None);
            o.sources = vec![[0, 0, 80, 25]].into();
            assert_eq!(hit(&o), Some(Action::Reverse));
            o.waiting = true;
            assert_eq!(hit(&o), None);
            o.waiting = false;
            o.partial = true;
            o.translated = Some(Image::new(100, 60).unwrap());
            assert_eq!(hit(&o), None);
            o.partial = false;
            assert_eq!(hit(&o), Some(Action::Reverse));
            o.lines = vec![([0, 0, 80, 25], "测试".into(), "Test".into()); 25];
            o.unreplaced = 22;
            assert!(o.replacement_status(false).starts_with("3/25 replaced"));
            assert!(o.replacement_status(true).starts_with("已替换 3/25"));
        }
    }
    #[test]
    fn themed_capture_controls() {
        unsafe {
            let _fonts = crate::fonts::PrivateFonts::load();
            let output = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT").map(std::path::PathBuf::from);
            if let Some(ref dir) = output {
                std::fs::create_dir_all(dir).unwrap();
            }
            for (theme, scale, zh) in [
                (0, 1.0, true),
                (1, 1.25, false),
                (2, 1.5, true),
                (0, 2.0, true),
            ] {
                let (w, h) = if scale > 1.5 {
                    (1920, 1080)
                } else {
                    (1080, 720)
                };
                let mut o = Overlay::new(Image::new(w, h).unwrap(), true);
                o.scale = scale;
                o.theme = theme;
                o.manual = true;
                let area = rect(66, 112, 908, 312);
                fill(o.screen.dc, rect(0, 0, w, h), rgb(0xe9eceb));
                fill(o.screen.dc, area, rgb(0xffffff));
                let lines = vec![
                    (
                        [32, 40, 583, 81],
                        "The sea comes into view.".to_owned(),
                        "大海映入眼帘。".to_owned(),
                    ),
                    (
                        [32, 154, 782, 202],
                        "The next train leaves in ten minutes.".to_owned(),
                        "下一班电车将在十分钟后发车。".to_owned(),
                    ),
                ];
                for (r, s, _) in &lines {
                    caption(
                        o.screen.dc,
                        rect(area.left + r[0], area.top + r[1], r[2] - r[0], r[3] - r[1]),
                        s,
                        26,
                        rgb(0x182d2a),
                        true,
                        DT_LEFT,
                    );
                }
                let original = o.screen.bmp();
                let canvas = Image::new(w, h).unwrap();
                let snap = |name: &str, o: &Overlay| {
                    o.paint(canvas.dc, zh);
                    if let Some(ref dir) = output {
                        std::fs::write(
                            dir.join(format!(
                                "capture-{theme}-{name}{}.bmp",
                                if scale > 1.5 { "-200" } else { "" }
                            )),
                            canvas.bmp(),
                        )
                        .unwrap();
                    }
                };
                snap("guide", &o);
                o.selection = Some(area);
                o.waiting = true;
                o.status = "908 × 312 px".into();
                snap("manual", &o);
                o.waiting = false;
                o.ticket = 1;
                o.status = text(zh, "正在本机翻译…", "Translating locally…").into();
                snap("working", &o);
                o.finish(Ok(lines), zh);
                o.status.push_str("   ·   OCR 0.12s");
                let result = o.active_image().unwrap().bmp();
                snap("bilingual", &o);
                o.copy_choices = true;
                snap("copy-options", &o);
                o.copy_choices = false;
                o.choose(View::Original, zh);
                snap("original", &o);
                o.choose(View::Bilingual, zh);
                o.panel = true;
                snap("panel", &o);
                assert!(result == o.active_image().unwrap().bmp());
                o.choose(View::Replacement, zh);
                snap("replace", &o);
                assert!(original == o.screen.bmp());
            }
        }
    }
    #[test]
    fn copy_options_cover_full_screen_and_region_without_clipping_to_the_image() {
        unsafe {
            for area in [false, true] {
                let mut o = Overlay::new(Image::new(900, 640).unwrap(), area);
                o.selection = Some(if area {
                    rect(50, 80, 300, 150)
                } else {
                    rect(0, 0, 900, 640)
                });
                o.translated = Some(Image::new(300, 150).unwrap());
                o.original = "A\r\n123\r\nB".into();
                o.lines = vec![
                    ([0; 4], "A".into(), "甲".into()),
                    ([0; 4], "B".into(), "乙".into()),
                ];
                o.omitted = 1;
                for view in [View::Original, View::Bilingual, View::Replacement] {
                    o.view = view;
                    for action in [
                        Action::CopyText,
                        Action::CopySource,
                        Action::CopyTranslation,
                        Action::Back,
                    ] {
                        o.copy_choices = action != Action::CopyText;
                        let r = o
                            .buttons()
                            .into_iter()
                            .find(|(_, a)| *a == action)
                            .unwrap()
                            .0;
                        assert_eq!(o.hit_test(r.left + 3, r.top + 3), Some(action));
                    }
                    assert_eq!(o.copy_content(Action::CopySource).unwrap(), o.original);
                    assert_eq!(o.copy_content(Action::CopyTranslation).unwrap(), "甲\r\n乙");
                }
                o.partial = true;
                assert!(o.copy_content(Action::CopyTranslation).is_none());
            }
        }
    }
    #[test]
    fn toolbar_fits_across_scales_and_edges() {
        unsafe {
            for (w, h, scale) in [
                (480, 320, 1.),
                (800, 600, 1.5),
                (1920, 1080, 1.25),
                (2560, 1440, 2.),
            ] {
                let mut o = Overlay::new(Image::new(w, h).unwrap(), true);
                o.scale = scale;
                for (x, y) in [(0, 0), (w - 100, h - 60)] {
                    o.selection = Some(rect(x, y, 100, 60));
                    for mode in 0..5 {
                        o.copy_choices = mode == 3;
                        o.original = if mode == 4 {
                            "123".into()
                        } else {
                            String::new()
                        };
                        o.waiting = mode == 0;
                        o.translated = if matches!(mode, 2 | 3) {
                            Some(Image::new(100, 60).unwrap())
                        } else {
                            None
                        };
                        let buttons = o.buttons();
                        let bar = o.toolbar_rect(&buttons);
                        assert!(bar.left >= 0 && bar.right <= w && bar.top >= 0 && bar.bottom <= h);
                        assert!(buttons.windows(2).all(|r| r[0].0.right <= r[1].0.left));
                        for (r, _) in buttons {
                            assert!(r.left >= 0 && r.right <= w && r.top >= 0 && r.bottom <= h);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn reverse_clamped_selection() {
        let r = pick((300, 250), (-20, -5), 200, 100);
        assert_eq!([r.left, r.top, r.right, r.bottom], [0, 0, 200, 100]);
    }
}
