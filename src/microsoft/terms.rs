//! The source used for display and cache identity stays untouched.
use super::{Result, INVALID, MAX_UNITS};

fn label(src: &str) -> Option<&'static str> {
    match src.trim() {
        "下线节奏" => Some("Phase-out schedule"),
        "下线节奏：" | "下线节奏:" => Some("Phase-out schedule:"),
        // An account action and a newsletter action need different verbs.
        "取消订阅" => None,
        _ => crate::english::label(src),
    }
}

fn prepare(src: &str, en: bool) -> String {
    if src.contains(['/', '\\', '`', '@', '<', '>']) {
        return src.to_owned();
    }
    let mut text = src.replace("Google Al Studio", "Google AI Studio");
    if en {
        // Only normalize unambiguous product names in running text.
        for &(name, brand) in crate::english::NAMES {
            if matches!(name, "抖音" | "嘉立创" | "哔哩哔哩" | "小红书" | "百度网盘")
                && text.contains(name)
            {
                text = text.replace(name, &format!(" {brand} "));
            }
        }
        if text.contains("直播一口价") && text.contains("任务") {
            text = text
                .replace("任务下线通知", "任务停用公告")
                .replace(
                    "不再支持新增直播一口价任务",
                    "不再允许创建新的直播一口价任务",
                )
                .replace("直播一口价", " fixed-price livestream ")
                .replace("进行下线调整", "进行停用调整")
                .replace("已创建且有效期在", "已创建且到期日在")
                .replace("有效期在【", "到期日在【")
                .replace("存量任务", "现有任务")
                .replace("自动下线", "自动停用");
        }
    }
    if text.encode_utf16().count() > MAX_UNITS {
        src.to_owned()
    } else {
        text.trim().to_owned()
    }
}

pub(super) fn translate(
    lines: &[String],
    en: bool,
    send: impl FnOnce(&[String]) -> Result<Vec<String>>,
) -> Result<Vec<String>> {
    let mut input = Vec::new();
    let labels: Vec<_> = lines
        .iter()
        .map(|s| {
            let fixed = if en { label(s) } else { None };
            if fixed.is_none() {
                input.push(prepare(s, en));
            }
            fixed
        })
        .collect();
    let remote = if input.is_empty() {
        Vec::new()
    } else {
        send(&input)?
    };
    if remote.len() != input.len() {
        return Err(INVALID.into());
    }
    let mut answers = remote.into_iter();
    labels
        .into_iter()
        .map(|v| {
            v.map(str::to_owned)
                .or_else(|| answers.next())
                .ok_or_else(|| INVALID.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_keep_positions_without_sending_them() {
        let lines = ["展开显示", "查看抖音公告", "收起", "展开显示"].map(String::from);
        let out = translate(&lines, true, |input| {
            assert_eq!(input, ["查看 Douyin 公告"]);
            Ok(vec!["Check Douyin announcements".into()])
        })
        .unwrap();
        assert_eq!(
            out,
            [
                "Show more",
                "Check Douyin announcements",
                "Collapse",
                "Show more"
            ]
        );
        assert_eq!(lines[1], "查看抖音公告");
        assert!(translate(&lines, true, |_| Ok(vec![])).is_err());
        assert!(translate(&lines[..1], true, |_| panic!()).is_ok());
    }
    #[test]
    fn protect_literals_and_other_contexts() {
        for s in [
            "https://example.com/抖音",
            "下线后重连",
            "直播一口价商品",
            "Al Smith",
            "用户有效期在【周末】",
        ] {
            assert_eq!(prepare(s, true), s);
        }
        assert_eq!(
            prepare("Try Google Al Studio", false),
            "Try Google AI Studio"
        );
        assert_eq!(prepare("抖音公告", false), "抖音公告");
    }
    #[test]
    fn deadlines_keep_their_subject_numbers_and_exclusions() {
        let raw = "已创建且有效期在【2027年1月2日】之前的直播一口价任务，不支持续期。";
        let text = prepare(raw, true);
        assert!(text.contains("已创建且到期日在【2027年1月2日】之前"));
        assert!(text.contains("fixed-price livestream"));
        assert!(text.ends_with("不支持续期。"));
        assert_eq!(prepare("测试任务自动下线", true), "测试任务自动下线");
        assert_eq!(label("下线节奏："), Some("Phase-out schedule:"));
        assert_eq!(label("调整下线节奏"), None);
        let creation = prepare("平台将不再支持新增直播一口价任务。", true);
        assert!(creation.contains("不再允许创建新的"));
    }
    #[test]
    fn expansion_respects_request_limits_and_failures_do_not_shift_rows() {
        let raw = "抖音".repeat(MAX_UNITS / 2);
        assert_eq!(prepare(&raw, true), raw);
        let lines = ["展开显示", "按时完成"].map(String::from);
        assert_eq!(
            translate(&lines, true, |_| Err("Cancelled".into())).unwrap_err(),
            "Cancelled"
        );
    }
}
