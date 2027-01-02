# Notepad Extra

Notepad, but extra: a small and fast editor for text and code that never goes online. It runs on
Windows, macOS, and Linux, is written in Rust with [iced](https://iced.rs/), and takes after
Notepad++.

## Features

- **Works offline.** The app never uses the network. The font and all language data are part of the
  program.
- **Tabs**, with a dot for unsaved edits. The app asks before you close a tab or quit without saving.
- **Syntax highlighting for 200+ languages**, for example C, C++, C#, Java, JavaScript, TypeScript,
  Python, Go, Rust, Ruby, PHP, Swift, Kotlin, HTML, CSS, Markdown, SQL, YAML, TOML, shell, and
  PowerShell. The app picks the language from the file name, and you can choose another one.
- **Find, replace, and go to line**, with options for case, whole words, and regular expressions.
- **Encodings:** detected when you open a file. You can convert a file, or reopen it if the guess was
  wrong. A save that would lose characters is refused.
- **Line endings** (LF or CRLF) stay as they were in the file. A file that mixes both is saved with CRLF.
- **Status bar** with position, selection, characters, words, lines, language, line ending, and
  encoding.
- **Line numbers** and a highlighted current line. Matching brackets and brackets without a partner are
  marked, except in plain text.
- **Word wrap, zoom, and a light and a dark theme.** The app remembers these, and your fonts.
- **Your own fonts** for the text and for the interface. DejaVu Sans Mono is built in, and the rest are
  the ones installed on your computer.
- **Open files** from the dialog, by dropping them on the window, or from the command line.
- Runs on Intel, AMD, and ARM processors, including Apple silicon.

### Adding a language

Most languages come from [`two-face`](https://github.com/CosmicHorrorDev/two-face), and a few from the
files in [`crates/syntax/syntaxes/`](crates/syntax/syntaxes). They are put together when the app is built
(ADR-0285), and [syntect](https://github.com/trishume/syntect) reads them. If a file is not highlighted:

- If only the **file extension** is unknown and the language itself is there, add a line to
  `EXT_ALIASES` in [`crates/syntax/src/lib.rs`](crates/syntax/src/lib.rs). A test checks that the
  language exists.
- If the **language** is missing, make a folder in `crates/syntax/syntaxes/` with its `.sublime-syntax`
  file, its licence, and a `README.md` like those in the other folders. Name it in
  [THIRD-PARTY.md](THIRD-PARTY.md) and under [License](#license) below. The tests say what else has to
  know about it. Then run `LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --write`, which puts its
  notice into the packages. It is in the group `Other` until `GROUP_ORDER` in the same `lib.rs` names it.
- If `two-face` has the language, but **without a licence**, do the same, and name the old one in
  `TAKEN_OUT` in [`crates/syntax/build.rs`](crates/syntax/build.rs).

It has to work offline and in pure Rust (ADR-0002, ADR-0062).

## Installing

Download the file for your system from the [latest release](https://github.com/PierreFouquet/notepad-extra/releases/latest).
The builds are not signed with a paid Microsoft or Apple certificate, so Windows and macOS
ask for confirmation the first time you open a new download.
[Supported OS versions](#supported-os-versions) lists the oldest supported release of each system.

| System | File | First start |
| --- | --- | --- |
| Windows | `.msi`, or the portable `.exe` | If "Windows protected your PC" appears: **More info → Run anyway**. Smart App Control, where it is on, has no such button and blocks an unsigned app that Microsoft does not know. Nothing else to install. |
| macOS | `.dmg` | Drag the app to **Applications** and open it. macOS answers that it could not verify the app: choose **Done**, then **System Settings → Privacy & Security → Open Anyway** (scroll down) and confirm with your password. The button is there for about an hour after you tried to open the app. Needed once for each download. |
| Debian, Ubuntu, Mint, LMDE, Pop!_OS | `.deb` | `sudo apt install ./notepad-extra_*.deb`, which also installs the libraries it needs (`dpkg -i` does not). |
| Fedora, openSUSE | `.rpm` | `sudo dnf install ./notepad-extra-*.rpm` or `sudo zypper install --allow-unsigned-rpm ./notepad-extra-*.rpm` |
| Bazzite, Silverblue, Kinoite | `.AppImage.tar.gz` | Unpack it and open the AppImage inside, as in the next row. The base system is read-only here, so the `.rpm` does not install the way it does on Fedora. |
| Any other Linux | `.AppImage.tar.gz` | Unpack it, with your file manager or `tar -xzf notepad-extra-*.AppImage.tar.gz`, and open the AppImage inside. Nothing to install. |

To keep the settings with the app, for example on a USB stick, make a folder named `data`
beside it: next to the `.exe`, the program or the `.AppImage`, and on a Mac next to
`Notepad Extra.app`. A Mac does not find it if the app was downloaded and never moved.

Where there are two files, match the CPU: `x86_64`, `amd64`, or `x64` is Intel/AMD, and `aarch64`
or `arm64` is ARM, including Apple silicon.

Type the Linux commands in a terminal opened in the folder with the download; most file
managers offer that in their right-click menu. If an older download is still in there, delete it
first, because the `*` stands for any version.

If the app still does not start,
[open an issue](https://github.com/PierreFouquet/notepad-extra/issues) with the text of the
error dialog. If there is no dialog on Linux, run the app from a terminal and send what it
prints: `notepad-extra` for an installed package, `./notepad-extra-*.AppImage` for the AppImage
(add `--appimage-extract-and-run` if it complains about FUSE).

## Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| New | `Ctrl/Cmd + N` |
| Open | `Ctrl/Cmd + O` |
| Save | `Ctrl/Cmd + S` |
| Save As | `Ctrl/Cmd + Shift + S` |
| Close tab | `Ctrl/Cmd + W` |
| Next / previous tab | `Ctrl + Tab` / `Ctrl + Shift + Tab` |
| Undo / Redo | `Ctrl/Cmd + Z` / `Ctrl/Cmd + Shift + Z` or `Ctrl/Cmd + Y` |
| Find | `Ctrl/Cmd + F` |
| Replace | `Ctrl/Cmd + H` |
| Find next / previous | `F3` / `Shift + F3` |
| Go to line | `Ctrl/Cmd + G` |
| Zoom in / out / reset | `Ctrl/Cmd + +` / `-` / `0` |
| Indent the selected lines / take one level away, also from the caret's line | `Tab` / `Shift + Tab` |
| Close find bar / About panel | `Esc` |
| Quit | `Ctrl/Cmd + Q` |

Find, replace, and go to line share one bar. Each shortcut opens it with the caret in the right field,
so you can type straight away.

## Development

Start with [`AGENTS.md`](AGENTS.md), whether you are a person or a coding agent. It has the steps from
an issue to a merged pull request, the structure of the code, how fast things have to be, and the checks
to run. What the app must do, why it is built this way, and how it should look is in
[`docs/`](docs/README.md). Every change starts with a row in a spec there, before any code.

### What you need

- The newest stable Rust, from [rustup](https://rustup.rs/).
- **On Linux**, a few libraries that the app loads while it runs: X11 (including `libX11-xcb`),
  Wayland, and xkbcommon for the window, and `libdbus-1` for the file dialogs. Without `libdbus-1` it
  uses `zenity` for those. It also reads the font settings of fontconfig. An ordinary desktop has all of
  this. A graphics card is not needed. The machines that run our tests only had to add:

  ```bash
  sudo apt-get update && sudo apt-get install -y \
    libx11-xcb1 libxkbcommon0 libxkbcommon-x11-0
  ```

  The full list is in the `.deb` and `.rpm` settings in
  [`crates/iced/Cargo.toml`](crates/iced/Cargo.toml).

Windows and macOS need nothing else.

### Run and build

```bash
cargo run                # run the app
cargo run -- notes.txt   # run the app and open files
cargo build --release    # build the fast version: target/release/notepad-extra
```

The scripts in `packaging/` build the installers (see [Releases](#releases)).

### Tests

```bash
cargo test --package notepad-core --package notepad-syntax   # what the app does
cargo test --package notepad-iced --all-targets              # the window and its buttons, without a display
scripts/coverage.sh                                          # how much the tests cover (needs `cargo install cargo-llvm-cov`)
```

[docs/testing.md](docs/testing.md) explains the kinds of tests, including the fuzz targets, and what CI
runs. If you change how something is drawn, read
[docs/native-rendering.md](docs/native-rendering.md) first.

## Releases

When you publish a release on GitHub,
[`release.yml`](.github/workflows/release.yml) builds all installers and attaches them. To make a release:

1. Raise the version in three places: `Cargo.toml` (`[workspace.package]`), the `<release>` entry in
   [`packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml`](packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml),
   and the `.TH` line of the man page, [`packaging/linux/notepad-extra.1`](packaging/linux/notepad-extra.1).
   A test checks that they agree. Then update both lockfiles: any build does it for `Cargo.lock`, and
   `cargo update -p notepad-core -p notepad-syntax --manifest-path crates/core/fuzz/Cargo.toml` for
   the fuzz targets.
2. Check the oldest supported systems, as [`docs/supported-systems.md`](docs/supported-systems.md)
   describes. `OS_FLOORS_ONLINE=1 bash scripts/os-floors.sh` says what is due. If a system has to go,
   that is a separate issue and comes first, and the release gets a new middle number (ADR-0215).
3. Have the reviewers in [`docs/reviewers/`](docs/reviewers/README.md) go over the app: all of them,
   except the plugin author and the translator until their feature has been started (ADR-0116).
4. On GitHub, choose **Releases → Draft a new release**, create the tag (such as `v0.5.0`), and click
   **Publish**.

You can also start the workflow by hand. It then keeps the packages with the run and publishes nothing.

Only the newest release gets fixes.

These files are built:

| Platform | Files | Covers |
| --- | --- | --- |
| Linux x86_64 + aarch64 | `.deb`, `.rpm`, `.AppImage.tar.gz` | Debian 13+ / Ubuntu 22.04+ (deb), Fedora 44+ / openSUSE Leap 16.0+ (rpm), **any distro** with glibc 2.35+ (AppImage) |
| macOS Intel + Apple Silicon | `.dmg` | macOS 15 (Sequoia)+ (an older one refuses to open the app) |
| Windows x64 + ARM64 | `.msi` / portable `.exe` | Windows 11 24H2+ (build 26100 or newer; the `.msi` does not install on an older one) |

In a private copy of this repository, GitHub charges for the jobs on ARM machines (`*-arm`).

## Supported OS versions

We support a system for as long as its maker does, and no longer (ADR-0078). Longer support that you have
to pay for or sign up to does not count (Windows ESU, Debian LTS, Ubuntu ESM), and neither does the
Windows Long-Term Servicing Channel (ADR-0079).

Ubuntu 22.04 is the one exception. It leaves the list on 2027-04-17, six weeks before its own end,
because GitHub then retires the machine we build the Linux packages on (#179, ADR-0081).

| Platform | Minimum | Vendor support ends | Next review |
| --- | --- | --- | --- |
| macOS | macOS 15 (Sequoia)+ (an older one refuses to open the app) | Sep 2027 (expected: Apple drops a macOS when the third one after it comes out) | Sep 2027 → macOS 26 |
| Windows | Windows 11 24H2+ (build 26100) which the `.msi` checks and the portable `.exe` does not | 2027-10-12 (24H2 Enterprise/Education) | 2027-10-13 → 25H2 (build 26200) |
| Debian | Debian 13 | Aug 2028 (expected: about a year after Debian 14 comes out) | Aug 2028 |
| Ubuntu | Ubuntu 22.04 LTS | 2027-05-31 | 2027-04-17 (the build machine goes) → 24.04 |
| Fedora | Fedora 44 | 2027-05-19 (expected: four weeks after Fedora 46 comes out) | 2027-05-19 → 45 |
| openSUSE | Leap 16.0 | 2027-10-31 | 2027-10-31 |
| any Linux | glibc 2.35 (the packages are built on Ubuntu 22.04) | 2027-05-31 (with Ubuntu 22.04) | 2027-04-17 → glibc 2.39 |

On every pull request, [CI](.github/workflows/packaging.yml) installs the packages and opens the app on
all supported releases of Debian, Ubuntu, Fedora, openSUSE Leap, and macOS, on Windows 11 for ARM, and on
Windows Server 2025 in place of Windows 11 for Intel and AMD. It also does this on openSUSE Tumbleweed,
Arch Linux, Gentoo, LMDE, Fedora Silverblue, Fedora Kinoite, and Bazzite. In the popular Linux desktops it
starts the app from the menu: Cinnamon, GNOME, KDE Plasma, LXQt, MATE, and Xfce on X11, and Cinnamon,
GNOME, KDE Plasma, and Sway on Wayland.

On Linux nothing stops you from installing the app on an older system, but we do not test it there. The
`.msi` does not check the version of a Windows Server either.

The oldest supported releases and their dates are in
[`packaging/support-floors.toml`](packaging/support-floors.toml), and
[`docs/supported-systems.md`](docs/supported-systems.md) says where they come from. A check looks at them
every week and opens an issue when one is due.

## Project layout

```text
AGENTS.md                # How to work on this project: steps, structure, speed, checks
Cargo.toml               # The workspace: shared version and build settings
crates/syntax/           # The languages and their colours
crates/core/             # What the app does, without a window
crates/iced/             # The window; builds the program `notepad-extra`
vendor/cosmic-text/      # A copy of cosmic-text 0.15.0 with unreleased fixes and tabs of four columns
vendor/iced_tiny_skia/   # A copy of the part of iced 0.14 that paints the window, with fixes of our own
vendor/syntect/          # A copy of syntect 5.3, which works out the colours, with a limit that it needs
packaging/               # Builds the packages, installs them, and tries them
icons/                   # The app's icons for all systems
docs/README.md           # Where the specs, decisions, design lists, and checklists are
docs/testing.md          # How we test
docs/native-rendering.md # What to know before you change how something is drawn
evals/                   # First-contact checks: can someone new do this from the screen alone?
scripts/                 # Checks for coverage, licences, packages, copied crates, and these docs
```

## License

Notepad Extra is licensed under GPL-3.0-or-later, see [LICENSE](LICENSE). It contains some work by
others: iced's `text_editor` widget (MIT), patched copies of cosmic-text (MIT OR Apache-2.0), of
iced's painter `iced_tiny_skia` (MIT), and of syntect (MIT), the language files for Racket (MIT) and for SSH
(GPL-3.0), and the font DejaVu Sans Mono (based on Bitstream Vera).
[THIRD-PARTY.md](THIRD-PARTY.md) has the details.
