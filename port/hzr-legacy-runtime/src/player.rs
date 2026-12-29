//! 1.12.2 player entity physics and AABB collision against the block table.

use crate::registry::BlockStateId;
use crate::world::{BlockPos, World};

pub const PLAYER_WIDTH: f64 = 0.6;
pub const PLAYER_HEIGHT: f64 = 1.8;
pub const PLAYER_EYE_HEIGHT: f64 = 1.62;
pub const SNEAK_EYE_HEIGHT: f64 = 1.54;
pub const STEP_HEIGHT: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    pub fn from_entity(pos: [f64; 3], width: f64, height: f64) -> Self {
        Self {
            min: [pos[0] - width * 0.5, pos[1], pos[2] - width * 0.5],
            max: [pos[0] + width * 0.5, pos[1] + height, pos[2] + width * 0.5],
        }
    }

    pub fn offset(&self, delta: [f64; 3]) -> Self {
        Self {
            min: [self.min[0] + delta[0], self.min[1] + delta[1], self.min[2] + delta[2]],
            max: [self.max[0] + delta[0], self.max[1] + delta[1], self.max[2] + delta[2]],
        }
    }

    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min[0] < other.max[0] - 1e-7
            && self.max[0] > other.min[0] + 1e-7
            && self.min[1] < other.max[1] - 1e-7
            && self.max[1] > other.min[1] + 1e-7
            && self.min[2] < other.max[2] - 1e-7
            && self.max[2] > other.min[2] + 1e-7
    }

    pub fn expand(&self, amount: f64) -> Self {
        Self {
            min: [self.min[0] - amount, self.min[1] - amount, self.min[2] - amount],
            max: [self.max[0] + amount, self.max[1] + amount, self.max[2] + amount],
        }
    }

    pub fn contains(&self, point: [f64; 3]) -> bool {
        point[0] >= self.min[0]
            && point[0] <= self.max[0]
            && point[1] >= self.min[1]
            && point[1] <= self.max[1]
            && point[2] >= self.min[2]
            && point[2] <= self.max[2]
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PlayerInput {
    /// -1..1 forward/back input (W/S).
    pub forward: f32,
    /// -1..1 strafe input (A/D).
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

/// An active vanilla mob effect (1.12.2 `PotionEffect` NBT fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveEffect {
    pub id: i32,
    pub duration: i32,
    pub amplifier: i32,
}

#[derive(Debug, Clone)]
pub struct Player {
    /// Feet centre in world coordinates.
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub in_water: bool,
    pub in_web: bool,
    pub width: f64,
    pub height: f64,
    pub health: f32,
    pub max_health: f32,
    pub food_level: i32,
    pub saturation: f32,
    pub air_supply: i32,
    pub fall_distance: f64,
    pub hurt_time: i32,
    pub fire_ticks: i32,
    pub dead: bool,
    /// Game mode: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub game_mode: u8,
    pub flying: bool,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub xp_total: i32,
    /// Active potion/mob effects, ticked down by the game loop.
    pub effects: Vec<ActiveEffect>,
    /// Synced from equipped armor each tick (armor points, toughness, EPF).
    pub armor_points: f32,
    pub armor_toughness: f32,
    pub enchant_protection: f32,
    pub feather_falling: i32,
    pub respiration: i32,
}

impl Player {
    pub fn new(pos: [f64; 3]) -> Self {
        Self {
            pos,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            sneaking: false,
            sprinting: false,
            in_water: false,
            in_web: false,
            width: PLAYER_WIDTH,
            height: PLAYER_HEIGHT,
            health: 20.0,
            max_health: 20.0,
            food_level: 20,
            saturation: 5.0,
            air_supply: 300,
            fall_distance: 0.0,
            hurt_time: 0,
            fire_ticks: 0,
            dead: false,
            game_mode: 0,
            flying: false,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            effects: Vec::new(),
            armor_points: 0.0,
            armor_toughness: 0.0,
            enchant_protection: 0.0,
            feather_falling: 0,
            respiration: 0,
        }
    }

    pub fn has_effect(&self, id: i32) -> bool {
        self.effects.iter().any(|effect| effect.id == id)
    }

    pub fn effect_amplifier(&self, id: i32) -> Option<i32> {
        self.effects.iter().find(|effect| effect.id == id).map(|effect| effect.amplifier)
    }

    /// Add a timed effect following vanilla merge rules: a stronger effect
    /// replaces the old one, an equal/lower level refreshes only when longer.
    pub fn add_effect(&mut self, id: i32, duration: i32, amplifier: i32) {
        if duration <= 0 { return; }
        if let Some(existing) = self.effects.iter_mut().find(|effect| effect.id == id) {
            if amplifier > existing.amplifier || (amplifier == existing.amplifier && duration > existing.duration) {
                existing.amplifier = amplifier;
                existing.duration = duration;
            }
        } else {
            self.effects.push(ActiveEffect { id, duration, amplifier });
        }
    }

    /// Movement speed multiplier from Speed/Slowness effects.
    pub fn effect_speed_factor(&self) -> f64 {
        let mut factor = 1.0;
        if let Some(amplifier) = self.effect_amplifier(crate::potion::EFFECT_SPEED) {
            factor += 0.2 * (amplifier + 1) as f64;
        }
        if let Some(amplifier) = self.effect_amplifier(crate::potion::EFFECT_SLOWNESS) {
            factor = (factor - 0.15 * (amplifier + 1) as f64).max(0.0);
        }
        factor
    }

    /// Extra jump velocity from Jump Boost (0.1 per level in vanilla).
    pub fn jump_boost(&self) -> f64 {
        self.effect_amplifier(crate::potion::EFFECT_JUMP_BOOST)
            .map_or(0.0, |amplifier| 0.1 * (amplifier + 1) as f64)
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_entity(self.pos, self.width, self.height)
    }

    pub fn eye_pos(&self) -> [f64; 3] {
        let eye = if self.sneaking { SNEAK_EYE_HEIGHT } else { PLAYER_EYE_HEIGHT };
        [self.pos[0], self.pos[1] + eye, self.pos[2]]
    }

    /// Look unit vector from yaw/pitch (degrees, 1.12.2 convention: yaw 0 is +Z).
    pub fn look_vector(&self) -> [f64; 3] {
        let yaw = (self.yaw as f64).to_radians();
        let pitch = (self.pitch as f64).to_radians();
        let cos_pitch = pitch.cos();
        [-yaw.sin() * cos_pitch, -pitch.sin(), yaw.cos() * cos_pitch]
    }

    pub fn look_at(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw.rem_euclid(360.0);
        self.pitch = pitch.clamp(-90.0, 90.0);
    }

    pub fn is_spectator(&self) -> bool {
        self.game_mode == 3
    }

    pub fn is_creative(&self) -> bool {
        self.game_mode == 1
    }

    pub fn hurt(&mut self, amount: f32) {
        if self.dead || self.game_mode == 1 || self.game_mode == 3 || self.hurt_time > 0 {
            return;
        }
        let mut amount = amount.max(0.0);
        if let Some(amplifier) = self.effect_amplifier(crate::potion::EFFECT_RESISTANCE) {
            amount *= (1.0 - 0.2 * (amplifier + 1) as f32).max(0.2);
        }
        // 1.12.2 armor formula + enchantment protection points (4% each).
        let armor = self.armor_points.clamp(0.0, 20.0);
        if armor > 0.0 {
            let reduction = (armor / 5.0).max(armor - amount / (2.0 + self.armor_toughness / 4.0)).clamp(0.0, 20.0) / 25.0;
            amount *= 1.0 - reduction;
        }
        if self.enchant_protection > 0.0 {
            amount *= (1.0 - 0.04 * self.enchant_protection.clamp(0.0, 20.0)).max(0.2);
        }
        self.health = (self.health - amount).max(0.0);
        self.hurt_time = 10;
        if self.health <= 0.0 {
            self.dead = true;
        }
    }

    /// Fall damage bypasses armor; Feather Falling reduces it 12% per level.
    pub fn hurt_fall(&mut self, amount: f32) {
        if self.dead || self.game_mode == 1 || self.game_mode == 3 || self.hurt_time > 0 {
            return;
        }
        let mut amount = amount.max(0.0);
        if self.feather_falling > 0 {
            amount *= (1.0 - 0.12 * self.feather_falling as f32).max(0.2);
        }
        self.health = (self.health - amount).max(0.0);
        self.hurt_time = 10;
        if self.health <= 0.0 {
            self.dead = true;
        }
    }

    pub fn respawn(&mut self, pos: [f64; 3]) {
        self.pos = pos;
        self.velocity = [0.0; 3];
        self.health = self.max_health;
        self.food_level = 20;
        self.saturation = 5.0;
        self.fall_distance = 0.0;
        self.fire_ticks = 0;
        self.hurt_time = 0;
        self.dead = false;
        self.on_ground = false;
    }

    /// Advance one 50 ms game tick.
    pub fn tick(&mut self, world: &mut World, input: PlayerInput) {
        if self.dead {
            return;
        }
        self.hurt_time = (self.hurt_time - 1).max(0);
        if self.fire_ticks > 0 {
            self.fire_ticks -= 1;
            if self.fire_ticks % 20 == 1 && !self.has_effect(crate::potion::EFFECT_FIRE_RESISTANCE) {
                let at = BlockPos::new(self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32);
                let block = world.get_block(at);
                if matches!(world.registry.block_name(block.block_id()), Some("lava") | Some("flowing_lava")) || self.fire_ticks > 0 {
                    self.hurt(4.0);
                }
            }
        }
        self.sneaking = input.sneak && !self.flying;
        self.sprinting = input.sprint && input.forward > 0.0 && !self.sneaking && !self.dead && self.food_level > 6;

        let feet_pos = BlockPos::new(self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32);
        let feet = world.get_block(feet_pos);
        let head = world.get_block(feet_pos.offset(0, 1, 0));
        let feet_name = world.registry.block_name(feet.block_id()).unwrap_or("").to_string();
        let head_name = world.registry.block_name(head.block_id()).unwrap_or("").to_string();
        self.in_water = feet_name == "water" || feet_name == "flowing_water" || head_name == "water" || head_name == "flowing_water";
        self.in_web = feet_name == "web" || head_name == "web";
        let climbing = matches!(feet_name.as_str(), "ladder" | "vine") || matches!(head_name.as_str(), "ladder" | "vine");
        let in_lava = feet_name == "lava" || feet_name == "flowing_lava" || head_name == "lava" || head_name == "flowing_lava";
        if in_lava {
            self.fire_ticks = 300;
        } else if (feet_name == "fire" || head_name == "fire") && self.fire_ticks <= 0 {
            self.fire_ticks = 160;
        }
        if self.in_water {
            self.fire_ticks = 0;
        }

        if self.flying && self.game_mode == 1 {
            // Creative flight: no gravity, 0.6 fly speed.
            let accel: f64 = 0.6 * 0.1;
            let yaw = (self.yaw as f64).to_radians();
            let (sin, cos) = yaw.sin_cos();
            let fwd = input.forward as f64;
            let strafe = input.strafe as f64;
            self.velocity[0] += (strafe * cos - fwd * sin) * accel;
            self.velocity[2] += (strafe * sin + fwd * cos) * accel;
            self.velocity[1] = if input.jump { 0.3 } else if input.sneak { -0.3 } else { self.velocity[1] * 0.6 };
            self.velocity[0] *= 0.6;
            self.velocity[2] *= 0.6;
            self.move_with_collision(world, input);
            self.on_ground = false;
            return;
        }

        // Slipperiness of the block under the player's feet.
        let below = world.get_block(feet_pos.offset(0, -1, 0));
        let slipperiness: f64 = match world.registry.block_name(below.block_id()).unwrap_or("") {
            "ice" | "packed_ice" => 0.98,
            "slime" => 0.8,
            _ => 0.6,
        };
        let friction: f64 = slipperiness * 0.91;

        let mut move_forward = input.forward as f64;
        let mut move_strafe = input.strafe as f64;
        let magnitude = (move_forward * move_forward + move_strafe * move_strafe).sqrt();
        if magnitude > 1.0 {
            move_forward /= magnitude;
            move_strafe /= magnitude;
        }
        if magnitude > 0.0 {
            move_forward *= 0.98;
            move_strafe *= 0.98;
            if self.sneaking {
                move_forward *= 0.3;
                move_strafe *= 0.3;
            }
        }
        let yaw = (self.yaw as f64).to_radians();
        let (sin, cos) = yaw.sin_cos();
        let motion_x = move_strafe * cos - move_forward * sin;
        let motion_z = move_strafe * sin + move_forward * cos;

        let accel = if self.on_ground {
            let base = if self.sprinting { 0.13 } else { 0.1 };
            base * (0.16277136 / (friction * friction * friction).max(1e-6))
        } else if self.sprinting {
            0.026
        } else {
            0.02
        };
        let speed_factor = self.effect_speed_factor();
        self.velocity[0] += motion_x * accel * speed_factor;
        self.velocity[2] += motion_z * accel * speed_factor;

        if self.in_web {
            // Cobwebs heavily damp movement and prevent fall damage.
            self.velocity[0] *= 0.25;
            self.velocity[2] *= 0.25;
            self.velocity[1] *= 0.05;
            self.fall_distance = 0.0;
        } else if climbing {
            // Ladders and vines: jump climbs, sneak holds, otherwise slow slide.
            self.fall_distance = 0.0;
            self.velocity[0] *= 0.7;
            self.velocity[2] *= 0.7;
            if input.jump {
                self.velocity[1] = 0.2;
            } else if input.sneak {
                self.velocity[1] = if self.on_ground { 0.0 } else { -0.05 };
            } else if !self.on_ground {
                self.velocity[1] = -0.15;
            }
        } else if self.in_water {
            let old_y = self.velocity[1];
            if input.jump {
                self.velocity[1] += 0.04;
            }
            self.velocity[0] *= 0.8;
            self.velocity[2] *= 0.8;
            self.velocity[1] = (self.velocity[1] * 0.8) - 0.02;
            if self.collides_at(world, self.aabb().offset([0.0, 0.4, 0.0])) && input.jump {
                self.velocity[1] = 0.3;
            }
            let _ = old_y;
            self.fall_distance = 0.0;
        } else {
            if input.jump && self.on_ground {
                self.velocity[1] = 0.42 + if self.sprinting { 0.2 } else { 0.0 } + self.jump_boost();
                self.on_ground = false;
                // Sprint jump boost along look direction.
                if self.sprinting {
                    let _ = (sin, cos);
                }
            }
            self.velocity[0] *= friction;
            self.velocity[2] *= friction;
            self.velocity[1] = (self.velocity[1] - 0.08) * 0.98;
        }

        let start_y = self.pos[1];
        let pre_velocity_y = self.velocity[1];
        let horizontal_blocked = self.move_with_collision(world, input);
        if horizontal_blocked && self.on_ground && !self.sneaking {
            self.try_step(world, motion_x, motion_z);
        }

        // Fall damage: 1.12.2 inflicts 1 damage per block beyond 3 blocks.
        if !self.on_ground && self.pos[1] < start_y {
            self.fall_distance += start_y - self.pos[1];
        }
        if self.on_ground {
            if self.fall_distance > 3.0 && self.game_mode == 0 {
                let damage = (self.fall_distance - 3.0).ceil() as f32;
                self.hurt_fall(damage);
            }
            self.fall_distance = 0.0;
        }
        let _ = pre_velocity_y;

        // Basic drowning.
        if (head_name == "water" || head_name == "flowing_water") && !self.has_effect(crate::potion::EFFECT_WATER_BREATHING) {
            let skip_air = self.respiration > 0 && (self.air_supply as u32 + self.respiration as u32) % (self.respiration as u32 + 1) != 0;
            if !skip_air {
                self.air_supply -= 1;
            }
            if self.air_supply <= -20 {
                self.air_supply = 0;
                self.hurt(2.0);
            }
        } else {
            self.air_supply = 300;
        }
    }

    pub fn collides_at(&self, world: &mut World, aabb: Aabb) -> bool {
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
                    if let Some(bounds) = world.registry.collision_box(state) {
                        let block_box = Aabb {
                            min: [bx as f64 + bounds[0] as f64, by as f64 + bounds[1] as f64, bz as f64 + bounds[2] as f64],
                            max: [bx as f64 + bounds[3] as f64, by as f64 + bounds[4] as f64, bz as f64 + bounds[5] as f64],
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

    /// Move axis-separated with block collision; returns true if horizontal
    /// movement was clipped.
    fn move_with_collision(&mut self, world: &mut World, _input: PlayerInput) -> bool {
        let mut horizontal_blocked = false;
        // X axis
        let delta_x = self.velocity[0];
        if delta_x != 0.0 {
            let clipped = clip_axis(world, &self.aabb(), 0, delta_x);
            let would_leave_ledge = self.sneaking && self.on_ground
                && !self.has_support_at(world, self.pos[0] + clipped, self.pos[2]);
            if would_leave_ledge {
                self.velocity[0] = 0.0;
            } else {
                if clipped.abs() < delta_x.abs() - 1e-9 {
                    horizontal_blocked = true;
                    self.velocity[0] = 0.0;
                }
                self.pos[0] += clipped;
            }
        }
        // Z axis
        let delta_z = self.velocity[2];
        if delta_z != 0.0 {
            let clipped = clip_axis(world, &self.aabb(), 2, delta_z);
            let would_leave_ledge = self.sneaking && self.on_ground
                && !self.has_support_at(world, self.pos[0], self.pos[2] + clipped);
            if would_leave_ledge {
                self.velocity[2] = 0.0;
            } else {
                if clipped.abs() < delta_z.abs() - 1e-9 {
                    horizontal_blocked = true;
                    self.velocity[2] = 0.0;
                }
                self.pos[2] += clipped;
            }
        }
        // Y axis
        let delta_y = self.velocity[1];
        let was_on_ground = self.on_ground;
        self.on_ground = false;
        if delta_y != 0.0 {
            let clipped = clip_axis(world, &self.aabb(), 1, delta_y);
            if clipped.abs() < delta_y.abs() - 1e-9 {
                if delta_y < 0.0 {
                    self.on_ground = true;
                }
                self.velocity[1] = 0.0;
            }
            self.pos[1] += clipped;
        }
        // Ground contact check even with zero delta (standing still on ground).
        if !self.on_ground && self.velocity[1] <= 0.0 {
            let probe = self.aabb().offset([0.0, -0.02, 0.0]);
            if self.collides_at(world, probe) {
                self.on_ground = true;
            }
        }
        if was_on_ground && !self.on_ground && self.velocity[1] > 0.0 {
            // jumped
        }
        horizontal_blocked
    }

    fn has_support_at(&self, world: &mut World, x: f64, z: f64) -> bool {
        let probe = Aabb::from_entity([x, self.pos[1], z], self.width, self.height).offset([0.0, -0.08, 0.0]);
        self.collides_at(world, probe)
    }

    fn try_step(&mut self, world: &mut World, motion_x: f64, motion_z: f64) {
        let magnitude = (motion_x * motion_x + motion_z * motion_z).sqrt();
        if magnitude < 1e-4 {
            return;
        }
        let dir_x = motion_x / magnitude;
        let dir_z = motion_z / magnitude;
        let original_pos = self.pos;
        let step_up = self.aabb().offset([0.0, STEP_HEIGHT, 0.0]);
        if self.collides_at(world, step_up) {
            return;
        }
        let forward = 0.3;
        let target = [original_pos[0] + dir_x * forward, original_pos[1] + STEP_HEIGHT, original_pos[2] + dir_z * forward];
        let target_aabb = Aabb::from_entity(target, self.width, self.height);
        if self.collides_at(world, target_aabb) {
            return;
        }
        // Check ground beneath the stepped position.
        let ground = target_aabb.offset([0.0, -0.05, 0.0]);
        if !self.collides_at(world, ground) {
            return;
        }
        self.pos = target;
        self.velocity[1] = 0.0;
        self.on_ground = true;
    }
}

/// Clip movement along one axis against every collision box overlapping the
/// swept player box. Returns the allowed delta (same sign or smaller).
fn clip_axis(world: &mut World, aabb: &Aabb, axis: usize, delta: f64) -> f64 {
    if delta == 0.0 {
        return 0.0;
    }
    let swept = if delta > 0.0 {
        let mut expanded = *aabb;
        expanded.max[axis] += delta;
        expanded
    } else {
        let mut expanded = *aabb;
        expanded.min[axis] += delta;
        expanded
    };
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
                let Some(bounds) = world.registry.collision_box(state) else { continue; };
                let bmin = [bx as f64 + bounds[0] as f64, by as f64 + bounds[1] as f64, bz as f64 + bounds[2] as f64];
                let bmax = [bx as f64 + bounds[3] as f64, by as f64 + bounds[4] as f64, bz as f64 + bounds[5] as f64];
                // Check overlap on the two other axes.
                let mut overlaps_other = true;
                for other in 0..3 {
                    if other == axis {
                        continue;
                    }
                    if aabb.max[other] <= bmin[other] + eps || aabb.min[other] >= bmax[other] - eps {
                        overlaps_other = false;
                        break;
                    }
                }
                if !overlaps_other {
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

/// Apply falling/liquid drag to a dropped item entity; shared by item entities
/// and gameplay drop simulation.
pub fn tick_item_motion(world: &mut World, pos: &mut [f64; 3], velocity: &mut [f64; 3]) {
    let block = world.get_block(BlockPos::new(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32));
    let in_water = matches!(world.registry.block_name(block.block_id()), Some("water") | Some("flowing_water"));
    if in_water {
        velocity[0] *= 0.8;
        velocity[2] *= 0.8;
        velocity[1] = velocity[1] * 0.8 + 0.04;
    } else {
        velocity[1] -= 0.04;
    }
    pos[0] += velocity[0];
    pos[1] += velocity[1];
    pos[2] += velocity[2];
    velocity[0] *= 0.98;
    velocity[2] *= 0.98;
    if !in_water {
        velocity[1] *= 0.98;
    }
    let below = BlockPos::new(pos[0].floor() as i32, (pos[1] - 0.05).floor() as i32, pos[2].floor() as i32);
    let below_state = world.get_block(below);
    if world.registry.collision_box(below_state).is_some() && velocity[1] < 0.0 {
        velocity[1] = 0.0;
        velocity[0] *= 0.7;
        velocity[2] *= 0.7;
    }
}

/// Whether a block state can be targeted by the player's crosshair (non-air
/// and not a liquid).
pub fn is_targetable(registry: &crate::registry::Registry, state: BlockStateId) -> bool {
    if registry.is_air(state) {
        return false;
    }
    !matches!(
        registry.block_name(state.block_id()),
        Some("water") | Some("flowing_water") | Some("lava") | Some("flowing_lava")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;

    #[test]
    fn player_aabb_and_look_vectors() {
        let player = Player::new([0.0, 64.0, 0.0]);
        let aabb = player.aabb();
        assert!((aabb.min[0] + 0.3).abs() < 1e-9);
        assert!((aabb.max[1] - 65.8).abs() < 1e-9);
        let look = player.look_vector();
        assert!((look[0]).abs() < 1e-9);
        assert!((look[1]).abs() < 1e-9);
        assert!((look[2] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn player_falls_onto_generated_terrain() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).expect("registry");
        let mut world = crate::world::World::new(registry, 42, 0);
        let y = world.find_spawn_y(8, 8);
        let mut player = Player::new([8.5, y as f64 + 2.0, 8.5]);
        for _ in 0..80 {
            player.tick(&mut world, PlayerInput::default());
        }
        assert!(player.on_ground, "player should land, pos={:?}", player.pos);
        assert!((player.pos[1] - y as f64).abs() < 0.1, "landed at {} expected {}", player.pos[1], y);
    }
    #[test]
    fn ladders_climb_and_cobwebs_slow_movement() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).expect("registry");
        let mut world = crate::world::World::new(registry, 42, 0);
        let stone = world.registry.block_id("stone").unwrap();
        let stone_state = world.registry.state_for(stone, 0);
        for z in 0..3 { for x in 0..3 { world.set_block(crate::world::BlockPos::new(x, 119, z), stone_state); } }
        let ladder = world.registry.block_id("ladder").unwrap();
        let ladder_state = world.registry.state_for(ladder, 2);
        for y in 120..125 { world.set_block(crate::world::BlockPos::new(0, y, 0), ladder_state); }
        let mut player = Player::new([0.5, 120.0, 0.5]);
        let start_y = player.pos[1];
        for _ in 0..8 {
            player.tick(&mut world, PlayerInput { jump: true, ..Default::default() });
        }
        assert!(player.pos[1] > start_y + 0.8, "jumping on a ladder climbs, y={}", player.pos[1]);

        // Cobweb at feet slows horizontal velocity to a fraction.
        let web = world.registry.block_id("web").unwrap();
        world.set_block(crate::world::BlockPos::new(1, 120, 1), world.registry.state_for(web, 0));
        let mut stuck = Player::new([1.5, 120.0, 1.5]);
        stuck.velocity[0] = 1.0;
        stuck.tick(&mut world, PlayerInput::default());
        assert!(stuck.in_web);
        assert!(stuck.velocity[0].abs() < 0.35 && stuck.velocity[0].abs() < 1.0, "cobweb damps velocity, got {}", stuck.velocity[0]);
    }

    #[test]
    fn sneaking_prevents_walking_off_edges() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).expect("registry");
        let mut world = crate::world::World::new(registry, 42, 0);
        let stone = world.registry.block_id("stone").unwrap();
        world.set_block(crate::world::BlockPos::new(0, 119, 0), world.registry.state_for(stone, 0));
        let mut player = Player::new([0.5, 120.0, 0.5]);
        for _ in 0..40 {
            player.tick(&mut world, PlayerInput { forward: 1.0, sneak: true, ..Default::default() });
        }
        assert!(player.on_ground, "sneaking player stays on the ledge");
        assert!(player.pos[1] > 119.9, "did not fall off, pos={:?}", player.pos);
        assert!(player.pos[2] <= 1.35, "clamped at the edge, z={}", player.pos[2]);
    }

}
