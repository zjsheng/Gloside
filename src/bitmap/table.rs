use super::{rect, RECT};
use std::collections::HashMap;

type Bounds = [i32; 4];

#[derive(Default)]
pub(super) struct Tables {
    pub cells: HashMap<Bounds, RECT>,
    pub bands: Vec<RECT>,
}

fn height(b: Bounds) -> i32 {
    b[3] - b[1]
}

fn middle(b: Bounds) -> i32 {
    b[1] + height(b) / 2
}

fn same_row(a: Bounds, b: Bounds) -> bool {
    let overlap = a[3].min(b[3]) - a[1].max(b[1]);
    overlap * 2 >= height(a).min(height(b))
        && (middle(a) - middle(b)).abs() * 2 <= height(a).min(height(b))
}

fn adjacent_rows(a: &[Bounds], b: &[Bounds]) -> bool {
    a.len() >= 2
        && a.len() == b.len()
        && (0..=2 * height(a[0]).min(height(b[0]))).contains(&(middle(b[0]) - middle(a[0])))
        && [a, b].iter().all(|row| row.windows(2).all(|p| p[0][2] < p[1][0]))
        && a.iter().zip(b).all(|(&a, &b)| {
            // Numeric columns often align on their right edge.
            (a[0] - b[0]).abs().min((a[2] - b[2]).abs()) <= height(a).min(height(b))
        })
}

pub(super) fn detect(sources: impl Iterator<Item = Bounds>, width: i32, height_limit: i32) -> Tables {
    let mut boxes: Vec<_> = sources
        .filter(|&[l, t, r, b]| l >= 0 && t >= 0 && l < r && r <= width && t < b && b <= height_limit)
        .collect();
    boxes.sort_unstable_by_key(|&b| (middle(b), b[0]));
    let mut rows: Vec<Vec<Bounds>> = Vec::new();
    for b in boxes {
        if let Some(row) = rows.last_mut().filter(|row| same_row(row[0], b)) {
            row.push(b);
        } else {
            rows.push(vec![b]);
        }
    }
    for row in &mut rows {
        row.sort_unstable_by_key(|b| b[0]);
    }

    let mut tables = Tables::default();
    let mut start = 0;
    while start + 1 < rows.len() {
        let mut end = start + 1;
        while end < rows.len() && adjacent_rows(&rows[end - 1], &rows[end]) {
            end += 1;
        }
        // Match repeating columns over three rows so side-by-side buttons
        // and one-off multi-column headings retain normal placement.
        if end - start >= 3 {
            let boxes = rows[start..end].iter().flatten();
            let top = boxes.clone().map(|b| b[1]).min().unwrap();
            let bottom = boxes.map(|b| b[3]).max().unwrap();
            tables.bands.push(rect(0, top, width, bottom - top));
            for row in &rows[start..end] {
                for (i, &[x, y, r, b]) in row.iter().enumerate() {
                    let edge = row.get(i + 1).map_or_else(
                        || (x + (x - row[i - 1][0])).max(r).min(width),
                        |next| next[0] - height(row[i]) / 2,
                    );
                    tables.cells.insert(
                        [x, y, r, b],
                        rect(x, y + 2, (edge - x).max(0), (b - y - 4).max(0)),
                    );
                }
            }
        }
        start = end;
    }
    tables
}
