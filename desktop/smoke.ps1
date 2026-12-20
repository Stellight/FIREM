param([switch]$Portable,[string]$NpmCache)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\native-smoke.ps1" -FromBuild:(!$Portable) -BuildProfile debug -NpmCache $NpmCache
