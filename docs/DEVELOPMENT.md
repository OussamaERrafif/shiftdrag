# Development

## Prerequisites

Build on Windows 10 or 11 with stable Rust targeting MSVC, the Microsoft C++ Build Tools and a Windows SDK, WebView2, and PowerShell. The frontend is served from the files embedded by Tauri. Node.js 22 runs the frontend checks. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)

## Compile and launch

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1
.\build\ShiftDrag.exe
```

Use `-DebugBuild` for a debug build. The repository launcher builds when the executable is missing. Quit ShiftDrag from its tray menu before replacing a running executable.

## Optional PDF engine

```powershell
.\bundle-pdf-engine.ps1
```

The script downloads the pinned PDFium release for the host architecture, verifies the archive's SHA-256 checksum, and copies DLL and licensing files to `build\engines`. Pass `-Architecture x64`, `arm64`, or `x86` for another target. Run again after switching architectures. For a direct Cargo run, set `SHIFTDRAG_PDFIUM` to the absolute path of the DLL or copy it to an `engines` directory beside the executable. [Pinned PDFium release](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8179)

## Optional media and Office engines

ShiftDrag checks Settings overrides, the executable's `engines` folder, common Windows installation paths, and PATH. Keep `ffprobe.exe` beside FFmpeg or on PATH for video speed and join. Office conversion uses `soffice.exe` from LibreOffice.

## Verify

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
node --test scripts/frontend.test.mjs
python scripts/check-docs.py
```

Run the packaged executable with `--self-test` to produce a report in `test-results/latest.txt`. Set `SHIFTDRAG_REQUIRE_ENGINES=pdf,media,office` to fail when any engine is missing. See [testing](TESTING.md).

## Package

```powershell
.\bundle-pdf-engine.ps1
.\build.ps1
.\package.ps1
```

The portable archive is written to `dist/ShiftDrag-Windows.zip`, with its checksum in `dist/ShiftDrag-Windows.zip.sha256`. It includes the executable, launcher, documentation, and PDFium when present in `build/engines`. Install FFmpeg and LibreOffice separately.

## Repository map

| Path | Purpose |
|---|---|
| `src-tauri/src/desktop.rs` and `src-tauri/src/desktop/` | Tauri commands, tray, job state, and wheel |
| `src-tauri/src/windows_native.rs` | Win32 input hooks, Explorer integration, and Windows image decoder fallback |
| `src-tauri/src/engine.rs` and `src-tauri/src/engine/` | Engine discovery, conversion, cancellation, and safe output |
| `src-tauri/src/catalog.rs` | File families and context-sensitive operations |
| `src-tauri/src/self_test.rs` | Functional checks for the CLI and Cargo |
| `frontend/` | Workspace, radial wheel, crop editor, shelf, and drag lab |
| `src-tauri/examples/benchmark.rs` | Image and media benchmarks |
| `assets/brand/` and `docs/assets/mark.svg` | Exported icons and logo source |
