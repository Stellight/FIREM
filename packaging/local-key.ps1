# Explicit operations only. Never persist credentials in environment variables.
param([ValidateSet('Initialize','Check','Preflight','Backup','Restore')][string]$Action='Check',[string]$BackupFile)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..").Path
$local=[Environment]::GetFolderPath('LocalApplicationData')
$vault=Join-Path $local 'FIREM\Signing'
$key=Join-Path $vault 'update-ed25519-v1.dpapi'
$pin=Join-Path $PSScriptRoot 'update-public-key.hex'
if($env:NODE_OPTIONS){throw 'Use a clean signing shell without NODE_OPTIONS'}
if($vault.StartsWith("$root\",[StringComparison]::OrdinalIgnoreCase)){throw 'Signing directory inside repository'}
$owner=[Security.Principal.WindowsIdentity]::GetCurrent().User
$parent=Split-Path $vault
if($Action -in 'Backup','Restore'){
    if(!$BackupFile -or ![IO.Path]::IsPathFullyQualified($BackupFile)){throw 'Use an absolute path on trusted offline storage'}
    $base=(Resolve-Path -LiteralPath (Split-Path -Path $BackupFile -Parent)).Path
    if(("$base\").StartsWith("$root\",[StringComparison]::OrdinalIgnoreCase)){throw 'Backup must be outside the source tree'}
    if($Action -eq 'Restore' -and (!(Test-Path -LiteralPath $BackupFile -PathType Leaf) -or !(Test-Path -LiteralPath $pin))){throw 'Missing encrypted backup or trusted pin'}
}
if($Action -eq 'Initialize' -or ($Action -eq 'Restore' -and !(Test-Path -LiteralPath $vault))){
    if(($Action -eq 'Initialize' -and (Test-Path -LiteralPath $pin)) -or (Test-Path -LiteralPath $vault)){throw 'Existing key directory or public key. Never replace it.'}
    if(!(Test-Path -LiteralPath $parent)){New-Item -ItemType Directory -Path $parent | Out-Null}
    if((Get-Item -LiteralPath $parent).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected reparse point'}
    $acl=[Security.AccessControl.DirectorySecurity]::new()
    $acl.SetAccessRuleProtection($true,$false)
    $acl.SetOwner($owner)
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($owner,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
    [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($vault),$acl)
}
foreach($path in @($parent,$vault,$key)){
    if($path -eq $key -and $Action -in 'Initialize','Restore'){
        if(Test-Path -LiteralPath $key){throw 'Refusing to replace existing key'}
        continue
    }
    if((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected reparse point'}
    if($path -eq $parent){continue}
    $rules=(Get-Acl -LiteralPath $path).GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
    if(!$rules.Count -or @($rules|Where-Object {$_.IdentityReference -ne $owner}).Count){throw 'Signing ACL requires review'}
}
Push-Location $root
try {
    if($Action -eq 'Initialize'){
        node --input-type=module -e "import { initializeKey } from './packaging/update-key.mjs'; initializeKey(process.argv[1],process.argv[2])" $key $pin
        if($LASTEXITCODE){throw 'Initialization failed. Preserve any existing files.'}
    }
    $hex=(Get-Content -LiteralPath $pin -Raw).Trim()
    if($hex -cnotmatch '^[0-9a-f]{64}$'){throw 'Invalid public key'}
    if($Action -in 'Backup','Restore'){
        if($Action -eq 'Backup' -and (Test-Path -LiteralPath $BackupFile)){throw 'Backup file already exists'}
        $password=Read-Host 'Use a password manager. Enter the backup password (24+ random characters)' -AsSecureString
        $plain=[Net.NetworkCredential]::new('',$password).Password
        if($plain.Length -lt 24){throw 'Backup password too short'}
        if($Action -eq 'Backup'){
            $again=Read-Host 'Repeat password' -AsSecureString
            if($plain -cne [Net.NetworkCredential]::new('',$again).Password){throw 'Password mismatch'}
        }
        $start=[Diagnostics.ProcessStartInfo]::new((Get-Command node.exe -CommandType Application).Source)
        $start.WorkingDirectory=$root
        $start.UseShellExecute=$false
        $start.CreateNoWindow=$true
        $start.RedirectStandardInput=$true
        $start.StandardInputEncoding=[Text.UTF8Encoding]::new($false)
        $js="import {transferKey} from './packaging/update-key.mjs'; import {readFileSync} from 'node:fs';transferKey(...process.argv.slice(1),readFileSync(0))"
        foreach($arg in '--input-type=module','-e',$js,$Action,$key,$hex,$BackupFile){$start.ArgumentList.Add($arg)}
        $child=[Diagnostics.Process]::Start($start)
        try {
            $child.StandardInput.Write($plain)
            $child.StandardInput.Close()
            $child.WaitForExit()
            if($child.ExitCode){throw 'Key transfer failed'}
        } finally {$child.Dispose();$plain=$null;$password.Dispose();if($again){$again.Dispose()}}
    }
    node --input-type=module -e "import { readKey,checkKey } from './packaging/update-key.mjs'; checkKey(readKey(process.argv[1]),process.argv[2])" $key $hex
    if($LASTEXITCODE){throw 'Signing key validation failed'}
    if($Action -eq 'Preflight'){
        $beforeKey=$env:FIREM_SIGNING_KEY
        $beforePin=$env:FIREM_UPDATE_PUBLIC_KEY
        try {
            $env:FIREM_SIGNING_KEY=$key
            $env:FIREM_UPDATE_PUBLIC_KEY=$hex
            node packaging/package.mjs --preflight
            $status=$LASTEXITCODE
        } finally {
            $env:FIREM_SIGNING_KEY=$beforeKey
            $env:FIREM_UPDATE_PUBLIC_KEY=$beforePin
        }
        exit $status
    }
    "Current-user ACL, DPAPI round-trip, Ed25519 sign/verify and public pin passed"
    "Public key: $hex"
} finally { Pop-Location }
