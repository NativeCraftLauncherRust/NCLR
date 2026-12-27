use crate::baseline_rules::{transform_chunk_read, transform_nbt};
use horizon_core::{
    nbt::{JavaString, Limits, NamedTag, Tag},
    position::ChunkPos,
};
use horizon_world::{
    compression::Compression,
    region::{ChunkRecord, RegionFile},
};
use std::{fs, path::Path};

#[path = "../shared-core/record_upgrade.rs"]
mod record_upgrade;
use record_upgrade::{RecordKind, upgrade};

fn version_of(tag: &Tag) -> Option<i64> {
    match tag.get("DataVersion") {
        Some(Tag::Int(n)) => Some(i64::from(*n)),
        _ => None,
    }
}

fn dat_roundtrip(path: &Path, tag: Tag) -> Tag {
    let root = NamedTag { name: JavaString::default(), tag };
    let bytes = horizon_core::nbt::write_named(&root, Limits::saved()).unwrap();
    fs::write(path, Compression::Gzip.encode(&bytes).unwrap()).unwrap();
    let bytes = Compression::Gzip.decode(&fs::read(path).unwrap(), 1048576).unwrap();
    let (saved, n) = horizon_core::nbt::read_named(&bytes, Limits::saved()).unwrap();
    assert_eq!(n, bytes.len());
    assert_eq!(root, saved);
    saved.tag
}

fn check_dat(target: i32, dir: &Path) {
    use horizon_world::datafix::schema::Ty;
    let component = Tag::compound([("mod:marker", Tag::Int(17))]);
    let components = Tag::compound([("minecraft:equippable", component)]);
    let stack = Tag::compound([
        ("id", Tag::String("minecraft:iron_helmet".into())),
        ("count", Tag::Int(1)),
        ("components", components),
    ]);
    let mut player = Tag::compound([
        ("DataVersion", Tag::Int(5023)),
        ("Inventory", Tag::List(vec![stack])),
    ]);
    let path = dir.join("player.dat");
    player = dat_roundtrip(&path, player);
    let before = player.clone();
    record_upgrade::upgrade_dat(&mut player, Ty::Player, -1, target, version_of).unwrap();
    player = dat_roundtrip(&path, player);
    fs::remove_file(path).unwrap();
    assert_eq!(version_of(&player), Some(target.into()));
    let Some(Tag::List(items)) = player.get("Inventory") else {
        panic!()
    };
    let equip = items[0]
        .get("components")
        .unwrap()
        .get("minecraft:equippable")
        .unwrap();
    assert_eq!(equip.get("mod:marker"), Some(&Tag::Int(17)));
    if target == 5023 {
        assert_eq!(player, before);
    } else {
        assert_eq!(
            equip.get("equip_sound"),
            Some(&Tag::String("minecraft:item.armor.equip_generic".into()))
        );
    }
    let mut future = Tag::compound([("DataVersion", Tag::Int(5142)), ("mod:item", Tag::Long(5))]);
    let before = future.clone();
    record_upgrade::upgrade_dat(&mut future, Ty::Player, -1, target, version_of).unwrap();
    assert_eq!(future, before);
    let mut weather = Tag::compound([
        ("DataVersion", Tag::Int(5022)),
        ("data", Tag::compound([("mod:rain", Tag::Byte(1))])),
    ]);
    assert!(
        record_upgrade::upgrade_dat(&mut weather, Ty::SavedWeather, 1343, 5142, version_of)
            .is_err()
    );
    assert_eq!(version_of(&weather), Some(5022));
    record_upgrade::upgrade_dat(&mut weather, Ty::SavedWeather, 1343, target, version_of).unwrap();
    assert_eq!(version_of(&weather), Some(target.into()));
    assert_eq!(
        weather.get("data").unwrap().get("mod:rain"),
        Some(&Tag::Byte(1))
    );
}

fn check_upgrade(target: i32) {
    let sample = |version| {
        Tag::compound([
            ("DataVersion", Tag::Int(version)),
            ("mod:marker", Tag::Long(42)),
        ])
    };
    // Datafix 5116 changes both the stage and section palette key.
    let palette = Tag::compound([(
        "palette",
        Tag::List(vec![Tag::String("minecraft:plains".into())]),
    )]);
    let mut biome = Tag::compound([
        ("DataVersion", Tag::Int(5023)),
        ("Status", Tag::String("biomes".into())),
        (
            "sections",
            Tag::List(vec![Tag::compound([("biomes", palette.clone())])]),
        ),
    ]);
    let original = biome.clone();
    upgrade(&mut biome, RecordKind::Chunk, target, version_of, || {
        Some(("minecraft:overworld", None))
    })
    .unwrap();
    if target == 5023 {
        assert_eq!(biome, original);
    } else {
        assert_eq!(
            biome.get("status"),
            Some(&Tag::String("minecraft:noise_biomes".into()))
        );
        assert!(biome.get("Status").is_none());
        let Some(Tag::List(sections)) = biome.get("sections") else {
            panic!()
        };
        assert_eq!(sections[0].get("noise_biomes"), Some(&palette));
        assert!(sections[0].get("biomes").is_none());
    }
    for kind in [RecordKind::Chunk, RecordKind::Entities, RecordKind::Poi] {
        let mut old = sample(5022);
        upgrade(&mut old, kind, target, version_of, || {
            Some(("minecraft:overworld", None))
        })
        .unwrap();
        assert_eq!(version_of(&old), Some(target.into()));
        assert_eq!(old.get("mod:marker"), Some(&Tag::Long(42)));
    }
    for version in [target, 5141, 5142] {
        let mut current = sample(version);
        upgrade(
            &mut current,
            RecordKind::Chunk,
            target,
            version_of,
            || panic!(),
        )
        .unwrap();
        assert_eq!(current, sample(version));
    }
    let mut old = sample(5022);
    upgrade(&mut old, RecordKind::Chunk, target, version_of, || None).unwrap();
    assert_eq!(old, sample(5022));
    assert!(upgrade(&mut old, RecordKind::Chunk, 5142, version_of, || panic!()).is_err());
    assert_eq!(old, sample(5022));
}

pub fn check(protocol: i32, dir: &Path) {
    let target = crate::baseline_rules::save_target(horizon_world::datafix::CURRENT);
    for version in [5023, 5141] {
        let catalog = serde_json::json!({"data_version": version, "types": []});
        let damage = horizon_world::damage_source::Catalog::from_json(&catalog, &serde_json::json!({}));
        assert_eq!(damage.is_ok(), version == target);
        let registry = Tag::compound([
            ("DataVersion", Tag::Int(version)),
            ("states", Tag::List(vec![Tag::compound([("id", Tag::String("minecraft:air".into()))])].into())),
            ("defaults", Tag::compound([("minecraft:air", Tag::Int(0))])),
        ]);
        let blocks = horizon_world::registry::BlockRegistry::from_nbt(&registry);
        assert_eq!(blocks.is_ok(), version == target);
    }
    println!("PASS session registry and damage catalog isolation {protocol}");
    assert_eq!(target, if protocol == 777 { 5023 } else { 5141 });
    assert_eq!(horizon_world::save_session::version(), target);
    assert_eq!(horizon_world::save_session::last_stack_fixer(), if protocol == 777 { 5016 } else { 5125 });
    use horizon_world::datafix::{upgrade_item_stack, UpgradeError};
    let Tag::Compound(stack) = horizon_core::nbt::parse_snbt(
        r#"{id:"minecraft:apple",count:1,components:{"minecraft:consumable":{},"mod:opaque":42}}"#
    ).unwrap().0 else { unreachable!() };
    assert_eq!(upgrade_item_stack(target + 1, stack.clone()), Err(UpgradeError::FutureVersion(target + 1)));
    assert_eq!(upgrade_item_stack(target, stack.clone()), Ok(stack.clone()));
    use horizon_world::datafix::{upgrade_entity, upgrade_block_state, upgrade_block_entity};
    for fix in [upgrade_item_stack, upgrade_entity, upgrade_block_state, upgrade_block_entity] {
        crate::FIX_TARGET.with(|v| v.set(Some(target)));
        let _ = fix(target, stack.clone()).unwrap();
        crate::FIX_TARGET.with(|v| v.set(None));
        assert_eq!(crate::FIX_READS.with(|r| r.replace(0)), 1);
    }
    crate::FIX_TARGET.with(|v| v.set(Some(target)));
    let pinned = upgrade_item_stack(5022, stack.clone()).unwrap();
    crate::FIX_TARGET.with(|v| v.set(None));
    assert_eq!(crate::FIX_READS.with(|r| r.replace(0)), 1);
    assert_eq!(pinned, upgrade_item_stack(5022, stack.clone()).unwrap());
    println!("PASS pinned NBT upgrade target {protocol}");
    let result = Tag::Compound(upgrade_item_stack(5022, stack).unwrap());
    let components = result.get("components").unwrap();
    assert_eq!(components.get("mod:opaque"), Some(&Tag::Int(42)));
    let sound = components.get("minecraft:consumable").unwrap().get("sound");
    if protocol == 777 {
        assert!(sound.is_none(), "26.4 component upgrade leaked into 26.3");
    } else {
        assert_eq!(sound, Some(&Tag::String("minecraft:entity.generic.eat".into())));
    }
    println!("PASS item migration boundary and opaque mod components {protocol}");
    assert_eq!(horizon_world::save_session::name(), if target == 5023 { "26.3" } else { "26.4.1" });
    for fix in [horizon_world::datafix::files::upgrade_stats_json, horizon_world::datafix::files::upgrade_advancements_json] {
        let text = fix(r#"{"DataVersion":5022,"mod:keep":{}}"#).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["DataVersion"], target);
        assert!(json.get("mod:keep").is_some());
        assert!(fix(&text).is_none());
        assert!(fix(r#"{"DataVersion":5142}"#).is_none());
    }
    check_upgrade(target);
    let temp = dir.join(format!("region-test-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    check_level_stamp(target, &temp);
    check_dat(target, &temp);
    check_bulk(target, &temp.join("bulk"));
    let file = temp.join("r.-1.0.mca");
    let key = format!("old{protocol}");
    let other = if protocol == 777 { "old779" } else { "old777" };
    let pos = ChunkPos { x: -1, z: 31 };
    let neighbor = ChunkPos { x: -2, z: 31 };
    let sample = |x, value| NamedTag {
        name: JavaString::default(),
        tag: Tag::compound([
            ("xPos", Tag::Int(x)),
            ("zPos", Tag::Int(pos.z)),
            ("DataVersion", Tag::Int(target)),
            (key.as_str(), Tag::Int(value)),
            (other, Tag::Int(91)),
            (
                "mod:opaque",
                Tag::compound([
                    ("raw", Tag::ByteArray(vec![0x81; 17000])),
                    ("text", Tag::String(JavaString(vec![0xd800, 65]))),
                ]),
            ),
        ]),
    };
    let adjacent = sample(neighbor.x, 11);
    for (i, codec) in [
        Compression::Gzip,
        Compression::Zlib,
        Compression::None,
        Compression::Lz4,
    ]
    .into_iter()
    .enumerate()
    {
        let encode =
            |root: &NamedTag| ChunkRecord::from_nbt(root, codec, 123, Limits::saved()).unwrap();
        let mut writer = RegionFile::open_writable(&file, true).unwrap();
        if i == 0 {
            writer.write(neighbor, &encode(&adjacent)).unwrap();
        }
        let mut original = sample(pos.x, -7);
        let Tag::Compound(fields) = &mut original.tag else {
            panic!()
        };
        fields.insert("DataVersion".into(), Tag::Int(5022));
        writer.write(pos, &encode(&original)).unwrap();
        writer.sync().unwrap();
        drop(writer);
        let mut reader = RegionFile::open_strict(&file).unwrap();
        let mut root = reader.read_nbt(pos).unwrap().unwrap();
        assert_eq!(root, original);
        drop(reader);
        transform_chunk_read(&mut root.tag);
        upgrade(&mut root.tag, RecordKind::Chunk, target, version_of, || {
            Some(("minecraft:overworld", None))
        })
        .unwrap();
        assert_eq!(root.tag.get("value"), Some(&Tag::Long(-7)));
        assert_eq!(root.tag.get(other), Some(&Tag::Int(91)));
        let chunk = horizon_world::chunk::ChunkData::new(root.clone()).unwrap();
        assert_eq!(chunk.position(), pos);
        assert_eq!(version_of(&chunk.into_nbt().tag), Some(target.into()));
        let mut foreign = root.clone();
        if let Tag::Compound(fields) = &mut foreign.tag {
            fields.insert("DataVersion".into(), Tag::Int(if target == 5023 { 5141 } else { 5023 }));
        }
        assert!(horizon_world::chunk::ChunkData::new(foreign).is_err());
        let opaque = root.tag.get("mod:opaque").unwrap() as *const Tag;
        transform_chunk_read(&mut root.tag);
        assert_eq!(root.tag.get("mod:opaque").unwrap() as *const Tag, opaque);
        let Tag::Compound(map) = &mut root.tag else {
            panic!()
        };
        map.insert("value".into(), Tag::Long(29));
        root.tag = transform_nbt("chunk", "root", root.tag, true);
        let mut writer = RegionFile::open_writable(&file, false).unwrap();
        writer.write(pos, &encode(&root)).unwrap();
        writer.sync().unwrap();
        drop(writer);
        let mut reader = RegionFile::open_strict(&file).unwrap();
        assert_eq!(reader.read_nbt(pos).unwrap().unwrap(), sample(pos.x, 29));
        assert_eq!(reader.read_nbt(neighbor).unwrap().unwrap(), adjacent);
    }
    let dat = temp.join("weather.dat");
    let version = if protocol == 777 { 5023 } else { 5141 };
    let data = sample(pos.x, 57).tag;
    let read = |tag| transform_nbt("world_saved_data", "weather", tag, false);
    let write = |tag| transform_nbt("world_saved_data", "weather", tag, true);
    use crate::baseline_rules::pack_nbt::{pack_saved, unpack_saved};
    let transformed = read(data.clone());
    assert_eq!(transformed.get("value"), Some(&Tag::Long(57)));
    let saved = dat_roundtrip(&dat, pack_saved(transformed.clone(), version, write));
    assert_eq!(saved.get("DataVersion"), Some(&Tag::Int(version)));
    assert_eq!(saved.get("data"), Some(&data));
    assert_eq!(unpack_saved(saved, read), Some(transformed));
    assert_eq!(unpack_saved(Tag::Int(0), read), None);
    fs::remove_file(dat).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(temp).unwrap();
    println!(
        "PASS Player, SavedData and Anvil {protocol} four codecs, edited NBT, opaque mod data and neighbor"
    );
}

fn check_bulk(target: i32, base: &Path) {
    use horizon_world::datafix::{files, progress::UpgradeProgress};
    let region = base.join("dimensions/minecraft/overworld/region");
    fs::create_dir_all(&region).unwrap();
    let level = base.join("level.dat");
    let old = Tag::compound([("DataVersion", Tag::Int(5022))]);
    let root = Tag::compound([("Data", old.clone())]);
    files::write_dat(&level, &root).unwrap();
    let player = base.join("players/data/test.dat");
    files::write_dat(&player, &old).unwrap();
    let stats = base.join("players/stats/test.json");
    fs::create_dir_all(stats.parent().unwrap()).unwrap();
    fs::write(&stats, r#"{"DataVersion":5022,"stats":{}}"#).unwrap();
    let broken = region.join("broken.mca");
    fs::write(&broken, b"x").unwrap();
    let convert = |v| files::upgrade_world_to(base, &UpgradeProgress::new(), v);
    assert!(convert(target).is_err());
    assert_eq!(files::read_dat(&level).unwrap().unwrap(), root);
    fs::remove_file(broken).unwrap();
    assert!(convert(5024).is_err());
    assert!(files::data_files_need_upgrade_to(base, target));
    assert!(files::data_files_need_upgrade(base));
    assert_eq!(files::upgrade_world(base).unwrap(), 5022);
    let result = files::read_dat(&level).unwrap().unwrap();
    let data = result.get("Data").unwrap();
    assert_eq!(version_of(data), Some(target.into()));
    assert_eq!(data.get("Version").unwrap().get("Id"), Some(&Tag::Int(target)));
    assert_eq!(version_of(&files::read_dat(&player).unwrap().unwrap()), Some(target.into()));
    assert!(fs::read_to_string(stats).unwrap().contains(&target.to_string()));
    assert!(!files::data_files_need_upgrade_to(base, target));
    assert!(!files::data_files_need_upgrade(base));
    if target == 5141 {
        assert!(convert(5023).is_err());
        assert_eq!(files::read_dat(&level).unwrap().unwrap(), result);
    }
    fs::remove_dir_all(base).unwrap();
}

pub struct CacheProbe(std::path::PathBuf);

impl CacheProbe {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nclr-cache-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn check(&self, protocol: i32) {
        use crate::chunk_store::{CAP, Entry, Store, digest};
        let store = Store::open(&self.0, "same.invalid:25565", 42, CAP);
        let payload = protocol.to_le_bytes().repeat(256);
        let key = digest(&payload[..3], &payload[3..]);
        let dim = "minecraft:overworld";
        let version = self.0.join(format!("v1-{protocol}"));
        if !version.exists() {
            assert!(store.held(10).is_empty());
            store.put(dim, 7, Entry { tags_at: 3, stripped: payload.clone() });
            store.flush();
        }
        assert_eq!(store.get(dim, 7, key).unwrap().stripped, payload);
        assert!(version.is_dir());
        assert!(self.0.join("v1-777").is_dir());
        use crate::chunk_ref_net as refs;
        use horizon_protocol::{chunk_ref, packets::configuration::Serverbound};
        let query = chunk_ref::query(42);
        let session = crate::baseline_rules::network_session();
        assert_eq!(session.1, protocol);
        // A previous connection on this thread must not be revived even
        // when the protocol number comes back after a pack replacement.
        assert!(!refs::current());
        assert!(refs::answer(&query).is_err());
        refs::connect_at("same.invalid:25565", session, None);
        assert!(refs::answer(&query).unwrap().is_none());
        refs::connect_at("same.invalid:25565", session, Some(self.0.clone()));
        assert!(refs::current());
        for _ in 0..2 {
            refs::close();
            let Some(Serverbound::CustomPayload(reply)) = refs::answer(&query).unwrap() else {
                panic!("cache negotiation failed")
            };
            assert_eq!(reply.data, chunk_ref::answer(&[7]));
            assert_eq!(reply.channel, chunk_ref::CHANNEL);
        }
        println!("PASS {protocol} cache negotiation, reconfiguration and stale session refusal");
    }
}

impl Drop for CacheProbe {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check_level_stamp(target: i32, dir: &Path) {
    use horizon_world::save_session::level_stamp;
    let path = dir.join("level-stamp.dat");
    // Compile the installed pre-write branch with controlled read outcomes.
    #[allow(unused_mut)]
    fn read(path: Result<Tag, DatIssue>) -> Result<Tag, String> {
        fn try_read_dat(result: &Result<Tag, DatIssue>) -> Result<Tag, DatIssue> { result.clone() }
        fn compound_or_empty(_: Option<Tag>) -> Tag { Tag::compound([("empty", Tag::Int(1))]) }
        include!(env!("NCLR_LEVEL_READ"))
    }
    #[derive(Clone)]
    enum DatIssue { Missing, Unreadable(String) }
    assert!(read(Err(DatIssue::Missing)).is_ok());
    assert!(read(Err(DatIssue::Unreadable("truncated".into()))).is_err());
    assert!(read(Ok(Tag::Int(0))).is_err());
    assert!(read(Ok(Tag::compound([("Data", Tag::Int(0))]))).is_err());
    let mut data = Tag::compound([
        ("version_history", Tag::List(vec![Tag::Int(5000)])),
        ("mod:opaque", Tag::Long(71)),
    ]);
    for _ in 0..2 {
        crate::FIX_TARGET.with(|v| v.set(Some(target)));
        let [version, release, history] = level_stamp(&data).unwrap();
        crate::FIX_TARGET.with(|v| v.set(None));
        assert_eq!(crate::FIX_READS.with(|r| r.replace(0)), 1);
        assert_eq!(version, Tag::Int(target));
        assert_eq!(release.get("Id"), Some(&version));
        let game = if target == 5023 { "26.3" } else { "26.4.1" };
        assert_eq!(release.get("Name"), Some(&Tag::String(game.into())));
        assert_eq!(history, Tag::List(vec![Tag::Int(5000), Tag::Int(target)]));
        let Tag::Compound(map) = &mut data else { unreachable!() };
        map.insert("DataVersion".into(), version);
        map.insert("Version".into(), release);
        map.insert("version_history".into(), history);
        let saved = dat_roundtrip(&path, Tag::compound([("Data", data.clone())]));
        data = read(Ok(saved)).unwrap().get("Data").unwrap().clone();
        assert_eq!(data.get("mod:opaque"), Some(&Tag::Long(71)));
    }
    for marker in [Tag::Int(target + 1), Tag::Long(i64::MAX), Tag::String("bad".into())] {
        assert!(level_stamp(&Tag::compound([("DataVersion", marker.clone())])).is_err());
        assert!(level_stamp(&Tag::compound([("Version", Tag::compound([("Id", marker)]))])).is_err());
    }
    fs::remove_file(path).unwrap();
    println!("PASS level stamp isolation and overwrite guard {target}");
}
