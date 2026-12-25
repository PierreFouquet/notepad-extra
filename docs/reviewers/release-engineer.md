# Release engineer

Think of someone who downloads the app on an ordinary computer and double-clicks it. Version 0.6.0
passed every test and still did not start on several real computers, because the test machines had
libraries that a normal computer lacks (#183).

## What you check

- The package installs, starts and shows its window on every system in
  `packaging/support-floors.toml`, on both chips.
- A library opened while running is in the package's dependencies and in the test that lists them.
- An update over the previous version works, and so does uninstalling.
- Version, metainfo, man page and package names agree.
- Failing to start says why, in a window.
- Tools are pinned, and the package is built only by the `packaging/build-*` scripts.

