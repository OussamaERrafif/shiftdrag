# Testing and verification

## Automated checks

```powershell
.\bundle-pdf-engine.ps1
.\build.ps1
$env:SHIFTDRAG_REQUIRE_ENGINES = 'pdf,media,office'
$test = Start-Process .\build\ShiftDrag.exe -ArgumentList '--self-test' -WorkingDirectory (Get-Location).Path -WindowStyle Hidden -Wait -PassThru
Get-Content .\test-results\latest.txt
if ($test.ExitCode -ne 0) { throw 'Self-tests failed.' }
node --test scripts/frontend.test.mjs
```

The suite creates disposable fixtures in timestamped directories under `test-results/`. Cargo runs the same functional suite in a temporary directory.

| Area | Assertions |
|---|---|
| Shortcut and wheel | Repeat suppression, stable same-mode changes, pagination, and center cancel |
| Images | Readable formats, crop and resize dimensions, rotation, flip pixels, background, watermark, collage, and metadata |
| Outputs | Concurrent name collisions, original preservation, cancellation, and cleanup on failure |
| Text and ZIP | Subtitle timing, Unicode and HTML, ZIP extraction, and unsafe-path rejection |
| PDF | 300 DPI rendering, text extraction, DOCX and EPUB structure, page manipulation, metadata, and compression |
| Media | Image/audio/video codecs, trim, channel conversion, waveform, bleep, speed, redaction, split/join, and compressed packet hashes |
| Office | Document, spreadsheet, TSV, and presentation conversion |

## Interactive Windows smoke test

```powershell
.\build.ps1
cargo build --manifest-path src-tauri/Cargo.toml --locked --example native_input
node scripts/windows-ui-smoke.mjs build/ShiftDrag.exe src-tauri/target/debug/examples/native_input.exe
```

Run this from an interactive Windows session after quitting other ShiftDrag instances. The test launches a temporary WebView2 profile and uses synthetic files for conversion, crop, shelf, and settings. It checks that Help can load all four screenshots and navigate to a topic and the Activity page. The native driver checks minimize, close, and reopen. It also checks that Shift opens the wheel during a shelf drag, that modifiers change the wheel while the mouse is held, and that dropping on JPEG creates a readable result. Omit the driver argument to run the WebView checks without sending Windows mouse or keyboard input.

## Manual checks for changes to input or rendering

1. Drag a disposable image from Explorer, tap and release Shift, then drop on JPEG. Open the output and confirm the original is intact.
2. Repeat while holding a modifier to generate key repeats. Switch between Shift, Alt, and Ctrl, page with Page Up and Page Down, and test center drop and Escape.
3. Repeat near the edges of each display and across displays with different scaling.
4. Use the file picker, the visual crop editor, and the in-app drag test. Verify the output dimensions.
5. Minimize or close the workspace and reopen it from the tray. Pause shortcuts and quit from the tray menu.
6. Drop files onto the floating shelf. Drag them back into Explorer. Verify Copy and Copy path from the Actions wheel.

The [benchmark report](../benchmarks/PERFORMANCE.md) includes historical results and a command to run the same fixtures against the current engine.
