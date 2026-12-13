//! Only reviewed defaults belong in a binary. Never walk the owner's artwork folders.
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = root.join("../scripts/desktop-assets.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let pins: BTreeMap<String, String> = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let mut code = String::from("pub(crate) static FILES: &[(&str, &[u8])] = &[\n");
    for (name, digest) in pins {
        let Some(relative) = name.strip_prefix("core/minui-defaults/") else { continue };
        assert!(relative.split('/').all(|s| !s.is_empty() && s != "." && s != ".." && !s.contains(['\\', ':'])));
        let file = root.join("minui-defaults").join(relative);
        println!("cargo:rerun-if-changed={}", file.display());
        let bytes = fs::read(&file).expect("Missing reviewed MinUI default");
        assert_eq!(Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(), digest, "Unreviewed MinUI default: {relative}");
        writeln!(code, "    ({relative:?}, include_bytes!({file:?})),").unwrap();
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("minui_defaults.rs");
    fs::write(out, code).unwrap();
}
