//! Deterministic 1.12.2-style overworld chunk generation.
//!
//! The generator uses the exported `chunk-generator-settings.json` numbers
//! (ore sizes/counts/heights, sea level, biome flags) and the exported biome
//! registry (ids, names, temperature/rainfall, base height). Terrain noise and
//! feature placement are seeded from `java.util.Random`, so a given seed always
//! produces the same world and chunks never depend on load order.
//!
//! The terrain pass here is a self-contained 1.12.2-shaped generator (bedrock,
//! stone, dirt/grass, sand/desert, oceans/rivers/beaches, snow/ice, ore veins,
//! caves and basic biome features). Later parity passes can replace individual
//! passes with oracle-checked 1.12.2 algorithms without changing the chunk
//! storage or gameplay API.

use crate::java_random::JavaRandom;
use crate::registry::{BlockStateId, Registry, WorldSettings};
use crate::structures::{self, StructureTemplate};
use crate::world::{Chunk, ChunkPos, SEA_LEVEL, WORLD_HEIGHT};

pub struct LegacyChunkGenerator {
    seed: i64,
    settings: WorldSettings,
    biome_noise: PerlinNoise,
    height_noise: PerlinNoise,
    detail_noise: PerlinNoise,
    cave_noise: PerlinNoise,
    temperature_noise: PerlinNoise,
    rainfall_noise: PerlinNoise,
}

impl LegacyChunkGenerator {
    pub fn new(seed: i64, settings: &WorldSettings) -> Self {
        Self {
            seed,
            settings: settings.clone(),
            biome_noise: PerlinNoise::new(seed.wrapping_mul(3) ^ 0x1234_5678),
            height_noise: PerlinNoise::new(seed.wrapping_mul(5) ^ 0x0BAD_5EED),
            detail_noise: PerlinNoise::new(seed.wrapping_mul(7) ^ 0x1357_9BDF),
            cave_noise: PerlinNoise::new(seed.wrapping_mul(11) ^ 0x2468_ACE0),
            temperature_noise: PerlinNoise::new(seed.wrapping_mul(13) ^ 0x55AA_55AA),
            rainfall_noise: PerlinNoise::new(seed.wrapping_mul(17) ^ 0x0F0F_F0F0),
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn generate(&self, registry: &Registry, pos: ChunkPos) -> Chunk {
        let mut chunk = Chunk::new(pos);
        let origin_x = pos.x << 4;
        let origin_z = pos.z << 4;
        let sea_level = self.settings.number("seaLevel").map(|v| v as i32).unwrap_or(SEA_LEVEL);

        // 1. Biome columns.
        let mut heights = [[0i32; 16]; 16];
        let mut biomes = [[0u8; 16]; 16];
        for z in 0..16 {
            for x in 0..16 {
                let world_x = origin_x + x as i32;
                let world_z = origin_z + z as i32;
                let biome = self.pick_biome(registry, world_x, world_z);
                biomes[z][x] = biome.id;
                chunk.set_biome(x, z, biome.id);
                let height = self.terrain_height(world_x, world_z, biome, sea_level);
                heights[z][x] = height;
            }
        }

        // 2. Base terrain columns.
        let bedrock = registry.block_id("bedrock").unwrap_or(7);
        let stone = registry.block_id("stone").unwrap_or(1);
        let dirt = registry.block_id("dirt").unwrap_or(3);
        let grass = registry.block_id("grass").unwrap_or(2);
        let sand = registry.block_id("sand").unwrap_or(12);
        let sandstone = registry.block_id("sandstone").unwrap_or(24);
        let gravel = registry.block_id("gravel").unwrap_or(13);
        let clay = registry.block_id("clay").unwrap_or(82);
        let water = registry.block_id("water").unwrap_or(9);
        let ice = registry.block_id("ice").unwrap_or(79);
        let snow = registry.block_id("snow_layer").unwrap_or(78);

        for z in 0..16 {
            for x in 0..16 {
                let biome = registry.biome(biomes[z][x]).cloned().unwrap_or_else(|| registry.biomes[0].clone());
                let height = heights[z][x];
                let biome_name = biome.name.as_str();
                let cold = biome.temperature < 0.15;
                let desert = biome_name.contains("Desert") || biome_name == "Beach" || biome_name == "Stone Beach";
                let ocean = matches!(
                    biome_name,
                    "Ocean" | "Deep Ocean" | "FrozenOcean" | "River" | "FrozenRiver"
                );
                let beach = matches!(biome_name, "Beach" | "Stone Beach" | "Cold Beach");
                let is_mesa = biome_name.starts_with("Mesa");

                for y in 0..WORLD_HEIGHT as i32 {
                    let state = if y == 0 {
                        Some(BlockStateId::from_parts(bedrock, 0))
                    } else if y <= 4 && (y <= 2 || (x as i32 * 31 + z as i32 * 17 + y * 7) % (y + 1) == 0) {
                        Some(BlockStateId::from_parts(bedrock, 0))
                    } else if y <= height - 5 {
                        // Stone body; shallow dirt pockets for variety.
                        if y > 4 && y < 40 && (((x as i32) + (z as i32) + y) % 29 == 0) {
                            Some(BlockStateId::from_parts(gravel, 0))
                        } else {
                            Some(BlockStateId::from_parts(stone, 0))
                        }
                    } else if y <= height {
                        if y == height && !ocean {
                            if desert || beach {
                                Some(BlockStateId::from_parts(sand, 0))
                            } else if is_mesa {
                                Some(BlockStateId::from_parts(sand, 0))
                            } else if height <= sea_level + 1 {
                                Some(BlockStateId::from_parts(sand, 0))
                            } else {
                                Some(BlockStateId::from_parts(grass, 0))
                            }
                        } else if desert || beach || is_mesa {
                            if height - y >= 3 && desert && !beach {
                                Some(BlockStateId::from_parts(sandstone, 0))
                            } else {
                                Some(BlockStateId::from_parts(sand, 0))
                            }
                        } else if ocean && y + 1 >= height {
                            if gravel > 0 && (x + z) % 5 == 0 {
                                Some(BlockStateId::from_parts(clay, 0))
                            } else {
                                Some(BlockStateId::from_parts(sand, 0))
                            }
                        } else {
                            Some(BlockStateId::from_parts(dirt, 0))
                        }
                    } else if y <= sea_level {
                        if ocean || height < sea_level {
                            if cold && y == sea_level && biome_name == "FrozenOcean" {
                                Some(BlockStateId::from_parts(ice, 0))
                            } else {
                                Some(BlockStateId::from_parts(water, 7))
                            }
                        } else {
                            None
                        }
                    } else if y == height + 1 && cold && !ocean && !desert && height > sea_level && height + 1 < WORLD_HEIGHT as i32 {
                        Some(BlockStateId::from_parts(snow, 0))
                    } else {
                        None
                    };
                    if let Some(state) = state {
                        chunk.set(x, y as usize, z, state);
                    }
                }
            }
        }

        // 3. Cave carving: 3D fbm threshold; keeps bedrock intact and avoids
        // carving under oceans where it would drain water.
        let use_caves = self.settings.fields.get("useCaves").map_or(true, |value| value.as_bool().unwrap_or(true));
        if use_caves {
            for z in 0..16 {
                for x in 0..16 {
                    let height = heights[z][x];
                    let top = height.min(sea_level - 2);
                    if top <= 6 {
                        continue;
                    }
                    let wx = (origin_x + x as i32) as f64;
                    let wz = (origin_z + z as i32) as f64;
                    for y in 5..top {
                        let n = self.cave_noise.fbm3(wx * 0.05, y as f64 * 0.08, wz * 0.05, 3);
                        let worm = self.cave_noise.fbm3(wx * 0.025 + 100.0, y as f64 * 0.05, wz * 0.025 - 50.0, 2);
                        if n > 0.48 || (worm > 0.55 && n > 0.25) {
                            chunk.set(x, y as usize, z, BlockStateId::AIR);
                        }
                    }
                }
            }
        }

        // 4. Ore veins and pockets from exported settings.
        self.generate_ores(registry, &mut chunk, pos, stone, dirt, gravel);

        // 5. Surface features: trees, cacti, grass/flowers, sugar cane, lakes?
        self.generate_features(registry, &mut chunk, pos, &heights, &biomes, sea_level);

        // 6. Exported structure templates (igloos on cold biomes, fossils
        // underground in deserts/swamps). Stamping is clipped to this chunk so
        // chunk generation stays order independent.
        self.generate_structures(registry, &mut chunk, pos, sea_level);
        self.stamp_end_portal_room(registry, &mut chunk, pos);
        self.stamp_village(registry, &mut chunk, pos);
        self.stamp_desert_temple(registry, &mut chunk, pos);
        self.stamp_witch_hut(registry, &mut chunk, pos);

        // 7. Recompute heightmap and keep water columns consistent.
        chunk.recalculate_all_heights();
        chunk
    }

    fn generate_structures(
        &self,
        registry: &Registry,
        chunk: &mut Chunk,
        pos: ChunkPos,
        sea_level: i32,
    ) {
        if registry.structures.is_empty() {
            return;
        }
        // Igloo: one deterministic candidate per 24x24 chunk cell; only on
        // cold biomes (Ice Plains/Cold Taiga families, matching 1.12.2 igloo
        // biome selection).
        const CELL: i32 = 24;
        let cell_x = pos.x.div_euclid(CELL);
        let cell_z = pos.z.div_euclid(CELL);
        let cold = ["Ice Plains", "Ice Mountains", "Cold Taiga", "Cold Taiga Hills",
            "Ice Plains Spikes", "Cold Beach", "Ice Plains M"];
        if let (Some(bottom), Some(middle), Some(top)) = (
            structures::find_template(&registry.structures, "igloo/igloo_bottom.nbt"),
            structures::find_template(&registry.structures, "igloo/igloo_middle.nbt"),
            structures::find_template(&registry.structures, "igloo/igloo_top.nbt"),
        ) {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let cx = cell_x + dx;
                    let cz = cell_z + dz;
                    let mut rng = JavaRandom::new(self.structure_seed(cx, cz, 0x19_6010));
                    if rng.next_float() > 0.35 {
                        continue;
                    }
                    let span = CELL * 16;
                    let ox = cx * span + rng.next_int_bound(span - 16);
                    let oz = cz * span + rng.next_int_bound(span - 16);
                    let biome = self.pick_biome(registry, ox + 3, oz + 4);
                    if !cold.contains(&biome.name.as_str()) {
                        continue;
                    }
                    let surface = self.terrain_height(ox, oz, biome, sea_level);
                    // Template y=0 is the snow floor slab, so it sits one block
                    // above the terrain height (with the basement below ground).
                    let top_y = surface + 1;
                    if top_y < 12 || top_y > WORLD_HEIGHT as i32 - 12 {
                        continue;
                    }
                    let top_origin = (ox, top_y, oz);
                    let middle_origin = (ox + 2, top_y - 3, oz + 2);
                    let bottom_origin = (ox, top_y - 9, oz);
                    if Self::template_overlaps(top, top_origin, pos) {
                        Self::stamp_template(chunk, top, top_origin, 0, registry);
                    }
                    if Self::template_overlaps(middle, middle_origin, pos) {
                        Self::stamp_template(chunk, middle, middle_origin, 0, registry);
                    }
                    if Self::template_overlaps(bottom, bottom_origin, pos) {
                        Self::stamp_template(chunk, bottom, bottom_origin, 0, registry);
                    }
                }
            }
        }

        // Fossils: 1/64 per chunk in Desert/Swampland families, buried at
        // y 15..45 with a random 90-degree rotation. Neighbouring chunk
        // candidates are evaluated too so pieces crossing a chunk border are
        // not clipped away.
        let allowed = ["Desert", "DesertHills", "Swampland", "Swampland M", "Desert M"];
        for dz in -1..=1 {
            for dx in -1..=1 {
                let ccx = pos.x + dx;
                let ccz = pos.z + dz;
                let mut rng = JavaRandom::new(self.structure_seed(ccx, ccz, 0x0F_0551));
                if rng.next_float() >= 1.0 / 64.0 {
                    continue;
                }
                let center_x = ccx * 16 + 8;
                let center_z = ccz * 16 + 8;
                let biome = self.pick_biome(registry, center_x, center_z);
                if !allowed.contains(&biome.name.as_str()) {
                    continue;
                }
                let rot = rng.next_int_bound(4) as u8;
                let y = 15 + rng.next_int_bound(30);
                let ox = ccx * 16 + rng.next_int_bound(8) - 2;
                let oz = ccz * 16 + rng.next_int_bound(8) - 2;
                let candidates: Vec<&StructureTemplate> = registry.structures.iter()
                    .filter(|t| t.path.starts_with("fossils/"))
                    .filter(|t| !t.path.ends_with("_coal.nbt"))
                    .filter(|t| !t.path.contains("skull") || t.path.ends_with("skull_01.nbt") || t.path.ends_with("skull_04.nbt"))
                    .collect();
                if candidates.is_empty() {
                    continue;
                }
                let index = rng.next_int_bound(candidates.len() as i32) as usize;
                let template = candidates[index];
                let origin = (ox, y, oz);
                if Self::template_overlaps(template, origin, pos) {
                    Self::stamp_template(chunk, template, origin, rot, registry);
                }
            }
        }
    }

    fn structure_seed(&self, cx: i32, cz: i32, salt: i64) -> i64 {
        let mut value = self.seed as u64;
        value ^= (cx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        value ^= (cz as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value ^= salt as u64;
        value ^= value >> 29;
        value.wrapping_mul(0x94D0_49BB_1331_11EB) as i64
    }

    fn template_overlaps(template: &StructureTemplate, origin: (i32, i32, i32), pos: ChunkPos) -> bool {
        let [sx, sy, sz] = template.size;
        if sy <= 0 || sx <= 0 || sz <= 0 {
            return false;
        }
        let chunk_x = pos.x * 16;
        let chunk_z = pos.z * 16;
        let max_x = origin.0 + sx.max(sz);
        let max_z = origin.2 + sx.max(sz);
        origin.0 < chunk_x + 16 && max_x > chunk_x
            && origin.2 < chunk_z + 16 && max_z > chunk_z
            && origin.1 < WORLD_HEIGHT as i32 && origin.1 + sy > 0
    }

    fn stamp_template(
        chunk: &mut Chunk,
        template: &StructureTemplate,
        origin: (i32, i32, i32),
        rotation: u8,
        registry: &Registry,
    ) {
        let [sx, _, sz] = template.size;
        let states: Vec<Option<crate::registry::BlockStateId>> = template
            .palette
            .iter()
            .map(|entry| {
                let name = structures::block_name(entry);
                if name == "structure_block" || name == "air" {
                    return Some(BlockStateId::AIR);
                }
                registry.state_for_template_palette(entry)
            })
            .collect();
        let chunk_x = chunk.pos.x * 16;
        let chunk_z = chunk.pos.z * 16;
        for block in &template.blocks {
            let (lx, ly, lz, palette_index) = (block[0], block[1], block[2], block[3]);
            let Some(Some(state)) = states.get(palette_index.max(0) as usize) else { continue; };
            let (rx, rz) = match rotation & 3 {
                0 => (lx, lz),
                1 => (sz - 1 - lz, lx),
                2 => (sx - 1 - lx, sz - 1 - lz),
                _ => (lz, sx - 1 - lx),
            };
            let wx = origin.0 + rx;
            let wy = origin.1 + ly;
            let wz = origin.2 + rz;
            if wx < chunk_x || wx >= chunk_x + 16 || wz < chunk_z || wz >= chunk_z + 16 {
                continue;
            }
            if wy < 0 || wy >= WORLD_HEIGHT as i32 {
                continue;
            }
            chunk.set((wx - chunk_x) as usize, wy as usize, (wz - chunk_z) as usize, *state);
        }
    }

    fn pick_biome<'a>(&self, registry: &'a Registry, x: i32, z: i32) -> &'a crate::registry::BiomeDef {
        // The small Perlin implementation produces normalized amplitudes
        // around ±0.3; scale them into the ±1 range the biome thresholds
        // below expect so the world isn't almost entirely Plains.
        let continental = self.biome_noise.fbm(x as f64 * 0.0025, z as f64 * 0.0025, 3) * 3.4;
        let temp = self.temperature_noise.fbm(x as f64 * 0.0015, z as f64 * 0.0015, 2) * 4.0;
        let rain = self.rainfall_noise.fbm(x as f64 * 0.0012, z as f64 * 0.0012, 2) * 4.0;
        let detail = self.detail_noise.fbm(x as f64 * 0.02, z as f64 * 0.02, 2) * 4.0;
        let name = if continental < -0.35 {
            if temp < -0.45 { "FrozenOcean" } else if continental < -0.5 { "Deep Ocean" } else { "Ocean" }
        } else if continental > 0.52 {
            if temp < -0.35 { "Ice Mountains" } else if temp > 0.35 && rain < -0.1 { "DesertHills" } else if rain > 0.25 { "ForestHills" } else { "Extreme Hills" }
        } else if temp < -0.48 {
            if rain > 0.2 { "Cold Taiga" } else { "Ice Plains" }
        } else if temp > 0.42 && rain < -0.12 {
            if detail > 0.15 { "Savanna Plateau" } else { "Desert" }
        } else if rain > 0.38 {
            if temp > 0.25 { "Jungle" } else if detail > 0.2 { "Roofed Forest" } else { "Swampland" }
        } else if rain > 0.15 {
            if temp < 0.0 { "Taiga" } else if detail > 0.25 { "Birch Forest" } else { "Forest" }
        } else if detail > 0.35 {
            "Extreme Hills Edge"
        } else {
            "Plains"
        };
        registry.biome_by_name(name)
            .or_else(|| registry.biome_by_name("Plains"))
            .unwrap_or(&registry.biomes[0])
    }

    fn terrain_height(&self, x: i32, z: i32, biome: &crate::registry::BiomeDef, _sea_level: i32) -> i32 {
        let base = self.height_noise.fbm(x as f64 * 0.004, z as f64 * 0.004, 4);
        let detail = self.height_noise.fbm(x as f64 * 0.02, z as f64 * 0.02, 3);
        let mountain = self.detail_noise.fbm(x as f64 * 0.0018 + 31.0, z as f64 * 0.0018 - 17.0, 2).max(0.0);
        let mut h = 64.0 + base * 22.0 + detail * 4.0;
        h += biome.base_height as f64 * 10.0 + biome.height_variation as f64 * 8.0;
        if biome.name.contains("Ocean") {
            h = h.min(54.0) - 4.0;
        } else if biome.name == "River" || biome.name == "FrozenRiver" {
            h = h.min(59.0);
        } else if biome.name.contains("Extreme Hills") || biome.name == "Ice Mountains" || biome.name.contains("Hills") {
            h += mountain * 28.0;
        } else if biome.name.contains("Mesa") || biome.name.contains("Savanna") {
            h += 4.0 + detail * 3.0;
        }
        (h.round() as i32).clamp(8, 180)
    }

    fn generate_ores(
        &self,
        registry: &Registry,
        chunk: &mut Chunk,
        pos: ChunkPos,
        stone: u16,
        dirt: u16,
        gravel: u16,
    ) {
        let mut random = JavaRandom::new(
            self.seed
                .wrapping_add(pos.x as i64 * 341_873_128_712)
                .wrapping_add(pos.z as i64 * 132_897_987_541),
        );
        let ores: [(&str, u16, u8); 10] = [
            ("dirt", dirt, 0),
            ("gravel", gravel, 0),
            ("granite", stone, 1),
            ("diorite", stone, 3),
            ("andesite", stone, 5),
            ("coal", registry.block_id("coal_ore").unwrap_or(16), 0),
            ("iron", registry.block_id("iron_ore").unwrap_or(15), 0),
            ("gold", registry.block_id("gold_ore").unwrap_or(14), 0),
            ("redstone", registry.block_id("redstone_ore").unwrap_or(73), 0),
            ("diamond", registry.block_id("diamond_ore").unwrap_or(56), 0),
        ];
        for (key, block_id, meta) in ores {
            let count = self.settings.number(&format!("{key}Count")).unwrap_or(0.0) as i32;
            let size = self.settings.number(&format!("{key}Size")).unwrap_or(0.0) as i32;
            let min_y = self.settings.number(&format!("{key}MinHeight")).unwrap_or(0.0) as i32;
            let max_y = self.settings.number(&format!("{key}MaxHeight")).unwrap_or(0.0) as i32;
            for _ in 0..count {
                if count <= 0 || size <= 0 || max_y <= min_y {
                    continue;
                }
                let mut vx = random.next_int_bound(16);
                let mut vz = random.next_int_bound(16);
                let mut vy = random.next_int_bound(max_y - min_y) + min_y;
                let state = BlockStateId::from_parts(block_id, meta);
                for _ in 0..size {
                    if (0..16).contains(&vx) && (0..16).contains(&vz) && (1..WORLD_HEIGHT as i32 - 1).contains(&vy) {
                        let target = chunk.get(vx as usize, vy as usize, vz as usize);
                        let name = registry.block_name(target.block_id()).unwrap_or("");
                        if name == "stone" {
                            chunk.set(vx as usize, vy as usize, vz as usize, state);
                        }
                    }
                    // Vanilla-like vein walk: one axis step plus small jitter.
                    vx += random.next_int_bound(2) - random.next_int_bound(2);
                    vy += random.next_int_bound(2) - random.next_int_bound(2);
                    vz += random.next_int_bound(2) - random.next_int_bound(2);
                }
            }
        }
        // Lapis has a centered height distribution and metadata 0..15.
        let count = self.settings.number("lapisCount").unwrap_or(1.0) as i32;
        let size = self.settings.number("lapisSize").unwrap_or(7.0) as i32;
        let center = self.settings.number("lapisCenterHeight").unwrap_or(16.0) as i32;
        let spread = self.settings.number("lapisSpread").unwrap_or(16.0) as i32;
        let lapis = registry.block_id("lapis_ore").unwrap_or(21);
        for _ in 0..count {
            let cy = center + random.next_int_bound(spread * 2 + 1) - spread;
            let cx = random.next_int_bound(16);
            let cz = random.next_int_bound(16);
            let mut vx = cx;
            let mut vy = cy.clamp(1, WORLD_HEIGHT as i32 - 2);
            let mut vz = cz;
            let mut vein_random = JavaRandom::new(random.next_long());
            for _ in 0..size {
                if (0..16).contains(&vx) && (0..16).contains(&vz) && (1..WORLD_HEIGHT as i32 - 1).contains(&vy) {
                    let target = chunk.get(vx as usize, vy as usize, vz as usize);
                    if registry.block_name(target.block_id()) == Some("stone") {
                        let meta = vein_random.next_int_bound(16) as u8;
                        chunk.set(vx as usize, vy as usize, vz as usize, BlockStateId::from_parts(lapis, meta));
                    }
                }
                vx += random.next_int_bound(2) - random.next_int_bound(2);
                vy += random.next_int_bound(2) - random.next_int_bound(2);
                vz += random.next_int_bound(2) - random.next_int_bound(2);
            }
        }
    }

    fn generate_features(
        &self,
        registry: &Registry,
        chunk: &mut Chunk,
        pos: ChunkPos,
        heights: &[[i32; 16]; 16],
        biomes: &[[u8; 16]; 16],
        sea_level: i32,
    ) {
        let mut random = JavaRandom::new(
            self.seed
                .wrapping_add(pos.x as i64 * 1_234_567)
                .wrapping_add(pos.z as i64 * 7_654_321),
        );
        let grass = registry.block_id("grass").unwrap_or(2);
        let dirt = registry.block_id("dirt").unwrap_or(3);
        let sand = registry.block_id("sand").unwrap_or(12);
        let water = registry.block_id("water").unwrap_or(9);

        // Small water ponds on land basins.
        let lake_chance = self.settings.number("waterLakeChance").unwrap_or(4.0) as i32;
        if lake_chance > 0 && random.next_int_bound(lake_chance.max(1)) == 0 {
            let lx = 5 + random.next_int_bound(6);
            let lz = 5 + random.next_int_bound(6);
            let ly = heights[lz as usize][lx as usize];
            if ly > sea_level + 2 && ly < 110 {
                let radius = 2 + random.next_int_bound(2);
                for dz in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx * dx + dz * dz > radius * radius {
                            continue;
                        }
                        let x = lx as i32 + dx;
                        let z = lz as i32 + dz;
                        if !(0..16).contains(&x) || !(0..16).contains(&z) {
                            continue;
                        }
                        for y in (ly - 3)..=ly {
                            if y <= ly && (x - lx as i32).abs() <= radius {
                                chunk.set(x as usize, y as usize, z as usize, BlockStateId::from_parts(water, 7));
                            }
                        }
                    }
                }
            }
        }

        // Biome features.
        for z in 2..14 {
            for x in 2..14 {
                let biome_id = biomes[z][x];
                let Some(biome) = registry.biome(biome_id) else { continue; };
                let name = biome.name.as_str();
                let h = heights[z][x];
                if h <= sea_level || h >= 145 {
                    continue;
                }
                let top = chunk.get(x, h as usize, z);
                let is_grass = top.block_id() == grass;
                let is_sand = top.block_id() == sand;
                // Trees on grass, with biome-dependent density.
                let tree_chance = match name {
                    "Forest" | "Birch Forest" | "Roofed Forest" | "Jungle" => 14,
                    "Swampland" => 22,
                    "Taiga" | "Cold Taiga" | "Mega Taiga" | "Mega Spruce Taiga" => 18,
                    "Plains" | "Sunflower Plains" | "Savanna" => 60,
                    "JungleEdge" => 26,
                    "Flower Forest" => 8,
                    _ => 0,
                };
                if is_grass && tree_chance > 0 && random.next_int_bound(tree_chance) == 0 {
                    let (trunk, leaves, trunk_meta, leaves_meta, height) = match name {
                        "Birch Forest" | "Flower Forest" => ("birch_log", "leaves", 2u8, 2u8, 5 + random.next_int_bound(3)),
                        "Taiga" | "Cold Taiga" | "Mega Taiga" | "Mega Spruce Taiga" => ("spruce_log", "leaves", 1u8, 1u8, 6 + random.next_int_bound(4)),
                        "Savanna" => ("log2", "leaves2", 0u8, 0u8, 5 + random.next_int_bound(2)),
                        "Jungle" => ("log", "leaves", 3u8, 3u8, 7 + random.next_int_bound(4)),
                        _ => ("log", "leaves", 0u8, 0u8, 4 + random.next_int_bound(3)),
                    };
                    if let (Some(log_id), Some(leaves_id)) = (registry.block_id(trunk), registry.block_id(leaves)) {
                        let top_y = h + height;
                        if top_y + 1 < WORLD_HEIGHT as i32 {
                            for dy in 0..height {
                                chunk.set(x, (h + dy) as usize, z, BlockStateId::from_parts(log_id, trunk_meta));
                            }
                            for dy in (height - 3)..=(height + 1) {
                                let yy = h + dy;
                                if yy <= h + 1 || yy >= WORLD_HEIGHT as i32 {
                                    continue;
                                }
                                let r = if dy >= height { 1 } else { 2 };
                                for dz in -r..=r {
                                    for dx in -r..=r {
                                        let tx = x as i32 + dx;
                                        let tz = z as i32 + dz;
                                        if !(0..16).contains(&tx) || !(0..16).contains(&tz) {
                                            continue;
                                        }
                                        if dx.abs() == r && dz.abs() == r && (r == 1 || random.next_int_bound(2) == 0) {
                                            continue;
                                        }
                                        if chunk.get(tx as usize, yy as usize, tz as usize) == BlockStateId::AIR {
                                            chunk.set(tx as usize, yy as usize, tz as usize, BlockStateId::from_parts(leaves_id, leaves_meta));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Desert features: cactus and dead bushes.
                if is_sand && name.contains("Desert") {
                    if random.next_int_bound(18) == 0 {
                        let cactus = registry.block_id("cactus").unwrap_or(81);
                        let height = 1 + random.next_int_bound(3);
                        for dy in 0..height {
                            if h + dy < WORLD_HEIGHT as i32 {
                                chunk.set(x, (h + dy) as usize, z, BlockStateId::from_parts(cactus, 0));
                            }
                        }
                    } else if random.next_int_bound(30) == 0 {
                        if let Some(deadbush) = registry.block_id("deadbush") {
                            chunk.set(x, (h + 1) as usize, z, BlockStateId::from_parts(deadbush, 0));
                        }
                    }
                }

                // Tall grass and flowers on grass.
                if is_grass {
                    let grass_chance = match name {
                        "Plains" | "Sunflower Plains" | "Meadow" => 8,
                        "Flower Forest" => 3,
                        "Forest" | "Birch Forest" => 12,
                        _ => 24,
                    };
                    if random.next_int_bound(grass_chance.max(1)) == 0 {
                        if let Some(tallgrass) = registry.block_id("tallgrass") {
                            chunk.set(x, (h + 1) as usize, z, BlockStateId::from_parts(tallgrass, 1));
                        }
                    } else if matches!(name, "Plains" | "Sunflower Plains" | "Flower Forest") && random.next_int_bound(24) == 0 {
                        let flower = if random.next_int_bound(2) == 0 {
                            registry.block_id("yellow_flower").unwrap_or(37)
                        } else {
                            registry.block_id("red_flower").unwrap_or(38)
                        };
                        chunk.set(x, (h + 1) as usize, z, BlockStateId::from_parts(flower, 0));
                    }
                }

                // Sugar cane near water edges.
                if (is_grass || is_sand) && h <= sea_level + 1 && random.next_int_bound(6) == 0 {
                    let near_water = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| {
                        let tx = x as i32 + dx;
                        let tz = z as i32 + dz;
                        (0..16).contains(&tx)
                            && (0..16).contains(&tz)
                            && chunk.get(tx as usize, h as usize, tz as usize).block_id() == water
                    });
                    if near_water {
                        if let Some(reeds) = registry.block_id("reeds") {
                            let height = 1 + random.next_int_bound(3);
                            for dy in 1..=height {
                                chunk.set(x, (h + dy) as usize, z, BlockStateId::from_parts(reeds, 0));
                            }
                        }
                    }
                }
            }
        }
        let _ = (grass, dirt);
    }

    /// Generate a Nether chunk (`dimension = -1`): bedrock floor/roof,
    /// netherrack terrain, lava sea up to y=31, caves, soul sand, quartz and
    /// glowstone clusters.
    pub fn generate_nether(&self, registry: &Registry, pos: ChunkPos) -> Chunk {
        let mut chunk = Chunk::new(pos);
        let origin_x = pos.x << 4;
        let origin_z = pos.z << 4;
        let bedrock = registry.block_id("bedrock").unwrap_or(7);
        let netherrack = registry.block_id("netherrack").unwrap_or(87);
        let soul_sand = registry.block_id("soul_sand").unwrap_or(88);
        let gravel = registry.block_id("gravel").unwrap_or(13);
        let lava = registry.block_id("lava").unwrap_or(11);
        let quartz = registry.block_id("quartz_ore").unwrap_or(153);
        let glowstone = registry.block_id("glowstone").unwrap_or(89);
        let air = BlockStateId::AIR;
        for z in 0..16 {
            for x in 0..16 {
                let wx = (origin_x + x as i32) as f64;
                let wz = (origin_z + z as i32) as f64;
                let surface = (64.0 + self.detail_noise.fbm(wx * 0.018, wz * 0.018, 4) * 42.0).clamp(24.0, 108.0) as i32;
                for y in 0..WORLD_HEIGHT as i32 {
                    let state = if y == 0 || y == 127 {
                        BlockStateId::from_parts(bedrock, 0)
                    } else if y >= 122 {
                        // Basalt-like roof layers are netherrack in 1.12.2.
                        BlockStateId::from_parts(netherrack, 0)
                    } else if y > surface {
                        if y <= 31 {
                            BlockStateId::from_parts(lava, 0)
                        } else {
                            air
                        }
                    } else {
                        // Caves carved from 3D noise.
                        let cave = self.cave_noise.fbm3(wx * 0.04, y as f64 * 0.06, wz * 0.04, 3);
                        if cave > 0.42 && y > 4 && y < surface - 1 {
                            air
                        } else if y == surface && y > 33 && self.temperature_noise.noise2(wx * 0.06, wz * 0.06) > 0.32 {
                            BlockStateId::from_parts(soul_sand, 0)
                        } else if self.rainfall_noise.noise2(wx * 0.07, wz * 0.07) > 0.42 && y > surface - 4 {
                            BlockStateId::from_parts(gravel, 0)
                        } else if self.cave_noise.noise3(wx * 0.11, y as f64 * 0.11, wz * 0.11) > 0.52 && y < surface - 2 {
                            BlockStateId::from_parts(quartz, 0)
                        } else if y >= 88 && y <= 118 && self.detail_noise.noise3(wx * 0.09, y as f64 * 0.09, wz * 0.09) > 0.58 {
                            BlockStateId::from_parts(glowstone, 0)
                        } else {
                            BlockStateId::from_parts(netherrack, 0)
                        }
                    };
                    chunk.set(x, y as usize, z, state);
                }
                chunk.set_biome(x, z, 0);
            }
        }
        self.stamp_nether_fortress(registry, &mut chunk, pos);
        chunk.recalculate_all_heights();
        chunk
    }

    /// Deterministically stamp pieces of a procedural Nether fortress: a long
    /// nether-brick bridge along X with parapets and support pillars, two
    /// crossing bridges, two walled keeps with windows/roofs and nether wart
    /// farms, and chests in the keeps. Region (0,0) always contains one;
    /// other 8x8-chunk regions have a 35% chance.
    fn stamp_nether_fortress(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let nether_brick = registry.block_id("nether_brick").unwrap_or(112);
        let fence = registry.block_id("nether_brick_fence").unwrap_or(113);
        let soul_sand = registry.block_id("soul_sand").unwrap_or(88);
        let wart = registry.block_id("nether_wart").unwrap_or(115);
        let chest = registry.block_id("chest").unwrap_or(54);
        let brick = registry.state_for(nether_brick, 0);
        let fence_state = registry.state_for(fence, 0);
        let soul = registry.state_for(soul_sand, 0);
        let chest_state = registry.state_for(chest, 2);
        const CELL: i32 = 8;
        const DECK_Y: i32 = 70;
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        let cell_x = pos.x.div_euclid(CELL);
        let cell_z = pos.z.div_euclid(CELL);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let cx = cell_x + dx;
                let cz = cell_z + dz;
                let mut rng = JavaRandom::new(self.structure_seed(cx, cz, 0x464F_5254));
                let guaranteed = cx == 0 && cz == 0;
                if !guaranteed && rng.next_float() >= 0.35 {
                    continue;
                }
                let base_x = if guaranteed { 32 } else { cx * CELL * 16 + 24 + rng.next_int_bound(48) };
                let base_z = if guaranteed { 32 } else { cz * CELL * 16 + 24 + rng.next_int_bound(48) };
                let mut set = |wx: i32, wy: i32, wz: i32, state: BlockStateId| {
                    if wy < 1 || wy > 126 { return; }
                    if wx >= origin_x && wx < origin_x + 16 && wz >= origin_z && wz < origin_z + 16 {
                        chunk.set((wx - origin_x) as usize, wy as usize, (wz - origin_z) as usize, state);
                    }
                };
                let terrain_at = |wx: i32, wz: i32| -> i32 {
                    (64.0 + self.detail_noise.fbm(wx as f64 * 0.018, wz as f64 * 0.018, 4) * 42.0).clamp(24.0, 108.0) as i32
                };
                // Main bridge along X.
                let x_start = base_x - 8;
                let x_end = base_x + 104;
                for wx in x_start..=x_end {
                    for wz in (base_z - 2)..=(base_z + 2) {
                        set(wx, DECK_Y, wz, brick);
                        let parapet = wz == base_z - 2 || wz == base_z + 2;
                        if parapet {
                            set(wx, DECK_Y + 1, wz, fence_state);
                        } else {
                            for dy in 1..=3 { set(wx, DECK_Y + dy, wz, chunk_air()); }
                        }
                    }
                    if (wx - base_x).rem_euclid(16) == 0 && wx > x_start {
                        for wz in [base_z - 2, base_z + 2] {
                            let bottom = terrain_at(wx, wz).min(DECK_Y - 1);
                            for y in bottom..DECK_Y { set(wx, y, wz, brick); }
                        }
                    }
                }
                // Cross bridges along Z at two positions.
                for cross_x in [base_x + 32, base_x + 72] {
                    for wz in (base_z - 40)..=(base_z + 40) {
                        for wx in (cross_x - 2)..=(cross_x + 2) {
                            set(wx, DECK_Y, wz, brick);
                            let parapet = wx == cross_x - 2 || wx == cross_x + 2;
                            if parapet {
                                set(wx, DECK_Y + 1, wz, fence_state);
                            } else {
                                for dy in 1..=3 { set(wx, DECK_Y + dy, wz, chunk_air()); }
                            }
                        }
                        if (wz - base_z).rem_euclid(16) == 0 {
                            for wx in [cross_x - 2, cross_x + 2] {
                                let bottom = terrain_at(wx, wz).min(DECK_Y - 1);
                                for y in bottom..DECK_Y { set(wx, y, wz, brick); }
                            }
                        }
                    }
                }
                // Two keeps centered on the bridge: (x0..x1, z0..z1), height.
                for &(center_x, half_w, height) in &[(base_x + 18, 6, 5), (base_x + 56, 5, 8)] {
                    let (x0, x1) = (center_x - half_w, center_x + half_w);
                    let (z0, z1) = (base_z - half_w, base_z + half_w);
                    for wx in x0..=x1 {
                        for wz in z0..=z1 {
                            for y in (DECK_Y - 1)..=DECK_Y { set(wx, y, wz, brick); }
                            for wy in (DECK_Y + 1)..=(DECK_Y + height) {
                                set(wx, wy, wz, brick);
                            }
                            set(wx, DECK_Y + height + 1, wz, brick);
                        }
                    }
                    // Carve a cross-shaped interior with windows in every wall.
                    for wx in (x0 + 1)..x1 {
                        for wz in (z0 + 1)..z1 {
                            for wy in (DECK_Y + 1)..=(DECK_Y + height) { set(wx, wy, wz, chunk_air()); }
                        }
                    }
                    for wx in (x0 + 1)..x1 {
                        for &wz in &[z0, z1] {
                            if (wx - x0) % 3 == 0 {
                                for wy in (DECK_Y + 2)..=(DECK_Y + 3) { set(wx, wy, wz, chunk_air()); }
                            }
                        }
                    }
                    for wz in (z0 + 1)..z1 {
                        for &wx in &[x0, x1] {
                            if (wz - z0) % 3 == 0 {
                                for wy in (DECK_Y + 2)..=(DECK_Y + 3) { set(wx, wy, wz, chunk_air()); }
                            }
                        }
                    }
                    // Nether wart garden: two soul-sand strips with wart plants.
                    let mut strip = 0;
                    let mut wx = x0 + 2;
                    while wx + 1 < x1 && strip < 2 {
                        for wz in (z0 + 2)..=(z1 - 2) {
                            if wz >= base_z - 1 && wz <= base_z + 1 { continue; }
                            set(wx, DECK_Y, wz, soul);
                            let age = ((wx * 7 + wz * 13).rem_euclid(4)) as u8;
                            let wart_state = registry.state_for(wart, age);
                            set(wx, DECK_Y + 1, wz, wart_state);
                        }
                        strip += 1;
                        wx += half_w + 1;
                    }
                    // Loot chests in diagonal corners of the keep.
                    set(x0 + 1, DECK_Y + 1, z0 + 1, chest_state);
                    set(x1 - 1, DECK_Y + 1, z1 - 1, chest_state);
                }
            }
        }
    }

    pub fn generate_for_dimension(&self, registry: &Registry, pos: ChunkPos, dimension: i32) -> Chunk {
        match dimension {
            -1 => self.generate_nether(registry, pos),
            1 => self.generate_end(registry, pos),
            _ => self.generate(registry, pos),
        }
    }

    /// Generate an End chunk (`dimension = 1`): the central end-stone island
    /// around (0,0) at y≈60, ten obsidian pillars with bedrock caps, and
    /// outer islands farther out.
    pub fn generate_end(&self, registry: &Registry, pos: ChunkPos) -> Chunk {
        let mut chunk = Chunk::new(pos);
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        let end_stone = registry.block_id("end_stone").unwrap_or(121);
        let obsidian = registry.block_id("obsidian").unwrap_or(49);
        let bedrock = registry.block_id("bedrock").unwrap_or(7);
        let end_state = BlockStateId::from_parts(end_stone, 0);
        let obsidian_state = BlockStateId::from_parts(obsidian, 0);
        let bedrock_state = BlockStateId::from_parts(bedrock, 0);
        for z in 0..16 {
            for x in 0..16 {
                let wx = origin_x + x as i32;
                let wz = origin_z + z as i32;
                let r = ((wx * wx + wz * wz) as f64).sqrt();
                let noise = self.detail_noise.fbm(wx as f64 * 0.05, wz as f64 * 0.05, 3);
                let top = if r < 104.0 {
                    Some((60.0 + (1.0 - (r / 104.0).powi(2)).max(0.0).sqrt() * 8.0 + noise * 2.0) as i32)
                } else if r > 1000.0 {
                    let island = self.height_noise.fbm(wx as f64 * 0.004, wz as f64 * 0.004, 4);
                    if island > 0.16 { Some((48.0 + island * 18.0 + noise * 3.0) as i32) } else { None }
                } else {
                    None
                };
                if let Some(top) = top {
                    let top = top.clamp(12, 120);
                    for y in (top - 22).max(1)..=top {
                        chunk.set(x, y as usize, z, end_state);
                    }
                }
                chunk.set_biome(x, z, 0);
            }
        }
        // Ten obsidian pillars at vanilla heights 76..103 with bedrock caps.
        let pillars: [(i32, i32, i32); 10] = [
            (40, 0, 76), (32, 32, 79), (0, 40, 82), (-32, 32, 85), (-40, 0, 88),
            (-32, -32, 91), (0, -40, 94), (32, -32, 97), (20, -34, 100), (-20, -34, 103),
        ];
        for (px, pz, top) in pillars {
            if px < origin_x || px >= origin_x + 16 || pz < origin_z || pz >= origin_z + 16 { continue; }
            let lx = (px - origin_x) as usize;
            let lz = (pz - origin_z) as usize;
            for y in 1..=top {
                chunk.set(lx, y as usize, lz, obsidian_state);
            }
            chunk.set(lx, top as usize, lz, bedrock_state);
        }
        self.stamp_end_city(registry, &mut chunk, pos);
        chunk.recalculate_all_heights();
        chunk
    }

    /// Deterministic End City anchor for a 32x32-chunk region (must be on an
    /// outer island, farther than 1200 blocks from the central island).
    pub fn end_city_anchor(&self, cell_x: i32, cell_z: i32) -> Option<(i32, i32, i32)> {
        const CELL: i32 = 32;
        let mut rng = JavaRandom::new(self.structure_seed(cell_x, cell_z, 0x454E4443));
        if rng.next_float() >= 0.35 { return None; }
        let span = CELL * 16;
        let ox = cell_x * span + 192 + rng.next_int_bound(128);
        let oz = cell_z * span + 192 + rng.next_int_bound(128);
        if ox * ox + oz * oz < 1200 * 1200 { return None; }
        let island = self.height_noise.fbm(ox as f64 * 0.004, oz as f64 * 0.004, 4);
        if island <= 0.16 { return None; }
        let noise = self.detail_noise.fbm(ox as f64 * 0.05, oz as f64 * 0.05, 3);
        let top = (48.0 + island * 18.0 + noise * 3.0) as i32;
        Some((ox, top + 1, oz))
    }

    /// Stamp a purpur End City tower made from exported `endcity/` templates:
    /// base floor, tower base, 2–4 tower pieces and a tower top.
    fn stamp_end_city(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let cell_x = pos.x.div_euclid(32);
        let cell_z = pos.z.div_euclid(32);
        let Some((ox, oy, oz)) = self.end_city_anchor(cell_x, cell_z) else { return; };
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        if ox + 16 < origin_x || ox - 16 >= origin_x + 16 || oz + 16 < origin_z || oz - 16 >= origin_z + 16 { return; }
        let Some(base_floor) = structures::find_template(&registry.structures, "endcity/base_floor.nbt") else { return; };
        let Some(tower_base) = structures::find_template(&registry.structures, "endcity/tower_base.nbt") else { return; };
        let Some(tower_piece) = structures::find_template(&registry.structures, "endcity/tower_piece.nbt") else { return; };
        let Some(tower_top) = structures::find_template(&registry.structures, "endcity/tower_top.nbt") else { return; };
        let mut rng = JavaRandom::new(self.structure_seed(ox, oz, 0x43495459));
        let pieces = 2 + rng.next_int_bound(3);
        let base_origin = (ox - 5, oy, oz - 5);
        if Self::template_overlaps(base_floor, base_origin, pos) {
            Self::stamp_template(chunk, base_floor, base_origin, 0, registry);
        }
        let mut y = oy + 4;
        let tb_origin = (ox - 3, y, oz - 3);
        if Self::template_overlaps(tower_base, tb_origin, pos) {
            Self::stamp_template(chunk, tower_base, tb_origin, 0, registry);
        }
        y += 7;
        for _ in 0..pieces {
            let piece_origin = (ox - 3, y, oz - 3);
            if Self::template_overlaps(tower_piece, piece_origin, pos) {
                Self::stamp_template(chunk, tower_piece, piece_origin, 0, registry);
            }
            y += 4;
        }
        let top_origin = (ox - 4, y, oz - 4);
        if Self::template_overlaps(tower_top, top_origin, pos) {
            Self::stamp_template(chunk, tower_top, top_origin, 0, registry);
        }
    }

    /// Deterministic desert temple anchor for a 32x32-chunk region.
    pub fn desert_temple_anchor(&self, registry: &Registry, cell_x: i32, cell_z: i32) -> Option<(i32, i32, i32)> {
        const CELL: i32 = 32;
        let mut rng = JavaRandom::new(self.structure_seed(cell_x, cell_z, 0x54454D50));
        if rng.next_float() >= 0.28 { return None; }
        let span = CELL * 16;
        let ox = cell_x * span + 96 + rng.next_int_bound(span - 192);
        let oz = cell_z * span + 96 + rng.next_int_bound(span - 192);
        let biome = self.pick_biome(registry, ox, oz);
        if !matches!(biome.name.as_str(), "Desert" | "DesertHills" | "Desert M") { return None; }
        let sea_level = self.settings.number("seaLevel").map(|v| v as i32).unwrap_or(SEA_LEVEL);
        let y = self.terrain_height(ox, oz, biome, sea_level) + 1;
        if y < sea_level + 4 || y > 180 { return None; }
        Some((ox, y, oz))
    }

    /// Stamp a sandstone desert pyramid with orange/blue terracotta bands, a
    /// hidden treasure room 12 blocks down (four chests, TNT under a stone
    /// pressure plate) and a central 1x1 shaft from the top.
    fn stamp_desert_temple(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let cell_x = pos.x.div_euclid(32);
        let cell_z = pos.z.div_euclid(32);
        let Some((ox, oy, oz)) = self.desert_temple_anchor(registry, cell_x, cell_z) else { return; };
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        if ox + 16 < origin_x || ox - 16 >= origin_x + 16 || oz + 16 < origin_z || oz - 16 >= origin_z + 16 { return; }
        let sandstone = registry.block_id("sandstone").unwrap_or(24);
        let clay = registry.block_id("hardened_clay").unwrap_or(172);
        let stained = registry.block_id("stained_hardened_clay").unwrap_or(159);
        let chest = registry.block_id("chest").unwrap_or(54);
        let tnt = registry.block_id("tnt").unwrap_or(46);
        let plate = registry.block_id("stone_pressure_plate").unwrap_or(70);
        let sand_s = BlockStateId::from_parts(sandstone, 0);
        let clay_s = BlockStateId::from_parts(clay, 0);
        let orange_s = BlockStateId::from_parts(stained, 1);
        let blue_s = BlockStateId::from_parts(stained, 11);
        let chest_s = BlockStateId::from_parts(chest, 2);
        let tnt_s = BlockStateId::from_parts(tnt, 0);
        let plate_s = BlockStateId::from_parts(plate, 0);
        let mut set = |wx: i32, wy: i32, wz: i32, state: BlockStateId| {
            if wx >= origin_x && wx < origin_x + 16 && wz >= origin_z && wz < origin_z + 16 && (0..256).contains(&wy) {
                chunk.set((wx - origin_x) as usize, wy as usize, (wz - origin_z) as usize, state);
            }
        };
        // Pyramid tiers: half-width 10 at base, shrinking to 3 at level 7,
        // with orange/blue terracotta decoration on every second ring.
        for level in 0..8i32 {
            let half = 10 - level;
            for dz in -half..=half {
                for dx in -half..=half {
                    if dx.abs() != half && dz.abs() != half && level < 7 { continue; }
                    let ring = dx.abs() == half || dz.abs() == half;
                    let deco = ring && (level == 3 || level == 5) && ((dx + dz) & 1 == 0);
                    let state = if deco { if (dx - dz).rem_euclid(4) == 0 { blue_s } else { orange_s } } else if ring && level == 2 { orange_s } else { sand_s };
                    set(ox + dx, oy + level, oz + dz, state);
                }
            }
        }
        // Top cap tower 3x3 with orange band.
        for dz in -1..=1i32 {
            for dx in -1..=1i32 {
                set(ox + dx, oy + 8, oz + dz, sand_s);
                set(ox + dx, oy + 9, oz + dz, orange_s);
                set(ox + dx, oy + 10, oz + dz, sand_s);
            }
        }
        // Hidden room centered at (ox, oy-12, oz): floor y-13, interior
        // y-12..y-8, ceiling y-7. Walls alternate blue/orange clay.
        let room_y = oy - 12;
        for dz in -5..=5i32 {
            for dx in -5..=5i32 {
                let perimeter = dx.abs() == 5 || dz.abs() == 5;
                for wy in (room_y - 2)..=(room_y + 5) {
                    let state = if wy == room_y - 1 {
                        sand_s
                    } else if wy == room_y + 5 || perimeter {
                        if (dx + dz) & 1 == 0 { orange_s } else if perimeter && wy == room_y + 4 && (dx + dz) % 3 == 0 { blue_s } else { clay_s }
                    } else {
                        BlockStateId::AIR
                    };
                    set(ox + dx, wy, oz + dz, state);
                }
            }
        }
        // Treasure: four chests in the corners, TNT 3x3 under a pressure plate.
        for (dx, dz) in [(-4, -4), (-4, 4), (4, -4), (4, 4)] {
            set(ox + dx, room_y, oz + dz, chest_s);
        }
        for dz in -1..=1i32 {
            for dx in -1..=1i32 {
                set(ox + dx, room_y - 1, oz + dz, tnt_s);
            }
        }
        set(ox, room_y, oz, plate_s);
        // Central 1x1 shaft from the pyramid base down into the room ceiling.
        for wy in (room_y + 4)..=(oy + 7) {
            set(ox, wy, oz, BlockStateId::AIR);
        }
    }

    /// Deterministic swamp witch-hut anchor for a 32x32-chunk region.
    pub fn witch_hut_anchor(&self, registry: &Registry, cell_x: i32, cell_z: i32) -> Option<(i32, i32, i32)> {
        const CELL: i32 = 32;
        let mut rng = JavaRandom::new(self.structure_seed(cell_x, cell_z, 0x48555421));
        if rng.next_float() >= 0.25 { return None; }
        let span = CELL * 16;
        let ox = cell_x * span + 96 + rng.next_int_bound(span - 192);
        let oz = cell_z * span + 96 + rng.next_int_bound(span - 192);
        let biome = self.pick_biome(registry, ox, oz);
        if !matches!(biome.name.as_str(), "Swampland" | "Swampland M") { return None; }
        let sea_level = self.settings.number("seaLevel").map(|v| v as i32).unwrap_or(SEA_LEVEL);
        let ground = self.terrain_height(ox, oz, biome, sea_level);
        let y = (ground + 1).max(sea_level + 2);
        if y > 180 { return None; }
        Some((ox, y, oz))
    }

    /// Stamp a witch hut: 7x7 oak plank platform on log stilts over swamp
    /// water, log corners, plank walls with glass windows, stepped roof and a
    /// cauldron in one corner.
    fn stamp_witch_hut(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let cell_x = pos.x.div_euclid(32);
        let cell_z = pos.z.div_euclid(32);
        let Some((ox, oy, oz)) = self.witch_hut_anchor(registry, cell_x, cell_z) else { return; };
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        if ox + 10 < origin_x || ox - 10 >= origin_x + 16 || oz + 10 < origin_z || oz - 10 >= origin_z + 16 { return; }
        let planks = registry.block_id("planks").unwrap_or(5);
        let log = registry.block_id("log").unwrap_or(17);
        let glass = registry.block_id("glass").unwrap_or(20);
        let cauldron = registry.block_id("cauldron").unwrap_or(118);
        let planks_s = BlockStateId::from_parts(planks, 1);
        let log_s = BlockStateId::from_parts(log, 1);
        let glass_s = BlockStateId::from_parts(glass, 0);
        let cauldron_s = BlockStateId::from_parts(cauldron, 0);
        let mut set = |wx: i32, wy: i32, wz: i32, state: BlockStateId| {
            if wx >= origin_x && wx < origin_x + 16 && wz >= origin_z && wz < origin_z + 16 && (0..256).contains(&wy) {
                chunk.set((wx - origin_x) as usize, wy as usize, (wz - origin_z) as usize, state);
            }
        };
        // Stilts below the platform corners and platform floor.
        for (dx, dz) in [(-3, -3), (-3, 3), (3, -3), (3, 3), (0, -3), (0, 3)] {
            for wy in (oy - 8)..oy { set(ox + dx, wy, oz + dz, log_s); }
        }
        for dz in -3..=3i32 {
            for dx in -3..=3i32 {
                set(ox + dx, oy - 1, oz + dz, planks_s);
                for wy in oy..=(oy + 5) { set(ox + dx, wy, oz + dz, BlockStateId::AIR); }
            }
        }
        // Walls: log corners, plank walls, glass windows, doorway gap.
        for dz in -3..=3i32 {
            for dx in -3..=3i32 {
                let edge = dx.abs() == 3 || dz.abs() == 3;
                if !edge { continue; }
                let corner = dx.abs() == 3 && dz.abs() == 3;
                for wy in oy..=(oy + 3) {
                    let state = if corner { log_s } else if wy == oy + 1 && (dx + dz) % 2 == 0 { glass_s } else { planks_s };
                    set(ox + dx, wy, oz + dz, state);
                }
            }
        }
        // Doorway on +X side center.
        set(ox + 3, oy, oz, BlockStateId::AIR);
        set(ox + 3, oy + 1, oz, BlockStateId::AIR);
        // Stepped roof: 7x7 at y+4, 5x5 at y+5, 3x3 at y+6, 1x1 cap.
        for (half, wy) in [(3i32, oy + 4), (2, oy + 5), (1, oy + 6), (0, oy + 7)] {
            for dz in -half..=half {
                for dx in -half..=half {
                    set(ox + dx, wy, oz + dz, planks_s);
                }
            }
        }
        set(ox - 2, oy, oz - 2, cauldron_s);
    }

    /// Deterministic village anchor for a 16x16-chunk region, or `None`.
    /// Villages only generate in Plains, Savanna, Taiga and Desert biomes,
    /// mirroring 1.12.2's allowed village biomes.
    pub fn village_anchor(&self, registry: &Registry, cell_x: i32, cell_z: i32) -> Option<(i32, i32, i32)> {
        const CELL: i32 = 16;
        let mut rng = JavaRandom::new(self.structure_seed(cell_x, cell_z, 0x56494C4C));
        if rng.next_float() >= 0.30 { return None; }
        let span = CELL * 16;
        let ox = cell_x * span + 48 + rng.next_int_bound(span - 96);
        let oz = cell_z * span + 48 + rng.next_int_bound(span - 96);
        let biome = self.pick_biome(registry, ox, oz);
        let allowed = ["Plains", "Savanna", "Taiga", "Desert", "Sunflower Plains", "Savanna Plateau"];
        if !allowed.contains(&biome.name.as_str()) { return None; }
        let sea_level = self.settings.number("seaLevel").map(|v| v as i32).unwrap_or(SEA_LEVEL);
        let y = self.terrain_height(ox, oz, biome, sea_level) + 1;
        if y <= sea_level + 1 || y > 200 { return None; }
        Some((ox, y, oz))
    }

    /// Stamp the parts of a village that overlap `chunk`: well, four houses
    /// (planks, cobble, log pillars, glass windows, wooden doors), gravel/
    /// grass-path walkways and a farmland plot with a water strip and mature
    /// wheat.
    fn stamp_village(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let cell_x = pos.x.div_euclid(16);
        let cell_z = pos.z.div_euclid(16);
        let Some((ox, oy, oz)) = self.village_anchor(registry, cell_x, cell_z) else { return; };
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        if ox + 24 < origin_x || ox - 24 >= origin_x + 16 || oz + 24 < origin_z || oz - 24 >= origin_z + 16 { return; }
        let cobble = registry.block_id("cobblestone").unwrap_or(4);
        let planks = registry.block_id("planks").unwrap_or(5);
        let log = registry.block_id("log").unwrap_or(17);
        let glass = registry.block_id("glass").unwrap_or(20);
        let door = registry.block_id("wooden_door").unwrap_or(64);
        let farmland = registry.block_id("farmland").unwrap_or(60);
        let wheat = registry.block_id("wheat").unwrap_or(59);
        let water = registry.block_id("water").unwrap_or(9);
        let path = registry.block_id("grass_path").unwrap_or(208);
        let gravel = registry.block_id("gravel").unwrap_or(13);
        let cobble_s = BlockStateId::from_parts(cobble, 0);
        let planks_s = BlockStateId::from_parts(planks, 0);
        let log_s = BlockStateId::from_parts(log, 0);
        let glass_s = BlockStateId::from_parts(glass, 0);
        let farmland_s = registry.state_for(farmland, 7);
        let water_s = BlockStateId::from_parts(water, 0);
        let path_s = BlockStateId::from_parts(path, 0);
        let gravel_s = BlockStateId::from_parts(gravel, 0);
        let wheat_s = registry.state_for(wheat, 7);
        let mut set = |wx: i32, wy: i32, wz: i32, state: BlockStateId| {
            if wx >= origin_x && wx < origin_x + 16 && wz >= origin_z && wz < origin_z + 16 && (0..256).contains(&wy) {
                chunk.set((wx - origin_x) as usize, wy as usize, (wz - origin_z) as usize, state);
            }
        };
        // Well: 3x3 cobble rim with a water block in the middle and corner posts.
        for dz in -1i32..=1 {
            for dx in -1i32..=1 {
                let rim = dx != 0 || dz != 0;
                set(ox + dx, oy - 1, oz + dz, if rim { cobble_s } else { water_s });
                set(ox + dx, oy, oz + dz, BlockStateId::AIR);
                set(ox + dx, oy + 1, oz + dz, BlockStateId::AIR);
            }
        }
        for (dx, dz) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
            for wy in oy..=oy + 2 { set(ox + dx, wy, oz + dz, cobble_s); }
        }
        // Houses: (center_dx, center_dz, width, depth, door_axis) where the
        // doorway sits on the wall facing the well.
        let houses: [(i32, i32, i32, i32, bool); 4] = [
            (15, 0, 7, 6, true),
            (-15, 0, 7, 6, true),
            (0, 15, 6, 7, false),
            (0, -15, 6, 7, false),
        ];
        for (hcx, hcz, width, depth, _door_x_axis) in houses {
            let x0 = ox + hcx - width / 2;
            let x1 = x0 + width - 1;
            let z0 = oz + hcz - depth / 2;
            let z1 = z0 + depth - 1;
            for wx in x0..=x1 {
                for wz in z0..=z1 {
                    // Foundation/floor and cleared interior.
                    for dy in -3..=-1 { set(wx, oy + dy, wz, cobble_s); }
                    set(wx, oy - 1, wz, planks_s);
                    for wy in oy..=oy + 4 { set(wx, wy, wz, BlockStateId::AIR); }
                }
            }
            // Walls y oy..oy+2 (cobble base, planks upper, log corners), roof oy+3.
            for wx in x0..=x1 {
                for wz in z0..=z1 {
                    let edge_x = wx == x0 || wx == x1;
                    let edge_z = wz == z0 || wz == z1;
                    if !edge_x && !edge_z { continue; }
                    let corner = edge_x && edge_z;
                    for wy in oy..=oy + 2 {
                        let state = if corner { log_s } else if wy == oy { cobble_s } else { planks_s };
                        set(wx, wy, wz, state);
                    }
                    for wy in oy + 4..=oy + 5 { set(wx, wy, wz, planks_s); }
                    // Glass windows on the three upper wall blocks.
                    if !corner && (wx + wz) % 2 == 0 {
                        set(wx, oy + 1, wz, glass_s);
                    }
                }
            }
            // Roof cap.
            for wx in x0..=x1 {
                for wz in z0..=z1 {
                    let border = wx == x0 || wx == x1 || wz == z0 || wz == z1;
                    set(wx, oy + 3, wz, planks_s);
                    if !border && (width >= 7 || depth >= 7) { set(wx, oy + 4, wz, planks_s); }
                }
            }
            // Doorway on the wall nearest the well.
            let (door_x, door_z) = if hcx > 0 { (x0, oz + hcz) } else if hcx < 0 { (x1, oz + hcz) } else if hcz > 0 { (ox + hcx, z0) } else { (ox + hcx, z1) };
            set(door_x, oy, door_z, BlockStateId::from_parts(door, 0));
            set(door_x, oy + 1, door_z, BlockStateId::from_parts(door, 8));
            // Walkway from well to the door.
            let (mut px, mut pz) = (ox, oz);
            let (tx, tz) = (door_x, if hcx == 0 { door_z } else { oz + hcz });
            while px != tx || pz != tz {
                if px != tx { px += (tx - px).signum(); }
                else if pz != tz { pz += (tz - pz).signum(); }
                set(px, oy - 1, pz, if (px + pz) % 3 == 0 { gravel_s } else { path_s });
                for wy in oy..=oy + 1 { set(px, wy, pz, BlockStateId::AIR); }
            }
        }
        // Farm plot at (ox+15, oz+15): 7x5 farmland, central water strip,
        // mature wheat, log border.
        let (fx, fz) = (ox + 15, oz + 15);
        for dz in -2i32..=2 {
            for dx in -3i32..=3 {
                let wx = fx + dx;
                let wz = fz + dz;
                let border = dx.abs() == 3 || dz.abs() == 2;
                if border {
                    set(wx, oy - 1, wz, log_s);
                    set(wx, oy, wz, BlockStateId::AIR);
                } else if dx == 0 {
                    set(wx, oy - 1, wz, water_s);
                    set(wx, oy, wz, BlockStateId::AIR);
                } else {
                    set(wx, oy - 1, wz, farmland_s);
                    set(wx, oy, wz, wheat_s);
                }
            }
        }
    }

    /// Stamp a buried end-portal room centered at world (200, 32, 0):
    /// 15x15 stone-brick chamber with a 5x5 ring of end portal frames around
    /// a 3x3 portal opening (two frames pre-filled with eyes).
    fn stamp_end_portal_room(&self, registry: &Registry, chunk: &mut Chunk, pos: ChunkPos) {
        let origin_x = pos.x * 16;
        let origin_z = pos.z * 16;
        let center: (i32, i32, i32) = (200, 32, 0);
        if origin_x + 16 <= center.0 - 8 || origin_x >= center.0 + 8 || origin_z + 16 <= center.2 - 8 || origin_z >= center.2 + 8 {
            return;
        }
        let bricks = registry.block_id("stone_bricks").unwrap_or(98);
        let mossy = registry.block_id("mossy_stone_bricks").unwrap_or(100);
        let cracked = registry.block_id("cracked_stone_bricks").unwrap_or(99);
        let frame = registry.block_id("end_portal_frame").unwrap_or(120);
        let brick = BlockStateId::from_parts(bricks, 0);
        let moss = BlockStateId::from_parts(mossy, 0);
        let crack = BlockStateId::from_parts(cracked, 0);
        let mut set = |wx: i32, wy: i32, wz: i32, state: BlockStateId| {
            if wx >= origin_x && wx < origin_x + 16 && wz >= origin_z && wz < origin_z + 16 {
                chunk.set((wx - origin_x) as usize, wy as usize, (wz - origin_z) as usize, state);
            }
        };
        let (cx, cy, cz) = center;
        for dz in -7i32..=7 {
            for dx in -7i32..=7 {
                for wy in (cy - 1)..=(cy + 6) {
                    let wall = dx.abs() == 7 || dz.abs() == 7 || wy == cy - 1 || wy == cy + 6;
                    let state = if wall {
                        if (wx_hash(dx, wy, dz) % 7) == 0 { moss } else if (wx_hash(dx, wy, dz) % 11) == 0 { crack } else { brick }
                    } else {
                        BlockStateId::AIR
                    };
                    set(cx + dx, wy, cz + dz, state);
                }
            }
        }
        // End portal frame ring (5x5 outer ring) and 3x3 air interior.
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                if (dx.abs() == 2) != (dz.abs() == 2) {
                    let eye = (dx == -2 && dz == 0) || (dx == 2 && dz == 0);
                    let m = if eye { 4u8 } else { 0u8 };
                    set(cx + dx, cy, cz + dz, BlockStateId::from_parts(frame, m));
                } else {
                    set(cx + dx, cy, cz + dz, BlockStateId::AIR);
                }
            }
        }
    }

    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }
}

/// Classic improved Perlin gradient noise with the Java permutation shuffle.
fn wx_hash(x: i32, y: i32, z: i32) -> u32 {
    ((x * 73856093) ^ (y * 19349663) ^ (z * 83492791)) as u32
}

fn chunk_air() -> BlockStateId {
    BlockStateId::AIR
}

struct PerlinNoise {
    perm: [u8; 512],
}

impl PerlinNoise {
    fn new(seed: i64) -> Self {
        let mut random = JavaRandom::new(seed);
        let mut p: [u8; 256] = core::array::from_fn(|i| i as u8);
        for i in (1..256).rev() {
            let j = random.next_int_bound((i + 1) as i32) as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        perm[..256].copy_from_slice(&p);
        perm[256..].copy_from_slice(&p);
        Self { perm }
    }

    fn grad2(hash: u8, x: f64, y: f64) -> f64 {
        match hash & 7 {
            0 => x + y,
            1 => -x + y,
            2 => x - y,
            3 => -x - y,
            4 => x,
            5 => -x,
            6 => y,
            _ => -y,
        }
    }

    fn noise2(&self, x: f64, y: f64) -> f64 {
        let xi = x.floor() as i32;
        let yi = y.floor() as i32;
        let xf = x - xi as f64;
        let yf = y - yi as f64;
        let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let u = fade(xf);
        let v = fade(yf);
        let x0 = (xi & 255) as usize;
        let y0 = (yi & 255) as usize;
        let aa = self.perm[self.perm[x0] as usize + y0];
        let ab = self.perm[self.perm[x0] as usize + y0 + 1];
        let ba = self.perm[self.perm[x0 + 1] as usize + y0];
        let bb = self.perm[self.perm[x0 + 1] as usize + y0 + 1];
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let x1 = lerp(Self::grad2(aa, xf, yf), Self::grad2(ba, xf - 1.0, yf), u);
        let x2 = lerp(Self::grad2(ab, xf, yf - 1.0), Self::grad2(bb, xf - 1.0, yf - 1.0), u);
        lerp(x1, x2, v)
    }

    fn fbm(&self, x: f64, y: f64, octaves: u32) -> f64 {
        let mut total = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut norm = 0.0;
        for _ in 0..octaves {
            total += self.noise2(x * frequency, y * frequency) * amplitude;
            norm += amplitude;
            amplitude *= 0.5;
            frequency *= 2.0;
        }
        total / norm
    }

    fn grad3(hash: u8, x: f64, y: f64, z: f64) -> f64 {
        match hash & 15 {
            0 => x + y,
            1 => -x + y,
            2 => x - y,
            3 => -x - y,
            4 => x + z,
            5 => -x + z,
            6 => x - z,
            7 => -x - z,
            8 => y + z,
            9 => -y + z,
            10 => y - z,
            11 => -y - z,
            12 => y + x,
            13 => -y + z,
            14 => y - x,
            _ => -y - z,
        }
    }

    fn noise3(&self, x: f64, y: f64, z: f64) -> f64 {
        let xi = x.floor() as i32;
        let yi = y.floor() as i32;
        let zi = z.floor() as i32;
        let xf = x - xi as f64;
        let yf = y - yi as f64;
        let zf = z - zi as f64;
        let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let u = fade(xf);
        let v = fade(yf);
        let w = fade(zf);
        let x0 = (xi & 255) as usize;
        let y0 = (yi & 255) as usize;
        let z0 = (zi & 255) as usize;
        let a = self.perm[x0] as usize + y0;
        let aa = self.perm[a] as usize + z0;
        let ab = self.perm[a + 1] as usize + z0;
        let b = self.perm[x0 + 1] as usize + y0;
        let ba = self.perm[b] as usize + z0;
        let bb = self.perm[b + 1] as usize + z0;
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let p = self.perm;
        let c000 = Self::grad3(p[aa], xf, yf, zf);
        let c100 = Self::grad3(p[ba], xf - 1.0, yf, zf);
        let c010 = Self::grad3(p[ab], xf, yf - 1.0, zf);
        let c110 = Self::grad3(p[bb], xf - 1.0, yf - 1.0, zf);
        let c001 = Self::grad3(p[aa + 1], xf, yf, zf - 1.0);
        let c101 = Self::grad3(p[ba + 1], xf - 1.0, yf, zf - 1.0);
        let c011 = Self::grad3(p[ab + 1], xf, yf - 1.0, zf - 1.0);
        let c111 = Self::grad3(p[bb + 1], xf - 1.0, yf - 1.0, zf - 1.0);
        let x00 = lerp(c000, c100, u);
        let x10 = lerp(c010, c110, u);
        let x01 = lerp(c001, c101, u);
        let x11 = lerp(c011, c111, u);
        let y0v = lerp(x00, x10, v);
        let y1v = lerp(x01, x11, v);
        lerp(y0v, y1v, w)
    }

    fn fbm3(&self, x: f64, y: f64, z: f64, octaves: u32) -> f64 {
        let mut total = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut norm = 0.0;
        for _ in 0..octaves {
            total += self.noise3(x * frequency, y * frequency, z * frequency) * amplitude;
            norm += amplitude;
            amplitude *= 0.5;
            frequency *= 2.0;
        }
        total / norm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;
    use std::path::Path;

    #[test]
    fn deterministic_chunks_when_export_available() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).expect("registry");
        let generator = LegacyChunkGenerator::new(12345, &registry.world);
        let a = generator.generate(&registry, ChunkPos::new(0, 0));
        let b = generator.generate(&registry, ChunkPos::new(0, 0));
        assert_eq!(a.sections[0].states, b.sections[0].states);
        assert_eq!(a.sections[4].states, b.sections[4].states);
        // Bedrock floor must exist and heightmap must be non-empty.
        let bedrock = registry.block_id("bedrock").unwrap();
        assert_eq!(a.get(3, 0, 5).block_id(), bedrock);
        assert!(a.heightmap.iter().any(|&h| h > 40));
        let biomes: std::collections::HashSet<u8> = a.biomes.iter().copied().collect();
        assert!(!biomes.is_empty());
    }

    #[test]
    fn exported_structure_templates_load_and_stamp() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).expect("registry");
        assert_eq!(registry.structures.len(), 113, "all exported 1.12.2 templates");
        let top = structures::find_template(&registry.structures, "igloo/igloo_top.nbt").expect("igloo top");
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        LegacyChunkGenerator::stamp_template(&mut chunk, top, (0, 80, 0), 0, &registry);
        let crafting_table = registry.block_id("crafting_table").unwrap();
        let snow = registry.block_id("snow").unwrap();
        let structure_block = registry.block_id("structure_block").unwrap();
        let mut found_table = false;
        let mut found_snow = false;
        let mut found_marker = false;
        for y in 80..85 {
            for z in 0..8 {
                for x in 0..7 {
                    let id = chunk.get(x, y, z).block_id();
                    if id == crafting_table { found_table = true; }
                    if id == snow { found_snow = true; }
                    if id == structure_block { found_marker = true; }
                }
            }
        }
        assert!(found_table && found_snow, "igloo blocks are stamped with resolved palette states");
        assert!(!found_marker, "structure marker blocks are skipped");
        // Palette property resolution: chest facing south must resolve to a
        // state whose facing property is south.
        let chest_props = [("facing".to_string(), "south".to_string())].into_iter().collect();
        let entry = crate::structures::PaletteEntry { name: "minecraft:chest".into(), properties: chest_props };
        let state = registry.state_for_template_palette(&entry).expect("chest state");
        assert_eq!(registry.state_property(state, "facing"), Some("south"));
    }

    #[test]
    fn generated_chunks_contain_structure_templates() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).expect("registry");
        let generator = LegacyChunkGenerator::new(12345, &registry.world);
        let cold = ["Ice Plains", "Ice Mountains", "Cold Taiga", "Cold Taiga Hills",
            "Ice Plains Spikes", "Cold Beach", "Ice Plains M"];
        // Locate one deterministic igloo candidate cell without generating
        // chunks, then generate the 2-3 chunks covering its 7x8 footprint.
        let span = 24 * 16;
        let mut igloo_origin = None;
        'search_igloo: for cz in -80..80 {
            for cx in -80..80 {
                let mut rng = JavaRandom::new(generator.structure_seed(cx, cz, 0x19_6010));
                if rng.next_float() > 0.35 { continue; }
                let ox = cx * span + rng.next_int_bound(span - 16);
                let oz = cz * span + rng.next_int_bound(span - 16);
                let biome = generator.pick_biome(&registry, ox + 3, oz + 4);
                if cold.contains(&biome.name.as_str()) {
                    igloo_origin = Some((ox, oz));
                    break 'search_igloo;
                }
            }
        }
        let (ox, oz) = igloo_origin.expect("a cold-biome igloo candidate exists near spawn");
        let furnace = registry.block_id("furnace").unwrap();
        let mut found_furnace = false;
        for cz in (oz.div_euclid(16) - 1)..=(oz + 9).div_euclid(16) {
            for cx in (ox.div_euclid(16) - 1)..=(ox + 7).div_euclid(16) {
                let chunk = generator.generate(&registry, ChunkPos::new(cx, cz));
                for section in &chunk.sections {
                    if section.states.iter().any(|state| BlockStateId(*state).block_id() == furnace) {
                        found_furnace = true;
                    }
                }
            }
        }
        assert!(found_furnace, "generated igloo chunks contain the template furnace");

        // Locate one deterministic fossil chunk candidate (1/64 in an allowed
        // biome) and check its generated chunk contains bone blocks.
        let allowed = ["Desert", "DesertHills", "Swampland", "Swampland M", "Desert M"];
        let mut fossil_pos = None;
        'search_fossil: for cz in -80..80 {
            for cx in -80..80 {
                let mut rng = JavaRandom::new(generator.structure_seed(cx, cz, 0x0F_0551));
                if rng.next_float() >= 1.0 / 64.0 { continue; }
                let biome = generator.pick_biome(&registry, cx * 16 + 8, cz * 16 + 8);
                if allowed.contains(&biome.name.as_str()) {
                    fossil_pos = Some((cx, cz));
                    break 'search_fossil;
                }
            }
        }
        let (fcx, fcz) = fossil_pos.expect("a fossil candidate exists near spawn");
        let bone = registry.block_id("bone_block").unwrap();
        let chunk = generator.generate(&registry, ChunkPos::new(fcx, fcz));
        let has_bone = chunk.sections.iter().any(|section| {
            section.states.iter().any(|state| BlockStateId(*state).block_id() == bone)
        });
        assert!(has_bone, "generated fossil chunk contains bone blocks");
    }
    #[test]
    fn nether_fortress_has_bridges_keeps_wart_and_chests() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let generator = LegacyChunkGenerator::new(4242, &registry.world);
        let chunk = generator.generate_nether(&registry, ChunkPos::new(3, 2));
        let name = |lx: usize, y: usize, lz: usize| registry.block_name(chunk.get(lx, y, lz).block_id()).unwrap_or("");
        // World (50,70,32) -> local (2,70,0) on the main bridge deck.
        assert_eq!(name(2, 70, 0), "nether_brick");
        // Keep interior nether wart strip at world (53,70,34) -> local (5,70,2).
        assert_eq!(name(5, 70, 2), "soul_sand");
        assert_eq!(name(5, 71, 2), "nether_wart");
        // Keep wall and roof.
        assert_eq!(name(8, 71, 0), "nether_brick");
        assert_eq!(name(8, 76, 0), "nether_brick");
        // Keep corner chest at world (55,71,37) -> local (7,71,5).
        assert_eq!(name(7, 71, 5), "chest");
    }

    #[test]
    fn end_city_tower_uses_exported_purpur_templates() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let generator = LegacyChunkGenerator::new(555, &registry.world);
        let mut anchor = None;
        'cells: for cz in -12..=12 {
            for cx in -12..=12 {
                if let Some(a) = generator.end_city_anchor(cx, cz) { anchor = Some(a); break 'cells; }
            }
        }
        let (ox, oy, oz) = anchor.expect("an outer End island End City anchor exists");
        let purpur = registry.block_id("purpur_block").unwrap();
        let mut found = false;
        for cz in ((oz - 10) >> 4)..=((oz + 10) >> 4) {
            for cx in ((ox - 10) >> 4)..=((ox + 10) >> 4) {
                let chunk = generator.generate_end(&registry, ChunkPos::new(cx, cz));
                if chunk.sections.iter().any(|section| section.states.iter().any(|state| BlockStateId(*state).block_id() == purpur)) {
                    found = true;
                }
            }
        }
        assert!(found, "End City tower contains purpur blocks at ({ox},{oy},{oz})");
    }

    #[test]
    fn desert_temple_and_witch_hut_generate() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let generator = LegacyChunkGenerator::new(777, &registry.world);
        let mut temple = None;
        'temple: for cz in -20..=20 {
            for cx in -20..=20 {
                if let Some(a) = generator.desert_temple_anchor(&registry, cx, cz) { temple = Some(a); break 'temple; }
            }
        }
        let (ox, oy, oz) = temple.expect("a desert temple anchor exists near origin");
            let sandstone = registry.block_id("sandstone").unwrap();
            let chest = registry.block_id("chest").unwrap();
            let mut found_sand = false;
            let mut found_chest = false;
            for cz in ((oz - 12) >> 4)..=((oz + 12) >> 4) {
                for cx in ((ox - 12) >> 4)..=((ox + 12) >> 4) {
                    let chunk = generator.generate(&registry, ChunkPos::new(cx, cz));
                    for section in &chunk.sections {
                        for state in &section.states {
                            let block = BlockStateId(*state).block_id();
                            if block == sandstone { found_sand = true; }
                            if block == chest { found_chest = true; }
                        }
                    }
                }
            }
        assert!(found_sand && found_chest, "desert temple has sandstone and treasure chests");
        let _ = oy;
        let mut hut = None;
        'hut: for cz in -20..=20 {
            for cx in -20..=20 {
                if let Some(a) = generator.witch_hut_anchor(&registry, cx, cz) { hut = Some(a); break 'hut; }
            }
        }
        let (ox, _oy, oz) = hut.expect("a swamp witch hut anchor exists near origin");
            let cauldron = registry.block_id("cauldron").unwrap();
            let mut found = false;
            for cz in ((oz - 6) >> 4)..=((oz + 6) >> 4) {
                for cx in ((ox - 6) >> 4)..=((ox + 6) >> 4) {
                    let chunk = generator.generate(&registry, ChunkPos::new(cx, cz));
                    if chunk.sections.iter().any(|section| section.states.iter().any(|state| BlockStateId(*state).block_id() == cauldron)) {
                        found = true;
                    }
                }
            }
        assert!(found, "witch hut contains a cauldron");
    }

}

