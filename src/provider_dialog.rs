//! Native modal editor. The persisted key is never copied into an edit control.
use crate::{bitmap::wide, credentials, microsoft, redraw, t, App};
use std::{
    ptr::null_mut,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::EM_SETLIMITTEXT, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*,
    },
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
};

const KEY: i32 = 101;
const REGION: i32 = 102;
const TEST: i32 = 103;
const DELETE: i32 = 104;
const STATUS: i32 = 105;
const DESCRIPTION: i32 = 106;
const KEY_LABEL: i32 = 107;
const REGION_LABEL: i32 = 108;
const PRIVACY: i32 = 109;
const GUIDE: i32 = 110;
const NATIVE_TEXT: [i32; 7] = [
    DESCRIPTION,
    KEY_LABEL,
    KEY,
    REGION_LABEL,
    REGION,
    PRIVACY,
    STATUS,
];
const POLL: usize = 1;

pub(super) enum Choice {
    Cancel,
    UseSaved,
    Save(String, String),
    Forget,
    Failed,
}
struct State {
    zh: bool,
    theme: usize,
    saved: Option<(String, String)>,
    control_font: HFONT,
    status_error: bool,
    choice: Choice,
    pending: Option<Receiver<Result<(), String>>>,
    #[cfg(test)]
    check: bool,
}

// Standard DLGTEMPLATE uses variable-length strings and DWORD-aligned items.
// Use a DWORD buffer to guarantee alignment even with a different allocator.
fn template(zh: bool, saved: bool) -> Vec<u32> {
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
    d.extend([0, 0, 0, 0, 0, 326, 234, 0, 0]);
    d.extend(wide(tr(
        "微软翻译 · Gloside",
        "Microsoft Translator · Gloside",
    )));
    d.push(10);
    d.extend(wide(if zh { "Microsoft YaHei UI" } else { "Segoe UI" }));
    let mut item =
        |class: u16, id: i32, x: u16, y: u16, w: u16, h: u16, style: u32, title: &str| {
            if d.len() % 2 != 0 {
                d.push(0)
            }
            d[4] += 1;
            d.extend(word(
                WS_CHILD
                    | WS_VISIBLE
                    | if class == 0x80 {
                        WS_TABSTOP | BS_OWNERDRAW as u32
                    } else {
                        style
                    },
            ));
            d.extend(word(0));
            d.extend([x, y, w, h, id as u16, 0xffff, class]);
            d.extend(wide(title));
            d.push(0);
        };
    let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
    item(0x82,DESCRIPTION,14,12,298,29,0,tr(
        "识别在本机完成。启用后，截图中识别出的文字和 Chrome 网页文字将发往微软，可能产生 Azure 费用。截图不会上传。",
        "OCR stays on this PC. Enabling Microsoft sends recognized text and Chrome page text to Azure. Images stay local. Charges may apply."));
    item(
        0x82,
        KEY_LABEL,
        14,
        46,
        298,
        13,
        0,
        if saved {
            tr(
                "API Key 已保存 · 留空继续使用，输入新密钥可替换",
                "API key saved · Leave blank to keep it or enter a replacement",
            )
        } else {
            tr("Azure 翻译资源的 API Key", "Azure Translator API key")
        },
    );
    item(0x81, KEY, 21, 65, 284, 12, edit | ES_PASSWORD as u32, "");
    item(
        0x82,
        REGION_LABEL,
        14,
        88,
        298,
        13,
        0,
        tr(
            "区域代码 · 例如 eastus，Global 资源留空",
            "Region code · e.g. eastus. Leave blank for a global resource.",
        ),
    );
    item(0x81, REGION, 21, 107, 284, 12, edit, "");
    item(0x82,PRIVACY,14,130,298,25,0,tr("密钥保存在本机的 Windows 凭据管理器中。测试仅向微软发送“Hello”，不会保存更改。","Windows Credential Manager stores the key on this PC. Testing sends only “Hello” to Microsoft and does not save changes."));
    item(0x82, STATUS, 14, 159, 211, 34, 0, "");
    item(
        0x80,
        GUIDE,
        232,
        158,
        80,
        22,
        WS_TABSTOP,
        tr("配置教程", "Setup guide"),
    );
    item(
        0x80,
        TEST,
        14,
        196,
        67,
        22,
        WS_TABSTOP,
        tr("测试连接", "Test"),
    );
    if saved {
        item(
            0x80,
            DELETE,
            85,
            196,
            62,
            22,
            WS_TABSTOP,
            tr("删除密钥", "Delete key"),
        );
    }
    item(
        0x80,
        IDCANCEL,
        156,
        196,
        55,
        22,
        WS_TABSTOP,
        tr("取消", "Cancel"),
    );
    item(
        0x80,
        IDOK,
        215,
        196,
        97,
        22,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        tr("保存并启用", "Save and enable"),
    );
    if d.len() % 2 != 0 {
        d.push(0)
    }
    d.chunks_exact(2)
        .map(|a| a[0] as u32 | ((a[1] as u32) << 16))
        .collect()
}

unsafe fn input(hw: HWND, id: i32) -> String {
    let mut buf = [0u16; 516];
    let n = GetDlgItemTextW(hw, id, buf.as_mut_ptr(), buf.len() as i32);
    let value = String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned();
    for w in &mut buf {
        std::ptr::write_volatile(w, 0);
    }
    value
}
unsafe fn status(hw: HWND, s: &str) {
    set_status(hw, s, false)
}
unsafe fn error_status(hw: HWND, s: &str) {
    set_status(hw, s, true)
}
unsafe fn set_status(hw: HWND, s: &str, error: bool) {
    let state = GetWindowLongPtrW(hw, GWLP_USERDATA) as *mut State;
    if !state.is_null() {
        (*state).status_error = error;
    }
    SetDlgItemTextW(hw, STATUS, wide(s).as_ptr());
}
unsafe fn busy(hw: HWND, active: bool) {
    for id in [KEY, REGION, TEST, DELETE, IDOK] {
        let child = GetDlgItem(hw, id);
        if !child.is_null() {
            EnableWindow(child, (!active) as i32);
        }
    }
}
#[cfg(test)]
unsafe fn sample_dialog(hw: HWND, theme: usize, zh: bool, sample: &str) {
    let lang = if zh { "zh" } else { "en" };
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
                std::path::PathBuf::from(dir).join(format!("azure-{theme}-{lang}-{sample}.bmp")),
                im.bmp(),
            );
        }
    }
}

unsafe extern "system" fn dialog(hw: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_INITDIALOG {
        crate::style_dialog(hw, (*(l as *const State)).theme);
        SetWindowLongPtrW(hw, GWLP_USERDATA, l);
        // The owner-drawn buttons already use supersampled labels. Apply the
        // native edit font to both inputs and all single- and multi-line notices.
        let mut size = RECT {
            left: 0,
            top: 0,
            right: 1,
            bottom: 6,
        };
        MapDialogRect(hw, &mut size);
        let dc = GetDC(hw);
        let face = crate::fonts::label_face(dc, false, false);
        let font = crate::bitmap::create_type(size.bottom, face, CLEARTYPE_NATURAL_QUALITY);
        ReleaseDC(hw, dc);
        (*(l as *mut State)).control_font = font;
        if !font.is_null() {
            for id in NATIVE_TEXT {
                SendDlgItemMessageW(hw, id, WM_SETFONT, font as usize, 0);
            }
        }
        let st = &*(l as *const State);
        SendMessageW(hw, DM_SETDEFID, IDOK as usize, 0);
        SendDlgItemMessageW(hw, KEY, EM_SETLIMITTEXT, 513, 0);
        SendDlgItemMessageW(hw, REGION, EM_SETLIMITTEXT, 65, 0);
        if let Some((_, region)) = &st.saved {
            SetDlgItemTextW(hw, REGION, wide(region).as_ptr());
        }
        #[cfg(test)]
        if st.check {
            ShowWindow(hw, SW_SHOW);
            SetTimer(hw, 97, 180, None);
        }
        return 1;
    }
    let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return 0;
    }
    let zh = (*ptr).zh;
    let p = &crate::ui::palette::PALETTES[(*ptr).theme];
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_PAINT {
        // Leave editing, masking and caret placement to the native controls.
        let mut ps = std::mem::zeroed();
        let dc = BeginPaint(hw, &mut ps);
        crate::bitmap::fill(dc, ps.rcPaint, p.paper);
        let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
        for (id, top) in [(KEY, 60), (REGION, 102)] {
            let mut r = crate::bitmap::rect(14, top, 298, 20);
            MapDialogRect(hw, &mut r);
            let edge = if focus == GetDlgItem(hw, id) {
                p.focus
            } else {
                p.border
            };
            crate::theme::round(dc, r, (r.bottom - r.top) * 3 / 20, p.surface, edge);
        }
        EndPaint(hw, &ps);
        return 1;
    }
    if matches!(msg, WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT) {
        let dc = w as HDC;
        let bg = if msg == WM_CTLCOLOREDIT {
            p.surface
        } else {
            p.paper
        };
        SetTextColor(
            dc,
            if msg == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) == STATUS {
                if (*ptr).status_error {
                    p.alert
                } else {
                    p.choice
                }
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
        let primary = id == IDOK;
        let disabled = d.itemState & ODS_DISABLED != 0;
        let down = d.itemState & ODS_SELECTED != 0;
        let bg = if disabled {
            p.soft
        } else if primary {
            if down {
                p.mainhover
            } else {
                p.main
            }
        } else if down {
            p.hover
        } else {
            p.surface
        };
        let ink = if disabled {
            p.muted
        } else if primary {
            p.primary_text
        } else if id == DELETE {
            p.alert
        } else {
            p.choice
        };
        let edge = if d.itemState & ODS_FOCUS != 0 {
            p.focus
        } else if primary {
            bg
        } else {
            p.border
        };
        let r = d.rcItem;
        let px = (r.bottom - r.top) / 3;
        crate::bitmap::fill(d.hDC, r, p.paper);
        crate::theme::round(d.hDC, r, px / 2, bg, edge);
        let caption = input(hw, id);
        crate::theme::desktop_line(
            d.hDC,
            r,
            &caption,
            px,
            ink,
            crate::fonts::label_face(d.hDC, caption.is_ascii(), true),
            DT_CENTER,
            0.,
        );
        return 1;
    }
    let tr = |a, b| t(zh, a, b);
    #[cfg(test)]
    if msg == WM_TIMER && w == 97 && (*ptr).check {
        KillTimer(hw, 97);
        let font = (*ptr).control_font;
        let mut lf: LOGFONTW = std::mem::zeroed();
        if input(hw, GUIDE) != tr("配置教程", "Setup guide")
            || font.is_null()
            || GetObjectW(
                font,
                std::mem::size_of::<LOGFONTW>() as i32,
                (&mut lf as *mut LOGFONTW).cast(),
            ) == 0
            || lf.lfQuality as u32 != CLEARTYPE_NATURAL_QUALITY
            || !NATIVE_TEXT
                .iter()
                .all(|&id| SendDlgItemMessageW(hw, id, WM_GETFONT, 0, 0) == font as isize)
        {
            EndDialog(hw, 8);
            return 1;
        }
        let masked = GetWindowLongW(GetDlgItem(hw, KEY), GWL_STYLE) & ES_PASSWORD != 0;
        if (*ptr).saved.is_none() {
            SendMessageW(hw, WM_COMMAND, IDOK as usize, 0);
            if !masked || input(hw, STATUS).is_empty() || !(*ptr).status_error {
                EndDialog(hw, 8);
                return 1;
            }
            sample_dialog(hw, (*ptr).theme, zh, "validation");
            SetDlgItemTextW(hw, KEY, wide("synthetic-test-value").as_ptr());
            SetDlgItemTextW(hw, REGION, wide("EastUS").as_ptr());
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(hw, REGION));
            sample_dialog(hw, (*ptr).theme, zh, "entry");
            SendMessageW(hw, WM_COMMAND, IDOK as usize, 0);
            if matches!((*ptr).choice, Choice::Cancel) {
                EndDialog(hw, 8);
            }
            return 1;
        }
        let valid = masked && input(hw, KEY).is_empty() && input(hw, REGION) == "eastus";
        sample_dialog(hw, (*ptr).theme, zh, "saved");
        EndDialog(hw, if valid { 7 } else { 8 });
        return 1;
    }
    if msg == WM_TIMER && w == POLL {
        let res = match (*ptr).pending.as_ref().map(|r| r.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return 1,
            Some(Ok(v)) => v,
            _ => Err("Microsoft Translator unavailable.".into()),
        };
        KillTimer(hw, POLL);
        (*ptr).pending = None;
        busy(hw, false);
        match res {
            Ok(()) => status(
                hw,
                tr(
                    "连接成功。点击“保存并启用”后生效。",
                    "Connected. Select Save and enable to use Microsoft.",
                ),
            ),
            Err(e) => error_status(hw, &friendly(zh, &e)),
        }
        return 1;
    }
    if msg == WM_CLOSE {
        EndDialog(hw, 0);
        return 1;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    let id = (w & 0xffff) as i32;
    if matches!(id, KEY | REGION) && matches!((w >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) {
        InvalidateRect(hw, null_mut(), 0);
        return 0;
    }
    if id == GUIDE {
        if !open_guide(hw, zh) {
            error_status(
                hw,
                tr(
                    "无法打开教程，请检查默认浏览器和文件权限。",
                    "Check your default browser and file permissions.",
                ),
            );
        }
        return 1;
    }
    if id == IDCANCEL {
        EndDialog(hw, 0);
        return 1;
    }
    if (*ptr).pending.is_some() {
        return 0;
    }
    if matches!(id, KEY | REGION) && w >> 16 == EN_CHANGE as usize {
        status(hw, "");
        return 0;
    }
    if id == DELETE && (*ptr).saved.is_some() {
        if MessageBoxW(
            hw,
            wide(tr(
                "删除已保存的微软密钥，并改用本地离线翻译？",
                "Delete the saved key and switch to offline translation?",
            ))
            .as_ptr(),
            wide("Gloside").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
        {
            (*ptr).choice = Choice::Forget;
            EndDialog(hw, 1);
        }
        return 1;
    }
    if !matches!(id, TEST | IDOK) {
        return 0;
    }
    let mut key = input(hw, KEY);
    let region = input(hw, REGION).to_ascii_lowercase();
    if key.is_empty() {
        if let Some((old, _)) = &(*ptr).saved {
            key = old.clone();
        }
    }
    if let Err(e) = credentials::validate(&key, &region) {
        error_status(
            hw,
            if zh {
                "请检查 API Key 和区域代码。密钥不能为空，区域应使用英文代码。"
            } else {
                &e
            },
        );
        return 1;
    }
    if id == IDOK {
        (*ptr).choice = Choice::Save(key, region);
        EndDialog(hw, 1);
    } else {
        let (tx, rx) = mpsc::channel();
        if SetTimer(hw, POLL, 125, None) == 0 {
            error_status(hw, tr("无法启动测试", "Could not start test."));
            return 1;
        }
        (*ptr).pending = Some(rx);
        busy(hw, true);
        status(hw, tr("正在测试连接…", "Testing connection…"));
        let _ = std::thread::Builder::new().spawn(move || {
            let _ = tx.send(microsoft::test(&key, &region));
        });
    }
    1
}

pub(super) fn friendly(zh: bool, e: &str) -> String {
    if !zh || !e.starts_with("Microsoft Translator:") {
        return e.into();
    }
    if e.contains("key") || e.contains("401") || e.contains("403") {
        "请检查微软翻译的 API Key、区域和资源权限。"
    } else if e.contains("429") || e.contains("quota") || e.contains("limit") {
        "微软翻译配额或速率受限，请稍后重试。"
    } else if e.contains("connection") {
        "无法连接微软翻译，请检查网络后重试。"
    } else {
        "微软翻译未成功，请检查服务与配置。"
    }
    .into()
}

pub(super) unsafe fn open(owner: HWND, zh: bool, theme: usize, select: bool) -> Choice {
    let Ok(saved) = credentials::load() else {
        MessageBoxW(
            owner,
            wide(t(
                zh,
                "无法读取 Windows 凭据，请检查凭据管理器。",
                "Cannot read the saved key. Check Windows Credential Manager.",
            ))
            .as_ptr(),
            wide("Gloside").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
        return Choice::Cancel;
    };
    select_or_edit(select, saved, |saved| edit(owner, zh, theme, saved))
}

fn select_or_edit(
    select: bool,
    saved: Option<(String, String)>,
    editor: impl FnOnce(Option<(String, String)>) -> Choice,
) -> Choice {
    if select && saved.is_some() {
        return Choice::UseSaved;
    }
    editor(saved)
}

unsafe fn edit(owner: HWND, zh: bool, theme: usize, saved: Option<(String, String)>) -> Choice {
    let mut st = State {
        zh,
        theme,
        saved,
        control_font: null_mut(),
        choice: Choice::Cancel,
        pending: None,
        status_error: false,
        #[cfg(test)]
        check: false,
    };
    let code = run(owner, &mut st);
    if code == -1 {
        Choice::Failed
    } else {
        st.choice
    }
}

unsafe fn run(owner: HWND, st: &mut State) -> isize {
    let d = template(st.zh, st.saved.is_some());
    let code = DialogBoxIndirectParamW(
        GetModuleHandleW(null_mut()),
        d.as_ptr().cast(),
        owner,
        Some(dialog),
        st as *mut _ as isize,
    );
    // Native child controls borrow this font until the modal dialog returns.
    if !st.control_font.is_null() {
        DeleteObject(st.control_font);
        st.control_font = null_mut();
    }
    code
}

impl App {
    pub(super) unsafe fn configure(&mut self, choice: Choice) -> bool {
        let zh = self.cfg.zh();
        let tr = |a, b| t(zh, a, b);
        let prev = self.cfg.microsoft;
        let enabled = matches!(choice, Choice::Save(..) | Choice::UseSaved);
        if matches!(choice, Choice::Cancel) {
            return false;
        }
        if matches!(choice, Choice::Failed) {
            self.notice = tr("无法打开密钥设置", "Could not open key settings").into();
            redraw(self.main);
            return false;
        }
        if matches!(choice, Choice::UseSaved) {
            if prev {
                return true;
            }
        } else {
            self.service.set_microsoft(false);
        }
        let result = match choice {
            Choice::UseSaved => Ok(()),
            Choice::Save(key, region) => credentials::save(&key, &region),
            Choice::Forget => credentials::delete(),
            _ => return false,
        };
        let applied = if result.is_err() {
            self.service.set_microsoft(prev);
            self.notice = tr(
                "无法更新 Windows 凭据，请检查系统设置。",
                "Could not update Windows Credential Manager.",
            )
            .into();
            false
        } else {
            self.cfg.microsoft = enabled;
            if !self.cfg.save() {
                self.cfg.microsoft = false;
                self.notice = tr(
                    "无法保存偏好，本次保持离线。",
                    "Preferences not saved. Offline for this session.",
                )
                .into();
                false
            } else {
                if enabled {
                    self.service.set_microsoft(true);
                }
                self.notice.clear();
                true
            }
        };
        self.buttons.clear();
        self.focus = if self.cfg.microsoft { 67 } else { 66 };
        redraw(self.main);
        applied && enabled
    }
}

#[cfg(test)]
#[test]
fn local_guides_are_bilingual_and_self_contained() {
    let dir = std::env::var_os("GLOSIDE_SAMPLE_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("gloside-guide-{}", std::process::id()))
        });
    for (zh, label) in [(true, "保存并启用"), (false, "Save and enable")] {
        let page = std::fs::read_to_string(write_guide(&dir, zh).unwrap()).unwrap();
        assert!(page.contains(label) && page.contains("F0") && page.contains("eastus"));
        assert!(page.contains(r#"href="https://portal.azure.com/""#));
        assert_eq!(
            page.matches("data:image/png;base64,iVBOR").count(),
            if zh { 10 } else { 11 }
        );
        assert!(page.contains("img-src data:"));
        assert!(!page.contains("](") && !page.contains("<script"));
    }
}

fn write_guide(home: &std::path::Path, zh: bool) -> std::io::Result<std::path::PathBuf> {
    let (name, page) = if zh {
        (
            "microsoft-translator.zh-CN.html",
            include_str!(concat!(env!("OUT_DIR"), "/microsoft-translator.zh-CN.html")),
        )
    } else {
        (
            "microsoft-translator.html",
            include_str!(concat!(env!("OUT_DIR"), "/microsoft-translator.html")),
        )
    };
    let dir = home.join("help");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, page)?;
    std::path::absolute(path)
}

unsafe fn open_guide(hw: HWND, zh: bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let Ok(path) = write_guide(&crate::engine::home(), zh) else {
        return false;
    };
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    (ShellExecuteW(
        hw,
        windows_sys::core::w!("open"),
        file.as_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        SW_SHOWNORMAL,
    ) as isize)
        > 32
}

#[test]
fn switching_back_reuses_credentials_and_only_explicit_edit_opens_dialog() {
    for region in ["", "eastus"] {
        let saved = Some(("synthetic".to_string(), region.to_string()));
        let result = select_or_edit(true, saved.clone(), |_| panic!("unexpected key prompt"));
        assert!(matches!(result, Choice::UseSaved));
        let result = select_or_edit(false, saved.clone(), |entry| {
            assert_eq!(entry, saved);
            Choice::Cancel
        });
        assert!(matches!(result, Choice::Cancel));
    }
    assert!(matches!(
        select_or_edit(true, None, |entry| {
            assert!(entry.is_none());
            Choice::Cancel
        }),
        Choice::Cancel
    ));
}

#[cfg(test)]
#[test]
fn opens_masked_native_dialog_without_loading_real_credentials() {
    let _fonts = crate::fonts::PrivateFonts::load();
    for (zh, theme) in [
        (false, 0),
        (false, 1),
        (true, 2),
        (true, 0),
        (true, 1),
        (false, 2),
    ] {
        let mut st = State {
            zh,
            theme,
            control_font: null_mut(),
            saved: Some(("fake".into(), "eastus".into())),
            choice: Choice::Cancel,
            pending: None,
            status_error: false,
            check: true,
        };
        let rc = unsafe { run(null_mut(), &mut st) };
        assert!(st.control_font.is_null());
        assert_eq!(rc, 7);
        st.saved = None;
        let rc = unsafe { run(null_mut(), &mut st) };
        assert!(st.control_font.is_null());
        assert_eq!(rc, 1);
        assert!(
            matches!(st.choice,Choice::Save(key,region) if key=="synthetic-test-value" && region=="eastus")
        );
    }
}
