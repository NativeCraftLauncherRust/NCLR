//! 1.12.2 mob drops and experience values for the common vanilla mobs.

use crate::java_random::JavaRandom;

fn roll(random: &mut JavaRandom, min: i32, max: i32) -> u8 {
    if max <= min { return min.max(0) as u8; }
    (min + random.next_int_bound(max - min + 1)).max(0) as u8
}

fn push_drop(drops: &mut Vec<(&'static str, u8)>, random: &mut JavaRandom, item: &'static str, min: i32, max: i32) {
    let count = roll(random, min, max);
    if count > 0 { drops.push((item, count)); }
}

/// Returns `(item_name, count)` drops for a mob.
pub fn mob_drops(name: &str, random: &mut JavaRandom, looting: i32) -> Vec<(&'static str, u8)> {
    let looting_bonus = looting.max(0);
    let mut drops: Vec<(&'static str, u8)> = Vec::new();
    match name {
        "zombie" | "zombie_villager" | "husk" => {
            push_drop(&mut drops, random, "rotten_flesh", 1, 2 + looting_bonus);
            if random.next_float() < 0.025 { push_drop(&mut drops, random, "iron_ingot", 1, 1); }
            if random.next_float() < 0.025 { push_drop(&mut drops, random, "carrot", 1, 1); }
            if random.next_float() < 0.025 { push_drop(&mut drops, random, "potato", 1, 1); }
        }
        "skeleton" | "stray" | "wither_skeleton" => {
            push_drop(&mut drops, random, "bone", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "arrow", 0, 2 + looting_bonus);
            if name == "wither_skeleton" { push_drop(&mut drops, random, "coal", 0, 1); }
        }
        "creeper" => {
            push_drop(&mut drops, random, "gunpowder", 0, 2 + looting_bonus);
        }
        "spider" | "cave_spider" => {
            push_drop(&mut drops, random, "string", 0, 2 + looting_bonus);
            if name == "spider" { push_drop(&mut drops, random, "spider_eye", 0, 1 + looting_bonus); }
        }
        "enderman" => {
            push_drop(&mut drops, random, "ender_pearl", 0, 1 + looting_bonus);
        }
        "zombie_pigman" => {
            push_drop(&mut drops, random, "rotten_flesh", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "gold_nugget", 0, 1 + looting_bonus);
        }
        "blaze" => {
            push_drop(&mut drops, random, "blaze_rod", 0, 1 + looting_bonus);
        }
        "ghast" => {
            push_drop(&mut drops, random, "ghast_tear", 0, 1 + looting_bonus);
            push_drop(&mut drops, random, "gunpowder", 0, 1 + looting_bonus);
        }
        "slime" => {
            push_drop(&mut drops, random, "slime_ball", 0, 2 + looting_bonus);
        }
        "magma_cube" => {
            push_drop(&mut drops, random, "magma_cream", 0, 2 + looting_bonus);
        }
        "witch" => {
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "glowstone_dust", 1, 1); }
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "redstone", 1, 1); }
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "spider_eye", 1, 1); }
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "glass_bottle", 1, 1); }
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "stick", 1, 2); }
            if random.next_float() < 0.5 + 0.1 * looting_bonus as f32 { push_drop(&mut drops, random, "sugar", 1, 1); }
        }
        "guardian" | "elder_guardian" => {
            push_drop(&mut drops, random, "prismarine_shard", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "prismarine_crystals", 0, 1 + looting_bonus);
            if random.next_float() < 0.025 { push_drop(&mut drops, random, "fish", 1, 1); }
        }
        "cow" => {
            push_drop(&mut drops, random, "leather", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "beef", 1, 3 + looting_bonus);
        }
        "pig" => {
            push_drop(&mut drops, random, "porkchop", 1, 3 + looting_bonus);
        }
        "sheep" => {
            push_drop(&mut drops, random, "wool", 1, 1);
            push_drop(&mut drops, random, "mutton", 1, 2 + looting_bonus);
        }
        "chicken" => {
            push_drop(&mut drops, random, "feather", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "chicken", 1, 1);
        }
        "rabbit" => {
            push_drop(&mut drops, random, "rabbit_hide", 0, 1 + looting_bonus);
            if random.next_float() < 0.5 { push_drop(&mut drops, random, "rabbit", 1, 1); }
        }
        "squid" => {
            push_drop(&mut drops, random, "dye", 1, 3);
        }
        "mooshroom" => {
            push_drop(&mut drops, random, "leather", 0, 2 + looting_bonus);
            push_drop(&mut drops, random, "beef", 1, 3 + looting_bonus);
        }
        _ => {}
    }
    drops
}

/// Base mob XP reward (1.12.2 values for common hostile/passive mobs).
pub fn mob_xp(name: &str) -> i32 {
    match name {
        "zombie" | "zombie_villager" | "husk" | "skeleton" | "stray" | "creeper" | "spider" | "cave_spider" | "enderman" => 5,
        "wither_skeleton" | "blaze" | "witch" | "ghast" | "magma_cube" | "zombie_pigman" => 10,
        "slime" => 4,
        "ender_dragon" => 12000,
        "guardian" => 10,
        "elder_guardian" => 10,
        "cow" | "pig" | "sheep" | "chicken" | "rabbit" | "mooshroom" | "squid" => 1 + 2,
        _ => 0,
    }
}
