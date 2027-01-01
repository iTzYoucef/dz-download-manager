<p align="center"><img src="assets/icon128.png" alt="A fennec fox on green glass" width="96"></p>
<h1 align="center">Dz Download Manager</h1>
<p align="center">A free download manager for Windows, made in Algeria. Files, videos and torrents, with a browser extension.</p>
<p align="center"><a href="https://github.com/iTzYoucef/dz-download-manager/releases/latest"><b>Download for Windows</b></a> · <a href="#بالدارجة">بالدارجة</a></p>

![The main window with six downloads](docs/main.png)

## What it does

- **Faster downloads.** Each file is fetched over up to 8 connections at once (adjustable), and interrupted downloads continue where they stopped if the server allows it.
- **Browser extension** for Chrome, Edge, Brave and other Chromium browsers. Downloads go to the app, and a button on videos lets you pick the quality.
- **Videos** from the many sites [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports, or only their sound as MP3.
- **Torrents and magnet links.** Choose which files to download. Uploading stops when the download finishes.
- **Organised.** Categories, a daily schedule, speed limits for everything or for one download, and "turn off the computer when finished".
- **English and Algerian Arabic**, light and dark.
- No ads, no account, no trial.

| Torrents | Arabic, dark |
| --- | --- |
| ![Choosing files of a torrent](docs/torrent.png) | ![The window in Arabic with the dark theme](docs/arabic-dark.png) |

## Install

Needs 64-bit Windows 10 or 11, with [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (already part of Windows 11).

1. Download the ZIP from the [latest release](https://github.com/iTzYoucef/dz-download-manager/releases/latest) and extract it to a folder you will keep, for example `C:\Apps`.
2. Run `dzdm.exe`. The app is not code-signed, so Windows SmartScreen may warn about it: choose **More info**, then **Run anyway**. To check the file first, compare it with `SHA256SUMS.txt` in the release.
3. Connect the browser: open `chrome://extensions` (or `edge://extensions`), turn on **Developer mode**, press **Load unpacked** and choose the `extension` folder next to `dzdm.exe`.
4. For videos from websites, install yt-dlp, which brings FFmpeg with it, then restart the app:

   ```powershell
   winget install yt-dlp.yt-dlp
   ```

   You can also put `yt-dlp.exe` and `ffmpeg.exe` next to `dzdm.exe`.

To open torrents here by default, press **Make default** at the first start or in Options. If another app already has them, Windows asks you to confirm in its settings.

**Update:** exit the app from the tray icon, replace the folder's contents, start it again and press **Reload** on the extension.

**Remove:** turn off "Start with Windows" in Options, exit from the tray, then delete the folder and `%LOCALAPPDATA%\DzDownloadManager`. Remove the extension in the browser.

## Good to know

- Videos protected by DRM (Netflix and similar) cannot be downloaded.
- Firefox is not supported yet.
- While a torrent downloads, the app uploads to other people at up to 100 KB/s, and they can see your IP address, as with any torrent app.
- The extension asks for access to all sites and to cookies because it has to notice videos and pass your session to the app for files that need a login. It talks only to the app on your computer. Nothing is sent to the author.
- Download only what you have the right to download.

## Build it

You need [Rust](https://rustup.rs) with the `stable-x86_64-pc-windows-gnu` toolchain and MinGW-w64 in `PATH`.

```powershell
cargo test
.\build.ps1
```

The result is in `dist\DzDM`. Releases are built by [GitHub Actions](.github/workflows/build.yml) from the tagged source.

| Folder | Contents |
| --- | --- |
| `src` | The app (Rust, [tao](https://github.com/tauri-apps/tao) + [wry](https://github.com/tauri-apps/wry), [librqbit](https://github.com/ikatson/rqbit) for torrents) and `dzdm-host`, which links it to the browser |
| `ui` | The window: plain HTML, CSS and JavaScript |
| `extension` | The browser extension (Manifest V3) |
| `tests` | Download and torrent tests against local servers |

Found a problem? [Open an issue](https://github.com/iTzYoucef/dz-download-manager/issues).

## بالدارجة

<div dir="rtl">

برنامج تحميل مجاني لـ Windows، مصنوع في الجزائر. يحمّل الملفات والفيديوهات والتورنت، ومعاه إضافة للمتصفح.

1. حمّل ملف ZIP من [آخر إصدار](https://github.com/iTzYoucef/dz-download-manager/releases/latest) وفكّو في مجلد تخلّيه دايما.
2. حلّ `dzdm.exe`. التطبيق ماشي موقّع، على هذا Windows يقدر يبيّن تحذير: اضغط **More info** ثم **Run anyway**.
3. في المتصفح حلّ `chrome://extensions`، فعّل **Developer mode**، اضغط **Load unpacked** واختار مجلد `extension`.
4. لفيديوهات المواقع، ثبّت yt-dlp بهذا الأمر وعاود حلّ التطبيق: `winget install yt-dlp.yt-dlp`

باه تبدّل اللغة للعربية: قائمة **View** ثم **العربية**.

</div>

## License

[MIT](LICENSE). The libraries inside the app keep their own licenses, listed in `THIRD-PARTY-LICENSES.txt` in each release.
