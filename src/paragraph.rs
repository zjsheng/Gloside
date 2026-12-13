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
                if soft {
                    let clause = prefix
                        .rsplit(['。', '！', '？', '；', ';'])
                        .next()
                        .unwrap_or("");
                    if ["如果", "除非", "只有", "只要", "一旦", "即使", "无论", "假如", "倘若"]
                        .iter()
                        .any(|word| clause.contains(word))
                        || prefix
                            .chars()
                            .filter(|c| ('\u{3400}'..='\u{9fff}').contains(c))
                            .take(6)
                            .count()
                            < 6
                    {
                        continue;
                    }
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

/// OCR line breaks have already been removed. Keep commas, semicolons, and
/// punctuation inside quotes with the rest of the sentence.
pub fn sentences(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        match ch {
            '(' | '（' | '「' | '『' | '【' | '[' | '“' | '《' => depth += 1,
            ')' | '）' | '」' | '』' | '】' | ']' | '”' | '》' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && matches!(ch, '。' | '！' | '？' | '!' | '?') {
            while chars.peek().is_some_and(|&(_, c)| {
                c.is_whitespace() || matches!(c, '。' | '！' | '？' | '!' | '?')
            }) {
                chars.next();
            }
            let end = chars.peek().map_or(text.len(), |&(i, _)| i);
            parts.push(text[start..end].to_owned());
            start = end;
        }
    }
    if start < text.len() {
        parts.push(text[start..].to_owned());
    }
    parts
}

fn chinese_document_wrap(a: &Block, b: &Block) -> bool {
    let [left, top, right, bottom] = a.rect;
    let [next_left, next_top, next_right, next_bottom] = b.rect;
    let (h, next_h) = (bottom - top, next_bottom - next_top);
    let gap = next_top - bottom;
    let w = right - left;
    let next_w = next_right - next_left;
    let short_end = next_right < right && b.text.trim_end().ends_with(['。', '！', '？']);
    // Body rows often have double line spacing and a two-character first-line
    // indent. Long rows share the right edge, while the final row can be short.
    h > 0
        && next_h > 0
        && (short_end || h.min(next_h) * 3 >= h.max(next_h) * 2)
        && (0..=h * 4 / 3).contains(&gap)
        && (-h / 2..=h.max(next_h) * 3).contains(&(left - next_left))
        && (short_end || (right - next_right).abs() <= h * 4)
        && (right.min(next_right) - left.max(next_left)) * 2 >= next_w.min(w)
        && !list_item(&b.text)
        && a.text
            .chars()
            .filter(|&c| ('\u{3400}'..='\u{9fff}').contains(&c))
            .count()
            >= 16
}

fn continuation(a: &Block, b: &Block, english: bool) -> bool {
    let [x, y, r, bottom] = a.rect;
    let [nx, ny, nr, nb] = b.rect;
    let (h, nh) = (bottom - y, nb - ny);
    let (w, nw) = (r - x, nr - nx);
    let scale = h.max(nh);
    let gap = ny - bottom;
    let (first, next) = (a.text.trim(), b.text.trim());
    let listed = list_item(first);
    let hanging_indent =
        !english && listed && w >= 10 * h && (h / 3..=h * 3 / 2).contains(&(nx - x));
    // OCR can shave a pixel off the height of a line without descenders.
    // Only allow extra spacing for two long, left-aligned rows of English prose.
    let prose_wrap = !english
        && w >= 20 * h
        && nw >= 12 * nh
        && (x - nx).abs() * 2 <= scale
        && first.split_whitespace().count() >= 5
        && next.split_whitespace().count() >= 3;
    // OCR boxes may overlap a little even when the baselines are distinct.
    if h.min(nh) <= 0
        || h.min(nh) * 10 < scale * 7
        || gap * 3 < -scale
        // Chinese body text often has 1.6–1.75 line spacing. The other
        // list, alignment and minimum prose checks still apply.
        || gap > if english || prose_wrap { scale * 3 / 4 } else { scale / 2 }
        || w < h * 6
        || nw < if english { nh } else { nh * 2 }
        || (!hanging_indent && (x - nx).abs() * 2 > scale && (x + r - nx - nr).abs() > scale)
        || (r.min(nr) - x.max(nx)) * 4 < w.min(nw) * 3
    {
        return false;
    }
    if first.is_empty()
        || next.is_empty()
        || first.ends_with(['.', '!', '?', '。', '？', '！', ':', '：', ';', '；', '…'])
        || (!english && listed && !hanging_indent)
        || list_item(next)
        || !next.chars().any(char::is_alphabetic)
    {
        return false;
    }
    // An English paragraph introducing an example can end with a short
    // colon-terminated wrap. Require left-aligned prose, not a field label.
    let example_tail = !english
        && next.ends_with(':')
        && next.starts_with(|c: char| c.is_ascii_lowercase())
        && w >= 16 * h
        && (x - nx).abs() * 2 <= scale
        && first.split_whitespace().count() >= 5;
    // A very short final line is plausible if it closes the sentence.
    if nw * 2 < w
        && !example_tail
        && !next.ends_with(['.', '!', '?', '。', '？', '！'])
        && !(english && w >= 20 * h && listed && (x - nx).abs() * 2 <= scale)
    {
        return false;
    }
    if english {
        // Heading glyphs typically have more height and a larger gap below
        // them than adjacent rows in the same Chinese paragraph.
        if !listed
            && first.chars().count() <= 20
            && h * 6 >= nh * 7
            && gap * 2 >= nh
            && w * 4 <= nw * 3
        {
            return false;
        }
        // Chinese source. Avoid joining short menu items and field names.
        first
            .chars()
            .filter(|c| ('\u{3400}'..='\u{9fff}').contains(c))
            .count()
            >= 10
    } else {
        // A wrapped line can start with a product name after a preposition
        // or participle, even though its first letter is uppercase.
        let unfinished = matches!(
            first.split_whitespace().last(),
            Some(
                "a" | "an" | "the" | "using" | "on" | "in" | "with" | "via" | "through"
                    | "from" | "for" | "by" | "to" | "and" | "or" | "unless"
            )
        );
        first.split_whitespace().count() >= 3
            && first.len() >= 16
            && (next.starts_with(|c: char| c.is_ascii_lowercase())
                || (prose_wrap && next.strip_prefix('(').is_some_and(|s| {
                    s.starts_with(|c: char| c.is_ascii_lowercase())
                }))
                || unfinished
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
    group_rows(blocks, english, false)
}

pub fn group_chinese_document(blocks: Vec<Block>) -> Vec<Block> {
    group_rows(blocks, true, true)
}

fn group_rows(blocks: Vec<Block>, english: bool, chinese_document: bool) -> Vec<Block> {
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
            if !(continuation(last, next, english)
                || chinese_document && chinese_document_wrap(last, next))
                || !crate::filter::should_translate(&last.text, english)
                || !crate::filter::should_translate(&next.text, english)
            {
                break;
            }
            let sep = separator(last.text.trim_end(), next.text.trim_start(), english);
            if !chinese_document && paragraph.text.len() + sep.len() + next.text.len() > 1100 {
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
    fn chinese_document_joins_spaced_indented_rows_before_splitting_sentences() {
        let rows = vec![
            line([34, 13, 280, 25], "各地区要根据实际情况制定实施计划。主管部门要发"),
            line([2, 40, 279, 58], "挥牵头作用，会同相关部门完善协调机制；同时按计划"),
            line([2, 70, 197, 86], "做好阶段评估。"),
            line([34, 115, 140, 132], "下一节"),
        ];
        let grouped = group_chinese_document(rows);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].rect, [2, 13, 280, 86]);
        assert_eq!(
            sentences(&grouped[0].text),
            [
                "各地区要根据实际情况制定实施计划。",
                "主管部门要发挥牵头作用，会同相关部门完善协调机制；同时按计划做好阶段评估。",
            ],
        );
        let quoted = "保留“处理中！请稍候”的提示。完成了吗？！ 接下来核对版本 2.1。";
        let parts = sentences(quoted);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts.concat(), quoted);
    }

    #[test]
    fn bullet_wrap_keeps_the_prohibition_and_its_object_together() {
        let result = group(
            vec![
                line([22, 157, 825, 180], "• Share the translator. Two Chrome test tabs using"),
                line([40, 182, 848, 203], "Native Messaging shared the translation process."),
                line([23, 310, 790, 331], "• Keep online translation explicit. The design forbids"),
                line([41, 335, 800, 355], "automatic cloud fallback. A failed request never switches"),
                line([41, 358, 646, 381], "providers. Credentials stay outside the repository."),
            ],
            false,
        );
        assert_eq!(result.len(), 2);
        assert!(result[0].text.contains("using Native Messaging"));
        assert!(result[1].text.contains("forbids automatic cloud fallback"));
        assert!(result[1].text.contains("never switches providers"));
    }

    #[test]
    fn chinese_heading_stays_out_of_the_following_sentence() {
        let result = group(
            vec![
                line([19, 23, 295, 48], "翻译质量与资源占用测试"),
                line([19, 63, 451, 83], "第一次运行包含模型加载，第二次运行复用已加载的模型。"),
            ],
            true,
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].text, "翻译质量与资源占用测试");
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
        let part = sentence.trim_end_matches('。');
        let conditional = format!("除非{part}，否则{part}。");
        assert_eq!(clauses(&conditional), vec![conditional]);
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
    fn english_examples_keep_short_final_lines_with_the_sentence() {
        for (first, tail) in [
            (
                "You may see this message while you",
                "are still learning Python:",
            ),
            (
                "Re-raise it after logging the failure (allowing a",
                "caller to handle it as well):",
            ),
            ("The statement allows an optional from", "clause:"),
            (
                "These clean-up actions must be",
                "executed in every case. For example:",
            ),
        ] {
            let lines = group(
                vec![line([1, 0, 788, 20], first), line([2, 27, 175, 47], tail)],
                false,
            );
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].text, format!("{first} {tail}"));
        }
        for label in ["Settings:", "1. example:", "• more options:"] {
            assert_eq!(
                group(
                    vec![
                        line([1, 0, 788, 20], "Choose where to save a document"),
                        line([2, 27, 175, 47], label),
                    ],
                    false
                )
                .len(),
                2
            );
        }
    }

    #[test]
    fn prose_wraps_allow_uneven_heights_and_parenthetical_continuations() {
        let first = line([2, 431, 801, 446], "In this example the error is detected at the");
        let end = line([2, 456, 440, 474], "function call because a colon is missing.");
        assert_eq!(group(vec![first, end], false).len(), 1);

        let first = line([1, 2203, 803, 2224], "The rule applies to derived classes");
        let tail = "(but not the other way around).";
        let next = line([2, 2230, 769, 2248], tail);
        assert_eq!(group(vec![first.clone(), next], false).len(), 1);
        let separate = line([2, 2245, 769, 2263], tail);
        assert_eq!(group(vec![first, separate], false).len(), 2);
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
