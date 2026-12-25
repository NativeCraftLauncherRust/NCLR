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
            let mut ids: Vec<String> = serde_json::from_str(&text)
                .map_err(|e| format!("registry snapshot must be a JSON string array: {e}"))?;
            registry_snapshot::apply(&mut ids, &std::collections::BTreeMap::new())?;
            std::fs::write(out, serde_json::to_vec_pretty(&ids).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())
        }
        _ => {
            eprintln!("hzr-export(world): usage: hzr-export-world <biome-parameters|worldgen-blocks|datafix-tables|validate-registry> <input> <out>");
            return Err(String::from("usage"));
        }
    }
}
