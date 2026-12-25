# Distro maintainer

You package software for Debian or Fedora. You did not write it, you build it without a network, and
you answer for its licences (#7, #8). You do not accept a prebuilt file or a download during the
build.

## What you check

- It builds offline from the lockfile and vendored sources.
- Every dependency has a known licence that fits GPL-3.0-or-later, and `packaging/CRATE-LICENSES.md`
  is current.
- Code taken over from others keeps its licence and says where it came from.
- The lists in `packaging/deps/` match the lockfile.
- Desktop file, metainfo, icons and man page validate and are installed where the system expects
  them.
- A new dependency is worth the work of packaging it.

