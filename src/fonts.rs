//! The original font files ship beside the executable. Private registration never
//! installs them in Windows or changes font selection in other processes.
use crate::bitmap::{installed, typeface, Typeface};
use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null, sync::OnceLock};
use windows_sys::Win32::Graphics::Gdi::*;

pub const NOTO_SANS: &str = "Noto Sans SC";
pub const LICENSE: &str = include_str!("../THIRD_PARTY/Noto-Sans-SC/LICENSE.txt");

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
        for filename in ["NotoSansSC-Regular.otf", "NotoSansSC-Bold.otf"] {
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
    pub noto_sans: bool,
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
            noto_sans: installed(dc, NOTO_SANS),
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
    } else if !latin && f.noto_sans {
        Typeface {
            name: NOTO_SANS,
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
            assert!(installed(image.dc, NOTO_SANS));
            for strong in [false, true] {
                let face = label_face(image.dc, false, strong);
                assert_eq!(face.name, NOTO_SANS);
                let font = crate::bitmap::select_type(image.dc, 32, face);
                let mut metrics = std::mem::zeroed();
                assert_ne!(GetTextMetricsW(image.dc, &mut metrics), 0);
                assert_eq!(metrics.tmWeight, face.weight);
                // Check the selected outlines and character mapping. Windows
                // can return the same tables in a different SFNT container.
                let suffix = if strong { "Bold" } else { "Regular" };
                let expected =
                    std::fs::read(Path::new(&dir).join(format!("NotoSansSC-{suffix}.otf")))
                        .unwrap();
                let count = u16::from_be_bytes(expected[4..6].try_into().unwrap()) as usize;
                for tag in [*b"CFF ", *b"cmap"] {
                    let record = expected[12..12 + count * 16]
                        .chunks_exact(16)
                        .find(|record| record[..4] == tag)
                        .expect("missing OpenType table");
                    let offset = u32::from_be_bytes(record[8..12].try_into().unwrap()) as usize;
                    let size = u32::from_be_bytes(record[12..16].try_into().unwrap());
                    let mut actual = vec![0u8; size as usize];
                    let len = GetFontData(
                        image.dc,
                        u32::from_le_bytes(tag),
                        0,
                        actual.as_mut_ptr().cast(),
                        size,
                    );
                    assert_eq!(len, size);
                    assert!(
                        actual == expected[offset..offset + size as usize],
                        "Unexpected font table {:?} for {suffix}",
                        tag
                    );
                }
                crate::bitmap::unfont(image.dc, font);
            }
        }
    }
}
