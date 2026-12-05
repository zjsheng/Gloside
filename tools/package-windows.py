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
URL = "https://developer.huawei.com/images/download/general/HarmonyOS-Sans.zip"
ARCHIVE_SHA256 = "fb02c86e358cd9aad8d4dfa957ee502381e7ee2e94499a9133add4324b6ce69a"
SOURCE = "HarmonyOS Sans/HarmonyOS_Sans_SC/"
FILES = {
    "HarmonyOS_Sans_SC_Regular.ttf": "297b088424be212207df2ce8b98e335468b782aa6b96832af0b8b773d711e2b1",
    "HarmonyOS_Sans_SC_Bold.ttf": "43a424b85e47fb53a17b3b32026a71801f86f8e022ca6798d186b47d39fa5f01",
    "LICENSE.txt": "b2ffec0e6269ee41c3b5fc0345ab37600b46d66ebea6c9c58ff37f517bdfa164",
}
PROGRAMS = ("gloside.exe", "gloside-ocr.exe")
REDIST_URL = "https://aka.ms/vs/18/release/14.50.35719/VC_redist.x64.exe"
REDIST_SHA256 = "8995548dfffcde7c49987029c764355612ba6850ee09a7b6f0fddc85bdc5c280"
REDIST_SIZE = 18_558_944


def verify(path, expected):
    with path.open("rb") as src:
        digest = hashlib.file_digest(src, "sha256").hexdigest()
    if digest != expected:
        raise ValueError(f"SHA-256 mismatch for {path.name}. Review upstream changes before packaging.")


def stage_fonts(directory, archive):
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp)
        if archive is None:
            archive = stage / "HarmonyOS-Sans.zip"
            with urllib.request.urlopen(URL, timeout=90) as response, archive.open("wb") as dst:
                shutil.copyfileobj(response, dst)
        verify(archive, ARCHIVE_SHA256)
        with zipfile.ZipFile(archive) as source:
            for name, expected in FILES.items():
                target = stage / name
                target.write_bytes(source.read(SOURCE + name))
                verify(target, expected)
        # The upstream license is NUL-padded. Distribute the original and
        # verify that the readable copy embedded in the UI has the same text.
        notice = ROOT / "THIRD_PARTY/HarmonyOS-Sans/LICENSE.txt"
        original = (stage / "LICENSE.txt").read_text(encoding="utf-8").rstrip("\0")
        if original.split() != notice.read_text(encoding="utf-8").split():
            raise ValueError("Embedded font notice differs from the official agreement")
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
                 "THIRD_PARTY/HarmonyOS-Sans/LICENSE.txt", "THIRD_PARTY/term-center/NOTICES.txt",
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


def checked_redist(supplied, stage):
    if supplied is None:
        supplied = stage / "vc_redist.x64.exe"
        with urllib.request.urlopen(REDIST_URL, timeout=90) as response:
            data = response.read(REDIST_SIZE + 1)
        if len(data) != REDIST_SIZE:
            raise ValueError("Unexpected size for the Microsoft Visual C++ installer")
        supplied.write_bytes(data)
    verify(supplied, REDIST_SHA256)
    return supplied.resolve()


def package_installer(entries, version, dist, iscc, redist):
    # Inno Setup takes a numeric PE version even for a pre-release app version.
    file_version = version.split("-", 1)[0].split("+", 1)[0] + ".0"
    output = dist / f"Gloside-{version}-windows-x64-setup.exe"
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        stage = Path(tmp)
        redist = checked_redist(redist, stage)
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
                f"/DRedistPath={redist}",
                f"/DRedistSHA256={REDIST_SHA256}",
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
    parser.add_argument("--archive", type=Path, help="Use the original Huawei ZIP offline")
    parser.add_argument("--fonts-only", action="store_true", help="Only prepare the fonts directory")
    parser.add_argument("--installer", action="store_true", help="Also build the Windows setup EXE with Inno Setup")
    parser.add_argument("--iscc", type=Path, help="Use this Inno Setup ISCC.exe")
    parser.add_argument("--redist", type=Path, help="Use the pinned Microsoft x64 runtime installer offline")
    args = parser.parse_args()
    if args.installer and args.fonts_only:
        parser.error("--installer and --fonts-only are mutually exclusive")
    if not args.installer and (args.iscc or args.redist):
        parser.error("--iscc and --redist require --installer")
    iscc = None
    if args.installer:
        iscc = args.iscc or find_iscc()
        if iscc is None or not iscc.is_file():
            parser.error("Inno Setup compiler not found. Install Inno Setup 6.7+ or supply --iscc.")
    if not args.fonts_only:
        for exe in PROGRAMS:
            if not (args.bin_dir / exe).is_file():
                parser.error(f"Missing {exe}. Run cargo build --locked --release --bins first.")
    stage_fonts(args.bin_dir / "fonts", args.archive)
    print("Verified HarmonyOS Sans SC and its license in", args.bin_dir / "fonts")
    if not args.fonts_only:
        version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
        dist = ROOT / "target/dist"
        dist.mkdir(parents=True, exist_ok=True)
        entries = release_entries(args.bin_dir)
        print("Created", package_zip(entries, version, dist))
        if iscc is not None:
            print("Created", package_installer(entries, version, dist, iscc, args.redist))
