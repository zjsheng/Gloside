use crate::engine::Block;

const HEADER: usize = 54;
const OVERLAP: usize = 192;

fn same_line(a: &[i32; 4], b: &[i32; 4]) -> bool {
    let width = (a[2] - a[0]).max(b[2] - b[0]);
    let height = (a[3] - a[1]).max(b[3] - b[1]);
    let dx = a[2].min(b[2]) - a[0].max(b[0]);
    let dy = a[3].min(b[3]) - a[1].max(b[1]);
    dx * 3 >= width * 2 && dy * 3 >= height * 2
}

// Image::bmp supplies a top-down 32-bit frame. Bound the OCR detector's input
// or it shrinks an entire long screenshot until small glyphs disappear.
pub(crate) fn recognize(
    bmp: &[u8],
    mut read: impl FnMut(&[u8]) -> Result<Vec<Block>, String>,
) -> Result<Vec<Block>, String> {
    let dims = || {
        let w = i32::from_le_bytes(bmp.get(18..22)?.try_into().ok()?);
        let h = i32::from_le_bytes(bmp.get(22..26)?.try_into().ok()?);
        if w <= 0 || h >= 0 || !bmp.starts_with(b"BM") || bmp.get(28..30)? != [32, 0] {
            return None;
        }
        let h = h.unsigned_abs() as usize;
        let stride = (w as usize).checked_mul(4)?;
        let len = HEADER.checked_add(stride.checked_mul(h)?)?;
        (bmp.len() == len).then_some((w as usize, h, stride))
    };
    let (width, height, stride) = dims().ok_or("Invalid screenshot data")?;
    let tile_height = (1280 * 1280 / width).clamp(480, 1184);
    if height <= tile_height {
        return read(bmp);
    }
    let mut found: Vec<(Block, i32)> = Vec::new();
    let mut tile = Vec::with_capacity(HEADER + stride * tile_height);
    let mut top = 0;
    loop {
        let bottom = (top + tile_height).min(height);
        let rows = bottom - top;
        let bytes = stride * rows;
        tile.clear();
        tile.extend_from_slice(&bmp[..HEADER]);
        tile[2..6].copy_from_slice(&((HEADER + bytes) as u32).to_le_bytes());
        tile[22..26].copy_from_slice(&(-(rows as i32)).to_le_bytes());
        tile[34..38].copy_from_slice(&(bytes as u32).to_le_bytes());
        tile.extend_from_slice(&bmp[HEADER + stride * top..HEADER + stride * bottom]);
        let previous = found.len();
        for mut line in read(&tile)? {
            let upper = if top == 0 { rows as i32 } else { line.rect[1] };
            let lower = if bottom == height { rows as i32 } else { rows as i32 - line.rect[3] };
            let margin = upper.min(lower);
            // A tile touching only part of a row cannot contribute it. Its
            // neighbour has the full row inside the overlap.
            if margin < 4 {
                continue;
            }
            line.rect[1] += top as i32;
            line.rect[3] += top as i32;
            if let Some(existing) = found[..previous]
                .iter_mut()
                .find(|(old, _)| same_line(&old.rect, &line.rect))
            {
                if margin > existing.1 {
                    *existing = (line, margin);
                }
            } else {
                found.push((line, margin));
            }
        }
        if bottom == height {
            break;
        }
        top = bottom - OVERLAP;
    }
    found.sort_unstable_by_key(|(line, _)| (line.rect[1], line.rect[0]));
    Ok(found.into_iter().map(|(line, _)| line).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_tiles_keep_complete_rows_once_in_original_coordinates() {
        let (width, height) = (320usize, 2700usize);
        let stride = width * 4;
        let mut bmp = vec![0; HEADER + stride * height];
        bmp[..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&(width as i32).to_le_bytes());
        bmp[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
        bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
        for (y, row) in bmp[HEADER..].chunks_exact_mut(stride).enumerate() {
            row[..4].copy_from_slice(&(y as i32).to_le_bytes());
        }
        let lines = [(0, 20), (987, 1007), (1100, 1120), (1177, 1197), (2690, 2700)];
        let mut calls = 0;
        let result = recognize(&bmp, |tile| {
            calls += 1;
            let top = i32::from_le_bytes(tile[HEADER..HEADER + 4].try_into().unwrap());
            let height = -i32::from_le_bytes(tile[22..26].try_into().unwrap());
            Ok(lines
                .into_iter()
                .filter_map(|(start, end)| {
                    let y = (start - top).max(0);
                    let b = (end - top).min(height);
                    (y < b).then(|| Block {
                        rect: [10, y, 200, b],
                        text: start.to_string(),
                    })
                })
                .collect())
        }).unwrap();
        assert_eq!(calls, 3);
        assert_eq!(
            result.into_iter().map(|b| (b.rect[1], b.rect[3])).collect::<Vec<_>>(),
            lines
        );
    }
}
