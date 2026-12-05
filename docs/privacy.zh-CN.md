# Gloside 隐私说明

[English](privacy.md) · [代码签名政策](code-signing.zh-CN.md)

## 截图和网页文字

Gloside 在本机截图和识别文字。默认的离线翻译也在本机执行。截图模式下，「复制文本」只执行本地 OCR。Chrome 预览扩展在你主动翻译时读取网页文字，并通过本机连接交给 Windows 应用。插入网页的译文可能被当前网站读取。

## 网络请求

使用自己的 Azure 密钥启用微软翻译后，Gloside 会把这次请求中的截图识别文字或网页文字发给 Microsoft Azure。测试连接时会发送示例文字「Hello」。截图图像保留在本机。切回离线模式后，后续翻译将停止向微软发送文字。微软对翻译文本的处理方式见 [Azure 翻译的隐私与安全说明](https://learn.microsoft.com/legal/cognitive-services/translator/data-privacy-security)。

首次配置模型和下载可选行业词库时，只有在你请求下载后，Gloside 才会连接对应的上游服务。下载请求包含 IP 地址等普通连接信息，不包含截图或网页中的文字。Gloside 不发送使用统计。

## 本地保存和管理

- 翻译缓存默认关闭。启用后，原文和译文暂存在程序内存中。关闭缓存或退出程序会清空缓存。
- 偏好设置、个人术语和下载组件保留在本机。个人术语以明文保存在 Gloside 数据目录，可在术语中心修改或删除。Chrome 扩展在浏览器中保存界面语言和悬浮按钮位置。
- Azure 密钥和区域保存在当前 Windows 用户的凭据管理器中。可通过「设置 → 翻译服务 → API 密钥 → 删除密钥」移除。仅切换翻译引擎或卸载应用时，凭据会保留。
- 复制操作会把选中的截图或文本放到 Windows 剪贴板。剪贴板历史和跨设备同步取决于 Windows 设置。卸载 Gloside 后，用户设置和下载会保留，方便重新安装时使用。默认数据目录是 `%LOCALAPPDATA%\Gloside`。
