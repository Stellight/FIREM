# Historical comparison only. Supply archived UI binaries separately.
param([ValidateRange(1,20)][int]$Rounds=1, [switch]$IncludeAutoRender)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$release="$PSScriptRoot\..\target\release"
foreach($file in 'firem-desktop.exe','firem-service.exe','firem-workbench.exe','WebView2Loader.dll','firem-winforms.exe') {
    if (!(Test-Path -LiteralPath "$release\$file")) {throw "Missing $file. Provide archived RC9 comparison binaries first."}
}
$engines=@('WPF','WinForms','WebView2')
if ($IncludeAutoRender) {$engines+='WPF-auto'}
$results=foreach ($engine in $engines) {
    $options=@('-Compare',$engine,'-Rounds',$Rounds)
    if ($engine -eq 'WPF-auto') {$options=@('-Compare','WPF','-Rounds',$Rounds,'-AutoRender')}
    $log="$PSScriptRoot\..\target\rc9-$engine.log"
    Write-Host "Testing $engine"
    pwsh.exe -NoProfile -File "$PSScriptRoot\acceptance.ps1" @options *> $log
    $rows=@(Get-Content $log | Where-Object { $_.StartsWith('FIREM_RESULT ') } |
        ForEach-Object { $_.Substring(13) | ConvertFrom-Json })
    if ($rows.Count -ne 2) {throw "Incomplete $engine measurements in $log"}
    $rows
}
$results | Export-Csv -NoTypeInformation -Encoding utf8BOM -LiteralPath "$PSScriptRoot\..\target\rc9-comparison.csv"
& "$PSScriptRoot\tests\report.ps1"
$results | Format-Table engine,mode,firstPageMs,medianMB,peakMB,medianMs,p95Ms,cpuSeconds
