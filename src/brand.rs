//! Process-owned icon rasterized at the requested native pixel size.
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO},
};

// Sample the mark in a 64-unit square. The open sector of the G leaves
// room for a small four-point glint, even at notification-area sizes.
fn sample(x: f32, y: f32) -> [u32; 4] {
    let cx = ((x - 32.).abs() - 17.).max(0.);
    let cy = ((y - 32.).abs() - 17.).max(0.);
    if cx * cx + cy * cy > 15. * 15. {
        return [0; 4];
    }
    let (u, v) = (x - 30.5, y - 33.5);
    let radius2 = u * u + v * v;
    let ring =
        (12.3 * 12.3..=19.8 * 19.8).contains(&radius2) && (u <= 0. || v >= 0. || v < -2.45 * u);
    if ring || (u >= 0. && radius2 <= 19.8 * 19.8 && (30.5..=37.5).contains(&y)) {
        return [255; 4];
    }
    let dx = (x - 47.75).abs();
    let dy = (y - 18.).abs();
    // Four concave arcs surrounding a bright centre.
    if dx < 8. && dy < 8. && (8. - dx).powi(2) + (8. - dy).powi(2) >= 58. {
        return [255, 253, 133, 255];
    }
    let t = (x + 1.8 * y) / (64. * 2.8);
    [
        (253. - t * 44.) as u32,
        (119. - t * 54.) as u32,
        (74. - t * 47.) as u32,
        255,
    ]
}

fn pixel(x: i32, y: i32, size: i32) -> u32 {
    // Accumulating transparent samples as zero yields premultiplied BGRA.
    const N: i32 = 6;
    let scale = 64. / (size * N) as f32;
    let mut values = [0_u32; 4];
    for j in 0..N {
        for i in 0..N {
            let c = sample(
                ((x * N + i) as f32 + 0.5) * scale,
                ((y * N + j) as f32 + 0.5) * scale,
            );
            for (sum, channel) in values.iter_mut().zip(c) {
                *sum += channel;
            }
        }
    }
    let n = (N * N) as u32;
    u32::from_le_bytes(values.map(|sum| ((sum + n / 2) / n) as u8))
}

/// Returns an owned icon, or null on allocation failure. Cache one per size
/// and call DestroyIcon when the last window using it has been destroyed.
pub unsafe fn icon(size: i32) -> HICON {
    if !(1..=512).contains(&size) {
        return null_mut();
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size,
        biHeight: -size,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits = null_mut();
    let color = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if color.is_null() {
        return null_mut();
    }
    let stride = ((size + 15) / 16 * 2) as usize;
    let mut mask = vec![0_u8; stride * size as usize];
    for y in 0..size {
        for x in 0..size {
            let p = pixel(x, y, size);
            bits.cast::<u32>().add((y * size + x) as usize).write(p);
            if p == 0 {
                mask[y as usize * stride + (x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
    }
    let mono = CreateBitmap(size, size, 1, 1, mask.as_ptr().cast());
    let result = if mono.is_null() {
        null_mut()
    } else {
        let h = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mono,
            hbmColor: color,
        });
        DeleteObject(mono);
        h
    };
    DeleteObject(color);
    result
}
