param([switch]$DebugBuild)

$ErrorActionPreference = 'Stop'
$mode = if ($DebugBuild) { 'debug' } else { 'release' }
$toolchain = Join-Path $PSScriptRoot 'build\toolchain'
if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue) -and (Test-Path "$toolchain\cargo\bin\cargo.exe")) {
    $env:RUSTUP_HOME = Join-Path $toolchain 'rustup'
    $env:CARGO_HOME = Join-Path $toolchain 'cargo'
    $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
}
if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) {
    throw 'Install stable Rust for Windows MSVC, then open a new terminal and run build.ps1 again.'
}
$manifest = Join-Path $PSScriptRoot 'src-tauri\Cargo.toml'
$arguments = @('build', '--locked', '--manifest-path', $manifest, '--features', 'custom-protocol')
if (-not $DebugBuild) { $arguments += '--release' }
# Set an absolute target directory so the executable path is stable for the launcher.
$target = Join-Path $PSScriptRoot 'src-tauri\target'
$arguments += @('--target-dir', $target)
& cargo.exe @arguments
if ($LASTEXITCODE -ne 0) { throw 'The Rust build failed.' }
$out = Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Force -Path $out | Out-Null
Copy-Item -LiteralPath (Join-Path $target "$mode\shiftdrag.exe") -Destination (Join-Path $out 'ShiftDrag.exe') -Force
Write-Output "Built $out\ShiftDrag.exe"
