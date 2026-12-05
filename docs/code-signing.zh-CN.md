# Gloside 代码签名政策

[English](code-signing.md) · [隐私说明](privacy.zh-CN.md) · [Windows 下载](https://github.com/zjsheng/Gloside/releases)

Gloside 正在准备通过 [SignPath.io](https://about.signpath.io/) 和 [SignPath Foundation](https://signpath.org/) 为 Windows 版本签名。当前公开预览版未签名，可使用发布页上的 SHA-256 清单校验下载。

## 签名流程

Windows 安装包和便携包由 GitHub 托管的运行器从公开仓库构建。构建记录包含对应的源码提交和未签名产物。正式签名将验证构建来源，每次发布的签名申请都由维护者人工批准。计划签名的文件包括 Gloside 主程序、OCR 工作进程和 Windows 安装程序。签名启用后，便携包将包含已签名的 Gloside 程序文件。

## 维护职责

| 角色 | 维护者 | 职责 |
| --- | --- | --- |
| 作者 | [zjsheng](https://github.com/zjsheng) | 维护仓库源码和发布构建脚本。 |
| 审查者 | [zjsheng](https://github.com/zjsheng) | 审查外部贡献，包括构建流程和打包脚本的变更，再合并。 |
| 签名批准者 | [zjsheng](https://github.com/zjsheng) | 在批准每次发布签名之前，核对源码提交和构建产物。 |

维护者应为代码仓库和 SignPath 账号启用多因素身份验证。Gloside 对本地和微软翻译数据的处理方式见[隐私说明](privacy.zh-CN.md)。
