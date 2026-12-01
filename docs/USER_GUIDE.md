# ShiftDrag user guide

[Back to the project](../README.md) · [Formats](FORMATS.md) · [Setup and build](DEVELOPMENT.md) · [Troubleshooting](TROUBLESHOOTING.md)

ShiftDrag is a local Windows file converter built with Tauri and Rust. For a first conversion, cropping, or the floating shelf, open **Help** in ShiftDrag or follow the [illustrated walkthrough](../README.md#convert-your-first-file).

## Run

From the repository root, double-click **Start ShiftDrag.cmd**, or build first and run **build/ShiftDrag.exe**. In a portable package, use its launcher or `ShiftDrag.exe`. Keep the optional `engines` folder beside the executable. Minimizing or closing the window hides it from the taskbar and leaves the app in the system tray. Click its tray icon to reopen it. Right-click the icon to quit or pause shortcuts.

ShiftDrag runs on Windows 10 or 11 with WebView2. See the [build prerequisites](DEVELOPMENT.md#prerequisites) to compile from source.

## The gesture

1. Start dragging one or more real files from Explorer or the desktop.
2. While holding the mouse, tap **Shift** for conversions, **Alt** for file tools, or **Ctrl** for file actions.
3. Release the key, move onto a wheel segment, and release the mouse.

The menu stays open after releasing the key. Dropping in the center cancels; Escape dismisses the menu. Up to eight options appear per page. Use **Page Up / Page Down during a drag** to reach more tools; when browsing, you can also scroll or click the page arrows. The menu moves inward near screen edges. Dragging between elevated and non-elevated applications is subject to Windows restrictions.

You can also choose files or drop them onto the workspace. In that mode, click a segment or use arrow keys and Enter; Shift, Alt, and Ctrl switch wheels. Passing file paths as command-line arguments opens a menu for those files. `--tray` starts with the main window hidden.

## Included

| Family | Functionality |
|---|---|
| Images | PNG, JPEG, WebP, TIFF, BMP, GIF, AVIF; image-to-PDF; JPEG compression; resize; visual crop; rotate right/left/180°; horizontal/vertical flip; half-size; grayscale; colored background; text watermark; multi-image collage; remove metadata |
| Audio | MP3, M4A, WAV, FLAC, OGG, Opus, AIFF, WMA; compress; trim; normalize; mono/stereo; timed bleep; waveform MP4 |
| Video | MP4, MOV, MKV, WebM, AVI, WMV, GIF, MP3; compress; trim; crop; mute; frame export; speed with pitch-preserving audio; join; split; rectangle redaction; remove metadata |
| PDF | All-page PNG/JPG at 300 DPI; text and basic Markdown; editable text DOCX and EPUB; compress content streams; remove document tags; merge; split; reorder, duplicate, omit, and rotate pages |
| Text/subtitles | TXT/Markdown/HTML; SRT/VTT with cue timing; subtitle text export |
| Archives | ZIP files/folders/selection; extraction with path traversal checks and entry/expanded-size limits |
| Office | LibreOffice-backed document, spreadsheet, and presentation conversions when installed |
| File actions | Clipboard files, copy paths, floating shelf, reveal in Explorer, copy to folder, move to folder |

Results save beside each source, or in the folder selected in Settings. Existing outputs are never overwritten. Conversion stages are published only on success. Cancellation removes the current partial output and keeps already completed items. Activity lists completed outputs if a later batch item fails.

The floating shelf stores references for this session. Drag a shelf row into another app. Removing a row leaves the original file untouched. Activity also lasts for the current session; settings and error diagnostics live in `%LOCALAPPDATA%/ShiftDrag`.

## Wheel appearance and drag stability

The wheel uses alpha transparency, translucent gradients, and a purple selection highlight. Turn translucency on or off in Settings.

During a file drag the wheel uses one drop surface. Holding a modifier leaves the active mode in place. Dropping in the center cancels the operation. The `wheel-diagnostics.log` file records interaction counts in the local settings folder.

Use **Test the drag** in the workspace to convert a generated sample image through the same OLE drop target. This test opens the wheel automatically, so it tests file dragging and selection without needing the global shortcut. The Explorer drag-and-key path still needs manual checking in your own workflow.

## Conversion performance

Video encoding defaults to x264 `veryfast` at CRF 22. Choose `fast` or `medium` in Settings for different speed and compression tradeoffs. Compatible mute and metadata operations copy compressed video streams, with a re-encoding fallback for incompatible streams.

The [benchmark report](../benchmarks/PERFORMANCE.md) records earlier measurements and describes how to run the same fixtures on the current build.

## Engines

- Rust handles basic image, text, subtitle, ZIP, and image-to-PDF operations.
- Audio/video and WebP/AVIF use **FFmpeg**, automatically detected from `engines/ffmpeg.exe`, `C:/ffmpeg/bin`, or PATH. Speed/join tools also use `ffprobe.exe` beside FFmpeg or on PATH. FFmpeg is installed on this development PC; it is **not redistributed in the app archive**. Set an executable override in Settings when needed. Codec availability depends on that FFmpeg build.
- PDF rendering, text extraction, and page tools use **PDFium**. Run [`bundle-pdf-engine.ps1`](DEVELOPMENT.md#optional-pdf-engine) to add it to a source or portable build.
- Install **LibreOffice** to enable Office formats. Set the path to `soffice.exe` in Settings when needed.

## Differences from Tangerine

This build does not claim the original's 275-path/26-tool parity. Missing features include photo annotation, advanced photo adjustments, automatic face/text detection, OCR, PDF-to-PowerPoint/Excel, HEIC export, TAR/GZIP/RAR handling, macOS Pages/RTFD, and AirDrop. Windows copy-to and Explorer actions replace Mac-specific actions. Shortcuts are currently fixed.

PDF text, DOCX, EPUB and Markdown exports extract selectable text, with limited layout preservation. Scanned PDFs need OCR elsewhere. PDF compression is lossless content-stream compression and may not reduce image-heavy files. Animated image imports use the first frame. Video crop/redaction use explicit pixel rectangles; redaction covers the entire clip. PDF page organization uses an explicit page list. File moves are explicit actions that move originals; conversion and editing operations keep originals.

## Verification

`build/ShiftDrag.exe --self-test` creates fixtures under `test-results` and writes `test-results/latest.txt`. See [testing](TESTING.md) for the automated checks and desktop gestures.

## Research

`research/` contains the full website screenshot, X demo screenshots, homepage and tool-page snapshots, every format tab, press information, privacy information, and an implementation feature map. Research captures are reference material and are not included in the application UI.
