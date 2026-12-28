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
