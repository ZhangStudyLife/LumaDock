$ErrorActionPreference='Stop'
$stage=Join-Path $env:RUNNER_TEMP 'system-services'
python tools/stage-windows.py $stage $env:LUMA_VERSION
if($LASTEXITCODE){throw 'Stage failed'}
New-Item -ItemType Directory 'portable/native','release'|Out-Null
python graphics/adapt-services.py "$stage/native"
if($LASTEXITCODE){throw 'Service adapter failed'}
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$handlers=Get-ChildItem -LiteralPath "$stage/native" -Filter '*.service.cs'|Select-Object -ExpandProperty FullName
& $compiler /nologo /target:exe /platform:x64 /optimize+ /codepage:65001 /main:DeviceHub /reference:System.Management.dll /reference:System.Web.Extensions.dll /reference:System.Runtime.dll /reference:System.Runtime.WindowsRuntime.dll /reference:System.Runtime.InteropServices.WindowsRuntime.dll "/reference:$env:WINDIR\System32\WinMetadata\Windows.Devices.winmd" "/reference:$env:WINDIR\System32\WinMetadata\Windows.Foundation.winmd" "/out:$PWD\portable\native\DeviceHub.exe" "$PSScriptRoot\DeviceHub.cs" $handlers
if($LASTEXITCODE){throw 'DeviceHub failed'}
Copy-Item -LiteralPath LumaDock.exe,visual.json,json-license.txt,LICENSE,LICENSE-liquid-glass -Destination portable
Copy-Item -LiteralPath licenses -Recurse -Destination portable
@{version='1.0.0-alpha.7';commit=$env:GITHUB_SHA;architecture='Win32 + D3D11 + DirectComposition + DirectWrite + Direct2D';verification='vertical slice';sha256=(Get-FileHash 'portable/LumaDock.exe').Hash}|ConvertTo-Json|Set-Content portable/build-info.json -Encoding utf8NoBOM
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/portable","$PWD/release/LumaDock-1.0.0-Alpha7-win-x64.zip")
Get-FileHash release/*.zip
