//! Living entities/mobs for the 1.12.2 runtime: definitions loaded from the
//! exporter's entity tables, simple 1.12.2-style AI (melee hostile pursuit,
//! passive wandering), physics, combat and spawn eggs.

use crate::inventory::ItemStack;
use crate::java_random::JavaRandom;
use crate::player::{Aabb, Player};
use crate::registry::Registry;
use crate::world::{is_liquid_name, BlockPos, World};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct EntityDef {
    pub name: String,
    pub numeric_id: i32,
    pub width: f64,
    pub height: f64,
    pub eye_height: f64,
    pub step_height: f64,
    pub fire_immune: bool,
    pub max_health: f32,
    pub movement_speed: f32,
    pub attack_damage: f32,
    pub follow_range: f32,
    pub knockback_resistance: f32,
    pub armor: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnKind {
    Monster,
    Creature,
    Ambient,
    WaterCreature,
}

#[derive(Debug, Clone)]
pub struct SpawnEntry {
    pub entity: String,
    pub weight: u32,
    pub min_count: u8,
    pub max_count: u8,
    pub kind: SpawnKind,
}

#[derive(Debug, Clone, Default)]
pub struct EntityTables {
    pub defs: HashMap<String, EntityDef>,
    pub biome_spawns: HashMap<u8, Vec<SpawnEntry>>,
    /// Spawn egg metadata (entity numeric id) -> entity name.
    pub egg_by_meta: HashMap<u16, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DimensionsFile {
    data: Vec<DimensionJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DimensionJson {
    #[serde(default)]
    id: i32,
    name: String,
    width: f32,
    height: f32,
    #[serde(default)]
    eye_height: f32,
    #[serde(default)]
    step_height: f32,
    #[serde(default)]
    fire_immune: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributesFile {
    data: Vec<AttributeEntityJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributeEntityJson {
    #[serde(default)]
    id: i32,
    name: String,
    #[serde(default)]
    attributes: Vec<AttributeJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributeJson {
    attribute: String,
    #[serde(default)]
    value: f32,
    #[serde(default)]
    base_value: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntityRegistryFile {
    #[serde(default)]
    data: Vec<EntityRegistryJson>,
    #[serde(default)]
    spawn_egg_data: Vec<SpawnEggJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntityRegistryJson {
    #[serde(default)]
    id: i32,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpawnEggJson {
    entity: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiomeSpawnsFile {
    #[serde(default)]
    data: Vec<BiomeSpawnBiomeJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiomeSpawnBiomeJson {
    #[serde(default)]
    id: u8,
    #[serde(default)]
    spawns: HashMap<String, Vec<BiomeSpawnJson>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiomeSpawnJson {
    entity: String,
    #[serde(default)]
    weight: u32,
    #[serde(default)]
    min_count: u8,
    #[serde(default)]
    max_count: u8,
}

impl EntityTables {
    pub fn load_from_dir(root: &Path) -> Result<Self, String> {
        let mut tables = Self::default();
        let read = |name: &str| -> Result<String, String> {
            fs::read_to_string(root.join(name)).map_err(|e| format!("read {name}: {e}"))
        };
        let dimensions: DimensionsFile = serde_json::from_str(&read("entity-dimensions.json")?)
            .map_err(|e| format!("parse entity-dimensions.json: {e}"))?;
        let attributes: AttributesFile = serde_json::from_str(&read("entity-attributes.json")?)
            .map_err(|e| format!("parse entity-attributes.json: {e}"))?;
        let mut defs: HashMap<String, EntityDef> = HashMap::new();
        for dim in dimensions.data {
            let mut def = EntityDef {
                name: dim.name.clone(),
                numeric_id: dim.id,
                width: dim.width as f64,
                height: dim.height as f64,
                eye_height: dim.eye_height as f64,
                step_height: dim.step_height as f64,
                fire_immune: dim.fire_immune,
                max_health: 20.0,
                movement_speed: 0.25,
                attack_damage: 2.0,
                follow_range: 16.0,
                knockback_resistance: 0.0,
                armor: 0.0,
            };
            // Attributes may have a different entity set; merge below.
            defs.insert(dim.name, def.clone());
            let _ = &mut def;
        }
        for entity in attributes.data {
            let entry = defs.entry(entity.name.clone()).or_insert_with(|| EntityDef {
                name: entity.name.clone(),
                numeric_id: entity.id,
                width: 0.6,
                height: 1.8,
                eye_height: 1.62,
                step_height: 0.6,
                fire_immune: false,
                max_health: 20.0,
                movement_speed: 0.25,
                attack_damage: 2.0,
                follow_range: 16.0,
                knockback_resistance: 0.0,
                armor: 0.0,
            });
            for attribute in entity.attributes {
                let key = attribute.attribute.rsplit('.').next().unwrap_or("");
                let value = if attribute.value != 0.0 || attribute.base_value == 0.0 {
                    attribute.value
                } else {
                    attribute.base_value
                };
                match key {
                    "maxHealth" => entry.max_health = value.max(1.0),
                    "movementSpeed" => entry.movement_speed = value.max(0.01),
                    "attackDamage" => entry.attack_damage = value.max(0.0),
                    "followRange" => entry.follow_range = value.max(1.0),
                    "knockbackResistance" => entry.knockback_resistance = value,
                    "armor" => entry.armor = value,
                    _ => {}
                }
            }
        }
        tables.defs = defs;

        if root.join("entity-registry.json").exists() {
            let registry_file: EntityRegistryFile = serde_json::from_str(&read("entity-registry.json")?)
                .map_err(|e| format!("parse entity-registry.json: {e}"))?;
            let egg_entities: Vec<String> = registry_file.spawn_egg_data.into_iter().map(|e| e.entity).collect();
            let name_by_numeric_id: HashMap<i32, String> = registry_file
                .data
                .into_iter()
                .filter(|e| !e.name.is_empty())
                .map(|e| (e.id, e.name))
                .collect();
            for (id, name) in name_by_numeric_id {
                if (0..=255).contains(&id) && egg_entities.iter().any(|n| n == &name) {
                    tables.egg_by_meta.insert(id as u16, name);
                }
            }
        }

        if root.join("biome-spawns.json").exists() {
            let spawns: BiomeSpawnsFile = serde_json::from_str(&read("biome-spawns.json")?)
                .map_err(|e| format!("parse biome-spawns.json: {e}"))?;
            for biome in spawns.data {
                let mut list = Vec::new();
                for (kind_name, entries) in biome.spawns {
                    let kind = match kind_name.as_str() {
                        "MONSTER" => SpawnKind::Monster,
                        "CREATURE" => SpawnKind::Creature,
                        "AMBIENT" => SpawnKind::Ambient,
                        "WATER_CREATURE" => SpawnKind::WaterCreature,
                        _ => continue,
                    };
                    for entry in entries {
                        list.push(SpawnEntry {
                            entity: entry.entity,
                            weight: entry.weight,
                            min_count: entry.min_count,
                            max_count: entry.max_count,
                            kind,
                        });
                    }
                }
                tables.biome_spawns.insert(biome.id, list);
            }
        }
        Ok(tables)
    }

    /// Pick a weighted spawn entry for a biome and spawn category.
    pub fn pick_spawn(&self, biome_id: u8, kind: SpawnKind, random: &mut JavaRandom) -> Option<&SpawnEntry> {
        let entries = self.biome_spawns.get(&biome_id)?;
        let total: u32 = entries.iter().filter(|e| e.kind == kind).map(|e| e.weight).sum();
        if total == 0 {
            return None;
        }
        let mut roll = random.next_int_bound(total as i32) as u32;
        for entry in entries {
            if entry.kind != kind {
                continue;
            }
            if roll < entry.weight {
                return Some(entry);
            }
            roll -= entry.weight;
        }
        None
    }

    pub fn entity_for_spawn_egg(&self, meta: u16) -> Option<&str> {
        self.egg_by_meta.get(&meta).map(|s| s.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityAi {
    Hostile,
    Passive,
    Water,
}

pub fn ai_for_name(name: &str) -> EntityAi {
    match name {
        "squid" => EntityAi::Water,
        "zombie" | "zombie_villager" | "husk" | "skeleton" | "stray" | "wither_skeleton" | "creeper"
        | "spider" | "cave_spider" | "enderman" | "witch" | "slime" | "magma_cube" | "blaze"
        | "ghast" | "silverfish" | "endermite" | "guardian" | "elder_guardian" | "shulker" | "vex"
        | "vindicator" | "evoker" | "illusioner" | "zombie_pigman" | "wither" | "ender_dragon" => EntityAi::Hostile,
        _ => EntityAi::Passive,
    }
}

pub fn is_hostile(name: &str) -> bool {
    ai_for_name(name) == EntityAi::Hostile
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub id: u32,
    pub name: String,
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub health: f32,
    pub max_health: f32,
    pub width: f64,
    pub height: f64,
    pub eye_height: f64,
    pub step_height: f64,
    pub on_ground: bool,
    pub age: u32,
    pub hurt_time: u16,
    pub attack_cooldown: u16,
    pub wander_timer: u16,
    pub wander_yaw: f32,
    pub fire_immune: bool,
    pub attack_damage: f32,
    pub movement_speed: f32,
    pub follow_range: f32,
    pub knockback_resistance: f32,
    pub armor: f32,
    pub ai: EntityAi,
    /// Creeper fuse ticks (0 = not fusing).
    pub fuse: i32,
    /// Villager profession/career/offers (only for `name == "villager"`).
    pub villager: Option<crate::villager::VillagerData>,
}

pub fn is_flying_entity(name: &str) -> bool {
    matches!(name, "ender_dragon" | "ghast" | "blaze" | "wither" | "vex" | "bat")
}

impl Entity {
    pub fn from_def(id: u32, def: &EntityDef, pos: [f64; 3]) -> Self {
        let is_dragon = def.name == "ender_dragon";
        Self {
            id,
            name: def.name.clone(),
            pos,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            health: def.max_health,
            max_health: def.max_health,
            width: def.width.max(0.1),
            height: def.height.max(0.1),
            eye_height: def.eye_height,
            step_height: def.step_height,
            on_ground: false,
            age: 0,
            hurt_time: 0,
            attack_cooldown: 0,
            wander_timer: 0,
            wander_yaw: 0.0,
            fire_immune: def.fire_immune,
            attack_damage: if is_dragon && def.attack_damage <= 0.0 { 6.0 } else { def.attack_damage },
            movement_speed: def.movement_speed,
            follow_range: if is_dragon { 128.0 } else { def.follow_range },
            knockback_resistance: def.knockback_resistance,
            armor: def.armor,
            ai: ai_for_name(&def.name),
            fuse: 0,
            villager: None,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_entity(self.pos, self.width, self.height)
    }

    pub fn eye_pos(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + self.eye_height, self.pos[2]]
    }

    pub fn hurt(&mut self, raw_damage: f32) -> bool {
        if self.health <= 0.0 {
            return false;
        }
        // Armor reduces damage like vanilla: damage * (1 - min(20, armor)/25).
        let reduction = (self.armor.max(0.0) * 0.04).min(0.8);
        let damage = raw_damage * (1.0 - reduction);
        self.health -= damage.max(0.0);
        self.hurt_time = 10;
        self.health <= 0.0
    }

    pub fn knockback(&mut self, dx: f64, dz: f64, strength: f64) {
        let resist = self.knockback_resistance.clamp(0.0, 1.0) as f64;
        let factor = strength * (1.0 - resist);
        let len = (dx * dx + dz * dz).sqrt().max(1e-4);
        self.velocity[0] += dx / len * factor;
        self.velocity[2] += dz / len * factor;
        if self.on_ground {
            self.velocity[1] += 0.35 * (1.0 - resist);
        }
    }
}

#[derive(Debug, Clone)]
pub struct EntityManager {
    pub entities: Vec<Entity>,
    pub next_id: u32,
    pub random: JavaRandom,
}

impl Default for EntityManager {
    fn default() -> Self {
        Self::new(0)
    }
}

impl EntityManager {
    pub fn new(seed: i64) -> Self {
        Self { entities: Vec::new(), next_id: 1, random: JavaRandom::new(seed ^ 0x5DEECE66D) }
    }

    pub fn spawn(&mut self, tables: &EntityTables, name: &str, pos: [f64; 3]) -> Option<u32> {
        let def = tables.defs.get(name)?;
        let id = self.next_id;
        self.next_id += 1;
        self.entities.push(Entity::from_def(id, def, pos));
        Some(id)
    }

    pub fn spawn_with_velocity(&mut self, tables: &EntityTables, name: &str, pos: [f64; 3], velocity: [f64; 3]) -> Option<u32> {
        let id = self.spawn(tables, name, pos)?;
        if let Some(entity) = self.entities.iter_mut().find(|e| e.id == id) {
            entity.velocity = velocity;
        }
        Some(id)
    }

    pub fn find(&self, id: u32) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }

    pub fn find_mut(&mut self, id: u32) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }

    /// Remove dead entities; returns how many were removed.
    pub fn reap_dead(&mut self) -> usize {
        let before = self.entities.len();
        self.entities.retain(|entity| entity.health > 0.0);
        before - self.entities.len()
    }

    /// Tick every entity. Hostile mobs chase and melee-attack `player`;
    /// passive mobs wander. Returns how many entities were removed.
    pub fn tick(&mut self, world: &mut World, player: &mut Player) -> Vec<([f64; 3], f32)> {
        let mut explosions: Vec<([f64; 3], f32)> = Vec::new();
        let player_targetable = !player.dead && !player.is_creative() && !player.is_spectator();
        for entity in self.entities.iter_mut() {
            entity.age = entity.age.saturating_add(1);
            if entity.hurt_time > 0 {
                entity.hurt_time -= 1;
            }
            if entity.attack_cooldown > 0 {
                entity.attack_cooldown -= 1;
            }
            match entity.ai {
                EntityAi::Hostile => {
                    if entity.name == "creeper" && player_targetable {
                        let dx = player.pos[0] - entity.pos[0];
                        let dy = player.pos[1] - entity.pos[1];
                        let dz = player.pos[2] - entity.pos[2];
                        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                        if distance <= 3.0 {
                            entity.fuse += 1;
                            if entity.fuse >= 30 {
                                explosions.push(([entity.pos[0], entity.pos[1] + 0.5, entity.pos[2]], 3.0));
                                entity.health = 0.0;
                            }
                        } else if entity.fuse > 0 {
                            entity.fuse -= 1;
                        }
                    }
                    if player_targetable && entity.health > 0.0 {
                        let dx = player.pos[0] - entity.pos[0];
                        let dy = player.pos[1] - entity.pos[1];
                        let dz = player.pos[2] - entity.pos[2];
                        let horizontal = (dx * dx + dz * dz).sqrt();
                        if horizontal <= entity.follow_range as f64 && dy.abs() < 16.0 {
                            entity.yaw = (dx as f32).atan2(dz as f32).to_degrees();
                            if is_flying_entity(&entity.name) {
                                let speed = (entity.movement_speed * 0.55) as f64;
                                entity.velocity[1] = (dy / horizontal.max(4.0) * speed * 0.8).clamp(-0.3, 0.3);
                            }
                            let reach = if entity.name == "ender_dragon" { 4.5 } else { 1.1 };
                            if horizontal > reach {
                                let speed = (entity.movement_speed * 0.55) as f64;
                                entity.velocity[0] = entity.velocity[0] * 0.7 + dx / horizontal * speed * 0.3;
                                entity.velocity[2] = entity.velocity[2] * 0.7 + dz / horizontal * speed * 0.3;
                            } else if entity.attack_cooldown == 0 && !player.dead && entity.name != "skeleton" {
                                player.hurt(entity.attack_damage);
                                player.velocity[0] += dx / horizontal.max(0.01) * 0.25;
                                player.velocity[2] += dz / horizontal.max(0.01) * 0.25;
                                entity.attack_cooldown = 20;
                            }
                        }
                    }
                }
                EntityAi::Passive => {
                    if entity.wander_timer == 0 {
                        entity.wander_timer = 80 + self.random.next_int_bound(120) as u16;
                        entity.wander_yaw = self.random.next_float() * 360.0;
                    } else {
                        entity.wander_timer -= 1;
                        let rad = (entity.wander_yaw as f64).to_radians();
                        let speed = (entity.movement_speed * 0.25) as f64;
                        entity.velocity[0] = entity.velocity[0] * 0.85 + rad.sin() * speed * 0.15;
                        entity.velocity[2] = entity.velocity[2] * 0.85 + rad.cos() * speed * 0.15;
                    }
                }
                EntityAi::Water => {
                    let eye_block = world.get_block(BlockPos::new(
                        entity.pos[0].floor() as i32,
                        entity.pos[1].floor() as i32,
                        entity.pos[2].floor() as i32,
                    ));
                    if world.registry.block_name(eye_block.block_id()).is_some_and(is_liquid_name) {
                        entity.velocity[1] = 0.05;
                        entity.velocity[0] *= 0.9;
                        entity.velocity[2] *= 0.9;
                    }
                }
            }
            tick_entity_physics(world, entity);
        }
        let before = self.entities.len();
        self.entities.retain(|entity| entity.health > 0.0);
        let _removed = before - self.entities.len();
        explosions
    }

    /// Spawn a small natural group near the player at the given world position
    /// if the block column and biome allow it. Returns spawned entity ids.
    pub fn spawn_natural_group(
        &mut self,
        world: &mut World,
        tables: &EntityTables,
        biome_id: u8,
        kind: SpawnKind,
        x: i32,
        z: i32,
    ) -> Vec<u32> {
        let entry = {
            let random = &mut self.random;
            tables.pick_spawn(biome_id, kind, random).cloned()
        };
        let Some(entry) = entry else { return Vec::new(); };
        let Some(def) = tables.defs.get(&entry.entity) else { return Vec::new(); };
        if kind == SpawnKind::WaterCreature {
            // Must spawn in water.
            let y = world.get_top_solid_y(x, z);
            let state = world.get_block(BlockPos::new(x, y.max(1), z));
            if !world.registry.block_name(state.block_id()).is_some_and(is_liquid_name) {
                return Vec::new();
            }
        }
        let y = world.find_spawn_y(x, z);
        if y <= 1 || y >= 254 {
            return Vec::new();
        }
        let count = if entry.max_count > entry.min_count {
            entry.min_count as u32 + self.random.next_int_bound((entry.max_count - entry.min_count + 1).max(1) as i32) as u32
        } else {
            entry.min_count as u32
        };
        let mut ids = Vec::new();
        for _ in 0..count.max(1) {
            let ox = x + self.random.next_int_range(-2, 2);
            let oz = z + self.random.next_int_range(-2, 2);
            let oy = world.find_spawn_y(ox, oz);
            if oy > 1 && oy < 254 {
                let id = self.next_id;
                self.next_id += 1;
                self.entities.push(Entity::from_def(id, def, [ox as f64 + 0.5, oy as f64, oz as f64 + 0.5]));
                ids.push(id);
            }
        }
        ids
    }

    /// Player melee attack: traces the look ray against entity AABBs within
    /// reach, applying sword/fist damage, critical hits and knockback.
    pub fn player_attack(
        &mut self,
        player: &Player,
        registry: &Registry,
        held: Option<&ItemStack>,
    ) -> Option<AttackResult> {
        if player.dead || player.is_spectator() {
            return None;
        }
        let reach = if player.is_creative() { 5.0 } else { 3.0 };
        let origin = player.eye_pos();
        let dir = player.look_vector();
        let mut best: Option<(f32, usize)> = None;
        for (index, entity) in self.entities.iter().enumerate() {
            if entity.health <= 0.0 {
                continue;
            }
            let aabb = entity.aabb();
            if let Some(distance) = ray_aabb(origin, dir, &aabb, reach) {
                if best.is_none_or(|(best_d, _)| distance < best_d) {
                    best = Some((distance, index));
                }
            }
        }
        let (distance, index) = best?;
        let mut damage = 1.0f32;
        if let Some(stack) = held {
            if let Some(item) = registry.item(stack.item_id) {
                if let Some(sword) = &item.sword {
                    damage = 4.0 + sword.attack_damage;
                }
                let sharpness = crate::enchant::enchantment_level(stack, registry, "sharpness");
                if sharpness > 0 {
                    damage += 0.5 * sharpness as f32 + 0.5;
                }
            }
        }
        if let Some(amplifier) = player.effect_amplifier(crate::potion::EFFECT_STRENGTH) {
            damage += 3.0 * (amplifier + 1) as f32;
        }
        if let Some(amplifier) = player.effect_amplifier(crate::potion::EFFECT_WEAKNESS) {
            damage = (damage - 4.0 * (amplifier + 1) as f32).max(0.0);
        }
        let knockback_level = held.map_or(0, |stack| crate::enchant::enchantment_level(stack, registry, "knockback"));
        let target_pos = self.entities[index].pos;
        let target_name = self.entities[index].name.clone();
        // Critical hit when falling (not on ground, downward motion).
        if !player.on_ground && player.velocity[1] < 0.0 {
            damage *= 1.5;
        }
        let killed = self.entities[index].hurt(damage);
        let dx = target_pos[0] - player.pos[0];
        let dz = target_pos[2] - player.pos[2];
        self.entities[index].knockback(dx, dz, 0.4 + 0.3 * knockback_level as f64);
        Some(AttackResult {
            entity_id: self.entities[index].id,
            entity_name: target_name,
            damage,
            killed,
            distance,
        })
    }

    /// Find the nearest entity within a radius for tests/UI.
    pub fn nearest_to(&self, pos: [f64; 3], max_distance: f64) -> Option<&Entity> {
        self.entities
            .iter()
            .filter_map(|entity| {
                let dx = entity.pos[0] - pos[0];
                let dy = entity.pos[1] - pos[1];
                let dz = entity.pos[2] - pos[2];
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                (d <= max_distance).then_some((d, entity))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, e)| e)
    }
}

#[derive(Debug, Clone)]
pub struct AttackResult {
    pub entity_id: u32,
    pub entity_name: String,
    pub damage: f32,
    pub killed: bool,
    pub distance: f32,
}

fn ray_aabb(origin: [f64; 3], dir: [f64; 3], aabb: &Aabb, max_distance: f32) -> Option<f32> {
    let mut t_min = 0.0f64;
    let mut t_max = max_distance as f64;
    for axis in 0..3 {
        let min = aabb.min[axis] - origin[axis];
        let max = aabb.max[axis] - origin[axis];
        if dir[axis].abs() < 1e-9 {
            if min > 0.0 || max < 0.0 {
                return None;
            }
        } else {
            let mut t1 = min / dir[axis];
            let mut t2 = max / dir[axis];
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }
    Some(t_min as f32)
}

fn aabb_collides(world: &mut World, aabb: &Aabb) -> bool {
    let min_x = aabb.min[0].floor() as i32 - 1;
    let max_x = aabb.max[0].floor() as i32 + 1;
    let min_y = aabb.min[1].floor() as i32 - 1;
    let max_y = aabb.max[1].floor() as i32 + 1;
    let min_z = aabb.min[2].floor() as i32 - 1;
    let max_z = aabb.max[2].floor() as i32 + 1;
    for by in min_y..=max_y {
        if by < 0 || by >= 256 {
            continue;
        }
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let state = world.get_block(BlockPos::new(bx, by, bz));
                if let Some(box6) = world.registry.collision_box(state) {
                    let block_box = Aabb {
                        min: [bx as f64 + box6[0] as f64, by as f64 + box6[1] as f64, bz as f64 + box6[2] as f64],
                        max: [bx as f64 + box6[3] as f64, by as f64 + box6[4] as f64, bz as f64 + box6[5] as f64],
                    };
                    if aabb.overlaps(&block_box) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn clip_axis_entity(world: &mut World, aabb: &Aabb, axis: usize, delta: f64) -> f64 {
    if delta == 0.0 {
        return 0.0;
    }
    let mut swept = *aabb;
    if delta > 0.0 {
        swept.max[axis] += delta;
    } else {
        swept.min[axis] += delta;
    }
    let min_x = swept.min[0].floor() as i32 - 1;
    let max_x = swept.max[0].floor() as i32 + 1;
    let min_y = swept.min[1].floor() as i32 - 1;
    let max_y = swept.max[1].floor() as i32 + 1;
    let min_z = swept.min[2].floor() as i32 - 1;
    let max_z = swept.max[2].floor() as i32 + 1;
    let mut allowed = delta;
    let eps = 1e-7;
    for by in min_y..=max_y {
        if by < 0 || by >= 256 {
            continue;
        }
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let state = world.get_block(BlockPos::new(bx, by, bz));
                let Some(b) = world.registry.collision_box(state) else { continue; };
                let bmin = [bx as f64 + b[0] as f64, by as f64 + b[1] as f64, bz as f64 + b[2] as f64];
                let bmax = [bx as f64 + b[3] as f64, by as f64 + b[4] as f64, bz as f64 + b[5] as f64];
                let mut overlaps = true;
                for other in 0..3 {
                    if other == axis {
                        continue;
                    }
                    if aabb.max[other] <= bmin[other] + eps || aabb.min[other] >= bmax[other] - eps {
                        overlaps = false;
                        break;
                    }
                }
                if !overlaps {
                    continue;
                }
                if delta > 0.0 {
                    if aabb.max[axis] <= bmin[axis] + eps && aabb.max[axis] + delta > bmin[axis] + eps {
                        allowed = allowed.min(bmin[axis] - aabb.max[axis] - eps).max(0.0);
                    }
                } else if aabb.min[axis] >= bmax[axis] - eps && aabb.min[axis] + delta < bmax[axis] - eps {
                    allowed = allowed.max(bmax[axis] - aabb.min[axis] + eps).min(0.0);
                }
            }
        }
    }
    allowed
}

fn tick_entity_physics(world: &mut World, entity: &mut Entity) {
    let feet_block = world.get_block(BlockPos::new(
        entity.pos[0].floor() as i32,
        entity.pos[1].floor() as i32,
        entity.pos[2].floor() as i32,
    ));
    let in_water = world.registry.block_name(feet_block.block_id()).is_some_and(is_liquid_name);
    if is_flying_entity(&entity.name) {
        // Flying mobs (Ender Dragon, Ghast, Blaze, Wither, Vex, Bat) ignore
        // gravity and hover with light drag.
        entity.velocity[0] *= 0.94;
        entity.velocity[2] *= 0.94;
        entity.velocity[1] *= 0.90;
    } else if in_water {
        entity.velocity[1] = entity.velocity[1] * 0.8 + 0.02;
        entity.velocity[0] *= 0.8;
        entity.velocity[2] *= 0.8;
    } else {
        entity.velocity[1] -= 0.08;
        entity.velocity[1] *= 0.98;
        entity.velocity[0] *= 0.91;
        entity.velocity[2] *= 0.91;
    }
    // X axis
    let mut collided_horizontal = false;
    let dx = entity.velocity[0];
    if dx != 0.0 {
        let clipped = clip_axis_entity(world, &entity.aabb(), 0, dx);
        if clipped.abs() < dx.abs() - 1e-9 {
            collided_horizontal = true;
            entity.velocity[0] = 0.0;
        }
        entity.pos[0] += clipped;
    }
    let dz = entity.velocity[2];
    if dz != 0.0 {
        let clipped = clip_axis_entity(world, &entity.aabb(), 2, dz);
        if clipped.abs() < dz.abs() - 1e-9 {
            collided_horizontal = true;
            entity.velocity[2] = 0.0;
        }
        entity.pos[2] += clipped;
    }
    let dy = entity.velocity[1];
    entity.on_ground = false;
    if dy != 0.0 {
        let clipped = clip_axis_entity(world, &entity.aabb(), 1, dy);
        if clipped.abs() < dy.abs() - 1e-9 {
            if dy < 0.0 {
                entity.on_ground = true;
            }
            entity.velocity[1] = 0.0;
        }
        entity.pos[1] += clipped;
    }
    if !entity.on_ground && entity.velocity[1] <= 0.0 {
        if aabb_collides(world, &entity.aabb().offset([0.0, -0.02, 0.0])) {
            entity.on_ground = true;
        }
    }
    // Jump over a one-block obstacle when moving horizontally and blocked.
    if collided_horizontal && entity.on_ground && !in_water && entity.ai != EntityAi::Passive {
        let forward = 0.25;
        let len = (entity.velocity[0] * entity.velocity[0] + entity.velocity[2] * entity.velocity[2]).sqrt();
        let _ = (forward, len);
        entity.velocity[1] = 0.42;
    }
    // Basic void protection for the runtime.
    if entity.pos[1] < -64.0 {
        entity.health = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{BlockStateId, Registry};

    #[test]
    fn entity_tables_load_and_mob_combat_works() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let root = Path::new(&root);
        let registry = Registry::load_from_dir(root).unwrap();
        let tables = EntityTables::load_from_dir(root).unwrap();
        let zombie = tables.defs.get("zombie").expect("zombie def");
        assert_eq!(zombie.max_health, 20.0);
        assert!((zombie.width - 0.6).abs() < 0.01);
        assert_eq!(tables.entity_for_spawn_egg(50), Some("creeper"));
        assert_eq!(tables.entity_for_spawn_egg(54), Some("zombie"));
        assert!(tables.biome_spawns.contains_key(&0));

        let mut world = World::new(registry, 42, 0);
        let ground = 80;
        let stone = world.registry.block_id("stone").unwrap();
        let air = BlockStateId::AIR;
        for x in -5..=5 {
            for z in -5..=5 {
                for y in ground - 2..ground + 5 {
                    let state = if y < ground { BlockStateId::from_parts(stone, 0) } else { air };
                    world.set_block(BlockPos::new(x, y, z), state);
                }
            }
        }
        let pos = [0.5, ground as f64, 0.5];
        let mut manager = EntityManager::new(42);
        let id = manager.spawn(&tables, "zombie", [pos[0] + 2.0, pos[1], pos[2]]).unwrap();
        assert_eq!(manager.entities.len(), 1);

        // Give the player an iron sword and look directly at the zombie.
        let mut player = Player::new(pos);
        player.yaw = -90.0; // looking +X
        player.pitch = 0.0;
        // Put target in front of eye level.
        if let Some(e) = manager.find_mut(id) {
            e.pos = [player.pos[0] + 2.0, player.pos[1], player.pos[2]];
        }
        let sword = world.registry.item_id("iron_sword").map(|id| ItemStack::new(id, 1, 0));
        let result = manager.player_attack(&player, &world.registry, sword.as_ref()).expect("hit");
        assert_eq!(result.entity_name, "zombie");
        assert!((result.damage - 6.0).abs() < 0.01, "iron sword deals 6 damage: {}", result.damage);
        assert!(!result.killed);

        // Let the zombie hit the player once (within melee reach).
        let initial_health = player.health;
        for _ in 0..60 {
            manager.tick(&mut world, &mut player);
            if player.health < initial_health {
                break;
            }
        }
        assert!(player.health < initial_health, "zombie should melee the player");
        let _ = registry;
    }
}
