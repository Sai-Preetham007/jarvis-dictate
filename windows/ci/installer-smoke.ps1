# CI (windows-latest): install silently, run the installed app (--self-test, then a first
# launch with --smoke), reinstall over it, and uninstall, keeping and then removing the data.
# The repo's vendor/ folder is moved away first, so nothing can be borrowed from it: the
# installed files must be enough.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'

$name = 'Jarvis Dictate'
$dir = Join-Path $env:LOCALAPPDATA $name
$exe = Join-Path $dir 'jarvis-dictate.exe'
$data = Join-Path $env:APPDATA 'Jarvis'
$log = Join-Path $data 'logs\jarvis.log'
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'

function Check($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok: $what"
}

function Run($file, $arguments, $seconds) {
  $p = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
  $null = $p.Handle # keeps ExitCode readable
  if (-not $p.WaitForExit($seconds * 1000)) { $p.Kill(); throw "FAILED: $file $arguments timed out" }
  return $p.ExitCode
}

function Shortcuts { @(Get-ChildItem $startMenu -Recurse -Filter "$name.lnk" -ErrorAction SilentlyContinue) }

function Install {
  Check ((Run $Setup '/S' 300) -eq 0) 'silent install exits 0'
  $files = 'jarvis-dictate.exe', 'sherpa-onnx-c-api.dll', 'onnxruntime.dll', 'models\silero_vad.onnx',
    'models\sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8\model.int8.onnx',
    'models\sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8\tokens.txt',
    'selftest.wav', 'THIRD-PARTY-NOTICES.txt', 'LICENSE.txt', 'uninstall.exe'
  foreach ($f in $files) { Check (Test-Path (Join-Path $dir $f)) "installed $f" }
  Check ((Shortcuts).Count -ge 1) 'Start Menu shortcut'
  Check (Test-Path $uninstKey) 'listed in Installed apps (per user)'
}

# The uninstaller copies itself to TEMP and returns at once: wait for the result.
function Uninstall($arguments) {
  Check ((Run (Join-Path $dir 'uninstall.exe') $arguments 120) -eq 0) "uninstall $arguments starts"
  $until = (Get-Date).AddSeconds(90)
  while (((Test-Path $exe) -or (Test-Path $uninstKey)) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
  Start-Sleep -Seconds 3
  Check (-not (Test-Path $exe)) 'program removed'
  Check (-not (Test-Path (Join-Path $dir 'models'))) 'models removed'
  Check (-not (Test-Path $uninstKey)) 'removed from Installed apps'
  Check ((Shortcuts).Count -eq 0) 'Start Menu shortcut removed'
}

Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
Install

Write-Host '--- self-test of the installed app'
$code = Run $exe '--self-test' 180
if (Test-Path $log) { Get-Content $log }
Check ($code -eq 0) '--self-test exits 0'
$text = Get-Content $log -Raw
Check ($text.Contains("self-test: engine libraries $dir")) 'engine loaded from the install folder'
Check ($text.Contains("self-test: models $dir\models")) 'models loaded from the install folder'
Check ($text -match 'self-test passed') 'the shipped clip was transcribed'

Write-Host '--- first launch of the installed app'
Remove-Item -Recurse -Force $data
Check ((Run $exe '--smoke' 120) -eq 0) '--smoke exits 0'
Get-Content $log
$text = Get-Content $log -Raw
foreach ($want in 'tray ready', 'engine: parakeet, 2 thread(s), loaded', 'hotkey hook installed',
    'welcome page: welcome', 'welcome page: mic', 'welcome page: try', 'welcome page: voice',
    'welcome page: done', 'welcome guide done', 'test report saved', 'smoke test done') {
  Check ($text.Contains($want)) "log says '$want'"
}
$report = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Jarvis-test-report.txt'
Check (Test-Path $report) 'test report saved to the Desktop'
Get-Content $report -TotalCount 10
$settings = Join-Path $data 'settings.json'
Check ((Get-Content $settings -Raw).Contains('"onboardingDone": true')) 'welcome guide recorded as done'

Write-Host '--- reinstall over it (an update) keeps the settings'
Install
Check ((Get-Content $settings -Raw).Contains('"onboardingDone": true')) 'settings kept'

Write-Host '--- uninstall keeps your data unless asked'
Set-ItemProperty -Path $runKey -Name $name -Value "`"$exe`" --autostart" # as "Open at login" does
Uninstall '/S'
Check (Test-Path $settings) '%APPDATA%\Jarvis kept'
Check ($null -eq (Get-ItemProperty $runKey).$name) 'open-at-login entry removed'

Write-Host '--- uninstall with "Delete app data"'
Install
Uninstall '/S /DELETEAPPDATA'
Check (-not (Test-Path $data)) '%APPDATA%\Jarvis removed when asked'

Write-Host 'installer smoke test passed'
