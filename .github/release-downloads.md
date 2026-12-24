<!-- downloads-table -->
# Which file do I download?

| Your system | Download |
| --- | --- |
| Any Linux distro with glibc 2.35 or newer | `.AppImage` — runs anywhere, no install |
| Debian / Ubuntu / Mint / Pop!_OS | `.deb` (integrates with your package manager) |
| Fedora / openSUSE Leap | `.rpm` (integrates with your package manager) |
| Windows 11 24H2 or later | `.msi` (installer) or `.exe` (portable, no install) |
| macOS 15 (Sequoia) or later | `.dmg` |

Match the file to your CPU: `x86_64` / `amd64` / `x64` = Intel/AMD, `aarch64` / `arm64` = ARM (including Apple Silicon).

**First start.** The builds are not signed with a paid Microsoft or Apple certificate, so both systems ask once:

- **Windows:** "Windows protected your PC" → **More info** → **Run anyway**.
- **macOS:** drag the app to Applications and open it, choose **Done**, then **System Settings → Privacy & Security → Open Anyway**.
- **AppImage:** allow it to run first, in the file's properties or with `chmod +x`.
- **Bazzite, Silverblue and other read-only Fedora systems:** use the `.AppImage`; the `.rpm` needs `rpm-ostree install` and a reboot there.

More in the [README](https://github.com/PierreFouquet/notepad-extra#installing).
