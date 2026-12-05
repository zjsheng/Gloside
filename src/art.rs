//! Embedded 2x reading-room artwork. Only the current palette is decoded.
use crate::bitmap::Image;
use std::{cell::RefCell, ptr::null_mut};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

const SHEETS: [&[u8]; 3] = [
    include_bytes!("../assets/reading/paper.png"),
    include_bytes!("../assets/reading/white.png"),
    include_bytes!("../assets/reading/dark.png"),
];
const SYMBOLS: [&str; 17] = [
    "swap", "kbd", "gear", "crop", "screen", "cam", "book", "leaf", "info", "prev", "next",
    "minus", "max", "close", "sun", "moon", "footer",
];

// One scaled copy per sprite, not per window size or hover state.
struct Atlas {
    theme: usize,
    sheet: Image,
    scaled: [Option<Image>; SYMBOLS.len() + 2],
}
thread_local! {
    static SHEET: RefCell<Option<Atlas>> = const { RefCell::new(None) };
}

// Windows decodes PNG icon resources as premultiplied BGRA. Preserve the
// alpha channel by drawing at native size onto a cleared 32-bit DIB.
unsafe fn decode(theme: usize) -> Option<Image> {
    let src = SHEETS.get(theme)?;
    let image = Image::new(836, 414).ok()?;
    let icon = CreateIconFromResourceEx(
        src.as_ptr(),
        src.len() as u32,
        1,
        0x30000,
        image.w,
        image.h,
        LR_DEFAULTCOLOR,
    );
    if icon.is_null() {
        return None;
    }
    PatBlt(image.dc, 0, 0, image.w, image.h, BLACKNESS);
    let ok = DrawIconEx(
        image.dc,
        0,
        0,
        icon,
        image.w,
        image.h,
        0,
        null_mut(),
        DI_NORMAL,
    );
    DestroyIcon(icon);
    (ok != 0).then_some(image)
}

// A source interval in integer subpixel units. Shrinking integrates the
// entire target pixel footprint; enlarging integrates a one-pixel interval
// at its centre (linear interpolation, clamped to this sprite).
#[derive(Clone, Copy)]
struct Span {
    lo: usize,
    hi: usize,
    unit: usize,
}
impl Span {
    fn new(i: usize, src: usize, dst: usize) -> Self {
        if src >= dst {
            Self {
                lo: i * src,
                hi: (i + 1) * src,
                unit: dst,
            }
        } else {
            let unit = 2 * dst;
            let lo = ((2 * i + 1) * src)
                .saturating_sub(dst)
                .min((src - 1) * unit);
            Self {
                lo,
                hi: lo + unit,
                unit,
            }
        }
    }
    fn filter(self, pixels: &[[u8; 4]], stride: usize) -> [u8; 4] {
        let mut sum = [0u32; 4];
        let mut left = self.lo;
        while left < self.hi {
            let i = left / self.unit;
            let right = ((i + 1) * self.unit).min(self.hi);
            let pixel = pixels[i * stride];
            for c in 0..4 {
                sum[c] += u32::from(pixel[c]) * (right - left) as u32;
            }
            left = right;
        }
        let total = (self.hi - self.lo) as u32;
        sum.map(|n| ((n + total / 2) / total) as u8)
    }
}

// Image::new selects a top-down 32-bit DIB. Never inspect the destination
// window or a caller-provided HDC. Only this thread touches the atlas.
unsafe fn pixels(image: &mut Image) -> Option<&mut [[u8; 4]]> {
    let mut bm: BITMAP = std::mem::zeroed();
    let size = std::mem::size_of::<BITMAP>() as i32;
    if GetObjectW(
        GetCurrentObject(image.dc, OBJ_BITMAP as u32),
        size,
        (&mut bm as *mut BITMAP).cast(),
    ) != size
        || bm.bmBits.is_null()
        || bm.bmBitsPixel != 32
        || bm.bmWidthBytes != image.w * 4
        || bm.bmHeight != image.h
    {
        return None;
    }
    Some(std::slice::from_raw_parts_mut(
        bm.bmBits.cast(),
        (image.w * image.h) as usize,
    ))
}
unsafe fn resize(
    sheet: &mut Image,
    (x, y, w, h): (i32, i32, i32, i32),
    dw: i32,
    dh: i32,
) -> Option<Image> {
    let mut output = Image::new(dw, dh).ok()?;
    let (dw, dh) = (dw as usize, dh as usize);
    let stride = sheet.w as usize;
    GdiFlush();
    let source = pixels(sheet)?;
    let dest = pixels(&mut output)?;
    let spans: Vec<_> = (0..dw).map(|col| Span::new(col, w as usize, dw)).collect();
    // Filter premultiplied channels including alpha before compositing.
    // Rows never read past the sprite into neighbouring atlas entries.
    let mut rows = vec![[0u8; 4]; dw * h as usize];
    for (row, out) in rows.chunks_exact_mut(dw).enumerate() {
        let line = &source[(y as usize + row) * stride + x as usize..];
        for (pixel, span) in out.iter_mut().zip(&spans) {
            *pixel = span.filter(line, 1);
        }
    }
    for (row, out) in dest.chunks_exact_mut(dw).enumerate() {
        let span = Span::new(row, h as usize, dh);
        for (col, pixel) in out.iter_mut().enumerate() {
            *pixel = span.filter(&rows[col..], dw);
        }
    }
    Some(output)
}

pub unsafe fn paint(dc: HDC, r: RECT, theme: usize, name: &str) {
    let (id, tile) = match name {
        "coast" => (0, (0, 0, 836, 318)),
        "logo" => (1, (0, 318, 96, 96)),
        _ => {
            let Some(i) = SYMBOLS.iter().position(|symbol| *symbol == name) else {
                return;
            };
            (
                i + 2,
                (96 + i as i32 % 15 * 48, 318 + i as i32 / 15 * 48, 48, 48),
            )
        }
    };
    let (dw, dh) = (r.right - r.left, r.bottom - r.top);
    if dw <= 0 || dh <= 0 {
        return;
    }
    SHEET.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().map(|a| a.theme) != Some(theme) {
            *cache = decode(theme).map(|sheet| Atlas {
                theme,
                sheet,
                scaled: std::array::from_fn(|_| None),
            });
        }
        let Some(atlas) = cache.as_mut() else { return };
        let (x, y, w, h) = tile;
        let slot = &mut atlas.scaled[id];
        if slot.as_ref().map(|im| (im.w, im.h)) != Some((dw, dh)) {
            *slot = None;
            if (dw, dh) != (w, h) && dw <= w * 4 && dh <= h * 4 {
                *slot = resize(&mut atlas.sheet, tile, dw, dh);
            }
        }
        let (src, sx, sy, sw, sh) = match slot {
            Some(im) => (im.dc, 0, 0, dw, dh),
            None => (atlas.sheet.dc, x, y, w, h),
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        GdiAlphaBlend(dc, r.left, r.top, dw, dh, src, sx, sy, sw, sh, blend);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::{fill, rect};

    #[test]
    fn resample_blends_edges_without_borrowing_adjacent_pixels() {
        let input = [[0, 0, 0, 0], [16, 96, 128, 255], [255, 255, 255, 255]];
        let at = |i, n| Span::new(i, 2, n).filter(&input, 1);
        assert_eq!(at(0, 1), [8, 48, 64, 128]);
        assert_eq!(at(0, 4), input[0]);
        assert_eq!(at(1, 4), [4, 24, 32, 64]);
        assert_eq!(at(2, 4), [12, 72, 96, 191]);
        assert_eq!(at(3, 4), input[1]);
        assert_eq!(Span::new(0, 3, 2).filter(&input, 1), [5, 32, 43, 85]);
    }
    #[test]
    fn scaled_logo_preserves_transparent_pixels_over_different_backgrounds() {
        unsafe {
            let im = Image::new(144, 144).unwrap();
            for size in [46, 93, 111, 144, 46] {
                let r = rect(0, 0, size, size);
                for bg in [0xff00ff, 0x333333] {
                    fill(im.dc, r, bg);
                    fill(im.dc, rect(1, 0, 1, 1), 0x112233);
                    paint(im.dc, r, 0, "logo");
                    assert_eq!(GetPixel(im.dc, 0, 0), bg);
                    assert_eq!(GetPixel(im.dc, 1, 0), 0x112233);
                    assert_ne!(GetPixel(im.dc, size / 2, size / 2), bg);
                    SHEET.with(|s| {
                        assert_eq!(
                            s.borrow().as_ref().unwrap().scaled[1].as_ref().unwrap().w,
                            size
                        )
                    });
                }
            }
        }
    }
    #[test]
    fn embedded_themes_draw_distinct_skies_and_keep_transparent_corners() {
        unsafe {
            let target = Image::new(418, 159).unwrap();
            let bounds = rect(0, 0, target.w, target.h);
            let mut skies = Vec::new();
            for theme in [0, 1, 2, 0] {
                fill(target.dc, bounds, 0xff00ff);
                paint(target.dc, bounds, theme, "coast");
                assert_eq!(GetPixel(target.dc, 0, 0), 0xff00ff);
                let sky = GetPixel(target.dc, 140, 10);
                assert_ne!(sky, 0xff00ff);
                skies.push(sky);
            }
            assert_eq!(skies[0], skies[3]);
            assert_ne!(skies[0], skies[1]);
            assert_ne!(skies[0], skies[2]);
            assert_ne!(skies[1], skies[2]);
        }
    }
}
