# Notepad Extra

Notepad but extra. A small, fast, **fully offline** text/code editor for Windows, macOS and
Linux, built as a native Rust GUI with [iced](https://iced.rs/). Inspired by Notepad++.

## Features

- Cross-platform: Windows (x64 + ARM64), macOS (Intel + Apple Silicon), Linux (x64 + ARM64)
- **Works fully offline** — no runtime network access of any kind; fonts are embedded as bytes and all syntax data is compiled in
- Tabbed editing with unsaved-change indicators, and a guard against closing a tab or quitting the app with unsaved work
- **Syntax highlighting for 200+ languages** — C/C++/C#, Java, JavaScript/TypeScript/JSX, Python, Go, Rust, Ruby, PHP, Swift, Kotlin, HTML/CSS/SCSS, Markdown, SQL, YAML/TOML, shell, PowerShell, Haskell, and many more, grouped in the language menu (powered by [syntect](https://github.com/trishume/syntect) with the pure-Rust fancy-regex backend — no native highlighting dependency)
- Automatic language detection from the file name
- **Find / Replace / Go-to-line** (`Ctrl+F` / `Ctrl+H` / `Ctrl+G`, `F3` for next) with regex, case and whole-word options
- **Multi-encoding** open/save — BOM/heuristic detection on open, per-tab encoding, a convert picker and a separate "Reopen as…", with lossy saves blocked
- **Word wrap** toggle
- **Zoom** the editor font (`Ctrl++` / `Ctrl+-` / `Ctrl+0`)
- **Light / Dark theme** toggle (remembers your choice, along with wrap, zoom, fonts and the gutter)
- Separate **editor and UI font pickers** — bundled DejaVu Sans Mono is always available; the rest come from your installed fonts
- **Status bar**: line/column, selection length, characters, words, lines, language, EOL style, encoding
- **About dialog** with version, license and links (opens in your own browser; the app never fetches anything itself)
- Preserves a file's original line endings (LF / CRLF) on save
- Open / Save / **Save As**, plus drag-and-drop and command-line file opening
- Line numbers, bracket matching, active-line highlight

### Adding a language

Languages come from syntect's bundled grammar set (the extended
[`two-face`](https://github.com/CosmicHorrorDev/two-face) set, 200+ languages), compiled
into the binary — there is no per-language table to maintain and no mode files to vendor.
To cover a language the set doesn't already highlight:

- If it's an **extension the grammar doesn't list** but which maps to an existing grammar,
  add a `(extension, syntax-name)` row to `EXT_ALIASES` in
  [`crates/syntax/src/lib.rs`](crates/syntax/src/lib.rs) — a test asserts every alias resolves.
- If it's a **genuinely new grammar**, add its `.sublime-syntax` to the set the crate loads.

Everything stays offline and pure-Rust (fancy-regex, no oniguruma C dependency).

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

Where there are two files, match the CPU: `x86_64`, `amd64` or `x64` is Intel/AMD, and `aarch64`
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
| Undo / Redo | `Ctrl/Cmd + Z` / `Ctrl/Cmd + Shift + Z` or `Ctrl/Cmd + Y` |
| Find | `Ctrl/Cmd + F` |
| Replace | `Ctrl/Cmd + H` |
| Find next / previous | `F3` / `Shift + F3` |
| Go to line | `Ctrl/Cmd + G` |
| Zoom in / out / reset | `Ctrl/Cmd + +` / `-` / `0` |
| Close find bar / About panel | `Esc` |
| Quit | `Ctrl/Cmd + Q` |

> Find, Replace and Go-to-line share one bar; each shortcut opens it with that
> field focused, so you can type straight away.

## Development

Contributing — the process (issues, branches, reviews, PRs, CI), the architecture to
preserve, the performance budgets every change is measured against, and the exact checks to
run — is in [`AGENTS.md`](AGENTS.md). It applies to coding agents and humans alike; read it
first. What the app must do, why it is built this way, and how it should look are in
[`docs/`](docs/README.md). Every change starts with a row in a spec there, before any code.

### Prerequisites

- Rust (latest stable) via [rustup](https://rustup.rs/)
- **Linux only** — the editor is software-rendered (no GPU required), but it dlopens the
  X11 (including `libX11-xcb`), Wayland and xkbcommon client libraries at runtime, plus
  `libdbus-1` for the Open/Save dialogs (spoken to the desktop portal; falls back to `zenity`
  without it), and reads fontconfig's configuration files. A typical desktop already has them
  all. CI's machines add:

  ```bash
  sudo apt-get update && sudo apt-get install -y \
    libx11-xcb1 libxkbcommon0 libxkbcommon-x11-0
  ```

  (The packaged `.deb`/`.rpm` declare the full runtime dependency set — see
  [`crates/iced/Cargo.toml`](crates/iced/Cargo.toml).)

Windows and macOS need no extra system packages; they use their native window and dialog backends.

### Run & build

```bash
cargo run                # run the app
cargo run -- notes.txt   # run the app and open files
cargo build --release    # optimised binary → target/release/notepad-extra
```

The built binary is named `notepad-extra`. Native installers are produced by the
`packaging/` scripts (see [Releases](#releases)).

### Tests

```bash
cargo test --package notepad-core --package notepad-syntax   # pure logic: unit + property + stress
cargo test --package notepad-iced --all-targets              # shell wiring + headless UI simulator
scripts/coverage.sh                                          # coverage gate (needs `cargo install cargo-llvm-cov`)
```

Fuzz targets live under `crates/core/fuzz/` (nightly + `cargo-fuzz`). Everything runs in
[`.github/workflows/native-ci.yml`](.github/workflows/native-ci.yml) (the advisory scan in
[`.github/workflows/audit.yml`](.github/workflows/audit.yml)); see
[docs/testing.md](docs/testing.md) for the full test standard and
[docs/native-rendering.md](docs/native-rendering.md) for the render-shell drawing notes.

## Releases

Installers are built and attached automatically **when you publish a GitHub Release**
([`.github/workflows/release.yml`](.github/workflows/release.yml), triggered on `release: published`):

1. Bump the version in **`Cargo.toml`** (`[workspace.package]`), the metainfo `<release>` entry
   ([`packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml`](packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml))
   and the man page `.TH` line ([`packaging/linux/notepad-extra.1`](packaging/linux/notepad-extra.1)).
   A test enforces that all three agree, so none can silently drift. A build then updates
   `Cargo.lock`, and `cargo update -p notepad-core -p notepad-syntax --manifest-path crates/core/fuzz/Cargo.toml`
   the fuzz lockfile.
2. Re-check the OS floors in [`packaging/support-floors.toml`](packaging/support-floors.toml)
   as [`docs/supported-systems.md`](docs/supported-systems.md) describes;
   `OS_FLOORS_ONLINE=1 bash scripts/os-floors.sh` lists any floor that is due
   and any tested release that is out of date.
   If a floor has moved, raise it in its own issue first, and give the release a new middle
   number (ADR-0215); a test keeps the bundle metadata,
   the `.msi` launch condition and this README in step with that file.
3. Have the reviewers in [`docs/reviewers/`](docs/reviewers/README.md) go over the app: all of them,
   except the plugin author and the translator until their feature has been started (ADR-0116).
4. On GitHub, **Releases → Draft a new release**, create the tag (e.g. `v0.5.0`), and click **Publish**.
5. CI builds every platform and uploads the bundles onto that release.

> A manual `workflow_dispatch` run is also available; it saves the packages as run artifacts instead.
>
> Only the current release is supported - older versions receive no further fixes.

Artifacts produced:

| Platform | Files | Covers |
| --- | --- | --- |
| Linux x86_64 + aarch64 | `.deb`, `.rpm`, `.AppImage.tar.gz` | Debian 13+ / Ubuntu 22.04+ (deb), Fedora 44+ / openSUSE Leap 16.0+ (rpm), **any distro** with glibc 2.35+ (AppImage) |
| macOS Intel + Apple Silicon | `.dmg` | macOS 15 (Sequoia)+ — declared in the `.app` as `LSMinimumSystemVersion` |
| Windows x64 + ARM64 | `.msi` / portable `.exe` | Windows 11 24H2+ (build 26100 or newer; the `.msi` refuses older client Windows) |

> GitHub-hosted ARM runners (`*-arm`) are free for public repositories; on private repos those jobs are billable.

## Supported OS versions

An OS release is supported for exactly as long as its vendor's standard support lasts: the
day a release goes end-of-life it is no longer supported here, and paid or opt-in extensions
(Windows ESU, Debian LTS, Ubuntu ESM) do not count. Nor does the Windows Long-Term Servicing
Channel, which Microsoft reserves for fixed-purpose devices: an LTSC release still in support
does not keep an end-of-life Windows version on the list. One exception drops a release
early: the Linux packages are built on GitHub's Ubuntu 22.04 runner, which GitHub retires on
2027-04-17, so Ubuntu 22.04 and its glibc 2.35 leave the list then, six weeks before
Canonical's 2027-05-31 (#179). Otherwise the floors move on the vendors' dates:

| Platform | Minimum | Vendor support ends | Next review |
| --- | --- | --- | --- |
| macOS | macOS 15 (Sequoia)+ — enforced by the `.app`'s `LSMinimumSystemVersion` | Sep 2027 (expected: Apple drops a major when the third one after it ships) | Sep 2027 → macOS 26 |
| Windows | Windows 11 24H2+ (build 26100) — the `.msi` refuses older client Windows; the portable `.exe` has the same floor but does not check it | 2027-10-12 (24H2 Enterprise/Education) | 2027-10-13 → 25H2 (build 26200) |
| Debian | Debian 13 | Aug 2028 (projected: about a year after Debian 14 ships) | Aug 2028 |
| Ubuntu | Ubuntu 22.04 LTS | 2027-05-31 | 2027-04-17 (the build runner retires) → 24.04 |
| Fedora | Fedora 44 | 2027-05-19 (projected: four weeks after Fedora 46 ships) | 2027-05-19 → 45 |
| openSUSE | Leap 16.0 | 2027-10-31 | 2027-10-31 |
| any Linux | glibc 2.35 — the packages are linked on Ubuntu 22.04 | 2027-05-31 (with Ubuntu 22.04) | 2027-04-17 → glibc 2.39 |

Every pull request installs the packages and opens the app on each of these systems: every
supported Debian, Ubuntu, Fedora and openSUSE Leap release, openSUSE Tumbleweed, Arch Linux,
Gentoo, LMDE, Fedora Silverblue and Kinoite, Bazzite, Windows 11 (on Arm; on x86-64 its server
sibling, Windows Server 2025) and every supported macOS. It also opens the app from its menu entry
in the popular Linux desktops, on X11 (Cinnamon, GNOME, KDE Plasma, LXQt, MATE, Xfce) and on
Wayland (Cinnamon, GNOME, KDE Plasma, Sway). See
[`.github/workflows/packaging.yml`](.github/workflows/packaging.yml).

Windows Server is not gated (it is not a client SKU), and nothing blocks an install on Linux:
the Linux floors are what the packages are built for and tested on. The floors
and the review dates live in [`packaging/support-floors.toml`](packaging/support-floors.toml),
and [`docs/supported-systems.md`](docs/supported-systems.md) has their sources and reasons. A test keeps the bundle metadata, the `.msi` launch condition, the
build runner and this README in step with it. Raising a floor is its own issue. Every week,
[`.github/workflows/os-floors.yml`](.github/workflows/os-floors.yml) checks each floor against
its review date, its recorded end and the [endoflife.date](https://endoflife.date) database,
and the tested releases against the ones that database lists as supported.
It opens an issue 7 to 13 days before a date comes due, and closes it on the first run that
finds nothing with every lookup answered, once the floor is raised, its dates are updated or
the tested releases are corrected.

## Project layout

```text
AGENTS.md                # Contributor & coding-agent guide: process, architecture, performance model, checks
Cargo.toml               # Cargo workspace root (virtual manifest — shared version & profiles)
crates/syntax/           # Shared syntect-backed language catalogue
crates/core/             # Pure update core (State / Message / Effect) — no window, no GPU
crates/iced/             # Thin iced render shell — builds the `notepad-extra` binary
vendor/cosmic-text/      # cosmic-text 0.15.0 + an unreleased upstream fix, via [patch.crates-io] (#149)
packaging/               # Packaging scripts, the tests that install and open each package, Linux desktop assets
icons/                   # Application icons (all platforms)
docs/README.md           # Where specs, decisions, design lists and reviewer checklists are
docs/testing.md          # Test standard
docs/native-rendering.md # Render-shell drawing notes & traps
evals/                   # First-contact checks: can someone new do this from the screen alone?
scripts/                 # Helper scripts (coverage gate, licence / packaging / vendored-crate / planning-docs checks)
```

## License

Licensed under the GPL-3.0-or-later License — see [LICENSE](LICENSE) for details.

The combined work includes a small amount of vendored third-party code and one
bundled font under GPL-compatible permissive licenses — notably the iced
`text_editor` widget (MIT), a patched copy of the cosmic-text crate (MIT OR
Apache-2.0) and DejaVu Sans Mono (Bitstream Vera derivative).
[THIRD-PARTY.md](THIRD-PARTY.md) is the canonical record of what is vendored,
from where, and under which license.
