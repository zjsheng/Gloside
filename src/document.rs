//! Reflow text-only, single-column captures. Preserve every original scanline
//! in bilingual mode. Replacement expands a paragraph instead of shrinking its
//! translation to the dimensions of a single OCR row.
use crate::bitmap::*;
use windows_sys::Win32::Graphics::Gdi::*;

type Bounds = [i32; 4];
const FLAGS: u32 = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_EXTERNALLEADING;

struct Paragraph {
    top: i32,
    bottom: i32,
    text: Vec<u16>,
    face: Typeface,
    px: i32,
    scale: i32,
    height: i32,
    padding: i32,
}

fn contains(a: Bounds, b: Bounds) -> bool {
    a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
}

fn near(a: u32, b: u32) -> bool {
    [0, 8, 16]
        .into_iter()
        .all(|s| ((a >> s) & 255u32).abs_diff((b >> s) & 255) <= 8)
}

// A solid page should dominate the colour samples even on a dense text row.
// Refuse photos, patterned backgrounds and alternating table cells.
unsafe fn paper(im: &Image, left: i32, right: i32, rows: &[Bounds]) -> Option<u32> {
    let mut samples = Vec::new();
    for &[_, top, _, bottom] in rows.iter().step_by((rows.len() / 16).max(1)) {
        for i in 0..19 {
            samples.push(GetPixel(
                im.dc,
                left + (2 * i + 1) * (right - left) / 38,
                top + ((i * 7) % 17) * (bottom - top) / 17,
            ));
        }
    }
    samples.sort_unstable_by_key(|&c| (c & 255) + ((c >> 8) & 255) + ((c >> 16) & 255));
    let bg = samples[samples.len() / 2];
    (bg != u32::MAX && samples.iter().filter(|&&c| near(c, bg)).count() * 2 > samples.len())
        .then_some(bg)
}

pub unsafe fn reflow(
    im: &Image,
    lines: &[Line],
    sources: &[Bounds],
    bilingual: bool,
) -> Option<Image> {
    if im.w < 280 || lines.len() < 3 || sources.len() < 5 || sources.len() > 512 {
        return None;
    }
    let frame = [0, 0, im.w, im.h];
    let mut rows = sources.to_vec();
    rows.sort_unstable_by_key(|r| r[1]);
    if rows
        .iter()
        .any(|&r| !contains(frame, r) || r[2] <= r[0] || r[3] <= r[1])
        || rows.windows(2).any(|pair| pair[0][3] > pair[1][1])
        || rows
            .iter()
            .filter(|r| (r[2] - r[0]) * 3 >= im.w * 2)
            .count()
            < 3
        || lines.iter().filter(|l| l.1.chars().count() >= 24).count() < 2
    {
        return None;
    }
    let mut heights: Vec<_> = rows.iter().map(|r| r[3] - r[1]).collect();
    heights.sort_unstable();
    let typical = heights[heights.len() / 2].clamp(12, 36);
    let left = rows.iter().map(|r| r[0]).min()?;
    let right = rows.iter().map(|r| r[2]).max()?;
    if rows.iter().any(|r| r[0] - left > typical * 2) {
        return None;
    }
    let bg = paper(im, left, right, &rows)?;
    let dark = (bg & 255) + ((bg >> 8) & 255) * 2 + ((bg >> 16) & 255) < 512;
    let ink = crate::theme::rgb(match (dark, bilingual) {
        (true, true) => 0xa5d5ff,
        (true, false) => 0xf1f4f7,
        (false, true) => 0x174d83,
        (false, false) => 0x263344,
    });
    let width = right - left;
    let pad = (typical / 3).clamp(4, 9);
    let mut height = im.h;
    let mut plan = Vec::new();
    let mut last = 0;
    for &(bounds, ref src, ref dst) in lines {
        let [_, y, _, b] = bounds;
        if !contains(frame, bounds) || y < last || dst.trim().is_empty() || dst.contains('\0') {
            return None;
        }
        last = b;
        if src.trim() == dst.trim() {
            continue;
        }
        // Use only confirmed whole rows and split the intervening whitespace
        // at its midpoint to catch glyphs slightly outside each OCR rectangle.
        let first = rows.partition_point(|r| r[3] <= y);
        let end = rows.partition_point(|r| r[1] < b);
        if first >= end
            || rows[first][1] != y
            || rows[end - 1][3] != b
            || rows[first..end].iter().any(|&r| !contains(bounds, r))
        {
            return None;
        }
        let top = (y - pad).max(if first == 0 {
            0
        } else {
            (y + rows[first - 1][3]) / 2
        });
        let bottom = (b + pad).min(if end == rows.len() {
            im.h
        } else {
            (b + rows[end][1]) / 2
        });
        if !bilingual {
            // Never draw a longer line over a neighbouring icon or sidebar.
            for &[x, t, r, d] in &rows[first..end] {
                let e = (r + pad).min(right);
                let a = (x - pad).max(left);
                if im.blank_until(rect(e, t, right - e, d - t), bg) < right
                    || im.blank_until(rect(left, t, a - left, d - t), bg) < a
                {
                    return None;
                }
            }
        }
        let row = rows[first][3] - rows[first][1];
        let title = row * 5 >= typical * 6 && end == first + 1;
        let px = if title {
            row.clamp(17, 32)
        } else {
            typical.clamp(15, 24)
        };
        let scale = if width > 1600 || px > 22 { 2 } else { 3 };
        let face = crate::fonts::label_face(im.dc, dst.is_ascii(), title);
        let text = wide(dst.trim());
        let old = select_type(im.dc, px * scale, face);
        let mut bounds = rect(0, 0, width * scale, 0);
        let h = DrawTextW(im.dc, text.as_ptr(), -1, &mut bounds, FLAGS | DT_CALCRECT);
        unfont(im.dc, old);
        if h <= 0 || bounds.right > width * scale {
            return None;
        }
        let text_height = (h + scale - 1) / scale;
        let padding = if bilingual { pad } else { pad / 2 };
        let occupied = if bilingual { 0 } else { bottom - top };
        height = height.checked_add((text_height + 2 * padding - occupied).max(0))?;
        plan.push(Paragraph {
            top,
            bottom,
            text,
            face,
            px,
            scale,
            height: text_height,
            padding,
        });
    }
    if plan.is_empty() {
        return None;
    }
    let out = Image::new(im.w, height).ok()?;
    let mut cursor = 0;
    let mut offset = 0;
    for p in plan {
        let cut = if bilingual { p.bottom } else { p.top };
        if BitBlt(
            out.dc,
            0,
            cursor + offset,
            im.w,
            p.bottom - cursor,
            im.dc,
            0,
            cursor,
            SRCCOPY,
        ) == 0
        {
            return None;
        }
        let band = (p.height + 2 * p.padding).max(p.bottom - cut);
        let y = cut + offset;
        // Extend the side margins, including any page gutters, while cleaning
        // the whole text column and a few pixels of antialiased glyph edges.
        let extra = band - (p.bottom - cut);
        if extra > 0
            && StretchBlt(
                out.dc,
                0,
                p.bottom + offset,
                im.w,
                extra,
                im.dc,
                0,
                p.bottom - 1,
                im.w,
                1,
                SRCCOPY,
            ) == 0
        {
            return None;
        }
        fill(out.dc, rect(left - pad, y, width + 2 * pad, band), bg);
        let mut mask = Image::new(width * p.scale, p.height * p.scale).ok()?;
        let mut area = rect(0, 0, mask.w, mask.h);
        fill(mask.dc, area, 0);
        let old = select_type(mask.dc, p.px * p.scale, p.face);
        SetBkMode(mask.dc, TRANSPARENT as i32);
        SetTextColor(mask.dc, 0xffffff);
        let drawn = DrawTextW(mask.dc, p.text.as_ptr(), -1, &mut area, FLAGS);
        unfont(mask.dc, old);
        if drawn <= 0
            || drawn > mask.h
            || !mask.blend_mask(
                out.dc,
                rect(left, y + (band - p.height) / 2, width, p.height),
                p.scale,
                ink,
            )
        {
            return None;
        }
        offset += extra;
        cursor = p.bottom;
    }
    if cursor < im.h
        && BitBlt(
            out.dc,
            0,
            cursor + offset,
            im.w,
            im.h - cursor,
            im.dc,
            0,
            cursor,
            SRCCOPY,
        ) == 0
    {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn article() -> (Image, Vec<Line>, Vec<Bounds>) {
        let im = Image::new(440, 180).unwrap();
        fill(im.dc, rect(0, 0, 440, 180), 0xffffff);
        let mut rows = vec![];
        let mut lines = vec![];
        for i in 0..5 {
            let y = 11 + 32 * i;
            let bounds = [18, y, 422, y + 16];
            rows.push(bounds);
            lines.push((bounds, "文章包含完整的长句。".repeat(4),
                "Every paragraph must retain its final sentence and date, including December 31, 2026.".into()));
            fill(im.dc, rect(18, y + 3, 95, 2), 0x111111);
        }
        (im, lines, rows)
    }

    #[test]
    fn dense_article_keeps_each_original_and_grows_for_the_last_translation() {
        unsafe {
            let (im, lines, rows) = article();
            let before = im.bmp();
            let bilingual = reflow(&im, &lines, &rows, true).unwrap();
            let replaced = reflow(&im, &lines, &rows, false).unwrap();
            assert!(bilingual.h > replaced.h && replaced.h > im.h);
            assert_eq!((bilingual.w, replaced.w), (im.w, im.w));
            assert_eq!(im.bmp(), before);
            // Each dark stripe is a sentinel within one original paragraph.
            let preserved = |out: &Image| {
                (0..out.h)
                    .filter(|&y| GetPixel(out.dc, 22, y) == 0x111111)
                    .count()
            };
            assert_eq!(preserved(&bilingual), 10);
            assert_eq!(preserved(&replaced), 0);
            for out in [&bilingual, &replaced] {
                assert!(out.blank_until(rect(18, out.h - 49, 404, 24), 0xffffff) < 422);
            }
        }
    }

    #[test]
    fn separate_columns_and_nontext_obstacles_are_not_overwritten() {
        unsafe {
            let (im, mut lines, mut rows) = article();
            rows[0][2] = 125;
            lines[0].0 = rows[0];
            fill(im.dc, rect(265, 14, 12, 8), 0);
            assert!(reflow(&im, &lines, &rows, false).is_none());
            rows.push([270, 12, 415, 28]);
            assert!(reflow(&im, &lines, &rows, true).is_none());
        }
    }
}
