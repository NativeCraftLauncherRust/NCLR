//! Vanilla 1.12.2 block model loader and chunk mesh builder.
//!
//! `block-models.json` from the exporter contains every resolved model
//! (parent inheritance and texture variable resolution already applied) and
//! every blockstate file in the client jar. This module maps the runtime's
//! legacy block state (block id + canonical state properties) onto the
//! matching blockstate JSON file, evaluates variants/multipart and emits
//! per-layer vertex data for rendering.

use crate::registry::{BlockStateId, Registry};
use crate::world::{BlockPos, ChunkPos, World, WORLD_HEIGHT};
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const FACE_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const FACE_DIRS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

#[derive(Debug, Clone)]
pub struct ModelFace {
    pub texture: String,
    pub uv: Option<[f32; 4]>,
    pub cullface: Option<u8>,
    pub tintindex: i32,
    pub rotation: i32,
    pub shade: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ElementRotation {
    pub origin: [f32; 3],
    pub axis: u8,
    pub angle: f32,
}

#[derive(Debug, Clone)]
pub struct ModelElement {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<ElementRotation>,
    pub faces: Vec<(u8, ModelFace)>,
}

#[derive(Debug, Clone)]
pub struct ResolvedModel {
    pub path: String,
    pub elements: Vec<ModelElement>,
    pub textures: HashMap<String, String>,
    pub ambient_occlusion: bool,
}

#[derive(Debug, Clone)]
pub struct VariantModel {
    pub model: String,
    pub x: f32,
    pub y: f32,
    pub uvlock: bool,
}

#[derive(Debug, Clone)]
pub struct MultipartPart {
    pub when: Option<HashMap<String, Vec<String>>>,
    pub apply: Vec<VariantModel>,
}

#[derive(Debug, Clone, Default)]
pub struct Blockstate {
    pub variants: Option<HashMap<String, Vec<VariantModel>>>,
    pub multipart: Vec<MultipartPart>,
}

#[derive(Debug, Clone)]
pub struct ModelLibrary {
    pub models: HashMap<String, ResolvedModel>,
    pub blockstates: HashMap<String, Blockstate>,
    /// Texture name -> index used by `MeshVertex.texture`.
    pub textures: Vec<String>,
    pub texture_index: HashMap<String, u16>,
    pub missing_texture: u16,
    /// Blocks whose blockstate file could not be resolved (reported by tests).
    pub unresolved_blocks: Vec<String>,
    /// Block names resolved to a blockstate path, cached on first use.
    resolved_paths: HashMap<u16, Option<String>>,
}

fn parse_f32_array(value: &Value, len: usize) -> Option<Vec<f32>> {
    let array = value.as_array()?;
    if array.len() < len {
        return None;
    }
    Some(array.iter().take(len).filter_map(|v| v.as_f64().map(|f| f as f32)).collect())
}

fn parse_variant_model(value: &Value) -> Option<VariantModel> {
    let model = value.get("model")?.as_str()?.to_string();
    Some(VariantModel {
        model,
        x: value.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        y: value.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        uvlock: value.get("uvlock").and_then(|v| v.as_bool()).unwrap_or(false),
    })
}

fn parse_apply(value: &Value) -> Vec<VariantModel> {
    if let Some(array) = value.as_array() {
        array.iter().filter_map(parse_variant_model).collect()
    } else {
        parse_variant_model(value).into_iter().collect()
    }
}

fn parse_model(value: &Value) -> Option<ResolvedModel> {
    let path = value.get("path")?.as_str()?.to_string();
    let mut textures = HashMap::new();
    if let Some(map) = value.get("textures").and_then(|v| v.as_object()) {
        for (key, val) in map {
            if let Some(text) = val.as_str() {
                textures.insert(key.clone(), text.to_string());
            }
        }
    }
    let mut elements = Vec::new();
    if let Some(list) = value.get("elements").and_then(|v| v.as_array()) {
        for element in list {
            let Some(from) = element.get("from").and_then(|v| parse_f32_array(v, 3)) else { continue; };
            let Some(to) = element.get("to").and_then(|v| parse_f32_array(v, 3)) else { continue; };
            let rotation = element.get("rotation").and_then(|r| {
                let origin = r.get("origin").and_then(|v| parse_f32_array(v, 3)).unwrap_or_else(|| vec![8.0, 8.0, 8.0]);
                let axis = match r.get("axis").and_then(|v| v.as_str())? {
                    "x" => 0u8,
                    "y" => 1u8,
                    "z" => 2u8,
                    _ => return None,
                };
                let angle = r.get("angle").and_then(|v| v.as_f64())? as f32;
                Some(ElementRotation { origin: [origin[0], origin[1], origin[2]], axis, angle })
            });
            let element_shade = element.get("shade").and_then(|v| v.as_bool()).unwrap_or(true);
            let mut faces = Vec::new();
            if let Some(face_map) = element.get("faces").and_then(|v| v.as_object()) {
                for (face_name, face_value) in face_map {
                    let Some(face_index) = FACE_NAMES.iter().position(|name| name == face_name) else { continue; };
                    let Some(texture) = face_value.get("texture").and_then(|v| v.as_str()) else { continue; };
                    let uv = face_value.get("uv").and_then(|v| parse_f32_array(v, 4)).map(|v| [v[0], v[1], v[2], v[3]]);
                    let cullface = face_value
                        .get("cullface")
                        .and_then(|v| v.as_str())
                        .and_then(|name| FACE_NAMES.iter().position(|n| *n == name))
                        .map(|i| i as u8);
                    faces.push((
                        face_index as u8,
                        ModelFace {
                            texture: texture.to_string(),
                            uv,
                            cullface,
                            tintindex: face_value.get("tintindex").and_then(|v| v.as_i64()).unwrap_or(-1) as i32,
                            rotation: face_value.get("rotation").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                            shade: element_shade,
                        },
                    ));
                }
            }
            faces.sort_by_key(|(index, _)| *index);
            elements.push(ModelElement {
                from: [from[0], from[1], from[2]],
                to: [to[0], to[1], to[2]],
                rotation,
                faces,
            });
        }
    }
    Some(ResolvedModel {
        path,
        elements,
        textures,
        ambient_occlusion: value.get("ambientocclusion").and_then(|v| v.as_bool()).unwrap_or(true),
    })
}

impl ModelLibrary {
    pub fn load_from_dir(root: &Path) -> Result<Self, String> {
        let path = root.join("block-models.json");
        let text = fs::read_to_string(&path).map_err(|e| format!("read block-models.json: {e}"))?;
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("parse block-models.json: {e}"))?;
        Self::from_value(&value)
    }

    pub fn from_value(value: &Value) -> Result<Self, String> {
        let mut models = HashMap::new();
        if let Some(list) = value.get("modelData").and_then(|v| v.as_array()) {
            for entry in list {
                if let Some(model) = parse_model(entry) {
                    models.insert(model.path.clone(), model);
                }
            }
        }
        let mut blockstates = HashMap::new();
        if let Some(list) = value.get("blockstateData").and_then(|v| v.as_array()) {
            for entry in list {
                let Some(path) = entry.get("path").and_then(|v| v.as_str()) else { continue; };
                let mut state = Blockstate::default();
                if let Some(variants) = entry.get("variants").and_then(|v| v.as_object()) {
                    let mut map = HashMap::new();
                    for (key, variant_value) in variants {
                        let entries = parse_apply(variant_value);
                        if !entries.is_empty() {
                            map.insert(key.clone(), entries);
                        }
                    }
                    state.variants = Some(map);
                }
                if let Some(parts) = entry.get("multipart").and_then(|v| v.as_array()) {
                    for part in parts {
                        let apply = part.get("apply").map(parse_apply).unwrap_or_default();
                        if apply.is_empty() {
                            continue;
                        }
                        let when = part.get("when").and_then(|w| w.as_object()).map(|obj| {
                            let mut map = HashMap::new();
                            for (key, cond) in obj {
                                let mut values = Vec::new();
                                match cond {
                                    Value::String(s) => {
                                        for piece in s.split('|') {
                                            values.push(piece.to_string());
                                        }
                                    }
                                    Value::Array(items) => {
                                        for item in items {
                                            if let Some(s) = item.as_str() {
                                                values.push(s.to_string());
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                                map.insert(key.clone(), values);
                            }
                            map
                        });
                        state.multipart.push(MultipartPart { when, apply });
                    }
                }
                blockstates.insert(path.to_string(), state);
            }
        }
        // Texture table: all resolved texture values plus a few synthesized names.
        let mut names = std::collections::BTreeSet::new();
        for model in models.values() {
            for texture in model.textures.values() {
                if !texture.starts_with('#') {
                    names.insert(texture.clone());
                }
            }
            for element in &model.elements {
                for (_, face) in &element.faces {
                    if !face.texture.starts_with('#') {
                        names.insert(face.texture.clone());
                    }
                }
            }
        }
        names.insert("missingno".to_string());
        for extra in [
            "blocks/water_still",
            "blocks/water_flow",
            "blocks/lava_still",
            "blocks/lava_flow",
            "blocks/portal",
            "blocks/destroy_stage_0",
            "blocks/destroy_stage_1",
            "blocks/destroy_stage_2",
            "blocks/destroy_stage_3",
            "blocks/destroy_stage_4",
            "blocks/destroy_stage_5",
            "blocks/destroy_stage_6",
            "blocks/destroy_stage_7",
            "blocks/destroy_stage_8",
            "blocks/destroy_stage_9",
        ] {
            names.insert(extra.to_string());
        }
        let textures: Vec<String> = names.into_iter().collect();
        let texture_index: HashMap<String, u16> = textures.iter().enumerate().map(|(i, n)| (n.clone(), i as u16)).collect();
        let missing_texture = *texture_index.get("missingno").unwrap_or(&0);
        Ok(Self {
            models,
            blockstates,
            textures,
            texture_index,
            missing_texture,
            unresolved_blocks: Vec::new(),
            resolved_paths: HashMap::new(),
        })
    }

    /// Map a legacy block state to the blockstate JSON path shipped in 1.12.2.
    pub fn blockstate_path(&mut self, registry: &Registry, state: BlockStateId) -> Option<String> {
        if let Some(cached) = self.resolved_paths.get(&state.raw()) {
            return cached.clone();
        }
        let resolved = self.resolve_blockstate_path(registry, state);
        if resolved.is_none() {
            if let Some(name) = registry.block_name(state.block_id()) {
                if !self.unresolved_blocks.iter().any(|n| n == name) {
                    self.unresolved_blocks.push(name.to_string());
                }
            }
        }
        self.resolved_paths.insert(state.raw(), resolved.clone());
        resolved
    }

    fn resolve_blockstate_path(&self, registry: &Registry, state: BlockStateId) -> Option<String> {
        let block = registry.block(state.block_id())?;
        let name = block.name.as_str();
        let state_def = registry.state_def(state)?;
        let prop = |key: &str| state_def.properties.get(key).map(String::as_str);
        let exists = |candidate: &str| self.blockstates.contains_key(candidate);
        let pick = |candidates: &[String]| candidates.iter().find(|c| exists(c)).cloned();
        let single = |value: &str| vec![value.to_string()];
        // Direct lookup for blocks whose blockstate is not variant-renamed.
        match name {
            "air" | "barrier" | "structure_void" | "end_portal" | "end_gateway" | "piston_extension" => return None,
            "flowing_water" | "water" => return None,
            "flowing_lava" | "lava" => return None,
            "skull" | "wall_banner" | "banner" | "sign" | "wall_sign" | "bed" | "chest" | "trapped_chest"
            | "ender_chest" | "shulker_box" | "white_shulker_box" | "orange_shulker_box" | "magenta_shulker_box"
            | "light_blue_shulker_box" | "yellow_shulker_box" | "lime_shulker_box" | "pink_shulker_box"
            | "gray_shulker_box" | "silver_shulker_box" | "cyan_shulker_box" | "purple_shulker_box"
            | "blue_shulker_box" | "brown_shulker_box" | "green_shulker_box" | "red_shulker_box"
            | "black_shulker_box" => {
                // Block entities rendered by entity/block-entity models in 1.12.2.
                return None;
            }
            "planks" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_planks")))),
            "log" | "log2" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_log")))),
            "leaves" | "leaves2" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_leaves")))),
            "sapling" => return prop("type").and_then(|v| pick(&single(&format!("{v}_sapling")))),
            "stone" | "sand" => return prop("variant").and_then(|v| pick(&single(v))).or_else(|| exists(name).then(|| name.to_string())),
            "dirt" => return prop("variant").and_then(|v| pick(&single(v))).or_else(|| exists(name).then(|| name.to_string())),
            "sandstone" | "red_sandstone" => return prop("type").and_then(|v| pick(&single(v))).or_else(|| exists(name).then(|| name.to_string())),
            "stonebrick" => {
                if let Some(variant) = prop("variant") {
                    if exists(variant) {
                        return Some(variant.to_string());
                    }
                }
                return exists(name).then(|| name.to_string());
            }
            "stone_slab" | "wooden_slab" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_slab")))),
            "double_stone_slab" | "double_wooden_slab" => {
                return prop("variant").and_then(|v| pick(&single(&format!("{v}_double_slab"))));
            }
            "stone_slab2" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_slab")))),
            "double_stone_slab2" => return prop("variant").and_then(|v| pick(&single(&format!("{v}_double_slab")))),
            "tallgrass" => return prop("type").and_then(|v| pick(&single(v))),
            "yellow_flower" | "red_flower" => return prop("type").and_then(|v| pick(&single(v))),
            "wool" | "carpet" | "stained_glass" | "stained_glass_pane" | "stained_hardened_clay" | "concrete"
            | "concrete_powder" => {
                return prop("color").and_then(|v| pick(&single(&format!("{v}_{name}"))));
            }
            "monster_egg" => {
                let mapped = match prop("variant")? {
                    "stone" => "stone_monster_egg",
                    "cobblestone" => "cobblestone_monster_egg",
                    "stone_brick" => "stone_brick_monster_egg",
                    "mossy_brick" => "mossy_brick_monster_egg",
                    "cracked_brick" => "cracked_brick_monster_egg",
                    "chiseled_brick" => "chiseled_brick_monster_egg",
                    _ => return None,
                };
                return exists(mapped).then(|| mapped.to_string());
            }
            "quartz_block" => {
                let mapped = match prop("variant")? {
                    "default" => "quartz_block",
                    "chiseled" => "chiseled_quartz_block",
                    "lines_x" | "lines_y" | "lines_z" => "quartz_column",
                    _ => return None,
                };
                return exists(mapped).then(|| mapped.to_string());
            }
            "double_plant" => return prop("variant").and_then(|v| pick(&single(v))),
            "cobblestone_wall" | "prismarine" => return prop("variant").and_then(|v| pick(&single(v))).or_else(|| exists(name).then(|| name.to_string())),
            _ => {}
        }
        if exists(name) {
            return Some(name.to_string());
        }
        None
    }

    fn variant_key(&self, registry: &Registry, state: BlockStateId) -> String {
        let Some(def) = registry.state_def(state) else { return String::new(); };
        if def.properties.is_empty() {
            return "normal".to_string();
        }
        let mut keys: Vec<(&String, &String)> = def.properties.iter().collect();
        keys.sort_by_key(|(key, _)| *key);
        keys.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
    }

    fn multipart_matches(conditions: &HashMap<String, Vec<String>>, registry: &Registry, state: BlockStateId) -> bool {
        conditions.iter().all(|(key, allowed)| {
            registry
                .state_property(state, key)
                .is_some_and(|value| allowed.iter().any(|a| a == value))
        })
    }

    /// Resolve all variant/multipart model references for a block state.
    pub fn resolved_models_for_state(&mut self, registry: &Registry, state: BlockStateId) -> Vec<VariantModel> {
        let Some(path) = self.blockstate_path(registry, state) else { return Vec::new(); };
        let Some(blockstate) = self.blockstates.get(&path).cloned() else { return Vec::new(); };
        let key = self.variant_key(registry, state);
        let mut result = Vec::new();
        if let Some(variants) = &blockstate.variants {
            // Build a key using only properties that appear in this
            // blockstate's variant keys (flattened files like oak_log only
            // have `axis`, not the legacy species `variant` property).
            let used_keys: Vec<&str> = variants
                .keys()
                .flat_map(|k| k.split(','))
                .filter_map(|pair| pair.split('=').next())
                .collect();
            let filtered_key = if used_keys.is_empty() {
                String::new()
            } else if let Some(def) = registry.state_def(state) {
                let mut pairs: Vec<(String, String)> = def
                    .properties
                    .iter()
                    .filter(|(k, _)| used_keys.iter().any(|used| *used == k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                pairs.sort();
                pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
            } else {
                String::new()
            };
            let found = if variants.contains_key(&key) {
                variants.get(&key)
            } else if variants.contains_key(&filtered_key) {
                variants.get(&filtered_key)
            } else if variants.contains_key("normal") {
                variants.get("normal")
            } else if variants.contains_key("") {
                variants.get("")
            } else if variants.len() == 1 {
                variants.values().next()
            } else {
                // Deterministic fallback: first key in BTree order.
                let sorted: BTreeMap<&String, &Vec<VariantModel>> = variants.iter().collect();
                sorted.into_iter().next().map(|(_, models)| models)
            };
            // Vanilla picks one weighted variant per state; use the first
            // entry for deterministic meshes.
            if let Some(models) = found {
                if let Some(first) = models.first() {
                    result.push(first.clone());
                }
            }
        }
        for part in &blockstate.multipart {
            let applies = match &part.when {
                None => true,
                Some(when) => Self::multipart_matches(when, registry, state),
            };
            if applies {
                result.extend(part.apply.iter().cloned());
            }
        }
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshVertex {
    /// Chunk-local position: x 0..16, y 0..256 (world y), z 0..16.
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub normal: [i8; 3],
    pub texture: u16,
    /// Per-vertex light: sky in high nibble, block in low nibble (0..15 each).
    pub light: u8,
    /// AO / shade factor 0..255.
    pub shade: u8,
    pub tint: i32,
}

#[derive(Debug, Clone)]
pub struct ChunkMesh {
    pub pos: ChunkPos,
    pub solid: Vec<MeshVertex>,
    pub cutout: Vec<MeshVertex>,
    pub translucent: Vec<MeshVertex>,
}

impl ChunkMesh {
    pub fn total_vertices(&self) -> usize {
        self.solid.len() + self.cutout.len() + self.translucent.len()
    }
}

fn rotate_point(point: [f32; 3], origin: [f32; 3], axis: u8, angle_deg: f32) -> [f32; 3] {
    let angle = angle_deg.to_radians();
    let (sin, cos) = angle.sin_cos();
    let x = point[0] - origin[0];
    let y = point[1] - origin[1];
    let z = point[2] - origin[2];
    let (rx, ry, rz) = match axis {
        0 => (x, y * cos - z * sin, y * sin + z * cos),
        1 => (x * cos + z * sin, y, -x * sin + z * cos),
        _ => (x * cos - y * sin, x * sin + y * cos, z),
    };
    [rx + origin[0], ry + origin[1], rz + origin[2]]
}

fn rotate_around_center(point: [f32; 3], x_deg: f32, y_deg: f32) -> [f32; 3] {
    let mut p = point;
    let center = [8.0, 8.0, 8.0];
    if x_deg != 0.0 {
        p = rotate_point(p, center, 0, x_deg);
    }
    if y_deg != 0.0 {
        p = rotate_point(p, center, 1, -y_deg);
    }
    p
}

fn face_corners(face: u8, from: [f32; 3], to: [f32; 3]) -> [[f32; 3]; 4] {
    let (x1, y1, z1) = (from[0], from[1], from[2]);
    let (x2, y2, z2) = (to[0], to[1], to[2]);
    match face {
        0 => [[x1, y1, z1], [x1, y1, z2], [x2, y1, z2], [x2, y1, z1]],
        1 => [[x1, y2, z1], [x2, y2, z1], [x2, y2, z2], [x1, y2, z2]],
        2 => [[x2, y1, z1], [x1, y1, z1], [x1, y2, z1], [x2, y2, z1]],
        3 => [[x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2]],
        4 => [[x1, y1, z1], [x1, y1, z2], [x1, y2, z2], [x1, y2, z1]],
        _ => [[x2, y1, z2], [x2, y1, z1], [x2, y2, z1], [x2, y2, z2]],
    }
}

fn default_face_uv(face: u8, point: [f32; 3]) -> [f32; 2] {
    let (x, y, z) = (point[0], point[1], point[2]);
    match face {
        0 => [x, z],
        1 => [x, 16.0 - z],
        2 => [16.0 - x, 16.0 - y],
        3 => [x, 16.0 - y],
        4 => [z, 16.0 - y],
        _ => [16.0 - z, 16.0 - y],
    }
}

fn rotate_uv(uv: [f32; 2], rotation: i32) -> [f32; 2] {
    let mut u = uv[0];
    let mut v = uv[1];
    match rotation.rem_euclid(360) {
        90 => {
            let t = u;
            u = v;
            v = 1.0 - t;
        }
        180 => {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        270 => {
            let t = u;
            u = 1.0 - v;
            v = t;
        }
        _ => {}
    }
    [u, v]
}

impl ChunkMesh {
    /// Build the mesh for one chunk using the model library. Neighboring blocks
    /// are fetched through `world`, so this also works for partially loaded
    /// chunks (neighbors generate on demand).
    pub fn build(world: &mut World, library: &mut ModelLibrary, chunk_pos: ChunkPos) -> Self {
        let origin_x = chunk_pos.x << 4;
        let origin_z = chunk_pos.z << 4;
        let mut mesh = ChunkMesh { pos: chunk_pos, solid: Vec::new(), cutout: Vec::new(), translucent: Vec::new() };
        // Snapshot the registry-independent state list to avoid borrowing
        // conflicts while querying neighbors.
        let mut states = vec![0u16; 16 * WORLD_HEIGHT * 16];
        for y in 0..WORLD_HEIGHT {
            for z in 0..16 {
                for x in 0..16 {
                    let state = world.get_block(BlockPos::new(origin_x + x as i32, y as i32, origin_z + z as i32));
                    states[(y * 16 + z) * 16 + x] = state.raw();
                }
            }
        }
        // Cache resolved model refs per state id within this chunk build.
        let mut resolved_cache: HashMap<u16, Vec<VariantModel>> = HashMap::new();
        for y in 0..WORLD_HEIGHT {
            for z in 0..16 {
                for x in 0..16 {
                    let state = BlockStateId(states[(y * 16 + z) * 16 + x]);
                    if world.registry.is_air(state) {
                        continue;
                    }
                    let block_name = world.registry.block_name(state.block_id()).unwrap_or("").to_string();
                    if matches!(block_name.as_str(), "water" | "flowing_water" | "lava" | "flowing_lava") {
                        let is_lava = block_name.contains("lava");
                        let meta = state.meta();
                        let level = meta & 7;
                        let height = if meta >= 8 || level == 0 { 1.0 } else { (8 - level) as f32 / 8.0 };
                        let top_tex = if is_lava { "blocks/lava_still" } else { "blocks/water_still" };
                        let side_tex = if is_lava { "blocks/lava_flow" } else { "blocks/water_flow" };
                        let top_id = library.texture_index.get(top_tex).copied().unwrap_or(library.missing_texture);
                        let side_id = library.texture_index.get(side_tex).copied().unwrap_or(library.missing_texture);
                        let world_pos = BlockPos::new(origin_x + x as i32, y as i32, origin_z + z as i32);
                        let sky = world.sky_light(world_pos);
                        let block_light = world.block_light(world_pos);
                        let packed_light = (sky.clamp(0, 15) << 4) | block_light.clamp(0, 15);
                        let mut verts: Vec<MeshVertex> = Vec::with_capacity(24);
                        for face in 0..6u8 {
                            let dir = FACE_DIRS[face as usize];
                            let neighbor = world.get_block(world_pos.offset(dir[0], dir[1], dir[2]));
                            let neighbor_name = world.registry.block_name(neighbor.block_id()).unwrap_or("");
                            let same_fluid = matches!(neighbor_name, "water" | "flowing_water") == !is_lava
                                && matches!(neighbor_name, "water" | "flowing_water" | "lava" | "flowing_lava");
                            let opaque = world.registry.is_solid(neighbor)
                                && world.registry.block(neighbor.block_id()).is_some_and(|b| b.full_block);
                            if same_fluid || opaque {
                                continue;
                            }
                            let light_pos = world_pos.offset(dir[0], dir[1], dir[2]);
                            let f_sky = world.sky_light(light_pos);
                            let f_block = world.block_light(light_pos);
                            let packed_light = (f_sky.clamp(0, 15) << 4) | f_block.clamp(0, 15);
                            let corners = face_corners(face, [0.0, 0.0, 0.0], [1.0, height, 1.0]);
                            let texture = if face == 1 { top_id } else if face == 0 { top_id } else { side_id };
                            let shade = match face {
                                1 => 255,
                                0 => 128,
                                2 | 3 => 204,
                                _ => 153,
                            };
                            for corner in corners {
                                let uv = default_face_uv(face, [corner[0] * 16.0, corner[1] * 16.0, corner[2] * 16.0]);
                                verts.push(MeshVertex {
                                    pos: [x as f32 + corner[0], y as f32 + corner[1], z as f32 + corner[2]],
                                    uv,
                                    normal: [dir[0] as i8, dir[1] as i8, dir[2] as i8],
                                    texture,
                                    light: packed_light,
                                    shade,
                                    tint: 0,
                                });
                            }
                        }
                        if is_lava {
                            mesh.solid.extend_from_slice(&verts);
                        } else {
                            mesh.translucent.extend_from_slice(&verts);
                        }
                        continue;
                    }
                    if block_name == "portal" {
                        let portal_id = library.texture_index.get("blocks/portal").copied().unwrap_or(library.missing_texture);
                        let world_pos = BlockPos::new(origin_x + x as i32, y as i32, origin_z + z as i32);
                        let packed_light = (world.sky_light(world_pos).clamp(0, 15) << 4) | world.block_light(world_pos).clamp(0, 15);
                        for face in 0..6u8 {
                            let dir = FACE_DIRS[face as usize];
                            let neighbor = world.get_block(world_pos.offset(dir[0], dir[1], dir[2]));
                            if world.registry.block(neighbor.block_id()).is_some_and(|b| b.full_block) {
                                continue;
                            }
                            for corner in face_corners(face, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]) {
                                let uv = default_face_uv(face, [corner[0] * 16.0, corner[1] * 16.0, corner[2] * 16.0]);
                                mesh.translucent.push(MeshVertex {
                                    pos: [x as f32 + corner[0], y as f32 + corner[1], z as f32 + corner[2]],
                                    uv,
                                    normal: [dir[0] as i8, dir[1] as i8, dir[2] as i8],
                                    texture: portal_id,
                                    light: packed_light,
                                    shade: 255,
                                    tint: 0,
                                });
                            }
                        }
                        continue;
                    }
                    let render_layer = world
                        .registry
                        .block(state.block_id())
                        .and_then(|b| b.render_layer.clone())
                        .unwrap_or_else(|| "SOLID".to_string());
                    let variant_models = resolved_cache
                        .entry(state.raw())
                        .or_insert_with(|| library.resolved_models_for_state(&world.registry, state))
                        .clone();
                    if variant_models.is_empty() {
                        continue;
                    }
                    let world_pos = BlockPos::new(origin_x + x as i32, y as i32, origin_z + z as i32);
                    for variant in &variant_models {
                        let Some(model) = library.models.get(&variant.model).cloned() else { continue; };
                        for element in &model.elements {
                            for (face_index, face) in &element.faces {
                                let face_index = *face_index;
                                // Cull faces hidden behind an opaque neighbor.
                                if let Some(cull) = face.cullface {
                                    let dir = FACE_DIRS[cull as usize];
                                    let neighbor = world.get_block(world_pos.offset(dir[0], dir[1], dir[2]));
                                    if world.registry.is_solid(neighbor) {
                                        // Only cull against blocks that render as full
                                        // cubes; this approximates vanilla's
                                        // `shouldSideBeRendered`.
                                        if world.registry.block(neighbor.block_id()).is_some_and(|b| b.full_block) {
                                            continue;
                                        }
                                    }
                                }
                                let texture_name = if let Some(key) = face.texture.strip_prefix('#') {
                                    model.textures.get(key).cloned()
                                } else {
                                    Some(face.texture.clone())
                                };
                                let texture = texture_name
                                    .as_deref()
                                    .and_then(|name| library.texture_index.get(name).copied())
                                    .unwrap_or(library.missing_texture);
                                let mut corners = face_corners(face_index, element.from, element.to);
                                if let Some(rotation) = element.rotation {
                                    for corner in corners.iter_mut() {
                                        *corner = rotate_point(*corner, rotation.origin, rotation.axis, rotation.angle);
                                    }
                                }
                                for corner in corners.iter_mut() {
                                    *corner = rotate_around_center(*corner, variant.x, variant.y);
                                }
                                let normal = FACE_DIRS[face_index as usize];
                                // Sample light in the air cell in front of the face
                                // (the block's own cell is opaque and has sky light 0).
                                let light_pos = world_pos.offset(normal[0], normal[1], normal[2]);
                                let neighbor_state = world.get_block(light_pos);
                                let sample_pos = if world.registry.is_solid(neighbor_state) && world.registry.block(neighbor_state.block_id()).is_some_and(|b| b.full_block) {
                                    world_pos
                                } else {
                                    light_pos
                                };
                                let sky = world.sky_light(sample_pos);
                                let block_light = world.block_light(sample_pos);
                                let packed_light = (sky.clamp(0, 15) << 4) | block_light.clamp(0, 15);
                                let mut verts = Vec::with_capacity(4);
                                for corner in corners {
                                    let mut uv = default_face_uv(face_index, corner);
                                    if let Some(uv_box) = face.uv {
                                        let pu = uv[0] / 16.0;
                                        let pv = uv[1] / 16.0;
                                        uv = [
                                            (uv_box[0] + pu * (uv_box[2] - uv_box[0])) / 16.0,
                                            (uv_box[1] + pv * (uv_box[3] - uv_box[1])) / 16.0,
                                        ];
                                    }
                                    uv = rotate_uv(uv, face.rotation);
                                    // Slight face-direction shade like vanilla's
                                    // fixed directional light (up brightest, down darkest).
                                    let face_shade = match face_index {
                                        1 => 1.0,
                                        0 => 0.5,
                                        2 | 3 => 0.8,
                                        _ => 0.6,
                                    };
                                    let shade = if face.shade { (255.0 * face_shade) as u8 } else { 255 };
                                    verts.push(MeshVertex {
                                        pos: [x as f32 + corner[0] / 16.0, y as f32 + corner[1] / 16.0, z as f32 + corner[2] / 16.0],
                                        uv,
                                        normal: [normal[0] as i8, normal[1] as i8, normal[2] as i8],
                                        texture,
                                        light: packed_light,
                                        shade,
                                        tint: face.tintindex,
                                    });
                                }
                                let layer = if render_layer.contains("TRANSLUCENT") || matches!(block_name.as_str(), "water" | "flowing_water" | "ice" | "frosted_ice" | "portal" | "slime" | "stained_glass" | "stained_glass_pane") {
                                    if render_layer == "CUTOUT" || render_layer == "CUTOUT_MIPPED" {
                                        &mut mesh.cutout
                                    } else {
                                        &mut mesh.translucent
                                    }
                                } else if render_layer.starts_with("CUTOUT") || matches!(block_name.as_str(), "leaves" | "leaves2" | "tallgrass" | "yellow_flower" | "red_flower" | "double_plant" | "glass" | "glass_pane" | "torch" | "redstone_torch" | "unlit_redstone_torch" | "web" | "iron_bars" | "vine") {
                                    &mut mesh.cutout
                                } else {
                                    &mut mesh.solid
                                };
                                layer.extend_from_slice(&verts);
                            }
                        }
                    }
                }
            }
        }
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn models_load_and_resolve_legacy_states() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let mut library = ModelLibrary::load_from_dir(Path::new(&root)).unwrap();
        assert_eq!(library.models.len(), 1595);
        assert_eq!(library.blockstates.len(), 407);
        // Direct models.
        for (name, edge_face_count) in [("stone", 6usize), ("cobblestone", 6), ("furnace", 6), ("torch", 3 * 2 + 4)] {
            let _ = edge_face_count;
            let id = registry.block_id(name).unwrap();
            let state = registry.state_for(id, 0);
            let models = library.resolved_models_for_state(&registry, state);
            assert!(!models.is_empty(), "no model for {name}");
            assert!(library.models.contains_key(&models[0].model), "missing model {} for {name}", models[0].model);
        }
        // Variant-renamed blocks.
        let log = registry.block_id("log").unwrap();
        // meta 4 = oak log axis=x
        let log_state = registry.state_for(log, 4);
        let log_models = library.resolved_models_for_state(&registry, log_state);
        assert!(log_models[0].model.contains("oak_log"), "got {:?}", log_models);
        let planks = registry.block_id("planks").unwrap();
        let planks_models = library.resolved_models_for_state(&registry, registry.state_for(planks, 4));
        assert_eq!(planks_models[0].model, "block/acacia_planks");
        let wool = registry.block_id("wool").unwrap();
        let wool_models = library.resolved_models_for_state(&registry, registry.state_for(wool, 14));
        assert_eq!(wool_models[0].model, "block/red_wool");
        let slab = registry.block_id("stone_slab").unwrap();
        let slab_models = library.resolved_models_for_state(&registry, registry.state_for(slab, 0));
        assert_eq!(slab_models[0].model, "block/half_slab_stone");
        let stairs = registry.block_id("oak_stairs").unwrap();
        let stair_models = library.resolved_models_for_state(&registry, registry.state_for(stairs, 0));
        assert!(!stair_models.is_empty());
        // Multipart blocks (fence/vine/etc.).
        let mut resolved_count = 0;
        for block in registry_blocks(&registry) {
            let state = block.default_state;
            if library.blockstate_path(&registry, state).is_some() {
                resolved_count += 1;
            }
        }
        assert!(resolved_count > 200, "resolved only {resolved_count} of 254 blocks; missing {:?}", library.unresolved_blocks.len());
    }

    fn registry_blocks(registry: &Registry) -> Vec<&crate::registry::BlockDef> {
        (0..=255u16).filter_map(|id| registry.block(id)).collect()
    }

    #[test]
    fn chunk_mesh_emits_faces_and_culls_neighbors() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let mut library = ModelLibrary::load_from_dir(Path::new(&root)).unwrap();
        let mut world = World::new(registry, 7, 0);
        let stone = world.registry.block_id("stone").unwrap();
        // Clear a small volume in chunk (0,0) high above terrain.
        for y in 100..110 {
            for z in 0..4 {
                for x in 0..4 {
                    world.set_block(BlockPos::new(x, y, z), BlockStateId::AIR);
                }
            }
        }
        world.set_block(BlockPos::new(0, 100, 0), BlockStateId::from_parts(stone, 0));
        let mesh_one = ChunkMesh::build(&mut world, &mut library, ChunkPos::new(0, 0));
        let near = |v: &MeshVertex, max_x: f32| v.pos[0] <= max_x + 0.001 && v.pos[1] >= 99.999 && v.pos[1] <= 101.001 && v.pos[2] <= 1.001;
        let stone_verts_one = mesh_one.solid.iter().filter(|v| near(v, 1.0)).count();
        assert_eq!(stone_verts_one, 24, "single isolated cube has 6 faces * 4 vertices");
        // Two adjacent stone blocks: 2 * 6 - 2 shared faces = 10 faces = 40 verts.
        world.set_block(BlockPos::new(1, 100, 0), BlockStateId::from_parts(stone, 0));
        let mesh_two = ChunkMesh::build(&mut world, &mut library, ChunkPos::new(0, 0));
        let stone_verts_two = mesh_two.solid.iter().filter(|v| near(v, 2.0)).count();
        assert_eq!(stone_verts_two, 40, "two adjacent cubes cull their shared face");
        let textured = mesh_two.solid.iter().filter(|v| near(v, 2.0)).all(|v| v.texture != library.missing_texture);
        assert!(textured, "stone faces resolve to real textures");
    }
}
