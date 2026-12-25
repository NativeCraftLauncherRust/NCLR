//! Pure data transformation shared by the downloadable NCLR profile runtime.
use std::collections::{BTreeMap, BTreeSet};

/// Apply registry aliases atomically while preserving entry order.
/// Unmapped identifiers pass through unchanged. A many-to-one result is
/// rejected before the caller's identifiers are modified.
pub fn apply(entries: &mut [String], aliases: &BTreeMap<String, String>) -> Result<(), String> {
    let mut mapped = Vec::with_capacity(entries.len());
    let mut unique = BTreeSet::new();
    for id in entries.iter() {
        let next = aliases.get(id).unwrap_or(id).clone();
        if !unique.insert(next.clone()) {
            return Err("duplicate registry id after alias mapping".into());
        }
        mapped.push(next);
    }
    entries.clone_from_slice(&mapped);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
        rows.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
    }

    #[test]
    fn maps_matching_ids_and_keeps_order_and_unmapped_ids() {
        let mut ids = vec!["old:a".into(), "keep:b".into(), "old:c".into()];
        apply(&mut ids, &aliases(&[("old:a", "new:a"), ("old:c", "new:c")])).unwrap();
        assert_eq!(ids, ["new:a", "keep:b", "new:c"]);
    }

    #[test]
    fn empty_inputs_are_valid() {
        let mut ids: Vec<String> = Vec::new();
        apply(&mut ids, &BTreeMap::new()).unwrap();
        let mut ids = vec!["a:b".into()];
        apply(&mut ids, &BTreeMap::new()).unwrap();
        assert_eq!(ids, ["a:b"]);
    }

    #[test]
    fn duplicate_targets_reject_without_partially_modifying_input() {
        let mut ids = vec!["old:a".into(), "new:a".into()];
        let original = ids.clone();
        assert!(apply(&mut ids, &aliases(&[("old:a", "new:a")])).is_err());
        assert_eq!(ids, original);
    }

    #[test]
    fn aliases_to_duplicate_unmapped_ids_are_rejected() {
        let mut ids = vec!["old:a".into(), "keep:a".into()];
        assert!(apply(&mut ids, &aliases(&[("old:a", "keep:a")])).is_err());
        assert_eq!(ids, ["old:a", "keep:a"]);
    }
}
