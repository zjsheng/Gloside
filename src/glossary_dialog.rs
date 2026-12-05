//! Native glossary editor. All changes stay in the dialog until Save.
mod surface;
use crate::{
    bitmap::wide,
    glossary::{validate, Entry},
    packs::Pack,
    t, term_io,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, TryRecvError},
    Arc,
};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{Dialogs::*, DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        WindowsAndMessaging::*,
    },
};

const ZH: i32 = 101;
const EN: i32 = 102;
const APPLY: i32 = 103;
const DELETE: i32 = 104;
const STATUS: i32 = 105;
const LIST: i32 = 106;
const NEW: i32 = 107;
const SEARCH: i32 = 108;
const SEARCH_LABEL: i32 = 109;
const ZH_LABEL: i32 = 110;
const EN_LABEL: i32 = 111;
const TEMPLATE: i32 = 115;
const IMPORT: i32 = 112;
const EXPORT: i32 = 113;
const PERSONAL: i32 = 114;
const INTRO: i32 = 116;
const DOWNLOADS: i32 = 117;
const QUERY: i32 = 118;
const FIND: i32 = 119;
const QUERY_LABEL: i32 = 120;
const DOWNLOAD_TIMER: usize = 98;
const ROW: i32 = 200;
const ENABLE: i32 = 220;
const INSTALL: i32 = 240;
const VIEW: i32 = 260;
const CONTENT: i32 = 281;
const BACK: i32 = 282;
const PERSONAL_IDS: [i32; 13] = [
    TEMPLATE,
    ZH,
    EN,
    APPLY,
    DELETE,
    LIST,
    NEW,
    SEARCH,
    SEARCH_LABEL,
    ZH_LABEL,
    EN_LABEL,
    IMPORT,
    EXPORT,
];

struct Pending {
    idx: usize,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<PathBuf, String>>,
}

struct State {
    zh: bool,
    theme: usize,
    control_font: HFONT,
    entries: Vec<Entry>,
    selected: Option<usize>,
    visible: Vec<usize>,
    packs: Vec<Pack>,
    tab: i32,
    pending: Option<Pending>,
    preview: Option<usize>,
    #[cfg(test)]
    check: bool,
}

fn template(zh: bool, pack_count: usize) -> Vec<u32> {
    let tr = |a, b| t(zh, a, b);
    let word = |v: u32| [v as u16, (v >> 16) as u16];
    let mut d = Vec::<u16>::new();
    d.extend(word(
        WS_POPUP
            | WS_CLIPCHILDREN
            | WS_CAPTION
            | WS_SYSMENU
            | DS_CENTER as u32
            | DS_SETFONT as u32
            | DS_MODALFRAME as u32,
    ));
    d.extend([0, 0, 0, 0, 0, 420, 286, 0, 0]);
    d.extend(wide(tr("术语中心 · Gloside", "Term center · Gloside")));
    d.push(10);
    d.extend(wide(if zh { "Microsoft YaHei UI" } else { "Segoe UI" }));
    let mut item =
        |class: u16, id: i32, x: u16, y: u16, w: u16, h: u16, style: u32, title: &str| {
            if d.len() % 2 != 0 {
                d.push(0)
            }
            d[4] += 1;
            d.extend(word(
                WS_CHILD | WS_VISIBLE | if class == 0x82 { 0x000d } else { style },
            ));
            d.extend(word(0));
            d.extend([x, y, w, h, id as u16, 0xffff, class]);
            d.extend(wide(title));
            d.push(0);
        };
    let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
    let button = WS_TABSTOP | BS_OWNERDRAW as u32;
    item(
        0x80,
        PERSONAL,
        16,
        11,
        76,
        18,
        button,
        tr("个人术语", "Personal terms"),
    );
    item(
        0x80,
        DOWNLOADS,
        94,
        11,
        96,
        18,
        button,
        tr("行业词库", "Industry glossaries"),
    );
    item(
        0x80,
        TEMPLATE,
        207,
        11,
        90,
        18,
        button,
        tr("下载模板", "Download template"),
    );
    item(0x80, IMPORT, 301, 11, 50, 18, button, tr("导入", "Import"));
    item(0x80, EXPORT, 355, 11, 51, 18, button, tr("导出", "Export"));
    item(
        0x82, INTRO, 15, 37, 390, 18, 0x80, /* SS_NOPREFIX */
        "",
    );
    item(
        0x82,
        QUERY_LABEL,
        15,
        43,
        75,
        13,
        0,
        tr("搜索整个词库", "Search glossary"),
    );
    item(0x81, QUERY, 100, 43, 227, 12, edit, "");
    item(0x80, FIND, 340, 38, 66, 20, button, tr("搜索", "Search"));
    item(0x82, ZH_LABEL, 15, 56, 151, 11, 0, tr("中文", "Chinese"));
    item(0x82, EN_LABEL, 182, 56, 151, 11, 0, "English");
    item(0x81, ZH, 21, 73, 139, 12, edit, "");
    item(0x81, EN, 188, 73, 139, 12, edit, "");
    item(0x80, APPLY, 342, 68, 64, 20, button, tr("添加", "Add"));
    item(
        0x80,
        NEW,
        280,
        96,
        62,
        18,
        button,
        tr("清空输入", "Clear fields"),
    );
    item(0x80, DELETE, 346, 96, 60, 18, button, tr("删除", "Delete"));
    item(0x82, SEARCH_LABEL, 15, 100, 36, 12, 0, tr("搜索", "Search"));
    item(0x81, SEARCH, 58, 100, 174, 12, edit, "");
    // Virtual list avoids duplicating the imported strings in native controls.
    item(
        0x83,
        LIST,
        16,
        138,
        388,
        84,
        WS_TABSTOP
            | WS_VSCROLL
            | (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_NODATA | LBS_NOINTEGRALHEIGHT) as u32,
        "",
    );
    for i in 0..pack_count {
        let y = 56 + i as u16 * 34;
        item(0x82, ROW + i as i32, 20, y + 3, 206, 27, 0x000d, "");
        item(
            0x80,
            VIEW + i as i32,
            231,
            y + 8,
            48,
            18,
            button,
            tr("查看", "View"),
        );
        item(0x80, ENABLE + i as i32, 282, y + 8, 53, 18, button, "");
        item(0x80, INSTALL + i as i32, 338, y + 8, 61, 18, button, "");
    }
    item(
        0x80,
        BACK,
        316,
        10,
        90,
        20,
        button,
        tr("返回列表", "Back to list"),
    );
    item(
        0x81,
        CONTENT,
        23,
        91,
        374,
        127,
        WS_TABSTOP | WS_VSCROLL | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
        "",
    );
    item(
        0x82, STATUS, 15, 230, 391, 19, 0x80, /* SS_NOPREFIX */
        "",
    );
    item(
        0x80,
        IDCANCEL,
        260,
        254,
        68,
        21,
        button,
        tr("取消", "Cancel"),
    );
    item(0x80, IDOK, 334, 254, 72, 21, button, tr("保存", "Save"));
    if d.len() % 2 != 0 {
        d.push(0)
    }
    d.chunks_exact(2)
        .map(|a| a[0] as u32 | ((a[1] as u32) << 16))
        .collect()
}

unsafe fn input(hw: HWND, id: i32) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(GetDlgItem(hw, id)) as usize + 1];
    let n = GetDlgItemTextW(hw, id, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned()
}
unsafe fn status(hw: HWND, s: &str) {
    SetDlgItemTextW(hw, STATUS, wide(s).as_ptr());
}
unsafe fn set(hw: HWND, id: i32, s: &str) {
    SetDlgItemTextW(hw, id, wide(s).as_ptr());
}
unsafe fn set_preview_content(hw: HWND, text: &str) {
    set(hw, CONTENT, text);
    // Repaint the non-client scrollbar when switching between short and long results.
    RedrawWindow(
        GetDlgItem(hw, CONTENT),
        null_mut(),
        null_mut(),
        RDW_INVALIDATE | RDW_FRAME,
    );
}
unsafe fn hint(hw: HWND, st: &State) {
    let n = st.entries.len();
    let m = st.visible.len();
    let text = if st.tab != PERSONAL {
        let n = st.packs.iter().filter(|p| p.enabled).count();
        if st.zh {
            format!("已启用 {n} 个行业词库 · 点击保存后生效。个人术语优先。")
        } else {
            format!("Enabled glossaries: {n}. Personal terms take priority. Save to apply changes.")
        }
    } else if n == 0 {
        t(
            st.zh,
            "支持导入 CSV、TSV 和 TBX 文件。点击「保存」后生效。",
            "Import a CSV, TSV or TBX file, or add a pair above.",
        )
        .into()
    } else if st.zh {
        format!("显示 {m} / {n} 条 · 选择一行即可编辑，点击保存后生效。")
    } else {
        format!("Showing {m} of {n}. Select a row to edit. Save to apply changes.")
    };
    status(hw, &text);
}
unsafe fn select(hw: HWND, st: &mut State, index: Option<usize>) {
    st.selected = index;
    let entry = index.and_then(|i| st.entries.get(i));
    let row = index.and_then(|idx| st.visible.iter().position(|&v| v == idx));
    SendDlgItemMessageW(hw, LIST, LB_SETCURSEL, row.unwrap_or(usize::MAX), 0);
    set(hw, ZH, entry.map_or("", |e| &e.zh));
    set(hw, EN, entry.map_or("", |e| &e.en));
    EnableWindow(GetDlgItem(hw, DELETE), entry.is_some() as i32);
    set(
        hw,
        APPLY,
        if entry.is_some() {
            t(st.zh, "更新", "Update")
        } else {
            t(st.zh, "添加", "Add")
        },
    );
    hint(hw, st);
}
unsafe fn populate(hw: HWND, st: &mut State) {
    let q = input(hw, SEARCH);
    // Compile once per edit instead of allocating two lowercase strings per row.
    let matcher = (!q.is_empty())
        .then(|| {
            aho_corasick::AhoCorasick::builder()
                .ascii_case_insensitive(true)
                .build([&q])
                .ok()
        })
        .flatten();
    st.visible.clear();
    st.visible.extend(
        st.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                matcher
                    .as_ref()
                    .is_none_or(|ac| ac.is_match(&e.zh) || ac.is_match(&e.en))
            })
            .map(|(i, _)| i),
    );
    SendDlgItemMessageW(hw, LIST, LB_SETCOUNT, st.visible.len(), 0);
    SendDlgItemMessageW(hw, LIST, LB_SETTOPINDEX, 0, 0);
    InvalidateRect(GetDlgItem(hw, LIST), null_mut(), 1);
    EnableWindow(GetDlgItem(hw, EXPORT), (!st.entries.is_empty()) as i32);
    select(hw, st, None);
    if st.tab == PERSONAL {
        ShowWindow(
            GetDlgItem(hw, LIST),
            if st.visible.is_empty() {
                SW_HIDE
            } else {
                SW_SHOW
            },
        );
    }
    InvalidateRect(hw, null_mut(), 0);
}
unsafe fn page(hw: HWND, st: &mut State, tab: i32) {
    st.tab = tab;
    st.preview = None;
    InvalidateRect(hw, null_mut(), 0);
    let industry = tab != PERSONAL;
    let tr = |a, b| t(st.zh, a, b);
    let show = |id, yes| {
        ShowWindow(GetDlgItem(hw, id), if yes { SW_SHOW } else { SW_HIDE });
    };
    show(CONTENT, false);
    show(INTRO, true);
    for id in [QUERY_LABEL, QUERY, FIND] {
        show(id, false);
    }
    show(BACK, false);
    for id in PERSONAL_IDS {
        show(id, !industry && (id != LIST || !st.visible.is_empty()));
    }
    for i in 0..st.packs.len() as i32 {
        for id in [ROW, ENABLE, INSTALL, VIEW] {
            show(id + i, industry);
        }
        if industry {
            refresh_pack(hw, st, i);
        }
    }
    for id in [PERSONAL, DOWNLOADS] {
        InvalidateRect(GetDlgItem(hw, id), null_mut(), 1);
    }
    set(
        hw,
        INTRO,
        if tab == DOWNLOADS {
            tr("按需下载，手动启用。条数包含多义词，自动匹配时会过滤。点击「查看」了解来源和许可。","Download only what you need, then enable it. View each source and license before downloading.")
        } else {
            tr("个人术语优先于行业词库，中英双向生效。内容以明文保存在本机。","Personal terms take priority in both directions and are stored locally as plain text.")
        },
    );
    SendMessageW(
        hw,
        DM_SETDEFID,
        if industry { IDOK } else { APPLY } as usize,
        0,
    );
    hint(hw, st);
}
unsafe fn preview_pack(hw: HWND, st: &mut State, idx: usize) {
    let Some(pack) = st.packs.get(idx) else {
        return;
    };
    st.preview = Some(idx);
    InvalidateRect(hw, null_mut(), 0);
    let searchable = pack.installed;
    let text = crate::packs::preview(pack, st.zh).unwrap_or_else(|error| error);
    for i in 0..st.packs.len() as i32 {
        for id in [ROW, ENABLE, INSTALL, VIEW] {
            ShowWindow(GetDlgItem(hw, id + i), SW_HIDE);
        }
    }
    set(
        hw,
        INTRO,
        &if st.zh {
            format!(
                "{}   ·   {} 条    /    仅预览，查看不会启用词库。",
                pack.name_zh, pack.count
            )
        } else {
            format!(
                "{}   ·   {} terms    /    Preview only. This does not enable the glossary.",
                pack.name_en, pack.count
            )
        },
    );
    ShowWindow(GetDlgItem(hw, BACK), SW_SHOW);
    ShowWindow(GetDlgItem(hw, CONTENT), SW_SHOW);
    set_preview_content(hw, &text);
    if searchable {
        ShowWindow(GetDlgItem(hw, INTRO), SW_HIDE);
        set(hw, QUERY, "");
        for id in [QUERY_LABEL, QUERY, FIND] {
            ShowWindow(GetDlgItem(hw, id), SW_SHOW);
        }
        SendMessageW(hw, DM_SETDEFID, FIND as usize, 0);
        status(
            hw,
            &if st.zh {
                format!(
                    "{} · 在完整词库中搜索中英文。清空后再次搜索可恢复预览。",
                    pack.name_zh
                )
            } else {
                format!(
                    "{} · Search in either language. Search with an empty field to reset.",
                    pack.name_en
                )
            },
        );
    }
    SetFocus(GetDlgItem(hw, if searchable { QUERY } else { BACK }));
}
unsafe fn refresh_pack(hw: HWND, st: &State, i: i32) {
    let pack = &st.packs[i as usize];
    let tr = |a, b| t(st.zh, a, b);
    set(
        hw,
        ROW + i,
        if st.zh { &pack.name_zh } else { &pack.name_en },
    );
    set(
        hw,
        ENABLE + i,
        if pack.enabled {
            tr("停用", "Disable")
        } else {
            tr("启用", "Enable")
        },
    );
    set(
        hw,
        INSTALL + i,
        if pack.installed {
            tr("移除", "Remove")
        } else {
            tr("下载", "Download")
        },
    );
    EnableWindow(GetDlgItem(hw, ENABLE + i), pack.installed as i32);
    for id in [ROW, ENABLE, INSTALL] {
        InvalidateRect(GetDlgItem(hw, id + i), null_mut(), 1);
    }
    hint(hw, st);
}
unsafe fn draft(hw: HWND) -> Entry {
    Entry {
        zh: input(hw, ZH),
        en: input(hw, EN),
    }
}
fn dirty(st: &State, e: &Entry) -> bool {
    match st.selected {
        Some(i) => st.entries[i] != *e,
        None => !e.zh.is_empty() || !e.en.is_empty(),
    }
}
unsafe fn apply(hw: HWND, st: &mut State, save: bool) {
    let e = draft(hw);
    let changed = st.selected.unwrap_or(st.entries.len());
    if !save || dirty(st, &e) {
        // Roll back one edit on failed validation, without copying a large library.
        let previous = if let Some(i) = st.selected {
            Some(std::mem::replace(&mut st.entries[i], e))
        } else {
            st.entries.push(e);
            None
        };
        if let Err(err) = validate(&st.entries, st.zh) {
            if let Some(old) = previous {
                st.entries[changed] = old;
            } else {
                st.entries.pop();
            }
            status(hw, &err);
            return;
        }
    }
    if save {
        EndDialog(hw, 1);
    } else {
        populate(hw, st);
        if let Some(row) = st.visible.iter().position(|&v| v == changed) {
            SendDlgItemMessageW(hw, LIST, LB_SETTOPINDEX, row.saturating_sub(2), 0);
        }
        SetFocus(GetDlgItem(hw, ZH));
    }
}
unsafe fn picker(hw: HWND, zh: bool, action: i32) -> Result<Option<PathBuf>, String> {
    let tr = |a, b| t(zh, a, b);
    let mut buf = vec![0u16; 32768];
    let template = action == TEMPLATE;
    let export = action != IMPORT;
    if template {
        let name = wide("gloside-template.csv");
        buf[..name.len()].copy_from_slice(&name);
    }
    #[cfg(test)]
    if template {
        if let Some(dir) = std::env::var_os("GLOSIDE_TEMPLATE_TEST_DIR") {
            let name = wide(
                &PathBuf::from(dir)
                    .join("gloside-template.csv")
                    .to_string_lossy(),
            );
            buf[..name.len()].copy_from_slice(&name);
        }
    }
    let filter = wide(if template {
        "CSV UTF-8 (*.csv)\0*.csv\0"
    } else if export {
        "CSV (*.csv)\0*.csv\0TSV (*.tsv)\0*.tsv\0"
    } else {
        "CSV / TSV / TBX\0*.csv;*.tsv;*.tbx\0CSV (*.csv)\0*.csv\0TSV (*.tsv)\0*.tsv\0TBX (*.tbx)\0*.tbx\0"
    });
    let title = wide(if template {
        tr("保存个人术语模板", "Save personal terms template")
    } else if export {
        tr("导出全部个人术语", "Export all personal terms")
    } else {
        tr("导入个人术语", "Import personal terms")
    });
    let mut file: OPENFILENAMEW = std::mem::zeroed();
    file.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    file.hwndOwner = hw;
    file.lpstrFilter = filter.as_ptr();
    file.nFilterIndex = 1;
    file.lpstrTitle = title.as_ptr();
    file.lpstrFile = buf.as_mut_ptr();
    file.nMaxFile = buf.len() as u32;
    file.Flags = OFN_EXPLORER
        | OFN_NOCHANGEDIR
        | OFN_PATHMUSTEXIST
        | OFN_DONTADDTORECENT
        | if export {
            OFN_OVERWRITEPROMPT
        } else {
            OFN_FILEMUSTEXIST
        };
    // An empty extension makes Explorer use the selected filter's extension.
    let empty = [0u16];
    file.lpstrDefExt = empty.as_ptr();
    let ok = if export {
        GetSaveFileNameW(&mut file)
    } else {
        GetOpenFileNameW(&mut file)
    };
    if ok == 0 {
        return if CommDlgExtendedError() == 0 {
            Ok(None)
        } else {
            Err(tr("无法打开文件选择窗口。", "Cannot open the file picker.").into())
        };
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let mut path = PathBuf::from(OsString::from_wide(&buf[..end]));
    if export && path.extension().is_none_or(|v| v.is_empty()) {
        path.set_extension(if file.nFilterIndex == 2 { "tsv" } else { "csv" });
        if path.exists()
            && MessageBoxW(
                hw,
                wide(tr(
                    "目标文件已存在，是否覆盖？",
                    "Replace the existing file?",
                ))
                .as_ptr(),
                wide("Gloside").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) != IDYES
        {
            return Ok(None);
        }
    }
    Ok(Some(path))
}
fn preview_text(p: &term_io::Preview, zh: bool) -> String {
    let n = p.added.len();
    let mut msg = if zh {
        format!(
            "可新增 {n} 条\n跳过重复 {} 条、冲突 {} 条、无效 {} 条。\n现有术语将保留。",
            p.duplicates, p.conflicts, p.invalid
        )
    } else {
        format!("Ready to add {n} pairs.\nSkipped {} duplicates, {} conflicts and {} invalid rows.\nExisting terms will be kept.",p.duplicates,p.conflicts,p.invalid)
    };
    if !p.examples.is_empty() {
        msg.push_str(t(zh, "\n\n冲突示例\n", "\n\nConflict examples\n"));
        msg.push_str(&p.examples.join("\n"));
    }
    if n > 0 {
        msg.push_str(t(
            zh,
            "\n\n个人术语将优先替换，不判断行业语境。建议只导入确定的译法。\n\n添加到个人术语？点击保存后生效。",
            "\n\nPersonal terms override industry glossaries without checking context. Import only trusted pairs.\n\nAdd to personal terms? Save to apply the changes.",
        ));
    }
    msg
}
unsafe fn transfer(hw: HWND, st: &mut State, action: i32) -> Result<(), String> {
    let zh = st.zh;
    let Some(path) = picker(hw, zh, action)? else {
        return Ok(());
    };
    if action == TEMPLATE {
        term_io::save_template(&path, zh)?;
        status(hw,t(zh,"模板已保存。保留 zh、en 表头，替换两行示例，另存为 CSV UTF-8 后导入。","Template saved. Keep the zh and en headers, replace both examples and import as UTF-8 CSV."));
        return Ok(());
    }
    if action == EXPORT {
        term_io::export(&path, &st.entries, zh)?;
        let n = st.entries.len();
        status(
            hw,
            &if zh {
                format!("已导出 {n} 条个人术语。")
            } else {
                format!("Exported {n} personal terms.")
            },
        );
        return Ok(());
    }
    let preview = term_io::import(&path, &st.entries, zh)?;
    let n = preview.added.len();
    let result = MessageBoxW(
        hw,
        wide(&preview_text(&preview, zh)).as_ptr(),
        wide(t(zh, "导入预览 · Gloside", "Import preview · Gloside")).as_ptr(),
        MB_ICONINFORMATION
            | if n > 0 {
                MB_YESNO | MB_DEFBUTTON2
            } else {
                MB_OK
            },
    );
    if result == IDYES && n > 0 {
        st.entries.extend(preview.added);
        populate(hw, st);
        status(
            hw,
            &if zh {
                format!("新增 {n} 条，点击保存后生效。")
            } else {
                format!("Added {n} pairs. Save to apply changes.")
            },
        );
    }
    Ok(())
}
// The dialog owns the receiver only. Workers never post to a potentially reused HWND.
unsafe fn begin_download(hw: HWND, st: &mut State, idx: usize) {
    let zh = st.zh;
    let pack = &st.packs[idx];
    let id = pack.id.clone();
    let failed = t(
        zh,
        "无法启动下载，请重试。",
        "Could not start the download. Please retry.",
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let token = cancel.clone();
    let (tx, result) = mpsc::channel();
    if SetTimer(hw, DOWNLOAD_TIMER, 80, None) == 0 {
        status(hw, failed);
        return;
    }
    #[cfg(test)]
    let mock = st.check && !(idx == 0 && zh && live_ui());
    #[cfg(not(test))]
    let mock = false;
    if mock {
        let file = std::env::var_os("GLOSIDE_TERM_FIXTURES")
            .map(|dir| {
                PathBuf::from(dir).join(if id == "microsoft" {
                    "microsoft.tbx".to_owned()
                } else {
                    format!("{id}.csv")
                })
            })
            .unwrap_or_else(|| PathBuf::from("test-only.tsv"));
        let _ = tx.send(Ok(file));
    } else if std::thread::Builder::new()
        .name("gloside-terms".into())
        .spawn(move || {
            let _ = tx.send(crate::packs::download(&id, zh, &token));
        })
        .is_err()
    {
        KillTimer(hw, DOWNLOAD_TIMER);
        status(hw, failed);
        return;
    }
    st.pending = Some(Pending {
        idx,
        cancel,
        result,
    });
    for id in [PERSONAL, DOWNLOADS, IDOK] {
        EnableWindow(GetDlgItem(hw, id), 0);
    }
    for i in 0..st.packs.len() as i32 {
        for id in [VIEW, ENABLE, INSTALL] {
            EnableWindow(GetDlgItem(hw, id + i), 0);
        }
    }
    set(hw, INSTALL + idx as i32, t(zh, "下载中…", "Working…"));
    set(hw, IDCANCEL, t(zh, "取消下载", "Stop"));
    status(
        hw,
        &if zh {
            format!("正在下载并校验 {}（{}）…", pack.name_zh, pack.size)
        } else {
            format!(
                "Downloading and verifying {} ({})…",
                pack.name_en, pack.size
            )
        },
    );
    SetFocus(GetDlgItem(hw, IDCANCEL));
}

unsafe fn poll_download(hw: HWND, st: &mut State) {
    let Some(pending) = st.pending.as_ref() else {
        return;
    };
    let zh = st.zh;
    let result = match pending.result.try_recv() {
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err(t(
            zh,
            "下载意外中断，请重试。",
            "Download interrupted. Please retry.",
        )
        .to_owned()),
        Ok(result) => result,
    };
    let idx = pending.idx;
    let cancelled = pending.cancel.load(Ordering::Relaxed);
    KillTimer(hw, DOWNLOAD_TIMER);
    st.pending = None;
    for id in [PERSONAL, DOWNLOADS, IDOK] {
        EnableWindow(GetDlgItem(hw, id), 1);
    }
    for (i, pack) in st.packs.iter().enumerate() {
        for id in [VIEW, INSTALL] {
            EnableWindow(GetDlgItem(hw, id + i as i32), 1);
        }
        EnableWindow(GetDlgItem(hw, ENABLE + i as i32), pack.installed as i32);
    }
    set(hw, IDCANCEL, t(zh, "取消", "Cancel"));
    let mut focus = INSTALL;
    let message = if cancelled {
        t(
            zh,
            "下载已取消。其他更改仍需点击「保存」后生效。",
            "Download canceled. Save to keep any other changes.",
        )
        .to_owned()
    } else {
        match result {
            Ok(file) => {
                let pack = &mut st.packs[idx];
                pack.file = Some(file);
                pack.installed = true;
                pack.enabled = false;
                focus = ENABLE;
                t(zh,"已下载，尚未启用。点击「启用」参与翻译，点击「保存」保留更改。","Downloaded and off. Select Enable to use it in translations. Save to keep changes.").to_owned()
            }
            Err(error) => error,
        }
    };
    refresh_pack(hw, st, idx as i32);
    status(hw, &message);
    SetFocus(GetDlgItem(hw, focus + idx as i32));
}

unsafe extern "system" fn dialog(hw: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_INITDIALOG {
        let theme = (*(l as *const State)).theme;
        crate::style_dialog(hw, theme);
        if theme == 2 {
            for id in [LIST, CONTENT] {
                windows_sys::Win32::UI::Controls::SetWindowTheme(
                    GetDlgItem(hw, id),
                    windows_sys::core::w!("DarkMode_Explorer"),
                    std::ptr::null(),
                );
            }
        }
        SetWindowLongPtrW(hw, GWLP_USERDATA, l);
        let st = &mut *(l as *mut State);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 17,
        };
        MapDialogRect(hw, &mut r);
        surface::setup(hw, st, r.bottom);
        SendDlgItemMessageW(hw, LIST, LB_SETITEMHEIGHT, 0, r.bottom as isize);
        populate(hw, st);
        page(hw, st, PERSONAL);
        SetFocus(GetDlgItem(hw, ZH));
        #[cfg(test)]
        if st.check {
            ShowWindow(hw, SW_SHOW);
            SetTimer(hw, 99, 140, None);
        }
        return 0;
    }
    // Windows sends synchronous notifications while populating the editor.
    // Ignore them before touching the state borrowed by the outer command.
    let id = (w & 0xffff) as i32;
    let event = w >> 16;
    if msg == WM_COMMAND {
        if matches!(id, ZH | EN | SEARCH | CONTENT | QUERY)
            && matches!(event as u32, EN_SETFOCUS | EN_KILLFOCUS)
        {
            InvalidateRect(hw, null_mut(), 0);
        }
        if matches!(id, ZH | EN | CONTENT | QUERY)
            || (event != 0
                && !(id == LIST
                    && (event == LBN_SELCHANGE as usize || event == LBN_DBLCLK as usize))
                && !(id == SEARCH && event == EN_CHANGE as usize))
        {
            return 0;
        }
        if id == LIST && event == LBN_DBLCLK as usize {
            SetFocus(GetDlgItem(hw, ZH));
            SendDlgItemMessageW(hw, ZH, 0x00b1 /* EM_SETSEL */, 0, -1);
            return 1;
        }
    }
    let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return 0;
    }
    if msg == WM_PAINT {
        surface::paint(hw, &*ptr);
        return 1;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let zh = (*ptr).zh;
    let p = &crate::ui::palette::PALETTES[(*ptr).theme];
    if matches!(
        msg,
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
    ) {
        let dc = w as HDC;
        let bg = if matches!(msg, WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX)
            || (msg == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) == CONTENT)
        {
            p.surface
        } else {
            p.paper
        };
        SetTextColor(
            dc,
            if msg == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) == STATUS {
                p.choice
            } else if msg == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) == INTRO {
                p.nav
            } else {
                p.ink
            },
        );
        SetBkColor(dc, bg);
        SetDCBrushColor(dc, bg);
        return GetStockObject(DC_BRUSH) as isize;
    }
    if msg == WM_DRAWITEM && l != 0 {
        let d = &*(l as *const DRAWITEMSTRUCT);
        let id = d.CtlID as i32;
        if matches!(
            id,
            ZH_LABEL | EN_LABEL | QUERY_LABEL | SEARCH_LABEL | INTRO | STATUS
        ) {
            let text = input(hw, id);
            let r = d.rcItem;
            crate::bitmap::fill(d.hDC, r, p.paper);
            let mut scale = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: 6,
            };
            MapDialogRect(hw, &mut scale);
            let px = scale.bottom;
            let body = matches!(id, INTRO | STATUS);
            let color = if id == STATUS {
                p.choice
            } else if body {
                p.nav
            } else {
                p.ink
            };
            let face = crate::fonts::label_face(d.hDC, text.is_ascii(), !body);
            // Wrapped notices go directly to the screen, like the native inputs.
            let old = SelectObject(d.hDC, (*ptr).control_font);
            let mut size: SIZE = std::mem::zeroed();
            let content = wide(&text);
            GetTextExtentPoint32W(d.hDC, content.as_ptr(), content.len() as i32 - 1, &mut size);
            if body && size.cx > r.right - r.left - 4 {
                let mut area = r;
                SetBkMode(d.hDC, TRANSPARENT as i32);
                SetTextColor(d.hDC, color);
                DrawTextW(
                    d.hDC,
                    content.as_ptr(),
                    -1,
                    &mut area,
                    DT_WORDBREAK | DT_NOPREFIX,
                );
            } else {
                crate::theme::desktop_line(d.hDC, r, &text, px, color, face, DT_LEFT, 0.);
            }
            SelectObject(d.hDC, old);
            return 1;
        }
        if (ROW..ENABLE).contains(&id) {
            let Some(pack) = (&(*ptr).packs).get((id - ROW) as usize) else {
                return 0;
            };
            let r = d.rcItem;
            let h = r.bottom - r.top;
            let tr = |a, b| t(zh, a, b);
            let label = if zh { &pack.name_zh } else { &pack.name_en };
            let caption = if pack.enabled {
                tr("已启用", "Enabled")
            } else if pack.installed {
                tr("已安装 · 未启用", "Installed · Off")
            } else {
                tr("未安装", "Not installed")
            };
            let meta = {
                let count = if pack.count >= 1000 {
                    format!("{},{:03}", pack.count / 1000, pack.count % 1000)
                } else {
                    pack.count.to_string()
                };
                format!(
                    "{}  ·  {count} {}  ·  {}  ·  {caption}",
                    if pack.id == "microsoft" {
                        "Microsoft"
                    } else {
                        "NAER"
                    },
                    tr("条", "rows"),
                    pack.size
                )
            };
            crate::bitmap::fill(d.hDC, r, p.surface);
            let tile = RECT {
                left: r.left + 2,
                right: r.left + h * 2 / 3 + 2,
                top: r.top + h / 6,
                bottom: r.bottom - h / 6,
            };
            crate::theme::round(d.hDC, tile, h / 6, p.soft, p.soft);
            let glyph = match pack.id.as_str() {
                "15417" => 0xe945,
                "15398" => 0xe701,
                "15263" => 0xe81e,
                "15290" => 0xe8ef,
                _ => 0xe770,
            };
            crate::theme::glyph(d.hDC, tile, glyph, h / 3, p.choice);
            let x = tile.right + h / 5;
            for (text, y1, y2, size, bold, color) in [
                (label.as_str(), 0, h / 2, h / 4, true, p.ink),
                (
                    meta.as_str(),
                    h / 2,
                    h - 1,
                    h / 5,
                    false,
                    if pack.enabled { p.choice } else { p.muted },
                ),
            ] {
                let box_ = RECT {
                    left: x,
                    top: r.top + y1,
                    bottom: r.top + y2,
                    ..r
                };
                crate::theme::desktop_line(
                    d.hDC,
                    box_,
                    text,
                    size,
                    color,
                    crate::fonts::label_face(d.hDC, text.is_ascii(), bold),
                    DT_LEFT,
                    0.,
                );
            }
            return 1;
        }
        if id == LIST {
            let r = d.rcItem;
            let selected = d.itemState & ODS_SELECTED != 0;
            crate::bitmap::fill(d.hDC, r, if selected { p.soft } else { p.surface });
            if let Some(e) = (&(*ptr).visible)
                .get(d.itemID as usize)
                .and_then(|&i| (&(*ptr).entries).get(i))
            {
                let half = (r.right - r.left) / 2;
                let margin = (r.bottom - r.top) / 3;
                let old =
                    SelectObject(d.hDC, SendMessageW(d.hwndItem, WM_GETFONT, 0, 0) as HGDIOBJ);
                SetBkMode(d.hDC, TRANSPARENT as i32);
                SetTextColor(d.hDC, if selected { p.choice } else { p.ink });
                for (x, name) in [(r.left, &e.zh), (r.left + half, &e.en)] {
                    let mut cell = RECT {
                        left: x + margin,
                        right: x + half - margin,
                        ..r
                    };
                    let px = (r.bottom - r.top) * 6 / 17;
                    if (name.chars().count() as i32 + 1) * px < cell.right - cell.left {
                        crate::theme::desktop_line(
                            d.hDC,
                            cell,
                            name,
                            px,
                            if selected { p.choice } else { p.ink },
                            crate::fonts::label_face(d.hDC, name.is_ascii(), false),
                            DT_LEFT,
                            0.,
                        );
                        continue;
                    }
                    DrawTextW(
                        d.hDC,
                        wide(name).as_ptr(),
                        -1,
                        &mut cell,
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
                SelectObject(d.hDC, old);
                if d.itemState & ODS_FOCUS != 0 {
                    DrawFocusRect(d.hDC, &r);
                }
            }
            return 1;
        }
        let tab = matches!(id, PERSONAL | DOWNLOADS);
        let row = (VIEW..VIEW + 20).contains(&id) || (ENABLE..INSTALL + 20).contains(&id);
        let download = (INSTALL..INSTALL + 20).contains(&id)
            && (&(*ptr).packs)
                .get((id - INSTALL) as usize)
                .is_some_and(|p| !p.installed);
        let primary = matches!(id, IDOK | APPLY | FIND);
        let disabled = d.itemState & ODS_DISABLED != 0;
        let down = d.itemState & ODS_SELECTED != 0;
        let base = if tab {
            p.switch
        } else if row {
            p.surface
        } else {
            p.paper
        };
        let bg = if tab && !down {
            if id == (*ptr).tab {
                p.surface
            } else {
                base
            }
        } else if disabled {
            p.soft
        } else if primary {
            if down {
                p.mainhover
            } else {
                p.main
            }
        } else if down {
            p.hover
        } else if download || id == TEMPLATE {
            p.soft
        } else if matches!(id, DELETE | NEW) || (VIEW..VIEW + 20).contains(&id) {
            base
        } else {
            p.surface
        };
        let ink = if disabled {
            p.muted
        } else if primary {
            p.primary_text
        } else if id == DELETE
            || ((INSTALL..INSTALL + 20).contains(&id)
                && (&(*ptr).packs)
                    .get((id - INSTALL) as usize)
                    .is_some_and(|pack| pack.installed))
        {
            p.alert
        } else {
            p.choice
        };
        let edge = if d.itemState & ODS_FOCUS != 0 {
            p.focus
        } else if primary
            || tab
            || disabled
            || download
            || id == TEMPLATE
            || matches!(id, NEW | DELETE)
            || (VIEW..VIEW + 20).contains(&id)
        {
            bg
        } else {
            p.border
        };
        let r = d.rcItem;
        let px = (r.bottom - r.top) * 6
            / if matches!(id, IDOK | IDCANCEL) {
                21
            } else if matches!(id, APPLY | FIND | BACK) {
                20
            } else {
                18
            };
        crate::bitmap::fill(d.hDC, r, base);
        crate::theme::round(d.hDC, r, px / 2, bg, edge);
        let caption = input(hw, id);
        let mut r = r;
        if id == TEMPLATE {
            let x = if zh {
                (r.right - r.left) / 2 - px * 3
            } else {
                px * 2 / 3
            };
            crate::theme::glyph(
                d.hDC,
                RECT {
                    left: r.left + x,
                    right: r.left + x + px,
                    ..r
                },
                0xe896,
                px,
                ink,
            );
            r.left += px * 3 / 2;
        }
        crate::theme::desktop_line(
            d.hDC,
            r,
            &caption,
            px,
            ink,
            crate::fonts::label_face(
                d.hDC,
                caption.is_ascii(),
                primary || id == (*ptr).tab || download || id == TEMPLATE,
            ),
            DT_CENTER,
            0.,
        );
        return 1;
    }
    #[cfg(test)]
    if msg == WM_TIMER && w == 99 && (*ptr).check {
        KillTimer(hw, 99);
        exercise(hw, zh);
        return 1;
    }
    if msg == WM_TIMER && w == DOWNLOAD_TIMER {
        poll_download(hw, &mut *ptr);
        return 1;
    }
    if matches!(msg, WM_CLOSE | WM_COMMAND) {
        if let Some(job) = (*ptr).pending.as_ref() {
            if msg == WM_CLOSE || id == IDCANCEL {
                job.cancel.store(true, Ordering::Relaxed);
                status(hw, t(zh, "正在取消下载…", "Canceling download…"));
            }
            return 1;
        }
    }
    if msg == WM_CLOSE {
        EndDialog(hw, 0);
        return 1;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    let st = &mut *ptr;
    let dirty_hint = t(
        zh,
        "请先添加、更新或清空当前输入。",
        "Add, update or clear your edits first.",
    );
    match id {
        IDCANCEL => {
            EndDialog(hw, 0);
        }
        PERSONAL | DOWNLOADS | IMPORT | EXPORT | DELETE if dirty(st, &draft(hw)) => {
            status(hw, dirty_hint);
        }
        FIND => {
            if let Some(pack) = st
                .preview
                .and_then(|i| st.packs.get(i))
                .filter(|p| p.installed)
            {
                let query = input(hw, QUERY);
                let text = if query.is_empty() {
                    crate::packs::preview(pack, zh)
                } else {
                    crate::packs::preview_search(pack, zh, &query)
                }
                .unwrap_or_else(|error| error);
                set_preview_content(hw, &text);
            }
        }
        PERSONAL | DOWNLOADS | BACK => {
            let tab = if id == BACK { st.tab } else { id };
            page(hw, st, tab);
            if id == BACK {
                SetFocus(GetDlgItem(hw, tab));
            }
        }
        x if (VIEW..VIEW + 20).contains(&x) => preview_pack(hw, st, (x - VIEW) as usize),
        TEMPLATE | IMPORT | EXPORT => {
            if let Err(message) = transfer(hw, st, id) {
                MessageBoxW(
                    hw,
                    wide(&message).as_ptr(),
                    wide("Gloside").as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        x if (ENABLE..INSTALL + 20).contains(&x) => {
            let install = x >= INSTALL;
            let i = x - if install { INSTALL } else { ENABLE };
            if let Some(pack) = st.packs.get_mut(i as usize) {
                if install && !pack.installed {
                    begin_download(hw, st, i as usize);
                    return 1;
                }
                if install {
                    pack.file = None;
                    pack.installed = false;
                    pack.enabled = false;
                } else if pack.installed {
                    pack.enabled = !pack.enabled;
                }
                refresh_pack(hw, st, i);
            }
        }
        SEARCH if event == EN_CHANGE as usize => {
            if dirty(st, &draft(hw)) {
                status(hw, dirty_hint);
            } else {
                populate(hw, st);
            }
        }
        LIST if event == LBN_SELCHANGE as usize => {
            let pos = SendDlgItemMessageW(hw, LIST, LB_GETCURSEL, 0, 0) as usize;
            let Some(&i) = st.visible.get(pos) else {
                return 1;
            };
            if dirty(st, &draft(hw)) {
                let old = st
                    .selected
                    .and_then(|idx| st.visible.iter().position(|&v| v == idx));
                SendDlgItemMessageW(hw, LIST, LB_SETCURSEL, old.unwrap_or(usize::MAX), 0);
                status(hw, dirty_hint);
            } else {
                select(hw, st, Some(i));
            }
        }
        NEW => {
            populate(hw, st);
            SetFocus(GetDlgItem(hw, ZH));
        }
        DELETE => {
            if let Some(i) = st.selected {
                st.entries.remove(i);
                populate(hw, st);
            }
        }
        APPLY | IDOK => apply(hw, st, id == IDOK),
        _ => return 0,
    }
    1
}

unsafe fn run(owner: HWND, st: &mut State) -> isize {
    let d = template(st.zh, st.packs.len());
    let result = DialogBoxIndirectParamW(
        GetModuleHandleW(null_mut()),
        d.as_ptr().cast(),
        owner,
        Some(dialog),
        st as *mut _ as isize,
    );
    if !st.control_font.is_null() {
        DeleteObject(st.control_font);
        st.control_font = null_mut();
    }
    result
}
pub(super) unsafe fn open(
    owner: HWND,
    zh: bool,
    theme: usize,
    initial: &[Entry],
    packs: &[Pack],
) -> Option<(Vec<Entry>, Vec<Pack>)> {
    let mut st = State {
        zh,
        theme,
        control_font: null_mut(),
        entries: initial.to_vec(),
        packs: packs.to_vec(),
        tab: PERSONAL,
        pending: None,
        preview: None,
        visible: vec![],
        selected: None,
        #[cfg(test)]
        check: false,
    };
    match run(owner, &mut st) {
        1 => Some((st.entries, st.packs)),
        -1 => {
            MessageBoxW(
                owner,
                wide(t(
                    zh,
                    "无法打开术语中心。",
                    "Could not open the term center.",
                ))
                .as_ptr(),
                wide("Gloside").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
            None
        }
        _ => None,
    }
}

#[cfg(test)]
fn live_ui() -> bool {
    std::env::var("GLOSIDE_LIVE_UI").as_deref() == Ok("1")
        && std::env::var_os("GLOSIDE_HOME").is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
unsafe fn exercise(hw: HWND, zh: bool) {
    use windows_sys::Win32::UI::Controls::{
        EM_GETFIRSTVISIBLELINE, EM_GETSEL, EM_LINESCROLL, EM_SETSEL,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    let command = |id: i32| {
        SendMessageW(hw, WM_COMMAND, id as usize, 0);
    };
    let choose = |i: usize| {
        SendDlgItemMessageW(hw, LIST, LB_SETCURSEL, i, 0);
        SendMessageW(
            hw,
            WM_COMMAND,
            LIST as usize | ((LBN_SELCHANGE as usize) << 16),
            0,
        );
    };
    let set = |id: i32, s: &str| {
        SetDlgItemTextW(hw, id, wide(s).as_ptr());
    };
    set(ZH, "人工智能");
    set(EN, "AI");
    command(APPLY);
    set(ZH, "人工智能");
    set(EN, "Duplicate");
    command(APPLY);
    if input(hw, EN) != "Duplicate" || input(hw, STATUS).is_empty() {
        EndDialog(hw, 8);
        return;
    }
    command(DOWNLOADS);
    set(SEARCH, "AI");
    choose(0);
    if input(hw, EN) != "Duplicate" || IsWindowVisible(GetDlgItem(hw, ZH)) == 0 {
        EndDialog(hw, 8);
        return;
    }
    command(NEW);
    set(SEARCH, "");
    choose(1);
    if input(hw, EN) != "AI" {
        EndDialog(hw, 8);
        return;
    }
    set(EN, "Artificial intelligence");
    command(APPLY);
    choose(1);
    if input(hw, EN) != "Artificial intelligence" {
        EndDialog(hw, 8);
        return;
    }
    let theme = (*(GetWindowLongPtrW(hw, GWLP_USERDATA) as *const State)).theme;
    let screenshot = |name: &str| {
        if let Some(dir) = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT") {
            let mut r = std::mem::zeroed();
            GetClientRect(hw, &mut r);
            if let Ok(im) = crate::Image::new(r.right, r.bottom) {
                RedrawWindow(
                    hw,
                    null_mut(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                );
                let dc = GetDC(hw);
                BitBlt(im.dc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
                ReleaseDC(hw, dc);
                GdiFlush();
                let _ = std::fs::write(
                    std::path::PathBuf::from(dir).join(format!(
                        "{name}-{theme}-{}.bmp",
                        if zh { "zh" } else { "en" }
                    )),
                    im.bmp(),
                );
            }
        }
    };
    screenshot("glossary");
    set(ZH, "复古风");
    set(EN, "水电费水电费");
    SetFocus(GetDlgItem(hw, EN));
    SendDlgItemMessageW(hw, EN, EM_SETSEL, 6, 6);
    screenshot("input");
    SendDlgItemMessageW(hw, EN, EM_SETSEL, 1, 4);
    if SendDlgItemMessageW(hw, EN, EM_GETSEL, 0, 0) != (4 << 16) | 1 {
        EndDialog(hw, 8);
        return;
    }
    screenshot("selection");
    set(ZH, "人工智能");
    set(EN, "Artificial intelligence");
    if IsWindowVisible(GetDlgItem(hw, TEMPLATE)) == 0 {
        EndDialog(hw, 8);
        return;
    }
    if zh && std::env::var_os("GLOSIDE_TEMPLATE_TEST_DIR").is_some() {
        command(TEMPLATE);
        if !input(hw, STATUS).contains("模板已保存") {
            EndDialog(hw, 8);
            return;
        }
        screenshot("template");
    }
    set(SEARCH, "no-match");
    screenshot("no-match");
    set(SEARCH, "ARTIFICIAL");
    choose(0);
    if input(hw, ZH) != "人工智能" {
        EndDialog(hw, 8);
        return;
    }
    set(SEARCH, "");
    command(DOWNLOADS);
    if IsWindowVisible(GetDlgItem(hw, TEMPLATE)) != 0 {
        EndDialog(hw, 8);
        return;
    }
    screenshot("downloads");
    command(VIEW);
    if input(hw, CONTENT).is_empty() || IsWindowVisible(GetDlgItem(hw, BACK)) == 0 {
        EndDialog(hw, 8);
        return;
    }
    screenshot("source");
    command(BACK);
    command(INSTALL);
    command(IDOK);
    if zh && live_ui() {
        let start = std::time::Instant::now();
        while IsWindowEnabled(GetDlgItem(hw, IDOK)) == 0 && start.elapsed().as_secs() < 100 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            SendMessageW(hw, WM_TIMER, DOWNLOAD_TIMER, 0);
        }
        eprintln!("live term dialog: {}", input(hw, STATUS));
    }
    SendMessageW(hw, WM_TIMER, DOWNLOAD_TIMER, 0);
    if input(hw, ENABLE) != t(zh, "启用", "Enable") || input(hw, INSTALL) != t(zh, "移除", "Remove")
    {
        EndDialog(hw, 8);
        return;
    }
    if std::env::var_os("GLOSIDE_TERM_FIXTURES").is_some() {
        command(VIEW);
        if !input(hw, CONTENT).contains("NAER") || IsWindowVisible(GetDlgItem(hw, QUERY)) == 0 {
            EndDialog(hw, 8);
            return;
        }
        screenshot("preview");
        // This is the last record in NAER 15417, well outside the 100-row preview.
        set(QUERY, "rotation isolator");
        command(FIND);
        if !input(hw, CONTENT).contains("rotation isolator") {
            EndDialog(hw, 8);
            return;
        }
        screenshot("search");
        command(BACK);
        if std::env::var_os("GLOSIDE_TERM_FIXTURES")
            .is_some_and(|dir| PathBuf::from(dir).join("microsoft.tbx").is_file())
        {
            command(INSTALL + 4);
            SendMessageW(hw, WM_TIMER, DOWNLOAD_TIMER, 0);
            command(VIEW + 4);
            if !input(hw, CONTENT).contains("alphanumeric sort") {
                EndDialog(hw, 8);
                return;
            }
            screenshot("microsoft");
            SendDlgItemMessageW(hw, CONTENT, EM_LINESCROLL, 0, 8);
            if SendDlgItemMessageW(hw, CONTENT, EM_GETFIRSTVISIBLELINE, 0, 0) == 0 {
                EndDialog(hw, 8);
                return;
            }
            screenshot("scroll");
            command(BACK);
            command(INSTALL + 4);
        }
    }
    command(ENABLE);
    if input(hw, ENABLE) != t(zh, "停用", "Disable") {
        EndDialog(hw, 8);
        return;
    }
    command(ENABLE);
    if input(hw, ENABLE) != t(zh, "启用", "Enable") {
        EndDialog(hw, 8);
        return;
    }
    command(ENABLE);
    command(INSTALL + 1);
    screenshot("downloading");
    SendMessageW(hw, WM_CLOSE, 0, 0);
    if IsWindowVisible(hw) == 0 || input(hw, IDCANCEL) != t(zh, "取消下载", "Stop") {
        EndDialog(hw, 8);
        return;
    }
    command(IDCANCEL);
    SendMessageW(hw, WM_TIMER, DOWNLOAD_TIMER, 0);
    if input(hw, INSTALL + 1) != t(zh, "下载", "Download") {
        EndDialog(hw, 8);
        return;
    }
    screenshot("downloaded");
    command(INSTALL);
    command(PERSONAL);
    choose(0);
    set(EN, "Unsaved");
    command(DELETE);
    if input(hw, EN) != "Unsaved" {
        EndDialog(hw, 8);
        return;
    }
    set(EN, "Machine learning");
    command(DELETE);
    choose(0);
    command(DELETE);
    screenshot("empty");
    set(ZH, "人工智能");
    set(EN, "Artificial intelligence");
    command(APPLY);
    set(ZH, "模型");
    set(EN, "Model");
    // A failed save must not strand a modal dialog in a test run.
    PostMessageW(hw, WM_CLOSE, 0, 0);
    command(if zh { IDOK } else { IDCANCEL });
}

#[cfg(test)]
#[test]
fn native_glossary_draft_add_update_delete_save_and_cancel() {
    let _session = crate::packs::Session;
    let _fonts = crate::fonts::PrivateFonts::load();
    for (zh, theme) in [
        (true, 0),
        (false, 2),
        (false, 1),
        (false, 0),
        (true, 1),
        (true, 2),
    ] {
        let mut st = State {
            zh,
            theme,
            control_font: null_mut(),
            entries: vec![Entry {
                zh: "机器学习".into(),
                en: "Machine learning".into(),
            }],
            selected: None,
            check: true,
            packs: crate::packs::catalog(),
            visible: vec![],
            tab: PERSONAL,
            pending: None,
            preview: None,
        };
        let result = unsafe { run(null_mut(), &mut st) };
        assert_eq!(result, zh as isize);
        assert!(st
            .packs
            .iter()
            .all(|p| !p.installed && !p.enabled && p.file.is_none()));
        assert_eq!(st.entries.len(), if zh { 2 } else { 1 });
        assert_eq!(st.entries[0].en, "Artificial intelligence");
        if zh {
            assert_eq!(st.entries[1].zh, "模型");
        }
    }
}

#[cfg(test)]
#[test]
fn import_confirmation_shows_counts_and_examples() {
    let p = term_io::Preview {
        added: vec![Entry {
            zh: "接口".into(),
            en: "Interface".into(),
        }],
        duplicates: 2,
        conflicts: 3,
        invalid: 4,
        examples: vec!["port ↔ 端口".into()],
    };
    for zh in [true, false] {
        let text = preview_text(&p, zh);
        for part in ["1", "2", "3", "4", "port ↔ 端口"] {
            assert!(text.contains(part));
        }
    }
}
