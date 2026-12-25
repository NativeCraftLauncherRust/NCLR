//! Ordered registry identifier validation and aliasing shared with the NCLR runtime.
use std::collections::{BTreeMap, BTreeSet};

/// Read-only, single-hop fallback for a missing saved identifier.
pub fn resolve_saved_id(
    aliases: Option<&BTreeMap<String, String>>, name: &str,
    lookup: impl Fn(&str) -> Option<u32>,
) -> Option<u32> {
    lookup(name).or_else(|| lookup(aliases?.get(name)?))
}

pub fn valid_id(s: &str) -> bool {
    s.len() <= 128 && s.split_once(':').is_some_and(|(ns, path)| {
        !ns.is_empty() && !ns.contains('/')
            && !path.split('/').any(|p| matches!(p, "" | "." | ".."))
            && !path.contains(':')
            && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-:/".contains(&b))
    })
}

/// Validate and alias an ordered registry identifier slice atomically.
/// Parallel registry payloads remain paired by index in the host.
pub fn apply(entries: &mut [String], aliases: &BTreeMap<String, String>) -> Result<(), String> {
    let mut mapped = Vec::with_capacity(entries.len());
    let mut unique = BTreeSet::new();
    for id in entries.iter() {
        let next = aliases.get(id).unwrap_or(id);
        if !valid_id(next) { return Err("invalid registry id after alias mapping".into()); }
        if !unique.insert(next.as_str()) { return Err("duplicate registry id after alias mapping".into()); }
        mapped.push(next.clone());
    }
    entries.clone_from_slice(&mapped);
    Ok(())
}

/// Keep opaque host payloads and numeric indices unchanged while applying package aliases.
pub fn apply_entries<T>(
    entries: &mut [T], aliases: &BTreeMap<String, String>,
    id: impl Fn(&T) -> &str, mut set_id: impl FnMut(&mut T, String),
) -> Result<(), String> {
    let mut ids: Vec<String> = entries.iter().map(|entry| id(entry).to_owned()).collect();
    apply(&mut ids, aliases)?;
    for (entry, mapped) in entries.iter_mut().zip(ids) {
        if id(entry) != mapped { set_id(entry, mapped); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_ids_preserve_mods_and_separate_versions() {
        let a = BTreeMap::from([("mod:old".into(), "mod:a".into())]);
        let b = BTreeMap::from([("mod:old".into(), "mod:b".into())]);
        let lookup = |s: &str| match s { "mod:a" => Some(1), "mod:b" => Some(2), _ => None };
        assert_eq!(resolve_saved_id(Some(&a), "mod:old", lookup), Some(1));
        assert_eq!(resolve_saved_id(Some(&b), "mod:old", lookup), Some(2));
        assert_eq!(resolve_saved_id(None, "mod:old", lookup), None);
        assert_eq!(resolve_saved_id(Some(&a), "mod:old", |s| {
            if s == "mod:old" { Some(7) } else { panic!("native mod id replaced") }
        }), Some(7));
        let cycle = BTreeMap::from([("mod:a".into(), "mod:b".into()), ("mod:b".into(), "mod:a".into())]);
        assert_eq!(resolve_saved_id(Some(&cycle), "mod:a", |_| None), None);
    }
    #[test]
    fn opaque_payloads_survive_and_failures_are_atomic() {
        let mut entries = vec![("old:a".to_owned(), vec![10u8, 0, 255]), ("mod:b".to_owned(), vec![42])];
        let map = BTreeMap::from([("old:a".into(), "new:a".into())]);
        apply_entries(&mut entries, &map, |e| &e.0, |e, id| e.0 = id).unwrap();
        assert_eq!(entries[0], ("new:a".into(), vec![10, 0, 255]));
        assert_eq!(entries[1], ("mod:b".into(), vec![42]));
        let before = entries.clone();
        let invalid = BTreeMap::from([("new:a".into(), "mod:b".into())]);
        assert!(apply_entries(&mut entries, &invalid, |e| &e.0, |_, _| panic!("partial mutation")).is_err());
        assert_eq!(entries, before);
    }
    fn aliases(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
        rows.iter().map(|(a,b)| ((*a).into(), (*b).into())).collect()
    }
    #[test]
    fn validates_canonical_ids() {
        for id in ["minecraft:stone", "nclr_runtime:world/biome"] { assert!(valid_id(id), "{id}"); }
        for id in ["stone", ":stone", "minecraft:", "minecraft:a//b", "minecraft:../b", "Minecraft:stone", "minecraft:a:b"] { assert!(!valid_id(id), "{id}"); }
    }
    #[test]
    fn maps_and_keeps_entry_order() {
        let mut ids = vec!["old:a".into(), "keep:b".into(), "old:c".into()];
        apply(&mut ids, &aliases(&[("old:a", "new:a"), ("old:c", "new:c")])).unwrap();
        assert_eq!(ids, ["new:a", "keep:b", "new:c"]);
    }
    #[test]
    fn empty_and_unmapped_snapshots_are_valid() {
        let mut empty: Vec<String> = Vec::new(); apply(&mut empty, &BTreeMap::new()).unwrap();
        let mut ids = vec!["minecraft:stone".into()]; apply(&mut ids, &BTreeMap::new()).unwrap();
        assert_eq!(ids, ["minecraft:stone"]);
    }
    #[test]
    fn duplicate_targets_reject_atomically() {
        for (ids, map) in [
            (vec!["old:a".into(), "new:a".into()], aliases(&[("old:a", "new:a")])),
            (vec!["old:a".into(), "keep:a".into()], aliases(&[("old:a", "keep:a")])),
        ] { let mut actual = ids.clone(); assert!(apply(&mut actual, &map).is_err()); assert_eq!(actual, ids); }
    }
    #[test]
    fn malformed_target_rejects_atomically() {
        let mut ids = vec!["old:a".into(), "minecraft:stone".into()]; let before = ids.clone();
        assert!(apply(&mut ids, &aliases(&[("old:a", "minecraft:../escape")])).is_err());
        assert_eq!(ids, before);
    }
}
