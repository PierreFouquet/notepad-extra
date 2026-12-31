//! Tests of the packages: of the manifest, the files in `packaging/`, the installer, the
//! workflows, the README and the floors file, and of what the `packaging/smoke-*` scripts
//! look for. A test of what the app does stays with the code it tests, also when it reads
//! one of these files, such as the one in `shortcuts.rs` that looks for every shortcut in the
//! man page.

/// The top folder of the repository.
fn repository() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The man page and the AppStream metainfo have to name the version of the crate,
/// which comes from `[workspace.package]` (#99). So this fails if somebody raises
/// the version in `Cargo.toml` but not in those files. That is how the metadata of
/// 0.4.0 came to be out of date.
#[test]
fn shipped_metadata_matches_the_crate_version() {
    let version = env!("CARGO_PKG_VERSION");
    let root = repository();

    let metainfo = std::fs::read_to_string(
        root.join("packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml"),
    )
    .expect("read metainfo.xml");
    assert!(
        metainfo.contains(&format!(r#"<release version="{version}""#)),
        "metainfo.xml has no <release> entry for {version}. Add one when the version goes up"
    );

    let man = std::fs::read_to_string(root.join("packaging/linux/notepad-extra.1"))
        .expect("read man page");
    assert!(
        man.contains(&format!("notepad-extra {version}")),
        "the .TH line of the man page does not say {version}. Change it with the version"
    );
}

/// winit, softbuffer and rfd open some libraries only while the app runs. The tools
/// that work out what a package depends on cannot see those, so both packages name
/// them by hand (ADR-0087). If one is missing, the app can be installed but never
/// starts (#186).
///
/// Each row is one library: what opens it, its Debian package, and its soname, by
/// which the rpm asks for it (ADR-0088). The packaging smoke tests show that the
/// list has everything a start needs. This test makes sure that both packages have
/// the whole list, without building them. For libdbus-1 it is the only check,
/// because that library is opened only for the first file dialog.
#[test]
fn both_linux_packages_declare_every_library_opened_at_runtime() {
    const OPENED_AT_RUNTIME: &[(&str, &str, &str)] = &[
        ("winit", "libx11-6", "libX11.so.6"),
        ("winit", "libx11-xcb1", "libX11-xcb.so.1"),
        ("winit", "libxcb1", "libxcb.so.1"),
        ("winit", "libxcursor1", "libXcursor.so.1"),
        ("winit", "libxi6", "libXi.so.6"),
        ("winit", "libxkbcommon0", "libxkbcommon.so.0"),
        ("winit", "libxkbcommon-x11-0", "libxkbcommon-x11.so.0"),
        ("winit", "libwayland-client0", "libwayland-client.so.0"),
        ("rfd", "libdbus-1-3", "libdbus-1.so.3"),
    ];

    let manifest = include_str!("../Cargo.toml");
    use std::collections::BTreeSet;
    let deb: BTreeSet<&str> = manifest
        .lines()
        .find_map(|line| line.strip_prefix("depends = \""))
        .and_then(|list| list.strip_suffix('"'))
        .expect("[package.metadata.deb] has a one-line `depends`")
        .split(", ")
        .collect();
    let rpm: BTreeSet<&str> = manifest
        .split("[package.metadata.generate-rpm.requires]")
        .nth(1)
        .expect("[package.metadata.generate-rpm.requires] exists")
        .lines()
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once(" = "))
        .map(|(name, _version)| name.trim_matches('"'))
        .collect();

    // Besides the libraries there are only `$auto`, for what cargo-deb finds by
    // itself, and the font configuration, whose files the app reads. Anything else
    // is left over, or is a name that only some of the distributions know.
    let packages = OPENED_AT_RUNTIME.iter().map(|(_, debian, _)| *debian);
    let expected = packages.chain(["$auto", "libfontconfig1"]).collect();
    assert_eq!(deb, expected, "the deb's `depends`");
    // How rpm writes the soname of a 64-bit library, on x86_64 and aarch64.
    let sonames = OPENED_AT_RUNTIME.iter().map(|(_, _, soname)| soname);
    let sonames: Vec<_> = sonames.map(|name| format!("{name}()(64bit)")).collect();
    let sonames = sonames.iter().map(String::as_str);
    let expected = sonames.chain(["fontconfig"]).collect();
    assert_eq!(rpm, expected, "the rpm's `requires`");
}

/// Every package describes the app in the same words (#194). `cargo deb` and
/// `cargo generate-rpm` use the description of the crate as the summary of the
/// package, so it has to be about the app and not about this crate's place in the
/// code.
#[test]
fn every_package_describes_the_app_in_the_same_words() {
    let manifest = include_str!("../Cargo.toml");
    let desktop_entry =
        include_str!("../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.desktop");
    let metainfo =
        include_str!("../../../packaging/linux/io.github.PierreFouquet.NotepadExtra.metainfo.xml");
    let installer = include_str!("../wix/main.wxs");
    // The .deb and the .rpm use the description itself.
    let summary = env!("CARGO_PKG_DESCRIPTION");
    for (what, text, expected) in [
        ("menu entry", desktop_entry, format!("Comment={summary}")),
        (
            "AppStream",
            metainfo,
            format!("<summary>{summary}</summary>"),
        ),
        (
            "Windows shortcut",
            installer,
            format!("Description=\"{summary}\""),
        ),
        (
            "Windows installer",
            installer,
            "Description=\"Notepad Extra: small, fast, fully offline text and code editor\""
                .to_string(),
        ),
        // A wrong encoding would garble any letter outside ASCII.
        (
            "Windows installer",
            installer,
            r#"<?xml version="1.0" encoding="utf-8"?>"#.to_string(),
        ),
    ] {
        assert!(
            text.lines().any(|line| line.trim() == expected),
            "{what}: no line {expected:?}"
        );
    }

    // "200+ languages" has to be true, and the same everywhere.
    let text = manifest.split("\nextended-description = ").nth(1).unwrap();
    let claimed: usize = text
        .split('+')
        .find_map(|text| text.rsplit(' ').next()?.parse().ok())
        .expect("no number before a \"+\"");
    let groups = notepad_syntax::catalog().iter();
    let languages: usize = groups.map(|group| group.languages.len()).sum();
    assert!(
        (claimed..claimed + 100).contains(&languages),
        "{claimed}+ languages, but there are {languages}"
    );
    let plus = format!("{claimed}+ languages");
    for (what, text, expected) in [
        ("AppStream", metainfo, &plus),
        ("README", include_str!("../../../README.md"), &plus),
        (
            "man page",
            include_str!("../../../packaging/linux/notepad-extra.1"),
            &format!("over {claimed} languages"),
        ),
    ] {
        assert!(text.contains(expected), "{what}: no {expected:?}");
        let counts = text.matches("+ languages").count();
        assert_eq!(
            counts,
            text.matches(&plus).count(),
            "{what}: another number of languages"
        );
    }
}

/// The GPL wants whoever gets a package to get the licence too (#198), and so do most
/// licences of what is built into the app (#204). The portable .exe is a single file, so
/// there the text of the GPL is with the others, behind a button of the About panel (#659).
#[test]
fn every_package_carries_the_licences() {
    let manifest = include_str!("../Cargo.toml");
    for (what, text, expected) in [
        (".deb", manifest, r#"license-file = ["../../LICENSE""#),
        (
            ".rpm",
            manifest,
            r#"{ source = "LICENSE", dest = "/usr/share/licenses/"#,
        ),
        (
            "AppImage",
            include_str!("../../../packaging/appimage/build-appimage.sh"),
            r#"install -Dm644 "$ROOT/LICENSE" "#,
        ),
        (
            ".dmg",
            include_str!("../../../packaging/build-macos.sh"),
            r#"cp "$ROOT/LICENSE" "#,
        ),
        (
            ".msi",
            include_str!("../wix/main.wxs"),
            r#"Source="..\..\LICENSE""#,
        ),
    ] {
        assert!(text.contains(expected), "{what}: no {expected}");
        // The line for the other licences is the one for ours with another file.
        let third_party = match what {
            ".deb" => r#"["../../packaging/THIRD-PARTY-LICENSES.txt""#,
            ".rpm" => r#"{ source = "packaging/THIRD-PARTY-LICENSES.txt""#,
            "AppImage" => r#"install -Dm644 "$ROOT/packaging/THIRD-PARTY-LICENSES.txt" "#,
            ".dmg" => r#"cp "$ROOT/packaging/THIRD-PARTY-LICENSES.txt" "#,
            _ => r#"Source="..\..\packaging\THIRD-PARTY-LICENSES.txt""#,
        };
        assert!(text.contains(third_party), "{what}: no {third_party}");
    }
    assert!(
        include_str!("../wix/main.wxs").contains(r#"<ComponentRef Id="ThirdPartyLicenses"/>"#),
        ".msi: the file of the licences is in no feature, so it is not installed"
    );
    assert!(
        manifest.contains("are in THIRD-PARTY-LICENSES.txt, next to this file."),
        ".deb: its copyright file does not name the file of the licences"
    );
    let third_party = include_str!("../../../packaging/THIRD-PARTY-LICENSES.txt");
    assert!(
        third_party.contains(include_str!("../../../LICENSE")),
        "portable .exe: no text of the GPL"
    );
}

/// The package tests take an app for crashed by what it wrote to stderr. Each of them
/// has to look for what the app writes (#276). The two for Linux share one file.
#[test]
fn the_package_tests_look_for_what_the_app_writes_when_it_fails() {
    let pattern = format!("panicked at|^{}", crate::failure::PREFIX);
    for (script, text, expected) in [
        (
            "smoke-common.sh",
            include_str!("../../../packaging/smoke-common.sh"),
            format!("\nCRASH='{pattern}'\n"),
        ),
        (
            "smoke-linux.sh",
            include_str!("../../../packaging/smoke-linux.sh"),
            r#"grep -qE "$CRASH" "$WORK/app.log""#.into(),
        ),
        (
            "smoke-desktop.sh",
            include_str!("../../../packaging/smoke-desktop.sh"),
            r#"grep -qE "$CRASH" "$HOME/app.log""#.into(),
        ),
        (
            "smoke-macos.sh",
            include_str!("../../../packaging/smoke-macos.sh"),
            format!(r#"grep -qE '{pattern}' "$WORK/stderr""#),
        ),
        (
            "smoke-windows.ps1",
            include_str!("../../../packaging/smoke-windows.ps1"),
            format!(r#"Select-String "{pattern}""#),
        ),
    ] {
        assert!(text.contains(&expected), "{script}: no {expected:?}");
    }
}

/// A failed package test on Linux prints all lines of the Wayland protocol, which say how
/// far the app got (#591), and below them the last lines that the app wrote itself.
#[cfg(unix)]
#[test]
fn a_failed_package_test_shows_how_far_the_app_got() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let end_of_log = |log: &str| {
        let mut bash = Command::new("bash")
            .args(["-euo", "pipefail", "-c", ". \"$0\"; end_of_log"])
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../packaging/smoke-common.sh"
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = bash.stdin.take().unwrap();
        stdin.write_all(log.as_bytes()).unwrap();
        drop(stdin);
        let output = bash.wait_with_output().unwrap();
        assert!(output.status.success(), "{log:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    // Both forms of the time that libwayland writes.
    let protocol = "[ 209545.766]  -> xdg_toplevel#15.set_app_id(\"a\")\n\
                    [12:34:56.789012] wl_registry#2.global(1, \"wl_compositor\", 5)\n"
        .repeat(20);
    let lines = |numbers: std::ops::RangeInclusive<u32>| -> String {
        numbers.map(|n| format!("line {n}\n")).collect()
    };
    assert_eq!(end_of_log(&protocol), protocol);
    assert_eq!(end_of_log("one\n\ntwo\n"), "one\ntwo\n");
    assert_eq!(
        end_of_log(&format!("{}\n{protocol}{}", lines(1..=25), lines(26..=30))),
        protocol.clone() + &lines(11..=30)
    );

    for (script, text) in [
        (
            "smoke-linux.sh",
            include_str!("../../../packaging/smoke-linux.sh"),
        ),
        (
            "smoke-desktop.sh",
            include_str!("../../../packaging/smoke-desktop.sh"),
        ),
    ] {
        assert!(text.contains("end_of_log "), "{script} prints no log");
    }
}

/// The scripts install the packaging tools in the versions that
/// `packaging/tool-versions.env` names (#145, ADR-0085). Nothing in the packaging
/// scripts or the workflows installs one of them in another way.
#[test]
fn the_packaging_tools_are_installed_at_their_pinned_versions() {
    const TOOLS: [&str; 4] = [
        "cargo-bundle",
        "cargo-deb",
        "cargo-generate-rpm",
        "cargo-wix",
    ];
    let root = repository();
    let versions = std::fs::read_to_string(root.join("packaging/tool-versions.env")).unwrap();
    let mut installed = Vec::new();
    for folder in ["packaging", "packaging/appimage", ".github/workflows"] {
        for file in std::fs::read_dir(root.join(folder)).unwrap() {
            let file = file.unwrap().path();
            let extension = file.extension().and_then(|extension| extension.to_str());
            if !matches!(extension, Some("sh" | "ps1" | "yml")) {
                continue;
            }
            // The commands themselves say `cargo deb` and so on, without the
            // hyphen. So a line of code with the name of a tool is one that
            // installs it.
            let script = std::fs::read_to_string(&file).unwrap();
            for line in script.lines().map(str::trim) {
                let Some(tool) = TOOLS.iter().find(|tool| line.contains(**tool)) else {
                    continue;
                };
                if line.starts_with('#') {
                    continue;
                }
                let variable = tool.to_uppercase().replace('-', "_");
                let pinned = |version| format!("cargo install {tool} --version {version} --locked");
                assert!(
                    line == pinned(format!("\"${variable}\"")) // bash
                        || line == pinned(format!("$tools.{variable}")), // PowerShell
                    "{}: not the pinned version: {line}",
                    file.display()
                );
                installed.push(*tool);
                let pin = versions
                    .lines()
                    .find_map(|line| line.strip_prefix(&format!("{variable}=")))
                    .unwrap_or_else(|| panic!("tool-versions.env lacks {variable}"));
                // With an operator in front, such as ^, cargo would choose the
                // version.
                let numbers: Vec<_> = pin.split('.').map(str::parse::<u32>).collect();
                assert!(
                    numbers.len() == 3 && numbers.iter().all(Result::is_ok),
                    "{variable} is not exact: {pin}"
                );
            }
        }
    }
    installed.sort_unstable();
    assert_eq!(installed, TOOLS);
}

/// GitHub switches a workflow with a `schedule` off after two quiet months, and its
/// checks on pull requests with it (#301, ADR-0109).
#[test]
fn a_workflow_that_runs_on_pull_requests_has_no_schedule() {
    let folder = repository().join(".github/workflows");
    let mut scheduled = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let file = file.unwrap().path();
        let yaml = std::fs::read_to_string(&file).unwrap();
        let has = |key: &str| yaml.lines().any(|line| line.trim().starts_with(key));
        if has("schedule:") {
            scheduled += 1;
            assert!(!has("pull_request"), "{}", file.display());
        }
    }
    assert!(scheduled > 0, "no weekly workflow was looked at");
}

/// The short checks share a job, and GitHub skips the steps after one that failed unless they
/// say otherwise (#693, ADR-0295). The steps that prepare Rust count too: if one was
/// skipped, the checks after it would use the older Rust that the machine comes with.
#[test]
fn a_short_check_that_fails_or_hangs_does_not_stop_the_others() {
    let file = repository().join(".github/workflows/native-ci.yml");
    let yaml = without_comments(&std::fs::read_to_string(file).unwrap());
    let job: String = yaml
        .lines()
        .skip_while(|line| *line != "  core:")
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with("   "))
        .flat_map(|line| [line, "\n"])
        .collect();
    assert!(
        !job.contains("continue-on-error"),
        "a check that fails has to make the job red"
    );
    let mut steps = job.split("\n      - ").skip(1);
    let checkout = steps.next().expect("the core job has no steps");
    assert!(
        checkout.starts_with("uses: actions/checkout@"),
        "{checkout}"
    );
    let mut looked_at = 0;
    for step in steps {
        looked_at += 1;
        // The first line of a step stands behind the dash and can be one of the two.
        let step = format!("        {step}");
        for line in [
            "        if: ${{ !cancelled() }}",
            "        timeout-minutes: 10",
        ] {
            assert!(
                step.lines().any(|found| found == line),
                "this step lacks the line {line:?}:\n{step}"
            );
        }
    }
    assert!(looked_at > 1, "the core job has no checks");
}

/// The AppImage holds libfuse, so whoever downloads one from GitHub has to find its source
/// there too (#572, ADR-0279).
#[test]
fn a_workflow_that_offers_the_appimage_offers_its_source() {
    let mut offers = 0;
    for file in std::fs::read_dir(repository().join(".github/workflows")).unwrap() {
        let file = file.unwrap().path();
        let yaml = without_comments(&std::fs::read_to_string(&file).unwrap());
        if yaml.contains("target/appimage/*.AppImage") {
            offers += 1;
            let source = yaml.contains("target/appimage/source-of-appimage-");
            assert!(source, "{}", file.display());
        }
    }
    assert!(offers > 1, "a build of the AppImage was not looked at");
}

/// What users download has to come from the machines on which pull requests test the
/// packages (#275, ADR-0182). For each system this compares every machine that the two
/// build jobs name, and their time limits. No job of the two workflows may run on a Mac or a
/// Windows whose name GitHub moves by itself (#564, ADR-0282).
#[test]
fn both_workflows_build_on_the_same_machines() {
    let workflows = repository().join(".github/workflows");
    let build_job = |file: &str, job: &str| {
        let yaml = without_comments(&std::fs::read_to_string(workflows.join(file)).unwrap());
        let mut machines = std::collections::BTreeSet::new();
        let mut time_limit = None;
        // The lines of the job, up to the next key that is indented as little as its name.
        for line in yaml
            .lines()
            .skip_while(|line| *line != format!("  {job}:"))
            .skip(1)
            .take_while(|line| line.is_empty() || line.starts_with("   "))
        {
            // Four spaces in front: the limit of the job, not the one of a step.
            if let Some(minutes) = line.strip_prefix("    timeout-minutes:") {
                time_limit = Some(minutes.trim().to_owned());
            }
            // A machine is named like `ubuntu-22.04-arm` or `macos-26`.
            for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c))) {
                let named = ["ubuntu-", "windows-", "macos-"]
                    .iter()
                    .any(|system| word.len() > system.len() && word.starts_with(system));
                if named {
                    machines.insert(word.to_owned());
                }
            }
        }
        assert_eq!(
            machines.len(),
            2,
            "{file}, {job}: one machine for each chip, not {machines:?}"
        );
        assert!(time_limit.is_some(), "{file}, {job}: no time limit");
        (machines, time_limit)
    };
    for file in ["release.yml", "packaging.yml"] {
        let yaml = without_comments(&std::fs::read_to_string(workflows.join(file)).unwrap());
        for moving in ["macos-latest", "windows-latest"] {
            assert!(
                !yaml.to_lowercase().contains(moving), // GitHub ignores the case
                "{file}: GitHub moves {moving} to another system by itself"
            );
        }
    }
    for (released, tested) in [
        ("publish-linux", "linux-build"),
        ("publish-macos", "macos-build"),
        ("publish-windows", "windows-build"),
    ] {
        assert_eq!(
            build_job("release.yml", released),
            build_job("packaging.yml", tested),
            "{released} in release.yml and {tested} in packaging.yml differ"
        );
    }
}

/// Several package tests share a job, so one that is lost on the way to it would leave the
/// run green (#688, ADR-0294). This compares the lines of `packaging.yml` that start them.
#[test]
fn packaging_yml_starts_every_package_test() {
    let packaging =
        std::fs::read_to_string(repository().join(".github/workflows/packaging.yml")).unwrap();
    for line in [
        "bash packaging/smoke-matrix.sh --self-test",
        "run: bash packaging/smoke-all-linux.sh --self-test",
        "- { arch: x86_64, runner: ubuntu-24.04 }",
        "- { arch: aarch64, runner: ubuntu-24.04-arm }",
        "run: timeout --foreground 170m bash packaging/smoke-all-linux.sh ${{ matrix.arch }}",
        r#"- { system: "Windows Server 2025", runner: windows-2025, arm: false }"#,
        r#"- { system: "Windows 11 on Arm", runner: windows-11-arm, arm: true }"#,
        r"run: ./packaging/smoke-windows.ps1 -Arch arm64 -Packages target\arm64 -Released target\last-release.msi",
        r"run: ./packaging/smoke-windows.ps1 -Arch x86_64 -Packages target\x86_64 -Released target\last-release.msi",
        r#"[ "${{ matrix.arm }}" = false ] || [ "${{ steps.arm64.outcome }}" = success ]"#,
        r#"[ "${{ steps.x86_64.outcome }}" = success ]"#,
        r#"macos="$(bash packaging/smoke-matrix.sh macos)""#,
        r#"printf 'macos=%s\n' "$macos" | tee -a "$GITHUB_OUTPUT""#,
        "macos: ${{ steps.matrix.outputs.macos }}",
        "needs: [prepare, macos-build]",
        "if: ${{ !cancelled() && needs.macos-build.result == 'success' && needs.prepare.outputs.macos != '' }}",
        "include: ${{ fromJson(needs.prepare.outputs.macos) }}",
    ] {
        assert!(
            packaging.lines().any(|found| found.trim() == line),
            "packaging.yml may not run every test: it lacks the line {line:?}"
        );
    }
}

/// The released exe must start on a Windows without the Visual C++ Redistributable
/// (#184, ADR-0074). The setting for that is in `.cargo/config.toml`. A `RUSTFLAGS`
/// variable, or moving the file, turns it off without any message.
#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn the_windows_exe_carries_its_own_c_runtime() {
    let static_runtime = cfg!(target_feature = "crt-static");
    assert!(
        static_runtime,
        "the C runtime is linked dynamically, so the exe needs VCRUNTIME140.dll"
    );
}

/// The lines of a workflow without its comments.
fn without_comments(yaml: &str) -> String {
    yaml.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(|line| [line.split(" #").next().unwrap_or(line).trim_end(), "\n"])
        .collect()
}

/// The oldest supported version of each system, its floor, is written down once, in
/// `packaging/support-floors.toml`, and copied by hand to the places that need it
/// (#135, ADR-0078). Those are the bundle metadata for macOS
/// (`LSMinimumSystemVersion`), the launch condition of the `.msi`, the Linux build
/// runner, the README and the download table in the release notes. This fails when
/// one of them differs from the file.
///
/// The file is read with a very small parser. It accepts only `key = "string"`
/// lines and comments (ADR-0082).
#[test]
fn declared_os_floors_match_the_support_floors_file() {
    let root = repository();
    // Two checks below include a line end, so they also fail if Git for Windows has
    // written the files with CRLF (`.gitattributes`, #308; how to cure that: AGENTS.md §6).
    let read = |rel: &str| {
        std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    };

    let floors_file = read("packaging/support-floors.toml");
    let floors: std::collections::BTreeMap<&str, &str> = floors_file
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line.split_once('=').unwrap_or_else(|| {
                panic!("support-floors.toml: not a `key = \"value\"` line: {line:?}")
            });
            let value = value
                .trim()
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .filter(|v| !v.contains('"'))
                .unwrap_or_else(|| {
                    panic!(
                        "support-floors.toml: `{}` must be one plain quoted string with no \
                         trailing comment (keep the file flat): {line:?}",
                        key.trim()
                    )
                });
            (key.trim(), value)
        })
        .collect();
    let floor = |key: &str| {
        *floors
            .get(key)
            .unwrap_or_else(|| panic!("support-floors.toml lacks `{key}`"))
    };

    // Each floor has the date on which its vendor ends support, a date to review
    // it, and a source. Dates are written YYYY-MM-DD, or YYYY-MM if the vendor has
    // not named a day.
    let is_iso_date = |s: &str| {
        let digits =
            |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
        match s.split('-').collect::<Vec<_>>().as_slice() {
            [year, month] => digits(year, 4) && digits(month, 2),
            [year, month, day] => digits(year, 4) && digits(month, 2) && digits(day, 2),
            _ => false,
        }
    };
    for platform in [
        "macos",
        "windows",
        "debian",
        "ubuntu",
        "fedora",
        "opensuse_leap",
    ] {
        for suffix in ["support_ends", "next_review"] {
            let key = format!("{platform}_{suffix}");
            let value = floor(&key);
            assert!(is_iso_date(value), "{key} = {value:?} is not an ISO date");
        }
        let source = floor(&format!("{platform}_source"));
        assert!(
            source.starts_with("https://"),
            "{platform}_source = {source:?} is not a URL"
        );
    }
    assert!(is_iso_date(floor("linux_glibc_next_review")));

    // packaging.yml starts the packages on the releases in these lists (#190). They
    // hold every supported release, the oldest first. So when a floor is raised,
    // the old release has to leave the list too.
    for (releases, oldest) in [
        (
            "macos_releases",
            floor("macos_min_version").trim_end_matches(".0"),
        ),
        ("debian_releases", floor("debian_min")),
        ("ubuntu_releases", floor("ubuntu_min")),
        ("fedora_releases", floor("fedora_min")),
        ("opensuse_leap_releases", floor("opensuse_leap_min")),
    ] {
        assert_eq!(
            floor(releases).split(' ').next(),
            Some(oldest),
            "`{releases}` in support-floors.toml must start with the floor"
        );
    }

    // macOS: the `.app` gets its LSMinimumSystemVersion from cargo-bundle's
    // `minimum_system_version`. That is in the `[package.metadata.bundle.osx]`
    // table of this crate's manifest, and only that table counts.
    let macos = floor("macos_min_version");
    let cargo_toml = read("crates/iced/Cargo.toml");
    let osx_table = cargo_toml
        .split_once("[package.metadata.bundle.osx]")
        .map(|(_, rest)| rest.split("\n[").next().unwrap_or(rest))
        .expect("Cargo.toml has a [package.metadata.bundle.osx] table");
    let declared = osx_table
        .lines()
        .find_map(|line| line.trim().strip_prefix("minimum_system_version"))
        .and_then(|rest| rest.trim().strip_prefix('='))
        .map(|value| value.trim().trim_matches('"'))
        .expect("[package.metadata.bundle.osx] sets minimum_system_version");
    assert_eq!(
        declared, macos,
        "Cargo.toml [package.metadata.bundle.osx] minimum_system_version must equal \
         macos_min_version in packaging/support-floors.toml"
    );

    // Windows: the launch condition of the `.msi` names the build number in one
    // place only, where it compares it, as a number, with the WINDOWSBUILD
    // property. Its message names the Windows version.
    let build = floor("windows_min_build");
    let windows = format!("Windows {}", floor("windows_min_version"));
    let wxs = read("crates/iced/wix/main.wxs");
    let gates = wxs.matches(&format!("WINDOWSBUILD >= {build}")).count()
        + wxs.matches(&format!("WINDOWSBUILD &gt;= {build}")).count();
    assert_eq!(
        gates, 1,
        "wix/main.wxs must check `WINDOWSBUILD >= {build}` (windows_min_build) exactly once"
    );
    assert!(
        wxs.contains(&windows),
        "the .msi refusal message in wix/main.wxs must name the floor {windows:?}"
    );

    // Linux: the glibc of the build runner is the oldest one that the packages work
    // with, so the two change together (ADR-0086). Both workflows have to build on the
    // oldest supported Ubuntu.
    let ubuntu = floor("ubuntu_min");
    let glibc = floor("linux_min_glibc");
    for (workflow, runners) in [
        (
            ".github/workflows/packaging.yml",
            format!(
                "          - {{ arch: x86_64, runner: ubuntu-{ubuntu} }}\n          \
                 - {{ arch: aarch64, runner: ubuntu-{ubuntu}-arm }}\n"
            ),
        ),
        (
            ".github/workflows/release.yml",
            format!("        platform: [\"ubuntu-{ubuntu}\", \"ubuntu-{ubuntu}-arm\"]\n"),
        ),
    ] {
        assert!(
            without_comments(&read(workflow)).contains(&runners),
            "{workflow} no longer builds on the ubuntu_min that the floors file names: {runners:?}"
        );
    }

    // Docs: the README names every floor. The download table at the end of the
    // release notes names the three that people need to choose a file.
    let macos_major = macos.split('.').next().unwrap_or(macos);
    let macos_named = format!("macOS {macos_major} ({})", floor("macos_min_name"));
    let readme = read("README.md");
    // The README's table of released files says which systems each file is for.
    for row in [
        format!(
            "Debian {}+ / Ubuntu {ubuntu}+ (deb), Fedora {}+ / openSUSE Leap {}+ (rpm), \
             **any distro** with glibc {glibc}+ (AppImage) |",
            floor("debian_min"),
            floor("fedora_min"),
            floor("opensuse_leap_min")
        ),
        format!("| `.dmg` | {macos_named}+ "),
        format!("| `.msi` / portable `.exe` | {windows}+ (build {build} "),
    ] {
        assert!(
            readme.contains(&row),
            "README.md's table of released files does not say {row:?}"
        );
    }
    // Its Supported OS table gives each floor with its end and its review date, as
    // they are in the file. A YYYY-MM date is written "Sep 2027" there.
    let as_written = |date: &str| match date.split('-').collect::<Vec<_>>().as_slice() {
        [year, month] => {
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let month: usize = month.parse().expect("a numeric month");
            format!("{} {year}", MONTHS[month - 1])
        }
        _ => date.to_owned(),
    };
    let table = readme
        .split_once("| Platform | Minimum | Vendor support ends | Next review |")
        .map(|(_, rest)| rest.split("\n\n").next().unwrap_or(rest))
        .expect("README.md has its Supported OS table");
    for (platform, minimum, ends, review) in [
        (
            "macOS",
            format!("{macos_named}+ "),
            "macos_support_ends",
            "macos_next_review",
        ),
        (
            "Windows",
            format!("{windows}+ (build {build}) "),
            "windows_support_ends",
            "windows_next_review",
        ),
        (
            "Debian",
            format!("Debian {}", floor("debian_min")),
            "debian_support_ends",
            "debian_next_review",
        ),
        (
            "Ubuntu",
            format!("Ubuntu {ubuntu} LTS"),
            "ubuntu_support_ends",
            "ubuntu_next_review",
        ),
        (
            "Fedora",
            format!("Fedora {}", floor("fedora_min")),
            "fedora_support_ends",
            "fedora_next_review",
        ),
        (
            "openSUSE",
            format!("Leap {}", floor("opensuse_leap_min")),
            "opensuse_leap_support_ends",
            "opensuse_leap_next_review",
        ),
        (
            "any Linux",
            format!("glibc {glibc} "),
            "ubuntu_support_ends",
            "linux_glibc_next_review",
        ),
    ] {
        let cells: Vec<&str> = table
            .lines()
            .find(|line| line.starts_with(&format!("| {platform} |")))
            .unwrap_or_else(|| panic!("README.md's Supported OS table has no {platform} row"))
            .split('|')
            .map(str::trim)
            .collect();
        assert_eq!(cells.len(), 6, "README.md's {platform} row has four cells");
        // The text after a floor says how it is enforced.
        assert!(
            cells[2].starts_with(&minimum) && (minimum.ends_with(' ') || cells[2] == minimum),
            "README.md's {platform} row gives {:?} where packaging/support-floors.toml has \
             {minimum:?}",
            cells[2]
        );
        for (cell, key) in [(cells[3], ends), (cells[4], review)] {
            let date = as_written(floor(key));
            assert!(
                cell.starts_with(&date),
                "README.md's {platform} row gives {cell:?} where packaging/support-floors.toml's \
                 `{key}` is {date:?}"
            );
        }
    }
    let downloads = read(".github/release-downloads.md");
    let glibc_named = format!("glibc {glibc} or newer");
    for needle in [&macos_named, &windows, &glibc_named] {
        assert!(
            downloads.contains(needle),
            ".github/release-downloads.md does not state the floor {needle:?}"
        );
    }
}
