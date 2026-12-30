# Install the built .msi over the last release and over another build, open the app from
# it and uninstall it, then open the portable .exe, on a Windows that lacks what the build
# machine has (issues #44, #183, ADR-0093).
#
# Usage: packaging/smoke-windows.ps1 -Arch x86_64|arm64 -Released <.msi of the last release>
#          [-Packages <folder with wix\ and release\, by default target>]
#
# Run on Windows after packaging/build-windows.ps1. It renames the Visual C++ runtime in
# System32 and removes an installed Notepad Extra with its settings, so run it on a
# throwaway machine only.
param(
  [Parameter(Mandatory)][ValidateSet("x86_64", "arm64")][string]$Arch,
  [Parameter(Mandatory)][string]$Released,
  [string]$Packages = "target"
)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

# Take the Visual C++ runtime away, as on a PC that never installed it (#184, ADR-0074):
# the copies in System32, and whatever else is on the PATH.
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
  $header = [BitConverter]::ToInt32($bytes, 0x3C)
  $subsystem = [BitConverter]::ToUInt16($bytes, $header + 0x5C)
  if ($subsystem -ne 2) { throw "${What}: built for subsystem $subsystem, not the GUI (2)" }
  # Windows on Arm would run an x86_64 exe as well, so only this tells the two apart (#124).
  $cpu = @{ 0x8664 = "x86_64"; 0xAA64 = "arm64" }[[int][BitConverter]::ToUInt16($bytes, $header + 4)]
  if ($cpu -ne $Arch) { throw "${What}: built for the CPU '$cpu'" }
  # Explorer and Task Manager take the name, the version and the icon from the file (#193).
  $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
  $details = (Get-Item $Exe).VersionInfo
  # Task Manager shows the description as the name, and Explorer the number as the version.
  $read = "$($details.FileDescription), $($details.ProductName), $($details.ProductVersion), $($details.FileVersionRaw)"
  $expected = "Notepad Extra, Notepad Extra, $version, $($version.Split('-')[0]).0"
  if ($read -ne $expected) { throw "${What}: Windows reads the details '$read', not '$expected'" }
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
  $app.WaitForExit() # until then the exe cannot be removed
  Write-Host "ok: $What opened the editor without the Visual C++ runtime"
}

# Install (/i) or uninstall (/x) an .msi without its dialogs.
function Invoke-Setup([string]$Action, [string]$Msi) {
  $log = Join-Path $env:TEMP "notepad-extra-msi.log"
  $setup = Start-Process msiexec -Wait -PassThru `
    -ArgumentList $Action, "`"$Msi`"", "/qn", "/norestart", "/l*v", "`"$log`""
  if ($setup.ExitCode -notin 0, 3010) {
    # The action that failed, and the end, which is mostly a list of properties.
    Select-String "Return value 3" $log -Context 15, 0 | Out-String | Write-Host
    Get-Content $log -Tail 40 | Write-Host
    throw "msiexec $Action $Msi failed (exit $($setup.ExitCode))"
  }
}

# The app's entries under "Installed apps".
function Get-InstalledEntry {
  , @(Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\* |
      Where-Object DisplayName -eq "Notepad Extra")
}

# A copy of the .msi that is another build of the same version to Windows (#195,
# ADR-0092): each build has a product code and a package code of its own.
function New-OtherBuild([string]$Msi) {
  # A plain string: COM rejects what a command such as Join-Path returns.
  $copy = "$env:TEMP\notepad-extra-other-build.msi"
  Copy-Item $Msi $copy -Force
  function Invoke-Com($Object, [string]$Kind, [string]$Name, [object[]]$Arguments) {
    $Object.GetType().InvokeMember($Name, $Kind, $null, $Object, $Arguments)
  }
  $code = { "{$((New-Guid).ToString().ToUpper())}" }
  $installer = New-Object -ComObject WindowsInstaller.Installer
  $database = Invoke-Com $installer InvokeMethod OpenDatabase @($copy, 1) # 1: for writing
  $query = "UPDATE Property SET Value = '$(& $code)' WHERE Property = 'ProductCode'"
  $view = Invoke-Com $database InvokeMethod OpenView @($query)
  [void](Invoke-Com $view InvokeMethod Execute $null)
  $summary = Invoke-Com $database GetProperty SummaryInformation @(1)
  [void](Invoke-Com $summary SetProperty Property @(9, (& $code))) # 9: the package code
  [void](Invoke-Com $summary InvokeMethod Persist $null)
  [void](Invoke-Com $database InvokeMethod Commit $null)
  # Setup cannot open the file until all of these have let go of it.
  foreach ($object in $summary, $view, $database, $installer) {
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($object)
  }
  $copy
}

$msi = @(Get-ChildItem "$Packages\wix\*.msi" -ErrorAction SilentlyContinue)
if ($msi.Count -ne 1) { throw "expected exactly one .msi under $Packages\wix, found $($msi.Count)" }
$msi = $msi[0].FullName
$portable = (Resolve-Path "$Packages\release\notepad-extra.exe").Path
$folder = "C:\Program Files\Notepad Extra"
$exe = "$folder\notepad-extra.exe"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Notepad Extra.lnk"

# Take away what a test before this one left on the machine, for example because it failed
# half-way (ADR-0294).
function Remove-Leftovers {
  $running = @(Get-Process notepad-extra -ErrorAction SilentlyContinue)
  if ($running) { $running | Stop-Process -Force -PassThru | Wait-Process }
  $entries = Get-InstalledEntry
  foreach ($entry in $entries) { Invoke-Setup "/x" $entry.PSChildName }
  foreach ($left in $folder, $shortcut, "$env:APPDATA\notepad-extra") {
    if (Test-Path $left) { Remove-Item $left -Recurse -Force }
  }
}

Remove-Leftovers
Hide-VisualCRuntime

# The released one is for x86_64 on an Arm PC too: v0.6.0 had no other for its users (#124).
foreach ($old in (Resolve-Path $Released).Path, (New-OtherBuild $msi)) {
  $name = Split-Path $old -Leaf
  Invoke-Setup "/i" $old
  $other = Get-InstalledEntry
  if ($other.Count -ne 1) { throw "$name did not install the app" }
  [IO.File]::AppendAllText($exe, "the exe of the other build")
  Invoke-Setup "/i" $msi
  $entry = Get-InstalledEntry
  # An entry's key is the product code.
  if ($entry.Count -ne 1 -or $entry[0].PSChildName -eq $other[0].PSChildName) {
    throw "the .msi did not replace $name"
  }
  $licences = "THIRD-PARTY-LICENSES.txt"
  if ((Get-FileHash "$folder\$licences").Hash -ne (Get-FileHash "packaging\$licences").Hash) {
    throw "the .msi installed other third-party licences"
  }
  if ((Get-FileHash $exe).Hash -ne (Get-FileHash $portable).Hash) {
    throw "the installed exe is still the one of $name"
  }
  if ((New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath -ne $exe) {
    throw "the Start menu entry does not open $exe"
  }
  Test-Editor $exe "the $Arch .msi over $name"
  Invoke-Setup "/x" $msi
  if ((Get-InstalledEntry).Count -ne 0 -or (Test-Path $folder) -or (Test-Path $shortcut)) {
    throw "uninstalling left something behind"
  }
  Write-Host "ok: the $Arch .msi replaced $name and uninstalled"
}

Test-Editor $portable "the portable $Arch .exe"
