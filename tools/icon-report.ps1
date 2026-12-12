param([string]$Zip,[string]$Digest,[string]$Result)
$ErrorActionPreference='Stop'
if((Get-FileHash -LiteralPath $Zip).Hash -ne $Digest){throw 'Unexpected archive'}
$env:LUMA_ICON_PROFILE=Join-Path $env:APPDATA 'Luma Dock\dock.json'
$root=Join-Path $env:TEMP ('LumaIcons-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root,$Result|Out-Null
$env:TEMP=$root
$env:TMP=$root
$env:APPDATA=Join-Path $root 'profile'
$env:LOCALAPPDATA=Join-Path $root 'local'
New-Item -ItemType Directory -Path $env:APPDATA,$env:LOCALAPPDATA|Out-Null
$bin=Join-Path $root 'bin'
[IO.Compression.ZipFile]::ExtractToDirectory($Zip,$bin)
$process=Start-Process -FilePath "$bin\LumaDock.exe" -WorkingDirectory $bin -ArgumentList '--audit-readonly','--icon-report' -PassThru -WindowStyle Hidden
try{
 if(!$process.WaitForExit(60000)){throw 'Icon report timed out'}
 Write-Output "exit $($process.ExitCode) $root"
}finally{
 if(!$process.HasExited){$process.Kill($true);$process.WaitForExit()}
 $profile=Get-ChildItem -LiteralPath $root -Filter 'luma-audit-*' -Directory|Select-Object -First 1 -ExpandProperty FullName
 if($profile){
   foreach($file in 'icons.png','icons.json','errors.log'){
     if(Test-Path -LiteralPath "$profile\$file"){Copy-Item -LiteralPath "$profile\$file" -Destination $Result}
   }
 }
}
if(!(Test-Path "$Result\icons.json")){throw 'missing diagnostics'}
