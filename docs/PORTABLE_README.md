# ShiftDrag for Windows — portable preview

Drag. Drop. Done. A local file converter for Windows 10/11 with WebView2.

## Run

Extract the entire ZIP, then double-click **Start ShiftDrag.cmd** or **ShiftDrag.exe**. Keep the optional `engines` folder beside the executable. Minimizing or closing hides the window. Click the tray icon to reopen it or right-click it to quit.

Open **Help** in the ShiftDrag sidebar for screenshots and step-by-step instructions for your first conversion, cropping, and the floating shelf.

1. Drag one or more real files from Explorer.
2. Tap **Shift** for conversion, **Alt** for tools, or **Ctrl** for file actions.
3. Release the key, select a wheel segment, and release the mouse.

**Page Up / Page Down** browse more options during a drag. Center drop or Escape cancels. You can also choose files from the workspace and click an option. **Test the drag** uses a generated sample through the actual OLE drop target.

Conversions preserve originals and avoid replacing existing outputs. **Move to…** explicitly moves originals. The shelf and activity last for the session. Preferences and diagnostics live under `%LOCALAPPDATA%\ShiftDrag`.

## Engines

Image, text, subtitle, ZIP, and image-to-PDF operations are built in. PDF rendering, text extraction, and page tools use the optional PDFium DLL. Install FFmpeg/ffprobe and LibreOffice separately, then configure them in Settings if needed.

PDF text exports work with selectable text and preserve limited layout. Animated image input uses the first frame. Codec support depends on FFmpeg.

## Documentation and source

- [Project and screenshots](https://github.com/OussamaERrafif/shiftdrag)
- [Complete user guide](https://github.com/OussamaERrafif/shiftdrag/blob/main/docs/USER_GUIDE.md)
- [Supported formats](https://github.com/OussamaERrafif/shiftdrag/blob/main/docs/FORMATS.md)
- [Troubleshooting](https://github.com/OussamaERrafif/shiftdrag/blob/main/docs/TROUBLESHOOTING.md)
- [Privacy](https://github.com/OussamaERrafif/shiftdrag/blob/main/docs/PRIVACY.md)
- [Report a bug](https://github.com/OussamaERrafif/shiftdrag/issues/new/choose)

See `LICENSE` for original code and `THIRD_PARTY_NOTICES.md` for dependencies. ShiftDrag was inspired by [Tangerine for Mac](https://tangerineformac.com/).
