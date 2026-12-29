//! 1.12.2 enchantment table data and item `ench` NBT helpers.
//!
//! Enchantments are stored in the vanilla item `tag.ench` list (`id`, `lvl`
//! shorts), so saves stay compatible with 1.12.2 item NBT.

use crate::inventory::ItemStack;
use crate::java_random::JavaRandom;
use crate::nbt::{self, Tag};
use crate::registry::Registry;
use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnchantmentDef {
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub max_level: i32,
    #[serde(default)]
    pub min_level: i32,
    #[serde(default)]
    pub curse: bool,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub slots: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct EnchantmentsFile {
    #[serde(default)]
    data: Vec<EnchantmentDef>,
}

pub fn load_enchantments(root: &Path) -> Vec<EnchantmentDef> {
    let Ok(raw) = fs::read_to_string(root.join("enchantments.json")) else { return Vec::new(); };
    serde_json::from_str::<EnchantmentsFile>(&raw).map(|file| file.data).unwrap_or_default()
}

/// Read the vanilla `tag.ench` list from an item stack.
pub fn enchantments(stack: &ItemStack) -> Vec<(i32, i32)> {
    let Some(bytes) = stack.nbt.as_ref() else { return Vec::new(); };
    let Ok((_, root)) = nbt::read_root(bytes) else { return Vec::new(); };
    let Some(list) = root.get("ench").and_then(|tag| tag.as_list()) else { return Vec::new(); };
    list.iter()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_i32()?;
            let lvl = entry.get("lvl")?.as_i32()?;
            Some((id, lvl))
        })
        .collect()
}

/// Write the `ench` list back into the item's NBT compound, preserving any
/// other item tag keys.
pub fn set_enchantments(stack: &mut ItemStack, list: &[(i32, i32)]) {
    let mut root = stack
        .nbt
        .as_ref()
        .and_then(|bytes| nbt::read_root(bytes).ok().map(|(_, tag)| tag))
        .unwrap_or_else(Tag::compound);
    let entries: Vec<Tag> = list
        .iter()
        .map(|(id, lvl)| {
            let mut entry = Tag::compound();
            entry.insert("id", Tag::Short(*id as i16));
            entry.insert("lvl", Tag::Short(*lvl as i16));
            entry
        })
        .collect();
    root.insert("ench", Tag::List(entries));
    stack.nbt = Some(nbt::write_root("", &root));
}

pub fn enchantment_level(stack: &ItemStack, registry: &Registry, name: &str) -> i32 {
    let Some(id) = registry.enchantments.iter().find(|e| e.name == name || e.name.strip_prefix("minecraft:") == Some(name)).map(|e| e.id) else {
        return 0;
    };
    enchantments(stack).into_iter().find(|(eid, _)| *eid == id).map_or(0, |(_, lvl)| lvl)
}

/// Whether an item can receive table enchantments.
pub fn is_enchantable(stack: &ItemStack, registry: &Registry) -> bool {
    let Some(item) = registry.item(stack.item_id) else { return false; };
    item.damageable
        || item.armor.is_some()
        || item.sword.is_some()
        || item.name == "book"
        || item.name == "bow"
        || item.name == "fishing_rod"
}

fn kind_matches(ench: &EnchantmentDef, stack: &ItemStack, registry: &Registry) -> bool {
    let Some(item) = registry.item(stack.item_id) else { return false; };
    let kind = ench.kind.as_str();
    if item.armor.is_some() {
        return kind.contains("ARMOR");
    }
    if item.sword.is_some() {
        return kind == "WEAPON" || kind == "DAMAGE" || kind == "LOOT";
    }
    if item.name == "bow" {
        return kind == "BOW";
    }
    if item.name == "fishing_rod" {
        return kind == "FISHING_ROD";
    }
    if item.damageable {
        return kind == "DIGGER" || kind == "WEAPON" || kind == "LOOT";
    }
    true
}

/// Roll one random eligible enchantment for `stack`, merge it into the item's
/// `ench` list, and return `(display name, level)`.
pub fn enchant_random(
    stack: &mut ItemStack,
    registry: &Registry,
    cost: i32,
    random: &mut JavaRandom,
) -> Option<(String, i32)> {
    if !is_enchantable(stack, registry) || registry.enchantments.is_empty() {
        return None;
    }
    let mut pool: Vec<&EnchantmentDef> = registry
        .enchantments
        .iter()
        .filter(|ench| !ench.curse && ench.max_level > 0 && ench.min_level <= cost && kind_matches(ench, stack, registry))
        .collect();
    if pool.is_empty() {
        pool = registry.enchantments.iter().filter(|ench| !ench.curse && ench.max_level > 0).collect();
    }
    if pool.is_empty() {
        return None;
    }
    let chosen = pool[random.next_int_bound(pool.len() as i32) as usize];
    let roll = 1 + random.next_int_bound(cost.clamp(1, chosen.max_level.max(1)));
    let level = roll.clamp(1, chosen.max_level.max(1));
    let mut list = enchantments(stack);
    if let Some(existing) = list.iter_mut().find(|(id, _)| *id == chosen.id) {
        existing.1 = existing.1.max(level);
    } else {
        list.push((chosen.id, level));
    }
    set_enchantments(stack, &list);
    Some((chosen.name.strip_prefix("minecraft:").unwrap_or(&chosen.name).to_string(), level))
}
