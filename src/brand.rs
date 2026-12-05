//! Use the Explorer icon for both the main window and the notification area.
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};

/// The returned icon is owned by the caller and released with DestroyIcon.
pub unsafe fn icon(size: i32) -> HICON {
    if !(1..=512).contains(&size) {
        return std::ptr::null_mut();
    }
    let icon = LoadImageW(
        GetModuleHandleW(std::ptr::null()),
        1usize as _,
        IMAGE_ICON,
        size,
        size,
        LR_DEFAULTCOLOR,
    );
    if !icon.is_null() {
        return icon;
    }
    // Test executables and builds without rc.exe lack the resource table.
    let bytes = include_bytes!("../assets/gloside.ico");
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let entries = &bytes[6..6 + count * 16];
    let Some(entry) = entries.chunks_exact(16).min_by_key(|e| {
        let side = if e[0] == 0 { 256 } else { e[0] as i32 };
        (size - side).abs()
    }) else {
        return std::ptr::null_mut();
    };
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
    let png = &bytes[offset..offset + len];
    CreateIconFromResourceEx(
        png.as_ptr(),
        len as u32,
        1,
        0x30000,
        size,
        size,
        LR_DEFAULTCOLOR,
    )
}
