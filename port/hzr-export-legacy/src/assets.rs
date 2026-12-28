//! Catalog and validation of vanilla 1.12.2 asset tables inside client.jar.
//!
//! The raw JSON/NBT files stay in the jar and are extracted as ordinary
//! `assets/minecraft/...` files; this table records what must be present and
//! proves every JSON table parses before native runtime consumers rely on it.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde_json::{json, Value as Json};

fn json_kind(rest: &str, entry: &str, text: &str) -> Result<(), String> {
    if !rest.ends_with(".json") {
        return Ok(());
    }
    serde_json::from_str::<Json>(text).map_err(|error| format!("parse {entry}: {error}"))?;
    Ok(())
}

pub fn export_asset_catalog(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut rows = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let entry_name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        let Some(rest) = entry_name.strip_prefix("assets/minecraft/") else { continue; };
        let Some((folder, _)) = rest.split_once('/') else { continue; };
        let kind = match folder {
            "models" => "models",
            "blockstates" => "blockstates",
            "loot_tables" => "loot_tables",
            "advancements" => "advancements",
            "structures" => "structures",
            "textures" => "textures",
            "shaders" => "shaders",
            _ => continue,
        };
        if kind == "textures" || kind == "shaders" {
            let size = entry.size();
            if size == 0 {
                return Err(format!("{entry_name}: empty {kind} resource"));
            }
            *counts.entry(kind.to_string()).or_default() += 1;
            rows.push(json!({
                "kind": kind,
                "path": rest,
                "bytes": size,
            }));
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|error| format!("read {entry_name}: {error}"))?;
        if kind == "structures" {
            if bytes.is_empty() {
                return Err(format!("{entry_name}: empty structure template"));
            }
        } else {
            let text = String::from_utf8(bytes).map_err(|error| format!("{entry_name}: non-UTF8 JSON: {error}"))?;
            json_kind(rest, &entry_name, &text)?;
        }
        *counts.entry(kind.to_string()).or_default() += 1;
        rows.push(json!({
            "kind": kind,
            "path": rest,
            "bytes": entry.size(),
        }));
    }
    rows.sort_by(|left, right| left["path"].as_str().cmp(&right["path"].as_str()));
    let count = |name: &str| counts.get(name).copied().unwrap_or(0);
    Ok(json!({
        "models": count("models"),
        "blockstates": count("blockstates"),
        "lootTables": count("loot_tables"),
        "advancements": count("advancements"),
        "structures": count("structures"),
        "textures": count("textures"),
        "shaders": count("shaders"),
        "data": rows,
    }))
}

pub fn export_en_us_lang(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut entry = archive.by_name("assets/minecraft/lang/en_us.lang")
        .map_err(|error| format!("client.jar missing assets/minecraft/lang/en_us.lang: {error}"))?;
    let mut text = String::new();
    entry.read_to_string(&mut text).map_err(|error| format!("read en_us.lang: {error}"))?;
    let mut data = serde_json::Map::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue; };
        if key.is_empty() {
            continue;
        }
        data.insert(key.to_string(), Json::String(value.to_string()));
    }
    Ok(json!({
        "locale": "en_us",
        "entries": data.len(),
        "data": Json::Object(data),
    }))
}

fn collect_loot_items(value: &Json, out: &mut Vec<String>) {
    match value {
        Json::Object(map) => {
            if map.get("type").and_then(Json::as_str) == Some("item") {
                if let Some(name) = map.get("name").and_then(Json::as_str) {
                    if !out.iter().any(|seen| seen == name) {
                        out.push(name.to_string());
                    }
                }
            }
            for child in map.values() {
                collect_loot_items(child, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_loot_items(item, out);
            }
        }
        _ => {}
    }
}

/// Export the vanilla loot table JSON files (entity, chest and fishing tables)
/// with their pools intact, plus a per-table list of referenced item names for
/// deterministic verification. Block drops in 1.12.2 are Java methods and are
/// exported separately.
pub fn export_loot_tables(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut paths = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        if let Some(rest) = name.strip_prefix("assets/minecraft/loot_tables/") {
            if rest.ends_with(".json") {
                paths.push(rest.to_string());
            }
        }
    }
    paths.sort();
    let mut tables = Vec::new();
    let mut non_empty = 0usize;
    let mut referenced_items = std::collections::BTreeSet::new();
    for path in paths {
        let full = format!("assets/minecraft/loot_tables/{path}");
        let mut entry = archive.by_name(&full).map_err(|error| format!("read {full}: {error}"))?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|error| format!("read {full}: {error}"))?;
        let table: Json = serde_json::from_str(&text).map_err(|error| format!("parse {full}: {error}"))?;
        let pools = table.get("pools").and_then(Json::as_array).cloned().unwrap_or_default();
        if !pools.is_empty() {
            non_empty += 1;
        }
        let mut items = Vec::new();
        collect_loot_items(&table, &mut items);
        for item in &items {
            referenced_items.insert(item.clone());
        }
        tables.push(json!({
            "path": path,
            "pools": pools.len(),
            "items": items,
            "table": table,
        }));
    }
    Ok(json!({
        "tables": tables.len(),
        "nonEmpty": non_empty,
        "referencedItems": referenced_items.len(),
        "data": tables,
    }))
}

#[cfg(test)]
mod loot_table_tests {
    use super::*;
    #[test]
    fn loot_tables_export_all_82_with_anchors() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_loot_tables(Path::new(&jar_path)).expect("loot tables");
        assert_eq!(data["tables"], 82);
        assert_eq!(data["data"].as_array().map(Vec::len), Some(82));
        let rows = data["data"].as_array().unwrap();
        let mineshaft = rows.iter().find(|row| row["path"] == "chests/abandoned_mineshaft.json").expect("mineshaft");
        assert_eq!(mineshaft["pools"], 3);
        assert_eq!(mineshaft["table"]["pools"].as_array().map(Vec::len), Some(3));
        let fish = rows.iter().find(|row| row["path"] == "gameplay/fishing/fish.json").expect("fish");
        assert!(fish["items"].as_array().unwrap().iter().any(|item| item == "minecraft:fish"));
        let bat = rows.iter().find(|row| row["path"] == "entities/bat.json").expect("bat");
        assert_eq!(bat["pools"], 0);
        assert_eq!(bat["table"], json!({}));
    }
}
