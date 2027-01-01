# Decisions

One file per decision: what was decided, why, and what follows from it. What an accepted one decides
is never changed, though its wording may be. A new decision gets a new file, and the old one's
status becomes `superseded by ADR-NNNN`.

To add one, copy [`TEMPLATE.md`](TEMPLATE.md) to the next free number, fill it in with the status
`proposed`, and run `scripts/planning-docs.sh --write`. Only the maintainer accepts it.

Code, scripts and rules point to a decision by its number, such as ADR-0030.

<!-- Everything below is written by scripts/planning-docs.sh --write -->

| ADR | Decision | Status |
| --- | --- | --- |
| [0001](0001-never-uses-the-network.md) | The app never uses the network | accepted |
| [0002](0002-pure-rust-no-c-dependency.md) | Everything is pure Rust, with no C dependency | accepted |
| [0003](0003-windows-and-macos-first-class.md) | Windows and macOS are first-class, not ports | accepted |
| [0004](0004-pure-core-thin-shell.md) | All behaviour lives in a pure update core; the shell only renders | accepted |
| [0005](0005-iced.md) | The GUI toolkit is iced | accepted |
| [0006](0006-software-renderer.md) | Drawing uses the software renderer; no GPU is needed | accepted |
| [0007](0007-questions-in-the-window.md) | Questions are asked in the window, not in native dialogs | accepted |
| [0008](0008-native-file-pickers.md) | File pickers are native, through rfd and the desktop portal | accepted |
| [0009](0009-links-only-over-https.md) | Links open only over https, in the user's browser | accepted |
| [0010](0010-official-plugins-compiled-others-rhai.md) | Official plugins are compiled in; everyone else's are Rhai scripts | accepted |
| [0011](0011-no-wasm-or-dynamic-library-plugins.md) | Plugins never use WASM or dynamic libraries | accepted |
| [0012](0012-every-build-can-run-plugins.md) | Every shipped build can run plugins | accepted |
| [0013](0013-plugin-abilities-are-declared.md) | A plugin gets only the abilities its plugin.toml declares | accepted |
| [0014](0014-spell-check-and-preview-are-plugins.md) | Spell check and Markdown preview are plugins, not core features | accepted |
| [0015](0015-printing-is-shelved.md) | Printing is shelved | accepted |
| [0016](0016-licence-gpl-3-or-later.md) | The licence is GPL-3.0-or-later | accepted |
| [0017](0017-app-id.md) | The app id is io.github.PierreFouquet.NotepadExtra | accepted |
| [0018](0018-document-owns-its-text.md) | A document owns its text; only its methods change it | accepted |
| [0019](0019-unsaved-is-an-exact-comparison.md) | Whether a file is unsaved is an exact comparison, never a hash | accepted |
| [0020](0020-no-second-copy-when-clean.md) | A clean document keeps no second copy of its text | superseded by ADR-0307 |
| [0021](0021-text-is-held-with-lf.md) | Text is held with `\n`; the file's own line ending returns on save | accepted |
| [0022](0022-words-by-unicode-rules.md) | Words are counted by Unicode rules, not by spaces | accepted |
| [0023](0023-undo-stores-the-changed-span.md) | Undo stores the changed span, not snapshots | accepted |
| [0024](0024-a-run-of-typing-is-one-step.md) | A run of typing is one undo step, and a new line ends it | accepted |
| [0025](0025-undo-puts-the-caret-at-the-change.md) | Undo puts the caret at the change | accepted |
| [0026](0026-splice-core-rewrites.md) | Core rewrites are spliced into the editor's existing buffer | superseded by ADR-0252 |
| [0027](0027-text-with-cr-uses-the-editors-lines.md) | Text holding a `\r` is measured by the editor's own lines | accepted |
| [0028](0028-editor-hands-over-whole-text.md) | The editor hands the core its whole text, not deltas | superseded by ADR-0299 |
| [0029](0029-text-operations-act-on-selection-or-all.md) | Text operations act on the selection, or on everything without one | accepted |
| [0030](0030-linear-time-regex.md) | Search uses the linear-time regex crate | accepted |
| [0031](0031-backreferences-opt-in.md) | Backreferences and lookaround come only as an opt-in | accepted |
| [0032](0032-cap-on-compiled-search-pattern.md) | The size of a compiled search pattern is capped | accepted |
| [0033](0033-empty-search-finds-nothing.md) | An empty search finds nothing and is not an error | accepted |
| [0034](0034-every-file-opens.md) | Every file opens, binary ones too; there is no hex view | accepted |
| [0035](0035-encoding-detected-by-bom-utf8-guess.md) | Encoding is detected by BOM, then UTF-8, then a guess | superseded by ADR-0248 |
| [0036](0036-lossy-save-is-refused.md) | A save that would lose characters is refused | accepted |
| [0037](0037-reopen-refused-if-bytes-do-not-fit.md) | Reopening in another encoding is refused if the bytes do not fit | accepted |
| [0038](0038-two-encoding-controls.md) | Changing the encoding and reopening are separate controls | accepted |
| [0039](0039-opening-replaces-an-untouched-untitled-tab.md) | Opening a file replaces an untouched Untitled tab | accepted |
| [0040](0040-title-is-the-file-name.md) | A tab and the window show the file name, not its path | superseded by ADR-0339 |
| [0041](0041-one-editor-buffer-per-tab.md) | Each tab keeps its own editor buffer | accepted |
| [0042](0042-a-cancelled-save-cancels-quitting.md) | A cancelled save cancels quitting | accepted |
| [0043](0043-outside-changes-are-announced.md) | A change made outside the app is announced, never just loaded | accepted |
| [0044](0044-changes-by-time-size-then-hash.md) | A changed file is recognised by time and size, then by a hash | accepted |
| [0045](0045-watch-folders-not-files.md) | Folders are watched, not single files | accepted |
| [0046](0046-polling-stands-in-for-the-watcher.md) | Polling stands in where the system's file watcher cannot | accepted |
| [0047](0047-command-line-files.md) | Files on the command line load in order, before the window shows | accepted |
| [0048](0048-large-files-ask.md) | Very large files ask before they open | superseded by ADR-0298 |
| [0049](0049-preferences-code-is-in-the-core.md) | Preferences are read and written by the core's pure code | accepted |
| [0050](0050-damaged-preferences-use-defaults.md) | Damaged or older preferences load with defaults | accepted |
| [0051](0051-an-unsaved-preference-never-interrupts.md) | A preference that cannot be saved never interrupts editing | accepted |
| [0052](0052-preferences-written-one-at-a-time.md) | Preferences are written one at a time, and atomically | accepted |
| [0053](0053-own-colours-from-the-first-version.md) | The interface uses its own colours, taken from the first version | superseded by ADR-0233 |
| [0054](0054-controls-bar-above-tabs.md) | The controls bar sits above the tabs, so a tab joins its editor | accepted |
| [0055](0055-tab-overflow-menu.md) | Tabs that do not fit go into a menu | accepted |
| [0056](0056-bars-wrap.md) | Bars wrap onto more rows in a narrow window | accepted |
| [0057](0057-no-soft-shadows.md) | Floating panels have no soft shadow | accepted |
| [0058](0058-zoom-from-6-to-96.md) | Zoom runs from 6 to 96 pt | accepted |
| [0059](0059-selection-count.md) | The selection count shows only while something is selected | accepted |
| [0060](0060-starts-in-the-light-theme.md) | The app starts in the light theme | superseded by ADR-0349 |
| [0061](0061-one-bundled-font.md) | One font is bundled; the others come from the system | accepted |
| [0062](0062-syntect-with-fancy-regex.md) | Highlighting is syntect with fancy-regex, not iced's own | accepted |
| [0063](0063-languages-and-themes-from-two-face.md) | Languages and themes come from two-face | accepted |
| [0064](0064-language-from-file-name.md) | The language is told from the file name, not the content | accepted |
| [0065](0065-a-chosen-language-is-kept.md) | A language chosen by hand survives loading and saving | accepted |
| [0066](0066-no-custom-language-format.md) | There is no format for custom languages | accepted |
| [0067](0067-highlighter-checkpoints.md) | The highlighter keeps a checkpoint every 32 lines | accepted |
| [0068](0068-fork-of-iceds-text-editor.md) | iced's text editor is forked into this repository | accepted |
| [0069](0069-unused-upstream-code-behind-private-cfgs.md) | Unused upstream code is switched off by private cfgs, not features | accepted |
| [0070](0070-gutter-and-scrollbar-maths-in-the-core.md) | Gutter and scrollbar maths live in the core | accepted |
| [0071](0071-no-wrap-width-only-grows.md) | Without wrapping, the layout width only grows | accepted |
| [0072](0072-every-update-repaints-the-window.md) | Every update repaints the whole window | accepted |
| [0073](0073-no-console-on-windows.md) | A Windows release opens no console | accepted |
| [0074](0074-windows-exe-carries-its-c-runtime.md) | The Windows exe carries its own C runtime | accepted |
| [0075](0075-failures-are-shown-in-a-dialog.md) | A failed start or a crash is shown in a dialog | accepted |
| [0076](0076-panics-unwind-in-releases.md) | Panics unwind in release builds too | accepted |
| [0077](0077-dead-wayland-display-falls-back-to-x11.md) | A dead Wayland display is ignored in favour of X11 | accepted |
| [0078](0078-support-follows-the-vendor.md) | A system release is supported as long as its vendor's standard support | accepted |
| [0079](0079-paid-extensions-and-ltsc-do-not-count.md) | Paid extensions, LTS add-ons and LTSC do not count | accepted |
| [0080](0080-windows-counts-while-any-edition-is-supported.md) | A Windows version counts while any edition is supported | accepted |
| [0081](0081-ubuntu-22-04-leaves-with-the-build-machine.md) | Ubuntu 22.04 leaves with GitHub's build machine | accepted |
| [0082](0082-all-floors-in-one-flat-file.md) | All floors live in one flat file | accepted |
| [0083](0083-floors-checked-weekly.md) | Floors are checked weekly, never on a PR | accepted |
| [0084](0084-packages-are-built-with-cargo-add-ons.md) | Packages are built with cargo's packaging add-ons | accepted |
| [0085](0085-packaging-tools-are-pinned.md) | Packaging tools are pinned and raised on purpose | accepted |
| [0086](0086-linux-packages-use-the-oldest-supported-glibc.md) | Linux packages are built on the oldest supported glibc | accepted |
| [0087](0087-runtime-libraries-are-listed-by-hand.md) | Libraries opened at run time are listed by hand | accepted |
| [0088](0088-the-rpm-names-libraries-by-soname.md) | The .rpm names libraries by soname | accepted |
| [0089](0089-the-appimage-ships-in-a-tar-gz.md) | The AppImage ships only inside a .tar.gz | accepted |
| [0090](0090-a-failed-appimage-does-not-hold-back-the-others.md) | A failed AppImage does not hold back the .deb and .rpm | accepted |
| [0091](0091-the-macos-app-is-signed-ad-hoc.md) | The macOS app is signed ad hoc, not with a paid certificate | accepted |
| [0092](0092-the-msi-replaces-the-same-version-too.md) | The .msi also replaces an install of the same version | accepted |
| [0093](0093-a-package-passes-when-its-window-appears.md) | A package passes only when its window appears on a clean system | accepted |
| [0094](0094-release-builds-are-tuned-for-size.md) | Release builds use thin LTO, one codegen unit and no symbols | accepted |
| [0095](0095-only-stable-tags-everywhere-at-once.md) | Only stable tags are published, everywhere at one version | accepted |
| [0096](0096-new-dependencies-are-the-exception.md) | New dependencies are the exception | accepted |
| [0097](0097-no-copyleft-only-dependency.md) | No dependency may be copyleft-only | accepted |
| [0098](0098-patched-crates-are-release-plus-patch.md) | Patched crates are kept as a release plus a recorded patch | accepted |
| [0099](0099-cosmic-text-with-one-upstream-fix.md) | cosmic-text carries one unreleased upstream fix | superseded by ADR-0263 |
| [0100](0100-an-ignored-advisory-needs-a-reason-and-an-end.md) | An ignored advisory needs a reason and an end condition | accepted |
| [0101](0101-the-window-icon-is-decoded-by-png.md) | The window icon is decoded by the png crate, not iced's image feature | accepted |
| [0102](0102-the-manifests-have-no-homepage.md) | The manifests have no homepage field | accepted |
| [0103](0103-test-first-with-set-kinds.md) | Features are built test-first, with set kinds of tests | accepted |
| [0104](0104-coverage-99-percent.md) | Coverage is at least 99 %, in total and per file | accepted |
| [0105](0105-coverage-with-one-random-case.md) | Coverage must hold with a single random case | accepted |
| [0106](0106-fuzz-crate-is-its-own-workspace.md) | The fuzz crate is a separate workspace | accepted |
| [0107](0107-core-does-not-depend-on-arbitrary.md) | The core does not depend on arbitrary | accepted |
| [0108](0108-the-interface-is-tested-through-the-simulator.md) | The interface is tested through the Simulator, without pixel snapshots | accepted |
| [0109](0109-no-schedule-on-pr-workflows.md) | A workflow that gates PRs has no schedule | accepted |
| [0110](0110-tests-on-both-chips.md) | Tests run on both chips of every system | accepted |
| [0111](0111-restart-only-jobs-without-a-machine.md) | Only a job that never had a machine is restarted | accepted |
| [0112](0112-cargo-audit-from-source.md) | cargo-audit is built from source | accepted |
| [0113](0113-decisions-and-plans-in-docs.md) | Decisions and plans live in docs/, not in comments or issues | accepted |
| [0114](0114-issue-and-express-permission.md) | Every change has an issue; PRs open and merge only on express permission | accepted |
| [0115](0115-changes-are-reviewed-in-rounds.md) | Every change is reviewed in rounds before its PR | accepted |
| [0116](0116-reviewers-are-fixed-personas.md) | Reviewers are fixed personas, chosen by what changed | accepted |
| [0117](0117-visible-in-words-and-familiar.md) | The interface is visible, in words and familiar | accepted |
| [0118](0118-new-elements-are-accepted-first.md) | A new kind of interface element is accepted by the maintainer first | accepted |
| [0119](0119-labels-in-sentence-case.md) | Labels are in sentence case | accepted |
| [0120](0120-a-philosophy-of-software-design.md) | Code follows A Philosophy of Software Design, but its reasons live in ADRs | accepted |
| [0121](0121-breaches-get-an-issue.md) | A breach of a design list gets an issue, not a fix in passing | accepted |
| [0122](0122-counts-are-updated-by-each-edit.md) | Counts and line positions are updated by each edit, not recounted | accepted |
| [0123](0123-line-endings-without-a-copy.md) | Line endings are converted without copying the text | accepted |
| [0124](0124-undo-keeps-500-steps.md) | Undo keeps the last 500 steps | accepted |
| [0125](0125-texts-are-compared-in-blocks.md) | The old and the new text are compared in blocks, not byte by byte | accepted |
| [0126](0126-columns-count-characters.md) | Columns and selections are counted in characters, not bytes | accepted |
| [0127](0127-brackets-match-by-nesting-alone.md) | Brackets are matched by nesting alone, even in strings and comments | superseded by ADR-0290 |
| [0128](0128-the-bracket-before-the-caret-comes-first.md) | The bracket before the caret is matched first | accepted |
| [0129](0129-opening-find-leaves-the-caret.md) | Opening the find bar does not move the caret | accepted |
| [0130](0130-save-asks-before-overwriting-a-changed-file.md) | Save asks before it overwrites a file that was changed outside the app | superseded by ADR-0271 |
| [0131](0131-mixed-line-endings.md) | A file with mixed line endings is saved with `\r\n` throughout, and the app says so | accepted |
| [0132](0132-language-of-a-replaced-untitled-tab.md) | A language chosen in an untouched Untitled tab is dropped when a file opens in it | accepted |
| [0133](0133-a-document-whose-file-is-gone.md) | A document whose file is gone counts as unsaved | accepted |
| [0134](0134-caret-and-dollar-match-each-line.md) | In a search, ^ and $ match at every line | accepted |
| [0135](0135-line-ends-counted-in-blocks.md) | Line ends are counted in blocks, without the memchr crate | accepted |
| [0136](0136-rewrites-fill-one-buffer.md) | Commands that rewrite text fill one buffer | accepted |
| [0137](0137-old-code-stays-as-reference-in-tests.md) | A faster rewrite is tested against the code it replaces | accepted |
| [0138](0138-positions-are-byte-offsets.md) | Positions in the text are byte offsets | accepted |
| [0139](0139-file-keeps-encoding-and-bom.md) | A file keeps its encoding and its BOM when it is saved | accepted |
| [0140](0140-new-files-are-utf8-without-bom.md) | New files are UTF-8 without a BOM | accepted |
| [0141](0141-encoding-rs-and-chardetng.md) | Encodings are handled by encoding_rs and chardetng | accepted |
| [0142](0142-chosen-utf-16-has-a-bom.md) | UTF-16 chosen by hand is written with a BOM | accepted |
| [0143](0143-a-longer-list-of-encodings.md) | The list of encodings covers more than the nine it began with | accepted |
| [0144](0144-unrecognised-bytes-open-as-windows-1252.md) | Bytes that nothing recognises open as Windows-1252 | accepted |
| [0145](0145-decoding-takes-over-the-files-bytes.md) | Decoding takes over the file's bytes instead of copying them | accepted |
| [0146](0146-trailing-newline-ends-the-last-line.md) | For the line operations, a final line break ends the last line | accepted |
| [0147](0147-lines-sorted-by-code-point.md) | Lines are sorted by the Unicode numbers of their characters | accepted |
| [0148](0148-tab-width-is-a-preference.md) | The tab width for converting is a preference | accepted |
| [0149](0149-spaces-become-tabs-everywhere.md) | Spaces become tabs everywhere, not only in the indentation | accepted |
| [0150](0150-title-case-follows-unicode-words.md) | Title case finds words by the Unicode rules | accepted |
| [0151](0151-one-syntax-set.md) | One set of languages serves detection, the picker and the colours | accepted |
| [0152](0152-the-core-knows-languages-by-name.md) | The core knows languages only by their name | accepted |
| [0153](0153-code-colours-inspired-github-and-monokai.md) | Code is coloured with InspiredGitHub in light and Monokai Extended in dark | superseded by ADR-0284 |
| [0154](0154-own-index-for-languages.md) | Languages are looked up in an index of our own | accepted |
| [0155](0155-language-list-grouped-by-hand.md) | The language list is grouped by hand | accepted |
| [0156](0156-shell-files-without-their-dot.md) | bashrc without its dot is plain text | accepted |
| [0157](0157-preferences-are-json.md) | Preferences are stored as JSON | accepted |
| [0158](0158-speed-is-held-by-timed-tests.md) | Speed is held by ordinary tests with a wide time limit | accepted |
| [0159](0159-no-menu-bar.md) | There is no menu bar | accepted |
| [0160](0160-one-listener-for-shortcuts.md) | Shortcuts come from one listener for the whole window | accepted |
| [0161](0161-right-click-menu-in-the-shell.md) | The right-click menu is drawn by the shell, not by the editor | superseded by ADR-0302 |
| [0162](0162-drawing-only-reads.md) | Drawing only reads values that were worked out beforehand | accepted |
| [0163](0163-no-command-line-options.md) | The app has no command-line options and ignores what looks like one | accepted |
| [0164](0164-find-shortcuts-open-one-bar.md) | The find shortcuts open one shared bar and never close it | accepted |
| [0165](0165-find-bar-pushes-the-editor-down.md) | The find bar pushes the editor down instead of covering it | accepted |
| [0166](0166-errors-take-the-status-row.md) | An error replaces the status row until it is dismissed or the user types | accepted |
| [0167](0167-theme-button-names-the-other-theme.md) | The theme button names the theme it switches to | accepted |
| [0168](0168-group-headings-are-entries.md) | Group headings in a dropdown are entries that do nothing | accepted |
| [0169](0169-preferences-folder-from-the-environment.md) | The preferences folder is found without a crate | accepted |
| [0170](0170-failed-links-are-not-reported.md) | A link that cannot be opened is not reported | accepted |
| [0171](0171-quitting-asks-once.md) | Quitting asks once about all unsaved files | accepted |
| [0172](0172-linux-dialog-programs.md) | On Linux the app starts a dialog program itself | accepted |
| [0173](0173-highlighting-sets-only-colours.md) | Highlighting changes colours only, not the font | accepted |
| [0174](0174-one-span-buffer-trimmed.md) | The highlighter reuses one list of spans and trims it after a huge line | superseded by ADR-0313 |
| [0175](0175-sideways-scrolling-in-the-widget.md) | The widget scrolls sideways itself, over text laid out at its full width | accepted |
| [0176](0176-scrollbar-height-is-not-cached.md) | With wrapping on, the scrollbar counts the rows again each time | accepted |
| [0177](0177-version-from-the-root-manifest.md) | The version the app shows comes from the root Cargo.toml, not from git | accepted |
| [0178](0178-windows-resources-written-by-the-build.md) | The build writes the Windows exe's icon and version details itself | accepted |
| [0179](0179-all-crates-share-one-version.md) | All crates share one version number | accepted |
| [0180](0180-debug-builds-optimise-only-the-highlighter.md) | Debug builds optimise only the highlighter's crates | accepted |
| [0181](0181-packaging-tools-are-compiled-from-source.md) | Packaging tools are compiled from source, not downloaded ready-made | accepted |
| [0182](0182-tests-and-releases-share-the-build-scripts.md) | Tests and releases build the packages with the same scripts | accepted |
| [0183](0183-packages-are-started-on-every-supported-release.md) | Packages are started on every supported release, taken from the floors file | accepted |
| [0184](0184-packages-are-opened-in-real-desktops.md) | Linux packages are also opened from the menu of real desktops | accepted |
| [0185](0185-an-install-in-a-package-test-is-tried-three-times.md) | An install in a package test is tried three times | superseded by ADR-0240 |
| [0186](0186-windows-builds-are-not-signed.md) | The Windows builds are not signed | accepted |
| [0187](0187-the-msi-reads-the-windows-build-from-the-registry.md) | The .msi reads the Windows build number from the registry | accepted |
| [0188](0188-only-the-msi-and-the-macos-app-refuse-an-old-system.md) | Only the .msi and the macOS app refuse an old system | accepted |
| [0189](0189-windows-server-is-not-refused.md) | The .msi does not check Windows Server | accepted |
| [0190](0190-windows-also-gets-a-portable-exe.md) | Windows also gets a portable .exe | accepted |
| [0191](0191-the-windows-build-machine-is-named-by-version.md) | Windows packages are built on a machine named by its version | superseded by ADR-0282 |
| [0192](0192-publishing-a-github-release-builds-its-packages.md) | Publishing a GitHub release builds its packages | accepted |
| [0193](0193-both-windows-chips-get-an-msi.md) | Windows on Arm gets its own .msi, built with WiX 3 | accepted |
| [0194](0194-open-files-are-watched-with-notify.md) | Open files are watched with the notify crate | accepted |
| [0195](0195-a-newer-push-stops-the-older-package-run.md) | A newer push to a PR stops its older package run | superseded by ADR-0244 |
| [0196](0196-advisories-on-prs-and-weekly.md) | Dependencies are checked for known vulnerabilities on every PR and every week | accepted |
| [0197](0197-ci-never-changes-a-lockfile.md) | CI tests with the committed lockfiles and never changes one | accepted |
| [0198](0198-every-fuzz-target-runs.md) | CI runs every fuzz target, from cargo's own list | accepted |
| [0199](0199-coverage-starts-clean.md) | A coverage run starts without anything from earlier runs | accepted |
| [0200](0200-endoflife-is-an-alarm.md) | endoflife.date raises the alarm; the vendor's page decides | accepted |
| [0201](0201-floor-warning-ahead.md) | A floor is reported 7 to 13 days before its date | accepted |
| [0202](0202-one-tracking-issue.md) | The floor check keeps one issue open while something is due | accepted |
| [0203](0203-dependency-lists-cover-linux.md) | The licence and dependency lists cover the Linux build | superseded by ADR-0234 |
| [0204](0204-boost-licence-allowed.md) | The Boost licence is allowed for dependencies | accepted |
| [0205](0205-distro-lists-generated.md) | The dependency lists for distributions are generated and committed | accepted |
| [0206](0206-newest-stable-rust.md) | The project builds on the newest stable Rust and promises no older one | accepted |
| [0207](0207-least-rights-for-workflows.md) | A workflow gets only the rights it needs | accepted |
| [0208](0208-accepted-row-before-code.md) | No code is written before the maintainer has accepted the change in a spec | accepted |
| [0209](0209-native-without-a-web-view.md) | The app is native and has no web view | accepted |
| [0210](0210-only-the-current-release.md) | Only the current release gets fixes | accepted |
| [0211](0211-session-restore-is-two-options.md) | Session restore will be two separate options | accepted |
| [0212](0212-one-rules-file.md) | People and agents follow one file of rules, AGENTS.md | accepted |
| [0213](0213-packages-hold-nothing-for-tests.md) | Packages hold nothing that only tests need | accepted |
| [0214](0214-dependencies-stay-on-their-newest-release.md) | Dependencies stay on their newest release | accepted |
| [0215](0215-a-raised-floor-is-a-minor-release.md) | A release that drops a system is a minor version, not a patch | accepted |
| [0216](0216-word-count-has-no-switch.md) | The word count is always shown and has no switch | accepted |
| [0217](0217-everything-is-called-notepad-extra.md) | The program and its download files are called notepad-extra | accepted |
| [0218](0218-releases-are-built-with-a-fixed-rust-version.md) | Releases are built with a fixed Rust version | accepted |
| [0219](0219-everything-we-write-is-simple-and-clear.md) | Everything we write is simple, clear and sounds human | accepted |
| [0220](0220-simple-and-fast.md) | Write the simplest code that does the whole job, and make it fast | accepted |
| [0221](0221-one-tab-per-file.md) | Opening a file that is already open goes to its tab | accepted |
| [0223](0223-a-single-cr-ends-a-line.md) | A single `\r` ends a line everywhere | accepted |
| [0224](0224-ask-before-saving-over-unreadable-bytes.md) | The app asks before it saves over bytes it could not read | accepted |
| [0225](0225-a-chosen-encoding-survives-reload.md) | A chosen encoding survives Reload, a recognised one is recognised again | superseded by ADR-0247 |
| [0226](0226-one-widget-gives-out-the-keyboard.md) | One widget around the window gives out the keyboard | superseded by ADR-0332 |
| [0227](0227-keys-with-ctrl-or-alt-lose-their-character.md) | A key pressed with Ctrl or Alt loses its character before a widget sees it | accepted |
| [0233](0233-own-colours-that-can-be-read.md) | The interface uses its own colours, chosen so that text can be read | accepted |
| [0234](0234-dependency-lists-are-for-linux-on-x86-64.md) | The licence and dependency lists are for Linux on x86_64, wherever they are made | superseded by ADR-0246 |
| [0235](0235-the-core-asks-linux-for-access-lists-and-tags.md) | The core uses the rustix crate to notice access lists and tags on Linux | accepted |
| [0236](0236-a-save-swaps-in-a-new-file.md) | A save writes a new file and swaps it in, unless that loses something | accepted |
| [0237](0237-shortcuts-come-from-the-widget-around-the-window.md) | The widget around the window carries out the shortcuts | accepted |
| [0240](0240-the-image-and-the-install-are-tried-three-times.md) | In a package test, the image and the install are tried three times | superseded by ADR-0281 |
| [0241](0241-a-save-swaps-on-a-drive-type-once-it-was-tried.md) | A save swaps in a new file on every type of drive, once it was tried there | accepted |
| [0243](0243-codes-that-the-library-only-reads.md) | A save finds the codes that the library only reads | accepted |
| [0244](0244-a-newer-push-stops-the-older-runs.md) | A newer push to a PR stops its older runs | accepted |
| [0246](0246-licences-of-every-crate-are-checked.md) | The licences of all crates are checked, but the lists are for Linux on x86_64 | superseded by ADR-0265 |
| [0247](0247-reload-keeps-the-encoding.md) | Reload keeps the encoding unless the bytes show a different one | accepted |
| [0248](0248-a-cut-off-letter-is-still-utf-8.md) | Encoding is detected by BOM, then UTF-8, even if cut off, then a guess | accepted |
| [0249](0249-a-waiting-save-keeps-its-own-text.md) | A waiting save writes the text as it was when the user saved, and no save is cut off | accepted |
| [0250](0250-keep-mine-holds-until-a-save-or-a-load.md) | "Keep mine" holds until the text is saved or loaded again | accepted |
| [0252](0252-the-core-says-where-the-caret-goes.md) | A change by the core is made in the editor's copy, and the core says where the caret goes | accepted |
| [0259](0259-a-large-file-is-guessed-from-its-first-part.md) | The encoding of a large file is guessed from its first part | accepted |
| [0261](0261-shift-tab-works-on-the-carets-line.md) | Without several lines selected, Shift+Tab works on the caret's line | accepted |
| [0262](0262-windows-swaps-files-through-winsafe.md) | On Windows, a save lets the system swap the files, through the winsafe crate | accepted |
| [0263](0263-cosmic-text-with-fixes-not-yet-released.md) | Our copy of cosmic-text may carry small fixes of our own | accepted |
| [0264](0264-a-save-swaps-on-fat-too.md) | A save swaps on FAT and exFAT too, and waits until the swap is on the disk | accepted |
| [0265](0265-each-dependency-list-holds-what-its-reader-needs.md) | Each dependency list holds the crates that its reader needs | accepted |
| [0266](0266-a-tab-is-drawn-four-columns-wide.md) | A tab is drawn four columns wide | accepted |
| [0267](0267-a-chinese-japanese-or-korean-text-may-be-cut-off.md) | A Chinese, Japanese or Korean text may end in the middle of a letter | accepted |
| [0269](0269-a-save-is-done-when-the-text-is-on-the-drive.md) | A save is done when the text is on the drive | accepted |
| [0270](0270-on-a-mac-a-save-has-a-second-way-to-wait.md) | On a Mac, a save asks for the ordinary wait if the strict one is refused | accepted |
| [0271](0271-a-save-looks-at-the-file-first.md) | A save looks at the file right before it writes | accepted |
| [0272](0272-a-save-on-windows-fails-if-the-new-file-is-kept-open.md) | On Windows, a save fails if another program does not let go of the new file | accepted |
| [0273](0273-a-question-can-be-answered-after-a-pause.md) | A question can be answered half a second after it is on the screen | accepted |
| [0274](0274-a-saved-text-comes-back-as-a-tab.md) | A saved text whose tab is gone comes back as an unsaved tab | accepted |
| [0275](0275-one-question-at-a-time.md) | The window asks one question at a time | accepted |
| [0276](0276-what-the-file-of-third-party-licences-holds.md) | What the file of third-party licences holds | accepted |
| [0277](0277-a-button-in-the-about-panel-shows-the-third-party-licences.md) | A button in the About panel shows the third-party licences | accepted |
| [0278](0278-the-linux-app-keeps-kdes-blur-protocol.md) | The Linux app keeps KDE's blur protocol, which is LGPL only | accepted |
| [0279](0279-the-source-of-the-appimage-runtime-is-on-the-release-page.md) | All the source of the AppImage's runtime is on the release page | accepted |
| [0280](0280-each-part-has-its-own-file.md) | Each part of the window and each group of commands has a file of its own | accepted |
| [0281](0281-a-try-that-hangs-is-stopped-and-a-hung-mac-job-runs-again.md) | A try that hangs is stopped, and a job that froze on a Mac may run again | accepted |
| [0282](0282-packages-are-built-on-machines-named-by-version.md) | Packages are built on machines named by their version | accepted |
| [0283](0283-one-value-makes-the-shared-controls.md) | One value holds the font and the colours and makes the shared controls | accepted |
| [0284](0284-faint-code-colours-are-made-stronger.md) | Code has the colours of InspiredGitHub and Monokai Extended, a few made stronger | accepted |
| [0285](0285-the-language-set-is-put-together-at-build-time.md) | The language set is put together when the app is built | accepted |
| [0286](0286-what-happens-to-languages-without-a-licence.md) | Of nine languages without a licence, one goes, two are replaced and six stay | accepted |
| [0287](0287-the-choice-of-reviewers-is-shown-with-reasons.md) | Which personas review a change is shown with reasons before the first round | accepted |
| [0288](0288-some-ssh-files-are-told-by-their-folder.md) | Some SSH files are told by the folder they are in | accepted |
| [0289](0289-a-bracket-without-a-partner-keeps-its-mark.md) | Every bracket without a partner keeps its mark, except in Plain Text | accepted |
| [0290](0290-a-closing-bracket-takes-the-nearest-of-its-kind.md) | A closing bracket belongs to the nearest open one of its own kind | accepted |
| [0291](0291-a-design-guide-from-outside-does-not-decide.md) | A design guide from outside can raise a question, but our own list decides | accepted |
| [0292](0292-tests-measure-the-window-and-pictures-are-for-people.md) | Tests measure the window, and pictures of it are only for people | accepted |
| [0293](0293-save-as-suggests-a-place-only-if-that-is-safe.md) | `Save As` suggests a place only if that is quick and safe | accepted |
| [0294](0294-package-tests-share-a-machine.md) | Package tests share a machine where they can | accepted |
| [0295](0295-short-checks-share-the-job-of-the-core.md) | Short checks share the job of the core | accepted |
| [0296](0296-only-the-lines-on-screen-are-laid-out.md) | Only the lines on screen are laid out | accepted |
| [0297](0297-rows-that-were-not-on-screen-are-estimated.md) | The rows of lines that were not on screen are estimated | accepted |
| [0298](0298-the-large-file-question-warns-of-slow-work.md) | Files of 500,000 lines or 32 MiB ask first, and the question warns that work may be slow | accepted |
| [0299](0299-an-edit-hands-over-only-the-lines-it-touched.md) | The editor keeps its own text and hands over only the lines that an edit touched | accepted |
| [0300](0300-after-a-long-jump-the-colours-are-a-guess-at-first.md) | After a long jump the colours are a guess at first | accepted |
| [0301](0301-what-the-editor-knows-of-a-text-belongs-to-its-tab.md) | What the editor knows of a text belongs to its tab | accepted |
| [0302](0302-the-editor-says-where-it-was-right-clicked.md) | The editor says where it was right-clicked, and the shell draws the menu | accepted |
| [0303](0303-some-bash-patterns-are-changed-when-the-app-is-built.md) | Some Bash patterns are changed when the app is built | accepted |
| [0304](0304-a-line-of-more-than-16-kb-has-no-colours.md) | A line of more than 16 KB has no colours | accepted |
| [0305](0305-the-number-of-matches-follows-from-the-touched-lines.md) | The number of matches follows from the touched lines | accepted |
| [0306](0306-words-are-counted-between-two-signs-that-end-them.md) | Words are counted again only between two signs that end every word | accepted |
| [0307](0307-a-text-is-shared-until-it-changes.md) | A text is shared until it changes | accepted |
| [0308](0308-shaped-words-are-remembered.md) | The app remembers how each word is drawn | accepted |
| [0309](0309-a-copy-of-iceds-painter.md) | We carry a copy of iced's painter with two fixes of our own | accepted |
| [0310](0310-long-lines-in-a-thread.md) | Long lines get their colours in a thread | accepted |
| [0311](0311-an-edited-long-line-keeps-its-old-colours.md) | An edited long line keeps its old colours until the new ones are there | accepted |
| [0312](0312-only-half-a-bracket-pair-searches-the-text.md) | Only an edit with half a pair of brackets searches the text for brackets | accepted |
| [0313](0313-twice-as-many-remembered-lines-as-the-view-needs.md) | The highlighter remembers twice as many lines as the view needs | accepted |
| [0314](0314-lines-out-of-sight-give-their-memory-back.md) | Lines out of sight give their memory back | accepted |
| [0315](0315-many-very-long-lines-ask-first-too.md) | A file with many very long lines asks first, too | accepted |
| [0316](0316-the-pair-beside-the-caret-is-remembered.md) | The pair of brackets beside the caret is remembered until the caret or the text changes | accepted |
| [0317](0317-slow-painting-shows-new-colours-less-often.md) | When painting is slow, new colours are shown less often | accepted |
| [0318](0318-lines-out-of-sight-lose-their-colours-too.md) | Lines out of sight lose their colours, too | accepted |
| [0319](0319-a-copy-of-syntect-that-never-runs-for-ever.md) | We carry a copy of syntect that stops where it gets no further | accepted |
| [0324](0324-the-status-bar-gets-its-widths-from-the-layout.md) | The status bar learns from the layout whether it fits in one row | accepted |
| [0326](0326-widths-of-text-are-measured.md) | The app measures the width of a text and does not guess it | accepted |
| [0327](0327-a-second-click-on-a-close-button-is-ignored.md) | A second click in the same place does not close the next tab | accepted |
| [0332](0332-typing-closes-a-menu.md) | Typing closes the right-click menu and the list of tabs | accepted |
| [0335](0335-config-d-in-ssh-is-told-by-the-folder-above.md) | Files in `config.d` inside `.ssh` are told by the folder above, too | accepted |
| [0336](0336-a-pipe-keeps-its-text-while-the-question-waits.md) | A pipe or command keeps its text while the large-file question waits | accepted |
| [0339](0339-a-backslash-is-part-of-a-name-that-is-not-utf-8.md) | A `\` is part of a file name that is not UTF-8, except on Windows | accepted |
| [0348](0348-on-linux-the-system-theme-comes-from-the-desktop-portal.md) | On Linux the system theme comes from the desktop portal | accepted |
| [0349](0349-a-new-user-starts-with-the-system-theme.md) | A new user starts with the system theme | accepted |
| [0350](0350-the-theme-is-a-switch-with-three-places.md) | The theme is a switch with three places | accepted |
| [0356](0356-the-app-copies-the-crash-report-itself.md) | The app copies a crash report itself, and its message stays open | accepted |
| [0357](0357-a-folder-named-data-makes-the-app-portable.md) | A folder named `data` beside the app makes it portable | accepted |
| [0360](0360-save-as-refuses-a-file-of-another-tab.md) | `Save As` writes nothing into a file that another tab has | accepted |
