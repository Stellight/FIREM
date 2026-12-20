# Use only for a local build or through check-release.mjs after pinned signature verification.
param([Parameter(Mandatory)][string]$Stage,[switch]$TestKey,[switch]$PublicAudit)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$version=(Get-Content "$PSScriptRoot\..\VERSION" -Raw).Trim()
$base=Join-Path (Resolve-Path -LiteralPath $Stage).Path "FIREM-$version"
$setup="$base-setup.exe"
$portable="$base-portable.zip"
if($TestKey -and $PublicAudit){throw 'Test keys cannot be used for release audits'}
function Assert-FiremUpdate([string]$service) {
    # Verify both files with the Rust client's actual embedded key, mode and protocol.
    foreach($path in $portable,$setup) {
        $request=@{jsonrpc='2.0';id=1;method='v1.maintenance';params=@{op='verify';path=$path}}
        $reply=$request | ConvertTo-Json -Depth 4 -Compress | & $service $work.FullName $data.FullName | ConvertFrom-Json
        $result=$reply.result
        if($reply.error -or $result.testKey -isnot [bool] -or $result.testKey -ne $TestKey.IsPresent -or
            $result.current -cne $version -or $result.version -cne $version -or
            $result.sha256 -ne (Get-FileHash -LiteralPath $path).Hash) {
            throw "FIREM rejected staged signature, mode, digest or version for $path"
        }
    }
}
$probe=New-Item -ItemType Directory -Path "$PSScriptRoot\..\target\verify-$([guid]::NewGuid())"
try {
    $work=New-Item -ItemType Directory "$probe\work"
    $data=New-Item -ItemType Directory "$probe\data"
    if(!$PublicAudit) {Assert-FiremUpdate "$PSScriptRoot\..\target\release\firem-service.exe"}
    if(!$TestKey) {
        . "$PSScriptRoot\authenticode.ps1"
        if ($env:FIREM_CERT_THUMBPRINT -notmatch '^[A-Fa-f0-9]{40}$') {throw 'Trusted publisher thumbprint required'}
        $config=@{Tool=(Get-FiremSignTool);Thumb=$env:FIREM_CERT_THUMBPRINT}
        Assert-FiremPublisher $config $setup
    }
    if((Get-Item -LiteralPath $setup).VersionInfo.ProductVersion -cne $version) {throw 'Installer version mismatch'}
    $install="$probe\install"
    $process=Start-Process -FilePath $setup -ArgumentList @('--extract',('"{0}"' -f $install)) -PassThru -WindowStyle Hidden
    if(!$process.WaitForExit(30000)) { $process.Kill(); $process.WaitForExit(); throw 'Installer extraction timed out' }
    if($process.ExitCode -ne 0) {throw 'Installer extraction failed'}
    $archive=[IO.Compression.ZipFile]::OpenRead($portable)
    try {
        $files='firem-desktop.exe','firem-service.exe'
        if($archive.Entries.Count -ne 3 -or !$archive.GetEntry('portable.flag') -or
            $archive.GetEntry('portable.flag').Length -ne 0 -or
            @(Get-ChildItem -LiteralPath $install -Force).Count -ne 2) {throw 'Unexpected package layout'}
        foreach($name in $files) {
            $path=Join-Path $install $name
            $stream=$archive.GetEntry($name).Open()
            try { $digest=(Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if((Get-FileHash -LiteralPath $path).Hash -ne $digest) {throw "Payload mismatch for $name"}
            if(!$TestKey) {Assert-FiremPublisher $config $path}
        }
    } finally {$archive.Dispose()}
    if((Get-Item -LiteralPath "$install\firem-desktop.exe").VersionInfo.ProductVersion -cne $version) {
        throw 'Desktop version mismatch'
    }
    Assert-FiremUpdate "$install\firem-service.exe"
    "Staged Rust verification, signing mode and portable/installer payload parity passed"
} finally {
    if ($probe.Name -match '^verify-[0-9a-f-]+$' -and (Resolve-Path -LiteralPath $probe.FullName).Path -eq $probe.FullName) {
        Remove-Item -LiteralPath $probe.FullName -Recurse -Force
    }
}
