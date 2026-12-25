//! Ordered registry identifier validation and aliasing shared with the NCLR runtime.
use std::collections::{BTreeMap, BTreeSet};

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

#[cfg(test)]
mod tests {
    use super::*;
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
