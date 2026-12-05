//! Join visual wraps before translation while preserving independent UI labels.
//! The caller supplies OCR lines in reading order and keeps all source rectangles.
use crate::engine::Block;

fn list_item(s: &str) -> bool {
    let s = s.trim_start();
    if s.starts_with([
        '•', '●', '▪', '‣', '■', '☐', '✓', '✔', '·', '→', '>', '★', '◆',
    ]) || s.starts_with("- ")
        || s.starts_with("* ")
    {
        return true;
    }
    let rest = s.trim_start_matches(['(', '（', '[']);
    let tail = rest.trim_start_matches(|c: char| c.is_ascii_digit() || ('０'..='９').contains(&c));
    tail.len() != rest.len()
        && (tail.starts_with(['、', ')', '）', ']'])
            || tail
                .strip_prefix(['.', ':', '：', '．'])
                .is_some_and(|after| {
                    !after.starts_with(|c: char| c.is_ascii_digit() || ('０'..='９').contains(&c))
                }))
}

/// Split long Chinese passages for inference, retaining every source character.
/// Strong punctuation wins over a clause break. Never cut arbitrarily through
/// a date, list prefix, quoted title, or Latin identifier to reach a fixed size.
pub fn clauses(text: &str) -> Vec<String> {
    fn split(s: &str, out: &mut Vec<String>) {
        let n = s.chars().count();
        if n > 36 {
            let mut depth = 0usize;
            let mut best = None;
            for (i, (byte, ch)) in s.char_indices().enumerate() {
                match ch {
                    '(' | '（' | '「' | '『' | '【' | '[' | '“' | '《' => depth += 1,
                    ')' | '）' | '」' | '』' | '】' | ']' | '”' | '》' => {
                        depth = depth.saturating_sub(1)
                    }
                    _ => {}
                }
                let end = byte + ch.len_utf8();
                if depth != 0 || i + 1 < 8 || n - i - 1 < 8 {
                    continue;
                }
                let soft = match ch {
                    '。' | '！' | '？' | '；' | ';' => false,
                    '，' | ','
                        if n >= 80
                            && !(s[..byte].ends_with(|c: char| c.is_ascii_digit())
                                && s[end..].starts_with(|c: char| c.is_ascii_digit())) =>
                    {
                        true
                    }
                    _ => continue,
                };
                // Keep a leading date or numbered date with its predicate.
                let prefix = &s[..byte];
                if soft
                    && prefix
                        .chars()
                        .filter(|c| ('\u{3400}'..='\u{9fff}').contains(c))
                        .take(6)
                        .count()
                        < 6
                {
                    continue;
                }
                let cut = (soft, n.abs_diff(2 * (i + 1)), end);
                if best.is_none_or(|old| cut < old) {
                    best = Some(cut);
                }
            }
            if let Some((_, _, end)) = best {
                split(&s[..end], out);
                split(&s[end..], out);
                return;
            }
        }
        out.push(s.to_owned());
    }
    let mut out = Vec::new();
    split(text, &mut out);
    out
}

fn continuation(a: &Block, b: &Block, english: bool) -> bool {
    let [x, y, r, bottom] = a.rect;
    let [nx, ny, nr, nb] = b.rect;
    let (h, nh) = (bottom - y, nb - ny);
    let (w, nw) = (r - x, nr - nx);
    let scale = h.max(nh);
    let gap = ny - bottom;
    // OCR boxes may overlap a little even when the baselines are distinct.
    if h.min(nh) <= 0
        || h.min(nh) * 10 < scale * 7
        || gap * 3 < -scale
        // Chinese body text often has 1.6–1.75 line spacing. The other
        // list, alignment and minimum prose checks still apply.
        || gap > if english { scale * 3 / 4 } else { scale / 2 }
        || w < h * 6
        || nw < if english { nh } else { nh * 2 }
        || ((x - nx).abs() * 2 > scale && (x + r - nx - nr).abs() > scale)
        || (r.min(nr) - x.max(nx)) * 4 < w.min(nw) * 3
    {
        return false;
    }
    let (first, next) = (a.text.trim(), b.text.trim());
    if first.is_empty()
        || next.is_empty()
        || first.ends_with(['.', '!', '?', '。', '？', '！', ':', '：', ';', '；', '…'])
        || (!english && list_item(first))
        || list_item(next)
        || !next.chars().any(char::is_alphabetic)
    {
        return false;
    }
    // A very short final line is plausible if it closes the sentence.
    if nw * 2 < w
        && !next.ends_with(['.', '!', '?', '。', '？', '！'])
        && !(english && w >= 20 * h && list_item(first) && (x - nx).abs() * 2 <= scale)
    {
        return false;
    }
    if english {
        // Chinese source. Avoid joining short menu items and field names.
        first
            .chars()
            .filter(|c| ('\u{3400}'..='\u{9fff}').contains(c))
            .count()
            >= 10
    } else {
        // A lowercase continuation is a strong signal of a visual wrap.
        first.split_whitespace().count() >= 3
            && first.len() >= 16
            && (next.starts_with(|c: char| c.is_ascii_lowercase())
                || first.ends_with([',', '—', '-', '–']))
    }
}

fn separator(a: &str, b: &str, english: bool) -> &'static str {
    if a.ends_with(['-', '‐', '/'])
        || b.starts_with([
            ',', '.', '!', '?', ')', ';', ':', '，', '。', '、', '！', '？',
        ])
        || (english
            && a.ends_with(|c: char| c.is_ascii_digit())
            && b.starts_with(|c: char| c.is_ascii_digit()))
        || (english
            && !(a.ends_with(|c: char| c.is_ascii_alphanumeric())
                && b.starts_with(|c: char| c.is_ascii_alphanumeric())))
    {
        ""
    } else {
        " "
    }
}

pub fn group(blocks: Vec<Block>, english: bool) -> Vec<Block> {
    // An indented list can have the same line spacing as body text. Repeated
    // short, separate rows are independent labels even without punctuation.
    if crate::sidebar::is_list(blocks.iter().map(|b| b.rect)) {
        return blocks;
    }
    let mut out = Vec::with_capacity(blocks.len());
    let mut start = 0;
    while start < blocks.len() {
        let mut paragraph = blocks[start].clone();
        let mut end = start + 1;
        // A non-translatable line must still act as a boundary. The caller
        // filters the resulting blocks only after all geometry has been read.
        while let Some(next) = blocks.get(end) {
            let last = &blocks[end - 1];
            if !continuation(last, next, english)
                || !crate::filter::should_translate(&last.text, english)
                || !crate::filter::should_translate(&next.text, english)
            {
                break;
            }
            let sep = separator(last.text.trim_end(), next.text.trim_start(), english);
            if paragraph.text.len() + sep.len() + next.text.len() > 1100 {
                break;
            }
            let [x, y, r, b] = next.rect;
            let a = paragraph.rect;
            let bounds = [a[0].min(x), a[1].min(y), a[2].max(r), a[3].max(b)];
            // A centred or indented final line leaves space on its sides.
            // Do not paint over a neighbouring field in that space. Allow
            // a small overlap for OCR boxes that touch the next baseline.
            if blocks[..start]
                .iter()
                .chain(&blocks[end + 1..])
                .any(|other| {
                    let [l, t, r, b] = other.rect;
                    let dx = r.min(bounds[2]) - l.max(bounds[0]);
                    let dy = b.min(bounds[3]) - t.max(bounds[1]);
                    dx > 0 && dy > 0 && dx * 4 > r - l && dy * 4 > b - t
                })
            {
                break;
            }
            paragraph.text.truncate(paragraph.text.trim_end().len());
            paragraph.text.push_str(sep);
            paragraph.text.push_str(next.text.trim());
            paragraph.rect = bounds;
            end += 1;
        }
        out.push(paragraph);
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(rect: [i32; 4], s: &str) -> Block {
        Block {
            rect,
            text: s.into(),
        }
    }

    #[test]
    fn center_aligned_wraps_become_one_sentence() {
        let lines = vec![
            line([33, 4, 730, 51], "Our latest design tools help"),
            line([8, 51, 755, 92], "teams create visual projects that work"),
            line([16, 94, 748, 135], "wherever people need them — from big"),
            line([54, 137, 706, 180], "screens to tablets and phones."),
        ];
        let expected = lines
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let result = group(lines, false);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, expected);
        assert_eq!(result[0].rect, [8, 4, 755, 180]);
    }

    #[test]
    fn chinese_wraps_do_not_insert_latin_spaces() {
        let result = group(
            vec![
                line([10, 10, 275, 32], "在同一台电脑上可以使用多种"),
                line([10, 36, 210, 58], "不同的翻译工具。"),
                line([10, 63, 210, 85], "查看详细信息"),
            ],
            true,
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].text, "在同一台电脑上可以使用多种不同的翻译工具。");
    }

    #[test]
    fn chinese_numbered_paragraphs_keep_dates_and_short_tails() {
        let lines = vec![
            line([18, 303, 736, 319], "1、请在截止日期前更新资料并选择其他"),
            line([17, 328, 152, 345], "提交方式。"),
            line([17, 365, 635, 380], "2、此项应保留为单独的一段。"),
            line(
                [17, 401, 738, 416],
                "3、如需继续使用服务，请于【2026年12月31日】之",
            ),
            line(
                [17, 426, 738, 441],
                "前提交相关材料。通过审核后，账号仍可重新上",
            ),
            line(
                [18, 450, 737, 468],
                "线，详细安排另行通知，预计结束时间为2027年1月 1 ",
            ),
            line([19, 477, 458, 493], " 2日。"),
            line([18, 512, 736, 528], "4、请按最新的操作指引完成全部任"),
            line([17, 538, 507, 554], "务；如有疑问请及时与我们联系。"),
        ];
        let result = group(lines, true);
        assert_eq!(result.len(), 4);
        assert_eq!(result[0].rect, [17, 303, 736, 345]);
        assert!(result[2].text.contains("之前提交"));
        assert!(result[2].text.contains("重新上线"));
        assert!(result[2].text.ends_with("1月 12日。"));
        assert!(result[3].text.contains("任务；"));
    }

    #[test]
    fn clauses_keep_dates_prefixes_and_quoted_punctuation_intact() {
        let text = "1、2027年1月12日起，请按「审核，提交」流程操作，确认资料无误后即可上传。下一次现场服务将于【2027年2月20日】开放预约，请提前做好准备。";
        let parts = clauses(text);
        assert!(parts.len() >= 2);
        assert!(parts[0].starts_with("1、2027年1月12日起，请按「审核，提交」"));
        assert!(parts.iter().any(|p| p.contains("【2027年2月20日】")));
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| p.chars().count() >= 8));
        let sentence =
            "为了确保每位参与者都有充足时间核对个人资料，系统会在规定日期之前通过邮件提醒大家。";
        assert_eq!(clauses(sentence), vec![sentence]);
        let long = format!(
            "{}，{}。",
            sentence.trim_end_matches('。'),
            sentence.trim_end_matches('。')
        );
        let split = clauses(&long);
        assert_eq!(split.len(), 2);
        assert_eq!(split.concat(), long);
        for label in ["3、查看详情", "预计费用为1,200.50元。", "无需更新。"] {
            assert_eq!(clauses(label), vec![label]);
        }
    }

    #[test]
    fn separate_columns_labels_lists_and_sections() {
        let items = vec![
            line([10, 10, 230, 30], "Manage your favorite locations"),
            line([255, 11, 475, 31], "display additional details"),
            line([10, 34, 230, 54], "try another account"),
            line([255, 34, 475, 54], "view all your saved addresses"),
            line([10, 60, 220, 80], "Learn more"),
            line([10, 84, 220, 104], "open settings"),
            line([10, 108, 220, 128], "1. update display settings"),
            line([10, 132, 220, 152], "2. change display settings"),
            line([10, 156, 220, 176], "3. check system notifications"),
            line([10, 181, 220, 201], "show all notifications"),
            line([10, 205, 220, 225], "135792468"),
            line([10, 229, 220, 249], "Open account preferences"),
            line([10, 269, 220, 289], "preferences are saved here."),
        ];
        let count = items.len();
        assert_eq!(group(items, false).len(), count);
    }

    #[test]
    fn keep_neighboring_fields_and_foreign_lines_separate() {
        let a = line([10, 10, 360, 30], "Use this application on any device");
        let b = line([10, 34, 160, 54], "available today.");
        let field = line([185, 35, 352, 56], "123");
        assert_eq!(group(vec![a.clone(), b.clone(), field], false).len(), 3);
        let c = line([10, 34, 320, 54], "本地设置和应用默认语言");
        assert_eq!(group(vec![a, c], false).len(), 2);
        let c = line([10, 10, 320, 30], "使用这款应用可以浏览所有");
        assert_eq!(group(vec![c, b], true).len(), 2);
    }

    #[test]
    fn honors_model_input_limit() {
        let items = (0..50)
            .map(|i| {
                line(
                    [5, i * 22, 295, i * 22 + 20],
                    "continue reading this sentence",
                )
            })
            .collect();
        let result = group(items, false);
        assert!(result.len() > 1);
        assert!(result.iter().all(|b| b.text.len() <= 1100));
        assert_eq!(
            result
                .iter()
                .map(|b| b.text.matches("continue").count())
                .sum::<usize>(),
            50
        );
    }
}
