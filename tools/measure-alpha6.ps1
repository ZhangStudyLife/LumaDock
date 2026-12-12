param(
  [Parameter(Mandatory)][ValidateSet('reference','fidelity','webview','d3d','native7')][string]$Kind,
  [Parameter(Mandatory)][string]$Archive,
  [Parameter(Mandatory)][string]$Digest,
  [Parameter(Mandatory)][string]$Revision,
  [Parameter(Mandatory)][string]$Result,
  [string]$Reference,
  [switch]$PanelOnly,
  [switch]$Render,
  [switch]$Soak,
  [string]$ReferenceDigest
)
$ErrorActionPreference='Stop'
$originalProfile=Join-Path $env:APPDATA 'Luma Dock\dock.json'
$root=Join-Path $env:TEMP ('LumaTrial-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root,$Result |Out-Null
$env:TEMP=$root
$env:TMP=$root
$env:APPDATA=Join-Path $root 'roaming'
$env:LOCALAPPDATA=Join-Path $root 'local'
New-Item -ItemType Directory -Path $env:APPDATA,$env:LOCALAPPDATA|Out-Null
if($Kind -eq 'native7' -and (Test-Path -LiteralPath $originalProfile)){
  $cfg=Get-Content -LiteralPath $originalProfile -Raw|ConvertFrom-Json
  $cfg.prefs.PSObject.Properties.Remove('weatherCity')
  New-Item -ItemType Directory -Path "$env:APPDATA\Luma Dock"|Out-Null
  @{prefs=$cfg.prefs;pins=$cfg.pins}|ConvertTo-Json -Depth 12|Set-Content "$env:APPDATA\Luma Dock\dock.json" -Encoding utf8NoBOM
}
function Get-VerifiedArchive($file,$expected,$target) {
  Copy-Item -LiteralPath $file -Destination $target
  if ((Get-FileHash -LiteralPath $target).Hash -ne $expected){throw "Digest mismatch for $file"}
}
Get-VerifiedArchive $Archive $Digest "$root\package.zip"
$bin=Join-Path $root 'bin'
[IO.Compression.ZipFile]::ExtractToDirectory("$root\package.zip",$bin)
if($Kind -eq 'reference'){
  Get-VerifiedArchive $Reference $ReferenceDigest "$root\reference.zip"
  [IO.Compression.ZipFile]::ExtractToDirectory("$root\reference.zip","$bin\resources\app",$true)
}
$exe=Join-Path $bin 'LumaDock.exe'
$meta=@{soak=[bool]$Soak;panelOnly=[bool]$PanelOnly;capture=[bool]$Render;kind=$Kind;archive=$Digest;reference=$ReferenceDigest;revision=$Revision;exe=(Get-FileHash $exe).Hash;profile=$root;formal=$false}
if(Test-Path "$bin\resources\app\main.cjs"){
  $meta.main=(Get-FileHash "$bin\resources\app\main.cjs").Hash
}
$watch=[Diagnostics.Stopwatch]::StartNew()
$rows=[Collections.Generic.List[object]]::new()
$arguments=@('--audit-readonly')
if($Soak){$arguments+='--audit-soak'}
$timeout=if($Soak){810}else{118}
if($PanelOnly){$arguments+='--audit-panel'}
if($Render){$arguments+='--audit-render'}
$process=Start-Process -FilePath $exe -WorkingDirectory $bin -ArgumentList $arguments -PassThru -WindowStyle Hidden
$meta.pid=$process.Id
$meta|ConvertTo-Json|Set-Content "$Result\metadata.json"
$last=''
$profile=$null
try {
  while(!$process.HasExited -and $watch.Elapsed.TotalSeconds -lt $timeout) {
    $t=$watch.Elapsed.TotalSeconds
    if(!$profile){$profile=Get-ChildItem -LiteralPath $root -Filter 'luma-audit-*' -Directory|Select-Object -First 1 -ExpandProperty FullName}
    $phase='startup'
    if($profile -and (Test-Path -LiteralPath "$profile\phase")){
      $phase=(Get-Content -LiteralPath "$profile\phase" -Raw)
      if(!$phase){$phase=$last}
    }
    $all=Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property Name,IDProcess,CreatingProcessID,ElapsedTime,WorkingSetPrivate,WorkingSet,PrivateBytes,PercentUserTime,PercentPrivilegedTime
    $tree=[Collections.Generic.HashSet[int]]::new()
    # A recycled PID may be recorded as the original parent of old system processes.
    # Require a monotonic start time on every edge before expanding the tree.
    $birth=@{}
    foreach($row in $all){$birth[[int]$row.IDProcess]=[uint64]$row.ElapsedTime}
    if(!$birth.ContainsKey($process.Id) -or $process.HasExited){break}
    [void]$tree.Add($process.Id)
    do {
      $before=$tree.Count
      foreach($row in $all){
        $parent=[int]$row.CreatingProcessID
        if($tree.Contains($parent) -and $row.ElapsedTime -ge $birth[$parent]){
          [void]$tree.Add($row.IDProcess)
        }
      }
    }while($tree.Count -gt $before)
    $procs=@($all|Where-Object {$tree.Contains($_.IDProcess)}|Select-Object Name,IDProcess,CreatingProcessID,ElapsedTime,WorkingSetPrivate,WorkingSet,PrivateBytes,PercentUserTime,PercentPrivilegedTime)
    if(!$procs.Count){break}
    $filter=($tree|ForEach-Object {"Name LIKE 'pid[_]$_[_]%'"}) -join ' OR '
    $mem=@(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -Filter $filter|Select-Object Name,DedicatedUsage,SharedUsage)
    $engines=@(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter $filter|Where-Object RunningTime -gt 0|Select-Object Name,RunningTime,Timestamp_Sys100NS)
    $private=($procs|Measure-Object WorkingSetPrivate -Sum).Sum/1MB
    $rows.Add([ordered]@{t=$t;phase=$phase;processes=$procs;gpuMemory=$mem;engines=$engines})
    if($last -ne $phase){Write-Output "$Kind $phase $([math]::Round($t,2))s $($tree.Count) processes $([math]::Round($private,2)) MiB";$last=$phase}
    $delay=[int](1000*($t+1-$watch.Elapsed.TotalSeconds))
    if($delay -gt 0){Start-Sleep -Milliseconds $delay}
  }
}finally{
  if(!$process.HasExited){$process.Kill($true);$process.WaitForExit()}
  $rows|ConvertTo-Json -Depth 8 -Compress | Set-Content "$Result\raw.json" -Encoding utf8NoBOM
  if($Kind -eq 'native7'){
    $profile=Join-Path $root ('luma-audit-'+$process.Id)
    $cfg=Join-Path $env:APPDATA 'Luma Dock\dock.json'
    if(Test-Path -LiteralPath $cfg){Remove-Item -LiteralPath $cfg}
    Get-ChildItem -LiteralPath $profile -File -Filter '*.bgra' |Copy-Item -Destination $Result
    if(Test-Path -LiteralPath "$profile\error.txt"){Get-Content "$profile\error.txt"}
  }
  if($profile){
    foreach($file in 'latency.json','fixture-0.png','fixture-50.png','fixture-100.png','brightness.png','volume.png','controls.png','settings.png','brightness.json','volume.json','result.json','gpu.json','dock','finder','quick','settings','d3d.json'){
      if(Test-Path -LiteralPath "$profile\$file"){Copy-Item -LiteralPath "$profile\$file" -Destination $Result}
    }
  }
  Write-Output "exit=$($process.ExitCode) dir=$root"
}
if($process.ExitCode -ne 0 -or !(Test-Path "$Result\result.json")){throw 'missing internal audit result'}
