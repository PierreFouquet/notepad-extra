//! Builds the version that the About panel shows into the app (#40).
//!
//! The code reads it with `env!("NOTEPAD_EXTRA_VERSION")`. It is the version in the root
//! `Cargo.toml`, unless the environment variable `NOTEPAD_EXTRA_VERSION` is set during
//! the build. Why: ADR-0177.
//!
//! The licences of the libraries are compressed here, to be built into the program
//! (ADR-0277).
//!
//! A Windows exe built with the Microsoft toolchain, as every released one is, also
//! gets its icon, its version details (#193) and its manifest (#711) here.

use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::env;
use std::io::Write;
use std::path::PathBuf;

mod windows_resource;

fn main() {
    // This crate has the version of the root `Cargo.toml` (`version.workspace = true`).
    let version = version_override().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=NOTEPAD_EXTRA_VERSION={version}");
    // A new version in `Cargo.toml` makes cargo run this script again anyway. For the
    // environment variable it has to be told.
    println!("cargo:rerun-if-env-changed=NOTEPAD_EXTRA_VERSION");

    compress_licences();

    if env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        embed_windows_resource(&version);
    }
}

/// Put a compressed copy of the file of licences into `OUT_DIR`, where `src/licences.rs`
/// takes it from.
fn compress_licences() {
    const TEXTS: &str = "../../packaging/THIRD-PARTY-LICENSES.txt";
    println!("cargo:rerun-if-changed={TEXTS}");
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
    packed.write_all(&std::fs::read(TEXTS).unwrap()).unwrap();
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("licences.zlib");
    std::fs::write(file, packed.finish().unwrap()).unwrap();
}

/// Give the Windows exe its icon, version details and manifest. The Microsoft linker, like LLVM's
/// in its place, takes a `.res` file next to the object files.
fn embed_windows_resource(version: &str) {
    const ICON: &str = "../../icons/icon.ico";
    println!("cargo:rerun-if-changed={ICON}");
    let number = |name: &str| env::var(name).unwrap().parse().unwrap();
    let mut resource = windows_resource::compile(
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
    resource.extend(windows_resource::manifest());
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("notepad-extra.res");
    std::fs::write(&file, resource).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

/// The version from the environment, for somebody who builds a package and wants to
/// show another one. An empty value does not count.
fn version_override() -> Option<String> {
    env::var("NOTEPAD_EXTRA_VERSION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}
