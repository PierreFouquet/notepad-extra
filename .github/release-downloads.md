<!-- downloads-table -->
# Which file do I download?

| Your system | Download |
| --- | --- |
| Any Linux distro with glibc 2.35 or newer | `.AppImage.tar.gz` (unpack and open, nothing to install) |
| Debian / Ubuntu / Mint / LMDE / Pop!_OS | `.deb` |
| Fedora / openSUSE | `.rpm` |
| Windows 11 24H2 or later | `.msi` (installer) or `.exe` (portable, no install) |
| macOS 15 (Sequoia) or later | `.dmg` |

Take the file for your processor: `x86_64`, `amd64`, or `x64` for Intel and AMD, `aarch64` or `arm64` for ARM, including Apple silicon.

**First start.** The builds are not signed with a paid Microsoft or Apple certificate, so Windows and macOS ask once for each download:

- **Windows:** "Windows protected your PC" → **More info** → **Run anyway**. Smart App Control, where it is on, has no such button and blocks an unsigned app that Microsoft does not know.
- **macOS:** drag the app to Applications and open it, choose **Done**, then **System Settings → Privacy & Security → Open Anyway** (scroll down) and confirm with your password. The button is there for about an hour after you tried to open the app.

On Linux:

- **AppImage:** unpack the `.tar.gz` and open the AppImage inside.
- **Bazzite, Silverblue, and other read-only Fedora systems:** use the AppImage, because the `.rpm` does not install there the way it does on Fedora.

You don't need `source-of-appimage-runtime-….tar` to use the app. It holds the source of the small program that starts the AppImage, because the licence of one of its parts, libfuse, asks for that.

More in the [README](https://github.com/PierreFouquet/notepad-extra#installing).
