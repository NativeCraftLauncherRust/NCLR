//! Front-end facing session facade for native Minecraft 1.12.2.
//!
//! Combines the pure gameplay engine, 1.12.2 model library and Anvil save
//! format into one object that a platform shell (Horizon iOS / desktop test
//! harness) can drive: open a world, apply per-tick input, render chunk
//! meshes and save/load.

use crate::containers::{TileEntity};
use crate::game::{LegacyGame, OpenUi};
use crate::inventory::ItemStack;
use crate::models::{ChunkMesh, ModelLibrary};
use crate::player::PlayerInput;
use crate::registry::BlockStateId;
use crate::save;
use crate::world::{BlockPos, ChunkPos, RaycastHit};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Per-tick input from the shell. Look deltas are in degrees (positive yaw
/// turns right, positive pitch looks down, matching legacy mouse input).
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionInput {
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    pub yaw_delta: f32,
    pub pitch_delta: f32,
    /// Primary held button (left mouse / attack / break).
    pub primary: bool,
    pub hotbar_slot: Option<u8>,
}

pub struct LegacySession {
    pub export_dir: PathBuf,
    pub world_dir: PathBuf,
    pub game: LegacyGame,
    pub models: ModelLibrary,
    pub last_saved_tick: u64,
    pub dirty: bool,
    pub last_error: Option<String>,
}

impl LegacySession {
    /// Open an existing world in `world_dir` or create a fresh one.
    pub fn open(export_dir: &Path, world_dir: &Path, seed: i64) -> Result<Self, String> {
        std::fs::create_dir_all(world_dir).map_err(|e| format!("create world dir: {e}"))?;
        let models = ModelLibrary::load_from_dir(export_dir)?;
        let level = world_dir.join("level.dat");
        let mut game = if level.exists() {
            save::load_game(export_dir, world_dir)?
        } else {
            let mut game = LegacyGame::new(export_dir, seed)?;
            game.give_starter_items();
            game
        };
        // Make sure the spawn chunk exists so the first frame has terrain.
        let spawn_chunk = BlockPos::new(
            game.player.pos[0].floor() as i32,
            game.player.pos[1].floor() as i32,
            game.player.pos[2].floor() as i32,
        )
        .chunk();
        game.world.ensure_chunk(spawn_chunk);
        Ok(Self {
            export_dir: export_dir.to_path_buf(),
            world_dir: world_dir.to_path_buf(),
            game,
            models,
            last_saved_tick: 0,
            dirty: false,
            last_error: None,
        })
    }

    /// Apply look/movement and advance one game tick.
    pub fn step(&mut self, input: SessionInput) {
        let game = &mut self.game;
        if let Some(slot) = input.hotbar_slot {
            game.select_slot(slot as usize);
        }
        if input.yaw_delta != 0.0 || input.pitch_delta != 0.0 {
            let yaw = (game.player.yaw + input.yaw_delta).rem_euclid(360.0);
            let pitch = (game.player.pitch + input.pitch_delta).clamp(-90.0, 90.0);
            game.look(yaw, pitch);
        }
        let player_input = PlayerInput {
            forward: input.forward.clamp(-1.0, 1.0),
            strafe: input.strafe.clamp(-1.0, 1.0),
            jump: input.jump,
            sneak: input.sneak,
            sprint: input.sprint && !input.sneak,
        };
        game.tick(player_input, input.primary);
        self.dirty = true;
    }

    pub fn target(&mut self) -> Option<RaycastHit> {
        self.game.current_target()
    }

    /// Use the held item / interact with the targeted block (right click).
    /// Returns true if something was consumed or opened.
    pub fn use_action(&mut self) -> bool {
        if let Some(id) = self.game.current_villager_target() {
            if self.game.open_villager(id) {
                self.dirty = true;
                return true;
            }
        }
        let Some(hit) = self.game.current_target() else {
            return self.game.use_item();
        };
        let state = self.game.world.get_block(hit.pos);
        let name = self
            .game
            .world
            .registry
            .block_name(state.block_id())
            .unwrap_or("")
            .to_string();
        if matches!(name.as_str(), "chest" | "trapped_chest" | "ender_chest" | "furnace" | "lit_furnace" | "crafting_table" | "enchanting_table" | "sign" | "wall_sign" | "brewing_stand" | "anvil") {
            if self.game.interact_block(hit.pos) {
                return true;
            }
        }
        if self.game.use_item() {
            return true;
        }
        self.game.try_place_block(hit)
    }

    /// Immediately break the targeted block (creative-style / UI action).
    pub fn break_target(&mut self) -> bool {
        let Some(hit) = self.game.current_target() else { return false; };
        let broken = self.game.break_block_at(hit.pos);
        if broken {
            self.dirty = true;
        }
        broken
    }

    /// Save the world to `world_dir` (level.dat + region files).
    pub fn save(&mut self) -> Result<(), String> {
        let result = save::save_game(&self.game, &self.world_dir);
        match &result {
            Ok(_) => {
                self.dirty = false;
                self.last_saved_tick = self.game.stats.ticks_played;
            }
            Err(error) => self.last_error = Some(error.clone()),
        }
        result.map(|_| ())
    }

    pub fn autosave_if_due(&mut self, interval_ticks: u64) -> bool {
        if self.dirty && self.game.stats.ticks_played.saturating_sub(self.last_saved_tick) >= interval_ticks {
            let _ = self.save();
            true
        } else {
            false
        }
    }

    pub fn render_chunk(&mut self, chunk: ChunkPos) -> ChunkMesh {
        self.game.world.ensure_chunk(chunk);
        ChunkMesh::build(&mut self.game.world, &mut self.models, chunk)
    }

    pub fn player_json(&self) -> Value {
        let p = &self.game.player;
        json!({
            "pos": p.pos,
            "yaw": p.yaw,
            "pitch": p.pitch,
            "health": p.health,
            "maxHealth": p.max_health,
            "food": p.food_level,
            "saturation": p.saturation,
            "air": p.air_supply,
            "onGround": p.on_ground,
            "sneaking": p.sneaking,
            "sprinting": p.sprinting,
            "gameMode": p.game_mode,
            "dead": p.dead,
            "flying": p.flying,
            "xpLevel": p.xp_level,
            "xpProgress": p.xp_progress,
            "effects": p.effects.iter().map(|e| json!({
                "id": e.id, "name": crate::potion::id_to_name(e.id),
                "duration": e.duration, "amplifier": e.amplifier,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn inventory_json(&self) -> Value {
        let stack_json = |stack: &Option<ItemStack>| -> Value { item_json(stack, &self.game) };
        let slots: Vec<Value> = self.game.inventory.slots.iter().map(stack_json).collect();
        let armor: Vec<Value> = self.game.inventory.armor.iter().map(stack_json).collect();
        json!({
            "selected": self.game.inventory.selected_slot(),
            "slots": slots,
            "armor": armor,
            "offhand": stack_json(&self.game.inventory.offhand),
        })
    }

    /// Contents of the currently opened container / crafting grid, so a shell
    /// can draw the real slots instead of an empty panel.
    fn open_ui_json(&self) -> Value {
        match self.game.open_ui {
            Some(OpenUi::Chest(pos)) => {
                let slots = match self.game.tiles.get(&pos) {
                    Some(TileEntity::Chest(chest)) => chest.slots.iter().map(|s| item_json(s, &self.game)).collect(),
                    _ => vec![Value::Null; 27],
                };
                json!({"type": "chest", "pos": [pos.x, pos.y, pos.z], "slots": slots})
            }
            Some(OpenUi::Furnace(pos)) => {
                let (input, fuel, output, burn, burn_total, cook) = match self.game.tiles.get(&pos) {
                    Some(TileEntity::Furnace(f)) => (
                        item_json(&f.input, &self.game), item_json(&f.fuel, &self.game), item_json(&f.output, &self.game),
                        f.burn_remaining, f.burn_total, f.cook_ticks,
                    ),
                    _ => (Value::Null, Value::Null, Value::Null, 0, 0, 0),
                };
                json!({
                    "type": "furnace", "pos": [pos.x, pos.y, pos.z],
                    "input": input, "fuel": fuel, "output": output,
                    "burnRemaining": burn, "burnTotal": burn_total,
                    "cookTicks": cook, "cookTotal": 200,
                })
            }
            Some(OpenUi::CraftingTable) => {
                let grid: Vec<Value> = (0..self.game.crafting_size * self.game.crafting_size)
                    .map(|i| item_json(self.game.crafting_grid.get(i).unwrap_or(&None), &self.game))
                    .collect();
                json!({"type": "crafting_table", "size": self.game.crafting_size, "grid": grid})
            }
            Some(OpenUi::EnchantingTable(_)) => {
                json!({
                    "type": "enchanting_table",
                    "xpLevel": self.game.player.xp_level,
                    "item": item_json(&self.game.inventory.selected().cloned(), &self.game),
                })
            }
            Some(OpenUi::BrewingStand(pos)) => {
                let (bottles, ingredient, fuel, brew_time) = match self.game.tiles.get(&pos) {
                    Some(TileEntity::BrewingStand(stand)) => (
                        stand.bottles.iter().map(|slot| {
                            let mut value = item_json(slot, &self.game);
                            if let Some(stack) = slot {
                                if let Some(potion) = crate::potion::potion_name(stack, &self.game.world.registry) {
                                    value["potion"] = Value::String(potion);
                                }
                            }
                            value
                        }).collect::<Vec<_>>(),
                        item_json(&stand.ingredient, &self.game),
                        stand.fuel,
                        stand.brew_time,
                    ),
                    _ => (vec![Value::Null, Value::Null, Value::Null], Value::Null, 0, 0),
                };
                json!({
                    "type": "brewing_stand", "pos": [pos.x, pos.y, pos.z],
                    "bottles": bottles, "ingredient": ingredient, "fuel": fuel,
                    "brewTime": brew_time, "brewTotal": 400,
                })
            }
            Some(OpenUi::Villager(id)) => {
                let entity = self.game.entities.entities.iter().find(|e| e.id == id);
                match entity.and_then(|e| e.villager.as_ref()) {
                    Some(data) => {
                        let level = data.level();
                        let offers: Vec<Value> = data.offers.iter().enumerate()
                            .filter(|(_, slot)| slot.min_level <= level)
                            .map(|(index, slot)| {
                                let mut value = trade_offer_json(&slot.trade, &self.game);
                                value["index"] = json!(index);
                                value["level"] = json!(slot.min_level);
                                value["uses"] = json!(data.uses.get(index).copied().unwrap_or(0));
                                value["maxUses"] = json!(crate::villager::VillagerData::MAX_USES);
                                value
                            })
                            .collect();
                        let tables = &self.game.world.registry.villager_tables;
                        json!({
                            "type": "villager",
                            "profession": tables.profession_name(data.profession),
                            "career": data.career,
                            "level": level,
                            "xp": data.xp,
                            "offers": offers,
                        })
                    }
                    None => json!({"type": "villager", "offers": []}),
                }
            }
            Some(OpenUi::Anvil(_)) => {
                json!({
                    "type": "anvil",
                    "first": item_json(&self.game.anvil_first, &self.game),
                    "second": item_json(&self.game.anvil_second, &self.game),
                    "output": item_json(&self.game.anvil_output, &self.game),
                    "cost": self.game.anvil_cost,
                    "xpLevel": self.game.player.xp_level,
                })
            }
            Some(OpenUi::Sign(pos)) => {
                let lines = match self.game.tiles.get(&pos) {
                    Some(TileEntity::Sign(sign)) => sign.lines.to_vec(),
                    _ => vec![String::new(); 4],
                };
                json!({"type": "sign", "pos": [pos.x, pos.y, pos.z], "lines": lines})
            }
            None => Value::Null,
        }
    }

    /// Perform a container/crafting/inventory action from a touch shell.
    /// `action` names the operation, `arg` is a slot/selection index where
    /// applicable. Returns true when the action took effect.
    pub fn ui_action(&mut self, action: &str, arg: i32) -> bool {
        let slot = arg.max(0) as usize;
        let changed = match action {
            "select" => {
                if slot < 9 { self.game.inventory.set_selected(slot); true } else { false }
            }
            "chest_take" => self.game.take_from_open_chest(slot, 64).is_some(),
            "chest_take_one" => self.game.take_from_open_chest(slot, 1).is_some(),
            "chest_store" => self.game.store_selected_in_open_chest(),
            "furnace_input" => self.game.insert_furnace_input(),
            "furnace_fuel" => self.game.insert_furnace_fuel(),
            "furnace_take" => self.game.take_furnace_output().is_some(),
            "craft_place" => self.game.place_selected_into_crafting(slot),
            "craft_take" => self.game.craft_current_grid().is_some(),
            "enchant" => self.game.enchant_selected(if arg <= 0 { 1 } else { arg }),
            "brew_bottle_place" => self.game.brew_place_bottle(slot),
            "brew_ingredient" => self.game.brew_put_ingredient(),
            "brew_fuel" => self.game.brew_add_fuel(),
            "brew_take" => self.game.brew_take_bottle(slot).is_some(),
            "anvil_put_left" => self.game.anvil_put(0),
            "anvil_put_right" => self.game.anvil_put(1),
            "anvil_take" => self.game.anvil_take().is_some(),
            "villager_trade" => self.game.villager_trade(slot),
            "armor_equip" => self.game.equip_selected_armor(),
            "craft_clear" => { self.game.clear_crafting_grid(); true }
            "close" => {
                if self.game.open_ui.is_some() { self.game.close_ui(); true } else { false }
            }
            _ => false,
        };
        if changed { self.dirty = true; }
        changed
    }

    pub fn status_json(&mut self) -> Value {
        let target = self.game.current_target().map(|hit| {
            let state = self.game.world.get_block(hit.pos);
            json!({
                "pos": [hit.pos.x, hit.pos.y, hit.pos.z],
                "face": hit.face,
                "block": self.game.world.registry.block_name(state.block_id()).unwrap_or(""),
                "meta": state.meta(),
                "breakProgress": self.game.mining_progress(),
            })
        });
        let ui = self.open_ui_json();
        json!({
            "ticks": self.game.stats.ticks_played,
            "player": self.player_json(),
            "inventory": self.inventory_json(),
            "target": target,
            "ui": ui,
            "entities": self.game.entities.entities.len(),
            "droppedItems": self.game.items.len(),
            "blocksMined": self.game.stats.blocks_mined,
            "blocksPlaced": self.game.stats.blocks_placed,
            "itemsPickedUp": self.game.stats.items_picked_up,
            "spawnPoint": [self.game.spawn_point.x, self.game.spawn_point.y, self.game.spawn_point.z],
            "dirty": self.dirty,
            "error": self.last_error,
            "notice": self.game.notice,
            "dimension": self.game.world.dimension,
        })
    }

    /// Serialized chunk mesh for a host renderer that consumes vertex arrays.
    pub fn render_chunk_json(&mut self, chunk: ChunkPos) -> Value {
        let mesh = self.render_chunk(chunk);
        let encode = |vertices: &[crate::models::MeshVertex]| -> Vec<Value> {
            vertices
                .iter()
                .map(|v| {
                    json!({
                        "p": v.pos,
                        "uv": v.uv,
                        "n": v.normal,
                        "t": v.texture,
                        "l": v.light,
                        "s": v.shade,
                        "tint": v.tint,
                    })
                })
                .collect()
        };
        json!({
            "chunk": [chunk.x, chunk.z],
            "solid": encode(&mesh.solid),
            "cutout": encode(&mesh.cutout),
            "translucent": encode(&mesh.translucent),
            "textures": self.models.textures,
            "unresolvedBlocks": self.models.unresolved_blocks,
        })
    }

    /// Set a block through registry metadata (debug / scripting API).
    pub fn set_block_by_name(&mut self, x: i32, y: i32, z: i32, block: &str, meta: u8) -> bool {
        let Some(id) = self.game.world.registry.block_id(block) else { return false; };
        let state = self.game.world.registry.state_for(id, meta);
        self.game.world.set_block(BlockPos::new(x, y, z), state);
        self.dirty = true;
        true
    }

    pub fn block_name_at(&mut self, x: i32, y: i32, z: i32) -> String {
        let state = self.game.world.get_block(BlockPos::new(x, y, z));
        self.game.world.registry.block_name(state.block_id()).unwrap_or("").to_string()
    }

    pub fn state_at(&mut self, x: i32, y: i32, z: i32) -> BlockStateId {
        self.game.world.get_block(BlockPos::new(x, y, z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_world_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("hzr-legacy-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_open_tick_save_reload_and_render() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let export = Path::new(&root);
        let world_dir = temp_world_dir("session");
        let mut session = LegacySession::open(export, &world_dir, 12345).unwrap();
        assert!(!session.game.inventory.slots.iter().all(|s| s.is_none()));
        // Move forward for 40 ticks and turn.
        let start = session.game.player.pos;
        for _ in 0..40 {
            session.step(SessionInput { forward: 1.0, yaw_delta: 0.5, ..Default::default() });
        }
        assert!(session.game.player.pos[0] != start[0] || session.game.player.pos[2] != start[2], "player should move");
        let status = session.status_json();
        assert!(status["player"]["pos"].is_array());
        assert_eq!(status["inventory"]["slots"].as_array().unwrap().len(), 36);
        // Save, mutate, reload and verify persistence.
        session.save().unwrap();
        let saved_pos = session.game.player.pos;
        let saved_slot = session.game.inventory.selected_slot();
        let ticks = session.game.stats.ticks_played;
        drop(session);
        let mut reloaded = LegacySession::open(export, &world_dir, 0).unwrap();
        assert!((reloaded.game.player.pos[0] - saved_pos[0]).abs() < 1e-3);
        assert!((reloaded.game.player.pos[1] - saved_pos[1]).abs() < 1e-3);
        assert!((reloaded.game.player.pos[2] - saved_pos[2]).abs() < 1e-3);
        assert_eq!(reloaded.game.inventory.selected_slot(), saved_slot);
        assert_eq!(reloaded.game.stats.ticks_played, ticks);
        // Render the spawn chunk; a generated 1.12.2 chunk must produce geometry.
        let chunk = ChunkPos::new(
            reloaded.game.player.pos[0].floor() as i32 >> 4,
            reloaded.game.player.pos[2].floor() as i32 >> 4,
        );
        let mesh_json = reloaded.render_chunk_json(chunk);
        let vertices = mesh_json["solid"].as_array().unwrap().len() + mesh_json["cutout"].as_array().unwrap().len();
        assert!(vertices > 100, "expected substantial chunk geometry, got {vertices}");
        assert!(mesh_json["textures"].as_array().unwrap().len() > 100);
        let _ = std::fs::remove_dir_all(&world_dir);
    }

    #[test]
    fn session_place_break_and_mine_with_pickaxe() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let world_dir = temp_world_dir("actions");
        let mut session = LegacySession::open(Path::new(&root), &world_dir, 99).unwrap();
        // Build a small platform in the air and position the player on it.
        let base_y = 120;
        for z in -2..=2 {
            for x in -2..=2 {
                session.set_block_by_name(x, base_y, z, "stone", 0);
            }
        }
        session.game.player.pos = [0.5, (base_y + 1) as f64, 0.5];
        session.game.player.velocity = [0.0; 3];
        session.game.player.on_ground = true;
        // Look straight down and select a dirt block (slot 1 from starter items).
        session.game.look(0.0, 90.0);
        let target = session.target().expect("floor block in reach");
        assert_eq!(target.pos, BlockPos::new(0, base_y, 0));
        // Place dirt on top of the floor if the raycast hits its top face; look
        // at a side face instead: stand at x=0.5 and look -x toward block (-1).
        session.game.player.pos = [0.5, (base_y + 1) as f64, 0.5];
        session.game.look(-90.0, 45.0);
        let before = session.block_name_at(-1, base_y, 0);
        assert_eq!(before, "stone");
        // Break target via action.
        let hit = session.target();
        assert!(hit.is_some());
        assert!(session.break_target());
        // Mine placed block: place stone/dirt via direct set then hold primary.
        session.set_block_by_name(-1, base_y, 0, "stone", 0);
        let registry = &session.game.world.registry;
        let stone_state = registry.state_for(registry.block_id("stone").unwrap(), 0);
        let stone_stack = crate::inventory::ItemStack::new(registry.item_id("iron_pickaxe").unwrap(), 1, 0);
        let ticks = crate::game::break_ticks(registry, Some(&stone_stack), stone_state, 0);
        assert!(ticks.unwrap() > 0.0 && ticks.unwrap() < 100.0);
        let _ = std::fs::remove_dir_all(&world_dir);
    }

    #[test]
    fn session_ui_actions_drive_chest_crafting_and_furnace() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let world_dir = temp_world_dir("ui-actions");
        let mut session = LegacySession::open(Path::new(&root), &world_dir, 7).unwrap();
        let y = 120;
        for z in -1..=1 { for x in -1..=1 { session.set_block_by_name(x, y - 1, z, "stone", 0); } }
        session.set_block_by_name(0, y, 0, "chest", 0);
        session.set_block_by_name(1, y, 0, "crafting_table", 0);
        session.game.player.pos = [0.5, y as f64, 0.5];

        // Chest: store the selected hotbar stack and read it back.
        assert!(session.game.interact_block(BlockPos::new(0, y, 0)));
        let status = session.status_json();
        assert_eq!(status["ui"]["type"], "chest");
        assert_eq!(status["ui"]["slots"].as_array().unwrap().len(), 27);
        let before = session.game.inventory.selected().unwrap().clone();
        assert!(session.ui_action("chest_store", 0));
        let after_store = session.status_json();
        assert!(after_store["ui"]["slots"][0].is_object());
        assert!(session.game.inventory.selected().is_none());
        assert!(session.ui_action("chest_take", 0));
        assert_eq!(session.game.inventory.selected().unwrap().item_id, before.item_id);
        assert!(session.ui_action("close", 0));

        // Crafting table: grid place + close returns the item to inventory.
        assert!(session.game.interact_block(BlockPos::new(1, y, 0)));
        assert!(session.ui_action("select", 0));
        let selected = session.game.inventory.selected().unwrap().clone();
        assert!(session.ui_action("craft_place", 4));
        let craft_ui = session.status_json();
        assert_eq!(craft_ui["ui"]["size"], 3);
        assert_eq!(craft_ui["ui"]["grid"][4]["count"], 1);
        assert!(session.ui_action("close", 0));
        let restored = session.game.inventory.slots.iter().flatten().any(|s| s.item_id == selected.item_id);
        assert!(restored, "closing the crafting table returns grid items");
        let _ = std::fs::remove_dir_all(&world_dir);
    }

    #[test]
    fn session_ui_actions_drive_brewing_stand() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let world_dir = temp_world_dir("brewing-ui");
        let mut session = LegacySession::open(Path::new(&root), &world_dir, 8).unwrap();
        let y = 120;
        session.set_block_by_name(0, y, 0, "brewing_stand", 0);
        let registry = &session.game.world.registry;
        session.game.inventory.slots[0] = crate::potion::make_potion(registry, "potion", "water", 1);
        session.game.inventory.slots[1] = Some(ItemStack::new(registry.item_id("blaze_powder").unwrap(), 1, 0));
        session.game.inventory.slots[2] = Some(ItemStack::new(registry.item_id("nether_wart").unwrap(), 1, 0));
        assert!(session.game.interact_block(BlockPos::new(0, y, 0)));
        assert_eq!(session.status_json()["ui"]["type"], "brewing_stand");
        assert!(session.ui_action("select", 0));
        assert!(session.ui_action("brew_bottle_place", 0));
        assert!(session.ui_action("select", 1));
        assert!(session.ui_action("brew_fuel", 0));
        assert!(session.ui_action("select", 2));
        assert!(session.ui_action("brew_ingredient", 0));
        let ui = session.status_json();
        assert_eq!(ui["ui"]["fuel"], 20);
        assert_eq!(ui["ui"]["bottles"][0]["potion"], "water");
        session.game.stats.ticks_played = 0;
        for _ in 0..400 {
            session.game.tiles.values_mut().for_each(|tile| { tile.tick(&session.game.recipes, &session.game.world.registry); });
        }
        let ui = session.status_json();
        assert_eq!(ui["ui"]["bottles"][0]["potion"], "awkward");
        assert_eq!(ui["ui"]["fuel"], 19);
        assert!(session.ui_action("brew_take", 0));
        let taken = session.status_json();
        assert!(taken["ui"]["bottles"][0].is_null());
        let potion = session.game.inventory.slots.iter().flatten()
            .find(|stack| crate::potion::potion_name(stack, &session.game.world.registry).as_deref() == Some("awkward"));
        assert!(potion.is_some(), "brewed awkward potion goes back into inventory");
        let _ = std::fs::remove_dir_all(&world_dir);
    }
}

fn trade_offer_json(trade: &crate::villager::TradeOffer, game: &LegacyGame) -> Value {
    use crate::villager::TradeOffer;
    match trade {
        TradeOffer::BuyItems { item, count } => json!({
            "kind": "buy_items", "item": item, "count": count, "emeralds": 1,
        }),
        TradeOffer::SellForEmeralds { emeralds, item, count, meta, enchanted } => json!({
            "kind": "sell", "item": item, "count": count, "meta": meta,
            "emeralds": emeralds, "enchanted": enchanted,
        }),
        TradeOffer::SellBulkForEmerald { item, count, meta } => json!({
            "kind": "sell_bulk", "item": item, "count": count, "meta": meta, "emeralds": 1,
        }),
        TradeOffer::ItemAndEmeralds { buy_item, buy_count, emeralds, sell_item, sell_count, sell_meta } => json!({
            "kind": "item_and_emeralds", "buyItem": buy_item, "buyCount": buy_count,
            "emeralds": emeralds, "item": sell_item, "count": sell_count, "meta": sell_meta,
        }),
        TradeOffer::EnchantedBook { emeralds } => json!({
            "kind": "enchanted_book", "item": "enchanted_book", "count": 1, "emeralds": emeralds,
        }),
        TradeOffer::TreasureMap { emeralds, item } => json!({
            "kind": "map", "item": item, "count": 1, "emeralds": emeralds,
        }),
    }
}

fn item_json(stack: &Option<ItemStack>, game: &LegacyGame) -> Value {
    match stack {
        Some(stack) if !stack.is_empty() => {
            let registry = &game.world.registry;
            json!({
                "item": registry.item(stack.item_id).map(|i| i.name.as_str()).unwrap_or("unknown"),
                "id": stack.item_id,
                "count": stack.count,
                "meta": stack.meta,
            })
        }
        _ => Value::Null,
    }
}
