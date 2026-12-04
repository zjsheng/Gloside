# Gloside for Chrome · Developer preview

[简体中文](#简体中文)

This Manifest V3 extension places English or Simplified Chinese beside the current page's original text. It uses the running Windows app's local translation engine. No API key is needed.

## Setup on Windows

1. Build the Windows application and prepare its local translation model and runtime. Keep the desktop app running. See the [engine notes](../docs/engine.md).
2. Open `chrome://extensions`, enable Developer mode and select **Load unpacked**. Choose this repository's **extension** directory. Copy the extension ID shown on the card.
3. From the repository root in PowerShell, run the command below. Replace the placeholder with the exact ID from Chrome. The default binary is the release build. If you use a different build, add `-ExePath 'path\to\gloside.exe'` and run that same binary on the desktop.

```powershell
.\tools\register-chrome.ps1 -ExtensionId '<extension-id>'
```

4. On a normal web page, click Gloside in Chrome's toolbar, choose the direction and select **Translate page**. **Restore** cancels pending work and removes inserted translations. Closing the panel also restores the page. On a dynamically updated page, translate again to refresh the snapshot.

Registration writes a native host manifest under the current user's local application data and an HKCU Chrome native messaging entry. It allows only the specified extension ID. Register again after moving the executable or changing the extension ID. To remove registration, run `.\tools\register-chrome.ps1 -Unregister`. Remove the unpacked extension in Chrome separately.

## Privacy and limits

- Only a toolbar click grants temporary access to the active tab. The panel waits for a second, explicit translation action. The extension uses activeTab, scripting and nativeMessaging. It has no persistent site permissions or translation cache.
- Only text and the direction go to the local host. The extension excludes forms, editable controls, hidden content and code. Ordinary page text may still be private. Translations are inserted into the page DOM and can be read by that site. Avoid sensitive pages.
- The current snapshot processes rendered text in the top-level document. It skips blocks over 1,100 UTF-8 bytes and sends up to eight blocks and 1,500 units per batch. Frames, shadow roots, PDF viewers and protected browser pages are outside this preview. Page changes can invalidate or remove annotations.
- A stopped translation can leave completed annotations visible. Choose **Restore** to remove them. Check that the same desktop build is running and that local translation works before retrying.

## 简体中文

这是配套 Windows 客户端的开发预览版。它使用桌面端的本地模型，支持英语与简体中文互译，无需 API Key。

1. 按[引擎说明](../docs/engine.md)准备本地翻译模型和运行库，启动桌面客户端。
2. 打开 Chrome 扩展管理页，启用开发者模式，点击「加载已解压的扩展程序」，选择仓库中的 extension 文件夹，复制扩展 ID。
3. 在仓库根目录运行上方 PowerShell 命令，用实际 ID 替换占位符。默认使用 release 版，其他版本请用 -ExePath 指定正在运行的 gloside.exe。脚本只在当前 Windows 账户注册该扩展 ID。移动程序或更换 ID 后需重新注册。卸载时先运行上方带 -Unregister 的命令，再从 Chrome 移除扩展。
4. 打开普通网页，点击工具栏的 Gloside，选择方向再点「翻译此页」。点击「恢复原文」或关闭面板可取消后续处理并移除译文。页面动态更新后可再次翻译。

扩展仅处理当前页面的主文档，排除表单、可编辑控件、隐藏内容与代码。每批最多 8 段、合计 1500 个 UTF-16 单位，单段超过 1100 个 UTF-8 字节会跳过。受保护页面、内嵌框架及部分特殊布局不支持。原文和方向只发给本机翻译程序，扩展不持久保存翻译记录。普通正文仍可能含隐私，插入页面的译文也可被该网站读取，请避开敏感页面。

## Offline checks

With Node.js, playwright-core and a compatible Chromium available, run `node extension/tests/offline.cjs` from the repository root. Optionally set CHROMIUM_PATH to the installed Chromium executable. These tests use synthetic DOM and native-port fixtures. They do not register an extension or contact the desktop model. Run `cargo test --bin gloside bridge::tests` on Windows for native framing, validation and private-pipe tests.
