"""Build the Gloside Windows ZIP and optional x64 setup EXE. Python 3.11+."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import urllib.request
import zipfile


ROOT = Path(__file__).resolve().parents[1]
FONT_URL = (
    "https://raw.githubusercontent.com/notofonts/noto-cjk/"
    "523d033d6cb47f4a80c58a35753646f5c3608a78/Sans/SubsetOTF/SC/"
)
FONT_LICENSE = "THIRD_PARTY/Noto-Sans-SC/LICENSE.txt"
FILES = {
    "NotoSansSC-Regular.otf": "faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9",
    "NotoSansSC-Bold.otf": "c6cb5a93abaa9edc8ee7463b7ebb7f42d618d40e6ed2f7a5371c97b0b64767c0",
    "LICENSE.txt": "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2",
}
PROGRAMS = ("gloside.exe", "gloside-ocr.exe")


def verify(path, expected):
    with path.open("rb") as src:
        digest = hashlib.file_digest(src, "sha256").hexdigest()
    if digest != expected:
        raise ValueError(f"SHA-256 mismatch for {path.name}. Review upstream changes before packaging.")


def stage_fonts(directory, source):
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp)
        for name, expected in FILES.items():
            target = stage / name
            if name == "LICENSE.txt":
                shutil.copyfile(ROOT / FONT_LICENSE, target)
            elif source is not None:
                shutil.copyfile(source / name, target)
            else:
                with urllib.request.urlopen(FONT_URL + name, timeout=90) as response, target.open("wb") as dst:
                    shutil.copyfileobj(response, dst)
            verify(target, expected)
        for name in FILES:
            path = directory / name
            if not path.exists() or path.read_bytes() != (stage / name).read_bytes():
                (stage / name).replace(path)


def release_entries(binaries):
    # Only these files may enter a release. Keep settings, models, development
    # screenshots, local logs and any unrelated files out of the archive.
    entries = {name: binaries / name for name in PROGRAMS}
    entries.update({f"fonts/{name}": binaries / "fonts" / name for name in FILES})
    for name in ("LICENSE", "README.md", "README.zh-CN.md", "docs/engine.md", "tools/install-local.py",
                 "docs/privacy.md", "docs/privacy.zh-CN.md",
                 "docs/code-signing.md", "docs/code-signing.zh-CN.md",
                 FONT_LICENSE, "THIRD_PARTY/term-center/NOTICES.txt",
                 "THIRD_PARTY/model-setup/NOTICES.txt",
                 "assets/terms/README.md", "assets/terms/gloside-template.csv"):
        entries[name] = ROOT / name
    return entries


def package_zip(entries, version, dist):
    output = dist / f"Gloside-{version}-windows-x64.zip"
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        candidate = Path(tmp) / output.name
        with zipfile.ZipFile(candidate, "w", compression=zipfile.ZIP_DEFLATED) as z:
            for name, path in entries.items():
                z.write(path, name)
        with zipfile.ZipFile(candidate) as z:
            if z.testzip() or set(z.namelist()) != set(entries):
                raise ValueError("ZIP integrity check failed")
            for name, expected in FILES.items():
                if hashlib.sha256(z.read(f"fonts/{name}")).hexdigest() != expected:
                    raise ValueError(f"Packaged {name} failed verification")
        candidate.replace(output)
    return output


def find_iscc():
    found = shutil.which("ISCC.exe")
    if found:
        return Path(found)
    for base in (os.getenv("ProgramFiles(x86)"), os.getenv("ProgramFiles")):
        if not base:
            continue
        for folder in ("Inno Setup 7", "Inno Setup 6"):
            path = Path(base) / folder / "ISCC.exe"
            if path.is_file():
                return path
    return None


def package_installer(entries, version, dist, iscc):
    # Inno Setup takes a numeric PE version even for a pre-release app version.
    file_version = version.split("-", 1)[0].split("+", 1)[0] + ".0"
    output = dist / f"Gloside-{version}-windows-x64-setup.exe"
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        stage = Path(tmp)
        file_list = stage / "files.iss"
        lines = []
        installer_entries = dict(entries)
        installer_entries["THIRD_PARTY/inno-setup/LICENSE.txt"] = ROOT / "THIRD_PARTY/inno-setup/LICENSE.txt"
        for name, source in installer_entries.items():
            relative = Path(name)
            target = "{app}" if relative.parent == Path(".") else f"{{app}}\\{relative.parent}"
            lines.append(f'Source: "{source.resolve()}"; DestDir: "{target}"; Flags: ignoreversion')
        file_list.write_text("\n".join(lines) + "\n", encoding="utf-8")
        subprocess.run(
            [
                str(iscc.resolve()),
                f"/O{stage}",
                f"/DAppVersion={version}",
                f"/DAppFileVersion={file_version}",
                f"/DFilesInclude={file_list}",
                str(ROOT / "tools/gloside-windows.iss"),
            ],
            check=True,
        )
        candidate = stage / output.name
        with candidate.open("rb") as file:
            if file.read(2) != b"MZ":
                raise ValueError("Inno Setup did not produce a Windows executable")
        candidate.replace(output)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/release")
    parser.add_argument("--font-dir", type=Path, help="Use the verified Noto Sans SC OTF files from this directory")
    parser.add_argument("--fonts-only", action="store_true", help="Only prepare the fonts directory")
    parser.add_argument("--installer", action="store_true", help="Also build the Windows setup EXE with Inno Setup")
    parser.add_argument("--iscc", type=Path, help="Use this Inno Setup ISCC.exe")
    args = parser.parse_args()
    if args.installer and args.fonts_only:
        parser.error("--installer and --fonts-only are mutually exclusive")
    if args.iscc and not args.installer:
        parser.error("--iscc requires --installer")
    iscc = None
    if args.installer:
        iscc = args.iscc or find_iscc()
        if iscc is None or not iscc.is_file():
            parser.error("Inno Setup compiler not found. Install Inno Setup 6.7+ or supply --iscc.")
    if not args.fonts_only:
        for exe in PROGRAMS:
            if not (args.bin_dir / exe).is_file():
                parser.error(f"Missing {exe}. Run cargo build --locked --release --bins first.")
    stage_fonts(args.bin_dir / "fonts", args.font_dir)
    print("Verified Noto Sans SC and its license in", args.bin_dir / "fonts")
    if not args.fonts_only:
        version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
        dist = ROOT / "target/dist"
        dist.mkdir(parents=True, exist_ok=True)
        entries = release_entries(args.bin_dir)
        print("Created", package_zip(entries, version, dist))
        if iscc is not None:
            print("Created", package_installer(entries, version, dist, iscc))
