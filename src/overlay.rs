use crate::{
    bitmap::*,
    service::{Service, Work},
    settings::Settings,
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
        let available = (self.screen.h - 108).max(1);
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
    pub fn buttons(&self) -> Vec<(RECT, Action)> {
        use Action::*;
        let r = self.bounds();
        let items: &[(i32, Action)] = if self.waiting {
            &[(102, Translate), (82, Cancel), (122, Copy)]
        } else if self.translated.is_none() {
            &[(82, Cancel), (124, Copy)]
        } else {
            &[
                (86, View(self::View::Original)),
                (94, View(self::View::Bilingual)),
                (103, View(self::View::Replacement)),
                (80, Panel),
                (76, Cancel),
                (112, Copy),
            ]
        };
        let full: i32 = items.iter().map(|x| x.0).sum();
        let w = full.min((self.screen.w - 28).max(1));
        let left = (r.right - w - 8).clamp(8, (self.screen.w - w - 8).max(8));
        let y = if r.bottom + 100 <= self.screen.h {
            r.bottom + 48
        } else if r.top >= 100 {
            r.top - 60
        } else {
            (self.screen.h - 56).max(0)
        };
        let mut sum = 0;
        items
            .iter()
            .map(|&(size, act)| {
                let x = left + sum * w / full;
                sum += size;
                (rect(x, y, left + sum * w / full - x, 42), act)
            })
            .collect()
    }
    unsafe fn toolbar(&self, dc: HDC, zh: bool) {
        let btn = self.buttons();
        let x = btn[0].0.left;
        let w = btn.last().unwrap().0.right - x;
        let y = btn[0].0.top;
        fill(dc, rect(x - 7, y - 39, w + 14, 88), 0x00382a1f);
        fill(dc, rect(x, y - 2, w, 1), 0x00594736);
        let summary = if self.waiting && self.ticket == 0 {
            format!(
                "{}   ·   {}",
                self.status,
                text(zh, "按 T 翻译", "T to translate")
            )
        } else if self.view == View::Replacement {
            if self.unreplaced > 0 {
                format!(
                    "{} {} · {}",
                    self.unreplaced,
                    text(zh, "处保留原文", "unchanged"),
                    text(zh, "按 P 查看译文", "P for translations")
                )
            } else {
                text(
                    zh,
                    "已替换截图中的文字 · 按住空格查看原图",
                    "Text replaced in screenshot · Hold Space for original",
                )
                .into()
            }
        } else if self.view == View::Original && self.translated.is_some() && !self.partial {
            text(
                zh,
                "原始截图 · 按 Tab 切换视图",
                "Original capture · Tab switches views",
            )
            .into()
        } else {
            self.status.clone()
        };
        label(
            dc,
            rect(x + 6, y - 38, w - 12, 35),
            &summary,
            14,
            0x00efe0cc,
            false,
        );
        for (r, action) in btn {
            let active = action == Action::View(self.view) || action == Action::Panel && self.panel;
            let disabled = self.partial
                && (action == Action::View(View::Replacement)
                    || action == Action::Copy && self.view != View::Original);
            let primary = action == Action::Translate
                || (action == Action::Copy && !self.waiting && !disabled);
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
            let mut boxr = rect(r.left + 2, y + 2, r.right - r.left - 4, 38);
            if active || primary {
                fill(dc, boxr, if primary { 0x00d35d1b } else { 0x00ffe8d1 });
            }
            let f = font(
                dc,
                if w < 480 && self.translated.is_some() {
                    13
                } else {
                    15
                },
                active || primary,
            );
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if disabled {
                    0x00b5a899
                } else if active {
                    0x0071390f
                } else {
                    0xffffff
                },
            );
            DrawTextW(
                dc,
                wide(name).as_ptr(),
                -1,
                &mut boxr,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            unfont(dc, f);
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
            let mut blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 102,
                AlphaFormat: 0,
            };
            if let Ok(shade) = Image::new(1, 1) {
                fill(shade.dc, rect(0, 0, 1, 1), 0x00331f0b);
                blend.SourceConstantAlpha = 112;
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
                let pen = CreateSolidBrush(0x00ff9633);
                FrameRect(dc, &r, pen);
                DeleteObject(pen);
            }
        }
        if self.selection.is_none() {
            let m = if let Some(r) = r {
                format!("{} × {} px", r.right - r.left, r.bottom - r.top)
            } else if self.manual {
                text(
                    zh,
                    "拖动框选截图 · 松开后点击翻译",
                    "Drag to capture · Click Translate when ready",
                )
                .into()
            } else {
                text(
                    zh,
                    "拖动框选翻译区域   ·   Esc 取消",
                    "Drag to translate   ·   Esc to cancel",
                )
                .to_string()
            };
            fill(dc, rect(w / 2 - 200, 22, 400, 46), 0x00452a15);
            label(dc, rect(w / 2 - 176, 22, 364, 46), &m, 17, 0xffffff, true);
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
        let x = self.buttons()[0].0.left;
        if self.panel && self.view != View::Original {
            let pw = (w - 32).min(540);
            let px = if x > w / 2 { 16 } else { w - pw - 16 };
            let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
            let mut rows = Vec::new();
            let mut y = 58;
            for (_, src, tr) in self.lines.iter().skip(self.offset) {
                let mut pair = Vec::new();
                let mut next = y;
                for (s, px_size, bold, color) in
                    [(src, 15, false, 0x00645342), (tr, 17, true, 0x00a54d0a)]
                {
                    let old = font(dc, px_size, bold);
                    let val = wide(s);
                    let mut bounds = rect(px + 14, next, pw - 28, 0);
                    let height = DrawTextW(dc, val.as_ptr(), -1, &mut bounds, flags | DT_CALCRECT);
                    unfont(dc, old);
                    pair.push((
                        val,
                        rect(px + 14, next, pw - 28, height),
                        px_size,
                        bold,
                        color,
                    ));
                    next += height + 5;
                }
                if next > h - 105 && !rows.is_empty() {
                    break;
                }
                rows.extend(pair);
                y = next + 11;
            }
            fill(dc, rect(px, 12, pw, y - 12), 0x00fcf8f3);
            label(
                dc,
                rect(px + 12, 12, pw - 24, 40),
                &format!(
                    "{}   {} / {}",
                    text(zh, "双语对照   ·   滚轮翻页", "Bilingual view   ·   Scroll"),
                    self.offset + 1,
                    self.lines.len()
                ),
                16,
                0x00994c12,
                true,
            );
            SetBkMode(dc, TRANSPARENT as i32);
            for (val, mut bounds, size, bold, color) in rows {
                let old = font(dc, size, bold);
                SetTextColor(dc, color);
                DrawTextW(dc, val.as_ptr(), -1, &mut bounds, flags);
                unfont(dc, old);
            }
        }
        self.toolbar(dc, zh);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_clamped_selection() {
        let r = pick((300, 250), (-20, -5), 200, 100);
        assert_eq!([r.left, r.top, r.right, r.bottom], [0, 0, 200, 100]);
    }
}
