$ErrorActionPreference = 'Stop'
$check = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString())
$env:APPDATA = $check
$env:LUMA_RENDER_CHECK = $check
$folder = New-Item -ItemType Directory -Path "$check\.luma-update-ci" -Force
$flag = Join-Path $folder.FullName 'started'
$runtime = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application" -Filter msedgewebview2.exe -Recurse -ErrorAction SilentlyContinue
if (!$runtime) {
    Write-Warning 'Cannot verify renderer startup on this runner without WebView2'
    return
}
$app = Start-Process -FilePath (Resolve-Path 'stage/LumaDock.exe') -ArgumentList '--updated',('"' + $flag + '"') -PassThru -WindowStyle Hidden
try {
    for ($i = 0; $i -lt 45 -and !$app.HasExited; $i++) {
        if ((Test-Path $flag) -and (Test-Path "$check\dock") -and (Test-Path "$check\finder")) { break }
        Start-Sleep -Seconds 1
    }
    if (Test-Path "$check\Luma Dock\errors.log") {Get-Content "$check\Luma Dock\errors.log" -Tail 10}
    if ($app.HasExited -or !(Test-Path $flag) -or (Get-Content $flag -Raw) -ne $env:LUMA_VERSION) {throw 'Dock did not acknowledge startup'}
    if ((Test-Path "$check\quick") -or (Test-Path "$check\settings")) {throw 'Unexpected prewarmed panel'}
    foreach ($view in 'dock','finder') {
        $renderer = Get-Content "$check\$view" -Raw
        Write-Output "$view renderer $renderer"
    }
} finally {
    if (!$app.HasExited) { $app.Kill($true) }
}
