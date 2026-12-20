# Loaded by the packaging pipeline. No certificate import or trust store changes.
function Assert-FiremMicrosoftSignature([string]$Path) {
    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw "Microsoft signature check failed for $Path"
    }
}

function Get-FiremTimestamp {
    $tsa = $env:FIREM_TIMESTAMP_URL -as [uri]
    if (!$tsa -or !$tsa.IsAbsoluteUri -or $tsa.Scheme -ne 'https' -or !$tsa.Host -or $tsa.UserInfo) {
        throw 'FIREM_TIMESTAMP_URL must be an HTTPS RFC 3161 server'
    }
    return $tsa.AbsoluteUri
}

function Get-FiremCertificate {
    $thumb = $env:FIREM_CERT_THUMBPRINT
    if ($thumb -notmatch '^[A-Fa-f0-9]{40}$') { throw 'Set FIREM_CERT_THUMBPRINT to the code signing certificate thumbprint' }
    $store = if ($env:FIREM_CERT_STORE) { $env:FIREM_CERT_STORE } else { 'CurrentUser' }
    if ($store -notin @('CurrentUser','LocalMachine')) { throw 'Invalid FIREM_CERT_STORE' }
    $cert = Get-ChildItem "Cert:\$store\My" -CodeSigningCert |
        Where-Object Thumbprint -eq $thumb | Select-Object -First 1
    if (!$cert -or !$cert.HasPrivateKey -or $cert.NotBefore -gt (Get-Date) -or $cert.NotAfter -le (Get-Date)) {
        throw 'A current code signing certificate with private key is required'
    }
    return @{Store=$store;Thumb=$thumb}
}

function Get-FiremSignTool {
    $tool = $env:FIREM_SIGNTOOL
    if (!$tool) { $tool = (Get-Command signtool.exe -CommandType Application -ErrorAction SilentlyContinue).Source }
    if (!$tool) {
        $local = Join-Path $PSScriptRoot '..\.tools\sdk-10.0.26100.9457-x64\signtool.exe'
        if (!(Test-Path -LiteralPath $local -PathType Leaf)) {throw 'Missing Windows SDK SignTool'}
        $tool = (Resolve-Path -LiteralPath $local).Path
        if ((Get-FileHash -LiteralPath $tool).Hash -ne '0D0189AF3356554A462C2A60D0D59F6006B68D743F5C0CC93C530B083706F075') {
            throw 'Unexpected local Windows SDK SignTool digest'
        }
    }
    if (![IO.Path]::IsPathFullyQualified($tool) -or !(Test-Path -LiteralPath $tool -PathType Leaf)) {
        throw 'FIREM_SIGNTOOL must be an absolute path to Windows SDK SignTool'
    }
    if ([IO.Path]::GetFileName($tool) -ne 'signtool.exe') { throw 'Expected Windows SDK signtool.exe' }
    Assert-FiremMicrosoftSignature $tool
    return $tool
}

function Get-FiremSigningConfig {
    if (!$env:FIREM_CERT_THUMBPRINT) { throw 'Set FIREM_CERT_THUMBPRINT to the code signing certificate thumbprint' }
    $timestamp = Get-FiremTimestamp
    $config = Get-FiremCertificate
    $config.Tool = Get-FiremSignTool
    $config.Timestamp = $timestamp
    return $config
}

function Invoke-FiremSigning([hashtable]$Config,[string]$Path) {
    $options = @('sign','/sha1',$Config.Thumb,'/s','My','/fd','SHA256','/tr',$Config.Timestamp,'/td','SHA256')
    if ($Config.Store -eq 'LocalMachine') { $options += '/sm' }
    & $Config.Tool @options $Path
    if ($LASTEXITCODE -ne 0) {throw "Signing failed for $Path"}
    Assert-FiremPublisher $Config $Path
}

function Assert-FiremPublisher([hashtable]$Config,[string]$Path) {
    & $Config.Tool verify /pa /all /tw $Path
    if ($LASTEXITCODE -ne 0) {throw "Publisher verification failed for $Path"}
    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    if ($sig.Status -ne 'Valid' -or !$sig.TimeStamperCertificate -or $sig.SignerCertificate.Thumbprint -ne $Config.Thumb) {
        throw "Missing timestamp or unexpected publisher for $Path"
    }
}
