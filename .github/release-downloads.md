<!-- downloads-table -->
# Which file do I download?

| Your system | Download |
| --- | --- |
| Any Linux distro with glibc 2.35 or newer | `.AppImage.tar.gz` — unpack and open, no install |
| Debian / Ubuntu / Mint / LMDE / Pop!_OS | `.deb` (integrates with your package manager) |
| Fedora / openSUSE | `.rpm` (integrates with your package manager) |
| Windows 11 24H2 or later | `.msi` (installer) or `.exe` (portable, no install) |
| macOS 15 (Sequoia) or later | `.dmg` |

Match the file to your CPU: `x86_64` / `amd64` / `x64` = Intel/AMD, `aarch64` / `arm64` = ARM (including Apple Silicon).

**First start.** The builds are not signed with a paid Microsoft or Apple certificate, so Windows and macOS ask once for each download:

- **Windows:** "Windows protected your PC" → **More info** → **Run anyway**. Smart App Control, where it is on, has no such button and blocks an unsigned app that Microsoft does not know.
- **macOS:** drag the app to Applications and open it, choose **Done**, then **System Settings → Privacy & Security → Open Anyway** (scroll down) and confirm with your password. The button is there for about an hour after you tried to open the app.

On Linux:

- **AppImage:** unpack the `.tar.gz` and open the AppImage inside.
- **Bazzite, Silverblue and other read-only Fedora systems:** use the AppImage; the `.rpm` does not install there the way it does on Fedora.

More in the [README](https://github.com/PierreFouquet/notepad-extra#installing).
