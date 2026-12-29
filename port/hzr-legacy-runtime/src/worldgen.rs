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

        // 6. Recompute heightmap and keep water columns consistent.
        chunk.recalculate_all_heights();
        chunk
    }

    fn pick_biome<'a>(&self, registry: &'a Registry, x: i32, z: i32) -> &'a crate::registry::BiomeDef {
        let continental = self.biome_noise.fbm(x as f64 * 0.0025, z as f64 * 0.0025, 3);
        let temp = self.temperature_noise.fbm(x as f64 * 0.0015, z as f64 * 0.0015, 2);
        let rain = self.rainfall_noise.fbm(x as f64 * 0.0012, z as f64 * 0.0012, 2);
        let detail = self.detail_noise.fbm(x as f64 * 0.02, z as f64 * 0.02, 2);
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

    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }
}

/// Classic improved Perlin gradient noise with the Java permutation shuffle.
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
}
