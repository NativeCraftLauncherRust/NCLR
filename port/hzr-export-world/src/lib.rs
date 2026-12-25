//! `hzr-export biome-parameters|worldgen-blocks|datafix-tables` - jar-only world tables.

use std::path::Path;

#[path = "../../hzr-bytecode/src/classfile.rs"]
#[allow(dead_code)]
mod classfile;

#[path = "../../hzr-export/src/worldgen.rs"]
mod worldgen;

#[path = "../../hzr-export/src/worldgen_blocks.rs"]
mod worldgen_blocks;

#[path = "../../hzr-export/src/datafix.rs"]
mod datafix;

// Keep registry identifiers validated by the same implementation used by the
// downloadable engine. This makes the world-table exporter reject snapshots
// that the runtime could not load.
#[path = "../../../horizon-26.4.1/shared-core/registry_snapshot.rs"]
mod registry_snapshot;

fn validate_registry_json(input: &str) -> Result<String, String> {
    let mut ids: Vec<String> = serde_json::from_str(input)
        .map_err(|e| format!("registry snapshot must be a JSON string array: {e}"))?;
    registry_snapshot::apply(&mut ids, &std::collections::BTreeMap::new())?;
    serde_json::to_string_pretty(&ids).map_err(|e| e.to_string())
}

/// Run one of this group's commands; `args` are the CLI arguments.
pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [cmd, jar, out] if cmd == "biome-parameters" => {
            worldgen::export(jar, Path::new(out))
        }
        [cmd, jar, out] if cmd == "worldgen-blocks" => {
            worldgen_blocks::write(Path::new(jar), Path::new(out)).map(|_| ())
        }
        [cmd, jar, out] if cmd == "datafix-tables" => {
            datafix::write(Path::new(jar), Path::new(out)).map(|_| ())
        }
        [cmd, input, out] if cmd == "validate-registry" => {
            let text = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
            let normalized = validate_registry_json(&text)?;
            std::fs::write(out, normalized.as_bytes())
                .map_err(|e| e.to_string())
        }
        _ => {
            eprintln!("hzr-export(world): usage: hzr-export-world <biome-parameters|worldgen-blocks|datafix-tables|validate-registry> <input> <out>");
            return Err(String::from("usage"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate_registry_json;

    #[test]
    fn validates_and_normalizes_registry_snapshot() {
        let output = validate_registry_json(r#"["minecraft:stone","mod:item/a"]"#).unwrap();
        assert!(output.contains("minecraft:stone"));
        assert!(output.contains("mod:item/a"));
    }

    #[test]
    fn rejects_non_array_json() {
        let error = validate_registry_json(r#"{"id":"minecraft:stone"}"#).unwrap_err();
        assert!(error.contains("JSON string array"));
    }

    #[test]
    fn rejects_invalid_and_duplicate_ids() {
        assert!(validate_registry_json(r#"["Minecraft:stone"]"#).is_err());
        assert!(validate_registry_json(r#"["mod:item","mod:item"]"#).is_err());
    }
}
