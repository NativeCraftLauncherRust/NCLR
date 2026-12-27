"""Run the Pulley pack suite with the prepared modern Horizon network stack."""
import json, os, subprocess, sys, tempfile
from pathlib import Path

if len(sys.argv) != 3 or not Path(sys.argv[2]).is_dir():
    raise SystemExit("usage: test-wire.py food_guest.wasm food-fixtures")
here = Path(__file__).resolve().parent / "food-runner"
horizon = Path(os.environ["HORIZON_DIR"]).resolve()
protocol = horizon / "crates/horizon-protocol"
assert 'version 779)' in (protocol / "Cargo.toml").read_text()
manifest = (here / "Cargo.toml").read_text().replace(
    'path = "main.rs"', 'path = ' + json.dumps((here/"main.rs").as_posix())
).replace('[package]', '[package]\nbuild = ' + json.dumps((here/"build.rs").as_posix()))
manifest += '\n[features]\ndefault = ["wire"]\nwire = []\n[dependencies.horizon-protocol]\npath = ' + json.dumps(protocol.as_posix()) + '\n'
manifest += '\n[patch.crates-io.libmimalloc-sys]\npath = ' + json.dumps((horizon/"third_party/libmimalloc-sys").as_posix()) + '\n'
for crate in ["horizon-core", "horizon-world"]:
    manifest += f'\n[dependencies.{crate}]\npath = ' + json.dumps((horizon/"crates"/crate).as_posix()) + '\n'
manifest += '\n[dependencies.xxhash-rust]\nversion="0.8"\nfeatures=["xxh3"]\n[dependencies.flate2]\nversion="1"\n[dependencies.log]\nversion="0.4"\n'
with tempfile.TemporaryDirectory(dir=horizon.parent) as temp:
    root = Path(temp)
    # Generate the same renderer used by the installer, even with an older prepared tree.
    import runpy, hashlib
    shared = here.parent/"shared-core"
    adapter = runpy.run_path(str(here.parent/"install-shared-core.py"))["render_adapter"]
    body = adapter((shared/"render_pacing.rs").read_text("utf8").encode())
    entry = next(row for row in json.loads((shared/"manifest.json").read_text()) if row["area"] == "render_pacing")
    assert hashlib.sha256(body).hexdigest() == entry["content_sha256"]
    (root/"render.rs").write_bytes(body)
    os.environ["NCLR_RENDER_PACING"] = str(root/"render.rs")
    save = (horizon/"crates/horizon-client/src/save.rs").read_text(encoding="utf8")
    start = save.index("        let mut root = match try_read_dat(&path)", save.index("    fn build_level_files("))
    end = save.index("        if is_native_guard(&root)", start)
    guard = root / "level_read.rs"
    guard.write_text("{\n" + save[start:end] + "Ok(root)\n}", encoding="utf8")
    os.environ["NCLR_LEVEL_READ"] = str(guard)
    ack = root / "batch_ack.rs"
    os.environ["NCLR_BATCH_ACK"] = str(ack)
    if os.environ.get("NCLR_TEST_BATCH"):
        hub = (horizon/"crates/horizon-client/src/lan/hub.rs").read_text(encoding="utf8")
        branch = hub.split("S::ChunkBatchReceived(p) => {", 1)[1].split("S::Pong(p)", 1)[0]
        body = branch.split("self.guests.update(i, |g| {", 1)[1].rsplit("});", 1)[0]
        assert "baseline_rules::batch_ack(" in body
        constants = [line for line in hub.splitlines() if line.startswith("const ") and
                     line.split()[1].rstrip(":") in {"MEMORY_CHUNKS_PER_TICK", "MAX_CHUNKS_PER_TICK",
                         "HORIZON_MAX_CHUNKS_PER_TICK", "CHUNK_INITIAL_PER_TICK",
                         "CHUNK_THROTTLE_BATCH", "CHUNK_MAX_RATE_GROWTH"}]
        fixture = (here/"batch_ack.rs").read_text(encoding="utf8")
        ack.write_text(fixture.replace("// CONSTANTS", "\n".join(constants))
                       .replace("// ACK_BODY", body), encoding="utf8")
    else:
        ack.write_text("pub fn check(_: i32) {}", encoding="utf8")
    disable_core = os.environ.get("NCLR_DISABLE_KNOWN_CORE") == "1"
    custom_ticks = os.environ.get("NCLR_CUSTOM_FLUID_TEST") == "1"
    custom_streaks = "NCLR_TEST_STREAKS" in os.environ
    if custom_streaks:
        os.environ["NCLR_TEST_INTERVAL"] = "1"
    if disable_core or custom_ticks or custom_streaks:
        from zipfile import ZipFile
        source = Path(os.environ["NCLR_CANDIDATES"])
        for version, ticks in [("26.3", [3,11,6]), ("26.4.1", [7,15,8])]:
            if custom_ticks and not os.environ.get("NCLR_RESOURCES_" + version.replace(".", "_")):
                raise SystemExit("custom fluid tests need both resource trees")
            name = version + ".nclr"
            with ZipFile(source / name) as original, ZipFile(root / name, "w") as fixture:
                for entry in original.namelist():
                    data = original.read(entry)
                    if entry == "nclr-engine.json":
                        manifest_data = json.loads(data)
                        if custom_ticks:
                            manifest_data["fluid_ticks"] = ticks
                        if disable_core:
                            assert manifest_data["known_core"] == [777 if version == "26.3" else 779]
                            manifest_data["known_core"] = []
                        data = json.dumps(manifest_data,
                                          separators=(",", ":")).encode()
                    if custom_streaks and entry == "pacing.wasm":
                        marker = b"nclr.streak.v1"
                        assert data.count(marker + bytes([30,180,120])) == 1
                        thresholds = [7,11,13] if version == "26.3" else [9,17,19]
                        data = data.replace(marker + bytes([30,180,120]), marker + bytes(thresholds))
                    fixture.writestr(entry, data)
        os.environ["NCLR_CANDIDATES"] = str(root)
    else:
        os.environ.pop("NCLR_CUSTOM_FLUID_TEST", None)
    # Reuse the pinned generator and its full column hash oracle.
    bench = (horizon / "crates/horizon-world/examples/first_chunk_bench.rs").read_text()
    body = bench[bench.index("use horizon_core::"):bench.index("fn main()")]
    if body.count("Tag::Int(DATA_VERSION)") != 1:
        raise RuntimeError("unexpected registry builder in first_chunk_bench")
    body = body.replace("Tag::Int(DATA_VERSION)", "Tag::Int(horizon_world::save_session::version())")
    # Exercise the actual client loader without requiring a GPU or window.
    models = (horizon / "crates/horizon-client-render/src/models.rs").read_text()
    start = models.index("pub fn load_occlusion<'r>")
    loader = models[start:models.index("#[cfg(test)]", start)]
    body += """
mod visibility {
    use super::{BlockRegistry, Error, Path, Value};
    type Result<T> = std::result::Result<T, Error>;
""" + loader + "}\n"
    # Exercise the HTTP headers and real overlay predicate in the same
    # process that loads each candidate and constructs its world.
    def function(path, marker):
        text = (horizon / "crates" / path).read_text(encoding="utf8")
        start = text.index(marker)
        return text[start:text.index("\n}", start)+2] + "\n"
    body += function("horizon-client/src/server_packs/download.rs", "pub fn headers(")
    body += "type Format = (i64, i64);\n"
    for marker in ("fn codec_int(", "fn format_codec(", "fn overlay_applies("):
        body += function("horizon-client-render/src/packs.rs", marker)
    # Use the actual request builder with a synthetic account. No HTTP calls.
    realms = (horizon/"crates/horizon-client/src/realms/client.rs").read_text(encoding="utf8")
    begin = realms.index("    pub fn headers(&self)")
    body += """
mod identity {
    use horizon_core::version::{self, STABLE};
    pub struct Account {
        pub release: horizon_world::save_session::PackFormats,
        pub player_name: String,
        pub player_uuid: u128,
        pub access_token: String,
    }
    impl Account {
""" + realms[begin:realms.index("\n    }", begin)+6] + """
    }
    // Preserve translation arguments without requiring the game UI.
    pub struct Text(pub String);
    impl Text {
        fn literal(s: impl Into<String>) -> Self { Self(s.into()) }
        fn translate(key: &str, args: &[Text]) -> Self {
            Self(format!("{}={}", key, args.iter().map(|a| a.0.as_str()).collect::<Vec<_>>().join(",")))
        }
    }
"""
    for marker in ("fn num(", "pub fn version_lines("):
        body += function("horizon-gameplay/src/commands/version.rs", marker)
    body += "}\n"
    # Compile production registry transport and publication paths. Substitute
    # a byte snapshot for the mod schema decoder to isolate session ownership.
    client = horizon / "crates/horizon-client/src"
    body += """
mod variants {
    use crate::pack_variants::{self, *};
    type Species = u8;
    struct Extra { variant: u8 }
    struct Mob { extra: Extra }
    impl Mob { fn species(&self) -> Species { 1 } }
    fn variant_registry(_: Species) -> Option<()> { Some(()) }
    fn uncached_variant_look(_: &Mob) -> Option<VariantLook> { look("frog_variant", "mod:blue") }
""" + function("horizon-client/src/mobs/finalize.rs", "pub fn variant_look(").replace(
        "super::pack_variants", "crate::pack_variants") + """
    pub fn exercise(version: &str) {
        use horizon_protocol::registry::Dynamic;
        let registry = "frog_variant";
        let custom = if version == "26.3" { "mod:ice" } else { "mod:water" };
        assert_eq!(added_name(registry, 0), None);
        assert_eq!(added_index(registry, "mod:ice"), None);
        assert_eq!(added_index(registry, "mod:water"), None);
        assert_eq!(add(registry, "minecraft:warm", |n| n == "warm", 1), None);
        assert_eq!(add(registry, custom, |_| false, 1), Some(0));
        assert_eq!(add(registry, custom, |_| false, 1), Some(0));
        assert_eq!(add(registry, "mod:overflow", |_| false, 1), None);
        let id = added_name(registry, 0).unwrap();
        assert_eq!(id, custom);
        static FIRST: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
        let original = *FIRST.get_or_init(|| id);
        if original == id { assert!(std::ptr::eq(original, id)); }
        println!("PASS {version} isolated entity indices and shared identifier storage");
        let mob = Mob { extra: Extra { variant: 0 } };
        assert!(variant_look(&mob).is_none());
        assert!(sound_names("cow_sound_variant").is_none());
        assert!(world_has("frog_variant", "mod:missing"));
        install_world_names("frog_variant", ["mod:blue".to_string()].into());
        assert!(!world_has("frog_variant", "mod:missing"));
        let path = if version == "26.3" { "mod:entity/frog/ice" } else { "mod:entity/frog/water" };
        let mut data = Dynamic::default();
        let tag = horizon_core::json_nbt::json_to_tag(&serde_json::json!({"asset_id":path})).unwrap();
        data.registries.insert("minecraft:frog_variant".into(), vec![("mod:blue".into(), Some(tag))]);
        let before = generation();
        install_synced_looks(&data);
        assert_eq!(generation(), before+1);
        assert_eq!(variant_look(&mob).unwrap().texture(false, 0), path);
        let sound_set = SoundSet::from_json(&serde_json::json!({"ambient_sound":"mod:low"}));
        install_sound_registry("cow_sound_variant", SoundRegistry {
            names: vec!["mod:brown".into()], sets: [("mod:brown".into(), sound_set)].into()
        });
        assert_eq!(sound("cow_sound_variant","mod:brown","ambient",false).as_deref(), Some("mod:low"));
        let (epoch, wire) = crate::baseline_rules::network_session();
        std::thread::spawn(move || {
            crate::chunk_ref_net::connect_at("old", (epoch-1, wire), None);
            assert!(added_name("frog_variant", 0).is_none());
            assert!(add("frog_variant", "mod:stale", |_| false, 2).is_none());
            install_synced_looks(&Dynamic::default());
            install_sound_registry("cow_sound_variant", SoundRegistry::default());
        }).join().unwrap();
        assert_eq!(generation(), before+1);
        assert_eq!(variant_look(&mob).unwrap().texture(false, 0), path);
        assert_eq!(sound_names("cow_sound_variant").unwrap(), ["mod:brown"]);
        println!("PASS {version} synchronized variant cache, texture, sounds and stale publication");
    }
}
"""
    maps = (client / "data_maps_net.rs").read_text(encoding="utf8")
    body += """
mod map_probe {
    use std::sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}};
""" + maps[maps.index("pub struct Publication {"):maps.index("/// What the server does for a joining")] + """
    pub fn check() {
        assert!(served().is_none());
        let generation = next_generation();
        serve(Some(Arc::new(Publication { generation, has_required: true, bytes: vec![1] })));
        let snapshot = served().unwrap();
        assert!(snapshot.has_required && snapshot.generation == generation && snapshot.bytes == [1]);
    }
}
"""
    net = (client / "datapack_net.rs").read_text(encoding="utf8")
    transport = client / "datapack_transport.rs"
    body += """
pub mod registry_probe {
    use std::sync::{Arc, Mutex};
    mod mod_api {
        pub type DatapackRegistrySet = Vec<u8>;
        pub const MAX_SNAPSHOT_BYTES: usize = 64 << 20;
        pub mod __private { pub fn datapack_registry_declarations() {} }
    }
    fn receive(_: (), _: Option<&Vec<u8>>, bytes: &[u8]) -> Result<Vec<u8>, String> {
        Ok(bytes.to_vec())
    }
""" + net[net.index("type Held ="):net.index("#[cfg", net.index("type Held ="))] + """
""" + function("horizon-client/src/datapack_net.rs", "fn held(") + function(
        "horizon-client/src/datapack_net.rs", "fn put(") + function(
        "horizon-client/src/datapack_net.rs", "pub fn received(") + function(
        "horizon-client/src/datapack_net.rs", "fn accept_for(")
    body += '#[path = ' + json.dumps(transport.as_posix()) + '] mod transport;\n'
    body += """
    pub fn exercise() {
        use transport::*;
        let session = crate::baseline_rules::network_session();
        let bytes = vec![session.1 as u8; CHUNK_DATA + 32];
        let parts: Vec<_> = chunks(&bytes).unwrap().collect();
        assert!(received().is_none() && held(&SERVED).is_none());
        assert!(finish_transfer().is_ok());
        assert!(accept_chunk(&parts[1]).is_err());
        accept_chunk(&parts[0]).unwrap();
        assert!(finish_transfer().is_err());
        if session.0 > 0 {
            // A stale worker cannot clear a new assembly or publish over it.
            std::thread::spawn(|| {
                let (generation, wire) = crate::baseline_rules::network_session();
                crate::chunk_ref_net::connect_at("stale", (generation-1, wire), None);
                clear_transfer();
                assert!(accept_chunk(&[0]).is_err());
                assert!(accept_for((generation-1, wire), &[1]).is_err());
            }).join().unwrap();
        }
        accept_chunk(&parts[1]).unwrap();
        assert_eq!(received().unwrap().as_slice(), bytes.as_slice());
        put(&SERVED, received());
        assert_eq!(held(&SERVED).unwrap().as_slice(), bytes.as_slice());
        accept_chunk(&parts[0]).unwrap();
        assert!(finish_transfer().is_err());
        println!("PASS scoped registry fragments and publication {}", session.1);
    }
}
"""
    probe = root / "world_probe.rs"
    probe.write_text(body + """
pub fn generate(path: &Path, version: &str) -> (u64, Box<dyn Fn()>) {
    map_probe::check();
    registry_probe::exercise();
    variants::exercise(version);
    let stamp: Value = serde_json::from_slice(&fs::read(path.join("horizon-resources.json")).unwrap()).unwrap();
    assert_eq!(stamp["minecraft"], version);
    let table = |name: &str| -> Value { serde_json::from_slice(&fs::read(path.join(name)).unwrap()).unwrap() };
    let damage = horizon_world::damage_source::Catalog::from_json(
        &table("damage-catalog.json"), &table("damage-tags.json")).unwrap();
    assert!(damage.id("minecraft:fall").is_some());
    assert!(crate::baseline_rules::resources_match(path, crate::baseline_rules::game_identity().0));
    println!("PASS {version} actual damage catalog and tags");
    assert_eq!(stamp["data_version"], horizon_world::save_session::version());
    use horizon_world::{holder_set::HolderLookup, worldgen::fluid_predicate::FluidPredicateBindings};
    let blocks_registry = registry(path).unwrap();
    let fluids = FluidPredicateBindings::new(blocks_registry).unwrap();
    let legacy = version == "26.3";
    let formats = horizon_world::save_session::pack_formats();
    assert_eq!(formats.game, version);
    let wire = if legacy { 777 } else { 779 };
    assert_eq!(formats.protocol, wire);
    assert_eq!(formats.data_version, if legacy { 5023 } else { 5141 });
    let client = identity::Account { release: formats, player_name: "guest".into(),
        player_uuid: 0, access_token: "fixture".into() };
    let headers_realms = client.headers();
    assert!(headers_realms.contains(&("Client-Ref", version.to_owned())));
    assert!(headers_realms.contains(&("X-NetworkProtocolVersion", wire.to_string())));
    assert!(headers_realms[0].1.ends_with(&format!(";version={version}")));
    let lines = identity::version_lines(wire);
    for (key, value) in [("id", version), ("name", version),
                         ("data", if legacy { "5023" } else { "5141" }),
                         ("pack.resource", if legacy { "97.1" } else { "104.0" }),
                         ("pack.data", if legacy { "121.0" } else { "129.0" })] {
        assert!(lines.iter().any(|line| line.0 == format!("commands.version.{key}={value}")));
    }
    println!("PASS {version} Realms headers and version command arguments");
    assert_eq!(formats.data, if legacy { (121, 0) } else { (129, 0) });
    let request = headers("player", 42);
    let field = |name: &str| request.iter().find(|(k,_)| *k == name).unwrap().1.as_str();
    assert_eq!(field("X-Minecraft-Version"), version);
    assert_eq!(field("X-Minecraft-Version-ID"), version);
    assert_eq!(field("User-Agent"), format!("Minecraft Java/{version}"));
    assert_eq!(field("X-Minecraft-Pack-Format"), if legacy { "97.1" } else { "104.0" });
    assert_eq!(overlay_applies(&serde_json::json!({"min_format":97,"max_format":97})), legacy);
    assert_eq!(overlay_applies(&serde_json::json!({"min_format":[97],"max_format":[97]})), legacy);
    for format in [(97, 0), (97, 1), (104, 0)] {
        let layer = serde_json::json!({"min_format":format,"max_format":format});
        assert_eq!(overlay_applies(&layer), format == formats.resources);
    }
    println!("PASS {version} server headers and resource overlay selection");
    assert_eq!(stamp["nclr_table_schema"], 2);
    use horizon_core::geometry::Direction::*;
    let mut faces = visibility::load_visibility(path, blocks_registry).unwrap();
    let id = |name: &str| blocks_registry.default_state(&format!("minecraft:{name}")).unwrap();
    for direction in [Down, Up, North, South, West, East] {
        let mut visible = |a, b| faces.should_render_face(id(a), id(b), direction, true).unwrap();
        assert!(visible("stone", "air"));
        assert!(!visible("stone", "stone"));
        assert!(!visible("ice", "ice"));
        assert!(visible("big_dripleaf", "air"));
        assert_eq!(visible("ice", "frosted_ice"), legacy);
        if !legacy {
            assert!(!visible("ice", "brittle_ice"));
            assert!(!visible("brittle_ice", "ice"));
        }
    }
    println!("PASS {version} render face visibility");
    let read = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(path.join(file)).unwrap()).unwrap()
    };
    let render = read("render-definitions.json");
    let blocks = render.as_object().unwrap();
    assert_eq!(blocks.len(), if legacy { 1286 } else { 1311 });
    assert_eq!(render["minecraft:ice"]["rule"], if legacy { "same_block" } else { "ice" });
    for (id, row) in blocks {
        let tagged = !legacy && matches!(id.as_str(),
            "minecraft:ice" | "minecraft:brittle_ice" | "minecraft:frosted_ice");
        assert_eq!(row["face_occluding_ice_tag"], tagged, "{id}");
    }
    let models = read("entity-models.json");
    assert_eq!(models.as_object().unwrap().len(), if legacy { 361 } else { 372 });
    if !legacy {
        let stand = &models["minecraft:armor_stand_small#main"]["children"];
        assert_eq!(stand["head"]["pose"][6], 0.75);
        assert_eq!(stand["body"]["pose"][6], 0.5);
    }
    let commands = read("commands.json");
    assert_eq!(commands["children"]["give"]["permissions"]["permission"]["level"], "gamemasters");
    let facts = read("facts.json");
    let mobs = read("mob-data.json");
    let states = facts["states"].as_array().unwrap();
    assert_eq!(states.len(), mobs["states"].as_array().unwrap().len());
    use horizon_world::{level::Behaviours, registry::BlockStateId, fluid::FluidState};
    let sim = Behaviours::load(blocks_registry, path).unwrap();
    assert_eq!(sim.fluid_definitions().len(), if legacy { 5 } else { 3 });
    for (i, row) in states.iter().enumerate() {
        let name = row[0].as_str().unwrap();
        if !matches!(name, "minecraft:water" | "minecraft:lava") { continue; }
        let fluid = sim.fluid(BlockStateId(i as u32));
        let level: u8 = row[4]["properties"]["level"].as_str().unwrap().parse().unwrap();
        assert_eq!(fluid.is_source(), level == 0);
        assert_eq!(fluid.falling(), level >= 8);
        assert_eq!(fluid.amount(), if level >= 8 { 8 } else { 8 - level });
        let json = fluid.to_json().unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        let expected = if legacy && level != 0 { name.replace(":", ":flowing_") } else { name.to_owned() };
        assert_eq!(value["id"], expected);
        assert_eq!(FluidState::from_json(&json).unwrap(), fluid);
    }
    crate::liquid::check(&sim, blocks_registry, version);
    crate::liquid::structure_water::check(path, blocks_registry, version);
    println!("PASS {version} world behaviours and fluid states");
    let mut icicles = 0;
    let mut leaves = 0;
    for (index, state) in states.iter().enumerate() {
        let props = &state[4]["properties"];
        let expected = match state[0].as_str().unwrap() {
            "minecraft:big_dripleaf" => {
                leaves += 1;
                match props["tilt"].as_str().unwrap() {
                    "none" | "unstable" => 15.0 / 16.0,
                    "partial" => 13.0 / 16.0,
                    "full" => 0.0,
                    _ => panic!("unexpected dripleaf tilt"),
                }
            }
            "minecraft:icicle" => {
                icicles += 1;
                if props["thickness"] == "tip" && props["vertical_direction"] == "up" {
                    11.0 / 16.0
                } else { 1.0 }
            }
            _ => continue,
        };
        assert_eq!(mobs["states"][index][2].as_f64(), Some(expected), "state {index}");
    }
    assert_eq!(leaves, 32);
    assert_eq!(icicles > 0, !legacy);
    let names = fluids.all_keys().unwrap();
    for base in ["water", "lava"] {
        let source = fluids.entry(&format!("minecraft:{base}")).unwrap();
        let flowing = format!("minecraft:flowing_{base}");
        assert_eq!(names.contains(&flowing), legacy);
        if legacy {
            let other = fluids.entry(&flowing).unwrap();
            assert_eq!((source.len(), other.len()), (1, 1));
            assert_ne!(source, other);
        } else {
            assert_eq!(source.len(), 2);
            assert!(fluids.entry(&flowing).is_err());
        }
    }
    let tag = "minecraft:test_water";
    let bindings = fluids.with_resolved_tags(&std::collections::BTreeMap::from([
        (tag.to_owned(), vec!["minecraft:water".to_owned()]),
    ])).unwrap();
    let holder = bindings.resolve(&serde_json::to_string("minecraft:water").unwrap()).unwrap();
    let cases: Vec<_> = states.iter().enumerate().filter_map(|(i, row)| {
        if row[0].as_str()? != "minecraft:water" { return None; }
        let source = row[4]["properties"]["level"].as_str()? == "0";
        Some((BlockStateId(i as u32), source || !legacy))
    }).collect();
    assert_eq!(cases.len(), 16);
    let retained = move || {
        assert_eq!(bindings.all_keys().unwrap(), names);
        assert!(bindings.entry("probe:late").is_err());
        assert_eq!(bindings.entry("minecraft:flowing_water").is_ok(), legacy);
        for &(state, matches) in &cases {
            assert_eq!(holder.contains(state), matches);
            assert_eq!(bindings.state_matches_tag(state, tag), matches);
        }
    };
    retained();
    let run = || run_once(path, 1234, 1, "minecraft:overworld").unwrap();
    let first = run();
    assert_eq!(first.column_hashes.len(), 9);
    assert_eq!(first.column_hashes, run().column_hashes);
    println!("PASS {version} world {:016x}", first.hash);
    (first.hash, Box::new(retained))
}
""")
    os.environ["NCLR_WORLD_PROBE"] = str(probe)
    (root / "Cargo.toml").write_text(manifest)
    (root / "Cargo.lock").write_bytes((here / "Cargo.lock").read_bytes())
    subprocess.run(["cargo", "run", "--offline", "--manifest-path", str(root/"Cargo.toml"),
                    "--", *sys.argv[1:]], check=True)
