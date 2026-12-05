//! Azure Translator v3. Only explicit online jobs and the settings test use this module.
//! https://learn.microsoft.com/azure/ai-services/translator/text-translation/reference/v3/translate
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

type Result<T> = std::result::Result<T, String>;
const NETWORK: &str = "Microsoft Translator: connection failed or timed out.";
const INVALID: &str = "Microsoft Translator: incomplete or invalid response.";
const CONFIG: &str = "Microsoft Translator: check your API key and region in Settings.";
const CANCELLED: &str = "Cancelled";
// One target language per request. Count UTF-16 units conservatively for non-BMP text.
// https://learn.microsoft.com/azure/ai-services/translator/service-limits
const MAX_ITEMS: usize = 1_000;
const MAX_UNITS: usize = 50_000;
const MAX_RESPONSE: usize = 4 * 1024 * 1024;

// Limit how long our temporary copies of the key remain in freed memory.
struct Secret<T: Clear>(T);

trait Clear {
    fn clear_secret(&mut self);
}

impl Clear for String {
    fn clear_secret(&mut self) {
        // Replacing every byte with NUL preserves valid UTF-8 at return.
        for b in unsafe { self.as_bytes_mut() } {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

impl Clear for Vec<u16> {
    fn clear_secret(&mut self) {
        for b in self {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

impl<T: Clear> Drop for Secret<T> {
    fn drop(&mut self) {
        self.0.clear_secret();
    }
}

// Owned by one synchronous translation worker. No keys, headers, text or
// translation results live in the pool. Each call gets a fresh request handle.
#[derive(Default)]
pub struct Client {
    connection: Option<Connection>,
}

impl Client {
    pub fn translate_checked(
        &mut self,
        lines: &[String],
        to_english: bool,
        active: impl Fn() -> bool,
    ) -> Result<Vec<String>> {
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        if !active() {
            return Err(CANCELLED.into());
        }
        let (key, region) = crate::credentials::load()
            .map_err(|_| CONFIG)?
            .ok_or(CONFIG)?;
        let key = Secret(key);
        terms::translate(lines, to_english, |input| {
            translate_with(input, to_english, &key.0, &region, &active, |p, h, b, a| {
                self.post(p, h, b, a)
            })
        })
    }

    fn post(
        &mut self,
        path: &str,
        headers: &str,
        body: &[u8],
        active: &dyn Fn() -> bool,
    ) -> Result<(u32, Vec<u8>)> {
        if !active() {
            return Err(CANCELLED.into());
        }
        let connection = match self.connection.take() {
            Some(c) if c.last.elapsed().as_secs() < 60 => c,
            _ => Connection::open()?,
        };
        let result = connection.request(path, headers, body, active);
        // Retain only fully drained successful responses. Never replay a POST:
        // the original request may already count against the user's quota.
        if matches!(result, Ok((200, _))) {
            self.connection = Some(Connection {
                last: std::time::Instant::now(),
                ..connection
            });
        }
        result
    }
}
mod terms;

pub fn test(key: &str, region: &str) -> Result<()> {
    translate_with(
        &["Hello".into()],
        false,
        key,
        region,
        &|| true,
        |p, h, b, a| Client::default().post(p, h, b, a),
    )
    .map(|_| ())
}

fn headers(key: &str, region: &str) -> Result<String> {
    crate::credentials::validate(key, region).map_err(|_| CONFIG)?;
    let mut h = String::with_capacity(140 + key.len() + region.len());
    h.push_str("Content-Type: application/json; charset=UTF-8\r\nOcp-Apim-Subscription-Key: ");
    h.push_str(key);
    h.push_str("\r\n");
    if !region.is_empty() && !region.eq_ignore_ascii_case("global") {
        h.push_str(&format!("Ocp-Apim-Subscription-Region: {region}\r\n"));
    }
    Ok(h)
}

fn translate_with(
    lines: &[String],
    to_english: bool,
    key: &str,
    region: &str,
    active: &dyn Fn() -> bool,
    mut send: impl FnMut(&str, &str, &[u8], &dyn Fn() -> bool) -> Result<(u32, Vec<u8>)>,
) -> Result<Vec<String>> {
    let headers = Secret(headers(key, region)?);
    let (source, target) = if to_english {
        ("zh-Hans", "en")
    } else {
        ("en", "zh-Hans")
    };
    let path = format!("/translate?api-version=3.0&from={source}&to={target}");
    // Validate before transmitting anything. Preserve the input-to-overlay mapping.
    let sizes: Vec<_> = lines.iter().map(|s| s.encode_utf16().count()).collect();
    if lines.iter().any(|s| s.trim().is_empty()) || sizes.iter().any(|&n| n > MAX_UNITS) {
        return Err("Microsoft Translator: empty or oversized text block.".into());
    }
    let mut output = Vec::with_capacity(lines.len());
    let mut start = 0;
    while start < lines.len() {
        if !active() {
            return Err(CANCELLED.into());
        }
        let mut units = 0;
        let mut end = start;
        while end < lines.len() && end - start < MAX_ITEMS && units + sizes[end] <= MAX_UNITS {
            units += sizes[end];
            end += 1;
        }
        let payload: Vec<_> = lines[start..end]
            .iter()
            .map(|s| json!({"Text": s}))
            .collect();
        let body = serde_json::to_vec(&payload).map_err(|_| INVALID)?;
        let (status, bytes) = send(&path, &headers.0, &body, active)?;
        if !active() {
            return Err(CANCELLED.into());
        }
        match status {
            200 => (),
            401 | 403 => return Err(CONFIG.into()),
            429 => return Err("Microsoft Translator: rate or quota limit reached.".into()),
            500..=599 => return Err("Microsoft Translator: service unavailable.".into()),
            _ => return Err("Microsoft Translator: request rejected.".into()),
        }
        // Never forward a service error body, which may contain submitted data.
        let rows: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if rows.len() != end - start {
            return Err(INVALID.into());
        }
        for row in rows {
            let [translation] = row["translations"].as_array().ok_or(INVALID)?.as_slice() else {
                return Err(INVALID.into());
            };
            if !translation["to"]
                .as_str()
                .is_some_and(|lang| lang.eq_ignore_ascii_case(target))
            {
                return Err(INVALID.into());
            }
            let text = translation["text"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(INVALID)?;
            output.push(text.to_owned());
        }
        start = end;
    }
    Ok(output)
}

struct Handle(*mut c_void);

impl Handle {
    fn checked(ptr: *mut c_void) -> Result<Self> {
        if ptr.is_null() {
            Err(NETWORK.into())
        } else {
            Ok(Self(ptr))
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

// Struct fields drop in declaration order, child before parent.
struct Connection {
    conn: Handle,
    _session: Handle,
    last: std::time::Instant,
}
impl Connection {
    fn open() -> Result<Self> {
        // Synchronous worker thread. Handles unwind in reverse order on all error paths.
        unsafe {
            let session = Handle::checked(WinHttpOpen(
                w!("Gloside"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            if WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 20000) == 0 {
                return Err(NETWORK.into());
            }
            let conn = Handle::checked(WinHttpConnect(
                session.0,
                w!("api.cognitive.microsofttranslator.com"),
                443,
                0,
            ))?;

            Ok(Self {
                conn,
                _session: session,
                last: std::time::Instant::now(),
            })
        }
    }

    fn request(
        &self,
        path: &str,
        headers: &str,
        body: &[u8],
        active: &dyn Fn() -> bool,
    ) -> Result<(u32, Vec<u8>)> {
        let path: Vec<_> = path.encode_utf16().chain([0]).collect();
        let mut wide = Vec::with_capacity(headers.len() + 1);
        wide.extend(headers.encode_utf16().chain([0]));
        let headers = Secret(wide);
        unsafe {
            let req = Handle::checked(WinHttpOpenRequest(
                self.conn.0,
                w!("POST"),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let disabled = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
            if WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disabled as *const u32).cast(),
                size_of::<u32>() as u32,
            ) == 0
            {
                return Err(NETWORK.into());
            }
            if !active() {
                return Err(CANCELLED.into());
            }
            if WinHttpSendRequest(
                req.0,
                headers.0.as_ptr(),
                (headers.0.len() - 1) as u32,
                body.as_ptr().cast(),
                body.len() as u32,
                body.len() as u32,
                0,
            ) == 0
                || WinHttpReceiveResponse(req.0, null_mut()) == 0
            {
                return Err(NETWORK.into());
            }
            let mut status = 0u32;
            let mut size = size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ) == 0
            {
                return Err(NETWORK.into());
            }
            let mut bytes = Vec::new();
            if status == 200 {
                let mut buf = [0u8; 8192];
                loop {
                    if !active() {
                        return Err(CANCELLED.into());
                    }
                    let mut read = 0;
                    if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
                        == 0
                    {
                        return Err(NETWORK.into());
                    }
                    if read == 0 {
                        break;
                    }
                    if bytes.len() + read as usize > MAX_RESPONSE {
                        return Err(INVALID.into());
                    }
                    bytes.extend_from_slice(&buf[..read as usize]);
                }
            }
            Ok((status, bytes))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_in_order_under_both_limits() {
        let mut lines: Vec<_> = (0..1001).map(|n| format!("测试 {n}")).collect();
        lines.push("🧩".repeat(25_000));
        lines.push("结束".into());
        let mut batches = Vec::new();
        let result = translate_with(
            &lines,
            true,
            "mock-key",
            "eastus",
            &|| true,
            |path, h, body, _| {
                assert_eq!(path, "/translate?api-version=3.0&from=zh-Hans&to=en");
                assert!(h.contains("Ocp-Apim-Subscription-Region: eastus\r\n"));
                assert!(h.contains("Ocp-Apim-Subscription-Key: mock-key\r\n"));
                let inputs: Vec<Value> = serde_json::from_slice(body).unwrap();
                batches.push(inputs.len());
                let output: Vec<_> = inputs
                    .iter()
                    .map(|v| json!({"translations":[{"to":"en","text":v["Text"]}]}))
                    .collect();
                Ok((200, serde_json::to_vec(&output).unwrap()))
            },
        )
        .unwrap();
        assert_eq!(batches, [1000, 1, 1, 1]);
        assert_eq!(result, lines);
    }

    #[test]
    fn global_english_to_chinese_and_safe_headers() {
        assert!(headers("x\r\ninvalid", "").is_err());
        assert!(headers("x", "westus\r\n").is_err());
        assert!(!headers("x", "global").unwrap().contains("Region"));
        let out = translate_with(
            &["a \"quote\"".into()],
            false,
            "mock",
            "",
            &|| true,
            |p, h, b, _| {
                assert!(p.ends_with("from=en&to=zh-Hans"));
                assert!(!h.contains("Region"));
                assert_eq!(
                    serde_json::from_slice::<Value>(b).unwrap(),
                    json!([{"Text":"a \"quote\""}])
                );
                Ok((
                    200,
                    json!([{"translations":[{"to":"zh-Hans","text":"引号"}]}])
                        .to_string()
                        .into_bytes(),
                ))
            },
        )
        .unwrap();
        assert_eq!(out, ["引号"]);
    }

    #[test]
    fn rejects_incomplete_responses_without_exposing_content() {
        for (status, value) in [
            (200, json!([])),
            (200, json!([{"translations":[{"to":"en","text":" "}]}])),
            (
                200,
                json!([{"translations":[{"to":"fr","text":"private"}]}]),
            ),
            (401, json!({"error":"private"})),
            (429, json!({"key":"private"})),
            (302, json!("private")),
            (500, json!("private")),
        ] {
            let err = translate_with(
                &["private".into()],
                true,
                "private",
                "",
                &|| true,
                |_, _, _, _| Ok((status, value.to_string().into_bytes())),
            )
            .unwrap_err();
            assert!(!err.contains("private"));
        }
    }

    #[test]
    fn cancellation_stops_subsequent_batches_and_rejects_stale_response() {
        let active = std::cell::Cell::new(true);
        let mut calls = 0;
        let result = translate_with(
            &vec!["x".to_owned(); 1001],
            true,
            "mock",
            "",
            &|| active.get(),
            |_, _, _, _| {
                calls += 1;
                active.set(false);
                Ok((200, b"[]".to_vec()))
            },
        );
        assert_eq!(calls, 1);
        assert_eq!(result.unwrap_err(), CANCELLED);
    }
}
