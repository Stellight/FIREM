param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$version = (Get-Content "$PSScriptRoot\..\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
$meta = "$OutputDirectory\NativeVersion.cs"
('[assembly:System.Reflection.AssemblyVersion("{0}")][assembly:System.Reflection.AssemblyInformationalVersion("{1}")]' -f $version.Split('-')[0],$version) | Set-Content $meta
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 /reference:System.Web.Extensions.dll "/win32icon:$PSScriptRoot\..\src-tauri\icons\icon.ico" "/out:$OutputDirectory\firem-winforms.exe" $meta "$PSScriptRoot\*.cs"
if ($LASTEXITCODE) {throw 'Native desktop build failed'}
