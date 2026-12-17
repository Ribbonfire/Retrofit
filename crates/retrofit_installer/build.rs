//! The setup's payload, its Windows manifest and its icon.
//!
//! `cargo xtask installer` sets `RETROFIT_PAYLOAD_DIR` to a folder holding the loader `retrofit.dll`, the core
//! `retrofit_core.dll`, `retrofit.ini`, `THIRD_PARTY_NOTICES.txt` and SM-DLL-Injector's `vcruntime140_1.dll`, and the
//! setup embeds them. A test setup made for a particular tester also embeds the signed `README-TEST-BUILD.txt` that
//! `cargo xtask tester` wrote there. Without the variable (a plain build, clippy, the tests) the payload is empty, the
//! workspace still builds, and the setup reports that it has no payload.

#[path = "build/icon_resource.rs"]
mod icon_resource;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

// Constant name, file name in the payload folder, and whether the folder must hold it. Optional files become an
// `Option`.
const FILES: [(&str, &str, bool); 6] = [
    ("DLL", "retrofit.dll", true),
    ("CORE", "retrofit_core.dll", true),
    ("INI", "retrofit.ini", true),
    ("LICENCES", "THIRD_PARTY_NOTICES.txt", true),
    ("PROXY", "vcruntime140_1.dll", false),
    ("NOTICE", "README-TEST-BUILD.txt", false),
];

fn main() {
    println!("cargo::rerun-if-env-changed=RETROFIT_PAYLOAD_DIR");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let payload = std::env::var_os("RETROFIT_PAYLOAD_DIR").map(PathBuf::from);
    let code = payload_code(payload.as_deref());
    std::fs::write(out.join("payload.rs"), code).expect("OUT_DIR is writable");

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("setup.manifest");
    println!("cargo::rerun-if-changed={}", manifest.display());
    println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
    // The manifest file carries the execution level itself.
    println!("cargo::rustc-link-arg-bins=/MANIFESTUAC:NO");
    // Static imports load from System32 only, so a DLL planted beside the setup in a Downloads folder is never loaded.
    println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    let icon = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("retrofit.ico");
    println!("cargo::rerun-if-changed={}", icon.display());
    let resources = out.join("retrofit-setup.res");
    icon_resource::write(&icon, &resources);
    println!("cargo::rustc-link-arg-bins={}", resources.display());
}

fn payload_code(folder: Option<&Path>) -> String {
    let mut code = String::new();
    for (constant, file, required) in FILES {
        let path = folder.map(|folder| folder.join(file));
        let present = path.as_ref().filter(|path| path.is_file());
        if let Some(path) = &path {
            println!("cargo::rerun-if-changed={}", path.display());
            assert!(
                present.is_some() || !required,
                "RETROFIT_PAYLOAD_DIR has no {file}: {}",
                path.display()
            );
        }
        let bytes = present.map(|path| format!("include_bytes!({:?})", path.display().to_string()));
        let _ = if !required {
            let value = bytes.map_or_else(|| "None".to_owned(), |bytes| format!("Some({bytes})"));
            writeln!(code, "pub const {constant}: Option<&[u8]> = {value};")
        } else {
            let value = bytes.unwrap_or_else(|| "&[]".to_owned());
            writeln!(code, "pub const {constant}: &[u8] = {value};")
        };
    }
    code
}
