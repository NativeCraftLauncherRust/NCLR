//! The shipped smoke-test mod (`tests/java/nclr-smoke/`): Fabric must find the jar, run
//! its entrypoint and report it in the bridge's mod list. This is the jar the release
//! hands to testers, so a failure here means the release cannot show anything.
//!
//! ```sh
//! HORIZON_SMOKE_MOD=path/to/NCLR-Java-Smoke-1.0.0.jar \
//!   cargo test -p horizon-jvm --test smoke_mod -- --ignored --nocapture
//! ```

use std::path::{Path, PathBuf};

#[test]
#[ignore = "needs HORIZON_SMOKE_MOD, the prepared game and Java 25"]
fn the_smoke_mod_loads_in_fabric() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home = horizon_jvm::find_java_home().expect("Java 25 (HORIZON_JAVA_HOME)");
    let jar = PathBuf::from(std::env::var_os("HORIZON_SMOKE_MOD").expect("HORIZON_SMOKE_MOD"));
    let work = root.join(".local/bridge");
    let dir = std::env::temp_dir().join(format!("horizon-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mods = dir.join("mods-java");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::copy(&jar, mods.join(jar.file_name().unwrap())).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    horizon_jvm::set_log_sink(Some(|line: &str| println!("[java] {line}")));
    let config = horizon_jvm::Config {
        home,
        work: work.clone(),
        jars: horizon_jvm::jars(&mods),
        class_path: Vec::new(),
        class_archive: None,
        fabric: Some(horizon_jvm::Fabric {
            game_jar: horizon_jvm::facade::game_jar(&root).unwrap(),
            libraries: horizon_jvm::facade::game_libraries(&root).unwrap(),
            add_mods: vec![horizon_jvm::libs::ensure_fabric_api(&work.join("fabric-api")).unwrap()],
            platform: true,
            mods: mods.clone(),
            game_dir: dir.clone(),
            version: "26.3".into(),
            side: horizon_jvm::Side::Client,
        }),
    };
    let bridge = horizon_jvm::start(&config)
        .unwrap_or_else(|error| panic!("Fabric did not start: {error}"));
    let loaded = bridge.mods().to_vec();
    println!("{} mods: {}", loaded.len(), loaded.join(", "));
    assert!(
        loaded.iter().any(|mod_id| mod_id.starts_with("nclr_smoke ")),
        "the smoke mod is missing from {loaded:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}
