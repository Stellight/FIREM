# Configuration checks only. No certificate import, signing, or timestamp request.
$ErrorActionPreference='Stop'
. "$PSScriptRoot\authenticode.ps1"
$checks=[ordered]@{
    certificate={Get-FiremCertificate}
    timestampUrl={Get-FiremTimestamp}
    signTool={Get-FiremSignTool}
}
$result=[ordered]@{}
foreach($entry in $checks.GetEnumerator()) {
    try {
        $null=& $entry.Value
        $result[$entry.Key]=$true
    } catch {
        $result[$entry.Key]=$false
    }
}
$result | ConvertTo-Json -Compress
