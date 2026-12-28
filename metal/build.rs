//! Generates the Rust side of plugin/Parameters.def, shared with the C++ wrapper.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=plugin/Parameters.def");
    let text = fs::read_to_string("plugin/Parameters.def").unwrap();
    let (mut params, mut fields) = (String::new(), String::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let args: Vec<_> = line
            .strip_prefix("PM_PARAM(")
            .and_then(|v| v.strip_suffix(')'))
            .unwrap_or_else(|| panic!("bad line in Parameters.def: {line}"))
            .split(',')
            .map(str::trim)
            .collect();
        let [id, _, _, min, max, _, start] = args[..] else {
            panic!("expected 7 fields in Parameters.def: {line}");
        };
        fields += &format!("pub(crate) {id}: f32,\n");
        // The model is an enum in Rust.
        if id != "model" {
            let number = |v: &str| v.parse::<f32>().unwrap();
            let (min, max, start) = (number(min), number(max), number(start));
            params += &format!("{id} {min:?} {max:?} {start:?};\n");
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("params.rs"), format!("params! {{\n{params}}}\n")).unwrap();
    fs::write(
        out.join("hit.rs"),
        format!(
            "#[repr(C)]\n#[derive(Clone, Copy, Default)]\npub(crate) struct Hit {{\n{fields}}}\n"
        ),
    )
    .unwrap();
}
