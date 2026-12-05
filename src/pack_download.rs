//! Optional, public glossary files. This module has no access to the Translator
//! client, its credentials, or user text. Call from a background thread.
use crate::t;
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fmt::Write as _,
    io::Read,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

// Pins cover the exact bytes produced by the respective publishers. A new
// edition requires review before accepting it, even if the URL stays the same.
struct Source {
    id: &'static str,
    path: &'static str,
    bytes: usize,
    hash: &'static str,
}
const SOURCES: &[Source] = &[
    Source {
        id: "15417",
        path: "/學術名詞/國家教育研究院-電工學名詞-兩岸電工學學術名詞.csv",
        bytes: 364_145,
        hash: "63d3be7f4096676e05331bf9f09a62329ebd26f8f10fe582b37c4cfc5e711b39",
    },
    Source {
        id: "15398",
        path: "/學術名詞/國家教育研究院-通訊工程學術名詞.csv",
        bytes: 999_436,
        hash: "62afa4db11fc9c522dd64276a406a6c902b561c05ed31b9321a1844734ebece8",
    },
    Source {
        id: "15263",
        path: "/學術名詞/國家教育研究院-材料科學名詞-兩岸材料科學學術名詞.csv",
        bytes: 775_743,
        hash: "f531b9a38d8089ef830fe0b5d04ebf79503a5ac71062846e81f7d27e3897183a",
    },
    Source {
        id: "15290",
        path: "/學術名詞/國家教育研究院-數學名詞-兩岸數學學術名詞.csv",
        bytes: 505_262,
        hash: "3618ae747f4e2fd071a9ca0ee825298d29eada1c347cdb8ffa5110ede3c99352",
    },
    Source {
        id: "microsoft",
        path: "/download/b/2/d/b2db7a7c-8d33-47f3-b2c1-ee5e6445cf45/MicrosoftTermCollection.zip",
        bytes: 45_338_586,
        hash: "c8d9a9dda993cf07985997f631ea8a97e2bde5420ea239170a2a16e02516ecf9",
    },
];
const ZIP_RANGE: usize = 4_082_938;
const ZIP_HASH: &str = "b501f956c010a5e64490a15f2ed26d98dfac1a5c2e84992d0fbc523b0589ba86";

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn verify(id: &str, data: &[u8]) -> bool {
    SOURCES
        .iter()
        .any(|s| s.id == id && data.len() == s.bytes && digest(data) == s.hash)
}

fn escaped_path(path: &str) -> Vec<u16> {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            write!(&mut out, "%{b:02X}").unwrap();
        }
    }
    out.encode_utf16().chain([0]).collect()
}

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self, &'static str> {
        if p.is_null() {
            Err("network")
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn download(source: &Source, cancel: &AtomicBool) -> Result<Vec<u8>, &'static str> {
    let started = Instant::now();
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err("cancel")
        } else if started.elapsed() > Duration::from_secs(75) {
            Err("network")
        } else {
            Ok(())
        }
    };
    check()?;
    let ms = source.id == "microsoft";
    let max = if ms { ZIP_RANGE } else { source.bytes };
    let path = escaped_path(source.path);
    let host = if ms {
        w!("download.microsoft.com")
    } else {
        w!("opendata.naer.edu.tw")
    };
    let mut data = Vec::with_capacity(max);
    // Synchronous handles are owned by this worker and released child-first.
    // No cookies, integrated auth, redirects, certificate exceptions or POSTs.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Gloside"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 8000, 8000, 20000) == 0 {
            return Err("network");
        }
        let connection = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
        ))?;
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disabled as *const u32).cast(),
            4,
        ) == 0
        {
            return Err("network");
        }
        let headers = if ms {
            w!("Range: bytes=18451617-22534554\r\nAccept-Encoding: identity\r\n")
        } else {
            w!("Accept-Encoding: identity\r\n")
        };
        check()?;
        if WinHttpSendRequest(req.0, headers, u32::MAX, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err("network");
        }
        let mut status = 0u32;
        let mut size = 4u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        ) == 0
        {
            return Err("network");
        }
        if status != if ms { 206 } else { 200 } {
            // Do not download the entire all-language archive if Range is ignored.
            return Err(if ms && status == 200 {
                "range"
            } else {
                "network"
            });
        }
        let mut chunk = [0u8; 32 * 1024];
        loop {
            check()?;
            let mut n = 0;
            if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n) == 0 {
                return Err("network");
            }
            if n == 0 {
                break;
            }
            if data.len() + n as usize > max {
                return Err("content");
            }
            data.extend_from_slice(&chunk[..n as usize]);
        }
    }
    check()?;
    if data.len() != max {
        return Err("content");
    }
    if ms {
        // The pinned local ZIP member has a 30-byte header, 24-byte name,
        // 32-byte extra field, raw deflate stream and 16-byte descriptor.
        // Check the compressed bytes before decoding. Never use an archive
        // filename as an output path, or trust its claimed uncompressed size.
        if digest(&data) != ZIP_HASH {
            return Err("content");
        }
        let mut decoder = flate2::read::DeflateDecoder::new(&data[86..ZIP_RANGE - 16]);
        let mut expanded = Vec::with_capacity(source.bytes);
        let mut chunk = [0u8; 32 * 1024];
        loop {
            check()?;
            let n = decoder.read(&mut chunk).map_err(|_| "content")?;
            if n == 0 {
                break;
            }
            if expanded.len() + n > source.bytes {
                return Err("content");
            }
            expanded.extend_from_slice(&chunk[..n]);
        }
        data = expanded;
    }
    if !verify(source.id, &data) {
        return Err("content");
    }
    check()?;
    Ok(data)
}

pub fn fetch(id: &str, zh: bool, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let source = SOURCES
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| t(zh, "未知词库。", "Unknown pack.").to_owned())?;
    download(source, cancel).map_err(|reason| {
        let message = match reason {
            "cancel" => t(zh, "下载已取消。", "Download cancelled."),
            "range" => t(
                zh,
                "下载服务器不支持分段请求，已停止下载。",
                "Range request unavailable. Download stopped.",
            ),
            "content" => t(
                zh,
                "文件不完整或官方版本已变更，未通过校验。请重试或更新 Gloside。",
                "File incomplete or publisher version changed. Retry or update Gloside.",
            ),
            _ => t(
                zh,
                "无法连接官方词库或下载超时，请检查网络后重试。",
                "Could not reach the publisher or download timed out. Check your network and retry.",
            ),
        };
        message.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_sources_only() {
        assert!(fetch("https://localhost", false, &AtomicBool::new(false)).is_err());
        assert!(!verify("unknown", b""));
        for s in SOURCES {
            assert!(!verify(s.id, b"corrupt"));
            assert!(fetch(s.id, false, &AtomicBool::new(true))
                .unwrap_err()
                .contains("cancel"));
            assert_eq!(s.hash.len(), 64);
        }
        let u = escaped_path("/學術名詞");
        assert_eq!(
            String::from_utf16_lossy(&u),
            "/%E5%AD%B8%E8%A1%93%E5%90%8D%E8%A9%9E\0"
        );
    }
    #[test]
    #[ignore = "set GLOSIDE_PACK_LIVE to an isolated download fixture folder"]
    fn live_publishers() {
        let Some(dir) = std::env::var_os("GLOSIDE_PACK_LIVE") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::thread::scope(|scope| {
            for s in SOURCES {
                let dir = &dir;
                scope.spawn(move || {
                    let data = fetch(s.id, false, &AtomicBool::new(false))
                        .unwrap_or_else(|e| panic!("{}: {e}", s.id));
                    assert!(verify(s.id, &data));
                    let ext = if s.id == "microsoft" { "tbx" } else { "csv" };
                    std::fs::write(dir.join(format!("{}.{ext}", s.id)), &data).unwrap();
                    eprintln!("verified {} {} bytes", s.id, data.len());
                });
            }
        });
    }
}
