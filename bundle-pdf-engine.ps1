param([ValidateSet('x64', 'arm64', 'x86')][string]$Architecture)

$ErrorActionPreference = 'Stop'
if (-not $Architecture) {
    $Architecture = switch ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
        'Arm64' { 'arm64' }
        'X86' { 'x86' }
        default { 'x64' }
    }
}
$release = '8179'
$hashes = @{
    x64   = '836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6'
    arm64 = '9c659bf0cd9bdefcbf7ec0e4b1675c2961e0fdfd4ce097b411efd9742832fe06'
    x86   = 'bffb1e3a9410dd4a718085d5353e4063b77ccb15f005129f3d0fdfeb1cb2e312'
}
$asset = "pdfium-win-$Architecture.tgz"
$download = Join-Path $PSScriptRoot 'build\downloads'
$destination = Join-Path $PSScriptRoot 'build\engines'
New-Item -ItemType Directory -Force -Path $download, $destination | Out-Null
$archive = Join-Path $download "pdfium-$release-$Architecture.tgz"
if (-not (Test-Path -LiteralPath $archive) -or (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne $hashes[$Architecture]) {
    $url = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$release/$asset"
    & curl.exe --fail --silent --show-error --location --retry 2 --output $archive $url
    if ($LASTEXITCODE -ne 0) { throw 'Could not download PDFium.' }
}
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne $hashes[$Architecture]) {
    throw 'The PDFium archive checksum did not match the pinned release.'
}
$work = Join-Path $download "pdfium-$release-$Architecture"
New-Item -ItemType Directory -Force -Path $work | Out-Null
& tar.exe -xzf $archive -C $work
if ($LASTEXITCODE -ne 0) { throw 'Could not extract PDFium.' }
Copy-Item -LiteralPath (Join-Path $work 'bin\pdfium.dll') -Destination (Join-Path $destination 'pdfium.dll') -Force
Copy-Item -LiteralPath (Join-Path $work 'LICENSE') -Destination (Join-Path $destination 'PDFium-LICENSE.txt') -Force
$notice = Join-Path $work 'licenses'
if (Test-Path -LiteralPath $notice) {
    $licenses = Join-Path $destination 'PDFium-licenses'
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    Get-ChildItem -LiteralPath $notice -Force | Copy-Item -Destination $licenses -Recurse -Force
}
Write-Output "Bundled PDFium in $destination"
