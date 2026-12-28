# Releases

Status: accepted
Issue: #157, #45, #99, #110, #123, #180, #189, #204

How a version gets to its users. What the files are is in the [spec for packages](packages.md).

## Contract

### Before a release

- The version is raised in three places that have to agree: the root `Cargo.toml`, the AppStream
  data and the man page (ADR-0179). The two lockfiles follow.
- Every floor is checked (ADR-0078). One that has moved is raised first, in its own change.
- All reviewers in `docs/reviewers/` have gone over the app, except the plugin author and the
  translator until their feature has been started (ADR-0116).
- A release that drops a system raises the middle number of the version (ADR-0215).
- The crates that `packaging/licences/rust-std.txt` names are compared with the Rust that builds the
  release: the `.rlib` files in its `lib/rustlib/<system>/lib`. The file says which Rust that was (#204).

### Publishing

- A person writes and publishes the release on GitHub. That builds every package and uploads it to
  the release (ADR-0192).
- The packages come from the same scripts as the ones that are tested on every pull request
  (ADR-0182).
- Every release has the `.deb`, the `.rpm`, the `.dmg`, the `.msi` and the `.exe` for both chips.
  The AppImage may be missing if its tool failed (ADR-0090).
  It comes with three files of source, and it is also missing if they cannot be fetched, checked or
  uploaded (ADR-0279).
- A failure on one system does not stop the others.
- A manual run builds the same files and publishes nothing.
- The text of the release gets a table that says which file is for which system, and what Windows
  and macOS ask at the first start. It is added only once, even if the run is repeated.

### After a release

- Only the newest release gets fixes (ADR-0210).
- Only stable versions are published (ADR-0095). Today that means GitHub alone.

## Out of scope

- The AUR, Snap, Flathub and the distributions (#110).
- Writing the release notes by a script.
- Telling users about a new version from inside the app, which never uses the network (ADR-0001).

## Acceptance

- The three version numbers agree: `shipped_metadata_matches_the_crate_version`,
  `about_version_is_resolved_from_the_workspace_version`.
- The table names the right systems: `declared_os_floors_match_the_support_floors_file`.
- Building and uploading: `.github/workflows/release.yml`. Nothing tests the upload before a real
  release. A manual run shows that everything builds.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #204 | Before a release, the names in the notice of Rust's standard library are compared with that Rust | accepted |
