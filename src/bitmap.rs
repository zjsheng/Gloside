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
// Resolve actual installed families once. GDI substitutes unrelated fonts
// silently when a requested family is missing.
#[derive(Clone, Copy)]
pub struct Typeface {
    pub name: &'static str,
    pub weight: i32,
}
struct Families {
    regular: &'static str,
    medium: &'static str,
    latin: &'static str,
}
pub(crate) unsafe fn installed(dc: HDC, name: &str) -> bool {
    let f = CreateFontW(
        -18,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        wide(name).as_ptr(),
    );
    if f.is_null() {
        return false;
    }
    let old = SelectObject(dc, f);
    let mut buf = [0u16; 64];
    let n = GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr());
    SelectObject(dc, old);
    DeleteObject(f);
    n > 0
        && String::from_utf16_lossy(&buf[..n as usize])
            .trim_end_matches('\0')
            .eq_ignore_ascii_case(name)
}
pub unsafe fn typeface(dc: HDC, latin: bool, strong: bool) -> Typeface {
    static FACES: std::sync::OnceLock<Families> = std::sync::OnceLock::new();
    let faces = FACES.get_or_init(|| {
        let regular = if installed(dc, "Noto Sans SC") {
            "Noto Sans SC"
        } else if installed(dc, "Microsoft YaHei UI") {
            "Microsoft YaHei UI"
        } else {
            "Segoe UI"
        };
        let medium = if regular == "Noto Sans SC" && installed(dc, "Noto Sans SC Medium") {
            "Noto Sans SC Medium"
        } else {
            regular
        };
        let latin = if installed(dc, "Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        };
        Families {
            regular,
            medium,
            latin,
        }
    });
    if latin {
        Typeface {
            name: faces.latin,
            weight: if strong { 600 } else { 400 },
        }
    } else if strong && faces.medium != faces.regular {
        Typeface {
            name: faces.medium,
            weight: 400,
        }
    } else {
        Typeface {
            name: faces.regular,
            weight: if strong { 600 } else { 400 },
        }
    }
}
pub unsafe fn select_type(dc: HDC, px: i32, face: Typeface) -> HGDIOBJ {
    SelectObject(dc, create_type(px, face, ANTIALIASED_QUALITY.into()))
}

pub(crate) unsafe fn create_type(px: i32, face: Typeface, quality: u32) -> HFONT {
    CreateFontW(
        -px,
        0,
        0,
        0,
        face.weight,
        0,
        0,
        0,
        1,
        0,
        0,
        quality,
        0,
        wide(face.name).as_ptr(),
    )
}
pub unsafe fn font(dc: HDC, px: i32, bold: bool) -> HGDIOBJ {
    select_type(dc, px, crate::fonts::label_face(dc, false, bold))
}
pub unsafe fn unfont(dc: HDC, old: HGDIOBJ) {
    let f = SelectObject(dc, old);
    DeleteObject(f);
}
pub unsafe fn label(dc: HDC, r: RECT, s: &str, px: i32, c: u32, bold: bool) {
    crate::theme::desktop_line(
        dc,
        r,
        s,
        px,
        c,
        crate::fonts::label_face(dc, false, bold),
        DT_LEFT,
        0.,
    );
}

// Keep screenshot text independent of display subpixel order. Revalidate the
// wrap at mask resolution before touching the target, since hinting changes
// both line height and word widths. Limit temporary storage to 8 MB per run.
pub(crate) unsafe fn smooth_text(
    dc: HDC,
    area: RECT,
    text: &[u16],
    px: i32,
    bold: bool,
    ink: u32,
    flags: u32,
) -> bool {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 || text.last() != Some(&0) {
        return false;
    }
    let pixels = i64::from(w) * i64::from(h);
    let Some(k) = (2..=4)
        .rev()
        .find(|&k| pixels <= 2_000_000 / (k * k) as i64)
    else {
        return false;
    };
    let Ok(mut mask) = Image::new(w * k, h * k) else {
        return false;
    };
    let bounds = rect(0, 0, mask.w, mask.h);
    // Allow at most a single pixel of adjustment to preserve the fitted layout.
    for delta in 0..=k {
        let size = px * k - delta;
        let old = font(mask.dc, size, bold);
        let mut measured = bounds;
        let height = DrawTextW(
            mask.dc,
            text.as_ptr(),
            -1,
            &mut measured,
            flags | DT_CALCRECT,
        );
        if height > 0 && height <= mask.h && measured.right <= mask.w {
            fill(mask.dc, bounds, 0);
            SetBkMode(mask.dc, TRANSPARENT as i32);
            SetTextColor(mask.dc, 0xffffff);
            let mut target = bounds;
            if flags & DT_SINGLELINE == 0 {
                target.top = (mask.h - height) / 2;
            }
            let drawn = DrawTextW(mask.dc, text.as_ptr(), -1, &mut target, flags);
            unfont(mask.dc, old);
            return drawn > 0 && mask.blend_mask(dc, area, k, ink);
        }
        unfont(mask.dc, old);
    }
    false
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
    /// Reduce a white-on-black glyph mask in place. Each output pixel covers
    /// exactly k × k samples. Unlike HALFTONE, this cannot ring past either
    /// the foreground or background colour at a high-contrast edge.
    pub unsafe fn blend_mask(&mut self, dc: HDC, r: RECT, k: i32, ink: u32) -> bool {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if !(2..=4).contains(&k)
            || w.checked_mul(k) != Some(self.w)
            || h.checked_mul(k) != Some(self.h)
        {
            return false;
        }
        GdiFlush();
        let stride = self.w as usize;
        let bits =
            std::slice::from_raw_parts_mut(self.bits.cast::<u32>(), stride * self.h as usize);
        let k = k as usize;
        let n = (k * k) as u32;
        // Scan top to bottom and left to right, so output never overwrites
        // a future input block. Keep the DIB stride for the final 1:1 blit.
        for y in 0..h as usize {
            for x in 0..w as usize {
                let start = (y * stride + x) * k;
                let mut sum = 0;
                for row in 0..k {
                    let i = start + row * stride;
                    for &v in &bits[i..i + k] {
                        sum += v & 255;
                    }
                }
                let a = (sum + n / 2) / n;
                let channel = |shift: u32| (((ink >> shift) & 255) * a + 127) / 255;
                bits[y * stride + x] = a << 24 | channel(0) << 16 | channel(8) << 8 | channel(16);
            }
        }
        GdiAlphaBlend(
            dc,
            r.left,
            r.top,
            w,
            h,
            self.dc,
            0,
            0,
            w,
            h,
            BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            },
        ) != 0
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
    pub(crate) unsafe fn pixels(&self) -> &[u32] {
        GdiFlush();
        std::slice::from_raw_parts(self.bits.cast(), (self.w * self.h) as usize)
    }
    pub(crate) unsafe fn from_pixels(w: i32, h: i32, pixels: &[u32]) -> Result<Self, String> {
        let image = Self::new(w, h)?;
        if pixels.len() != (w * h) as usize {
            return Err("Invalid pixel data".into());
        }
        copy_nonoverlapping(pixels.as_ptr(), image.bits.cast(), pixels.len());
        Ok(image)
    }
    /// Scan a bounded strip of the DIB without a GetPixel round trip per sample.
    pub unsafe fn blank_until(&self, strip: RECT, paper: u32) -> i32 {
        GdiFlush();
        let pixels =
            std::slice::from_raw_parts(self.bits.cast::<u32>(), (self.w * self.h) as usize);
        let bg = crate::theme::rgb(paper);
        for x in strip.left.max(0)..strip.right.min(self.w) {
            for y in strip.top.max(0)..strip.bottom.min(self.h) {
                let c = pixels[(y * self.w + x) as usize];
                if [0, 8, 16]
                    .into_iter()
                    .any(|s| ((c >> s) & 255u32).abs_diff((bg >> s) & 255) > 6)
                {
                    return x;
                }
            }
        }
        strip.right.min(self.w)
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
        copy_bytes(owner, 8, &bytes[14..])
    }
}

pub unsafe fn copy_unicode(owner: HWND, text: &str) -> bool {
    if text.is_empty() || text.contains('\0') {
        return false;
    }
    let data = wide(text);
    copy_bytes(
        owner,
        13,
        std::slice::from_raw_parts(data.as_ptr().cast(), std::mem::size_of_val(data.as_slice())),
    )
}

unsafe fn copy_bytes(owner: HWND, format: u32, bytes: &[u8]) -> bool {
    let len = bytes.len();
    let mem = GlobalAlloc(GMEM_MOVEABLE, len);
    if mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(mem);
    if ptr.is_null() {
        GlobalFree(mem);
        return false;
    }
    copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), len);
    GlobalUnlock(mem);
    if OpenClipboard(owner) == 0 {
        GlobalFree(mem);
        return false;
    }
    let ok = EmptyClipboard() != 0 && !SetClipboardData(format, mem).is_null();
    CloseClipboard();
    if !ok {
        GlobalFree(mem);
    }
    ok
}
fn overlaps(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}
pub type Line = ([i32; 4], String, String);
mod table;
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
        crate::theme::round(
            im.dc,
            tag.bounds,
            (tag.px / 4).clamp(3, 6),
            0x00fff1de,
            0x00fff1de,
        );
        let text = wide(&lines[i].2);
        if smooth_text(
            im.dc,
            tag.content(),
            &text,
            tag.px,
            true,
            0x0094470b,
            tag.flags,
        ) {
            continue;
        }
        let old = font(im.dc, tag.px, true);
        SetTextColor(im.dc, 0x0094470b);
        SetBkMode(im.dc, TRANSPARENT as i32);
        let mut content = tag.content();
        DrawTextW(im.dc, text.as_ptr(), -1, &mut content, tag.flags);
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
    // Support callers without a full OCR snapshot.
    let boxes = sources.iter().copied().chain(
        lines
            .iter()
            .filter(|_| sources.is_empty())
            .map(|line| line.0),
    );
    let tables = table::detect(boxes.clone(), im.w, im.h);
    let mut used: Vec<_> = boxes.map(reserved).collect();
    lines
        .iter()
        .map(|(src, original, s)| {
            let cell = tables.cells.get(src);
            if cell.is_some() && original.trim() == s.trim() {
                return None;
            }
            let slot = |bounds| {
                !used.iter().any(|u| overlaps(bounds, *u))
                    && cell.map_or_else(
                        || !tables.bands.iter().any(|band| overlaps(bounds, *band)),
                        |cell| {
                            bounds.left >= cell.left
                                && bounds.right <= cell.right
                                && bounds.top >= cell.top
                                && bounds.bottom <= cell.bottom
                        },
                    )
            };
            let tag = place(im, *src, s, slot)?;
            used.push(tag.bounds);
            Some(tag)
        })
        .collect()
}
unsafe fn place(im: &Image, src: [i32; 4], s: &str, slot: impl Fn(RECT) -> bool) -> Option<Tag> {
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
            let result = measure_and_place(im, src, &t, &slot, px, phase);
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
    slot: &impl Fn(RECT) -> bool,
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
                && slot(bounds))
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

    #[test]
    fn repeated_table_rows_keep_tags_in_their_cell() {
        unsafe {
            let im = Image::new(720, 280).unwrap();
            let cells: Vec<_> = (0..4)
                .flat_map(|i| {
                    let y = 54 + i * 30;
                    [[25, y, 95, y + 25], [230, y, 280, y + 25]]
                })
                .collect();
            let lines = vec![
                (cells[0], "测量".into(), "Time".into()),
                (
                    cells[1],
                    "耗时".into(),
                    "The translator reports a particularly long latency measurement here".into(),
                ),
                ([25, 25, 180, 52], "测试".into(), "Testing results".into()),
            ];
            let tags = layout(&im, &lines, &cells);
            let first = &tags[0].as_ref().unwrap().bounds;
            assert!(first.top >= 56 && first.bottom <= 77 && first.right < 230);
            assert!(tags[1].is_none());
            if let Some(tag) = &tags[2] {
                assert!(tag.bounds.bottom <= 54 || tag.bounds.top >= 169);
            }
        }
    }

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
    fn capture_text_edges() {
        unsafe {
            let _fonts = crate::fonts::PrivateFonts::load();
            let check = |name: &str, im: &Image, y: i32| {
                GdiFlush();
                let pixels =
                    std::slice::from_raw_parts(im.bits.cast::<u32>(), (im.w * im.h) as usize);
                let mut shades = std::collections::HashSet::new();
                for v in &pixels[(y * im.w) as usize..] {
                    shades.insert((v >> 8) & 255);
                }
                eprintln!("{name} green levels {}", shades.len());
                assert!(shades.len() > 24, "{name} has too few edge tones");
                if let Some(dir) = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT") {
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(
                        std::path::PathBuf::from(dir).join(format!("{name}.bmp")),
                        im.bmp(),
                    )
                    .unwrap();
                }
            };
            let im = Image::new(420, 100).unwrap();
            fill(im.dc, rect(0, 0, 420, 100), 0xffffff);
            let data = vec![
                (
                    [8, 8, 118, 28],
                    "Settings".into(),
                    "显示设置 Display settings".into(),
                ),
                (
                    [8, 54, 80, 74],
                    "Search".into(),
                    "搜索术语 Search glossary".into(),
                ),
            ];
            assert!(annotate(&im, &data).is_empty());
            check("aa-inline", &im, 0);
            let im = Image::new(420, 75).unwrap();
            fill(im.dc, rect(0, 0, 420, 75), 0xffffff);
            let lines = vec![(
                [2, 1, 419, 74],
                "A sentence that wraps into another line".into(),
                "翻译完成后，选择双语视图查看原文和译文。Switch views to compare.".into(),
            )];
            let (sheet, omitted) =
                crate::reading::bilingual(im, &lines, &[[2, 1, 419, 37], [4, 37, 418, 74]], true);
            assert!(omitted.is_empty());
            assert!(sheet.h > 75);
            check("aa-reading", &sheet, 76);
            let im = Image::new(260, 78).unwrap();
            fill(im.dc, rect(0, 0, 260, 78), 0xffffff);
            let lines = vec![(
                [8, 8, 250, 68],
                "Description".into(),
                "从当前窗口选择一段文字，查看中文和英文翻译。".into(),
            )];
            assert!(
                crate::replacement::render(&im, &lines, &[[8, 8, 250, 36], [8, 38, 250, 68]])
                    .is_empty()
            );
            check("aa-replace", &im, 0);
        }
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
