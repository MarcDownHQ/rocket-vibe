# Installs dist/*-setup.exe on a CI machine, starts the app from a link and in
# the background, plays audio and video, opens the call window and the player,
# soaks, and uninstalls: the package's DLLs and the link registration are only
# proven on a real Windows.
$ErrorActionPreference = "Stop"
Set-Location "$PSScriptRoot/.."
$program = "rocket-vibe.exe"

$setup = Get-ChildItem dist/*-setup.exe | Select-Object -First 1
# What an install from before the rename left in the Start menu.
$programs = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
New-Item -ItemType Directory -Force "$programs\rocket-vibe" | Out-Null
New-Item -ItemType File -Force "$programs\rocket-vibe\rocket-vibe.lnk" | Out-Null
$app = "$env:LOCALAPPDATA\Programs\rocket-vibe"
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
function Install-RocketVibe {
  $process = Start-Process $setup.FullName -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru -Wait
  if ($process.ExitCode -ne 0) { throw "Setup failed with exit code $($process.ExitCode)" }
}
if ($null -ne (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).'rocket-vibe') { throw "Expected a clean Run key" }
Install-RocketVibe
if ($null -ne (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).'rocket-vibe') { throw "Setup enabled start at login" }

# What the GTK app left: its program and libraries, started at login.
$former = "$app\bin\rocket-vibe-gtk.exe", "$app\share\glib-2.0\schemas\gschemas.compiled", "$app\etc\fonts\fonts.conf"
foreach ($file in $former) { New-Item -ItemType File -Force $file | Out-Null }
Set-ItemProperty $runKey "rocket-vibe" "`"$($former[0])`" --background"
Install-RocketVibe
$exe = "$app\bin\$program"
if (-not (Test-Path $exe)) { throw "not installed at $exe" }
foreach ($file in $former) { if (Test-Path $file) { throw "$file is still there" } }
$login = (Get-ItemProperty $runKey).'rocket-vibe'
if ($login -ne "`"$exe`" --background") { throw "start at login still opens $login" }
# The voice sidecar beside the exe, where voice::available() looks.
& "$app\bin\rv-voice.exe" --version
if ($LASTEXITCODE -ne 0) { throw "rv-voice.exe does not run from the install" }
if (-not (Test-Path "$programs\RocketVibe\RocketVibe.lnk")) { throw "no Start menu shortcut" }
if (Test-Path "$programs\rocket-vibe") { throw "the former Start menu shortcut is still there" }
$command = (Get-ItemProperty "HKCU:\Software\Classes\rocketvibe\shell\open\command").'(default)'
if ($command -notlike "*$program*%1*") { throw "rocketvibe:// is not registered: $command" }
# A crash leaves a minidump for the diagnosis below.
$dumps = "$env:RUNNER_TEMP\dumps"
New-Item -ItemType Directory -Force $dumps | Out-Null
$wer = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\$program"
New-Item -Force $wer | Out-Null
Set-ItemProperty $wer DumpFolder $dumps
Set-ItemProperty $wer DumpType 1 -Type DWord
# Started without redirection, as a user would. On an early exit,
# again with the streams captured, to say why.
$run = Start-Process $exe -ArgumentList "rocketvibe://room/smoke" -WorkingDirectory "$app\bin" -PassThru
Start-Sleep -Seconds 10
if ($run.HasExited) {
  Write-Output "== exit code $($run.ExitCode); its log:"
  Get-Content "$env:LOCALAPPDATA\rocket-vibe-rs\rocket-vibe.log" -ErrorAction SilentlyContinue
  Write-Output "== crash report:"
  Get-WinEvent -FilterHashtable @{ LogName = "Application"; Id = 1000 } -MaxEvents 1 -ErrorAction SilentlyContinue |
    ForEach-Object { $_.Message }
  $cdb = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe" -ErrorAction SilentlyContinue
  $dump = Get-ChildItem "$dumps\*.dmp" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($cdb -and $dump) {
    Write-Output "== crash stack:"
    & $cdb.FullName -z $dump.FullName -c ".ecxr; kb 40; q" 2>&1 | Select-String -Pattern "^[0-9a-f]{2} |ExceptionCode|ucrtbase|^ChildEBP|RetAddr"
  } else { Write-Output "== no debugger ($cdb) or no dump ($dump)" }
  $again = Start-Process $exe -ArgumentList "rocketvibe://room/smoke" -WorkingDirectory "$app\bin" -PassThru `
    -RedirectStandardError "$env:RUNNER_TEMP\app-stderr.txt" -RedirectStandardOutput "$env:RUNNER_TEMP\app-stdout.txt"
  Start-Sleep -Seconds 10
  Write-Output "== relaunched with captured streams: exited $($again.HasExited); its stderr:"
  if (-not $again.HasExited) { Stop-Process -Id $again.Id -Force }
  Get-Content "$env:RUNNER_TEMP\app-stderr.txt" -ErrorAction SilentlyContinue
  throw "the app exited at start with code $($run.ExitCode)"
}
Get-Content "$env:LOCALAPPDATA\rocket-vibe-rs\rocket-vibe.log" -Tail 20 -ErrorAction SilentlyContinue
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$shot = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
[System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$shot.Save("$env:RUNNER_TEMP\screenshot.png")
Stop-Process -Id $run.Id -Force
Start-Sleep -Seconds 2
# Started in the background: running, in the notification area, no window;
# a second launch hands the running app its link and brings the window back.
$bg = Start-Process $exe -ArgumentList "--background" -WorkingDirectory "$app\bin" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\background-out.txt"
Start-Sleep -Seconds 8
$bg.Refresh()
if ($bg.HasExited) { throw "a background start left (exit $($bg.ExitCode))" }
if ($bg.MainWindowHandle -ne 0) { throw "a background start showed the window" }
$second = Start-Process $exe -ArgumentList "rocketvibe://room/smoke" -WorkingDirectory "$app\bin" -PassThru
Start-Sleep -Seconds 6
if (-not $second.HasExited) { Stop-Process -Id $second.Id -Force; throw "a second launch kept running beside the first" }
$bg.Refresh()
$shown = $bg.MainWindowHandle -ne 0
Stop-Process -Id $bg.Id -Force
Start-Sleep -Seconds 2
Get-Content "$env:RUNNER_TEMP\background-out.txt" -ErrorAction SilentlyContinue
if (-not $shown) { throw "the second launch did not bring the window back" }
if (-not (Select-String -Path "$env:RUNNER_TEMP\background-out.txt" -Pattern "native: tray icon added" -Quiet)) { throw "no notification-area icon" }
# Start at login: the Run value is written, taken away, written again for the uninstaller.
foreach ($state in "on", "off", "on") {
  $env:RV_SMOKE_AUTOSTART = $state
  $switch = Start-Process $exe -WorkingDirectory "$app\bin" -PassThru -Wait -RedirectStandardOutput "$env:RUNNER_TEMP\autostart.txt"
  Get-Content "$env:RUNNER_TEMP\autostart.txt" -ErrorAction SilentlyContinue
  $login = (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).'rocket-vibe'
  if ($switch.ExitCode -ne 0) { throw "start at login not switched $state" }
  if ($state -eq "on" -and $login -notlike "*$program*--background") { throw "start at login not written: $login" }
  if ($state -eq "off" -and $login) { throw "start at login not taken away: $login" }
}
Remove-Item Env:RV_SMOKE_AUTOSTART
# Sample messages without a server: how text, emoji and times line up here.
$env:GST_PLUGIN_SYSTEM_PATH_1_0 = "$app\lib\gstreamer-1.0"
$env:GST_PLUGIN_PATH_1_0 = "$app\lib\gstreamer-1.0"
$env:GST_REGISTRY_1_0 = "$env:RUNNER_TEMP\rocket-vibe-gallery-registry.bin"
$env:RV_SMOKE_GALLERY = "1"
$media = "$env:GITHUB_WORKSPACE\apps\desktop\tests\media"
$env:RV_SMOKE_MEDIA = "$media\voice.ogg|$media\voice.m4a|$media\video.mp4"
$gallery = Start-Process $exe -WorkingDirectory "$app\bin" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\gallery-out.txt"
Start-Sleep -Seconds 8
for ($i = 0; $i -lt 20 -and @(Select-String -Path "$env:RUNNER_TEMP\gallery-out.txt" -Pattern "smoke: media " -ErrorAction SilentlyContinue).Count -lt 3; $i++) { Start-Sleep -Seconds 1 }
$shot = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
[System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$shot.Save("$env:RUNNER_TEMP\gallery.png")
if (-not $gallery.HasExited) { Stop-Process -Id $gallery.Id -Force }
Get-Content "$env:RUNNER_TEMP\gallery-out.txt" -ErrorAction SilentlyContinue
Remove-Item Env:RV_SMOKE_MEDIA, Env:GST_PLUGIN_SYSTEM_PATH_1_0, Env:GST_PLUGIN_PATH_1_0, Env:GST_REGISTRY_1_0
$played = @(Select-String -Path "$env:RUNNER_TEMP\gallery-out.txt" -Pattern "smoke: media .* ok").Count
if ($played -ne 3) { throw "audio or video did not play ($played of 3)" }
# The gallery's plain and rich toasts: Windows drops a toast whose XML it refuses.
if (-not (Select-String -Path "$env:RUNNER_TEMP\gallery-out.txt" -Pattern "smoke: native toasts delivered Some\([2-9]")) { throw "a gallery toast was refused" }
# The call window: WebView2 in a window of the app, on the page it was given.
$env:RV_SMOKE_CALL = "https://example.org/"
$call = Start-Process $exe -WorkingDirectory "$app\bin" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\call-out.txt"
Start-Sleep -Seconds 15
$shot = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
[System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$shot.Save("$env:RUNNER_TEMP\call.png")
if (-not $call.HasExited) { Stop-Process -Id $call.Id -Force }
Remove-Item Env:RV_SMOKE_CALL
Get-Content "$env:RUNNER_TEMP\call-out.txt" -ErrorAction SilentlyContinue
if (-not (Select-String -Path "$env:RUNNER_TEMP\call-out.txt" -Pattern "native: call loaded https://example.org" -Quiet)) {
  Get-Content "$env:LOCALAPPDATA\rocket-vibe-rs\rocket-vibe.log" -Tail 40 -ErrorAction SilentlyContinue
  throw "the call window did not load its page"
}
# The inline player: WebView2 laid over a frame of the list, on the embed page.
$env:RV_SMOKE_PLAYER = "YouTube:aqz-KE-bpKQ"
$player = Start-Process $exe -WorkingDirectory "$app\bin" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\player-out.txt"
Start-Sleep -Seconds 20
$shot = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
[System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$shot.Save("$env:RUNNER_TEMP\player.png")
if (-not $player.HasExited) { Stop-Process -Id $player.Id -Force }
Remove-Item Env:RV_SMOKE_PLAYER
Get-Content "$env:RUNNER_TEMP\player-out.txt" -ErrorAction SilentlyContinue
if (-not (Select-String -Path "$env:RUNNER_TEMP\player-out.txt" -Pattern "native: player loaded https://player.rocket-vibe.invalid/" -Quiet)) {
  Get-Content "$env:LOCALAPPDATA\rocket-vibe-rs\rocket-vibe.log" -Tail 40 -ErrorAction SilentlyContinue
  throw "the player did not load its page"
}
# Soak: rows, toasts and the badge churned for 45 s; the app must still be there, with no panic recorded.
$env:RV_SMOKE_SOAK = "45"
$soak = Start-Process $exe -WorkingDirectory "$app\bin" -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\soak-out.txt"
Start-Sleep -Seconds 55
$survived = Select-String -Path "$env:RUNNER_TEMP\soak-out.txt" -Pattern "soak survived" -Quiet
Get-Content "$env:RUNNER_TEMP\soak-out.txt" -ErrorAction SilentlyContinue
if ($soak.HasExited) { throw "the app died during the soak (exit $($soak.ExitCode))" }
Stop-Process -Id $soak.Id -Force
Remove-Item Env:RV_SMOKE_SOAK, Env:RV_SMOKE_GALLERY
if (-not $survived) { throw "the soak did not finish" }
if (Test-Path "$env:LOCALAPPDATA\rocket-vibe-rs\crash.log") { Get-Content "$env:LOCALAPPDATA\rocket-vibe-rs\crash.log"; throw "a panic was recorded" }
Start-Sleep -Seconds 2
Start-Process "$app\unins000.exe" -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES" -Wait
Start-Sleep -Seconds 3
if (Test-Path "HKCU:\Software\Classes\rocketvibe") { throw "the link registration outlived the uninstall" }
if (Test-Path $exe) { throw "the app outlived the uninstall" }
if ((Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).'rocket-vibe') { throw "start at login outlived the uninstall" }
