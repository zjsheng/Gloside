use crate::{bitmap::wide, engine};
use serde_json::{json, Value};
use std::fs;
use windows_sys::Win32::{
    Foundation::HWND, Globalization::GetUserDefaultUILanguage, UI::Input::KeyboardAndMouse::*,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut(pub u32, pub u32);
impl Shortcut {
    pub fn parse(m: u32, k: u32) -> Option<Self> {
        let f = (112..=123).contains(&k);
        if m <= 15
            && (f
                || (m != 0
                    && ((65..=90).contains(&k)
                        || (48..=57).contains(&k)
                        || (37..=40).contains(&k))))
        {
            Some(Self(m, k))
        } else {
            None
        }
    }
    pub fn name(self) -> String {
        let mut parts = String::new();
        for (m, t) in [
            (MOD_CONTROL, "Ctrl + "),
            (MOD_ALT, "Alt + "),
            (MOD_SHIFT, "Shift + "),
            (MOD_WIN, "Win + "),
        ] {
            if self.0 & m != 0 {
                parts.push_str(t)
            }
        }
        let k = self.1;
        parts
            + &if k >= 112 {
                format!("F{}", k - 111)
            } else if k <= 40 {
                ["←", "↑", "→", "↓"][(k - 37) as usize].into()
            } else {
                (k as u8 as char).to_string()
            }
    }
    pub unsafe fn current(k: u32) -> Option<Self> {
        let mut m = 0;
        for (vk, flag) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_SHIFT, MOD_SHIFT),
            (VK_LWIN, MOD_WIN),
            (VK_RWIN, MOD_WIN),
        ] {
            if GetKeyState(vk as i32) < 0 {
                m |= flag
            }
        }
        Self::parse(m, k)
    }
}
#[derive(Clone)]
pub struct Settings {
    pub microsoft: bool,
    pub setup_seen: bool,
    pub theme: usize,
    pub lang: usize,
    pub english: bool,
    pub cache: bool,
    pub ocr: bool,
    pub mt: bool,
    pub idle: usize,
    pub keys: [Shortcut; 3],
    pub ids: [i32; 3],
}
impl Settings {
    pub fn load() -> Self {
        let v: Value = fs::read(engine::home().join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self::from_json(&v)
    }
    pub(crate) fn from_json(v: &Value) -> Self {
        let keys = std::array::from_fn(|i| {
            let a = &v["keys"][i];
            a[0].as_u64()
                .zip(a[1].as_u64())
                .and_then(|(m, k)| Shortcut::parse(m.try_into().ok()?, k.try_into().ok()?))
                .unwrap_or(Shortcut(3, 119 + i as u32))
        });
        Self {
            microsoft: v["provider"].as_str() == Some("microsoft"),
            // Existing profiles already made a provider choice in Preferences.
            setup_seen: v["setupSeen"]
                .as_bool()
                .unwrap_or_else(|| v.as_object().is_some_and(|fields| !fields.is_empty())),
            theme: v["theme"].as_u64().filter(|n| *n < 3).unwrap_or(0) as usize,
            lang: v["language"].as_u64().filter(|n| *n < 3).unwrap_or(0) as usize,
            english: v["toEnglish"]
                .as_bool()
                .unwrap_or(unsafe { GetUserDefaultUILanguage() } & 1023 != 4),
            cache: v["cache"].as_bool().unwrap_or(false),
            ocr: v["ocrGpu"].as_bool().unwrap_or(true),
            mt: v["translationGpu"].as_bool().unwrap_or(true),
            idle: v["idle"]
                .as_u64()
                .filter(|n| [15, 60, 180, 0].contains(n))
                .unwrap_or(60) as usize,
            keys,
            ids: [0; 3],
        }
    }
    fn to_json(&self) -> Value {
        json!({
            "provider": if self.microsoft { "microsoft" } else { "offline" },
            "setupSeen": self.setup_seen,
            "theme": self.theme,
            "language": self.lang,
            "toEnglish": self.english,
            "cache": self.cache,
            "ocrGpu": self.ocr,
            "translationGpu": self.mt,
            "idle": self.idle,
            "keys": self.keys.map(|k| [k.0, k.1]),
        })
    }
    pub fn save(&self) -> bool {
        let d = engine::home();
        if d.as_os_str().is_empty() || fs::create_dir_all(&d).is_err() {
            return false;
        }
        let data = self.to_json();
        let tmp = d.join("settings.tmp");
        fs::write(&tmp, data.to_string())
            .and_then(|_| fs::rename(tmp, d.join("settings.json")))
            .is_ok()
    }
    pub fn zh(&self) -> bool {
        self.lang == 1 || (self.lang == 0 && unsafe { GetUserDefaultUILanguage() } & 1023 == 4)
    }
    pub unsafe fn bind(&mut self, hw: HWND, i: usize, key: Shortcut) -> bool {
        if self.ids[i] != 0 && self.keys[i] == key {
            return true;
        }
        if self
            .keys
            .iter()
            .enumerate()
            .any(|(j, other)| j != i && *other == key && self.ids[j] != 0)
        {
            return false;
        }
        let id = if self.ids[i] == 10 + i as i32 {
            20 + i as i32
        } else {
            10 + i as i32
        };
        if RegisterHotKey(hw, id, key.0 | MOD_NOREPEAT, key.1) == 0 {
            return false;
        }
        if self.ids[i] != 0 {
            UnregisterHotKey(hw, self.ids[i]);
        }
        self.ids[i] = id;
        self.keys[i] = key;
        true
    }
}
pub unsafe fn tray(hwnd: HWND, op: u32) {
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
    let mut n: NOTIFYICONDATAW = std::mem::zeroed();
    n.cbSize = std::mem::size_of_val(&n) as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = WM_APP + 6;
    n.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as _, 0) as HICON;
    let title = wide("Gloside");
    n.szTip[..title.len()].copy_from_slice(&title);
    Shell_NotifyIconW(op, &n);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_migration_and_round_trip() {
        for input in [
            json!({}),
            json!({"theme":-1}),
            json!({"theme":3}),
            json!({"theme":"1"}),
        ] {
            assert_eq!(Settings::from_json(&input).theme, 0);
        }
        for theme in 0..3 {
            let cfg = Settings::from_json(&json!({"theme":theme,"language":2,"keys":[[3,65]]}));
            let saved = Settings::from_json(&cfg.to_json());
            assert_eq!(saved.theme, theme);
            assert_eq!(saved.lang, 2);
            assert_eq!(saved.keys, cfg.keys);
            assert!(!saved.cache);
        }
    }
    #[test]
    fn cloud_requires_explicit_provider_and_keeps_keys_out_of_settings() {
        for v in [
            json!({}),
            json!({"provider":"unknown"}),
            json!({"provider":true}),
        ] {
            assert!(!Settings::from_json(&v).microsoft);
        }
        let cfg = Settings::from_json(&json!({"provider":"microsoft","apiKey":"not-a-real-key"}));
        let saved = cfg.to_json();
        assert!(Settings::from_json(&saved).microsoft);
        assert!(saved.get("apiKey").is_none());
    }
    #[test]
    fn first_run_marker_preserves_existing_profiles_and_explicit_skip() {
        for fresh in [Value::Null, json!({}), json!({"setupSeen":false,"theme":2})] {
            assert!(!Settings::from_json(&fresh).setup_seen);
        }
        let mut cfg = Settings::from_json(&json!({}));
        cfg.setup_seen = true;
        assert!(Settings::from_json(&cfg.to_json()).setup_seen);
        assert!(Settings::from_json(&json!({"provider":"microsoft"})).setup_seen);
    }
    #[test]
    fn migrate_two_shortcuts() {
        let mut cfg = Settings::from_json(&json!({"keys":[[3,65],[3,66]]}));
        assert_eq!(cfg.keys[0].name(), "Ctrl + Alt + A");
        assert_eq!(cfg.keys[1].name(), "Ctrl + Alt + B");
        assert_eq!(cfg.keys[2].name(), "Ctrl + Alt + F10");
        cfg.ids[0] = 10;
        assert!(!unsafe { cfg.bind(std::ptr::null_mut(), 2, cfg.keys[0]) });
    }
    #[test]
    fn valid_bindings() {
        assert_eq!(Shortcut::parse(3, 119).unwrap().name(), "Ctrl + Alt + F8");
        assert!(Shortcut::parse(0, 65).is_none());
        assert!(Shortcut::parse(16, 119).is_none());
        assert_eq!(Shortcut::parse(8, 37).unwrap().name(), "Win + ←")
    }
}
