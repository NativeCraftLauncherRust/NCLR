//! Read one immutable profile from the signed version module, never from player mods.
//! Each embedded framework owns its own OnceLock. Activate only after WASM admission.
use horizon_protocol::adapter::pre_config::{self, pack_layouts::Layouts};
use horizon_world::living_air::ClimbMotion;
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read, path::Path, sync::OnceLock};

use horizon_protocol::adapter::pre_config::pack_layouts::Fields;
use horizon_world::worldgen::version_overlays::{self, Bundles};
use horizon_core::nbt::{Compound, JavaString, Tag};

#[path = "registry_snapshot.rs"]
mod registry_aliases;

/// Apply the active version package's aliases to one registry's ordered ids.
/// The host adapts its registry entries to strings and retains payloads locally.
pub fn apply_registry_aliases<T>(wire: i32, registry: &str, entries: &mut [T], id: impl Fn(&T) -> &str, set_id: impl FnMut(&mut T, String)) -> Result<(), String> {
    let Some(aliases) = protocol(wire).and_then(|p| p.registry_aliases.get(registry)) else {
        return Ok(());
    };
    registry_aliases::apply_entries(entries, aliases, id, set_id)
}

use registry_aliases::valid_id;

/// Resolve an unknown saved tick id through the active core's admitted profile.
/// Native mod ids take precedence. The disk representation remains unchanged.
pub fn saved_tick_id(registry: &str, name: &str, lookup: impl Fn(&str) -> Option<u32>) -> Option<u32> {
    registry_aliases::resolve_saved_id(
        ACTIVE.get().and_then(|p| p.saved_tick_aliases.get(registry)), name, lookup,
    )
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NbtTransform {
    pub scope: String,
    pub name: String,
    #[serde(default)]
    pub read: Vec<NbtOp>,
    #[serde(default)]
    pub write: Vec<NbtOp>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NbtOp {
    pub from: String,
    pub to: String,
    #[serde(rename = "type")]
    pub kind: String,
}

fn valid_nbt_path(path: &str) -> bool {
    let parts: Vec<_> = path.split('.').collect();
    !path.is_empty() && parts.len() <= 8 && parts.iter().all(|p| {
        !p.is_empty() && p.len() <= 64 && p.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    })
}

fn nbt_parent<'a>(root: &'a mut Tag, path: &str) -> Option<(&'a mut Compound, JavaString)> {
    let mut parts = path.split('.').peekable();
    let leaf = JavaString::from(parts.next_back()?);
    let mut node = root;
    for part in parts {
        node = match node {
            Tag::Compound(map) => map.get_mut(&JavaString::from(part))?,
            _ => return None,
        };
    }
    match node { Tag::Compound(map) => Some((map, leaf)), _ => None }
}

fn apply_nbt_ops(root: &mut Tag, ops: &[NbtOp]) -> Result<(), String> {
    let mut candidate = root.clone();
    apply_nbt_ops_in_place(&mut candidate, ops)?;
    *root = candidate;
    Ok(())
}

fn apply_nbt_ops_in_place(root: &mut Tag, ops: &[NbtOp]) -> Result<(), String> {
    if ops.len() > 64 { return Err("too many NBT transform operations".into()); }
    for op in ops {
        if !valid_nbt_path(&op.from) || !valid_nbt_path(&op.to) { return Err("invalid NBT transform path".into()); }
        if !matches!(op.kind.as_str(), "rename" | "int_to_long" | "long_to_int_checked" | "string_to_string") {
            return Err("unsupported NBT transform type".into());
        }
        let value = nbt_parent(root, &op.from).and_then(|(map, key)| map.remove(&key));
        let Some(value) = value else { continue };
        let value = match op.kind.as_str() {
            "rename" => value,
            "int_to_long" => match value { Tag::Int(v) => Tag::Long(i64::from(v)), _ => return Err("NBT int_to_long type mismatch".into()) },
            "long_to_int_checked" => match value { Tag::Long(v) if i32::try_from(v).is_ok() => Tag::Int(v as i32), _ => return Err("NBT long_to_int_checked overflow or type mismatch".into()) },
            "string_to_string" => match value { Tag::String(v) => Tag::String(v), _ => return Err("NBT string type mismatch".into()) },
            _ => unreachable!(),
        };
        let Some((map, key)) = nbt_parent(root, &op.to) else { return Err("NBT transform destination missing".into()) };
        if map.contains_key(&key) { return Err("NBT transform destination already exists".into()); }
        map.insert(key, value);
    }
    Ok(())
}

fn apply_nbt_transform(scope: &str, name: &str, data: Tag, write: bool) -> Tag {
    let Some(profile) = ACTIVE.get() else { return data };
    let Some(spec) = profile.nbt_transforms.iter().find(|t| t.scope == scope && t.name == name) else { return data };
    let mut candidate = data.clone();
    let ops = if write { &spec.write } else { &spec.read };
    if apply_nbt_ops(&mut candidate, ops).is_ok() { candidate } else { data }
}

pub fn validate_nbt_transforms(transforms: &[NbtTransform]) -> Result<(), String> {
    use std::collections::BTreeSet;
    if transforms.len() > 128 { return Err("too many NBT transforms".into()); }
    let mut seen = BTreeSet::new();
    for spec in transforms {
        if !matches!(spec.scope.as_str(), "world_saved_data" | "chunk")
            || spec.name.is_empty() || spec.name.len() > 128
            || (spec.scope == "chunk" && spec.name != "root")
            || !seen.insert((spec.scope.as_str(), spec.name.as_str()))
        { return Err("invalid or duplicate NBT transform profile".into()); }
        for ops in [&spec.read, &spec.write] {
            if ops.len() > 64 { return Err("too many NBT transform operations".into()); }
            for op in ops {
                if !valid_nbt_path(&op.from) || !valid_nbt_path(&op.to)
                    || !matches!(op.kind.as_str(), "rename" | "int_to_long" | "long_to_int_checked" | "string_to_string")
                { return Err("invalid NBT transform operation".into()); }
            }
        }
    }
    Ok(())
}

pub fn transform_saved_data_read(name: &str, data: Tag) -> Tag { apply_nbt_transform("world_saved_data", name, data, false) }
pub fn transform_saved_data_write(name: &str, data: Tag) -> Tag { apply_nbt_transform("world_saved_data", name, data, true) }
pub fn transform_chunk_read(data: Tag) -> Tag { apply_nbt_transform("chunk", "root", data, false) }
pub fn transform_chunk_write(data: Tag) -> Tag { apply_nbt_transform("chunk", "root", data, true) }
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Render {
    matrix: [[f32; 3]; 3],
    pub distance: f32,
    pub sky: f32,
    pub cloud: f32,
}
impl Default for Render {
    fn default() -> Self {
        Self {
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            distance: 1.,
            sky: 1.,
            cloud: 1.,
        }
    }
}
impl Render {
    pub fn tint(&self, color: &mut [f32; 4]) {
        let [r, g, b, _] = *color;
        for (dst, m) in color.iter_mut().zip(self.matrix) {
            *dst = (m[0] * r + m[1] * g + m[2] * b).clamp(0., 1.);
        }
    }
}
pub fn render() -> Option<&'static Render> {
    ACTIVE.get()?.render.as_ref()
}
const ENTRY: &str = "assets/nclr_runtime/runtime-v2.json";
const LIMIT: u64 = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    logic_hooks: Vec<String>,
    metal_recovery: Option<version_overlays::Recovery>,
    #[serde(default)]
    draw_rules: version_overlays::Rules,
    metal_device: Option<(String, String, String)>,
    #[serde(default)]
    post_commands: version_overlays::Commands,
    metal_surface: Option<(String, u32)>,
    pixel_program: Option<version_overlays::Program>,
    #[serde(default)]
    terrain_programs: version_overlays::Terrain,
    gpu_sampler: Option<(String, String, String)>,
    #[serde(default)]
    octave_samplers: version_overlays::Octaves,
    gpu_kernel: Option<[f32; 9]>,
    #[serde(default)]
    warped_noise: version_overlays::Warps,
    #[serde(default)]
    gpu_post: version_overlays::Light,
    #[serde(default)]
    noise_layers: version_overlays::Layers,
    #[serde(default)]
    density: version_overlays::Density,
    #[serde(default)]
    lightmap: version_overlays::Light,
    schema: u32,
    render: Option<Render>,
    #[serde(default)]
    worldgen: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    core_protocol: i32,
    #[serde(default)]
    saved_tick_aliases: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    nbt_transforms: Vec<NbtTransform>,
    #[serde(default)]
    gameplay: Gameplay,
    #[serde(default)]
    protocols: Vec<Protocol>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gameplay {
    pub hive_capacity: Option<usize>,
    pub berry_pricks: Option<bool>,
    pub peaceful_regeneration: Option<bool>,
    pub heal_ticks: Option<i32>,
    pub food_ticks: Option<i32>,
    pub heal_amount: Option<f32>,
    pub villager_food: BTreeMap<String, i32>,
    pub villager_pickup: BTreeMap<String, bool>,
    pub weapon_bonus: BTreeMap<String, f64>,
    pub strength_factor: Option<f64>,
    pub weakness_penalty: Option<f64>,
    pub climb_horizontal: Option<f64>,
    pub climb_descent: Option<f64>,
    pub climb_ascent: Option<f64>,
    pub climb_collision: Option<bool>,
}

impl Gameplay {
    fn validate(&self) -> Result<(), String> {
        let good_id = |id: &String| {
            id.len() <= 128
                && id.split_once(':').is_some_and(|(a, b)| {
                    !a.is_empty()
                        && !b.is_empty()
                        && !b.contains(':')
                        && id.bytes().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.:-/".contains(&c)
                        })
                })
        };
        if !(1..=64).contains(&self.hive_capacity.unwrap_or(3))
            || [self.heal_ticks, self.food_ticks]
                .into_iter()
                .flatten()
                .any(|t| !(1..=12000).contains(&t))
            || !(0.0..=20.0).contains(&self.heal_amount.unwrap_or(1.0))
            || [self.climb_horizontal, self.climb_descent, self.climb_ascent]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=2.0).contains(&v))
            || [self.strength_factor, self.weakness_penalty]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=10.0).contains(&v))
            || self.villager_food.values().any(|v| !(0..=64).contains(v))
            || self
                .weapon_bonus
                .values()
                .any(|v| !(0.0..=128.0).contains(v))
            || !self
                .weapon_bonus
                .keys()
                .chain(self.villager_food.keys())
                .chain(self.villager_pickup.keys())
                .all(good_id)
        {
            return Err("invalid version gameplay rules".into());
        }
        Ok(())
    }
    pub fn climb(&self, mut motion: ClimbMotion) -> ClimbMotion {
        if let Some(v) = self.climb_horizontal {
            motion.horizontal_limit = v;
        }
        if let Some(v) = self.climb_descent {
            motion.max_fall_speed = v;
        }
        if let Some(v) = self.climb_ascent {
            motion.climb_up_speed = v;
        }
        if let Some(v) = self.climb_collision {
            motion.climb_on_collision = v;
        }
        motion
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    wire: i32,
    framing: Option<String>,
    compression: Option<(String, u8)>,
    run_codec: Option<(u8, Vec<(String, u8)>)>,
    #[serde(default)]
    pub(crate) registry_aliases: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    incoming_fields: Fields,
    #[serde(default)]
    outgoing_fields: Fields,
    same_layout_as: Option<i32>,
    pub label: Option<String>,
    pub chat_limit: Option<usize>,
    pub local_chunk_center: Option<bool>,
    pub allow_transfer: Option<bool>,
    #[serde(default)]
    incoming: Vec<(String, u16)>,
    #[serde(default)]
    outgoing: Vec<(String, u16)>,
    #[serde(default)]
    incoming_swaps: Vec<(i32, i32)>,
    #[serde(default)]
    outgoing_swaps: Vec<(i32, i32)>,
}

type Dispatch = Box<dyn Fn(&str, [f64; 5], f64) -> f64 + Send + Sync>;
pub fn evaluate(name: &str, base: f64, args: [f64; 4], limit: f64) -> f64 {
    let Some(call) = ACTIVE.get().and_then(|p| p.dispatch.as_ref()) else {
        return base;
    };
    call(name, [base, args[0], args[1], args[2], args[3]], limit)
}
#[derive(Default)]
struct Profile {
    saved_tick_aliases: BTreeMap<String, BTreeMap<String, String>>,
    nbt_transforms: Vec<NbtTransform>,
    names: Vec<String>,
    dispatch: Option<Dispatch>,
    food: Option<Box<dyn Fn(FoodInput, FoodQueries) -> Option<FoodOutput> + Send + Sync>>,
    render: Option<Render>,
    gameplay: Gameplay,
    protocols: BTreeMap<i32, Protocol>,
}
pub struct Pending(
    Profile,
    Layouts,
    Bundles,
    u32,
    version_overlays::Algorithms,
    Vec<u8>,
    Vec<u8>,
);
static ACTIVE: OnceLock<Profile> = OnceLock::new();
static DEFAULTS: std::sync::LazyLock<Gameplay> = std::sync::LazyLock::new(Gameplay::default);

pub fn rules() -> &'static Gameplay {
    ACTIVE.get().map(|p| &p.gameplay).unwrap_or(&DEFAULTS)
}
pub fn protocol(wire: i32) -> Option<&'static Protocol> {
    ACTIVE.get()?.protocols.get(&wire)
}

pub type FoodInput = (i32, f32, f32, i32, i32, i32);
pub type FoodQueries = (i32, i32, i32, f32);
pub type FoodOutput = (i32, f32, f32, i32, f32);

// Only non-regenerating ticks with no possible starvation callback.
// Commit all fields together. Otherwise let the native tick run once.
pub(crate) fn food_decay(data: &mut horizon_world::food::FoodData, mode: i32) -> bool {

    if data.food < 2 || data.food > 20 || !(4.0..=40.0).contains(&data.exhaustion)
        || data.exhaustion == 4.0 || !(0.0..=20.0).contains(&data.saturation) {
        return false;
    }
    let input = (data.food, data.saturation, data.exhaustion, data.timer,
        data.rules.saturated_regen_min_food, data.rules.natural_regen_min_food);
    let result = match ACTIVE.get() {
        Some(profile) => profile.food.as_ref().and_then(|call| call(input, (mode, 0, 0, 0.0))),
        None => crate::hunger::baseline_rules::food_step(input, mode),
    };
    let Some((food, sat, ex, 0, 0.0)) = result else { return false };
    if !(1..=data.food).contains(&food) || !(0.0..=data.saturation).contains(&sat)
        || !(0.0..data.exhaustion).contains(&ex) {
        return false;
    }
    data.food = food;
    data.saturation = sat;
    data.exhaustion = ex;
    data.timer = 0;
    true
}

impl Pending {
    pub fn bind_food<F>(&mut self, load: impl FnOnce(&[u8]) -> Result<F, String>) -> Result<(), String>
    where F: Fn(FoodInput, FoodQueries) -> Option<FoodOutput> + Send + Sync + 'static {
        if !self.6.is_empty() {
            self.0.food = Some(Box::new(load(&self.6)?));
            self.6 = Vec::new();
        }
        Ok(())
    }

    pub fn bind_logic<F>(
        &mut self,
        load: impl FnOnce(&[u8], &[String]) -> Result<F, String>,
    ) -> Result<(), String>
    where
        F: Fn(&str, [f64; 5], f64) -> f64 + Send + Sync + 'static,
    {
        if self.3 == 11 {
            self.0.dispatch = Some(Box::new(load(&self.5, &self.0.names)?));
            self.5 = Vec::new();
        }
        Ok(())
    }
    fn parse(data: &[u8]) -> Result<Self, String> {
        let doc: Document =
            serde_json::from_slice(data).map_err(|e| format!("version profile: {e}"))?;
        let mut hooks = std::collections::BTreeSet::new();
        if (doc.schema == 11) != (!doc.logic_hooks.is_empty())
            || doc.logic_hooks.iter().any(|s| {
                !matches!(
                    s.as_str(),
                    "heal" | "exhaustion" | "saturation" | "climb" | "attack" | "food_points"
                ) || !hooks.insert(s.clone())
            })
        {
            return Err("invalid logic hooks".into());
        }
        if !matches!(doc.schema, 2..=11)
            || (doc.schema < 10 && (doc.metal_recovery.is_some() || !doc.draw_rules.is_empty()))
            || (doc.schema < 9 && (doc.metal_device.is_some() || !doc.post_commands.is_empty()))
            || (doc.schema < 8
                && (doc.metal_surface.is_some()
                    || doc.pixel_program.is_some()
                    || !doc.terrain_programs.is_empty()))
            || (doc.schema < 7 && (doc.gpu_sampler.is_some() || !doc.octave_samplers.is_empty()))
            || (doc.schema < 6 && (doc.gpu_kernel.is_some() || !doc.warped_noise.is_empty()))
            || (doc.schema < 5 && (!doc.noise_layers.is_empty() || !doc.gpu_post.is_empty()))
            || (doc.schema < 4 && (!doc.density.is_empty() || !doc.lightmap.is_empty()))
            || (doc.schema == 2 && (doc.render.is_some() || !doc.worldgen.is_empty()))
            || doc.core_protocol != horizon_protocol::PROTOCOL_VERSION
            || doc.protocols.len() > 128
        {
            return Err("unsupported version profile".into());
        }
        doc.gameplay.validate()?;
        if doc.schema < 3 && !doc.saved_tick_aliases.is_empty() {
            return Err("saved tick aliases require schema 3".into());
        }
        for (registry, aliases) in &doc.saved_tick_aliases {
            if !matches!(registry.as_str(), "minecraft:block" | "minecraft:fluid")
                || aliases.len() > 4096
                || aliases.iter().any(|(a, b)| a == b || !valid_id(a) || !valid_id(b))
            {
                return Err("invalid saved tick aliases".into());
            }
        }
        if doc.schema < 3 && !doc.nbt_transforms.is_empty() {
            return Err("NBT transforms require schema 3".into());
        }
        validate_nbt_transforms(&doc.nbt_transforms)?;
        for (key, chain) in &doc.density {
            if !valid_id(key)
                || !(key.starts_with("minecraft:") || key.starts_with("nclr_runtime:"))
                || chain
                    .iter()
                    .any(|(_, arg)| arg.as_str().is_some_and(|s| !valid_id(s)))
            {
                return Err("invalid density id".into());
            }
        }
        for (key, (src, x, z, ..)) in &doc.warped_noise {
            if !(key.starts_with("minecraft:") || key.starts_with("nclr_runtime:"))
                || ![key, src, x, z].into_iter().all(|id| valid_id(id))
            {
                return Err("invalid warp identifier".into());
            }
        }
        for (key, rows) in &doc.noise_layers {
            if !valid_id(key)
                || !(key.starts_with("minecraft:") || key.starts_with("nclr_runtime:"))
                || rows.iter().any(|(_, name, _, _, _)| !valid_id(name))
            {
                return Err("invalid noise id".into());
            }
        }
        for key in doc.octave_samplers.keys() {
            if !key.starts_with("nclr_runtime:")
                || !doc
                    .worldgen
                    .get("noises")
                    .is_some_and(|n| n.contains_key(key))
            {
                return Err("missing version noise".into());
            }
        }
        for (id, p) in &doc.terrain_programs {
            if !valid_id(id) || !(id.starts_with("minecraft:") || id.starts_with("nclr_runtime:")) {
                return Err("invalid terrain target".into());
            }
            for (op, arg) in p {
                if op == "noise"
                    && !arg.as_str().is_some_and(|name| {
                        valid_id(name)
                            && name.starts_with("nclr_runtime:")
                            && doc
                                .worldgen
                                .get("noises")
                                .is_some_and(|n| n.contains_key(name))
                    })
                {
                    return Err("missing program noise".into());
                }
            }
        }
        let programs = version_overlays::Programs::checked(
            doc.metal_surface,
            doc.pixel_program,
            doc.terrain_programs,
        )?;
        let algorithms = version_overlays::Algorithms::checked(doc.density, doc.lightmap)?
            .extend(doc.noise_layers, doc.gpu_post)?
            .filters(doc.gpu_kernel, doc.warped_noise)?
            .native(doc.gpu_sampler, doc.octave_samplers)?
            .programs(programs)
            .device(
                version_overlays::DevicePlan::checked(doc.metal_device, doc.post_commands)?
                    .with_recovery(doc.metal_recovery, doc.draw_rules)?,
            );
        if let Some(r) = &doc.render {
            if ![r.distance, r.sky, r.cloud]
                .iter()
                .all(|n| (0.25..=2.).contains(n))
                || !r.matrix.iter().flatten().all(|n| (-2.0..=2.).contains(n))
            {
                return Err("invalid render profile".into());
            }
        }
        let mut bundles = Bundles::new();
        for (name, rows) in doc.worldgen {
            if !matches!(
                name.as_str(),
                "features"
                    | "placed_features"
                    | "noises"
                    | "densities"
                    | "carvers"
                    | "structures"
                    | "structure_sets"
                    | "template_pools"
                    | "processor_lists"
                    | "biomes"
                    | "biome_tags"
                    | "block_tags"
                    | "fluid_tags"
                    | "feature_tags"
                    | "settings"
                    | "rules"
            ) {
                return Err("unknown worldgen registry".into());
            }
            for (id, value) in rows {
                if !valid_id(&id)
                    || !(id.starts_with("minecraft:")
                        || (name != "biomes" && id.starts_with("nclr_runtime:")))
                    || !value.is_object()
                {
                    return Err("invalid worldgen entry".into());
                }
                if doc.schema >= 7 && name == "noises" {
                    horizon_world::worldgen::decode_noise(&value.to_string())
                        .map_err(|_| format!("invalid noise {id}"))?;
                }
                bundles
                    .entry(name.clone())
                    .or_default()
                    .insert(id, value.to_string());
            }
        }

        let mut layouts = Layouts::default();
        let mut protocols = BTreeMap::new();
        for p in doc.protocols {
            let fields = !p.incoming_fields.is_empty() || !p.outgoing_fields.is_empty();
            if (fields || !p.registry_aliases.is_empty())
                && (doc.schema < 3 || p.wire < 764 || p.wire == 779)
            {
                return Err("unsupported v3 wire".into());
            }
            for (registry, aliases) in &p.registry_aliases {
                let mut seen = std::collections::BTreeSet::new();
                if !valid_id(registry)
                    || p.registry_aliases.len() > 64
                    || aliases.len() > 4096
                    || aliases
                        .iter()
                        .any(|(a, b)| a == b || !valid_id(a) || !valid_id(b) || !seen.insert(b.clone()))
                {
                    return Err("invalid registry alias".into());
                }
            }
            let max_chat = if p.wire < 315 { 100 } else { 256 };
            if (p.same_layout_as.is_none() && !pre_config::supported(p.wire))
                || protocols.contains_key(&p.wire)
                || p.chat_limit.is_some_and(|v| v == 0 || v > max_chat)
                || (p.allow_transfer == Some(true) && p.wire < 766)
                || p.label.as_ref().is_some_and(|s| {
                    s.is_empty() || s.len() > 64 || s.chars().any(char::is_control)
                })
            {
                return Err(format!("invalid protocol profile {}", p.wire));
            }
            if !p.incoming.is_empty() || !p.outgoing.is_empty() {
                layouts.add(p.wire, &p.incoming, &p.outgoing)?;
            }
            if let Some(base) = p.same_layout_as {
                if base != horizon_protocol::PROTOCOL_VERSION {
                    return Err("unknown base layout".into());
                }
                layouts.add_compatible(
                    p.wire,
                    p.label.as_deref().ok_or("missing release label")?,
                    &p.incoming_swaps,
                    &p.outgoing_swaps,
                )?;
            } else if fields || !p.incoming_swaps.is_empty() || !p.outgoing_swaps.is_empty() {
                layouts.add_modern(p.wire, &p.incoming_swaps, &p.outgoing_swaps)?;
            }
            if let Some(mode) = &p.framing {
                if doc.schema < 5 {
                    return Err("framing requires ABI 5".into());
                }
                layouts.framing(p.wire, mode)?;
            }
            if let Some((codec, level)) = &p.compression {
                if doc.schema < 6 {
                    return Err("compression requires ABI 6".into());
                }
                layouts.set_compression(p.wire, codec, *level)?;
            }
            if let Some((min, steps)) = &p.run_codec {
                if doc.schema < 7 || p.compression.is_some() {
                    return Err("conflicting compression profile".into());
                }
                layouts.set_runs(p.wire, *min, steps)?;
            }
            if fields {
                layouts.fields(
                    p.wire,
                    &p.incoming_fields,
                    &p.outgoing_fields,
                    doc.schema >= 4,
                )?;
            }
            protocols.insert(p.wire, p);
        }
        Ok(Self(
            Profile {
                names: doc.logic_hooks,
                saved_tick_aliases: doc.saved_tick_aliases,
                nbt_transforms: doc.nbt_transforms,
                dispatch: None,
                food: None,
                render: doc.render,
                gameplay: doc.gameplay,
                protocols,
            },
            layouts,
            bundles,
            doc.schema,
            algorithms,
            Vec::new(),
            Vec::new(),
        ))
    }

    pub fn ensure_inactive() -> Result<(), String> {
        if ACTIVE.get().is_some() {
            return Err("Restart required to change runtime".into());
        }
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let abi = if path.ends_with("runtime-v11.hmod") {
            11
        } else if path.ends_with("runtime-v10.hmod") {
            10
        } else if path.ends_with("runtime-v9.hmod") {
            9
        } else if path.ends_with("runtime-v8.hmod") {
            8
        } else if path.ends_with("runtime-v7.hmod") {
            7
        } else if path.ends_with("runtime-v6.hmod") {
            6
        } else if path.ends_with("runtime-v5.hmod") {
            5
        } else if path.ends_with("runtime-v4.hmod") {
            4
        } else if path.ends_with("runtime-v3.hmod") {
            3
        } else if path.ends_with("runtime-v2.hmod") {
            2
        } else {
            1
        };
        let entry = if abi == 11 {
            "assets/nclr_runtime/runtime-v11.json"
        } else if abi == 10 {
            "assets/nclr_runtime/runtime-v10.json"
        } else if abi == 9 {
            "assets/nclr_runtime/runtime-v9.json"
        } else if abi == 8 {
            "assets/nclr_runtime/runtime-v8.json"
        } else if abi == 7 {
            "assets/nclr_runtime/runtime-v7.json"
        } else if abi == 6 {
            "assets/nclr_runtime/runtime-v6.json"
        } else if abi == 5 {
            "assets/nclr_runtime/runtime-v5.json"
        } else if abi == 4 {
            "assets/nclr_runtime/runtime-v4.json"
        } else if abi == 3 {
            "assets/nclr_runtime/runtime-v3.json"
        } else {
            ENTRY
        };
        const LOGIC: &str = "assets/nclr_runtime/logic.wasm";
        const FOOD: &str = "assets/nclr_runtime/food_guest.wasm";
        let mut food = false;
        let mut modules = 0;
        let mut count = 0;
        for item in archive.file_names() {
            let name = item.map_err(|e| e.to_string())?;
            if name.eq_ignore_ascii_case(FOOD) {
                if food || abi != 11 || name.as_ref() != FOOD {
                    return Err("invalid food module entry".into());
                }
                food = true;
            }
            if name.eq_ignore_ascii_case(LOGIC) {
                if name.as_ref() != LOGIC {
                    return Err("invalid logic filename".into());
                }
                modules += 1;
            }
            if name.as_ref() == entry {
                count += 1;
            } else if name
                .to_ascii_lowercase()
                .starts_with("assets/nclr_runtime/runtime-")
            {
                return Err("unknown runtime entry".into());
            }
        }
        if modules != usize::from(abi == 11) {
            return Err("missing, duplicate or unexpected logic module".into());
        }
        if count == 0 && path.ends_with("runtime.hmod") {
            return Ok(None);
        }
        if count != 1 || abi == 1 {
            return Err("version pack ABI does not match profile".into());
        }
        let mut bytes = Vec::new();
        archive
            .by_name(entry)
            .map_err(|e| e.to_string())?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("version profile too large".into());
        }
        let mut pack = Self::parse(&bytes)?;
        if food {
            archive.by_name(FOOD).map_err(|e| e.to_string())?.take(65537)
                .read_to_end(&mut pack.6).map_err(|e| e.to_string())?;
            if !(8..=65536).contains(&pack.6.len()) {
                return Err("invalid food module size".into());
            }
        }
        if abi == 11 {
            archive
                .by_name(LOGIC)
                .map_err(|e| e.to_string())?
                .take(65537)
                .read_to_end(&mut pack.5)
                .map_err(|e| e.to_string())?;
            if !(8..=65536).contains(&pack.5.len()) {
                return Err("invalid logic size".into());
            }
        }
        if pack.3 != abi {
            return Err("wrong runtime schema".into());
        }
        Ok(Some(pack))
    }

    pub fn activate(self) -> Result<(), String> {
        if !self.6.is_empty() {
            return Err("unbound food module".into());
        }
        if self.3 == 11 && self.0.dispatch.is_none() {
            return Err("missing version logic".into());
        }
        if ACTIVE.get().is_some() {
            return Err("version profile already installed".into());
        }
        self.1.activate()?;
        version_overlays::install(self.2, self.4)?;
        ACTIVE
            .set(self.0)
            .map_err(|_| "version profile already installed".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nbt_destination_collision_rejects_without_overwriting() {
        let mut data = Tag::compound([("old", Tag::Int(7)), ("new", Tag::Int(9))]);
        let op = NbtOp { from: "old".into(), to: "new".into(), kind: "rename".into() };
        let original = data.clone();
        let mut candidate = data.clone();
        assert!(apply_nbt_ops(&mut candidate, &[op]).is_err());
        assert_eq!(candidate.get("new"), Some(&Tag::Int(9)));
        // The public read/write adapter commits a candidate only on success.
        assert_eq!(data, original);
        let op = NbtOp { from: "old".into(), to: "moved".into(), kind: "int_to_long".into() };
        assert!(apply_nbt_ops(&mut data, &[op]).is_ok());
        assert_eq!(data.get("moved"), Some(&Tag::Long(7)));
        assert_eq!(data.get("new"), Some(&Tag::Int(9)));
    }

    #[test]
    fn nbt_multi_step_failure_is_atomic() {
        let mut data = Tag::compound([("old", Tag::Int(7)), ("keep", Tag::String(JavaString::from("x"))) ]);
        let original = data.clone();
        let ops = [
            NbtOp { from: "old".into(), to: "moved".into(), kind: "int_to_long".into() },
            NbtOp { from: "keep".into(), to: "bad.child".into(), kind: "rename".into() },
        ];
        assert!(apply_nbt_ops(&mut data, &ops).is_err());
        assert_eq!(data, original);
    }

    #[test]
    fn profiles_are_checked_before_activation() {
        let parsed = Pending::parse(br#"{"schema":2,"core_protocol":779,"gameplay":{"heal_ticks":12},"protocols":[{"wire":47,"chat_limit":80}]}"#).unwrap();
        assert_eq!(parsed.0.gameplay.heal_ticks, Some(12));
        assert_eq!(parsed.0.protocols[&47].chat_limit, Some(80));
        assert_eq!(rules().heal_ticks, None);
        for bad in [
            r#""gameplay":{"food_ticks":0}"#,
            r#""gameplay":{"bad":1}"#,
            r#""protocols":[{"wire":47,"chat_limit":101}]"#,
            r#""protocols":[{"wire":47},{"wire":47}]"#,
            r#""protocols":[{"wire":99999}]"#,
            r#""protocols":[{"wire":47,"allow_transfer":true}]"#,
        ] {
            let data = format!(r#"{{"schema":2,"core_protocol":779,{bad}}}"#);
            assert!(Pending::parse(data.as_bytes()).is_err());
        }
        for aliases in [
            r#"{"a:b":{"a:c":"a:c"}}"#,
            r#"{"a:b":{"a:c":"a:d","a:e":"a:d"}}"#,
        ] {
            let data = format!(r#"{{"schema":3,"core_protocol":779,"protocols":[{{"wire":777,"registry_aliases":{aliases}}}]}}"#);
            assert!(Pending::parse(data.as_bytes()).is_err());
        }
        let too_many_registries = (0..65).map(|n| format!(r#""a:r{n}":{{}}"#)).collect::<Vec<_>>().join(",");
        let data = format!(r#"{{"schema":3,"core_protocol":779,"protocols":[{{"wire":777,"registry_aliases":{{{too_many_registries}}}}}]}}"#);
        assert!(Pending::parse(data.as_bytes()).is_err());
        let too_many_aliases = (0..4097).map(|n| format!(r#""a:s{n}":"a:t{n}""#)).collect::<Vec<_>>().join(",");
        let data = format!(r#"{{"schema":3,"core_protocol":779,"protocols":[{{"wire":777,"registry_aliases":{{"a:b":{{{too_many_aliases}}}}}}}]}}"#);
        assert!(Pending::parse(data.as_bytes()).is_err());
    }
}
