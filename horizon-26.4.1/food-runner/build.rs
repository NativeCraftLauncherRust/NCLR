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
    if env::var_os("CARGO_FEATURE_WIRE").is_some() {
        // WinLibs MCF builds need the GCC emulated TLS runtime after libgcc_eh.
        if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu")
            && let Ok(gcc) = std::process::Command::new("x86_64-w64-mingw32-gcc").arg("-v").output()
            && String::from_utf8_lossy(&gcc.stderr).contains("Thread model: mcf")
        {
            println!("cargo:rustc-link-arg=-lmcfgthread");
        }
        let store = source.parent().unwrap().join("../../horizon-client/src/chunk_store.rs").canonicalize().unwrap();
        println!("cargo:rerun-if-changed={}", store.display());
        let refs = store.with_file_name("chunk_ref_net.rs");
        println!("cargo:rerun-if-changed={}", refs.display());
        println!("cargo:rerun-if-env-changed=NCLR_RENDER_PACING");
        let pacing = env::var_os("NCLR_RENDER_PACING").map(PathBuf::from).unwrap_or_else(||
            store.parent().unwrap().join("../../horizon-client-render/src/gfx/frame_gen/nclr_shared_render_pacing.rs")
        ).canonicalize().unwrap();
        println!("cargo:rerun-if-changed={}", pacing.display());
        let variants = store.with_file_name("mobs").join("pack_variants.rs");
        let data = store.parent().unwrap().join("../../horizon-client-render/src/datapack.rs");
        println!("cargo:rerun-if-changed={}", variants.display());
        println!("cargo:rerun-if-changed={}", data.display());
        let raw = fs::read_to_string(data).unwrap();
        let start = raw.find("pub const MOB_VARIANT_KINDS:").unwrap();
        let kinds = &raw[start..start + raw[start..].find("];").unwrap()+2];
        fs::write(output_path("store.rs"), format!(
            "#[path = {store:?}] mod chunk_store; #[allow(dead_code)] #[path = {refs:?}] mod chunk_ref_net;
             #[allow(dead_code)] mod graphics {{
                #[derive(Default, Clone, Copy, PartialEq)]
                pub enum FrameGeneration {{ #[default] Off, Fsr31, Balanced, Performance, Auto }}
             }}
             #[allow(dead_code)] #[path = {pacing:?}] mod renderer_pacing;
             mod datapack {{ {kinds} }}
             #[allow(dead_code, unused_imports)] #[path = {variants:?}] mod pack_variants;"
        )).unwrap();
    }
    let network = PathBuf::from(file!()).parent().unwrap().join("../../port/hzr-legacy/client/mod.rs");
    println!("cargo:rerun-if-changed={}", network.display());
    let raw = fs::read_to_string(network).unwrap();
    let start = raw.find("use std::{").unwrap();
    let end = raw.find("pub(crate) fn resolve(").unwrap();
    fs::write(output_path("network.rs"), &raw[start..end]).unwrap();
}

fn output_path(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(name)
}
