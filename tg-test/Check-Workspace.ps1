# Run development checks without cleaning Cargo or touching installed games.
[CmdletBinding()]
param([switch]$Smoke)
$ErrorActionPreference='Stop'
$report=Join-Path $PSScriptRoot ("checks-"+(Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $report | Out-Null
Push-Location "$PSScriptRoot/.."
function Invoke-QACargo([string]$Name,[string[]]$Arguments) {
 $log=Join-Path $report "$Name.log"
 Write-Host "cargo $Arguments"
 & cargo @Arguments *> $log
 $code=$LASTEXITCODE
 "$code cargo $Arguments" | Add-Content -LiteralPath "$report/results.txt"
 if($code){ throw "Failed: $log" }
}
try {
 Invoke-QACargo 'fmt' @('fmt','--all','--check')
 Invoke-QACargo 'build' @('build','--workspace','--locked','-j','2')
 Invoke-QACargo 'tests' @('test','--workspace','--locked','--no-fail-fast','-j','2','--','--test-threads=1')
 Invoke-QACargo 'clippy' @('clippy','--workspace','--locked','--all-targets','-j','2')
 if($Smoke){
  $metadata=cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
  if($LASTEXITCODE){throw 'Cannot read Cargo metadata'}
  foreach($pkg in $metadata.packages){
   foreach($example in $pkg.targets){
    if($example.kind -contains 'example' -and $example.name -like '*_smoke'){
      $params=@('run','--locked','-j','2','-p',$pkg.name,'--example',$example.name)
      if($example.name -eq 'video_smoke'){$params+=@('--',$PWD.Path)}
      Invoke-QACargo "$($pkg.name)-$($example.name)" $params
    }
   }
  }
 }
} finally {
 Pop-Location
 Write-Host $report
}
