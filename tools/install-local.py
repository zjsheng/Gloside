"""Stage pinned artifacts for a local Windows x64 developer build. No network I/O."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
import zipfile

import yaml

MODEL = "Hy-MT2-1.8B-Q4_K_M.gguf"
MODELS = {
    "small_det/inference.onnx": "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
    "small_rec/inference.onnx": "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
    "small_rec/inference.yml": "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1",
    MODEL: "dc5f44fcf1fa496ee7ad725982c0c8c553a4de00259b53af84c4b89fb0c06699",
}
LLAMA = "71b68fe81739eea23b990c4a83661e83a346f9e2fbc5aa03551632fc51a0ae71"
ORT_FILES = {
    "LICENSE": "c250d6278f0b47a6439fb7592b08b58a55eb9f535aa49a1db63211c3f982b674",
    "Privacy.md": "bfb7712b075f3f07e3ebee5dc2a296d1de32dbf71ad28663f73d1538cb6c3b08",
    "ThirdPartyNotices.txt": "fb0af774b4d7cffc5b9d046f2aaeade2f37df2f80abf8033c95dfffcc77a8866",
    "capi/DirectML.dll": "9f7d19ab3bec5488bbcd572942c202c8ad2cd23d4f6ecf00000a2200e574b6c9",
    "capi/onnxruntime.dll": "3345de4dc2bb7a71ed615e711db3bb47b532b1e1e3ca9b3aae4eb6e02e286dd2",
    "capi/onnxruntime_providers_shared.dll": "0c97b41d3c76f5ccc00c79d7afc4a2bd654544f78ce8bc1d6739ff71059e5843",
}
LLAMA_FILES = {
    "ggml-base.dll", "ggml.dll", "libomp.dll", "llama-server.exe",
    "llama-server-impl.dll", "llama-common.dll", "llama.dll", "mtmd.dll",
    "LICENSE-LLVM-OpenMP", "ggml-vulkan.dll",
}


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def check(path, expected):
    if digest(path) != expected:
        raise ValueError(f"SHA-256 mismatch for {path.name}")


def prepare(args):
    for name, expected in MODELS.items():
        check(args.gguf if name == MODEL else args.ocr / name, expected)
    for name, expected in ORT_FILES.items():
        check(args.ort / name, expected)
    check(args.llama, LLAMA)
    config = yaml.safe_load((args.ocr / "small_rec/inference.yml").read_text(encoding="utf-8"))
    chars = "".join(config["PostProcess"]["character_dict"]).encode("utf-8")
    if hashlib.sha256(chars).hexdigest() != "42e8a0edc6ce53421aee16ff2c668b42d38a9e32a2b0056ffdcfaaeaf06f1b46":
        raise ValueError("Unexpected OCR alphabet")
    base = args.home.resolve()
    if base.is_relative_to(Path(__file__).resolve().parents[1]):
        raise ValueError("Select a runtime directory outside the repository")
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as temp:
        stage = Path(temp)
        for folder in ("ocr/models/small_det", "ocr/models/small_rec", "mt", "models"):
            (stage / folder).mkdir(parents=True)
        for name, expected in MODELS.items():
            if name.endswith(".yml"):
                continue
            src = args.gguf if name == MODEL else args.ocr / name
            dest = stage / ("models" if name == MODEL else "ocr/models") / name
            shutil.copyfile(src, dest)
            check(dest, expected)
        for name, expected in ORT_FILES.items():
            dest = stage / "ocr" / Path(name).name
            shutil.copyfile(args.ort / name, dest)
            check(dest, expected)
        (stage / "ocr/chars.txt").write_bytes(chars)
        with zipfile.ZipFile(args.llama) as archive:
            cpu_libs = {n for n in archive.namelist() if n.startswith("ggml-cpu-") and n.endswith(".dll")}
            for name in LLAMA_FILES | cpu_libs:
                (stage / "mt" / Path(name).name).write_bytes(archive.read(name))
        pending = []
        for source in stage.rglob("*"):
            if source.is_file():
                target = base / source.relative_to(stage)
                if target.exists():
                    check(target, digest(source))
                else:
                    pending.append((source, target))
        for source, target in pending:
            target.parent.mkdir(parents=True, exist_ok=True)
            source.rename(target)
        print(f"Verified local runtime. Added {len(pending)} files.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ocr", type=Path, required=True, help="Parent of small_det and small_rec")
    parser.add_argument("--gguf", type=Path, required=True, help="Q4_K_M model file")
    parser.add_argument("--ort", type=Path, required=True, help="Extracted wheel's onnxruntime folder")
    parser.add_argument("--llama", type=Path, required=True, help="Windows Vulkan x64 llama.cpp ZIP")
    parser.add_argument("--home", type=Path, default=os.getenv("GLOSIDE_HOME") or Path(os.environ["LOCALAPPDATA"]) / "Gloside")
    prepare(parser.parse_args())
