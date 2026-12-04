//! Draw translated text in the captured bitmap. Never change the source window.
use crate::bitmap::{fill, font, rect, unfont, wide, Image, Line};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};

type Bounds = [i32; 4];

fn inside(outer: Bounds, inner: Bounds) -> bool {
    inner[0] >= outer[0] && inner[1] >= outer[1] && inner[2] <= outer[2] && inner[3] <= outer[3]
}
fn intersects(a: Bounds, b: Bounds) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn luminance(color: u32) -> f32 {
    let channel = |shift: u32| {
        let v = ((color >> shift) & 255) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
}

// OCR boundaries can include a few letters. Sampling all four edges and using
// the median avoids picking an antialiased glyph as the background.
unsafe fn palette(dc: HDC, [x, y, r, b]: Bounds) -> (u32, u32) {
    let (w, h) = (r - x - 1, b - y - 1);
    let mut edges = [0u32; 36];
    for i in 0..9 {
        let xx = x + (2 * i + 1) * w / 18;
        let yy = y + (2 * i + 1) * h / 18;
        edges[i as usize * 4..i as usize * 4 + 4].copy_from_slice(&[
            GetPixel(dc, xx, y),
            GetPixel(dc, xx, b - 1),
            GetPixel(dc, x, yy),
            GetPixel(dc, r - 1, yy),
        ]);
    }
    edges.sort_unstable_by_key(|&c| 3 * (c & 255) + 6 * ((c >> 8) & 255) + (c >> 16 & 255));
    let paper = edges[18];
    let bg = luminance(paper) + 0.05;
    let mut ink = if bg > 0.23 { 0x00261d16 } else { 0xffffff };
    let mut best = 4.5;
    // Keep the original link or label color when it has adequate contrast.
    for j in 1..=5 {
        for i in 1..=17 {
            let color = GetPixel(dc, x + i * w / 18, y + j * h / 6);
            let fg = luminance(color) + 0.05;
            let contrast = fg.max(bg) / fg.min(bg);
            if color != u32::MAX && contrast > best {
                ink = color;
                best = contrast;
            }
        }
    }
    if best == 4.5 && bg / (luminance(ink) + 0.05) < 4.5 && ink != 0xffffff {
        ink = 0;
    }
    (paper, ink)
}

struct Layout {
    px: i32,
    flags: u32,
    bounds: RECT,
}

unsafe fn fit(dc: HDC, area: RECT, text: &[u16], initial: i32) -> Option<Layout> {
    let w = area.right - area.left;
    let h = area.bottom - area.top;
    let measure = |width, flags| {
        let mut bounds = rect(0, 0, width, 0);
        let height = DrawTextW(dc, text.as_ptr(), -1, &mut bounds, flags | DT_CALCRECT);
        (height > 0 && height <= h && bounds.right <= width).then_some(height)
    };
    // Try larger type first. Avoid ellipses, cutting through a word, or
    // reducing a translation to an unreadable size.
    for px in (11..=initial.clamp(11, 56)).rev() {
        let old = font(dc, px, false);
        let single = DT_NOPREFIX | DT_SINGLELINE | DT_CENTER;
        let wrap = DT_NOPREFIX | DT_WORDBREAK | DT_CENTER;
        let result = if let Some(height) = measure(w, single) {
            Some((single, w, height))
        } else if let Some(height) = measure(w, wrap) {
            // Balance the last line by searching for the narrowest measure
            // with the same number of rows. Use that exact width when drawing.
            let (mut lo, mut hi) = (w / 2, w);
            for _ in 0..7 {
                if lo >= hi {
                    break;
                }
                let mid = (lo + hi) / 2;
                if measure(mid, wrap) == Some(height) {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            Some((wrap, hi, height))
        } else {
            None
        };
        unfont(dc, old);
        if let Some((flags, width, height)) = result {
            return Some(Layout {
                px,
                flags,
                bounds: rect(
                    area.left + (w - width) / 2,
                    area.top + (h - height) / 2,
                    width,
                    height,
                ),
            });
        }
    }
    None
}

/// Draw on a disposable copy of the selection. Unfittable labels stay intact
/// and are returned as indices for the bilingual list.
pub unsafe fn render(im: &Image, lines: &[Line], sources: &[Bounds]) -> Vec<usize> {
    let mut missing = vec![];
    for (index, (bounds, _, translated)) in lines.iter().enumerate() {
        let [x, y, r, b] = *bounds;
        let target = translated.trim();
        if x < 0
            || y < 0
            || r > im.w
            || b > im.h
            || r - x < 6
            || b - y < 8
            || target.is_empty()
            || target.contains('\0')
            || lines
                .iter()
                .enumerate()
                .any(|(i, l)| i != index && intersects(*bounds, l.0))
            || sources
                .iter()
                .any(|&src| !inside(*bounds, src) && intersects(*bounds, src))
        {
            missing.push(index);
            continue;
        }
        let mut heights: Vec<_> = sources
            .iter()
            .filter(|&&s| inside(*bounds, s))
            .map(|s| s[3] - s[1])
            .collect();
        heights.sort_unstable();
        let line_height = heights.get(heights.len() / 2).copied().unwrap_or(b - y);
        let desired = (line_height * 4 / 5).clamp(11, 56);
        let t = wide(target);
        let Some(layout) = fit(im.dc, rect(x + 1, y, r - x - 2, b - y), &t, desired) else {
            missing.push(index);
            continue;
        };
        let (bg, fg) = palette(im.dc, *bounds);
        // Cover antialiased descenders just outside the OCR box only
        // when there is clearance from all other text.
        let pad = if heights.len() > 1 { 2 } else { 0 };
        let margin = [
            (x - pad).max(0),
            (y - pad).max(0),
            (r + pad).min(im.w),
            (b + pad).min(im.h),
        ];
        let clear = sources
            .iter()
            .all(|&s| inside(*bounds, s) || !intersects(margin, s))
            && lines
                .iter()
                .enumerate()
                .all(|(j, l)| j == index || !intersects(margin, l.0));
        let [left, top, right, bottom] = if clear { margin } else { *bounds };
        fill(im.dc, rect(left, top, right - left, bottom - top), bg);
        let old = font(im.dc, layout.px, false);
        let old_color = SetTextColor(im.dc, fg);
        let old_mode = SetBkMode(im.dc, TRANSPARENT as i32);
        let mut area = layout.bounds;
        DrawTextW(im.dc, t.as_ptr(), -1, &mut area, layout.flags);
        SetBkMode(im.dc, old_mode);
        SetTextColor(im.dc, old_color);
        unfont(im.dc, old);
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::label;

    #[test]
    fn merged_paragraph_fits_on_multiple_lines() {
        unsafe {
            let im = Image::new(760, 185).unwrap();
            fill(im.dc, rect(0, 0, 760, 185), 0xffffff);
            let sources = [
                [18, 5, 739, 44],
                [8, 48, 752, 88],
                [9, 92, 743, 132],
                [44, 135, 715, 178],
            ];
            let text="通过开放模型，开发者可以创建在云服务器、笔记本电脑和手机上运行的人工智能应用，让用户随时随地使用。";
            let lines = vec![([8, 5, 752, 178], "A paragraph".into(), text.into())];
            let layout = fit(im.dc, rect(9, 5, 742, 173), &wide(text), 32).unwrap();
            assert!(layout.px >= 24 && layout.flags & DT_WORDBREAK != 0);
            assert!(render(&im, &lines, &sources).is_empty());
        }
    }
    #[test]
    fn overlap_is_symmetric_and_checks_both_axes() {
        let body = [352, 320, 1099, 496];
        for (other, expected) in [
            ([478, 114, 585, 142], false),
            ([700, 470, 900, 530], true),
            ([360, 496, 550, 512], false),
        ] {
            assert_eq!(intersects(body, other), expected);
            assert_eq!(intersects(other, body), expected);
        }
    }
    #[test]
    fn dark_label_keeps_contrast_and_neighbor() {
        unsafe {
            let im = Image::new(255, 44).unwrap();
            fill(im.dc, rect(0, 0, 255, 44), 0x00121212);
            label(
                im.dc,
                rect(2, 4, 120, 33),
                "Learn more",
                17,
                0xffffff,
                false,
            );
            label(im.dc, rect(130, 4, 120, 33), "Other", 17, 0xffffff, false);
            let before = im.bmp();
            let other = im.crop(rect(130, 4, 120, 33)).unwrap().bmp();
            let lines = vec![([2, 4, 122, 37], "Learn more".into(), "了解详情".into())];
            let (paper, ink) = palette(im.dc, lines[0].0);
            assert_eq!(paper, 0x00121212);
            assert!(luminance(ink) > 0.8);
            assert!(render(&im, &lines, &[lines[0].0, [130, 4, 250, 37]]).is_empty());
            assert_ne!(im.bmp(), before);
            assert_eq!(other, im.crop(rect(130, 4, 120, 33)).unwrap().bmp());
        }
    }
    #[test]
    fn never_erase_an_unfittable_or_intersecting_source() {
        unsafe {
            let im = Image::new(300, 120).unwrap();
            fill(im.dc, rect(0, 0, 300, 120), 0xffffff);
            let before = im.bmp();
            let lines = vec![
                ([2, 2, 40, 27], "A".into(), "W".repeat(250)),
                ([2, 40, 100, 65], "Open".into(), "打开".into()),
            ];
            assert_eq!(render(&im, &lines, &[[96, 40, 126, 69]]), vec![0, 1]);
            assert_eq!(before, im.bmp());
        }
    }
}
