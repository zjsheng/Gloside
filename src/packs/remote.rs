//! Publisher files are optional. The JSON settings contain only IDs and enable flags.
use super::{Pack, Rule};
use crate::{glossary::Entry, pack_download, t, term_io};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

pub(super) fn catalog() -> impl Iterator<Item = Pack> {
    [
        ("15417", "电工学", "Electrical engineering", 4482, "364 KB"),
        ("15398", "通信工程", "Telecommunications", 13111, "1 MB"),
        ("15263", "材料科学", "Materials science", 8539, "776 KB"),
        ("15290", "数学", "Mathematics", 6346, "505 KB"),
        ("microsoft", "微软 IT 术语", "Microsoft IT", 57236, "4.1 MB"),
    ]
    .into_iter()
    .map(|(id, cn, en, count, size)| Pack {
        id: id.into(),
        name_zh: cn.into(),
        name_en: en.into(),
        count,
        size,
        installed: false,
        enabled: false,
        file: None,
    })
}
fn path(dir: &Path, id: &str) -> PathBuf {
    dir.join("term-packs").join(if id == "microsoft" {
        "microsoft.tbx".into()
    } else {
        format!("{id}.csv")
    })
}
fn verified(file: &Path, id: &str) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || meta.len() > 46_000_000 {
        return None;
    }
    fs::read(file).ok().filter(|b| pack_download::verify(id, b))
}
pub(crate) fn attach(packs: &mut [Pack], dir: &Path) {
    for p in packs.iter_mut().filter(|p| p.installed) {
        let f = path(dir, &p.id);
        if verified(&f, &p.id).is_some() {
            p.file = Some(f)
        } else {
            p.installed = false;
            p.enabled = false;
            p.file = None
        }
    }
}
// The application has one modal term center and waits for cancellation before closing.
static STAGED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
pub(crate) struct Session;
impl Drop for Session {
    fn drop(&mut self) {
        for f in STAGED.lock().unwrap().drain(..) {
            let _ = fs::remove_file(f);
        }
    }
}
pub(crate) fn stage(dir: &Path, id: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = dir.join("term-packs");
    fs::create_dir_all(&folder)?;
    let f = folder.join(format!(
        ".{id}.{}.{}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&f)?;
    STAGED.lock().unwrap().push(f.clone());
    out.write_all(bytes)?;
    out.sync_all()?;
    Ok(f)
}
fn error(zh: bool) -> String {
    t(
        zh,
        "词库文件不可用，请检查磁盘空间或重新下载。",
        "Pack unavailable. Check disk space or download again.",
    )
    .into()
}
pub(crate) fn download(id: &str, zh: bool, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let bytes = pack_download::fetch(id, zh, cancel)?;
    stage(&crate::engine::home(), id, &bytes).map_err(|_| error(zh))
}
pub(crate) struct Pending(Vec<(PathBuf, Option<PathBuf>)>);
impl Pending {
    pub(crate) fn commit(mut self) {
        for (_, backup) in self.0.drain(..) {
            if let Some(b) = backup {
                let _ = fs::remove_file(b);
            }
        }
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        for (f, backup) in &self.0 {
            let _ = fs::remove_file(f);
            if let Some(b) = backup {
                let _ = fs::rename(b, f);
            }
        }
    }
}
pub(crate) fn install(dir: &Path, packs: &mut [Pack], zh: bool) -> Result<Pending, String> {
    let mut pending = Pending(Vec::new());
    for p in packs.iter_mut().filter(|p| p.installed) {
        let src = p.file.as_ref().ok_or_else(|| error(zh))?;
        let dst = path(dir, &p.id);
        if *src == dst {
            continue;
        }
        if !STAGED.lock().unwrap().contains(src) || verified(src, &p.id).is_none() {
            return Err(error(zh));
        }
        if verified(&dst, &p.id).is_none() {
            let backup = if dst.exists() {
                let b = src.with_extension("invalid");
                if !dst.is_file() || b.exists() {
                    return Err(error(zh));
                }
                fs::rename(&dst, &b).map_err(|_| error(zh))?;
                Some(b)
            } else {
                None
            };
            if fs::rename(src, &dst).is_err() {
                if let Some(b) = backup {
                    let _ = fs::rename(b, &dst);
                }
                return Err(error(zh));
            }
            pending.0.push((dst.clone(), backup));
        }
        p.file = Some(dst);
    }
    Ok(pending)
}
pub(crate) fn remove_old(dir: &Path, old: &[Pack], new: &[Pack]) {
    for p in old.iter().filter(|p| p.installed) {
        if !new.iter().any(|n| n.id == p.id && n.installed) {
            let _ = fs::remove_file(path(dir, &p.id));
        }
    }
}
fn rows(p: &Pack, zh: bool) -> Result<Vec<Entry>, String> {
    let bytes = p
        .file
        .as_ref()
        .and_then(|f| verified(f, &p.id))
        .ok_or_else(|| error(zh))?;
    term_io::pack_rows(&bytes, p.id == "microsoft").map_err(|_| error(zh))
}
fn simplify(s: &str) -> String {
    use windows_sys::{
        core::w,
        Win32::Globalization::{LCMapStringEx, LCMAP_SIMPLIFIED_CHINESE},
    };
    let src: Vec<_> = s.encode_utf16().collect();
    let mut out = vec![0; src.len() * 2];
    let n = unsafe {
        LCMapStringEx(
            w!("zh-CN"),
            LCMAP_SIMPLIFIED_CHINESE,
            src.as_ptr(),
            src.len() as i32,
            out.as_mut_ptr(),
            out.len() as i32,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if n > 0 {
        String::from_utf16_lossy(&out[..n as usize])
    } else {
        s.into()
    }
}
fn specific(e: &Entry) -> bool {
    e.en.len() >= 5
        && e.en.contains([' ', '-'])
        && e.en.chars().any(|c| c.is_ascii_alphabetic())
        && e.zh
            .chars()
            .filter(|c| ('\u{3400}'..='\u{9fff}').contains(c))
            .count()
            >= 4
        && !e
            .en
            .chars()
            .chain(e.zh.chars())
            .any(|c| "，,;；、[]【】()（）/|<>：:=…".contains(c))
}
pub(crate) fn active_rules(packs: &[Pack], zh: bool) -> Result<Vec<Rule>, String> {
    let mut all = Vec::new();
    for p in packs.iter().filter(|p| p.installed && p.enabled) {
        let mut data = rows(p, zh)?;
        if p.id != "microsoft" {
            for row in &mut data {
                row.zh = simplify(&row.zh)
            }
        }
        all.extend(data);
    }
    select(all, zh)
}
fn select(all: Vec<Entry>, zh: bool) -> Result<Vec<Rule>, String> {
    let mut ready = Vec::new();
    if all.is_empty() {
        return Ok(ready);
    }
    // An optional glossary must never bypass a context guard in either direction.
    let mut reserved = HashSet::new();
    for r in super::builtins() {
        reserved.insert(r.pair.en.to_ascii_lowercase());
        reserved.insert(r.pair.zh.to_ascii_lowercase());
    }
    for pair in term_io::unambiguous(all, zh)? {
        if specific(&pair)
            && !reserved.contains(&pair.en.to_ascii_lowercase())
            && !reserved.contains(&pair.zh.to_ascii_lowercase())
        {
            ready.push(Rule {
                pair,
                cues: ["", ""],
            });
        }
    }
    Ok(ready)
}
pub(crate) fn preview(p: &Pack, zh: bool) -> Result<String, String> {
    let mut info = if p.id == "microsoft" {
        "Microsoft Terminology · zh-CN · TBX (45.3 MB)\r\n\r\nhttps://learn.microsoft.com/en-us/globalization/reference/microsoft-terminology".to_owned()
    } else {
        format!("國家教育研究院 · NAER · CSV · 政府資料開放授權條款第 1 版\r\n\r\nhttps://data.gov.tw/dataset/{} · https://data.gov.tw/license",p.id)
    };
    info.push_str(t(zh,"\r\n\r\n原始条数包含多义词。自动匹配仅用双向唯一的长词组，中文转简体，个人术语优先。下载后需手动启用并保存。","\r\n\r\nRaw counts include ambiguous terms. Only unique longer phrases are matched, using simplified Chinese. Personal terms take priority. Enable and save after downloading."));
    if p.installed {
        let mut data = rows(p, zh)?;
        let sample = search(&data, p, zh, "");
        if p.id != "microsoft" {
            for row in &mut data {
                row.zh = simplify(&row.zh)
            }
        }
        let n = select(data, zh)?.len();
        info.push_str(&format!(
            "\r\n\r\n{} {n}    ·    ",
            t(zh, "单库自动匹配候选", "Eligible in this pack alone")
        ));
        info.push_str(&sample);
    }
    Ok(info)
}
pub(crate) fn preview_search(p: &Pack, zh: bool, query: &str) -> Result<String, String> {
    Ok(search(&rows(p, zh)?, p, zh, query))
}
fn search(data: &[Entry], p: &Pack, zh: bool, query: &str) -> String {
    let query = query.trim().to_lowercase();
    let mut result = String::new();
    let mut n = 0;
    for row in data {
        if query.is_empty()
            || row.en.to_lowercase().contains(&query)
            || row.zh.to_lowercase().contains(&query)
            || (p.id != "microsoft" && simplify(&row.zh).contains(&query))
        {
            n += 1;
            if n <= 100 {
                result.push_str(&format!("{}    ↔    {}\r\n\r\n", row.en, row.zh));
            }
        }
    }
    format!(
        "{} {n}  ·  {}\r\n\r\n{result}",
        t(zh, "匹配", "Matches"),
        t(zh, "最多显示 100 条", "Showing up to 100")
    )
}
