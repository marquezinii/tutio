# Downloads the pinned LGPL libmpv build for Windows into apps/desktop/src-tauri/lib.
# Used by CI and by developers on Windows:  pwsh scripts/fetch-libmpv.ps1
$ErrorActionPreference = "Stop"

$Tag    = "2026-12-06-2a106158fb"
$Asset  = "mpv-dev-lgpl-x86_64-20261206-git-2a106158fb.7z"
$Sha256 = "d547484c5f86b6e5382f15f6e4721464ad8c353b909d9ec262066acbfc36440d"

$Root = Split-Path -Parent $PSScriptRoot
$Dest = Join-Path $Root "apps/desktop/src-tauri/lib"
$Dll  = Join-Path $Dest "libmpv-2.dll"
if (Test-Path $Dll) { Write-Host "libmpv already present: $Dll"; exit 0 }

# 7-Zip unpacks the archive. Its installer doesn't put 7z on PATH, so look in its usual folder
# too, and say so before downloading anything rather than failing after.
$SevenZip = (Get-Command 7z -ErrorAction SilentlyContinue)?.Source
if (-not $SevenZip) {
  $SevenZip = @("$env:ProgramFiles\7-Zip\7z.exe", "${env:ProgramFiles(x86)}\7-Zip\7z.exe") |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $SevenZip) { throw "7-Zip is needed to unpack libmpv: install it (winget install 7zip.7zip) and run this again." }

$Tmp = Join-Path ([IO.Path]::GetTempPath()) "tutio-libmpv"
New-Item -ItemType Directory -Force -Path $Tmp, $Dest | Out-Null
$Archive = Join-Path $Tmp $Asset

Write-Host "Downloading $Asset"
# GitHub's download servers sometimes answer 5xx for a moment; retry instead of failing the build.
Invoke-WebRequest -Uri "https://github.com/zhongfly/mpv-winbuild/releases/download/$Tag/$Asset" -OutFile $Archive `
  -MaximumRetryCount 5 -RetryIntervalSec 15

$Actual = (Get-FileHash -Algorithm SHA256 $Archive).Hash.ToLower()
if ($Actual -ne $Sha256) { throw "Checksum mismatch for $Asset (got $Actual)" }

& $SevenZip e $Archive "libmpv-2.dll" "-o$Dest" -y | Out-Null
if (-not (Test-Path $Dll)) { throw "libmpv-2.dll not found in archive" }
# Keep the archive's licence texts next to the DLL: everything in lib/ ships with the app.
& $SevenZip e $Archive "-o$Dest" "-ir!*LICENSE*" "-ir!*COPYING*" -y | Out-Null
Write-Host "libmpv ready: $Dll"
