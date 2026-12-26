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
