//! In-memory screen capture, layout and CF_DIB export.
use std::{
    mem::{size_of, zeroed},
    ptr::{copy_nonoverlapping, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*},
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
pub unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
pub unsafe fn font(dc: HDC, px: i32, bold: bool) -> HGDIOBJ {
    let f = CreateFontW(
        -px,
        0,
        0,
        0,
        if bold { 600 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    );
    SelectObject(dc, f)
}
pub unsafe fn unfont(dc: HDC, old: HGDIOBJ) {
    let f = SelectObject(dc, old);
    DeleteObject(f);
}
pub unsafe fn label(dc: HDC, r: RECT, s: &str, px: i32, c: u32, bold: bool) {
    let old = font(dc, px, bold);
    SetTextColor(dc, c);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut rr = r;
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut rr,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    unfont(dc, old);
}
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl Image {
    pub unsafe fn new(w: i32, h: i32) -> Result<Self, String> {
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 50_000_000 {
            return Err("Invalid capture size".into());
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("CreateCompatibleDC failed".into());
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return Err("Insufficient bitmap memory".into());
        }
        let old = SelectObject(dc, bmp);
        Ok(Self {
            w,
            h,
            dc,
            bmp,
            old,
            bits: ptr.cast(),
        })
    }
    pub unsafe fn capture(r: RECT) -> Result<Self, String> {
        let target = Self::new(r.right - r.left, r.bottom - r.top)?;
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("Screen unavailable".into());
        }
        let ok = BitBlt(
            target.dc,
            0,
            0,
            target.w,
            target.h,
            screen,
            r.left,
            r.top,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return Err("Screen capture failed".into());
        }
        Ok(target)
    }
    pub unsafe fn crop(&self, r: RECT) -> Result<Self, String> {
        if r.left < 0 || r.top < 0 || r.right > self.w || r.bottom > self.h {
            return Err("Invalid selection".into());
        }
        let im = Self::new(r.right - r.left, r.bottom - r.top)?;
        if BitBlt(im.dc, 0, 0, im.w, im.h, self.dc, r.left, r.top, SRCCOPY) == 0 {
            return Err("Copy failed".into());
        }
        Ok(im)
    }
    pub unsafe fn bmp(&self) -> Vec<u8> {
        GdiFlush();
        let n = (self.w * self.h * 4) as usize;
        let mut b = vec![0; 54 + n];
        b[..2].copy_from_slice(b"BM");
        for (pos, value) in [
            (2, n as i32 + 54),
            (10, 54),
            (14, 40),
            (18, self.w),
            (22, -self.h),
            (34, n as i32),
        ] {
            b[pos..pos + 4].copy_from_slice(&value.to_le_bytes())
        }
        b[26] = 1;
        b[28] = 32;
        copy_nonoverlapping(self.bits, b.as_mut_ptr().add(54), n);
        b
    }
    pub unsafe fn copy_to_clipboard(&self, owner: HWND) -> bool {
        let bytes = self.bmp();
        let len = bytes.len() - 14;
        let mem = GlobalAlloc(GMEM_MOVEABLE, len);
        if mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            GlobalFree(mem);
            return false;
        }
        copy_nonoverlapping(bytes.as_ptr().add(14), ptr.cast(), len);
        GlobalUnlock(mem);
        if OpenClipboard(owner) == 0 {
            GlobalFree(mem);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(8, mem).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}
fn overlaps(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}
pub type Line = ([i32; 4], String, String);
/// Never draw across a recognized source. Overflow is handled by a separate view.
pub unsafe fn annotate(im: &Image, lines: &[Line]) -> Vec<usize> {
    let mut used: Vec<RECT> = lines
        .iter()
        .map(|([x, y, r, b], _, _)| rect(x - 2, y - 2, r - x + 4, b - y + 4))
        .collect();
    let mut overflow = vec![];
    for (i, ([x, y, r, b], _, s)) in lines.iter().enumerate() {
        let px = ((b - y) * 3 / 4).clamp(14, 26);
        let old = font(im.dc, px, true);
        let t = wide(s);
        let mut sz: SIZE = zeroed();
        GetTextExtentPoint32W(im.dc, t.as_ptr(), t.len() as i32 - 1, &mut sz);
        unfont(im.dc, old);
        let w = sz.cx + 14;
        let h = sz.cy + 6;
        let spots = [
            rect(r + 6, (*y).max(0), w, h),
            rect(*x, b + 4, w, h),
            rect(x - w - 5, *y, w, h),
        ];
        if let Some(slot) = spots.into_iter().find(|a| {
            a.left >= 0
                && a.top >= 0
                && a.right <= im.w
                && a.bottom <= im.h
                && !used.iter().any(|u| overlaps(*a, *u))
        }) {
            fill(im.dc, slot, 0x00fff1de);
            label(
                im.dc,
                rect(slot.left + 6, slot.top, w - 10, h),
                s,
                px,
                0x0094470b,
                true,
            );
            used.push(slot);
        } else {
            overflow.push(i)
        }
    }
    overflow
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_boundaries() {
        unsafe {
            let im = Image::new(300, 100).unwrap();
            fill(im.dc, rect(0, 0, 300, 100), 0xffffff);
            let input = im.bmp();
            assert_eq!(input.len(), 54 + 120000);
            assert!(im.crop(rect(-1, 0, 20, 20)).is_err());
            let lines = vec![
                ([5, 5, 85, 28], "Hello".into(), "你好".into()),
                ([0, 60, 299, 99], "No room".into(), "无空间".into()),
            ];
            let missing = annotate(&im, &lines);
            assert_eq!(missing, vec![1]);
            assert_ne!(input, im.bmp());
            let before = im.crop(rect(5, 5, 80, 23)).unwrap().bmp();
            assert!(before[54..].chunks(4).all(|v| v[..3] == [255; 3]));
        }
    }
}
