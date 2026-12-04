use crate::{
    bitmap::*,
    service::{Service, Work},
    settings::Settings,
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub struct Overlay {
    pub screen: Image,
    pub selection: Option<RECT>,
    pub anchor: Option<(i32, i32)>,
    pub cursor: (i32, i32),
    pub translated: Option<Image>,
    pub source: bool,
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
            source: true,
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
        self.selection = Some(r);
        self.anchor = None;
        self.ticket = service.cancel();
        let zh = cfg.zh();
        self.status = text(zh, "正在本机翻译…", "Translating locally…").into();
        let Ok(img) = self.screen.crop(r) else {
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
            self.status = text(zh, "任务繁忙，请重试", "Busy · try again").into()
        }
    }
    pub unsafe fn finish(&mut self, res: Result<Vec<Line>, String>, zh: bool) {
        let keep_source = self.partial && self.source;
        let panel = self.panel;
        let offset = self.offset;
        if self.partial {
            self.translated = None;
            self.lines.clear();
            self.panel = false;
            self.source = true;
            self.offset = 0;
        }
        self.partial = false;
        let lines = match res {
            Err(e) => {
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
        let other = if self.sources.is_empty() {
            annotate(&im, &lines)
        } else {
            annotate_with_sources(&im, &lines, &self.sources)
        };
        self.omitted = other.len();
        // Avoid covering the original with a panel while results are arriving.
        self.panel = panel;
        self.offset = offset.min(lines.len() - 1);
        self.status = if !other.is_empty() {
            format!(
                "{} / {}  {}",
                lines.len() - other.len(),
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
        self.source = keep_source;
    }
    pub unsafe fn copy(&self, hw: HWND) -> bool {
        if !self.source {
            if self.partial {
                return false;
            }
            if let Some(im) = &self.translated {
                return im.copy_to_clipboard(hw);
            }
        }
        self.selection
            .and_then(|r| self.screen.crop(r).ok())
            .is_some_and(|im| im.copy_to_clipboard(hw))
    }
    pub fn buttons(&self) -> [RECT; 4] {
        let r = self
            .selection
            .unwrap_or(rect(0, 0, self.screen.w, self.screen.h));
        let x = (r.right - 430).clamp(0, (self.screen.w - 430).max(0));
        let y = if r.bottom + 98 < self.screen.h {
            r.bottom + 46
        } else if r.top > 94 {
            r.top - 55
        } else {
            self.screen.h - 58
        };
        [
            rect(x + 6, y + 6, 107, 36),
            rect(x + 120, y + 6, 90, 36),
            rect(x + 217, y + 6, 88, 36),
            rect(x + 312, y + 6, 110, 36),
        ]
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
            if let Some(r) = r {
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
        if !self.source {
            if let (Some(r), Some(im)) = (self.selection, &self.translated) {
                BitBlt(dc, r.left, r.top, im.w, im.h, im.dc, 0, 0, SRCCOPY);
            }
        }
        let btn = self.buttons();
        let x = btn[0].left - 6;
        let y = btn[0].top - 6;
        if self.panel && !self.source {
            let pw = (w - 32).min(540);
            let px = if x > w / 2 { 16 } else { w - pw - 16 };
            let count = ((h - 150) / 66).max(1) as usize;
            fill(
                dc,
                rect(px, 12, pw, 48 + count.min(self.lines.len()) as i32 * 66),
                0x00fcf8f3,
            );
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
            for (i, (_, src, tr)) in self.lines.iter().skip(self.offset).take(count).enumerate() {
                let y = 55 + i as i32 * 66;
                label(
                    dc,
                    rect(px + 12, y, pw - 24, 26),
                    src,
                    15,
                    0x00645342,
                    false,
                );
                label(
                    dc,
                    rect(px + 12, y + 26, pw - 24, 30),
                    tr,
                    17,
                    0x00a54d0a,
                    true,
                );
            }
        }
        fill(dc, rect(x, y, 430, 48), 0x00452a15);
        for (i, s) in [
            if self.source {
                text(zh, "查看双语", "Bilingual")
            } else {
                text(zh, "查看原文", "Original")
            },
            text(zh, "对照栏", "Panel"),
            text(zh, "取消", "Cancel"),
            if self.partial && !self.source {
                text(zh, "翻译中…", "Working…")
            } else {
                text(zh, "复制图片", "Copy image")
            },
        ]
        .iter()
        .enumerate()
        {
            let r = btn[i];
            if i == 3 {
                fill(dc, r, 0x00cc5a15)
            }
            label(
                dc,
                rect(r.left + 8, r.top, r.right - r.left - 9, 36),
                s,
                14,
                if i < 2 && self.translated.is_none() {
                    0x00ae9984
                } else {
                    0xffffff
                },
                true,
            );
        }
        let ty = if y >= 44 { y - 39 } else { y + 49 };
        fill(dc, rect(x, ty, 430, 38), 0x00452a15);
        label(
            dc,
            rect(x + 11, ty, 408, 38),
            &self.status,
            14,
            0x00fff1d6,
            false,
        );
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
