use crate::{bitmap::wide, bridge, t};
use serde_json::json;
use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND},
    System::Registry::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub const ACTION: usize = 76;
// The public key in extension/manifest.json gives unpacked copies the same ID.
const PREVIEW_ID: &str = "lliikndmbimgimhgkoahbhehligbpocd";
const HOST_KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts";

macro_rules! extension_files {
    ($($file:literal),+ $(,)?) => {
        &[$(($file, include_bytes!(concat!("../extension/", $file)))),+]
    };
}

const FILES: &[(&str, &[u8])] = extension_files![
    "manifest.json",
    "auto.js",
    "page.js",
    "worker.js",
    "icons/16.png",
    "icons/32.png",
    "icons/48.png",
    "icons/128.png",
];

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn reg_status(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn register(directory: &Path, manifest_path: &Path) -> io::Result<()> {
    let mut raw_key = null_mut();
    unsafe {
        reg_status(RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(&format!(r"{HOST_KEY}\{}", bridge::HOST)).as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            null(),
            &mut raw_key,
            null_mut(),
        ))?;
    }
    let key = RegistryKey(raw_key);
    let path: Vec<u16> = manifest_path.as_os_str().encode_wide().chain([0]).collect();
    // Ask for exactly enough space to compare against our path. A longer value
    // cannot belong to this installation and must be left alone.
    let mut existing = vec![0u16; path.len()];
    let mut byte_count = (existing.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            key.0,
            null(),
            null(),
            RRF_RT_REG_SZ,
            null_mut(),
            existing.as_mut_ptr().cast(),
            &mut byte_count,
        )
    };
    if status != ERROR_FILE_NOT_FOUND {
        reg_status(status)?;
        let end = existing.iter().position(|&unit| unit == 0).unwrap_or(existing.len());
        if end != 0
            && !String::from_utf16_lossy(&existing[..end])
                .eq_ignore_ascii_case(&manifest_path.to_string_lossy())
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Another Chrome host uses this name",
            ));
        }
    }

    let exe = env::current_exe()?;
    let exe = exe
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid EXE path"))?;
    let manifest = serde_json::to_vec_pretty(&json!({
        "name": bridge::HOST,
        "description": "Gloside local translation bridge",
        "path": exe,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{PREVIEW_ID}/")],
    }))?;

    fs::create_dir_all(directory.join("icons"))?;
    for (file, bytes) in FILES {
        write_if_changed(&directory.join(file), bytes)?;
    }
    write_if_changed(manifest_path, &manifest)?;
    unsafe {
        reg_status(RegSetValueExW(
            key.0,
            null(),
            0,
            REG_SZ,
            path.as_ptr().cast(),
            (path.len() * 2) as u32,
        ))
    }
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn prepare() -> io::Result<PathBuf> {
    let manifest = bridge::manifest_path()?;
    let directory = manifest.with_file_name("extension");
    register(&directory, &manifest)?;
    Ok(directory)
}

pub unsafe fn show(owner: HWND, zh: bool) {
    let title = wide(t(zh, "安装 Chrome 扩展", "Install Chrome extension"));
    let directory = match prepare() {
        Ok(directory) => directory,
        Err(error) => {
            let message = format!(
                "{}\n\n{error}",
                t(zh, "无法配置本机连接。", "Couldn't set up the local connection.")
            );
            MessageBoxW(owner, wide(&message).as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
            return;
        }
    };
    let message = format!(
        "{}\n\n{}\n\n{}",
        t(zh,
            "本机连接已配置。请在 Chrome 地址栏打开 chrome://extensions，开启「开发者模式」，点击「加载已解压的扩展程序」，选择下方文件夹。",
            "The local connection is ready. In Chrome, open chrome://extensions, turn on Developer mode, select Load unpacked, then choose the folder below."
        ),
        directory.display(),
        t(zh,
            "安装后请保持 Gloside 运行，刷新网页并点击 Gloside 按钮翻译。点「确定」打开文件夹。",
            "Keep Gloside running, refresh a page, and click the Gloside button to translate it. Select OK to open the folder."
        )
    );
    if MessageBoxW(
        owner,
        wide(&message).as_ptr(),
        title.as_ptr(),
        MB_OKCANCEL | MB_ICONINFORMATION,
    ) == IDOK
    {
        let folder: Vec<_> = directory.as_os_str().encode_wide().chain([0]).collect();
        if ShellExecuteW(
            owner,
            windows_sys::core::w!("open"),
            folder.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize <= 32
        {
            let message = format!(
                "{}\n\n{}",
                t(zh, "请手动打开扩展文件夹。", "Open the extension folder manually."),
                directory.display()
            );
            MessageBoxW(owner, wide(&message).as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        }
    }
}
