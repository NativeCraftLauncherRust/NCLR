//! World/player persistence: `level.dat` (gzip NBT, vanilla 1.12.2 layout for
//! the standard fields) plus Anvil region files for loaded chunks.
//!
//! Extra NCLR-only data (block entities) is stored in a namespaced compound
//! under `Data.NCLR`; vanilla readers ignore unknown keys.

use crate::anvil;
use crate::containers::{Chest, Furnace, Sign, TileEntity};
use crate::game::LegacyGame;
use crate::inventory::ItemStack;
use crate::nbt::{self, Tag};
use crate::registry::BlockStateId;
use crate::world::BlockPos;
use std::fs;
use std::path::Path;

pub const SAVE_DATA_VERSION: i32 = 1343; // Minecraft 1.12.2 data version

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSummary {
    pub chunks_saved: usize,
    pub player_items: usize,
    pub block_entities: usize,
}

fn item_to_nbt(stack: &ItemStack) -> Tag {
    let mut item = Tag::compound();
    item.insert("id", Tag::Short(stack.item_id as i16));
    item.insert("Count", Tag::Byte(stack.count as i8));
    item.insert("Damage", Tag::Short(stack.meta as i16));
    if let Some(nbt_bytes) = &stack.nbt {
        if let Ok((_, tag)) = nbt::read_root(nbt_bytes) {
            item.insert("tag", tag);
        }
    }
    item
}

fn item_from_nbt(tag: &Tag) -> Option<ItemStack> {
    let item_id = tag.get("id")?.as_i32()?;
    if !(0..=4095).contains(&item_id) || item_id == 0 {
        return None;
    }
    let count = tag.get("Count").and_then(|t| t.as_i32()).unwrap_or(1);
    if count <= 0 {
        return None;
    }
    let meta = tag.get("Damage").and_then(|t| t.as_i32()).unwrap_or(0).clamp(0, 65535) as u16;
    let nbt = tag.get("tag").map(|child| nbt::write_root("", child));
    Some(ItemStack { item_id: item_id as u16, count: count.clamp(1, 127) as u8, meta, nbt })
}

fn inventory_list(game: &LegacyGame) -> Tag {
    let mut items = Vec::new();
    for (slot, stack) in game.inventory.slots.iter().enumerate() {
        if let Some(stack) = stack {
            if stack.is_empty() {
                continue;
            }
            let mut entry = item_to_nbt(stack);
            entry.insert("Slot", Tag::Byte(slot as i8));
            items.push(entry);
        }
    }
    for (index, slot) in game.inventory.armor.iter().enumerate() {
        if let Some(stack) = slot {
            if stack.is_empty() {
                continue;
            }
            let mut entry = item_to_nbt(stack);
            entry.insert("Slot", Tag::Byte((80 + index) as i8));
            items.push(entry);
        }
    }
    if let Some(stack) = &game.inventory.offhand {
        if !stack.is_empty() {
            let mut entry = item_to_nbt(stack);
            entry.insert("Slot", Tag::Byte(150u8 as i8));
            items.push(entry);
        }
    }
    Tag::List(items)
}

fn player_to_nbt(game: &LegacyGame) -> Tag {
    let p = &game.player;
    let mut tag = Tag::compound();
    tag.insert("Pos", Tag::List(vec![Tag::Double(p.pos[0]), Tag::Double(p.pos[1]), Tag::Double(p.pos[2])]));
    tag.insert(
        "Motion",
        Tag::List(vec![Tag::Double(p.velocity[0]), Tag::Double(p.velocity[1]), Tag::Double(p.velocity[2])]),
    );
    tag.insert("Rotation", Tag::List(vec![Tag::Float(p.yaw), Tag::Float(p.pitch)]));
    tag.insert("Health", Tag::Float(p.health));
    tag.insert("foodLevel", Tag::Int(p.food_level as i32));
    tag.insert("foodSaturationLevel", Tag::Float(p.saturation as f32));
    tag.insert("foodTickTimer", Tag::Int(0));
    tag.insert("playerGameType", Tag::Int(p.game_mode as i32));
    tag.insert("SelectedItemSlot", Tag::Int(game.inventory.selected_slot() as i32));
    tag.insert("Inventory", inventory_list(game));
    tag.insert("Dimension", Tag::Int(game.world.dimension));
    tag.insert("OnGround", Tag::Byte(i8::from(p.on_ground)));
    tag.insert("FallDistance", Tag::Float(p.fall_distance as f32));
    tag.insert("Air", Tag::Short(p.air_supply.clamp(0, 32767) as i16));
    tag.insert("Fire", Tag::Short(p.fire_ticks as i16));
    tag.insert("XpLevel", Tag::Int(0));
    tag.insert("XpP", Tag::Float(0.0));
    tag.insert("XpTotal", Tag::Int(0));
    tag.insert("Score", Tag::Int(0));
    tag.insert("SpawnX", Tag::Int(game.spawn_point.x));
    tag.insert("SpawnY", Tag::Int(game.spawn_point.y));
    tag.insert("SpawnZ", Tag::Int(game.spawn_point.z));
    tag
}

fn apply_player_nbt(game: &mut LegacyGame, tag: &Tag) -> Result<(), String> {
    let read_doubles = |key: &str| -> Option<[f64; 3]> {
        let list = tag.get(key)?.as_list()?;
        if list.len() != 3 {
            return None;
        }
        Some([list[0].as_f64()?, list[1].as_f64()?, list[2].as_f64()?])
    };
    if let Some(pos) = read_doubles("Pos") {
        game.player.pos = pos;
    }
    if let Some(motion) = read_doubles("Motion") {
        game.player.velocity = motion;
    }
    if let Some(rotation) = tag.get("Rotation").and_then(|t| t.as_list()) {
        if rotation.len() == 2 {
            if let (Some(yaw), Some(pitch)) = (rotation[0].as_f64(), rotation[1].as_f64()) {
                game.player.yaw = yaw as f32;
                game.player.pitch = pitch as f32;
            }
        }
    }
    if let Some(health) = tag.get("Health").and_then(|t| t.as_f64()) {
        game.player.health = health as f32;
        game.player.dead = game.player.health <= 0.0;
    }
    if let Some(food) = tag.get("foodLevel").and_then(|t| t.as_i32()) {
        game.player.food_level = food.clamp(0, 20);
    }
    if let Some(sat) = tag.get("foodSaturationLevel").and_then(|t| t.as_f64()) {
        game.player.saturation = sat.max(0.0) as f32;
    }
    if let Some(mode) = tag.get("playerGameType").and_then(|t| t.as_i32()) {
        game.player.game_mode = mode.clamp(0, 3) as u8;
    }
    if let Some(slot) = tag.get("SelectedItemSlot").and_then(|t| t.as_i32()) {
        game.inventory.set_selected(slot.clamp(0, 8) as usize);
    }
    if let Some(air) = tag.get("Air").and_then(|t| t.as_i32()) {
        game.player.air_supply = air.clamp(0, 300);
    }
    if let Some(fire) = tag.get("Fire").and_then(|t| t.as_i32()) {
        game.player.fire_ticks = fire.max(0);
    }
    if let Some(dimension) = tag.get("Dimension").and_then(|t| t.as_i32()) {
        game.world.dimension = dimension;
    }
    // Inventory: reset then load every stack.
    game.inventory = crate::inventory::Inventory::new();
    if let Some(list) = tag.get("Inventory").and_then(|t| t.as_list()) {
        for entry in list {
            let Some(stack) = item_from_nbt(entry) else { continue; };
            let slot = entry.get("Slot").and_then(|t| t.as_i32()).unwrap_or(0);
            match slot {
                0..=35 => game.inventory.slots[slot as usize] = Some(stack),
                80..=83 => game.inventory.armor[(slot - 80) as usize] = Some(stack),
                150 => game.inventory.offhand = Some(stack),
                _ => {}
            }
        }
    }
    if let Some(slot) = tag.get("SelectedItemSlot").and_then(|t| t.as_i32()) {
        game.inventory.set_selected(slot.clamp(0, 8) as usize);
    }
    Ok(())
}

fn tiles_to_nbt(game: &LegacyGame) -> Tag {
    let mut list = Vec::new();
    for (pos, tile) in &game.tiles {
        let mut entry = Tag::compound();
        entry.insert("X", Tag::Int(pos.x));
        entry.insert("Y", Tag::Int(pos.y));
        entry.insert("Z", Tag::Int(pos.z));
        match tile {
            TileEntity::Chest(chest) => {
                entry.insert("Type", Tag::String("chest".into()));
                let mut items = Vec::new();
                for (slot, stack) in chest.slots.iter().enumerate() {
                    if let Some(stack) = stack {
                        if stack.is_empty() {
                            continue;
                        }
                        let mut item = item_to_nbt(stack);
                        item.insert("Slot", Tag::Byte(slot as i8));
                        items.push(item);
                    }
                }
                entry.insert("Items", Tag::List(items));
            }
            TileEntity::Furnace(furnace) => {
                entry.insert("Type", Tag::String("furnace".into()));
                if let Some(input) = &furnace.input {
                    entry.insert("Input", item_to_nbt(input));
                }
                if let Some(fuel) = &furnace.fuel {
                    entry.insert("Fuel", item_to_nbt(fuel));
                }
                if let Some(output) = &furnace.output {
                    entry.insert("Output", item_to_nbt(output));
                }
                entry.insert("BurnTime", Tag::Short(furnace.burn_remaining.min(32767) as i16));
                entry.insert("BurnTotal", Tag::Short(furnace.burn_total.min(32767) as i16));
                entry.insert("CookTime", Tag::Short(furnace.cook_ticks as i16));
                entry.insert("Experience", Tag::Float(furnace.experience));
            }
            TileEntity::Sign(sign) => {
                entry.insert("Type", Tag::String("sign".into()));
                for (i, line) in sign.lines.iter().enumerate() {
                    entry.insert(&format!("Text{}", i + 1), Tag::String(line.clone()));
                }
            }
        }
        list.push(entry);
    }
    Tag::List(list)
}

fn tiles_from_nbt(list: &[Tag]) -> Vec<(BlockPos, TileEntity)> {
    let mut out = Vec::new();
    for entry in list {
        let (Some(x), Some(y), Some(z)) = (
            entry.get("X").and_then(|t| t.as_i32()),
            entry.get("Y").and_then(|t| t.as_i32()),
            entry.get("Z").and_then(|t| t.as_i32()),
        ) else {
            continue;
        };
        let pos = BlockPos::new(x, y, z);
        let kind = entry.get("Type").and_then(|t| t.as_str()).unwrap_or("");
        let tile = match kind {
            "chest" => {
                let mut chest = Chest::single();
                if let Some(items) = entry.get("Items").and_then(|t| t.as_list()) {
                    for item in items {
                        let slot = item.get("Slot").and_then(|t| t.as_i32()).unwrap_or(0);
                        if (0..27).contains(&slot) {
                            if let Some(stack) = item_from_nbt(item) {
                                chest.slots[slot as usize] = Some(stack);
                            }
                        }
                    }
                }
                TileEntity::Chest(chest)
            }
            "furnace" => {
                let mut furnace = Furnace::default();
                furnace.input = entry.get("Input").and_then(item_from_nbt);
                furnace.fuel = entry.get("Fuel").and_then(item_from_nbt);
                furnace.output = entry.get("Output").and_then(item_from_nbt);
                furnace.burn_remaining = entry.get("BurnTime").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as u32;
                furnace.burn_total = entry.get("BurnTotal").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as u32;
                furnace.cook_ticks = entry.get("CookTime").and_then(|t| t.as_i32()).unwrap_or(0).clamp(0, 200) as u16;
                furnace.experience = entry.get("Experience").and_then(|t| t.as_f64()).unwrap_or(0.0) as f32;
                TileEntity::Furnace(furnace)
            }
            "sign" => {
                let mut sign = Sign::default();
                for i in 0..4 {
                    if let Some(line) = entry.get(&format!("Text{}", i + 1)).and_then(|t| t.as_str()) {
                        sign.lines[i] = line.to_string();
                    }
                }
                TileEntity::Sign(sign)
            }
            _ => continue,
        };
        out.push((pos, tile));
    }
    out
}

fn level_data_to_nbt(game: &LegacyGame) -> Tag {
    let mut data = Tag::compound();
    data.insert("DataVersion", Tag::Int(SAVE_DATA_VERSION));
    data.insert("LevelName", Tag::String("Native 1.12.2".into()));
    data.insert("version", Tag::Int(19133));
    data.insert("RandomSeed", Tag::Long(game.world.seed));
    data.insert("Time", Tag::Long(game.world.world_time));
    data.insert("DayTime", Tag::Long(game.world.world_time % 24000));
    data.insert("GameType", Tag::Int(game.player.game_mode as i32));
    data.insert("MapFeatures", Tag::Byte(1));
    data.insert("hardcore", Tag::Byte(0));
    data.insert("raining", Tag::Byte(0));
    data.insert("thundering", Tag::Byte(0));
    data.insert("Difficulty", Tag::Byte(2));
    data.insert("SpawnX", Tag::Int(game.spawn_point.x));
    data.insert("SpawnY", Tag::Int(game.spawn_point.y));
    data.insert("SpawnZ", Tag::Int(game.spawn_point.z));
    data.insert("Player", player_to_nbt(game));
    let mut nclr = Tag::compound();
    nclr.insert("format", Tag::String("nclr-native-1.12.2".into()));
    nclr.insert("Tiles", tiles_to_nbt(game));
    nclr.insert("Ticks", Tag::Long(game.stats.ticks_played as i64));
    data.insert("NCLR", nclr);
    let mut root = Tag::compound();
    root.insert("Data", data);
    root
}

/// Save the whole world to `dir`: `level.dat` plus `region/*.mca`.
pub fn save_game(game: &LegacyGame, dir: &Path) -> Result<SaveSummary, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create save dir: {e}"))?;
    let root = level_data_to_nbt(game);
    let compressed = nbt::write_gzip_root("", &root)?;
    fs::write(dir.join("level.dat"), compressed).map_err(|e| format!("write level.dat: {e}"))?;
    let chunks_saved = anvil::save_world_chunks(&dir.join("region"), &game.world.chunks)?;
    let player_items = game.inventory.slots.iter().flatten().count()
        + game.inventory.armor.iter().flatten().count()
        + usize::from(game.inventory.offhand.is_some());
    Ok(SaveSummary { chunks_saved, player_items, block_entities: game.tiles.len() })
}

/// Load a world saved by `save_game` using the resource export at `export_dir`.
pub fn load_game(export_dir: &Path, dir: &Path) -> Result<LegacyGame, String> {
    let raw = fs::read(dir.join("level.dat")).map_err(|e| format!("read level.dat: {e}"))?;
    let (_, root) = nbt::read_gzip_root(&raw)?;
    let data = root.get("Data").ok_or("level.dat missing Data compound")?;
    let seed = data.get("RandomSeed").and_then(|t| t.as_i64()).unwrap_or(0);
    let mut game = LegacyGame::new(export_dir, seed)?;
    game.world.chunks.clear();
    let region_dir = dir.join("region");
    if region_dir.is_dir() {
        let mut paths: Vec<_> = fs::read_dir(&region_dir)
            .map_err(|e| format!("read region dir: {e}"))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "mca"))
            .collect();
        paths.sort();
        for path in paths {
            for chunk in anvil::read_region_file(&path)? {
                let pos = chunk.pos;
                game.world.load_region_chunk(pos, chunk);
            }
        }
    }
    if let Some(time) = data.get("Time").and_then(|t| t.as_i64()) {
        game.world.world_time = time;
    }
    if let Some(player) = data.get("Player") {
        apply_player_nbt(&mut game, player)?;
    } else {
        // Older/flat level.dat may store SpawnX/Y/Z at Data root.
        if let (Some(x), Some(y), Some(z)) = (
            data.get("SpawnX").and_then(|t| t.as_i32()),
            data.get("SpawnY").and_then(|t| t.as_i32()),
            data.get("SpawnZ").and_then(|t| t.as_i32()),
        ) {
            game.spawn_point = BlockPos::new(x, y, z);
        }
    }
    if let Some(spawn_x) = data.get("SpawnX").and_then(|t| t.as_i32()) {
        let spawn_y = data.get("SpawnY").and_then(|t| t.as_i32()).unwrap_or(game.spawn_point.y);
        let spawn_z = data.get("SpawnZ").and_then(|t| t.as_i32()).unwrap_or(game.spawn_point.z);
        game.spawn_point = BlockPos::new(spawn_x, spawn_y, spawn_z);
    }
    if let Some(nclr) = data.get("NCLR") {
        if let Some(tiles) = nclr.get("Tiles").and_then(|t| t.as_list()) {
            for (pos, tile) in tiles_from_nbt(tiles) {
                game.tiles.insert(pos, tile);
            }
        }
        if let Some(ticks) = nclr.get("Ticks").and_then(|t| t.as_i64()) {
            game.stats.ticks_played = ticks.max(0) as u64;
        }
    }
    // Ensure the player's chunk is loaded and the player is not stuck inside
    // terrain if the save came from an older generator.
    let _ = game.world.ensure_chunk(BlockPos::new(
        game.player.pos[0].floor() as i32,
        game.player.pos[1].floor() as i32,
        game.player.pos[2].floor() as i32,
    ).chunk());
    Ok(game)
}

/// Convenience reader for `level.dat` metadata without creating a full game.
pub fn read_level_summary(dir: &Path) -> Result<(String, i64, i32, usize), String> {
    let raw = fs::read(dir.join("level.dat")).map_err(|e| format!("read level.dat: {e}"))?;
    let (_, root) = nbt::read_gzip_root(&raw)?;
    let data = root.get("Data").ok_or("level.dat missing Data compound")?;
    let name = data.get("LevelName").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let seed = data.get("RandomSeed").and_then(|t| t.as_i64()).unwrap_or(0);
    let version = data.get("DataVersion").and_then(|t| t.as_i32()).unwrap_or(0);
    let tiles = data
        .get("NCLR")
        .and_then(|n| n.get("Tiles"))
        .and_then(|t| t.as_list())
        .map_or(0, |l| l.len());
    Ok((name, seed, version, tiles))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::PlayerInput;

    #[test]
    fn save_and_load_round_trip() {
        let Ok(export) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let export = Path::new(&export);
        let mut game = LegacyGame::new(export, 42).unwrap();
        game.give_starter_items();
        let pos = game.spawn_point;
        // Change blocks in a non-origin chunk and at spawn.
        let far = BlockPos::new(40, 70, -40);
        game.world.set_block(far, BlockStateId::from_parts(game.world.registry.block_id("gold_block").unwrap(), 0));
        game.world.set_block(BlockPos::new(pos.x, pos.y - 1, pos.z), BlockStateId::from_parts(game.world.registry.block_id("diamond_block").unwrap(), 0));
        // Add a chest with a diamond sword and a partially smelted furnace.
        let chest_pos = BlockPos::new(pos.x + 1, pos.y, pos.z);
        let mut chest = Chest::single();
        let sword = game.world.registry.item_id("diamond_sword").unwrap();
        chest.slots[5] = Some(ItemStack::new(sword, 1, 0));
        game.tiles.insert(chest_pos, TileEntity::Chest(chest));
        let furnace_pos = BlockPos::new(pos.x + 2, pos.y, pos.z);
        let iron_ore = game.world.registry.item_id("iron_ore").unwrap();
        let coal = game.world.registry.item_id("coal").unwrap();
        game.tiles.insert(furnace_pos, TileEntity::Furnace(Furnace {
            input: Some(ItemStack::new(iron_ore, 4, 0)),
            fuel: Some(ItemStack::new(coal, 2, 0)),
            output: Some(ItemStack::new(game.world.registry.item_id("iron_ingot").unwrap(), 1, 0)),
            burn_remaining: 124,
            burn_total: 1600,
            cook_ticks: 76,
            experience: 0.7,
        }));
        game.player.pos = [pos.x as f64 + 0.5, pos.y as f64 + 1.5, pos.z as f64 + 0.5];
        game.player.yaw = 123.0;
        game.player.pitch = -12.0;
        game.player.health = 17.0;
        game.player.food_level = 14;
        game.player.game_mode = 1;
        game.world.world_time = 12345;
        game.world.ensure_chunk(far.chunk());
        game.world.set_block(far, BlockStateId::from_parts(game.world.registry.block_id("gold_block").unwrap(), 0));
        game.tick(PlayerInput::default(), false);
        let expected_time = game.world.world_time;

        let dir = std::env::temp_dir().join(format!("hzr-save-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let summary = save_game(&game, &dir).unwrap();
        assert!(summary.chunks_saved > 0);
        assert!(summary.player_items > 0);
        assert!(dir.join("level.dat").is_file());
        assert!(fs::read_dir(dir.join("region")).unwrap().count() > 0);
        let (name, seed, version, tiles) = read_level_summary(&dir).unwrap();
        assert_eq!(name, "Native 1.12.2");
        assert_eq!(seed, 42);
        assert_eq!(version, 1343);
        assert_eq!(tiles, 2);

        // Also verify the raw level.dat is gzip NBT with vanilla-like keys.
        let raw = fs::read(dir.join("level.dat")).unwrap();
        let (_, root) = nbt::read_gzip_root(&raw).unwrap();
        let data = root.get("Data").unwrap();
        assert_eq!(data.get("RandomSeed").unwrap().as_i64(), Some(42));
        assert_eq!(data.get("GameType").unwrap().as_i32(), Some(1));
        assert!(data.get("Player").unwrap().get("Inventory").unwrap().as_list().unwrap().len() > 0);

        let mut loaded = load_game(export, &dir).unwrap();
        assert_eq!(loaded.world.seed, 42);
        assert_eq!(loaded.world.world_time, expected_time);
        assert_eq!(loaded.world.get_block(far).block_id(), loaded.world.registry.block_id("gold_block").unwrap());
        assert_eq!(loaded.world.get_block(BlockPos::new(pos.x, pos.y - 1, pos.z)).block_id(), loaded.world.registry.block_id("diamond_block").unwrap());
        assert!(loaded.player.health - 17.0 < 0.01 && 17.0 - loaded.player.health < 0.01);
        assert_eq!(loaded.player.food_level, 14);
        assert_eq!(loaded.player.game_mode, 1);
        assert_eq!(loaded.world.world_time, expected_time);
        let chest = loaded.tiles.get(&chest_pos).unwrap().chest().unwrap();
        assert_eq!(chest.slots[5].as_ref().unwrap().item_id, sword);
        let furnace = loaded.tiles.get(&furnace_pos).unwrap().furnace().unwrap();
        assert_eq!(furnace.input.as_ref().unwrap().count, 4);
        assert_eq!(furnace.burn_remaining, 123);
        assert_eq!(furnace.cook_ticks, 77);
        assert!((furnace.experience - 0.7).abs() < 0.001);
        let _ = summary;
        let _ = fs::remove_dir_all(&dir);
    }
}
