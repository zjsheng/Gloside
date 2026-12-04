//! In-memory screen capture, layout and CF_DIB export.
use std::{
    mem::{size_of, zeroed},
    ptr::{copy_nonoverlapping, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*},
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
pub unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
pub unsafe fn font(dc: HDC, px: i32, bold: bool) -> HGDIOBJ {
    let f = CreateFontW(
        -px,
        0,
        0,
        0,
        if bold { 600 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    );
    SelectObject(dc, f)
}
pub unsafe fn unfont(dc: HDC, old: HGDIOBJ) {
    let f = SelectObject(dc, old);
    DeleteObject(f);
}
pub unsafe fn label(dc: HDC, r: RECT, s: &str, px: i32, c: u32, bold: bool) {
    let old = font(dc, px, bold);
    SetTextColor(dc, c);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut rr = r;
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut rr,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    unfont(dc, old);
}
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl Image {
    pub unsafe fn new(w: i32, h: i32) -> Result<Self, String> {
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 50_000_000 {
            return Err("Invalid capture size".into());
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("CreateCompatibleDC failed".into());
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return Err("Insufficient bitmap memory".into());
        }
        let old = SelectObject(dc, bmp);
        Ok(Self {
            w,
            h,
            dc,
            bmp,
            old,
            bits: ptr.cast(),
        })
    }
    pub unsafe fn capture(r: RECT) -> Result<Self, String> {
        let target = Self::new(r.right - r.left, r.bottom - r.top)?;
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("Screen unavailable".into());
        }
        let ok = BitBlt(
            target.dc,
            0,
            0,
            target.w,
            target.h,
            screen,
            r.left,
            r.top,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return Err("Screen capture failed".into());
        }
        Ok(target)
    }
    pub unsafe fn crop(&self, r: RECT) -> Result<Self, String> {
        if r.left < 0 || r.top < 0 || r.right > self.w || r.bottom > self.h {
            return Err("Invalid selection".into());
        }
        let im = Self::new(r.right - r.left, r.bottom - r.top)?;
        if BitBlt(im.dc, 0, 0, im.w, im.h, self.dc, r.left, r.top, SRCCOPY) == 0 {
            return Err("Copy failed".into());
        }
        Ok(im)
    }
    pub unsafe fn bmp(&self) -> Vec<u8> {
        GdiFlush();
        let n = (self.w * self.h * 4) as usize;
        let mut b = vec![0; 54 + n];
        b[..2].copy_from_slice(b"BM");
        for (pos, value) in [
            (2, n as i32 + 54),
            (10, 54),
            (14, 40),
            (18, self.w),
            (22, -self.h),
            (34, n as i32),
        ] {
            b[pos..pos + 4].copy_from_slice(&value.to_le_bytes())
        }
        b[26] = 1;
        b[28] = 32;
        copy_nonoverlapping(self.bits, b.as_mut_ptr().add(54), n);
        b
    }
    pub unsafe fn copy_to_clipboard(&self, owner: HWND) -> bool {
        let bytes = self.bmp();
        let len = bytes.len() - 14;
        let mem = GlobalAlloc(GMEM_MOVEABLE, len);
        if mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            GlobalFree(mem);
            return false;
        }
        copy_nonoverlapping(bytes.as_ptr().add(14), ptr.cast(), len);
        GlobalUnlock(mem);
        if OpenClipboard(owner) == 0 {
            GlobalFree(mem);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(8, mem).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}
fn overlaps(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}
pub type Line = ([i32; 4], String, String);
/// Original OCR bounds include untranslated text and results still in flight.
/// Keep them reserved while rendering a partial preview, too.
pub unsafe fn annotate(im: &Image, lines: &[Line]) -> Vec<usize> {
    annotate_with_sources(im, lines, &[])
}
pub unsafe fn annotate_with_sources(
    im: &Image,
    lines: &[Line],
    sources: &[[i32; 4]],
) -> Vec<usize> {
    let mut missing = Vec::new();
    for (i, slot) in layout(im, lines, sources).into_iter().enumerate() {
        let Some(tag) = slot else {
            missing.push(i);
            continue;
        };
        fill(im.dc, tag.bounds, 0x00fff1de);
        let old = font(im.dc, tag.px, true);
        SetTextColor(im.dc, 0x0094470b);
        SetBkMode(im.dc, TRANSPARENT as i32);
        let mut content = tag.content();
        DrawTextW(
            im.dc,
            wide(&lines[i].2).as_ptr(),
            -1,
            &mut content,
            tag.flags,
        );
        unfont(im.dc, old);
    }
    missing
}
struct Tag {
    bounds: RECT,
    px: i32,
    flags: u32,
}
impl Tag {
    fn content(&self) -> RECT {
        let mut r = self.bounds;
        r.left += 4;
        r.right -= 4;
        r.top += 1;
        r.bottom -= 1;
        r
    }
}
fn reserved([x, y, r, b]: [i32; 4]) -> RECT {
    rect(x - 1, y - 1, r - x + 2, b - y + 2)
}
unsafe fn layout(im: &Image, lines: &[Line], sources: &[[i32; 4]]) -> Vec<Option<Tag>> {
    let mut used: Vec<_> = sources.iter().copied().map(reserved).collect();
    // Support callers without a full OCR snapshot.
    if sources.is_empty() {
        used.extend(lines.iter().map(|line| reserved(line.0)));
    }
    lines
        .iter()
        .map(|(src, _, s)| {
            let tag = place(im, *src, s, &used)?;
            used.push(tag.bounds);
            Some(tag)
        })
        .collect()
}
unsafe fn place(im: &Image, src: [i32; 4], s: &str, used: &[RECT]) -> Option<Tag> {
    let t = wide(s);
    let preferred = ((src[3] - src[1]) * 3 / 4).clamp(14, 26);
    let sizes = [
        preferred,
        (preferred - 2).max(12),
        (preferred * 3 / 4).max(12),
    ];
    // Avoid taking the previous column's space just to keep a larger font.
    // Try a compact single line first, then wrap near the source. Only then
    // consider the opposite side of the source.
    for phase in 0..3 {
        for (i, px) in sizes.into_iter().enumerate() {
            if i > 0 && px == sizes[i - 1] {
                continue;
            }
            let old = font(im.dc, px, true);
            let result = measure_and_place(im, src, &t, used, px, phase);
            unfont(im.dc, old);
            if result.is_some() {
                return result;
            }
        }
    }
    None
}
unsafe fn measure_and_place(
    im: &Image,
    src: [i32; 4],
    t: &[u16],
    used: &[RECT],
    px: i32,
    phase: u8,
) -> Option<Tag> {
    let [x, y, r, b] = src;
    let mut size: SIZE = zeroed();
    if GetTextExtentPoint32W(im.dc, t.as_ptr(), t.len() as i32 - 1, &mut size) == 0 || size.cx == 0
    {
        return None;
    }
    // Resetting a label to the far edge of an unrelated column would make
    // the match ambiguous, so only search directly adjacent to its source.
    let find = |width: i32, height: i32, flags: u32| {
        let w = width + 8;
        let h = height + 2;
        if w > im.w || h > im.h {
            return None;
        }
        let row = ((y + b - h) / 2).clamp(0, im.h - h);
        let col = x.clamp(0, im.w - w);
        let end = (r - w).clamp(0, im.w - w);
        let middle = ((x + r - w) / 2).clamp(0, im.w - w);
        let top = y.clamp(0, im.h - h);
        let bottom = (b - h).clamp(0, im.h - h);
        let under = b + 2;
        let above = y - h - 2;
        let right = r + 4;
        let left = x - w - 4;
        let points = [
            (right, row),
            (col, under),
            (left, row),
            (col, above),
            (right, top),
            (right, bottom),
            (middle, under),
            (end, under),
            (left, top),
            (left, bottom),
            (middle, above),
            (end, above),
            (r + 1, row),
            (x - w - 1, row),
            (col, b + 1),
            (col, y - h - 1),
        ];
        points.into_iter().find_map(|(a, c)| {
            if phase < 2 && (a + w <= x || c + h <= y) {
                return None;
            }
            let bounds = rect(a, c, w, h);
            (a >= 0
                && c >= 0
                && bounds.right <= im.w
                && bounds.bottom <= im.h
                && !used.iter().any(|u| overlaps(bounds, *u)))
            .then_some(Tag { bounds, px, flags })
        })
    };
    if let Some(single) = find(
        size.cx + 2,
        size.cy,
        DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER,
    ) {
        return Some(single);
    }
    if phase == 0 {
        return None;
    }
    // Measure wrapped text with the same font, width and flags used to draw it.
    // GDI can expand a long unbreakable word beyond the requested width.
    let flags = DT_NOPREFIX | DT_WORDBREAK;
    for rows in [2, 3] {
        let width = (size.cx / rows + px).min(im.w - 8);
        if width < px * 2 || width >= size.cx {
            continue;
        }
        let mut extent = rect(0, 0, width, 0);
        let height = DrawTextW(im.dc, t.as_ptr(), -1, &mut extent, flags | DT_CALCRECT);
        if height <= 0 || height > size.cy * 3 || extent.right > width {
            continue;
        }
        if let Some(tag) = find(width, height, flags) {
            return Some(tag);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dense_ui() -> Vec<Line> {
        let labels = [
            ("Connection settings", "连接设置", 148),
            ("Account information", "账户信息", 161),
            ("Change default language", "更改默认语言", 193),
            ("Enable dark mode", "启用深色模式", 143),
            ("Check for updates", "检查更新", 145),
            ("Restore default settings", "恢复默认设置", 189),
            ("Automatic downloads", "自动下载", 173),
            ("Show desktop notifications", "显示桌面通知", 208),
        ];
        (0..96)
            .map(|i| {
                let (src, tr, w) = labels[i as usize % labels.len()];
                let x = 12 + (i % 6) * 266;
                let y = 8 + (i / 6) * 44;
                ([x, y, x + w, y + 19], src.into(), tr.into())
            })
            .collect()
    }
    #[test]
    fn dense_avoids_all_sources_and_neighbors() {
        unsafe {
            let im = Image::new(1596, 704).unwrap();
            let lines = dense_ui();
            let all: Vec<_> = lines.iter().map(|l| l.0).collect();
            for count in [6, 96] {
                let begin = std::time::Instant::now();
                let tags = layout(&im, &lines[..count], &all);
                let mut used: Vec<_> = all.iter().copied().map(reserved).collect();
                let placed = tags.iter().flatten().count();
                eprintln!("fitted {placed} of {count}, layout {:?}", begin.elapsed());
                assert!(placed * 100 >= count * 85);
                for tag in tags.into_iter().flatten() {
                    let b = tag.bounds;
                    assert!(b.left >= 0 && b.top >= 0 && b.right <= im.w && b.bottom <= im.h);
                    assert!(used.iter().all(|r| !overlaps(*r, b)));
                    used.push(b);
                }
            }
        }
    }
    #[test]
    fn wrap_without_clipping_and_refuse_unbreakable_text() {
        unsafe {
            let im = Image::new(130, 100).unwrap();
            let lines = vec![(
                [4, 2, 122, 24],
                "Description".into(),
                "这是一个需要完整显示的长句子".into(),
            )];
            let tags = layout(&im, &lines, &[]);
            let tag = tags[0].as_ref().unwrap();
            assert!(tag.flags & DT_WORDBREAK != 0);
            let old = font(im.dc, tag.px, true);
            let mut measured = tag.content();
            let h = DrawTextW(
                im.dc,
                wide(&lines[0].2).as_ptr(),
                -1,
                &mut measured,
                tag.flags | DT_CALCRECT,
            );
            unfont(im.dc, old);
            assert!(
                h > 0
                    && h <= tag.content().bottom - tag.content().top
                    && measured.right <= tag.content().right
            );
            assert!(annotate(&im, &lines).is_empty());
            let huge = vec![([1, 2, 100, 28], "Key".into(), "A".repeat(300))];
            assert_eq!(annotate(&im, &huge), vec![0]);
            assert_eq!(
                annotate_with_sources(&im, &lines, &[[0, 0, 130, 100]]),
                vec![0]
            );
        }
    }

    #[test]
    fn capture_boundaries() {
        unsafe {
            let im = Image::new(300, 100).unwrap();
            fill(im.dc, rect(0, 0, 300, 100), 0xffffff);
            let input = im.bmp();
            assert_eq!(input.len(), 54 + 120000);
            assert!(im.crop(rect(-1, 0, 20, 20)).is_err());
            let lines = vec![
                ([5, 5, 85, 28], "Hello".into(), "你好".into()),
                ([0, 60, 299, 99], "No room".into(), "无空间".into()),
            ];
            let missing = annotate(&im, &lines);
            assert!(missing.is_empty());
            assert_ne!(input, im.bmp());
            let before = im.crop(rect(5, 5, 80, 23)).unwrap().bmp();
            assert!(before[54..].chunks(4).all(|v| v[..3] == [255; 3]));
        }
    }
}
