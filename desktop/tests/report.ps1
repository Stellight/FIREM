$ErrorActionPreference='Stop'
$target="$PSScriptRoot\..\..\target"
$rows=Import-Csv -LiteralPath "$target\rc9-comparison.csv" | ForEach-Object {
    $r=[ordered]@{}
    foreach($property in $_.PSObject.Properties) {
        $r[$property.Name]=if($property.Name -in 'engine','mode') { $property.Value } else { [double]$property.Value }
    }
    [pscustomobject]$r
}
$json=($rows | ConvertTo-Json -Compress -EscapeHandling EscapeHtml)
(Get-Content "$PSScriptRoot\comparison.html" -Raw).Replace('/*METRICS*/[]',$json) |
    Set-Content "$target\rc9-comparison.html" -Encoding utf8
