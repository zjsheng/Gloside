# Gloside privacy policy

[简体中文](privacy.zh-CN.md) · [Code signing policy](code-signing.md)

## Screen and page text

Gloside runs screen capture and OCR on your PC. Offline translation also runs on your PC and is the default. In capture mode, **Copy text** runs local OCR. The Chrome preview extension reads page text when you request a translation, then passes it to the Windows app through the local native host. Translations inserted into the page may be visible to that website.

## Network requests

If you enable Microsoft Translator with your own Azure key, requested translations send recognized screen text or selected web page text to Microsoft Azure. The connection test sends the sample “Hello”. Screenshots stay on your PC. Switching to Offline stops future cloud translation requests. Microsoft describes how it processes translation text in its [Azure Translator data and privacy documentation](https://learn.microsoft.com/legal/cognitive-services/translator/data-privacy-security).

Initial setup and optional terminology pack downloads contact the upstream providers when you request a download. Those requests retrieve files and carry ordinary connection information, such as your IP address. They do not include screen or page text. Gloside does not send usage analytics.

## Local storage and controls

- Translation caching is off by default. When enabled, source text and translations are kept in process memory. Turning the setting off or quitting Gloside clears the cache.
- Settings, personal terminology and downloaded components are kept locally. Personal terms are stored in plain text under the Gloside data directory. You can edit or remove them in Term center. The Chrome extension stores its interface language and button position in Chrome.
- The Azure key and region are stored in Windows Credential Manager for your account. Use **Settings → Translation service → API key → Delete key** to remove them. Switching engines or uninstalling the app by itself leaves the credential in place.
- Copy actions place the selected image or text in the Windows clipboard. Windows manages any clipboard history or syncing you have enabled. Uninstalling Gloside leaves user settings and downloads available for reuse. The standard data directory is `%LOCALAPPDATA%\Gloside`.
