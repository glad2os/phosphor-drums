//! Generates the Rust side of the tables in `plugin`, shared with the C++ wrapper.
use std::{env, fs, path::PathBuf};

/// The arguments of every `NAME(...)` line, one per line of the file.
fn table<const N: usize>(file: &str, name: &str) -> Vec<[String; N]> {
    println!("cargo:rerun-if-changed=plugin/{file}");
    let text = fs::read_to_string(format!("plugin/{file}")).unwrap();
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .map(|line| {
            let args: Vec<_> = line
                .strip_prefix(name)
                .and_then(|v| v.strip_prefix('('))
                .and_then(|v| v.strip_suffix(')'))
                .unwrap_or_else(|| panic!("bad line in {file}: {line}"))
                .split(',')
                .map(|v| v.trim().to_string())
                .collect();
            args.try_into()
                .unwrap_or_else(|_| panic!("expected {N} fields in {file}: {line}"))
        })
        .collect()
}

fn main() {
    let number = |v: &str| v.parse::<f32>().unwrap();
    let (mut params, mut fields) = (String::new(), String::new());
    for [id, _, _, min, max, _, start] in table("Parameters.def", "PM_PARAM") {
        fields += &format!("pub(crate) {id}: f32,\n");
        // The model is an enum in Rust.
        if id != "model" {
            let (min, max, start) = (number(&min), number(&max), number(&start));
            params += &format!("{id} {min:?} {max:?} {start:?};\n");
        }
    }
    let mut kits = String::new();
    for [id, hat, ride, crash] in table("Kits.def", "PM_KIT") {
        let values = [hat, ride, crash].map(|v| number(&v));
        kits += &format!("({id:?}, {values:?}),\n");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let write = |file: &str, text: String| fs::write(out.join(file), text).unwrap();
    write("params.rs", format!("params! {{\n{params}}}\n"));
    write(
        "hit.rs",
        format!(
            "#[repr(C)]\n#[derive(Clone, Copy, Default)]\npub(crate) struct Hit {{\n{fields}}}\n"
        ),
    );
    write(
        "kits.rs",
        format!("const KITS: &[(&str, [f32; 3])] = &[\n{kits}];\n"),
    );
}
