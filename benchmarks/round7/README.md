# Round 7 · Chinese to English, OCR and distribution

December 4, 2026 · Windows 11 x64, i7-14700F, 32 GB RAM, RTX 5060 Ti 16 GB. These are pre-release experiments with synthetic inputs.

[24 inputs and translations](compare.csv) · [Run timings](timing.csv)

| Model and backend | Seconds per 24 | Median ms per item | Peak process working set MiB | Sampled dedicated MiB |
|---|---:|---:|---:|---:|
| Hy-MT2 Q4_K_M · Vulkan | 1.996 | 85 | 2095 | 1221 |
| Hy-MT2 Q6_K · Vulkan | 2.192 | 92 | 2143 | 1549 |
| Hy-MT2 Q8_0 · Vulkan | 2.250 | 89 | 2061 | 1962 |
| Hy-MT2 Q4_K_M · CPU | 12.286 | 502 | 1243 | <1 |
| OPUS-MT INT8 · CPU | 8.017 | 352.35 | 542 | — |

Each setup completed three warm runs of 24 sequential requests. The table selects the middle run by total time and its per-item median. All 360 requests exclude loading, OCR and drawing. Four threads. Hy-MT2 used llama.cpp at temperature zero without prompt caching, with repacking and GPU offload disabled on CPU. OPUS used greedy ONNX Runtime decoding. Other jobs ran on the host. The first Q8 run took 4.599 seconds and the next two about 2.2 each. Working sets include loading. GPU sampling was approximately every 100 ms. A dash means unmeasured.

**Hy-MT2 1.8B Q4_K_M is the proposed shared model for both directions.** It took the least Vulkan time and VRAM here. CPU OPUS was faster than CPU Q4 but changed 0x80070005 to 0x800705 in item 18 and lost the main branch in item 23. Q4 translated Undo rename as Revoke and rename and Allow once as Only one permit allowed. Q6 and Q8 also confused cancelling with undoing. CPU and Vulkan Q4 wording differed on items 5 and 18. Preserve literal identifiers and evaluate UI terms in context. No blind quality score is claimed.

## Recognition and placement

[OCR totals](summary.csv) · [Paired outputs](pairs.csv) · [OCR to Q4](linked.csv) · [Placement](layout.csv)

CPU exact matches were 20/20 menus, 20/20 dense lists and 3/20 mixed. Original scale achieved 43/60 vs 40/60 at 2×. Both reached 59/60 ignoring ASCII spaces, with 45°C vs 45℃ remaining. Five warm-run medians were 876–887 ms per original 20-block image. Feeding all 60 OCR outputs to Q4 Vulkan took 2.627 seconds for translation. Known grid positions and an extra side panel preserved original pixels.

Separate tests placed 240 hand-paired items in both directions. At 352 px, 24/120 required a separate panel. At 560 px all fit inline. Tests reserved 365 extra pixels for the panel and allowed 12 paragraph pairs to expand vertically. Real narrow windows still need validation.

## Distribution and privacy

The compressed Rust probe and OCR worker were 0.355 MiB. All four experimental archives including optional Vulkan totaled 46.462 MiB before OCR weights (29.60 MiB) and Q4 (1.055 GiB). No final GUI, installer or signing. Local HTTP checks covered resume, invalid ranges, corruption, offline import and retaining the previous model. All 23 checks passed. An invalid DirectML device fell back to CPU on five lines. Translation worked without Vulkan libraries. Clean PCs and public GitHub Releases downloads remain untested.

The Microsoft languages endpoint returned 200 with both languages. A synthetic request without credentials returned 401. Synthetic credential creation, cross-process reading, rotation and removal passed. Authenticated translation is pending. Translation caching defaults to off. Gloside code uses Apache-2.0. Third-party terms apply independently, including separate DirectML conditions.
