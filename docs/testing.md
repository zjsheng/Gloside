# Testing Gloside · 测试指南

Use an interactive Windows x64 desktop and the Rust MSVC toolchain. Run these commands from the repository root.
在 Windows x64 交互桌面使用 Rust MSVC 工具链，从仓库根目录执行。

```powershell
cargo build --locked --release
cargo test --locked --release
python benchmarks/check.py
```

The Python check verifies recorded benchmark summaries. It does not run inference.
Python 脚本仅核对已保存的基准数据。

## Local integration · 本机集成测试

Prepare the [models and runtimes](engine.md) and close Gloside first. These tests open a temporary window. Leave the mouse, keyboard and clipboard alone until it closes.
先按[模型及运行库说明](engine.md)完成配置并退出 Gloside。测试会短暂打开窗口，期间请勿操作鼠标、键盘或剪贴板。

```powershell
Copy-Item .\target\release\gloside-ocr.exe .\target\release\deps\gloside-ocr.exe
cargo test --locked --release --bin gloside -- --ignored --test-threads=1
```

The tests use a generated five-line image, exercise local OCR and translation, send a reverse-direction request through the desktop pipe and check worker shutdown with a shortened timeout. The window test drags backwards, cancels a pending request, translates the sample, switches views and checks that the clipboard sequence number stays unchanged. It does not test copying a real screen.
测试用五行合成图验证本地识别和翻译，通过桌面管道反向翻译，并缩短空闲时间验证进程退出。窗口测试覆盖反向框选、中途取消、翻译、切换视图和剪贴板序号检查。真实桌面截图复制需另测。

## Windows setup with missing VC++ files · 缺少 VC++ 运行库的安装实测

[GitHub Actions run and logs · 实测记录](https://github.com/zjsheng/Gloside/actions/runs/47539353810)

**Environment.** A disposable GitHub-hosted Windows Server 2025 Datacenter x64 VM (build 26100). The test downloaded the [published Alpha.2 x64 installer](https://github.com/zjsheng/Gloside/releases/tag/v0.1.0-alpha.2) and verified its SHA-256. Other software on the runner retained shared VC++ components after the Microsoft uninstaller ran. The test moved `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`, and `msvcp140_1.dll` out of the VM's System32 directory and verified that all four were absent from that directory. The shared runtime registry entries remained.

**测试环境。** GitHub 托管的一次性 Windows Server 2025 Datacenter x64 虚拟机（内部版本 26100）。测试下载了 [GitHub Releases 上的 Alpha.2 x64 安装包](https://github.com/zjsheng/Gloside/releases/tag/v0.1.0-alpha.2)，并核对 SHA-256。微软卸载程序运行后，镜像内的其他软件仍在引用共享 VC++ 组件。测试将上述四个 DLL 移出虚拟机的 System32 目录，确认该目录内已缺少这四个文件。共享运行库的注册表记录仍在。

| Check · 检查项 | Observed result · 实测结果 |
| --- | --- |
| Interactive setup with missing files · 缺少运行库时交互安装 | Setup requested the VC++ v14 x64 runtime at version `14.50.35719.0` or later and stopped with exit code `7` before copying the app. · 安装器提示需要该版本或更新的 VC++ v14 x64 运行库，在复制应用文件前以退出码 `7` 停止。 |
| Official download link · 官方下载入口 | Selecting **Yes** opened the Microsoft download page in Edge. · 点击「是」后，Edge 打开了微软官方下载页。 |
| Retry after installing the runtime · 补装运行库后重试 | The Microsoft-signed runtime `14.52.37029.0` installed successfully. A silent retry of the same Gloside installer returned `0` and installed `gloside.exe` and `gloside-ocr.exe`, both reporting `0.1.0-alpha.2`. · 安装微软签名的运行库后，用同一个 Gloside 安装包静默重试，退出码为 `0`，两个 EXE 均已安装且版本一致。 |

The run covers missing runtime files on the hosted image, the download prompt and the installation retry. Verification ends at the installed executables' version metadata.

覆盖范围为托管镜像中运行库文件缺失、下载引导及安装重试。验证到两个已安装程序的版本信息为止。

## Chrome

With playwright-core available to Node and CHROMIUM_PATH set to a local Chromium browser executable, run `node extension/tests/offline.cjs`. The test uses a simulated relay. For a live check, follow the [extension guide](../extension/README.md), translate a non-sensitive page and restore the original.
确保 Node 可加载 playwright-core，并将 CHROMIUM_PATH 设为浏览器可执行文件路径。运行上述脚本可验证模拟通信和网页排版。真实联调请按[扩展指南](../extension/README.md)加载扩展，选择无隐私内容的页面验证翻译与还原。

## Preview limits · 预览版限制

The main window hides before capture and stays in the system tray when the preview closes. Click the tray icon to reopen it. Press P to see the bilingual list when labels do not fit.
全屏或框选前主窗口自动隐藏，结束预览后仍留在系统托盘。点击托盘图标可重新打开设置。译文放不下时按 P 查看双语对照栏。

Each capture freezes one monitor. Capture first waits for Translate or T before submitting work. Bilingual copies include any appended reading area. Replacement samples the local background and keeps the original when a translation cannot fit safely. Controls and the overflow list are excluded. Check crowded layouts before copying.
每次截取单个显示器的静态画面。手动截图后点击翻译或按 T 才启动识别。复制双语图片时包含下方的段落译文。替换模式按局部背景色填充，安全空间不足时保留原文。工具条和放不下的译文列表不会复制。文字密集时请先预览。
