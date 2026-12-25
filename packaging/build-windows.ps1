# Build the release .exe and the .msi for this machine's CPU (issues #43, #124).
# Shared by packaging.yml, which tests them, and release.yml, which ships them (ADR-0182).
#
# Usage: packaging/build-windows.ps1   (on Windows)
#Requires -Version 7.4
$ErrorActionPreference = "Stop"
# From 7.4 on this ends the script when cargo fails.
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot "..")
$tools = Get-Content packaging\tool-versions.env -Raw | ConvertFrom-StringData

cargo install cargo-wix --version $tools.CARGO_WIX --locked

# The WiX Toolset that cargo-wix drives (ADR-0193). GitHub's x86_64 runners have it
# installed and its Arm ones do not, so both take the same pinned copy (ADR-0085).
$wix = Join-Path $PWD "target\wix-toolset\$($tools.WIX)"
if (-not (Test-Path "$wix\candle.exe")) {
  Write-Host "==> fetching WiX ($($tools.WIX))"
  New-Item -ItemType Directory -Force (Split-Path $wix) | Out-Null
  $ProgressPreference = "SilentlyContinue" # the progress bar slows the download down
  Invoke-WebRequest -OutFile "$wix.zip" -MaximumRetryCount 5 -RetryIntervalSec 5 `
    "https://github.com/wixtoolset/wix3/releases/download/$($tools.WIX)/wix314-binaries.zip"
  $hash = (Get-FileHash "$wix.zip" -Algorithm SHA256).Hash
  if ($hash -ne $tools.WIX_SHA256) { throw "the WiX download has the SHA-256 $hash" }
  # In two steps, so that a half-unpacked copy is not taken for a whole one next time.
  Expand-Archive "$wix.zip" "$wix.new" -Force
  Remove-Item $wix -Recurse -Force -ErrorAction SilentlyContinue
  Move-Item "$wix.new" $wix
}

Write-Host "==> building release binary (notepad-iced -> notepad-extra.exe)"
cargo build --release --locked --package notepad-iced

# cargo-wix finds the installer's definition at crates/iced/wix/main.wxs, its default
# place in a package; --no-build takes the binary just built.
Write-Host "==> cargo wix"
Remove-Item target\wix\*.msi -ErrorAction SilentlyContinue
cargo wix --package notepad-iced --no-build --nocapture --bin-path $wix
if (-not (Test-Path target\wix\*.msi)) { throw "cargo wix left no .msi in target\wix" }
Get-ChildItem target\wix\*.msi
