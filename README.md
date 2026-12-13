# Gloside · Offline screen translation for Windows and Chrome

[简体中文](README.zh-CN.md) · [Download for Windows](https://github.com/zjsheng/Gloside/releases/tag/v0.1.0-alpha.5) · [Chrome setup with screenshots](extension/README.md#setup-on-windows)

Gloside is an open-source English ↔ Simplified Chinese translator. Translate a screen selection or an entire scrolling screenshot on Windows, and read bilingual webpages in Chrome with the original text still visible. Translation runs offline by default, with Microsoft Translator available as an option.

**Alpha.5 preview · Windows x64** · [Installation options and model setup](#try-the-preview)

### Translate a scrolling screenshot on Windows

![Gloside translates a selected region, switches views, then translates and copies a scrolling screenshot](docs/demo.gif)

### Read bilingual webpages in Chrome

![The Gloside Chrome extension finishes translating English paragraphs and displays Simplified Chinese below the original text](docs/chrome-extension/bilingual-demo.gif)

Recorded on Windows with Gloside. [Static screenshot](docs/preview.png)

[Model choice](#model-choice) · [Hardware results](#hardware-results) · [Verification](#verification) · [Window tracking and caching experiments](benchmarks/window/window.md) · [Chinese to English and delivery tests](benchmarks/round7/README.md) · [Apache-2.0](LICENSE)

[Code signing policy](docs/code-signing.md) · [Privacy policy](docs/privacy.md)

| Shortcut | Action |
| --- | --- |
| **Ctrl+Alt+F8** | Translate the monitor under the pointer |
| **Ctrl+Alt+F9** | Drag a region to translate immediately |
| **Ctrl+Alt+F10** | Capture a region, then choose **Copy text**, **Copy original** or **Translate** (T). Copy text runs OCR locally and closes the preview on success. No text is sent to Microsoft, even in Microsoft mode. |

After screen or region translation, choose **Copy text → Copy source** for all OCR text or **Copy translation** for all translated passages, including those only shown in the panel.

Use **1** for Original, **2** for Bilingual and **3** for Replace, or cycle with **Tab**. **Enter** copies the selected image. **Esc** cancels without changing the clipboard. Replacement changes only the screenshot. A tightly cropped paragraph can add a reading area below the original in the bilingual image.

To capture content below the visible page, open **Screenshot**, select an area inside one window, and choose **Scrolling capture**. Scroll down inside the frame, then choose **Copy long image** or **Translate**. Translation processes the entire capture in the selected English ↔ Simplified Chinese direction and opens the result at the bilingual transcript. The original is above it, and the direction badge retranslates the same capture. If you scroll past the overlapping portion, scroll back until the frames can join again.

Click the language bar on **Translate** to swap languages. Live usage covers Gloside and its workers. Sampling pauses when you leave this page or hide the window. Use **Shortcuts** to change bindings and **Preferences** to select OCR and translation devices, idle unloading and caching.

## Try the preview

**Install with an AI assistant.** Copy this prompt into an assistant that can run commands on your Windows PC.

```text
Install or update Gloside on this Windows x64 PC. Get the newest setup EXE,
including previews, from https://github.com/zjsheng/Gloside/releases.
Verify it against SHA256SUMS.txt from the same release before running it.
If Gloside is running, exit it through Settings → Quit Gloside. Update any
existing installation in place and keep its settings and models.
Launch Gloside. If translation is unconfigured, choose Download and use offline
to install the offline models (about 1.14 GiB). Leave Windows approval prompts for me.
Report the installed version, location and whether translation is ready.
```

On Windows x64, run `Gloside-…-windows-x64-setup.exe` to install for your Windows account. If prompted, install or repair the [Microsoft Visual C++ v14 x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/) version 14.50.35719.0 or later and retry setup. Uninstall from Windows **Installed apps**. Your settings, downloaded models and saved Azure credential are kept.

For portable use, extract the whole ZIP and open `gloside.exe`. The ZIP requires the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/).

Find both Windows packages on [GitHub Releases](https://github.com/zjsheng/Gloside/releases). On first launch, choose **Download and use offline** (about 1.14 GiB), **Use Microsoft** (your Azure key and about 54 MiB for screen OCR), or **Skip for now**. Return to **Settings → Models & setup** any time.

To build from source, install Rust with the MSVC toolchain and run these commands from the repository root. Keep both executables together. See the [local inference guide](docs/engine.md) for manual staging.

```powershell
cargo build --locked --release
.\target\release\gloside.exe
```

Add `--demo` to try a generated sample. Choose CPU or GPU separately for OCR and translation. The interface follows Windows or uses English or Simplified Chinese. **Translation caching is off by default.** Enabling it keeps source text and translations in memory until cleared by disabling it or quitting.

Starting with Alpha 3, choose **Settings → Install Chrome extension**, then load the prepared folder in Chrome. Earlier Windows releases can use the manual registration script. [Chrome extension setup with screenshots](extension/README.md#setup-on-windows) · [Tests and known limits](docs/testing.md)

Press **P** to open the comparison panel. Drag across source or translated text, then press **Ctrl+C** or right-click in a text row. **Ctrl+A** selects all pairs, including off-screen text. The preview stays open. **Enter** still copies the image without the panel or selection.

### Choose a translation service

[Microsoft Translator setup guide](docs/microsoft-translator.md) · Find the free tier, get a key, test your connection and troubleshoot errors.

Gloside defaults to **Offline** (Q4). In **Settings → Translation service → Microsoft**, enter your Azure Translator key and region code (leave blank for a global resource). **Test** sends “Hello” to Microsoft without saving. **Save and enable** applies to screen captures and the Chrome extension. Azure charges may apply.

OCR and screenshots stay on your PC. Microsoft mode sends recognized text and requested web page text directly to Microsoft.

Switching to **Offline** keeps your key and region in Windows Credential Manager for your account on this PC. Switch back to **Microsoft** to reuse them without a prompt. Select **API key** to edit your settings or choose **Delete key** and confirm to remove the key and return to Offline.

Both Windows packages download model components on demand. The research below records earlier prototype measurements. Third-party assets retain their own licenses.

### Custom glossary

Gloside includes [311 built-in terminology rules](assets/terms/README.md). Some terms require context in the same sentence. For example, a server can have a cold start, while a cold start to spring is left to the translation engine. Personal terms take priority. Upgrades preserve personal entries and downloaded glossary settings. The former starter switches no longer apply.

**Settings → Term center → Industry glossaries** offers [five larger publisher glossaries](assets/terms/README.md#downloads). Download individual packs to search locally. Enable and save to use matching phrases in either engine. Disable to keep the file without matching, or remove and save to delete it. Downloads are off by default. No Microsoft Translator key is required.

[Download the personal glossary CSV template](assets/terms/gloside-template.csv) or choose **Download template** under **Personal terms** to save it offline. Keep the `zh,en` header. Replace both example rows with your own Chinese and English pairs, one per row. Save as **CSV UTF-8** in Excel, then select **Import**, review the preview and save. Any example you leave in the file will be imported as a personal term.

**Import** accepts UTF-8 CSV, TSV and bilingual TBX. For spreadsheets, use a header row with `zh` and `en` columns. The preview skips duplicates, invalid rows and conflicting translations in either direction. Existing personal entries win. Review the counts and examples, accept the import, then save. Imports are treated as personal overrides without context checks. Avoid importing an entire general dictionary. **Export** writes all personal terms as CSV or TSV, including entries outside the current search. Files are limited to 96 MiB and 250,000 input rows. Personal terms support 100,000 pairs with up to 80 characters per field. Cancel discards unsaved edits but does not undo a file export.


In **Settings → Term center → Personal terms**, enter a Chinese term and its English equivalent, such as `星桥` and `Starbridge`. Save once to use the pair in both directions for screen and Chrome translations with either engine. Translate again to refresh results already on screen.

Gloside resolves whole-text matches locally and protects matching terms within sentences. English matches respect word boundaries and ignore ASCII letter case. When two terms start at the same position, the longer one wins.

Entries are saved in plain text in `%LOCALAPPDATA%\Gloside\glossary.json` or under `GLOSIDE_HOME` if set. Clearing the translation cache leaves the glossary intact.

## Windows fonts and packaging

Gloside uses **Noto Sans SC** for Chinese controls. Copyright 2014–2021 Adobe. The font uses the [SIL Open Font License 1.1](THIRD_PARTY/Noto-Sans-SC/LICENSE.txt) and Gloside code uses Apache-2.0. The font license is also available in **Settings → About & licenses**.

Source builds can use installed fonts and fallbacks. The packaging script uses Python 3.11+ and fetches the unmodified Regular and Bold OTF files from the [Noto Sans SC 2.004 source tree](https://github.com/notofonts/noto-cjk/tree/523d033d6cb47f4a80c58a35753646f5c3608a78/Sans/SubsetOTF/SC). It verifies SHA-256 and stages the fonts and license in `target/release/fonts/`. Gloside loads the fonts for its own process.

```powershell
cargo build --locked --release --bins
python tools/package-windows.py
```

To build the setup EXE as well, install [Inno Setup 6.7 or later](https://jrsoftware.org/isdl.php) and run `python tools/package-windows.py --installer`. Use `--iscc PATH` for a portable compiler. The installer checks the separately installed Microsoft x64 runtime.

Packages appear in `target/dist/`. Download the model components in Gloside or follow the [local inference guide](docs/engine.md). Use `--fonts-only` to stage only the fonts or `--font-dir PATH` to reuse the verified OTF files.

## Architecture decisions

- **Separate OCR and translation workers.** A Rust supervisor runs PP-OCRv6 Small through ONNX Runtime on DirectML or CPU, and Hy-MT2 through local llama.cpp on Vulkan or CPU. Changing one device restarted only its worker. Both workers can exit when idle, at the cost of another cold start. The native path requires libraries and weights but no Python runtime. We did not benchmark programming languages against one another.
- **Share the translator.** Windows can recognize pixels while Chrome reads page text. Two Chrome test tabs using Native Messaging and a desktop OCR job shared a single translation process. All nine lines reached their intended destinations. One inference slot queues requests. Cancellation and stale responses still need production tests.
- **Keep the source visible.** OCR confused Ctrl+O with Ctrl+0. Preserve shortcuts, paths and error codes for inspection. One five-line region trial took 3752 ms for the first OCR pass. Users should be able to preview the original or cancel immediately.
- **Keep online translation explicit.** A failed device initialization recovered locally on CPU. The design forbids automatic cloud fallback. Microsoft requests use the public Azure endpoint. A failed request never switches providers. Credentials stay outside the repository.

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
