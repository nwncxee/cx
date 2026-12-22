//! Writes the embedded shader table (`cx_core::alloy::shader::texts`): every `managed/Alloy/Shaders/*.glsl`, sorted by
//! file name, joined into one text with the place of each. Line endings are normalised to LF here, so a CRLF checkout
//! gives every stage the text, and the SPIR-V cache key, an LF one does. Verus reads the crate without Cargo and so
//! without this script; the table is empty there.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs};

fn main() {
    let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo")).join("../../managed/Alloy/Shaders");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|f| f.expect("a readable folder entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "glsl"))
        .map(|p| (p.file_name().and_then(|n| n.to_str()).expect("an ASCII shader name").to_owned(), p))
        .collect();
    files.sort();
    let (mut joined, mut table) = (String::new(), String::from("pub(super) const PLACES: &[(&str, usize, usize)] = &[\n"));
    for (name, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let raw = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw).replace("\r\n", "\n");
        let at = joined.len();
        joined.push_str(&text);
        writeln!(table, "    ({name:?}, {at}, {}),", joined.len()).expect("a String takes every write");
    }
    table.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo"));
    fs::write(out.join("shader_texts.glsl"), joined).expect("OUT_DIR is writable");
    fs::write(out.join("shader_places.rs"), table).expect("OUT_DIR is writable");
}
