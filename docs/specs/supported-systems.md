# Supported systems

Status: accepted
Issue: #157, #99, #135, #174, #177, #179, #180, #190

On which systems the app is supported, and how that list stays right. The dates and their sources
are in [`docs/supported-systems.md`](../supported-systems.md).

## Contract

### What is supported

- A release of a system is supported for exactly as long as its vendor's standard support lasts
  (ADR-0078). Paid extensions, LTS add-ons and the Windows LTSC do not count (ADR-0079).
- A Windows version is supported while any edition of it is (ADR-0080).
- One exception: Ubuntu 22.04 and its glibc leave with GitHub's build machine on 2027-04-17
  (ADR-0081).
- Today the oldest supported releases are:

| System | Oldest release |
| --- | --- |
| Windows | 11 24H2 (build 26100) |
| macOS | 15 (Sequoia) |
| Debian | 13 |
| Ubuntu | 22.04 |
| Fedora | 44 |
| openSUSE Leap | 16.0 |
| Any other Linux | glibc 2.35 |

- Each is supported on Intel or AMD chips and on Arm. For macOS 27 and later that means Apple
  silicon only.

### Where the list is kept

- `packaging/support-floors.toml` has every floor, the end of its support, the next review and the
  vendor's page (ADR-0082).
- Every copy of a floor agrees with that file: the macOS app, the `.msi`, the build machines, the
  README and the text under each release.
- The file lists every supported release of each Linux distribution and of macOS. The packages are
  tested on all of them (ADR-0183).
- They are also tested on Linux Mint Debian Edition, openSUSE Tumbleweed, Arch Linux, Gentoo, Fedora
  Silverblue and Kinoite, and Bazzite.

### What refuses an old system

- The `.msi` does not install on a Windows for PCs below the floor. Its message names the oldest
  version that works (ADR-0188).
- An installed app can be repaired and removed on any Windows.
- Windows Server is not checked (ADR-0189).
- macOS does not open the app below the floor.
- On Linux nothing stops you from installing the app on an older system.

### How it changes

- Every floor is checked on its review date and before each release. A weekly run reports what is
  due (ADR-0083).
- Raising a floor is a separate issue and never part of another change.
- The release that raises a floor gets a new middle number in its version (ADR-0215).
- The app is not tested on, or offered for, a release that its vendor has dropped.

## Out of scope

- Systems that are not on the list. The AppImage may work on them if their glibc is new enough.
- Windows Server, although the `.msi` installs on it.
- 32-bit systems.

## Acceptance

- All copies agree with the file: `declared_os_floors_match_the_support_floors_file`.
- What is due: `scripts/os-floors.sh --self-test`, `.github/workflows/os-floors.yml`.
- Each supported release is tested: `packaging/smoke-matrix.sh --self-test`,
  `.github/workflows/packaging.yml`.
- The refusal on an old Windows or macOS has no test, because GitHub has no machine that old.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
