use crate::bitmap::wide;
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
pub const fn rgb(hex: u32) -> u32 {
    (hex & 0xff00) | (hex >> 16) | ((hex & 255) << 16)
}
pub unsafe fn round(dc: HDC, r: RECT, radius: i32, bg: u32, border: u32) {
    let pen = CreatePen(PS_SOLID, 1, border);
    let brush = CreateSolidBrush(bg);
    let prev_pen = SelectObject(dc, pen);
    let prev_brush = SelectObject(dc, brush);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
    SelectObject(dc, prev_pen);
    SelectObject(dc, prev_brush);
    DeleteObject(pen);
    DeleteObject(brush);
}
pub(crate) unsafe fn type_line(
    dc: HDC,
    mut r: RECT,
    s: &str,
    px: i32,
    color: u32,
    weight: i32,
    align: u32,
    face: &str,
) {
    let f = CreateFontW(
        -px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide(face).as_ptr(),
    );
    let old = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
pub unsafe fn glyph(dc: HDC, r: RECT, code: u32, px: i32, color: u32) {
    if let Some(c) = char::from_u32(code) {
        type_line(
            dc,
            r,
            &c.to_string(),
            px,
            color,
            400,
            DT_CENTER,
            "Segoe MDL2 Assets",
        );
    }
}
