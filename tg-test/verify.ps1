$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
try {
$work=Join-Path $env:TEMP ("tg-validate-"+[guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
$exe=Join-Path $work 'qa_verify.exe'
$params=@('--edition=2024','tg-test/verify.rs','-L','dependency=target/debug/deps','-o',$exe)
foreach($name in 'lua','package','log','layout','canvas','render','recording','screenshot'){
  $params+=@('--extern',"tg_service_$name=target/debug/libtg_service_$name.rlib")
}
foreach($lib in Get-ChildItem "$HOME/.cargo/registry/src/*/winapi-x86*/lib/libwinapi_kernel32.a","$HOME/.cargo/registry/src/*/windows_x86_64_gnu-*/lib/libwindows*.a","target/debug/build/mlua-sys-*/out/lib/liblua*.a"){
 $params+=@('-L',$lib.DirectoryName)
}
rustc @params
if($LASTEXITCODE){exit $LASTEXITCODE}
Add-Type -AssemblyName System.IO.Compression.FileSystem
foreach($case in 'all','packs500','stress'){
 $dir='tg-test/overlay'
 if($case -ne 'all'){
   $dir=Join-Path $work $case
   [IO.Compression.ZipFile]::ExtractToDirectory("$PSScriptRoot/cases/$case.zip",$dir)
 }
 & $exe $dir
 if($LASTEXITCODE){exit $LASTEXITCODE}
}
} finally {
 Pop-Location
 if($work -and (Test-Path -LiteralPath $work)){
   $full=(Resolve-Path -LiteralPath $work).ProviderPath
   if(([IO.Path]::GetDirectoryName($full) -eq (Resolve-Path $env:TEMP).ProviderPath.TrimEnd('\')) -and ([IO.Path]::GetFileName($full) -match '^tg-validate-[0-9a-f-]{36}$')){
     Remove-Item -LiteralPath $full -Recurse -Force
   }
 }
}
