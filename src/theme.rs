use crate::bitmap::*;
use std::cell::RefCell;
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
pub const fn rgb(hex: u32) -> u32 {
    (hex & 0xff00) | (hex >> 16) | ((hex & 255) << 16)
}

/// A 1px inside stroke. Filled controls whose border matches the background
/// use the same coverage mask as circles and pills.
pub unsafe fn round(dc: HDC, r: RECT, radius: i32, bg: u32, border: u32) {
    shape(dc, r, radius, i32::from(bg != border), Some(bg), border);
}

/// Draw entirely inside r, preserving both the outside corners and the centre.
pub unsafe fn outline(dc: HDC, r: RECT, radius: i32, width: i32, color: u32) {
    if width > 0 {
        shape(dc, r, radius, width, None, color);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Corner {
    radius: i32,
    stroke: i32,
    fill: Option<u32>,
    edge: u32,
}

thread_local! {
    // Corners are independent of control width. Bound the cache even while
    // the window is being resized continuously across different DPI scales.
    static CORNERS: RefCell<Vec<(Corner, Image)>> = const { RefCell::new(Vec::new()) };
}

impl Corner {
    /// Number of covered subpixels. Only cells touching the arc need sampling.
    fn coverage(x: i32, y: i32, r: i32) -> u32 {
        if r <= 0 || x * x + y * y >= r * r {
            return 0;
        }
        if (x + 1) * (x + 1) + (y + 1) * (y + 1) <= r * r {
            return 64;
        }
        let mut hits = 0;
        for u in 0..8 {
            for v in 0..8 {
                let a = x * 16 + 2 * u + 1;
                let b = y * 16 + 2 * v + 1;
                hits += u32::from(a * a + b * b <= r * r * 256);
            }
        }
        hits
    }

    fn pixel(self, x: i32, y: i32) -> u32 {
        let outer = Self::coverage(x, y, self.radius);
        let inner = if self.stroke == 0 {
            outer
        } else {
            Self::coverage(x, y, self.radius - self.stroke)
        };
        let edge = outer - inner;
        let fill = if self.fill.is_some() { inner } else { 0 };
        // GdiAlphaBlend expects premultiplied BGRA; Win32 colours are COLORREF.
        let channel = |shift: u32| {
            let fg = (self.edge >> shift) & 255;
            let bg = (self.fill.unwrap_or(0) >> shift) & 255;
            (edge * fg + fill * bg + 32) / 64
        };
        let alpha = ((edge + fill) * 255 + 32) / 64;
        alpha << 24 | channel(0) << 16 | channel(8) << 8 | channel(16)
    }

    unsafe fn tile(self) -> Option<Image> {
        let n = self.radius * 2;
        let image = Image::new(n, n).ok()?;
        // This is our own newly allocated 32-bit DIB, never the destination
        // DC. No assumptions about the destination's format or clip region.
        let mut bm: BITMAP = std::mem::zeroed();
        let size = std::mem::size_of::<BITMAP>() as i32;
        if GetObjectW(
            GetCurrentObject(image.dc, OBJ_BITMAP as _),
            size,
            (&mut bm as *mut BITMAP).cast(),
        ) != size
            || bm.bmBits.is_null()
            || bm.bmWidthBytes != n * 4
            || bm.bmHeight != n
        {
            return None;
        }
        let pixels = std::slice::from_raw_parts_mut(bm.bmBits.cast::<u32>(), (n * n) as usize);
        for y in 0..self.radius {
            for x in 0..self.radius {
                let pixel = self.pixel(self.radius - 1 - x, self.radius - 1 - y);
                for index in [
                    y * n + x,
                    y * n + n - 1 - x,
                    (n - 1 - y) * n + x,
                    (n - y) * n - 1 - x,
                ] {
                    pixels[index as usize] = pixel;
                }
            }
        }
        Some(image)
    }

    unsafe fn paint(self, dc: HDC, r: RECT) -> bool {
        CORNERS.with(|cache| {
            let mut cache = cache.borrow_mut();
            let tile = if let Some((_, image)) = cache.iter().find(|(key, _)| *key == self) {
                image
            } else {
                let Some(image) = self.tile() else {
                    return false;
                };
                if cache.len() >= 48 {
                    cache.remove(0);
                }
                cache.push((self, image));
                &cache.last().unwrap().1
            };
            let k = self.radius;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            for (x, sx) in [(r.left, 0), (r.right - k, k)] {
                for (y, sy) in [(r.top, 0), (r.bottom - k, k)] {
                    if GdiAlphaBlend(dc, x, y, k, k, tile.dc, sx, sy, k, k, blend) == 0 {
                        return false;
                    }
                }
            }
            true
        })
    }
}

unsafe fn shape(dc: HDC, r: RECT, radius: i32, width: i32, bg: Option<u32>, border: u32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let half = w.min(h) / 2;
    let k = radius.clamp(0, half);
    let s = width.min(half);
    let key = Corner {
        radius: k,
        stroke: s,
        fill: bg,
        edge: border,
    };
    if k > 0 && (k > 128 || !key.paint(dc, r)) {
        // Low-resource or unusual DC without alpha blending.
        let pen = CreatePen(PS_SOLID, width.max(1), border);
        let brush = bg.map_or_else(
            || GetStockObject(NULL_BRUSH),
            |color| CreateSolidBrush(color),
        );
        let p = SelectObject(dc, pen);
        let b = SelectObject(dc, brush);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, k * 2, k * 2);
        SelectObject(dc, b);
        SelectObject(dc, p);
        DeleteObject(pen);
        if bg.is_some() {
            DeleteObject(brush);
        }
        return;
    }
    let band = |x: i32, y: i32, w: i32, h: i32, c: u32| {
        if w > 0 && h > 0 {
            fill(dc, rect(x, y, w, h), c);
        }
    };
    // Centre and straight edges are opaque, pixel-aligned GDI fills.
    if let Some(color) = bg {
        band(r.left + k, r.top + s, w - 2 * k, h - 2 * s, color);
        band(r.left + s, r.top + k, k - s, h - 2 * k, color);
        band(r.right - k, r.top + k, k - s, h - 2 * k, color);
    }
    if width > 0 {
        band(r.left + k, r.top, w - 2 * k, width.min(h), border);
        band(
            r.left + k,
            r.bottom - width.min(h),
            w - 2 * k,
            width.min(h),
            border,
        );
        band(r.left, r.top + k, width.min(w), h - 2 * k, border);
        band(
            r.right - width.min(w),
            r.top + k,
            width.min(w),
            h - 2 * k,
            border,
        );
    }
}
/// Track labels in em units so spacing scales with DPI. Limit the size of
/// temporary bitmaps on large displays and leave capture rendering alone.
pub(crate) unsafe fn desktop_line(
    dc: HDC,
    r: RECT,
    s: &str,
    px: i32,
    color: u32,
    face: Typeface,
    align: u32,
    spacing_em: f32,
) {
    // Keep the same text centre while skipping the button's empty margins.
    // This also avoids filtering rules and icons adjacent to the label.
    let mut r = r;
    let v = ((r.bottom - r.top - 2 * px) / 2).max(0);
    r.top += v;
    r.bottom -= v;
    let spare = (r.right - r.left - (s.chars().count() as i32 + 2) * px).max(0);
    match align {
        DT_LEFT => r.right -= spare,
        DT_RIGHT => r.left += spare,
        DT_CENTER => {
            r.left += spare / 2;
            r.right -= spare / 2;
        }
        _ => {}
    }
    let quality = match px {
        0..=24 if face.name == "Georgia" => 3,
        0..=33 => 4,
        34..=48 => 2,
        _ => 1,
    };
    let flags = align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    render(dc, r, s, px, color, face, flags, quality, spacing_em);
}

/// Draw a line measured by the text wrapper with the same 2x font and width.
pub(crate) unsafe fn wrapped_line(dc: HDC, r: RECT, s: &str, px: i32, color: u32, face: Typeface) {
    let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    render(dc, r, s, px, color, face, flags, 2, 0.);
}

unsafe fn render(
    dc: HDC,
    r: RECT,
    s: &str,
    px: i32,
    color: u32,
    face: Typeface,
    flags: u32,
    quality: i32,
    spacing_em: f32,
) {
    if r.right <= r.left || r.bottom <= r.top {
        return;
    }
    let value = wide(s);
    let draw = |target: HDC, mut bounds: RECT, size, ink| {
        let old = select_type(target, size, face);
        let old_spacing = SetTextCharacterExtra(target, (size as f32 * spacing_em).round() as i32);
        SetTextColor(target, ink);
        SetBkMode(target, TRANSPARENT as i32);
        DrawTextW(target, value.as_ptr(), -1, &mut bounds, flags);
        SetTextCharacterExtra(target, old_spacing);
        unfont(target, old);
    };
    // Smooth small labels on low-density displays. Only resample the
    // control's text area, never the captured screen or clipboard image.
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let k = quality;
    if k > 1 && w as i64 * h as i64 * i64::from(k * k) <= 2_000_000 {
        if let Ok(mut buf) = Image::new(w * k, h * k) {
            let full = rect(0, 0, buf.w, buf.h);
            fill(buf.dc, full, 0);
            draw(buf.dc, full, px * k, 0xffffff);
            if buf.blend_mask(dc, r, k, color) {
                return;
            }
        }
    }
    draw(dc, r, px, color);
}
pub unsafe fn glyph(dc: HDC, r: RECT, code: u32, px: i32, color: u32) {
    if let Some(c) = char::from_u32(code) {
        desktop_line(
            dc,
            r,
            &c.to_string(),
            px,
            color,
            Typeface {
                name: "Segoe MDL2 Assets",
                weight: 400,
            },
            DT_CENTER,
            0.,
        );
    }
}
#[cfg(test)]
mod shape_tests {
    use super::*;

    #[test]
    fn toolbar_text_has_soft_edges_without_halos() {
        unsafe {
            let _fonts = crate::fonts::PrivateFonts::load();
            let im = Image::new(140, 38).unwrap();
            let bounds = rect(0, 0, im.w, im.h);
            for (text, bg, ink, bold) in [
                ("复制图片", rgb(0x175c49), rgb(0xffffff), true),
                ("双语", rgb(0xdfe9de), rgb(0x36574c), false),
            ] {
                let face = crate::fonts::label_face(im.dc, false, bold);
                for px in [15, 19, 23, 30] {
                    fill(im.dc, bounds, bg);
                    desktop_line(im.dc, bounds, text, px, ink, face, DT_CENTER, 0.);
                    let mut partial = 0;
                    let bitmap = im.bmp();
                    for pixel in bitmap[54..].chunks_exact(4) {
                        for (v, shift) in pixel.iter().zip([16, 8, 0]) {
                            let a = ((bg >> shift) & 255) as u8;
                            let b = ((ink >> shift) & 255) as u8;
                            assert!((a.min(b).saturating_sub(1)..=a.max(b).saturating_add(1))
                                .contains(v));
                            if v.abs_diff(a) > 8 && v.abs_diff(b) > 8 {
                                partial += 1;
                            }
                        }
                    }
                    assert!(partial > 40, "missing antialiasing at {px}px");
                }
            }
        }
    }

    #[test]
    fn smooth_symmetric_switches_and_dots() {
        unsafe {
            for (w, h, r) in [
                (6, 6, 3),
                (20, 20, 10),
                (51, 26, 13),
                (33, 33, 17),
                (128, 49, 15),
            ] {
                let im = Image::new(w, h).unwrap();
                fill(im.dc, rect(0, 0, w, h), 0);
                round(im.dc, rect(0, 0, w, h), r, 0xffffff, 0xffffff);
                let mut intermediate = 0;
                for y in 0..h {
                    for x in 0..w {
                        let c = GetPixel(im.dc, x, y);
                        assert_eq!(c, GetPixel(im.dc, w - x - 1, y));
                        assert_eq!(c, GetPixel(im.dc, x, h - y - 1));
                        if c > 0 && c < 0xffffff {
                            intermediate += 1;
                        }
                    }
                }
                assert!(intermediate >= 8, "hard corners in {w} x {h}");
                // A radius-3 arc grazes the far corner of the outermost pixel.
                let limit = if r == 3 { 0x080808 } else { 0 };
                assert!(GetPixel(im.dc, 0, 0) <= limit);
                assert_eq!(GetPixel(im.dc, w / 2, h / 2), 0xffffff);
            }
        }
    }

    #[test]
    fn outline_preserves_centre_and_identical_fill_edges() {
        unsafe {
            let im = Image::new(60, 50).unwrap();
            let paper = rgb(0xfff8e0);
            let edge = rgb(0x1257af);
            let r = rect(4, 5, 52, 40);
            fill(im.dc, rect(0, 0, 60, 50), paper);
            let core = rgb(0x11b251);
            fill(im.dc, rect(22, 20, 4, 4), core);
            outline(im.dc, r, 12, 2, edge);
            assert_eq!(GetPixel(im.dc, 4, 5), paper);
            assert_eq!(GetPixel(im.dc, 14, 5), GetPixel(im.dc, 45, 5));
            assert_eq!(GetPixel(im.dc, 4, 20), edge);
            assert_eq!(GetPixel(im.dc, 5, 20), edge);
            assert_eq!(GetPixel(im.dc, 6, 20), paper);
            assert_eq!(GetPixel(im.dc, 22, 20), core);
            assert!((4..16)
                .map(|x| GetPixel(im.dc, x, 5))
                .any(|c| c != edge && c != paper));
            round(im.dc, r, 12, core, edge);
            assert_eq!(GetPixel(im.dc, 4, 20), edge);
            assert_eq!(GetPixel(im.dc, 5, 20), core);
            assert_eq!(GetPixel(im.dc, 11, 20), core);
            assert_eq!(GetPixel(im.dc, 16, 20), core);
        }
    }

    #[test]
    fn clipping_and_viewport_apply_to_corners() {
        unsafe {
            let im = Image::new(40, 40).unwrap();
            fill(im.dc, rect(0, 0, 40, 40), 0);
            IntersectClipRect(im.dc, 0, 0, 20, 40);
            SetViewportOrgEx(im.dc, 6, 10, std::ptr::null_mut());
            round(im.dc, rect(0, 0, 20, 20), 10, 0xffffff, 0xffffff);
            SetViewportOrgEx(im.dc, 0, 0, std::ptr::null_mut());
            SelectClipRgn(im.dc, std::ptr::null_mut());
            assert_eq!(GetPixel(im.dc, 6, 10), 0);
            assert_eq!(GetPixel(im.dc, 6, 20), 0xffffff);
            assert_eq!(GetPixel(im.dc, 21, 13), 0);
            assert_eq!(GetPixel(im.dc, 21, 20), 0);
        }
    }
}
