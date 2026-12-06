use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::PathBuf,
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::*, GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT,
    },
    System::{Pipes::*, Threading::*},
};

pub(crate) const HOST: &str = "com.gloside.translate";
const MAX_PACKET: usize = 128 * 1024;
enum Request {
    Provider,
    Translate(Vec<String>, bool, Option<bool>),
}

fn provider_name(microsoft: bool) -> &'static str {
    if microsoft {
        "microsoft"
    } else {
        "offline"
    }
}
type ResultText<T> = Result<T, String>;

fn allowed(manifest: &Value, origin: &str) -> bool {
    let Some(id) = origin
        .strip_prefix("chrome-extension://")
        .and_then(|s| s.strip_suffix('/'))
    else {
        return false;
    };
    id.len() == 32
        && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
        && manifest["name"] == HOST
        && manifest["type"] == "stdio"
        && manifest["allowed_origins"] == json!([origin])
}

fn request(v: &Value) -> ResultText<Request> {
    if v.get("type").is_some() {
        return if v == &json!({"type":"provider"}) {
            Ok(Request::Provider)
        } else {
            Err("invalid request".into())
        };
    }
    let expected = match v.get("provider") {
        None => None,
        Some(p) if p == "offline" => Some(false),
        Some(p) if p == "microsoft" => Some(true),
        _ => return Err("invalid provider".into()),
    };
    let direction = v["to_english"].as_bool().ok_or("direction")?;
    let lines = v["lines"].as_array().ok_or("lines")?;
    if !(1..=8).contains(&lines.len()) {
        return Err("line count".into());
    }
    let mut size = 0;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let text = line.as_str().ok_or("invalid input")?;
        size += text.encode_utf16().count();
        if text.len() > 1100
            || text.trim().is_empty()
            || text.contains(['\r', '\n', '\0'])
            || size > 1500
        {
            return Err("invalid input".into());
        }
        out.push(text.to_owned());
    }
    Ok(Request::Translate(out, direction, expected))
}

// Both Chrome native messaging and the per-user local pipe use one little-endian
// byte count followed by the UTF-8 payload. Never log the payload.
fn recv(input: &mut impl Read) -> io::Result<Option<Value>> {
    let mut len = [0; 4];
    if input.read(&mut len[..1])? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut len[1..])?;
    let count = u32::from_le_bytes(len) as usize;
    if !(1..=MAX_PACKET).contains(&count) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; count];
    input.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

fn send(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() > MAX_PACKET {
        return Err(io::ErrorKind::InvalidData.into());
    }
    output.write_all(&(bytes.len() as u32).to_le_bytes())?;
    output.write_all(&bytes)?;
    output.flush()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn user_sid() -> ResultText<String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err("Cannot read local user identity".into());
        }
        let mut needed = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
        let mut data = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            data.as_mut_ptr().cast(),
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 || (needed as usize) < size_of::<TOKEN_USER>() {
            return Err("Invalid user identity".into());
        }
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        let mut text = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err("Cannot format user identity".into());
        }
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(sid)
    }
}

fn pipe_name(sid: &str) -> String {
    format!(r"\\.\pipe\Gloside-translate-v1-{sid}")
}

fn create_pipe(sid: &str, name: &str) -> ResultText<File> {
    unsafe {
        let mut descriptor = null_mut();
        let acl = wide(&format!("D:P(A;;GA;;;{sid})"));
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err("Cannot restrict pipe access".into());
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            MAX_PACKET as u32,
            MAX_PACKET as u32,
            1000,
            &sa,
        );
        LocalFree(descriptor);
        if h == INVALID_HANDLE_VALUE {
            return Err("Cannot start Gloside bridge".into());
        }
        Ok(File::from_raw_handle(h))
    }
}

// Reject another executable accepting the same pipe name or injecting work.
// The DACL separately limits clients to this Windows user.
fn same_executable(pipe: &File, server: bool) -> bool {
    unsafe {
        let mut pid = 0;
        let ok = if server {
            GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid)
        } else {
            GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid)
        };
        if ok == 0 {
            return false;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        ok != 0
            && exe
                .as_os_str()
                .encode_wide()
                .eq(path[..len as usize].iter().copied())
    }
}

fn relay(name: &str, input: &Value) -> ResultText<Value> {
    let packet = match request(input)? {
        Request::Provider => json!({"type":"provider"}),
        Request::Translate(lines, to_english, expected) => {
            let mut packet = json!({"lines":lines,"to_english":to_english});
            if let Some(online) = expected {
                packet["provider"] = json!(provider_name(online));
            }
            packet
        }
    };
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut missing_since = None;
    let mut pipe = loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
            .open(name)
        {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < deadline => unsafe {
                WaitNamedPipeW(wide(name).as_ptr(), 200);
            },
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && missing_since.get_or_insert_with(Instant::now).elapsed()
                        < Duration::from_millis(250) =>
            {
                thread::sleep(Duration::from_millis(5))
            }
            _ => return Err("desktop unavailable".into()),
        }
    };
    if !same_executable(&pipe, true) {
        return Err("Unexpected desktop process".into());
    }
    send(&mut pipe, &packet).map_err(|_| "desktop write")?;
    recv(&mut pipe)
        .map_err(|_| "desktop read")?
        .ok_or_else(|| "desktop closed".into())
}

pub(crate) fn manifest_path() -> io::Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is unavailable")
    })?)
        .join("Gloside")
        .join("chrome")
        .join(format!("{HOST}.json")))
}

pub fn host(origin: &str) -> ResultText<()> {
    let path = manifest_path().map_err(|_| "No app directory")?;
    let manifest: Value =
        serde_json::from_slice(&fs::read(path).map_err(|_| "Host not registered")?)
            .map_err(|_| "Invalid registration")?;
    if !allowed(&manifest, origin) {
        return Err("Unregistered extension".into());
    }
    let name = pipe_name(&user_sid()?);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(message) = recv(&mut input).map_err(|_| "Invalid frame")? {
        let reply =
            relay(&name, &message).unwrap_or_else(|_| json!({"error":"desktop unavailable"}));
        send(&mut output, &reply).map_err(|_| "Host output closed")?;
    }
    Ok(())
}

fn serve(
    pipe: &mut File,
    cache: &crate::cache::Cache,
    dispatch: &impl Fn(Vec<String>, bool, usize) -> ResultText<Vec<String>>,
) {
    if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) } == 0
        && io::Error::last_os_error().raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32)
    {
        return;
    }
    if !same_executable(pipe, false) {
        return;
    }
    let Ok(Some(v)) = recv(pipe) else {
        return;
    };
    let Ok(req) = request(&v) else {
        return;
    };
    // Carry the checked epoch into the queue so a switch cannot reroute local text.
    let (epoch, online) = cache.provider_snapshot();
    let result = match req {
        Request::Provider => json!({"provider":provider_name(online)}),
        Request::Translate(_, _, Some(expected)) if expected != online => {
            json!({"error":"provider_changed"})
        }
        Request::Translate(lines, direction, _) => {
            let n = lines.len();
            match dispatch(lines, direction, epoch) {
                _ if cache.epoch() != epoch => json!({"error":"provider_changed"}),
                Ok(items) if items.len() == n && items.iter().all(|t| !t.trim().is_empty()) => {
                    json!({"translations":items})
                }
                _ => json!({"error":"translation failed"}),
            }
        }
    };
    let _ = send(pipe, &result);
}

pub fn listen(
    cache: crate::cache::Cache,
    dispatch: impl Fn(Vec<String>, bool, usize) -> ResultText<Vec<String>> + Send + 'static,
) -> ResultText<()> {
    let sid = user_sid()?;
    let name = pipe_name(&sid);
    let mut pipe = create_pipe(&sid, &name)?;
    thread::Builder::new()
        .name("gloside-chrome".into())
        .spawn(move || loop {
            serve(&mut pipe, &cache, &dispatch);
            drop(pipe);
            // The previous client can still be draining its response.
            let deadline = Instant::now() + Duration::from_secs(2);
            pipe = loop {
                match create_pipe(&sid, &name) {
                    Ok(next) => break next,
                    Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                    Err(_) => return,
                }
            };
        })
        .map_err(|_| "Failed to start Gloside bridge thread")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_origin_limits_and_frames() {
        let origin = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
        let m = json!({"name":HOST,"type":"stdio","allowed_origins":[origin]});
        assert!(allowed(&m, origin));
        assert!(!allowed(
            &m,
            "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/"
        ));
        assert!(!allowed(&m, "https://example.org/"));
        assert!(request(&json!({"lines":["打开"],"to_english":true})).is_ok());
        assert!(request(&json!({"type":"provider","lines":["private"]})).is_err());
        for invalid in [json!(null), json!(false), json!("other")] {
            assert!(request(&json!({"lines":["a"],"to_english":true,"provider":invalid})).is_err());
        }
        assert!(request(&json!({"lines":["a\nb"],"to_english":true})).is_err());
        assert!(request(&json!({"lines":["a".repeat(1501)],"to_english":true})).is_err());
        assert!(request(&json!({"lines":vec!["a";9],"to_english":true})).is_err());
        let mut buf = vec![];
        send(&mut buf, &json!(["简体中文"])).unwrap();
        let mut stream = &buf[..];
        assert_eq!(recv(&mut stream).unwrap(), Some(json!(["简体中文"])));
        assert_eq!(recv(&mut stream).unwrap(), None);
        assert!(recv(&mut &buf[..2]).is_err());
        assert!(recv(&mut &[255u8; 4][..]).is_err());
    }
    #[test]
    fn provider_probes_and_pinned_translations() {
        let sid = user_sid().unwrap();
        for online in [false, true] {
            let provider = provider_name(online);
            let packet = |name| json!({"lines":["a"],"to_english":false,"provider":name});
            for (i, (input, expected)) in [
                (json!({"type":"provider"}), json!({"provider":provider})),
                (
                    packet(provider_name(!online)),
                    json!({"error":"provider_changed"}),
                ),
                (packet(provider), json!({"translations":["A"]})),
                (packet(provider), json!({"error":"provider_changed"})),
            ]
            .into_iter()
            .enumerate()
            {
                let name = format!(
                    "{}-probe-{}-{online}-{i}",
                    pipe_name(&sid),
                    std::process::id()
                );
                let mut server = create_pipe(&sid, &name).unwrap();
                let worker = thread::spawn(move || {
                    let cache = crate::cache::Cache::default();
                    cache.set_microsoft(online);
                    serve(&mut server, &cache, &|_, _, epoch| {
                        assert!(i >= 2, "probe or mismatched packet reached translator");
                        assert_eq!(cache.microsoft(epoch), Ok(online));
                        if i == 3 {
                            cache.set_microsoft(!online);
                            assert!(cache.microsoft(epoch).is_err());
                        }
                        Ok(vec!["A".into()])
                    });
                });
                assert_eq!(relay(&name, &input).unwrap(), expected);
                worker.join().unwrap();
            }
        }
    }
    #[test]
    fn round_trip_private_pipe() {
        let sid = user_sid().unwrap();
        let name = format!("{}-test-{}", pipe_name(&sid), std::process::id());
        let mut server = create_pipe(&sid, &name).unwrap();
        let worker = thread::spawn(move || {
            serve(&mut server, &Default::default(), &|rows, en, _| {
                assert!(en);
                assert_eq!(rows, ["打开"]);
                Ok(vec!["Open".to_string()])
            })
        });
        let response = relay(&name, &json!({"lines":["打开"],"to_english":true})).unwrap();
        assert_eq!(response, json!({"translations":["Open"]}));
        worker.join().unwrap();
    }
}

#[cfg(test)]
pub fn test_with_model(s: crate::service::Service) -> Vec<String> {
    let sid = user_sid().unwrap();
    let name = format!("{}-model-check-{}", pipe_name(&sid), std::process::id());
    let mut server = create_pipe(&sid, &name).unwrap();
    let worker = thread::spawn(move || {
        serve(&mut server, &s.cache, &|lines, en, epoch| {
            s.browser_at(lines, en, epoch)
        })
    });
    let answer = relay(&name, &json!({"lines":["打开设置"],"to_english":true})).unwrap();
    worker.join().unwrap();
    serde_json::from_value(answer["translations"].clone()).unwrap()
}
