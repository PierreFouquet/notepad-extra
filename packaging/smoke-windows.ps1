# Install the built .msi, open the app from it, then open the portable .exe, on a
# Windows that lacks what the build machine has (issues #44, #183).
#
# Usage: packaging/smoke-windows.ps1 -Arch x86_64|arm64
#
# Run on Windows after `cargo build --release` and `cargo wix`. It renames the
# Visual C++ runtime in System32, so run it on a throwaway machine only.
param([Parameter(Mandatory)][ValidateSet("x86_64", "arm64")][string]$Arch)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

# Take the Visual C++ runtime away, as on a PC that never installed it (#184): the
# copies in System32, and whatever else is on the PATH.
function Hide-VisualCRuntime {
  foreach ($dll in Get-ChildItem C:\Windows\System32\vcruntime140*.dll, C:\Windows\System32\msvcp140*.dll) {
    takeown /f $dll.FullName | Out-Null
    icacls $dll.FullName /grant "Administrators:F" | Out-Null
    Rename-Item $dll.FullName "$($dll.Name).off"
  }
  $env:Path = "C:\Windows\System32;C:\Windows"
}

# With the index -1 this only counts the icons in a file.
Add-Type -Namespace Win32 -Name Shell -MemberDefinition @"
[DllImport("shell32.dll", CharSet = CharSet.Unicode)]
public static extern uint ExtractIconEx(string file, int index, IntPtr large, IntPtr small, uint count);
"@

# Start the exe and wait for the editor's own window: a process that shows an error
# dialog (#187) is alive as well.
function Test-Editor([string]$Exe, [string]$What) {
  # The app must open as a window, not as a command in a terminal (#185): 2 is the
  # GUI subsystem in the PE header, 3 the console one.
  $bytes = [IO.File]::ReadAllBytes($Exe)
  $subsystem = [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3C) + 0x5C)
  if ($subsystem -ne 2) { throw "${What}: built for subsystem $subsystem, not the GUI (2)" }
  # Explorer and Task Manager take the name, the version and the icon from the file (#193).
  $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
  $details = (Get-Item $Exe).VersionInfo
  if ("$($details.ProductName) $($details.ProductVersion)" -ne "Notepad Extra $version") {
    throw "${What}: Windows reads the name and version '$($details.ProductName) $($details.ProductVersion)'"
  }
  if ([Win32.Shell]::ExtractIconEx($Exe, -1, 0, 0, 0) -ne 1) { throw "${What}: the exe has no icon" }
  $stderr = New-TemporaryFile
  $app = Start-Process $Exe -PassThru -RedirectStandardError $stderr
  try {
    for ($i = 0; $i -lt 60 -and $app.MainWindowTitle -notlike "Untitled*Notepad Extra"; $i++) {
      if ($app.HasExited) { throw ("${What}: the app exited early (0x{0:X8})" -f $app.ExitCode) }
      Start-Sleep -Milliseconds 500
      $app.Refresh()
    }
    if ($app.MainWindowTitle -notlike "Untitled*Notepad Extra") {
      throw "${What}: no editor window, only '$($app.MainWindowTitle)'"
    }
    Start-Sleep -Seconds 3
    if ($app.HasExited) { throw ("${What}: the app opened its window and then exited (0x{0:X8})" -f $app.ExitCode) }
    # An app that crashed waits in its error dialog, and says why on stderr.
    if (Get-Content $stderr | Select-String "panicked at|^notepad-extra: ") {
      throw "${What}: the app ended in an error"
    }
  } catch {
    Write-Host "--- the app's stderr:"
    Get-Content $stderr | Write-Host
    throw
  }
  Stop-Process -Id $app.Id -Force
  Write-Host "ok: $What opened the editor without the Visual C++ runtime"
}

Hide-VisualCRuntime

$msi = @(Get-ChildItem target\wix\*.msi -ErrorAction SilentlyContinue)
if ($msi.Count -eq 1) {
  $log = Join-Path $env:TEMP "notepad-extra-msi.log"
  $install = Start-Process msiexec -Wait -PassThru `
    -ArgumentList "/i", "`"$($msi[0].FullName)`"", "/qn", "/norestart", "/l*v", "`"$log`""
  if ($install.ExitCode -notin 0, 3010) {
    Get-Content $log -Tail 40
    throw "the .msi did not install (exit $($install.ExitCode))"
  }
  Test-Editor "C:\Program Files\Notepad Extra\notepad-extra.exe" "the $Arch .msi"
} elseif ($msi.Count -gt 1 -or $Arch -ne "arm64") {
  throw "expected exactly one .msi under target\wix, found $($msi.Count)"
} else {
  # The arm64 .msi is best effort, as in release.yml (#124).
  Write-Host "no arm64 .msi was built"
}

Test-Editor (Resolve-Path target\release\notepad-extra.exe).Path "the portable $Arch .exe"
