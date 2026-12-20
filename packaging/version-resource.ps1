# Generate VERSIONINFO for firem-service.exe without modifying the linked PE.
param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference='Stop'
$version=(Get-Content "$PSScriptRoot\..\VERSION" -Raw).Trim()
if($version -notmatch '^\d+\.\d+\.\d+(-[a-z0-9.-]+)?$'){throw 'Invalid version'}
if(!(Select-String -LiteralPath "$PSScriptRoot\..\crates\service\Cargo.toml" -SimpleMatch ('version = "'+$version+'"') -Quiet)){throw 'Service version mismatch'}
$numeric=$version.Split('-')[0].Replace('.',',')+',0'
$source=Join-Path $Directory 'firem-version.rc'
@"
1 VERSIONINFO
FILEVERSION $numeric
PRODUCTVERSION $numeric
FILEOS 0x40004L
FILETYPE 1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "ProductName", "FIREM\0"
      VALUE "ProductVersion", "$version\0"
      VALUE "FileDescription", "FIREM Service\0"
      VALUE "FileVersion", "$version\0"
      VALUE "OriginalFilename", "firem-service.exe\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"@ | Set-Content -LiteralPath $source -Encoding ascii
$hostTriple=(rustc -vV | Select-String '^host: ').Line.Substring(6)
$triple=if($env:CARGO_BUILD_TARGET){$env:CARGO_BUILD_TARGET}else{$hostTriple}
switch($triple) {
    'x86_64-pc-windows-gnu' {
        $obj="$source.o"
        & windres.exe --target=pe-x86-64 -i $source -O coff -o $obj | Out-Host
    }
    'x86_64-pc-windows-msvc' {
        $obj="$source.res"
        $rc=Get-Command rc.exe -ErrorAction SilentlyContinue
        if(!$rc){
            $rc=Get-ChildItem -Path "$([Environment]::GetFolderPath('ProgramFilesX86'))\Windows Kits\10\bin\10.*\x64\rc.exe" |
                Sort-Object {[version]$_.Directory.Parent.Name} -Descending | Select-Object -First 1
        }
        if(!$rc){throw 'Windows SDK rc.exe required'}
        $compiler=if($rc -is [IO.FileInfo]){$rc.FullName}else{$rc.Source}
        & $compiler /nologo /fo $obj $source | Out-Host
    }
    default {throw "Unsupported release target $triple"}
}
if($LASTEXITCODE -or !(Test-Path -LiteralPath $obj)){throw 'Version resource compilation failed'}
$obj
