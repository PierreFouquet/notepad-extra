//! Bake the version string the About panel shows (#40) in at build time.
//!
//! Notepad Extra is **fully offline** — it must never touch the network at
//! runtime — so the version is compiled in and exposed as `NOTEPAD_EXTRA_VERSION`
//! for `env!` to read. It is the workspace `[workspace.package]` version, the
//! single source of truth every crate inherits via `version.workspace = true`:
//! whatever number sits in the root `Cargo.toml` is exactly what a build reports
//! — yours, a tester's, or a release — before anything is tagged or shipped.
//!
//! An explicit `NOTEPAD_EXTRA_VERSION` env var still wins when set, so a
//! reproducible packaging build can pin the string without editing the manifest.
//! No git, no network, no TOML parsing — nothing to vendor for the source-built
//! packaging story (#17).
//!
//! A Windows exe built with the Microsoft toolchain, as every released one is, also
//! gets its icon and its version details here (#193).

use std::env;
use std::path::PathBuf;

mod windows_resource;

fn main() {
    // `CARGO_PKG_VERSION` is this crate's version, and the crate sets
    // `version.workspace = true`, so it *is* the root `[workspace.package]` value.
    let version = version_override().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=NOTEPAD_EXTRA_VERSION={version}");
    // A version bump recompiles this crate (and this script), so `CARGO_PKG_VERSION`
    // stays current on its own; this only covers the override changing.
    println!("cargo:rerun-if-env-changed=NOTEPAD_EXTRA_VERSION");

    if env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        embed_windows_resource(&version);
    }
}

/// Give the Windows exe its icon and version details. The Microsoft linker, like LLVM's
/// in its place, takes a `.res` file next to the object files.
fn embed_windows_resource(version: &str) {
    const ICON: &str = "../../icons/icon.ico";
    println!("cargo:rerun-if-changed={ICON}");
    let number = |name: &str| env::var(name).unwrap().parse().unwrap();
    let resource = windows_resource::compile(
        &std::fs::read(ICON).unwrap(),
        [
            number("CARGO_PKG_VERSION_MAJOR"),
            number("CARGO_PKG_VERSION_MINOR"),
            number("CARGO_PKG_VERSION_PATCH"),
        ],
        &[
            ("CompanyName", env!("CARGO_PKG_AUTHORS")),
            // The name that Task Manager and "Open with" show.
            ("FileDescription", "Notepad Extra"),
            ("FileVersion", version),
            ("InternalName", "notepad-extra"),
            (
                "LegalCopyright",
                "Copyright © Pierre Fouquet. GNU GPL v3 or later.",
            ),
            ("OriginalFilename", "notepad-extra.exe"),
            ("ProductName", "Notepad Extra"),
            ("ProductVersion", version),
        ],
    );
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("notepad-extra.res");
    std::fs::write(&file, resource).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

/// An explicit override from the environment (empty / whitespace ignored). Lets a
/// packaging or CI build pin the exact string without touching the manifest.
fn version_override() -> Option<String> {
    env::var("NOTEPAD_EXTRA_VERSION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}
