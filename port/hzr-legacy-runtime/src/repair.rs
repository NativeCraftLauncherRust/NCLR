//! 1.12.2 anvil combination rules: durability repair, material repair and
//! enchantment merging. Pure functions over `ItemStack` + registry tables.

use crate::enchant;
use crate::inventory::ItemStack;
use crate::registry::Registry;

fn repair_material(first_name: &str) -> Option<&'static str> {
    let suffix_tool = |name: &str| name.ends_with("_sword") || name.ends_with("_pickaxe") || name.ends_with("_axe") || name.ends_with("_shovel") || name.ends_with("_hoe");
    if suffix_tool(first_name) {
        if first_name.starts_with("wooden_") { return Some("planks"); }
        if first_name.starts_with("stone_") { return Some("cobblestone"); }
        if first_name.starts_with("iron_") { return Some("iron_ingot"); }
        if first_name.starts_with("golden_") { return Some("gold_ingot"); }
        if first_name.starts_with("diamond_") { return Some("diamond"); }
    }
    if first_name.ends_with("_helmet") || first_name.ends_with("_chestplate") || first_name.ends_with("_leggings") || first_name.ends_with("_boots") {
        if first_name.starts_with("leather_") { return Some("leather"); }
        if first_name.starts_with("chainmail_") || first_name.starts_with("iron_") { return Some("iron_ingot"); }
        if first_name.starts_with("golden_") { return Some("gold_ingot"); }
        if first_name.starts_with("diamond_") { return Some("diamond"); }
    }
    match first_name {
        "bow" | "fishing_rod" => Some("string"),
        _ => None,
    }
}

/// Merge enchantments from `second` into `out`, returning the extra XP cost.
fn merge_enchantments(out: &mut ItemStack, second: &ItemStack, registry: &Registry) -> i32 {
    let mut list = enchant::enchantments(out);
    let mut cost = 0;
    for (id, level) in enchant::enchantments(second) {
        let Some(def) = registry.enchantments.iter().find(|e| e.id == id) else { continue; };
        let max = def.max_level.max(1);
        let level = level.clamp(1, max);
        if let Some(existing) = list.iter_mut().find(|(eid, _)| *eid == id) {
            if level > existing.1 {
                cost += (level - existing.1) * 2;
                existing.1 = level;
            } else {
                cost += 1;
            }
        } else {
            list.push((id, level));
            cost += level * 2;
        }
    }
    if cost > 0 {
        enchant::set_enchantments(out, &list);
    }
    cost
}

/// Combine the left and right anvil slots. Returns the output stack and the
/// player XP level cost, or `None` when the two items cannot be combined.
pub fn combine(first: &ItemStack, second: &ItemStack, registry: &Registry) -> Option<(ItemStack, i32)> {
    if first.is_empty() || second.is_empty() {
        return None;
    }
    let first_name = registry.item(first.item_id)?.name.clone();
    let second_name = registry.item(second.item_id)?.name.clone();
    let first_max = first.max_damage(registry) as u32;
    let second_max = second.max_damage(registry) as u32;

    // Same-item repair (durability) and enchantment merge.
    if first.item_id == second.item_id && first.meta != 0xfffe {
        let mut out = first.clone();
        out.count = 1;
        let mut cost = 0;
        if first_max > 0 {
            let left_damage = (first.meta as u32).min(first_max);
            let right_damage = (second.meta as u32).min(second_max.min(first_max));
            let left_remaining = first_max - left_damage;
            let right_remaining = second_max.min(first_max) - right_damage;
            if left_damage > 0 || right_damage > 0 {
                let bonus = first_max * 12 / 100;
                let repaired = (left_remaining + right_remaining + bonus).min(first_max);
                out.meta = (first_max - repaired) as u16;
                cost += 2;
            }
        }
        let enchant_cost = merge_enchantments(&mut out, second, registry);
        cost += enchant_cost;
        if cost > 0 {
            return Some((out, cost.max(1)));
        }
        return None;
    }

    // Enchanted book applied to an item (or turns a plain book into one).
    if second_name == "enchanted_book" {
        let mut out = first.clone();
        out.count = 1;
        if first_name == "book" {
            out.item_id = registry.item_id("enchanted_book")?;
        }
        let enchant_cost = merge_enchantments(&mut out, second, registry);
        if enchant_cost == 0 {
            return None;
        }
        return Some((out, (2 + enchant_cost).max(2)));
    }

    // Material repair: one unit restores 25% max durability.
    if first_max > 0 && repair_material(&first_name) == Some(second_name.as_str()) {
        let damage = (first.meta as u32).min(first_max);
        if damage == 0 {
            return None;
        }
        let repair = (first_max / 4).max(1);
        let mut out = first.clone();
        out.count = 1;
        out.meta = damage.saturating_sub(repair) as u16;
        return Some((out, 1));
    }

    // Non-damageable item with enchanted second handled above; nothing else.
    if second_max == 0 && enchant::enchantments(second).is_empty() {
        return None;
    }
    None
}
