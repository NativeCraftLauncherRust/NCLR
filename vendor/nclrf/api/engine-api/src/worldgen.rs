//! Biome feature-step rules the engine enforces before decoration.
//!
//! A placed feature may appear at most once in one step of one biome: two
//! copies in the same step make the engine's cross-biome ordering graph cyclic
//! (`feature order cycle found`), and the whole dimension refuses to open.
//! These helpers are the shared check both the pack tooling and the patch layer
//! use, so a bad pack fails with an issue instead of a dead world.

use crate::Identifier;
use crate::diagnostic::Issue;

/// Issues for one biome's feature steps, in step order.
///
/// The result is empty when the steps are safe. Duplicate identifiers in the
/// same step are errors; an empty step is a warning (it does nothing).
pub fn validate_biome_steps(steps: &[Vec<Identifier>]) -> Vec<Issue> {
    let mut out = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let mut seen = std::collections::BTreeSet::new();
        for id in step {
            if !seen.insert(id) {
                out.push(
                    Issue::error(
                        "nclrf.engine.worldgen.duplicate_step_feature",
                        format!(
                            "`{id}` appears twice in feature step {index}; the engine's feature \
                             ordering graph turns cyclic and the dimension refuses to open"
                        ),
                    )
                    .with_target(id.to_string()),
                );
            }
        }
    }
    out
}

/// Remove duplicate identifiers from one step, keeping the first occurrence.
///
/// Returns one warning per removed copy, in the order the copies were found.
pub fn dedupe_step(step: &mut Vec<Identifier>) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut kept = Vec::with_capacity(step.len());
    for id in step.drain(..) {
        if seen.insert(id.clone()) {
            kept.push(id);
        } else {
            out.push(
                Issue::warning(
                    "nclrf.engine.worldgen.duplicate_step_feature_removed",
                    format!("removed the repeated `{id}` from one feature step"),
                )
                .with_target(id.to_string()),
            );
        }
    }
    *step = kept;
    out
}

/// Remove duplicates from one step by any ordered identity, keeping the first
/// occurrence; returns how many copies were removed.
///
/// The engine calls this with its `FeatureIdentity` (an allocation id), so the
/// cycle the duplicate would cause never reaches the ordering graph.
pub fn dedupe_by<T: Ord + Clone>(step: &mut Vec<T>) -> usize {
    let mut seen = std::collections::BTreeSet::new();
    let before = step.len();
    step.retain(|id| seen.insert(id.clone()));
    before - step.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Severity;

    fn id(value: &str) -> Identifier {
        Identifier::parse(value).unwrap()
    }

    #[test]
    fn a_duplicate_in_one_step_is_an_error() {
        let steps = vec![vec![
            id("twilightforest:tree/selector/canopy_trees"),
            id("twilightforest:tree/selector/canopy_trees"),
        ]];
        let issues = validate_biome_steps(&steps);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, Severity::Error);
        assert_eq!(issues[0].code, "nclrf.engine.worldgen.duplicate_step_feature");
    }

    #[test]
    fn clean_steps_produce_nothing() {
        let steps = vec![
            vec![
                id("minecraft:patch_grass_plain"),
                id("minecraft:patch_taiga_grass"),
            ],
            vec![id("twilightforest:tree/twilight_oak_tree")],
        ];
        assert!(validate_biome_steps(&steps).is_empty());
    }

    #[test]
    fn dedupe_keeps_the_first_copy_and_warns() {
        let mut step = vec![
            id("minecraft:patch_grass_plain"),
            id("minecraft:patch_grass_plain"),
            id("minecraft:oak"),
        ];
        let warnings = dedupe_step(&mut step);
        assert_eq!(
            step,
            vec![id("minecraft:patch_grass_plain"), id("minecraft:oak")]
        );
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].severity, Severity::Warning);
    }

    #[test]
    fn dedupe_by_removes_repeated_identities() {
        let mut step = vec![7u32, 7, 9, 7];
        assert_eq!(dedupe_by(&mut step), 2);
        assert_eq!(step, vec![7, 9]);
    }
}
