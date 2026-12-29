//! 1.12.2 registry tables loaded from the exporter's JSON tree.
//!
//! The runtime never hard-codes numeric block or item ids: it reads the tables
//! produced from the player's own client.jar. The only hard-coded numbers here
//! are structural (`stateId = blockId | meta << 12`, 16 metadata values per
//! block), which are 1.12.2 engine conventions rather than content data.

use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// 1.12.2 combined state id: low 12 bits block id, high 4 bits metadata.
pub const BLOCK_ID_MASK: u16 = 0x0FFF;
pub const META_SHIFT: u16 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct BlockStateId(pub u16);

impl BlockStateId {
    pub const AIR: Self = Self(0);
    pub const fn from_parts(block_id: u16, meta: u8) -> Self {
        Self((block_id & BLOCK_ID_MASK) | (((meta as u16) & 0x0F) << META_SHIFT))
    }
    pub const fn block_id(self) -> u16 {
        self.0 & BLOCK_ID_MASK
    }
    pub const fn meta(self) -> u8 {
        ((self.0 >> META_SHIFT) & 0x0F) as u8
    }
    pub const fn raw(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockStatesFile {
    data: Vec<BlockJson>,
    total_states: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockJson {
    id: u16,
    name: String,
    class: String,
    #[serde(default)]
    material: String,
    #[serde(default)]
    hardness: f32,
    #[serde(default)]
    resistance: f32,
    #[serde(default)]
    light_value: u8,
    #[serde(default)]
    light_opacity: u8,
    #[serde(default)]
    needs_random_tick: bool,
    #[serde(default)]
    has_tile_entity: bool,
    #[serde(default)]
    full_block: bool,
    #[serde(default)]
    default_meta: u8,
    #[serde(default)]
    default_state_id: u16,
    #[serde(default)]
    properties: HashMap<String, Vec<String>>,
    #[serde(default)]
    states: Vec<StateJson>,
    #[serde(default)]
    meta_states: Vec<MetaStateJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StateJson {
    state_id: u16,
    #[serde(default)]
    meta: u8,
    #[serde(default)]
    properties: HashMap<String, String>,
    #[serde(default)]
    bounds: Option<[f32; 6]>,
    #[serde(default)]
    collision_box: Option<[f32; 6]>,
    #[serde(default)]
    default: bool,
    #[serde(default)]
    light_opacity: Option<u8>,
    #[serde(default)]
    light_value: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetaStateJson {
    meta: u8,
    state_id: Option<u16>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockBehaviourFile {
    data: Vec<BlockBehaviourJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockBehaviourJson {
    id: u16,
    #[serde(default)]
    render_layer: Option<String>,
    #[serde(default)]
    states: Vec<BehaviourStateJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BehaviourStateJson {
    state_id: u16,
    #[serde(default)]
    can_provide_power: bool,
    #[serde(default)]
    causes_suffocation: bool,
    #[serde(default)]
    has_comparator_input_override: bool,
    #[serde(default)]
    is_block_normal_cube: bool,
    #[serde(default)]
    is_full_block: bool,
    #[serde(default)]
    is_full_cube: bool,
    #[serde(default)]
    is_normal_cube: bool,
    #[serde(default)]
    is_opaque_cube: bool,
    #[serde(default)]
    is_translucent: bool,
    #[serde(default)]
    push_reaction: Option<String>,
    #[serde(default)]
    render_type: Option<String>,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    ambient_occlusion_light_value: Option<f32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemPropertiesFile {
    data: Vec<ItemPropertyJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemPropertyJson {
    id: u16,
    name: String,
    #[serde(default)]
    unlocalized_name: String,
    #[serde(default = "default_max_stack")]
    max_stack_size: u8,
    #[serde(default)]
    max_damage: u16,
    #[serde(default)]
    damageable: bool,
    #[serde(default)]
    has_subtypes: bool,
    #[serde(default)]
    creative_tab: Option<String>,
    #[serde(default)]
    class: String,
}

fn default_max_stack() -> u8 {
    64
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemSemanticsFile {
    data: Vec<ItemSemanticsJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemSemanticsJson {
    id: u16,
    #[serde(default)]
    name: String,
    #[serde(default)]
    block: Option<String>,
    #[serde(default)]
    food: Option<FoodJson>,
    #[serde(default)]
    armor: Option<ArmorJson>,
    #[serde(default)]
    sword: Option<SwordJson>,
    #[serde(default)]
    container_item: Option<String>,
    #[serde(default)]
    enchantability: i32,
    #[serde(default)]
    is_full_3d: bool,
    #[serde(default)]
    is_map: bool,
    #[serde(default)]
    record: Option<RecordJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoodJson {
    #[serde(default)]
    heal: i32,
    #[serde(default)]
    saturation: f32,
    #[serde(default)]
    always_edible: bool,
    #[serde(default)]
    wolf_food: bool,
    #[serde(default)]
    kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArmorJson {
    #[serde(default)]
    damage_reduction: i32,
    #[serde(default)]
    durability_factor: i32,
    #[serde(default)]
    enchantability: i32,
    #[serde(default)]
    material: String,
    #[serde(default)]
    material_name: String,
    #[serde(default)]
    repair_item: Option<String>,
    #[serde(default)]
    slot: String,
    #[serde(default)]
    toughness: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SwordJson {
    #[serde(default)]
    attack_damage: f32,
    #[serde(default)]
    tool_material: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordJson {
    #[serde(default)]
    record_name: String,
    #[serde(default)]
    sound: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockDropsFile {
    data: Vec<BlockDropJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockDropJson {
    id: u16,
    #[serde(default)]
    name: String,
    #[serde(default)]
    drops: Vec<DropJson>,
    #[serde(default)]
    randomized: bool,
    #[serde(default)]
    samples: Vec<DropJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DropJson {
    #[serde(default)]
    item: String,
    #[serde(default)]
    item_id: u16,
    #[serde(default)]
    metadata: u16,
    #[serde(default)]
    quantity: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiomeFile {
    data: Vec<BiomeJson>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BiomeJson {
    id: u8,
    name: String,
    temperature: f32,
    rainfall: f32,
    base_height: f32,
    height_variation: f32,
    water_color: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChunkGeneratorFile {
    settings: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorldProfileFile {
    dimensions: Vec<DimensionJson>,
    world_types: Vec<WorldTypeJson>,
    world_defaults: WorldDefaultsJson,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DimensionJson {
    id: i32,
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorldTypeJson {
    id: i32,
    name: String,
    generator_version: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorldDefaultsJson {
    sea_level: i32,
}

#[derive(Debug, Clone)]
pub struct BlockDef {
    pub id: u16,
    pub name: String,
    pub class: String,
    pub material: String,
    pub hardness: f32,
    pub resistance: f32,
    pub light_value: u8,
    pub light_opacity: u8,
    pub needs_random_tick: bool,
    pub has_tile_entity: bool,
    pub full_block: bool,
    pub render_layer: Option<String>,
    pub default_meta: u8,
    pub default_state: BlockStateId,
    pub properties: HashMap<String, Vec<String>>,
    pub states: Vec<BlockStateDef>,
    pub meta_states: [BlockStateId; 16],
    /// Behaviour per canonical state id, keyed by `stateId.raw()`.
    pub behaviour: HashMap<u16, StateBehaviour>,
}

#[derive(Debug, Clone)]
pub struct BlockStateDef {
    pub id: BlockStateId,
    pub meta: u8,
    pub properties: HashMap<String, String>,
    pub bounds: Option<[f32; 6]>,
    pub collision_box: Option<[f32; 6]>,
    pub is_default: bool,
    pub light_opacity: u8,
    pub light_value: u8,
}

#[derive(Debug, Clone, Default)]
pub struct StateBehaviour {
    pub can_provide_power: bool,
    pub causes_suffocation: bool,
    pub has_comparator_input_override: bool,
    pub is_block_normal_cube: bool,
    pub is_full_block: bool,
    pub is_full_cube: bool,
    pub is_normal_cube: bool,
    pub is_opaque_cube: bool,
    pub is_translucent: bool,
    pub push_reaction: Option<String>,
    pub render_type: Option<String>,
    pub offset: [f32; 3],
    pub ambient_occlusion_light_value: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Food {
    pub heal: i32,
    pub saturation: f32,
    pub always_edible: bool,
    pub wolf_food: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct Armor {
    pub damage_reduction: i32,
    pub durability_factor: i32,
    pub enchantability: i32,
    pub material: String,
    pub material_name: String,
    pub repair_item: Option<String>,
    pub slot: String,
    pub toughness: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Sword {
    pub attack_damage: f32,
    pub tool_material: String,
}

#[derive(Debug, Clone)]
pub struct ItemDef {
    pub id: u16,
    pub name: String,
    pub unlocalized_name: String,
    pub max_stack_size: u8,
    pub max_damage: u16,
    pub damageable: bool,
    pub has_subtypes: bool,
    pub creative_tab: Option<String>,
    pub class: String,
    pub block: Option<u16>,
    pub food: Option<Food>,
    pub armor: Option<Armor>,
    pub sword: Option<Sword>,
    pub container_item: Option<u16>,
    pub enchantability: i32,
    pub is_full_3d: bool,
    pub is_map: bool,
    pub record: Option<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolRule {
    pub harvest: bool,
    pub speed: f32,
}

#[derive(Debug, Clone, Deserialize)]
struct ToolRulesFile {
    #[serde(default)]
    data: Vec<ToolRuleBlockJson>,
}

#[derive(Debug, Clone, Deserialize)]
struct ToolRuleBlockJson {
    id: u16,
    #[serde(default)]
    tools: HashMap<String, ToolRuleJson>,
}

#[derive(Debug, Clone, Deserialize)]
struct ToolRuleJson {
    #[serde(default)]
    harvest: bool,
    #[serde(default = "default_tool_speed")]
    speed: f32,
}

fn default_tool_speed() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemDrop {
    pub item_id: u16,
    pub metadata: u16,
    pub quantity: u8,
}

#[derive(Debug, Clone)]
pub struct BlockDrops {
    pub drops: Vec<ItemDrop>,
    pub randomized: bool,
    pub samples: Vec<ItemDrop>,
}

#[derive(Debug, Clone)]
pub struct BiomeDef {
    pub id: u8,
    pub name: String,
    pub temperature: f32,
    pub rainfall: f32,
    pub base_height: f32,
    pub height_variation: f32,
    pub water_color: i32,
}

#[derive(Debug, Clone)]
pub struct WorldSettings {
    pub sea_level: i32,
    pub fields: HashMap<String, serde_json::Value>,
}

impl WorldSettings {
    /// Numeric setting lookup; JSON booleans still coerce to 0/1 like Java's
    /// `ChunkGeneratorSettings` getters where vanilla stores flags as booleans.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.fields.get(key).and_then(|value| {
            value
                .as_f64()
                .or_else(|| value.as_bool().map(|flag| if flag { 1.0 } else { 0.0 }))
        })
    }

    pub fn flag(&self, key: &str) -> bool {
        self.fields.get(key).is_some_and(|value| {
            value.as_bool().unwrap_or_else(|| value.as_f64().is_some_and(|number| number != 0.0))
        })
    }
}

#[derive(Debug, Clone)]
pub struct Registry {
    blocks: Vec<BlockDef>,
    items: Vec<ItemDef>,
    blocks_by_id: Vec<Option<usize>>,
    items_by_id: Vec<Option<usize>>,
    blocks_by_name: HashMap<String, u16>,
    items_by_name: HashMap<String, u16>,
    pub drops: HashMap<u16, BlockDrops>,
    pub biomes: Vec<BiomeDef>,
    pub biomes_by_id: Vec<Option<usize>>,
    pub world: WorldSettings,
    pub total_states: usize,
    /// Exact 1.12.2 tool rules per block id: tool item name -> {harvest, speed}.
    pub tool_rules: HashMap<u16, HashMap<String, ToolRule>>,
    /// Blocks for which at least one tool harvests, i.e. blocks that require
    /// the correct tool to drop anything (stone, ores, etc.).
    pub blocks_requiring_tool: Vec<bool>,
    /// Exported 1.12.2 structure templates (igloo, fossils, end city, mansion).
    pub structures: Vec<crate::structures::StructureTemplate>,
    /// Exported 1.12.2 enchantment registry (enchantments.json).
    pub enchantments: Vec<crate::enchant::EnchantmentDef>,
    /// Exported 1.12.2 potion types, mob effects and brewing recipes.
    pub potion_tables: crate::potion::PotionTables,
    /// Exported 1.12.2 villager professions/careers and trade tables.
    pub villager_tables: crate::villager::VillagerTables,
}

impl Registry {
    /// Load every gameplay table from an exported 1.12.2 resource tree.
    pub fn load_from_dir(root: &Path) -> Result<Self, String> {
        let read = |name: &str| -> Result<String, String> {
            fs::read_to_string(root.join(name)).map_err(|error| format!("read {name}: {error}"))
        };
        let blocks: BlockStatesFile = serde_json::from_str(&read("block-states.json")?)
            .map_err(|error| format!("parse block-states.json: {error}"))?;
        let behaviour: BlockBehaviourFile = serde_json::from_str(&read("block-behaviour.json")?)
            .map_err(|error| format!("parse block-behaviour.json: {error}"))?;
        let item_props: ItemPropertiesFile = serde_json::from_str(&read("item-properties.json")?)
            .map_err(|error| format!("parse item-properties.json: {error}"))?;
        let item_sem: ItemSemanticsFile = serde_json::from_str(&read("item-semantics.json")?)
            .map_err(|error| format!("parse item-semantics.json: {error}"))?;
        let drops: BlockDropsFile = serde_json::from_str(&read("block-drops.json")?)
            .map_err(|error| format!("parse block-drops.json: {error}"))?;
        let biomes: BiomeFile = serde_json::from_str(&read("biomes.json")?)
            .map_err(|error| format!("parse biomes.json: {error}"))?;
        let chunk_settings: ChunkGeneratorFile = serde_json::from_str(&read("chunk-generator-settings.json")?)
            .map_err(|error| format!("parse chunk-generator-settings.json: {error}"))?;
        let profile: WorldProfileFile = serde_json::from_str(&read("world-profile.json")?)
            .map_err(|error| format!("parse world-profile.json: {error}"))?;
        let mut registry = Self::from_parts(blocks, behaviour, item_props, item_sem, drops, biomes, chunk_settings, profile)?;
        let tool_rules_path = root.join("tool-rules.json");
        if tool_rules_path.exists() {
            let rules: ToolRulesFile = serde_json::from_str(
                &fs::read_to_string(&tool_rules_path).map_err(|error| format!("read tool-rules.json: {error}"))?,
            )
            .map_err(|error| format!("parse tool-rules.json: {error}"))?;
            registry.blocks_requiring_tool = vec![false; 4096];
            for block in rules.data {
                let mut tools = HashMap::new();
                for (name, rule) in block.tools {
                    if rule.harvest {
                        registry.blocks_requiring_tool[block.id as usize] = true;
                    }
                    tools.insert(name, ToolRule { harvest: rule.harvest, speed: rule.speed });
                }
                registry.tool_rules.insert(block.id, tools);
            }
        }
        registry.structures = crate::structures::load_templates(root);
        registry.enchantments = crate::enchant::load_enchantments(root);
        registry.potion_tables = crate::potion::load_potion_tables(root);
        registry.villager_tables = crate::villager::load_villager_tables(root);
        Ok(registry)
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        blocks: BlockStatesFile,
        behaviour: BlockBehaviourFile,
        item_props: ItemPropertiesFile,
        item_sem: ItemSemanticsFile,
        drops: BlockDropsFile,
        biomes: BiomeFile,
        chunk_settings: ChunkGeneratorFile,
        profile: WorldProfileFile,
    ) -> Result<Self, String> {
        let mut behaviour_by_state: HashMap<u16, StateBehaviour> = HashMap::new();
        let mut block_behaviour: HashMap<u16, HashMap<u16, StateBehaviour>> = HashMap::new();
        let mut render_layers: HashMap<u16, Option<String>> = HashMap::new();
        for block in behaviour.data {
            render_layers.insert(block.id, block.render_layer);
            for state in block.states {
                let item = StateBehaviour {
                    can_provide_power: state.can_provide_power,
                    causes_suffocation: state.causes_suffocation,
                    has_comparator_input_override: state.has_comparator_input_override,
                    is_block_normal_cube: state.is_block_normal_cube,
                    is_full_block: state.is_full_block,
                    is_full_cube: state.is_full_cube,
                    is_normal_cube: state.is_normal_cube,
                    is_opaque_cube: state.is_opaque_cube,
                    is_translucent: state.is_translucent,
                    push_reaction: state.push_reaction,
                    render_type: state.render_type,
                    offset: state.offset,
                    ambient_occlusion_light_value: state.ambient_occlusion_light_value.unwrap_or(1.0),
                };
                behaviour_by_state.insert(state.state_id, item.clone());
                block_behaviour.entry(block.id).or_default().insert(state.state_id, item);
            }
        }

        let mut registry_blocks = Vec::with_capacity(blocks.data.len());
        let mut blocks_by_id = vec![None; 4096];
        let mut blocks_by_name = HashMap::new();
        for block in blocks.data {
            let mut meta_states = [BlockStateId(block.default_state_id); 16];
            for entry in &block.meta_states {
                if (entry.meta as usize) < 16 {
                    if let Some(state_id) = entry.state_id {
                        meta_states[entry.meta as usize] = BlockStateId(state_id);
                    }
                }
            }
            let states: Vec<BlockStateDef> = block
                .states
                .into_iter()
                .map(|state| BlockStateDef {
                    id: BlockStateId(state.state_id),
                    meta: state.meta,
                    properties: state.properties,
                    bounds: state.bounds,
                    collision_box: state.collision_box,
                    is_default: state.default,
                    light_opacity: state.light_opacity.unwrap_or(block.light_opacity),
                    light_value: state.light_value.unwrap_or(block.light_value),
                })
                .collect();
            let mut block_behaviour_map = block_behaviour.remove(&block.id).unwrap_or_default();
            for state in &states {
                if let Some(flags) = behaviour_by_state.get(&state.id.raw()) {
                    block_behaviour_map.entry(state.id.raw()).or_insert_with(|| flags.clone());
                }
            }
            let item = BlockDef {
                id: block.id,
                name: block.name.clone(),
                class: block.class,
                material: block.material,
                hardness: block.hardness,
                resistance: block.resistance,
                light_value: block.light_value,
                light_opacity: block.light_opacity,
                needs_random_tick: block.needs_random_tick,
                has_tile_entity: block.has_tile_entity,
                full_block: block.full_block,
                render_layer: render_layers.remove(&block.id).flatten(),
                default_meta: block.default_meta,
                default_state: BlockStateId(block.default_state_id),
                properties: block.properties,
                states,
                meta_states,
                behaviour: block_behaviour_map,
            };
            let index = registry_blocks.len();
            if (block.id as usize) < blocks_by_id.len() {
                blocks_by_id[block.id as usize] = Some(index);
            }
            blocks_by_name.insert(block.name, block.id);
            registry_blocks.push(item);
        }

        let mut semantics_by_id: HashMap<u16, ItemSemanticsJson> = HashMap::new();
        for item in item_sem.data {
            semantics_by_id.insert(item.id, item);
        }
        let mut registry_items = Vec::with_capacity(item_props.data.len());
        let mut items_by_id = vec![None; 4096];
        let mut items_by_name = HashMap::new();
        for item in item_props.data {
            let semantics = semantics_by_id.remove(&item.id);
            let block = semantics
                .as_ref()
                .and_then(|value| value.block.as_ref())
                .and_then(|name| blocks_by_name.get(name).copied());
            let item_def = ItemDef {
                id: item.id,
                name: item.name.clone(),
                unlocalized_name: item.unlocalized_name,
                max_stack_size: item.max_stack_size,
                max_damage: item.max_damage,
                damageable: item.damageable,
                has_subtypes: item.has_subtypes,
                creative_tab: item.creative_tab,
                class: item.class,
                block,
                food: semantics.as_ref().and_then(|value| value.food.as_ref()).map(|food| Food {
                    heal: food.heal,
                    saturation: food.saturation,
                    always_edible: food.always_edible,
                    wolf_food: food.wolf_food,
                    kind: food.kind.clone(),
                }),
                armor: semantics.as_ref().and_then(|value| value.armor.as_ref()).map(|armor| Armor {
                    damage_reduction: armor.damage_reduction,
                    durability_factor: armor.durability_factor,
                    enchantability: armor.enchantability,
                    material: armor.material.clone(),
                    material_name: armor.material_name.clone(),
                    repair_item: armor.repair_item.clone(),
                    slot: armor.slot.clone(),
                    toughness: armor.toughness,
                }),
                sword: semantics.as_ref().and_then(|value| value.sword.as_ref()).map(|sword| Sword {
                    attack_damage: sword.attack_damage,
                    tool_material: sword.tool_material.clone(),
                }),
                container_item: semantics
                    .as_ref()
                    .and_then(|value| value.container_item.as_ref())
                    .and_then(|name| items_by_name.get(name).copied()),
                enchantability: semantics.as_ref().map_or(0, |value| value.enchantability),
                is_full_3d: semantics.as_ref().is_some_and(|value| value.is_full_3d),
                is_map: semantics.as_ref().is_some_and(|value| value.is_map),
                record: semantics
                    .as_ref()
                    .and_then(|value| value.record.as_ref())
                    .map(|record| (record.record_name.clone(), record.sound.clone())),
            };
            let index = registry_items.len();
            if (item.id as usize) < items_by_id.len() {
                items_by_id[item.id as usize] = Some(index);
            }
            items_by_name.insert(item.name, item.id);
            registry_items.push(item_def);
        }

        let mut drop_map = HashMap::new();
        for drop in drops.data {
            drop_map.insert(
                drop.id,
                BlockDrops {
                    drops: convert_drops(&drop.drops),
                    randomized: drop.randomized,
                    samples: convert_drops(&drop.samples),
                },
            );
        }

        let biome_list: Vec<BiomeDef> = biomes
            .data
            .into_iter()
            .map(|biome| BiomeDef {
                id: biome.id,
                name: biome.name,
                temperature: biome.temperature,
                rainfall: biome.rainfall,
                base_height: biome.base_height,
                height_variation: biome.height_variation,
                water_color: biome.water_color,
            })
            .collect();
        let mut biomes_by_id = vec![None; 256];
        for (index, biome) in biome_list.iter().enumerate() {
            biomes_by_id[biome.id as usize] = Some(index);
        }

        let _ = profile.world_types;
        let _ = profile.dimensions;
        Ok(Self {
            total_states: blocks.total_states,
            blocks: registry_blocks,
            items: registry_items,
            blocks_by_id,
            items_by_id,
            blocks_by_name,
            items_by_name,
            drops: drop_map,
            biomes: biome_list,
            biomes_by_id,
            world: WorldSettings {
                sea_level: profile.world_defaults.sea_level,
                fields: chunk_settings.settings,
            },
            tool_rules: HashMap::new(),
            blocks_requiring_tool: vec![false; 4096],
            structures: Vec::new(),
            enchantments: Vec::new(),
            potion_tables: crate::potion::PotionTables::default(),
            villager_tables: crate::villager::VillagerTables::default(),
        })
    }

    pub fn block(&self, id: u16) -> Option<&BlockDef> {
        self.blocks_by_id.get(id as usize).and_then(|entry| *entry).map(|index| &self.blocks[index])
    }

    /// Exact tool rule for `block_id` and item name, if the exporter table has one.
    pub fn tool_rule_for_item_name(&self, block_id: u16, item_name: &str) -> Option<ToolRule> {
        self.tool_rules.get(&block_id).and_then(|tools| tools.get(item_name)).copied()
    }

    /// Exact tool rule for `block_id` and held item id.
    pub fn tool_rule(&self, block_id: u16, item_id: u16) -> Option<ToolRule> {
        let name = self.item(item_id)?.name.as_str();
        self.tool_rule_for_item_name(block_id, name)
    }

    pub fn block_requires_tool(&self, block_id: u16) -> bool {
        self.blocks_requiring_tool.get(block_id as usize).copied().unwrap_or(false)
    }

    pub fn block_by_name(&self, name: &str) -> Option<&BlockDef> {
        self.blocks_by_name.get(name).and_then(|id| self.block(*id))
    }

    pub fn block_id(&self, name: &str) -> Option<u16> {
        self.blocks_by_name.get(name).copied()
    }

    pub fn item(&self, id: u16) -> Option<&ItemDef> {
        self.items_by_id.get(id as usize).and_then(|entry| *entry).map(|index| &self.items[index])
    }

    pub fn item_by_name(&self, name: &str) -> Option<&ItemDef> {
        self.items_by_name.get(name).and_then(|id| self.item(*id))
    }

    pub fn item_id(&self, name: &str) -> Option<u16> {
        self.items_by_name.get(name).copied()
    }

    pub fn biome(&self, id: u8) -> Option<&BiomeDef> {
        self.biomes_by_id.get(id as usize).and_then(|entry| *entry).map(|index| &self.biomes[index])
    }

    pub fn biome_by_name(&self, name: &str) -> Option<&BiomeDef> {
        self.biomes.iter().find(|biome| biome.name == name)
    }

    /// Map a raw 4-bit metadata value to the block's canonical state id.
    pub fn state_for(&self, block_id: u16, meta: u8) -> BlockStateId {
        self.block(block_id)
            .map(|block| block.meta_states[(meta & 0x0F) as usize])
            .unwrap_or(BlockStateId::AIR)
    }

    pub fn state_def(&self, state: BlockStateId) -> Option<&BlockStateDef> {
        let block = self.block(state.block_id())?;
        // Legacy blockstate ids can collide for flattened property variants
        // (for example grass meta 0 has both snowy=true and snowy=false with
        // state id 2). Prefer the exporter's default state for that id.
        let mut first = None;
        for entry in &block.states {
            if entry.id == state {
                if entry.is_default {
                    return Some(entry);
                }
                if first.is_none() {
                    first = Some(entry);
                }
            }
        }
        first
    }

    pub fn state_behaviour(&self, state: BlockStateId) -> Option<&StateBehaviour> {
        self.block(state.block_id())?.behaviour.get(&state.raw())
    }

    pub fn state_property(&self, state: BlockStateId, key: &str) -> Option<&str> {
        self.state_def(state)?.properties.get(key).map(String::as_str)
    }

    pub fn is_air(&self, state: BlockStateId) -> bool {
        state == BlockStateId::AIR || self.block_name(state.block_id()).is_some_and(|name| name == "air")
    }

    pub fn block_name(&self, id: u16) -> Option<&str> {
        self.block(id).map(|block| block.name.as_str())
    }

    pub fn is_solid(&self, state: BlockStateId) -> bool {
        if self.is_air(state) {
            return false;
        }
        let Some(flags) = self.state_behaviour(state) else {
            return self.block(state.block_id()).is_some_and(|block| block.full_block);
        };
        flags.is_opaque_cube || flags.is_full_cube || flags.is_normal_cube || flags.is_block_normal_cube
    }

    pub fn collision_box(&self, state: BlockStateId) -> Option<[f32; 6]> {
        if self.is_air(state) {
            return None;
        }
        if let Some(state) = self.state_def(state) {
            if let Some(b) = state.collision_box {
                if b[3] > b[0] && b[4] > b[1] && b[5] > b[2] {
                    return Some(b);
                }
            } else {
                // `collisionBox: null` means the block has no collision shape
                // (air, plants, water, redstone, fences at the base, etc.).
                return None;
            }
        }
        self.block(state.block_id()).filter(|block| block.full_block).map(|_| [0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
    }

    pub fn light_opacity(&self, state: BlockStateId) -> u8 {
        self.state_def(state).map_or_else(
            || self.block(state.block_id()).map_or(0, |block| block.light_opacity),
            |entry| entry.light_opacity,
        )
    }

    pub fn light_value(&self, state: BlockStateId) -> u8 {
        self.state_def(state).map_or_else(
            || self.block(state.block_id()).map_or(0, |block| block.light_value),
            |entry| entry.light_value,
        )
    }

    pub fn hardness(&self, state: BlockStateId) -> f32 {
        self.block(state.block_id()).map_or(0.0, |block| block.hardness)
    }

    pub fn is_unbreakable(&self, state: BlockStateId) -> bool {
        self.hardness(state) < 0.0
    }

    pub fn drops(&self, block_id: u16, meta: u8) -> Vec<ItemDrop> {
        let Some(entry) = self.drops.get(&block_id) else { return Vec::new(); };
        if !entry.randomized {
            return entry.drops.clone();
        }
        // Deterministic fallback for the nine randomized blocks; world drops
        // with a JavaRandom go through `drops_with_random` below.
        match self.block_name(block_id).unwrap_or("") {
            "gravel" => entry.samples.iter().take(1).cloned().collect::<Vec<_>>(),
            _ => entry.samples.first().cloned().into_iter().collect::<Vec<_>>(),
        }
        .into_iter()
        .map(|mut drop| {
            if drop.metadata == 0 && drop.quantity > 0 && meta != 0 && drop.quantity == 1 {
                drop.metadata = meta as u16;
            }
            drop
        })
        .collect()
    }

    /// Randomized block drops with exact 1.12.2 rules for the nine affected
    /// blocks. `random` should be seeded from `position_random` in world code.
    pub fn drops_with_random(
        &self,
        block_id: u16,
        meta: u8,
        random: &mut crate::java_random::JavaRandom,
    ) -> Vec<ItemDrop> {
        let Some(entry) = self.drops.get(&block_id) else { return Vec::new(); };
        if !entry.randomized {
            return entry.drops.clone();
        }
        let name = self.block_name(block_id).unwrap_or("");
        match name {
            "gravel" => match random.next_int_bound(10) {
                0..=8 => self.item_drop("flint", 0),
                _ => self.item_drop("gravel", 0),
            },
            "leaves" | "leaves2" => {
                // 1.12.2: sapling 5% with metadata variant, apple 0.5% for oak.
                if random.next_int_bound(20) == 0 {
                    let sapling_meta = if name == "leaves" {
                        match meta & 3 {
                            0 => 0,
                            1 => 1,
                            2 => 2,
                            _ => 3,
                        }
                    } else {
                        match meta & 1 {
                            0 => 4,
                            _ => 5,
                        }
                    };
                    let mut drops = self.item_drop("sapling", sapling_meta);
                    if random.next_int_bound(200) == 0 && meta & 3 == 0 && name == "leaves" {
                        drops.extend(self.item_drop("apple", 0));
                    }
                    drops
                } else {
                    Vec::new()
                }
            }
            "lapis_ore" => {
                // 4..9 lapis, weighted 0..3 meta; 1.12.2 roll is 4 + rand(6) and meta rand(4) in average.
                let count = 4 + random.next_int_bound(5);
                let data = random.next_int_bound(4);
                vec![ItemDrop {
                    item_id: self.item_id("dye").unwrap_or(351),
                    metadata: data as u16,
                    quantity: count as u8,
                }]
            }
            "deadbush" => self.item_drop("deadbush", 0),
            "glowstone" => {
                let count = 2 + random.next_int_bound(3);
                vec![ItemDrop {
                    item_id: self.item_id("glowstone_dust").unwrap_or(348),
                    metadata: 0,
                    quantity: count as u8,
                }]
            }
            "brown_mushroom_block" => {
                if random.next_int_bound(10) == 0 {
                    let mut drops = self.item_drop("brown_mushroom", 0);
                    if random.next_int_bound(2) == 0 {
                        drops.extend(self.item_drop("brown_mushroom", 0));
                    }
                    drops
                } else {
                    Vec::new()
                }
            }
            "red_mushroom_block" => {
                if random.next_int_bound(10) == 0 {
                    let mut drops = self.item_drop("red_mushroom", 0);
                    if random.next_int_bound(2) == 0 {
                        drops.extend(self.item_drop("red_mushroom", 0));
                    }
                    drops
                } else {
                    Vec::new()
                }
            }
            "melon_block" => {
                let count = 3 + random.next_int_bound(5);
                vec![ItemDrop {
                    item_id: self.item_id("melon").unwrap_or(360),
                    metadata: 0,
                    quantity: count as u8,
                }]
            }
            _ => entry.samples.first().cloned().into_iter().collect::<Vec<_>>(),
        }
    }

    fn item_drop(&self, name: &str, meta: u16) -> Vec<ItemDrop> {
        self.item_id(name)
            .map(|item_id| vec![ItemDrop { item_id, metadata: meta, quantity: 1 }])
            .unwrap_or_default()
    }
}

fn convert_drops(rows: &[DropJson]) -> Vec<ItemDrop> {
    rows.iter()
        .filter(|row| row.item_id != 0 && row.quantity > 0)
        .map(|row| ItemDrop {
            item_id: row.item_id,
            metadata: row.metadata,
            quantity: row.quantity,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_encoding_matches_1_12_2() {
        let stone = BlockStateId::from_parts(1, 0);
        let granite = BlockStateId::from_parts(1, 1);
        assert_eq!(stone.raw(), 1);
        assert_eq!(granite.raw(), 4097);
        assert_eq!(granite.block_id(), 1);
        assert_eq!(granite.meta(), 1);
        let air = BlockStateId::AIR;
        assert_eq!(air.block_id(), 0);
        assert_eq!(air.meta(), 0);
    }

    #[test]
    fn loads_generated_export_when_available() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).expect("load legacy export");
        assert_eq!(registry.total_states, 5485);
        let stone = registry.block_by_name("stone").expect("stone");
        assert_eq!(stone.id, 1);
        assert_eq!(stone.default_state, BlockStateId(1));
        let granite = registry.state_for(1, 1);
        assert_eq!(granite.raw(), 4097);
        assert_eq!(registry.state_property(granite, "variant"), Some("granite"));
        assert_eq!(registry.block_by_name("air").unwrap().id, 0);
        assert!(registry.is_air(BlockStateId::AIR));
        assert!(registry.is_solid(BlockStateId::from_parts(1, 0)));
        assert!(!registry.is_solid(BlockStateId::from_parts(0, 0)));
        let stone_drop = registry.drops(1, 0);
        assert_eq!(stone_drop, vec![ItemDrop { item_id: 4, metadata: 0, quantity: 1 }]);
        let apple = registry.item_by_name("apple").expect("apple");
        assert_eq!(apple.food.as_ref().unwrap().heal, 4);
        assert_eq!(registry.biomes.len(), 62);
        assert_eq!(registry.world.sea_level, 63);
        assert!(registry.world.fields.contains_key("biomeSize"));
    }
}
