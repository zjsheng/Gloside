//! Keep a wrapped passage together when the capture has no useful side margin.
use crate::bitmap::*;
use windows_sys::Win32::Graphics::Gdi::*;

fn passage(line: &Line, sources: &[[i32; 4]], width: i32) -> bool {
    let ([x, y, r, b], src, _) = line;
    let rows = sources
        .iter()
        .filter(|[a, t, c, d]| a >= x && t >= y && c <= r && d <= b)
        .take(2)
        .count();
    rows >= 2 || ((r - x) * 4 >= width * 3 && src.chars().count() >= 42)
}

// Return a complete copyable bitmap. Keep the crop intact and extend only
// the bilingual image, never the original or the replacement.
pub unsafe fn bilingual(
    im: Image,
    lines: &[Line],
    sources: &[[i32; 4]],
    area: bool,
) -> (Image, Vec<usize>) {
    let mut body = Vec::new();
    if area && lines.len() <= 12 {
        for (i, line) in lines.iter().enumerate() {
            if passage(line, sources, im.w) {
                body.push(i);
            }
        }
    }
    if !body.is_empty() && body.len() <= 3 {
        let width = im.w.max(320);
        if let Some((out, top)) = reading_sheet(&im, width, lines, &body) {
            let (indices, labels): (Vec<_>, Vec<_>) = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| !body.contains(i))
                .map(|(i, line)| (i, line.clone()))
                .unzip();
            let mut omitted: Vec<_> = annotate_with_sources(&im, &labels, sources)
                .into_iter()
                .map(|i| indices[i])
                .collect();
            fill(out.dc, rect(0, 0, width, top), 0xffffff);
            if BitBlt(
                out.dc,
                (width - im.w) / 2,
                0,
                im.w,
                im.h,
                im.dc,
                0,
                0,
                SRCCOPY,
            ) != 0
            {
                return (out, omitted);
            }
            omitted.extend(body);
            omitted.sort_unstable();
            return (im, omitted);
        }
    }
    let missing = if sources.is_empty() {
        annotate(&im, lines)
    } else {
        annotate_with_sources(&im, lines, sources)
    };
    (im, missing)
}
unsafe fn reading_sheet(
    im: &Image,
    w: i32,
    lines: &[Line],
    indices: &[usize],
) -> Option<(Image, i32)> {
    let px = (w / 32).clamp(17, 25);
    let limit = (w - 48).min(px * 34);
    let flags = DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
    let old = font(im.dc, px, false);
    let mut paragraphs = vec![];
    let mut y = im.h + 18;
    for &idx in indices {
        let s = wide(&lines[idx].2);
        let measure = |width| {
            let mut bounds = rect(0, 0, width, 0);
            let height = DrawTextW(im.dc, s.as_ptr(), -1, &mut bounds, flags | DT_CALCRECT);
            (height > 0 && bounds.right <= width).then_some(height)
        };
        let Some(height) = measure(limit) else {
            unfont(im.dc, old);
            return None;
        };
        let (mut low, mut high) = (limit / 2, limit);
        while low < high {
            let mid = (low + high) / 2;
            if measure(mid) == Some(height) {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        let tw = (high + 4).min(limit);
        paragraphs.push((s, rect((w - tw) / 2, y, tw, height)));
        y += height + 16;
    }
    unfont(im.dc, old);
    let out = Image::new(w, y + 2).ok()?;
    fill(out.dc, rect(0, im.h, w, out.h - im.h), 0x00fff9f3);
    fill(out.dc, rect(0, im.h, w, 1), 0x00ebded1);
    let old = font(out.dc, px, false);
    SetBkMode(out.dc, TRANSPARENT as i32);
    SetTextColor(out.dc, 0x00633e1d);
    for (s, mut bounds) in paragraphs {
        if !smooth_text(out.dc, bounds, &s, px, false, 0x00633e1d, flags) {
            DrawTextW(out.dc, s.as_ptr(), -1, &mut bounds, flags);
        }
    }
    unfont(out.dc, old);
    Some((out, im.h))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tight_paragraph_keeps_every_original_pixel() {
        unsafe {
            let im = Image::new(420, 75).unwrap();
            fill(im.dc, rect(0, 0, 420, 75), 0x00442311);
            let before = im.bmp();
            let lines = vec![(
                [2, 1, 419, 74],
                "A sentence that wraps into another line".into(),
                "译文应当连在一起显示，在下一行继续，而不散落在选区四周。".into(),
            )];
            let (out, n) = bilingual(im, &lines, &[[2, 1, 419, 37], [4, 37, 418, 74]], true);
            assert!(n.is_empty());
            assert!(out.h > 75);
            assert_eq!(out.crop(rect(0, 0, 420, 75)).unwrap().bmp(), before);
        }
    }
}
