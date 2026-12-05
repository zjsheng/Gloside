//! Conservative heuristic for English ↔ Chinese screen text. The original pixels
//! remain visible even when a block is skipped.
pub fn should_translate(text: &str, english: bool) -> bool {
    let text = text.trim();
    let mut han = 0;
    let mut leading_han = 0;
    let mut latin = 0;
    for (index, ch) in text.chars().enumerate() {
        match ch {
            '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2fa1f}' => {
                han += 1;
                if index == leading_han {
                    leading_han += 1;
                }
            }
            'a'..='z' | 'A'..='Z' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => latin += 1,
            _ => {}
        }
    }

    // A Han character typically carries more information than a Latin letter.
    // Prefer translating ambiguous mixed lines over losing a useful label.
    if english {
        // A short Chinese action can precede a long Latin product name.
        // Keep the ratio test for English sentences with a Chinese suffix.
        han > 0 && (latin <= 4 * han || leading_han >= 2)
    } else {
        latin > 0 && latin >= 2 * han && !shortcut(text)
    }
}

fn shortcut(text: &str) -> bool {
    fn function_key(s: &str) -> bool {
        s.strip_prefix(['F', 'f'])
            .is_some_and(|n| matches!(n.parse::<u8>(), Ok(1..=24)))
    }
    if function_key(text) {
        return true;
    }
    let Some((prefix, key)) = text.rsplit_once(['+', '＋']) else {
        return false;
    };
    let key = key.trim();
    // Keep ordinary phrases such as "Ctrl + S to save" and "Add + Edit".
    (key.chars().count() == 1
        || function_key(key)
        || matches!(
            key.to_ascii_lowercase().as_str(),
            "del"
                | "delete"
                | "enter"
                | "space"
                | "backspace"
                | "tab"
                | "esc"
                | "insert"
                | "home"
                | "end"
                | "left"
                | "right"
                | "up"
                | "down"
        ))
        && prefix.split(['+', '＋']).all(|part| {
            matches!(
                part.trim().to_ascii_lowercase().as_str(),
                "ctrl" | "control" | "shift" | "alt" | "win" | "windows" | "cmd" | "meta"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_words() {
        for s in [
            "",
            "→",
            " > > ",
            "— #235-001",
            "2026/12/01",
            "+",
            "⇧",
            "１２３",
            "⚙",
        ] {
            assert!(!should_translate(s, true), "{s}");
            assert!(!should_translate(s, false), "{s}");
        }
    }

    #[test]
    fn preserve_source_language() {
        for s in [
            "I",
            "OK",
            "Open settings",
            "Manage your account 中文",
            "Ｆｉｌｅ",
            "Add + Edit",
            "Press Ctrl + S to save",
        ] {
            assert!(should_translate(s, false), "{s}");
            assert!(!should_translate(s, true), "{s}");
        }
        for s in [
            "是",
            "打开设置",
            "示例市测试路十二号 B 座，China",
            "网络 ID",
            "GPU 加速设置",
        ] {
            assert!(!should_translate(s, false), "{s}");
            assert!(should_translate(s, true), "{s}");
        }
    }

    #[test]
    fn chinese_actions_with_latin_product_names() {
        for s in [
            "打开 Windows Update",
            "下载 Visual Studio Code",
            "启动PowerShell",
            "安装 Microsoft Edge",
        ] {
            assert!(should_translate(s, true), "{s}");
        }
        for s in [
            "Windows Update",
            "Manage your account 中文",
            "Ctrl+Shift+S",
            r"D:\GameDot",
            "2026-12-31",
        ] {
            assert!(!should_translate(s, true), "{s}");
        }
    }
    #[test]
    fn skip_only_standalone_bindings() {
        for s in [
            "Ctrl+O",
            "ctrl + Alt + F9",
            "F12",
            "Ctrl＋Shift＋Del",
            "Win + ←",
        ] {
            assert!(!should_translate(s, false), "{s}");
        }
        assert!(should_translate("Save Ctrl+S", false));
        assert!(should_translate("按 Ctrl+S 保存", true));
    }
}
