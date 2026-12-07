use super::{text, Image};
use std::{collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const TIMER: usize = 221;
pub const CANCEL_KEY: i32 = 0x471;
const MAX_PIXELS: usize = 32_000_000;
const MAX_HEIGHT: usize = 32_767;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    Ready,
    Added,
    NoOverlap,
    Paused,
    Limit,
    Clipboard,
    Snapshot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Row {
    hash: u64,
    detail: bool,
}

fn rows(pixels: &[u32], width: usize) -> Vec<Row> {
    let inset = (width / 25).min(14);
    pixels
        .chunks_exact(width)
        .map(|row| {
            let mut hash = 0xcbf29ce484222325u64;
            let mut last = row[inset] & 0x00ff_ffff;
            let mut changes = 0;
            for &color in row[inset..width - inset].iter().step_by((width / 160).max(1)) {
                let color = color & 0x00ff_ffff;
                changes += usize::from(color != last);
                hash = (hash ^ u64::from(color)).wrapping_mul(0x100000001b3);
                last = color;
            }
            Row { hash, detail: changes >= 2 }
        })
        .collect()
}

#[derive(Clone, Copy, Default)]
struct Match {
    votes: usize,
    first: usize,
    last: usize,
}

// Use distinctive scanlines to find a downward shift. Background and stationary
// UI supply no votes. Keep enough shared rows to disambiguate repeated content.
fn overlap(previous: &[Row], next: &[Row]) -> Option<(usize, usize)> {
    let height = next.len();
    let minimum = 28.max(height / 5);
    let mut indexed: HashMap<u64, Vec<usize>> = HashMap::new();
    for (y, row) in previous.iter().enumerate().filter(|(_, row)| row.detail) {
        indexed.entry(row.hash).or_default().push(y);
    }
    let mut shifts = vec![Match::default(); height.saturating_sub(minimum) + 1];
    for (y, row) in next.iter().enumerate().filter(|(_, row)| row.detail) {
        if *row == previous[y] {
            continue;
        }
        if let Some(matches) = indexed.get(&row.hash).filter(|matches| matches.len() <= 8) {
            for &old_y in matches {
                if let Some(score) = old_y.checked_sub(y).filter(|&d| d > 0).and_then(|d| shifts.get_mut(d)) {
                    if score.votes == 0 {
                        score.first = y;
                    }
                    score.last = y;
                    score.votes += 1;
                }
            }
        }
    }
    let mut best = (0, Match::default());
    let mut runner_up = 0;
    for (shift, score) in shifts.into_iter().enumerate() {
        if score.votes < 6.max(height / 100) || score.last - score.first < 10 {
            continue;
        }
        let mismatches = (score.first..=score.last)
            .filter(|&y| previous[y + shift] != next[y])
            .count();
        if mismatches * 4 > score.last - score.first + 1 {
            continue;
        }
        if score.votes > best.1.votes {
            runner_up = best.1.votes;
            best = (shift, score);
        } else {
            runner_up = runner_up.max(score.votes);
        }
    }
    let (shift, score) = best;
    if score.votes < runner_up + 2 {
        return None;
    }
    let middle = (score.first + score.last) / 2;
    let seam = (score.first..=score.last)
        .filter(|&y| previous[y + shift] == next[y] && next[y].detail)
        .min_by_key(|&y| y.abs_diff(middle))?;
    Some((shift, seam))
}

struct Stitch {
    width: usize,
    previous: Vec<Row>,
    pixels: Vec<u32>,
    added: bool,
}

impl Stitch {
    fn new(width: usize, pixels: &[u32]) -> Self {
        Self {
            width,
            previous: rows(pixels, width),
            pixels: pixels.to_vec(),
            added: false,
        }
    }
    fn height(&self) -> usize {
        self.pixels.len() / self.width
    }
    fn push(&mut self, pixels: &[u32]) -> Status {
        let next = rows(pixels, self.width);
        let waiting = if self.added { Status::Added } else { Status::Ready };
        if next == self.previous {
            return waiting;
        }
        let Some((shift, seam)) = overlap(&self.previous, &next) else {
            // The pointer's hover style and a blinking caret can change
            // a few rows without actually scrolling the page.
            let changed = next.iter().zip(&self.previous).filter(|(a, b)| a != b).count();
            if changed <= 3.max(next.len() / 40) {
                return waiting;
            }
            return Status::NoOverlap;
        };
        let height = self.height();
        if height + shift > MAX_HEIGHT || (height + shift) * self.width > MAX_PIXELS {
            return Status::Limit;
        }
        // Replace the old tail from a shared row. A sticky footer is kept
        // only at the end, and a sticky header only at the beginning.
        let old_start = height - self.previous.len();
        self.pixels.truncate((old_start + seam + shift) * self.width);
        self.pixels.extend_from_slice(&pixels[seam * self.width..]);
        self.previous = next;
        self.added = true;
        Status::Added
    }
}

pub(super) struct Capture {
    hwnd: HWND,
    target: HWND,
    target_rect: [i32; 4],
    desktop: RECT,
    stitch: Stitch,
    status: Status,
}

fn center(r: RECT) -> POINT {
    POINT { x: r.left + (r.right - r.left) / 2, y: r.top + (r.bottom - r.top) / 2 }
}

unsafe fn viewport_window(r: RECT) -> HWND {
    GetAncestor(WindowFromPoint(center(r)), GA_ROOT)
}

unsafe fn window_rect(hwnd: HWND) -> Option<[i32; 4]> {
    let mut rect: RECT = std::mem::zeroed();
    (GetWindowRect(hwnd, &mut rect) != 0)
        .then_some([rect.left, rect.top, rect.right, rect.bottom])
}

unsafe fn contained_by(r: RECT, target: HWND) -> bool {
    [
        (r.left + 2, r.top + 2),
        (r.left + 2, r.bottom - 3),
        (r.right - 3, r.top + 2),
        (r.right - 3, r.bottom - 3),
    ]
    .into_iter()
    .all(|(x, y)| GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == target)
}

unsafe fn outline(hwnd: HWND, area: RECT, bar: RECT, pad: i32) -> bool {
    let frame = CreateRectRgn(area.left - pad, area.top - pad, area.right + pad, area.bottom + pad);
    let hole = CreateRectRgn(area.left, area.top, area.right, area.bottom);
    let controls = CreateRoundRectRgn(bar.left, bar.top, bar.right, bar.bottom, pad * 16, pad * 16);
    let ok = !frame.is_null()
        && !hole.is_null()
        && !controls.is_null()
        && CombineRgn(frame, frame, hole, RGN_DIFF) != 0
        && CombineRgn(frame, frame, controls, RGN_OR) != 0
        && SetWindowRgn(hwnd, frame, 1) != 0;
    for region in [hole, controls].into_iter().chain((!ok).then_some(frame)) {
        if !region.is_null() {
            DeleteObject(region);
        }
    }
    ok
}

impl Capture {
    pub unsafe fn start(hwnd: HWND, area: RECT, bar: RECT, pad: i32) -> Option<Self> {
        let mut desktop: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut desktop) == 0 || !outline(hwnd, area, bar, pad) {
            return None;
        }
        let (x, y) = (desktop.left, desktop.top);
        desktop = area;
        OffsetRect(&mut desktop, x, y);
        let target = viewport_window(desktop);
        let Some(target_rect) = window_rect(target).filter(|_| target != hwnd && contained_by(desktop, target)) else {
            SetWindowRgn(hwnd, null_mut(), 1);
            return None;
        };
        SetForegroundWindow(target);
        crate::DwmFlush();
        let Ok(image) = Image::capture(desktop) else {
            SetWindowRgn(hwnd, null_mut(), 1);
            return None;
        };
        if SetTimer(hwnd, TIMER, 135, None) == 0 {
            SetWindowRgn(hwnd, null_mut(), 1);
            return None;
        }
        RegisterHotKey(hwnd, CANCEL_KEY, MOD_NOREPEAT, VK_ESCAPE as u32);
        Some(Self {
            hwnd,
            target,
            target_rect,
            desktop,
            stitch: Stitch::new(image.w as usize, image.pixels()),
            status: Status::Ready,
        })
    }

    pub unsafe fn tick(&mut self) -> bool {
        let old = self.status;
        let height = self.stitch.height();
        if old == Status::Limit {
            return false;
        }
        self.status = if viewport_window(self.desktop) != self.target
            || window_rect(self.target) != Some(self.target_rect)
            || !contained_by(self.desktop, self.target)
        {
            Status::Paused
        } else if let Ok(image) = Image::capture(self.desktop) {
            self.stitch.push(image.pixels())
        } else {
            Status::Paused
        };
        self.status != old || self.stitch.height() != height
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.stitch.width, self.stitch.height())
    }

    pub fn hint(&self, zh: bool) -> &'static str {
        match self.status {
            Status::Ready | Status::Added => text(zh, "在选区内向下滚动", "Scroll down inside the selection"),
            Status::NoOverlap => text(zh, "未能拼接，往回滚一点再慢慢向下", "No match · scroll back, then down slowly"),
            Status::Paused => text(zh, "切回截图窗口继续", "Return to the captured window"),
            Status::Limit => text(zh, "已达长度上限，可复制已截部分", "Length limit · copy captured image"),
            Status::Clipboard => text(zh, "剪贴板不可用，请重试", "Clipboard unavailable · try again"),
            Status::Snapshot => text(zh, "无法生成长图，请重试", "Could not prepare the long image · try again"),
        }
    }

    pub(super) unsafe fn snapshot(&mut self) -> Result<Image, String> {
        self.tick();
        let (width, height) = self.dimensions();
        let image = Image::from_pixels(width as i32, height as i32, &self.stitch.pixels);
        if image.is_err() {
            self.status = Status::Snapshot;
        }
        image
    }

    pub unsafe fn copy(&mut self) -> bool {
        let ok = self.snapshot().is_ok_and(|image| image.copy_to_clipboard(self.hwnd));
        if !ok {
            self.status = Status::Clipboard;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 100;
    const H: usize = 250;
    const HEADER: usize = 20;
    const FOOTER: usize = 15;

    fn content_row(y: usize) -> Vec<u32> {
        (0..W)
            .map(|x| ((x as u32).wrapping_mul(0x45d9f3b) ^ (y as u32 * 0x914b1)) & 0x00ff_ffff)
            .collect()
    }

    fn frame(offset: usize) -> Vec<u32> {
        (0..H)
            .flat_map(|y| {
                let page_y = if (HEADER..H - FOOTER).contains(&y) {
                    y + offset
                } else {
                    y + 2_000
                };
                let mut row = content_row(page_y);
                // A moving scrollbar should not defeat the overlap match.
                row[W - 2] = (y ^ offset) as u32;
                row
            })
            .collect()
    }

    #[test]
    fn joins_downward_frames_while_retaining_one_header_and_footer() {
        let mut stitched = Stitch::new(W, &frame(0));
        assert_eq!(stitched.push(&frame(0)), Status::Ready);
        assert_eq!(stitched.push(&frame(48)), Status::Added);
        assert_eq!(stitched.push(&frame(105)), Status::Added);
        assert_eq!(stitched.push(&frame(105)), Status::Added);
        assert_eq!(stitched.height(), H + 105);
        for (y, line) in stitched.pixels.chunks_exact(W).enumerate() {
            let expected_y = if y < HEADER {
                y + 2_000
            } else if y >= H + 105 - FOOTER {
                y - 105 + 2_000
            } else {
                y
            };
            assert_eq!(&line[..W - 2], &content_row(expected_y)[..W - 2]);
        }
    }

    #[test]
    fn refuses_missing_overlap_and_can_resume() {
        let mut stitched = Stitch::new(W, &frame(0));
        assert_eq!(stitched.push(&frame(60)), Status::Added);
        let before = stitched.pixels.clone();
        assert_eq!(stitched.push(&frame(540)), Status::NoOverlap);
        assert_eq!(stitched.push(&frame(0)), Status::NoOverlap);
        assert_eq!(stitched.pixels, before);
        assert_eq!(stitched.push(&frame(103)), Status::Added);
        assert_eq!(stitched.height(), H + 103);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER);
            UnregisterHotKey(self.hwnd, CANCEL_KEY);
            SetWindowRgn(self.hwnd, null_mut(), 1);
        }
    }
}
