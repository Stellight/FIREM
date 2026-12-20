# Manual, unsigned RC build for review. Does not access the update private key or submit anything.
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
if($env:FIREM_SIGNING_KEY -or $env:SIGNPATH_API_TOKEN){throw 'Run the preview without signing credentials'}
$root=(Resolve-Path "$PSScriptRoot\..").Path
$version=(Get-Content "$root\VERSION" -Raw).Trim()
if($version -notmatch '^\d+\.\d+\.\d+-rc\.\d+$'){throw 'Preview requires an RC version'}
$pin=(Get-Content "$PSScriptRoot\update-public-key.hex" -Raw).Trim()
if($pin -cnotmatch '^[0-9a-f]{64}$'){throw 'Expected public Ed25519 key'}
$out=New-Item -ItemType Directory "$root\target\signpath-preview" -Force
$work=New-Item -ItemType Directory "$root\target\signpath-build" -Force
$stage=New-Item -ItemType Directory "$work\stage-$([guid]::NewGuid())"
$oldPin=$env:FIREM_UPDATE_PUBLIC_KEY
$oldMode=$env:FIREM_SIGNING_MODE
try {
    $env:FIREM_UPDATE_PUBLIC_KEY=$pin
    $env:FIREM_SIGNING_MODE='preview'
    & "$PSScriptRoot\build.ps1" -Version $version -OutputDirectory $stage.FullName -TargetDir $work.FullName
    $setup="$stage\FIREM-$version-setup.exe"
    $zip="$stage\FIREM-$version-portable.zip"
    $process=Start-Process -FilePath $setup -ArgumentList @('--extract',('"{0}\install"' -f $stage)) -WindowStyle Hidden -PassThru -Wait
    if($process.ExitCode){throw 'Test extraction failed'}
    Expand-Archive -LiteralPath $zip -DestinationPath "$stage\portable"
    foreach($file in $setup,"$stage\install\firem-desktop.exe","$stage\install\firem-service.exe"){
        $meta=(Get-Item -LiteralPath $file).VersionInfo
        if($meta.ProductName -cne 'FIREM' -or $meta.ProductVersion -cne $version){throw "Invalid metadata on $file"}
        if($file -ne $setup){
            $portable=Join-Path "$stage\portable" ([IO.Path]::GetFileName($file))
            if((Get-FileHash $file).Hash -ne (Get-FileHash $portable).Hash){throw 'Installer and portable payloads differ'}
        }
        "$([IO.Path]::GetFileName($file)) $($meta.ProductName) $($meta.ProductVersion) OK"
    }
    $bundle=New-Item -ItemType Directory "$out\$([guid]::NewGuid())"
    Copy-Item -LiteralPath $zip,$setup,"$root\LICENSE","$PSScriptRoot\update-public-key.hex" -Destination $bundle
    "Unsigned review only: $bundle"
    if($env:GITHUB_ACTIONS -eq 'true' -and $env:GITHUB_OUTPUT){Add-Content $env:GITHUB_OUTPUT "bundle=$bundle"}
} finally {
    $env:FIREM_UPDATE_PUBLIC_KEY=$oldPin
    $env:FIREM_SIGNING_MODE=$oldMode
}
