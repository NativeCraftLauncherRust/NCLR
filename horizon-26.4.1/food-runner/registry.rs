use crate::baseline_rules::{apply_registry_aliases, saved_tick_id};

pub fn check(protocol: i32, loaded: bool) {
    let target = format!("test:v{protocol}");
    let map = |wire, entries: &mut [(String, u32)]| {
        apply_registry_aliases(wire, "minecraft:worldgen/biome", entries, |e| &e.0, |e, id| e.0 = id)
    };
    let original = [("test:old".to_owned(), 5), ("mod:other".to_owned(), 7)];
    let mut entries = original.clone();
    map(if protocol == 777 { 779 } else { 777 }, &mut entries).unwrap();
    assert_eq!(entries, original);
    map(protocol, &mut entries).unwrap();
    let mut expected = original.clone();
    if loaded { expected[0].0 = target.clone(); }
    assert_eq!(entries, expected);
    let mut collision = [original[0].clone(), (target.clone(), 19)];
    let before = collision.clone();
    assert_eq!(map(protocol, &mut collision).is_err(), loaded);
    assert_eq!(collision, before);
    for registry in ["minecraft:block", "minecraft:fluid"] {
        let lookup = |id: &str| (id == target).then_some(42);
        assert_eq!(saved_tick_id(registry, "test:old", lookup), loaded.then_some(42));
        assert_eq!(saved_tick_id(registry, "test:old", |id| {
            if id == "test:old" { Some(7) } else { lookup(id) }
        }), Some(7));
        assert_eq!(saved_tick_id(registry, "unknown:id", lookup), None);
    }
}
