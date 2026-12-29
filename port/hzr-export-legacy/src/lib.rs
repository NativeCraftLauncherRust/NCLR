//! Mapping-aware Rust exporter for the player's vanilla Minecraft 1.12.2
//! client.jar. This crate is the start of NCLR's native 1.12.2 export path:
//! it reads registries from the local jar and never bundles Mojang classes
//! or official resource files.

pub mod mapping;
mod assets;
mod recipes;
mod registry;
mod states;

pub use mapping::{LegacyMapping, MethodKey, MCP_STABLE_39_1_12_2};
pub use assets::{export_advancements, export_asset_catalog, export_block_models, export_en_us_lang, export_loot_tables, export_structure_templates};
pub use recipes::export_recipes;
pub use states::{export_biome_spawns, export_biome_generation, export_biomes, export_block_behaviour, export_block_drops, export_block_sounds, export_material_properties, export_brewing_recipes, export_creative_tabs, export_chunk_generator_settings, export_biome_decorators, export_biome_feature_selection, export_biome_generator_templates, export_biome_decorator_generators, export_structure_piece_weights, export_nether_bridge_piece_weights, export_villager_trades, export_structure_generation, export_fuel_values, export_mob_effects, export_entity_spawn_placements, export_entity_attributes, export_entity_dimensions, export_world_profile, export_enchantments, export_potion_types, export_block_states, export_entity_registry, export_item_properties, export_item_semantics, export_smelting_recipes, export_tool_rules, export_property_schema, LegacyBlockProperties, LegacyProperty, LegacyPropertySchema, PropertyKind};
pub use registry::{
    export_1_12_2, write_registry_tables, LegacyBlock, LegacyItem, LegacyRegistry,
};
