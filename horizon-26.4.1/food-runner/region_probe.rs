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
    assert_eq!(target, if protocol == 777 { 5023 } else { 5141 });
    check_upgrade(target);
    let temp = dir.join(format!("region-test-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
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
    let envelope = NamedTag {
        name: JavaString::default(),
        tag: pack_saved(transformed.clone(), version, write),
    };
    let bytes = horizon_core::nbt::write_named(&envelope, Limits::saved()).unwrap();
    fs::write(&dat, Compression::Gzip.encode(&bytes).unwrap()).unwrap();
    let bytes = Compression::Gzip
        .decode(&fs::read(&dat).unwrap(), 1048576)
        .unwrap();
    let (saved, n) = horizon_core::nbt::read_named(&bytes, Limits::saved()).unwrap();
    assert_eq!(n, bytes.len());
    assert_eq!(saved.tag.get("DataVersion"), Some(&Tag::Int(version)));
    assert_eq!(saved.tag.get("data"), Some(&data));
    assert_eq!(unpack_saved(saved.tag, read), Some(transformed));
    assert_eq!(unpack_saved(Tag::Int(0), read), None);
    fs::remove_file(dat).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(temp).unwrap();
    println!(
        "PASS SavedData and Anvil {protocol} four codecs, edited NBT, opaque mod data and neighbor"
    );
}
