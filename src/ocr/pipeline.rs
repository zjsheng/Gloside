//! PP-OCRv6 Small text detection, bilinear preprocessing and CTC decoding.
use super::runtime::Session;
use serde_json::{json, Value};
use std::collections::VecDeque;
pub type Result<T> = std::result::Result<T, &'static str>;
type Rect = [usize; 4];
struct Bitmap<'a> {
    data: &'a [u8],
    w: usize,
    h: usize,
    stride: usize,
    bpp: usize,
    bottom_up: bool,
}
impl<'a> Bitmap<'a> {
    fn parse(buf: &'a [u8]) -> Result<Self> {
        if buf.len() < 54 || &buf[..2] != b"BM" {
            return Err("not a Windows BMP");
        }
        let word = |at| u16::from_le_bytes([buf[at], buf[at + 1]]);
        let dword = |at| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
        let offset = dword(10) as usize;
        let (w, height) = (dword(18) as usize, dword(22) as i32);
        let h = height.unsigned_abs() as usize;
        if dword(14) < 40
            || offset < 14 + dword(14) as usize
            || word(26) != 1
            || !matches!(word(28), 24 | 32)
            || dword(30) != 0
        {
            return Err("expected uncompressed 24/32-bit BMP");
        }
        if w == 0 || h == 0 || w > 32768 || h > 32768 || w * h > 64 * 1024 * 1024 {
            return Err("invalid bitmap dimensions");
        }
        let bpp = word(28) as usize / 8;
        let stride = (w * bpp).next_multiple_of(4);
        let data = buf
            .get(offset..offset + stride * h)
            .ok_or("incomplete BMP")?;
        Ok(Self {
            data,
            w,
            h,
            stride,
            bpp,
            bottom_up: height > 0,
        })
    }
    fn pixel(&self, x: usize, y: usize, c: usize) -> f32 {
        let row = if self.bottom_up { self.h - 1 - y } else { y };
        self.data[row * self.stride + x * self.bpp + c] as f32
    }
    // PP-OCRv6 ONNX exports expect planar BGR, with different normalization
    // for detection and recognition. Right padding of a line remains zero.
    fn encode(&self, rect: Rect, size: [usize; 2], pitch: usize, out: &mut [f32], det: bool) {
        let [l, t, r, b] = rect;
        let [w, h] = size;
        let sample = |i: usize, n: usize, start: usize, end: usize| {
            let pos = ((i as f32 + 0.5) * (end - start) as f32 / n as f32 - 0.5)
                .clamp(0., (end - start - 1) as f32)
                + start as f32;
            (pos as usize, (pos as usize + 1).min(end - 1), pos.fract())
        };
        for y in 0..h {
            let (y0, y1, dy) = sample(y, h, t, b);
            for x in 0..w {
                let (x0, x1, dx) = sample(x, w, l, r);
                for c in 0..3 {
                    let row = |yy| self.pixel(x0, yy, c) * (1. - dx) + self.pixel(x1, yy, c) * dx;
                    let v = (row(y0) * (1. - dy) + row(y1) * dy).round();
                    out[(c * h + y) * pitch + x] = if det {
                        (v - [123.675, 116.28, 103.53][c]) / 255. / [0.229, 0.224, 0.225][c]
                    } else {
                        v / 127.5 - 1.
                    };
                }
            }
        }
    }
}
// Expand connected probability-map components into horizontal text boxes.
fn detect(map: &[f32], grid: [usize; 2], source: [usize; 2]) -> Vec<Rect> {
    let [w, h] = grid;
    let [sw, sh] = source;
    let mut active: Vec<bool> = map.iter().map(|&x| x > 0.2).collect();
    let mut queue = VecDeque::new();
    let mut boxes = Vec::new();
    for seed in 0..map.len() {
        if !active[seed] {
            continue;
        }
        active[seed] = false;
        queue.push_back(seed);
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        while let Some(i) = queue.pop_front() {
            let (x, y) = (i % w, i / w);
            l = l.min(x);
            t = t.min(y);
            r = r.max(x + 1);
            b = b.max(y + 1);
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let p = ny * w + nx;
                    if active[p] {
                        active[p] = false;
                        queue.push_back(p)
                    }
                }
            }
        }
        let (dx, dy) = (r - l, b - t);
        if dx.min(dy) < 3 {
            continue;
        }
        let score: f32 = (t..b)
            .map(|y| map[y * w + l..y * w + r].iter().sum::<f32>())
            .sum();
        if score < 0.45 * (dx * dy) as f32 {
            continue;
        }
        let margin = 1.4 * ((dx - 1) * (dy - 1)) as f64 / (2 * (dx + dy - 2)) as f64;
        let coord = |n: usize, pad: f64, scale: usize, total: usize| {
            (((n as f64 + pad) * scale as f64 / total as f64).round() as usize).min(scale)
        };
        let rect = [
            coord(l, -margin, sw, w),
            coord(t, -margin, sh, h),
            coord(r, margin, sw, w),
            coord(b, margin, sh, h),
        ];
        if rect[2] > rect[0] && rect[3] > rect[1] {
            boxes.push(rect)
        }
    }
    boxes.sort_by_key(|v| (v[1], v[0]));
    boxes
}
fn decode(line: &[f32], alphabet: &[char]) -> Option<String> {
    let mut text = String::new();
    let mut previous = 0;
    let mut score = 0.;
    let mut count = 0;
    for logits in line.chunks_exact(alphabet.len()) {
        let mut best = 0;
        for i in 1..logits.len() {
            if logits[i] > logits[best] {
                best = i
            }
        }
        if best != 0 && best != previous {
            text.push(alphabet[best]);
            count += 1;
            score += logits[best];
        }
        previous = best;
    }
    let text = text.trim();
    (!text.is_empty() && score >= 0.45 * count as f32).then(|| text.to_owned())
}
pub fn recognize(
    frame: &[u8],
    det: &Session,
    rec: &Session,
    alphabet: &[char],
) -> Result<Vec<Value>> {
    let im = Bitmap::parse(frame)?;
    let ratio = (1280. / im.w.max(im.h) as f32).min(1.);
    let side = |n: usize| ((n as f32 * ratio / 32.).round_ties_even() as usize).max(1) * 32;
    let [w, h] = [side(im.w), side(im.h)];
    let mut input = vec![0.; 3 * w * h];
    im.encode([0, 0, im.w, im.h], [w, h], w, &mut input, true);
    let rects = det.run(&mut input, [1, 3, h as i64, w as i64], |map, dims| {
        if dims != [1, 1, h as i64, w as i64] {
            return Err("unexpected detector shape");
        }
        Ok(detect(map, [w, h], [im.w, im.h]))
    })?;
    if rects.len() > 2048 {
        return Err("too many text regions");
    }
    let mut result = vec![];
    const WIDTH: usize = 640;
    const HEIGHT: usize = 48;
    const BATCH: usize = 8;
    const STEP: usize = 3 * WIDTH * HEIGHT;
    for group in rects.chunks(BATCH) {
        let mut lines = vec![0.; BATCH * STEP];
        for (image, &r) in lines.chunks_exact_mut(STEP).zip(group) {
            let used = (HEIGHT * (r[2] - r[0])).div_ceil(r[3] - r[1]).min(WIDTH);
            im.encode(r, [used, HEIGHT], WIDTH, image, false);
        }
        rec.run(
            &mut lines,
            [BATCH as i64, 3, HEIGHT as i64, WIDTH as i64],
            |prob, dims| {
                if dims.len() != 3 || dims[0] != BATCH as i64 || dims[2] != alphabet.len() as i64 {
                    return Err("recognition model or alphabet mismatch");
                }
                for (rect, line) in group
                    .iter()
                    .zip(prob.chunks_exact(dims[1] as usize * alphabet.len()))
                {
                    if let Some(text) = decode(line, alphabet) {
                        result.push(json!({"rect":rect,"text":text}))
                    }
                }
                Ok(())
            },
        )?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blanks_separate_repeated_characters() {
        let alphabet = ['\0', 'a', 'b'];
        assert_eq!(
            decode(&[0., 1., 0., 0., 1., 0., 1., 0., 0., 0., 1., 0.], &alphabet).as_deref(),
            Some("aa")
        );
        assert_eq!(decode(&[0., 0.2, 0.], &alphabet), None);
    }
    #[test]
    fn checks_rows_and_padding() {
        let mut buf = vec![0; 62];
        buf[..2].copy_from_slice(b"BM");
        buf[10] = 54;
        buf[14] = 40;
        buf[18] = 1;
        buf[22] = 2;
        buf[26] = 1;
        buf[28] = 24;
        buf[54] = 8;
        buf[58] = 77;
        assert_eq!(Bitmap::parse(&buf).unwrap().pixel(0, 0, 0), 77.);
        buf[22..26].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(Bitmap::parse(&buf).unwrap().pixel(0, 0, 0), 8.);
        assert!(Bitmap::parse(&buf[..61]).is_err());
        buf[28] = 16;
        assert!(Bitmap::parse(&buf).is_err());
    }
    #[test]
    fn bounds_follow_original_image() {
        assert_eq!(detect(&[1.; 64], [8, 8], [32, 16]), vec![[0, 0, 32, 16]]);
        assert!(detect(&[0.; 64], [8, 8], [32, 16]).is_empty());
    }
}
