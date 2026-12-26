"""Wire modern Horizon disk codecs to the admitted client session."""
from pathlib import Path
import shutil


def install(root):
    world = root / "crates/horizon-world/src"
    client = root / "crates/horizon-client/src"
    gameplay = root / "crates/horizon-gameplay/src"
    shutil.copyfile(Path(__file__).with_name("save_session.rs"), world / "save_session.rs")

    def change(path, old, new, count=1):
        text = path.read_text(encoding="utf8")
        if text.count(new) == count:
            return
        if text.count(old) != count:
            raise ValueError(f"review save codec in {path}: {old}")
        path.write_bytes(text.replace(old, new).encode())

    change(world / "lib.rs", "pub mod chunk;", "pub mod save_session;\npub mod chunk;")
    change(client / "baseline_rules.rs", "    horizon_client_render::pack_pacing::replace(pacing);\n    GENERATION.fetch_add",
           "    horizon_world::save_session::bind(save_target);\n    horizon_client_render::pack_pacing::replace(pacing);\n    GENERATION.fetch_add")
    # 26.3 has distinct source and flowing holders. Keep mod keys appended.
    fluid = world / "worldgen/fluid_predicate.rs"
    change(fluid, "fn fluid(name:", """fn holder_mask(kind: FluidKind) -> u8 {
    if crate::save_session::version() == 5023 {
        kind.vanilla_index().map_or(0, |index| 1u8 << index)
    } else {
        kind.mask()
    }
}

fn fluid(name:""")
    change(fluid, "mask |= fluid(name)?.mask()", "mask |= holder_mask(fluid(name)?)")
    change(fluid, "bits(kind.mask())", "bits(holder_mask(kind))")
    for obj in ("state", "value"):
        change(fluid, f"{obj}.kind().mask()", f"holder_mask({obj}.kind())")
    change(fluid, ".filter(|kind| !matches!(kind, FluidKind::FlowingWater",
           ".filter(|kind| crate::save_session::version() == 5023 || !matches!(kind, FluidKind::FlowingWater")
    change(fluid, "keys.extend(FluidKind::REGISTRY.map(|kind| kind.name().to_owned()));",
           """if crate::save_session::version() == 5023 {
            keys.extend(FluidKind::ALL.map(|kind| kind.name().to_owned()));
        } else {
            keys.extend(FluidKind::REGISTRY.map(|kind| kind.name().to_owned()));
        }""")
    chunk = world / "chunk.rs"
    change(chunk, "        WORLD_DATA_VERSION,", "        save_session,")
    change(chunk, "if *version != WORLD_DATA_VERSION {",
           "let expected = save_session::version();\n        if *version != expected {")
    change(chunk, "expected DataVersion {WORLD_DATA_VERSION}", "expected DataVersion {expected}")
    files = world / "datafix/files.rs"
    change(files, "if version >= CURRENT {",
           "let target = crate::save_session::version();\n    if version >= target {")
    change(files, "upgraded_json(&parsed, ty, CURRENT)", "upgraded_json(&parsed, ty, target)")
    # Assembly precedes pack activation. Use JAR metadata there and the admitted
    # session at render time. Do not derive the target from the binary's version.
    jar = root / "crates/hzr-fetch/src/jar.rs"
    shutil.copyfile(Path(__file__).with_name("resource_identity.rs"), jar.with_name("resource_identity.rs"))
    change(jar, 'use std::path::Path;', 'use std::path::Path;\ninclude!("resource_identity.rs");')
    device = root / "crates/hzr-device/src/lib.rs"
    change(device, '    let manifest = serde_json::json!({\n        "schema": 7,\n        "minecraft": "26.4.1",\n        "data_version": 5141,',
           '    let (game, data_version) = jar::resource_identity(client_jar)?;\n    let manifest = serde_json::json!({\n        "schema": 7,\n        "minecraft": game,\n        "data_version": data_version,')
    assets = root / "crates/horizon-client-render/src/assets.rs"
    change(assets, '    DATA_VERSION,', '    save_session,')
    change(assets, 'manifest.data_version != i64::from(DATA_VERSION)',
           'manifest.data_version != i64::from(save_session::version())')
    target = "horizon_world::save_session::version()"
    save = client / "save.rs"
    change(save, "Tag::Int(WORLD_DATA_VERSION)", f"Tag::Int({target})", 11)
    change(save, "i64::from(WORLD_DATA_VERSION)", f"i64::from({target})", 3)
    change(save, "string(horizon_world::WORLD_VERSION_NAME)", "string(horizon_world::save_session::name())")
    change(client / "save/saved_data.rs", "pack_nbt::pack_saved(data, WORLD_DATA_VERSION,",
           f"pack_nbt::pack_saved(data, {target},")
    change(client / "save/saved_data.rs", "use super::{Tag, WORLD_DATA_VERSION, read_saved_dat, write_dat};",
           "use super::{Tag, read_saved_dat, write_dat};")
    change(client / "save/damaged_entities.rs", "Some(WORLD_DATA_VERSION.into())", f"Some({target}.into())")
    change(gameplay / "stats.rs", '"DataVersion": horizon_world::WORLD_DATA_VERSION,',
           f'"DataVersion": {target},')
    for source in ("interface/advancements/mod.rs", "interface/dedicated/transfer.rs",
                   "modding/native_player_data.rs", "network/lan/advancement_records.rs", "world/autosave.rs"):
        change(client / "game" / source, ".to_json(&self.adv.tree, horizon_world::WORLD_DATA_VERSION)",
               f".to_json(&self.adv.tree, {target})")

    # The selected profile owns auxiliary save headers as well as level.dat.
    for source, count in (
        ("command_storage.rs", 1), ("stopwatches.rs", 1),
        ("game/administration/functions.rs", 1), ("game/administration/structure_blocks.rs", 2),
        ("game/blocks/maps/mod.rs", 2), ("game/interface/bossbars.rs", 1),
        ("game/interface/chat.rs", 1), ("game/interface/scoreboard/mod.rs", 2),
        ("game/items/trading.rs", 1), ("game/mobs/dragon.rs", 1),
        ("game/mobs/raids/mod.rs", 1), ("game/world/carrier_transfers.rs", 1),
        ("game/modding/native_datafix.rs", 1),
    ):
        change(client / source, "horizon_world::WORLD_DATA_VERSION", target, count)
    change(gameplay / "wandering_trader.rs", "horizon_world::WORLD_DATA_VERSION", target)
    change(client / "save/preset_generation.rs", "Tag::Int(WORLD_DATA_VERSION)", f"Tag::Int({target})")
    hotbar = client / "hotbar.rs"
    change(hotbar, "horizon_world::WORLD_DATA_VERSION", target, 2)
    change(hotbar, "const LAST_STACK_FIXER: i32 = 5125;",
           "let last_stack_fixer = horizon_world::save_session::last_stack_fixer();")
    change(hotbar, "version < LAST_STACK_FIXER", "version < last_stack_fixer")

    # Never run modern component migrations and then label their output 26.3.
    fix = world / "datafix/mod.rs"
    change(fix, ", CURRENT);", ", crate::save_session::version());", 7)
    single = world / "datafix/single.rs"
    change(single, "data_version > CURRENT", "data_version > crate::save_session::version()")
    change(single, "data_version == CURRENT", "data_version == crate::save_session::version()")
    change(single, "data_version, CURRENT);", "data_version, crate::save_session::version());")
    change(single, "({CURRENT})\"", "({})\", crate::save_session::version()")
    change(single, "use super::{CURRENT, Ty, key, schema, update};",
           "#[cfg(test)]\nuse super::CURRENT;\nuse super::{Ty, key, schema, update};")
    # Implicit file entry points must agree with the explicit world upgrader.
    # Keep CURRENT for host capability checks and explicit target validation.
    for call in (
        "read_saved_data(&path, Ty::SavedWorldGenSettings, CURRENT)",
        "fix_world_files_deferred(base, &UpgradeProgress::new(), CURRENT)",
        "update(Ty::WorldGenSettings, &mut settings, V, CURRENT)",
        "Ty::SavedWorldGenSettings,\n        CURRENT,",
        "upgrade_json_to(path, ty, CURRENT)",
        "upgrade_world_data_to(base, progress, cancelable, regions, CURRENT)",
        "upgrade_world_to(base, progress, CURRENT)",
        "data_files_need_upgrade_to(base, CURRENT)",
    ):
        change(files, call, call.replace("CURRENT", "crate::save_session::version()"))

    # A JAR is prepared before the game is admitted. Bind its identity to
    # this export's existing worker session, independent of any parked game.
    crates = root / "crates"
    session = crates / "hzr-export-shapes/src/session.rs"
    change(session, "    jar: PathBuf,", "    jar: PathBuf,\n    data_version: Option<i32>,")
    change(session, "    pub fn new(jar: &Path) -> Arc<Self> {", """    pub fn for_game(jar: &Path, data_version: i32) -> Arc<Self> {
        Arc::new(Self { jar: jar.to_owned(), data_version: Some(data_version), ..Self::default() })
    }

    pub fn data_version() -> i32 {
        // Preserve the standalone 26.3 export tools' original default.
        ACTIVE.with(|slot| slot.borrow().as_ref().and_then(|s| s.data_version).unwrap_or(5023))
    }

    pub fn new(jar: &Path) -> Arc<Self> {""")
    change(device.with_name("tables.rs"), "let session = hzr_export_shapes::Session::new(client_jar);",
           "let (_, version) = hzr_fetch::jar::resource_identity(client_jar)?;\n    let session = hzr_export_shapes::Session::for_game(client_jar, version);")
    export = crates / "hzr-export/src"
    stamp = "hzr_export_shapes::Session::data_version()"
    change(export / "lib.rs", "Value::Number(5023.into())", f"Value::Number({stamp}.into())")
    change(export / "shape.rs", "write_int(&mut out, DATA_VERSION);", f"write_int(&mut out, {stamp});", 2)
    for source in ("shape_final.rs", "geometry.rs"):
        change(export / source, "data_version: DATA_VERSION,", f"data_version: {stamp},")

    for source in ("block_properties.rs", "collision.rs", "movement_properties.rs", "registry.rs",
                   "attributes/entity.rs", "damage_source.rs", "effect_particles.rs", "item_use_catalog.rs"):
        path = world / source
        if source in ("block_properties.rs", "collision.rs", "movement_properties.rs", "registry.rs"):
            change(path, "Some(&Tag::Int(DATA_VERSION))", "Some(&Tag::Int(crate::save_session::version()))")
        else:
            change(path, "i64::from(DATA_VERSION)", "i64::from(crate::save_session::version())")
        if source == "attributes/entity.rs":
            change(path, '"data_version": DATA_VERSION,', '"data_version": crate::DATA_VERSION,')
        if source in ("registry.rs", "attributes/entity.rs", "effect_particles.rs", "item_use_catalog.rs"):
            change(path, "crate::{DATA_VERSION, compression::invalid" if source != "registry.rs" else "crate::{DATA_VERSION, chunk::BlockState",
                   "crate::{compression::invalid" if source != "registry.rs" else "crate::{chunk::BlockState")
        else:
            indent = "    " if source == "damage_source.rs" else "        "
            if indent + "DATA_VERSION,\n" in path.read_text(encoding="utf8"):
                path.write_bytes(path.read_text(encoding="utf8").replace(indent + "DATA_VERSION,\n", "").encode())
    change(assets.with_name("options_file.rs"), "horizon_world::DATA_VERSION", target)
    change(assets.with_name("server_terrain.rs"), "Tag::Int(DATA_VERSION)", f"Tag::Int({target})", 3)
    for source, count in (("save/far_summaries.rs", 6), ("lan/arrivals.rs", 3), ("lan/import.rs", 2)):
        change(client / source, "horizon_world::DATA_VERSION", target, count)
    change(assets.with_name("server_terrain.rs"), "        DATA_VERSION,\n", "        /* version follows the resource session */\n")
    change(assets.with_name("server_terrain.rs"), "use crate::{\n    blocks::BlockFacts,",
           "#[cfg(test)]\nuse horizon_world::DATA_VERSION;\nuse crate::{\n    blocks::BlockFacts,")
    change(session, "#[cfg(test)]\nmod tests {", """#[cfg(test)]
#[test]
fn simultaneous_resource_versions() {
    use crate::shape::{Tables, movement_nbt, block_properties_nbt};
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for version in [5023_i32, 5141] {
            let barrier = &barrier;
            scope.spawn(move || {
                let jar = Path::new("client.jar");
                let session = Session::for_game(jar, version);
                session.enter(|| {
                    barrier.wait();
                    let tables = Tables { blocks: vec![] };
                    for bytes in [movement_nbt(&tables), block_properties_nbt(&tables)] {
                        let mut expected = b"DataVersion".to_vec();
                        expected.extend(version.to_be_bytes());
                        assert!(bytes.windows(expected.len()).any(|v| v == expected));
                    }
                    Session::new(jar).enter(|| assert_eq!(Session::data_version(), 5023));
                    assert_eq!(Session::data_version(), version);
                });
                assert_eq!(Session::data_version(), 5023);
            });
        }
    });
}

#[cfg(test)]
mod tests {""")
    # Invalidate old shared-host caches whose manifest was correct but whose
    # individual tables could still be stamped with the other game's version.
    change(device, '        "minecraft": game,\n        "data_version": data_version,',
           '        "minecraft": game,\n        "data_version": data_version,\n        "nclr_table_schema": 1,')
