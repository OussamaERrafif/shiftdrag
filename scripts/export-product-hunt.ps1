param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\docs\assets\product-hunt'))

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$screenshots = Join-Path $root 'frontend\assets\help'
$arrow = [char]0x2192
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null

function Color([string]$Hex) {
    [System.Drawing.ColorTranslator]::FromHtml($Hex)
}

function Write-Text($Canvas, [string]$Text, [int]$Size, [int]$X, [int]$Y, [string]$Hex, [switch]$Bold) {
    $style = if ($Bold) { [Drawing.FontStyle]::Bold } else { [Drawing.FontStyle]::Regular }
    $font = [Drawing.Font]::new('Segoe UI', $Size, $style, [Drawing.GraphicsUnit]::Pixel)
    $brush = [Drawing.SolidBrush]::new((Color $Hex))
    try { $Canvas.DrawString($Text, $font, $brush, [Drawing.PointF]::new($X, $Y)) }
    finally { $font.Dispose(); $brush.Dispose() }
}

function Draw-Panel($Canvas, [int]$X, [int]$Y, [int]$Width, [int]$Height, [int]$Radius, [string]$Hex) {
    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $brush = [Drawing.SolidBrush]::new((Color $Hex))
    try {
        $arc = 2 * $Radius
        $right = $X + $Width - $arc
        $bottom = $Y + $Height - $arc
        $path.AddArc($X, $Y, $arc, $arc, 180, 90)
        $path.AddArc($right, $Y, $arc, $arc, 270, 90)
        $path.AddArc($right, $bottom, $arc, $arc, 0, 90)
        $path.AddArc($X, $bottom, $arc, $arc, 90, 90)
        $path.CloseFigure()
        $Canvas.FillPath($brush, $path)
    } finally { $path.Dispose(); $brush.Dispose() }
}

function Draw-Capture($Canvas, [string]$Name, [int]$X, [int]$Y, [int]$Width, [int]$CropHeight = 0) {
    $file = [Drawing.Image]::FromFile((Join-Path $screenshots $Name))
    try {
        $sourceHeight = if ($CropHeight) { $CropHeight } else { $file.Height }
        $height = [int]($sourceHeight * $Width / $file.Width)
        Draw-Panel $Canvas ($X - 13) ($Y - 7) ($Width + 26) ($height + 28) 19 '#dfd5f3'
        Draw-Panel $Canvas ($X - 13) ($Y - 13) ($Width + 26) ($height + 26) 19 '#ffffff'
        $target = [Drawing.Rectangle]::new($X, $Y, $Width, $height)
        $Canvas.DrawImage($file, $target, 0, 0, $file.Width, $sourceHeight, [Drawing.GraphicsUnit]::Pixel)
    } finally { $file.Dispose() }
}

function Save-Card([string]$Name, [string]$Top, [string]$Bottom, [string]$BrandColor, [scriptblock]$Content) {
    $bitmap = [Drawing.Bitmap]::new(1270, 760)
    $canvas = [Drawing.Graphics]::FromImage($bitmap)
    $bounds = [Drawing.Rectangle]::new(0, 0, 1270, 760)
    $gradient = [Drawing.Drawing2D.LinearGradientBrush]::new($bounds, (Color $Top), (Color $Bottom), 25)
    try {
        $canvas.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $canvas.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $canvas.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $canvas.FillRectangle($gradient, $bounds)
        $canvas.DrawImage($mark, 68, 57, 42, 42)
        Write-Text $canvas 'ShiftDrag' 25 112 64 $BrandColor -Bold
        & $Content $canvas
        $bitmap.Save((Join-Path $OutputDirectory $Name), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $gradient.Dispose(); $canvas.Dispose(); $bitmap.Dispose() }
}

$mark = [Drawing.Image]::FromFile((Join-Path $root 'assets\brand\icon-512.png'))
try {
    $logo = [Drawing.Bitmap]::new(240, 240)
    $canvas = [Drawing.Graphics]::FromImage($logo)
    try {
        $canvas.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $canvas.DrawImage($mark, 0, 0, 240, 240)
        $logo.Save((Join-Path $OutputDirectory 'logo.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $canvas.Dispose(); $logo.Dispose() }

    Save-Card '01-convert.png' '#171230' '#422687' '#ffffff' {
        param($canvas)
        Write-Text $canvas "Convert files`nas you drag." 74 62 192 '#ffffff' -Bold
        Write-Text $canvas "Drag a file from Explorer. Tap Shift.`nDrop it on the format you want." 28 67 396 '#e2d6ff'
        Write-Text $canvas 'Free and open source for Windows' 21 68 650 '#e2d6ff' -Bold

        $wheel = [Drawing.Image]::FromFile((Join-Path $screenshots 'convert-wheel.png'))
        try {
            Draw-Panel $canvas 695 88 475 586 28 '#241448'
            Draw-Panel $canvas 695 76 475 586 28 '#ede7fc'
            $canvas.DrawImage($wheel, 710, 102, 445, 534)
        } finally { $wheel.Dispose() }
    }

    Save-Card '02-crop.png' '#faf8ff' '#e6d9fd' '#311955' {
        param($canvas)
        Write-Text $canvas "Crop with a`nlive preview" 60 62 220 '#271840' -Bold
        Write-Text $canvas "Choose the area to keep.`nSave it as a new PNG." 26 67 397 '#523e70'
        Write-Text $canvas "Alt  $arrow  Tools  $arrow  Crop" 23 68 620 '#5732a8' -Bold
        Draw-Capture $canvas 'crop-editor.png' 473 88 716
    }

    Save-Card '03-shelf.png' '#efe8ff' '#d6c7fc' '#311955' {
        param($canvas)
        Write-Text $canvas "Keep files`nwithin reach" 69 62 216 '#271840' -Bold
        Write-Text $canvas "Drop files onto the shelf. Drag them`nback into Explorer or another app." 26 67 413 '#523e70'
        Write-Text $canvas "Ctrl  $arrow  Actions  $arrow  Float" 23 68 620 '#5732a8' -Bold
        Draw-Capture $canvas 'floating-shelf.png' 650 210 526 254
    }

    Save-Card '04-workspace.png' '#faf8ff' '#e9ddff' '#311955' {
        param($canvas)
        Write-Text $canvas "Start with`na drop" 64 62 218 '#271840' -Bold
        Write-Text $canvas "Choose or drop files, then`npick a format or quick tool." 26 67 405 '#523e70'
        Write-Text $canvas 'Runs locally on your PC' 23 68 620 '#5732a8' -Bold
        Draw-Capture $canvas 'workspace.png' 466 132 724
    }
} finally { $mark.Dispose() }

Get-ChildItem -LiteralPath $OutputDirectory -Filter '*.png' | Select-Object Name, Length
