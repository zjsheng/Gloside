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

## Chrome

With playwright-core available to Node and CHROMIUM_PATH set to a local Chromium browser executable, run `node extension/tests/offline.cjs`. The test uses a simulated relay. For a live check, follow the [extension guide](../extension/README.md), translate a non-sensitive page and restore the original.
确保 Node 可加载 playwright-core，并将 CHROMIUM_PATH 设为浏览器可执行文件路径。运行上述脚本可验证模拟通信和网页排版。真实联调请按[扩展指南](../extension/README.md)加载扩展，选择无隐私内容的页面验证翻译与还原。

## Preview limits · 预览版限制

The main window hides before capture and stays in the system tray when the preview closes. Click the tray icon to reopen it. Press P to see the bilingual list when labels do not fit.
全屏或框选前主窗口自动隐藏，结束预览后仍留在系统托盘。点击托盘图标可重新打开设置。译文放不下时按 P 查看双语对照栏。

Each capture freezes one monitor. Capture first waits for Translate or T before submitting work. Bilingual copies include any appended reading area. Replacement samples the local background and keeps the original when a translation cannot fit safely. Controls and the overflow list are excluded. Check crowded layouts before copying.
每次截取单个显示器的静态画面。手动截图后点击翻译或按 T 才启动识别。复制双语图片时包含下方的段落译文。替换模式按局部背景色填充，安全空间不足时保留原文。工具条和放不下的译文列表不会复制。文字密集时请先预览。
