param(
  [Parameter(Mandatory)][string]$Binary,
  [Parameter(Mandatory)][string]$SHA256,
  [int]$Seconds=30,
  [int]$Rounds=1
)
$ErrorActionPreference='Stop'
if ($Seconds -lt 5 -or $Seconds -gt 1800 -or $Rounds -lt 1 -or $Rounds -gt 3) {throw 'Invalid sample length'}
$source=(Resolve-Path -LiteralPath $Binary).Path
if ((Get-FileHash -LiteralPath $source).Hash -ne $SHA256) { throw 'Unverified binary' }
$settings=Join-Path $env:APPDATA 'Luma Dock\dock.json'
$run=New-Item -ItemType Directory -Path (Join-Path $env:TEMP ('LumaNative-'+[guid]::NewGuid().ToString('N')))
$exe=Join-Path $run.FullName 'LumaDock.exe'
Copy-Item -LiteralPath $source -Destination $exe
if ((Get-FileHash -LiteralPath $exe).Hash -ne $SHA256) { throw 'Copy verification failed' }
$env:APPDATA=$run.FullName
New-Item -ItemType Directory -Path (Join-Path $run.FullName "Luma Dock") | Out-Null
$env:LUMA_BENCH_DIR=$run.FullName
$records=@()
$logical=[Environment]::ProcessorCount
Write-Output "Temporary directory $run"
for ($n=1; $n -le $Rounds; $n++) {
  $trial=New-Item -ItemType Directory -Path (Join-Path $run.FullName "trial-$n")
  $env:LUMA_BENCH_DIR=$trial.FullName
  if(Test-Path -LiteralPath $settings){
    $cfg=Get-Content -LiteralPath $settings -Raw|ConvertFrom-Json
    $cfg.prefs.PSObject.Properties.Remove('weatherCity')
    $cfg.folderPaths=@()
    $cfg|ConvertTo-Json -Depth 12|Set-Content -LiteralPath (Join-Path $trial.FullName dock.json) -Encoding utf8NoBOM
  }
  $status=Join-Path $trial.FullName 'phase'
  $sw=[Diagnostics.Stopwatch]::StartNew()
  $p=Start-Process -FilePath $exe -ArgumentList '--bench',$Seconds -WindowStyle Hidden -WorkingDirectory $trial.FullName -PassThru
  $next=0
  $last=''
  $tree=@{}
  try {
    while(!$p.HasExited -and $sw.Elapsed.TotalSeconds -lt ($Seconds*2+190)){
      $sleep=$next-$sw.ElapsedMilliseconds
      if ($sleep -gt 0) {Start-Sleep -Milliseconds $sleep}
      $next+=1000
      if($p.HasExited){break}
      $rows=Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "Name LIKE 'LumaDock%' OR CreatingProcessID=$($p.Id)" -Property IDProcess,CreatingProcessID,WorkingSetPrivate,WorkingSet,PercentProcessorTime,Name
      $current=@($rows|Where-Object {$_.IDProcess -eq $p.Id -or $_.CreatingProcessID -eq $p.Id})
      if(!$current.Count){continue}
      $phase=if(Test-Path -LiteralPath $status){(Get-Content -LiteralPath $status -Raw)}else{'startup'}
      if(!$phase){continue}
      $private=0;$ws=0
      foreach ($c in $current){
        $tree[[string]$c.IDProcess]=[double]$c.PercentProcessorTime/10000
        $private+=$c.WorkingSetPrivate
        $ws+=$c.WorkingSet
      }
      $records+=[pscustomobject]@{round=$n;phase=$phase;t=$sw.Elapsed.TotalSeconds;cpu=($tree.Values|Measure-Object -Sum).Sum;mem=$private/1MB;rss=$ws/1MB;count=$current.Count}
      if($phase -ne $last){Write-Output "Round $n $phase t=$([int]$sw.Elapsed.TotalSeconds)s private=$([math]::Round($private/1MB,2)) MiB"; $last=$phase}
    }
  } finally {
    if(!$p.HasExited){$p.Kill($true);$p.WaitForExit()}
  }
  Write-Output "Exit $($p.ExitCode)"
  foreach ($f in @('renderer.txt','pass.txt','result.json','error.txt')) {
    $file=Join-Path $trial.FullName $f
    if (Test-Path -LiteralPath $file) {Get-Content -LiteralPath $file -Raw}
  }
  if(Test-Path -LiteralPath "$env:APPDATA\Luma Dock\errors.log"){Get-Content -LiteralPath "$env:APPDATA\Luma Dock\errors.log" -Tail 3}
  $records|Where-Object round -eq $n |ConvertTo-Json -Compress|Set-Content -LiteralPath (Join-Path $trial.FullName 'counters.json')
  if($p.ExitCode -ne 0){break}
}
$stats=foreach ($group in ($records|Group-Object round,phase)){
  $a=$group.Group
  $time=$a[-1].t-$a[0].t
  $cpu=if($time -gt 0){($a[-1].cpu-$a[0].cpu)/$time}else{0}
  $mem=@($a.mem|Sort-Object)
  [pscustomobject]@{sample=$group.Name;duration=[math]::Round($time,2);cpuMS=[math]::Round($cpu,4);cpuPC=[math]::Round($cpu/10/$logical,5);privateMean=[math]::Round(($mem|Measure-Object -Average).Average,3);P95=[math]::Round($mem[[math]::Ceiling($mem.Count*.95)-1],3);peak=[math]::Round($mem[-1],3);rssPeak=[math]::Round(($a.rss|Measure-Object -Maximum).Maximum,2);processes=($a|Measure-Object -Property count -Maximum).Maximum}
}
$stats|ConvertTo-Json -Compress
$records|ConvertTo-Json -Compress|Set-Content -LiteralPath (Join-Path $run.FullName 'samples.json')
