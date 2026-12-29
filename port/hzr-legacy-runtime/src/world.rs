//! 1.12.2 chunk storage and world access.
//!
//! Chunks keep raw 16-bit combined state ids (`blockId | meta << 12`), which is
//! exactly what 1.12.2 stores in memory and in the chunk palette on disk. A
//! section is 4096 blocks; a column is 16 sections tall (y 0..255).

use crate::java_random::{position_random, JavaRandom};
use crate::registry::{BlockStateId, ItemDrop, Registry};
use crate::worldgen::LegacyChunkGenerator;
use std::collections::HashMap;

pub const CHUNK_SIZE: usize = 16;
pub const WORLD_HEIGHT: usize = 256;
pub const SECTION_COUNT: usize = WORLD_HEIGHT / 16;
pub const SECTION_VOLUME: usize = 16 * 16 * 16;
pub const LAYER_VOLUME: usize = 16 * 16;
pub const SEA_LEVEL: i32 = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }
    pub const fn chunk(self) -> ChunkPos {
        // Match Java's arithmetic right shift for negative coordinates.
        ChunkPos::new(self.x >> 4, self.z >> 4)
    }
    pub const fn local(self) -> (usize, usize, usize) {
        ((self.x & 15) as usize, self.y as usize, (self.z & 15) as usize)
    }
}

#[derive(Debug, Clone)]
pub struct ChunkSection {
    pub states: Vec<u16>,
    pub sky_light: Vec<u8>,
    pub block_light: Vec<u8>,
    pub non_air: u16,
}

impl ChunkSection {
    pub fn new() -> Self {
        Self {
            states: vec![0; SECTION_VOLUME],
            sky_light: vec![0; SECTION_VOLUME],
            block_light: vec![0; SECTION_VOLUME],
            non_air: 0,
        }
    }

    #[inline]
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    pub fn get(&self, x: usize, y: usize, z: usize) -> u16 {
        self.states[Self::index(x, y, z)]
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: u16) -> u16 {
        let index = Self::index(x, y, z);
        let old = self.states[index];
        if old == 0 && state != 0 {
            self.non_air = self.non_air.saturating_add(1);
        } else if old != 0 && state == 0 {
            self.non_air = self.non_air.saturating_sub(1);
        }
        self.states[index] = state;
        old
    }
}

impl Default for ChunkSection {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct Chunk {
    pub pos: ChunkPos,
    pub sections: Vec<ChunkSection>,
    /// 1.12.2 stores one biome byte per x/z column.
    pub biomes: Vec<u8>,
    pub heightmap: Vec<u16>,
    pub dirty: bool,
    /// True when the chunk came from disk instead of the generator.
    pub loaded_from_disk: bool,
}

impl Chunk {
    pub fn new(pos: ChunkPos) -> Self {
        Self {
            pos,
            sections: (0..SECTION_COUNT).map(|_| ChunkSection::new()).collect(),
            biomes: vec![0; LAYER_VOLUME],
            heightmap: vec![0; LAYER_VOLUME],
            dirty: true,
            loaded_from_disk: false,
        }
    }

    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        if y >= WORLD_HEIGHT {
            return BlockStateId::AIR;
        }
        BlockStateId(self.sections[y >> 4].get(x & 15, y & 15, z & 15))
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) -> BlockStateId {
        if y >= WORLD_HEIGHT {
            return BlockStateId::AIR;
        }
        let old = BlockStateId(self.sections[y >> 4].set(x & 15, y & 15, z & 15, state.raw()));
        self.dirty = true;
        old
    }

    pub fn biome_index(x: usize, z: usize) -> usize {
        (z & 15) << 4 | (x & 15)
    }

    pub fn get_biome(&self, x: usize, z: usize) -> u8 {
        self.biomes[Self::biome_index(x, z)]
    }

    pub fn set_biome(&mut self, x: usize, z: usize, biome: u8) {
        self.biomes[Self::biome_index(x, z)] = biome;
    }

    pub fn get_height(&self, x: usize, z: usize) -> u16 {
        self.heightmap[Self::biome_index(x, z)]
    }

    /// Recompute the highest non-air block at a column.
    pub fn recalculate_height(&mut self, x: usize, z: usize) -> u16 {
        let mut height = 0u16;
        for y in (0..WORLD_HEIGHT).rev() {
            if self.sections[y >> 4].get(x & 15, y & 15, z & 15) != 0 {
                height = (y + 1) as u16;
                break;
            }
        }
        self.heightmap[Self::biome_index(x, z)] = height;
        height
    }

    pub fn recalculate_all_heights(&mut self) {
        for z in 0..16 {
            for x in 0..16 {
                self.recalculate_height(x, z);
            }
        }
    }

    /// The highest block at the column that can block sky light / motion.
    pub fn surface_height(&self, x: usize, z: usize, registry: &Registry) -> i32 {
        for y in (0..WORLD_HEIGHT).rev() {
            let state = self.get(x, y, z);
            if !registry.is_air(state) && registry.light_opacity(state) > 0 {
                return y as i32 + 1;
            }
        }
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTick {
    pub pos: BlockPos,
    pub block_id: u16,
    pub delay: i64,
    pub priority: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaycastHit {
    pub pos: BlockPos,
    /// Face the ray entered: -1/+1 on the changed axis, 0 on the others.
    pub face: [i32; 3],
    pub state: BlockStateId,
    pub distance: f32,
    pub point: [f32; 3],
}

pub struct World {
    pub registry: Registry,
    pub seed: i64,
    pub dimension: i32,
    pub chunks: HashMap<ChunkPos, Chunk>,
    archived_chunks: HashMap<i32, HashMap<ChunkPos, Chunk>>,
    pub generator: LegacyChunkGenerator,
    pub world_time: i64,
    scheduled_ticks: Vec<ScheduledTick>,
    random: JavaRandom,
    tick_counter: u64,
}

impl World {
    pub fn new(registry: Registry, seed: i64, dimension: i32) -> Self {
        let generator = LegacyChunkGenerator::new(seed, &registry.chunk_settings());
        Self {
            registry,
            seed,
            dimension,
            chunks: HashMap::new(),
            archived_chunks: HashMap::new(),
            generator,
            world_time: 0,
            scheduled_ticks: Vec::new(),
            random: JavaRandom::new(seed),
            tick_counter: 0,
        }
    }

    /// Switch to another dimension while keeping the previous dimension's
    /// loaded chunks in memory so moving back restores edits made this session.
    pub fn switch_dimension(&mut self, dimension: i32) {
        if dimension == self.dimension {
            return;
        }
        let old = self.dimension;
        let old_chunks = std::mem::take(&mut self.chunks);
        if !old_chunks.is_empty() {
            self.archived_chunks.insert(old, old_chunks);
        }
        self.chunks = self.archived_chunks.remove(&dimension).unwrap_or_default();
        self.dimension = dimension;
        self.scheduled_ticks.clear();
    }

    /// Chunks of a dimension that is not currently active (kept in memory
    /// after a dimension change) for saving.
    pub fn archived_chunks(&self, dimension: i32) -> Option<&HashMap<ChunkPos, Chunk>> {
        self.archived_chunks.get(&dimension)
    }

    /// Insert a chunk loaded from disk into a non-active dimension.
    pub fn load_archived_chunk(&mut self, dimension: i32, pos: ChunkPos, mut chunk: Chunk) {
        chunk.pos = pos;
        chunk.loaded_from_disk = true;
        chunk.recalculate_all_heights();
        self.archived_chunks.entry(dimension).or_default().insert(pos, chunk);
    }

    pub fn load_region_chunk(&mut self, pos: ChunkPos, mut chunk: Chunk) {
        chunk.pos = pos;
        chunk.loaded_from_disk = true;
        chunk.recalculate_all_heights();
        self.chunks.insert(pos, chunk);
    }

    pub fn is_chunk_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }

    pub fn ensure_chunk(&mut self, pos: ChunkPos) -> &mut Chunk {
        if !self.chunks.contains_key(&pos) {
            let chunk = self.generator.generate_for_dimension(&self.registry, pos, self.dimension);
            self.chunks.insert(pos, chunk);
            self.initialize_chunk_light(pos);
        }
        self.chunks.get_mut(&pos).expect("chunk was just inserted")
    }

    fn initialize_chunk_light(&mut self, pos: ChunkPos) {
        let origin_x = pos.x << 4;
        let origin_z = pos.z << 4;
        for z in 0..16 {
            for x in 0..16 {
                self.recalculate_column_light(origin_x + x, origin_z + z);
            }
        }
    }

    pub fn get_block(&mut self, pos: BlockPos) -> BlockStateId {
        if pos.y < 0 || pos.y >= WORLD_HEIGHT as i32 {
            return BlockStateId::AIR;
        }
        let chunk = self.ensure_chunk(pos.chunk());
        chunk.get(pos.x as usize & 15, pos.y as usize, pos.z as usize & 15)
    }

    pub fn get_block_loaded(&self, pos: BlockPos) -> Option<BlockStateId> {
        if pos.y < 0 || pos.y >= WORLD_HEIGHT as i32 {
            return Some(BlockStateId::AIR);
        }
        let chunk = self.chunks.get(&pos.chunk())?;
        Some(chunk.get(pos.x as usize & 15, pos.y as usize, pos.z as usize & 15))
    }

    pub fn set_block(&mut self, pos: BlockPos, state: BlockStateId) -> BlockStateId {
        if pos.y < 0 || pos.y >= WORLD_HEIGHT as i32 {
            return BlockStateId::AIR;
        }
        let (lx, lz) = (pos.x as usize & 15, pos.z as usize & 15);
        let chunk = self.ensure_chunk(pos.chunk());
        let old = chunk.set(lx, pos.y as usize, lz, state);
        if old != state {
            chunk.recalculate_height(lx, lz);
            // Face culling and smooth lighting depend on the neighbouring
            // chunk when a block sits on a chunk border.
            let mut mark = |dx: i32, dz: i32| {
                if let Some(neighbor) = self.chunks.get_mut(&ChunkPos::new((pos.x >> 4) + dx, (pos.z >> 4) + dz)) {
                    neighbor.dirty = true;
                }
            };
            if lx == 0 { mark(-1, 0); }
            if lx == 15 { mark(1, 0); }
            if lz == 0 { mark(0, -1); }
            if lz == 15 { mark(0, 1); }
            self.recalculate_column_light(pos.x, pos.z);
            self.schedule_neighbor_updates(pos);
        }
        old
    }

    /// Sets a block during world generation without triggering updates or light.
    pub(crate) fn set_block_raw(&mut self, pos: BlockPos, state: BlockStateId) {
        if pos.y < 0 || pos.y >= WORLD_HEIGHT as i32 {
            return;
        }
        let chunk = self.ensure_chunk(pos.chunk());
        chunk.set(pos.x as usize & 15, pos.y as usize, pos.z as usize & 15, state);
    }

    pub fn get_biome_id(&mut self, x: i32, z: i32) -> u8 {
        let pos = ChunkPos::new(x >> 4, z >> 4);
        let chunk = self.ensure_chunk(pos);
        chunk.get_biome(x as usize & 15, z as usize & 15)
    }

    pub fn get_height(&mut self, x: i32, z: i32) -> i32 {
        let pos = ChunkPos::new(x >> 4, z >> 4);
        let chunk = self.ensure_chunk(pos);
        chunk.get_height(x as usize & 15, z as usize & 15) as i32
    }

    pub fn get_top_solid_y(&mut self, x: i32, z: i32) -> i32 {
        let chunk_pos = ChunkPos::new(x >> 4, z >> 4);
        self.ensure_chunk(chunk_pos);
        for y in (0..WORLD_HEIGHT as i32).rev() {
            let state = self.get_block(BlockPos::new(x, y, z));
            if self.registry.collision_box(state).is_some() {
                return y + 1;
            }
        }
        0
    }

    /// Nearest safe standing y for a 1.8-block player: two air blocks above a
    /// solid top and not inside water/lava.
    pub fn find_spawn_y(&mut self, x: i32, z: i32) -> i32 {
        let mut y = self.get_top_solid_y(x, z);
        while y > 1 && y < WORLD_HEIGHT as i32 - 2 {
            let below = self.get_block(BlockPos::new(x, y - 1, z));
            let feet = self.get_block(BlockPos::new(x, y, z));
            let head = self.get_block(BlockPos::new(x, y + 1, z));
            let solid_below = self.registry.collision_box(below).is_some();
            let free_state = |state| {
                self.registry.collision_box(state).is_none()
                    && !self.registry.block_name(state.block_id()).is_some_and(is_liquid_name)
            };
            let free = free_state(feet) && free_state(head);
            if solid_below && free {
                return y;
            }
            y -= 1;
        }
        y.max(1)
    }

    pub fn raycast(&mut self, origin: [f64; 3], direction: [f64; 3], max_distance: f64) -> Option<RaycastHit> {
        let len = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
        if len < 1e-9 {
            return None;
        }
        let dir = [direction[0] / len, direction[1] / len, direction[2] / len];
        let mut block = BlockPos::new(
            origin[0].floor() as i32,
            origin[1].floor() as i32,
            origin[2].floor() as i32,
        );
        let step = [
            if dir[0] > 0.0 { 1 } else if dir[0] < 0.0 { -1 } else { 0 },
            if dir[1] > 0.0 { 1 } else if dir[1] < 0.0 { -1 } else { 0 },
            if dir[2] > 0.0 { 1 } else if dir[2] < 0.0 { -1 } else { 0 },
        ];
        let t_delta = [
            if step[0] == 0 { f64::INFINITY } else { (1.0 / dir[0]).abs() },
            if step[1] == 0 { f64::INFINITY } else { (1.0 / dir[1]).abs() },
            if step[2] == 0 { f64::INFINITY } else { (1.0 / dir[2]).abs() },
        ];
        let frac = [
            origin[0] - origin[0].floor(),
            origin[1] - origin[1].floor(),
            origin[2] - origin[2].floor(),
        ];
        let mut t_max = [
            if step[0] > 0 { (1.0 - frac[0]) * t_delta[0] } else if step[0] < 0 { frac[0] * t_delta[0] } else { f64::INFINITY },
            if step[1] > 0 { (1.0 - frac[1]) * t_delta[1] } else if step[1] < 0 { frac[1] * t_delta[1] } else { f64::INFINITY },
            if step[2] > 0 { (1.0 - frac[2]) * t_delta[2] } else if step[2] < 0 { frac[2] * t_delta[2] } else { f64::INFINITY },
        ];
        let mut face = [0i32; 3];
        let mut t = 0.0f64;
        while t <= max_distance + 1e-6 {
            if block.y >= 0 && block.y < WORLD_HEIGHT as i32 {
                let state = self.get_block(block);
                if !self.registry.is_air(state) && !self.registry.block_name(state.block_id()).is_some_and(is_liquid_name) {
                    let shape = self.registry.collision_box(state)
                        .or_else(|| self.registry.state_def(state).and_then(|def| def.bounds));
                    if let Some(bounds) = shape {
                        let (hit, distance) = ray_box_intersection(origin, dir, block, bounds, max_distance);
                        if hit {
                            return Some(RaycastHit {
                                pos: block,
                                face,
                                state,
                                distance: distance as f32,
                                point: [
                                    (origin[0] + dir[0] * distance) as f32,
                                    (origin[1] + dir[1] * distance) as f32,
                                    (origin[2] + dir[2] * distance) as f32,
                                ],
                            });
                        }
                    }
                }
            }
            let axis = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
                0
            } else if t_max[1] <= t_max[2] {
                1
            } else {
                2
            };
            t = t_max[axis];
            if t > max_distance + 1e-6 {
                break;
            }
            match axis {
                0 => {
                    block.x += step[0];
                    t_max[0] += t_delta[0];
                    face = [-step[0], 0, 0];
                }
                1 => {
                    block.y += step[1];
                    t_max[1] += t_delta[1];
                    face = [0, -step[1], 0];
                }
                _ => {
                    block.z += step[2];
                    t_max[2] += t_delta[2];
                    face = [0, 0, -step[2]];
                }
            }
        }
        None
    }

    pub fn schedule_tick(&mut self, pos: BlockPos, block_id: u16, delay: i64, priority: i32) {
        if self.scheduled_ticks.len() >= 65_536 {
            // A runaway update chain must not grow memory without bound.
            if self.scheduled_ticks.len() >= 1_048_576 {
                return;
            }
        }
        self.scheduled_ticks.push(ScheduledTick {
            pos,
            block_id,
            delay: self.world_time + delay.max(0),
            priority,
        });
    }

    fn schedule_neighbor_updates(&mut self, pos: BlockPos) {
        let here = self.get_block_loaded(pos).unwrap_or(BlockStateId::AIR);
        // A small but genuine 1.12.2-style update loop: gravity blocks and
        // liquids schedule themselves when they lose support.
        if let Some(name) = self.registry.block_name(here.block_id()) {
            if matches!(name, "sand" | "gravel" | "anvil" | "dragon_egg") {
                self.schedule_tick(pos, here.block_id(), 2, 0);
            } else if matches!(name, "water" | "flowing_water") {
                self.schedule_tick(pos, here.block_id(), 5, 0);
            } else if matches!(name, "lava" | "flowing_lava") {
                self.schedule_tick(pos, here.block_id(), 30, 0);
            }
        }
        let above = pos.offset(0, 1, 0);
        if let Some(up) = self.get_block_loaded(above) {
            if let Some(name) = self.registry.block_name(up.block_id()) {
                if matches!(name, "sand" | "gravel" | "anvil" | "dragon_egg") {
                    self.schedule_tick(above, up.block_id(), 2, 0);
                }
            }
        }
    }

    pub fn scheduled_ticks_len(&self) -> usize {
        self.scheduled_ticks.len()
    }

    fn recalculate_column_light(&mut self, x: i32, z: i32) {
        let pos = ChunkPos::new(x >> 4, z >> 4);
        let lx = x as usize & 15;
        let lz = z as usize & 15;
        let Some(chunk) = self.chunks.get_mut(&pos) else { return; };
        // Sky light: 15 above the sky-blocking surface, then one level less
        // for each opaque block while descending.
        let mut light = 15u8;
        for y in (0..WORLD_HEIGHT).rev() {
            let state = chunk.get(lx, y, lz);
            let opacity = self.registry.light_opacity(state);
            if opacity > 0 {
                light = light.saturating_sub(opacity.max(1));
            }
            let index = ChunkSection::index(lx, y & 15, lz);
            chunk.sections[y >> 4].sky_light[index] = light;
        }
    }

    pub fn sky_light(&mut self, pos: BlockPos) -> u8 {
        if pos.y >= WORLD_HEIGHT as i32 {
            return 15;
        }
        if pos.y < 0 {
            return 0;
        }
        let chunk = self.ensure_chunk(pos.chunk());
        chunk.sections[pos.y as usize >> 4].sky_light[ChunkSection::index(
            pos.x as usize & 15,
            pos.y as usize & 15,
            pos.z as usize & 15,
        )]
    }

    pub fn block_light(&mut self, pos: BlockPos) -> u8 {
        if pos.y < 0 || pos.y >= WORLD_HEIGHT as i32 {
            return 0;
        }
        let chunk = self.ensure_chunk(pos.chunk());
        chunk.sections[pos.y as usize >> 4].block_light[ChunkSection::index(
            pos.x as usize & 15,
            pos.y as usize & 15,
            pos.z as usize & 15,
        )]
    }

    /// Run one world tick: scheduled block ticks and random block ticks for
    /// loaded chunks.
    pub fn tick(&mut self) {
        self.world_time += 1;
        self.tick_counter = self.tick_counter.wrapping_add(1);
        let now = self.world_time;
        let mut due = Vec::new();
        let mut pending = Vec::new();
        for tick in self.scheduled_ticks.drain(..) {
            if tick.delay <= now {
                due.push(tick);
            } else {
                pending.push(tick);
            }
        }
        self.scheduled_ticks = pending;
        due.sort_by_key(|tick| (tick.priority, tick.delay));
        for tick in due {
            self.run_scheduled_tick(tick);
        }

        // 1.12.2 random ticks: 3 random block positions per loaded section per
        // tick, gated by `needsRandomTick`.
        let chunk_positions: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        for chunk_pos in chunk_positions {
            for _ in 0..3 {
                let x = self.random.next_int_bound(16) as usize;
                let z = self.random.next_int_bound(16) as usize;
                let y = self.random.next_int_bound(256) as usize;
                let state = self.chunks[&chunk_pos].get(x, y, z);
                if state == BlockStateId::AIR {
                    continue;
                }
                let random_tick = self.registry.block(state.block_id()).is_some_and(|block| block.needs_random_tick);
                if random_tick {
                    let world_pos = BlockPos::new(
                        (chunk_pos.x << 4) + x as i32,
                        y as i32,
                        (chunk_pos.z << 4) + z as i32,
                    );
                    self.random_tick_block(world_pos, state);
                }
            }
        }
    }

    fn run_scheduled_tick(&mut self, tick: ScheduledTick) {
        let current = self.get_block_loaded(tick.pos);
        if current.map(|state| state.block_id()) != Some(tick.block_id) {
            return;
        }
        let Some(state) = current else { return; };
        let name = self.registry.block_name(state.block_id()).unwrap_or("").to_string();
        match name.as_str() {
            "sand" | "gravel" | "anvil" | "dragon_egg" => {
                let below_pos = tick.pos.offset(0, -1, 0);
                let below = self.get_block(below_pos);
                let can_replace = self.registry.is_air(below)
                    || matches!(
                        self.registry.block_name(below.block_id()).unwrap_or(""),
                        "water" | "flowing_water" | "lava" | "flowing_lava" | "fire"
                    );
                if can_replace && tick.pos.y > 0 {
                    self.set_block(tick.pos, BlockStateId::AIR);
                    self.set_block(below_pos, state);
                    self.schedule_tick(below_pos, state.block_id(), 2, 0);
                }
            }
            "water" | "flowing_water" => self.spread_liquid(tick.pos, state, 1, 5),
            "lava" | "flowing_lava" => self.spread_liquid(tick.pos, state, 3, 30),
            _ => {}
        }
    }

    /// Minimal 1.12.2 liquid spreading (level in metadata 0..7, falling meta 8+).
    fn spread_liquid(&mut self, pos: BlockPos, state: BlockStateId, _range: i32, delay: i64) {
        let Some(block_id) = self.registry.block_name(state.block_id()).map(|name| name.to_string()).map(|_| state.block_id()) else { return; };
        let block_name = self.registry.block_name(block_id).unwrap_or("").to_string();
        let is_water = block_name.contains("water");
        let source = state.meta() == 0;
        let level = state.meta() & 7;
        let below = pos.offset(0, -1, 0);
        let below_state = self.get_block(below);
        let below_name = self.registry.block_name(below_state.block_id()).unwrap_or("").to_string();
        let replaceable = |name: &str| {
            matches!(name, "air" | "tallgrass" | "deadbush" | "yellow_flower" | "red_flower" | "snow_layer" | "fire" | "vine")
        };
        if replaceable(&below_name) || below_name == "water" || below_name == "flowing_water" || below_name == "lava" || below_name == "flowing_lava" {
            let falling = BlockStateId::from_parts(block_id, 8);
            self.set_block(below, falling);
            self.schedule_tick(below, falling.block_id(), delay, 0);
        }
        let max_spread = if is_water { 7 } else { 3 };
        if source || level < max_spread {
            let next_meta = if source { 1 } else { level + 1 };
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let target_pos = pos.offset(dx, 0, dz);
                let target = self.get_block(target_pos);
                let target_name = self.registry.block_name(target.block_id()).unwrap_or("").to_string();
                let same_liquid = if is_water {
                    target_name == "water" || target_name == "flowing_water"
                } else {
                    target_name == "lava" || target_name == "flowing_lava"
                };
                if replaceable(&target_name) {
                    let next = BlockStateId::from_parts(block_id, next_meta);
                    self.set_block(target_pos, next);
                    self.schedule_tick(target_pos, next.block_id(), delay, 0);
                } else if same_liquid {
                    let tmeta = target.meta();
                    if tmeta != 0 && tmeta != 8 && (tmeta & 7) > next_meta {
                        let next = BlockStateId::from_parts(block_id, next_meta);
                        self.set_block(target_pos, next);
                        self.schedule_tick(target_pos, next.block_id(), delay, 0);
                    }
                }
            }
        }
    }

    fn random_tick_block(&mut self, pos: BlockPos, state: BlockStateId) {
        let Some(block_name) = self.registry.block_name(state.block_id()).map(str::to_string) else { return; };
        match block_name.as_str() {
            "grass" => {
                // Grass spreads to nearby dirt with light/sky above.
                if self.sky_light(pos.offset(0, 1, 0)) >= 4 {
                    let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z));
                    for _ in 0..4 {
                        let target = pos.offset(
                            random.next_int_bound(3) - 1,
                            random.next_int_bound(5) - 3,
                            random.next_int_bound(3) - 1,
                        );
                        let target_state = self.get_block(target);
                        let above = target.offset(0, 1, 0);
                        let above_state = self.get_block(above);
                        if self.registry.block_name(target_state.block_id()) == Some("dirt")
                            && self.sky_light(above) >= 4
                            && self.registry.light_opacity(above_state) == 0
                        {
                            self.set_block(target, state);
                        }
                    }
                }
            }
            "leaves" | "leaves2" => {
                // Decay if no log within 4 blocks.
                if !self.has_nearby_log(pos, 4) {
                    self.set_block(pos, BlockStateId::AIR);
                    let drops = self.registry.drops_with_random(
                        state.block_id(),
                        state.meta(),
                        &mut JavaRandom::new(position_random(pos.x, pos.y, pos.z)),
                    );
                    self.spawn_drops(pos, &drops);
                }
            }
            "sapling" => {
                if self.sky_light(pos.offset(0, 1, 0)) >= 8 && self.can_grow_tree(pos) {
                    let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z));
                    if random.next_int_bound(7) == 0 {
                        self.grow_oak_tree(pos, &mut random);
                    }
                }
            }
            "wheat" | "carrots" | "potatoes" | "beetroots" | "pumpkin_stem" | "melon_stem" => {
                // Crop growth: needs light >= 9; hydrated farmland grows
                // faster (1/2 vs 1/5 per random tick here).
                let max_age = if block_name == "beetroots" { 3 } else { 7 };
                let age = state.meta() & 7;
                if age < max_age && self.sky_light(pos.offset(0, 1, 0)) >= 9 {
                    let below = self.get_block(pos.offset(0, -1, 0));
                    let hydrated = self.registry.block_name(below.block_id()) == Some("farmland") && below.meta() >= 7;
                    let bound = if hydrated { 2 } else { 5 };
                    let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z));
                    if random.next_int_bound(bound) == 0 {
                        let next = BlockStateId::from_parts(state.block_id(), age + 1);
                        self.set_block(pos, next);
                    }
                }
            }
            "fire" => {
                // Fire ages every random tick and burns out at age 15. While
                // young it has a chance to spread to flammable neighbours.
                let age = state.meta();
                let mut random = JavaRandom::new(position_random(pos.x, pos.y, pos.z) ^ self.world_time);
                if age >= 15 {
                    self.set_block(pos, BlockStateId::AIR);
                } else if random.next_int_bound(3) == 0 {
                    let next_age = (age + 1).min(15);
                    self.set_block(pos, BlockStateId::from_parts(state.block_id(), next_age));
                } else if random.next_int_bound(2) == 0 {
                    for _ in 0..3 {
                        let dy = random.next_int_bound(3) - 1;
                        let dx = random.next_int_bound(5) - 2;
                        let dz = random.next_int_bound(5) - 2;
                        let target = pos.offset(dx, dy, dz);
                        let target_state = self.get_block(target);
                        if self.registry.is_air(target_state) {
                            let below = self.get_block(target.offset(0, -1, 0));
                            let below_name = self.registry.block_name(below.block_id()).unwrap_or("");
                            if is_flammable_block_name(below_name) {
                                self.set_block(target, state);
                                break;
                            }
                        } else if is_flammable_block_name(self.registry.block_name(target_state.block_id()).unwrap_or("")) {
                            // Burn the flammable block itself.
                            self.set_block(target, state);
                            break;
                        }
                    }
                }
            }
            "farmland" => {
                // Dry farmland turns back to dirt when nothing grows on top
                // and there is neither sky light nor water hydration.
                let above = self.get_block(pos.offset(0, 1, 0));
                let unlit = self.sky_light(pos.offset(0, 1, 0)) == 0;
                if self.registry.is_air(above) && state.meta() < 7 && unlit {
                    if let Some(dirt) = self.registry.block_id("dirt") {
                        self.set_block(pos, BlockStateId::from_parts(dirt, 0));
                    }
                }
            }
            _ => {}
        }
    }

    pub fn spawn_drops(&mut self, _pos: BlockPos, _drops: &[ItemDrop]) {
        // Item entities are spawned by the gameplay layer; the world tick only
        // provides deterministic block drops.
    }

    fn has_nearby_log(&mut self, pos: BlockPos, radius: i32) -> bool {
        for dy in -radius..=radius {
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    let other = self.get_block(pos.offset(dx, dy, dz));
                    if let Some(name) = self.registry.block_name(other.block_id()) {
                        if name.ends_with("_log") || name == "log" || name == "log2" {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn can_grow_tree(&mut self, pos: BlockPos) -> bool {
        let below = self.get_block(pos.offset(0, -1, 0));
        let first = self.get_block(pos.offset(0, 1, 0));
        let second = self.get_block(pos.offset(0, 2, 0));
        matches!(self.registry.block_name(below.block_id()), Some("grass") | Some("dirt") | Some("farmland"))
            && self.registry.is_air(first)
            && self.registry.is_air(second)
    }

    fn grow_oak_tree(&mut self, pos: BlockPos, random: &mut JavaRandom) {
        let Some(log_id) = self.registry.block_id("log") else { return; };
        let Some(leaves_id) = self.registry.block_id("leaves") else { return; };
        let height = 4 + random.next_int_bound(3);
        if pos.y + height + 1 >= WORLD_HEIGHT as i32 {
            return;
        }
        for dy in 0..height {
            self.set_block(pos.offset(0, dy as i32, 0), BlockStateId::from_parts(log_id, 0));
        }
        for dy in (height - 3)..=(height + 1) {
            let r: i32 = if dy == height || dy == height + 1 { 1 } else { 2 };
            let center = pos.offset(0, dy, 0);
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs() == r && dz.abs() == r && (r == 1 || random.next_int_bound(2) == 0) {
                        continue;
                    }
                    let target = center.offset(dx, 0, dz);
                    let existing = self.get_block(target);
                    if self.registry.is_air(existing) {
                        self.set_block(target, BlockStateId::from_parts(leaves_id, 0));
                    }
                }
            }
        }
    }
}

fn ray_box_intersection(
    origin: [f64; 3],
    dir: [f64; 3],
    block: BlockPos,
    bounds: [f32; 6],
    max_distance: f64,
) -> (bool, f64) {
    let min = [
        block.x as f64 + bounds[0] as f64,
        block.y as f64 + bounds[1] as f64,
        block.z as f64 + bounds[2] as f64,
    ];
    let max = [
        block.x as f64 + bounds[3] as f64,
        block.y as f64 + bounds[4] as f64,
        block.z as f64 + bounds[5] as f64,
    ];
    let mut tmin = 0.0f64;
    let mut tmax = max_distance;
    for axis in 0..3 {
        if dir[axis].abs() < 1e-9 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return (false, 0.0);
            }
        } else {
            let inv = 1.0 / dir[axis];
            let mut t1 = (min[axis] - origin[axis]) * inv;
            let mut t2 = (max[axis] - origin[axis]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return (false, 0.0);
            }
        }
    }
    (true, tmin)
}

pub fn is_flammable_block_name(name: &str) -> bool {
    matches!(name,
        "planks" | "log" | "log2" | "leaves" | "leaves2" | "wool" | "bookshelf" | "tnt"
            | "tallgrass" | "deadbush" | "yellow_flower" | "red_flower" | "vine" | "hay_block"
            | "carpet" | "wooden_slab" | "double_wooden_slab" | "fence" | "fence_gate" | "coal_block")
}

pub fn is_liquid_name(name: &str) -> bool {
    matches!(name, "water" | "flowing_water" | "lava" | "flowing_lava")
}

impl Registry {
    pub(crate) fn chunk_settings(&self) -> &crate::registry::WorldSettings {
        &self.world
    }

    pub(crate) fn name_is(&self, state: BlockStateId, name: &str) -> bool {
        self.block_name(state.block_id()) == Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_id_round_trip_in_chunk() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set(3, 70, 9, BlockStateId::from_parts(1, 1));
        assert_eq!(chunk.get(3, 70, 9), BlockStateId(4097));
        assert_eq!(chunk.recalculate_height(3, 9), 71);
    }

    #[test]
    fn negative_chunk_coordinates_floor_like_java() {
        let pos = BlockPos::new(-1, 0, -17);
        assert_eq!(pos.chunk(), ChunkPos::new(-1, -2));
        assert_eq!(pos.local(), (15, 0, 15));
    }
    #[test]
    fn fire_ages_out_and_can_spread_to_planks() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let mut world = World::new(registry, 77, 0);
        let stone = world.registry.block_id("stone").unwrap();
        let planks = world.registry.block_id("planks").unwrap();
        let fire = world.registry.block_id("fire").unwrap();
        let fire_pos = BlockPos::new(0, 101, 0);
        for dz in -3..=3 { for dx in -3..=3 {
            world.set_block(BlockPos::new(dx, 100, dz), BlockStateId::from_parts(stone, 0));
        }}
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            world.set_block(BlockPos::new(dx, 101, dz), BlockStateId::from_parts(planks, 0));
        }
        world.set_block(fire_pos, BlockStateId::from_parts(fire, 0));
        let mut spread = false;
        for tick in 0..400 {
            world.world_time = tick;
            let state = world.get_block(fire_pos);
            if state.block_id() == fire {
                world.random_tick_block(fire_pos, state);
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let neighbor = BlockPos::new(dx, 101, dz);
                let st = world.get_block(neighbor);
                if world.registry.block_name(st.block_id()) == Some("fire") { spread = true; }
            }
            if world.get_block(fire_pos) == BlockStateId::AIR { break; }
        }
        assert!(spread, "fire spreads to adjacent planks");
        let end_state = world.get_block(fire_pos);
        assert_eq!(world.registry.block_name(end_state.block_id()), Some("air"), "fire eventually burns out");
    }

}
