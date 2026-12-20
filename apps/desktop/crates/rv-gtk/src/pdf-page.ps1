$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$storage = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$document = [Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType=WindowsRuntime]
$methods = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Length -eq 1
}
function Wait-Result($operation, [Type]$type) {
    $method = $methods | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }
    $method.MakeGenericMethod($type).Invoke($null, @($operation)).GetAwaiter().GetResult()
}
$file = Wait-Result ($storage::GetFileFromPathAsync($env:RV_INPUT_PDF)) $storage
$pdf = Wait-Result ($document::LoadFromFileAsync($file)) $document
$page = $pdf.GetPage(0)
$stream = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime]::new()
try {
    $options = [Windows.Data.Pdf.PdfPageRenderOptions, Windows.Data.Pdf, ContentType=WindowsRuntime]::new()
    $scale = [double]$env:RV_PAGE_WIDTH / [Math]::Max($page.Size.Width, $page.Size.Height)
    $options.DestinationWidth = [Math]::Max(1, [int]($page.Size.Width * $scale))
    $options.DestinationHeight = [Math]::Max(1, [int]($page.Size.Height * $scale))
    $task = $methods | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' }
    $task.Invoke($null, @($page.RenderToStreamAsync($stream, $options))).GetAwaiter().GetResult()
    $stream.Seek(0)
    $out = [System.IO.File]::Create($env:RV_OUTPUT_PNG)
    try { [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($stream).CopyTo($out) }
    finally { $out.Dispose() }
} finally {
    $stream.Dispose()
    $page.Dispose()
}
