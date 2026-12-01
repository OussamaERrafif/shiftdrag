<div align="center">

<img src="docs/assets/mark.svg" width="72" height="72" alt="ShiftDrag logo">

# ShiftDrag for Windows

**Convert files while you drag them on Windows.**

Drag a file from Explorer, tap **Shift**, and drop it onto a format. ShiftDrag runs locally and keeps your originals.

[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?logo=windows)](#getting-started)
[![Tauri / Rust](https://img.shields.io/badge/Tauri-Rust-7952F5)](docs/DEVELOPMENT.md)
[![Local processing](https://img.shields.io/badge/Processing-local-58794B)](docs/PRIVACY.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-F97336)](LICENSE)

[**Download for Windows**](https://github.com/OussamaERrafif/shiftdrag/releases) · [How to use it](#convert-your-first-file) · [Supported formats](docs/FORMATS.md) · [Report a bug](https://github.com/OussamaERrafif/shiftdrag/issues/new/choose)

<img src="docs/assets/product-hunt/01-convert.png" width="1050" alt="ShiftDrag’s Convert wheel with JPG selected. Drag a file from Explorer, tap Shift, and drop it on a format.">

</div>

ShiftDrag is free and open source. Use **Alt** to edit an image or **Ctrl** to put files on the floating shelf. The app runs from the system tray and processes files on your PC without an account or uploads.

## Getting started

1. Download `ShiftDrag-Windows.zip` from [GitHub Releases](https://github.com/OussamaERrafif/shiftdrag/releases).
2. Extract the whole ZIP on **Windows 10 or 11 (64-bit)** with WebView2. Keep the `engines` folder next to `ShiftDrag.exe`.
3. Open **ShiftDrag.exe** and select **Help** in the sidebar for the illustrated guide.

The v0.3.0 preview executable is unsigned. GitHub Releases provides a SHA-256 checksum for the ZIP. FFmpeg and LibreOffice can be added for more formats. [Supported formats and requirements](docs/FORMATS.md)

Working from a clone? See [Build and run from source](#build-and-run-from-source).

## Convert your first file

1. Open **Workspace** and click **Choose files**, or drop a PNG onto **Drop files here**.
2. Select **JPG** on the Convert wheel. You can also use the arrow keys and press **Enter**.
3. Open **Activity** and click **Show in Explorer** on the completed conversion. For a source named `sunset.png`, look for `sunset-converted.jpg` alongside it.

<p align="center">
  <img src="frontend/assets/help/workspace.png" width="820" alt="Workspace with the Choose files button, drop area, Quick tools, and Activity in the sidebar">
  <br>
  <sub>Choose files in the workspace to open the Convert wheel.</sub>
</p>

To save future outputs in one folder, open **Settings → Choose output folder…** and click **Save preferences**. Conversions and edits keep originals and add a number if the output name is taken. **Move to…** moves original files. While a cancellable job is running, **Activity → Cancel current job** stops the job and keeps files it already finished.

## One gesture, three wheels

1. Start dragging files from Explorer or your desktop.
2. Tap **Shift**, **Alt**, or **Ctrl** while holding the mouse.
3. Release the key, hover over a segment, and drop to apply it.

| Key | Wheel | Examples |
|---|---|---|
| **Shift** | Convert | PNG → JPG, video → MP4, PDF → images |
| **Alt** | Tools | Resize, crop, watermark, trim, mute, organize PDF pages |
| **Ctrl** | Actions | Copy files or paths, float on the shelf, reveal, copy or move |
| **Page Up / Page Down** | More options | Browse pages of up to eight segments during a drag |
| **Esc** or center drop | Cancel | Dismiss without applying an operation |

To practice, open **Workspace → Test the drag** and drag the sample. Its wheel opens automatically. When you open a wheel from Workspace, you can also scroll or click the arrows to browse more pages.

## Crop an image

1. Choose or drop an image in Workspace, press **Alt** on the wheel, and select **Crop**.
2. Drag a rectangle over the area to keep. For exact coordinates, edit **Left**, **Top**, **Width**, and **Height** in pixels.
3. Click **Save cropped copy** to create a PNG. If you selected multiple images, ShiftDrag uses the same pixel rectangle for the batch.

<img src="frontend/assets/help/crop-editor.png" width="760" alt="Crop dialog showing a rectangle over the image preview, four pixel fields, and the Save cropped copy button">

## Keep files on the floating shelf

1. Drag files in Explorer, tap **Ctrl**, and drop onto **Float**. You can also open **Shelf → Open floating shelf** and drop files directly into the window.
2. Drag a filename from the shelf into Explorer or another app that accepts files.
3. Click **Remove** to clear the row and leave the original where it is. The shelf lasts for the current session.

<img src="frontend/assets/help/floating-shelf.png" width="340" alt="Floating shelf with a draggable sunset.png row and its Remove button">

## Use the system tray

Closing or minimizing the main window leaves ShiftDrag running. Click its icon in the Windows notification area to reopen it. If the icon is hidden, look under the taskbar chevron. Right-click the icon to open the shelf, **Pause / resume shortcuts**, or **Quit ShiftDrag**.

## What you can do

- **Images:** convert, compress, resize, visually crop, rotate, flip, watermark, build collages, flatten transparency, and create PDFs.
- **Audio and video:** convert, trim, compress, normalize, mute, extract audio or frames, change speed, join, and split with local FFmpeg.
- **PDFs:** render every page, extract selectable text, merge, split, reorder, duplicate, rotate, and remove document metadata with an optional bundled PDF engine.
- **Everyday files:** convert text and subtitles, create or safely extract ZIP archives, and keep file references on a floating shelf.
- **Office:** convert supported documents, spreadsheets, and presentations with LibreOffice.

## Build and run from source

Build on **Windows 10/11** with stable Rust for MSVC, Microsoft C++ Build Tools with a Windows SDK, and WebView2.

```powershell
git clone https://github.com/OussamaERrafif/shiftdrag.git
cd shiftdrag
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1
.\build\ShiftDrag.exe
```

Alternatively, double-click **Start ShiftDrag.cmd** to build if needed and open the app. A source build supports basic image, text, subtitle, ZIP, and image-to-PDF operations immediately.

## Enable additional formats

| Engine | Enables | Setup |
|---|---|---|
| FFmpeg + ffprobe | Audio, video, WebP, and AVIF | Install separately. Use PATH, `C:\ffmpeg\bin`, or the FFmpeg executable override in Settings. |
| PDFium | PDF rendering, extraction, page tools | Run [`bundle-pdf-engine.ps1`](docs/DEVELOPMENT.md#optional-pdf-engine) |
| LibreOffice | Office document conversions | Install separately and configure `soffice.exe` in Settings if needed |

Keep the optional `engines` directory beside `ShiftDrag.exe`. Codec support depends on the installed FFmpeg build.

## Documentation

| Guide | Contents |
|---|---|
| [User guide](docs/USER_GUIDE.md) | Gestures, tray, shelf, settings, outputs, and limitations |
| [Formats and tools](docs/FORMATS.md) | Supported families, dependencies, and gaps |
| [Development](docs/DEVELOPMENT.md) | Build, PDF bundling, packaging, and repository layout |
| [Architecture](docs/ARCHITECTURE.md) | Native UI, drag lifecycle, conversion pipeline, local engines |
| [Testing](docs/TESTING.md) | Automated checks, manual QA, and known verification limits |
| [Performance](benchmarks/PERFORMANCE.md) | Historical benchmarks and how to benchmark the Rust build |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | Missing engines, tray behavior, drag issues, and diagnostics |
| [Privacy](docs/PRIVACY.md) | Local processing, settings, logs, and temporary files |
| [Screenshots](docs/SCREENSHOTS.md) | Actual app captures and reference provenance |
| [Logo and brand assets](docs/BRAND.md) | Vector source, Windows icons, colors, and regeneration |
| [Changelog](CHANGELOG.md) | Release history |
| [Research](research/RESEARCH.md) | Website crawl, reference screenshots, demo observations |

## Contributing

Bug reports, reproducible examples, and focused improvements are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for setup and review expectations. For security-sensitive reports, see [SECURITY.md](SECURITY.md).

## Credits and license

Inspired by [Tangerine for Mac](https://tangerineformac.com/) and its [drag-and-convert demo](https://x.com/th2049/status/2111477585461039241). ShiftDrag is an independent Windows implementation with its own code and branding, with no affiliation or endorsement implied. It does not claim full feature parity.

Original project code and documentation are available under the [MIT license](LICENSE). Dependencies and reference captures retain their respective licenses and rights; see [third-party notices](THIRD_PARTY_NOTICES.md).
