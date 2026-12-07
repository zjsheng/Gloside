//! Built-in translation rules and optional publisher glossaries.
use crate::glossary::Entry;
use serde_json::Value;
mod remote;
#[cfg(test)]
pub(crate) use remote::stage;
pub(crate) use remote::{
    active_rules, attach, download, install, preview, preview_search, remove_old, Session,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub count: usize,
    pub installed: bool,
    pub enabled: bool,
    pub size: &'static str,
    pub file: Option<std::path::PathBuf>,
}
// Keep the legacy IDs readable. Only publisher selections are saved going forward.
const SOURCES: &[(&str, &str)] = &[
    ("software", include_str!("../assets/terms/software.tsv")),
    ("ai", include_str!("../assets/terms/ai.tsv")),
    (
        "electronics",
        include_str!("../assets/terms/electronics.tsv"),
    ),
    ("telecom", include_str!("../assets/terms/telecom.tsv")),
    ("materials", include_str!("../assets/terms/materials.tsv")),
];
pub fn catalog() -> Vec<Pack> {
    remote::catalog().collect()
}
pub fn restore(value: &Value) -> Option<Vec<Pack>> {
    let mut packs = catalog();
    for (id, state) in value.as_object()? {
        let enabled = state.as_bool()?;
        if SOURCES.iter().any(|(legacy, _)| *legacy == id) {
            continue;
        }
        let p = packs.iter_mut().find(|p| p.id == *id)?;
        p.installed = true;
        p.enabled = enabled;
    }
    Some(packs)
}
pub fn settings(packs: &[Pack]) -> Value {
    Value::Object(
        packs
            .iter()
            .filter(|p| p.installed)
            .map(|p| (p.id.clone(), Value::Bool(p.enabled)))
            .collect(),
    )
}

#[derive(Debug)]
pub struct Rule {
    pub pair: Entry,
    cues: [&'static str; 2],
}
impl Rule {
    pub fn allowed(&self, s: &str, start: usize, stop: usize, to_en: bool) -> bool {
        let cues = self.cues[to_en as usize];
        if cues.is_empty() {
            return true;
        }
        // A neighbouring sentence is not evidence for this sense.
        let separator = ['。', '！', '？', '!', '?', ';', '；', '\n', '.'];
        let before = s[..start].rsplit(separator).next().unwrap_or("");
        let after = s[stop..].split(separator).next().unwrap_or("");
        let context = s[start - before.len()..stop + after.len()].to_ascii_lowercase();
        cues.split('|').filter(|s| !s.is_empty()).any(|cue| {
            let key = cue.to_ascii_lowercase();
            if key.is_ascii() {
                context
                    .match_indices(&key)
                    .any(|(i, _)| crate::glossary::boundary(&context, i, i + key.len()))
            } else {
                context.contains(&key)
            }
        })
    }
}
pub fn builtins() -> Vec<Rule> {
    let mut rules = Vec::new();
    for &(_, data) in SOURCES {
        for row in data.lines().skip(1).filter(|s| !s.is_empty()) {
            let mut columns = row.split('\t');
            let en = columns.next().unwrap();
            let zh = columns.next().expect("reviewed pack must have two columns");
            rules.push(Rule {
                pair: Entry {
                    zh: zh.into(),
                    en: en.into(),
                },
                cues: [columns.next().unwrap_or(""), columns.next().unwrap_or("")],
            })
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtins_are_reversible() {
        for &(_, data) in SOURCES {
            assert!(data.lines().count() > 30);
            assert_eq!(data.lines().next(), Some("en\tzh\tcues_en\tcues_zh"));
            for row in data.lines().skip(1) {
                let fields: Vec<_> = row.split('\t').collect();
                assert!(matches!(fields.len(), 2 | 4), "{row}");
                assert!(fields.iter().all(|v| v.trim() == *v), "{row}");
                if fields.len() == 4 {
                    assert!(
                        fields[2..]
                            .iter()
                            .all(|s| s.split('|').all(|v| !v.is_empty() && v == v.trim())),
                        "{row}"
                    );
                }
            }
        }
        let entries: Vec<_> = builtins().into_iter().map(|r| r.pair).collect();
        assert_eq!(entries.len(), 311);
        crate::glossary::validate(&entries, false).unwrap();
    }
    #[test]
    fn migrate_only_previous_starter_flags() {
        let old = serde_json::json!({"software":false,"ai":true,"electronics":true,"telecom":false,"materials":true,"15417":false,"microsoft":true});
        let packs = restore(&old).unwrap();
        assert_eq!(packs.len(), 5);
        assert_eq!(
            settings(&packs),
            serde_json::json!({"15417":false,"microsoft":true})
        );
        assert!(restore(&serde_json::json!({"unknown":true})).is_none());
        assert!(restore(&serde_json::json!({"ai":"bad"})).is_none());
    }
}
