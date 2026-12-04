use crate::{
    bitmap::*,
    service::{Service, Work},
    settings::Settings,
    theme::{glyph, rgb, round},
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
    Panel,
    Cancel,
    Copy,
    Translate,
}
pub struct Overlay {
    pub screen: Image,
    pub hover: Option<Action>,
    pub scale: f32,
    pub selection: Option<RECT>,
    pub anchor: Option<(i32, i32)>,
    pub cursor: (i32, i32),
    pub translated: Option<Image>,
    pub view: View,
    pub manual: bool,
    pub waiting: bool,
    pub replacement: Option<Image>,
    pub unreplaced: usize,
    pub peek: bool,
    pub lines: Vec<Line>,
    pub sources: crate::service::Sources,
    pub status: String,
    pub partial: bool,
    pub ticket: usize,
    pub panel: bool,
    pub offset: usize,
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
impl Overlay {
    pub fn new(screen: Image, area: bool) -> Self {
        Self {
            screen,
            hover: None,
            scale: 1.,
            selection: None,
            anchor: None,
            cursor: (0, 0),
            translated: None,
            view: View::Original,
            manual: false,
            waiting: false,
            replacement: None,
            unreplaced: 0,
            peek: false,
            lines: vec![],
            sources: Default::default(),
            status: String::new(),
            partial: false,
            ticket: 0,
            panel: false,
            offset: 0,
            omitted: 0,
            area,
        }
    }
    pub unsafe fn submit(&mut self, r: RECT, service: &Service, cfg: &Settings) {
        self.waiting = false;
        self.selection = Some(r);
        self.anchor = None;
        self.ticket = service.cancel();
        let zh = cfg.zh();
        self.status = text(zh, "正在本机翻译…", "Translating locally…").into();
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
                english: cfg.english,
                ocr_gpu: cfg.ocr,
            })
            .is_err()
        {
            self.waiting = true;
            self.status = text(zh, "任务繁忙，请重试", "Busy · try again").into()
        }
    }
    pub unsafe fn finish(&mut self, res: Result<Vec<Line>, String>, zh: bool) {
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
        let (im, omitted) = crate::reading::bilingual(im, &lines, &self.sources, self.area);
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
            self.unreplaced = crate::replacement::render(&im, &self.lines, &self.sources).len();
            self.replacement = Some(im);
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
    // Anchor all three modes to the largest preview, so their controls
    // do not jump under the pointer when switching views.
    fn bounds(&self) -> RECT {
        let r = self
            .selection
            .unwrap_or(rect(0, 0, self.screen.w, self.screen.h));
        let Some(im) = &self.translated else { return r };
        if im.w == r.right - r.left && im.h == r.bottom - r.top {
            return r;
        }
        let available = (self.screen.h - self.px(110)).max(1);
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
            .min(self.screen.w as f32 / 642.)
            .min(self.screen.h as f32 / 180.);
        (n as f32 * scale).round() as i32
    }
    pub fn buttons(&self) -> Vec<(RECT, Action)> {
        let r = self.bounds();
        let items: &[(i32, Action)] = if self.waiting {
            &[
                (111, Action::Translate),
                (86, Action::Cancel),
                (145, Action::Copy),
            ]
        } else if self.translated.is_none() {
            &[(124, Action::Cancel), (170, Action::Copy)]
        } else {
            &[
                (89, Action::View(View::Original)),
                (91, Action::View(View::Bilingual)),
                (101, Action::View(View::Replacement)),
                (98, Action::Panel),
                (83, Action::Cancel),
                (146, Action::Copy),
            ]
        };
        let p = |n| self.px(n);
        let width = p(items.iter().map(|x| x.0).sum());
        let left =
            (r.right - width - p(9)).clamp(p(12), (self.screen.w - width - p(12)).max(p(12)));
        let y = if r.bottom + p(106) <= self.screen.h {
            r.bottom + p(50)
        } else if r.top >= p(106) {
            r.top - p(61)
        } else {
            (self.screen.h - p(61)).max(p(40))
        };
        let mut offset = 0;
        items
            .iter()
            .map(|&(size, action)| {
                let x = left + p(offset);
                offset += size;
                (rect(x, y, left + p(offset) - x, p(42)), action)
            })
            .collect()
    }
    unsafe fn surface(&self, dc: HDC, r: RECT) {
        let p = |n| self.px(n);
        let shadow = rect(r.left, r.top + p(2), r.right - r.left, r.bottom - r.top);
        round(dc, shadow, p(14), rgb(0xbac6d7), rgb(0xbac6d7));
        round(dc, r, p(14), rgb(0xffffff), rgb(0xd5deeb));
    }
    unsafe fn toolbar(&self, dc: HDC, zh: bool) {
        let p = |n| self.px(n);
        let btn = self.buttons();
        let x = btn[0].0.left;
        let y = btn[0].0.top;
        let w = btn.last().unwrap().0.right - x;
        self.surface(dc, rect(x - p(9), y - p(40), w + 2 * p(9), p(91)));
        let manual = self.waiting && self.ticket == 0;
        let summary = if manual {
            format!(
                "{}   ·   {}",
                self.status,
                text(zh, "按 T 翻译", "T to translate")
            )
        } else if self.view == View::Replacement {
            if self.unreplaced > 0 {
                format!(
                    "{} {}   ·   {}",
                    self.unreplaced,
                    text(zh, "处保留原文", "unchanged"),
                    text(zh, "按 P 查看译文", "P for translations")
                )
            } else {
                text(
                    zh,
                    "已替换截图中的文字   ·   按住空格查看原图",
                    "Text replaced in screenshot   ·   Hold Space for original",
                )
                .into()
            }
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
        let warn = (self.waiting && !manual)
            || (self.view == View::Replacement && self.unreplaced > 0)
            || (self.view == View::Bilingual && self.omitted > 0);
        let color = rgb(if warn {
            0xab580e
        } else if done {
            0x13795e
        } else {
            0x2858db
        });
        let soft = rgb(if warn {
            0xfff3df
        } else if done {
            0xe4f6f0
        } else {
            0xeaf0ff
        });
        let badge = rect(x + p(6), y - p(30), p(20), p(20));
        round(dc, badge, p(10), soft, soft);
        if warn || done || manual {
            glyph(
                dc,
                badge,
                if warn {
                    0xe946
                } else if manual {
                    0xe722
                } else {
                    0xe73e
                },
                p(12),
                color,
            );
        } else {
            round(
                dc,
                rect(x + p(12), y - p(24), p(8), p(8)),
                p(4),
                color,
                color,
            );
        }
        label(
            dc,
            rect(x + p(34), y - p(39), w - p(42), p(38)),
            &summary,
            p(14),
            rgb(if warn { 0x98540c } else { 0x54677e }),
            false,
        );
        if self.translated.is_some() {
            round(
                dc,
                rect(x, y, btn[2].0.right - x, p(42)),
                p(10),
                rgb(0xf1f4f9),
                rgb(0xf1f4f9),
            );
            fill(
                dc,
                rect(btn[3].0.right, y + p(11), p(1).max(1), p(20)),
                rgb(0xdbe3ef),
            );
        }
        for (r, action) in btn {
            let active =
                action == Action::View(self.view) || (action == Action::Panel && self.panel);
            let disabled = self.partial
                && (action == Action::View(View::Replacement)
                    || (action == Action::Copy && self.view != View::Original));
            let primary = action == Action::Translate
                || (action == Action::Copy && !self.waiting && !disabled);
            let hover = self.hover == Some(action) && !disabled;
            let name = match action {
                Action::View(View::Original) => text(zh, "原文", "Original"),
                Action::View(View::Bilingual) => text(zh, "双语", "Bilingual"),
                Action::View(View::Replacement) => text(zh, "替换原文", "Replace"),
                Action::Translate => text(zh, "翻译", "Translate"),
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
                p(36),
            );
            let bg = if primary {
                Some(if hover { 0x1c44b8 } else { 0x2858db })
            } else if active {
                Some(0xffffff)
            } else if hover {
                Some(0xeaf0ff)
            } else if disabled || action == Action::Copy {
                Some(0xf1f4f9)
            } else {
                None
            };
            if let Some(bg) = bg {
                round(
                    dc,
                    body,
                    p(8),
                    rgb(bg),
                    rgb(if active { 0xc6d5f5 } else { bg }),
                );
            }
            let ink = rgb(if disabled {
                0x738299
            } else if primary {
                0xffffff
            } else if active || hover {
                0x214fc7
            } else {
                0x253852
            });
            let px = p(if zh { 15 } else { 14 });
            let old = font(dc, px, active || primary);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, ink);
            let value = wide(name);
            let icon = match action {
                Action::Copy if !disabled => Some(0xe8c8),
                Action::Panel => Some(0xe8fd),
                _ => None,
            };
            if let Some(code) = icon {
                let mut size: SIZE = std::mem::zeroed();
                GetTextExtentPoint32W(dc, value.as_ptr(), value.len() as i32 - 1, &mut size);
                let margin = (body.right - body.left - size.cx - p(23)) / 2;
                if margin >= p(3) {
                    glyph(
                        dc,
                        rect(body.left + margin, body.top, p(16), body.bottom - body.top),
                        code,
                        p(15),
                        ink,
                    );
                    body.left += p(23);
                }
            }
            DrawTextW(
                dc,
                value.as_ptr(),
                -1,
                &mut body,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            unfont(dc, old);
        }
    }
    unsafe fn guide(&self, dc: HDC, zh: bool, area: Option<RECT>) {
        let p = |n| self.px(n);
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
            let mut badge = rect(left, top, width, p(32));
            round(dc, badge, p(8), rgb(0x17243a), rgb(0x17243a));
            let msg = format!("{} × {} px", r.right - r.left, r.bottom - r.top);
            let old = font(dc, p(14), true);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, rgb(0xffffff));
            DrawTextW(
                dc,
                wide(&msg).as_ptr(),
                -1,
                &mut badge,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            unfont(dc, old);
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
        let width = p(if zh { 360 } else { 446 });
        let x = (w - width) / 2;
        let y = p(24);
        self.surface(dc, rect(x, y, width, p(54)));
        round(
            dc,
            rect(x + p(11), y + p(11), p(32), p(32)),
            p(9),
            rgb(0xeaf0ff),
            rgb(0xeaf0ff),
        );
        glyph(
            dc,
            rect(x + p(11), y + p(11), p(32), p(32)),
            0xe722,
            p(18),
            rgb(0x2858db),
        );
        label(
            dc,
            rect(x + p(54), y, width - p(153), p(54)),
            message,
            p(15),
            rgb(0x17243a),
            true,
        );
        let k = x + width - p(90);
        round(
            dc,
            rect(k, y + p(15), p(37), p(24)),
            p(5),
            rgb(0xf5f8fc),
            rgb(0xd9e2ed),
        );
        label(
            dc,
            rect(k + p(7), y, p(34), p(54)),
            "Esc",
            p(13),
            rgb(0x54677e),
            true,
        );
        label(
            dc,
            rect(k + p(44), y, p(44), p(54)),
            text(zh, "取消", "Exit"),
            p(13),
            rgb(0x54677e),
            false,
        );
    }
    unsafe fn comparison(&self, dc: HDC, zh: bool) {
        let p = |n| self.px(n);
        let (w, h) = (self.screen.w, self.screen.h);
        let area = self.bounds();
        let left = area.left;
        let right = w - area.right;
        let pw = p(502).min(w - p(32));
        let x = if left >= right { p(16) } else { w - p(16) - pw };
        let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
        let mut rows = Vec::new();
        let mut y = p(80);
        let text_width = pw - p(48);
        for (_, source, translation) in self.lines.iter().skip(self.offset) {
            let mut next = y;
            let mut pair = Vec::with_capacity(2);
            for (s, px, bold, ink) in [
                (source, 15, false, 0x54677e),
                (translation, 17, true, 0x17243a),
            ] {
                let old = font(dc, p(px), bold);
                let val = wide(s);
                let mut bounds = rect(0, 0, text_width, 0);
                let height = DrawTextW(dc, val.as_ptr(), -1, &mut bounds, flags | DT_CALCRECT);
                unfont(dc, old);
                pair.push((
                    val,
                    rect(x + p(24), next, text_width, height),
                    p(px),
                    bold,
                    rgb(ink),
                ));
                next += height + p(6);
            }
            if next > h - p(119) && !rows.is_empty() {
                break;
            }
            rows.extend(pair);
            y = next + p(20);
        }
        self.surface(dc, rect(x, p(16), pw, y - p(20)));
        let middle = rect(x + p(18), p(16), p(20), p(48));
        glyph(dc, middle, 0xe8fd, p(18), rgb(0x2858db));
        label(
            dc,
            rect(x + p(48), p(16), p(164), p(48)),
            text(zh, "双语对照", "Bilingual view"),
            p(17),
            rgb(0x17243a),
            true,
        );
        let meta = format!(
            "{}   ·   {} / {}",
            text(zh, "滚轮浏览", "Scroll"),
            self.offset + 1,
            self.lines.len()
        );
        let mut right = rect(x + pw - p(236), p(16), p(216), p(48));
        let old = font(dc, p(13), false);
        SetTextColor(dc, rgb(0x54677e));
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(
            dc,
            wide(&meta).as_ptr(),
            -1,
            &mut right,
            DT_RIGHT | DT_SINGLELINE | DT_VCENTER,
        );
        unfont(dc, old);
        for (i, (val, mut bounds, size, bold, color)) in rows.into_iter().enumerate() {
            if i % 2 == 0 {
                fill(
                    dc,
                    rect(x + p(19), bounds.top - p(14), pw - p(38), p(1).max(1)),
                    rgb(0xe4eaf3),
                );
            }
            let old = font(dc, size, bold);
            SetTextColor(dc, color);
            DrawTextW(dc, val.as_ptr(), -1, &mut bounds, flags);
            unfont(dc, old);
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
                fill(shade.dc, rect(0, 0, 1, 1), rgb(0x12203a));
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
                let pen = CreateSolidBrush(rgb(0x3870f6));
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
    fn toolbar_fits_across_scales_and_edges() {
        unsafe {
            for (w, h, scale) in [(800, 600, 1.5), (1920, 1080, 1.25), (2560, 1440, 2.)] {
                let mut o = Overlay::new(Image::new(w, h).unwrap(), true);
                o.scale = scale;
                for (x, y) in [(0, 0), (w - 100, h - 60)] {
                    o.selection = Some(rect(x, y, 100, 60));
                    for mode in 0..3 {
                        o.waiting = mode == 0;
                        o.translated = if mode == 2 {
                            Some(Image::new(100, 60).unwrap())
                        } else {
                            None
                        };
                        let buttons = o.buttons();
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
