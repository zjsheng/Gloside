# Local inference for Windows x64

Use **Settings → Models & setup** to download components from the pinned upstream sources below. Setup verifies SHA-256 before installing them. The **Pause download** button retains partially downloaded files under the Gloside data directory. Selecting the option again resumes when the source supports byte ranges. The app and workers run without Python.

This document also describes manual staging with separately acquired model files and native binaries. Python 3.11+ with PyYAML is needed for the manual helper only. Review each provider’s license before redistribution.

## Translation services

Screen capture needs local OCR in both modes. The staging helper below prepares the complete offline stack. Microsoft mode skips the local translation worker and uses WinHTTP over HTTPS to `api.cognitive.microsofttranslator.com`. The Chrome bridge uses the same service selection without OCR. Custom endpoints and private Azure networks are outside this preview. Application preferences store the service name. The key and region live in the current user's Windows Credential Manager under `Gloside/MicrosoftTranslator`. Switching services clears the in-memory translation cache. Requests already sent cannot be recalled.

## Prepare the source directory

Download the following pinned files into a folder outside the repository. Use the actual model file contents, not Git LFS pointer files.

| Path relative to your download folder | Source |
| --- | --- |
| `small_det/inference.onnx` | [PP-OCRv6 Small detection](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/tree/28fe5895c24fd108c19eb3e8479f4ab385fbfc62) |
| `small_rec/inference.onnx` and `small_rec/inference.yml` | [PP-OCRv6 Small recognition](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/tree/b8f84f0b80c529de40b4fbb3544b84fa7233a513) |
| `Hy-MT2-1.8B-Q4_K_M.gguf` | [Tencent Hy-MT2 1.8B GGUF](https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF/tree/6c541cd9ceb0f6ae60efb2c29fb597a498203db1) |
| `llama-b12948-bin-win-vulkan-x64.zip` | [llama.cpp b12948, Vulkan x64](https://github.com/ggml-org/llama.cpp/releases/download/b12948/llama-b12948-bin-win-vulkan-x64.zip) |
| `onnxruntime/` | [onnxruntime-directml 1.24.4, Windows x64 CPython 3.13 wheel](https://pypi.org/project/onnxruntime-directml/1.24.4/#files) |

Extract the wheel as a ZIP into the download folder. Keep the inner `onnxruntime` directory with its original `capi` subdirectory and notices. The helper reads these files directly. Leave the llama.cpp ZIP intact.

Run from the repository root in PowerShell, replacing the download directory if necessary.

```powershell
$files = Join-Path $HOME 'Downloads\gloside-assets'
python tools/install-local.py --ocr "$files" --ort "$files\onnxruntime" `
  --gguf "$files\Hy-MT2-1.8B-Q4_K_M.gguf" `
  --llama "$files\llama-b12948-bin-win-vulkan-x64.zip"
cargo build --release --bins
```

The [local staging helper](../tools/install-local.py) verifies SHA-256 digests, extracts the recognition alphabet from the pinned YAML and places the files under `%LOCALAPPDATA%\Gloside`. Existing files with different hashes stop the installation. To test a separate runtime, set `GLOSIDE_HOME` to an absolute directory before staging and launching. Keep both executables together in the build output directory.

## Runtime behavior

The Rust controller pipes length-prefixed uncompressed BMP bytes to `gloside-ocr.exe`. The worker returns one JSON array of rectangles and recognized strings per frame. In offline mode, the controller sends recognized text to the bundled-by-user llama.cpp server over loopback using an ephemeral local port and a per-process random authorization value. The command line contains no source text. Worker output is not logged by the controller. The optional result cache is off by default and stays in memory when enabled. The llama.cpp server disables prompt reuse.

On a cold screen capture with caching off, OCR and translation can start together. A GPU initialization failure falls back to the CPU for that worker. OCR and translation retry independently after 30, 60, 120, 240 and then 300 seconds. Only a new request for that model triggers a retry. The CPU worker stays available while its replacement starts, so a retry can temporarily increase memory use and latency. Automatic idle unload preserves the delay. **Unload models** resets it for the next request. An explicit CPU choice disables GPU retries for that model.

选择 GPU 优先时，识别与翻译会分别处理初始化失败。回退到 CPU 后，等待时间从 30 秒依次增加到 60、120、240 秒，最长 300 秒。只有对应模型收到新任务时才会重试。重试期间保留 CPU 进程，内存占用和本次延迟可能暂时增加。空闲自动释放保留等待时间，点击「立即释放」可让下次请求立即重试。手动选择 CPU 时不再尝试 GPU。

The current GPU selection targets the first Vulkan device for translation. A device change restarts only its worker on the next request. Releasing the engine terminates both workers. Windows job objects also cover an unexpected controller exit after assignment.

A translation batch contains up to six blocks and 1100 source bytes. On dense screens the GPU worker runs up to four batches concurrently, sharing one model. Each slot has a 2048-token context. The extra slots can increase GPU memory use. CPU translation stays serial. The first results appear before the remaining batches, which are assembled in input order.

密集屏幕的 GPU 翻译最多并行处理四批文字，共用一个模型，每批最多六个文字块。并行会增加显存占用，CPU 仍按顺序处理。译文按输入顺序显示。

The engine splits a batch when the returned line count is wrong. It rejects incomplete responses and oversized single blocks. Equal line counts do not guarantee semantic correctness. Keep original text visible for review.

The upstream model repositories mark these artifacts as Apache-2.0. The helper derives `chars.txt` by concatenating the recognition YAML character list in order. Keep upstream notices and explain this transformation when redistributing derived files. Consult [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/b12948/LICENSE), the accompanying LLVM OpenMP notices, [ONNX Runtime](https://github.com/microsoft/onnxruntime/blob/v1.24.4/LICENSE) and [Microsoft DirectML terms](https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4/License) separately. Local staging does not grant permission to publish a standalone runtime archive.
