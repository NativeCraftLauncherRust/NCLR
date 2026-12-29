//! 1.12.2 potion types, mob effects and brewing recipes from the export.
//!
//! Potion identity is stored in the vanilla `tag.Potion` string, and active
//! mob effects use the vanilla `ActiveEffects` NBT list (`Id`, `Amplifier`,
//! `Duration`), so brewed potions and saved players stay 1.12.2-compatible.

use crate::inventory::ItemStack;
use crate::nbt::{self, Tag};
use crate::player::Player;
use crate::registry::Registry;
use serde::Deserialize;
use std::fs;
use std::path::Path;

pub const EFFECT_SPEED: i32 = 1;
pub const EFFECT_SLOWNESS: i32 = 2;
pub const EFFECT_HASTE: i32 = 3;
pub const EFFECT_MINING_FATIGUE: i32 = 4;
pub const EFFECT_STRENGTH: i32 = 5;
pub const EFFECT_INSTANT_HEALTH: i32 = 6;
pub const EFFECT_INSTANT_DAMAGE: i32 = 7;
pub const EFFECT_JUMP_BOOST: i32 = 8;
pub const EFFECT_REGENERATION: i32 = 10;
pub const EFFECT_RESISTANCE: i32 = 11;
pub const EFFECT_FIRE_RESISTANCE: i32 = 12;
pub const EFFECT_WATER_BREATHING: i32 = 13;
pub const EFFECT_NIGHT_VISION: i32 = 16;
pub const EFFECT_HUNGER: i32 = 17;
pub const EFFECT_WEAKNESS: i32 = 18;
pub const EFFECT_POISON: i32 = 19;
pub const EFFECT_WITHER: i32 = 20;
pub const EFFECT_ABSORPTION: i32 = 22;
pub const EFFECT_SATURATION: i32 = 23;

pub const EFFECT_NAMES: &[(i32, &str, &str)] = &[
    (1, "speed", "effect.moveSpeed"),
    (2, "slowness", "effect.moveSlowdown"),
    (3, "haste", "effect.digSpeed"),
    (4, "mining_fatigue", "effect.digSlowDown"),
    (5, "strength", "effect.damageBoost"),
    (6, "instant_health", "effect.heal"),
    (7, "instant_damage", "effect.harm"),
    (8, "jump_boost", "effect.jump"),
    (9, "nausea", "effect.confusion"),
    (10, "regeneration", "effect.regeneration"),
    (11, "resistance", "effect.resistance"),
    (12, "fire_resistance", "effect.fireResistance"),
    (13, "water_breathing", "effect.waterBreathing"),
    (14, "invisibility", "effect.invisibility"),
    (15, "blindness", "effect.blindness"),
    (16, "night_vision", "effect.nightVision"),
    (17, "hunger", "effect.hunger"),
    (18, "weakness", "effect.weakness"),
    (19, "poison", "effect.poison"),
    (20, "wither", "effect.wither"),
    (21, "health_boost", "effect.healthBoost"),
    (22, "absorption", "effect.absorption"),
    (23, "saturation", "effect.saturation"),
    (24, "glowing", "effect.glowing"),
    (25, "levitation", "effect.levitation"),
    (26, "luck", "effect.luck"),
    (27, "unluck", "effect.unluck"),
];

pub fn localized_to_id(localized: &str) -> Option<i32> {
    EFFECT_NAMES.iter().find(|(_, _, loc)| *loc == localized).map(|(id, _, _)| *id)
}

pub fn id_to_name(id: i32) -> &'static str {
    EFFECT_NAMES.iter().find(|(effect_id, _, _)| *effect_id == id).map(|(_, name, _)| *name).unwrap_or("unknown")
}

pub fn name_to_id(name: &str) -> Option<i32> {
    let name = strip_ns(name);
    EFFECT_NAMES.iter().find(|(_, effect_name, _)| *effect_name == name).map(|(id, _, _)| *id)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PotionEffectDef {
    #[serde(default)]
    pub effect: String,
    #[serde(default)]
    pub duration: i32,
    #[serde(default)]
    pub amplifier: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PotionType {
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub instant: bool,
    #[serde(default)]
    pub effects: Vec<PotionEffectDef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrewingMix {
    pub ingredient: String,
    pub input: String,
    pub output: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrewingConversion {
    pub ingredient: String,
    pub input_item: String,
    pub output_item: String,
}

#[derive(Debug, Clone, Default)]
pub struct PotionTables {
    pub potions: Vec<PotionType>,
    pub mixes: Vec<BrewingMix>,
    pub conversions: Vec<BrewingConversion>,
    pub ingredients: Vec<String>,
}

impl PotionTables {
    pub fn potion(&self, name: &str) -> Option<&PotionType> {
        let name = strip_ns(name);
        self.potions.iter().find(|potion| strip_ns(&potion.name) == name)
    }

    pub fn is_ingredient(&self, item_name: &str) -> bool {
        let item_name = strip_ns(item_name);
        self.ingredients.iter().any(|ing| strip_ns(ing) == item_name)
            || self.mixes.iter().any(|m| strip_ns(&m.ingredient) == item_name)
            || self.conversions.iter().any(|c| strip_ns(&c.ingredient) == item_name)
    }
}

#[derive(Debug, Deserialize)]
struct PotionTypesFile {
    #[serde(default)]
    data: Vec<PotionType>,
}

#[derive(Debug, Deserialize)]
struct BrewingRecipesFile {
    #[serde(default, rename = "mixData")]
    mixes: Vec<BrewingMix>,
    #[serde(default, rename = "conversionData")]
    conversions: Vec<BrewingConversion>,
    #[serde(default, rename = "ingredientData")]
    ingredient_data: Vec<String>,
}

pub fn strip_ns(name: &str) -> &str {
    let name = name.split_once(':').map(|(_, rest)| rest).unwrap_or(name);
    name.trim_start_matches("minecraft:")
}

fn clean_resource(raw: &str) -> String {
    // Exported entries may carry a metadata prefix such as "0:minecraft:potion".
    let raw = raw.split_once(':').and_then(|(head, rest)| {
        if head.chars().all(|c| c.is_ascii_digit()) { Some(rest) } else { None }
    }).unwrap_or(raw);
    strip_ns(raw).to_string()
}

pub fn load_potion_tables(root: &Path) -> PotionTables {
    let mut tables = PotionTables::default();
    if let Ok(raw) = fs::read_to_string(root.join("potion-types.json")) {
        if let Ok(file) = serde_json::from_str::<PotionTypesFile>(&raw) {
            tables.potions = file.data;
        }
    }
    if let Ok(raw) = fs::read_to_string(root.join("brewing-recipes.json")) {
        if let Ok(file) = serde_json::from_str::<BrewingRecipesFile>(&raw) {
            tables.mixes = file.mixes.into_iter().map(|m| BrewingMix {
                ingredient: clean_resource(&m.ingredient),
                input: clean_resource(&m.input),
                output: clean_resource(&m.output),
            }).collect();
            tables.conversions = file.conversions.into_iter().map(|c| BrewingConversion {
                ingredient: clean_resource(&c.ingredient),
                input_item: clean_resource(&c.input_item),
                output_item: clean_resource(&c.output_item),
            }).collect();
            tables.ingredients = file.ingredient_data.iter().map(|s| clean_resource(s)).collect();
        }
    }
    tables
}

/// Set (or replace) the vanilla `Potion` string on an item stack, preserving
/// all other NBT keys such as enchantments or custom names.
pub fn set_potion(stack: &mut ItemStack, potion_name: &str) {
    let mut root = stack
        .nbt
        .as_ref()
        .and_then(|bytes| nbt::read_root(bytes).ok().map(|(_, tag)| tag))
        .unwrap_or_else(Tag::compound);
    root.insert("Potion", Tag::String(format!("minecraft:{}", strip_ns(potion_name))));
    stack.nbt = Some(nbt::write_root("", &root));
}

/// Potion type stored in an item stack. Reads `tag.Potion` first; legacy
/// items without NBT fall back to the numeric metadata when it matches a type.
pub fn potion_name(stack: &ItemStack, registry: &Registry) -> Option<String> {
    if let Some(bytes) = stack.nbt.as_ref() {
        if let Ok((_, root)) = nbt::read_root(bytes) {
            if let Some(name) = root.get("Potion").and_then(|tag| tag.as_str()) {
                return Some(strip_ns(name).to_string());
            }
        }
    }
    registry.potion_tables.potions.iter().find(|p| p.id == stack.meta as i32).map(|p| strip_ns(&p.name).to_string())
}

pub fn make_potion(registry: &Registry, item_name: &str, potion_name: &str, count: u8) -> Option<ItemStack> {
    let item_id = registry.item_id(item_name)?;
    let mut stack = ItemStack::new(item_id, count, 0);
    set_potion(&mut stack, potion_name);
    Some(stack)
}

pub fn effect_id_from_def(def: &PotionEffectDef) -> Option<i32> {
    if def.effect.is_empty() {
        return None;
    }
    if let Some(id) = localized_to_id(&def.effect) {
        return Some(id);
    }
    name_to_id(&def.effect)
}

fn apply_instant(player: &mut Player, effect_id: i32, amplifier: i32) {
    let amp = amplifier.max(0);
    if effect_id == EFFECT_INSTANT_HEALTH {
        let amount = (4.0 * (1u32 << amp.min(4)) as f32).min(player.max_health);
        player.health = (player.health + amount).min(player.max_health);
    } else if effect_id == EFFECT_INSTANT_DAMAGE {
        let amount = 6.0 * (1u32 << amp.min(4)) as f32;
        if !player.is_creative() && !player.is_spectator() {
            player.health = (player.health - amount).max(0.0);
            if player.health <= 0.0 {
                player.dead = true;
            }
            player.hurt_time = 10;
        }
    } else if effect_id == EFFECT_SATURATION {
        player.food_level = (player.food_level + 1 + amp * 2).min(20);
        player.saturation = (player.saturation + (1 + amp * 2) as f32).min(20.0);
    } else if effect_id == EFFECT_HUNGER {
        player.food_level = (player.food_level - (1 + amp * 2)).max(0);
    }
}

/// Apply a potion type (or splash/lingering result) to the player. Instant
/// effects resolve immediately; timed effects merge into `player.effects`.
pub fn apply_potion_to_player(player: &mut Player, registry: &Registry, potion_name: &str) -> bool {
    let Some(potion) = registry.potion_tables.potion(potion_name).cloned() else { return false; };
    let mut applied = !potion.effects.is_empty();
    for effect in potion.effects {
        let Some(id) = effect_id_from_def(&effect) else { continue; };
        if matches!(id, EFFECT_INSTANT_HEALTH | EFFECT_INSTANT_DAMAGE | EFFECT_SATURATION | EFFECT_HUNGER) {
            apply_instant(player, id, effect.amplifier);
        } else if effect.duration > 0 {
            player.add_effect(id, effect.duration, effect.amplifier);
        }
        applied = true;
    }
    applied
}

/// Encode active effects into the vanilla 1.12.2 `ActiveEffects` NBT list.
pub fn effects_to_nbt(player: &Player) -> Tag {
    let entries: Vec<Tag> = player.effects.iter().map(|effect| {
        let mut entry = Tag::compound();
        entry.insert("Id", Tag::Byte(effect.id as i8));
        entry.insert("Amplifier", Tag::Byte(effect.amplifier as i8));
        entry.insert("Duration", Tag::Int(effect.duration));
        entry
    }).collect();
    Tag::List(entries)
}

pub fn effects_from_nbt(tag: &Tag) -> Vec<crate::player::ActiveEffect> {
    let Some(list) = tag.as_list() else { return Vec::new(); };
    list.iter().filter_map(|entry| {
        let id = entry.get("Id")?.as_i32()?;
        let amplifier = entry.get("Amplifier").and_then(|t| t.as_i32()).unwrap_or(0);
        let duration = entry.get("Duration").and_then(|t| t.as_i32()).unwrap_or(0);
        if duration > 0 { Some(crate::player::ActiveEffect { id, duration, amplifier }) } else { None }
    }).collect()
}
