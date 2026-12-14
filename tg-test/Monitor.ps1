# Record one application process without starting, changing or stopping it.
param([Parameter(Mandatory=$true)][int]$ProcessId,
 [ValidateRange(1,3600)][int]$Seconds=300,
 [ValidateRange(1,10000)][int]$Samples=25)
$ErrorActionPreference='Stop'
$first=Get-Process -Id $ProcessId
if($first.ProcessName -ne 'tg'){throw 'Expected tg.exe'}
$started=$first.StartTime
$out=Join-Path $PSScriptRoot "monitor-$ProcessId-$(Get-Date -Format yyyyMMdd-HHmmss).csv"
Write-Output $out
for($i=0;$i -lt $Samples;$i++){
 $p=Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
 if(!$p -or $p.StartTime -ne $started){break}
 [pscustomobject]@{
  Time=(Get-Date).ToString('o')
  PID=$p.Id
  WorkingSetBytes=$p.WorkingSet64
  PrivateBytes=$p.PrivateMemorySize64
  Handles=$p.HandleCount
  Threads=$p.Threads.Count
  CpuSeconds=$p.CPU
  FreeBytes=([IO.DriveInfo]::new([IO.Path]::GetPathRoot($p.Path))).AvailableFreeSpace
 } | Export-Csv -NoTypeInformation -Encoding UTF8 -Append -LiteralPath $out
 if($i+1 -lt $Samples){Start-Sleep -Seconds $Seconds}
}
