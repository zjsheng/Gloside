# On-demand translation and window tracking

[简体中文](window.zh-CN.md) · [Project](../../README.md)

December 4, 2026 · Windows 11, i7-14700F, 32 GB, RTX 5060 Ti 16 GB. English to Simplified Chinese, PP-OCRv6 Small on DirectML and Hy-MT2 1.8B Q4_K_M on Vulkan. Warm runs on one PC using synthetic windows only.

**Use on-demand translation by default. Translation caching is off unless the user enables it.** Enable tracking explicitly, prefer a user-selected area and limit partial recognition to stable layouts. Idle unloading remains necessary.

## Identical window trace

Windows Graphics Capture recorded 14 frames over three seconds at 960 × 540. One of ten lines changed four times. A decorative square changed every frame. Each column shows the median of three sequential replays. The once baseline processes only the first frame. Full repeats all work. Cache reuses translations. Region expands the pixel difference bounding box to whole rows. Both combines them. Selected repeats both on the top 500 pixels in a separate process. A diagnostic bounded variant skips footer-only changes. The fixture has known 50-pixel rows. Arbitrary layouts remain untested.

| Mode | OCR calls | Lines sent | CPU core ms | GPU engine ms | Processing ms | Dedicated MiB |
|---|---:|---:|---:|---:|---:|---:|
| once | 1 | 11 | 266 | 169 | 342 | 1763 |
| full | 14 | 151 | 3781 | 2352 | 4790 | 1763 |
| cache | 14 | 14 | 1672 | 546 | 2189 | 1763 |
| region | 14 | 43 | 1812 | 769 | 2348 | 1763 |
| both | 14 | 14 | 1516 | 373 | 1820 | 1763 |
| selected | 5 | 13 | 609 | 260 | 834 | 1765 |

Combining both saved about 60% CPU time and 84% GPU engine time against full replay. Tracking still cost more than one request. Selecting the text area skipped nine irrelevant updates and kept all four text changes. Full-window working sets were about 1728–1730 MiB with nearly constant VRAM. The separate selected run cannot establish a memory saving.

All tracking modes matched full replay on ten text positions. OCR sometimes recognized the square as an extra character. This explains counts above ten lines per frame. Do not discard possible text regions automatically. Agreement with the baseline does not establish translation quality.

## Limits

- Five 640 × 300 sequences each used eight frames of six lines, four modes and three repeats. On scrolling repeated text, caching cut translation from 48 to 6 lines and processing from 1303 to 527 ms. With one changing line, cache alone took 693 ms versus 724 ms with cropping.
- With entirely new text, both and full translated 48 lines each. GPU engine time was 1128 vs 1132 ms and CPU time 1188 vs 1125 ms. Little benefit and too few trials to establish a slowdown.
- A moving dot displaced one text result per frame in all modes because the fixture retained only one result per row. Preserve individual boxes and re-detect after reflow, scrolling or uncertain matches.
- A separate native row comparison averaged 0.377 ms at 1080p and 2.59 ms at 4K for static frames. One extra BGRA frame costs 7.91 or 31.64 MiB respectively. Each case ran 160 times and detected even a one-bit change. This excludes capture and readback. Replay used Python pixel comparison instead.

## Capture and cache overhead

In three separate four-second WGC trials, 21 static polls produced one frame per trial. With a square repainting at 5 Hz, tracking read 19 frames per trial versus one on demand. Cumulative process CPU time was 141 vs 63 ms across all trials. Both kept D3D resources. Skip inference when there is no frame. Duplicate-image replay overstates static savings.

Five runs per native Rust FIFO configuration showed 340–804 KiB extra working set for 1024 entries and 31–85 ns per prebuilt-key hit. Changing context, direction, model, prompt or glossary produced five stale source-only hits and zero scoped hits in five constructed cases. Limit bytes and entries, isolate sessions and engines, and bypass ambiguous contexts. Replay used a temporary dictionary. Rust overhead was measured separately.

## Measurement and data

CPU sums user and kernel time across orchestration and inference. GPU engine time sums Windows PDH engine percentages for OCR and translation over the interval. Engines can overlap. This does not measure board utilization or energy. Working sets and dedicated memory are post-task samples. Processing includes local requests and temporary bitmap I/O. It excludes loading, recording, frame pacing and rendering. Live latency, CPU-only inference and cross-machine performance remain open.

[Window replay](replay.csv) · [Synthetic cases](pipeline.csv) · [Capture](observations.csv) · [Rust cache](measurements.csv) · [Pixel scan](scan.csv)

Capture motion 0/1 means static/dynamic. Mode 0/1/2 means off/once/continuous. Scan kind 0/1/2 means unchanged/one bit/one bit per row. Replay ms covers a sequence. ws and vram use MiB.
