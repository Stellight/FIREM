param([switch]$Portable)
$ErrorActionPreference='Stop'
$exe=Join-Path $PSScriptRoot '..\..\target\dependency-browser-tests.exe'
$fx="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
& "$fx\csc.exe" /nologo /platform:x64 /codepage:65001 /reference:System.Web.Extensions.dll "/out:$exe" "$PSScriptRoot\..\native\Service.cs" "$PSScriptRoot\..\wpf\DependencyBrowser.cs" "$PSScriptRoot\DependencyBrowserTests.cs" "$PSScriptRoot\..\wpf\ReviewSession.cs" "$PSScriptRoot\ReviewSessionTests.cs" "$PSScriptRoot\..\wpf\ActivitySession.cs" "$PSScriptRoot\ActivitySessionTests.cs" "$PSScriptRoot\..\wpf\AccessSession.cs" "$PSScriptRoot\AccessSessionTests.cs"
if($LASTEXITCODE){throw "Browser test build failed"}
& $exe
if($LASTEXITCODE){throw "Browser state test failed"}
if($Portable) {
    $version=(Get-Content "$PSScriptRoot\..\..\VERSION" -Raw).Trim()
    $archive=(Resolve-Path "$PSScriptRoot\..\..\target\distribution\FIREM-$version-portable.zip").Path
    $fixture=Join-Path ([IO.Path]::GetTempPath()) ("firem-browser-"+[guid]::NewGuid())
    $bin="$fixture\bin"
    $root="$fixture\work"
    $data="$bin\FIREM-Data"
    try {
        Expand-Archive -LiteralPath $archive -DestinationPath $bin
        New-Item -ItemType Directory $data,$root | Out-Null
        Set-Content "$root\package.json" '{}'
        Set-Content "$data\workspace.txt" $root -Encoding utf8BOM
        $service="$bin\firem-service.exe"
        $init='{"id":1,"jsonrpc":"2.0","method":"v1.import","params":{"components":[{"directory":".","project":"."}]}}' | & $service $root $data | ConvertFrom-Json
        if($init.result.imported -ne 1){throw 'Import failed'}
        $id=(& $service $root $data list | ConvertFrom-Json).components[0].id
        $state=& $service $root $data status | ConvertFrom-Json
        if(!$state.maintenance.canExport -or $state.background.configured){throw 'Status CLI mismatch'}
        $file="$fixture\backup.json"
        $backup=@{id=2;jsonrpc='2.0';method='v1.maintenance';params=@{op='export';path=$file}} | ConvertTo-Json -Compress |
            & $service $root $data | ConvertFrom-Json
        if($backup.result.count -ne 1){throw 'Export failed'}
        Copy-Item -LiteralPath $exe -Destination $bin
        & "$bin\dependency-browser-tests.exe" $id $file $archive
        if($LASTEXITCODE){throw 'Portable adapter tests failed'}
    } finally {
        if((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).Path -eq [IO.Path]::GetFullPath($fixture)){
            Remove-Item -LiteralPath $fixture -Recurse -Force
        }
    }
}
