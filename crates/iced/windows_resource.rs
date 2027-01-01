//! The resources of the Windows exe: its icon and its version details (#193), and its
//! manifest (#711).
//!
//! Explorer, the taskbar, "Open with" and Task Manager take an app's icon and name
//! from the exe file, and a file without them gets a blank icon and its file name. The
//! linker embeds them from a `.res` file, which `build.rs` writes itself. Why:
//! ADR-0178.
//!
//! The crate's tests include this file as well, so it is checked on every system.

/// Resource types and the memory flags the resource compiler gives them. The flags
/// have had no meaning since 16-bit Windows.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const MOVEABLE_DISCARDABLE: u16 = 0x1010;
const MOVEABLE_PURE_DISCARDABLE: u16 = 0x1030;
const MOVEABLE_PURE: u16 = 0x0030;

/// US English, and the UTF-16 "code page" that goes with it in a version resource.
const LANGUAGE: u16 = 0x0409;
const UTF_16: u16 = 1200;

/// A `.res` file with the images of the `.ico` file `icon` as the exe's icon, and with
/// `version` and `strings` ("ProductName" and the like) as its version details.
pub fn compile(icon: &[u8], version: [u16; 3], strings: &[(&str, &str)]) -> Vec<u8> {
    // An empty resource marks the file as a 32-bit one.
    let mut res = resource(0, 0, 0, 0, &[]);

    // An `.ico` file is a directory of 16-byte entries, each ending in the size and the
    // offset of its image. In an exe every image is a resource of its own, and the
    // directory names its number where the file has the offset.
    let word = |at: usize| u16::from_le_bytes([icon[at], icon[at + 1]]);
    let long = |at: usize| u32::from_le_bytes(icon[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!((word(0), word(2)), (0, 1), "not an .ico file");
    let mut directory = icon[..6].to_vec();
    for number in 1..=word(4) {
        let entry = 6 + 16 * (usize::from(number) - 1);
        let (size, offset) = (long(entry + 8), long(entry + 12));
        let image = &icon[offset..offset + size];
        res.extend(resource(
            RT_ICON,
            number,
            MOVEABLE_DISCARDABLE,
            LANGUAGE,
            image,
        ));
        directory.extend(&icon[entry..entry + 12]);
        directory.extend(number.to_le_bytes());
    }
    let flags = MOVEABLE_PURE_DISCARDABLE;
    res.extend(resource(RT_GROUP_ICON, 1, flags, LANGUAGE, &directory));

    let details = version_info(version, strings);
    res.extend(resource(RT_VERSION, 1, MOVEABLE_PURE, LANGUAGE, &details));
    res
}

/// The exe's manifest, to add to the `.res` file: it asks for the common controls 6, without
/// which a message box has no buttons of our own, and the exe does not even start.
pub fn manifest() -> Vec<u8> {
    const MANIFEST: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">"#,
        r#"<dependency><dependentAssembly><assemblyIdentity type="win32" "#,
        r#"name="Microsoft.Windows.Common-Controls" version="6.0.0.0" "#,
        r#"processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>"#,
        "</dependentAssembly></dependency></assembly>",
    );
    resource(RT_MANIFEST, 1, MOVEABLE_PURE, LANGUAGE, MANIFEST.as_bytes())
}

/// One resource: the sizes of its data and of this header, its type and name (numbers,
/// which `0xFFFF` announces), and the data, padded to a multiple of four.
fn resource(kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) -> Vec<u8> {
    const HEADER: u32 = 32;
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(HEADER.to_le_bytes());
    for number in [0xFFFF, kind, 0xFFFF, name] {
        out.extend(number.to_le_bytes());
    }
    out.extend(0_u32.to_le_bytes()); // data version
    out.extend(flags.to_le_bytes());
    out.extend(language.to_le_bytes());
    out.extend([0; 8]); // version and characteristics, both free to use
    out.extend(data);
    pad(&mut out);
    out
}

/// The tree a `VS_VERSIONINFO` resource consists of.
fn version_info([major, minor, patch]: [u16; 3], strings: &[(&str, &str)]) -> Vec<u8> {
    // VS_FIXEDFILEINFO: the version as numbers, of the file and then of the product.
    let version = [
        u32::from(major) << 16 | u32::from(minor),
        u32::from(patch) << 16,
    ];
    let mut fixed = Vec::new();
    for value in [0xFEEF_04BD, 0x0001_0000]
        .iter()
        .chain(&version)
        .chain(&version)
    {
        fixed.extend(value.to_le_bytes());
    }
    // Flags mask and flags (none), Windows NT, an application, no subtype, no date.
    for value in [0x3F_u32, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(value.to_le_bytes());
    }

    let strings: Vec<_> = strings
        .iter()
        .map(|(name, text)| node(name, Value::Text(text), &[]))
        .collect();
    let table = node(
        &format!("{LANGUAGE:04X}{UTF_16:04X}"),
        Value::None,
        &strings,
    );
    let translation = [LANGUAGE.to_le_bytes(), UTF_16.to_le_bytes()].concat();
    let translation = node("Translation", Value::Binary(&translation), &[]);
    node(
        "VS_VERSION_INFO",
        Value::Binary(&fixed),
        &[
            node("StringFileInfo", Value::None, &[table]),
            node("VarFileInfo", Value::None, &[translation]),
        ],
    )
}

enum Value<'a> {
    None,
    Text(&'a str),
    Binary(&'a [u8]),
}

/// One node of a version resource: its length, the length of its value (in characters
/// for a text, in bytes otherwise), whether the value is binary (0) or not (1), its key,
/// the value and the children, each starting at a multiple of four.
fn node(key: &str, value: Value, children: &[Vec<u8>]) -> Vec<u8> {
    let utf16 = |text: &str| -> Vec<u8> {
        let units = text.encode_utf16().chain([0]);
        units.flat_map(u16::to_le_bytes).collect()
    };
    let (length, is_text, bytes) = match value {
        Value::None => (0, 1, Vec::new()),
        Value::Text(text) => {
            let bytes = utf16(text);
            (bytes.len() / 2, 1, bytes)
        }
        Value::Binary(bytes) => (bytes.len(), 0, bytes.to_vec()),
    };
    let mut out = vec![0; 2]; // the length, once it is known
    out.extend((length as u16).to_le_bytes());
    out.extend(u16::to_le_bytes(is_text));
    out.extend(utf16(key));
    for part in std::iter::once(&bytes).chain(children) {
        if !part.is_empty() {
            pad(&mut out);
            out.extend(part);
        }
    }
    let length = out.len() as u16;
    out[..2].copy_from_slice(&length.to_le_bytes());
    out
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

#[cfg(test)]
mod tests {
    use super::{compile, manifest};

    #[test]
    fn the_manifest_asks_for_the_common_controls_6() {
        let res = manifest();
        // Type 24 and name 1 make it the manifest that Windows reads from an exe.
        assert_eq!((res[10], res[14]), (24, 1));
        let length = u32::from_le_bytes(res[..4].try_into().unwrap()) as usize;
        let text = std::str::from_utf8(&res[32..32 + length]).unwrap();
        assert!(text.contains(r#"name="Microsoft.Windows.Common-Controls" version="6.0.0.0""#));
        assert!(text.ends_with("</assembly>"), "{text}");
        assert_eq!(res.len() % 4, 0);
    }

    /// What `llvm-rc` writes for the same icon and version, given as a resource script:
    /// `1 ICON "t.ico"`, and a `1 VERSIONINFO` with version 1,2,3,0, file flags mask
    /// 0x3F, file OS 0x40004, file type 1, the string table "040904B0" and the
    /// translation 0x409, 1200.
    #[rustfmt::skip]
    const LLVM_RC: &[u8] = b"\
        \0\0\0\0\x20\0\0\0\xFF\xFF\0\0\xFF\xFF\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\
        \x29\0\0\0\x20\0\0\0\xFF\xFF\x03\0\xFF\xFF\x01\0\0\0\0\0\x10\x10\x09\x04\0\0\0\0\0\0\0\0\
        \0\0\0\0\0\0\0\0\0\0\0\0\x01\0\x20\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\
        \0\0\0\0\0\0\0\0\x07\0\0\0\x2A\0\0\0\x20\0\0\0\xFF\xFF\x03\0\xFF\xFF\x02\0\0\0\0\0\
        \x10\x10\x09\x04\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\0\x20\0\0\0\0\0\
        \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x09\0\0\x22\0\0\0\x20\0\0\0\
        \xFF\xFF\x0E\0\xFF\xFF\x01\0\0\0\0\0\x30\x10\x09\x04\0\0\0\0\0\0\0\0\0\0\x01\0\x02\0\x10\x10\
        \0\0\x01\0\x20\0\x29\0\0\0\x01\0\x20\x20\0\0\x01\0\x20\0\x2A\0\0\0\x02\0\0\0\x08\x01\0\0\
        \x20\0\0\0\xFF\xFF\x10\0\xFF\xFF\x01\0\0\0\0\0\x30\0\x09\x04\0\0\0\0\0\0\0\0\x08\x01\x34\0\
        \0\0V\0S\0_\0V\0E\0R\0S\0I\0O\0N\0_\0I\0N\0F\0O\0\
        \0\0\0\0\xBD\x04\xEF\xFE\0\0\x01\0\x02\0\x01\0\0\0\x03\0\x02\0\x01\0\0\0\x03\0\x3F\0\0\0\
        \0\0\0\0\x04\0\x04\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0f\0\0\0\x01\0S\0\
        t\0r\0i\0n\0g\0F\0i\0l\0e\0I\0n\0f\0o\0\0\0B\0\0\0\
        \x01\0\x30\0\x34\0\x30\0\x39\0\x30\0\x34\0B\0\x30\0\0\0\x2A\0\x05\0\x01\0P\0r\0o\0\
        d\0u\0c\0t\0N\0a\0m\0e\0\0\0\0\0E\0d\0\x20\0\xA9\0\0\0\0\0\
        D\0\0\0\x01\0V\0a\0r\0F\0i\0l\0e\0I\0n\0f\0o\0\0\0\0\0\
        \x24\0\x04\0\0\0T\0r\0a\0n\0s\0l\0a\0t\0i\0o\0n\0\0\0\0\0\
        \x09\x04\xB0\x04\
        ";

    #[test]
    fn the_file_is_what_a_resource_compiler_writes() {
        // Two images of 16x16 and 32x32 pixels, each with 1 plane and 32 bits: a
        // directory with their sizes and offsets, and the images, whose headers repeat
        // planes and bits. Neither length is a multiple of four, so both need padding.
        let mut icon = vec![0, 0, 1, 0, 2, 0];
        icon.extend([16, 16, 0, 0, 1, 0, 32, 0, 41, 0, 0, 0, 38, 0, 0, 0]);
        icon.extend([32, 32, 0, 0, 1, 0, 32, 0, 42, 0, 0, 0, 79, 0, 0, 0]);
        for (length, last) in [(41, 7), (42, 9)] {
            let mut image = vec![0; length];
            (image[12], image[14], image[length - 1]) = (1, 32, last);
            icon.extend(image);
        }
        assert_eq!(
            compile(&icon, [1, 2, 3], &[("ProductName", "Ed ©")]),
            LLVM_RC
        );
    }

    #[test]
    fn every_size_of_the_app_icon_is_embedded() {
        let icon = include_bytes!("../../icons/icon.ico");
        let images = usize::from(icon[4]);
        assert_eq!(images, 6);
        let res = compile(icon, [0, 0, 0], &[]);
        // Each header names its type after the two sizes and an 0xFFFF.
        let mut kinds = Vec::new();
        let mut at = 0;
        while at < res.len() {
            let size = u32::from_le_bytes(res[at..at + 4].try_into().unwrap()) as usize;
            kinds.push(res[at + 10]);
            at += 32 + size.next_multiple_of(4);
        }
        assert_eq!(kinds, [0, 3, 3, 3, 3, 3, 3, 14, 16]);
    }
}
