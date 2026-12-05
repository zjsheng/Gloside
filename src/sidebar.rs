//! A narrow list has almost no white space between labels. Give it a
//! separate translated column, keeping each label at its original baseline.
use crate::bitmap::*;
use crate::theme::rgb;
use windows_sys::Win32::Graphics::Gdi::*;

type Bounds = [i32; 4];

pub fn is_list(rows: impl Iterator<Item = Bounds>) -> bool {
    let rows: Vec<_> = rows.collect();
    if !(5..=512).contains(&rows.len()) {
        return false;
    }
    let left = rows.iter().map(|r| r[0]).min().unwrap();
    let right = rows.iter().map(|r| r[2]).max().unwrap();
    let height = rows.last().unwrap()[3] - rows[0][1];
    height > right - left
        && rows.windows(2).all(|p| p[0][3] <= p[1][1])
        && rows
            .iter()
            .all(|&[x, y, r, b]| b > y && r > x && x - left <= (b - y) * 3)
        && rows
            .iter()
            .filter(|r| r[2] - r[0] <= 14 * (r[3] - r[1]))
            .count()
            * 4
            >= rows.len() * 3
        && rows
            .windows(2)
            .filter(|p| (p[1][1] - p[0][3]) * 2 >= p[0][3] - p[0][1])
            .count()
            * 3
            >= rows.len() * 2
}

pub unsafe fn replace(
    im: &Image,
    lines: &[Line],
    sources: &[Bounds],
    screen_w: i32,
) -> Option<Image> {
    let cut = lines.iter().map(|l| l.0[2]).max()? + 4;
    if sources.iter().any(|s| {
        (s[0] < cut && s[2] > cut)
            || lines
                .iter()
                .any(|(r, _, _)| s != r && s[1] < r[3] && s[3] > r[1] && s[0] < cut)
    }) {
        return None;
    }
    render(im, lines, screen_w, true)
}

pub unsafe fn render(im: &Image, lines: &[Line], screen_w: i32, replace: bool) -> Option<Image> {
    if im.h <= im.w
        || !is_list(lines.iter().map(|l| l.0))
        || lines.iter().any(|([x, y, r, b], _, t)| {
            *x < 0 || *y < 0 || *r > im.w || *b > im.h || t.trim().is_empty() || t.contains('\0')
        })
    {
        return None;
    }
    let mut heights: Vec<_> = lines.iter().map(|l| l.0[3] - l.0[1]).collect();
    heights.sort_unstable();
    let px = (heights[heights.len() / 2] * 7 / 8).clamp(14, 24);
    let pad = px;
    let available = (screen_w - im.w - 2 * pad).min(px * 35);
    if available < px * 9 {
        return None;
    }
    const K: i32 = 3;
    const FLAGS: u32 = DT_WORDBREAK | DT_NOPREFIX | DT_LEFT;
    let mut width = 14 * px;
    let mut plan = Vec::with_capacity(lines.len());
    let mut top = 0;
    let mut indents: Vec<_> = lines.iter().map(|l| l.0[0]).collect();
    indents.sort_unstable();
    let indent = indents[indents.len() / 2];
    let cut = lines.iter().map(|l| l.0[2]).max()? + 4;
    if replace && (cut >= im.w || lines.windows(2).any(|w| w[1].0[1] - w[0].0[3] < 4)) {
        return None;
    }
    let mut extra = 0;
    for (i, (r, _, s)) in lines.iter().enumerate() {
        let face = crate::fonts::label_face(im.dc, s.is_ascii(), false);
        let value = wide(s.trim());
        let old = select_type(im.dc, px * K, face);
        let mut m = rect(0, 0, available * K, 0);
        let h = DrawTextW(im.dc, value.as_ptr(), -1, &mut m, FLAGS | DT_CALCRECT);
        unfont(im.dc, old);
        if h <= 0 || m.right > available * K {
            return None;
        }
        width = width.max((m.right + K - 1) / K);
        let h = (h + K - 1) / K;
        let end = lines.get(i + 1).map_or(im.h, |next| (r[3] + next.0[1]) / 2);
        let y = ((r[1] + r[3] - h) / 2).max(top + 2);
        top = end;
        let grow = (y + h + 3 - end).max(0);
        extra += grow;
        plan.push((y, end, grow, h, face, value));
    }
    let width = width.min(available);
    let expand = if replace {
        (indent + width + pad - cut).max(0)
    } else {
        width + 2 * pad
    };
    let out = Image::new(im.w + expand, im.h + extra).ok()?;
    let paper = rgb(0xf4f8fc);
    fill(out.dc, rect(0, 0, out.w, out.h), paper);
    fill(out.dc, rect(im.w, 0, 1, out.h), rgb(0xcbd9e6));
    let mut start = 0;
    let mut offset = 0;
    for ((y, end, grow, h, face, value), ([x, t, r, b], source, target)) in
        plan.into_iter().zip(lines)
    {
        let mut tx = im.w + pad;
        let mut ink = rgb(0x164e80);
        if replace {
            // Widen only a verified clear gutter. Copy the scrollbar, margin,
            // and anything to its right without rescaling those pixels.
            if BitBlt(
                out.dc,
                0,
                start + offset,
                cut,
                end - start,
                im.dc,
                0,
                start,
                SRCCOPY,
            ) == 0
                || BitBlt(
                    out.dc,
                    cut + expand,
                    start + offset,
                    im.w - cut,
                    end - start,
                    im.dc,
                    cut,
                    start,
                    SRCCOPY,
                ) == 0
                || (expand > 0
                    && StretchBlt(
                        out.dc,
                        cut,
                        start + offset,
                        expand,
                        end - start,
                        im.dc,
                        cut - 1,
                        start,
                        1,
                        end - start,
                        SRCCOPY,
                    ) == 0)
            {
                return None;
            }
            let bg = GetPixel(im.dc, cut - 1, (t + b) / 2);
            if im.blank_until(rect(r + 2, *t, cut - r - 2, b - t), bg) < cut {
                return None;
            }
            tx = *x;
            // OCR sometimes includes a folder icon. A gap before the shared
            // text indent lets us preserve that icon, including its outline.
            if indent - x >= px
                && indent < *r
                && im.blank_until(rect(indent - 5, *t, 5, b - t), bg) == indent
            {
                tx = indent;
            }
            if tx + width > cut + expand {
                return None;
            }
            if (bg & 255) + ((bg >> 8) & 255) * 2 + ((bg >> 16) & 255) < 512 {
                ink = rgb(0xf0f4f8);
            } else {
                ink = rgb(0x263442);
            }
            if source.trim() != target.trim() {
                fill(
                    out.dc,
                    rect(tx - 1, t + offset - 1, r - tx + 3, b - t + 2),
                    bg,
                );
            }
        } else if BitBlt(
            out.dc,
            0,
            start + offset,
            im.w,
            end - start,
            im.dc,
            0,
            start,
            SRCCOPY,
        ) == 0
        {
            return None;
        }
        if grow > 0
            && StretchBlt(
                out.dc,
                0,
                end + offset,
                out.w,
                grow,
                out.dc,
                0,
                end + offset - 1,
                out.w,
                1,
                SRCCOPY,
            ) == 0
        {
            return None;
        }
        let y = y + offset;
        offset += grow;
        start = end;
        if replace && source.trim() == target.trim() {
            continue;
        }
        let mut mask = Image::new(width * K, h * K).ok()?;
        let mut area = rect(0, 0, mask.w, mask.h);
        fill(mask.dc, area, 0);
        let old = select_type(mask.dc, px * K, face);
        SetTextColor(mask.dc, 0xffffff);
        SetBkMode(mask.dc, TRANSPARENT as i32);
        let drawn = DrawTextW(mask.dc, value.as_ptr(), -1, &mut area, FLAGS);
        unfont(mask.dc, old);
        if drawn <= 0 || drawn > mask.h || !mask.blend_mask(out.dc, rect(tx, y, width, h), K, ink) {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn labels() -> Vec<Line> {
        (0..8)
            .map(|i| {
                let y = 10 + i * 32;
                (
                    [18, y, 166, y + 16],
                    "研究如何改进应用界面的布局".into(),
                    format!("Review the current user interface layout {i}"),
                )
            })
            .collect()
    }
    #[test]
    fn independent_menu_entries_do_not_become_one_sentence() {
        let rows: Vec<_> = (0..7)
            .map(|i| {
                let y = i * 31;
                crate::engine::Block {
                    rect: [39, y, 230, y + 18],
                    text: "研究如何改进应用界面的布局".into(),
                }
            })
            .collect();
        assert_eq!(crate::paragraph::group(rows, true).len(), 7);
    }
    #[test]
    fn separate_rows_preserve_icons_and_every_original_pixel() {
        unsafe {
            let lines = labels();
            let im = Image::new(210, 266).unwrap();
            fill(im.dc, rect(0, 0, 210, 266), 0xffffff);
            fill(im.dc, rect(2, 10, 8, 10), 0x123456);
            fill(im.dc, rect(203, 0, 3, 266), 0x654321);
            let before = im.bmp();
            let out = render(&im, &lines, 900, false).unwrap();
            assert!(out.w > im.w && out.w <= 900 && out.h == im.h);
            assert_eq!(out.crop(rect(0, 0, im.w, im.h)).unwrap().bmp(), before);
            for (r, _, _) in &lines {
                assert!(
                    out.blank_until(rect(im.w + 10, r[1], out.w - im.w - 10, 16), rgb(0xf4f8fc))
                        < out.w
                );
            }
            let replaced = replace(&im, &lines, &[], 900).unwrap();
            assert_eq!(GetPixel(replaced.dc, 4, 12), 0x123456);
            assert_eq!(GetPixel(replaced.dc, replaced.w - 7, 30), 0x654321);
            assert!(replace(&im, &lines, &[[165, 10, 195, 24]], 900).is_none());
            assert_eq!(before, im.bmp());
        }
    }
    #[test]
    fn wrap_when_the_screen_is_narrow_and_reject_grids() {
        unsafe {
            let im = Image::new(210, 266).unwrap();
            let mut lines = labels();
            let out = render(&im, &lines, 390, false).unwrap();
            assert!(out.h > im.h && out.w <= 390);
            lines[1].0 = [172, 10, 200, 26];
            assert!(render(&im, &lines, 900, false).is_none());
        }
    }
}
