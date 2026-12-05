//! In-app notice and full offline license. Pagination uses a fixed reference
//! size so resizing the window never changes which passage the user is on.
use super::*;
use std::sync::OnceLock;

const ROWS: usize = 14;
fn lines(dc: HDC) -> &'static [String] {
    static LINES: OnceLock<Vec<String>> = OnceLock::new();
    LINES.get_or_init(|| unsafe {
        let old = select_type(
            dc,
            56,
            Typeface {
                name: "Segoe UI",
                weight: 400,
            },
        );
        let mut result = Vec::new();
        for paragraph in fonts::LICENSE.lines() {
            let mut row = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if row.is_empty() {
                    word.to_string()
                } else {
                    format!("{row} {word}")
                };
                let chars = wide(&candidate);
                let mut size = std::mem::zeroed();
                GetTextExtentPoint32W(dc, chars.as_ptr(), (chars.len() - 1) as i32, &mut size);
                if size.cx > 4 * 594 && !row.is_empty() {
                    result.push(row);
                    row = word.into();
                } else {
                    row = candidate
                }
            }
            result.push(row);
        }
        unfont(dc, old);
        result
    })
}
pub(crate) fn pages(dc: HDC) -> usize {
    lines(dc).len().div_ceil(ROWS).max(1)
}

impl Canvas {
    pub(super) fn about(&mut self, app: &App, zh: bool) {
        let p = self.p;
        let tr = |a, b| t(zh, a, b);
        self.serif(
            44,
            167,
            270,
            48,
            tr("关于 Gloside", "About Gloside"),
            28,
            p.heading,
            true,
        );
        self.text(
            44,
            222,
            263,
            30,
            concat!("Gloside  v", env!("CARGO_PKG_VERSION")),
            15,
            p.ink,
            true,
            DT_LEFT,
        );
        self.text(
            44,
            253,
            263,
            30,
            tr("软件代码  ·  Apache 2.0", "App code  ·  Apache 2.0"),
            14,
            p.muted,
            false,
            DT_LEFT,
        );
        self.text(
            44,
            313,
            275,
            36,
            tr("第三方字体", "Third-party font"),
            17,
            p.heading,
            true,
            DT_LEFT,
        );
        self.text(
            44,
            355,
            275,
            28,
            if unsafe { fonts::families(self.dc).harmony } {
                tr(
                    "本应用使用 HarmonyOS Sans。",
                    "This app uses HarmonyOS Sans.",
                )
            } else {
                tr(
                    "可选字体  ·  HarmonyOS Sans",
                    "Optional font  ·  HarmonyOS Sans",
                )
            },
            15,
            p.choice,
            true,
            DT_LEFT,
        );
        self.text(
            44,
            385,
            275,
            28,
            "Copyright 2021 Huawei Device Co., Ltd.",
            14,
            p.ink,
            false,
            DT_LEFT,
        );
        self.text(
            44,
            414,
            275,
            28,
            tr(
                "字体按华为的独立协议授权。",
                "Licensed separately by Huawei.",
            ),
            14,
            p.muted,
            false,
            DT_LEFT,
        );
        self.box_at(329, 119, 659, 469, 16, p.surface, p.border);
        self.text(
            353,
            137,
            600,
            32,
            "HarmonyOS Sans Fonts License Agreement",
            18,
            p.heading,
            true,
            DT_LEFT,
        );
        self.slab(353, 182, 611, 1, 0, p.line);
        let page = app.license_page.min(pages(self.dc) - 1);
        for (i, row) in lines(self.dc)
            .iter()
            .skip(page * ROWS)
            .take(ROWS)
            .enumerate()
        {
            if row.is_empty() {
                continue;
            }
            unsafe {
                desktop_line(
                    self.dc,
                    self.at(353, 195 + i as i32 * 23, 611, 23),
                    row,
                    self.px(14),
                    p.ink,
                    Typeface {
                        name: "Segoe UI",
                        weight: 400,
                    },
                    DT_LEFT,
                    0.,
                )
            }
        }
        self.slab(353, 527, 611, 1, 0, p.line);
        self.text(
            353,
            534,
            611,
            44,
            &format!("{}  /  {}", page + 1, pages(self.dc)),
            14,
            p.muted,
            false,
            DT_CENTER,
        );
        for (id, x, name, label) in [
            (64, 353, "prev", tr("上一页", "Previous")),
            (65, 848, "next", tr("下一页", "Next")),
        ] {
            self.hit(id, x, 537, 115, 38);
            if self.hot(id) {
                self.slab(x, 537, 115, 38, 8, p.hover)
            }
            self.art(x + if id == 64 { 4 } else { 93 }, 547, 18, 18, name);
            self.text(
                x + if id == 64 { 23 } else { 0 },
                537,
                92,
                38,
                label,
                14,
                p.choice,
                true,
                DT_CENTER,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_license_words_are_visible() {
        unsafe {
            let buf = Image::new(32, 32).unwrap();
            assert_eq!(
                lines(buf.dc)
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>(),
                fonts::LICENSE.split_whitespace().collect::<Vec<_>>()
            );
            assert!(pages(buf.dc) > 1);
        }
    }
}
