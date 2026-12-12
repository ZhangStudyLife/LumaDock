$ErrorActionPreference='Stop'
$root=$PWD.Path
$stage=Join-Path $env:RUNNER_TEMP 'fidelity'
$ref=Join-Path $env:RUNNER_TEMP 'reference'
python tools/stage-windows.py $stage $env:LUMA_VERSION
if($LASTEXITCODE){throw 'stage'}
python tools/stage-windows.py $ref --baseline
if($LASTEXITCODE){throw 'reference'}
foreach($path in @($stage,$ref)){
  Push-Location $path
  try {
    if($path -eq $stage){
      Copy-Item "$root/Icons.exe" native/
      Copy-Item "$root/json-license.txt" licenses/
      npm ci
      if($LASTEXITCODE){throw 'npm ci'}
    } else {
      New-Item -ItemType Junction -Path node_modules -Target "$stage\node_modules" | Out-Null
    }
    npm run native
    if($LASTEXITCODE){throw 'native'}
    npm run build
    if($LASTEXITCODE){throw 'renderer'}
    node "$root/tools/check-renderer.mjs" "$path/dist/assets"
    if($LASTEXITCODE){throw 'stylesheet / WebGL mismatch'}
    if($path -eq $stage){
      npm test
      if($LASTEXITCODE){throw 'tests'}
      node --test scripts/alpha6.test.cjs
      if($LASTEXITCODE){throw 'regression tests'}
    }
    node scripts/pack.cjs --public
    if($LASTEXITCODE){throw 'packing'}
    $packed=(Get-ChildItem release -Directory | Select-Object -First 1).FullName
    if($path -eq $stage){
      New-Item -ItemType Directory -Path "$root/fidelity" | Out-Null
      @{version='1.0.0-alpha.6.1';commit=$env:GITHUB_SHA;architecture='Electron + React WebGL2 + native WIC';reference='cabe38f0c6fcc886b8974536f53c3cb919dfecea';sha256=(Get-FileHash "$packed/LumaDock.exe").Hash;purpose='Icon verification only'}|ConvertTo-Json|Set-Content "$packed/build-info.json" -Encoding utf8NoBOM
      $out="$root/fidelity/LumaDock-$env:LUMA_VERSION-win-x64.zip"
      [IO.Compression.ZipFile]::CreateFromDirectory($packed,$out)
      Get-FileHash $out
      New-Item -ItemType Directory "$root/readers/resources/app/native" -Force|Out-Null
      Copy-Item native/Audio.exe,native/Controls.exe,native/Displays.exe "$root/readers/resources/app/native"
      [IO.Compression.ZipFile]::CreateFromDirectory("$root/readers","$root/devices.zip")
    }else{
      [IO.Compression.ZipFile]::CreateFromDirectory("$packed/resources/app","$root/reference-app.zip")
    }
  }finally{Pop-Location}
}
