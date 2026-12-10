//! Embeds `minui-defaults/` (the owner's default MinUI map.txt files, system and
//! menu images and any extra tools) as a list of `(relative path, bytes)` pairs.
use std::fmt::Write;
use std::path::Path;

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).expect("minui-defaults is readable").map(|entry| entry.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(root, &path, out);
        } else if path.is_file() {
            let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if relative != "README.md" {
                out.push(relative);
            }
        }
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("minui-defaults");
    println!("cargo:rerun-if-changed=minui-defaults");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    let mut code = String::from("pub(crate) static FILES: &[(&str, &[u8])] = &[\n");
    for relative in &files {
        println!("cargo:rerun-if-changed=minui-defaults/{relative}");
        let absolute = root.join(relative);
        writeln!(code, "    ({relative:?}, include_bytes!({:?})),", absolute.to_string_lossy()).unwrap();
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("minui_defaults.rs");
    std::fs::write(out, code).unwrap();
}
