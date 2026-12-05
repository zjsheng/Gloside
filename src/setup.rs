mod fetch;

use crate::t;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver},
        Arc,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const PAGE: usize = 24;
pub const OPEN: usize = 70;
pub const OFFLINE: usize = 71;
pub const MICROSOFT: usize = 72;
pub const LATER: usize = 73;
pub const STOP: usize = 74;
pub const OCR_ONLY: usize = 75;
pub const DONE: u32 = WM_APP + 25;
pub const TIMER: usize = 205;

struct Asset {
    name: &'static str,
    host: &'static str,
    path: &'static str,
    sha: &'static str,
    size: u64,
}

const DET: Asset = Asset {
    name: "PP-OCR detector",
    host: "huggingface.co",
    path: "/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx",
    sha: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
    size: 9_880_512,
};
const REC: Asset = Asset {
    name: "PP-OCR recognizer",
    host: "huggingface.co",
    path: "/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx",
    sha: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
    size: 21_159_378,
};
const ALPHABET: Asset = Asset {
    name: "PP-OCR alphabet",
    host: "huggingface.co",
    path: "/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml",
    sha: "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1",
    size: 150_579,
};
const ORT: Asset = Asset {
    name: "ONNX Runtime",
    host: "files.pythonhosted.org",
    path: "/packages/60/53/2bd2696fac19cf8ca55496a0bcfe431f3aff9579eabbb0e231dc238acf6f/onnxruntime_directml-1.24.4-cp313-cp313-win_amd64.whl",
    sha: "2f1031cb2281e5b27cca9efe0b9399317c7286e4d226f7a79d4ab79bbd94d19e",
    size: 25_112_253,
};
const Q4: Asset = Asset {
    name: "Hy-MT2 Q4",
    host: "huggingface.co",
    path: "/tencent/Hy-MT2-1.8B-GGUF/resolve/6c541cd9ceb0f6ae60efb2c29fb597a498203db1/Hy-MT2-1.8B-Q4_K_M.gguf",
    sha: "dc5f44fcf1fa496ee7ad725982c0c8c553a4de00259b53af84c4b89fb0c06699",
    size: 1_133_080_448,
};
const LLAMA: Asset = Asset {
    name: "llama.cpp",
    host: "github.com",
    path: "/ggml-org/llama.cpp/releases/download/b12948/llama-b12948-bin-win-vulkan-x64.zip",
    sha: "71b68fe81739eea23b990c4a83661e83a346f9e2fbc5aa03551632fc51a0ae71",
    size: 38_240_674,
};

const DET_PATH: &str = "ocr/models/small_det/inference.onnx";
const REC_PATH: &str = "ocr/models/small_rec/inference.onnx";
const ORT_FILES: &[(&str, &str)] = &[
    ("onnxruntime/LICENSE", "ocr/LICENSE"),
    ("onnxruntime/Privacy.md", "ocr/Privacy.md"),
    (
        "onnxruntime/ThirdPartyNotices.txt",
        "ocr/ThirdPartyNotices.txt",
    ),
    ("onnxruntime/capi/DirectML.dll", "ocr/DirectML.dll"),
    ("onnxruntime/capi/onnxruntime.dll", "ocr/onnxruntime.dll"),
    (
        "onnxruntime/capi/onnxruntime_providers_shared.dll",
        "ocr/onnxruntime_providers_shared.dll",
    ),
];
const LLAMA_FILES: &[&str] = &[
    "ggml-base.dll",
    "ggml.dll",
    "libomp.dll",
    "llama-server.exe",
    "llama-server-impl.dll",
    "llama-common.dll",
    "llama.dll",
    "mtmd.dll",
    "LICENSE-LLVM-OpenMP",
    "ggml-vulkan.dll",
];
const MIB: f64 = 1024. * 1024.;

pub fn ready_ocr(base: &Path) -> bool {
    [
        DET_PATH,
        REC_PATH,
        "ocr/chars.txt",
        "ocr/onnxruntime.dll",
        "ocr/onnxruntime_providers_shared.dll",
        "ocr/DirectML.dll",
    ]
    .iter()
    .all(|file| base.join(file).is_file())
}

pub fn ready_offline(base: &Path) -> bool {
    ready_ocr(base) && ready_mt(base)
}

fn ready_mt(base: &Path) -> bool {
    base.join(crate::engine::MODEL).is_file()
        && [
            "llama-server.exe",
            "llama-server-impl.dll",
            "llama.dll",
            "ggml.dll",
        ]
        .iter()
        .all(|name| base.join("mt").join(name).is_file())
}

pub fn size(base: &Path, offline: bool) -> u64 {
    let ocr = if ready_ocr(base) {
        0
    } else {
        DET.size + REC.size + ALPHABET.size + ORT.size
    };
    let mt = if offline && !ready_mt(base) {
        Q4.size + LLAMA.size
    } else {
        0
    };
    ocr + mt
}

pub fn size_label(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", bytes as f64 / MIB / 1024.)
    } else {
        format!("{:.0} MiB", bytes as f64 / MIB)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Offline,
    Ocr,
}

#[derive(Debug)]
pub enum Failure {
    Cancelled,
    Network(Option<i32>),
    Content(&'static str),
    Conflict(PathBuf),
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl Failure {
    pub fn message(&self, zh: bool) -> String {
        match self {
            Self::Cancelled => t(
                zh,
                "下载已暂停，点击下载可继续。",
                "Download paused. Select Download to resume.",
            )
            .into(),
            Self::Network(code) => {
                let mut text = t(
                    zh,
                    "连接下载源失败。请检查网络后重试",
                    "Could not reach the download source. Check your connection and retry",
                )
                .to_owned();
                if let Some(code) = code {
                    text.push_str(&format!(" ({code})"));
                }
                text
            }
            Self::Content(name) => format!(
                "{} · {name}",
                t(
                    zh,
                    "文件未通过校验，请重试",
                    "File verification failed. Try again"
                )
            ),
            Self::Conflict(file) => format!(
                "{} · {}",
                t(
                    zh,
                    "现有文件与此版本不一致，请检查模型目录",
                    "Existing file differs. Check the model folder"
                ),
                file.display()
            ),
            Self::Io(e) => {
                let message = if e.raw_os_error() == Some(112) {
                    t(
                        zh,
                        "磁盘空间不足，请腾出空间后重试",
                        "Free up disk space and try again",
                    )
                } else {
                    t(
                        zh,
                        "无法写入模型目录，请检查空间和权限",
                        "Cannot write to the model folder. Check disk space and permissions",
                    )
                };
                format!("{message} ({})", e.raw_os_error().unwrap_or(0))
            }
        }
    }
}

#[derive(Default)]
struct JobState {
    stop: AtomicBool,
    done: AtomicU64,
    verify: AtomicBool,
}

impl JobState {
    fn check(&self) -> Result<(), Failure> {
        if self.stop.load(Relaxed) {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }
}

pub struct Job {
    pub mode: Mode,
    pub total: u64,
    state: Arc<JobState>,
    pub result: Receiver<Result<(), Failure>>,
}

impl Job {
    pub fn start(owner: isize, mode: Mode, base: PathBuf) -> io::Result<Self> {
        let (tx, result) = mpsc::sync_channel(1);
        let state = Arc::new(JobState::default());
        let worker = state.clone();
        let total = size(&base, mode == Mode::Offline);
        std::thread::Builder::new()
            .name("model-download".into())
            .spawn(move || {
                let _ = tx.send(install(&base, mode, &worker));
                unsafe { PostMessageW(owner as _, DONE, 0, 0) };
            })?;
        Ok(Self {
            mode,
            total,
            state,
            result,
        })
    }

    pub fn stop(&self) {
        self.state.stop.store(true, Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.state.stop.load(Relaxed)
    }

    pub fn progress(&self) -> (u64, bool) {
        (
            self.state.done.load(Relaxed),
            self.state.verify.load(Relaxed),
        )
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

fn cached(cache: &Path, asset: &Asset) -> PathBuf {
    cache.join(format!("{}.part", asset.sha))
}

fn alphabet(path: &Path) -> Result<String, Failure> {
    let invalid = || Failure::Content(ALPHABET.name);
    let yaml = fs::read_to_string(path)?;
    let doc = yaml_rust2::YamlLoader::load_from_str(&yaml).map_err(|_| invalid())?;
    let entries = doc
        .first()
        .and_then(|root| root["PostProcess"]["character_dict"].as_vec())
        .ok_or_else(invalid)?;
    let mut chars = String::new();
    for entry in entries {
        chars.push_str(entry.as_str().ok_or_else(invalid)?);
    }
    if format!("{:x}", Sha256::digest(chars.as_bytes()))
        != "42e8a0edc6ce53421aee16ff2c668b42d38a9e32a2b0056ffdcfaaeaf06f1b46"
    {
        return Err(invalid());
    }
    Ok(chars)
}

type Archive = zip::ZipArchive<File>;

fn archive(cache: &Path, asset: &Asset) -> Result<Archive, Failure> {
    zip::ZipArchive::new(File::open(cached(cache, asset))?)
        .map_err(|_| Failure::Content(asset.name))
}

fn extract(zip: &mut Archive, name: &str, path: &Path, state: &JobState) -> Result<(), Failure> {
    state.check()?;
    fs::create_dir_all(path.parent().unwrap())?;
    let mut entry = zip
        .by_name(name)
        .map_err(|_| Failure::Content("Windows runtime"))?;
    let mut out = File::create(path)?;
    io::copy(&mut entry, &mut out)?;
    out.flush()?;
    Ok(())
}

fn fetch_assets(
    assets: &[&Asset],
    cache: &Path,
    state: &JobState,
    offset: &mut u64,
) -> Result<(), Failure> {
    for &asset in assets {
        state.check()?;
        fetch::download(asset, &cached(cache, asset), state, *offset)?;
        *offset += asset.size;
    }
    state.verify.store(true, Relaxed);
    Ok(())
}

fn publish(base: &Path, files: Vec<(PathBuf, PathBuf)>, state: &JobState) -> Result<(), Failure> {
    let mut missing = Vec::new();
    for (source, relative) in files {
        let target = base.join(&relative);
        if target.exists() {
            if fetch::hash(&source, state)? != fetch::hash(&target, state)? {
                return Err(Failure::Conflict(relative));
            }
        } else {
            missing.push((source, target));
        }
    }
    state.check()?;
    for (source, target) in missing {
        fs::create_dir_all(target.parent().unwrap())?;
        fs::rename(source, target)?;
    }
    Ok(())
}

fn install_ocr(
    base: &Path,
    cache: &Path,
    stage: &Path,
    state: &JobState,
    offset: &mut u64,
) -> Result<(), Failure> {
    let assets = [&DET, &REC, &ALPHABET, &ORT];
    fetch_assets(&assets, cache, state, offset)?;
    let mut zip = archive(cache, &ORT)?;
    let mut files = Vec::new();
    for &(name, relative) in ORT_FILES {
        let path = stage.join(relative);
        extract(&mut zip, name, &path, state)?;
        files.push((path, relative.into()));
    }
    drop(zip);
    let chars = stage.join("ocr/chars.txt");
    fs::write(&chars, alphabet(&cached(cache, &ALPHABET))?)?;
    files.push((chars, "ocr/chars.txt".into()));
    files.push((cached(cache, &DET), DET_PATH.into()));
    files.push((cached(cache, &REC), REC_PATH.into()));
    publish(base, files, state)?;
    for asset in assets {
        let _ = fs::remove_file(cached(cache, asset));
    }
    Ok(())
}

fn install_mt(
    base: &Path,
    cache: &Path,
    stage: &Path,
    state: &JobState,
    offset: &mut u64,
) -> Result<(), Failure> {
    let assets = [&LLAMA, &Q4];
    fetch_assets(&assets, cache, state, offset)?;
    let mut zip = archive(cache, &LLAMA)?;
    let cpu: Vec<_> = zip
        .file_names()
        .filter(|n| {
            n.starts_with("ggml-cpu-")
                && n.ends_with(".dll")
                && n.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .map(str::to_owned)
        .collect();
    if cpu.is_empty() {
        return Err(Failure::Content(LLAMA.name));
    }
    let mut files = Vec::new();
    for name in LLAMA_FILES
        .iter()
        .copied()
        .chain(cpu.iter().map(String::as_str))
    {
        let relative = Path::new("mt").join(name);
        let path = stage.join(&relative);
        extract(&mut zip, name, &path, state)?;
        files.push((path, relative));
    }
    drop(zip);
    files.push((cached(cache, &Q4), crate::engine::MODEL.into()));
    publish(base, files, state)?;
    for asset in assets {
        let _ = fs::remove_file(cached(cache, asset));
    }
    Ok(())
}

fn install(base: &Path, mode: Mode, state: &JobState) -> Result<(), Failure> {
    let cache = base.join("model-downloads");
    fs::create_dir_all(&cache)?;
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(cache.join("install.lock"))?;
    let existing_ocr = ready_ocr(base);
    let existing_mt = ready_mt(base);
    let stage = (0..100)
        .map(|i| cache.join(format!("stage-{}-{i}", std::process::id())))
        .find(|path| fs::create_dir(path).is_ok())
        .ok_or_else(|| io::Error::other("Cannot create a staging directory"))?;
    let result = (|| {
        let mut offset = 0;
        if !existing_ocr {
            install_ocr(base, &cache, &stage, state, &mut offset)?;
        }
        if mode == Mode::Offline && !existing_mt {
            install_mt(base, &cache, &stage, state, &mut offset)?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads and installs components into GLOSIDE_SETUP_TEST_DIR"]
    fn installs_into_clean_data_directory() {
        let Some(dir) = std::env::var_os("GLOSIDE_SETUP_TEST_DIR") else {
            return;
        };
        let base = PathBuf::from(dir);
        assert!(!ready_ocr(&base));
        assert!(!ready_offline(&base));
        let state = JobState::default();
        install(&base, Mode::Ocr, &state).unwrap();
        assert!(ready_ocr(&base));
        assert!(!base.join(crate::engine::MODEL).exists());
        eprintln!("Installed OCR only, {} bytes", state.done.load(Relaxed));
        if std::env::var_os("GLOSIDE_SETUP_TEST_OFFLINE").is_some() {
            let state = JobState::default();
            install(&base, Mode::Offline, &state).unwrap();
            assert!(ready_offline(&base));
            eprintln!(
                "Installed offline translation, {} bytes",
                state.done.load(Relaxed)
            );
        }
    }
}
