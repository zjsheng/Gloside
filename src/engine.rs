//! Local inference workers. Call from the background thread only.
use serde_json::{json, Value};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{sync_channel, Receiver},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const MODEL: &str = "models/Hy-MT2-1.8B-Q4_K_M.gguf";
const NO_WINDOW: u32 = 0x0800_0000;
const DEADLINE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Block {
    pub rect: [i32; 4],
    pub text: String,
}

pub fn home() -> PathBuf {
    env::var_os("GLOSIDE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Gloside")))
        .unwrap_or_default()
}

// Keeping the only job handle here also closes the worker on abrupt UI exit.
fn worker_job(child: &Child) -> Result<OwnedHandle> {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // The job is unnamed and non-inheritable. Both handles stay live until assignment completes.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err("Cannot create worker job.".into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(info).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err("Cannot supervise local inference process.".into());
        }
        Ok(job)
    }
}

struct Worker {
    child: Child,
    _job: OwnedHandle,
    preferred: bool,
    gpu: bool,
}

impl Worker {
    fn spawn(cmd: &mut Command, gpu: bool) -> Result<Self> {
        let mut child = cmd
            .creation_flags(NO_WINDOW)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Cannot start local inference worker. Check the runtime installation.")?;
        let job = worker_job(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        Ok(Self {
            child,
            _job: job,
            preferred: gpu,
            gpu,
        })
    }
    fn reusable(&mut self, gpu: bool) -> bool {
        self.preferred == gpu && matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Ocr {
    worker: Worker,
    responses: Receiver<String>,
}

impl Ocr {
    fn start(base: &Path, gpu: bool) -> Result<Self> {
        let exe = env::current_exe()
            .map_err(|_| "Application location unavailable")?
            .with_file_name("gloside-ocr.exe");
        if !exe.is_file()
            || !base.join("ocr/onnxruntime.dll").is_file()
            || !base.join("ocr/chars.txt").is_file()
            || !["small_det", "small_rec"].iter().all(|k| {
                base.join("ocr/models")
                    .join(k)
                    .join("inference.onnx")
                    .is_file()
            })
        {
            return Err("Missing local OCR worker, runtime or models.".into());
        }
        let mut worker = Worker::spawn(
            Command::new(exe)
                .env("GLOSIDE_HOME", base)
                .arg(if gpu { "gpu" } else { "cpu" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
            gpu,
        )?;
        let stdout = worker.child.stdout.take().ok_or("OCR output unavailable")?;
        let (tx, responses) = sync_channel(1);
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        if responses.recv_timeout(DEADLINE).as_deref() != Ok("READY") {
            return Err("OCR initialization failed.".into());
        }
        Ok(Self { worker, responses })
    }
    fn request(&mut self, bmp: &[u8]) -> Result<Vec<Block>> {
        let input = self
            .worker
            .child
            .stdin
            .as_mut()
            .ok_or("OCR input unavailable")?;
        writeln!(input, "{}", bmp.len())
            .and_then(|_| input.write_all(bmp))
            .and_then(|_| input.flush())
            .map_err(|_| "OCR worker stopped")?;
        let line = self
            .responses
            .recv_timeout(DEADLINE)
            .map_err(|_| "OCR worker stopped or timed out")?;
        parse_blocks(&line)
    }
}

fn parse_blocks(line: &str) -> Result<Vec<Block>> {
    let data: Value = serde_json::from_str(line).map_err(|_| "Invalid OCR response")?;
    data.as_array()
        .ok_or("Cannot recognize this image")?
        .iter()
        .map(|b| {
            let rect: [i32; 4] =
                serde_json::from_value(b["rect"].clone()).map_err(|_| "Invalid OCR coordinates")?;
            let text = b["text"]
                .as_str()
                .ok_or("Missing OCR text")?
                .trim()
                .to_owned();
            if rect[0] >= rect[2] || rect[1] >= rect[3] || text.is_empty() {
                return Err("Invalid OCR block".into());
            }
            Ok(Block { rect, text })
        })
        .collect()
}

// Pass a short-lived, locally generated secret only to this worker's environment.
fn session_key() -> Result<String> {
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(
            handle: *mut std::ffi::c_void,
            buf: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
    }
    let mut bytes = [0u8; 32];
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG permits a null algorithm handle.
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            2,
        )
    } != 0
    {
        return Err("Could not initialize the local translation session.".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Translator {
    worker: Worker,
    addr: SocketAddr,
    key: String,
}

impl Translator {
    fn start(base: &Path, gpu: bool) -> Result<Self> {
        let dir = base.join("mt");
        let exe = dir.join("llama-server.exe");
        let model = base.join(MODEL);
        if !exe.is_file() || !model.is_file() {
            return Err("Missing offline translation runtime or model.".into());
        }
        if gpu && !dir.join("ggml-vulkan.dll").is_file() {
            return Err("Missing Vulkan backend".into());
        }
        let addr = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|s| s.local_addr())
            .map_err(|_| "No local port available")?;
        let key = session_key()?;
        let mut c = Command::new(exe);
        let threads = if gpu {
            4
        } else {
            thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(1, 8))
        }
        .to_string();
        c.current_dir(&dir)
            .env("LLAMA_API_KEY", &key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .arg("-m")
            .arg(model)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &addr.port().to_string(),
                "-t",
                &threads,
                "-tb",
                &threads,
                "-np",
                "1",
                "-c",
                "2048",
                "--poll",
                "0",
                "--cache-ram",
                "0",
                "--no-cache-prompt",
                "--no-cache-idle-slots",
                "--no-webui",
                "--no-slots",
                "--log-disable",
                "--no-context-shift",
            ]);
        if gpu {
            c.args(["--device", "Vulkan0", "-ngl", "all"]);
        } else {
            c.args([
                "--device",
                "none",
                "-ngl",
                "0",
                "--no-op-offload",
                "--no-kv-offload",
                "--no-repack",
            ]);
        }
        let mut t = Self {
            worker: Worker::spawn(&mut c, gpu)?,
            addr,
            key,
        };
        let start = Instant::now();
        while start.elapsed() < DEADLINE && t.worker.reusable(gpu) {
            if t.http("GET", "/health", "", Duration::from_secs(1)).is_ok() {
                return Ok(t);
            }
            thread::sleep(Duration::from_millis(80));
        }
        Err("Offline translation model could not start.".into())
    }

    fn http(&self, method: &str, path: &str, body: &str, timeout: Duration) -> Result<Value> {
        let mut s = TcpStream::connect_timeout(&self.addr, Duration::from_millis(400))
            .map_err(|_| "Local worker unavailable")?;
        s.set_read_timeout(Some(timeout))
            .and_then(|_| s.set_write_timeout(Some(timeout)))
            .map_err(|_| "Cannot set local timeout")?;
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.addr, self.key, body.len()
        ).map_err(|_| "Local request failed")?;
        let mut buf = String::new();
        s.take(2 * 1024 * 1024)
            .read_to_string(&mut buf)
            .map_err(|_| "Translation worker did not respond")?;
        let (headers, data) = buf
            .split_once("\r\n\r\n")
            .ok_or("Malformed local response")?;
        if headers.split_ascii_whitespace().nth(1) != Some("200") {
            return Err("Local translation request failed.".into());
        }
        serde_json::from_str(data).map_err(|_| "Malformed local translation result".into())
    }

    fn batch(&self, lines: &[String], english: bool) -> Result<Vec<String>> {
        let lang = if english { "英语" } else { "简体中文" };
        let prompt = format!(
            "将以下软件界面文本逐行翻译为{lang}。每行对应一个译文，保持原有换行和顺序，\
             准确保留文件名、数值、错误码和快捷键，只输出译文，不要解释：\n{}",
            lines.join("\n")
        );
        let body = json!({
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0,
            "seed": 42,
            "max_tokens": 768,
            "cache_prompt": false,
            "stream": false
        })
        .to_string();
        let response = self.http("POST", "/v1/chat/completions", &body, DEADLINE)?;
        let answer = &response["choices"][0];
        if answer["finish_reason"] != "stop" {
            return Err("Incomplete translation.".into());
        }
        let text = answer["message"]["content"]
            .as_str()
            .ok_or("Missing translation")?
            .trim();
        let out: Vec<_> = text.lines().map(|s| s.trim().to_owned()).collect();
        if out.len() == lines.len() && out.iter().all(|s| !s.is_empty()) {
            return Ok(out);
        }
        if lines.len() == 1 {
            return Err("Unexpected translation line count.".into());
        }
        let mid = lines.len() / 2;
        let mut result = self.batch(&lines[..mid], english)?;
        result.extend(self.batch(&lines[mid..], english)?);
        Ok(result)
    }
}

#[derive(Default)]
pub struct Engine {
    ocr: Option<Ocr>,
    mt: Option<Translator>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn release(&mut self) {
        self.ocr = None;
        self.mt = None;
    }
    pub fn devices(&self) -> (Option<bool>, Option<bool>) {
        (
            self.ocr.as_ref().map(|o| o.worker.gpu),
            self.mt.as_ref().map(|t| t.worker.gpu),
        )
    }
    pub fn pids(&self) -> Vec<u32> {
        [
            self.ocr.as_ref().map(|o| o.worker.child.id()),
            self.mt.as_ref().map(|t| t.worker.child.id()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
    pub fn recognize_bytes(&mut self, bmp: &[u8], gpu: bool) -> Result<Vec<Block>> {
        if !bmp.starts_with(b"BM") || bmp.len() > 256 * 1024 * 1024 {
            return Err("Invalid BMP input.".into());
        }
        let base = home();
        if !base.is_absolute() {
            return Err("Local model directory unavailable.".into());
        }
        if !self.ocr.as_mut().is_some_and(|o| o.worker.reusable(gpu)) {
            self.ocr = None;
            let mut o = Ocr::start(&base, gpu).or_else(|e| {
                if gpu {
                    Ocr::start(&base, false)
                } else {
                    Err(e)
                }
            })?;
            o.worker.preferred = gpu;
            self.ocr = Some(o);
        }
        let result = self.ocr.as_mut().unwrap().request(bmp);
        if result.is_err() {
            self.ocr = None;
        }
        result
    }

    fn ensure_translation(&mut self, gpu: bool) -> Result<()> {
        let base = home();
        if !base.is_absolute() {
            return Err("Local model directory unavailable.".into());
        }
        if !self.mt.as_mut().is_some_and(|t| t.worker.reusable(gpu)) {
            self.mt = None;
            let mut t = Translator::start(&base, gpu).or_else(|e| {
                if gpu {
                    Translator::start(&base, false)
                } else {
                    Err(e)
                }
            })?;
            t.worker.preferred = gpu;
            self.mt = Some(t);
        }
        Ok(())
    }

    // Overlap the two independent cold starts. Cached translations must
    // remain usable without launching a translation worker.
    pub fn screen_ocr(
        &mut self,
        bmp: &[u8],
        ocr_gpu: bool,
        mt_gpu: bool,
        preload: bool,
    ) -> Result<(Vec<Block>, u128)> {
        let start = Instant::now();
        if !preload || self.mt.is_some() || self.ocr.is_some() {
            return self
                .recognize_bytes(bmp, ocr_gpu)
                .map(|v| (v, start.elapsed().as_millis()));
        }
        thread::scope(|scope| {
            let loading = scope.spawn(move || {
                let mut mt = Engine::new();
                mt.ensure_translation(mt_gpu)?;
                Ok(mt.mt)
            });
            let result = self.recognize_bytes(bmp, ocr_gpu);
            let ocr_ms = start.elapsed().as_millis();
            let loaded: Result<Option<Translator>> =
                loading.join().map_err(|_| "Translation worker failed")?;
            let blocks = result?;
            if !blocks.is_empty() {
                self.mt = loaded?;
            }
            Ok((blocks, ocr_ms))
        })
    }
    pub fn translate(
        &mut self,
        lines: &[String],
        to_english: bool,
        gpu: bool,
    ) -> Result<Vec<String>> {
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        self.ensure_translation(gpu)?;
        let mut out = Vec::with_capacity(lines.len());
        let mut batch = Vec::new();
        let mut bytes = 0;
        for line in lines {
            let s = line.replace(['\r', '\n'], " ");
            if s.trim().is_empty() || s.len() > 1100 {
                return Err("Empty or oversized text block.".into());
            }
            if batch.len() == 6 || bytes + s.len() > 1100 {
                out.extend(self.mt.as_ref().unwrap().batch(&batch, to_english)?);
                batch.clear();
                bytes = 0;
            }
            bytes += s.len();
            batch.push(s);
        }
        out.extend(self.mt.as_ref().unwrap().batch(&batch, to_english)?);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_ocr() {
        assert_eq!(
            parse_blocks(r#"[{"rect":[0,0,4,5],"text":"菜单"}]"#).unwrap()[0].text,
            "菜单"
        );
        for bad in [
            r#"{"error":"bad"}"#,
            r#"[{"rect":[0,5,4,5],"text":"x"}]"#,
            "",
        ] {
            assert!(parse_blocks(bad).is_err());
        }
    }
    #[test]
    fn empty_input_is_idle() {
        let mut engine = Engine::new();
        assert!(engine.translate(&[], true, true).unwrap().is_empty());
        assert!(engine.pids().is_empty());
    }
}
