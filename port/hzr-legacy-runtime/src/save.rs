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
use crate::registry::{BlockStateId, Registry};
use crate::world::{BlockPos, ChunkPos};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const SAVE_DATA_VERSION: i32 = 1343; // Minecraft 1.12.2 data version

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSummary {
    pub chunks_saved: usize,
    pub player_items: usize,
    pub block_entities: usize,
}

fn item_to_nbt(stack: &ItemStack, registry: &Registry) -> Tag {
    let mut item = Tag::compound();
    // Vanilla 1.12.2 stores item ids as namespaced strings. The earlier
    // numeric id form is still accepted by `item_from_nbt` for old saves.
    let name = registry.item(stack.item_id).map(|def| def.name.as_str()).unwrap_or("");
    let id = if name.is_empty() {
        format!("minecraft:item_{}", stack.item_id)
    } else if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    };
    item.insert("id", Tag::String(id));
    item.insert("Count", Tag::Byte(stack.count as i8));
    item.insert("Damage", Tag::Short(stack.meta as i16));
    if let Some(nbt_bytes) = &stack.nbt {
        if let Ok((_, tag)) = nbt::read_root(nbt_bytes) {
            item.insert("tag", tag);
        }
    }
    item
}

fn item_from_nbt(tag: &Tag, registry: &Registry) -> Option<ItemStack> {
    let item_id = match tag.get("id")? {
        Tag::String(name) => {
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            registry.item_id(name)?
        }
        other => {
            let id = other.as_i32()?;
            if !(1..=4095).contains(&id) {
                return None;
            }
            id as u16
        }
    };
    let count = tag.get("Count").and_then(|t| t.as_i32()).unwrap_or(1);
    if count <= 0 {
        return None;
    }
    let meta = tag.get("Damage").and_then(|t| t.as_i32()).unwrap_or(0).clamp(0, 65535) as u16;
    let nbt = tag.get("tag").map(|child| nbt::write_root("", child));
    Some(ItemStack { item_id, count: count.clamp(1, 127) as u8, meta, nbt })
}

fn inventory_list(game: &LegacyGame) -> Tag {
    let mut items = Vec::new();
    for (slot, stack) in game.inventory.slots.iter().enumerate() {
        if let Some(stack) = stack {
            if stack.is_empty() {
                continue;
            }
            let mut entry = item_to_nbt(stack, &game.world.registry);
            entry.insert("Slot", Tag::Byte(slot as i8));
            items.push(entry);
        }
    }
    for (index, slot) in game.inventory.armor.iter().enumerate() {
        if let Some(stack) = slot {
            if stack.is_empty() {
                continue;
            }
            let mut entry = item_to_nbt(stack, &game.world.registry);
            entry.insert("Slot", Tag::Byte((80 + index) as i8));
            items.push(entry);
        }
    }
    if let Some(stack) = &game.inventory.offhand {
        if !stack.is_empty() {
            let mut entry = item_to_nbt(stack, &game.world.registry);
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
    tag.insert("XpLevel", Tag::Int(p.xp_level));
    tag.insert("XpP", Tag::Float(p.xp_progress));
    tag.insert("XpTotal", Tag::Int(p.xp_total));
    tag.insert("ActiveEffects", crate::potion::effects_to_nbt(p));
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
    if let Some(level) = tag.get("XpLevel").and_then(|t| t.as_i32()) {
        game.player.xp_level = level.max(0);
    }
    if let Some(progress) = tag.get("XpP").and_then(|t| t.as_f64()) {
        game.player.xp_progress = progress.clamp(0.0, 1.0) as f32;
    }
    if let Some(total) = tag.get("XpTotal").and_then(|t| t.as_i32()) {
        game.player.xp_total = total.max(0);
    }
    if let Some(effects) = tag.get("ActiveEffects") {
        game.player.effects = crate::potion::effects_from_nbt(effects);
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
            let Some(stack) = item_from_nbt(entry, &game.world.registry) else { continue; };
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

fn stack_list(entries: &[(u8, &ItemStack)], registry: &Registry) -> Tag {
    let mut items = Vec::new();
    for (slot, stack) in entries {
        if stack.is_empty() {
            continue;
        }
        let mut item = item_to_nbt(stack, registry);
        item.insert("Slot", Tag::Byte(*slot as i8));
        items.push(item);
    }
    Tag::List(items)
}

/// Serialize one block entity in the vanilla 1.12.2 chunk `TileEntities`
/// layout (`id` is a namespaced string, items use string ids and `Slot`
/// indices: furnace 0=input, 1=fuel, 2=output).
fn tile_to_nbt(pos: BlockPos, tile: &TileEntity, registry: &Registry) -> Tag {
    let mut entry = Tag::compound();
    entry.insert("x", Tag::Int(pos.x));
    entry.insert("y", Tag::Int(pos.y));
    entry.insert("z", Tag::Int(pos.z));
    match tile {
        TileEntity::Chest(chest) => {
            entry.insert("id", Tag::String("minecraft:chest".into()));
            let entries: Vec<(u8, &ItemStack)> = chest
                .slots
                .iter()
                .enumerate()
                .filter_map(|(slot, stack)| stack.as_ref().map(|stack| (slot as u8, stack)))
                .collect();
            entry.insert("Items", stack_list(&entries, registry));
        }
        TileEntity::Furnace(furnace) => {
            entry.insert("id", Tag::String("minecraft:furnace".into()));
            let mut entries = Vec::new();
            if let Some(input) = &furnace.input { entries.push((0u8, input)); }
            if let Some(fuel) = &furnace.fuel { entries.push((1u8, fuel)); }
            if let Some(output) = &furnace.output { entries.push((2u8, output)); }
            entry.insert("Items", stack_list(&entries, registry));
            entry.insert("BurnTime", Tag::Short(furnace.burn_remaining.min(32767) as i16));
            entry.insert("BurnTotal", Tag::Short(furnace.burn_total.min(32767) as i16));
            entry.insert("CookTime", Tag::Short(furnace.cook_ticks as i16));
            entry.insert("CookTimeTotal", Tag::Short(Furnace::COOK_TOTAL as i16));
            entry.insert("Experience", Tag::Float(furnace.experience));
        }
        TileEntity::BrewingStand(stand) => {
            entry.insert("id", Tag::String("minecraft:brewing_stand".into()));
            let mut entries = Vec::new();
            for (index, bottle) in stand.bottles.iter().enumerate() {
                if let Some(bottle) = bottle { entries.push((index as u8, bottle)); }
            }
            if let Some(ingredient) = &stand.ingredient { entries.push((3u8, ingredient)); }
            entry.insert("Items", stack_list(&entries, registry));
            entry.insert("Fuel", Tag::Short(stand.fuel.clamp(0, 32767) as i16));
            entry.insert("BrewTime", Tag::Short(stand.brew_time.min(32767) as i16));
        }
        TileEntity::Sign(sign) => {
            entry.insert("id", Tag::String("minecraft:sign".into()));
            for (i, line) in sign.lines.iter().enumerate() {
                entry.insert(&format!("Text{}", i + 1), Tag::String(line.clone()));
            }
        }
    }
    entry
}

fn tile_from_nbt(entry: &Tag, registry: &Registry) -> Option<(BlockPos, TileEntity)> {
    let (Some(x), Some(y), Some(z)) = (
        entry.get("x").and_then(|t| t.as_i32()),
        entry.get("y").and_then(|t| t.as_i32()),
        entry.get("z").and_then(|t| t.as_i32()),
    ) else {
        return None;
    };
    let pos = BlockPos::new(x, y, z);
    let raw_id = entry
        .get("id")
        .and_then(|t| t.as_str())
        .or_else(|| entry.get("Type").and_then(|t| t.as_str()))
        .unwrap_or("");
    let kind = raw_id.strip_prefix("minecraft:").unwrap_or(raw_id);
    let tile = match kind {
        "chest" | "trapped_chest" => {
            let max_slot = entry
                .get("Items")
                .and_then(|t| t.as_list())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.get("Slot").and_then(|t| t.as_i32()))
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            let mut chest = if max_slot >= 27 { Chest::double() } else { Chest::single() };
            if let Some(items) = entry.get("Items").and_then(|t| t.as_list()) {
                for item in items {
                    let slot = item.get("Slot").and_then(|t| t.as_i32()).unwrap_or(0);
                    if (0..chest.slots.len() as i32).contains(&slot) {
                        if let Some(stack) = item_from_nbt(item, registry) {
                            chest.slots[slot as usize] = Some(stack);
                        }
                    }
                }
            }
            TileEntity::Chest(chest)
        }
        "furnace" | "lit_furnace" => {
            let mut furnace = Furnace::default();
            let mut loaded_items = false;
            if let Some(items) = entry.get("Items").and_then(|t| t.as_list()) {
                for item in items {
                    let Some(stack) = item_from_nbt(item, registry) else { continue; };
                    match item.get("Slot").and_then(|t| t.as_i32()).unwrap_or(-1) {
                        0 => { furnace.input = Some(stack); loaded_items = true; }
                        1 => { furnace.fuel = Some(stack); loaded_items = true; }
                        2 => { furnace.output = Some(stack); loaded_items = true; }
                        _ => {}
                    }
                }
            }
            if !loaded_items {
                // Legacy NCLR-only layout.
                furnace.input = entry.get("Input").and_then(|t| item_from_nbt(t, registry));
                furnace.fuel = entry.get("Fuel").and_then(|t| item_from_nbt(t, registry));
                furnace.output = entry.get("Output").and_then(|t| item_from_nbt(t, registry));
            }
            furnace.burn_remaining = entry.get("BurnTime").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as u32;
            furnace.burn_total = entry.get("BurnTotal").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as u32;
            furnace.cook_ticks = entry.get("CookTime").and_then(|t| t.as_i32()).unwrap_or(0).clamp(0, 200) as u16;
            furnace.experience = entry
                .get("Experience")
                .or_else(|| entry.get("NCLRExperience"))
                .and_then(|t| t.as_f64())
                .unwrap_or(0.0) as f32;
            TileEntity::Furnace(furnace)
        }
        "brewing_stand" => {
            let mut stand = crate::containers::BrewingStand::default();
            if let Some(items) = entry.get("Items").and_then(|t| t.as_list()) {
                for item in items {
                    let Some(stack) = item_from_nbt(item, registry) else { continue; };
                    match item.get("Slot").and_then(|t| t.as_i32()).unwrap_or(-1) {
                        0..=2 => stand.bottles[item.get("Slot").unwrap().as_i32().unwrap_or(0) as usize] = Some(stack),
                        3 => stand.ingredient = Some(stack),
                        _ => {}
                    }
                }
            }
            stand.fuel = entry.get("Fuel").and_then(|t| t.as_i32()).unwrap_or(0).max(0);
            stand.brew_time = entry.get("BrewTime").and_then(|t| t.as_i32()).unwrap_or(0).clamp(0, 400) as u16;
            TileEntity::BrewingStand(stand)
        }
        "sign" | "standing_sign" | "wall_sign" => {
            let mut sign = Sign::default();
            for i in 0..4 {
                if let Some(line) = entry.get(&format!("Text{}", i + 1)).and_then(|t| t.as_str()) {
                    sign.lines[i] = line.to_string();
                }
            }
            TileEntity::Sign(sign)
        }
        _ => return None,
    };
    Some((pos, tile))
}

fn tiles_to_nbt(game: &LegacyGame) -> Tag {
    let list = game
        .tiles
        .iter()
        .map(|(pos, tile)| tile_to_nbt(*pos, tile, &game.world.registry))
        .collect();
    Tag::List(list)
}

fn tiles_from_nbt(list: &[Tag], registry: &Registry) -> Vec<(BlockPos, TileEntity)> {
    list.iter().filter_map(|entry| tile_from_nbt(entry, registry)).collect()
}

/// Mobs and other living entities stored with this runtime's save data.
/// Vanilla chunk `Level.Entities` would need full 1.12.2 entity NBT (UUID,
/// equipment, AI state); this list keeps the runtime's mobs across reloads.
fn entities_to_nbt(game: &LegacyGame) -> Tag {
    let mut list = Vec::new();
    for entity in &game.entities.entities {
        if entity.health <= 0.0 {
            continue;
        }
        let mut tag = Tag::compound();
        tag.insert("name", Tag::String(entity.name.clone()));
        tag.insert("Pos", Tag::List(vec![
            Tag::Double(entity.pos[0]),
            Tag::Double(entity.pos[1]),
            Tag::Double(entity.pos[2]),
        ]));
        tag.insert("Health", Tag::Float(entity.health));
        tag.insert("Yaw", Tag::Float(entity.yaw));
        tag.insert("Age", Tag::Int(entity.age.min(i32::MAX as u32) as i32));
        if let Some(data) = &entity.villager {
            let mut villager = Tag::compound();
            villager.insert("Profession", Tag::Int(data.profession as i32));
            villager.insert("Career", Tag::Int(data.career as i32));
            villager.insert("Xp", Tag::Int(data.xp));
            villager.insert("Seed", Tag::Long(data.seed));
            villager.insert("Uses", Tag::List(data.uses.iter().map(|u| Tag::Int(*u)).collect()));
            tag.insert("NCLRVillager", villager);
        }
        list.push(tag);
    }
    Tag::List(list)
}

fn apply_entities_nbt(game: &mut LegacyGame, list: &[Tag]) {
    game.entities.entities.clear();
    for tag in list {
        let Some(name) = tag.get("name").and_then(|t| t.as_str()) else { continue; };
        let Some(pos) = tag.get("Pos").and_then(|t| t.as_list()) else { continue; };
        if pos.len() < 3 { continue; }
        let (Some(x), Some(y), Some(z)) = (pos[0].as_f64(), pos[1].as_f64(), pos[2].as_f64()) else { continue; };
        let Some(id) = game.entities.spawn(&game.entity_tables, name, [x, y, z]) else { continue; };
        if let Some(entity) = game.entities.find_mut(id) {
            if let Some(health) = tag.get("Health").and_then(|t| t.as_f64()).map(|v| v as f32) {
                entity.health = health.max(0.0);
            }
            if let Some(yaw) = tag.get("Yaw").and_then(|t| t.as_f64()).map(|v| v as f32) {
                entity.yaw = yaw;
            }
            if let Some(age) = tag.get("Age").and_then(|t| t.as_i32()) {
                entity.age = age.max(0) as u32;
            }
        }
        if name == "villager" {
            if let Some(v) = tag.get("NCLRVillager") {
                let profession = v.get("Profession").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as usize;
                let career = v.get("Career").and_then(|t| t.as_i32()).unwrap_or(0).max(0) as usize;
                let xp = v.get("Xp").and_then(|t| t.as_i32()).unwrap_or(0).max(0);
                let seed = v.get("Seed").and_then(|t| t.as_i64()).unwrap_or(game.world.seed ^ id as i64);
                let offers = crate::villager::generate_offers(
                    &game.world.registry.villager_tables, profession, career, &game.world.registry, seed,
                );
                let mut uses: Vec<i32> = v.get("Uses").and_then(|t| t.as_list())
                    .map(|list| list.iter().map(|u| u.as_i32().unwrap_or(0)).collect())
                    .unwrap_or_default();
                uses.resize(offers.len(), 0);
                if let Some(entity) = game.entities.find_mut(id) {
                    entity.villager = Some(crate::villager::VillagerData { profession, career, xp, offers, uses, seed });
                }
            }
        }
    }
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
    nclr.insert("Entities", entities_to_nbt(game));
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
    // Save each dimension in its own region folder: Overworld -> region/,
    // Nether -> DIM-1/region/, End -> DIM1/region/. Chunks of dimensions that
    // are not currently active come from `World`'s in-memory archive.
    let current_dim = game.world.dimension;
    let empty: HashMap<ChunkPos, crate::world::Chunk> = HashMap::new();
    let mut chunks_saved = 0usize;
    let regions = [
        (0i32, dir.join("region")),
        (-1i32, dir.join("DIM-1").join("region")),
        (1i32, dir.join("DIM1").join("region")),
    ];
    for (dim, region) in regions {
        let chunks = if dim == current_dim {
            &game.world.chunks
        } else {
            game.world.archived_chunks(dim).unwrap_or(&empty)
        };
        if chunks.is_empty() {
            continue;
        }
        let mut chunk_tiles: HashMap<ChunkPos, Vec<Tag>> = HashMap::new();
        for (pos, tile) in &game.tiles {
            if chunks.contains_key(&pos.chunk()) {
                chunk_tiles
                    .entry(pos.chunk())
                    .or_default()
                    .push(tile_to_nbt(*pos, tile, &game.world.registry));
            }
        }
        chunks_saved += anvil::save_world_chunks_with_tiles(&region, chunks, &chunk_tiles)?;
    }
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
    // Overworld region goes into the active world; DIM-1/DIM1 regions go into
    // the archived dimension map and are swapped in after the player's
    // Dimension tag is applied.
    let region_dirs = [
        (0i32, dir.join("region")),
        (-1i32, dir.join("DIM-1").join("region")),
        (1i32, dir.join("DIM1").join("region")),
    ];
    for (dim, region_dir) in region_dirs {
        if !region_dir.is_dir() {
            continue;
        }
        let mut paths: Vec<_> = fs::read_dir(&region_dir)
            .map_err(|e| format!("read region dir: {e}"))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "mca"))
            .collect();
        paths.sort();
        for path in paths {
            for (chunk, tile_tags) in anvil::read_region_file_with_tiles(&path)? {
                let pos = chunk.pos;
                if dim == 0 {
                    game.world.load_region_chunk(pos, chunk);
                } else {
                    game.world.load_archived_chunk(dim, pos, chunk);
                }
                for tag in &tile_tags {
                    if let Some((tile_pos, tile)) = tile_from_nbt(tag, &game.world.registry) {
                        game.tiles.insert(tile_pos, tile);
                    }
                }
            }
        }
    }
    if let Some(time) = data.get("Time").and_then(|t| t.as_i64()) {
        game.world.world_time = time;
    }
    if let Some(player) = data.get("Player") {
        apply_player_nbt(&mut game, player)?;
        let loaded_dim = game.world.dimension;
        if loaded_dim != 0 {
            // `apply_player_nbt` only writes the integer; move loaded Overworld
            // chunks into the archive and activate the saved dimension's chunks.
            game.world.dimension = 0;
            game.world.switch_dimension(loaded_dim);
        }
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
            for (pos, tile) in tiles_from_nbt(tiles, &game.world.registry) {
                // Canonical region TileEntities win over the legacy NCLR copy.
                game.tiles.entry(pos).or_insert(tile);
            }
        }
        if let Some(ticks) = nclr.get("Ticks").and_then(|t| t.as_i64()) {
            game.stats.ticks_played = ticks.max(0) as u64;
        }
        if let Some(entities) = nclr.get("Entities").and_then(|t| t.as_list()) {
            apply_entities_nbt(&mut game, entities);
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

        let tables = game.entity_tables.clone();
        let zombie_id = game.entities.spawn(&tables, "zombie", [1.5, 80.0, 1.5]).expect("zombie table");
        if let Some(zombie) = game.entities.find_mut(zombie_id) { zombie.health = 7.5; zombie.yaw = 90.0; }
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
        // Block entities are also stored canonically in region chunk NBT.
        let mut region_tiles = 0usize;
        let mut saw_string_item_id = false;
        for entry in fs::read_dir(dir.join("region")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "mca") { continue; }
            for (_, tile_tags) in anvil::read_region_file_with_tiles(&path).unwrap() {
                region_tiles += tile_tags.len();
                for tag in &tile_tags {
                    if tag.get("x").and_then(|t| t.as_i32()).is_some() {
                        for item in tag.get("Items").and_then(|t| t.as_list()).unwrap_or(&[]) {
                            if item.get("id").and_then(|t| t.as_str()).is_some() {
                                saw_string_item_id = true;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(region_tiles, 2);
        assert!(saw_string_item_id, "vanilla 1.12.2 items use string ids");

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
        let zombie = loaded.entities.entities.iter().find(|e| e.name == "zombie").expect("saved zombie");
        assert!((zombie.pos[0] - 1.5).abs() < 0.001 && (zombie.pos[1] - 80.0).abs() < 0.001);
        assert!((zombie.health - 7.5).abs() < 0.01);
        assert!((zombie.yaw - 90.0).abs() < 0.01);
        let _ = summary;
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn save_and_load_preserves_archived_dimensions() {
        let Ok(export) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let export = Path::new(&export);
        let dir = std::env::temp_dir().join(format!("hzr_dims_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut game = LegacyGame::new(export, 9401).unwrap();
        let gold = game.world.registry.block_id("gold_block").unwrap();
        let overworld_pos = BlockPos::new(2, 102, 2);
        game.world.set_block(overworld_pos, BlockStateId::from_parts(gold, 0));
        game.world.switch_dimension(-1);
        let nether_pos = BlockPos::new(4, 60, 4);
        game.world.set_block(nether_pos, BlockStateId::from_parts(gold, 0));
        game.world.set_block(BlockPos::new(4, 61, 4), BlockStateId::AIR);
        game.world.set_block(BlockPos::new(4, 62, 4), BlockStateId::AIR);
        game.world.switch_dimension(0);
        save_game(&game, &dir).unwrap();
        assert!(dir.join("DIM-1").join("region").is_dir());
        let mut loaded = load_game(export, &dir).unwrap();
        assert_eq!(loaded.world.dimension, 0);
        assert_eq!(loaded.world.get_block(overworld_pos).block_id(), gold);
        loaded.world.switch_dimension(-1);
        // Force the saved chunk at (4,60,4) to be the archived one, not a
        // freshly generated chunk.
        let state = loaded.world.get_block(nether_pos);
        assert_eq!(state.block_id(), gold, "Nether chunk survives save/load");
        // Saving while inside the Nether and reloading starts in the Nether.
        let dir2 = std::env::temp_dir().join(format!("hzr_dims2_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir2);
        // Switch to the Nether (Overworld chunks become archived) and save.
        loaded.world.switch_dimension(-1);
        save_game(&loaded, &dir2).unwrap();
        let mut again = load_game(export, &dir2).unwrap();
        assert_eq!(again.world.dimension, -1);
        let st = again.world.get_block(nether_pos);
        assert_eq!(st.block_id(), gold, "saved Nether starts in the Nether");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

}
