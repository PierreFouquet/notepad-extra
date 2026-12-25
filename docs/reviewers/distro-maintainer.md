# Distro maintainer

Debian or Fedora should be able to ship this app, and you are the one who packages it (#7, #8). It
has to build without a network, from source, with no prebuilt files. You also answer for the licence
of everything in the package.

## What you check

- It builds offline from the lockfile and vendored sources.
- Every dependency has a known licence that fits GPL-3.0-or-later, and `packaging/CRATE-LICENSES.md`
  is current.
- Code taken over from others keeps its licence and says where it came from.
- The lists in `packaging/deps/` match the lockfile.
- Desktop file, metainfo, icons and man page validate and are installed where the system expects
  them.
- A new dependency is worth the work of packaging it.

