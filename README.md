# Gloside · Read translations beside the original

[简体中文](README.zh-CN.md) · [Model choice](#model-choice) · [Hardware results](#hardware-results) · [Verification](#verification) · [Window tracking and caching experiments](benchmarks/window/window.md) · [Chinese to English and delivery tests](benchmarks/round7/README.md) · [Apache-2.0](LICENSE)

**Windows developer preview · 0.1.0-alpha.1** Translate English ↔ Simplified Chinese locally. All three shortcuts are customizable.

| Shortcut | Action |
| --- | --- |
| **Ctrl+Alt+F8** | Translate the monitor under the pointer |
| **Ctrl+Alt+F9** | Drag a region to translate immediately |
| **Ctrl+Alt+F10** | Capture a region, then copy the original or click **Translate** (T) to start OCR and translation |

Use **1** for Original, **2** for Bilingual and **3** for Replace, or cycle with **Tab**. **Enter** copies the selected image. **Esc** cancels without changing the clipboard. Replacement changes only the screenshot. A tightly cropped paragraph can add a reading area below the original in the bilingual image.

Click the language bar on **Translate** to swap languages. Live usage covers Gloside and its workers. Sampling pauses when you leave this page or hide the window. Use **Shortcuts** to change bindings and **Preferences** to select OCR and translation devices, idle unloading and caching.

![Gloside translating a generated sample on Windows](docs/preview.png)

## Try the preview

On Windows x64, install Rust with the MSVC toolchain and [prepare the local models and runtimes](docs/engine.md). From the repository root, run the commands below. Keep both executables together.

```powershell
cargo build --locked --release
.\target\release\gloside.exe
```

Add `--demo` to try a generated sample. Choose CPU or GPU separately for OCR and translation. The interface follows Windows or uses English or Simplified Chinese. **Translation caching is off by default.** Enabling it keeps source text and translations in memory until cleared by disabling it or quitting.

[Chrome extension setup](extension/README.md) · [Tests and known limits](docs/testing.md)

This source preview uses local inference. A lightweight installer on GitHub Releases, optional downloads, Microsoft Translator with your own key and continuous window translation are planned. The research below records earlier prototype measurements. Third-party assets retain their own licenses.

## Architecture decisions

- **Separate OCR and translation workers.** A Rust supervisor runs PP-OCRv6 Small through ONNX Runtime on DirectML or CPU, and Hy-MT2 through local llama.cpp on Vulkan or CPU. Changing one device restarted only its worker. Both workers can exit when idle, at the cost of another cold start. The native path requires libraries and weights but no Python runtime. We did not benchmark programming languages against one another.
- **Share the translator.** Windows can recognize pixels while Chrome reads page text. Two Chrome test tabs using Native Messaging and a desktop OCR job shared a single translation process. All nine lines reached their intended destinations. One inference slot queues requests. Cancellation and stale responses still need production tests.
- **Keep the source visible.** OCR confused Ctrl+O with Ctrl+0. Preserve shortcuts, paths and error codes for inspection. One five-line region trial took 3752 ms for the first OCR pass. Users should be able to preview the original or cancel immediately.
- **Keep online translation explicit.** A failed device initialization recovered locally on CPU. The design forbids automatic cloud fallback. Microsoft integration and privacy on real desktops still need verification. Credentials stay outside the repository.

## Model choice

December 3–4, 2026 · Windows 11 · Intel Core i7-14700F · 32 GB RAM · NVIDIA RTX 5060 Ti 16 GB. The following initial tests cover English to Simplified Chinese on one machine. See [round 7](benchmarks/round7/README.md) for Chinese OCR and reverse translation.

The test translated 24 custom UI strings sequentially after warm-up, excluding OCR, loading and drawing. One CPU run used one thread for Mozilla and four for the others. Vulkan times are medians of three complete runs. Flags count review concerns on this set only. A dash means untested.

| Model | CPU total s | CPU peak working set MiB | Flagged / 24 | Vulkan total s | Peak dedicated MiB |
|---|---:|---:|---:|---:|---:|
| Mozilla / Bergamot | 0.701 | 656 | 10 | — | — |
| OPUS-MT | 4.650 | 541 | 12 | — | — |
| Hy-MT2 1.8B Q4_K_M | 14.560 | 1928 | 6 | 1.582 | 1222 |
| Hy-MT2 1.8B Q6_K | 18.085 | 1544 | 6 | 2.003 | 1548 |
| Hy-MT2 1.8B Q8_0 | 21.053 | 1955 | 6 | 2.168 | 1961 |

**Hy-MT2 1.8B Q4_K_M leads for English to Chinese.** Mozilla finished fastest. OPUS had the smallest CPU working set. The three quantizations had equal flag counts, and Q4 used the least VRAM and time on Vulkan. Q6 conveyed the power connection more clearly on item 19. A separate four-thread Q4 run with weight repacking disabled took 13.941 s and peaked at 1217 MiB. Round 7 supports a shared Q4 model for both directions, with short menu labels still under review.

[Per-item outputs and Chinese review notes](benchmarks/translations.csv) · [Run data](benchmarks/models.csv) · [Tagged outputs](benchmarks/tagged.csv)

A separate test used 48 cases plus 16 stress cases in batches of eight at temperature zero with prompt caching disabled. All 64 identifiers stayed in order. Item 2 still introduced an automatic retry that the source never promised. Alignment checks alone cannot establish semantic accuracy.

## Hardware results

Rust 1.90.0 and ONNX Runtime 1.24.4. Each step used the same [five-line image](benchmarks/five-lines.png) and [text](benchmarks/five-lines.txt). The first row includes initial loading. Later rows time reconfiguration through the next result. Warm latency is the median of three further runs, excluding desktop capture and drawing. Post-task process working sets may count shared pages twice. Dedicated memory is sampled after each task.

| OCR / translation | First result ms | Warm ms | Working set MiB | Dedicated MiB |
|---|---:|---:|---:|---:|
| GPU / GPU | 2396 | 272 | 1643 | 1636 |
| CPU / GPU | 698 | 372 | 1486 | 1222 |
| CPU / CPU | 3523 | 2156 | 2213 | 0.26 |
| GPU / CPU | 2879 | 2012 | 2372 | 414 |
| GPU / GPU | 1713 | 275 | 1646 | 1636 |

Moving only OCR to CPU saved about 414 MiB of dedicated memory at a cost of 100 ms warm latency on this PC. This trade-off supports independent device controls. [Individual runs](benchmarks/devices.csv)

**Idle release.** Each of [ten cycles](benchmarks/idle.csv) ran twice, waited 60 seconds, stopped both workers and sampled again after 500 ms. Median first, second and shutdown times were 2417.5, 268.5 and 345 ms. Process-level dedicated memory counters returned to zero every time. Only the experimental supervisor remained, with a median working set of 5.84 MiB. Full-app usage and long-term leaks still need testing.

**OCR quality.** Across five synthetic screens, exact matches rose from 81/100 to 87/100 at 2× scale. Dense lists improved from 14/20 to 20/20 while mixed Chinese and English fell from 12/20 to 10/20. Median OCR time rose from 190.5 to 266.1 ms. Upscaling needs case-specific evaluation.

## Verification

Run `python benchmarks/check.py` from this directory with the Python 3 standard library to verify the recorded summaries. This checks saved evidence only. A full rerun requires the benchmark harness, pinned dependencies, driver details and model hashes, still to be packaged.

Contributions from other CPUs, integrated GPUs and discrete GPUs are welcome. Use the [hardware template](benchmarks/hardware.csv) per machine and direction. Hold input, model and version constant. Separate loading, warm latency and capture-to-render time. Report individual runs, threads, power mode and fallback. Use independently authored Chinese inputs for the reverse direction. Share synthetic examples only. Remove private content, usernames, local paths, credentials and hardware serial numbers.
