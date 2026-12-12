$ErrorActionPreference='Stop'
$stage=Join-Path $env:RUNNER_TEMP 'system-services'
python tools/stage-windows.py $stage $env:LUMA_VERSION
if($LASTEXITCODE){throw 'Stage failed'}
New-Item -ItemType Directory 'portable/native','release'|Out-Null
foreach($script in 'build.ps1','build-controls.ps1','build-audio.ps1','build-displays.ps1','build-wifi.ps1'){
  & "$stage/native/$script"
}
Copy-Item -Path "$stage/native/*.exe" -Destination portable/native
Copy-Item -LiteralPath LumaDock.exe,visual.json,json-license.txt,LICENSE,LICENSE-liquid-glass -Destination portable
Copy-Item -LiteralPath licenses -Recurse -Destination portable
@{version='1.0.0-alpha.7';commit=$env:GITHUB_SHA;architecture='Win32 + D3D11 + DirectComposition + DirectWrite + Direct2D';verification='vertical slice';sha256=(Get-FileHash 'portable/LumaDock.exe').Hash}|ConvertTo-Json|Set-Content portable/build-info.json -Encoding utf8NoBOM
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/portable","$PWD/release/LumaDock-1.0.0-Alpha7-win-x64.zip")
Get-FileHash release/*.zip
