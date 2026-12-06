fn main() {
    println!("cargo:rerun-if-env-changed=NCLR_OPUS_LIB_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios")
        || std::env::var_os("CARGO_FEATURE_NATIVE_OPUS").is_some() {
        let dir = std::env::var("NCLR_OPUS_LIB_DIR").expect("build official libopus and set NCLR_OPUS_LIB_DIR");
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=opus");
    }
}
