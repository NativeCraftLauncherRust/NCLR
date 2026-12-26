// Compile the binary codec from a prepared Horizon tree without its unrelated SNBT parser.
use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-env-changed=HORIZON_DIR");
    let source = PathBuf::from(env::var_os("HORIZON_DIR").unwrap_or_else(|| "../../../horizon".into()))
        .join("crates/horizon-core/src/nbt.rs");
    println!("cargo:rerun-if-changed={}",source.display());
    let raw = fs::read_to_string(&source).unwrap_or_else(|e| panic!("Set HORIZON_DIR to a prepared Horizon tree: {e}"));
    let (binary, _) = raw.split_once("#[path = \"nbt_diag.rs\"]").expect("review changed NBT module");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("binary_nbt.rs");
    let quota = raw.lines().find(|l| l.starts_with("pub const NETWORK_NBT_QUOTA:")).unwrap();
    fs::write(output, format!("{}\n{quota}\n", binary.replace("//!", "//"))).unwrap();
}
