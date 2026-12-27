import sys
from pathlib import Path
import shutil


def install(client, modern):
    def change(name, old, new):
        path = client / name
        text = path.read_text(encoding="utf8")
        if text.count(new) == 1 and (old in new or old not in text):
            return
        if text.count(old) != 1:
            print(f"SKIP environment anchor in {name}: found {text.count(old)}: {old[:100]}", file=sys.stderr)
            return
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
        # Resolve the instance directory before discovery, never from a delayed
        # configuration packet. Store::open remains available to older callers.
        change("chunk_store.rs", "        let version = version_dir(root);", """        Self::open_at(version_dir(root), address, world, cap)
    }

    pub(crate) fn open_at(version: PathBuf, address: &str, world: u64, cap: u64) -> Self {""")
        refs = client / "chunk_ref_net.rs"
        code = refs.read_text(encoding="utf8")
        if "fn connect_at(" not in code:
            if code.count("pub fn connect(address: &str)") != 1 or code.count("pub fn answer(") != 1:
                raise ValueError("review chunk cache session")
            code = code.replace("struct State {", """struct State {
    session: Option<(u64, i32)>,
    version: Option<std::path::PathBuf>,""")
            start = code.index("pub fn connect(")
            end = code.index("/// A configuration starts", start)
            code = code[:start] + """pub fn connect(address: &str) {
    let session = crate::hunger::baseline_rules::network_session();
    connect_at(address, session, chunk_store::root());
}

pub(crate) fn connect_at(address: &str, session: (u64, i32), root: Option<std::path::PathBuf>) {
    STATE.set(State {
        session: Some(session),
        version: root.map(|dir| dir.join(format!("v1-{}", session.1))),
        address: address.to_owned(),
        ..State::default()
    });
}

pub(crate) fn current() -> bool {
    STATE.with_borrow(|s| s.session == Some(crate::hunger::baseline_rules::network_session()))
}

""" + code[end:]
            start = code.index("    Ok(world.zip(")
            end = code.index("/// What becomes", start)
            code = code[:start] + """    if !current() {
        close();
        return Err("engine changed during chunk cache negotiation".into());
    }
    Ok(STATE.with_borrow_mut(|s| {
        s.tag = None;
        s.store = None;
        let store = Store::open_at(s.version.clone()?, &s.address, world?, chunk_store::CAP);
        let held = store.held(chunk_ref::MAX_HELD);
        s.store = Some(store);
        Some(cfg::Serverbound::CustomPayload(cfg::CustomPayload {
            channel: chunk_ref::CHANNEL.into(),
            data: chunk_ref::answer(&held),
        }))
    }))
}

""" + code[end:]
            refs.write_bytes(code.encode())
        # Capture on the submitting thread. The worker may not start until
        # after the launcher has moved the process to another instance.
        net = client / "net.rs"
        code = net.read_text(encoding="utf8")
        original = "    crate::chunk_ref_net::connect(address);\n"
        if original in code:
            if code.count(original) != 1:
                raise ValueError("review network connection registration")
            net.write_bytes(code.replace(original, "").encode())
        spawn = '        let thread = horizon_guest_stack::spawn("horizon-net".into(), move || {'
        change("net.rs", spawn, """        let session = crate::hunger::baseline_rules::network_session();
        let cache_root = crate::chunk_store::root();
""" + spawn)
        call = "                run(\n                    local,"
        change("net.rs", call, """                crate::chunk_ref_net::connect_at(&address_owned, session, cache_root);
                if !crate::chunk_ref_net::current() { return Err(aborted(&lang)); }
""" + call)
        for marker in ("        let mut guess = None;", "    // ConnectScreen's connect thread hands the open connection to",
                       "    status(send, &tr(lang, \"connect.joining\"));"):
            pad = marker[:len(marker) - len(marker.lstrip())]
            change("net.rs", marker, pad + "if !crate::chunk_ref_net::current() { return Err(aborted(lang)); }\n" + marker)
        change("chunk_ref_net.rs", "pub(crate) fn current() -> bool {", """// Main-thread reloads have no connection binding. An old network
// worker must never acquire the new game's registry generation.
pub(crate) fn registry_session() -> Option<(u64, i32)> {
    let active = crate::hunger::baseline_rules::network_session();
    STATE.with_borrow(|s| s.session.is_none_or(|bound| bound == active).then_some(active))
}

pub(crate) fn current() -> bool {""")
        # Recheck after blocking reads, before consuming buffered play packets,
        # and after draining callbacks before a protocol phase change.
        for marker in ("        let (id, payload) = c.recv().map_err(e)?;",
                       "            let read = reader.recv();",
                       "        let mut already_answered = false;",
                       "        let (id, payload) = reader.recv().map_err(|e| connection_lost(e, lang))?;",
                       "                payloads.wait_main();\n                payloads.begin_configuration();",
                       "    let mut registries = Dynamic::default();\n    let mut content_verified = false;",
                       "                crate::datapack_net::finish_transfer().map_err(Reason::plain)?;",
                       "        // A reference becomes its chunk here, before anything records or applies it."):
            pad = marker[:len(marker) - len(marker.lstrip())]
            check = pad + "if crate::chunk_ref_net::registry_session().is_none() { return Err(aborted(lang)); }"
            if "recv()" in marker:
                replacement = marker + "\n" + check
            elif "wait_main" in marker:
                replacement = marker.replace("\n", "\n" + check + "\n")
            else:
                replacement = check + "\n" + marker
            change("net.rs", marker, replacement)
        registry = "datapack_net.rs"
        change(registry, "type Held = Mutex<Option<Arc<mod_api::DatapackRegistrySet>>>;",
               "type Held = Mutex<Option<((u64, i32), Arc<mod_api::DatapackRegistrySet>)>>;")
        change(registry, "    slot.lock().unwrap_or_else(|e| e.into_inner()).clone()", """    let value = slot.lock().unwrap_or_else(|e| e.into_inner());
    let session = crate::chunk_ref_net::registry_session()?;
    value.as_ref().filter(|(owner, _)| *owner == session).map(|(_, set)| set.clone())""")
        change(registry, "    *slot.lock().unwrap_or_else(|e| e.into_inner()) = set;", """    let mut value = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(session) = crate::chunk_ref_net::registry_session() {
        *value = set.map(|set| (session, set));
    }""")
        change(registry, "    let declarations = mod_api::__private::datapack_registry_declarations();\n    let received = receive(",
               """    let session = crate::chunk_ref_net::registry_session().ok_or("stale registry connection")?;
    accept_for(session, bytes)
}

fn accept_for(session: (u64, i32), bytes: &[u8]) -> Result<(), String> {
    let declarations = mod_api::__private::datapack_registry_declarations();
    let received = receive(""")
        change(registry, "    put(&RECEIVED, Some(Arc::new(received)));", """    let mut value = RECEIVED.lock().unwrap_or_else(|e| e.into_inner());
    if crate::chunk_ref_net::registry_session() != Some(session) {
        return Err("engine changed during registry decode".into());
    }
    *value = Some((session, Arc::new(received)));""")
        maps = "data_maps_net.rs"
        change(maps, "type Held = Mutex<Option<Arc<Publication>>>;",
               "type Held = Mutex<Option<((u64, i32), Arc<Publication>)>>;")
        change(maps, "    *SERVED.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;", """    let mut value = SERVED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(session) = crate::chunk_ref_net::registry_session() {
        *value = snapshot.map(|snapshot| (session, snapshot));
    }""")
        change(maps, "    SERVED.lock().unwrap_or_else(|e| e.into_inner()).clone()", """    let value = SERVED.lock().unwrap_or_else(|e| e.into_inner());
    let session = crate::chunk_ref_net::registry_session()?;
    value.as_ref().filter(|(owner, _)| *owner == session).map(|(_, snapshot)| snapshot.clone())""")
        transport = "datapack_transport.rs"
        change(transport, "static ASSEMBLY: Mutex<Assembly> = Mutex::new(Assembly { pending: None });",
               """static ASSEMBLY: Mutex<Assembly> = Mutex::new(Assembly { pending: None, owner: None });""")
        change(transport, "struct Assembly {", "struct Assembly {\n    owner: Option<(u64, i32)>,")
        path = client / transport
        text = path.read_text(encoding="utf8")
        if "fn scoped_assembly(" not in text:
            start = text.index("pub fn clear_transfer()")
            end = text.index("#[cfg(test)]", start)
            path.write_bytes((text[:start] + """fn scoped_assembly() -> Result<std::sync::MutexGuard<'static, Assembly>, String> {
    let mut state = ASSEMBLY.lock().unwrap_or_else(|e| e.into_inner());
    let session = crate::chunk_ref_net::registry_session().ok_or("stale registry fragment")?;
    if state.owner != Some(session) {
        state.pending = None;
        state.owner = Some(session);
    }
    Ok(state)
}

pub fn clear_transfer() {
    if let Ok(mut state) = scoped_assembly() { state.pending = None; }
}
pub fn finish_transfer() -> Result<(), String> {
    if scoped_assembly()?.pending.is_some() {
        Err("Incomplete datapack registry snapshot at the end of configuration.".into())
    } else {
        Ok(())
    }
}
pub fn accept_chunk(packet: &[u8]) -> Result<(), String> {
    let mut state = scoped_assembly()?;
    let session = state.owner.unwrap();
    let complete = state.push(packet)?;
    drop(state);
    if let Some(bytes) = complete {
        accept_for(session, &bytes)?;
    }
    Ok(())
}

""" + text[end:]).encode())
        shutil.copyfile(Path(__file__).parent / "shared-core/peer_protocol.rs", client / "lan/peer_protocol.rs")
        rules = "crate::hunger::baseline_rules::"
        active = rules + "network_session().1"
        name = rules + "game_identity().1"
        change("net.rs", """    hzr_p2p::Version { wire: 1, protocol: PROTOCOL_VERSION,
        game: horizon_protocol::GAME_VERSION.to_owned(), required }""",
               """    let (protocol, game) = crate::hunger::baseline_rules::game_identity();
    hzr_p2p::Version { wire: 1, protocol, game: game.to_owned(), required }""")
        change("net.rs", "if local.is_some() || address.starts_with(FRIEND) {\n        PROTOCOL_VERSION",
               "if local.is_some() {\n        PROTOCOL_VERSION\n    } else if address.starts_with(FRIEND) {\n        " + active)
        change("net.rs", "protocol: PROTOCOL_VERSION,\n            host: format!(\"{host}{query}\"),",
               "protocol: " + active + ",\n            host: format!(\"{host}{query}\"),")
        change("lan/mod.rs", "pub mod abilities;", "mod peer_protocol;\npub mod abilities;")
        change("lan/mod.rs", "self.status_json_for(PROTOCOL_VERSION)", f"self.status_json_for({active})")
        change("lan/mod.rs", "Json::String(GAME_VERSION.to_owned())", f"Json::String({name}.to_owned())")
        change("lan/mod.rs", "    GAME_VERSION, PROTOCOL_VERSION, crypto::uuid_string,",
               "    crypto::uuid_string,")
        change("lan/conn.rs", "use horizon_protocol::{\n    PROTOCOL_VERSION,\n    connection::{ConnWriter,",
               "#[cfg(test)]\nuse horizon_protocol::PROTOCOL_VERSION;\nuse horizon_protocol::{\n    connection::{ConnWriter,")
        change("lan/conn.rs", """    use horizon_protocol::adapter::ServerVersion;
    let version = ServerVersion::from_protocol(protocol)?;
    (shared.config.accept_older_clients
        && version.at_most(ServerVersion::V26_4)
        && !version.at_most(ServerVersion::V1_20_3))
    .then_some(version)""",
               f"    super::peer_protocol::client_adapter({active}, protocol, shared.config.accept_older_clients)")
        change("lan/conn.rs", "else if intention.protocol != PROTOCOL_VERSION {",
               f"else if !super::peer_protocol::native_connection({active}, intention.protocol, c.is_memory()) {{")
        change("lan/conn.rs", "                    horizon_protocol::GAME_VERSION\n",
               f"                    {name}\n")
        change("lan/conn.rs", """                let shown = match older_client(shared, protocol) {
                    Some(_) => protocol,
                    None => PROTOCOL_VERSION,
                };""",
               f"                let shown = super::peer_protocol::shown({active}, protocol, shared.config.accept_older_clients);")


        variants = "mobs/pack_variants.rs"
        change(variants, "the rest of the process, so a name maps to the same index whichever world added",
               "the active engine session, so a name keeps its index across worlds that added")
        # Keep legacy static string references valid without consuming another
        # leaked copy each time a world is re-opened. Do not share texture quota.
        change(variants, "static ADDED: RwLock<BTreeMap<&'static str, Vec<&'static str>>> = RwLock::new(BTreeMap::new());",
               """static ADDED: RwLock<BTreeMap<&'static str, OwnedVariant<Vec<&'static str>>>> =
    RwLock::new(BTreeMap::new());

fn variant_id(name: &str) -> Option<&'static str> {
    use std::collections::BTreeSet;
    static IDS: RwLock<BTreeSet<&'static str>> = RwLock::new(BTreeSet::new());
    let mut pool = IDS.write().unwrap_or_else(PoisonError::into_inner);
    if let Some(existing) = pool.get(name) { return Some(*existing); }
    if pool.len() >= MAX_INTERNED || name.len() > 32767 { return None; }
    let id: &'static str = Box::leak(name.to_owned().into_boxed_str());
    pool.insert(id);
    Some(id)
}""")
        change(variants, "added.get(registry)?.iter()", "visible(added.get(registry)?)?.iter()")
        change(variants, "added.get(registry)?.get(index)", "visible(added.get(registry)?)?.get(index)")
        change(variants, "    let names = added.entry(registry).or_default();", """    let owner = crate::chunk_ref_net::registry_session()?;
    let (previous, names) = added.entry(registry).or_insert_with(|| (owner, Vec::new()));
    if *previous != owner {
        names.clear();
        *previous = owner;
    }""")
        change(variants, "names.push(Box::leak(name.to_owned().into_boxed_str()));",
               "names.push(variant_id(name)?);")
        change(variants, "static SOUND_REGISTRIES: RwLock<BTreeMap<&'static str, SoundRegistry>> =",
               """type OwnedVariant<T> = ((u64, i32), T);

fn visible<T>(entry: &OwnedVariant<T>) -> Option<&T> {
    (crate::chunk_ref_net::registry_session()? == entry.0).then_some(&entry.1)
}

static SOUND_REGISTRIES: RwLock<BTreeMap<&'static str, OwnedVariant<SoundRegistry>>> =""")
        change(variants, "static WORLD_NAMES: RwLock<BTreeMap<&'static str, HashSet<String>>>",
               "static WORLD_NAMES: RwLock<BTreeMap<&'static str, OwnedVariant<HashSet<String>>>>")
        change(variants, "static LOOKS: RwLock<BTreeMap<&'static str, HashMap<String, VariantLook>>>",
               "static LOOKS: RwLock<BTreeMap<&'static str, OwnedVariant<HashMap<String, VariantLook>>>>")
        for value in ("sounds", "names", "looks"):
            change(variants, f"    all.insert(registry, {value});",
                   f"    let Some(owner) = crate::chunk_ref_net::registry_session() else {{ return }};\n    all.insert(registry, (owner, {value}));")
        for old, new in [
            ("all.get(registry)?\n        .sets", "visible(all.get(registry)?)?\n        .sets"),
            ("all.get(registry).map(|r| r.names.clone())", "all.get(registry).and_then(visible).map(|r| r.names.clone())"),
            ("all.get(registry)\n        .is_none_or", "all.get(registry).and_then(visible)\n        .is_none_or"),
            ("all.get(registry)?.get(short(name)).copied()", "visible(all.get(registry)?)?.get(short(name)).copied()"),
        ]:
            change(variants, old, new)
        change(variants, """    LOOKS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    changed();""", """    let Some(owner) = crate::chunk_ref_net::registry_session() else { return };
    let mut replacement = BTreeMap::new();""")
        change(variants, "        install_looks(dir, looks);\n    }", """        replacement.insert(dir, (owner, looks));
    }
    // Publish one complete registry snapshot, including an empty replacement.
    let mut all = LOOKS.write().unwrap_or_else(PoisonError::into_inner);
    if crate::chunk_ref_net::registry_session() != Some(owner) { return; }
    *all = replacement;
    changed();""")
        finalize = "mobs/finalize.rs"
        change(finalize, "type Cache = (u64, Vec<(Species, u8, Option<VariantLook>)>);",
               "type Cache = (((u64, i32), u64), Vec<(Species, u8, Option<VariantLook>)>);")
        change(finalize, "RefCell<Cache> = const { std::cell::RefCell::new((u64::MAX, Vec::new()))",
               "RefCell<Cache> = const { std::cell::RefCell::new((((0, 0), u64::MAX), Vec::new()))")
        change(finalize, "let generation = super::pack_variants::generation();",
               "let generation = (crate::chunk_ref_net::registry_session()?, super::pack_variants::generation());")
