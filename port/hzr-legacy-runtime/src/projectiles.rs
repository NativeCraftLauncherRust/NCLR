//! 1.12.2-style arrows and thrown projectiles: gravity, drag, block collision
//! (arrows stick in blocks) and entity/player hit detection.

use crate::player::{Aabb, Player};
use crate::world::{BlockPos, World};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectileKind {
    Arrow,
    Snowball,
    Egg,
}

#[derive(Debug, Clone)]
pub struct Projectile {
    pub kind: ProjectileKind,
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub damage: f32,
    pub from_player: bool,
    pub age: u32,
    pub stuck: bool,
    /// Entity id that fired the projectile (from_player == false).
    pub owner_id: u32,
    /// Whether this projectile has already hurt the player.
    pub hit_player: bool,
}

impl Projectile {
    pub fn arrow(pos: [f64; 3], velocity: [f64; 3], damage: f32, from_player: bool, owner_id: u32) -> Self {
        Self { kind: ProjectileKind::Arrow, pos, velocity, damage, from_player, age: 0, stuck: false, owner_id, hit_player: false }
    }

    pub fn snowball(pos: [f64; 3], velocity: [f64; 3], from_player: bool) -> Self {
        Self { kind: ProjectileKind::Snowball, pos, velocity, damage: 0.0, from_player, age: 0, stuck: false, owner_id: 0, hit_player: false }
    }

    pub fn egg(pos: [f64; 3], velocity: [f64; 3], from_player: bool) -> Self {
        Self { kind: ProjectileKind::Egg, pos, velocity, damage: 0.0, from_player, age: 0, stuck: false, owner_id: 0, hit_player: false }
    }

    pub fn gravity(&self) -> f64 {
        match self.kind {
            ProjectileKind::Arrow => 0.05,
            ProjectileKind::Snowball | ProjectileKind::Egg => 0.03,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_entity([self.pos[0] - 0.125, self.pos[1] - 0.125, self.pos[2] - 0.125], 0.25, 0.25)
    }
}

fn block_collision(world: &mut World, pos: [f64; 3]) -> bool {
    for dy in [0.0, 0.125] {
        let block = BlockPos::new(pos[0].floor() as i32, (pos[1] + dy).floor() as i32, pos[2].floor() as i32);
        let state = world.get_block(block);
        if world.registry.collision_box(state).is_some() {
            return true;
        }
    }
    false
}

/// Result of advancing one projectile tick.
pub enum ProjectileStep {
    Alive,
    HitPlayer(f32),
    HitEntity(u32, f32, [f64; 3]),
    Gone,
}

/// Advance `projectile` one tick, mutating world/player state as needed.
pub fn tick_projectile(
    projectile: &mut Projectile,
    world: &mut World,
    player: &mut Player,
    entities: &mut crate::entities::EntityManager,
) -> ProjectileStep {
    projectile.age = projectile.age.saturating_add(1);
    if projectile.stuck {
        return if projectile.age > 1200 { ProjectileStep::Gone } else { ProjectileStep::Alive };
    }
    if projectile.age > 600 {
        return ProjectileStep::Gone;
    }
    // 1.12.2 projectile tick: drag applied before gravity.
    projectile.velocity[0] *= 0.99;
    projectile.velocity[1] *= 0.99;
    projectile.velocity[2] *= 0.99;
    projectile.velocity[1] -= projectile.gravity();

    const SUBSTEPS: usize = 4;
    for _ in 0..SUBSTEPS {
        let step = [
            projectile.velocity[0] / SUBSTEPS as f64,
            projectile.velocity[1] / SUBSTEPS as f64,
            projectile.velocity[2] / SUBSTEPS as f64,
        ];
        projectile.pos[0] += step[0];
        projectile.pos[1] += step[1];
        projectile.pos[2] += step[2];

        if block_collision(world, projectile.pos) {
            projectile.velocity = [0.0; 3];
            if projectile.kind == ProjectileKind::Arrow {
                projectile.stuck = true;
                projectile.pos[0] -= step[0];
                projectile.pos[1] -= step[1];
                projectile.pos[2] -= step[2];
                return ProjectileStep::Alive;
            }
            return ProjectileStep::Gone;
        }

        let proj_aabb = projectile.aabb();
        if projectile.from_player {
            if let Some((id, damage, pos)) = entities_projectile_hit(entities, projectile, &proj_aabb) {
                if let Some(entity) = entities.find_mut(id) {
                    entity.hurt(damage);
                    entity.hurt_time = 10;
                    let dx = entity.pos[0] - projectile.pos[0];
                    let dz = entity.pos[2] - projectile.pos[2];
                    entity.knockback(dx, dz, 0.3);
                }
                return if projectile.kind == ProjectileKind::Arrow { ProjectileStep::HitEntity(id, damage, pos) } else { ProjectileStep::Gone };
            }
        } else {
            if !projectile.hit_player && !player.dead && !player.is_creative() && !player.is_spectator()
                && proj_aabb.overlaps(&player.aabb())
            {
                let damage = projectile.damage;
                if damage > 0.0 {
                    player.hurt(damage);
                    projectile.hit_player = true;
                }
                return if projectile.kind == ProjectileKind::Arrow && damage > 0.0 {
                    ProjectileStep::HitPlayer(damage)
                } else {
                    ProjectileStep::Gone
                };
            }
            // Skeletons don't friendly-fire each other; arrows ignore other mobs.
        }
    }
    if projectile.pos[1] < -64.0 || projectile.pos[1] > 320.0 {
        return ProjectileStep::Gone;
    }
    ProjectileStep::Alive
}

fn entities_projectile_hit(
    entities: &crate::entities::EntityManager,
    projectile: &Projectile,
    proj_aabb: &Aabb,
) -> Option<(u32, f32, [f64; 3])> {
    for entity in &entities.entities {
        if entity.health <= 0.0 || entity.id == projectile.owner_id {
            continue;
        }
        if proj_aabb.overlaps(&entity.aabb()) {
            return Some((entity.id, projectile.damage.max(1.0), entity.pos));
        }
    }
    None
}
