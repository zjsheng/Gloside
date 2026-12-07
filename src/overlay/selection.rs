//! Panel carets refer to the original strings (even = source, odd = translation).
//! A visual wrap never adds a newline to the clipboard.
use super::*;
use std::cell::RefCell;
type Position = (usize, usize); // field, UTF-8 byte boundary
pub(super) struct Row {
    pub field: usize,
    pub bounds: RECT,
    pub stops: Vec<(usize, i32)>,
}

#[derive(Default)]
pub(super) struct Selection {
    pub rows: RefCell<Vec<Row>>,
    range: Option<(Position, Position)>,
    pub dragging: bool,
    pub copied: Option<bool>,
    pub skip: usize,
    pub more: std::cell::Cell<bool>,
}

impl Selection {
    pub fn range_active(&self) -> bool {
        self.ordered().is_some()
    }
    fn ordered(&self) -> Option<(Position, Position)> {
        let (a, b) = self.range?;
        (a != b).then_some((a.min(b), a.max(b)))
    }
    pub fn highlight(&self, row: &Row) -> Option<RECT> {
        let (start, end) = self.ordered()?;
        let edge = |pos| {
            row.stops
                .iter()
                .find(|(byte, _)| (row.field, *byte) >= pos)
                .unwrap_or_else(|| row.stops.last().unwrap())
                .1
        };
        let (a, b) = (edge(start), edge(end));
        (a < b).then(|| {
            rect(
                row.bounds.left + a,
                row.bounds.top,
                b - a,
                row.bounds.bottom - row.bounds.top,
            )
        })
    }
    fn hit(&self, x: i32, y: i32, clamp: bool) -> Option<Position> {
        let rows = self.rows.borrow();
        let row = rows
            .iter()
            .min_by_key(|r| (r.bounds.top - y).max(y - r.bounds.bottom + 1).max(0))?;
        if !clamp && !inside(row.bounds, x, y) {
            return None;
        }
        if clamp && y < rows.first()?.bounds.top {
            return Some((row.field, row.stops.first()?.0));
        }
        if clamp && y >= rows.last()?.bounds.bottom {
            return Some((row.field, row.stops.last()?.0));
        }
        let byte = row
            .stops
            .iter()
            .min_by_key(|(_, dx)| (row.bounds.left + dx - x).abs())?
            .0;
        Some((row.field, byte))
    }
}
impl Overlay {
    #[cfg(test)]
    pub fn first_text_row(&self) -> RECT {
        self.text_selection.rows.borrow()[0].bounds
    }
    pub fn scroll_panel(&mut self, up: bool) {
        let sel = &mut self.text_selection;
        if up && sel.skip > 0 {
            sel.skip -= 1
        } else if up {
            self.offset = self.offset.saturating_sub(1)
        } else if sel.more.get() {
            let visible = sel
                .rows
                .borrow()
                .iter()
                .filter(|r| r.field / 2 == self.offset)
                .count();
            if visible > 0 {
                sel.skip += 1
            }
        } else if self.offset + 1 < self.lines.len() {
            self.offset += 1;
            sel.skip = 0
        }
        sel.copied = None;
    }
    pub fn panel_visible(&self) -> bool {
        self.panel && self.view != View::Original && !self.peek
    }
    pub fn panel_text_at(&self, x: i32, y: i32) -> bool {
        self.panel_visible() && self.text_selection.hit(x, y, false).is_some()
    }
    pub fn start_text(&mut self, x: i32, y: i32) -> bool {
        if !self.panel_visible() {
            return false;
        }
        let point = self.text_selection.hit(x, y, false);
        self.text_selection.range = point.map(|p| (p, p));
        self.text_selection.copied = None;
        self.text_selection.dragging = point.is_some();
        point.is_some()
    }
    pub fn move_text(&mut self, x: i32, y: i32) -> bool {
        let sel = &mut self.text_selection;
        if !sel.dragging {
            return false;
        }
        let Some(p) = sel.hit(x, y, true) else {
            return false;
        };
        if let Some((_, end)) = &mut sel.range {
            if *end != p {
                *end = p;
                sel.copied = None;
                return true;
            }
        }
        false
    }
    pub fn select_all_text(&mut self) {
        if self.panel_visible() && !self.lines.is_empty() {
            self.text_selection.range = Some((
                (0, 0),
                (self.lines.len() * 2 - 1, self.lines.last().unwrap().2.len()),
            ));
            self.text_selection.copied = None;
        }
    }
    pub fn selected_text(&self) -> Option<String> {
        if !self.panel_visible() {
            return None;
        }
        let (start, end) = self.text_selection.ordered()?;
        let mut parts = Vec::new();
        for i in start.0..=end.0 {
            let (_, source, target) = self.lines.get(i / 2)?;
            let s = if i % 2 == 0 { source } else { target };
            let a = if i == start.0 { start.1 } else { 0 };
            let b = if i == end.0 { end.1 } else { s.len() };
            if a < b {
                parts.push(s.get(a..b)?)
            }
        }
        (!parts.is_empty()).then(|| {
            parts
                .join("\r\n")
                .replace("\r\n", "\n")
                .replace('\n', "\r\n")
        })
    }
    pub fn dragging_text(&self) -> bool {
        self.text_selection.dragging
    }
    pub fn stop_text(&mut self) {
        self.text_selection.dragging = false
    }
    pub fn clear_text(&mut self) {
        self.text_selection = Selection::default()
    }
    pub unsafe fn copy_selection(&mut self, hw: HWND) -> bool {
        let Some(s) = self.selected_text() else {
            return false;
        };
        self.text_selection.copied = Some(copy_unicode(hw, &s));
        true
    }
}

// Measure and render with the same 2x GDI font. Use cumulative advances, never
// divide a line into equal cells or place a caret inside a surrogate pair.
pub(super) unsafe fn wrap(
    dc: HDC,
    s: &str,
    width: i32,
    size: i32,
    strong: bool,
) -> (Vec<Row>, Typeface, i32) {
    let face = label_face(dc, s.is_ascii(), strong);
    let old = select_type(dc, size * 2, face);
    let mut metrics: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut metrics);
    let line_h = ((metrics.tmHeight + 1) / 2).max(1);
    let mut rows = Vec::new();
    let mut at = 0;
    let mut top = 0;
    for part in s.split('\n') {
        let clean = part.trim_end_matches('\r');
        let val: Vec<_> = clean.encode_utf16().collect();
        let mut dx = vec![0; val.len()];
        let mut extent = SIZE { cx: 0, cy: 0 };
        if !val.is_empty() {
            GetTextExtentExPointW(
                dc,
                val.as_ptr(),
                val.len() as i32,
                i32::MAX,
                std::ptr::null_mut(),
                dx.as_mut_ptr(),
                &mut extent,
            );
        }
        let mut unit = 0;
        let mut points = vec![(at, 0)];
        for (byte, c) in clean.char_indices() {
            unit += c.len_utf16();
            points.push((at + byte + c.len_utf8(), dx[unit - 1]));
        }
        let mut first = 0;
        while first + 1 < points.len() {
            let origin = points[first].1;
            let mut last = first + 1;
            while last + 1 < points.len() && points[last + 1].1 - origin <= width * 2 {
                last += 1
            }
            if last + 1 < points.len() {
                let word = |i: usize| s.as_bytes()[points[i].0].is_ascii_alphanumeric();
                if word(last) && word(last - 1) {
                    let mut cut = last;
                    while cut > first && word(cut - 1) {
                        cut -= 1
                    }
                    if cut > first {
                        last = cut
                    }
                }
                let char_at = |i: usize| s[points[i].0..].chars().next().unwrap();
                while last > first + 1
                    && ("，。！？、；：）》」』】”’".contains(char_at(last))
                        || "（《「『【“‘".contains(char_at(last - 1)))
                {
                    last -= 1;
                }
            }
            let stops = points[first..=last]
                .iter()
                .map(|&(b, x)| (b, ((x - origin + 1) / 2).min(width)))
                .collect();
            rows.push(Row {
                field: 0,
                bounds: rect(0, top, width, line_h),
                stops,
            });
            top += line_h;
            first = last;
        }
        if clean.is_empty() {
            top += line_h
        }
        at += part.len() + 1;
    }
    unfont(dc, old);
    (rows, face, top)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_panel_ranges_without_soft_breaks_or_clipboard_access() {
        unsafe {
            let _fonts = crate::fonts::PrivateFonts::load();
            let mut o = Overlay::new(Image::new(1280, 780).unwrap(), true);
            let canvas = Image::new(1280, 780).unwrap();
            o.selection = Some(rect(15, 150, 480, 220));
            o.panel = true;
            o.view = View::Bilingual;
            let src =
                "The morning train arrives at the last station before the sea comes into view.";
            let dst = "早班列车抵达最后一站，大海映入眼帘。";
            o.lines = vec![
                ([0; 4], src.into(), dst.into()),
                ([0; 4], "Hello 🌊".into(), "你好".into()),
            ];
            o.comparison(canvas.dc, true);
            let pos = |o: &Overlay, field, byte| {
                let rows = o.text_selection.rows.borrow();
                rows.iter()
                    .filter(|r| r.field == field)
                    .find_map(|r| {
                        r.stops
                            .iter()
                            .find(|x| x.0 == byte)
                            .map(|x| (r.bounds.left + x.1, r.bounds.top + 2))
                    })
                    .unwrap()
            };
            let drag = |o: &mut Overlay, a: (i32, i32), b: (i32, i32)| {
                assert!(o.start_text(a.0, a.1));
                assert!(o.move_text(b.0, b.1));
                o.stop_text();
                o.selected_text().unwrap()
            };
            let a = pos(&o, 0, 4);
            let b = pos(&o, 0, src.len());
            assert!(a.1 < b.1);
            assert_eq!(drag(&mut o, a, b), &src[4..]);
            let c = pos(&o, 1, 6);
            let d = pos(&o, 1, 18);
            assert_eq!(drag(&mut o, d, c), "列车抵达");
            assert_eq!(
                drag(&mut o, d, a),
                format!("{}\r\n{}", &src[4..], &dst[..18])
            );
            o.comparison(canvas.dc, true);
            if let Some(dir) = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT") {
                std::fs::write(
                    std::path::PathBuf::from(dir).join("panel-range.bmp"),
                    canvas.bmp(),
                )
                .unwrap();
            }
            let emoji = pos(&o, 2, 6);
            let end = pos(&o, 2, 10);
            assert_eq!(drag(&mut o, emoji, end), "🌊");
            o.select_all_text();
            assert_eq!(
                o.selected_text().unwrap(),
                format!("{src}\r\n{dst}\r\nHello 🌊\r\n你好")
            );
            o.peek = true;
            assert_eq!(o.selected_text(), None);
            o.peek = false;
            o.clear_text();
            assert_eq!(o.selected_text(), None);
            o.lines = vec![([0; 4], src.repeat(48), dst.repeat(6))];
            o.comparison(canvas.dc, true);
            assert!(o.text_selection.more.get());
            for _ in 0..150 {
                if !o.text_selection.more.get() {
                    break;
                }
                o.scroll_panel(false);
                o.comparison(canvas.dc, true);
            }
            assert!(!o.text_selection.more.get());
            assert_eq!(o.text_selection.rows.borrow().last().unwrap().field, 1);
        }
    }
}
