from pathlib import Path
import shutil


def install(client, modern):
    def change(name, old, new):
        path = client / name
        text = path.read_text(encoding="utf8")
        if text.count(new) == 1 and (old in new or old not in text):
            return
        if text.count(old) != 1:
            raise ValueError(f"review environment in {name}: {old}")
        path.write_bytes(text.replace(old, new).encode())

    shutil.copyfile(Path(__file__).parent / "shared-core/launch_environment.rs",
                    client / "entry/launch_environment.rs")
    env = "entry/runtime_environment.rs"
    change(env, """use std::sync::OnceLock;

static ENVIRONMENT: OnceLock<RuntimeEnvironment> = OnceLock::new();""", """use crate::hunger::baseline_rules;
#[path = "launch_environment.rs"]
mod launch_environment;
use launch_environment::Environments;

static ENVIRONMENT: Environments<RuntimeEnvironment> = Environments::new();""")
    change(env, "fn snapshot(launch: &LaunchArguments, enabled: Option<&str>) -> RuntimeEnvironment {",
           """#[cfg(test)]
fn snapshot(launch: &LaunchArguments, enabled: Option<&str>) -> RuntimeEnvironment {
    snapshot_for(launch, enabled, baseline_rules::game_identity().1)
}

fn snapshot_for(launch: &LaunchArguments, enabled: Option<&str>, name: &str) -> RuntimeEnvironment {""")
    change(env, "horizon_core::VANILLA_VERSION.to_owned(),", "name.to_owned(),")
    change(env, """    ENVIRONMENT
        .set(snapshot(
            launch,
            std::env::var("HORIZON_GAME_TESTS").ok().as_deref(),
        ))
        .expect("process runtime environment captured once");""", """    let (protocol, name) = baseline_rules::game_identity();
    let info = snapshot_for(launch, std::env::var("HORIZON_GAME_TESTS").ok().as_deref(), name);
    ENVIRONMENT.capture(
        protocol,
        info.dist() == Dist::DedicatedServer,
        info.game_tests_enabled(),
        info,
    );""")
    change(env, """    ENVIRONMENT
        .get()
        .expect("process runtime environment captured before registration")""", "    ENVIRONMENT.get()")
    hooks = "game/native_hooks/runtime_environment.rs"
    change(hooks, "use super::Game;", "use super::Game;\nuse crate::hunger::baseline_rules;")
    data = "horizon_world::WORLD_DATA_VERSION" if modern else "horizon_core::version::DATA_VERSION"
    change(hooks, data, f"baseline_rules::save_target({data})")
    change(hooks, "        horizon_core::version::PROTOCOL_VERSION\n", "        baseline_rules::network_session().1\n")
    change(hooks, """    (protocol == horizon_core::version::PROTOCOL_VERSION)
        .then_some(horizon_core::version::VANILLA_VERSION)""", "    baseline_rules::protocol_name(protocol)")
    if modern:
        change("chunk_store.rs", 'format!("v1-{}", horizon_protocol::PROTOCOL_VERSION)',
               'format!("v1-{}", crate::hunger::baseline_rules::network_session().1)')
        change("multiplayer.rs", "let joinable = protocol == i64::from(horizon_protocol::PROTOCOL_VERSION)",
               "let joinable = protocol == i64::from(crate::hunger::baseline_rules::network_session().1)")
        change("chunk_store.rs", "Arc, LazyLock, Mutex, OnceLock,", "Arc, LazyLock, Mutex,")
        change("chunk_store.rs", "a cache of another version is deleted.", "sibling versions remain available.")
        change("chunk_store.rs", """                    if let Some(root) = version.parent() {
                        drop_other_versions(root, version);
                    }
                    prune(version, *cap);""", """                    // Only evict entries belonging to this store.
                    prune(version, *cap);""")
        cache = client / "chunk_store.rs"
        source = cache.read_text(encoding="utf8")
        if "pub fn root() -> Option<PathBuf>" not in source:
            start = source.index("fn drop_other_versions(")
            end = source.index("\n#[cfg(test)]", start)
            source = source[:start] + """/// Resolve the launch directory anew for each connection.
pub fn root() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|d| {
        #[cfg(test)]
        return d.join(format!("chunk-cache-{}", std::process::id()));
        #[cfg(not(test))]
        d.join("chunk-cache")
    })
}
""" + source[end:]
            cache.write_bytes(source.encode())
        change("chunk_ref_net.rs", "Store::open(root, &s.address", "Store::open(&root, &s.address")
