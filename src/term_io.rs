//! Local glossary interchange. Never pick a winner for a many-to-one mapping.
use crate::{glossary::Entry, t};
use quick_xml::{events::Event, Reader};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

const MAX_FILE: u64 = 96 * 1024 * 1024;
const MAX_ROWS: usize = 250_000;
const MAX_PAIRS: usize = 100_000;

#[derive(Default, Debug)]
pub struct Preview {
    pub added: Vec<Entry>,
    pub duplicates: usize,
    pub conflicts: usize,
    pub invalid: usize,
    pub examples: Vec<String>,
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn field(s: &str) -> String {
    let s = s.trim();
    if s.contains(['\n', '\r', '\t']) {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        s.to_owned()
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.chars().take(81).count() <= 80 && !s.chars().any(char::is_control)
}
fn dangerous(s: &str) -> bool {
    s.starts_with([
        '=', '+', '-', '@', '＝', '＋', '－', '＠', '\'', '\t', '\r', '\n',
    ])
}
fn cell(s: &str) -> String {
    let s = s.trim();
    field(
        s.strip_prefix('\'')
            .filter(|rest| dangerous(rest))
            .unwrap_or(s),
    )
}

// Keep ambiguous keys blocked even when another, otherwise valid row refers to them.
#[derive(Default)]
struct Candidates {
    rows: Vec<Entry>,
    blocked_zh: HashSet<String>,
    blocked_en: HashSet<String>,
    preview: Preview,
}
impl Candidates {
    fn count(&self) -> usize {
        self.rows.len() + self.preview.invalid + self.preview.conflicts
    }
    fn push(&mut self, zh: String, en: String) {
        if valid(&zh) && valid(&en) {
            self.rows.push(Entry { zh, en })
        } else {
            self.preview.invalid += 1
        }
    }
    fn conflict(&mut self, zh: &str, en: &str) {
        self.preview.conflicts += 1;
        if self.preview.examples.len() < 3 {
            let short = |s: &str| s.chars().take(30).collect::<String>();
            self.preview
                .examples
                .push(format!("{} ↔ {}", short(zh), short(en)));
        }
    }
    fn merge(mut self, existing: &[Entry], zh: bool) -> Result<Preview, String> {
        let mut seen = HashSet::new();
        let mut by_zh = HashMap::new();
        let mut by_en = HashMap::new();
        let mut unique = Vec::new();
        // Existing pairs are never removed, including when an import contradicts one.
        let keys: Vec<_> = existing
            .iter()
            .chain(self.rows.iter())
            .map(|e| (e.zh.to_ascii_lowercase(), e.en.to_ascii_lowercase()))
            .collect();
        for (idx, (a, b)) in keys.iter().enumerate() {
            if !seen.insert((a, b)) {
                if idx >= existing.len() {
                    self.preview.duplicates += 1
                }
                continue;
            }
            if let Some(old) = by_zh.insert(a, b) {
                if old != b {
                    self.blocked_zh.insert(a.clone());
                }
            }
            if let Some(old) = by_en.insert(b, a) {
                if old != a {
                    self.blocked_en.insert(b.clone());
                }
            }
            if idx >= existing.len() {
                unique.push((idx - existing.len(), a, b));
            }
        }
        for (i, a, b) in unique {
            if self.blocked_zh.contains(a) || self.blocked_en.contains(b) {
                let e = self.rows[i].clone();
                self.conflict(&e.zh, &e.en);
            } else {
                self.preview.added.push(self.rows[i].clone());
            }
        }
        if existing.len() + self.preview.added.len() > MAX_PAIRS {
            return Err(t(
                zh,
                "合并后超过 100,000 条，请拆分文件或先整理现有术语。",
                "Over 100,000 pairs after merging. Split the file or remove existing terms.",
            )
            .into());
        }
        Ok(self.preview)
    }
}

pub(crate) fn pack_rows(bytes: &[u8], ms: bool) -> Result<Vec<Entry>, ()> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ())?
        .trim_start_matches('\u{feff}');
    Ok(if ms {
        tbx(text)?
    } else {
        delimited(text, b',')?
    }
    .rows)
}
pub(crate) fn unambiguous(rows: Vec<Entry>, zh: bool) -> Result<Vec<Entry>, String> {
    Candidates {
        rows,
        ..Default::default()
    }
    .merge(&[], zh)
    .map(|p| p.added)
}
fn delimited(text: &str, delimiter: u8) -> Result<Candidates, ()> {
    let mut src = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut data = Candidates::default();
    let mut columns = None;
    for row in src.records() {
        let row = row.map_err(|_| ())?;
        if data.count() >= MAX_ROWS {
            return Err(());
        }
        if columns.is_none() {
            let keys: Vec<_> = row
                .iter()
                .map(|x| x.trim().to_ascii_lowercase().replace([' ', '_'], ""))
                .collect();
            let find = |names: &[&str]| keys.iter().position(|x| names.contains(&x.as_str()));
            let cn = find(&[
                "zh-cn",
                "zh-hans",
                "简体中文",
                "簡體中文",
                "中国大陆译名",
                "中國大陸譯名",
            ]);
            let chinese = find(&[
                "zh",
                "中文",
                "chinese",
                "中文名称",
                "中文名稱",
                "中文术语",
                "中文術語",
                "中译",
                "中譯",
            ]);
            let english = find(&[
                "en",
                "english",
                "英文",
                "en-us",
                "en-gb",
                "英文名称",
                "英文名稱",
                "英文术语",
                "英文術語",
                "英语",
                "英語",
            ]);
            if let (Some(a), Some(b)) = (cn.or(chinese), english) {
                columns = Some((a, b, chinese));
                continue;
            }
            if row.len() != 2 {
                return Err(());
            }
            let han = |s: &str| s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
            columns = Some(if !han(&row[0]) && han(&row[1]) {
                (1, 0, None)
            } else {
                (0, 1, None)
            });
        }
        let (a, b, fallback) = columns.unwrap();
        let chinese = row
            .get(a)
            .filter(|x| !x.trim().is_empty())
            .or_else(|| fallback.and_then(|i| row.get(i)));
        data.push(cell(chinese.unwrap_or("")), cell(row.get(b).unwrap_or("")));
    }
    Ok(data)
}

#[derive(Default)]
struct Concept {
    en: Vec<String>,
    zh: Vec<String>,
    generic: Vec<String>,
}
impl Concept {
    fn add(&mut self, lang: &str, word: &str) {
        let target = match lang {
            "zh" => &mut self.generic,
            "zh-cn" | "zh-sg" | "zh-chs" => &mut self.zh,
            s if s == "zh-hans" || s.starts_with("zh-hans-") => &mut self.zh,
            s if s == "en" || s.starts_with("en-") => &mut self.en,
            _ => return,
        };
        let word = field(word);
        if !word.is_empty() {
            target.push(word)
        }
    }
    fn finish(mut self, data: &mut Candidates) {
        if self.zh.is_empty() {
            self.zh = self.generic
        }
        for side in [&mut self.zh, &mut self.en] {
            side.sort_by_cached_key(|s| s.to_ascii_lowercase());
            side.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        }
        match (self.zh.len(), self.en.len()) {
            (0, _) | (_, 0) => data.preview.invalid += 1,
            (1, 1) => data.push(self.zh.pop().unwrap(), self.en.pop().unwrap()),
            _ => {
                data.conflict(&self.zh[0], &self.en[0]);
                data.blocked_zh
                    .extend(self.zh.iter().map(|s| s.to_ascii_lowercase()));
                data.blocked_en
                    .extend(self.en.iter().map(|s| s.to_ascii_lowercase()));
            }
        }
    }
}

// Use the pull reader only. No DTD resolution, network fetches, or entity expansion.
fn tbx(text: &str) -> Result<Candidates, ()> {
    let mut src = Reader::from_str(text);
    src.config_mut().expand_empty_elements = true;
    let mut data = Candidates::default();
    let mut depth = 0;
    let mut root = false;
    let mut concept = None;
    let mut lang = None;
    let mut term = None::<String>;
    loop {
        match src.read_event().map_err(|_| ())? {
            Event::Start(e) => {
                depth += 1;
                if depth > 96 {
                    return Err(());
                }
                if depth == 1 {
                    if root || !matches!(e.local_name().as_ref(), b"martif" | b"tbx" | b"TBX") {
                        return Err(());
                    }
                    root = true;
                }
                match e.local_name().as_ref() {
                    b"termEntry" | b"conceptEntry" => {
                        if concept.is_some() || data.count() >= MAX_ROWS {
                            return Err(());
                        }
                        concept = Some(Concept::default());
                    }
                    b"langSet" | b"langSec" if concept.is_some() => {
                        if lang.is_some() {
                            return Err(());
                        }
                        let mut code = String::new();
                        for attr in e.attributes() {
                            let a = attr.map_err(|_| ())?;
                            if a.key.local_name().as_ref() == b"lang" {
                                code = a
                                    .decode_and_unescape_value(src.decoder())
                                    .map_err(|_| ())?
                                    .to_ascii_lowercase()
                                    .replace('_', "-");
                            }
                        }
                        lang = Some(code);
                    }
                    b"term" if lang.is_some() => {
                        if term.is_some() {
                            return Err(());
                        }
                        term = Some(String::new());
                    }
                    _ => (),
                }
            }
            Event::Text(x) => {
                if let Some(s) = term.as_mut() {
                    s.push_str(&x.decode().map_err(|_| ())?)
                }
            }
            Event::CData(x) => {
                if let Some(s) = term.as_mut() {
                    s.push_str(&x.decode().map_err(|_| ())?)
                }
            }
            Event::GeneralRef(x) => {
                let entity = format!("&{};", x.decode().map_err(|_| ())?);
                let decoded = quick_xml::escape::unescape(&entity).map_err(|_| ())?;
                if let Some(s) = term.as_mut() {
                    s.push_str(&decoded)
                }
            }
            Event::DocType(x) if x.as_ref().contains(&b'[') => return Err(()),
            Event::End(e) => {
                match e.local_name().as_ref() {
                    b"term" if term.is_some() => {
                        concept
                            .as_mut()
                            .ok_or(())?
                            .add(lang.as_deref().ok_or(())?, &term.take().unwrap());
                    }
                    b"langSet" | b"langSec" => lang = None,
                    b"termEntry" | b"conceptEntry" => concept.take().ok_or(())?.finish(&mut data),
                    _ => (),
                }
                depth -= 1;
            }
            Event::Eof => break,
            _ => (),
        }
    }
    if !root || depth != 0 || concept.is_some() {
        return Err(());
    }
    Ok(data)
}

pub fn import(path: &Path, existing: &[Entry], zh: bool) -> Result<Preview, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|_| t(zh, "无法读取术语文件。", "Cannot read the glossary file."))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(t(zh, "文件不能超过 96 MiB。", "The file exceeds 96 MiB.").into());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| {
            t(
                zh,
                "请先另存为 UTF-8 文件。",
                "Save the file as UTF-8 first.",
            )
        })?
        .trim_start_matches('\u{feff}');
    let data = match extension(path).as_str() {
        "csv" => delimited(text, b','),
        "tsv" => delimited(text, b'\t'),
        "tbx" => tbx(text),
        _ => {
            return Err(t(
                zh,
                "请选择 CSV、TSV 或 TBX 文件。",
                "Choose a CSV, TSV or TBX file.",
            )
            .into())
        }
    }
    .map_err(|_| {
        t(
            zh,
            "格式错误或超过 25 万行。请检查中英列或 TBX 结构。",
            "Invalid file or over 250,000 rows. Check the columns or TBX structure.",
        )
    })?;
    if data.count() == 0 {
        return Err(t(zh, "文件中没有术语。", "No terms found.").into());
    }
    data.merge(existing, zh)
}

pub fn export(path: &Path, entries: &[Entry], zh: bool) -> Result<(), String> {
    let delimiter = match extension(path).as_str() {
        "csv" => b',',
        "tsv" => b'\t',
        _ => {
            return Err(t(
                zh,
                "请使用 .csv 或 .tsv 扩展名。",
                "Use a .csv or .tsv extension.",
            )
            .into())
        }
    };
    let message = t(
        zh,
        "无法导出，请检查文件权限或关闭占用文件的程序。",
        "Cannot export. Check permissions or close apps using the file.",
    );
    write_safely(path, message, |f| {
        f.write_all(b"\xef\xbb\xbf")?;
        let mut writer = csv::WriterBuilder::new()
            .delimiter(delimiter)
            .terminator(csv::Terminator::CRLF)
            .from_writer(f);
        writer.write_record(["zh", "en"])?;
        let safe = |s: &str| {
            if dangerous(s) {
                format!("'{s}")
            } else {
                s.to_owned()
            }
        };
        for e in entries {
            writer.write_record([safe(&e.zh), safe(&e.en)])?;
        }
        writer.flush()
    })
}

// The template is a fixed, public asset. Never populate it from the user's glossary.
const TEMPLATE: &[u8] = include_bytes!("../assets/terms/gloside-template.csv");

pub fn save_template(path: &Path, zh: bool) -> Result<(), String> {
    if extension(path) != "csv" {
        return Err(t(
            zh,
            "模板文件请使用 .csv 扩展名。",
            "Save the template with a .csv extension.",
        )
        .into());
    }
    let message = t(
        zh,
        "无法保存模板，请检查文件权限或关闭占用文件的程序。",
        "Cannot save the template. Check permissions or close apps using the file.",
    );
    write_safely(path, message, |f| f.write_all(TEMPLATE))
}

fn write_safely(
    path: &Path,
    message: &str,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), String> {
    let tmp = path.with_file_name(format!(".gloside-{}.tmp", std::process::id()));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| message)?;
    let result = (|| -> io::Result<()> {
        write(&mut f)?;
        f.sync_all()
    })();
    drop(f);
    result
        .and_then(|_| fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
        .map_err(|_| message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(zh: &str, en: &str) -> Entry {
        Entry {
            zh: zh.into(),
            en: en.into(),
        }
    }
    #[test]
    fn no_first_or_last_wins_and_existing_is_protected() {
        let text="English,中文\nPort,端口\nport,港口\nPORT,端口\nTool,工具\nWidget,工具\nDriver,司机\nDRIVER,驱动\nHello,你好\nEmpty,\n";
        let p = delimited(text, b',')
            .unwrap()
            .merge(&[pair("驱动", "driver")], true)
            .unwrap();
        assert_eq!(p.added, [pair("你好", "Hello")]);
        assert_eq!((p.invalid, p.conflicts, p.duplicates), (1, 5, 2));
        assert_eq!(p.examples.len(), 3);
    }
    #[test]
    fn columns_quoting_and_length() {
        let text="序號,英文名稱,中文名稱,中國大陸譯名\n1,software,軟體,软件\n2,\"line\nbreak, \"\"ok\"\"\",断行,\n";
        let p = delimited(text, b',').unwrap().merge(&[], true).unwrap();
        assert_eq!(
            p.added,
            [pair("软件", "software"), pair("断行", "line break, \"ok\"")]
        );
        let p = delimited(&format!("memory\t内存\n{}\t过长\n", "a".repeat(81)), b'\t')
            .unwrap()
            .merge(&[], true)
            .unwrap();
        assert_eq!(p.added, [pair("内存", "memory")]);
        assert_eq!(p.invalid, 1);
    }
    #[test]
    fn tbx2_and_tbx3_handle_languages_and_escaped_text() {
        let old = r#"<?xml version="1.0"?><!DOCTYPE martif SYSTEM "TBXcoreStructV02.dtd"><martif><text><body>
        <termEntry id="x"><langSet xml:lang="en-US"><tig><term>R&amp;D</term></tig></langSet>
        <langSet xml:lang="zh"><tig><term>研究</term></tig></langSet>
        <langSet xml:lang="zh-Hans"><tig><term>研&#x53d1;</term></tig></langSet></termEntry></body></text></martif>"#;
        let p = tbx(old).unwrap().merge(&[], true).unwrap();
        assert_eq!(p.added, [pair("研发", "R&D")]);
        let new = r#"<a:tbx xmlns:a="urn:test"><a:conceptEntry>
        <a:langSec xml:lang="en"><a:termSec><a:term><![CDATA[C++]]></a:term></a:termSec></a:langSec>
        <a:langSec xml:lang="zh_CN"><a:termSec><a:term>C++</a:term></a:termSec></a:langSec></a:conceptEntry>
        <a:conceptEntry><a:langSec xml:lang="en"><a:term>Word</a:term></a:langSec>
        <a:langSec xml:lang="zh-TW"><a:term>詞</a:term></a:langSec></a:conceptEntry></a:tbx>"#;
        let p = tbx(new).unwrap().merge(&[], true).unwrap();
        assert_eq!(p.added, [pair("C++", "C++")]);
        assert_eq!(p.invalid, 1);
    }
    #[test]
    fn reject_broken_or_unsafe_xml_and_ambiguous_concepts() {
        assert!(tbx("<martif><termEntry>").is_err());
        assert!(tbx(
            r#"<!DOCTYPE martif [<!ENTITY x SYSTEM "file:///C:/foo">]><martif>&x;</martif>"#
        )
        .is_err());
        assert!(tbx("<martif>&custom;</martif>").is_err());
        let p = tbx(
            r#"<tbx><conceptEntry><langSec xml:lang="zh"><term>客户端</term></langSec>
        <langSec xml:lang="en"><term>Client</term><term>App</term></langSec></conceptEntry></tbx>"#,
        )
        .unwrap()
        .merge(&[], false)
        .unwrap();
        assert!(p.added.is_empty());
        assert_eq!(p.conflicts, 1);
    }
    #[test]
    fn template_is_offline_bilingual_and_importable() {
        let dir = std::env::temp_dir().join(format!("gloside-template-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("gloside-template.CSV");
        fs::write(&path, b"old").unwrap();
        save_template(&path, true).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes, TEMPLATE);
        assert!(bytes.starts_with(b"\xef\xbb\xbfzh,en"));
        let preview = import(&path, &[], false).unwrap();
        assert_eq!(
            preview.added,
            [
                pair("示例星舟实验室", "Example Starboat Labs"),
                pair("示例月港计划", "Example Moonharbor Project"),
            ]
        );
        assert_eq!(preview.duplicates + preview.invalid + preview.conflicts, 0);
        assert_eq!(import(&path, &preview.added, true).unwrap().duplicates, 2);
        let invalid = dir.join("keep.tsv");
        fs::write(&invalid, b"keep").unwrap();
        assert!(save_template(&invalid, false).is_err());
        assert_eq!(fs::read(&invalid).unwrap(), b"keep");
        fs::remove_file(invalid).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn round_trip_bom_formula_guard_and_safe_overwrite() {
        let dir = std::env::temp_dir().join(format!("gloside-io-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let entries = [
            pair("求和", "=SUM(1,2)"),
            pair("名称", "'hello"),
            pair("+例", "@name"),
            pair("术语", "a \"quote\""),
        ];
        for ext in ["csv", "TSV"] {
            let path = dir.join(format!("terms.{ext}"));
            fs::write(&path, "old").unwrap();
            export(&path, &entries, true).unwrap();
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.starts_with("\u{feff}zh"));
            assert!(text.contains("'=SUM") && text.contains("'@name"));
            assert_eq!(import(&path, &[], true).unwrap().added, entries);
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
