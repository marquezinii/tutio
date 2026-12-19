<#
.SYNOPSIS
  Keeps the build output from eating the disk: empties target/ when it is stale or too big.

.DESCRIPTION
  Cargo never deletes old artifacts. Every toolchain bump (Dependabot, weekly), dependency bump
  or new feature mix leaves a full set behind, and target/ reached 166 GB that way. This script
  runs `cargo clean` (and empties the Android Gradle output) when either:
    - the Rust toolchain changed since the last run: everything built before is unusable anyway,
      so cleaning costs no extra rebuild; or
    - target/ is over the cap (-MaxGB, 40 by default).
  Otherwise it only reports the size. Cargo's build lock makes it safe next to a running build:
  the clean waits for it.

.EXAMPLE
  pwsh scripts/tidy-target.ps1            # clean only if stale or over 40 GB
  pwsh scripts/tidy-target.ps1 -MaxGB 25
  pwsh scripts/tidy-target.ps1 -Force     # clean now
#>
param(
  [double]$MaxGB = 40,
  [switch]$Force
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$target = Join-Path $root 'target'
$gradleOut = Join-Path $root 'apps/android/src-tauri/gen/android/app/build'
$stamp = Join-Path $target '.tidy-toolchain'

function Get-SizeGB([string]$path) {
  if (-not (Test-Path $path)) { return 0 }
  $bytes = (Get-ChildItem $path -Recurse -Force -File -ErrorAction SilentlyContinue |
    Measure-Object Length -Sum).Sum
  [math]::Round($bytes / 1GB, 1)
}

# rustup reads rust-toolchain.toml from here, so this is the toolchain the builds use.
# A native command's failure doesn't throw under 'Stop': check it, or an empty answer would be
# stamped and every later run would compare against nothing.
$toolchain = ((& rustc -vV) -join "`n").Trim()
if ($LASTEXITCODE -ne 0) { throw "tidy-target: 'rustc -vV' failed ($LASTEXITCODE); the toolchain is unknown, nothing done" }
if (-not $toolchain) { throw "tidy-target: 'rustc -vV' printed nothing; the toolchain is unknown, nothing done" }

# The toolchain of the last run. An empty stamp says nothing: treat it as missing. (-join, not a
# [string] cast: Get-Content -Raw on an empty file returns nothing, and that casts to $null.)
$previous = if (Test-Path -LiteralPath $stamp) { ((Get-Content -LiteralPath $stamp -Raw) -join '').Trim() } else { '' }

$reason = $null
if ($Force) { $reason = 'asked to' }
elseif ($previous -and ($previous -ne $toolchain)) {
  $reason = 'the Rust toolchain changed'
}
else {
  $size = Get-SizeGB $target
  if ($size -gt $MaxGB) { $reason = "target/ is $size GB (cap $MaxGB GB)" }
}

if ($reason) {
  $before = Get-SizeGB $target
  Write-Host "tidy-target: cleaning, $reason ($before GB)"
  & cargo clean
  if ($LASTEXITCODE -ne 0) { throw "cargo clean failed ($LASTEXITCODE)" }
  if (Test-Path $gradleOut) { Remove-Item -Recurse -Force $gradleOut }
}
else {
  if ($null -eq $size) { $size = Get-SizeGB $target }
  Write-Host "tidy-target: target/ is $size GB, nothing to do"
}

New-Item -ItemType Directory -Force $target | Out-Null
Set-Content -NoNewline -Path $stamp -Value $toolchain
