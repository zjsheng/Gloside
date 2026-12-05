# Gloside code signing policy

[简体中文](code-signing.zh-CN.md) · [Privacy policy](privacy.md) · [Windows releases](https://github.com/zjsheng/Gloside/releases)

Gloside is preparing Windows code signing through [SignPath.io](https://about.signpath.io/) and the [SignPath Foundation](https://signpath.org/). The public preview packages are unsigned. Their release pages provide SHA-256 checksums.

## Signing process

Gloside builds its Windows packages from the public repository on GitHub-hosted runners. The build log records the source commit and the unsigned packages. Release signing will use verified build origin and require a manual approval for each release. The intended scope is the Gloside desktop executable, OCR worker and Windows setup executable. The portable archive will carry the signed Gloside executables when signing is available.

## Responsibilities

| Role | Maintainer | Responsibility |
| --- | --- | --- |
| Author | [zjsheng](https://github.com/zjsheng) | Maintain the repository and release build scripts. |
| Reviewer | [zjsheng](https://github.com/zjsheng) | Review external contributions before merging, including workflow and packaging changes. |
| Release signing approver | [zjsheng](https://github.com/zjsheng) | Verify the source commit and review the artifact before approving a release signing request. |

Maintainers must use multi-factor authentication for repository and SignPath access. For data handling, including optional Azure Translator use, see the [Gloside privacy policy](privacy.md).
