param([Parameter(Mandatory)][int]$RootId,[Parameter(Mandatory)][string]$Result,[int]$Seconds=45,[ValidateSet('observation','idle','mixed')][string]$Phase='observation')
$ErrorActionPreference='Stop'
$process=Get-Process -Id $RootId
if($process.ProcessName -ne 'LumaDock'){throw 'not a dock'}
New-Item -ItemType Directory -Path $Result|Out-Null
$roles=@{}
Get-CimInstance Win32_Process -Filter "Name='LumaDock.exe'"|Where-Object {$_.ProcessId -eq $RootId -or $_.ParentProcessId -eq $RootId}|ForEach-Object {
  $roles[[string]$_.ProcessId]=if($_.CommandLine -match '--type=([\w-]+)'){$Matches[1]}else{'main'}
}
@{pid=$RootId;roles=$roles;start=$process.StartTime;exe=(Get-FileHash -LiteralPath $process.Path).Hash;kind='normal desktop';formal=$false}|ConvertTo-Json|Set-Content "$Result\metadata.json"
$rows=[Collections.Generic.List[object]]::new()
$watch=[Diagnostics.Stopwatch]::StartNew()
for($i=0;$i -le $Seconds;$i++){
    $delay=[int]($i*1000-$watch.ElapsedMilliseconds)
    if($delay -gt 0){Start-Sleep -Milliseconds $delay}
    $t=$watch.Elapsed.TotalSeconds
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

}
$rows|ConvertTo-Json -Depth 8 -Compress|Set-Content "$Result\raw.json" -Encoding utf8NoBOM
Write-Output "$($rows.Count) samples"
