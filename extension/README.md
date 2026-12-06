# Gloside for Chrome · Developer preview

[简体中文](#简体中文)

This Manifest V3 extension places English or Simplified Chinese beside the current page's original text. It follows the running Windows app’s translation service. Offline Q4 is the default. Microsoft mode sends page text to Azure and may incur charges.

Open **Settings → Term center → Personal terms** in the Windows app to save a Chinese and English term as a pair. Both engines use the same [glossary](../README.md#custom-glossary) in both directions for screen and web translations. After editing terms, select **Restore** and then **Translate page** to refresh the page.

## Setup on Windows

1. Open **Settings → Install Chrome extension** in Gloside. The button prepares the extension files and registers this copy of Gloside for the current Windows user. Select **OK** to open the folder.
2. In Chrome, open `chrome://extensions`, enable **Developer mode** and select **Load unpacked**. Choose `%LOCALAPPDATA%\Gloside\chrome\extension`. If you installed a previous unpacked copy from a different folder, remove that copy first.
3. Keep Gloside running with the offline model ready or Microsoft configured. Refresh the page and click the floating Gloside button. Click again to cancel or restore the original. Hover over it and select **Translation settings** to choose the direction or check the engine.

After a desktop update, use the same button to refresh the files, then select **Reload** on Chrome's extension card and refresh open pages. Repeat the desktop setup if you move Gloside. The button requires a desktop build that includes this feature.

### Manual setup for older builds and developers

Load this repository's **extension** folder in Chrome and use its displayed ID. Run the command from the repository root. For an installed copy, add `-ExePath 'path\to\gloside.exe'` and run that same copy on the desktop.

```powershell
.\tools\register-chrome.ps1 -ExtensionId '<extension-id>'
```

Registration writes a native host manifest under the current user's local application data and an HKCU Chrome native messaging entry. It allows only the specified extension ID. Register again after moving the executable or changing the extension ID. To remove registration, run `.\tools\register-chrome.ps1 -Unregister`. Remove the unpacked extension in Chrome separately.

### Floating controls

The button shows a progress ring while working and a checkmark when translations are visible. Drag it or the panel header to move it. Chrome stores the relative position locally across sites and reloads. Hover for settings, focus the button and press Tab, or click the toolbar icon. Use the minus button or Esc to collapse the panel without removing results.

## Privacy and limits

- The button appears automatically on HTTP and HTTPS pages where Chrome allows site access. Reload the unpacked extension and refresh existing tabs after updating. Restricting site access to clicks makes automatic display unavailable on those sites.
- In **UI language**, choose **Follow Chrome** (default), **简体中文** or **English**. This changes the panel and hover hints across tabs without changing translation direction or repeating the job. The extension stores only the language preference and button position locally, with no URLs or page text.
- Hovering does not collect page text. Clicking the floating translation button or **Translate page** starts translation. Both use the desktop engine. Check settings before clicking if you want to confirm whether Microsoft is enabled. If the engine changes during a job, review the new engine and restart translation.
- The extension sends text and direction to the local host. In Microsoft mode the host forwards text to Azure. The key stays under desktop control. The extension excludes forms, editable controls, hidden content and code. Ordinary page text may still be private. Translations are inserted into the page DOM and can be read by that site. Avoid sensitive pages.
- The current snapshot processes rendered text in the top-level document. It skips blocks over 1,100 UTF-8 bytes and sends up to eight blocks and 1,500 units per batch. Frames, shadow roots, PDF viewers and protected browser pages are outside this preview. Page changes can invalidate or remove annotations.
- A stopped translation can leave completed annotations visible. Choose **Restore** to remove them. Check that the same desktop build is running and that the selected service works before retrying.

## 简体中文

这是配套 Windows 客户端的开发预览版。它跟随桌面端的翻译服务，支持英语与简体中文互译。默认使用本地 Q4，也可选择微软翻译。

在桌面端的 **偏好设置 → 术语中心 → 个人术语** 保存中英文词对。网页和截图翻译共用这份[术语库](../README.zh-CN.md#自定义术语库)，两种引擎都支持双向匹配。修改后先点「恢复原文」，再点「翻译此页」即可更新译文。

1. 在 Gloside 中打开「设置 → 安装 Chrome 扩展」。按钮会准备扩展文件，并为当前 Windows 账户配置本机连接。点「确定」即可打开扩展文件夹。
2. 在 Chrome 地址栏打开 `chrome://extensions`，开启「开发者模式」，点击「加载已解压的扩展程序」，选择 `%LOCALAPPDATA%\Gloside\chrome\extension`。如果先前从其他目录手动加载过 Gloside，请先移除那份扩展。
3. 保持 Gloside 运行，并准备好本地翻译模型或配置微软翻译。刷新网页后点击悬浮按钮开始翻译，再点一次即可取消或恢复原文。鼠标悬停后打开「翻译设置」，可查看当前引擎并切换方向。

桌面端更新后，再点一次「安装 Chrome 扩展」更新文件，然后在 Chrome 扩展管理页重载扩展并刷新网页。移动客户端文件后也请重新配置。旧版客户端可从仓库加载 `extension` 文件夹，再参考上方 PowerShell 命令，使用实际扩展 ID 和当前运行的 `gloside.exe` 路径注册。移除连接时运行带 `-Unregister` 的命令，并在 Chrome 中移除扩展。

扩展仅处理当前页面的主文档，排除表单、可编辑控件、隐藏内容与代码。每批最多 8 段、合计 1500 个 UTF-16 单位，单段超过 1100 个 UTF-8 字节会跳过。受保护页面、内嵌框架及部分特殊布局不支持。扩展将原文和方向发给本机翻译程序，不持久保存翻译记录。微软模式下，桌面端会将网页文字发给 Azure，可能产生费用。扩展不接触密钥。普通正文仍可能含隐私，插入页面的译文也可被该网站读取，请避开敏感页面。

### 悬浮按钮

扩展更新后请重新加载扩展，再刷新原有网页。允许访问的 HTTP 和 HTTPS 网页会自动显示悬浮球。若网站访问权限设为「点击时」，对应网站需要手动打开。拖动悬浮球或面板标题栏即可移动，刷新和打开其他网站时沿用上次的相对位置。

在面板底部的「界面语言」选择「跟随 Chrome」（默认）、「简体中文」或「English」。各标签页的悬停提示和面板会同步切换，保留当前翻译方向和已有译文。扩展只在本机保存界面语言和悬浮球位置，不保存网址或正文。

悬停不会读取正文。单击悬浮球或面板的「翻译此页」会使用桌面端当前引擎翻译，微软模式会将文字发送给微软。可先打开设置核对引擎。翻译中显示进度环，已有译文时显示对勾。也可以聚焦悬浮球后按 Tab 进入设置，或点击工具栏图标打开面板。点「−」或在面板中按 Esc 可收起面板，保留译文并继续当前任务。

## Offline checks

With Node.js, playwright-core and a compatible Chromium available, run `node extension/tests/offline.cjs` from the repository root. Optionally set CHROMIUM_PATH to the installed Chromium executable. These tests use synthetic DOM and native-port fixtures. They do not register an extension or contact the desktop model. Run `cargo test --bin gloside bridge::tests` on Windows for native framing, validation and private-pipe tests.
