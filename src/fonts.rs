//! The original TTFs ship beside the executable. Private registration never
//! installs them in Windows or changes font selection in other processes.
use crate::bitmap::{installed, typeface, Typeface};
use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null, sync::OnceLock};
use windows_sys::Win32::Graphics::Gdi::*;

pub const HARMONY: &str = "HarmonyOS Sans SC";
pub const LICENSE: &str = include_str!("../THIRD_PARTY/HarmonyOS-Sans/LICENSE.txt");

pub struct PrivateFonts(Vec<Vec<u16>>);
impl PrivateFonts {
    pub fn load() -> Self {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| Self::from_dir(&p.join("fonts"))))
            .unwrap_or(Self(Vec::new()))
    }
    fn from_dir(dir: &Path) -> Self {
        let mut fonts = Self(Vec::new());
        if !dir.join("LICENSE.txt").is_file() {
            return fonts;
        }
        for filename in [
            "HarmonyOS_Sans_SC_Regular.ttf",
            "HarmonyOS_Sans_SC_Bold.ttf",
        ] {
            let path = dir.join(filename);
            let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            if unsafe { AddFontResourceExW(name.as_ptr(), FR_PRIVATE, null()) } == 0 {
                // Don't mix a partial package with a system installation.
                return Self(Vec::new());
            }
            fonts.0.push(name);
        }
        fonts
    }
}
impl Drop for PrivateFonts {
    fn drop(&mut self) {
        for name in &self.0 {
            unsafe {
                RemoveFontResourceExW(name.as_ptr(), FR_PRIVATE, null());
            }
        }
    }
}

pub struct Families {
    pub harmony: bool,
    pub semibold: &'static str,
    pub display: &'static str,
    pub serif: &'static str,
    pub medium: &'static str,
    pub latin_serif: &'static str,
}
pub unsafe fn families(dc: HDC) -> &'static Families {
    static FONTS: OnceLock<Families> = OnceLock::new();
    FONTS.get_or_init(|| {
        let choose = |name: &'static str, fallback: &'static str| {
            if installed(dc, name) {
                name
            } else {
                fallback
            }
        };
        let serif = choose("Noto Serif SC", choose("SimSun", "Microsoft YaHei UI"));
        Families {
            harmony: installed(dc, HARMONY),
            semibold: choose("Segoe UI Variable Text Semibold", "Segoe UI Semibold"),
            display: choose("Segoe UI Variable Display", "Segoe UI"),
            serif,
            medium: choose("Noto Serif SC Medium", serif),
            latin_serif: choose("Georgia", "Times New Roman"),
        }
    })
}
pub unsafe fn label_face(dc: HDC, latin: bool, strong: bool) -> Typeface {
    let f = families(dc);
    if latin && strong {
        Typeface {
            name: f.semibold,
            weight: 600,
        }
    } else if !latin && f.harmony {
        Typeface {
            name: HARMONY,
            weight: if strong { 700 } else { 400 },
        }
    } else {
        typeface(dc, latin, strong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_package_uses_installed_fonts() {
        assert!(
            PrivateFonts::from_dir(&std::env::temp_dir().join("gloside-absent-font-test"))
                .0
                .is_empty()
        );
    }
    #[test]
    fn bundled_faces() {
        let Some(dir) = std::env::var_os("GLOSIDE_TEST_FONTS") else {
            return;
        };
        let fonts = PrivateFonts::from_dir(Path::new(&dir));
        assert_eq!(fonts.0.len(), 2);
        unsafe {
            let image = crate::bitmap::Image::new(100, 100).unwrap();
            assert!(installed(image.dc, HARMONY));
            for strong in [false, true] {
                let face = label_face(image.dc, false, strong);
                let font = crate::bitmap::select_type(image.dc, 32, face);
                let mut metrics = std::mem::zeroed();
                assert_ne!(GetTextMetricsW(image.dc, &mut metrics), 0);
                assert_eq!(metrics.tmWeight, face.weight);
                // Confirm Windows picked the bundled file over any machine-wide
                // installation with the same family and weight.
                let suffix = if strong { "Bold" } else { "Regular" };
                let expected =
                    std::fs::read(Path::new(&dir).join(format!("HarmonyOS_Sans_SC_{suffix}.ttf")))
                        .unwrap();
                let mut actual = vec![0u8; expected.len()];
                let len = GetFontData(
                    image.dc,
                    0,
                    0,
                    actual.as_mut_ptr().cast(),
                    actual.len() as u32,
                );
                assert_eq!(len as usize, expected.len());
                assert!(actual == expected, "Unexpected font selected: {suffix}");
                crate::bitmap::unfont(image.dc, font);
            }
        }
    }
}
