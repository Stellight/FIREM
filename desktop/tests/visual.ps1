# Isolated WPF test host. Screenshots and frame sampling never enter the shipping binary.
param([switch]$RequireMixedDpi,[switch]$RequireHotPlug,[switch]$DisconnectPrimary)
if($DisconnectPrimary -and !$RequireHotPlug){throw "DisconnectPrimary needs RequireHotPlug"}
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
$output=New-Item -ItemType Directory -Path "$root\target\rc14-views" -Force
[xml]$shell=Get-Content "$root\desktop\wpf\Shell.xaml" -Raw
$borders=$shell.SelectNodes("//*[local-name()='Border']")
foreach($border in $borders) {
    if(!$border.HasAttribute('CornerRadius') -or $border.GetAttribute('CornerRadius') -match '(^|,)0(,|$)') {
        throw "Missing rounded border $($border.OuterXml)"
    }
}
"Checked $($borders.Count) XAML borders"
$bin=New-Item -ItemType Directory -Path "$root\target\visual-$([guid]::NewGuid())"
$fx="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$refs='WindowsBase','PresentationCore','PresentationFramework' | ForEach-Object {"/reference:$fx\WPF\$_.dll"}
$ui="$root\desktop\wpf"
try {
    & "$fx\csc.exe" /nologo /platform:x64 /codepage:65001 /optimize+ /main:Firem.VisualTests "/win32manifest:$ui\Desktop.manifest" /reference:System.Web.Extensions.dll /reference:System.Xaml.dll @refs "/resource:$ui\Shell.xaml,Shell.xaml" "/win32icon:$ui\icon.ico" "/out:$bin\visual.exe" "$ui\*.cs" "$root\desktop\native\Service.cs" "$PSScriptRoot\VisualTests.cs" "$root\target\release\WpfVersion.cs"
    Copy-Item "$root\target\release\firem-service.exe" $bin
    New-Item -ItemType File "$bin\portable.flag" | Out-Null
    $work="$bin\Workspace"
    $data="$bin\FIREM-Data"
    New-Item -ItemType Directory $work,$data | Out-Null
    Set-Content "$data\workspace.txt" $work
    $names='atlas-api','studio-web','notes','image-tools','docs-server','workspace-cli','preview','scheduler','test-runner'
    $components=foreach($name in $names) {
        New-Item -ItemType Directory "$work\$name" | Out-Null
        if($name -in 'atlas-api','image-tools','scheduler'){Set-Content "$work\$name\requirements.txt" 'requests==2.31.0'}
        else {Set-Content "$work\$name\package.json" '{}'}
        @{project=$name;directory=$name}
    }
    function Invoke-VisualRequest($method,$params){
        $reply=@{jsonrpc="2.0";id=1;method="v1.$method";params=$params}|ConvertTo-Json -Depth 8 -Compress| & "$bin\firem-service.exe" $work $data | ConvertFrom-Json
        if($reply.error){throw $reply.error.message}
        $reply.result
    }
    $null=Invoke-VisualRequest 'import' @{components=$components}
    $id=(Invoke-VisualRequest 'library' @{}).projects[0].id
    $null=Invoke-VisualRequest 'update' @{id=$id;favorite=$true;tags=@('开发')}
    $null=Invoke-VisualRequest 'inspect' @{id=$id}
    $options=@()
    if($RequireMixedDpi){$options+='--require-mixed-dpi'}
    if($RequireHotPlug){$options+='--require-hot-plug'}
    if($DisconnectPrimary){$options+='--disconnect-primary'}
    & "$bin\visual.exe" $output.FullName @options
} finally {
    if($bin.FullName -match '\\target\\visual-[0-9a-f-]+$' -and (Resolve-Path -LiteralPath $bin.FullName).Path -eq $bin.FullName) {
        Remove-Item -LiteralPath $bin.FullName -Force -Recurse
    }
}
