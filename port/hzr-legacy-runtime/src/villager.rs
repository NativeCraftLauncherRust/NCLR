//! 1.12.2 villager professions, career levels and trade offers generated from
//! the exported `villager-trades.json` table.

use crate::enchant;
use crate::inventory::ItemStack;
use crate::java_random::JavaRandom;
use crate::registry::Registry;
use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
struct PriceRange {
    #[serde(default)]
    min: i32,
    #[serde(default)]
    max: i32,
}

#[derive(Debug, Clone, Deserialize)]
struct StackSpec {
    item: String,
    #[serde(default = "default_count")]
    count: i32,
    #[serde(default)]
    meta: i32,
}

fn default_count() -> i32 { 1 }

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTrade {
    kind: String,
    #[serde(default)]
    item: Option<String>,
    #[serde(default)]
    price: Option<PriceRange>,
    #[serde(default)]
    stack: Option<StackSpec>,
    #[serde(default)]
    buy: Option<StackSpec>,
    #[serde(default)]
    buy_price: Option<PriceRange>,
    #[serde(default)]
    sell: Option<StackSpec>,
    #[serde(default)]
    sell_price: Option<PriceRange>,
    #[serde(default)]
    map: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawCareer {
    #[serde(default)]
    id: i32,
    #[serde(default)]
    levels: Vec<Vec<RawTrade>>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawProfession {
    #[serde(default)]
    id: i32,
    name: String,
    #[serde(default)]
    careers: Vec<RawCareer>,
}

#[derive(Debug, Clone, Deserialize)]
struct VillagerTradesFile {
    #[serde(default)]
    data: Vec<RawProfession>,
}

/// Runtime trade offer. Prices are fixed once generated for a villager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeOffer {
    /// Player gives `count` of `item` and receives one emerald.
    BuyItems { item: String, count: u8 },
    /// Player pays `emeralds` for `count` of `item` (meta optional).
    SellForEmeralds { emeralds: i32, item: String, count: u8, meta: u16, enchanted: bool },
    /// Player pays one emerald and receives `count` items (negative export price).
    SellBulkForEmerald { item: String, count: u8, meta: u16 },
    /// Player pays `buy_count` of `buy_item` plus `emeralds` for `sell_item`.
    ItemAndEmeralds { buy_item: String, buy_count: u8, emeralds: i32, sell_item: String, sell_count: u8, sell_meta: u16 },
    /// Enchanted book with a random enchantment.
    EnchantedBook { emeralds: i32 },
    /// Explorer/temple map purchase.
    TreasureMap { emeralds: i32, item: String },
}

#[derive(Debug, Clone)]
pub struct OfferSlot {
    pub trade: TradeOffer,
    /// Minimum villager level (0 novice .. 4 master) that unlocks the offer.
    pub min_level: i32,
}

#[derive(Debug, Clone, Default)]
pub struct VillagerData {
    pub profession: usize,
    pub career: usize,
    pub xp: i32,
    pub offers: Vec<OfferSlot>,
    pub uses: Vec<i32>,
    /// Deterministic seed used to roll offer prices for this villager.
    pub seed: i64,
}

impl VillagerData {
    pub const MAX_USES: i32 = 12;
    pub const LEVEL_XP: [i32; 5] = [0, 10, 70, 150, 250];

    pub fn level(&self) -> i32 {
        let mut level = 0;
        for (index, threshold) in Self::LEVEL_XP.iter().enumerate() {
            if self.xp >= *threshold { level = index as i32; }
        }
        level
    }
}

#[derive(Debug, Clone, Default)]
pub struct VillagerTables {
    professions: Vec<RawProfession>,
}

impl VillagerTables {
    pub fn is_empty(&self) -> bool { self.professions.is_empty() }
    pub fn count(&self) -> usize { self.professions.len() }

    pub fn profession_name(&self, index: usize) -> &str {
        self.professions.get(index).map(|p| p.name.as_str()).unwrap_or("none")
    }

    pub fn career_name(&self, profession: usize, career: usize) -> &str {
        let Some(p) = self.professions.get(profession) else { return "none"; };
        // Export career objects don't carry a name in all versions; use profession.
        let _ = career;
        p.name.as_str()
    }

    pub fn career_count(&self, profession: usize) -> usize {
        self.professions.get(profession).map_or(0, |p| p.careers.len().max(1))
    }
}

pub fn load_villager_tables(root: &Path) -> VillagerTables {
    let Ok(raw) = fs::read_to_string(root.join("villager-trades.json")) else { return VillagerTables::default(); };
    match serde_json::from_str::<VillagerTradesFile>(&raw) {
        Ok(file) => VillagerTables { professions: file.data },
        Err(_) => VillagerTables::default(),
    }
}

fn clean_item(raw: &str) -> String {
    raw.strip_prefix("minecraft:").unwrap_or(raw).to_string()
}

fn roll_range(range: &PriceRange, random: &mut JavaRandom) -> i32 {
    let (low, high) = if range.min <= range.max { (range.min, range.max) } else { (range.max, range.min) };
    if low == high { return low; }
    low + random.next_int_bound(high - low + 1)
}

fn convert_trade(raw: &RawTrade, min_level: i32, random: &mut JavaRandom, registry: &Registry) -> Option<OfferSlot> {
    let trade = match raw.kind.as_str() {
        "emerald_for_items" => {
            let item = clean_item(raw.item.as_deref()?);
            let amount = raw.price.as_ref().map(|p| roll_range(p, random).abs()).unwrap_or(1).max(1).min(64) as u8;
            TradeOffer::BuyItems { item, count: amount }
        }
        "item_for_emeralds" => {
            let stack = raw.stack.as_ref()?;
            let price = raw.price.as_ref().map(|p| roll_range(p, random)).unwrap_or(1);
            let item = clean_item(&stack.item);
            let count = stack.count.clamp(1, 64) as u8;
            let meta = stack.meta.clamp(0, 32767) as u16;
            if price < 0 {
                let amount = (count as i32 * price.abs()).clamp(1, 64) as u8;
                TradeOffer::SellBulkForEmerald { item, count: amount, meta }
            } else {
                TradeOffer::SellForEmeralds { emeralds: price.max(1), item, count, meta, enchanted: false }
            }
        }
        "enchanted_item_for_emeralds" => {
            let stack = raw.stack.as_ref()?;
            let price = raw.price.as_ref().map(|p| roll_range(p, random).abs()).unwrap_or(5).max(1);
            TradeOffer::SellForEmeralds {
                emeralds: price,
                item: clean_item(&stack.item),
                count: stack.count.clamp(1, 64) as u8,
                meta: stack.meta.clamp(0, 32767) as u16,
                enchanted: true,
            }
        }
        "enchanted_book_for_emeralds" => {
            let cost = 8 + random.next_int_bound(9) + min_level * 2;
            TradeOffer::EnchantedBook { emeralds: cost }
        }
        "item_and_emerald_to_item" => {
            let buy = raw.buy.as_ref()?;
            let sell = raw.sell.as_ref()?;
            let emeralds = raw.buy_price.as_ref().map(|p| roll_range(p, random).abs()).unwrap_or(1).max(1);
            TradeOffer::ItemAndEmeralds {
                buy_item: clean_item(&buy.item),
                buy_count: buy.count.clamp(1, 64) as u8,
                emeralds,
                sell_item: clean_item(&sell.item),
                sell_count: sell.count.clamp(1, 64) as u8,
                sell_meta: sell.meta.clamp(0, 32767) as u16,
            }
        }
        "treasure_map_for_emeralds" => {
            let emeralds = raw.price.as_ref().map(|p| roll_range(p, random).abs()).unwrap_or(10).max(1);
            let map_name = if registry.item_id("filled_map").is_some() { "filled_map" } else { "map" };
            let _ = &raw.map;
            TradeOffer::TreasureMap { emeralds, item: map_name.to_string() }
        }
        _ => return None,
    };
    Some(OfferSlot { trade, min_level })
}

/// Build the complete offer list for a profession/career (all levels 0..=4).
/// Offers stay fixed for the lifetime of the villager; higher villager levels
/// simply unlock more of them.
pub fn generate_offers(
    tables: &VillagerTables,
    profession: usize,
    career: usize,
    registry: &Registry,
    seed: i64,
) -> Vec<OfferSlot> {
    let Some(prof) = tables.professions.get(profession) else { return Vec::new(); };
    let Some(car) = prof.careers.get(career).or_else(|| prof.careers.first()) else { return Vec::new(); };
    let mut random = JavaRandom::new(seed);
    let mut offers = Vec::new();
    for (level_index, level_trades) in car.levels.iter().enumerate() {
        for raw in level_trades {
            if let Some(offer) = convert_trade(raw, level_index as i32, &mut random, registry) {
                offers.push(offer);
            }
        }
    }
    let _ = &car.id;
    offers
}

/// Initialize a fresh villager's profession/career and full offer list.
pub fn init_villager(profession: usize, career: usize, tables: &VillagerTables, registry: &Registry, seed: i64) -> VillagerData {
    let offers = generate_offers(tables, profession, career, registry, seed);
    let uses = vec![0; offers.len()];
    VillagerData { profession, career, xp: 0, offers, uses, seed }
}

/// Apply a random eligible enchantment to an item/bought item.
pub fn enchant_purchased(stack: &mut ItemStack, registry: &Registry, budget: i32, random: &mut JavaRandom) -> bool {
    if registry.enchantments.is_empty() { return false; }
    let pool: Vec<&crate::enchant::EnchantmentDef> = registry.enchantments.iter()
        .filter(|ench| !ench.curse && ench.max_level > 0)
        .collect();
    if pool.is_empty() { return false; }
    let chosen = pool[random.next_int_bound(pool.len() as i32) as usize];
    let level = 1 + random.next_int_bound(chosen.max_level.clamp(1, 1 + budget / 8).max(1));
    let mut list = enchant::enchantments(stack);
    if let Some(existing) = list.iter_mut().find(|(id, _)| *id == chosen.id) {
        existing.1 = existing.1.max(level);
    } else {
        list.push((chosen.id, level));
    }
    enchant::set_enchantments(stack, &list);
    true
}
