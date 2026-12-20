param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$TargetDir="$PSScriptRoot\..\target",
    [switch]$ReleaseSigning
)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot\.."
. "$PSScriptRoot\authenticode.ps1"
if ($Version -ne (Get-Content VERSION -Raw).Trim()) {
    throw 'Version mismatch'
}
if ($ReleaseSigning) { $signing = Get-FiremSigningConfig }
elseif ($Version -notmatch '-(dev|rc\.\d+)$') { throw 'Unsigned stable builds are disabled' }
.\build-desktop.ps1 -Release -TargetDir $TargetDir
$stage = New-Item -ItemType Directory "target\payload-$([guid]::NewGuid())"
$base = "$OutputDirectory\FIREM-$Version"
$files = 'firem-desktop.exe','firem-service.exe'
foreach ($name in $files) {
    Copy-Item -LiteralPath "$TargetDir/release/$name" -Destination $stage
}
if ($ReleaseSigning) {
    foreach ($name in 'firem-desktop.exe','firem-service.exe') {
        Invoke-FiremSigning $signing "$stage\$name"
    }
}
$resources = foreach ($name in $files) { "/resource:$stage\$name,$name" }
New-Item -ItemType File "$stage\portable.flag" | Out-Null
[IO.Compression.ZipFile]::CreateFromDirectory($stage.FullName,"$base-portable.zip")
$numeric = $Version.Split('-')[0]
('[assembly:System.Reflection.AssemblyProduct("FIREM")][assembly:System.Reflection.AssemblyVersion("{0}")][assembly:System.Reflection.AssemblyInformationalVersion("{1}")]' -f $numeric,$Version) | Set-Content "$stage\Version.cs"
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/win32icon:$PSScriptRoot\..\desktop\wpf\icon.ico" /platform:x64 /codepage:65001 "/out:$base-setup.exe" @resources "$stage\Version.cs" "$PSScriptRoot\Setup.cs"
if ($LASTEXITCODE) {throw 'Installer build failed'}
if ($ReleaseSigning) { Invoke-FiremSigning $signing "$base-setup.exe" }
