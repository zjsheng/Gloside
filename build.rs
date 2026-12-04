// Embed the same mark in Explorer and shortcuts. A regular cargo shell
// may have the Windows SDK installed without rc.exe on PATH.
use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/gloside.ico");
    println!("cargo:rerun-if-changed=assets/gloside.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("gloside.res");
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
    for rc in candidates {
        if let Ok(status) = Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&out)
            .arg("assets/gloside.rc")
            .status()
        {
            assert!(status.success(), "Failed to compile Gloside icon");
            println!("cargo:rustc-link-arg-bin=gloside={}", out.display());
            return;
        }
    }
    println!("cargo:warning=Windows SDK rc.exe unavailable. Explorer icon omitted.");
}
