# Run with pwsh -STA after editing the BrandMark vector paths in Shell.xaml.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationCore,WindowsBase
[xml]$shell=Get-Content "$PSScriptRoot\Shell.xaml" -Raw
$mark=$shell.SelectSingleNode("//*[@Name='BrandMark']")
if(!$mark -or !$mark.ChildNodes.Count){throw 'Missing BrandMark'}
$sizes=16,20,24,32,40,48,64,96,128,256
$images=foreach($size in $sizes){
    $visual=[Windows.Media.DrawingVisual]::new()
    $dc=$visual.RenderOpen()
    $scale=$size/[double]$mark.Width
    $dc.PushTransform([Windows.Media.MatrixTransform]::new($scale,0,0,$scale,0,($size-[double]$mark.Height*$scale)/2))
    foreach($path in $mark.ChildNodes){
        $dc.DrawGeometry([Windows.Media.Brush]$path.Fill,$null,[Windows.Media.Geometry]::Parse($path.Data))
    }
    $dc.Pop()
    $dc.Close()
    $bitmap=[Windows.Media.Imaging.RenderTargetBitmap]::new($size,$size,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $pixels=[byte[]]::new(4*$size*$size)
    $bitmap.CopyPixels($pixels,4*$size,0)
    foreach($sample in @(.28,.55)) {
        $index=4*([int][Math]::Floor($size*$sample)*$size+[int][Math]::Floor($size*.45))
        if($pixels[$index+3] -lt 128){throw "Clipped icon at $size px"}
    }
    $encoder=[Windows.Media.Imaging.PngBitmapEncoder]::new()
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream=[IO.MemoryStream]::new()
    $encoder.Save($stream)
    ,$stream.ToArray()
    $stream.Dispose()
}
$buffer=[IO.MemoryStream]::new()
$writer=[IO.BinaryWriter]::new($buffer)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset=6+16*$sizes.Count
    for($i=0;$i -lt $sizes.Count;$i++){
        $n=$sizes[$i] % 256
        $writer.Write([byte[]]@($n,$n,0,0))
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([int]$images[$i].Length)
        $writer.Write([int]$offset)
        $offset+=$images[$i].Length
    }
    foreach($image in $images){$writer.Write([byte[]]$image)}
    [IO.File]::WriteAllBytes("$PSScriptRoot\icon.ico",$buffer.ToArray())
} finally { $writer.Dispose() }
