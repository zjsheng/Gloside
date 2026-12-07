//! User-owned bilingual pairs. Keep both the file and substitutions local.
use crate::{packs, service::Reply, t};
use serde_json::{json, Value};
use std::{collections::HashSet, fs, io, path::Path};
use windows_sys::Win32::Foundation::HWND;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub zh: String,
    pub en: String,
}
impl Entry {
    fn pair(&self, english: bool) -> (&str, &str) {
        if english {
            (&self.zh, &self.en)
        } else {
            (&self.en, &self.zh)
        }
    }
}
pub fn validate(entries: &[Entry], zh: bool) -> Result<(), String> {
    if entries.len() > 100_000 {
        return Err(t(
            zh,
            "最多可保存 100,000 条术语",
            "Up to 100,000 entries allowed",
        )
        .into());
    }
    for english in [true, false] {
        let mut seen = HashSet::new();
        for (i, e) in entries.iter().enumerate() {
            let word = e.pair(english).0;
            if word.trim() != word
                || word.is_empty()
                || word.chars().count() > 80
                || word.chars().any(char::is_control)
            {
                return Err(format!(
                    "{} · {}",
                    i + 1,
                    t(
                        zh,
                        "请填写 1–80 个字符，去掉首尾空格",
                        "Enter 1–80 characters without outer spaces"
                    )
                ));
            }
            if !seen.insert(word.to_ascii_lowercase()) {
                let error = if english {
                    t(zh, "中文术语重复", "Duplicate Chinese term")
                } else {
                    t(zh, "英文术语重复", "Duplicate English term")
                };
                return Err(format!("{} · {error}", i + 1));
            }
        }
    }
    Ok(())
}

// Build on a worker. First use waits for the same index, so an early
// capture cannot silently ignore a user's glossary while it is loading.
type Index = std::sync::OnceLock<Option<aho_corasick::AhoCorasick>>;

// Short calls to action lose context when translated on their own. Match only
// complete browser labels, never phrases embedded in prose or OCR captures.
fn web_label(source: &str) -> Option<String> {
    let text = source.trim_end_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '→' | '↗' | '↓' | '↑' | '›' | '»' | '➜' | '➔' | '⟶' | '\u{fe0f}'
            )
    });
    let label = match text.to_ascii_lowercase().as_str() {
        "work with me" => "与我合作",
        "work with us" => "与我们合作",
        "ways to work together" | "ways to collaborate" => "合作方式",
        "let's work together" | "let’s work together" => "一起合作吧",
        "explore my services" | "view my services" => "查看我的服务",
        "explore our services" | "view our services" => "查看我们的服务",
        "get in touch" | "contact us" => "联系我们",
        "contact me" => "联系我",
        "learn more" | "find out more" => "了解更多",
        "get started" => "开始使用",
        "read docs" | "view documentation" => "查看文档",
        "view projects" => "查看项目",
        "view portfolio" => "查看作品集",
        "back to top" => "返回顶部",
        "play music" => "播放音乐",
        "pause music" => "暂停音乐",
        "google play" | "app store" | "google play store" | "google ai studio" | "github"
        | "gitlab" | "chatgpt" | "openai" | "gloside" | "microsoft edge" | "google chrome"
        | "visual studio code" | "android studio" => text,
        _ => return None,
    };
    Some(format!("{label}{}", &source[text.len()..]))
}

#[derive(Default)]
pub struct Glossary {
    entries: Vec<Entry>,
    packs: Vec<packs::Pack>,
    rules: Vec<packs::Rule>,
    index: [Index; 2],
}
pub(crate) fn boundary(s: &str, start: usize, end: usize) -> bool {
    let b = s.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    !(start > 0 && word(b[start - 1]) && word(b[start])
        || end < b.len() && word(b[end - 1]) && word(b[end]))
}
impl Glossary {
    #[cfg(test)]
    pub fn new(entries: Vec<Entry>, zh: bool) -> Result<Self, String> {
        Self::configured(entries, packs::catalog(), zh)
    }
    fn configured(entries: Vec<Entry>, packs: Vec<packs::Pack>, zh: bool) -> Result<Self, String> {
        validate(&entries, zh)?;
        let mut rules = packs::builtins();
        rules.extend(packs::active_rules(&packs, zh)?);
        if !entries.is_empty() && !rules.is_empty() {
            // A personal override on either side replaces the industry pair in both directions.
            let mut keys: HashSet<_> = rules
                .iter()
                .flat_map(|r| {
                    [
                        (false, r.pair.en.to_ascii_lowercase()),
                        (true, r.pair.zh.to_ascii_lowercase()),
                    ]
                })
                .collect();
            for e in &entries {
                keys.remove(&(false, e.en.to_ascii_lowercase()));
                keys.remove(&(true, e.zh.to_ascii_lowercase()));
            }
            rules.retain(|r| {
                keys.contains(&(false, r.pair.en.to_ascii_lowercase()))
                    && keys.contains(&(true, r.pair.zh.to_ascii_lowercase()))
            });
        }
        Ok(Self {
            entries,
            packs,
            rules,
            ..Default::default()
        })
    }
    fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.rules.is_empty()
    }
    fn matcher(&self, english: bool) -> Option<&aho_corasick::AhoCorasick> {
        self.index[english as usize]
            .get_or_init(|| {
                if self.is_empty() {
                    return None;
                }
                let terms = self
                    .entries
                    .iter()
                    .chain(self.rules.iter().map(|r| &r.pair));
                aho_corasick::AhoCorasick::builder()
                    .ascii_case_insensitive(true)
                    .kind(Some(aho_corasick::AhoCorasickKind::ContiguousNFA))
                    .build(terms.map(|e| e.pair(english).0))
                    .ok()
            })
            .as_ref()
    }
    pub fn warm(book: &std::sync::Arc<Self>) {
        if book.is_empty() {
            return;
        }
        let weak = std::sync::Arc::downgrade(book);
        let _ = std::thread::Builder::new()
            .name("gloside-terms".into())
            .spawn(move || {
                for en in [false, true] {
                    let Some(book) = weak.upgrade() else { break };
                    book.matcher(en);
                }
            });
    }
    fn matches<'a>(
        &'a self,
        s: &str,
        english: bool,
    ) -> impl Iterator<Item = (usize, usize, &'a str)> {
        let mut personal = Vec::new();
        let mut domain = Vec::new();
        let mut record = |i: usize, start: usize, end: usize| {
            if !boundary(s, start, end) {
                return;
            }
            if let Some(e) = self.entries.get(i) {
                personal.push((start, end, e.pair(english).1));
            } else {
                let r = &self.rules[i - self.entries.len()];
                if r.allowed(s, start, end, english) {
                    domain.push((start, end, r.pair.pair(english).1))
                }
            }
        };
        if let Some(index) = self.matcher(english) {
            for hit in index.find_overlapping_iter(s) {
                record(hit.pattern().as_usize(), hit.start(), hit.end());
            }
        } else if !self.is_empty() {
            // If the automaton cannot represent an unusually large dictionary,
            // preserve exact matching rather than discarding personal entries.
            let lower = s.to_ascii_lowercase();
            for (i, e) in self
                .entries
                .iter()
                .chain(self.rules.iter().map(|r| &r.pair))
                .enumerate()
            {
                let key = e.pair(english).0.to_ascii_lowercase();
                for (start, _) in lower.match_indices(&key) {
                    record(i, start, start + key.len())
                }
            }
        }
        fn resolve(hits: &mut Vec<(usize, usize, &str)>) {
            hits.sort_unstable_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
            let mut next = 0;
            hits.retain(|&(start, end, _)| {
                if start < next {
                    false
                } else {
                    next = end;
                    true
                }
            });
        }
        resolve(&mut personal);
        if !domain.is_empty() {
            // An inner personal term wins even when an industry phrase starts earlier.
            domain.retain(|&(a, b, _)| {
                let i = personal.partition_point(|&(_, end, _)| end <= a);
                personal.get(i).is_none_or(|&(start, _, _)| start >= b)
            });
            resolve(&mut domain);
            personal.extend(domain);
            personal.sort_unstable_by_key(|r| r.0);
        }
        personal.into_iter()
    }
    pub fn contains(&self, s: &str, english: bool) -> bool {
        !self.is_empty() && self.matches(s, english).next().is_some()
    }

    // Preserve the normal Q4 paragraph budget unless a split bisects a term.
    pub fn clauses(&self, s: &str) -> Vec<String> {
        self.keep_terms_together(s, crate::paragraph::clauses(s))
    }

    pub fn sentences(&self, s: &str) -> Vec<String> {
        self.keep_terms_together(s, crate::paragraph::sentences(s))
    }

    fn keep_terms_together(&self, s: &str, mut parts: Vec<String>) -> Vec<String> {
        if parts.len() < 2 || self.is_empty() {
            return parts;
        }
        let mut boundary = s.len();
        let spans: Vec<_> = self.matches(s, true).collect();
        for i in (1..parts.len()).rev() {
            boundary -= parts[i].len();
            if spans
                .iter()
                .any(|&(start, end, _)| start < boundary && boundary < end)
            {
                let right = parts.remove(i);
                parts[i - 1].push_str(&right);
            }
        }
        parts
    }

    // Keep the sentence intact for word order. If an engine drops or duplicates
    // an opaque token, translate just the intervening text in one repair batch.
    pub fn translate(
        &self,
        input: &[String],
        english: bool,
        browser: bool,
        mut run: impl FnMut(&[String]) -> Reply,
    ) -> Reply {
        if self.is_empty() && (!browser || english) {
            return run(input);
        }
        let mut output = vec![String::new(); input.len()];
        let mut batch = Vec::new();
        let mut rows = Vec::new();
        let mut repairs = Vec::new();
        for (i, s) in input.iter().enumerate() {
            let mut marked = String::new();
            let mut targets = Vec::new();
            let mut end = 0;
            let mut has_words = false;
            for (start, stop, dst) in self.matches(s, english) {
                has_words |= s[end..start].chars().any(char::is_alphabetic);
                marked.push_str(&s[end..start]);
                marked.push_str(&format!("QZ{i}X{}ZQ", targets.len()));
                targets.push(dst);
                end = stop;
            }
            if targets.is_empty() {
                if browser && !english {
                    if let Some(label) = web_label(s) {
                        output[i] = label;
                        continue;
                    }
                }
                batch.push(s.clone());
            } else {
                marked.push_str(&s[end..]);
                if targets.len() == 1 && marked.trim() == format!("QZ{i}X0ZQ") {
                    output[i] = targets[0].into();
                    continue;
                }
                has_words |= s[end..].chars().any(char::is_alphabetic);
                if s.to_ascii_uppercase().contains("QZ") || marked.len() > 1100 || !has_words {
                    repairs.push(i);
                    continue;
                }
                batch.push(marked);
            }
            rows.push((i, targets));
        }
        if !batch.is_empty() {
            let answers = run(&batch)?;
            if answers.len() != rows.len() {
                return Err("Incomplete translation".into());
            }
            for ((i, targets), answer) in rows.into_iter().zip(answers) {
                if targets.is_empty() {
                    output[i] = answer;
                } else if let Some(clean) = restore(&answer, i, &targets) {
                    output[i] = clean
                } else {
                    repairs.push(i)
                }
            }
        }
        let mut fragments = Vec::new();
        let mut pieces = Vec::new();
        for i in repairs {
            let s = &input[i];
            let mut end = 0;
            for (start, stop, dst) in
                self.matches(s, english)
                    .chain(std::iter::once((s.len(), s.len(), "")))
            {
                let part = &s[end..start];
                if part.chars().any(char::is_alphabetic) {
                    fragments.push(part.trim().to_owned());
                }
                pieces.push((i, part, dst));
                end = stop;
            }
        }
        if !pieces.is_empty() {
            let results = if fragments.is_empty() {
                vec![]
            } else {
                run(&fragments)?
            };
            if results.len() != fragments.len() {
                return Err("Incomplete translation".into());
            }
            let mut iter = results.iter();
            for (i, part, dst) in pieces {
                let text = if part.chars().any(char::is_alphabetic) {
                    iter.next().unwrap().trim()
                } else {
                    part
                };
                let out = &mut output[i];
                for value in [text, dst] {
                    if english
                        && out.ends_with(|c: char| c.is_ascii_alphanumeric())
                        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
                    {
                        out.push(' ')
                    }
                    out.push_str(value);
                }
            }
        }
        Ok(output)
    }
}
fn restore(answer: &str, row: usize, targets: &[&str]) -> Option<String> {
    let upper = answer.to_ascii_uppercase();
    let mut positions = Vec::new();
    for (j, dst) in targets.iter().enumerate() {
        let token = format!("QZ{row}X{j}ZQ");
        let start = upper.find(&token)?;
        positions.push((start, start + token.len(), dst));
    }
    positions.sort_unstable();
    let mut result = String::new();
    let mut end = 0;
    for (start, stop, dst) in positions {
        if upper.get(end..start)?.contains("QZ") {
            return None;
        }
        let han = |c: char| ('\u{3400}'..='\u{9fff}').contains(&c);
        let left = &answer[end..start];
        if dst.starts_with(han) && left.trim_end().ends_with(han) {
            result.push_str(left.trim_end());
        } else {
            result.push_str(left);
        }
        result.push_str(dst);
        end = stop;
        if dst.ends_with(han) && answer[stop..].trim_start().starts_with(han) {
            end = answer.len() - answer[stop..].trim_start().len();
        }
    }
    if upper[end..].contains("QZ") {
        return None;
    }
    result.push_str(&answer[end..]);
    Some(result)
}

fn read(dir: &Path, zh: bool) -> Result<Glossary, String> {
    let bad = || {
        t(
            zh,
            "无法读取术语库，请检查 glossary.json",
            "Cannot read glossary.json",
        )
        .to_string()
    };
    if dir.as_os_str().is_empty() {
        return Err(bad());
    }
    let data = match fs::read(dir.join("glossary.json")) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Glossary::configured(vec![], packs::catalog(), zh)
        }
        Err(_) => return Err(bad()),
    };
    let value: Value = serde_json::from_slice(&data).map_err(|_| bad())?;
    // Pre-center versions stored just the array. Keep accepting that format.
    let (list, mut packs) = if let Some(rows) = value.as_array() {
        (rows, packs::catalog())
    } else if value["version"] == 1 {
        (
            value["entries"].as_array().ok_or_else(bad)?,
            packs::restore(&value["packs"]).ok_or_else(bad)?,
        )
    } else {
        return Err(bad());
    };
    let entries = list
        .iter()
        .map(|v| {
            Ok(Entry {
                zh: v["zh"].as_str().ok_or_else(bad)?.into(),
                en: v["en"].as_str().ok_or_else(bad)?.into(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    drop(value);
    drop(data);
    packs::attach(&mut packs, dir);
    Glossary::configured(entries, packs, zh)
}
pub fn load(zh: bool) -> Result<Glossary, String> {
    read(&crate::engine::home(), zh)
}
fn save(dir: &Path, book: &Glossary) -> io::Result<()> {
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let tmp = dir.join("glossary.tmp");
    let write = || -> io::Result<()> {
        let mut dst = io::BufWriter::new(fs::File::create(&tmp)?);
        dst.write_all(br#"{"version":1,"packs":"#)?;
        serde_json::to_writer(&mut dst, &packs::settings(&book.packs))?;
        dst.write_all(br#","entries":["#)?;
        for (i, e) in book.entries.iter().enumerate() {
            if i != 0 {
                dst.write_all(b",")?
            }
            serde_json::to_writer(&mut dst, &json!({"zh":e.zh,"en":e.en}))?;
        }
        dst.write_all(b"]}")?;
        dst.flush()?;
        dst.get_ref().sync_all()?;
        drop(dst);
        fs::rename(&tmp, dir.join("glossary.json"))
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
pub unsafe fn edit(owner: HWND, zh: bool, theme: usize) -> Result<Option<Glossary>, String> {
    let _session = packs::Session;
    let initial = load(zh)?;
    let Some((entries, packs)) =
        crate::glossary_dialog::open(owner, zh, theme, &initial.entries, &initial.packs)
    else {
        return Ok(None);
    };
    let mut book = Glossary::configured(entries, packs, zh)?;
    let dir = crate::engine::home();
    let pending = packs::install(&dir, &mut book.packs, zh)?;
    save(&dir, &book).map_err(|_| {
        t(
            zh,
            "术语库保存失败，请检查目录权限",
            "Cannot save glossary. Check folder permissions.",
        )
    })?;
    pending.commit();
    packs::remove_old(&dir, &initial.packs, &book.packs);
    Ok(Some(book))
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
    fn book() -> Glossary {
        Glossary::new(
            vec![
                pair("智能", "AI"),
                pair("智能助手", "AI Assistant"),
                pair("星桥", "Star Bridge"),
                pair("Gloside", "Gloside"),
            ],
            true,
        )
        .unwrap()
    }

    #[test]
    fn keeps_terms_across_clause_breaks_and_normalizes_chinese_spacing() {
        let s =
            "本次测试请大家使用新的翻译工具。请仔细阅读说明，确保您的设置在下次启动时仍然有效。";
        assert!(crate::paragraph::clauses(s).len() > 1);
        let b = Glossary::new(
            vec![pair("翻译工具。请仔细阅读", "translator. Please read")],
            true,
        )
        .unwrap();
        assert_eq!(b.clauses(s), [s]);
        assert_eq!(
            restore("请打开 QZ0X0ZQ 应用。", 0, &["星桥"]).unwrap(),
            "请打开星桥应用。"
        );
    }
    #[test]
    fn web_labels_respect_glossary_and_only_translate_whole_labels() {
        let labels = [
            "WORK WITH ME →",
            "Explore my services",
            "Ways to work together↓",
            "Google Play",
            "App Store",
            "Read docs ↗",
            "Will you work with me?",
        ]
        .map(String::from);
        let empty = Glossary::default();
        let output = empty
            .translate(&labels, false, true, |rows| {
                assert_eq!(rows, ["Will you work with me?"]);
                Ok(vec!["你愿意和我合作吗？".into()])
            })
            .unwrap();
        assert_eq!(
            output,
            [
                "与我合作 →",
                "查看我的服务",
                "合作方式↓",
                "Google Play",
                "App Store",
                "查看文档 ↗",
                "你愿意和我合作吗？"
            ]
        );
        for (english, browser) in [(true, true), (false, false)] {
            let result = empty
                .translate(&labels, english, browser, |rows| Ok(rows.to_vec()))
                .unwrap();
            assert_eq!(result, labels);
        }
        let custom = Glossary::new(
            vec![
                pair("预约合作", "Work with me"),
                pair("应用商店", "App Store"),
            ],
            true,
        )
        .unwrap();
        let output = custom
            .translate(
                &[labels[0].clone(), labels[4].clone()],
                false,
                true,
                |_| panic!(),
            )
            .unwrap();
        assert_eq!(output, ["预约合作 →", "应用商店"]);
    }
    #[test]
    fn matching_is_directional_longest_and_non_recursive() {
        let b = book();
        assert!(!b.contains("paid AIM X_AI AI3", false));
        assert!(!b.contains("星桥", false));
        let out = b
            .translate(
                &["Ai Assistant".into(), "AI, AI!".into(), "Gloside".into()],
                false,
                false,
                |_| panic!("exact matches must stay local"),
            )
            .unwrap();
        assert_eq!(out, ["智能助手", "智能, 智能!", "Gloside"]);
        let out = b
            .translate(&["智能助手星桥".into()], true, false, |_| panic!())
            .unwrap();
        assert_eq!(out, ["AI Assistant Star Bridge"]);
        assert_eq!(
            restore("qz0x1zq and QZ0X0ZQ", 0, &["QZ0X1ZQ", "new"]).unwrap(),
            "new and QZ0X1ZQ"
        );
        assert!(restore("QZ0X0ZQ QZ0X0ZQ", 0, &["a"]).is_none());
    }
    #[test]
    fn dropped_marker_recovers_without_exposing_the_dictionary() {
        let b = book();
        let mut round = 0;
        let out = b
            .translate(
                &["星桥".into(), "使用智能助手".into(), "设置".into()],
                true,
                false,
                |rows| {
                    round += 1;
                    if round == 1 {
                        assert_eq!(rows, ["使用QZ1X0ZQ", "设置"]);
                        Ok(vec!["broken".into(), "Settings".into()])
                    } else {
                        assert_eq!(rows, ["使用"]);
                        Ok(vec!["Use".into()])
                    }
                },
            )
            .unwrap();
        assert_eq!(out, ["Star Bridge", "Use AI Assistant", "Settings"]);
    }
    #[test]
    fn validate_and_persist() {
        assert!(validate(&[pair("一", "A"), pair("二", "a")], false).is_err());
        assert!(validate(&[pair("一", "A"), pair("一", "B")], true).is_err());
        assert!(validate(&[pair("", "a")], true).is_err());
        assert!(validate(&[pair("中", &"a".repeat(81))], true).is_err());
        let dir =
            std::env::temp_dir().join(format!("gloside-glossary-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("glossary.json");
        assert!(read(&dir, true).unwrap().entries.is_empty());
        save(&dir, &book()).unwrap();
        assert_eq!(read(&dir, true).unwrap().entries, book().entries);
        save(&dir, &Glossary::default()).unwrap();
        assert!(read(&dir, true).unwrap().entries.is_empty());
        fs::write(&file, "broken").unwrap();
        assert!(read(&dir, true).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "broken");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn edits_invalidate_both_engines_and_delete_restores_default() {
        let (svc, _inbox) = crate::service::Service::start(0);
        svc.cache.set(true);
        for online in [false, true] {
            svc.set_microsoft(online);
            for translation in ["Star Bridge", "Starlight"] {
                let epoch = svc.cache.epoch();
                svc.cache.set_glossary(
                    Glossary::new(vec![pair("打开设置", translation)], true).unwrap(),
                );
                assert!(svc.cache.microsoft(epoch).is_err());
                assert_eq!(
                    svc.browser(vec!["打开设置".into()], true).unwrap(),
                    [translation]
                );
                assert_eq!(
                    svc.browser(vec![translation.into()], false).unwrap(),
                    ["打开设置"]
                );
            }
        }
        svc.cache.set_glossary(Glossary::default());
        assert!(!svc.cache.glossary().contains("打开设置", true));
    }

    #[test]
    #[ignore = "requires staged Q4 and OCR models. Set GLOSIDE_TEST_GLOSSARY_AZURE=1 to also send synthetic phrases to Microsoft"]
    fn screenshot_and_web_glossary() {
        use crate::{
            bitmap::rect,
            bridge,
            overlay::Overlay,
            service::{Service, Update},
            settings::Settings,
        };
        let _fonts = crate::fonts::PrivateFonts::load();
        let (svc, inbox) = Service::start(0);
        svc.cache.set_glossary(
            Glossary::new(
                vec![
                    pair("打开设置", "Open preferences"),
                    pair("偏好面板", "Open settings"),
                    pair("星桥", "Star Bridge"),
                ],
                true,
            )
            .unwrap(),
        );
        for online in [false, true] {
            if online && std::env::var("GLOSIDE_TEST_GLOSSARY_AZURE").as_deref() != Ok("1") {
                continue;
            }
            svc.set_microsoft(online);
            let mut cfg = Settings::from_json(&json!({"toEnglish":false}));
            cfg.microsoft = online;
            cfg.english = false;
            unsafe {
                let mut o = Overlay::new(crate::sample().unwrap(), true);
                o.submit(rect(20, 18, 720, 330), &svc, &cfg);
                loop {
                    if let Update::Done(_, r, _) = inbox
                        .recv_timeout(std::time::Duration::from_secs(60))
                        .unwrap()
                    {
                        let lines = r.unwrap();
                        assert_eq!(lines.len(), 5);
                        assert_eq!(lines[0].2, "偏好面板");
                        break;
                    }
                }
            }
            assert_eq!(bridge::test_with_model(svc.clone()), ["Open preferences"]);
            for (english, source, target) in [
                (true, "请打开星桥应用。", "Star Bridge"),
                (false, "Please open the Star Bridge app.", "星桥"),
            ] {
                let lines = svc.browser(vec![source.into()], english).unwrap();
                eprintln!("glossary online={online} {source} => {}", lines[0]);
                assert!(lines[0].contains(target) && !lines[0].to_ascii_uppercase().contains("QZ"));
            }
        }
    }

    fn with_builtins(entries: Vec<Entry>) -> Glossary {
        Glossary::new(entries, false).unwrap()
    }
    #[test]
    fn builtins_do_not_force_specialist_senses_in_everyday_sentences() {
        let book = with_builtins(vec![]);
        for (plain, technical) in [
            (
                "We found a solid solution to the problem.",
                "The alloy forms a solid solution.",
            ),
            (
                "The cream has a pleasant skin effect.",
                "At high frequency the skin effect increases resistance.",
            ),
            (
                "Garbage collection is on Monday.",
                "The runtime schedules garbage collection.",
            ),
            (
                "She is fine-tuning her speech.",
                "We are fine-tuning the model.",
            ),
        ] {
            assert!(!book.contains(plain, false), "{plain}");
            assert!(book.contains(technical, false), "{technical}");
        }
        assert!(book.contains("该金属形成固溶体。", true));
        assert!(!book.contains("请微调一下椅背。", true));
    }
    #[test]
    fn industry_context_and_priority() {
        let b = with_builtins(vec![]);
        assert!(b.matcher(true).is_some() && b.matcher(false).is_some());
        assert!(!b.contains("春天的冷启动和河中的涡流", true));
        assert!(!b.contains("磁场很强。河里出现了涡流。", true));
        assert!(b.contains("在金属外壳中测到涡流。", true));
        assert!(b.contains("The server had a cold start.", false));
        assert!(!b.contains("An observer noticed a cold start to spring.", false));
        assert!(!b.contains(
            "The app froze. A cold start to spring delayed flowering.",
            false
        ));
        assert!(b.contains("A COLD START time of 50 ms", false));
        assert!(!b.contains("slew rates", false));
        assert_eq!(
            b.translate(
                &[
                    "SLEW RATE".into(),
                    "memory leak".into(),
                    "learning rate".into()
                ],
                false,
                false,
                |_| panic!()
            )
            .unwrap(),
            ["压摆率", "内存泄漏", "学习率"]
        );
        let override_book = with_builtins(vec![
            pair("转换速率", "slew rate"),
            pair("学习步长", "rate"),
        ]);
        assert!(!override_book.contains("压摆率", true));
        assert_eq!(
            override_book
                .matches("learning rate", false)
                .collect::<Vec<_>>(),
            [(9, 13, "学习步长")]
        );
        assert_eq!(
            override_book
                .matches("slew rate", false)
                .collect::<Vec<_>>(),
            [(0, 9, "转换速率")]
        );
    }

    #[test]
    fn legacy_settings_keep_personal_terms_and_rebuild_indexes() {
        let dir = std::env::temp_dir().join(format!("gloside-center-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("glossary.json");
        fs::write(
            &path,
            serde_json::to_vec(&json!([{"zh":"星桥","en":"Star Bridge"}])).unwrap(),
        )
        .unwrap();
        let old = read(&dir, false).unwrap();
        assert!(old.contains("memory leak", false) && old.contains("星桥", true));
        fs::write(&path,serde_json::to_vec(&json!({"version":1,"entries":[{"zh":"星桥","en":"Star Bridge"}],"packs":{"electronics":false,"ai":true}})).unwrap()).unwrap();
        let old = read(&dir, false).unwrap();
        assert!(old.contains("slew rate", false) && old.contains("星桥", true));
        let cache = crate::cache::Cache::default();
        let enabled = with_builtins(old.entries);
        save(&dir, &enabled).unwrap();
        let loaded = read(&dir, false).unwrap();
        assert_eq!(loaded.packs, enabled.packs);
        assert_eq!(loaded.entries, enabled.entries);
        cache.set_glossary(loaded);
        let weak = std::sync::Arc::downgrade(&cache.glossary());
        assert!(cache.glossary().contains("slew rate", false));
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["packs"], json!({}));
        cache.set_glossary(read(&dir, false).unwrap());
        assert!(cache.glossary().contains("slew rate", false));
        for _ in 0..200 {
            if weak.upgrade().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(weak.upgrade().is_none());
        save(&dir, &Glossary::new(enabled.entries, false).unwrap()).unwrap();
        let removed = read(&dir, false).unwrap();
        assert!(removed.contains("星桥", true));
        assert!(removed.packs.iter().all(|p| !p.installed && !p.enabled));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "optional local corpora. Set GLOSIDE_TERM_FIXTURES to a folder containing CSV, TSV or TBX files"]
    fn real_import_roundtrip() {
        let Some(dir) = std::env::var_os("GLOSIDE_TERM_FIXTURES") else {
            return;
        };
        let work = std::env::temp_dir().join(format!("gloside-real-terms-{}", std::process::id()));
        fs::create_dir(&work).unwrap();
        for file in fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if !matches!(
                path.extension().and_then(|v| v.to_str()),
                Some("csv" | "tsv" | "tbx")
            ) {
                continue;
            }
            let start = std::time::Instant::now();
            let preview = crate::term_io::import(&path, &[], true).unwrap();
            let parsed = start.elapsed().as_millis();
            let start = std::time::Instant::now();
            let b = Glossary::new(preview.added, false).unwrap();
            assert!(!b.entries.is_empty());
            for en in [false, true] {
                assert!(b.matcher(en).is_some());
                for e in b.entries.iter().step_by(97) {
                    let (src, dst) = e.pair(en);
                    assert_eq!(b.matches(src, en).next(), Some((0, src.len(), dst)));
                }
            }
            eprintln!("center {:?} added={} duplicates={} conflicts={} invalid={} import_ms={} build_and_check_ms={}",path.file_name().unwrap(),b.entries.len(),preview.duplicates,preview.conflicts,preview.invalid,parsed,start.elapsed().as_millis());
            for name in ["out.csv", "out.tsv"] {
                let f = work.join(name);
                crate::term_io::export(&f, &b.entries, false).unwrap();
                let back = crate::term_io::import(&f, &[], false).unwrap();
                assert_eq!(back.added.len(), b.entries.len());
                assert!(back.added == b.entries);
                fs::remove_file(f).unwrap();
            }
        }
        fs::remove_dir(work).unwrap();
    }

    #[test]
    #[ignore = "requires staged Q4. Set GLOSIDE_TEST_GLOSSARY_AZURE=1 for synthetic Microsoft tests"]
    fn pack_engine_smoke() {
        let (svc, _rx) = crate::service::Service::start(0);
        svc.cache.set_glossary(with_builtins(vec![]));
        for online in [false, true] {
            if online && std::env::var("GLOSIDE_TEST_GLOSSARY_AZURE").as_deref() != Ok("1") {
                continue;
            }
            svc.set_microsoft(online);
            for (en, s, term) in [
                (true, "这块磁铁在铝板中感应出了涡流。", "eddy current"),
                (false, "Measure the slew rate of this amplifier.", "压摆率"),
                (true, "河流在桥墩下游形成了涡流。", ""),
            ] {
                let result = svc.browser(vec![s.into()], en).unwrap();
                eprintln!("center engine online={online} {s} => {}", result[0]);
                assert!(
                    !result[0].is_empty()
                        && result[0].contains(term)
                        && !result[0].to_ascii_uppercase().contains("QZ")
                );
                if term.is_empty() {
                    assert!(!result[0].to_ascii_lowercase().contains("eddy current"))
                }
            }
        }
    }
    #[test]
    #[ignore = "Set GLOSIDE_TERM_FIXTURES to five verified publisher files"]
    fn downloaded_pack_lifecycle() {
        let Some(root) = std::env::var_os("GLOSIDE_TERM_FIXTURES") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        if !root.join("microsoft.tbx").is_file() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("gloside-packs-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let session = packs::Session;
        let mut list = packs::catalog();
        for p in &mut list {
            let ext = if p.id == "microsoft" { "tbx" } else { "csv" };
            let bytes = fs::read(root.join(format!("{}.{ext}", p.id))).unwrap();
            assert!(crate::pack_download::verify(&p.id, &bytes));
            p.file = Some(packs::stage(&dir, &p.id, &bytes).unwrap());
            p.installed = true;
            assert!(packs::active_rules(std::slice::from_ref(p), false)
                .unwrap()
                .is_empty());
            p.enabled = true;
            let rules = packs::active_rules(std::slice::from_ref(p), false).unwrap();
            eprintln!(
                "eligible {} = {} sample {:?}",
                p.id,
                rules.len(),
                rules[0].pair
            );
            assert!(rules.len() > 500);
            assert!(packs::preview_search(p, false, &rules[0].pair.en)
                .unwrap()
                .contains(&rules[0].pair.en));
        }
        let mut book = Glossary::configured(vec![], list, false).unwrap();
        eprintln!(
            "combined eligible = {}",
            book.rules.len() - packs::builtins().len()
        );
        assert!(!book.contains("A cold start to spring", false));
        let entries: Vec<_> = book.rules.iter().map(|r| r.pair.clone()).collect();
        validate(&entries, false).unwrap();
        assert!(!book.contains("进出口贸易", true));
        let e = entries
            .iter()
            .find(|e| e.en == "a priori estimate")
            .unwrap()
            .clone();
        for en in [false, true] {
            let (src, dst) = e.pair(en);
            assert_eq!(book.matches(src, en).next(), Some((0, src.len(), dst)));
        }
        let pending = packs::install(&dir, &mut book.packs, false).unwrap();
        save(&dir, &book).unwrap();
        pending.commit();
        let saved = read(&dir, false).unwrap();
        assert_eq!(book.rules.len(), saved.rules.len());
        let custom = pair("我的优先译名", &e.en);
        let overridden = Glossary::configured(vec![custom], saved.packs.clone(), false).unwrap();
        assert_eq!(
            overridden.matches(&e.en, false).next().unwrap().2,
            "我的优先译名"
        );
        let (svc, _rx) = crate::service::Service::start(0);
        svc.set_microsoft(false);
        svc.cache.set_glossary(saved);
        for en in [true, false] {
            let (src, dst) = e.pair(en);
            let input = if en {
                format!("请检查{src}。")
            } else {
                format!("Please check the {src}.")
            };
            let out = svc.browser(vec![input.clone()], en).unwrap();
            eprintln!("downloaded Q4 {input} => {}", out[0]);
            assert!(out[0]
                .to_ascii_lowercase()
                .contains(&dst.to_ascii_lowercase()));
        }
        let mut off = book.packs.clone();
        for p in &mut off {
            p.enabled = false
        }
        let off = Glossary::configured(vec![], off, false).unwrap();
        save(&dir, &off).unwrap();
        let inactive = read(&dir, false).unwrap();
        assert_eq!(inactive.rules.len(), packs::builtins().len());
        assert!(inactive.contains("memory leak", false));
        assert!(!inactive.contains("a priori estimate", false));
        let first = off.packs.iter().find_map(|p| p.file.as_ref()).unwrap();
        fs::write(first, b"damaged").unwrap();
        assert_eq!(
            read(&dir, false)
                .unwrap()
                .packs
                .iter()
                .filter(|p| p.installed)
                .count(),
            4
        );
        let empty = Glossary::new(vec![], false).unwrap();
        save(&dir, &empty).unwrap();
        packs::remove_old(&dir, &off.packs, &empty.packs);
        let temp = packs::stage(&dir, "15417", b"cancel").unwrap();
        drop(session);
        assert!(!temp.exists());
        fs::remove_dir(dir.join("term-packs")).unwrap();
        fs::remove_file(dir.join("glossary.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
