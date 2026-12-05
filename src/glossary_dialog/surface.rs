//! Draw the surfaces around native edit and list controls in dialog units.
use super::*;
use crate::{
    bitmap::fill,
    fonts::label_face,
    theme::{desktop_line, glyph, round},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;

pub(super) unsafe fn paint(hw: HWND, st: &State) {
    let mut ps = std::mem::zeroed();
    let dc = BeginPaint(hw, &mut ps);
    let p = &crate::ui::palette::PALETTES[st.theme];
    let rect = |x, y, w, h| {
        let mut r = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        MapDialogRect(hw, &mut r);
        r
    };
    let px = rect(0, 0, 1, 6).bottom;
    let label = |r, text: &str, color, strong| {
        desktop_line(
            dc,
            r,
            text,
            px,
            color,
            label_face(dc, text.is_ascii(), strong),
            DT_CENTER,
            0.,
        )
    };
    let field = |id, x, y, w, h| {
        round(
            dc,
            rect(x, y, w, h),
            px / 2,
            p.surface,
            if GetFocus() == GetDlgItem(hw, id) {
                p.focus
            } else {
                p.border
            },
        )
    };
    let line = |x, y, w| {
        let mut r = rect(x, y, w, 1);
        r.bottom = r.top + 1;
        fill(dc, r, p.line)
    };
    let tr = |a, b| t(st.zh, a, b);
    fill(dc, rect(0, 0, 420, 286), p.paper);
    round(dc, rect(14, 9, 178, 22), px * 2 / 3, p.switch, p.switch);
    line(14, 249, 392);
    if st.tab == PERSONAL {
        field(ZH, 14, 68, 153, 20);
        field(EN, 181, 68, 153, 20);
        glyph(dc, rect(167, 68, 14, 20), 0xe8ab, px, p.choice);
        field(SEARCH, 51, 96, 188, 18);
        round(dc, rect(14, 120, 392, 104), px * 2 / 3, p.surface, p.border);
        round(dc, rect(15, 121, 390, 16), px / 2, p.tray, p.tray);
        fill(dc, rect(15, 130, 390, 7), p.tray);
        line(15, 137, 390);
        for (x, text) in [
            (23, tr("中文术语", "Chinese term")),
            (217, tr("英文术语", "English term")),
        ] {
            desktop_line(
                dc,
                rect(x, 121, 171, 16),
                text,
                px,
                p.nav,
                label_face(dc, text.is_ascii(), true),
                DT_LEFT,
                0.,
            );
        }
        if st.visible.is_empty() {
            let empty = st.entries.is_empty();
            glyph(
                dc,
                rect(193, 146, 34, 22),
                if empty { 0xe82d } else { 0xe721 },
                px * 3 / 2,
                p.choice,
            );
            label(
                rect(30, 169, 360, 16),
                if empty {
                    tr("添加第一组术语", "Add your first pair")
                } else {
                    tr("没有匹配的术语", "No matching terms")
                },
                p.ink,
                true,
            );
            label(
                rect(18, 185, 384, 18),
                if empty {
                    tr(
                        "在上方填写中英文，或下载模板，填好后批量导入。",
                        "Enter a pair above or download the template to import several at once.",
                    )
                } else {
                    tr(
                        "换个关键词，或清空搜索框查看全部。",
                        "Try a different keyword or clear the search field.",
                    )
                },
                p.muted,
                false,
            );
        }
    } else if let Some(idx) = st.preview {
        if st.packs[idx].installed {
            field(QUERY, 93, 38, 241, 20);
        }
        field(CONTENT, 14, 64, 392, 161);
        let pack = &st.packs[idx];
        let name = if st.zh { &pack.name_zh } else { &pack.name_en };
        let count = format!(
            "{},{:03} {}",
            pack.count / 1000,
            pack.count % 1000,
            tr("条", "records")
        );
        round(dc, rect(15, 65, 390, 19), px / 2, p.tray, p.tray);
        fill(dc, rect(15, 78, 390, 6), p.tray);
        desktop_line(
            dc,
            rect(23, 65, 230, 19),
            name,
            px + 1,
            p.heading,
            label_face(dc, name.is_ascii(), true),
            DT_LEFT,
            0.,
        );
        desktop_line(
            dc,
            rect(255, 65, 140, 19),
            &count,
            px,
            p.nav,
            label_face(dc, false, false),
            DT_RIGHT,
            0.,
        );
        line(15, 84, 390);
    } else {
        round(dc, rect(14, 55, 392, 171), px * 2 / 3, p.surface, p.border);
        for i in 1..st.packs.len() {
            line(22, 55 + i as i32 * 34, 376);
        }
    }
    EndPaint(hw, &ps);
}
pub(super) unsafe fn setup(hw: HWND, st: &mut State, unit: i32) {
    let dc = GetDC(hw);
    let face = crate::fonts::label_face(dc, false, false);
    // Direct GDI text on the opaque edit controls can be monochrome at 12–14 px
    // with ANTIALIASED_QUALITY. Keep native selection, caret, IME and scrolling.
    st.control_font = crate::bitmap::create_type(unit * 6 / 17, face, CLEARTYPE_NATURAL_QUALITY);
    ReleaseDC(hw, dc);
    if st.control_font.is_null() {
        return;
    }
    for id in [
        ZH,
        EN,
        SEARCH,
        QUERY,
        CONTENT,
        INTRO,
        STATUS,
        LIST,
        QUERY_LABEL,
        ZH_LABEL,
        EN_LABEL,
        SEARCH_LABEL,
    ] {
        SendDlgItemMessageW(hw, id, WM_SETFONT, st.control_font as usize, 0);
    }
}
