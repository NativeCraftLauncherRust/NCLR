//! 1.12.2 recipe tables from the player's own client.jar.
//!
//! Crafting recipes are the jar's `assets/minecraft/recipes/*.json` files;
//! furnace recipes come from the `FurnaceRecipes` bytecode (see `states`).
//! Nothing from Mojang is stored in this crate: the output is derived from the
//! jar passed in at runtime.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde_json::{json, Value as Json};

use crate::states::export_smelting_recipes;

pub fn export_recipes(jar: &Path) -> Result<Json, String> {
    let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("read client.jar: {error}"))?;
    let mut rows = Vec::new();
    let mut shaped = 0usize;
    let mut shapeless = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| format!("client.jar entry {index}: {error}"))?;
        let entry_name = entry.name().map_err(|error| format!("client.jar entry {index} name: {error}"))?.to_string();
        let Some(rest) = entry_name.strip_prefix("assets/minecraft/recipes/") else { continue; };
        let Some(id) = rest.strip_suffix(".json") else { continue; };
        if id.contains('/') {
            continue;
        }
        let mut text = String::new();
        entry.read_to_string(&mut text)
            .map_err(|error| format!("read {entry_name}: {error}"))?;
        let recipe: Json = serde_json::from_str(&text)
            .map_err(|error| format!("parse {entry_name}: {error}"))?;
        let kind = recipe.get("type").and_then(Json::as_str).unwrap_or("");
        match kind {
            "crafting_shaped" => shaped += 1,
            "crafting_shapeless" => shapeless += 1,
            other => return Err(format!("{entry_name}: unsupported recipe type {other:?}")),
        }
        let result_item = recipe
            .get("result")
            .and_then(|result| result.get("item"))
            .and_then(Json::as_str)
            .ok_or_else(|| format!("{entry_name}: recipe result.item missing"))?;
        if result_item.is_empty() {
            return Err(format!("{entry_name}: empty recipe result.item"));
        }
        rows.push(json!({
            "id": id,
            "type": kind,
            "recipe": recipe,
        }));
    }
    rows.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
    let smelting = export_smelting_recipes(jar)?;
    let smelting_count = smelting["recipes"].as_u64().unwrap_or(0) as usize;
    Ok(json!({
        "crafting": rows.len(),
        "shaped": shaped,
        "shapeless": shapeless,
        "smelting": smelting_count,
        "data": rows,
        "smeltingData": smelting["data"],
    }))
}
