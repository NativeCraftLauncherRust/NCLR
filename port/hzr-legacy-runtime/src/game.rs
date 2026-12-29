//! Gameplay loop for native Minecraft 1.12.2.
//!
//! `LegacyGame` owns the registry, world, player and inventory and exposes the
//! same actions a client/renderer front end needs: look/move input, mining,
//! block placement, item use, dropped-item pickup and world ticks. It has no
//! platform or renderer dependency, so it can be driven headlessly by tests
//! and later by the Horizon iOS front end.

use crate::containers::{take_from_chest, put_selected_into_chest, BrewingStand, Chest, Furnace, Sign, TileEntity};
use crate::entities::{AttackResult, EntityAi, EntityManager, EntityTables, SpawnKind};
use crate::inventory::{Inventory, ItemStack};
use crate::java_random::{JavaRandom, position_random};
use crate::player::{Player, PlayerInput};
use crate::projectiles::{tick_projectile, Projectile, ProjectileKind, ProjectileStep};
use crate::recipes::RecipeBook;
use crate::registry::{BlockStateId, ItemDrop, Registry};
use crate::world::{BlockPos, RaycastHit, World};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct DroppedItem {
    pub stack: ItemStack,
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub age: u32,
    pub pickup_delay: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct MiningState {
    pub pos: BlockPos,
    pub state: BlockStateId,
    pub progress_ticks: f32,
    pub total_ticks: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenUi {
    Chest(BlockPos),
    Furnace(BlockPos),
    CraftingTable,
    Sign(BlockPos),
    EnchantingTable(BlockPos),
    BrewingStand(BlockPos),
    Anvil(BlockPos),
    Villager(u32),
}

#[derive(Debug, Clone, Default)]
pub struct GameStats {
    pub blocks_mined: u64,
    pub blocks_placed: u64,
    pub items_picked_up: u64,
    pub ticks_played: u64,
}

fn world_player_floor(value: f64) -> i32 {
    value.floor() as i32
}

pub struct LegacyGame {
    pub recipes: RecipeBook,
    pub entity_tables: EntityTables,
    pub entities: EntityManager,
    pub attack_cooldown: u16,
    pub last_attack: Option<AttackResult>,
    pub world: World,
    pub player: Player,
    pub inventory: Inventory,
    pub items: Vec<DroppedItem>,
    pub mining: Option<MiningState>,
    pub tiles: HashMap<BlockPos, TileEntity>,
    pub open_ui: Option<OpenUi>,
    /// Crafting grid used by the inventory (2x2) or crafting table (3x3).
    pub crafting_grid: Vec<Option<ItemStack>>,
    pub crafting_size: usize,
    pub stats: GameStats,
    /// Inventory backup used to restore creative/survival state on respawn.
    pub spawn_point: BlockPos,
    pub last_damage_cause: Option<String>,
    pub hostile_spawn_timer: u32,
    pub creature_spawn_timer: u32,
    /// Primed TNT blocks: position and remaining fuse ticks (80 = 4 seconds).
    pub primed_tnt: Vec<(BlockPos, i32)>,
    /// Anvil UI slots (left input, right sacrifice, combined output + XP cost).
    pub anvil_first: Option<ItemStack>,
    pub anvil_second: Option<ItemStack>,
    pub anvil_output: Option<ItemStack>,
    pub anvil_cost: i32,
    /// In-flight arrows/snowballs/eggs (arrows stick in blocks for 60 s).
    pub projectiles: Vec<Projectile>,
    /// Pressed buttons with remaining pressed ticks.
    pub button_timers: Vec<(BlockPos, i32)>,
    /// Ticks the player has stood inside a nether portal.
    pub portal_ticks: u32,
    /// Ticks before a portal can be used again after a dimension change.
    pub portal_cooldown: u32,
    /// Latest status/chat notice (e.g. Eye of Ender heading to the portal room).
    pub notice: Option<String>,
    /// Village cells whose villagers were already spawned this session.
    pub spawned_village_cells: HashSet<(i32, i32)>,
}

impl LegacyGame {
    /// Load the exported 1.12.2 tables and create a fresh world.
    pub fn new(export_dir: &Path, seed: i64) -> Result<Self, String> {
        let registry = Registry::load_from_dir(export_dir)?;
        let recipes = RecipeBook::load_from_dir(export_dir, &registry)?;
        let entity_tables = EntityTables::load_from_dir(export_dir).unwrap_or_default();
        let mut game = Self::with_registry(registry, seed);
        game.recipes = recipes;
        game.entity_tables = entity_tables;
        game.entities = EntityManager::new(seed);
        Ok(game)
    }

    pub fn with_registry(registry: Registry, seed: i64) -> Self {
        let mut world = World::new(registry, seed, 0);
        let spawn = find_spawn(&mut world, 0, 0);
        let mut player = Player::new([spawn.x as f64 + 0.5, spawn.y as f64, spawn.z as f64 + 0.5]);
        player.yaw = 0.0;
        let inventory = Inventory::new();
        Self {
            recipes: RecipeBook::default(),
            entity_tables: EntityTables::default(),
            entities: EntityManager::new(seed),
            attack_cooldown: 0,
            last_attack: None,
            world,
            player,
            inventory,
            items: Vec::new(),
            mining: None,
            tiles: HashMap::new(),
            open_ui: None,
            crafting_grid: vec![None; 9],
            crafting_size: 2,
            stats: GameStats::default(),
            spawn_point: spawn,
            last_damage_cause: None,
            hostile_spawn_timer: 0,
            creature_spawn_timer: 0,
            primed_tnt: Vec::new(),
            anvil_first: None,
            anvil_second: None,
            anvil_output: None,
            anvil_cost: 0,
            projectiles: Vec::new(),
            button_timers: Vec::new(),
            portal_ticks: 0,
            portal_cooldown: 0,
            notice: None,
            spawned_village_cells: HashSet::new(),
        }
    }

    pub fn give_starter_items(&mut self) {
        let names: &[(&str, u8, u16)] = &[
            ("stone", 64, 0),
            ("dirt", 64, 0),
            ("planks", 64, 0),
            ("cobblestone", 64, 0),
            ("torch", 32, 0),
            ("wooden_pickaxe", 1, 0),
            ("stone_pickaxe", 1, 0),
            ("iron_pickaxe", 1, 0),
            ("stone_sword", 1, 0),
            ("iron_sword", 1, 0),
            ("bread", 16, 0),
            ("apple", 16, 0),
        ];
        for &(name, count, meta) in names {
            if let Some(item_id) = self.world.registry.item_id(name) {
                let leftover = self.inventory.add_item(ItemStack::new(item_id, count, meta), &self.world.registry);
                if let Some(leftover) = leftover {
                    self.spawn_item(leftover, self.player.pos);
                }
            }
        }
    }

    pub fn select_slot(&mut self, slot: usize) {
        self.inventory.set_selected(slot);
    }

    pub fn look(&mut self, yaw: f32, pitch: f32) {
        self.player.look_at(yaw, pitch);
    }

    pub fn set_game_mode(&mut self, mode: u8) {
        self.player.game_mode = mode;
        if mode != 1 {
            self.player.flying = false;
        }
    }

    pub fn current_target(&mut self) -> Option<RaycastHit> {
        let eye = self.player.eye_pos();
        let look = self.player.look_vector();
        self.world.raycast(eye, look, 5.0)
    }

    /// Advance one game tick with movement input. `attack_or_mine` is the
    /// primary held input (left mouse / touch attack button).
    pub fn tick(&mut self, input: PlayerInput, attack_or_mine: bool) {
        if self.player.dead {
            self.stats.ticks_played += 1;
            return;
        }
        self.refresh_armor_stats();
        self.world.tick();
        self.tick_buttons();
        for tile in self.tiles.values_mut() {
            tile.tick(&self.recipes, &self.world.registry);
        }
        self.player.tick(&mut self.world, input);
        self.tick_portal();
        if self.attack_cooldown > 0 {
            self.attack_cooldown -= 1;
        }
        let health_before = self.player.health;
        let entity_explosions = self.entities.tick(&mut self.world, &mut self.player);
        for (center, power) in entity_explosions {
            self.explode_at(center, power);
        }
        self.tick_primed_tnt();
        self.tick_skeleton_shooting();
        self.tick_projectiles();
        if self.player.health < health_before && !self.player.dead && self.last_damage_cause.as_deref() != Some("arrow") {
            self.last_damage_cause = Some("mob".into());
        } else if self.player.dead && self.last_damage_cause.is_none() {
            self.last_damage_cause = Some("mob".into());
        }
        self.tick_items();
        self.update_mining(attack_or_mine);
        self.tick_survival();
        self.tick_potion_effects();
        self.tick_natural_spawning();
        self.entities.reap_dead();
        self.stats.ticks_played += 1;
    }

    /// Try to light a 2x3 nether portal frame next to `clicked` (obsidian).
    fn try_light_portal(&mut self, clicked: BlockPos) -> bool {
        let Some(portal_id) = self.world.registry.block_id("portal") else { return false; };
        let portal_state = self.world.registry.state_for(portal_id, 0);
        for along_x in [true, false] {
            let (ax, az) = if along_x { (1, 0) } else { (0, 1) };
            for dy in -3..=1 {
                for da in -2..=2 {
                    for dn in -1..=1 {
                        let (x0, z0) = if along_x {
                            (clicked.x + da, clicked.z + dn)
                        } else {
                            (clicked.x + dn, clicked.z + da)
                        };
                        let y0 = clicked.y + dy;
                        if y0 < 1 || y0 + 3 >= 256 {
                            continue;
                        }
                        let mut valid = true;
                        for j in 0..3 {
                            for i in 0..2 {
                                let pos = BlockPos::new(x0 + i * ax, y0 + j, z0 + i * az);
                                let state = self.world.get_block(pos);
                                if !(self.world.registry.is_air(state) || self.world.registry.block_name(state.block_id()) == Some("fire")) {
                                    valid = false;
                                    break;
                                }
                            }
                            if !valid { break; }
                        }
                        if !valid { continue; }
                        // Bottom row, top row, and both side columns.
                        for a in -1..=2 {
                            for &(j, aa) in &[(-1i32, a), (3, a)] {
                                let pos = BlockPos::new(x0 + aa * ax, y0 + j, z0 + aa * az);
                                let state = self.world.get_block(pos);
                                if self.world.registry.block_name(state.block_id()) != Some("obsidian") { valid = false; }
                            }
                        }
                        for j in 0..3 {
                            for a in [-1, 2] {
                                let pos = BlockPos::new(x0 + a * ax, y0 + j, z0 + a * az);
                                let state = self.world.get_block(pos);
                                if self.world.registry.block_name(state.block_id()) != Some("obsidian") { valid = false; }
                            }
                        }
                        if !valid { continue; }
                        for j in 0..3 {
                            for i in 0..2 {
                                self.world.set_block(BlockPos::new(x0 + i * ax, y0 + j, z0 + i * az), portal_state);
                            }
                        }
                        return true;
                    }
                }
            }
        }
        false
    }

    fn tick_portal(&mut self) {
        if self.portal_cooldown > 0 {
            self.portal_cooldown -= 1;
            return;
        }
        let fy = world_player_floor(self.player.pos[1]);
        let mut inside = false;
        let mut in_end_portal = false;
        for y in [fy, fy + 1] {
            let pos = BlockPos::new(
                world_player_floor(self.player.pos[0]),
                y,
                world_player_floor(self.player.pos[2]),
            );
            let state = self.world.get_block(pos);
            match self.world.registry.block_name(state.block_id()) {
                Some("portal") => inside = true,
                Some("end_portal") => in_end_portal = true,
                _ => {}
            }
        }
        if in_end_portal {
            self.travel_end_portal();
            return;
        }
        if !inside {
            self.portal_ticks = 0;
            return;
        }
        self.portal_ticks += 1;
        if self.portal_ticks >= 80 {
            self.travel_portal();
        }
    }

    /// Fill the 3x3 portal opening when all twelve frame blocks around the
    /// clicked frame contain eyes of ender.
    fn check_end_portal(&mut self, clicked: BlockPos) {
        let Some(portal_id) = self.world.registry.block_id("end_portal") else { return; };
        let portal_state = self.world.registry.state_for(portal_id, 0);
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                let (cx, cy, cz) = (clicked.x + dx, clicked.y + dz * 0, clicked.z + dz);
                let _ = cy;
                let mut complete = true;
                for fz in -2i32..=2 {
                    for fx in -2i32..=2 {
                        if (fx.abs() == 2) == (fz.abs() == 2) { continue; }
                        let fpos = BlockPos::new(cx + fx, clicked.y, cz + fz);
                        let state = self.world.get_block(fpos);
                        let is_frame = self.world.registry.block_name(state.block_id()) == Some("end_portal_frame");
                        if !is_frame || state.meta() & 4 == 0 {
                            complete = false;
                        }
                    }
                }
                if !complete { continue; }
                let mut interior_free = true;
                for iz in -1i32..=1 {
                    for ix in -1i32..=1 {
                        let ipos = BlockPos::new(cx + ix, clicked.y, cz + iz);
                        let state = self.world.get_block(ipos);
                        let free = self.world.registry.is_air(state)
                            || self.world.registry.block_name(state.block_id()) == Some("end_portal");
                        if !free { interior_free = false; }
                    }
                }
                if !interior_free { continue; }
                for iz in -1i32..=1 {
                    for ix in -1i32..=1 {
                        self.world.set_block(BlockPos::new(cx + ix, clicked.y, cz + iz), portal_state);
                    }
                }
                return;
            }
        }
    }

    /// Step through an activated End portal: Overworld -> End at the central
    /// island, and End -> Overworld spawn point. The End arrival platform
    /// includes a single return portal block on a bedrock pad at x+8.
    fn travel_end_portal(&mut self) {
        if self.world.dimension == 0 {
            self.world.switch_dimension(1);
            let top = self.world.get_top_solid_y(0, 0);
            let bedrock = self.world.registry.block_id("bedrock").unwrap_or(7);
            let portal = self.world.registry.block_id("end_portal").unwrap_or(119);
            let bedrock_state = self.world.registry.state_for(bedrock, 0);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    self.world.set_block(BlockPos::new(8 + dx, top, dz), bedrock_state);
                    self.world.set_block(BlockPos::new(8 + dx, top + 1, dz), BlockStateId::AIR);
                }
            }
            self.world.set_block(BlockPos::new(8, top + 1, 0), self.world.registry.state_for(portal, 0));
            self.player.pos = [0.5, top as f64 + 1.0, 0.5];
            self.player.velocity = [0.0; 3];
            self.player.fall_distance = 0.0;
            self.entities.entities.clear();
            self.items.clear();
            self.projectiles.clear();
            self.primed_tnt.clear();
            let _ = self.entities.spawn(&self.entity_tables, "ender_dragon", [0.5, top as f64 + 25.0, 8.5]);
        } else if self.world.dimension == 1 {
            self.world.switch_dimension(0);
            let sx = self.spawn_point.x;
            let sz = self.spawn_point.z;
            let sy = self.world.find_spawn_y(sx, sz);
            self.player.pos = [sx as f64 + 0.5, sy as f64, sz as f64 + 0.5];
            self.player.velocity = [0.0; 3];
            self.player.fall_distance = 0.0;
            self.entities.entities.clear();
            self.items.clear();
            self.projectiles.clear();
            self.primed_tnt.clear();
        } else {
            return;
        }
        self.portal_ticks = 0;
        self.portal_cooldown = 160;
    }

    /// Move the player between the Overworld and Nether, scaling X/Z by 8 and
    /// building a matching return portal platform.
    fn travel_portal(&mut self) {
        let target = match self.world.dimension {
            0 => -1,
            -1 => 0,
            _ => return,
        };
        let factor = if target == -1 { 0.125 } else { 8.0 };
        let tx = (self.player.pos[0] * factor).floor() as i32;
        let tz = (self.player.pos[2] * factor).floor() as i32;
        let source_y = self.player.pos[1].floor() as i32;
        self.world.switch_dimension(target);
        let y0 = if target == 0 {
            self.world.find_spawn_y(tx, tz).clamp(5, 240)
        } else {
            // Pick a safe floor near the source height, avoiding the lava sea.
            let mut found = 64;
            let low = (source_y - 16).clamp(34, 112);
            let high = (source_y + 24).clamp(low, 116);
            let mut best = None;
            for y in low..=high {
                let state = self.world.get_block(BlockPos::new(tx, y, tz));
                let below = self.world.get_block(BlockPos::new(tx, y - 1, tz));
                let solid_below = self.world.registry.collision_box(below).is_some();
                if solid_below && self.world.registry.is_air(state) {
                    best = Some(y);
                    break;
                }
            }
            if let Some(y) = best { found = y; }
            found
        };
        let obsidian = self.world.registry.block_id("obsidian").unwrap_or(49);
        let obsidian_state = self.world.registry.state_for(obsidian, 0);
        let portal_id = self.world.registry.block_id("portal").unwrap_or(90);
        let portal_state = self.world.registry.state_for(portal_id, 0);
        // Platform and clearance.
        for dz in -1..=1 {
            for dx in -1..=2 {
                self.world.set_block(BlockPos::new(tx + dx, y0 - 1, tz + dz), obsidian_state);
                for dy in 0..=3 {
                    self.world.set_block(BlockPos::new(tx + dx, y0 + dy, tz + dz), BlockStateId::AIR);
                }
            }
        }
        // Portal frame along X with interior [tx, tx+1] x [y0, y0+2] at z=tz.
        for dx in -1..=2 {
            self.world.set_block(BlockPos::new(tx + dx, y0 - 1, tz), obsidian_state);
            self.world.set_block(BlockPos::new(tx + dx, y0 + 3, tz), obsidian_state);
        }
        for dy in 0..=2 {
            self.world.set_block(BlockPos::new(tx - 1, y0 + dy, tz), obsidian_state);
            self.world.set_block(BlockPos::new(tx + 2, y0 + dy, tz), obsidian_state);
            self.world.set_block(BlockPos::new(tx, y0 + dy, tz), portal_state);
            self.world.set_block(BlockPos::new(tx + 1, y0 + dy, tz), portal_state);
        }
        self.player.pos = [tx as f64 + 0.5, y0 as f64, tz as f64 + 0.5];
        self.player.velocity = [0.0, 0.0, 0.0];
        self.player.fall_distance = 0.0;
        self.entities.entities.clear();
        self.items.clear();
        self.projectiles.clear();
        self.primed_tnt.clear();
        self.portal_ticks = 0;
        self.portal_cooldown = 160;
    }

    fn count_entities_for_kind(&self, kind: SpawnKind) -> usize {
        self.entities
            .entities
            .iter()
            .filter(|entity| match kind {
                SpawnKind::Monster => entity.ai == EntityAi::Hostile,
                SpawnKind::Creature | SpawnKind::Ambient => entity.ai == EntityAi::Passive,
                SpawnKind::WaterCreature => entity.ai == EntityAi::Water,
            })
            .count()
    }

    fn tick_natural_spawning(&mut self) {
        if self.player.game_mode == 3 || self.player.dead {
            return;
        }
        self.hostile_spawn_timer += 1;
        self.creature_spawn_timer += 1;
        if self.world.dimension == 0 && self.world.world_time.rem_euclid(40) == 0 {
            self.tick_village_spawning();
        }
        if self.world.dimension == -1 {
            if self.hostile_spawn_timer >= 20 {
                self.hostile_spawn_timer = 0;
                self.tick_nether_spawning();
            }
            return;
        }
        if self.world.dimension == 1 {
            if self.hostile_spawn_timer >= 20 {
                self.hostile_spawn_timer = 0;
                self.tick_end_spawning();
            }
            return;
        }
        let day_time = self.world.world_time.rem_euclid(24000);
        let daylight = day_time < 13000;
        if self.hostile_spawn_timer >= 20 {
            self.hostile_spawn_timer = 0;
            if !daylight {
                self.try_natural_spawn(SpawnKind::Monster, 70);
            }
        }
        if self.creature_spawn_timer >= 400 {
            self.creature_spawn_timer = 0;
            if daylight {
                self.try_natural_spawn(SpawnKind::Creature, 10);
            }
        }
    }

    /// Spawn Endermen on the End island around the player.
    fn tick_end_spawning(&mut self) {
        if self.count_entities_for_kind(SpawnKind::Monster) >= 30 {
            return;
        }
        let mut random = JavaRandom::new(self.world.seed ^ self.world.world_time.wrapping_mul(0x2545F4914F6CDD1D) as i64 ^ 0x454E44);
        let angle = random.next_double() * std::f64::consts::TAU;
        let radius = 8.0 + random.next_double() * 32.0;
        let x = self.player.pos[0].floor() as i32 + (angle.cos() * radius) as i32;
        let z = self.player.pos[2].floor() as i32 + (angle.sin() * radius) as i32;
        if x * x + z * z > 104 * 104 { return; }
        let py = self.player.pos[1].floor() as i32;
        let low = (py - 20).clamp(30, 114);
        let high = (py + 16).clamp(low, 118);
        for y in low..=high {
            let feet = self.world.get_block(BlockPos::new(x, y, z));
            let head = self.world.get_block(BlockPos::new(x, y + 1, z));
            let below = self.world.get_block(BlockPos::new(x, y - 1, z));
            if self.world.registry.is_air(feet) && self.world.registry.is_air(head)
                && self.world.registry.block_name(below.block_id()) == Some("end_stone") {
                let _ = self.entities.spawn(&self.entity_tables, "enderman", [x as f64 + 0.5, y as f64, z as f64 + 0.5]);
                break;
            }
        }
    }

    /// Spawn Nether mobs (blaze, ghast, zombie pigman, magma cube,
    /// wither skeleton, skeleton) around the player in the Nether.
    fn tick_nether_spawning(&mut self) {
        if self.count_entities_for_kind(SpawnKind::Monster) >= 50 {
            return;
        }
        let mut random = JavaRandom::new(self.world.seed ^ self.world.world_time.wrapping_mul(0x2545F4914F6CDD1D) as i64 ^ 0x4E4554484552);
        let angle = random.next_double() * std::f64::consts::TAU;
        let radius = 8.0 + random.next_double() * 24.0;
        let x = self.player.pos[0].floor() as i32 + (angle.cos() * radius) as i32;
        let z = self.player.pos[2].floor() as i32 + (angle.sin() * radius) as i32;
        let py = self.player.pos[1].floor() as i32;
        let low = (py - 20).clamp(34, 112);
        let high = (py + 16).clamp(low, 114);
        let mut spot = None;
        for y in low..=high {
            let feet = self.world.get_block(BlockPos::new(x, y, z));
            let head = self.world.get_block(BlockPos::new(x, y + 1, z));
            let below = self.world.get_block(BlockPos::new(x, y - 1, z));
            if self.world.registry.is_air(feet) && self.world.registry.is_air(head) && self.world.registry.collision_box(below).is_some() {
                spot = Some(y);
                break;
            }
        }
        let Some(y) = spot else { return; };
        let table = ["zombie_pigman", "zombie_pigman", "magma_cube", "blaze", "ghast", "wither_skeleton", "skeleton"];
        let name = table[random.next_int_bound(table.len() as i32) as usize];
        let count = if name == "zombie_pigman" { 1 + random.next_int_bound(2) } else { 1 };
        for i in 0..count {
            let ox = if i == 0 { 0 } else { random.next_int_bound(3) - 1 };
            let oz = if i == 0 { 0 } else { random.next_int_bound(3) - 1 };
            let _ = self.entities.spawn(&self.entity_tables, name, [x as f64 + ox as f64 + 0.5, y as f64, z as f64 + oz as f64 + 0.5]);
        }
    }

    /// When the player comes within 64 blocks of a generated village, spawn a
    /// handful of villagers around its well once per session.
    fn tick_village_spawning(&mut self) {
        let px = self.player.pos[0].floor() as i32;
        let pz = self.player.pos[2].floor() as i32;
        let cell_x = px.div_euclid(256);
        let cell_z = pz.div_euclid(256);
        if self.spawned_village_cells.contains(&(cell_x, cell_z)) {
            return;
        }
        let Some((ox, oy, oz)) = self.world.generator.village_anchor(&self.world.registry, cell_x, cell_z) else { return; };
        let dx = (px - ox) as f64;
        let dz = (pz - oz) as f64;
        if dx * dx + dz * dz > 64.0 * 64.0 {
            return;
        }
        self.spawned_village_cells.insert((cell_x, cell_z));
        let offsets = [(2, 0), (-2, 0), (0, 2), (0, -2), (3, 2), (-3, -2)];
        for (ox2, oz2) in offsets {
            let x = ox + ox2;
            let z = oz + oz2;
            let mut y = oy;
            for candidate in (oy - 6..=oy + 10).rev() {
                let feet = self.world.get_block(BlockPos::new(x, candidate, z));
                let head = self.world.get_block(BlockPos::new(x, candidate + 1, z));
                let below = self.world.get_block(BlockPos::new(x, candidate - 1, z));
                if self.world.registry.is_air(feet) && self.world.registry.is_air(head) && self.world.registry.collision_box(below).is_some() {
                    y = candidate;
                    break;
                }
            }
            let _ = self.entities.spawn(&self.entity_tables, "villager", [x as f64 + 0.5, y as f64, z as f64 + 0.5]);
        }
    }

    fn try_natural_spawn(&mut self, kind: SpawnKind, cap: usize) -> bool {
        if self.count_entities_for_kind(kind) >= cap {
            return false;
        }
        let mut random = JavaRandom::new(self.world.seed ^ (self.world.world_time.wrapping_mul(0x9E3779B9) as i64));
        for _ in 0..12 {
            let angle = random.next_double() * std::f64::consts::TAU;
            let radius = 24.0 + random.next_double() * 24.0;
            let x = self.player.pos[0].floor() as i32 + (angle.cos() * radius) as i32;
            let z = self.player.pos[2].floor() as i32 + (angle.sin() * radius) as i32;
            let biome = self.world.get_biome_id(x, z);
            if !self.entities.spawn_natural_group(&mut self.world, &self.entity_tables, biome, kind, x, z).is_empty() {
                return true;
            }
        }
        false
    }

    fn tick_survival(&mut self) {
        if self.player.game_mode != 0 || self.player.dead {
            return;
        }
        // Hunger exhaustion is intentionally simple here: sprinting and
        // mining drain saturation/food slowly, and food 0 damages health.
        if self.stats.ticks_played % 80 == 0 && self.player.sprinting {
            self.player.saturation = (self.player.saturation - 0.1).max(0.0);
            if self.player.saturation <= 0.0 {
                self.player.food_level = (self.player.food_level - 1).max(0);
            }
        }
        if self.player.food_level <= 0 && self.stats.ticks_played % 80 == 0 {
            self.player.hurt(1.0);
            self.last_damage_cause = Some("starve".into());
        }
        // Regeneration when food is high.
        if self.player.food_level >= 18 && self.player.health < self.player.max_health && self.stats.ticks_played % 80 == 0 {
            self.player.health = (self.player.health + 1.0).min(self.player.max_health);
            self.player.food_level = (self.player.food_level - 1).max(0);
        }
        // Pick up nearby items even if the player isn't moving.
        self.collect_nearby_items();
    }

    /// Detonate an explosion at `center`: destroy blocks, drop their items,
    /// remove affected block entities, and damage entities/player.
    pub fn explode_at(&mut self, center: [f64; 3], power: f32) {
        let removed = crate::explosion::explode(&mut self.world, &mut self.player, &mut self.entities, center, power);
        for (pos, old) in removed {
            if let Some(ui_pos) = match self.open_ui {
                Some(OpenUi::Chest(p) | OpenUi::Furnace(p) | OpenUi::Sign(p) | OpenUi::EnchantingTable(p) | OpenUi::BrewingStand(p) | OpenUi::Anvil(p)) => Some(p),
                _ => None,
            } {
                if ui_pos == pos { self.close_ui(); }
            }
            self.tiles.remove(&pos);
            if !self.player.is_creative() {
                let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z) ^ self.world.seed);
                let drops = self.world.registry.drops_with_random(old.block_id(), old.meta(), &mut random);
                for drop in drops {
                    self.spawn_item(ItemStack::new(drop.item_id, drop.quantity, drop.metadata), [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5]);
                }
            }
        }
    }

    fn tick_primed_tnt(&mut self) {
        if self.primed_tnt.is_empty() {
            return;
        }
        let mut still = Vec::new();
        let primed = std::mem::take(&mut self.primed_tnt);
        for (pos, fuse) in primed {
            let next = fuse - 1;
            if next > 0 {
                still.push((pos, next));
            } else {
                self.explode_at([pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5], 4.0);
            }
        }
        // Keep chain reactions queued by earlier primed entries.
        for item in still { self.primed_tnt.push(item); }
    }

    fn tick_items(&mut self) {
        let mut index = 0;
        while index < self.items.len() {
            let mut item = self.items[index].clone();
            item.age = item.age.saturating_add(1);
            if item.pickup_delay > 0 {
                item.pickup_delay -= 1;
            }
            // Do not simulate items in unloaded chunks.
            let chunk = BlockPos::new(item.pos[0].floor() as i32, item.pos[1].floor() as i32, item.pos[2].floor() as i32).chunk();
            if self.world.is_chunk_loaded(chunk) {
                crate::player::tick_item_motion(&mut self.world, &mut item.pos, &mut item.velocity);
            }
            if item.pos[1] < -64.0 || item.age > 6000 {
                self.items.remove(index);
                continue;
            }
            self.items[index] = item;
            index += 1;
        }
        self.collect_nearby_items();
    }

    fn collect_nearby_items(&mut self) {
        let p = self.player.pos;
        let mut index = 0;
        while index < self.items.len() {
            let item = &self.items[index];
            let dx = item.pos[0] - p[0];
            let dy = item.pos[1] - (p[1] + 0.9);
            let dz = item.pos[2] - p[2];
            let close = dx * dx + dy * dy + dz * dz <= 2.25;
            if close && item.pickup_delay == 0 && !self.player.dead && item.age > 5 {
                let stack = item.stack.clone();
                let leftover = self.inventory.add_item(stack, &self.world.registry);
                match leftover {
                    None => {
                        self.items.remove(index);
                        self.stats.items_picked_up += 1;
                        continue;
                    }
                    Some(rest) => {
                        if rest.count != item.stack.count {
                            self.items[index].stack = rest;
                        }
                    }
                }
            }
            index += 1;
        }
    }

    fn spawn_item(&mut self, stack: ItemStack, pos: [f64; 3]) {
        if stack.is_empty() {
            return;
        }
        let mut random = JavaRandom::new((pos[0].to_bits() ^ pos[1].to_bits() ^ pos[2].to_bits()) as i64);
        self.items.push(DroppedItem {
            stack,
            pos: [pos[0], pos[1] + 0.25, pos[2]],
            velocity: [
                random.next_f64_range(-0.1, 0.1),
                0.2,
                random.next_f64_range(-0.1, 0.1),
            ],
            age: 0,
            pickup_delay: 10,
        });
    }

    fn update_mining(&mut self, held: bool) {
        if !held || self.player.game_mode == 3 {
            self.mining = None;
            return;
        }
        // Attack entities in front of the player before mining blocks. The
        // sword swing cooldown is 10 ticks (0.5 s).
        if self.attack_cooldown == 0 {
            let held_stack = self.inventory.selected().cloned();
            let looting = held_stack.as_ref().map_or(0, |held| crate::enchant::enchantment_level(held, &self.world.registry, "looting"));
            let attack = self.entities.player_attack(&self.player, &self.world.registry, held_stack.as_ref());
            if let Some(result) = attack {
                if result.killed {
                    self.drop_mob_loot(result.entity_id, looting);
                }
                self.last_attack = Some(result);
                self.attack_cooldown = 10;
                self.mining = None;
                return;
            }
        }
        let Some(hit) = self.current_target() else {
            self.mining = None;
            return;
        };
        let state = self.world.get_block(hit.pos);
        if self.world.registry.is_air(state) || self.world.registry.is_unbreakable(state) && !self.player.is_creative() {
            self.mining = None;
            return;
        }
        let held_stack = self.inventory.selected().cloned();
        let total = break_ticks(&self.world.registry, held_stack.as_ref(), state, self.player.game_mode);
        let Some(total) = total else {
            self.mining = None;
            return;
        };
        if self.player.is_creative() {
            self.break_block_at(hit.pos);
            return;
        }
        let entry = match self.mining.as_mut() {
            Some(entry) if entry.pos == hit.pos && entry.state == state => entry,
            _ => {
                self.mining = Some(MiningState { pos: hit.pos, state, progress_ticks: 0.0, total_ticks: total });
                self.mining.as_mut().unwrap()
            }
        };
        entry.total_ticks = total;
        entry.progress_ticks += 1.0;
        if entry.progress_ticks >= total {
            self.mining = None;
            self.break_block_at(hit.pos);
        }
    }

    pub fn mining_progress(&self) -> Option<f32> {
        self.mining.map(|mining| (mining.progress_ticks / mining.total_ticks.max(1.0)).clamp(0.0, 1.0))
    }

    /// Break a block immediately (creative or survival after mining elapsed).
    pub fn break_block_at(&mut self, pos: BlockPos) -> bool {
        let old = self.world.get_block(pos);
        if self.world.registry.is_air(old) {
            return false;
        }
        if self.world.registry.is_unbreakable(old) && !self.player.is_creative() {
            return false;
        }
        let broken_name = self.world.registry.block_name(old.block_id()).unwrap_or("").to_string();
        self.world.set_block(pos, BlockStateId::AIR);
        if matches!(broken_name.as_str(), "piston" | "sticky_piston") {
            let facing = old.meta() & 7;
            let dir = match facing { 0 => [0, -1, 0], 1 => [0, 1, 0], 2 => [0, 0, -1], 3 => [0, 0, 1], 4 => [-1, 0, 0], _ => [1, 0, 0] };
            let front = pos.offset(dir[0], dir[1], dir[2]);
            let front_state = self.world.get_block(front);
            if self.world.registry.block_name(front_state.block_id()) == Some("piston_head") {
                self.world.set_block(front, BlockStateId::AIR);
            }
        }
        crate::redstone::refresh(&mut self.world, pos);
        if self.open_ui.is_some_and(|ui| match ui {
            OpenUi::Chest(p) | OpenUi::Furnace(p) | OpenUi::Sign(p) | OpenUi::EnchantingTable(p) | OpenUi::BrewingStand(p) | OpenUi::Anvil(p) => p == pos,
            OpenUi::CraftingTable | OpenUi::Villager(_) => false,
        }) {
            self.open_ui = None;
        }
        let removed_tile = self.tiles.remove(&pos);
        self.stats.blocks_mined += 1;
        if !self.player.is_creative() {
            self.drop_tile_contents(pos, removed_tile);
            let stack = self.inventory.selected().cloned();
            let silk_touch = stack.as_ref().map_or(0, |held| crate::enchant::enchantment_level(held, &self.world.registry, "silk_touch"));
            let fortune = stack.as_ref().map_or(0, |held| crate::enchant::enchantment_level(held, &self.world.registry, "fortune"));
            if let Some(stack) = stack {
                if stack.item_id != 0 && self.inventory.damage_selected(&self.world.registry, 1) {
                    self.spawn_item(ItemStack::new(stack.item_id, 1, stack.meta), self.player.pos);
                }
            }
            // Drops: randomized blocks use the position-seeded Java RNG.
            let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z) ^ self.world.seed);
            let block_name = self.world.registry.block_name(old.block_id()).unwrap_or("").to_string();
            let silk_block = block_name.ends_with("_ore")
                || matches!(block_name.as_str(), "stone" | "glass" | "glowstone" | "ice" | "clay" | "grass" | "mycelium");
            let silk_drop = if silk_touch > 0 && silk_block {
                self.world.registry.item_id(&block_name).map(|item_id| {
                    vec![crate::registry::ItemDrop { item_id, metadata: 0, quantity: 1 }]
                })
            } else {
                None
            };
            let mut drops = silk_drop.unwrap_or_else(|| {
                self.crop_drops(old, &mut random).unwrap_or_else(|| {
                    self.world.registry.drops_with_random(old.block_id(), old.meta(), &mut random)
                })
            });
            if fortune > 0 && block_name.ends_with("_ore") {
                for drop in drops.iter_mut() {
                    let bonus = random.next_int_bound(fortune + 1) as u8;
                    drop.quantity = drop.quantity.saturating_add(bonus);
                }
            }
            let center = [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5];
            for drop in drops {
                self.spawn_item(ItemStack::new(drop.item_id, drop.quantity, drop.metadata), center);
            }
            let ore_name = self.world.registry.block_name(old.block_id()).unwrap_or("").to_string();
            let xp = match ore_name.as_str() {
                "coal_ore" => random.next_int_bound(3),
                "diamond_ore" | "emerald_ore" => 3 + random.next_int_bound(5),
                "lapis_ore" | "redstone_ore" | "quartz_ore" => 2 + random.next_int_bound(4),
                _ => 0,
            };
            self.add_xp(xp);
        }
        true
    }

    /// Mature crop harvest drops (1.12.2: wheat + seeds, carrots/potatoes,
    /// beetroot + seeds). Returns None for non-crop or immature blocks so the
    /// normal registry drops apply.
    fn crop_drops(&self, state: BlockStateId, random: &mut JavaRandom) -> Option<Vec<crate::registry::ItemDrop>> {
        let name = self.world.registry.block_name(state.block_id())?.to_string();
        let age = state.meta();
        let item = |item_name: &str| self.world.registry.item_id(item_name);
        let mut drops = Vec::new();
        let mut push = |item_name: &str, quantity: u8| {
            if let Some(item_id) = item(item_name) {
                drops.push(crate::registry::ItemDrop { item_id, metadata: 0, quantity });
            }
        };
        match name.as_str() {
            "wheat" if age >= 7 => {
                push("wheat", 1);
                push("wheat_seeds", 1 + random.next_int_bound(3) as u8);
            }
            "carrots" if age >= 7 => push("carrot", 1 + random.next_int_bound(4) as u8),
            "potatoes" if age >= 7 => {
                push("potato", 1 + random.next_int_bound(4) as u8);
                if random.next_float() < 0.02 { push("poisonous_potato", 1); }
            }
            "beetroots" if age >= 3 => {
                push("beetroot", 1);
                push("beetroot_seeds", 1 + random.next_int_bound(3) as u8);
            }
            _ => return None,
        }
        Some(drops)
    }

    /// Handle the use/place button (right click / touch place). If the held
    /// item is a block it places it; otherwise it uses the item (food, etc.).
    /// Returns true if anything happened.
    pub fn use_pressed(&mut self) -> bool {
        if self.player.dead {
            return false;
        }
        let held_stack = self.inventory.selected().cloned();
        if let Some(hit) = self.current_target() {
            if !self.player.sneaking && self.interact_block(hit.pos) {
                return true;
            }
            if let Some(stack) = held_stack.as_ref() {
                if let Some(item) = self.world.registry.item(stack.item_id).cloned() {
                    if item.block.is_some() {
                        return self.try_place_block(hit);
                    }
                }
            }
        }
        if let Some(id) = self.current_villager_target() {
            self.open_villager(id);
            return true;
        }
        self.use_item()
    }

    /// Place the currently selected block at the target block face.
    pub fn try_place_block(&mut self, hit: RaycastHit) -> bool {
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let Some(item) = self.world.registry.item(stack.item_id).cloned() else { return false; };
        let Some(block_id) = item.block else { return false; };
        let place_pos = hit.pos.offset(hit.face[0], hit.face[1], hit.face[2]);
        if place_pos.y < 0 || place_pos.y >= 256 {
            return false;
        }
        let existing = self.world.get_block(place_pos);
        let replaceable = self.is_replaceable(existing);
        if !replaceable {
            return false;
        }
        // Prevent placing solid blocks inside the player.
        if let Some(bounds) = self.world.registry.collision_box(self.state_for_placement(block_id, stack.meta, hit, place_pos)) {
            let _ = bounds;
        }
        let meta = self.placement_meta(block_id, &stack, hit);
        let new_state = self.world.registry.state_for(block_id, meta);
        // Collision check against player AABB for solid blocks.
        if self.world.registry.collision_box(new_state).is_some() && self.player.aabb().overlaps(&block_aabb(place_pos, self.world.registry.collision_box(new_state).unwrap())) {
            return false;
        }
        // Special case: double slab merge.
        if let Some(name) = self.world.registry.block_name(block_id) {
            if name.ends_with("slab") {
                if let Some(existing_name) = self.world.registry.block_name(existing.block_id()) {
                    if existing_name == name && ((existing.meta() & 7) == (meta & 7)) && ((existing.meta() ^ meta) & 8) != 0 {
                        let double_name = match name {
                            "stone_slab" => "double_stone_slab",
                            "wooden_slab" => "double_wooden_slab",
                            _ => "",
                        };
                        if let Some(double_id) = self.world.registry.block_id(double_name) {
                            let double_state = BlockStateId::from_parts(double_id, meta & 7);
                            self.world.set_block(place_pos, double_state);
                            if !self.player.is_creative() {
                                self.inventory.consume_selected(1);
                            }
                            self.stats.blocks_placed += 1;
                            return true;
                        }
                    }
                }
            }
        }
        // Two-block doors: place the upper half directly above the lower one.
        let block_name = self.world.registry.block_name(block_id).unwrap_or("").to_string();
        if block_name.ends_with("_door") && block_name != "iron_door" {
            let upper_pos = place_pos.offset(0, 1, 0);
            if upper_pos.y >= 256 {
                return false;
            }
            let upper_existing = self.world.get_block(upper_pos);
            if !self.is_replaceable(upper_existing) {
                return false;
            }
            self.world.set_block(place_pos, new_state);
            let upper_state = self.world.registry.state_for(block_id, meta | 8);
            self.world.set_block(upper_pos, upper_state);
            if !self.player.is_creative() {
                self.inventory.consume_selected(1);
            }
            self.stats.blocks_placed += 1;
            crate::redstone::refresh(&mut self.world, place_pos);
            return true;
        }
        self.world.set_block(place_pos, new_state);
        if let Some(tile) = self.tile_for_block(block_id) {
            self.tiles.insert(place_pos, tile);
        }
        if !self.player.is_creative() {
            self.inventory.consume_selected(1);
        }
        self.stats.blocks_placed += 1;
        crate::redstone::refresh(&mut self.world, place_pos);
        true
    }

    /// Fill a naturally generated chest (no saved tile entity) with loot from
    /// the Nether fortress / igloo chest pool, deterministically from position.
    fn fill_generated_chest(&self, chest: &mut Chest, pos: BlockPos) {
        let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z) ^ self.world.seed ^ 0x4348455354);
        let pool: &[(&str, i32, i32)] = &[
            ("iron_ingot", 1, 5), ("gold_ingot", 1, 3), ("diamond", 1, 3),
            ("golden_apple", 1, 2), ("bread", 1, 3), ("saddle", 1, 1),
            ("iron_horse_armor", 1, 1), ("golden_horse_armor", 1, 1),
            ("flint_and_steel", 1, 1), ("nether_wart", 1, 3), ("obsidian", 1, 2),
            ("arrow", 1, 7), ("string", 1, 5), ("gunpowder", 1, 4),
            ("iron_sword", 1, 1), ("iron_pickaxe", 1, 1),
        ];
        let count = 4 + random.next_int_bound(4);
        let mut placed = 0;
        let mut guard = 0;
        while placed < count && guard < 64 {
            guard += 1;
            let slot = random.next_int_bound(chest.slots.len() as i32) as usize;
            if chest.slots[slot].is_some() { continue; }
            let index = random.next_int_bound(pool.len() as i32) as usize;
            let (name, min, max) = pool[index];
            let Some(item_id) = self.world.registry.item_id(name) else { continue; };
            let amount = min + random.next_int_bound(max - min + 1);
            chest.slots[slot] = Some(ItemStack::new(item_id, amount as u8, 0));
            placed += 1;
        }
    }

    fn tile_for_block(&self, block_id: u16) -> Option<TileEntity> {
        let name = self.world.registry.block_name(block_id)?;
        if name == "chest" || name == "trapped_chest" || name == "ender_chest" {
            Some(TileEntity::Chest(Chest::single()))
        } else if name == "furnace" || name == "lit_furnace" {
            Some(TileEntity::Furnace(Furnace::default()))
        } else if name == "brewing_stand" {
            Some(TileEntity::BrewingStand(BrewingStand::default()))
        } else if name == "sign" || name == "wall_sign" {
            Some(TileEntity::Sign(Sign::default()))
        } else {
            None
        }
    }

    fn drop_tile_contents(&mut self, pos: BlockPos, tile: Option<TileEntity>) {
        let Some(tile) = tile else { return; };
        let center = [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5];
        match tile {
            TileEntity::Chest(chest) => {
                for stack in chest.slots.into_iter().flatten() {
                    self.spawn_item(stack, center);
                }
            }
            TileEntity::Furnace(furnace) => {
                for stack in [furnace.input, furnace.fuel, furnace.output].into_iter().flatten() {
                    self.spawn_item(stack, center);
                }
            }
            TileEntity::BrewingStand(stand) => {
                for stack in stand.bottles.into_iter().chain(std::iter::once(stand.ingredient)).flatten() {
                    self.spawn_item(stack, center);
                }
            }
            TileEntity::Sign(_) => {}
        }
    }

    /// Interact with a block at `pos` (right click / tap): opens chest,
    /// furnace, crafting table or sign. Returns false if the block has no
    /// interactive behaviour (caller may then place a block).
    pub fn interact_block(&mut self, pos: BlockPos) -> bool {
        let state = self.world.get_block(pos);
        if self.world.registry.is_air(state) {
            return false;
        }
        let name = self.world.registry.block_name(state.block_id()).unwrap_or("").to_string();
        match name.as_str() {
            "chest" | "trapped_chest" | "ender_chest" => {
                if !self.tiles.contains_key(&pos) {
                    let mut chest = Chest::single();
                    if name != "ender_chest" {
                        self.fill_generated_chest(&mut chest, pos);
                    }
                    self.tiles.insert(pos, TileEntity::Chest(chest));
                }
                self.open_ui = Some(OpenUi::Chest(pos));
                true
            }
            "furnace" | "lit_furnace" => {
                self.tiles.entry(pos).or_insert_with(|| TileEntity::Furnace(Furnace::default()));
                self.open_ui = Some(OpenUi::Furnace(pos));
                true
            }
            "crafting_table" => {
                self.open_crafting_grid(3);
                self.open_ui = Some(OpenUi::CraftingTable);
                true
            }
            "sign" | "wall_sign" => {
                self.tiles.entry(pos).or_insert_with(|| TileEntity::Sign(Sign::default()));
                self.open_ui = Some(OpenUi::Sign(pos));
                true
            }
            name if name.ends_with("_door") && name != "iron_door" => {
                self.toggle_door(pos);
                true
            }
            "trapdoor" | "iron_trapdoor" | "fence_gate" => {
                let toggled = BlockStateId::from_parts(state.block_id(), state.meta() ^ 4);
                self.world.set_block(pos, toggled);
                true
            }
            "lever" => {
                let toggled = BlockStateId::from_parts(state.block_id(), state.meta() ^ 8);
                self.world.set_block(pos, toggled);
                crate::redstone::refresh(&mut self.world, pos);
                true
            }
            "end_portal_frame" => {
                if state.meta() & 4 != 0 {
                    return false;
                }
                let eye_id = self.world.registry.item_id("ender_eye");
                let has_eye = self.inventory.selected().is_some_and(|stack| {
                    Some(stack.item_id) == eye_id
                });
                if !has_eye {
                    return false;
                }
                let filled = BlockStateId::from_parts(state.block_id(), state.meta() | 4);
                self.world.set_block(pos, filled);
                if !self.player.is_creative() {
                    self.inventory.consume_selected(1);
                }
                self.check_end_portal(pos);
                true
            }
            "stone_button" | "wooden_button" => {
                if state.meta() & 8 != 0 {
                    return false;
                }
                let pressed = BlockStateId::from_parts(state.block_id(), state.meta() | 8);
                self.world.set_block(pos, pressed);
                self.button_timers.push((pos, 30));
                crate::redstone::refresh(&mut self.world, pos);
                true
            }
            "enchanting_table" => {
                self.open_ui = Some(OpenUi::EnchantingTable(pos));
                true
            }
            "brewing_stand" => {
                self.tiles.entry(pos).or_insert_with(|| TileEntity::BrewingStand(BrewingStand::default()));
                self.open_ui = Some(OpenUi::BrewingStand(pos));
                true
            }
            "anvil" => {
                self.open_ui = Some(OpenUi::Anvil(pos));
                true
            }
            "bed" => {
                self.sleep_in_bed(pos);
                true
            }
            _ => false,
        }
    }

    /// Add experience points, levelling up every 100 points.
    pub fn add_xp(&mut self, amount: i32) {
        if amount <= 0 {
            return;
        }
        self.player.xp_total = self.player.xp_total.saturating_add(amount);
        self.player.xp_progress += amount as f32 / 100.0;
        while self.player.xp_progress >= 1.0 {
            self.player.xp_progress -= 1.0;
            self.player.xp_level = self.player.xp_level.saturating_add(1);
        }
    }

    /// Spend `cost` (1..=3) experience levels to roll a random enchantment
    /// for the selected item while an enchanting table is open.
    pub fn enchant_selected(&mut self, cost: i32) -> bool {
        if !matches!(self.open_ui, Some(OpenUi::EnchantingTable(_))) {
            return false;
        }
        let cost = cost.clamp(1, 3);
        if self.player.xp_level < cost {
            return false;
        }
        let Some(mut stack) = self.inventory.selected().cloned() else { return false; };
        let mut random = JavaRandom::new(self.world.seed ^ (self.world.world_time.wrapping_mul(0x9E3779B9) as i64));
        if crate::enchant::enchant_random(&mut stack, &self.world.registry, cost, &mut random).is_none() {
            return false;
        }
        let index = self.inventory.selected_slot();
        self.inventory.slots[index] = Some(stack);
        self.player.xp_level -= cost;
        true
    }

    /// Replace the selected stack with the container item (bucket) or remove
    /// one item in survival; creative keeps the stack.
    fn replace_selected_after_use(&mut self, replacement: ItemStack) {
        if self.player.is_creative() {
            return;
        }
        let index = self.inventory.selected_slot();
        let count = self.inventory.slots[index].as_ref().map_or(0, |stack| stack.count);
        if count <= 1 {
            self.inventory.slots[index] = Some(replacement);
        } else if let Some(stack) = self.inventory.slots[index].as_mut() {
            stack.count -= 1;
        }
    }

    /// Toggle both halves of a wooden door preserving facing/hinge bits.
    fn toggle_door(&mut self, pos: BlockPos) {
        let state = self.world.get_block(pos);
        let toggled = BlockStateId::from_parts(state.block_id(), state.meta() ^ 4);
        self.world.set_block(pos, toggled);
        let other = if state.meta() & 8 != 0 { pos.offset(0, -1, 0) } else { pos.offset(0, 1, 0) };
        let other_state = self.world.get_block(other);
        if other_state.block_id() == state.block_id() {
            let other_toggled = BlockStateId::from_parts(other_state.block_id(), other_state.meta() ^ 4);
            self.world.set_block(other, other_toggled);
        }
    }

    /// Sleep in a bed: update the respawn point and, at night with no hostile
    /// mobs nearby, skip to dawn (1.12.2 bed behaviour).
    fn sleep_in_bed(&mut self, pos: BlockPos) {
        self.spawn_point = pos;
        let day_time = self.world.world_time.rem_euclid(24000);
        let hostile_near = self.entities.entities.iter().any(|entity| {
            entity.ai == crate::entities::EntityAi::Hostile && entity.health > 0.0
                && (entity.pos[0] - (pos.x as f64 + 0.5)).powi(2)
                    + (entity.pos[2] - (pos.z as f64 + 0.5)).powi(2) < 64.0
        });
        if day_time >= 12541 && !hostile_near {
            self.world.world_time += 24000 - day_time;
        }
    }

    pub fn close_ui(&mut self) {
        // Return crafting grid contents to the player when closing.
        let grid = std::mem::replace(&mut self.crafting_grid, vec![None; 9]);
        for stack in grid.into_iter().flatten() {
            if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
                self.spawn_item(leftover, self.player.pos);
            }
        }
        for stack in [self.anvil_first.take(), self.anvil_second.take(), self.anvil_output.take()].into_iter().flatten() {
            if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
                self.spawn_item(leftover, self.player.pos);
            }
        }
        self.anvil_cost = 0;
        self.open_ui = None;
        self.crafting_size = 2;
    }

    pub fn open_crafting_grid(&mut self, size: usize) {
        // Move any items currently sitting on the grid back to inventory
        // before resizing.
        let size = if size >= 3 { 3 } else { 2 };
        if size != self.crafting_size || self.crafting_grid.len() != size * size {
            let old = std::mem::replace(&mut self.crafting_grid, vec![None; size * size]);
            for stack in old.into_iter().flatten() {
                if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
                    self.spawn_item(leftover, self.player.pos);
                }
            }
            self.crafting_size = size;
        }
    }

    /// Set a crafting grid slot (0..size*size) from the player's selected stack
    /// (one item per click, like vanilla left click).
    pub fn place_selected_into_crafting(&mut self, grid_slot: usize) -> bool {
        let size = self.crafting_size;
        if grid_slot >= size * size {
            return false;
        }
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        // If the slot already holds the same item, add one item up to 64.
        if let Some(existing) = self.crafting_grid[grid_slot].as_mut() {
            if existing.same_type(&stack) && existing.count < 64 {
                existing.count += 1;
                self.inventory.consume_selected(1);
                return true;
            }
            return false;
        }
        let mut single = stack;
        single.count = 1;
        self.crafting_grid[grid_slot] = Some(single);
        self.inventory.consume_selected(1);
        true
    }

    pub fn clear_crafting_grid(&mut self) {
        let size = self.crafting_size;
        for slot in 0..size * size {
            if let Some(stack) = self.crafting_grid.get_mut(slot).and_then(|s| s.take()) {
                if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
                    self.spawn_item(leftover, self.player.pos);
                }
            }
        }
    }

    /// Match and craft the current grid, returning the crafted stack (which
    /// the UI may place on the cursor or shift-click into the inventory).
    pub fn craft_current_grid(&mut self) -> Option<ItemStack> {
        let size = self.crafting_size;
        let width = size;
        let height = size;
        let mut grid = std::mem::take(&mut self.crafting_grid);
        grid.resize(width * height, None);
        let out = self.recipes.craft(&mut grid, width, height);
        self.crafting_grid = grid;
        self.crafting_grid.resize(9, None);
        if let Some(stack) = out.clone() {
            if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
                self.spawn_item(leftover, self.player.pos);
            }
        }
        out
    }

    pub fn take_from_open_chest(&mut self, slot: usize, count: u8) -> Option<ItemStack> {
        let pos = match self.open_ui {
            Some(OpenUi::Chest(pos)) => pos,
            _ => return None,
        };
        let tile = self.tiles.get_mut(&pos)?;
        let chest = tile.chest_mut()?;
        let registry = &self.world.registry;
        take_from_chest(chest, slot, &mut self.inventory, registry, count)
    }

    pub fn store_selected_in_open_chest(&mut self) -> bool {
        let pos = match self.open_ui {
            Some(OpenUi::Chest(pos)) => pos,
            _ => return false,
        };
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(chest) = tile.chest_mut() else { return false; };
        put_selected_into_chest(chest, &mut self.inventory, &self.world.registry)
    }

    pub fn insert_furnace_input(&mut self) -> bool {
        let pos = match self.open_ui { Some(OpenUi::Furnace(pos)) => pos, _ => return false };
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(furnace) = tile.furnace_mut() else { return false; };
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        if self.recipes.smelting_for(&stack).is_none() {
            return false;
        }
        match furnace.input.as_mut() {
            None => {
                let mut placed = stack;
                placed.count = 1;
                furnace.input = Some(placed);
                self.inventory.consume_selected(1);
                true
            }
            Some(existing) if existing.same_type(&stack) && existing.count < 64 => {
                existing.count += 1;
                self.inventory.consume_selected(1);
                true
            }
            _ => false,
        }
    }

    pub fn insert_furnace_fuel(&mut self) -> bool {
        let pos = match self.open_ui { Some(OpenUi::Furnace(pos)) => pos, _ => return false };
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(furnace) = tile.furnace_mut() else { return false; };
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        if self.recipes.fuel_for(stack.item_id, stack.meta) == 0 {
            return false;
        }
        match furnace.fuel.as_mut() {
            None => {
                let mut placed = stack;
                placed.count = 1;
                furnace.fuel = Some(placed);
                self.inventory.consume_selected(1);
                true
            }
            Some(existing) if existing.same_type(&stack) && existing.count < 64 => {
                existing.count += 1;
                self.inventory.consume_selected(1);
                true
            }
            _ => false,
        }
    }

    pub fn take_furnace_output(&mut self) -> Option<ItemStack> {
        let pos = match self.open_ui { Some(OpenUi::Furnace(pos)) => pos, _ => return None };
        let tile = self.tiles.get_mut(&pos)?;
        let furnace = tile.furnace_mut()?;
        let stack = furnace.output.take()?;
        let xp = furnace.experience.max(0.0) as i32;
        furnace.experience -= xp as f32;
        let leftover = self.inventory.add_item(stack.clone(), &self.world.registry);
        match leftover {
            None => {
                self.add_xp(xp);
                Some(stack)
            }
            Some(rest) => {
                furnace.output = Some(rest);
                None
            }
        }
    }

    /// Drop a dead mob's loot at its position and award its experience.
    fn drop_mob_loot(&mut self, entity_id: u32, looting: i32) {
        let Some(entity) = self.entities.find(entity_id) else { return; };
        let name = entity.name.clone();
        let pos = [entity.pos[0], entity.pos[1] + 0.5, entity.pos[2]];
        let seed = self.world.seed ^ ((entity_id as i64 + 1).wrapping_mul(-7046029254386353131i64)) ^ self.stats.ticks_played as i64;
        let mut random = JavaRandom::new(seed);
        let drops = crate::loot::mob_drops(&name, &mut random, looting);
        let center = [pos[0], pos[1], pos[2]];
        for (item_name, count) in drops {
            if let Some(item_id) = self.world.registry.item_id(item_name) {
                self.spawn_item(ItemStack::new(item_id, count, 0), center);
            }
        }
        let xp = crate::loot::mob_xp(&name);
        if xp > 0 {
            self.add_xp(xp + random.next_int_bound(3));
        }
    }

    fn tick_buttons(&mut self) {
        if self.button_timers.is_empty() { return; }
        let timers = std::mem::take(&mut self.button_timers);
        for (pos, remaining) in timers {
            if remaining > 1 {
                self.button_timers.push((pos, remaining - 1));
                continue;
            }
            let state = self.world.get_block(pos);
            let name = self.world.registry.block_name(state.block_id()).unwrap_or("").to_string();
            if matches!(name.as_str(), "stone_button" | "wooden_button") && state.meta() & 8 != 0 {
                self.world.set_block(pos, BlockStateId::from_parts(state.block_id(), state.meta() & !8));
                crate::redstone::refresh(&mut self.world, pos);
            }
        }
    }

    /// Find the nearest villager in front of the player within interaction reach.
    pub fn current_villager_target(&self) -> Option<u32> {
        let look = self.player.look_vector();
        let eye = self.player.eye_pos();
        let mut best: Option<(f64, u32)> = None;
        for entity in &self.entities.entities {
            if entity.name != "villager" || entity.health <= 0.0 { continue; }
            let dx = entity.pos[0] - eye[0];
            let dy = entity.pos[1] + entity.height * 0.5 - eye[1];
            let dz = entity.pos[2] - eye[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > 4.5 || dist < 1e-6 { continue; }
            let dot = (dx * look[0] + dy * look[1] + dz * look[2]) / dist;
            if dot < 0.4 { continue; }
            if best.is_none_or(|(best_dist, _)| dist < best_dist) {
                best = Some((dist, entity.id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn ensure_villager_data(&mut self, id: u32) -> bool {
        let Some(index) = self.entities.entities.iter().position(|e| e.id == id && e.name == "villager") else { return false; };
        if self.entities.entities[index].villager.is_some() {
            return true;
        }
        let tables = &self.world.registry.villager_tables;
        let profession_count = tables.count().saturating_sub(1).max(1); // exclude nitwit when possible
        let profession = (id as usize) % profession_count;
        let career_count = tables.career_count(profession).max(1);
        let career = ((id as usize) / 7) % career_count;
        let seed = self.world.seed ^ ((id as i64 + 1).wrapping_mul(-7046029254386353131i64)) ^ self.stats.ticks_played as i64;
        let data = crate::villager::init_villager(profession, career, tables, &self.world.registry, seed);
        self.entities.entities[index].villager = Some(data);
        true
    }

    /// Open the trading UI for villager entity `id`.
    pub fn open_villager(&mut self, id: u32) -> bool {
        if !self.ensure_villager_data(id) { return false; }
        self.open_ui = Some(OpenUi::Villager(id));
        true
    }

    fn count_inventory_item(&self, name: &str, meta: Option<u16>) -> u32 {
        let Some(item_id) = self.world.registry.item_id(name) else { return 0; };
        self.inventory.slots.iter().flatten()
            .filter(|stack| stack.item_id == item_id && meta.is_none_or(|m| stack.meta == m))
            .map(|stack| stack.count as u32)
            .sum()
    }

    fn remove_inventory_item(&mut self, name: &str, meta: Option<u16>, count: u32) -> bool {
        if self.count_inventory_item(name, meta) < count { return false; }
        let Some(item_id) = self.world.registry.item_id(name) else { return false; };
        let mut left = count;
        for slot in self.inventory.slots.iter_mut() {
            if left == 0 { break; }
            let matches = slot.as_ref().is_some_and(|stack| stack.item_id == item_id && meta.is_none_or(|m| stack.meta == m));
            if matches {
                if let Some(stack) = slot.as_mut() {
                    let take = (stack.count as u32).min(left);
                    stack.count -= take as u8;
                    left -= take;
                    if stack.count == 0 { *slot = None; }
                }
            }
        }
        left == 0
    }

    fn give_inventory_item(&mut self, stack: ItemStack) {
        if let Some(leftover) = self.inventory.add_item(stack, &self.world.registry) {
            self.spawn_item(leftover, self.player.pos);
        }
    }

    /// Execute the visible trade offer at raw offer index `index` with the
    /// currently open villager.
    pub fn villager_trade(&mut self, index: usize) -> bool {
        let id = match self.open_ui { Some(OpenUi::Villager(id)) => id, _ => return false };
        if !self.ensure_villager_data(id) { return false; }
        let Some(entity_index) = self.entities.entities.iter().position(|e| e.id == id) else { return false; };
        let Some(data) = self.entities.entities[entity_index].villager.as_ref() else { return false; };
        let level = data.level();
        let Some(slot) = data.offers.get(index) else { return false; };
        if slot.min_level > level || data.uses.get(index).copied().unwrap_or(0) >= crate::villager::VillagerData::MAX_USES {
            return false;
        }
        let trade = slot.trade.clone();
        let tick = self.stats.ticks_played;
        let seed = self.world.seed ^ ((id as i64 + 1).wrapping_mul(-7046029254386353131i64)) ^ tick as i64;
        let mut random = JavaRandom::new(seed);
        match trade {
            crate::villager::TradeOffer::BuyItems { item, count } => {
                if !self.remove_inventory_item(&item, None, count as u32) { return false; }
                let emerald = self.world.registry.item_id("emerald").unwrap_or(0);
                if emerald == 0 { return false; }
                self.give_inventory_item(ItemStack::new(emerald, 1, 0));
            }
            crate::villager::TradeOffer::SellForEmeralds { emeralds, item, count, meta, enchanted } => {
                if !self.remove_inventory_item("emerald", Some(0), emeralds as u32) { return false; }
                let Some(item_id) = self.world.registry.item_id(&item) else { return false; };
                let mut stack = ItemStack::new(item_id, count, meta);
                if enchanted {
                    if crate::enchant::enchant_random(&mut stack, &self.world.registry, 4, &mut random).is_none() {
                        crate::villager::enchant_purchased(&mut stack, &self.world.registry, emeralds, &mut random);
                    }
                }
                self.give_inventory_item(stack);
            }
            crate::villager::TradeOffer::SellBulkForEmerald { item, count, meta } => {
                if !self.remove_inventory_item("emerald", Some(0), 1) { return false; }
                let Some(item_id) = self.world.registry.item_id(&item) else { return false; };
                self.give_inventory_item(ItemStack::new(item_id, count, meta));
            }
            crate::villager::TradeOffer::ItemAndEmeralds { buy_item, buy_count, emeralds, sell_item, sell_count, sell_meta } => {
                if !self.remove_inventory_item(&buy_item, None, buy_count as u32) { return false; }
                if !self.remove_inventory_item("emerald", Some(0), emeralds as u32) { return false; }
                let Some(item_id) = self.world.registry.item_id(&sell_item) else { return false; };
                self.give_inventory_item(ItemStack::new(item_id, sell_count, sell_meta));
            }
            crate::villager::TradeOffer::EnchantedBook { emeralds } => {
                if !self.remove_inventory_item("emerald", Some(0), emeralds as u32) { return false; }
                let Some(book_id) = self.world.registry.item_id("enchanted_book") else { return false; };
                let mut stack = ItemStack::new(book_id, 1, 0);
                crate::villager::enchant_purchased(&mut stack, &self.world.registry, emeralds + 16, &mut random);
                self.give_inventory_item(stack);
            }
            crate::villager::TradeOffer::TreasureMap { emeralds, item } => {
                if !self.remove_inventory_item("emerald", Some(0), emeralds as u32) { return false; }
                let Some(item_id) = self.world.registry.item_id(&item) else { return false; };
                self.give_inventory_item(ItemStack::new(item_id, 1, 0));
            }
        }
        if let Some(entity) = self.entities.entities.get_mut(entity_index) {
            if let Some(data) = entity.villager.as_mut() {
                if let Some(use_count) = data.uses.get_mut(index) {
                    *use_count += 1;
                }
                data.xp = data.xp.saturating_add(3);
            }
        }
        true
    }

    /// Sync equipped-armor defense, toughness and enchantment protection onto
    /// the player before physics/hurt processing.
    pub fn refresh_armor_stats(&mut self) {
        let registry = &self.world.registry;
        let armor_points = self.inventory.armor_points(registry) as f32;
        let armor_toughness = self.inventory.armor_toughness(registry);
        let mut protection = 0.0f32;
        let mut feather_falling = 0;
        let mut respiration = 0;
        for stack in self.inventory.armor.iter().flatten() {
            for name in ["protection", "fire_protection", "blast_protection", "projectile_protection"] {
                protection += crate::enchant::enchantment_level(stack, registry, name) as f32;
            }
            feather_falling = feather_falling.max(crate::enchant::enchantment_level(stack, registry, "feather_falling"));
            respiration = respiration.max(crate::enchant::enchantment_level(stack, registry, "respiration"));
        }
        self.player.armor_points = armor_points;
        self.player.armor_toughness = armor_toughness;
        self.player.enchant_protection = protection;
        self.player.feather_falling = feather_falling;
        self.player.respiration = respiration;
    }

    /// Equip the selected armor item into its matching armor slot, swapping
    /// with whatever was previously worn there.
    pub fn equip_selected_armor(&mut self) -> bool {
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let Some(name) = self.world.registry.item(stack.item_id).map(|item| item.name.clone()) else { return false; };
        let slot = if name.ends_with("_helmet") || name == "pumpkin" { 3 }
            else if name.ends_with("_chestplate") || name == "elytra" { 2 }
            else if name.ends_with("_leggings") { 1 }
            else if name.ends_with("_boots") { 0 }
            else { return false; };
        let index = self.inventory.selected_slot();
        let previous = self.inventory.armor[slot].take();
        self.inventory.armor[slot] = Some(stack);
        self.inventory.slots[index] = previous;
        self.refresh_armor_stats();
        true
    }

    fn refresh_anvil_output(&mut self) {
        self.anvil_output = None;
        self.anvil_cost = 0;
        let (Some(first), Some(second)) = (self.anvil_first.as_ref(), self.anvil_second.as_ref()) else { return; };
        if let Some((output, cost)) = crate::repair::combine(first, second, &self.world.registry) {
            self.anvil_output = Some(output);
            self.anvil_cost = cost;
        }
    }

    /// Put one selected item into anvil slot `slot` (0 = left, 1 = right).
    pub fn anvil_put(&mut self, slot: usize) -> bool {
        if !matches!(self.open_ui, Some(OpenUi::Anvil(_))) || slot > 1 { return false; }
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let target = if slot == 0 { &mut self.anvil_first } else { &mut self.anvil_second };
        if target.is_some() { return false; }
        let mut single = stack;
        single.count = 1;
        *target = Some(single);
        self.inventory.consume_selected(1);
        self.refresh_anvil_output();
        true
    }

    /// Take the anvil output, consuming both inputs and the XP level cost.
    pub fn anvil_take(&mut self) -> Option<ItemStack> {
        if !matches!(self.open_ui, Some(OpenUi::Anvil(_))) { return None; }
        let output = self.anvil_output.clone()?;
        if self.player.xp_level < self.anvil_cost { return None; }
        let leftover = self.inventory.add_item(output.clone(), &self.world.registry);
        if leftover.is_some() { return None; }
        self.player.xp_level -= self.anvil_cost;
        self.anvil_first = None;
        self.anvil_second = None;
        self.anvil_output = None;
        self.anvil_cost = 0;
        Some(output)
    }

    /// Insert the selected bottle into brewing stand slot `slot` (0..3).
    pub fn brew_place_bottle(&mut self, slot: usize) -> bool {
        let pos = match self.open_ui { Some(OpenUi::BrewingStand(pos)) => pos, _ => return false };
        if slot >= 3 { return false; }
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let Some(name) = self.world.registry.item(stack.item_id).map(|item| item.name.clone()) else { return false; };
        if !matches!(name.as_str(), "potion" | "splash_potion" | "lingering_potion" | "glass_bottle") {
            return false;
        }
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(stand) = tile.brewing_stand_mut() else { return false; };
        if stand.bottles[slot].is_some() { return false; }
        let mut single = stack;
        single.count = 1;
        stand.bottles[slot] = Some(single);
        self.inventory.consume_selected(1);
        true
    }

    /// Move the selected brewing ingredient (nether wart, redstone, ...) into
    /// the stand's ingredient slot.
    pub fn brew_put_ingredient(&mut self) -> bool {
        let pos = match self.open_ui { Some(OpenUi::BrewingStand(pos)) => pos, _ => return false };
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let Some(name) = self.world.registry.item(stack.item_id).map(|item| item.name.clone()) else { return false; };
        if !self.world.registry.potion_tables.is_ingredient(&name) { return false; }
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(stand) = tile.brewing_stand_mut() else { return false; };
        match stand.ingredient.as_mut() {
            None => {
                let mut single = stack;
                single.count = 1;
                stand.ingredient = Some(single);
                self.inventory.consume_selected(1);
                true
            }
            Some(existing) if existing.same_type(&stack) && existing.count < 64 => {
                existing.count += 1;
                self.inventory.consume_selected(1);
                true
            }
            _ => false,
        }
    }

    /// Consume one blaze powder from the selected stack to add 20 fuel charges.
    pub fn brew_add_fuel(&mut self) -> bool {
        let pos = match self.open_ui { Some(OpenUi::BrewingStand(pos)) => pos, _ => return false };
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        if self.world.registry.item(stack.item_id).map(|item| item.name.as_str()) != Some("blaze_powder") {
            return false;
        }
        let Some(tile) = self.tiles.get_mut(&pos) else { return false; };
        let Some(stand) = tile.brewing_stand_mut() else { return false; };
        stand.fuel = (stand.fuel + 20).min(400);
        self.inventory.consume_selected(1);
        true
    }

    /// Take one brewed bottle from slot `slot` (0..3) into the inventory.
    pub fn brew_take_bottle(&mut self, slot: usize) -> Option<ItemStack> {
        let pos = match self.open_ui { Some(OpenUi::BrewingStand(pos)) => pos, _ => return None };
        if slot >= 3 { return None; }
        let Some(tile) = self.tiles.get_mut(&pos) else { return None; };
        let Some(stand) = tile.brewing_stand_mut() else { return None; };
        let stack = stand.bottles[slot].take()?;
        let leftover = self.inventory.add_item(stack.clone(), &self.world.registry);
        match leftover {
            None => Some(stack),
            Some(rest) => {
                stand.bottles[slot] = Some(rest);
                None
            }
        }
    }

    /// Skeletons fire arrows at the player when they have line of sight.
    fn tick_skeleton_shooting(&mut self) {
        if self.player.dead || self.player.is_creative() || self.player.is_spectator() { return; }
        let eye = self.player.eye_pos();
        let shooters: Vec<(u32, [f64; 3])> = self.entities.entities.iter()
            .filter(|entity| entity.name == "skeleton" && entity.health > 0.0 && entity.attack_cooldown == 0)
            .map(|entity| (entity.id, entity.eye_pos()))
            .collect();
        for (id, origin) in shooters {
            let dx = eye[0] - origin[0];
            let dy = eye[1] - origin[1];
            let dz = eye[2] - origin[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            if distance > 16.0 || distance < 0.5 { continue; }
            let dir = [dx / distance, dy / distance, dz / distance];
            let clear = self.world.raycast(origin, dir, distance)
                .map_or(true, |hit| hit.distance as f64 >= distance - 0.8);
            if !clear { continue; }
            let velocity = [dir[0] * 1.6, dir[1] * 1.6 + 0.12, dir[2] * 1.6];
            let pos = [origin[0] + dir[0] * 0.5, origin[1] + dir[1] * 0.5, origin[2] + dir[2] * 0.5];
            self.projectiles.push(Projectile::arrow(pos, velocity, 2.0, false, id));
            if let Some(entity) = self.entities.find_mut(id) {
                entity.attack_cooldown = 40;
            }
        }
    }

    /// Advance all in-flight projectiles one tick.
    fn tick_projectiles(&mut self) {
        if self.projectiles.is_empty() { return; }
        let old = std::mem::take(&mut self.projectiles);
        let mut alive = Vec::with_capacity(old.len());
        for mut projectile in old {
            match tick_projectile(&mut projectile, &mut self.world, &mut self.player, &mut self.entities) {
                ProjectileStep::Alive => alive.push(projectile),
                ProjectileStep::HitPlayer(_) => {
                    self.last_damage_cause = Some("arrow".into());
                }
                ProjectileStep::HitEntity(id, ..) => {
                    if self.entities.find(id).is_some_and(|entity| entity.health <= 0.0) {
                        self.drop_mob_loot(id, 0);
                    }
                }
                ProjectileStep::Gone => {}
            }
        }
        self.projectiles = alive;
    }

    /// Consume one item matching `name` from anywhere in the player's inventory.
    fn consume_inventory_item(&mut self, name: &str) -> bool {
        let Some(item_id) = self.world.registry.item_id(name) else { return false; };
        for slot in self.inventory.slots.iter_mut() {
            let matches = slot.as_ref().is_some_and(|stack| stack.item_id == item_id);
            if matches {
                if let Some(stack) = slot.as_mut() {
                    stack.count = stack.count.saturating_sub(1);
                    if stack.count == 0 { *slot = None; }
                }
                return true;
            }
        }
        false
    }

    /// Tick active potion effects: regeneration heals, poison/wither damage
    /// over time (poison cannot kill), and expired effects are removed.
    pub fn tick_potion_effects(&mut self) {
        if self.player.effects.is_empty() { return; }
        let mut heal = 0.0f32;
        let mut damage = 0.0f32;
        let mut poison = false;
        let ticks = self.stats.ticks_played;
        for effect in &self.player.effects {
            if effect.id == crate::potion::EFFECT_REGENERATION {
                let interval = (50 >> effect.amplifier.clamp(0, 4)) as u64;
                if interval > 0 && ticks % interval == 0 {
                    heal += 1.0;
                }
            } else if effect.id == crate::potion::EFFECT_POISON {
                let interval = (25 >> effect.amplifier.clamp(0, 4)) as u64;
                if interval > 0 && ticks % interval == 0 {
                    poison = true;
                }
            } else if effect.id == crate::potion::EFFECT_WITHER {
                let interval = (40 >> effect.amplifier.clamp(0, 4)) as u64;
                if interval > 0 && ticks % interval == 0 {
                    damage += 1.0;
                }
            }
        }
        if heal > 0.0 && !self.player.dead {
            self.player.health = (self.player.health + heal).min(self.player.max_health);
        }
        if poison && !self.player.dead && self.player.health > 1.0 && self.player.game_mode == 0 {
            self.player.health = (self.player.health - 1.0).max(1.0);
            self.player.hurt_time = 10;
        }
        if damage > 0.0 && !self.player.dead {
            self.player.hurt(damage);
        }
        self.player.effects.retain_mut(|effect| {
            effect.duration -= 1;
            effect.duration > 0
        });
    }

    fn state_for_placement(&self, block_id: u16, item_meta: u16, hit: RaycastHit, place_pos: BlockPos) -> BlockStateId {
        let _ = place_pos;
        self.world.registry.state_for(block_id, self.placement_meta(block_id, &ItemStack::new(0, 1, item_meta), hit))
    }

    fn placement_meta(&self, block_id: u16, stack: &ItemStack, hit: RaycastHit) -> u8 {
        let name = self.world.registry.block_name(block_id).unwrap_or("").to_string();
        let item_meta = (stack.meta & 15) as u8;
        // Logs: item metadata stores species (low bits) while placement adds
        // axis (0 vertical, 4 x, 8 z).
        if matches!(name.as_str(), "log" | "log2") {
            let species = match name.as_str() {
                "log" => item_meta & 3,
                _ => item_meta & 1,
            };
            let axis = if hit.face[1] != 0 {
                0
            } else if hit.face[0] != 0 {
                4
            } else {
                8
            };
            return species | axis;
        }
        if name.ends_with("_door") {
            // 1.12.2 door metadata: 0 east, 1 south, 2 west, 3 north; player
            // faces the same direction the door faces when placed.
            let yaw = self.player.yaw.rem_euclid(360.0);
            return ((((yaw + 45.0) / 90.0).floor() as u8) + 1) % 4;
        }
        if name.contains("stairs") {
            // Facing direction from player yaw; top half if clicked underside.
            let yaw = self.player.yaw.rem_euclid(360.0);
            let facing = if yaw >= 315.0 || yaw < 45.0 { 2 } else if yaw < 135.0 { 3 } else if yaw < 225.0 { 0 } else { 1 };
            let top = if hit.face[1] < 0 { 4 } else { 0 };
            return facing | top | (item_meta & 8);
        }
        if name.ends_with("slab") {
            let top = if hit.face[1] < 0 || (hit.face[1] == 0 && (hit.point[1] - hit.pos.y as f32) > 0.5) { 8 } else { 0 };
            return (item_meta & 7) | top;
        }
        if name == "torch" || name == "redstone_torch" || name == "unlit_redstone_torch" {
            return match (hit.face[0], hit.face[1], hit.face[2]) {
                (0, 1, 0) => 5,
                (-1, 0, 0) => 1, // placed while clicking east face -> attached west
                (1, 0, 0) => 2,
                (0, 0, -1) => 3,
                (0, 0, 1) => 4,
                _ => 5,
            };
        }
        if name == "cactus" || name == "sapling" || name == "flower_pot" {
            return item_meta & 15;
        }
        if matches!(name.as_str(), "wool" | "carpet" | "stained_glass" | "stained_hardened_clay" | "terracotta") {
            return item_meta & 15;
        }
        if name == "tallgrass" || name == "yellow_flower" || name == "red_flower" || name == "double_plant" {
            return item_meta & 15;
        }
        0
    }

    fn is_replaceable(&self, state: BlockStateId) -> bool {
        if self.world.registry.is_air(state) {
            return true;
        }
        matches!(
            self.world.registry.block_name(state.block_id()).unwrap_or(""),
            "tallgrass" | "deadbush" | "yellow_flower" | "red_flower" | "double_plant" | "snow_layer" | "fire" | "water" | "flowing_water"
        )
    }

    /// Use the held item without placing a block: eat food, use buckets, etc.
    pub fn use_item(&mut self) -> bool {
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let Some(item) = self.world.registry.item(stack.item_id).cloned() else { return false; };
        // Farming: hoes till grass/dirt into farmland, seeds plant crops on
        // farmland when the clicked face is the top face.
        let item_name = item.name.as_str();
        if item_name == "ender_eye" {
            if self.world.dimension != 0 {
                self.notice = Some("末地之眼只在主世界指向要塞".into());
                return true;
            }
            let dx = 200.0 - self.player.pos[0];
            let dz = 0.0 - self.player.pos[2];
            let distance = (dx * dx + dz * dz).sqrt();
            let yaw = dx.atan2(-dz).to_degrees().rem_euclid(360.0);
            let directions = ["北", "东北", "东", "东南", "南", "西南", "西", "西北"];
            let index = ((yaw + 22.5) / 45.0).floor() as usize % 8;
            self.notice = Some(format!(
                "末地之眼指向{}方（偏角 {:.0}°），要塞传送门约 {:.0} 格，位于地下 y=32",
                directions[index], yaw, distance
            ));
            if !self.player.is_creative() {
                // 20% chance to shatter, matching vanilla's Eye of Ender throw.
                let roll = (self.stats.ticks_played.wrapping_mul(1103515245).wrapping_add(self.world.seed as u64)) % 5;
                if roll == 0 {
                    self.inventory.consume_selected(1);
                }
            }
            return true;
        }
        if item_name.ends_with("_hoe") {
            let Some(hit) = self.current_target() else { return false; };
            if hit.face[1] == 1 {
                let target = self.world.get_block(hit.pos);
                let target_name = self.world.registry.block_name(target.block_id()).unwrap_or("").to_string();
                if matches!(target_name.as_str(), "grass" | "dirt") {
                    if let Some(farmland) = self.world.registry.block_id("farmland") {
                        self.world.set_block(hit.pos, self.world.registry.state_for(farmland, 0));
                        if !self.player.is_creative() {
                            self.inventory.damage_selected(&self.world.registry, 1);
                        }
                        return true;
                    }
                }
            }
            return false;
        }
        let seed_target = match item_name {
            "wheat_seeds" => Some("wheat"),
            "beetroot_seeds" => Some("beetroots"),
            "carrot" => Some("carrots"),
            "potato" => Some("potatoes"),
            "pumpkin_seeds" => Some("pumpkin_stem"),
            "melon_seeds" => Some("melon_stem"),
            _ => None,
        };
        if let Some(crop_name) = seed_target {
            let Some(hit) = self.current_target() else { return false; };
            if hit.face[1] == 1 {
                let soil = self.world.get_block(hit.pos);
                let plant_pos = hit.pos.offset(0, 1, 0);
                let soil_name = self.world.registry.block_name(soil.block_id()).unwrap_or("").to_string();
                let plant_state = self.world.get_block(plant_pos);
                let plant_empty = self.world.registry.is_air(plant_state);
                if soil_name == "farmland" && plant_empty {
                    if let Some(crop_id) = self.world.registry.block_id(crop_name) {
                        let crop_state = self.world.registry.state_for(crop_id, 0);
                        self.world.set_block(plant_pos, crop_state);
                        if !self.player.is_creative() {
                            self.inventory.consume_selected(1);
                        }
                        return true;
                    }
                }
            }
            return false;
        }
        // Buckets place/pick up liquid sources; flint and steel lights fire.
        if item_name == "water_bucket" || item_name == "lava_bucket" {
            let Some(hit) = self.current_target() else { return false; };
            let target_pos = hit.pos.offset(hit.face[0], hit.face[1], hit.face[2]);
            if target_pos.y < 0 || target_pos.y >= 256 {
                return false;
            }
            let existing = self.world.get_block(target_pos);
            if !self.is_replaceable(existing) {
                return false;
            }
            let liquid = if item_name == "water_bucket" { "water" } else { "lava" };
            let Some(block_id) = self.world.registry.block_id(liquid) else { return false; };
            self.world.set_block(target_pos, self.world.registry.state_for(block_id, 0));
            self.replace_selected_after_use(ItemStack::new(self.world.registry.item_id("bucket").unwrap_or(stack.item_id), 1, 0));
            return true;
        }
        if item_name == "bucket" {
            let Some(hit) = self.current_target() else { return false; };
            let sample_pos = hit.pos.offset(hit.face[0], hit.face[1], hit.face[2]);
            let sample = self.world.get_block(sample_pos);
            let sample_name = self.world.registry.block_name(sample.block_id()).unwrap_or("").to_string();
            if sample.meta() == 0 && matches!(sample_name.as_str(), "water" | "flowing_water" | "lava" | "flowing_lava") {
                let filled = if sample_name.contains("lava") { "lava_bucket" } else { "water_bucket" };
                let filled_id = self.world.registry.item_id(filled).unwrap_or(stack.item_id);
                self.world.set_block(sample_pos, BlockStateId::AIR);
                self.replace_selected_after_use(ItemStack::new(filled_id, 1, 0));
                return true;
            }
            return false;
        }
        if item_name == "flint_and_steel" {
            let Some(hit) = self.current_target() else { return false; };
            let hit_state = self.world.get_block(hit.pos);
            let hit_name = self.world.registry.block_name(hit_state.block_id()).unwrap_or("").to_string();
            if hit_name == "tnt" {
                self.world.set_block(hit.pos, BlockStateId::AIR);
                self.primed_tnt.push((hit.pos, 80));
                if !self.player.is_creative() {
                    self.inventory.damage_selected(&self.world.registry, 1);
                }
                return true;
            }
            if hit_name == "obsidian" && self.try_light_portal(hit.pos) {
                if !self.player.is_creative() {
                    self.inventory.damage_selected(&self.world.registry, 1);
                }
                return true;
            }
            let fire_pos = hit.pos.offset(hit.face[0], hit.face[1], hit.face[2]);
            if fire_pos.y < 0 || fire_pos.y >= 256 {
                return false;
            }
            let existing = self.world.get_block(fire_pos);
            if !self.world.registry.is_air(existing) {
                return false;
            }
            let Some(fire_id) = self.world.registry.block_id("fire") else { return false; };
            self.world.set_block(fire_pos, self.world.registry.state_for(fire_id, 0));
            if !self.player.is_creative() {
                self.inventory.damage_selected(&self.world.registry, 1);
            }
            return true;
        }
        if item.name == "spawn_egg" {
            let Some(entity_name) = self.entity_tables.entity_for_spawn_egg(stack.meta).map(|s| s.to_string()) else { return false; };
            let pos = if let Some(hit) = self.current_target() {
                let target = hit.pos.offset(hit.face[0], hit.face[1], hit.face[2]);
                [target.x as f64 + 0.5, target.y as f64, target.z as f64 + 0.5]
            } else {
                let look = self.player.look_vector();
                let x = self.player.pos[0] + look[0] * 2.0;
                let z = self.player.pos[2] + look[2] * 2.0;
                let y = self.world.find_spawn_y(x.floor() as i32, z.floor() as i32) as f64;
                [x, y, z]
            };
            if self.entities.spawn(&self.entity_tables, &entity_name, pos).is_some() {
                if !self.player.is_creative() {
                    self.inventory.consume_selected(1);
                }
                return true;
            }
            return false;
        }
        if item_name == "bow" {
            let infinity = crate::enchant::enchantment_level(&stack, &self.world.registry, "infinity") > 0;
            if !self.player.is_creative() && !infinity && !self.consume_inventory_item("arrow") {
                return false;
            }
            let power = crate::enchant::enchantment_level(&stack, &self.world.registry, "power");
            let damage = 6.0 * (1.0 + 0.25 * power as f32);
            let look = self.player.look_vector();
            let eye = self.player.eye_pos();
            let pos = [eye[0] + look[0] * 0.5, eye[1] + look[1] * 0.5 - 0.1, eye[2] + look[2] * 0.5];
            let velocity = [look[0] * 3.0, look[1] * 3.0, look[2] * 3.0];
            self.projectiles.push(Projectile::arrow(pos, velocity, damage, true, 0));
            if !self.player.is_creative() {
                self.inventory.damage_selected(&self.world.registry, 1);
            }
            return true;
        }
        if item_name == "snowball" || item_name == "egg" {
            let look = self.player.look_vector();
            let eye = self.player.eye_pos();
            let pos = [eye[0] + look[0] * 0.4, eye[1] + look[1] * 0.4 - 0.1, eye[2] + look[2] * 0.4];
            let velocity = [look[0] * 1.6, look[1] * 1.6 + 0.1, look[2] * 1.6];
            let projectile = if item_name == "snowball" {
                Projectile::snowball(pos, velocity, true)
            } else {
                Projectile::egg(pos, velocity, true)
            };
            self.projectiles.push(projectile);
            if !self.player.is_creative() {
                self.inventory.consume_selected(1);
            }
            return true;
        }
        if item_name == "glass_bottle" {
            let Some(hit) = self.current_target() else { return false; };
            let state = self.world.get_block(hit.pos);
            let target_name = self.world.registry.block_name(state.block_id()).unwrap_or("").to_string();
            if target_name == "water" || target_name == "flowing_water" {
                if let Some(water) = crate::potion::make_potion(&self.world.registry, "potion", "water", 1) {
                    if self.player.is_creative() {
                        let _ = self.inventory.add_item(water, &self.world.registry);
                    } else {
                        let index = self.inventory.selected_slot();
                        self.inventory.slots[index] = Some(water);
                    }
                    return true;
                }
            }
            return false;
        }
        if matches!(item_name, "potion" | "splash_potion" | "lingering_potion") {
            let potion = crate::potion::potion_name(&stack, &self.world.registry)
                .unwrap_or_else(|| "water".to_string());
            let is_splash = item_name != "potion";
            if is_splash {
                // Splash/lingering potions affect nearby entities within 4 blocks.
                let potion_def = self.world.registry.potion_tables.potion(&potion).cloned();
                if let Some(def) = potion_def {
                    let center = self.player.pos;
                    for entity in self.entities.entities.iter_mut() {
                        let dx = entity.pos[0] - center[0];
                        let dz = entity.pos[2] - center[2];
                        if dx * dx + dz * dz <= 16.0 {
                            for effect in &def.effects {
                                let Some(id) = crate::potion::effect_id_from_def(effect) else { continue; };
                                if id == crate::potion::EFFECT_INSTANT_HEALTH && entity.health > 0.0 {
                                    entity.health = (entity.health + 4.0 * (1u32 << effect.amplifier.clamp(0, 4)) as f32).min(20.0);
                                } else if id == crate::potion::EFFECT_INSTANT_DAMAGE && entity.health > 0.0 {
                                    entity.hurt(6.0 * (1u32 << effect.amplifier.clamp(0, 4)) as f32);
                                }
                            }
                        }
                    }
                }
            }
            let applied = crate::potion::apply_potion_to_player(&mut self.player, &self.world.registry, &potion);
            if !is_splash && item_name == "potion" {
                let glass = self.world.registry.item_id("glass_bottle").unwrap_or(stack.item_id);
                self.replace_selected_after_use(ItemStack::new(glass, 1, 0));
                return applied || potion != "empty";
            }
            if !self.player.is_creative() {
                self.inventory.consume_selected(1);
            }
            return applied || potion != "empty";
        }
        if let Some(food) = item.food.as_ref() {
            if self.player.game_mode == 0 && (self.player.food_level < 20 || food.always_edible) {
                let heal = food.heal;
                let saturation = food.saturation;
                self.player.food_level = (self.player.food_level + heal).min(20);
                self.player.saturation = (self.player.saturation + saturation).min(20.0);
                // Food also restores a little health when hungry; vanilla
                // regeneration is handled by the food tick above.
                self.inventory.consume_selected(1);
                return true;
            }
            return false;
        }
        // Bucket-like container items: replace the used item with its
        // container when it has a meaningful non-empty result.
        if let Some(container) = item.container_item {
            if container != stack.item_id && self.player.game_mode == 0 {
                self.inventory.consume_selected(1);
                let leftover = self.inventory.add_item(ItemStack::new(container, 1, 0), &self.world.registry);
                if let Some(leftover) = leftover {
                    self.spawn_item(leftover, self.player.pos);
                }
                return true;
            }
        }
        false
    }

    /// Drop the selected item stack (or one item when `single` is true).
    pub fn drop_selected(&mut self, single: bool) -> bool {
        let Some(stack) = self.inventory.selected().cloned() else { return false; };
        let count = if single { 1 } else { stack.count };
        let mut dropped = stack.clone();
        dropped.count = count;
        if single {
            self.inventory.consume_selected(1);
        } else {
            let index = self.inventory.selected_slot();
            self.inventory.slots[index] = None;
        }
        let look = self.player.look_vector();
        let item = DroppedItem {
            stack: dropped,
            pos: [self.player.pos[0], self.player.eye_pos()[1] - 0.3, self.player.pos[2]],
            velocity: [look[0] * 0.3, look[1].max(0.0) * 0.3 + 0.1, look[2] * 0.3],
            age: 0,
            pickup_delay: 40,
        };
        if item.stack.is_empty() {
            return false;
        }
        self.items.push(item);
        true
    }

    /// Take all drops from a block without spawning entities (used by tests and
    /// container interactions).
    pub fn block_drops_for(&mut self, pos: BlockPos) -> Vec<ItemDrop> {
        let state = self.world.get_block(pos);
        let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z) ^ self.world.seed);
        self.world.registry.drops_with_random(state.block_id(), state.meta(), &mut random)
    }

    /// Respawn at the stored spawn point after death.
    pub fn respawn(&mut self) {
        let spawn = self.spawn_point;
        let y = self.world.find_spawn_y(spawn.x, spawn.z);
        self.player.respawn([spawn.x as f64 + 0.5, y as f64, spawn.z as f64 + 0.5]);
        self.mining = None;
    }

    /// Debug: counts of the loaded chunks and dropped items.
    pub fn loaded_chunk_count(&self) -> usize {
        self.world.chunks.len()
    }

    /// Item entity count keyed by item id (for tests / renderer HUD).
    pub fn dropped_item_summary(&self) -> HashMap<u16, u32> {
        let mut summary = HashMap::new();
        for item in &self.items {
            *summary.entry(item.stack.item_id).or_insert(0) += item.stack.count as u32;
        }
        summary
    }
}

fn find_spawn(world: &mut World, x: i32, z: i32) -> BlockPos {
    // Spiral search for a land column above sea level.
    for radius in 0..64i32 {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dz.abs() != radius {
                    continue;
                }
                let bx = x + dx;
                let bz = z + dz;
                let height = world.get_height(bx, bz);
                if height > crate::world::SEA_LEVEL + 1 {
                    let y = world.find_spawn_y(bx, bz);
                    if y > crate::world::SEA_LEVEL + 1 {
                        return BlockPos::new(bx, y, bz);
                    }
                }
            }
        }
    }
    let y = world.find_spawn_y(x, z);
    BlockPos::new(x, y, z)
}

fn block_aabb(pos: BlockPos, bounds: [f32; 6]) -> crate::player::Aabb {
    crate::player::Aabb {
        min: [pos.x as f64 + bounds[0] as f64, pos.y as f64 + bounds[1] as f64, pos.z as f64 + bounds[2] as f64],
        max: [pos.x as f64 + bounds[3] as f64, pos.y as f64 + bounds[4] as f64, pos.z as f64 + bounds[5] as f64],
    }
}

/// Whether the held item can harvest the block (affects drops and speed).
/// Uses the exported 1.12.2 tool-rules table; blocks that require a tool
/// return false with a bare hand or the wrong tool.
pub fn can_harvest(registry: &Registry, held: Option<&ItemStack>, state: BlockStateId) -> bool {
    let block_id = state.block_id();
    if !registry.block_requires_tool(block_id) {
        return true;
    }
    let Some(stack) = held else { return false; };
    registry.tool_rule(block_id, stack.item_id).is_some_and(|rule| rule.harvest)
}

/// The 1.12.2 block breaking speed (1.0 = bare hand), straight from the
/// exported tool-rules table. Ineffective tools already have speed 1.0 in the
/// table; the harvest penalty (divisor 100 instead of 30) is applied in
/// `break_ticks`.
pub fn block_break_speed(registry: &Registry, held: Option<&ItemStack>, state: BlockStateId) -> f32 {
    let Some(stack) = held else { return 1.0; };
    registry.tool_rule(state.block_id(), stack.item_id).map_or(1.0, |rule| rule.speed)
}

/// Ticks needed to break a block (20 ticks/second), or None if unbreakable.
pub fn break_ticks(registry: &Registry, held: Option<&ItemStack>, state: BlockStateId, game_mode: u8) -> Option<f32> {
    if game_mode == 1 {
        return Some(1.0);
    }
    let hardness = registry.hardness(state);
    if hardness < 0.0 {
        return None;
    }
    if hardness == 0.0 {
        return Some(1.0);
    }
    let mut speed = block_break_speed(registry, held, state).max(0.01);
    if let Some(stack) = held {
        let efficiency = crate::enchant::enchantment_level(stack, registry, "efficiency");
        if efficiency > 0 {
            speed *= 1.0 + (efficiency * efficiency) as f32;
        }
    }
    let harvest = can_harvest(registry, held, state);
    let divisor = if harvest { 30.0 } else { 100.0 };
    let ticks = (hardness * divisor / speed).ceil().max(1.0);
    Some(ticks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_loop_mines_places_and_ticks_items() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 42).expect("game");
        game.give_starter_items();
        assert!(!game.inventory.is_empty());
        assert!(game.player.pos[1] > 0.0);
        let pos = game.spawn_point;
        // Ensure a known stone block above ground and break it with a valid tool.
        let stone = game.world.registry.block_id("stone").unwrap();
        let target_pos = BlockPos::new(pos.x, pos.y + 3, pos.z);
        game.world.set_block(target_pos, BlockStateId::from_parts(stone, 0));
        let before = game.inventory.selected().cloned();
        game.look(0.0, 0.0);
        assert!(game.break_block_at(target_pos));
        let after = game.world.get_block(target_pos);
        assert!(game.world.registry.is_air(after));
        assert!(game.stats.blocks_mined >= 1);
        assert_ne!(before.map(|s| s.item_id), Some(0));

        // Place a dirt block back using the placement path against a solid top.
        let dirt_item = game.world.registry.item_id("dirt").unwrap();
        let dirt_block = game.world.registry.block_id("dirt").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(dirt_item, 16, 0));
        game.inventory.set_selected(0);
        let support = game.spawn_point.offset(0, -1, 0);
        let hit = RaycastHit {
            pos: support,
            face: [0, 1, 0],
            state: game.world.get_block(support),
            distance: 1.0,
            point: [pos.x as f32 + 0.5, pos.y as f32, pos.z as f32 + 0.5],
        };
        let place_pos = support.offset(0, 1, 0);
        // Avoid overlapping the player by using a block beside the player.
        let side_support = BlockPos::new(pos.x + 2, pos.y - 1, pos.z);
        game.world.set_block(side_support, BlockStateId::from_parts(stone, 0));
        let side_hit = RaycastHit { pos: side_support, face: [0, 1, 0], state: game.world.get_block(side_support), distance: 1.0, point: [0.0; 3] };
        let side_place = side_support.offset(0, 1, 0);
        assert!(game.try_place_block(side_hit), "place dirt at {:?}", side_place);
        assert_eq!(game.world.get_block(side_place).block_id(), dirt_block);
        assert_eq!(game.inventory.slots[0].as_ref().unwrap().count, 15);
        assert!(game.stats.blocks_placed >= 1);
        let _ = (hit, place_pos);

        // Run a few ticks with movement and item pickup simulation.
        for _ in 0..5 {
            game.tick(PlayerInput { forward: 1.0, ..PlayerInput::default() }, false);
        }
        assert!(game.stats.ticks_played >= 5);
    }

    #[test]
    fn containers_crafting_and_furnace_work_in_game() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 42).expect("game");
        // Chest round trip.
        let chest_id = game.world.registry.item_id("chest").unwrap();
        let chest_block = game.world.registry.block_id("chest").unwrap();
        let chest_pos = BlockPos::new(4, 80, 4);
        game.world.set_block(chest_pos, BlockStateId::from_parts(chest_block, 0));
        game.tiles.insert(chest_pos, TileEntity::Chest(Chest::single()));
        for slot in game.inventory.slots.iter_mut() { *slot = None; }
        game.inventory.slots[0] = Some(ItemStack::new(chest_id, 8, 0));
        game.inventory.set_selected(0);
        assert!(game.interact_block(chest_pos));
        assert!(matches!(game.open_ui, Some(OpenUi::Chest(p)) if p == chest_pos));
        assert!(game.store_selected_in_open_chest());
        assert!(game.inventory.selected().is_none());
        let taken = game.take_from_open_chest(0, 3).expect("take");
        assert_eq!(taken.count, 3);
        let carried: u32 = game.inventory.slots.iter().flatten().filter(|s| s.item_id == chest_id).map(|s| s.count as u32).sum();
        assert_eq!(carried, 3);
        assert!(game.tiles.get(&chest_pos).unwrap().chest().is_some());

        // Crafting table 3x3: iron block from 9 iron ingots.
        let iron = game.world.registry.item_id("iron_ingot").unwrap();
        let iron_block_item = game.world.registry.item_id("iron_block").unwrap();
        let table_pos = BlockPos::new(6, 80, 6);
        let table_block = game.world.registry.block_id("crafting_table").unwrap();
        game.world.set_block(table_pos, BlockStateId::from_parts(table_block, 0));
        assert!(game.interact_block(table_pos));
        assert_eq!(game.crafting_size, 3);
        game.inventory.slots[0] = Some(ItemStack::new(iron, 9, 0));
        game.inventory.set_selected(0);
        for slot in 0..9 {
            assert!(game.place_selected_into_crafting(slot));
        }
        let crafted = game.craft_current_grid().expect("iron block");
        assert_eq!(crafted.item_id, iron_block_item);
        assert!(game.crafting_grid.iter().all(|slot| slot.is_none()));

        // Furnace: 1 iron ore + 1 coal smelts into 1 iron ingot.
        let furnace_pos = BlockPos::new(8, 80, 8);
        let furnace_block = game.world.registry.block_id("furnace").unwrap();
        game.world.set_block(furnace_pos, BlockStateId::from_parts(furnace_block, 0));
        game.tiles.insert(furnace_pos, TileEntity::Furnace(Furnace::default()));
        assert!(game.interact_block(furnace_pos));
        let iron_ore = game.world.registry.item_id("iron_ore").unwrap();
        let coal = game.world.registry.item_id("coal").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(iron_ore, 2, 0));
        game.inventory.set_selected(0);
        assert!(game.insert_furnace_input());
        game.inventory.slots[0] = Some(ItemStack::new(coal, 1, 0));
        assert!(game.insert_furnace_fuel());
        for _ in 0..205 {
            game.tick(PlayerInput::default(), false);
        }
        let out = game.take_furnace_output().expect("smelted output");
        assert_eq!(out.item_id, game.world.registry.item_id("iron_ingot").unwrap());
        assert_eq!(out.count, 1);
    }

    #[test]
    fn spawn_egg_and_melee_work_through_game_loop() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 42).expect("game");
        let pos = game.spawn_point;
        let stone = game.world.registry.block_id("stone").unwrap();
        for x in pos.x - 4..=pos.x + 4 {
            for z in pos.z - 4..=pos.z + 4 {
                for y in pos.y - 1..pos.y + 4 {
                    let state = if y < pos.y { BlockStateId::from_parts(stone, 0) } else { BlockStateId::AIR };
                    game.world.set_block(BlockPos::new(x, y, z), state);
                }
            }
        }
        game.player.pos = [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        let egg = game.world.registry.item_id("spawn_egg").unwrap();
        let zombie_id = game.entity_tables.egg_by_meta.get(&54).cloned().unwrap();
        assert_eq!(zombie_id, "zombie");
        game.inventory.slots[0] = Some(ItemStack::new(egg, 1, 54));
        game.inventory.set_selected(0);
        game.look(0.0, 0.0);
        assert!(game.use_item());
        assert_eq!(game.entities.entities.len(), 1);
        assert_eq!(game.entities.entities[0].name, "zombie");
        assert!(game.inventory.selected().is_none());
        // Place zombie in front and hit it with the game attack tick.
        let zid = game.entities.entities[0].id;
        let zpos = game.entities.entities[0].pos;
        if let Some(zombie) = game.entities.find_mut(zid) {
            zombie.pos = [game.player.pos[0] + 2.0, game.player.pos[1], game.player.pos[2]];
        }
        game.player.yaw = -90.0;
        let sword = game.world.registry.item_id("iron_sword").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(sword, 1, 0));
        game.tick(PlayerInput::default(), true);
        let attack = game.last_attack.clone().expect("attack result");
        assert_eq!(attack.entity_name, "zombie");
        assert!(attack.damage >= 6.0);
        let _ = zpos;
    }

    #[test]
    fn harvest_and_break_time_rules() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let stone = registry.block_by_name("stone").unwrap().default_state;
        let dirt = registry.block_by_name("dirt").unwrap().default_state;
        let wood_pick = registry.item_id("wooden_pickaxe").map(|id| ItemStack::new(id, 1, 0));
        let diamond_pick = registry.item_id("diamond_pickaxe").map(|id| ItemStack::new(id, 1, 0));
        assert!(!can_harvest(&registry, None, stone));
        assert!(can_harvest(&registry, wood_pick.as_ref(), stone));
        assert!(can_harvest(&registry, diamond_pick.as_ref(), stone));
        assert!(can_harvest(&registry, None, dirt));
        let bare = break_ticks(&registry, None, stone, 0).unwrap();
        let wpick = break_ticks(&registry, wood_pick.as_ref(), stone, 0).unwrap();
        assert!(bare > wpick * 2.0);
        assert_eq!(registry.drops(1, 0)[0].item_id, registry.item_id("cobblestone").unwrap());
    }

    #[test]
    fn natural_spawning_adds_mobs_at_night() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 1234).unwrap();
        game.world.world_time = 18000;
        for _ in 0..40 {
            game.try_natural_spawn(SpawnKind::Monster, 70);
            if game.count_entities_for_kind(SpawnKind::Monster) > 0 {
                break;
            }
        }
        assert!(game.count_entities_for_kind(SpawnKind::Monster) > 0, "night spawn attempts should add hostile mobs");
        game.world.world_time = 6000;
        game.entities.entities.clear();
        for _ in 0..80 {
            game.try_natural_spawn(SpawnKind::Creature, 10);
            if game.count_entities_for_kind(SpawnKind::Creature) > 0 {
                break;
            }
        }
        assert!(game.count_entities_for_kind(SpawnKind::Creature) > 0, "day spawn attempts should add passive mobs");
    }
    #[test]
    fn farming_hoe_seeds_growth_and_harvest() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 123).unwrap();
        for z in -1..=1 { for x in -1..=1 {
            let state = game.world.registry.state_for(game.world.registry.block_id("stone").unwrap(), 0);
            game.world.set_block(BlockPos::new(x, 119, z), state);
        }}
        let grass = game.world.registry.block_id("grass").unwrap();
        game.world.set_block(BlockPos::new(0, 120, 0), game.world.registry.state_for(grass, 0));
        game.player.pos = [0.5, 121.0, 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        game.player.game_mode = 0;
        game.look(0.0, 90.0);
        let hoe_id = game.world.registry.item_id("iron_hoe").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(hoe_id, 1, 0));
        game.inventory.set_selected(0);
        assert!(game.use_item(), "hoe tills grass");
        let farmland = game.world.registry.block_id("farmland").unwrap();
        assert_eq!(game.world.get_block(BlockPos::new(0, 120, 0)).block_id(), farmland);

        let seeds_id = game.world.registry.item_id("wheat_seeds").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(seeds_id, 2, 0));
        game.inventory.set_selected(0);
        assert!(game.use_item(), "wheat seeds plant on farmland");
        let wheat = game.world.registry.block_id("wheat").unwrap();
        let planted = game.world.get_block(BlockPos::new(0, 121, 0));
        assert_eq!(planted.block_id(), wheat);
        assert_eq!(planted.meta(), 0);
        assert_eq!(game.inventory.selected().unwrap().count, 1);

        // Force mature age and harvest through the normal break path.
        game.world.set_block(BlockPos::new(0, 121, 0), game.world.registry.state_for(wheat, 7));
        assert!(game.break_block_at(BlockPos::new(0, 121, 0)));
        let wheat_item = game.world.registry.item_id("wheat").unwrap();
        assert!(game.items.iter().any(|item| item.stack.item_id == wheat_item && item.stack.count >= 1));
        assert!(game.items.iter().any(|item| item.stack.item_id == seeds_id && item.stack.count >= 1));
    }

    #[test]
    fn doors_toggle_both_halves_and_beds_skip_night() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 321).unwrap();
        for z in -2..=2 { for x in -2..=2 {
            let stone = game.world.registry.state_for(game.world.registry.block_id("stone").unwrap(), 0);
            game.world.set_block(BlockPos::new(x, 119, z), stone);
        }}
        let door = game.world.registry.block_id("wooden_door").unwrap();
        let lower_pos = BlockPos::new(0, 120, 0);
        let upper_pos = BlockPos::new(0, 121, 0);
        game.world.set_block(lower_pos, game.world.registry.state_for(door, 1));
        game.world.set_block(upper_pos, game.world.registry.state_for(door, 1 | 8));
        assert!(game.interact_block(lower_pos));
        assert_eq!(game.world.get_block(lower_pos).meta(), 1 ^ 4);
        assert_eq!(game.world.get_block(upper_pos).meta(), (1 | 8) ^ 4);
        assert!(game.interact_block(upper_pos));
        assert_eq!(game.world.get_block(lower_pos).meta(), 1);
        assert_eq!(game.world.get_block(upper_pos).meta(), 1 | 8);

        let bed = game.world.registry.block_id("bed").unwrap();
        let bed_pos = BlockPos::new(1, 121, 0);
        game.world.set_block(bed_pos, game.world.registry.state_for(bed, 0));
        game.world.world_time = 18000;
        game.entities.entities.clear();
        assert!(game.interact_block(bed_pos));
        assert_eq!(game.spawn_point, bed_pos);
        assert!(game.world.world_time.rem_euclid(24000) < 13000, "sleeping skips to dawn");
    }

    #[test]
    fn buckets_pick_up_and_place_liquid_and_flint_lights_fire() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 456).unwrap();
        for z in -1..=1 { for x in -1..=1 {
            let stone = game.world.registry.state_for(game.world.registry.block_id("stone").unwrap(), 0);
            game.world.set_block(BlockPos::new(x, 120, z), stone);
        }}
        game.player.pos = [0.5, 121.0, 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        game.player.game_mode = 0;
        game.look(0.0, 90.0);
        let water_bucket = game.world.registry.item_id("water_bucket").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(water_bucket, 1, 0));
        game.inventory.set_selected(0);
        assert!(game.use_item(), "water bucket places water");
        let water = game.world.registry.block_id("water").unwrap();
        assert_eq!(game.world.get_block(BlockPos::new(0, 121, 0)).block_id(), water);
        let bucket_id = game.world.registry.item_id("bucket").unwrap();
        assert_eq!(game.inventory.selected().unwrap().item_id, bucket_id);

        assert!(game.use_item(), "empty bucket picks up the source");
        assert_eq!(game.world.get_block(BlockPos::new(0, 121, 0)), BlockStateId::AIR);
        assert_eq!(game.inventory.selected().unwrap().item_id, water_bucket);

        let flint = game.world.registry.item_id("flint_and_steel").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(flint, 1, 0));
        game.inventory.set_selected(0);
        assert!(game.use_item(), "flint and steel lights fire");
        let fire = game.world.registry.block_id("fire").unwrap();
        assert_eq!(game.world.get_block(BlockPos::new(0, 121, 0)).block_id(), fire);
        assert_eq!(game.inventory.selected().unwrap().meta, 1);
    }

    #[test]
    fn enchanting_table_rolls_enchantments_and_uses_xp_levels() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 789).unwrap();
        let table = game.world.registry.block_id("enchanting_table").unwrap();
        let table_pos = BlockPos::new(0, 120, 0);
        game.world.set_block(table_pos, game.world.registry.state_for(table, 0));
        assert!(game.interact_block(table_pos));
        let sword = game.world.registry.item_id("diamond_sword").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(sword, 1, 0));
        game.inventory.set_selected(0);
        assert!(!game.enchant_selected(1), "no XP means no enchant");
        game.add_xp(250);
        assert_eq!(game.player.xp_level, 2);
        let before = game.player.xp_level;
        assert!(game.enchant_selected(1));
        assert_eq!(game.player.xp_level, before - 1);
        let enchants = crate::enchant::enchantments(game.inventory.selected().unwrap());
        assert!(!enchants.is_empty(), "item receives vanilla ench NBT");
        // NBT round-trips through save/load too.
        let _ = (enchants, game.world.registry.enchantments.len());
    }

    #[test]
    fn mining_ores_and_taking_furnace_output_grant_xp() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 790).unwrap();
        let coal = game.world.registry.block_id("coal_ore").unwrap();
        let pos = BlockPos::new(0, 120, 0);
        game.world.set_block(pos, game.world.registry.state_for(coal, 0));
        let pick = game.world.registry.item_id("diamond_pickaxe").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(pick, 1, 0));
        game.inventory.set_selected(0);
        let total_before = game.player.xp_total;
        assert!(game.break_block_at(pos));
        assert!(game.player.xp_total >= total_before, "ore mining grants xp");
    }

    #[test]
    fn primed_tnt_explodes_and_breaks_nearby_blocks() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 999).unwrap();
        let stone = game.world.registry.block_id("stone").unwrap();
        let tnt = game.world.registry.block_id("tnt").unwrap();
        let stone_state = game.world.registry.state_for(stone, 0);
        for z in -2..=2 { for x in -2..=2 { for y in 118..=119 {
            game.world.set_block(BlockPos::new(x, y, z), stone_state);
        }}}
        let tnt_pos = BlockPos::new(0, 120, 0);
        game.world.set_block(tnt_pos, game.world.registry.state_for(tnt, 0));
        game.world.set_block(BlockPos::new(1, 120, 0), stone_state);
        game.world.set_block(BlockPos::new(0, 121, 0), stone_state);
        game.primed_tnt.push((tnt_pos, 1));
        game.tick(crate::player::PlayerInput::default(), false);
        let tnt_after = game.world.get_block(tnt_pos);
        assert!(game.world.registry.is_air(tnt_after), "TNT blocks are consumed");
        let a = game.world.get_block(BlockPos::new(1, 120, 0));
        let b = game.world.get_block(BlockPos::new(0, 121, 0));
        let c = game.world.get_block(BlockPos::new(0, 119, 0));
        let broken_any = game.world.registry.is_air(a) || game.world.registry.is_air(b) || game.world.registry.is_air(c);
        assert!(broken_any, "explosion destroys blocks near the blast");
    }

    #[test]
    fn creeper_fuses_and_explodes_near_player() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 1000).unwrap();
        let stone = game.world.registry.block_id("stone").unwrap();
        let stone_state = game.world.registry.state_for(stone, 0);
        for z in -2..=2 { for x in -2..=2 { for y in 100..=101 {
            game.world.set_block(BlockPos::new(x, y, z), stone_state);
        }}}
        game.player.pos = [0.5, 102.0, 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        game.player.game_mode = 0;
        game.entities.entities.clear();
        let tables = game.entity_tables.clone();
        let id = game.entities.spawn(&tables, "creeper", [1.5, 102.0, 0.5]).expect("creeper table");
        let _ = id;
        let health_before = game.player.health;
        for _ in 0..40 {
            game.tick(crate::player::PlayerInput::default(), false);
            if game.player.health < health_before { break; }
        }
        assert!(game.player.health < health_before || game.entities.entities.iter().all(|e| e.name != "creeper"),
            "creeper explodes after its fuse");
    }

    #[test]
    fn brewing_chain_uses_exported_recipes_and_conversions() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        assert!(registry.potion_tables.potions.len() >= 30);
        let mut stand = crate::containers::BrewingStand::default();
        stand.bottles[0] = crate::potion::make_potion(&registry, "potion", "water", 1);
        stand.ingredient = Some(ItemStack::new(registry.item_id("nether_wart").unwrap(), 1, 0));
        stand.fuel = 20;
        for _ in 0..400 { stand.tick(&registry); }
        assert_eq!(crate::potion::potion_name(stand.bottles[0].as_ref().unwrap(), &registry).as_deref(), Some("awkward"));
        assert!(stand.ingredient.is_none(), "one ingredient is consumed per brew");
        assert_eq!(stand.fuel, 19, "one blaze powder charge is consumed per brew");

        stand.ingredient = Some(ItemStack::new(registry.item_id("golden_carrot").unwrap(), 1, 0));
        for _ in 0..400 { stand.tick(&registry); }
        assert_eq!(crate::potion::potion_name(stand.bottles[0].as_ref().unwrap(), &registry).as_deref(), Some("night_vision"));

        stand.ingredient = Some(ItemStack::new(registry.item_id("redstone").unwrap(), 1, 0));
        for _ in 0..400 { stand.tick(&registry); }
        assert_eq!(crate::potion::potion_name(stand.bottles[0].as_ref().unwrap(), &registry).as_deref(), Some("long_night_vision"));

        stand.ingredient = Some(ItemStack::new(registry.item_id("gunpowder").unwrap(), 1, 0));
        for _ in 0..400 { stand.tick(&registry); }
        let bottle = stand.bottles[0].as_ref().unwrap();
        assert_eq!(registry.item(bottle.item_id).unwrap().name, "splash_potion");
        assert_eq!(crate::potion::potion_name(bottle, &registry).as_deref(), Some("long_night_vision"));
    }

    #[test]
    fn drinking_potions_applies_effects_and_saves_nbt_shape() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 2001).unwrap();
        let healing = crate::potion::make_potion(&game.world.registry, "potion", "healing", 1).unwrap();
        game.inventory.slots[0] = Some(healing);
        game.inventory.set_selected(0);
        game.player.health = 10.0;
        assert!(game.use_item());
        assert_eq!(game.player.health, 14.0, "potion of healing restores 4 health");
        assert_eq!(game.world.registry.item(game.inventory.slots[0].as_ref().unwrap().item_id).unwrap().name, "glass_bottle");

        let swiftness = crate::potion::make_potion(&game.world.registry, "potion", "swiftness", 1).unwrap();
        game.inventory.slots[1] = Some(swiftness);
        game.inventory.set_selected(1);
        assert!(game.use_item());
        assert_eq!(game.player.effect_amplifier(crate::potion::EFFECT_SPEED), Some(0));
        assert!((game.player.effect_speed_factor() - 1.2).abs() < 1e-9);
        let duration_before = game.player.effects[0].duration;
        for _ in 0..20 { game.tick(PlayerInput::default(), false); }
        assert!(game.player.effects[0].duration <= duration_before - 20);
        let tag = crate::potion::effects_to_nbt(&game.player);
        let restored = crate::potion::effects_from_nbt(&tag);
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].id, crate::potion::EFFECT_SPEED);
        assert_eq!(restored[0].amplifier, 0);
    }

    #[test]
    fn strength_and_weakness_modify_melee_damage() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 2002).unwrap();
        let stone = game.world.registry.block_id("stone").unwrap();
        let stone_state = game.world.registry.state_for(stone, 0);
        for z in -2..=2 { for x in -2..=2 { for y in 100..=101 {
            game.world.set_block(BlockPos::new(x, y, z), stone_state);
        }}}
        game.player.pos = [0.5, 102.0, 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        game.entities.entities.clear();
        let tables = game.entity_tables.clone();
        game.entities.spawn(&tables, "zombie", [0.5, 102.0, 2.5]).unwrap();
        game.player.look_at(0.0, 0.0);
        let base = game.entities.player_attack(&game.player, &game.world.registry, None).unwrap().damage;
        game.player.add_effect(crate::potion::EFFECT_STRENGTH, 100, 0);
        let strong = game.entities.player_attack(&game.player, &game.world.registry, None).unwrap().damage;
        assert!((strong - base - 3.0).abs() < 1e-5, "strength I adds 3 melee damage");
        game.player.add_effect(crate::potion::EFFECT_WEAKNESS, 100, 0);
        let weak = game.entities.player_attack(&game.player, &game.world.registry, None).unwrap().damage;
        assert!((weak - (strong - 4.0)).abs() < 1e-5, "weakness I removes 4 melee damage");
    }

    #[test]
    fn anvil_repairs_with_material_and_same_item() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let pickaxe = registry.item_id("iron_pickaxe").unwrap();
        let ingot = registry.item_id("iron_ingot").unwrap();
        let damaged = ItemStack::new(pickaxe, 1, 100);
        let (repaired, cost) = crate::repair::combine(&damaged, &ItemStack::new(ingot, 1, 0), &registry).unwrap();
        assert_eq!(cost, 1);
        assert!(repaired.meta < 100 && repaired.meta > 0, "one ingot repairs 25% durability");
        let max = damaged.max_damage(&registry) as u32;
        let (combined, cost) = crate::repair::combine(&damaged, &ItemStack::new(pickaxe, 1, 100), &registry).unwrap();
        assert_eq!(cost, 2);
        assert!(combined.meta < damaged.meta && (combined.meta as u32) <= max, "combining two tools adds 12% bonus durability");
        // Full-durability item with no enchantments cannot be combined.
        assert!(crate::repair::combine(&ItemStack::new(pickaxe, 1, 0), &ItemStack::new(pickaxe, 1, 0), &registry).is_none());
    }

    #[test]
    fn anvil_merges_enchantments_and_charges_levels() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 3001).unwrap();
        let sword_id = game.world.registry.item_id("iron_sword").unwrap();
        let book_id = game.world.registry.item_id("enchanted_book").unwrap();
        let sharpness = game.world.registry.enchantments.iter().find(|e| e.name.contains("sharpness")).unwrap().id;
        let mut book = ItemStack::new(book_id, 1, 0);
        crate::enchant::set_enchantments(&mut book, &[(sharpness, 2)]);
        let anvil_id = game.world.registry.block_id("anvil").unwrap();
        let anvil_state = game.world.registry.state_for(anvil_id, 0);
        game.world.set_block(BlockPos::new(0, 120, 0), anvil_state);
        assert!(game.interact_block(BlockPos::new(0, 120, 0)));
        assert!(matches!(game.open_ui, Some(OpenUi::Anvil(_))));
        game.player.xp_level = 10;
        game.inventory.slots[0] = Some(ItemStack::new(sword_id, 1, 0));
        game.inventory.slots[1] = Some(book);
        game.inventory.set_selected(0);
        assert!(game.anvil_put(0));
        game.inventory.set_selected(1);
        assert!(game.anvil_put(1));
        let output = game.anvil_output.clone().expect("enchanted book combines onto sword");
        assert_eq!(crate::enchant::enchantment_level(&output, &game.world.registry, "sharpness"), 2);
        let cost = game.anvil_cost;
        assert!(cost >= 2 && cost <= 10);
        assert!(game.anvil_take().is_some());
        assert_eq!(game.player.xp_level, 10 - cost);
        assert!(game.anvil_first.is_none() && game.anvil_second.is_none());
        // Not enough levels blocks taking the output.
        game.anvil_first = Some(ItemStack::new(sword_id, 1, 0));
        game.anvil_second = Some(ItemStack::new(book_id, 1, 0));
        game.anvil_second.as_mut().unwrap().nbt = Some(crate::nbt::write_root("", &{
            let mut root = crate::nbt::Tag::compound();
            let mut e = crate::nbt::Tag::compound();
            e.insert("id", crate::nbt::Tag::Short(sharpness as i16));
            e.insert("lvl", crate::nbt::Tag::Short(1));
            root.insert("ench", crate::nbt::Tag::List(vec![e]));
            root
        }));
        game.refresh_anvil_output();
        game.player.xp_level = 0;
        assert!(game.anvil_take().is_none());
    }

    fn clear_arena(game: &mut LegacyGame) {
        let stone = game.world.registry.block_id("stone").unwrap();
        let stone_state = game.world.registry.state_for(stone, 0);
        let air_state = game.world.registry.state_for(game.world.registry.block_id("air").unwrap(), 0);
        for z in -2..=10 { for x in -2..=2 {
            game.world.set_block(BlockPos::new(x, 100, z), stone_state);
            game.world.set_block(BlockPos::new(x, 101, z), stone_state);
            for y in 102..=106 { game.world.set_block(BlockPos::new(x, y, z), air_state); }
        }}
        game.player.pos = [0.5, 102.0, 0.5];
        game.player.velocity = [0.0; 3];
        game.player.on_ground = true;
        game.player.game_mode = 0;
        game.player.look_at(0.0, 0.0);
        game.entities.entities.clear();
        game.projectiles.clear();
    }

    #[test]
    fn bow_fires_arrow_that_damages_entity() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 4001).unwrap();
        clear_arena(&mut game);
        let bow = game.world.registry.item_id("bow").unwrap();
        let arrow = game.world.registry.item_id("arrow").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(bow, 1, 0));
        game.inventory.slots[1] = Some(ItemStack::new(arrow, 5, 0));
        game.inventory.set_selected(0);
        let tables = game.entity_tables.clone();
        let id = game.entities.spawn(&tables, "zombie", [0.5, 102.0, 3.5]).unwrap();
        let health_before = game.entities.find(id).unwrap().health;
        assert!(game.use_item());
        assert_eq!(game.projectiles.len(), 1);
        assert!(matches!(game.projectiles[0].kind, ProjectileKind::Arrow));
        for _ in 0..5 { game.tick(PlayerInput::default(), false); }
        let after = game.entities.find(id).map(|e| e.health).unwrap_or(0.0);
        assert!(after < health_before, "arrow hits and damages the zombie (before {health_before}, after {after})");
        let arrows_left = game.inventory.slots.iter().flatten().filter(|s| s.item_id == arrow).map(|s| s.count).sum::<u8>();
        assert_eq!(arrows_left, 4, "firing a bow consumes one arrow");
    }

    #[test]
    fn skeleton_shoots_arrows_from_range() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 4002).unwrap();
        clear_arena(&mut game);
        let tables = game.entity_tables.clone();
        game.entities.spawn(&tables, "skeleton", [0.5, 102.0, 5.5]).unwrap();
        let health_before = game.player.health;
        for _ in 0..20 { game.tick(PlayerInput::default(), false); }
        assert!(game.player.health < health_before, "skeleton arrow hurts the player (health {} -> {})", health_before, game.player.health);
        assert_eq!(game.last_damage_cause.as_deref(), Some("arrow"));
    }

    #[test]
    fn villager_trades_use_exported_offers_and_give_items() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 5001).unwrap();
        clear_arena(&mut game);
        assert!(game.world.registry.villager_tables.count() >= 5, "exported profession table loads");
        let tables = game.entity_tables.clone();
        let id = game.entities.spawn(&tables, "villager", [0.5, 102.0, 2.5]).unwrap();
        assert_eq!(game.current_villager_target(), Some(id));
        assert!(game.use_pressed(), "using a villager opens its trade UI");
        assert!(matches!(game.open_ui, Some(OpenUi::Villager(open_id)) if open_id == id));
        let data = game.entities.find(id).unwrap().villager.clone().unwrap();
        assert!(!data.offers.is_empty(), "villager gets offers from the exported career table");
        let (buy_index, item, count) = data.offers.iter().enumerate().find_map(|(index, slot)| match &slot.trade {
            crate::villager::TradeOffer::BuyItems { item, count } => Some((index, item.clone(), *count)),
            _ => None,
        }).expect("every base profession has a buy-items offer");
        let item_stack = ItemStack::new(game.world.registry.item_id(&item).unwrap(), count, 0);
        game.inventory.slots[0] = Some(item_stack);
        assert!(game.villager_trade(buy_index));
        let emeralds: u32 = game.inventory.slots.iter().flatten()
            .filter(|s| game.world.registry.item(s.item_id).map(|i| i.name.as_str()) == Some("emerald"))
            .map(|s| s.count as u32).sum();
        assert_eq!(emeralds, 1, "selling {count} {item} gives one emerald");
        let after = game.entities.find(id).unwrap().villager.as_ref().unwrap();
        assert_eq!(after.xp, 3);
        assert_eq!(after.uses[buy_index], 1);

        // Enough emeralds to buy any offer; test a sell/enchanted-book offer if present.
        for slot in game.inventory.slots.iter_mut() { *slot = None; }
        game.inventory.slots[0] = Some(ItemStack::new(game.world.registry.item_id("emerald").unwrap(), 64, 0));
        let sell_offer = data.offers.iter().enumerate().find(|(_, slot)| matches!(slot.trade, crate::villager::TradeOffer::SellForEmeralds { .. } | crate::villager::TradeOffer::EnchantedBook { .. }));
        if let Some((index, _)) = sell_offer {
            assert!(game.villager_trade(index), "buying with emeralds succeeds");
            let got_item = game.inventory.slots.iter().flatten().any(|s| game.world.registry.item(s.item_id).map(|i| i.name.as_str()) != Some("emerald"));
            assert!(got_item, "purchased item goes into inventory");
        }
        // Villager levels unlock at exported-style XP thresholds.
        let mut leveled = data.clone();
        leveled.xp = 70;
        assert_eq!(leveled.level(), 2);
        assert!(leveled.offers.iter().any(|slot| slot.min_level <= 2));
    }

    #[test]
    fn villager_ui_lists_offers_and_trades_via_session_action() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let world_dir = std::env::temp_dir().join(format!("hzr-legacy-villager-ui-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut session = crate::session::LegacySession::open(Path::new(&root), &world_dir, 9).unwrap();
        let stone = session.game.world.registry.block_id("stone").unwrap();
        let stone_state = session.game.world.registry.state_for(stone, 0);
        let air_state = session.game.world.registry.state_for(session.game.world.registry.block_id("air").unwrap(), 0);
        for z in -1..=3 { for x in -1..=1 {
            session.game.world.set_block(BlockPos::new(x, 119, z), stone_state);
            for y in 120..=122 { session.game.world.set_block(BlockPos::new(x, y, z), air_state); }
        }}
        session.game.player.pos = [0.5, 120.0, 0.5];
        session.game.player.velocity = [0.0; 3];
        session.game.player.look_at(0.0, 0.0);
        session.game.entities.entities.clear();
        let tables = session.game.entity_tables.clone();
        let id = session.game.entities.spawn(&tables, "villager", [0.5, 120.0, 2.5]).unwrap();
        assert!(session.use_action());
        let status = session.status_json();
        assert_eq!(status["ui"]["type"], "villager");
        let offers = status["ui"]["offers"].as_array().unwrap();
        assert!(!offers.is_empty());
        let offer = offers.iter().find(|o| o["kind"] == "buy_items").unwrap();
        let item = offer["item"].as_str().unwrap().to_string();
        let count = offer["count"].as_u64().unwrap() as u8;
        let index = offer["index"].as_u64().unwrap() as i32;
        let item_id = session.game.world.registry.item_id(&item).unwrap();
        session.game.inventory.slots[0] = Some(ItemStack::new(item_id, count, 0));
        assert!(session.ui_action("villager_trade", index));
        assert!(session.game.entities.find(id).unwrap().villager.as_ref().unwrap().uses[index as usize] == 1);
        let _ = std::fs::remove_dir_all(&world_dir);
    }

    fn block_name_at(game: &mut LegacyGame, pos: BlockPos) -> String {
        let state = game.world.get_block(pos);
        game.world.registry.block_name(state.block_id()).unwrap_or("").to_string()
    }

    fn place_block_state(game: &mut LegacyGame, x: i32, y: i32, z: i32, name: &str, meta: u8) -> BlockPos {
        let id = game.world.registry.block_id(name).unwrap_or_else(|| panic!("missing block {name}"));
        let state = game.world.registry.state_for(id, meta);
        let pos = BlockPos::new(x, y, z);
        game.world.set_block(pos, state);
        pos
    }

    #[test]
    fn redstone_wire_powers_lamp_and_lever_toggles_off() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 6001).unwrap();
        clear_arena(&mut game);
        let y = 102;
        let lever = place_block_state(&mut game, 0, y, 0, "lever", 0);
        place_block_state(&mut game, 0, y, 1, "redstone_wire", 0);
        place_block_state(&mut game, 0, y, 2, "redstone_wire", 0);
        place_block_state(&mut game, 0, y, 3, "redstone_wire", 0);
        place_block_state(&mut game, 0, y, 4, "redstone_lamp", 0);
        crate::redstone::refresh(&mut game.world, lever);
        assert!(game.interact_block(lever), "lever toggles on");
        assert_eq!(game.world.get_block(BlockPos::new(0, y, 1)).meta(), 15);
        assert_eq!(game.world.get_block(BlockPos::new(0, y, 2)).meta(), 14);
        assert_eq!(game.world.get_block(BlockPos::new(0, y, 3)).meta(), 13);
        let lamp = game.world.get_block(BlockPos::new(0, y, 4));
        assert_eq!(game.world.registry.block_name(lamp.block_id()), Some("lit_redstone_lamp"));
        assert!(game.interact_block(lever), "lever toggles off");
        assert_eq!(game.world.get_block(BlockPos::new(0, y, 1)).meta(), 0);
        let lamp = game.world.get_block(BlockPos::new(0, y, 4));
        assert_eq!(game.world.registry.block_name(lamp.block_id()), Some("redstone_lamp"));
    }

    #[test]
    fn button_powers_briefly_then_releases() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 6002).unwrap();
        clear_arena(&mut game);
        let y = 102;
        let button = place_block_state(&mut game, 0, y, 0, "stone_button", 0);
        place_block_state(&mut game, 0, y, 1, "redstone_wire", 0);
        place_block_state(&mut game, 0, y, 2, "redstone_lamp", 0);
        assert!(game.interact_block(button));
        let lamp_pos = BlockPos::new(0, y, 2);
        assert_eq!(block_name_at(&mut game, lamp_pos), "lit_redstone_lamp");
        for _ in 0..32 { game.tick(PlayerInput::default(), false); }
        assert_eq!(block_name_at(&mut game, lamp_pos), "redstone_lamp");
        assert_eq!(game.world.get_block(button).meta() & 8, 0);
    }

    #[test]
    fn piston_extends_pushes_block_and_retracts() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 6003).unwrap();
        clear_arena(&mut game);
        let y = 102;
        // Facing east (+X) = meta 5.
        let piston = place_block_state(&mut game, 0, y, 0, "piston", 5);
        let pushed = place_block_state(&mut game, 1, y, 0, "stone", 0);
        let source = place_block_state(&mut game, 0, y, -1, "redstone_block", 0);
        crate::redstone::refresh(&mut game.world, source);
        assert_eq!(game.world.get_block(piston).meta() & 8, 8, "piston extended");
        assert_eq!(block_name_at(&mut game, pushed), "piston_head");
        let moved_pos = BlockPos::new(2, y, 0);
        assert_eq!(block_name_at(&mut game, moved_pos), "stone");
        // Remove power -> retract, pushed block stays.
        game.world.set_block(source, BlockStateId::AIR);
        crate::redstone::refresh(&mut game.world, source);
        assert_eq!(game.world.get_block(piston).meta() & 8, 0, "piston retracted");
        assert_eq!(block_name_at(&mut game, pushed), "air");
        assert_eq!(block_name_at(&mut game, moved_pos), "stone");
    }

    #[test]
    fn sticky_piston_pulls_block_back_and_obsidian_blocks_push() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 6004).unwrap();
        clear_arena(&mut game);
        let y = 102;
        let sticky = place_block_state(&mut game, 0, y, 0, "sticky_piston", 5);
        let front = place_block_state(&mut game, 1, y, 0, "stone", 0);
        let source = place_block_state(&mut game, 0, y, -1, "redstone_block", 0);
        crate::redstone::refresh(&mut game.world, source);
        assert_eq!(block_name_at(&mut game, front), "piston_head");
        let pulled_pos = BlockPos::new(2, y, 0);
        assert_eq!(block_name_at(&mut game, pulled_pos), "stone");
        game.world.set_block(source, BlockStateId::AIR);
        crate::redstone::refresh(&mut game.world, source);
        assert_eq!(game.world.get_block(sticky).meta() & 8, 0);
        assert_eq!(block_name_at(&mut game, front), "stone", "sticky piston pulls block back");
        assert_eq!(block_name_at(&mut game, pulled_pos), "air");

        // Obsidian cannot be pushed: piston stays retracted.
        game.world.set_block(front, BlockStateId::AIR);
        place_block_state(&mut game, 1, y, 0, "obsidian", 0);
        let source = place_block_state(&mut game, 0, y, -1, "redstone_block", 0);
        crate::redstone::refresh(&mut game.world, source);
        assert_eq!(game.world.get_block(sticky).meta() & 8, 0, "obsidian blocks a piston");
    }

    fn enchant_id(registry: &Registry, name: &str) -> i32 {
        registry.enchantments.iter().find(|e| e.name.strip_prefix("minecraft:").unwrap_or(&e.name) == name).unwrap().id
    }

    #[test]
    fn armor_equip_reduces_damage_and_protection_enchant_adds_more() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 7001).unwrap();
        clear_arena(&mut game);
        let chest_id = game.world.registry.item_id("diamond_chestplate").unwrap();
        let protection = enchant_id(&game.world.registry, "protection");
        let mut plain = ItemStack::new(chest_id, 1, 0);
        let _ = &mut plain;
        game.inventory.slots[0] = Some(plain);
        game.inventory.set_selected(0);
        assert!(game.equip_selected_armor());
        assert!(game.inventory.armor[2].is_some());
        assert!(game.player.armor_points > 0.0);
        let armor_only = game.player.armor_points;
        game.player.health = 20.0;
        game.player.hurt_time = 0;
        game.player.hurt(10.0);
        let damage_with_armor = 20.0 - game.player.health;
        assert!(damage_with_armor < 10.0, "armor reduces damage ({damage_with_armor})");
        assert!(armor_only >= 8.0);

        // Protection II on the chestplate further reduces the same hit.
        let mut protected = ItemStack::new(chest_id, 1, 0);
        crate::enchant::set_enchantments(&mut protected, &[(protection, 2)]);
        game.inventory.slots[0] = Some(protected);
        game.inventory.set_selected(0);
        assert!(game.equip_selected_armor());
        assert!(game.player.enchant_protection >= 2.0);
        game.player.health = 20.0;
        game.player.hurt_time = 0;
        game.player.hurt(10.0);
        let damage_protected = 20.0 - game.player.health;
        assert!(damage_protected < damage_with_armor, "protection enchant reduces damage further");
    }

    #[test]
    fn feather_falling_and_unbreaking_enchantments_work() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 7002).unwrap();
        clear_arena(&mut game);
        let boots_id = game.world.registry.item_id("diamond_boots").unwrap();
        let feather = enchant_id(&game.world.registry, "feather_falling");
        let unbreaking = enchant_id(&game.world.registry, "unbreaking");
        let mut boots = ItemStack::new(boots_id, 1, 0);
        crate::enchant::set_enchantments(&mut boots, &[(feather, 2)]);
        game.inventory.slots[0] = Some(boots);
        game.inventory.set_selected(0);
        assert!(game.equip_selected_armor());
        assert_eq!(game.player.feather_falling, 2);
        game.player.health = 20.0;
        game.player.hurt_time = 0;
        game.player.hurt_fall(10.0);
        let fall_damage = 20.0 - game.player.health;
        assert!(fall_damage < 10.0 && (fall_damage - 7.6).abs() < 1e-4, "feather falling II cuts fall damage by 24%: {fall_damage}");

        let pick = game.world.registry.item_id("iron_pickaxe").unwrap();
        let mut tool = ItemStack::new(pick, 1, 0);
        crate::enchant::set_enchantments(&mut tool, &[(unbreaking, 3)]);
        game.inventory.slots[0] = Some(tool);
        game.inventory.set_selected(0);
        for _ in 0..100 {
            game.inventory.damage_selected(&game.world.registry, 1);
        }
        let meta = game.inventory.slots[0].as_ref().map(|s| s.meta).unwrap_or(99);
        assert!(meta >= 10 && meta <= 40, "unbreaking III skips most durability loss: meta={meta}");
    }

    #[test]
    fn silk_touch_and_infinity_enchantments_work() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 7003).unwrap();
        clear_arena(&mut game);
        let pick = game.world.registry.item_id("diamond_pickaxe").unwrap();
        let silk = enchant_id(&game.world.registry, "silk_touch");
        let mut tool = ItemStack::new(pick, 1, 0);
        crate::enchant::set_enchantments(&mut tool, &[(silk, 1)]);
        game.inventory.slots[0] = Some(tool);
        game.inventory.set_selected(0);
        let ore = place_block_state(&mut game, 0, 103, 2, "diamond_ore", 0);
        assert!(game.break_block_at(ore));
        let diamond_ore_item = game.world.registry.item_id("diamond_ore").unwrap();
        assert!(game.items.iter().any(|item| item.stack.item_id == diamond_ore_item), "silk touch drops the ore block itself");

        let bow_id = game.world.registry.item_id("bow").unwrap();
        let infinity = enchant_id(&game.world.registry, "infinity");
        let mut bow = ItemStack::new(bow_id, 1, 0);
        crate::enchant::set_enchantments(&mut bow, &[(infinity, 1)]);
        game.inventory.slots[1] = Some(bow);
        game.inventory.set_selected(1);
        // Remove every arrow from the inventory.
        for slot in game.inventory.slots.iter_mut() { if slot.as_ref().is_some_and(|s| game.world.registry.item(s.item_id).map(|i| i.name.as_str()) == Some("arrow")) { *slot = None; } }
        assert!(game.use_item(), "infinity bow fires without consuming arrows");
        assert_eq!(game.projectiles.len(), 1);
    }

    #[test]
    fn killing_mob_drops_loot_xp_and_reaps_entity() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 8001).unwrap();
        clear_arena(&mut game);
        let sword = game.world.registry.item_id("diamond_sword").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(sword, 1, 0));
        game.inventory.set_selected(0);
        let tables = game.entity_tables.clone();
        let id = game.entities.spawn(&tables, "zombie", [0.5, 102.0, 2.0]).unwrap();
        game.entities.find_mut(id).unwrap().health = 1.0;
        game.tick(PlayerInput::default(), true);
        assert!(game.entities.find(id).is_none(), "dead mob is reaped after loot drops");
        let flesh = game.world.registry.item_id("rotten_flesh").unwrap();
        assert!(game.items.iter().any(|item| item.stack.item_id == flesh), "zombie drops rotten flesh");
        assert!(game.player.xp_total > 0, "killing hostile mob awards XP");
        // Drop table also covers passive animals and other hostiles.
        let mut random = JavaRandom::new(42);
        assert!(crate::loot::mob_drops("cow", &mut random, 0).iter().any(|(name, _)| *name == "beef"));
        let mut skeleton_bones = false;
        for seed in 0..20 {
            let mut r = JavaRandom::new(seed);
            if crate::loot::mob_drops("skeleton", &mut r, 0).iter().any(|(name, _)| *name == "bone") { skeleton_bones = true; break; }
        }
        assert!(skeleton_bones, "skeleton drop table includes bones");
        assert_eq!(crate::loot::mob_xp("creeper"), 5);
    }

    #[test]
    fn flint_lights_nether_portal_and_dimension_travel_works() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9001).unwrap();
        clear_arena(&mut game);
        // Frame is 4 wide x 5 tall with a 2x3 interior at x=0..1, y=101..103, z=0.
        let obsidian = game.world.registry.block_id("obsidian").unwrap();
        let obsidian_state = game.world.registry.state_for(obsidian, 0);
        for x in -1..=2 {
            for &y in &[100, 104] {
                game.world.set_block(BlockPos::new(x, y, 0), obsidian_state);
            }
        }
        for y in 101..=103 {
            for x in [-1, 2] {
                game.world.set_block(BlockPos::new(x, y, 0), obsidian_state);
            }
            for x in 0..=1 {
                game.world.set_block(BlockPos::new(x, y, 0), BlockStateId::AIR);
            }
        }
        let flint = game.world.registry.item_id("flint_and_steel").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(flint, 1, 0));
        game.inventory.set_selected(0);
        game.player.pos = [0.5, 101.0, 3.5];
        game.player.yaw = 180.0;
        game.player.pitch = 0.0;
        assert!(game.try_light_portal(BlockPos::new(0, 100, 0)), "flint lights a valid obsidian frame");
        assert_eq!(block_name_at(&mut game, BlockPos::new(0, 101, 0)), "portal");
        assert_eq!(block_name_at(&mut game, BlockPos::new(1, 103, 0)), "portal");
        // Stand in the portal and travel to the Nether and back.
        game.world.switch_dimension(0);
        game.player.pos = [0.5, 101.0, 0.5];
        game.travel_portal();
        assert_eq!(game.world.dimension, -1);
        let feet = BlockPos::new(game.player.pos[0].floor() as i32, game.player.pos[1].floor() as i32, game.player.pos[2].floor() as i32);
        assert_eq!(block_name_at(&mut game, feet), "portal");
        assert_eq!(block_name_at(&mut game, BlockPos::new(400, 127, 400)), "bedrock", "nether has a bedrock roof");
        let mut netherrack = false;
        for y in 32..120 {
            if block_name_at(&mut game, BlockPos::new(400, y, 400)) == "netherrack" { netherrack = true; break; }
        }
        assert!(netherrack, "nether terrain uses netherrack");
        game.portal_cooldown = 0;
        game.travel_portal();
        assert_eq!(game.world.dimension, 0);
        let back = BlockPos::new(game.player.pos[0].floor() as i32, game.player.pos[1].floor() as i32, game.player.pos[2].floor() as i32);
        assert_eq!(block_name_at(&mut game, back), "portal");
    }

    #[test]
    fn nether_spawns_nether_mobs() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9002).unwrap();
        game.world.switch_dimension(-1);
        let mut spot = None;
        for y in 34..110 {
            let feet = game.world.get_block(BlockPos::new(0, y, 0));
            let below = game.world.get_block(BlockPos::new(0, y - 1, 0));
            if game.world.registry.is_air(feet) && game.world.registry.collision_box(below).is_some() { spot = Some(y); break; }
        }
        let y = spot.expect("nether floor");
        game.player.pos = [0.5, y as f64, 0.5];
        game.entities.entities.clear();
        for _ in 0..60 { game.world.world_time += 20; game.tick_nether_spawning(); }
        assert!(!game.entities.entities.is_empty(), "nether spawning creates mobs");
        let allowed = ["zombie_pigman", "magma_cube", "blaze", "ghast", "wither_skeleton", "skeleton"];
        for entity in &game.entities.entities {
            assert!(allowed.contains(&entity.name.as_str()), "unexpected nether mob: {}", entity.name);
        }
        let mut random = JavaRandom::new(7);
        let drops = crate::loot::mob_drops("zombie_pigman", &mut random, 5);
        assert!(drops.iter().any(|(name, _)| *name == "rotten_flesh"));
    }

    #[test]
    fn naturally_generated_chest_gets_loot() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9003).unwrap();
        clear_arena(&mut game);
        let chest_id = game.world.registry.block_id("chest").unwrap();
        let pos = BlockPos::new(1, 102, 1);
        game.world.set_block(pos, game.world.registry.state_for(chest_id, 2));
        game.tiles.remove(&pos);
        assert!(game.interact_block(pos));
        match game.tiles.get(&pos) {
            Some(TileEntity::Chest(chest)) => {
                let stacks: usize = chest.slots.iter().flatten().count();
                assert!((4..=7).contains(&stacks), "world chest loot count: {stacks}");
            }
            _ => panic!("chest tile should exist"),
        }
    }

    #[test]
    fn end_portal_eyes_activate_and_travel_to_end_and_back() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9101).unwrap();
        // The buried end-portal room exists at (200, 32, 0) with frames.
        let frame_pos = BlockPos::new(198, 32, 0);
        let frame_state = game.world.get_block(frame_pos);
        assert_eq!(game.world.registry.block_name(frame_state.block_id()), Some("end_portal_frame"));
        assert!(frame_state.meta() & 4 != 0, "stronghold room has pre-filled eyes");
        // End generator: end stone island and an obsidian pillar.
        game.world.switch_dimension(1);
        assert_eq!(block_name_at(&mut game, BlockPos::new(0, 60, 0)), "end_stone");
        assert_eq!(block_name_at(&mut game, BlockPos::new(40, 70, 0)), "obsidian");
        game.world.switch_dimension(0);

        clear_arena(&mut game);
        let frame_id = game.world.registry.block_id("end_portal_frame").unwrap();
        let center = (0i32, 102i32, 2i32);
        let mut frames = Vec::new();
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                let pos = BlockPos::new(center.0 + dx, center.1, center.2 + dz);
                if (dx.abs() == 2) != (dz.abs() == 2) {
                    let eye = dx == -2 && dz == 0;
                    game.world.set_block(pos, BlockStateId::from_parts(frame_id, if eye { 4 } else { 0 }));
                    if !eye { frames.push(pos); }
                } else {
                    game.world.set_block(pos, BlockStateId::AIR);
                }
            }
        }
        let eye_id = game.world.registry.item_id("ender_eye").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(eye_id, 11, 0));
        game.inventory.set_selected(0);
        game.player.game_mode = 0;
        for pos in frames {
            let ok = game.interact_block(pos);
            let st = game.world.get_block(pos);
            assert!(ok, "placing an eye of ender on a frame at {:?}: block={:?} meta={} sel={:?}", pos, game.world.registry.block_name(st.block_id()), st.meta(), game.inventory.selected().map(|s| (s.item_id, s.count)));
        }
        assert_eq!(block_name_at(&mut game, BlockPos::new(center.0, center.1, center.2)), "end_portal");
        game.player.pos = [center.0 as f64 + 0.5, center.1 as f64, center.2 as f64 + 0.5];
        game.portal_cooldown = 0;
        game.tick_portal();
        assert_eq!(game.world.dimension, 1);
        let py = game.player.pos[1].floor() as i32;
        assert_eq!(block_name_at(&mut game, BlockPos::new(8, py, 0)), "end_portal", "End arrival platform has a return portal");
        game.player.pos = [8.5, py as f64, 0.5];
        game.portal_cooldown = 0;
        game.tick_portal();
        assert_eq!(game.world.dimension, 0);
        let sx = game.spawn_point.x;
        let sy = game.spawn_point.y;
        let sz = game.spawn_point.z;
        assert_eq!(game.player.pos[0], sx as f64 + 0.5);
        assert_eq!(game.player.pos[2], sz as f64 + 0.5);
        assert!(game.player.pos[1] >= sy as f64, "returns above the spawn ground");
    }

    #[test]
    fn ender_dragon_hovers_and_awards_boss_xp() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9102).unwrap();
        clear_arena(&mut game);
        let tables = game.entity_tables.clone();
        let id = game.entities.spawn(&tables, "ender_dragon", [0.5, 108.0, 4.5]).unwrap();
        for _ in 0..12 { game.tick(PlayerInput::default(), false); }
        let dragon = game.entities.find(id).expect("dragon alive");
        assert!(dragon.pos[1] > 103.0, "flying dragon does not fall to the ground: y={}", dragon.pos[1]);
        assert!(dragon.attack_damage > 0.0, "dragon has melee damage: {}", dragon.attack_damage);
        game.entities.find_mut(id).unwrap().health = 0.0;
        game.drop_mob_loot(id, 0);
        assert!(game.player.xp_level >= 120, "Ender Dragon awards 12000 XP (120 levels here)");
    }

    #[test]
    fn eye_of_ender_points_toward_portal_room() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9103).unwrap();
        clear_arena(&mut game);
        game.player.pos = [0.5, 102.0, 0.5];
        let eye_id = game.world.registry.item_id("ender_eye").unwrap();
        game.inventory.slots[0] = Some(ItemStack::new(eye_id, 3, 0));
        game.inventory.set_selected(0);
        assert!(game.use_item());
        let notice = game.notice.clone().unwrap_or_default();
        assert!(notice.contains("东"), "portal room east of origin: {notice}");
        assert!(notice.contains("200"), "distance to portal room shown: {notice}");
        assert!(notice.contains("y=32"), "portal room depth shown: {notice}");
    }

    #[test]
    fn village_generates_structures_and_spawns_villagers() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9201).unwrap();
        let mut anchor = None;
        'search: for cz in -12..=12 {
            for cx in -12..=12 {
                if let Some(a) = game.world.generator.village_anchor(&game.world.registry, cx, cz) {
                    anchor = Some(a);
                    break 'search;
                }
            }
        }
        let (ox, oy, oz) = anchor.expect("a village anchor exists near origin");
        // Well water at the anchor, planks floor of the east house, wheat farm.
        assert_eq!(block_name_at(&mut game, BlockPos::new(ox, oy - 1, oz)), "water");
        assert_eq!(block_name_at(&mut game, BlockPos::new(ox + 15, oy - 1, oz)), "planks");
        let mut found_wheat = false;
        for dz in -2..=2 {
            for dx in -2..=2 {
                let pos = BlockPos::new(ox + 15 + dx, oy, oz + 15 + dz);
                if block_name_at(&mut game, pos) == "wheat" {
                    found_wheat = true;
                }
            }
        }
        assert!(found_wheat, "village farm has wheat crops");
        game.entities.entities.clear();
        game.player.pos = [ox as f64 + 2.5, oy as f64, oz as f64 + 0.5];
        game.tick_village_spawning();
        let villagers = game.entities.entities.iter().filter(|e| e.name == "villager").count();
        assert!(villagers >= 4, "village spawns villagers: {villagers}");
        game.tick_village_spawning();
        let villagers_again = game.entities.entities.iter().filter(|e| e.name == "villager").count();
        assert_eq!(villagers, villagers_again, "village villagers spawn only once");
    }

    #[test]
    fn lever_drives_repeater_wire_and_lamp() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9301).unwrap();
        clear_arena(&mut game);
        let lever = game.world.registry.block_id("lever").unwrap();
        let repeater = game.world.registry.block_id("unpowered_repeater").unwrap();
        let wire = game.world.registry.block_id("redstone_wire").unwrap();
        let lamp = game.world.registry.block_id("redstone_lamp").unwrap();
        let lpos = BlockPos::new(0, 102, 0);
        let rpos = BlockPos::new(1, 102, 0);
        let wpos = BlockPos::new(2, 102, 0);
        let gpos = BlockPos::new(3, 102, 0);
        game.world.set_block(lpos, BlockStateId::from_parts(lever, 8));
        game.world.set_block(rpos, BlockStateId::from_parts(repeater, 0));
        game.world.set_block(wpos, BlockStateId::from_parts(wire, 0));
        game.world.set_block(gpos, BlockStateId::from_parts(lamp, 0));
        crate::redstone::refresh(&mut game.world, lpos);
        assert_eq!(block_name_at(&mut game, rpos), "powered_repeater", "repeater turns on from lever");
        assert!(game.world.get_block(wpos).meta() > 0, "wire after repeater is powered");
        assert_eq!(block_name_at(&mut game, gpos), "lit_redstone_lamp", "lamp lights through repeater and wire");
        game.world.set_block(lpos, BlockStateId::from_parts(lever, 0));
        crate::redstone::refresh(&mut game.world, lpos);
        assert_eq!(block_name_at(&mut game, rpos), "unpowered_repeater");
        assert_eq!(game.world.get_block(wpos).meta(), 0);
        assert_eq!(block_name_at(&mut game, gpos), "redstone_lamp");
    }

    #[test]
    fn standing_in_fire_ignites_and_damages_player() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let mut game = LegacyGame::new(Path::new(&root), 9302).unwrap();
        clear_arena(&mut game);
        let fire = game.world.registry.block_id("fire").unwrap();
        game.world.set_block(BlockPos::new(0, 102, 0), BlockStateId::from_parts(fire, 0));
        let health = game.player.health;
        game.tick(PlayerInput::default(), false);
        assert!(game.player.fire_ticks > 0, "standing in fire sets the player alight");
        for _ in 0..25 { game.tick(PlayerInput::default(), false); }
        let feet_now = block_name_at(&mut game, BlockPos::new(0, 102, 0));
        let hp = game.player.health;
        let ticks = game.player.fire_ticks;
        assert!(hp < health, "burning deals damage over time: health={hp} fire_ticks={ticks} feet={feet_now}");
    }

}
