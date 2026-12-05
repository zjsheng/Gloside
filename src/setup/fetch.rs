use super::{Asset, Failure, JobState};
use crate::bitmap::wide;
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    ptr::{null, null_mut},
    sync::atomic::Ordering::Relaxed,
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, Failure> {
        if handle.is_null() {
            return Err(Failure::Network(
                std::io::Error::last_os_error().raw_os_error(),
            ));
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn network_if(ok: i32) -> Result<(), Failure> {
    if ok == 0 {
        return Err(Failure::Network(
            std::io::Error::last_os_error().raw_os_error(),
        ));
    }
    Ok(())
}

fn header(req: &Handle, id: u32) -> Option<String> {
    let mut buf = [0u16; 128];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req.0,
            id,
            null(),
            buf.as_mut_ptr().cast(),
            &mut len,
            null_mut(),
        )
    };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize / 2]))
}

pub(super) fn hash(path: &Path, state: &JobState) -> Result<String, Failure> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        state.check()?;
        let size = file.read(&mut buf)?;
        if size == 0 {
            return Ok(format!("{:x}", digest.finalize()));
        }
        digest.update(&buf[..size]);
    }
}

fn stream(
    asset: &Asset,
    path: &Path,
    state: &JobState,
    base: u64,
    mut offset: u64,
) -> Result<u64, Failure> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let host = wide(asset.host);
    let resource = wide(asset.path);
    // Request bounded ranges for the large model. Some proxies will time out
    // waiting for a single gigabyte-sized response even on a healthy connection.
    const WINDOW: u64 = 32 * 1024 * 1024;
    let mut end = (offset + WINDOW).min(asset.size);
    let ranged = asset.size > WINDOW * 2 || offset != 0;
    let headers = if !ranged {
        "Accept-Encoding: identity\r\n".into()
    } else {
        format!(
            "Accept-Encoding: identity\r\nRange: bytes={offset}-{}\r\n",
            end - 1
        )
    };
    let headers = wide(&headers);
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Gloside setup"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        network_if(WinHttpSetTimeouts(session.0, 8000, 12000, 15000, 40000))?;
        let endpoint = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            endpoint.0,
            w!("GET"),
            resource.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        network_if(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disabled as *const u32).cast(),
            4,
        ))?;
        state.check()?;
        network_if(WinHttpSendRequest(
            req.0,
            headers.as_ptr(),
            u32::MAX,
            null(),
            0,
            0,
            0,
        ))?;
        network_if(WinHttpReceiveResponse(req.0, null_mut()))?;
        match header(&req, WINHTTP_QUERY_STATUS_CODE).as_deref() {
            Some("200") => {
                file.set_len(0)?;
                offset = 0;
                end = asset.size;
                state.done.store(base, Relaxed);
            }
            Some("206") if ranged => {
                let range = format!("bytes {offset}-{}/{}", end - 1, asset.size);
                if header(&req, WINHTTP_QUERY_CONTENT_RANGE).as_deref() != Some(range.as_str()) {
                    return Err(Failure::Content(asset.name));
                }
            }
            Some(code) => return Err(Failure::Network(code.parse().ok())),
            None => return Err(Failure::Network(None)),
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; 256 * 1024];
        while offset < end {
            state.check()?;
            let mut size = 0u32;
            network_if(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut size,
            ))?;
            if size == 0 {
                return Err(Failure::Network(None));
            }
            offset += size as u64;
            if offset > end {
                return Err(Failure::Content(asset.name));
            }
            file.write_all(&buf[..size as usize])?;
            state.done.store(base + offset, Relaxed);
        }
    }
    file.sync_all()?;
    Ok(offset)
}

pub(super) fn download(
    asset: &Asset,
    path: &Path,
    state: &JobState,
    base: u64,
) -> Result<(), Failure> {
    let mut offset = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if offset > asset.size {
        fs::remove_file(path)?;
        offset = 0;
    }
    state.done.store(base + offset, Relaxed);
    while offset != asset.size {
        match stream(asset, path, state, base, offset) {
            Ok(received) => offset = received,
            Err(error) => {
                if matches!(error, Failure::Content(_)) {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }
    state.verify.store(true, Relaxed);
    if hash(path, state)? != asset.sha {
        fs::remove_file(path)?;
        return Err(Failure::Content(asset.name));
    }
    state.verify.store(false, Relaxed);
    Ok(())
}
