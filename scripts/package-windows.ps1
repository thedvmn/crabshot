<#
Builds the Windows release files into dist/:
  Crabshot-<version>-x86_64.msi   installer for 64-bit Windows 10 and newer
  SHA256SUMS

The installer is described in packaging/windows/crabshot.wxs and built with WiX. A `wix`
on PATH is used if it is version $WixVersion; otherwise WiX is installed as a .NET tool
into target/tools, which needs the .NET SDK (winget install Microsoft.DotNet.SDK.10).

Options: -SkipBuild reuses target/release/crabshot.exe.
#>
[CmdletBinding()]
param([switch]$SkipBuild)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# v7 and later require accepting the WiX OSMF EULA, which can come with a fee; v6 doesn't.
$WixVersion = '6.0.2'

# Runs a program and stops on failure. No param block, so arguments like -o reach the
# program instead of being bound by PowerShell.
function Invoke-Native {
    $exe, $rest = $args
    & $exe @rest
    if ($LASTEXITCODE -ne 0) { throw "$exe $($rest -join ' ') failed (exit code $LASTEXITCODE)" }
}

# The machine type in the PE header: 0x8664 is x86_64.
function Get-PeMachine([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = New-Object IO.BinaryReader $stream
        $stream.Position = 0x3C
        $stream.Position = $reader.ReadInt32() + 4
        $reader.ReadUInt16()
    } finally {
        $stream.Dispose()
    }
}

# Writes a .ico with 32-bit images at the given sizes, scaled down from one PNG.
function New-Ico([string]$Png, [int[]]$Sizes, [string]$Out) {
    Add-Type -AssemblyName System.Drawing
    $source = [Drawing.Image]::FromFile($Png)
    $images = foreach ($size in $Sizes) {
        $bitmap = New-Object Drawing.Bitmap $size, $size, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.CompositingMode = [Drawing.Drawing2D.CompositingMode]::SourceCopy
        $graphics.DrawImage($source, 0, 0, $size, $size)
        $graphics.Dispose()

        # An icon image is a bottom-up BGRA bitmap of twice the height (the second half
        # being the 1-bit AND mask, unused with an alpha channel) without a file header.
        $mask = [int]([Math]::Ceiling($size / 32) * 4 * $size)
        $data = New-Object IO.MemoryStream
        $w = New-Object IO.BinaryWriter $data
        $w.Write([int]40); $w.Write([int]$size); $w.Write([int]($size * 2))
        $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]0)
        $w.Write([int]($size * $size * 4 + $mask)); $w.Write([int]0); $w.Write([int]0)
        $w.Write([int]0); $w.Write([int]0)
        $rect = New-Object Drawing.Rectangle 0, 0, $size, $size
        $bits = $bitmap.LockBits($rect, [Drawing.Imaging.ImageLockMode]::ReadOnly, $bitmap.PixelFormat)
        $row = New-Object byte[] ($size * 4)
        for ($y = $size - 1; $y -ge 0; $y--) {
            [Runtime.InteropServices.Marshal]::Copy([IntPtr]($bits.Scan0.ToInt64() + $y * $bits.Stride), $row, 0, $row.Length)
            $w.Write($row)
        }
        $bitmap.UnlockBits($bits)
        $bitmap.Dispose()
        $w.Write((New-Object byte[] $mask))
        , @($size, $data.ToArray())
    }
    $source.Dispose()

    $file = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter $file
    $w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$images.Count)
    $offset = 6 + 16 * $images.Count
    foreach ($image in $images) {
        $size, $bytes = $image
        # A dimension of 256 is written as 0.
        $w.Write([byte]($size % 256)); $w.Write([byte]($size % 256)); $w.Write([byte]0); $w.Write([byte]0)
        $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$bytes.Length); $w.Write([int]$offset)
        $offset += $bytes.Length
    }
    foreach ($image in $images) { $w.Write($image[1]) }
    [IO.File]::WriteAllBytes($Out, $file.ToArray())
}

# Draws the setup's two pictures in place of WiX's red ones: the panel on the first and
# last pages (493x312; the text covers all but its left 164 px) and the banner across the
# top of the others (493x58; the text covers its left 410 px).
function New-SetupBitmaps([string]$Png, [string]$Dialog, [string]$Banner) {
    Add-Type -AssemblyName System.Drawing
    $logo = [Drawing.Image]::FromFile($Png)
    $canvas = {
        param([int]$Width, [int]$Height)
        $bitmap = New-Object Drawing.Bitmap $Width, $Height, ([Drawing.Imaging.PixelFormat]::Format24bppRgb)
        $g = [Drawing.Graphics]::FromImage($bitmap)
        $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.Clear([Drawing.Color]::White)
        $bitmap, $g
    }
    # The app's dark surface (stone-950 to stone-800) and Ferris orange.
    $dark = [Drawing.Color]::FromArgb(0x1C, 0x19, 0x17)
    $darkTop = [Drawing.Color]::FromArgb(0x29, 0x25, 0x24)
    $orange = [Drawing.Color]::FromArgb(0xF7, 0x4C, 0x00)

    $bitmap, $g = & $canvas 493 312
    $panel = New-Object Drawing.Rectangle 0, 0, 164, 312
    $shade = New-Object Drawing.Drawing2D.LinearGradientBrush $panel, $darkTop, $dark, 90.0
    $g.FillRectangle($shade, $panel)
    $g.FillRectangle((New-Object Drawing.SolidBrush $orange), 161, 0, 3, 312)
    $g.DrawImage($logo, 26, 72, 112, 112)
    $font = New-Object Drawing.Font 'Segoe UI Semibold', 20, ([Drawing.FontStyle]::Regular), ([Drawing.GraphicsUnit]::Pixel)
    $centered = New-Object Drawing.StringFormat
    $centered.Alignment = [Drawing.StringAlignment]::Center
    $g.DrawString('Crabshot', $font, [Drawing.Brushes]::White, (New-Object Drawing.RectangleF 0, 196, 161, 30), $centered)
    $g.Dispose()
    $bitmap.Save($Dialog, [Drawing.Imaging.ImageFormat]::Bmp)
    $bitmap.Dispose()

    $bitmap, $g = & $canvas 493 58
    $g.DrawImage($logo, 437, 7, 44, 44)
    $g.Dispose()
    $bitmap.Save($Banner, [Drawing.Imaging.ImageFormat]::Bmp)
    $bitmap.Dispose()
    $logo.Dispose()
}

# A `wix` of the pinned version: the one on PATH, or one installed into target/tools.
function Get-Wix([string]$ToolDir) {
    $onPath = Get-Command wix -ErrorAction SilentlyContinue
    if ($onPath -and ((& $onPath.Source --version) -like "$WixVersion*")) { return $onPath.Source }

    $wix = Join-Path $ToolDir 'wix.exe'
    if ((Test-Path $wix) -and ((& $wix --version) -like "$WixVersion*")) { return $wix }
    if (-not (Get-Command dotnet -ErrorAction SilentlyContinue) -or -not (& dotnet --list-sdks)) {
        throw "WiX $WixVersion is needed. Install the .NET SDK (winget install Microsoft.DotNet.SDK.10) so this script can fetch it, or put wix $WixVersion on PATH."
    }
    if (Test-Path $ToolDir) { Remove-Item -Recurse -Force $ToolDir }
    # To the console, or its output would be returned along with the path.
    Invoke-Native dotnet tool install wix --version $WixVersion --tool-path $ToolDir | Out-Host
    $wix
}

$repo = Split-Path -Parent $PSScriptRoot
Push-Location $repo
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $dist = Join-Path $repo 'dist'
    $work = Join-Path $repo 'target\package-windows'

    if (-not $SkipBuild) {
        Invoke-Native cargo build --release --locked
    }
    $exe = Join-Path $repo 'target\release\crabshot.exe'
    if (-not (Test-Path $exe)) { throw "missing $exe" }
    if ((Get-PeMachine $exe) -ne 0x8664) { throw "$exe is not an x86_64 binary" }

    if (Test-Path $work) { Remove-Item -Recurse -Force $work }
    New-Item -ItemType Directory -Force $work, $dist | Out-Null

    $icon = Join-Path $work 'crabshot.ico'
    New-Ico (Join-Path $repo 'assets\icon-128.png') @(16, 20, 24, 32, 40, 48, 64, 128) $icon
    $dialogBmp = Join-Path $work 'dialog.bmp'
    $bannerBmp = Join-Path $work 'banner.bmp'
    New-SetupBitmaps (Join-Path $repo 'assets\icon-128.png') $dialogBmp $bannerBmp

    # WiX extensions are looked up in .wix\extensions under the working directory, so keep
    # them, like the tool, in target/tools.
    $tools = Join-Path $repo "target\tools\wix-$WixVersion"
    $wix = Get-Wix $tools
    Push-Location $tools
    try {
        Invoke-Native $wix extension add "WixToolset.UI.wixext/$WixVersion" "WixToolset.Util.wixext/$WixVersion"

        $name = "Crabshot-$version-x86_64.msi"
        $msi = Join-Path $dist $name
        Invoke-Native $wix build -arch x64 `
            -ext "WixToolset.UI.wixext/$WixVersion" -ext "WixToolset.Util.wixext/$WixVersion" `
            -d "Version=$version" -d "ExePath=$exe" -d "IconPath=$icon" `
            -d "DialogBmp=$dialogBmp" -d "BannerBmp=$bannerBmp" `
            -intermediatefolder (Join-Path $work 'obj') -pdbtype none `
            -o $msi (Join-Path $repo 'packaging\windows\crabshot.wxs')
    } finally {
        Pop-Location
    }

    # In the format of sha256sum, so `sha256sum -c` checks it.
    $hash = (Get-FileHash -Algorithm SHA256 $msi).Hash.ToLower()
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS'), "$hash  $name`n")

    Write-Host
    Get-ChildItem $dist | Format-Table Name, Length, LastWriteTime
} finally {
    Pop-Location
}
