# Copy a clean build into a new, isolated deployment. Never copy player data.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][ValidateSet('clean','all','bad','fault','packs1','packs100','packs500','stress')][string]$Case,
 [Parameter(Mandatory=$true)][string]$Destination,
 [string]$Source='E:\Code\tg-test'
)
$ErrorActionPreference='Stop'
$src=(Resolve-Path -LiteralPath $Source).ProviderPath.TrimEnd('\')
$dst=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination).TrimEnd('\')
if((Test-Path -LiteralPath $dst) -or $dst.StartsWith($src+'\',[StringComparison]::OrdinalIgnoreCase)){
 throw 'Use a new directory outside of the source.'
}
foreach($item in 'tg.exe','assets','scripts','system'){
 $p=Join-Path $src $item
 if(!(Test-Path -LiteralPath $p)){ throw "Missing $p" }
 if(((Get-Item -LiteralPath $p).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    (Get-ChildItem -LiteralPath $p -Recurse -Force | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint } | Select-Object -First 1)){
   throw "Source contains a link: $p"
 }
}
if($Case -notin 'all','clean'){
 $archive=Join-Path $PSScriptRoot "cases\$Case.zip"
 if(!(Test-Path -LiteralPath $archive)){throw 'Missing QA archive'}
}
New-Item -ItemType Directory -Path $dst -ErrorAction Stop | Out-Null
foreach($item in 'tg.exe','assets','scripts','system'){
 Copy-Item -LiteralPath (Join-Path $src $item) -Destination $dst -Recurse
}
if($Case -eq 'all'){
 Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'overlay\data') -Destination $dst -Recurse
} elseif($Case -ne 'clean'){
 Add-Type -AssemblyName System.IO.Compression.FileSystem
 [IO.Compression.ZipFile]::ExtractToDirectory($archive,$dst)
}
if($Case -ne 'clean'){
 [IO.File]::WriteAllText((Join-Path $dst '.qa-copy'),$dst)
}
Write-Output (Join-Path $dst 'tg.exe')
