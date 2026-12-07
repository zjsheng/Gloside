use super::{selection, text};
use crate::bitmap::*;
use crate::theme::{rgb, wrapped_line};
use windows_sys::Win32::Graphics::Gdi::*;

// Keep the entire screenshot, including tables and numeric cells. Append all
// source/translation pairs in reading order for a self-contained export.
pub(super) unsafe fn render(im: &Image, lines: &[Line], screen_width: i32, zh: bool) -> Option<Image> {
    let w = im.w.max(320).min(screen_width);
    let pad = (w / 22).clamp(18, 36);
    let width = w - 2 * pad;
    let size = (w / 42).clamp(16, 24);
    let ink = rgb(0x183c35);
    let muted = rgb(0x50635d);
    let rule = rgb(0xd9e3da);
    let limit = 50_000_000 / w;
    let mut y = im.h + pad + size + 21;
    let mut runs = Vec::new();
    let mut separators = Vec::new();
    for (_, source, translation) in lines {
        separators.push(y);
        y += 12;
        for (content, px, strong, color) in [
            (source.as_str(), size - 2, false, muted),
            (translation.as_str(), size, true, ink),
        ] {
            let (rows, face, height) = selection::wrap(im.dc, content, width - 4, px, strong);
            for row in rows {
                let start = row.stops[0].0;
                let end = row.stops.last()?.0;
                let mut bounds = row.bounds;
                bounds.left = pad;
                bounds.right = w - pad;
                bounds.top += y;
                bounds.bottom += y;
                runs.push((&content[start..end], bounds, px, face, color));
            }
            y += height + 5;
            if y >= limit - pad {
                return None;
            }
        }
        y += 9;
    }
    let out = Image::new(w, y + pad).ok()?;
    fill(out.dc, rect(0, 0, w, out.h), rgb(0xfcfdfb));
    if BitBlt(out.dc, (w - im.w) / 2, 0, im.w, im.h, im.dc, 0, 0, SRCCOPY) == 0 {
        return None;
    }
    super::ui_label(
        out.dc,
        rect(pad, im.h + pad, width, size + 12),
        text(zh, "双语对照", "Bilingual transcript"),
        size,
        ink,
        true,
    );
    for top in separators {
        fill(out.dc, rect(pad, top, width, 1), rule);
    }
    for (content, bounds, px, face, color) in runs {
        wrapped_line(out.dc, bounds, content, px, color, face);
    }
    Some(out)
}
