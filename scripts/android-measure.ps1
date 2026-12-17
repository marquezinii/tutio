# Measures Tutio on a connected Android phone: cold start, the time until the home screen is
# usable, and memory on the home screen.
# The numbers the spec's targets talk about (start ≤ 1.5 s, home ≤ 150 MB) only mean something on
# a real phone: an emulator draws on the CPU, which inflates the WebView's memory.
#
#   1. On the phone: Settings › About › tap "Build number" 7× › Developer options › USB debugging.
#   2. Plug it in, accept the "Allow USB debugging?" prompt.
#   3. Open Tutio once and finish the welcome screens (so it lands on the home).
#   4. . C:\Tools\env.ps1; .\scripts\android-measure.ps1            # measures what is installed
#      .\scripts\android-measure.ps1 -Apk Tutio_..._arm64.apk         # installs that APK first
param(
    [string]$Apk,
    [int]$Runs = 3,
    [int]$SettleSecs = 15
)
$ErrorActionPreference = "Stop"
$pkg = "app.tutio.android"
$activity = "$pkg/.MainActivity"

$devices = @(adb devices | Select-String "\tdevice$")
if ($devices.Count -ne 1) { throw "Connect exactly one phone with USB debugging on (found $($devices.Count))." }
$model = (adb shell getprop ro.product.model).Trim()
$android = (adb shell getprop ro.build.version.release).Trim()

if ($Apk) {
    Write-Host "Installing $Apk ..."
    adb install -r $Apk | Select-Object -Last 1
}
if (-not (adb shell pm list packages $pkg)) { throw "Tutio is not installed on the phone." }
$version = ((adb shell dumpsys package $pkg | Select-String "versionName=") -split "=")[1].Trim()

# Cold start: force-stop, then let the system time the launch to the first frame. The app also
# logs (tag Tutio) when the home has drawn its rows: "startup stage=home ms=<since process start>".
$homes = @()
$times = foreach ($i in 1..$Runs) {
    adb shell am force-stop $pkg
    Start-Sleep 2
    adb logcat -c
    $out = adb shell am start -W -n $activity
    [int](($out | Select-String "TotalTime:") -replace "\D", "")
    foreach ($wait in 1..20) {
        $line = adb logcat -d -s Tutio:I | Select-String "startup stage=home ms=(\d+)" | Select-Object -Last 1
        if ($line) { $homes += [int]$line.Matches[0].Groups[1].Value; break }
        Start-Sleep -Milliseconds 500
    }
}

# Memory: the app process plus the WebView renderer it started (a separate process).
function Get-SandboxPids {
    @(adb shell "ps -A -o PID,NAME" | Select-String "sandboxed_process" | ForEach-Object { ($_.Line.Trim() -split "\s+")[0] } | Where-Object { $_ })
}
adb shell am force-stop $pkg
Start-Sleep 2
$before = Get-SandboxPids
adb shell am start -W -n $activity | Out-Null
Write-Host "Waiting $SettleSecs s on the home screen ..."
Start-Sleep $SettleSecs
$renderers = Get-SandboxPids | Where-Object { $before -notcontains $_ }

function Get-PssMb([string]$target) {
    $line = adb shell dumpsys meminfo $target | Select-String "TOTAL PSS:"
    if (-not $line) { return 0 }
    [math]::Round([int](($line -split "TOTAL PSS:")[1].Trim() -split "\s+")[0] / 1024, 1)
}
$appMb = Get-PssMb $pkg
$rendererMb = 0
foreach ($p in $renderers) { $rendererMb += Get-PssMb $p }
$total = [math]::Round($appMb + $rendererMb, 1)
$avg = [math]::Round(($times | Measure-Object -Average).Average)
$homeAvg = if ($homes) { [math]::Round(($homes | Measure-Object -Average).Average) } else { $null }

Write-Host ""
Write-Host "Tutio $version on $model (Android $android)"
Write-Host ("Cold start   {0} ms (runs: {1})   target <= 1500 ms {2}" -f $avg, ($times -join ", "), $(if ($avg -le 1500) { "OK" } else { "MISSED" }))
if ($null -ne $homeAvg) {
    Write-Host ("Home usable  {0} ms (runs: {1})   after the process starts, catalogs loaded" -f $homeAvg, ($homes -join ", "))
} else {
    Write-Host "Home usable  not logged (no 'startup stage=home' line within 10 s: is the home empty?)"
}
Write-Host ("Home memory  {0} MB = app {1} + WebView {2}   target <= 150 MB {3}" -f $total, $appMb, $rendererMb, $(if ($total -le 150) { "OK" } else { "MISSED" }))
if (-not $renderers) { Write-Host "(no new WebView renderer found: its memory may be counted elsewhere)" }
