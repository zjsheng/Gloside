// Keep the source intact for OCR alignment, display and cache keys.
pub(crate) const NAMES: &[(&str, &str)] = &[
    ("抖音", "Douyin"),
    ("微信", "WeChat"),
    ("支付宝", "Alipay"),
    ("百度网盘", "Baidu Netdisk"),
    ("小红书", "Xiaohongshu"),
    ("嘉立创", "JLCPCB"),
    ("哔哩哔哩", "Bilibili"),
    ("华强北", "Huaqiangbei"),
    ("小米应用商店", "Xiaomi App Store"),
    ("微博", "Weibo"),
    ("高德地图", "Amap"),
    ("飞书", "Feishu"),
    ("腾讯会议", "Tencent Meeting"),
    ("企业微信", "WeCom"),
    ("钉钉", "DingTalk"),
    ("淘宝", "Taobao"),
    ("京东", "JD.com"),
    ("网易云音乐", "NetEase Cloud Music"),
    ("腾讯文档", "Tencent Docs"),
    ("美团", "Meituan"),
    ("携程", "Ctrip"),
];

// Each qualifier must occur on the same line as its term. A neighbour's
// domain is not sufficient evidence (e.g. a software branch vs a bank).
const CONTEXT: &[(&str, &str, &[&str])] = &[
    ("续签", "renewal", &["合同", "协议", "租约", "签证"]),
    ("接送", "pick-up and drop-off", &["服务", "乘客", "酒店"]),
    (
        "弹幕",
        "bullet comments",
        &["视频", "字幕", "直播", "哔哩哔哩"],
    ),
    (
        "免打扰",
        "Do Not Disturb",
        &["通知", "来电", "开启", "关闭", "模式"],
    ),
    ("接通电源", "plugged in", &["设备", "充电", "电池", "屏幕"]),
    ("分支", "branch", &["Git", "合并", "提交", "推送"]),
    ("提交", "commit", &["Git", "分支", "暂存区"]),
    ("字幕", "subtitles", &["视频", "播放"]),
    ("缓存", "cache", &["清除", "清理", "浏览器"]),
    ("相册", "album", &["照片", "图库", "图片"]),
    ("撤回", "recall", &["消息", "邮件"]),
    (
        "留在本机",
        "remain on this device",
        &["文件", "数据", "照片"],
    ),
    ("时间轴", "timeline", &["字幕", "剪辑", "视频", "音频"]),
    (
        "再打一次样",
        "produce another prototype",
        &["样品", "材料", "颜色"],
    ),
    ("窗口", "service counter", &["办理", "售票", "退票", "柜台"]),
    ("退票", "ticket refunds", &["办理", "窗口", "车票", "机票"]),
    ("输入错误", "incorrect input", &["连续", "尝试", "输入次数"]),
    (
        "最快",
        "at the earliest",
        &[
            "送达", "送到", "到货", "发货", "恢复", "完成", "到账", "到达",
        ],
    ),
];

fn counterfactual(s: &str) -> bool {
    ["要是", "如果", "假如"].iter().any(|w| s.contains(w))
        && ["当时", "昨天", "当初"].iter().any(|w| s.contains(w))
        && ["现在", "今天"].iter().any(|w| s.contains(w))
}

fn interval(s: &str) -> Option<(&str, &str, &str)> {
    let (subject, rest) = s.split_once("达到")?;
    let (min, max) = rest.split_once("但不足")?;
    if subject.ends_with(['未', '没', '不'])
        || min.chars().count() > 16
        || min.contains(['，', '。', '；', ','])
        || !numeric_bound(s, "达到")
        || !numeric_bound(rest, "不足")
    {
        return None;
    }
    Some((subject, min, max))
}

fn needs_context(s: &str) -> bool {
    counterfactual(s)
        || interval(s).is_some()
        || CONTEXT.iter().any(|&(zh, _, words)| {
            matches!(zh, "窗口" | "最快" | "再打一次样")
                && s.contains(zh)
                && words.iter().any(|w| s.contains(w))
        })
}

pub fn standalone(s: &str) -> bool {
    let n = s.chars().count();
    let head = s.trim_start();
    let rest = head.trim_start_matches(|c: char| c.is_ascii_digit());
    needs_context(s)
        || n >= 96
        || (n >= 64 && rest.len() < head.len() && rest.starts_with(['、', ')', '）', '．']))
}

// Restrict disambiguation to dated cutoffs. An interval ("有效期在三天内")
// is not an expiration date. Never change source text used for rendering.
fn clarify_duration(s: &str) -> String {
    let mut result = String::new();
    let mut rest = s;
    while let Some((prefix, tail)) = rest.split_once("有效期在") {
        result.push_str(prefix);
        let end = tail
            .find(|c: char| !c.is_ascii_digit() && !"年月日【】 /-".contains(c))
            .unwrap_or(tail.len());
        let (date, suffix) = tail.split_at(end);
        if date.contains('年')
            && date.contains('月')
            && date.contains('日')
            && date.chars().any(|c| c.is_ascii_digit())
        {
            if let Some(after) = suffix.strip_prefix("之前（含当日）") {
                result.push_str("到期时间为");
                result.push_str(date);
                result.push_str("当天或更早");
                rest = after;
                continue;
            }
            if suffix.starts_with("之后") || suffix.starts_with("之前") {
                result.push_str("到期日在");
                rest = tail;
                continue;
            }
        }
        result.push_str("有效期在");
        rest = tail;
    }
    result.push_str(rest);
    result
}

pub fn label(s: &str) -> Option<&'static str> {
    Some(match s.trim() {
        "从头播放" => "Play from the beginning",
        "免打扰" | "勿扰模式" => "Do Not Disturb",
        "双语字幕" => "Bilingual subtitles",
        "打开所在文件夹" => "Open containing folder",
        "撤销上一步" => "Undo last action",
        "恢复上次关闭的标签页" => "Reopen the last closed tab",
        "展开显示" | "显示更多" => "Show more",
        "收起" => "Collapse",
        "暂时跳过" => "Skip for now",
        "检查更新" => "Check for updates",
        "恢复默认设置" => "Restore defaults",
        "取消订阅" => "Unsubscribe",
        "重试" => "Retry",
        "另存为" => "Save as",
        "微信小程序" => "WeChat Mini Program",
        "抖音开放平台" => "Douyin Open Platform",
        name => return NAMES.iter().find(|(zh, _)| name == *zh).map(|(_, en)| *en),
    })
}

// Even a perfectly aligned batch can invert a threshold or leak a neighbour's name.
pub fn suspect(source: &str, answer: &str, batch: &[String]) -> bool {
    // Retry untranslated text, excluding paths, quoted literals and URLs
    // which can legitimately preserve Chinese names.
    if answer
        .chars()
        .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        && !source.contains(['/', '\\', '“', '「', '"', '`'])
    {
        return true;
    }
    let lower = answer.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if (source.contains('了')
        && !source.contains('将')
        && !source.contains('会')
        && has(&["i'll ", "i’ll ", "i will ", "we will ", "we'll ", "we’ll "]))
        || (source.contains("不例外") && source.contains("管理员") && !has(&["admin", "manager"]))
        || (source.contains("只要")
            && source.contains("就不")
            && !has(&["as long as", "even one", "anyone", "any one"]))
        || (numeric_bound(source, "满")
            && !source.contains("未满")
            && !source.contains("不满")
            && has(&["over ", "more than ", "greater than "])
            && !has(&["or more", "or over"]))
        || (numeric_bound(source, "未满")
            && has(&["babies", "baby", "infant", "children"])
            && !["婴", "儿", "童", "孩", "宝宝"]
                .iter()
                .any(|w| source.contains(w)))
    {
        return true;
    }
    if (source.contains("下周") || source.contains("上周"))
        && has(&[" morning", " afternoon", " evening"])
        && !["早", "晨", "午", "晚", "夜", "点", "时", ":", "："]
            .iter()
            .any(|s| source.contains(s))
        && !["morning", "afternoon", "evening"]
            .iter()
            .any(|s| source.to_ascii_lowercase().contains(s))
    {
        return true;
    }
    if (source.contains("预计")
        && !has(&[
            "expect",
            "estimat",
            "likely",
            "projected",
            "anticipat",
            "tentative",
        ]))
        || (source.contains("下周") && !has(&["next", "coming", "following"]))
        || (source.contains("上周") && !has(&["last", "previous", "past week"]))
        || (source.contains("之前") && has(&["by "]) && !has(&["before", "prior to"]))
        || (["未满", "不满", "不足"]
            .iter()
            .any(|zh| numeric_bound(source, zh))
            && has(&["older than", "more than", "over ", "at least", "or more"])
            && !has(&[
                "less than",
                "under ",
                "fewer than",
                "younger than",
                "not yet",
                "not more than",
            ]))
    {
        return true;
    }
    NAMES.iter().any(|&(zh, en)| {
        !source.contains(zh)
            && batch.iter().any(|s| s.contains(zh))
            && answer.contains(en)
            && !source
                .to_ascii_lowercase()
                .contains(&en.to_ascii_lowercase())
    })
}

fn numeric_bound(text: &str, zh: &str) -> bool {
    text.match_indices(zh).any(|(i, _)| {
        text[i + zh.len()..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit() || "一二三四五六七八九十两百千万".contains(c))
    })
}

pub fn prompt(lines: &[String]) -> String {
    let mut text = lines
        .iter()
        .map(|s| clarify_duration(s))
        .collect::<Vec<_>>()
        .join("\n");
    // At the start of an isolated duration clause, 未满 can evoke a person's
    // age even for files. Use an equivalent duration phrase, never touch paths.
    if lines.len() == 1 {
        if let Some(rest) = text.strip_prefix("未满") {
            let unit = rest.trim_start_matches(|c: char| {
                c.is_ascii_digit() || "一二三四五六七八九十两百千万 ".contains(c)
            });
            if unit.len() < rest.len()
                && ["分钟的", "小时的", "天的", "周的", "个月的"]
                    .iter()
                    .any(|u| unit.starts_with(u))
            {
                text = format!("不足{rest}");
            }
        }
    }
    if lines.len() == 1 {
        if let Some((subject, min, max)) = interval(&text) {
            text = format!("{subject}至少{min}且低于{max}");
        }
    }
    let mut terms = Vec::new();
    for &(zh, en) in NAMES.iter().chain(&[
        ("转动底座", "rotating base"),
        ("直播一口价", "fixed-price livestream"),
        ("陆续", "gradually"),
        ("下线通知", "Notice of Discontinuation"),
        ("下线节奏", "Phase-out schedule"),
        ("预计", "expected"),
        ("暂定", "tentatively scheduled"),
        ("之前", "before"),
        ("已接单的", "who have accepted orders"),
        ("未满", "less than"),
        ("不足", "less than"),
        ("不满", "less than"),
        ("至少", "at least"),
        ("至多", "at most"),
        ("不低于", "at least"),
        ("不超过", "no more than"),
        ("下周", "next week"),
        ("上周", "last week"),
        ("免运费", "free shipping"),
        ("也不例外", "no exception"),
        ("除外", "except for"),
        ("分批", "in phases"),
        ("以公告为准", "refer to the official announcement"),
        ("双语字幕", "bilingual subtitles"),
        ("所在文件夹", "containing folder"),
        ("从头播放", "play from the beginning"),
    ]) {
        let applies = if matches!(zh, "未满" | "不足" | "不满" | "不低于" | "不超过") {
            numeric_bound(&text, zh)
        } else if zh == "微信" && text.contains("企业微信") {
            text.replace("企业微信", "").contains(zh)
        } else {
            text.contains(zh)
        };
        if applies {
            terms.push((zh, en));
        }
    }
    if lines.len() > 1
        && terms
            .iter()
            .all(|&(zh, _)| matches!(zh, "预计" | "下周" | "上周"))
    {
        terms.clear();
    }
    let mut terms: Vec<_> = terms
        .into_iter()
        .map(|(zh, en)| format!("{zh}={en}"))
        .collect();
    if lines
        .iter()
        .any(|s| s.contains("除了") && s.contains("都") && !s.contains('还') && !s.contains('也'))
    {
        terms.push("除了…都=all except".into());
    }
    for &(zh, en, context) in CONTEXT {
        if lines.iter().any(|s| {
            s.contains(zh)
                && context.iter().any(|w| s.contains(w))
                && !(zh == "字幕" && s.contains("双语字幕"))
        }) {
            terms.push(format!("{zh}={en}"));
        }
    }
    if lines
        .iter()
        .any(|s| s.contains("达人") && (s.contains("直播") || s.contains("开播")))
    {
        terms.push("达人=creator".into());
        if text.contains("接单规则") {
            terms.push("接单规则=task acceptance rules".into());
        }
    }
    if text.contains("已接单任务") {
        terms.push("已接单任务=already accepted tasks".into());
    }
    if text.contains("一口价任务") && !text.contains("直播一口价") {
        terms.push("一口价任务=fixed-price tasks".into());
    }
    let context = if lines.len() == 1 && counterfactual(&text) {
        "这是与过去事实相反的假设。使用 If ... had ..., ... would ...，不要改变人称。"
    } else if lines.len() == 1
        && ["上午", "下午", "晚上"].iter().any(|t| text.contains(t))
        && !text.contains('点')
        && !text.contains(':')
    {
        "务必完整翻译时间：上午=in the morning，下午=in the afternoon，晚上=in the evening。"
    } else {
        ""
    };
    // Leave ordinary batches on the original prompt. Unnecessary glossary
    // instructions can change the meaning of unrelated temporal clauses.
    if terms.is_empty() && context.is_empty() {
        return if lines.len() == 1 && text.chars().count() >= 24 {
            format!("请将下文完整翻译为地道英文。保留编号、全部日期和条件，所有中文都要译成英文。仅输出一行英文译文，不要说明。\n{text}")
        } else if lines.iter().any(|s| s.chars().count() >= 24) {
            format!("把下文逐行完整译成英文。严格一行对应一行，保持原顺序，不得漏译、合并或总结。保留所有编号、日期、数值和条件，术语前后一致。只输出译文：\n{text}")
        } else {
            format!("将以下软件界面文本逐行翻译为英语。每行对应一个译文，保持原有换行和顺序，准确保留文件名、数值、错误码和快捷键，只输出译文，不要解释：\n{text}")
        };
    }
    let mut prompt = if lines.len() == 1
        && (text.contains("预计")
            || text.contains("之前")
            || ["未满", "不满", "不足"]
                .iter()
                .any(|zh| numeric_bound(&text, zh)))
    {
        "将下列句子翻译为自然流畅的英语。准确保留时间、数量范围、否定及不确定语气，不可颠倒条件。"
    } else if lines.iter().any(|s| s.chars().count() >= 24) || text.contains("下线通知") {
        "请将下文逐行完整翻译成自然的英文。准确保留编号、数字、日期、条件、否定和时态，不要总结。"
    } else {
        "将以下软件界面文本逐行翻译为简洁自然的英语。准确保留专名、文件名、数值、错误码和快捷键。"
    }
    .to_owned();
    prompt.push_str(context);
    if !terms.is_empty() {
        prompt.push_str(&format!(
            "仅在原文出现对应词的行使用以下术语：{}。",
            terms.join("；")
        ));
    }
    prompt.push_str("严格按原顺序一行对应一行，只输出译文，不要解释：\n");
    prompt.push_str(&text);
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolate_ambiguous_senses_and_preserve_units() {
        assert!(standalone("退票窗口正在办理业务"));
        assert!(!standalone("把光标移到窗口边缘"));
        assert!(!prompt(&["切换窗口".into()]).contains("service counter"));
        let range = "时长达到15分钟但不足30分钟的任务";
        assert!(standalone(range));
        assert!(prompt(&[range.into()]).ends_with("时长至少15分钟且低于30分钟的任务"));
        assert!(interval("未达到15分钟但不足30分钟").is_none());
        assert!(interval("数量达到10件，库存却仍然不足5件").is_none());
    }

    #[test]
    fn scope_glossary_and_prefer_specific_brand() {
        let work = prompt(&["打开企业微信".into()]);
        assert!(work.contains("企业微信=WeCom") && !work.contains("微信=WeChat"));
        let both = prompt(&["从微信转到企业微信".into()]);
        assert!(both.contains("微信=WeChat") && both.contains("企业微信=WeCom"));
        assert!(prompt(&["关闭直播弹幕".into()]).contains("bullet comments"));
        assert!(!prompt(&["查看弹幕".into(), "播放视频".into()]).contains("bullet comments"));
        assert!(!prompt(&["请提交申请".into(), "切换 Git 分支".into()]).contains("提交=commit"));
    }

    #[test]
    fn expiry_cutoffs_keep_the_date_and_inclusive_boundary() {
        let src = "有效期在【2027年1月5日】之前（含当日）及有效期在2028年12月1日之后";
        assert_eq!(
            clarify_duration(src),
            "到期时间为【2027年1月5日】当天或更早及到期日在2028年12月1日之后"
        );
        for s in [
            "有效期在两周内",
            "有效期在2028年1月1日至3月1日",
            "活动有效期在下月之前",
            "有效期在",
        ] {
            assert_eq!(clarify_duration(s), s);
        }
    }

    #[test]
    fn only_match_whole_controls() {
        assert_eq!(label(" 展开显示 "), Some("Show more"));
        assert_eq!(label("取消订阅后仍可阅读"), None);
        assert_eq!(label("D:\\微信\\收起.txt"), None);
        assert_eq!(label("https://example.org/重试"), None);
    }

    #[test]
    fn keep_source_and_scope_terms() {
        let text = "查看抖音的公告，版本 v1.2.3";
        let p = prompt(&[text.into()]);
        assert!(p.ends_with(text) && p.contains("Douyin"));
        assert!(!p.contains("JLCPCB"));
        assert!(!prompt(&["对结果不满意，内存不足".into()]).contains("less than"));
        assert!(prompt(&["未满 30 天".into()]).contains("less than"));
    }

    #[test]
    fn distinguish_name_leaks_from_explicit_mentions() {
        let batch = ["打开微信".into(), "返回首页".into()];
        assert!(suspect("返回首页", "WeChat home", &batch));
        assert!(!suspect("打开微信", "Open WeChat", &batch));
        assert!(!suspect("打开 WeChat", "Open WeChat", &batch));
    }

    #[test]
    fn flag_reversed_limits_and_lost_qualifications() {
        assert!(suspect("暂停转账", "转账 is suspended", &[]));
        assert!(!suspect("打开 D:\\资料", "Open D:\\资料", &[]));
        assert!(suspect("满100元包邮", "Free shipping over 100 yuan", &[]));
        assert!(!suspect(
            "满100元包邮",
            "Free shipping on orders of 100 yuan or more",
            &[]
        ));
        assert!(suspect("我上传了报告", "I'll upload the report.", &[]));
        assert!(suspect(
            "未满五天的文件",
            "Files of babies under five days old",
            &[]
        ));
        assert!(prompt(&["未满五天的文件".into()]).ends_with("不足五天的文件"));
        assert!(prompt(&["未满18周岁".into()]).ends_with("未满18周岁"));
        assert!(suspect("未满 21 岁", "Over 21", &[]));
        assert!(!suspect("未满 21 岁", "Under 21", &[]));
        assert!(suspect("预计周五恢复", "It will resume on Friday.", &[]));
        assert!(!suspect(
            "预计周五恢复",
            "It is expected to resume on Friday.",
            &[]
        ));
        assert!(suspect("下周二开放", "Opens Tuesday", &[]));
        assert!(!suspect("下周二开放", "Opens next Tuesday", &[]));
    }
}
