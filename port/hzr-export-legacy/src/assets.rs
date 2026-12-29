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

/// Export every vanilla advancement definition from the client jar.
///
/// Each row keeps the original advancement JSON verbatim (criteria triggers,
/// requirements, rewards, parent and display) plus a few summary fields so
/// the native runtime can build the advancement tree and validate triggers
/// without re-parsing the jar's resource pack format.
pub fn export_advancements(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut paths = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        if let Some(rest) = name.strip_prefix("assets/minecraft/advancements/") {
            if rest.ends_with(".json") {
                paths.push(rest.to_string());
            }
        }
    }
    paths.sort();
    let mut rows = Vec::new();
    let mut roots = 0usize;
    let mut with_display = 0usize;
    let mut criteria_total = 0usize;
    let mut trigger_types = std::collections::BTreeSet::new();
    for path in paths {
        let full = format!("assets/minecraft/advancements/{path}");
        let mut entry = archive.by_name(&full).map_err(|error| format!("read {full}: {error}"))?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|error| format!("read {full}: {error}"))?;
        let advancement: Json = serde_json::from_str(&text).map_err(|error| format!("parse {full}: {error}"))?;
        let parent = advancement.get("parent").and_then(Json::as_str).map(str::to_string);
        if parent.is_none() {
            roots += 1;
        }
        let criteria = advancement.get("criteria").and_then(Json::as_object).cloned().unwrap_or_default();
        criteria_total += criteria.len();
        let mut triggers = Vec::new();
        for criterion in criteria.values() {
            if let Some(trigger) = criterion.get("trigger").and_then(Json::as_str) {
                trigger_types.insert(trigger.to_string());
                if !triggers.iter().any(|seen| seen == trigger) {
                    triggers.push(trigger.to_string());
                }
            }
        }
        triggers.sort();
        let requirements = advancement.get("requirements").cloned().unwrap_or_else(|| json!([]));
        let rewards = advancement.get("rewards").cloned().unwrap_or_else(|| json!({}));
        let reward_recipes = rewards.get("recipes").and_then(Json::as_array).map(Vec::len).unwrap_or(0);
        let reward_experience = rewards.get("experience").cloned().unwrap_or(Json::Null);
        let display = advancement.get("display").cloned().unwrap_or(Json::Null);
        let has_display = display.is_object();
        if has_display {
            with_display += 1;
        }
        let display_summary = if has_display {
            json!({
                "title": display.get("title").cloned().unwrap_or(Json::Null),
                "description": display.get("description").cloned().unwrap_or(Json::Null),
                "icon": display.get("icon").cloned().unwrap_or(Json::Null),
                "frame": display.get("frame").and_then(Json::as_str).unwrap_or("task"),
                "hidden": display.get("hidden").and_then(Json::as_bool).unwrap_or(false),
                "background": display.get("background").cloned().unwrap_or(Json::Null),
                "showToast": display.get("show_toast").and_then(Json::as_bool).unwrap_or(true),
                "announceToChat": display.get("announce_to_chat").and_then(Json::as_bool).unwrap_or(true),
            })
        } else {
            Json::Null
        };
        rows.push(json!({
            "path": path,
            "parent": parent,
            "root": parent.is_none(),
            "criteriaCount": criteria.len(),
            "criteriaTriggers": triggers,
            "requirements": requirements,
            "rewards": rewards,
            "rewardRecipes": reward_recipes,
            "rewardExperience": reward_experience,
            "displayPresent": has_display,
            "display": display_summary,
            "advancement": advancement,
        }));
    }
    Ok(json!({
        "advancements": rows.len(),
        "roots": roots,
        "withDisplay": with_display,
        "criteria": criteria_total,
        "triggerTypes": trigger_types.iter().collect::<Vec<_>>(),
        "data": rows,
    }))
}

fn normalize_blockstate_variant(
    value: &Json,
    models: &std::collections::BTreeMap<String, Json>,
    referenced: &mut std::collections::BTreeSet<String>,
    context: &str,
) -> Result<Vec<Json>, String> {
    let entries = match value {
        Json::Array(items) => items.clone(),
        other => vec![other.clone()],
    };
    if entries.is_empty() {
        return Err(format!("{context}: empty variant entry list"));
    }
    let mut out = Vec::new();
    for entry in entries {
        let object = entry.as_object().ok_or_else(|| format!("{context}: variant entry is not object"))?;
        let raw_model = object.get("model").and_then(Json::as_str).ok_or_else(|| format!("{context}: variant entry missing model"))?;
        let model = if let Some((_, rest)) = raw_model.split_once(':') {
            rest.to_string()
        } else if raw_model.starts_with("block/") {
            raw_model.to_string()
        } else {
            format!("block/{raw_model}")
        };
        if !models.contains_key(&model) {
            return Err(format!("{context}: variant references missing model {model} (raw {raw_model})"));
        }
        referenced.insert(model.clone());
        let x = object.get("x").and_then(Json::as_i64).unwrap_or(0);
        let y = object.get("y").and_then(Json::as_i64).unwrap_or(0);
        let uvlock = object.get("uvlock").and_then(Json::as_bool).unwrap_or(false);
        let weight = object.get("weight").and_then(Json::as_i64).unwrap_or(1);
        out.push(json!({
            "model": model,
            "x": x,
            "y": y,
            "uvlock": uvlock,
            "weight": weight,
        }));
    }
    Ok(out)
}

/// Export the vanilla blockstate files and the resolved model graph: parent
/// inheritance, merged/resolved texture variables, inherited elements, display
/// transforms and item-generated/entity-builtin markers.
pub fn export_block_models(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut model_paths = Vec::new();
    let mut blockstate_paths = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        if let Some(rest) = name.strip_prefix("assets/minecraft/models/") {
            if rest.ends_with(".json") {
                model_paths.push(rest.trim_end_matches(".json").to_string());
            }
        } else if let Some(rest) = name.strip_prefix("assets/minecraft/blockstates/") {
            if rest.ends_with(".json") {
                blockstate_paths.push(rest.trim_end_matches(".json").to_string());
            }
        }
    }
    model_paths.sort();
    blockstate_paths.sort();
    let mut models = std::collections::BTreeMap::<String, Json>::new();
    for path in &model_paths {
        let full = format!("assets/minecraft/models/{path}.json");
        let mut entry = archive.by_name(&full).map_err(|error| format!("read {full}: {error}"))?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|error| format!("read {full}: {error}"))?;
        let raw: Json = serde_json::from_str(&text).map_err(|error| format!("parse {full}: {error}"))?;
        models.insert(path.clone(), raw);
    }
    let mut failures = Vec::new();
    let mut builtin_parents = std::collections::BTreeSet::new();
    let mut model_rows = Vec::new();
    for (path, _) in &models {
        let mut chain: Vec<&Json> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut current = path.as_str();
        let mut builtin: Option<String> = None;
        loop {
            if !seen.insert(current.to_string()) {
                failures.push(format!("model {path}: parent cycle at {current}"));
                break;
            }
            let Some(node) = models.get(current) else {
                failures.push(format!("model {path}: unresolved parent {current}"));
                break;
            };
            chain.push(node);
            let Some(raw_parent) = node.get("parent").and_then(Json::as_str) else { break; };
            let parent = raw_parent.strip_prefix("minecraft:").unwrap_or(raw_parent);
            if parent.starts_with("builtin/") {
                builtin = Some(parent.to_string());
                builtin_parents.insert(parent.to_string());
                break;
            }
            current = parent;
        }
        if !failures.is_empty() && failures.last().map(|line| line.starts_with(&format!("model {path}:"))).unwrap_or(false) {
            continue;
        }
        let mut raw_textures = std::collections::BTreeMap::<String, String>::new();
        for node in chain.iter().rev() {
            if let Some(textures) = node.get("textures").and_then(Json::as_object) {
                for (key, value) in textures {
                    let Some(text) = value.as_str() else {
                        failures.push(format!("model {path}: texture {key} is not a string"));
                        continue;
                    };
                    raw_textures.insert(key.clone(), text.to_string());
                }
            }
        }
        let mut resolved_textures = serde_json::Map::new();
        for (key, raw_value) in &raw_textures {
            let mut current_value = raw_value.clone();
            let mut texture_seen = std::collections::BTreeSet::new();
            while let Some(variable) = current_value.strip_prefix('#') {
                if !texture_seen.insert(variable.to_string()) {
                    failures.push(format!("model {path}: texture cycle for {key} at #{variable}"));
                    break;
                }
                let Some(next) = raw_textures.get(variable) else {
                    // Abstract templates like block/cube_all intentionally leave
                    // variables such as #all for concrete child models to fill.
                    break;
                };
                current_value = next.clone();
            }
            if current_value.starts_with('#') {
                continue;
            }
            resolved_textures.insert(key.clone(), Json::String(current_value));
        }
        let elements = chain
            .iter()
            .find_map(|node| node.get("elements").and_then(Json::as_array).filter(|items| !items.is_empty()).map(|items| Json::Array(items.clone())))
            .unwrap_or(Json::Null);
        let element_count = elements.as_array().map(Vec::len).unwrap_or(0);
        let ambientocclusion = chain
            .iter()
            .find_map(|node| node.get("ambientocclusion").and_then(Json::as_bool))
            .unwrap_or(true);
        let display = chain
            .iter()
            .find_map(|node| node.get("display").filter(|value| !value.is_null()).cloned())
            .unwrap_or(Json::Null);
        let overrides = models.get(path).and_then(|node| node.get("overrides").cloned()).unwrap_or(Json::Null);
        let override_count = overrides.as_array().map(Vec::len).unwrap_or(0);
        let particle = resolved_textures.get("particle").cloned().unwrap_or(Json::Null);
        model_rows.push(json!({
            "path": path,
            "parent": models.get(path).and_then(|node| node.get("parent").cloned()).unwrap_or(Json::Null),
            "builtinParent": builtin.map(Json::String).unwrap_or(Json::Null),
            "textures": Json::Object(resolved_textures),
            "particleTexture": particle,
            "elements": elements,
            "elementCount": element_count,
            "ambientocclusion": ambientocclusion,
            "display": display,
            "overrides": overrides,
            "overrideCount": override_count,
        }));
    }
    let mut referenced_models = std::collections::BTreeSet::new();
    let mut variant_entries = 0usize;
    let mut multipart_parts = 0usize;
    let mut blockstate_rows = Vec::new();
    for path in &blockstate_paths {
        let full = format!("assets/minecraft/blockstates/{path}.json");
        let mut entry = archive.by_name(&full).map_err(|error| format!("read {full}: {error}"))?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(|error| format!("read {full}: {error}"))?;
        let raw: Json = serde_json::from_str(&text).map_err(|error| format!("parse {full}: {error}"))?;
        let variants = if let Some(variants) = raw.get("variants") {
            let object = variants.as_object().ok_or_else(|| format!("{full}: variants is not object"))?;
            let mut out = serde_json::Map::new();
            for (key, value) in object {
                match normalize_blockstate_variant(value, &models, &mut referenced_models, &format!("{full} variant {key}")) {
                    Ok(entries) => {
                        variant_entries += entries.len();
                        out.insert(key.clone(), Json::Array(entries));
                    }
                    Err(error) => failures.push(error),
                }
            }
            Json::Object(out)
        } else {
            Json::Null
        };
        let multipart = if let Some(parts) = raw.get("multipart") {
            let array = parts.as_array().ok_or_else(|| format!("{full}: multipart is not array"))?;
            let mut out = Vec::new();
            for (index, part) in array.iter().enumerate() {
                let when = part.get("when").cloned().unwrap_or(Json::Null);
                let apply_value = part.get("apply").ok_or_else(|| format!("{full}: multipart {index} missing apply"))?;
                match normalize_blockstate_variant(apply_value, &models, &mut referenced_models, &format!("{full} multipart {index}")) {
                    Ok(apply) => {
                        multipart_parts += 1;
                        out.push(json!({ "when": when, "apply": apply }));
                    }
                    Err(error) => failures.push(error),
                }
            }
            Json::Array(out)
        } else {
            Json::Null
        };
        if variants.is_null() && multipart.is_null() {
            failures.push(format!("{full}: blockstate has neither variants nor multipart"));
        }
        blockstate_rows.push(json!({
            "path": path,
            "variants": variants,
            "multipart": multipart,
        }));
    }
    Ok(json!({
        "models": model_rows.len(),
        "blockstates": blockstate_rows.len(),
        "referencedModels": referenced_models.len(),
        "variantEntries": variant_entries,
        "multipartParts": multipart_parts,
        "builtinParents": builtin_parents.iter().collect::<Vec<_>>(),
        "failureCount": failures.len(),
        "failures": failures,
        "modelData": model_rows,
        "blockstateData": blockstate_rows,
    }))
}

#[cfg(test)]
mod advancement_tests {
    use super::*;
    #[test]
    fn advancements_export_all_488_with_tree_anchors() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_advancements(Path::new(&jar_path)).expect("advancements");
        assert_eq!(data["advancements"], 488);
        assert_eq!(data["data"].as_array().map(Vec::len), Some(488));
        assert_eq!(data["roots"], 6);
        assert_eq!(data["withDisplay"], 55);
        assert_eq!(data["criteria"], 1093);
        assert_eq!(data["triggerTypes"].as_array().map(Vec::len), Some(27));
        let rows = data["data"].as_array().unwrap();
        let story_root = rows.iter().find(|row| row["path"] == "story/root.json").expect("story root");
        assert_eq!(story_root["root"], true);
        assert_eq!(story_root["parent"], serde_json::Value::Null);
        assert_eq!(story_root["criteriaCount"], 1);
        assert_eq!(story_root["criteriaTriggers"], json!(["minecraft:inventory_changed"]));
        assert_eq!(story_root["requirements"], json!([]));
        assert_eq!(story_root["display"]["frame"], "task");
        assert_eq!(story_root["display"]["title"]["translate"], "advancements.story.root.title");
        assert_eq!(story_root["display"]["background"], "minecraft:textures/gui/advancements/backgrounds/stone.png");
        let all_effects = rows.iter().find(|row| row["path"] == "nether/all_effects.json").expect("all effects");
        assert_eq!(all_effects["display"]["frame"], "challenge");
        assert_eq!(all_effects["display"]["hidden"], true);
        assert_eq!(all_effects["rewardExperience"], 1000);
        assert_eq!(all_effects["criteriaTriggers"], json!(["minecraft:effects_changed"]));
        let recipes_root = rows.iter().find(|row| row["path"] == "recipes/root.json").expect("recipes root");
        assert_eq!(recipes_root["displayPresent"], false);
        assert_eq!(recipes_root["criteriaTriggers"], json!(["minecraft:impossible"]));
        assert_eq!(recipes_root["rewards"], json!({}));
        let bred = rows.iter().find(|row| row["path"] == "husbandry/bred_all_animals.json").expect("bred all");
        assert_eq!(bred["display"]["frame"], "challenge");
        assert_eq!(bred["rewardExperience"], 100);
        assert_eq!(bred["advancement"]["display"]["icon"]["item"], "minecraft:golden_carrot");
        assert_eq!(data["triggerTypes"].as_array().unwrap().iter().any(|v| v == "minecraft:inventory_changed"), true);
    }
}


#[allow(dead_code)]
#[derive(Debug, Clone)]
enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    Str(String),
    List(Vec<Nbt>),
    Compound(std::collections::BTreeMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if self.pos.checked_add(count).map(|end| end > self.data.len()).unwrap_or(true) {
            return Err(format!("NBT truncated at offset {} needing {count} bytes", self.pos));
        }
        let bytes = &self.data[self.pos..self.pos + count];
        self.pos += count;
        Ok(bytes)
    }
    fn u8(&mut self) -> Result<u8, String> { Ok(self.take(1)?[0]) }
    fn i8(&mut self) -> Result<i8, String> { Ok(self.u8()? as i8) }
    fn i16(&mut self) -> Result<i16, String> { Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap())) }
    fn i32(&mut self) -> Result<i32, String> { Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap())) }
    fn i64(&mut self) -> Result<i64, String> { Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap())) }
    fn f32(&mut self) -> Result<f32, String> { Ok(f32::from_be_bytes(self.take(4)?.try_into().unwrap())) }
    fn f64(&mut self) -> Result<f64, String> { Ok(f64::from_be_bytes(self.take(8)?.try_into().unwrap())) }
    fn string(&mut self) -> Result<String, String> {
        let len = self.i16()?;
        if len < 0 {
            return Err(format!("NBT negative string length {len}"));
        }
        let bytes = self.take(len as usize)?;
        String::from_utf8(bytes.to_vec()).map_err(|error| format!("NBT non-UTF8 string: {error}"))
    }
    fn payload(&mut self, tag: u8, depth: usize) -> Result<Nbt, String> {
        if depth > 64 {
            return Err("NBT nesting too deep".into());
        }
        match tag {
            1 => Ok(Nbt::Byte(self.i8()?)),
            2 => Ok(Nbt::Short(self.i16()?)),
            3 => Ok(Nbt::Int(self.i32()?)),
            4 => Ok(Nbt::Long(self.i64()?)),
            5 => Ok(Nbt::Float(self.f32()?)),
            6 => Ok(Nbt::Double(self.f64()?)),
            7 => {
                let len = self.i32()?;
                if len < 0 {
                    return Err(format!("NBT negative byte array length {len}"));
                }
                Ok(Nbt::ByteArray((0..len).map(|_| self.i8()).collect::<Result<Vec<_>, _>>()?))
            }
            8 => Ok(Nbt::Str(self.string()?)),
            9 => {
                let item_tag = self.u8()?;
                let len = self.i32()?;
                if len < 0 {
                    return Err(format!("NBT negative list length {len}"));
                }
                let mut items = Vec::with_capacity(len.min(4096) as usize);
                for _ in 0..len {
                    items.push(self.payload(item_tag, depth + 1)?);
                }
                Ok(Nbt::List(items))
            }
            10 => {
                let mut fields = std::collections::BTreeMap::new();
                loop {
                    let field_tag = self.u8()?;
                    if field_tag == 0 {
                        break;
                    }
                    let name = self.string()?;
                    let value = self.payload(field_tag, depth + 1)?;
                    fields.insert(name, value);
                }
                Ok(Nbt::Compound(fields))
            }
            11 => {
                let len = self.i32()?;
                if len < 0 {
                    return Err(format!("NBT negative int array length {len}"));
                }
                Ok(Nbt::IntArray((0..len).map(|_| self.i32()).collect::<Result<Vec<_>, _>>()?))
            }
            12 => {
                let len = self.i32()?;
                if len < 0 {
                    return Err(format!("NBT negative long array length {len}"));
                }
                Ok(Nbt::LongArray((0..len).map(|_| self.i64()).collect::<Result<Vec<_>, _>>()?))
            }
            other => Err(format!("NBT unknown tag {other}")),
        }
    }
}

fn parse_nbt_root(data: &[u8]) -> Result<Nbt, String> {
    let mut reader = NbtReader { data, pos: 0 };
    let tag = reader.u8()?;
    if tag != 10 {
        return Err(format!("NBT root tag is {tag}, expected compound"));
    }
    let _name = reader.string()?;
    reader.payload(tag, 0)
}

impl Nbt {
    fn get(&self, name: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(fields) => fields.get(name),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::Str(value) => Some(value),
            _ => None,
        }
    }
    fn as_i32(&self) -> Option<i32> {
        match self {
            Nbt::Int(value) => Some(*value),
            Nbt::Short(value) => Some(*value as i32),
            Nbt::Byte(value) => Some(*value as i32),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Nbt::Double(value) => Some(*value),
            Nbt::Float(value) => Some(*value as f64),
            _ => None,
        }
    }
    fn as_list(&self) -> Option<&[Nbt]> {
        match self {
            Nbt::List(items) => Some(items),
            _ => None,
        }
    }
    fn as_compound(&self) -> Option<&std::collections::BTreeMap<String, Nbt>> {
        match self {
            Nbt::Compound(fields) => Some(fields),
            _ => None,
        }
    }
}

fn nbt_int_list(value: &Nbt, len: usize, context: &str) -> Result<Vec<i32>, String> {
    let items = value.as_list().ok_or_else(|| format!("{context}: expected list"))?;
    if items.len() != len {
        return Err(format!("{context}: expected {len} ints, got {}", items.len()));
    }
    items.iter().map(|item| item.as_i32().ok_or_else(|| format!("{context}: non-int list item"))).collect()
}

fn nbt_double_list(value: &Nbt, len: usize, context: &str) -> Result<Vec<f64>, String> {
    let items = value.as_list().ok_or_else(|| format!("{context}: expected double list"))?;
    if items.len() != len {
        return Err(format!("{context}: expected {len} doubles, got {}", items.len()));
    }
    items.iter().map(|item| item.as_f64().ok_or_else(|| format!("{context}: non-double list item"))).collect()
}

/// Export every vanilla 1.12.2 structure template from the client jar by
/// decoding its gzip-compressed NBT in Rust. Each row keeps the template size,
/// palette, block array, block entities, entities and a block-state histogram
/// so the native world generator can place structures without an NBT runtime.
pub fn export_structure_templates(jar: &Path) -> Result<Json, String> {
    use flate2::read::GzDecoder;
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut paths = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        if let Some(rest) = name.strip_prefix("assets/minecraft/structures/") {
            if rest.ends_with(".nbt") {
                paths.push(rest.to_string());
            }
        }
    }
    paths.sort();
    let mut rows = Vec::new();
    let mut total_blocks = 0usize;
    let mut total_non_air = 0usize;
    let mut total_block_entities = 0usize;
    let mut total_entities = 0usize;
    let mut total_palette_entries = 0usize;
    let mut folders = std::collections::BTreeMap::<String, usize>::new();
    for path in paths {
        let full = format!("assets/minecraft/structures/{path}");
        let mut entry = archive.by_name(&full).map_err(|error| format!("read {full}: {error}"))?;
        let mut compressed = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut compressed).map_err(|error| format!("read {full}: {error}"))?;
        let compressed_len = compressed.len();
        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut raw = Vec::new();
        decoder.read_to_end(&mut raw).map_err(|error| format!("gunzip {full}: {error}"))?;
        let root = parse_nbt_root(&raw).map_err(|error| format!("{full}: {error}"))?;
        let size = nbt_int_list(root.get("size").ok_or_else(|| format!("{full}: missing size"))?, 3, &format!("{full} size"))?;
        if size.iter().any(|value| *value <= 0) {
            return Err(format!("{full}: non-positive size {size:?}"));
        }
        let palette_items = root.get("palette").and_then(Nbt::as_list).ok_or_else(|| format!("{full}: missing palette"))?;
        let mut palette = Vec::new();
        let mut palette_signatures = Vec::new();
        for (index, item) in palette_items.iter().enumerate() {
            let name = item.get("Name").and_then(Nbt::as_str).ok_or_else(|| format!("{full}: palette[{index}] missing Name"))?;
            if !name.starts_with("minecraft:") {
                return Err(format!("{full}: palette[{index}] invalid name {name:?}"));
            }
            let mut properties = std::collections::BTreeMap::new();
            let mut signature = name.to_string();
            if let Some(props) = item.get("Properties").and_then(Nbt::as_compound) {
                let mut prop_sigs = Vec::new();
                for (key, value) in props {
                    let text = value.as_str().ok_or_else(|| format!("{full}: palette[{index}].{key} not string"))?;
                    properties.insert(key.clone(), Json::String(text.to_string()));
                    prop_sigs.push(format!("{key}={text}"));
                }
                if !prop_sigs.is_empty() {
                    signature = format!("{name}({})", prop_sigs.join(";"));
                }
            }
            palette_signatures.push(signature);
            palette.push(json!({
                "name": name,
                "properties": Json::Object(properties.into_iter().collect()),
            }));
        }
        let blocks_items = root.get("blocks").and_then(Nbt::as_list).ok_or_else(|| format!("{full}: missing blocks"))?;
        let mut blocks = Vec::new();
        let mut block_entities = Vec::new();
        let mut histogram = std::collections::BTreeMap::<String, usize>::new();
        let mut non_air = 0usize;
        for (index, block) in blocks_items.iter().enumerate() {
            let pos = nbt_int_list(block.get("pos").ok_or_else(|| format!("{full}: blocks[{index}] missing pos"))?, 3, &format!("{full} blocks[{index}] pos"))?;
            let state = block.get("state").and_then(Nbt::as_i32).ok_or_else(|| format!("{full}: blocks[{index}] missing state"))?;
            if state < 0 || state as usize >= palette.len() {
                return Err(format!("{full}: blocks[{index}] state {state} out of palette range {}", palette.len()));
            }
            let palette_name = palette_items[state as usize].get("Name").and_then(Nbt::as_str).unwrap_or("?");
            *histogram.entry(palette_name.to_string()).or_default() += 1;
            if palette_name != "minecraft:air" {
                non_air += 1;
            }
            blocks.push(json!([pos[0], pos[1], pos[2], state]));
            if let Some(nbt) = block.get("nbt").and_then(Nbt::as_compound) {
                let id = nbt.get("id").and_then(Nbt::as_str).unwrap_or("");
                let meta = nbt.get("metadata").and_then(Nbt::as_str).unwrap_or("");
                let name = nbt.get("name").and_then(Nbt::as_str).unwrap_or("");
                block_entities.push(json!({
                    "pos": [pos[0], pos[1], pos[2]],
                    "id": id,
                    "name": name,
                    "metadata": meta,
                }));
            }
        }
        let entities_items = root.get("entities").and_then(Nbt::as_list).map(|items| items.to_vec()).unwrap_or_default();
        let mut entities = Vec::new();
        for (index, entity) in entities_items.iter().enumerate() {
            let pos = nbt_double_list(entity.get("pos").ok_or_else(|| format!("{full}: entities[{index}] missing pos"))?, 3, &format!("{full} entities[{index}] pos"))?;
            let block_pos = nbt_int_list(entity.get("blockPos").ok_or_else(|| format!("{full}: entities[{index}] missing blockPos"))?, 3, &format!("{full} entities[{index}] blockPos"))?;
            let id = entity.get("nbt").and_then(|nbt| nbt.get("id")).and_then(Nbt::as_str).unwrap_or("");
            entities.push(json!({
                "pos": pos,
                "blockPos": block_pos,
                "id": id,
            }));
        }
        let author = root.get("author").and_then(Nbt::as_str).unwrap_or("").to_string();
        let version = root.get("version").and_then(Nbt::as_i32);
        let folder = path.split('/').next().unwrap_or("").to_string();
        *folders.entry(folder).or_default() += 1;
        total_blocks += blocks.len();
        total_non_air += non_air;
        total_block_entities += block_entities.len();
        total_entities += entities.len();
        total_palette_entries += palette.len();
        rows.push(json!({
            "path": path,
            "bytes": compressed_len,
            "nbtBytes": raw.len(),
            "size": size,
            "author": author,
            "version": version,
            "paletteCount": palette.len(),
            "palette": palette,
            "blockCount": blocks.len(),
            "nonAirBlocks": non_air,
            "blockEntityCount": block_entities.len(),
            "entityCount": entities.len(),
            "stateHistogram": Json::Object(histogram.into_iter().map(|(key, value)| (key, json!(value))).collect()),
            "blocks": blocks,
            "blockEntities": block_entities,
            "entities": entities,
        }));
    }
    Ok(json!({
        "structures": rows.len(),
        "blocks": total_blocks,
        "nonAirBlocks": total_non_air,
        "blockEntities": total_block_entities,
        "entities": total_entities,
        "paletteEntries": total_palette_entries,
        "folders": Json::Object(folders.into_iter().map(|(key, value)| (key, json!(value))).collect()),
        "data": rows,
    }))
}

#[cfg(test)]
mod structure_template_tests {
    use super::*;
    #[test]
    fn structure_templates_export_all_113_nbt_files_with_anchors() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_structure_templates(Path::new(&jar_path)).expect("structure templates");
        assert_eq!(data["structures"], 113);
        assert_eq!(data["data"].as_array().map(Vec::len), Some(113));
        assert_eq!(data["blocks"], 91067);
        assert_eq!(data["nonAirBlocks"], 23306);
        assert_eq!(data["blockEntities"], 195);
        assert_eq!(data["entities"], 2);
        assert_eq!(data["paletteEntries"], 1079);
        assert_eq!(data["folders"], json!({"endcity": 21, "fossils": 16, "igloo": 3, "mansion": 73}));
        let rows = data["data"].as_array().unwrap();
        let base = rows.iter().find(|row| row["path"] == "endcity/base_floor.nbt").expect("base floor");
        assert_eq!(base["size"], json!([10, 4, 10]));
        assert_eq!(base["paletteCount"], 7);
        assert_eq!(base["blockCount"], 400);
        assert_eq!(base["nonAirBlocks"], 150);
        assert_eq!(base["blockEntityCount"], 2);
        assert_eq!(base["entityCount"], 0);
        assert_eq!(base["author"], "jeb_");
        assert_eq!(base["version"], 1);
        assert_eq!(base["palette"][0], json!({"name": "minecraft:air", "properties": {}}));
        assert_eq!(base["stateHistogram"]["minecraft:air"], 250);
        assert_eq!(base["blocks"][0], json!([0, 0, 0, 0]));
        let ship = rows.iter().find(|row| row["path"] == "endcity/ship.nbt").expect("ship");
        assert_eq!(ship["size"], json!([13, 24, 29]));
        assert_eq!(ship["blockCount"], 9048);
        assert_eq!(ship["nonAirBlocks"], 935);
        assert_eq!(ship["blockEntityCount"], 10);
        assert_eq!(ship["paletteCount"], 24);
        let igloo = rows.iter().find(|row| row["path"] == "igloo/igloo_bottom.nbt").expect("igloo bottom");
        assert_eq!(igloo["size"], json!([7, 6, 9]));
        assert_eq!(igloo["blockCount"], 244);
        assert_eq!(igloo["nonAirBlocks"], 180);
        assert_eq!(igloo["blockEntityCount"], 5);
        assert_eq!(igloo["entityCount"], 2);
        assert_eq!(igloo["author"], "Searge_DP");
        let mansion = rows.iter().find(|row| row["path"] == "mansion/1x1_a1.nbt").expect("mansion 1x1");
        assert_eq!(mansion["size"], json!([7, 8, 7]));
        assert_eq!(mansion["blockCount"], 392);
        assert_eq!(mansion["nonAirBlocks"], 111);
        assert_eq!(mansion["author"], "Player63");
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_STRUCTURE_TEMPLATES") else { return; };
        let oracle_text = std::fs::read_to_string(&oracle_path).expect("read structure template oracle");
        let mut got = Vec::new();
        for row in rows {
            let size = row["size"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap().to_string()).collect::<Vec<_>>().join(",");
            let palette_sig = row["palette"].as_array().unwrap().iter().map(|item| {
                let name = item["name"].as_str().unwrap();
                let props = item["properties"].as_object().unwrap();
                if props.is_empty() {
                    name.to_string()
                } else {
                    let values = props.iter().map(|(key, value)| format!("{key}={}", value.as_str().unwrap())).collect::<Vec<_>>().join(";");
                    format!("{name}({values})")
                }
            }).collect::<Vec<_>>().join(",");
            let histogram = row["stateHistogram"].as_object().unwrap().iter().map(|(key, value)| format!("{key}:{}", value.as_u64().unwrap())).collect::<Vec<_>>().join(",");
            got.push(format!(
                "OK|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                row["path"].as_str().unwrap(),
                size,
                row["author"].as_str().unwrap(),
                row["version"].as_i64().map(|v| v.to_string()).unwrap_or_default(),
                palette_sig,
                row["paletteCount"],
                row["blockCount"],
                row["nonAirBlocks"],
                row["blockEntityCount"],
                row["entityCount"],
                row["bytes"],
                histogram,
            ));
        }
        let want: Vec<String> = oracle_text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "structure template mismatch at row {index}");
        }
        assert_eq!(got.len(), want.len(), "structure template row count mismatch");
    }
}

#[cfg(test)]
mod block_model_tests {
    use super::*;

    #[test]
    fn block_models_export_1595_models_and_407_blockstates() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_block_models(Path::new(&jar_path)).expect("block models");
        assert_eq!(data["models"], 1595);
        assert_eq!(data["blockstates"], 407);
        assert_eq!(data["referencedModels"], 783);
        assert_eq!(data["variantEntries"], 2062);
        assert_eq!(data["multipartParts"], 242);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        assert_eq!(data["builtinParents"], json!(["builtin/entity", "builtin/generated"]));
        let models = data["modelData"].as_array().expect("model rows");
        let stone = models.iter().find(|row| row["path"] == "block/stone").expect("block/stone");
        assert_eq!(stone["parent"], "block/cube_all");
        assert_eq!(stone["textures"]["all"], "blocks/stone");
        assert_eq!(stone["textures"]["particle"], "blocks/stone");
        assert_eq!(stone["textures"]["down"], "blocks/stone");
        assert_eq!(stone["particleTexture"], "blocks/stone");
        assert_eq!(stone["elementCount"], 1);
        assert_eq!(stone["ambientocclusion"], true);
        assert_eq!(stone["builtinParent"], serde_json::Value::Null);
        let sword = models.iter().find(|row| row["path"] == "item/diamond_sword").expect("diamond_sword");
        assert_eq!(sword["builtinParent"], "builtin/generated");
        assert_eq!(sword["textures"]["layer0"], "items/diamond_sword");
        assert_eq!(sword["elementCount"], 0);
        assert_eq!(sword["elements"], serde_json::Value::Null);
        assert!(sword["display"].is_object());
        let chest = models.iter().find(|row| row["path"] == "entity/chest/normal").or_else(|| models.iter().find(|row| row["builtinParent"] == "builtin/entity")).expect("entity builtin model");
        assert_eq!(chest["builtinParent"], "builtin/entity");
        let bow = models.iter().find(|row| row["path"] == "item/bow").expect("bow");
        assert_eq!(bow["overrideCount"], 3);
        assert_eq!(bow["overrides"][0]["predicate"]["pulling"], 1);
        assert_eq!(bow["overrides"][0]["model"], "item/bow_pulling_0");
        let blockstates = data["blockstateData"].as_array().expect("blockstate rows");
        let fence = blockstates.iter().find(|row| row["path"] == "oak_fence").or_else(|| blockstates.iter().find(|row| row["path"] == "fence")).expect("oak fence blockstate");
        assert!(fence["multipart"].is_array());
        assert!(fence["variants"].is_null());
        let stone_bs = blockstates.iter().find(|row| row["path"] == "stone").expect("stone blockstate");
        assert_eq!(stone_bs["variants"]["normal"][0]["model"], "block/stone");
        assert_eq!(stone_bs["variants"]["normal"][0]["x"], 0);
        assert_eq!(stone_bs["variants"]["normal"][0]["y"], 0);
        assert_eq!(stone_bs["variants"]["normal"][0]["uvlock"], false);
        assert_eq!(stone_bs["variants"]["normal"][0]["weight"], 1);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BLOCK_MODELS") else { return; };
        let oracle_text = std::fs::read_to_string(&oracle_path).expect("read block model oracle");
        let mut got = Vec::new();
        for row in models {
            let textures: Vec<String> = row["textures"].as_object().unwrap().iter().map(|(key, value)| format!("{key}={}", value.as_str().unwrap())).collect();
            got.push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}",
                row["path"].as_str().unwrap(),
                row["parent"].as_str().unwrap_or(""),
                row["builtinParent"].as_str().unwrap_or(""),
                textures.join(","),
                row["elementCount"],
                row["ambientocclusion"],
                !row["display"].is_null(),
                row["overrideCount"],
            ));
        }
        let want: Vec<String> = oracle_text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "model mismatch at row {index}");
        }
        assert_eq!(got.len(), want.len(), "model row count mismatch");
    }
}
