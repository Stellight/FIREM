param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$fx="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$version=(Get-Content "$PSScriptRoot\..\..\VERSION" -Raw).Trim()
$meta="$OutputDirectory\WpfVersion.cs"
('[assembly:System.Reflection.AssemblyProduct("FIREM")][assembly:System.Reflection.AssemblyVersion("{0}")][assembly:System.Reflection.AssemblyInformationalVersion("{1}")]' -f $version.Split('-')[0],$version) | Set-Content $meta
$references='WindowsBase','PresentationCore','PresentationFramework' | ForEach-Object {"/reference:$fx\WPF\$_.dll"}
& "$fx\csc.exe" /nologo /target:winexe "/win32manifest:$PSScriptRoot\Desktop.manifest" /platform:x64 /optimize+ /codepage:65001 /reference:System.Web.Extensions.dll /reference:System.Xaml.dll @references "/win32icon:$PSScriptRoot\icon.ico" "/resource:$PSScriptRoot\Shell.xaml,Shell.xaml" "/out:$OutputDirectory\firem-desktop.exe" $meta "$PSScriptRoot\..\native\Service.cs" "$PSScriptRoot\*.cs"
if ($LASTEXITCODE) {throw 'WPF desktop build failed'}
