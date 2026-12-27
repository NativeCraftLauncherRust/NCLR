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
    # Reuse the pinned generator and its full column hash oracle.
    bench = (horizon / "crates/horizon-world/examples/first_chunk_bench.rs").read_text()
    body = bench[bench.index("use horizon_core::"):bench.index("fn main()")]
    if body.count("Tag::Int(DATA_VERSION)") != 1:
        raise RuntimeError("unexpected registry builder in first_chunk_bench")
    body = body.replace("Tag::Int(DATA_VERSION)", "Tag::Int(horizon_world::save_session::version())")
    probe = root / "world_probe.rs"
    probe.write_text(body + """
pub fn generate(path: &Path, version: &str) -> u64 {
    let stamp: Value = serde_json::from_slice(&fs::read(path.join("horizon-resources.json")).unwrap()).unwrap();
    assert_eq!(stamp["minecraft"], version);
    assert_eq!(stamp["data_version"], horizon_world::save_session::version());
    use horizon_world::{holder_set::HolderLookup, worldgen::fluid_predicate::FluidPredicateBindings};
    let fluids = FluidPredicateBindings::new(registry(path).unwrap()).unwrap();
    let legacy = version == "26.3";
    assert_eq!(stamp["nclr_table_schema"], 2);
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
    let run = || run_once(path, 1234, 1, "minecraft:overworld").unwrap();
    let first = run();
    assert_eq!(first.column_hashes.len(), 9);
    assert_eq!(first.column_hashes, run().column_hashes);
    println!("PASS {version} world {:016x}", first.hash);
    first.hash
}
""")
    os.environ["NCLR_WORLD_PROBE"] = str(probe)
    (root / "Cargo.toml").write_text(manifest)
    (root / "Cargo.lock").write_bytes((here / "Cargo.lock").read_bytes())
    subprocess.run(["cargo", "run", "--offline", "--manifest-path", str(root/"Cargo.toml"),
                    "--", *sys.argv[1:]], check=True)
