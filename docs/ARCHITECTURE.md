# Architecture

ShiftDrag uses Tauri 2 with locally bundled HTML, CSS, and JavaScript. Rust owns file processing, job state, and Windows integrations.

```mermaid
flowchart TD
    Explorer[Explorer file drag] --> Native[Win32 input hooks and OLE]
    Native --> Wheel[Tauri wheel and drag hit testing]
    Workspace[Workspace picker or drop] --> Wheel
    Wheel --> Catalog[File family and engine catalog]
    Catalog --> Job[Operation and options]
    Job --> Engine[Rust conversion engine]
    Engine --> Output[Stage and publish]
    Output --> Activity[Progress and activity]
```

The prior settings file migrates in place at `%LOCALAPPDATA%\ShiftDrag\settings.json`. Preferences are written atomically. Activity and shelf references are retained for the session. The tray controls window visibility, shortcut suspension, and quitting. Tauri's single-instance plugin sends subsequent launch arguments to the running instance.

Windows input handling recognizes modifier presses during a drag. A native OLE drop surface sits over the transparent WebView2 wheel during a file drag. The wheel opens without taking focus, and Rust converts native drop coordinates using the monitor's scale. Wheel updates use an IPC channel and identify the current session and page. Windows shell APIs handle clipboard files, Explorer reveal, and dragging shelf entries into other programs.

The engine writes each output to a temporary directory beside the destination. Windows publishes the result with a rename that refuses to replace an existing file. Conversion jobs retain completed batch outputs and discard the active stage on error or cancellation. Copy and move preflight destinations before starting.

Rust handles images, text, subtitles, ZIP, PDF document changes, and file operations. PDFium renders and extracts text and imports pages. FFmpeg and ffprobe handle media. LibreOffice runs headless with an isolated local profile. External programs receive argument arrays and run with redirected output.
