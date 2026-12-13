# The two contacts and the trace share a 32-unit grid. Thicken the trace for the tray.
using namespace System.Drawing
using namespace System.Drawing.Drawing2D
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$assets = Join-Path $PSScriptRoot '..\assets'
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$images = foreach ($size in $sizes) {
    $bmp = [Bitmap]::new($size, $size)
    $g = [Graphics]::FromImage($bmp)
    $g.SmoothingMode = [SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [PixelOffsetMode]::Half
    $g.ScaleTransform($size / 32.0, $size / 32.0)
    $base = [GraphicsPath]::new()
    $base.AddArc(0.5, 0.5, 14, 14, 180, 90)
    $base.AddArc(17.5, 0.5, 14, 14, 270, 90)
    $base.AddArc(17.5, 17.5, 14, 14, 0, 90)
    $base.AddArc(0.5, 17.5, 14, 14, 90, 90)
    $base.CloseFigure()
    $dark = [SolidBrush]::new([Color]::FromArgb(26, 31, 37))
    $mint = [SolidBrush]::new([Color]::FromArgb(106, 225, 185))
    $rim = [Pen]::new([Color]::FromArgb(111, 125, 137), 0.8)
    $g.FillPath($dark, $base)
    $g.DrawPath($rim, $base)
    $width = if ($size -le 20) { 3.75 } else { 3.2 }
    $ink = [Pen]::new([Color]::FromArgb(244, 247, 248), $width)
    $line = [GraphicsPath]::new()
    $line.AddLine(16, 8, 11, 8)
    $line.AddArc(7, 8, 8, 8, 270, -180)
    $line.AddLine(11, 16, 21, 16)
    $line.AddArc(17, 16, 8, 8, 270, 180)
    $line.AddLine(21, 24, 16, 24)
    $g.DrawPath($ink, $line)
    $g.FillEllipse($mint, 19, 5, 6, 6)
    $g.FillEllipse($mint, 7, 21, 6, 6)
    $stream = [IO.MemoryStream]::new()
    $bmp.Save($stream, [Imaging.ImageFormat]::Png)
    if ($size -eq 256) { [IO.File]::WriteAllBytes((Join-Path $assets 'switchboard.png'), $stream.ToArray()) }
    ,$stream.ToArray()
    foreach ($object in $stream,$line,$ink,$rim,$dark,$mint,$base,$g,$bmp) { $object.Dispose() }
}
$writer = [IO.BinaryWriter]::new([IO.File]::Create((Join-Path $assets 'switchboard.ico')))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Length)
    $offset = 6 + 16 * $sizes.Length
    for ($i=0; $i -lt $sizes.Length; $i++) {
        $size = [byte]($sizes[$i] % 256)
        $writer.Write([byte[]]@($size, $size, 0, 0))
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([int]$images[$i].Length)
        $writer.Write([int]$offset)
        $offset += $images[$i].Length
    }
    foreach ($bytes in $images) { $writer.Write([byte[]]$bytes) }
} finally { $writer.Dispose() }
