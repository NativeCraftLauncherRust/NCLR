//! TNT and creeper explosions (1.12.2-style sphere block destruction plus
//! distance-scaled entity/player damage and knockback).

use crate::entities::EntityManager;
use crate::player::Player;
use crate::world::{BlockPos, World};

fn hash01(x: i32, y: i32, z: i32, salt: i64) -> f64 {
    let mut v = (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (z as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ salt as u64;
    v ^= v >> 30;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^= v >> 27;
    ((v & 0xFFFF) as f64) / 65536.0
}

/// Destroy blocks in a sphere around `center` and hurt nearby entities/player.
/// Returns the positions and old states of removed blocks (for drops/tiles).
pub fn explode(
    world: &mut World,
    player: &mut Player,
    entities: &mut EntityManager,
    center: [f64; 3],
    power: f32,
) -> Vec<(BlockPos, crate::registry::BlockStateId)> {
    let radius = (power * 2.0) as f64;
    let min_x = (center[0] - radius).floor() as i32;
    let max_x = (center[0] + radius).ceil() as i32;
    let min_y = ((center[1] - radius).floor() as i32).max(0);
    let max_y = ((center[1] + radius).ceil() as i32).min(255);
    let min_z = (center[2] - radius).floor() as i32;
    let max_z = (center[2] + radius).ceil() as i32;
    let salt = world.seed ^ (world.world_time.wrapping_mul(0x9E37_79B9) as i64);
    let mut removed = Vec::new();
    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let pos = BlockPos::new(x, y, z);
                let dx = x as f64 + 0.5 - center[0];
                let dy = y as f64 + 0.5 - center[1];
                let dz = z as f64 + 0.5 - center[2];
                let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                if distance > radius {
                    continue;
                }
                let state = world.get_block(pos);
                if world.registry.is_air(state) {
                    continue;
                }
                let name = world.registry.block_name(state.block_id()).unwrap_or("").to_string();
                if matches!(name.as_str(), "bedrock" | "obsidian" | "end_portal_frame" | "water" | "flowing_water" | "lava" | "flowing_lava" | "fire" | "portal" | "end_portal" | "end_gateway") {
                    continue;
                }
                if world.registry.hardness(state) > 100.0 {
                    continue;
                }
                // Vanilla-like blast resistance falloff; high-hardness blocks
                // (stone/ores) still break near the center.
                let chance = 1.0 - distance / radius;
                if hash01(x, y, z, salt) > chance * 1.65 {
                    continue;
                }
                world.set_block(pos, crate::registry::BlockStateId::AIR);
                removed.push((pos, state));
            }
        }
    }

    // Entity + player damage and knockback (power*7 at the epicenter, linear
    // falloff out to 2*radius).
    let reach = radius * 2.0;
    for entity in entities.entities.iter_mut() {
        if entity.health <= 0.0 {
            continue;
        }
        let dx = entity.pos[0] - center[0];
        let dy = entity.pos[1] - center[1];
        let dz = entity.pos[2] - center[2];
        let d = (dx * dx + dy * dy + dz * dz).sqrt();
        if d < reach {
            let falloff = 1.0 - d / reach;
            entity.hurt(power * 7.0 * falloff as f32);
            entity.knockback(dx, dz, 0.6 * falloff);
        }
    }
    if !player.dead && !player.is_creative() && !player.is_spectator() {
        let dx = player.pos[0] - center[0];
        let dy = player.pos[1] - center[1];
        let dz = player.pos[2] - center[2];
        let d = (dx * dx + dy * dy + dz * dz).sqrt();
        if d < reach {
            let falloff = 1.0 - d / reach;
            player.hurt(power * 7.0 * falloff as f32);
            let len = d.max(0.01);
            player.velocity[0] += dx / len * 0.5 * falloff;
            player.velocity[1] += 0.25 * falloff;
            player.velocity[2] += dz / len * 0.5 * falloff;
        }
    }
    removed
}
