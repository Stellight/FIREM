param([switch]$Release,[string]$TargetDir="$PSScriptRoot\target")
$ErrorActionPreference = 'Stop'
$oldPath = $env:Path
$oldCargo = $env:CARGO_HOME
Push-Location $PSScriptRoot
try {
    if (Test-Path .tools/local/bin/cargo.exe) {
        $env:Path = "$PSScriptRoot\.tools\local\bin;$oldPath"
        $env:CARGO_HOME = "$PSScriptRoot\.tools\cargo"
    }
    $flags = @('--locked','-p','firem-service','--target-dir',$TargetDir)
    if ($Release) {
        $dir=New-Item -ItemType Directory -Path $TargetDir -Force
        $obj=& .\packaging\version-resource.ps1 -Directory $dir.FullName
        cargo rustc @flags --release --bin firem-service -- -C "link-arg=$obj"
    } else { cargo build @flags }
    if ($LASTEXITCODE) { throw 'Desktop build failed' }
    $profile = if ($Release) { 'release' } else { 'debug' }
    & .\desktop\wpf\build.ps1 -OutputDirectory "$TargetDir\$profile"
} finally {
    Pop-Location
    $env:Path = $oldPath
    $env:CARGO_HOME = $oldCargo
}
