$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = $PSScriptRoot
$build = Join-Path $root 'build'
$exe = Join-Path $build 'ShiftDrag.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw 'Run build.ps1 first.' }
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$final = Join-Path $dist 'ShiftDrag-Windows.zip'
$stage = Join-Path $dist ([Guid]::NewGuid().ToString('N') + '.zip')
$archive = [IO.Compression.ZipFile]::Open($stage, [IO.Compression.ZipArchiveMode]::Create)
function Add-PortableFile([string]$Source, [string]$Entry) {
    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $archive, $Source, "ShiftDrag/$Entry", [IO.Compression.CompressionLevel]::Optimal
    ) | Out-Null
}
try {
    Add-PortableFile $exe 'ShiftDrag.exe'
    Add-PortableFile (Join-Path $root 'LICENSE') 'LICENSE'
    Add-PortableFile (Join-Path $root 'THIRD_PARTY_NOTICES.md') 'THIRD_PARTY_NOTICES.md'
    Add-PortableFile (Join-Path $root 'docs\PORTABLE_README.md') 'README.md'
    $launcher = $archive.CreateEntry('ShiftDrag/Start ShiftDrag.cmd')
    $writer = [IO.StreamWriter]::new($launcher.Open(), [Text.Encoding]::ASCII)
    try {
        $writer.WriteLine('@echo off')
        $writer.WriteLine('start "" "%~dp0ShiftDrag.exe"')
    } finally { $writer.Dispose() }

    $engines = Join-Path $build 'engines'
    foreach ($name in @('pdfium.dll', 'PDFium-LICENSE.txt')) {
        $file = Join-Path $engines $name
        if (Test-Path -LiteralPath $file) { Add-PortableFile $file "engines/$name" }
    }
    $notices = Join-Path $engines 'PDFium-licenses'
    if (Test-Path -LiteralPath $notices) {
        Get-ChildItem -LiteralPath $notices -File -Recurse | ForEach-Object {
            $relative = $_.FullName.Substring($notices.Length + 1).Replace('\', '/')
            Add-PortableFile $_.FullName "engines/PDFium-licenses/$relative"
        }
    }
} finally { $archive.Dispose() }
Move-Item -LiteralPath $stage -Destination $final -Force
$checksum = "$final.sha256"
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $final).Hash.ToLowerInvariant()
[IO.File]::WriteAllText($checksum, "$hash  $([IO.Path]::GetFileName($final))`n", [Text.Encoding]::ASCII)
Get-Item -LiteralPath $final, $checksum | Select-Object FullName, Length
