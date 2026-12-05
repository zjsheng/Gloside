# Gloside built-in terminology rules

Gloside compiles these five source files into the application. Their 300 English ↔ Simplified Chinese rules work in both engines without downloading or configuring a glossary. Personal terms override these rules. Industry downloads that conflict with either side of a built-in pair are excluded from automatic matching.

| File | Scope |
| --- | --- |
| [software.tsv](software.tsv) | Software development and operating systems |
| [ai.tsv](ai.tsv) | Machine learning, training and inference |
| [electronics.tsv](electronics.tsv) | Circuits, embedded systems and board assembly |
| [telecom.tsv](telecom.tsv) | Communications, signal processing and networks |
| [materials.tsv](materials.tsv) | Materials science, mechanical engineering and manufacturing |

## Contributing a term

Use UTF-8 and literal tabs. Keep the four-column header. Each data row contains either two fields (an English term and a Simplified Chinese equivalent), or four fields when a sense needs context. Omit both trailing fields for an unconditional pair. Do not add blank cells, comments, quotes as delimiters or tabs within a field.

```tsv
en	zh	cues_en	cues_zh
slew rate	压摆率
eddy current	涡流	magnetic|induction coil	磁场|感应线圈
```

For English input, at least one phrase in `cues_en` must occur in the same sentence. For Chinese input, Gloside checks `cues_zh` instead. Separate alternative cues with a literal pipe and no padding. ASCII cues match whole words or phrases ignoring ASCII letter case. Chinese cues match substrings. A cue should add evidence beyond the term itself. In the example, a magnetic field supports the electrical sense of 涡流. A river alone does not.

- Prefer a specific phrase over a short word with several meanings. Keep each term within 80 characters. Use one translation per direction, with no duplicate English or Chinese keys across packs.
- Check both directions, including an unrelated sentence that should fall through to normal translation. Check nested phrases such as 监督学习 and 无监督学习. Include the examples in the contribution description.
- Submit original contributions that can be distributed under the project license. For third-party material, document its provenance and permissions before proposing inclusion. Keep separately licensed datasets separate.
- Run `cargo test --locked packs::` on Windows from the repository root to check the pack schema and cross-pack uniqueness.

## 中文贡献指南

这五份源文件包含 300 条内置规则，覆盖软件开发、人工智能、电子与嵌入式、通信工程、机械与材料。规则编译进程序，随应用更新。个人术语优先。

文件采用 UTF-8 编码，以制表符分隔，保留上例中的四列表头。含义明确的词对只填英文、简体中文两列，行尾无需补制表符。多义词同时填写两种语言的上下文条件。单元格内不用制表符或换行，不加注释或包裹字段的引号。

英译中检查同一句中的 `cues_en`，中译英检查 `cues_zh`。同一列用竖线 `|` 隔开备选线索，两侧不加空格，任意一个命中即可。纯 ASCII 线索匹配完整单词或短语，忽略英文字母大小写。中文线索按子串匹配。线索应提供词条本身以外的信息。例如“磁场”支持将“涡流”译为 eddy current，河流语境应留给原引擎判断。

优先选择含义明确的专业短语，每端不超过 80 个字符。中英文各自保持唯一，避免跨包重复或把多个候选译法挤进同一格。提交说明中请提供双向例句、容易误译的反例，并核对长短词重叠情况。请贡献可按项目许可分发的原创内容。涉及第三方数据时，先注明来源与授权范围，单独管理许可不同的数据集。

在 Windows 仓库根目录运行 `cargo test --locked packs::`，检查词包格式和跨包唯一性。

## Downloads

| 词库 / Source | 原始记录 / Records |
| --- | ---: |
| [Microsoft IT · 简体中文](https://learn.microsoft.com/en-us/globalization/reference/microsoft-terminology) | 57,236 |
| [通訊工程 · Telecommunications](https://data.gov.tw/dataset/15398) | 13,111 |
| [兩岸材料科學 · Materials science](https://data.gov.tw/dataset/15263) | 8,539 |
| [兩岸數學 · Mathematics](https://data.gov.tw/dataset/15290) | 6,346 |
| [兩岸電工學 · Electrical engineering](https://data.gov.tw/dataset/15417) | 4,482 |

提供機關　國家教育研究院（NAER）。上述四份學術名詞資料依[政府資料開放授權條款第 1 版](https://data.gov.tw/license)釋出。Microsoft Terminology 由微软提供。各词库按来源条款使用，不随 Gloside 分发。微软下载只取 ZIP 内简体中文 TBX 所需的约 4.1 MB，解压后约 45.3 MB。

下载由用户发起，直接连接发布方，校验 SHA-256 后保存至 Gloside 数据目录下的 `term-packs`。如果发布方更新了文件，校验会阻止安装，请更新 Gloside。搜索显示最多 100 个匹配的有效中英词对，每栏最多 80 字符。自动匹配优先用大陆译名，将繁体转为简体，保留地区用语。合并时过滤双向歧义、短词、含备选译法的标点以及与内置规则冲突的项。个人术语优先。预览中的单库候选数可能高于合并后的数量。

Gloside fetches these optional files directly from the publishers on request. They retain their source terms and are excluded from the app package. Microsoft provides the IT terminology. The four NAER datasets use the [Open Government Data License v1.0](https://data.gov.tw/license). The Microsoft download retrieves only the compressed Simplified Chinese TBX range (4.1 MB, 45.3 MB extracted). SHA-256 checks protect files under `term-packs` in the app data directory. If the publisher changes a file, update Gloside before retrying.

Search shows up to 100 matching valid pairs with at most 80 characters per field. Automatic matching favors mainland Chinese labels and simplifies traditional characters without adapting regional vocabulary. It excludes short terms, ambiguous mappings across enabled packs, alternate forms with punctuation and conflicts with built-in rules. Personal terms take priority. The candidate count in each preview is calculated for that pack alone.

### Verification · 2026-12-05

| Source | Eligible alone / 单独启用候选 |
| --- | ---: |
| Microsoft IT | 14,330 |
| Telecommunications | 5,662 |
| Materials science | 4,483 |
| Mathematics | 3,595 |
| Electrical engineering | 2,277 |

五库合计 89,714 条原始记录，排除与内置规则冲突的词条后合计新增 29,608 对候选。这里统计的是规则覆盖量，不代表翻译准确率。自动匹配要求至少四个汉字，英文至少五字节且含空格或连字符。例子是电工学的「进出口」可能干扰「进出口贸易」，因此短词仅供查阅或手动加入个人术语。

The five pinned snapshots contain 89,714 records and yielded 29,608 additional candidate pairs after reserving built-in terms and before personal overrides. These are coverage counts, not accuracy scores. The phrase filter requires four Han characters and an English phrase of at least five bytes containing a space or hyphen. For example, the electrical sense of 进出口 can interfere with trade translations. Search still includes short pairs.

To reproduce on Windows with Q4 staged, use an empty fixture folder. The first test contacts both publishers. The second uses only those local copies and Q4.

```powershell
$env:GLOSIDE_PACK_LIVE = "$PWD/target/download-fixtures"
cargo test --release --locked --bin gloside -- live_publishers --ignored --nocapture
$env:GLOSIDE_TERM_FIXTURES = $env:GLOSIDE_PACK_LIVE
Remove-Item Env:GLOSIDE_PACK_LIVE
cargo test --release --locked --bin gloside -- downloaded_pack_lifecycle --ignored --nocapture
```
