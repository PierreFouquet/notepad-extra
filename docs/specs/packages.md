# Packages

Status: accepted
Issue: #157, #43, #44, #110, #124, #183, #184, #186, #188, #189, #190, #191, #193, #194, #195, #198, #200, #204, #572, #650

What a user can download, what is in each file, and what is tested before it ships. Which systems
they are for is in the [spec for supported systems](supported-systems.md), and how they get onto
GitHub in the [spec for releases](releases.md).

## Contract

### The files

`<v>` is the version. Every package exists for both chips.

| System | File | Name |
| --- | --- | --- |
| Debian, Ubuntu, Mint, LMDE | `.deb` | `notepad-extra_<v>-1_amd64.deb`, `…_arm64.deb` |
| Fedora, openSUSE | `.rpm` | `notepad-extra-<v>-1.x86_64.rpm`, `….aarch64.rpm` |
| Any Linux | AppImage in an archive | `notepad-extra-<v>-x86_64.AppImage.tar.gz`, `…-aarch64.AppImage.tar.gz` |
| macOS | `.dmg` | `notepad-extra-<v>-x86_64.dmg`, `…-arm64.dmg` |
| Windows, installer | `.msi` | `notepad-extra-<v>-x86_64.msi`, `…-arm64.msi` |
| Windows, portable | `.exe` | `notepad-extra-<v>-x86_64.exe`, `…-arm64.exe` |

### Every package

- The program in it is called `notepad-extra`, and its version is the one in the root `Cargo.toml`
  (ADR-0179).
- It describes the app in the same words as the others.
- It carries the text of the licence as a file. The bare `.exe` cannot. Its About panel names the
  licence, and the text is in `THIRD-PARTY-LICENSES.txt` as well.
- It carries `THIRD-PARTY-LICENSES.txt`, the licence texts of what is built into the app, next to our
  licence (in the `.deb` next to the copyright file, which names it). The bare `.exe` has the text in
  its [About panel](about-and-links.md#the-licences-of-the-libraries).
- It holds nothing that only tests need (ADR-0213).
- It is made by one of the scripts in `packaging/`, with tools of a pinned version (ADR-0182,
  ADR-0085).

### Linux

- The `.deb` and `.rpm` install the program, a menu entry, the AppStream data, the man page, the
  licence and the icon in four sizes, 32 to 256 pixels.
- The man page names every shortcut of the app that [Keyboard shortcuts](keyboard-shortcuts.md) lists
  for the whole window, and Tab and Shift+Tab.
- The menu entry shows in every desktop, and it offers the app for plain text and common code files.
- The `.deb` and the `.rpm` name every library that the app opens at run time (ADR-0087). The `.rpm`
  names them in a way that Fedora and openSUSE both understand (ADR-0088).
- The AppImage starts after unpacking, without `chmod` (ADR-0089). It works with FUSE and without
  it. It uses the X11, Wayland, keyboard and font libraries that a desktop normally has.
- The AppImage starts with a small program of the AppImage project, its runtime, which has libfuse
  linked into it. libfuse is under the LGPL-2.1, so the release page also offers the source of
  everything in the runtime, with a script that builds it again, as one file,
  `source-of-appimage-runtime-<release>.tar`. So does each run of the package checks, next to its
  AppImage. If its files cannot be fetched and checked, there is no AppImage (ADR-0279).
- All three need glibc 2.35 or newer (ADR-0086).

### macOS

- The `.dmg` shows the app next to a link to the Applications folder.
- The app has its icon, and one ad hoc signature covers all of it (ADR-0091). macOS asks once for
  each download and lets the user allow it.

### Windows

- The `.msi` installs for all users, adds the app to the Start menu, and removes everything it
  installed.
- It replaces an older version, and another build of the same version (ADR-0092). It refuses to
  replace a newer version.
- It refuses a Windows below the floor and says why (ADR-0188).
- The `.exe` runs without an installation (ADR-0190).
- Neither needs anything that is not part of Windows, such as the Visual C++ runtime (ADR-0074).
- Windows shows the app's name, version and icon for the program file.
- Neither is signed, so Windows asks once for each download (ADR-0186).

### Tests on every pull request

- Each package is built once, then installed on each supported release it is meant for and opened
  there (ADR-0183). It passes when the editor's window appears (ADR-0093).
- On Linux that happens on X11, on X11 with a leftover Wayland setting, and on Wayland.
- The installed app is also opened from its menu entry in the popular desktops (ADR-0184).
- On Windows the `.msi` is installed over the last release and over another build of the same
  version, and uninstalled.
- All tests on Linux for one chip run on one machine, three at the same time. On Windows, all tests on
  one version run on one machine, one after the other: Windows 11 on Arm tests the packages for Arm and
  then those for x86_64. A test that fails or runs into its time limit does not stop the others. The
  job then fails at the end, and the page of the run has a table with the result of each test
  (ADR-0294).
- A mistake in the metainfo or the menu entry fails the run, but the packages are still tested.
- A failed AppImage does not hide the result of the `.deb` and `.rpm` (ADR-0090).
- The download of a system's image and the install are each tried up to three times, because their
  servers can fail for a moment. A try that hangs is stopped at a time limit. The test itself is
  never tried again (ADR-0281).

## Out of scope

- Packages made by the distributions themselves, the AUR, Snap and Flathub. #110 and the issue of
  each one track them.
- Paid signatures for Windows and macOS (ADR-0186, ADR-0091).
- A portable version that keeps its settings next to the program (#24).

## Acceptance

- Install and open: `packaging/smoke-linux.sh`, `packaging/smoke-windows.ps1`,
  `packaging/smoke-macos.sh`.
- Open from the menu of a desktop: `packaging/smoke-desktop.sh`.
- Every supported release has its tests: `packaging/smoke-matrix.sh --self-test`.
- Every test on Linux runs and has a result, three at the same time, with its own time limit, its image
  and its engine: `packaging/smoke-all-linux.sh --self-test`. This holds too if a test is killed or the
  whole run is stopped.
- `packaging.yml` starts these tests for both chips, and the ones on Windows and macOS:
  `packaging_yml_starts_every_package_test`.
- No test: on Windows, a test that fails leaves nothing behind that changes the next one, and one that is
  skipped makes the job red. The Mac tests run after a mistake in the metainfo.
- Downloads of an image, and the installs: `packaging/try-again.sh --self-test`.
- No test: `packaging.yml` runs that self-test, and no condition in it switches a download off.
- What counts as a crash: `the_package_tests_look_for_what_the_app_writes_when_it_fails`, and
  `an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed`.
- What a failed test on Linux prints of a log: `a_failed_package_test_shows_how_far_the_app_got`.
- No test: the time and the load that `smoke-linux.sh` prints when it fails.
- No test: the message for a Wayland display that is gone. The app panics right after it, and the
  package tests find that too.
- Libraries: `both_linux_packages_declare_every_library_opened_at_runtime`.
- Words, licence and version: `every_package_describes_the_app_in_the_same_words`,
  `every_package_carries_the_licences`, `shipped_metadata_matches_the_crate_version`.
- The licence texts of other people's code: `every_package_carries_the_licences`, and the
  `smoke-*` scripts compare the file in the package with the one in the repository.
- The licences of the themes and languages: `every_built_in_theme_and_language_has_a_known_licence`
  and `the_notices_of_the_syntaxes_and_themes_are_up_to_date`. That nothing is left of the languages
  that were taken out: `every_other_language_is_the_one_of_two_face` and
  `no_language_holds_anything_of_jinja`.
- The man page: `shortcuts::tests::the_man_page_names_every_shortcut`.
- Tools: `the_packaging_tools_are_installed_at_their_pinned_versions`.
- The source next to the AppImage: `packaging/appimage/fetch.sh --self-test`. A wrong sum, or a
  runtime that is built from a file that is not listed, gives no archive, and the same files give the
  same bytes. `packaging.yml` runs it on every pull request, and the AppImage build, which checks the
  real files. `a_workflow_that_offers_the_appimage_offers_its_source` holds that both workflows upload
  it.
- No test: that the runtime can be built again from the archive. It is tried by hand, in a container,
  when the runtime is raised.
- No test: that the upload in `release.yml` works, and in the right order.
- C runtime on Windows: `the_windows_exe_carries_its_own_c_runtime`.
- Name and icon of the window: `window_settings_carry_the_desktop_entry_app_id`,
  `window_icon_decodes_from_the_embedded_png`.
- The menu entry and the AppStream data are valid: `.github/workflows/packaging.yml`.
- No test covers the questions that Windows and macOS ask at the first start, the file dialogs of an
  installed package, or the refusal by the `.msi` on an old Windows.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #361 | The download of a system's image is tried up to three times, like the install. A check that still fails only because of a server may be started once more (ADR-0240) | accepted |
| #389 | The man page names every shortcut of the app. Ctrl+Q was missing, and Tab and Shift+Tab are new (#223) | accepted |
| #428 | The download of an image and the two installs are tried again by one script, and its self-test covers all three | accepted |
| #204 | Every package but the portable `.exe` carries the licence texts of what is built into the app | accepted |
| #276 | The two Linux package tests take the window title, the pattern for a crash and the filter for Wayland lines from one file that both read, and a test fails if one of the four package tests no longer looks for what the app writes | accepted |
| #205 | The test of the `.dmg` mounts and unmounts the image with `diskutil`, because macOS 27 deprecates `hdiutil` | accepted |
| #591 | A failed Linux package test also prints the lines of the Wayland protocol, which say how far the app got | accepted |
| #572 | The source of everything in the AppImage's runtime is on the release page next to the AppImage, as one archive with a script that builds the runtime again, because it contains libfuse, which is under the LGPL. Without it there is no AppImage. The AppImages that the package checks keep on GitHub have it next to them too. Releases that are already out stay as they are (ADR-0279) | accepted |
| #559 | A download or an install in a package test that hangs is stopped after some minutes and counts as a failed try, on every Linux system ("Yes"). A try may take 20 minutes, for the image and for an install, and 5 in the checks with a desktop | accepted |
| #564 | The `.dmg` for Apple's own chips is built on `macos-26`, and every package is built on a machine named by its version. A test fails if a build job, or any Mac or Windows job in `packaging.yml` or `release.yml`, is on a name that can move by itself | accepted |
| #296 | The description of the Windows installer has a colon instead of a long dash: "Notepad Extra: small, fast, fully offline text and code editor". It says the same as before. The message about a missing build of the app when the AppImage is made is in plain words too | accepted |
| #650 | `THIRD-PARTY-LICENSES.txt` also has the licence texts of the themes and languages that are built in and that `two-face` does not list, such as InspiredGitHub. A test fails for a theme or language whose source nobody has looked up | accepted |
| #659 | `THIRD-PARTY-LICENSES.txt` has the notices of the new Racket and SSH languages, and that of ionide-fsgrammar, which F# comes from. `THIRD-PARTY.md` lists the files that are copied into the repository. Nothing of the old Jinja2, Racket and SSH files is in the app any more, and a test looks for them in the file with the languages (ADR-0286) | accepted |
| #688 | The same tests on the same systems take 16 jobs instead of 54. The Linux tests for one chip share a machine, three at a time, and Windows 11 on Arm tests both packages one after the other. When a test fails, the others still run, the job is red at the end, and a table on the page of the run has the result of each. Such a job may be started again only if every test that failed in it failed because of a server outside (ADR-0294) | accepted |
