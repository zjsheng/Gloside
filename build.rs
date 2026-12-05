use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    build_guide("zh-CN", "microsoft-translator.zh-CN");
    build_guide("en", "microsoft-translator");
    println!("cargo:rerun-if-changed=assets/gloside.ico");
    println!("cargo:rerun-if-changed=assets/gloside.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        build_windows_resources();
    }
}

fn build_windows_resources() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    fs::write(
        out.join("gloside-version.h"),
        format!(
            "#define GLOSIDE_VERSION_NUM {major},{minor},{patch},0\n\
             #define GLOSIDE_VERSION_TEXT {version:?}\n"
        ),
    )
    .expect("write Windows version definitions");

    // A regular Cargo shell may have the Windows SDK without rc.exe on PATH.
    let mut candidates = vec![PathBuf::from("rc.exe")];
    if let Some(base) = env::var_os("ProgramFiles(x86)") {
        let bin = PathBuf::from(base).join("Windows Kits/10/bin");
        if let Ok(entries) = fs::read_dir(bin) {
            let arch = match env::consts::ARCH {
                "aarch64" => "arm64",
                "x86" => "x86",
                _ => "x64",
            };
            let mut kits: Vec<_> = entries
                .flatten()
                .map(|d| d.path().join(arch).join("rc.exe"))
                .filter(|p| p.is_file())
                .collect();
            kits.sort();
            candidates.extend(kits.into_iter().rev());
        }
    }
    for (binary, define) in [("gloside", "GLOSIDE_APP"), ("gloside-ocr", "GLOSIDE_OCR_WORKER")] {
        let resource = out.join(format!("{binary}.res"));
        let status = candidates
            .iter()
            .find_map(|rc| {
                Command::new(rc)
                    .args(["/nologo", "/d", define, "/I"])
                    .arg(&out)
                    .arg("/fo")
                    .arg(&resource)
                    .arg("assets/gloside.rc")
                    .status()
                    .ok()
            })
            .expect("Windows SDK resource compiler (rc.exe) is required");
        assert!(status.success(), "Failed to compile resources for {binary}");
        println!("cargo:rustc-link-arg-bin={binary}={}", resource.display());
    }
}

// Inline PNGs so a guide still works when opened offline or copied elsewhere.
fn encode_png(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let bits = u32::from_be_bytes([
            0,
            part[0],
            *part.get(1).unwrap_or(&0),
            *part.get(2).unwrap_or(&0),
        ]);
        for i in 0..4 {
            out.push(if i > part.len() {
                '='
            } else {
                ABC[((bits >> (18 - i * 6)) & 63) as usize] as char
            });
        }
    }
    out
}

fn build_guide(lang: &str, file: &str) {
    let path = format!("docs/{file}.md");
    println!("cargo:rerun-if-changed={path}");
    println!("cargo:rerun-if-changed=docs/guide.css");
    let source = fs::read_to_string(path).unwrap();
    let css = include_str!("docs/guide.css");
    let mut page = format!(
        r#"<!doctype html><html lang="{lang}"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:">
<title>Gloside · Microsoft Translator</title><style>{css}</style><main><header>Gloside</header>"#
    );
    for line in source.lines().filter(|l| !l.trim().is_empty()) {
        let (tag, text) = if let Some(title) = line.strip_prefix("# ") {
            ("h1", title)
        } else if let Some(title) = line.strip_prefix("## ") {
            ("h2", title)
        } else {
            ("p", line)
        };
        let escaped = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        if let Some(image) = escaped.strip_prefix("![").and_then(|s| s.strip_suffix(')')) {
            let (alt, name) = image
                .split_once("](translator/")
                .expect("expected guide image");
            assert!(name.ends_with(".png") && !name.contains(['/', '\\']));
            let path = format!("docs/translator/{name}");
            println!("cargo:rerun-if-changed={path}");
            let png = encode_png(&fs::read(path).unwrap());
            page.push_str(&format!(r#"<figure><img alt="{alt}" src="data:image/png;base64,{png}"><figcaption>{alt}</figcaption></figure>"#));
            continue;
        }
        let mut rest = escaped.as_str();
        page.push_str(&format!("<{tag}>"));
        while let Some((before, link)) = rest.split_once('[') {
            let (label, target) = link.split_once("](").expect("expected Markdown link");
            let (url, after) = target.split_once(')').expect("missing closing parenthesis");
            assert!(url.starts_with("https://"));
            page.push_str(&format!(
                r#"{before}<a href="{url}" rel="noreferrer">{label}</a>"#
            ));
            rest = after;
        }
        page.push_str(&format!("{rest}</{tag}>\n"));
    }
    page.push_str("</main></html>");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dir.join(format!("{file}.html")), page).unwrap();
}
