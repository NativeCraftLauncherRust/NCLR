//! Assembles a runnable resource tree on the device.
//!
//! One function, because this is what the iOS shell calls: unpack the shipped
//! bundle, put its split tables back together, derive `assets`, `data` and
//! `worldgen` from the player's own jar, then rebuild the tables that were left
//! out. After it returns, the folder is what `horizon-client --resources` wants.
//!
//! The order matters, and this file only fixes the order; every piece carries
//! its own tests:
//!
//! ```text
//! ship.hzr3  -> extract -> split tables and shared blobs
//!                          |
//!                          +-- states.bin     -> four tables' `states` trailers
//!                          +-- occlusion.key  -> block-properties.nbt
//!   occlusion.nbt       -> block-properties.nbt (the embedded copy)
//!   cached-collision    -> worldgen/blocks/cached-collision.nbt (duplicate)
//!
//! client.jar + asset store -> assets/, data/, worldgen/<trees>
//! shared inputs            -> facts.json, model-states.json,
//!                             gameplay-facts.json, worldgen/*.json
//! ```
//!
//! `assemble_clean` stages the work in a sibling folder, verifies it, and only
//! then swaps it into place, so a failed run never costs the player a working
//! tree.

pub mod tables;

use hzr_fetch::{bundle as staging, facts, gameplay, jar, model_states, nbt, profile, worldgen};
use std::fs;
use std::path::{Path, PathBuf};

/// Reject a version whose resource exporter has not been implemented yet.
///
/// 1.12.2 is accepted by download/layout code first, but assembly must fail
/// rather than writing a 26.3 tree under its directory.
pub fn ensure_export_supported(version: &str) -> Result<&'static profile::VersionProfile, String> {
    let profile = profile::by_id(version)
        .ok_or_else(|| format!("unsupported native Minecraft version {version}"))?;
    if !profile.resource_export_ready {
        return Err(format!(
            "Minecraft {version} full resource export is not implemented yet (M2); download/cache paths are isolated and the 1.12.2 registry slice is available via `legacy-export`, but full assembly is refused"
        ));
    }
    Ok(profile)
}

/// What assembling did, for the shell's progress line.
#[derive(Debug, Default, Clone)]
pub struct Assembled {
    pub unpacked: usize,
    pub restored_tables: usize,
    pub derived_files: usize,
    pub imported_files: usize,
    pub worldgen_bundles: usize,
    pub bytes: u64,
}

/// What the first native 1.12.2 export slice wrote.
#[derive(Debug, Default, Clone)]
pub struct LegacyAssembled {
    pub blocks: usize,
    pub block_states: usize,
    pub behaviour_states: usize,
    pub block_sounds: usize,
    pub sound_types: usize,
    pub materials: usize,
    pub material_blocks: usize,
    pub tool_rules: usize,
    pub item_properties: usize,
    pub item_semantics: usize,
    pub entities: usize,
    pub spawn_eggs: usize,
    pub biomes: usize,
    pub biome_generation: usize,
    pub biome_decorators: usize,
    pub biome_features: usize,
    pub flower_types: usize,
    pub biome_generator_templates: usize,
    pub biome_decorator_ores: usize,
    pub biome_decorator_generators: usize,
    pub stronghold_pieces: usize,
    pub village_piece_sizes: usize,
    pub fortress_spawns: usize,
    pub chunk_generator_settings: usize,
    pub structure_generators: usize,
    pub biome_spawn_entries: usize,
    pub block_drops: usize,
    pub block_drops_randomized: usize,
    pub creative_tabs: usize,
    pub creative_tab_items: usize,
    pub enchantments: usize,
    pub potion_types: usize,
    pub mob_effects: usize,
    pub entity_spawn_placements: usize,
    pub entity_attributes: usize,
    pub entity_dimensions: usize,
    pub dimensions: usize,
    pub world_types: usize,
    pub brewing_mixes: usize,
    pub brewing_conversions: usize,
    pub brewing_ingredients: usize,
    pub fuel_values: usize,
    pub block_models: usize,
    pub blockstate_files: usize,
    pub crafting_recipes: usize,
    pub smelting_recipes: usize,
    pub asset_entries: usize,
    pub lang_entries: usize,
    pub loot_tables: usize,
    pub advancements: usize,
    pub structure_templates: usize,
    pub structure_template_blocks: usize,
    pub villager_trades: usize,
    pub villager_careers: usize,
    pub nether_bridge_pieces: usize,
    pub block_items: usize,
    pub items: usize,
    pub extracted_files: usize,
    pub imported_files: usize,
    pub files: usize,
    pub bytes: u64,
}

/// Stage and publish the first 1.12.2 export slice.
///
/// This writes the numeric block/item registries and the jar's assets into an
/// isolated output tree. It does not mark 1.12.2 as launchable: block states,
/// behaviours, worldgen/structures tables and the native runtime are still
/// pending. `store` is optional only so a registry/asset probe can run with the
/// client jar alone; a complete install should pass the downloaded objects
/// directory so sounds, languages and the other indexed assets are verified.
pub fn assemble_legacy_1_12_2_clean(
    client_jar: &Path,
    index: &Path,
    store: Option<&Path>,
    out: &Path,
) -> Result<LegacyAssembled, String> {
    let parent = out
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", out.display()))?;
    let name = out
        .file_name()
        .ok_or_else(|| format!("{}: no folder name", out.display()))?
        .to_string_lossy()
        .into_owned();
    fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), explain(&e)))?;
    let staging = parent.join(format!(".{name}.legacy-assembling"));
    for leftover in [&staging, &parent.join(format!(".{name}.previous"))] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)
                .map_err(|e| format!("{}: {}", leftover.display(), explain(&e)))?;
        }
    }
    let done = assemble_legacy_1_12_2_inner(client_jar, index, store, &staging)?;
    verify_legacy_1_12_2(&staging)?;
    swap_into_place(&staging, out)?;
    Ok(done)
}

fn assemble_legacy_1_12_2_inner(
    client_jar: &Path,
    index: &Path,
    store: Option<&Path>,
    out: &Path,
) -> Result<LegacyAssembled, String> {
    fs::create_dir_all(out).map_err(|e| format!("{}: {}", out.display(), explain(&e)))?;
    let registry = hzr_export_legacy::export_1_12_2(client_jar)?;
    let index_bytes = read(index)?;
    let assets = hzr_fetch::AssetIndex::parse(&index_bytes)?;
    write(&out.join("asset-index.json"), &index_bytes)?;
    let extracted = jar::extract_jar(client_jar, out, Some(&assets), store)?;
    let imported = match store {
        Some(store) => {
            let receipt =
                jar::import_indexed(out, &assets, store, &jar::Import::ALL)?;
            if !receipt.skipped.is_empty() {
                return Err(format!(
                    "1.12.2 asset store incomplete: {} indexed files skipped (first: {})",
                    receipt.skipped.len(),
                    receipt.skipped[0]
                ));
            }
            receipt
        }
        None => hzr_fetch::Receipt::default(),
    };
    hzr_export_legacy::write_registry_tables(out, &registry)?;
    let block_states = hzr_export_legacy::export_block_states(client_jar, &registry)?;
    let total_states = block_states
        .get("totalStates")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-states.json totalStates missing")? as usize;
    let states_bytes = serde_json::to_vec_pretty(&block_states)
        .map_err(|error| format!("serialize block-states.json: {error}"))?;
    write(&out.join("block-states.json"), &states_bytes)?;
    let item_properties = hzr_export_legacy::export_item_properties(client_jar, &registry)?;
    let item_property_count = item_properties
        .get("items")
        .and_then(serde_json::Value::as_u64)
        .ok_or("item-properties.json items missing")? as usize;
    let item_bytes = serde_json::to_vec_pretty(&item_properties)
        .map_err(|error| format!("serialize item-properties.json: {error}"))?;
    write(&out.join("item-properties.json"), &item_bytes)?;
    let block_behaviour = hzr_export_legacy::export_block_behaviour(client_jar, &registry)?;
    let behaviour_states = block_behaviour
        .get("totalStates")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-behaviour.json totalStates missing")? as usize;
    let behaviour_bytes = serde_json::to_vec_pretty(&block_behaviour)
        .map_err(|error| format!("serialize block-behaviour.json: {error}"))?;
    write(&out.join("block-behaviour.json"), &behaviour_bytes)?;
    let block_sounds = hzr_export_legacy::export_block_sounds(client_jar, &registry)?;
    let block_sound_count = block_sounds
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-sounds.json count missing")? as usize;
    let sound_type_count = block_sounds
        .get("soundTypeCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-sounds.json soundTypeCount missing")? as usize;
    let block_sounds_bytes = serde_json::to_vec_pretty(&block_sounds)
        .map_err(|error| format!("serialize block-sounds.json: {error}"))?;
    write(&out.join("block-sounds.json"), &block_sounds_bytes)?;
    let material_properties = hzr_export_legacy::export_material_properties(client_jar, &registry)?;
    let material_count = material_properties
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("material-properties.json count missing")? as usize;
    let material_block_count = material_properties
        .get("blockCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("material-properties.json blockCount missing")? as usize;
    let material_bytes = serde_json::to_vec_pretty(&material_properties)
        .map_err(|error| format!("serialize material-properties.json: {error}"))?;
    write(&out.join("material-properties.json"), &material_bytes)?;
    let tool_rules = hzr_export_legacy::export_tool_rules(client_jar, &registry)?;
    let tool_rule_count = tool_rules
        .get("rules")
        .and_then(serde_json::Value::as_u64)
        .ok_or("tool-rules.json rules missing")? as usize;
    let tool_bytes = serde_json::to_vec_pretty(&tool_rules)
        .map_err(|error| format!("serialize tool-rules.json: {error}"))?;
    write(&out.join("tool-rules.json"), &tool_bytes)?;
    let item_semantics = hzr_export_legacy::export_item_semantics(client_jar, &registry)?;
    let item_semantics_count = item_semantics
        .get("items")
        .and_then(serde_json::Value::as_u64)
        .ok_or("item-semantics.json items missing")? as usize;
    let fish_type_count = item_semantics
        .get("fishTypes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("item-semantics.json fishTypes missing")? as usize;
    let semantics_bytes = serde_json::to_vec_pretty(&item_semantics)
        .map_err(|error| format!("serialize item-semantics.json: {error}"))?;
    write(&out.join("item-semantics.json"), &semantics_bytes)?;
    let entity_registry = hzr_export_legacy::export_entity_registry(client_jar)?;
    let entity_count = entity_registry
        .get("entities")
        .and_then(serde_json::Value::as_u64)
        .ok_or("entity-registry.json entities missing")? as usize;
    let spawn_egg_count = entity_registry
        .get("spawnEggs")
        .and_then(serde_json::Value::as_u64)
        .ok_or("entity-registry.json spawnEggs missing")? as usize;
    let entity_bytes = serde_json::to_vec_pretty(&entity_registry)
        .map_err(|error| format!("serialize entity-registry.json: {error}"))?;
    write(&out.join("entity-registry.json"), &entity_bytes)?;
    let biomes = hzr_export_legacy::export_biomes(client_jar)?;
    let biome_count = biomes
        .get("biomes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biomes.json biomes missing")? as usize;
    let biome_bytes = serde_json::to_vec_pretty(&biomes)
        .map_err(|error| format!("serialize biomes.json: {error}"))?;
    write(&out.join("biomes.json"), &biome_bytes)?;
    let biome_generation = hzr_export_legacy::export_biome_generation(client_jar)?;
    let biome_generation_count = biome_generation
        .get("biomes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-generation.json biomes missing")? as usize;
    let biome_generation_bytes = serde_json::to_vec_pretty(&biome_generation)
        .map_err(|error| format!("serialize biome-generation.json: {error}"))?;
    write(&out.join("biome-generation.json"), &biome_generation_bytes)?;
    let biome_decorators = hzr_export_legacy::export_biome_decorators(client_jar)?;
    let biome_decorator_count = biome_decorators
        .get("biomes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-decorators.json biomes missing")? as usize;
    let biome_decorators_bytes = serde_json::to_vec_pretty(&biome_decorators)
        .map_err(|error| format!("serialize biome-decorators.json: {error}"))?;
    write(&out.join("biome-decorators.json"), &biome_decorators_bytes)?;
    let biome_feature_selection = hzr_export_legacy::export_biome_feature_selection(client_jar)?;
    let biome_feature_count = biome_feature_selection
        .get("biomes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-feature-selection.json biomes missing")? as usize;
    let flower_type_count = biome_feature_selection
        .get("flowerTypeCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-feature-selection.json flowerTypeCount missing")? as usize;
    let biome_feature_selection_bytes = serde_json::to_vec_pretty(&biome_feature_selection)
        .map_err(|error| format!("serialize biome-feature-selection.json: {error}"))?;
    write(&out.join("biome-feature-selection.json"), &biome_feature_selection_bytes)?;
    let biome_generator_templates = hzr_export_legacy::export_biome_generator_templates(client_jar)?;
    let biome_generator_template_count = biome_generator_templates
        .get("templates")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-generator-templates.json templates missing")? as usize;
    let biome_generator_templates_bytes = serde_json::to_vec_pretty(&biome_generator_templates)
        .map_err(|error| format!("serialize biome-generator-templates.json: {error}"))?;
    write(&out.join("biome-generator-templates.json"), &biome_generator_templates_bytes)?;
    let biome_decorator_generators = hzr_export_legacy::export_biome_decorator_generators(client_jar)?;
    let biome_decorator_ore_count = biome_decorator_generators
        .get("oreCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-decorator-generators.json oreCount missing")? as usize;
    let biome_decorator_generator_count = biome_decorator_generators
        .get("generatorCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-decorator-generators.json generatorCount missing")? as usize;
    let biome_decorator_generators_bytes = serde_json::to_vec_pretty(&biome_decorator_generators)
        .map_err(|error| format!("serialize biome-decorator-generators.json: {error}"))?;
    write(&out.join("biome-decorator-generators.json"), &biome_decorator_generators_bytes)?;
    let structure_piece_weights = hzr_export_legacy::export_structure_piece_weights(client_jar)?;
    let stronghold_piece_count = structure_piece_weights
        .get("strongholdPieceCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-piece-weights.json strongholdPieceCount missing")? as usize;
    let village_piece_sizes = structure_piece_weights
        .get("villageSizes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-piece-weights.json villageSizes missing")? as usize;
    let fortress_spawn_count = structure_piece_weights
        .get("fortressSpawnCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-piece-weights.json fortressSpawnCount missing")? as usize;
    let structure_piece_weights_bytes = serde_json::to_vec_pretty(&structure_piece_weights)
        .map_err(|error| format!("serialize structure-piece-weights.json: {error}"))?;
    write(&out.join("structure-piece-weights.json"), &structure_piece_weights_bytes)?;
    let chunk_generator_settings = hzr_export_legacy::export_chunk_generator_settings(client_jar)?;
    let chunk_generator_field_count = chunk_generator_settings
        .get("fieldCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("chunk-generator-settings.json fieldCount missing")? as usize;
    let chunk_generator_bytes = serde_json::to_vec_pretty(&chunk_generator_settings)
        .map_err(|error| format!("serialize chunk-generator-settings.json: {error}"))?;
    write(&out.join("chunk-generator-settings.json"), &chunk_generator_bytes)?;
    let structure_generation = hzr_export_legacy::export_structure_generation(client_jar)?;
    let structure_generator_count = structure_generation
        .get("generators")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-generation.json generators missing")? as usize;
    let structure_generation_bytes = serde_json::to_vec_pretty(&structure_generation)
        .map_err(|error| format!("serialize structure-generation.json: {error}"))?;
    write(&out.join("structure-generation.json"), &structure_generation_bytes)?;
    let recipes = hzr_export_legacy::export_recipes(client_jar)?;
    let crafting_count = recipes
        .get("crafting")
        .and_then(serde_json::Value::as_u64)
        .ok_or("recipes.json crafting missing")? as usize;
    let shaped_count = recipes
        .get("shaped")
        .and_then(serde_json::Value::as_u64)
        .ok_or("recipes.json shaped missing")? as usize;
    let shapeless_count = recipes
        .get("shapeless")
        .and_then(serde_json::Value::as_u64)
        .ok_or("recipes.json shapeless missing")? as usize;
    let smelting_count = recipes
        .get("smelting")
        .and_then(serde_json::Value::as_u64)
        .ok_or("recipes.json smelting missing")? as usize;
    let recipe_bytes = serde_json::to_vec_pretty(&recipes)
        .map_err(|error| format!("serialize recipes.json: {error}"))?;
    write(&out.join("recipes.json"), &recipe_bytes)?;
    let asset_catalog = hzr_export_legacy::export_asset_catalog(client_jar)?;
    let asset_count = asset_catalog
        .get("data")
        .and_then(serde_json::Value::as_array)
        .map(|rows| rows.len())
        .ok_or("vanilla-assets.json data missing")?;
    let asset_bytes = serde_json::to_vec_pretty(&asset_catalog)
        .map_err(|error| format!("serialize vanilla-assets.json: {error}"))?;
    write(&out.join("vanilla-assets.json"), &asset_bytes)?;
    let lang = hzr_export_legacy::export_en_us_lang(client_jar)?;
    let lang_count = lang.get("entries").and_then(serde_json::Value::as_u64).ok_or("lang-en_us.json entries missing")? as usize;
    let lang_bytes = serde_json::to_vec_pretty(&lang).map_err(|error| format!("serialize lang-en_us.json: {error}"))?;
    write(&out.join("lang-en_us.json"), &lang_bytes)?;
    let biome_spawns = hzr_export_legacy::export_biome_spawns(client_jar)?;
    let biome_spawn_count = biome_spawns
        .get("entries")
        .and_then(serde_json::Value::as_u64)
        .ok_or("biome-spawns.json entries missing")? as usize;
    let biome_spawn_bytes = serde_json::to_vec_pretty(&biome_spawns)
        .map_err(|error| format!("serialize biome-spawns.json: {error}"))?;
    write(&out.join("biome-spawns.json"), &biome_spawn_bytes)?;
    let block_drops = hzr_export_legacy::export_block_drops(client_jar)?;
    let block_drop_blocks = block_drops
        .get("blocks")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-drops.json blocks missing")? as usize;
    let block_drops_randomized = block_drops
        .get("randomized")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-drops.json randomized missing")? as usize;
    let block_drop_bytes = serde_json::to_vec_pretty(&block_drops)
        .map_err(|error| format!("serialize block-drops.json: {error}"))?;
    write(&out.join("block-drops.json"), &block_drop_bytes)?;
    let creative_tabs = hzr_export_legacy::export_creative_tabs(client_jar)?;
    let creative_tab_count = creative_tabs
        .get("tabs")
        .and_then(serde_json::Value::as_u64)
        .ok_or("creative-tabs.json tabs missing")? as usize;
    let creative_tab_item_count = creative_tabs
        .get("items")
        .and_then(serde_json::Value::as_u64)
        .ok_or("creative-tabs.json items missing")? as usize;
    let creative_tab_bytes = serde_json::to_vec_pretty(&creative_tabs)
        .map_err(|error| format!("serialize creative-tabs.json: {error}"))?;
    write(&out.join("creative-tabs.json"), &creative_tab_bytes)?;
    let enchantments = hzr_export_legacy::export_enchantments(client_jar)?;
    let enchantment_count = enchantments
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("enchantments.json count missing")? as usize;
    let enchantment_bytes = serde_json::to_vec_pretty(&enchantments)
        .map_err(|error| format!("serialize enchantments.json: {error}"))?;
    write(&out.join("enchantments.json"), &enchantment_bytes)?;
    let potion_types = hzr_export_legacy::export_potion_types(client_jar)?;
    let potion_type_count = potion_types
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("potion-types.json count missing")? as usize;
    let potion_type_bytes = serde_json::to_vec_pretty(&potion_types)
        .map_err(|error| format!("serialize potion-types.json: {error}"))?;
    write(&out.join("potion-types.json"), &potion_type_bytes)?;
    let mob_effects = hzr_export_legacy::export_mob_effects(client_jar)?;
    let mob_effect_count = mob_effects
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("mob-effects.json count missing")? as usize;
    let mob_effect_bytes = serde_json::to_vec_pretty(&mob_effects)
        .map_err(|error| format!("serialize mob-effects.json: {error}"))?;
    write(&out.join("mob-effects.json"), &mob_effect_bytes)?;
    let spawn_placements = hzr_export_legacy::export_entity_spawn_placements(client_jar)?;
    let spawn_placement_count = spawn_placements
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("entity-spawn-placements.json count missing")? as usize;
    let spawn_placement_bytes = serde_json::to_vec_pretty(&spawn_placements)
        .map_err(|error| format!("serialize entity-spawn-placements.json: {error}"))?;
    write(&out.join("entity-spawn-placements.json"), &spawn_placement_bytes)?;
    let entity_attributes = hzr_export_legacy::export_entity_attributes(client_jar)?;
    let entity_attribute_count = entity_attributes
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("entity-attributes.json count missing")? as usize;
    let entity_attribute_bytes = serde_json::to_vec_pretty(&entity_attributes)
        .map_err(|error| format!("serialize entity-attributes.json: {error}"))?;
    write(&out.join("entity-attributes.json"), &entity_attribute_bytes)?;
    let entity_dimensions = hzr_export_legacy::export_entity_dimensions(client_jar)?;
    let entity_dimension_count = entity_dimensions
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("entity-dimensions.json count missing")? as usize;
    let entity_dimensions_bytes = serde_json::to_vec_pretty(&entity_dimensions)
        .map_err(|error| format!("serialize entity-dimensions.json: {error}"))?;
    write(&out.join("entity-dimensions.json"), &entity_dimensions_bytes)?;
    let world_profile = hzr_export_legacy::export_world_profile(client_jar)?;
    let dimension_count = world_profile
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("world-profile.json count missing")? as usize;
    let world_type_count = world_profile
        .get("worldTypeCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("world-profile.json worldTypeCount missing")? as usize;
    let world_profile_bytes = serde_json::to_vec_pretty(&world_profile)
        .map_err(|error| format!("serialize world-profile.json: {error}"))?;
    write(&out.join("world-profile.json"), &world_profile_bytes)?;
    let brewing = hzr_export_legacy::export_brewing_recipes(client_jar)?;
    let brewing_mix_count = brewing
        .get("mixes")
        .and_then(serde_json::Value::as_u64)
        .ok_or("brewing-recipes.json mixes missing")? as usize;
    let brewing_conversion_count = brewing
        .get("conversions")
        .and_then(serde_json::Value::as_u64)
        .ok_or("brewing-recipes.json conversions missing")? as usize;
    let brewing_ingredient_count = brewing
        .get("ingredients")
        .and_then(serde_json::Value::as_u64)
        .ok_or("brewing-recipes.json ingredients missing")? as usize;
    let brewing_bytes = serde_json::to_vec_pretty(&brewing)
        .map_err(|error| format!("serialize brewing-recipes.json: {error}"))?;
    write(&out.join("brewing-recipes.json"), &brewing_bytes)?;
    let fuel_values = hzr_export_legacy::export_fuel_values(client_jar)?;
    let fuel_value_count = fuel_values
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .ok_or("fuel-values.json count missing")? as usize;
    let fuel_value_bytes = serde_json::to_vec_pretty(&fuel_values)
        .map_err(|error| format!("serialize fuel-values.json: {error}"))?;
    write(&out.join("fuel-values.json"), &fuel_value_bytes)?;
    let block_models = hzr_export_legacy::export_block_models(client_jar)?;
    let block_model_count = block_models
        .get("models")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-models.json models missing")? as usize;
    let blockstate_file_count = block_models
        .get("blockstates")
        .and_then(serde_json::Value::as_u64)
        .ok_or("block-models.json blockstates missing")? as usize;
    let block_model_bytes = serde_json::to_vec_pretty(&block_models)
        .map_err(|error| format!("serialize block-models.json: {error}"))?;
    write(&out.join("block-models.json"), &block_model_bytes)?;
    let loot_tables = hzr_export_legacy::export_loot_tables(client_jar)?;
    let loot_count = loot_tables
        .get("tables")
        .and_then(serde_json::Value::as_u64)
        .ok_or("loot-tables.json tables missing")? as usize;
    let loot_bytes = serde_json::to_vec_pretty(&loot_tables)
        .map_err(|error| format!("serialize loot-tables.json: {error}"))?;
    write(&out.join("loot-tables.json"), &loot_bytes)?;
    let advancements = hzr_export_legacy::export_advancements(client_jar)?;
    let advancement_count = advancements
        .get("advancements")
        .and_then(serde_json::Value::as_u64)
        .ok_or("advancements.json advancements missing")? as usize;
    let advancement_bytes = serde_json::to_vec_pretty(&advancements)
        .map_err(|error| format!("serialize advancements.json: {error}"))?;
    write(&out.join("advancements.json"), &advancement_bytes)?;
    let structure_templates = hzr_export_legacy::export_structure_templates(client_jar)?;
    let structure_template_count = structure_templates
        .get("structures")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-templates.json structures missing")? as usize;
    let structure_template_block_count = structure_templates
        .get("blocks")
        .and_then(serde_json::Value::as_u64)
        .ok_or("structure-templates.json blocks missing")? as usize;
    let structure_template_bytes = serde_json::to_vec_pretty(&structure_templates)
        .map_err(|error| format!("serialize structure-templates.json: {error}"))?;
    write(&out.join("structure-templates.json"), &structure_template_bytes)?;
    let villager_trades = hzr_export_legacy::export_villager_trades(client_jar)?;
    let villager_trade_count = villager_trades
        .get("trades")
        .and_then(serde_json::Value::as_u64)
        .ok_or("villager-trades.json trades missing")? as usize;
    let villager_career_count = villager_trades
        .get("careers")
        .and_then(serde_json::Value::as_u64)
        .ok_or("villager-trades.json careers missing")? as usize;
    let villager_trade_bytes = serde_json::to_vec_pretty(&villager_trades)
        .map_err(|error| format!("serialize villager-trades.json: {error}"))?;
    write(&out.join("villager-trades.json"), &villager_trade_bytes)?;
    let nether_bridge_pieces = hzr_export_legacy::export_nether_bridge_piece_weights(client_jar)?;
    let nether_bridge_piece_count = nether_bridge_pieces
        .get("pieceCount")
        .and_then(serde_json::Value::as_u64)
        .ok_or("nether-bridge-pieces.json pieceCount missing")? as usize;
    let nether_bridge_bytes = serde_json::to_vec_pretty(&nether_bridge_pieces)
        .map_err(|error| format!("serialize nether-bridge-pieces.json: {error}"))?;
    write(&out.join("nether-bridge-pieces.json"), &nether_bridge_bytes)?;
    let mut meta: serde_json::Value = serde_json::from_slice(&read(&out.join("legacy-export.json"))?)
        .map_err(|error| format!("legacy-export.json: {error}"))?;
    if let Some(object) = meta.as_object_mut() {
        object.insert(
            "block_states".into(),
            serde_json::json!({
                "file": "block-states.json",
                "blocks": registry.blocks.len(),
                "total_states": total_states,
            }),
        );
        object.insert(
            "item_properties".into(),
            serde_json::json!({
                "file": "item-properties.json",
                "items": registry.items.len(),
                "exported": item_property_count,
            }),
        );
        object.insert(
            "block_behaviour".into(),
            serde_json::json!({
                "file": "block-behaviour.json",
                "blocks": registry.blocks.len(),
                "states": behaviour_states,
            }),
        );
        object.insert(
            "block_sounds".into(),
            serde_json::json!({
                "file": "block-sounds.json",
                "blocks": block_sound_count,
                "sound_types": sound_type_count,
                "failures": block_sounds["failureCount"],
            }),
        );
        object.insert(
            "material_properties".into(),
            serde_json::json!({
                "file": "material-properties.json",
                "materials": material_count,
                "blocks": material_block_count,
                "failures": material_properties["failureCount"],
            }),
        );
        object.insert(
            "tool_rules".into(),
            serde_json::json!({
                "file": "tool-rules.json",
                "blocks": registry.blocks.len(),
                "tools": 21,
                "rules": tool_rule_count,
            }),
        );
        object.insert(
            "item_semantics".into(),
            serde_json::json!({
                "file": "item-semantics.json",
                "items": item_semantics_count,
                "fish_types": fish_type_count,
            }),
        );
        object.insert(
            "entity_registry".into(),
            serde_json::json!({
                "file": "entity-registry.json",
                "entities": entity_count,
                "spawn_eggs": spawn_egg_count,
            }),
        );
        object.insert(
            "biomes".into(),
            serde_json::json!({
                "file": "biomes.json",
                "biomes": biome_count,
            }),
        );
        object.insert(
            "biome_generation".into(),
            serde_json::json!({
                "file": "biome-generation.json",
                "biomes": biome_generation_count,
                "failures": biome_generation["failureCount"],
            }),
        );
        object.insert(
            "biome_decorators".into(),
            serde_json::json!({
                "file": "biome-decorators.json",
                "biomes": biome_decorator_count,
                "failures": biome_decorators["failureCount"],
            }),
        );
        object.insert(
            "biome_feature_selection".into(),
            serde_json::json!({
                "file": "biome-feature-selection.json",
                "biomes": biome_feature_count,
                "flower_types": flower_type_count,
                "sample_seeds": biome_feature_selection["sampleSeeds"],
                "failures": biome_feature_selection["failureCount"],
            }),
        );
        object.insert(
            "biome_generator_templates".into(),
            serde_json::json!({
                "file": "biome-generator-templates.json",
                "templates": biome_generator_template_count,
                "sample_seeds": biome_generator_templates["sampleSeeds"],
                "failures": biome_generator_templates["failureCount"],
            }),
        );
        object.insert(
            "biome_decorator_generators".into(),
            serde_json::json!({
                "file": "biome-decorator-generators.json",
                "ores": biome_decorator_ore_count,
                "generators": biome_decorator_generator_count,
                "failures": biome_decorator_generators["failureCount"],
            }),
        );
        object.insert(
            "structure_piece_weights".into(),
            serde_json::json!({
                "file": "structure-piece-weights.json",
                "stronghold_pieces": stronghold_piece_count,
                "village_sizes": village_piece_sizes,
                "fortress_spawns": fortress_spawn_count,
                "failures": structure_piece_weights["failureCount"],
            }),
        );
        object.insert(
            "chunk_generator_settings".into(),
            serde_json::json!({
                "file": "chunk-generator-settings.json",
                "preset": chunk_generator_settings["preset"],
                "fields": chunk_generator_field_count,
                "failures": chunk_generator_settings["failureCount"],
            }),
        );
        object.insert(
            "structure_generation".into(),
            serde_json::json!({
                "file": "structure-generation.json",
                "generators": structure_generator_count,
                "failures": structure_generation["failureCount"],
            }),
        );
        object.insert(
            "recipes".into(),
            serde_json::json!({
                "file": "recipes.json",
                "crafting": crafting_count,
                "shaped": shaped_count,
                "shapeless": shapeless_count,
                "smelting": smelting_count,
            }),
        );
        object.insert(
            "vanilla_assets".into(),
            serde_json::json!({
                "file": "vanilla-assets.json",
                "models": asset_catalog["models"],
                "blockstates": asset_catalog["blockstates"],
                "loot_tables": asset_catalog["lootTables"],
                "advancements": asset_catalog["advancements"],
                "structures": asset_catalog["structures"],
                "textures": asset_catalog["textures"],
                "shaders": asset_catalog["shaders"],
            }),
        );
        object.insert(
            "lang_en_us".into(),
            serde_json::json!({
                "file": "lang-en_us.json",
                "locale": "en_us",
                "entries": lang_count,
            }),
        );
        object.insert(
            "block_drops".into(),
            serde_json::json!({
                "file": "block-drops.json",
                "blocks": block_drop_blocks,
                "randomized": block_drops_randomized,
                "failures": block_drops["failureCount"],
                "probe_seeds": 8,
            }),
        );
        object.insert(
            "creative_tabs".into(),
            serde_json::json!({
                "file": "creative-tabs.json",
                "tabs": creative_tab_count,
                "items": creative_tab_item_count,
                "failures": creative_tabs["failureCount"],
            }),
        );
        object.insert(
            "enchantments".into(),
            serde_json::json!({
                "file": "enchantments.json",
                "count": enchantment_count,
                "failures": enchantments["failureCount"],
            }),
        );
        object.insert(
            "potion_types".into(),
            serde_json::json!({
                "file": "potion-types.json",
                "count": potion_type_count,
                "failures": potion_types["failureCount"],
            }),
        );
        object.insert(
            "mob_effects".into(),
            serde_json::json!({
                "file": "mob-effects.json",
                "count": mob_effect_count,
                "failures": mob_effects["failureCount"],
            }),
        );
        object.insert(
            "entity_spawn_placements".into(),
            serde_json::json!({
                "file": "entity-spawn-placements.json",
                "count": spawn_placement_count,
                "failures": spawn_placements["failureCount"],
            }),
        );
        object.insert(
            "entity_attributes".into(),
            serde_json::json!({
                "file": "entity-attributes.json",
                "count": entity_attribute_count,
                "failures": entity_attributes["failureCount"],
            }),
        );
        object.insert(
            "entity_dimensions".into(),
            serde_json::json!({
                "file": "entity-dimensions.json",
                "count": entity_dimension_count,
                "failures": entity_dimensions["failureCount"],
            }),
        );
        object.insert(
            "world_profile".into(),
            serde_json::json!({
                "file": "world-profile.json",
                "dimensions": dimension_count,
                "world_types": world_type_count,
                "failures": world_profile["failureCount"],
            }),
        );
        object.insert(
            "brewing_recipes".into(),
            serde_json::json!({
                "file": "brewing-recipes.json",
                "mixes": brewing_mix_count,
                "conversions": brewing_conversion_count,
                "ingredients": brewing_ingredient_count,
                "failures": brewing["failureCount"],
            }),
        );
        object.insert(
            "fuel_values".into(),
            serde_json::json!({
                "file": "fuel-values.json",
                "count": fuel_value_count,
                "failures": fuel_values["failureCount"],
            }),
        );
        object.insert(
            "block_models".into(),
            serde_json::json!({
                "file": "block-models.json",
                "models": block_model_count,
                "blockstates": blockstate_file_count,
                "referenced_models": block_models["referencedModels"],
                "variant_entries": block_models["variantEntries"],
                "multipart_parts": block_models["multipartParts"],
                "failures": block_models["failureCount"],
            }),
        );
        object.insert(
            "biome_spawns".into(),
            serde_json::json!({
                "file": "biome-spawns.json",
                "biomes": biome_spawns["biomes"],
                "spawn_types": biome_spawns["spawnTypes"],
                "entries": biome_spawn_count,
            }),
        );
        object.insert(
            "loot_tables".into(),
            serde_json::json!({
                "file": "loot-tables.json",
                "tables": loot_count,
                "non_empty": loot_tables["nonEmpty"],
                "referenced_items": loot_tables["referencedItems"],
            }),
        );
        object.insert(
            "advancements".into(),
            serde_json::json!({
                "file": "advancements.json",
                "advancements": advancement_count,
                "roots": advancements["roots"],
                "with_display": advancements["withDisplay"],
                "criteria": advancements["criteria"],
                "trigger_types": advancements["triggerTypes"],
            }),
        );
        object.insert(
            "structure_templates".into(),
            serde_json::json!({
                "file": "structure-templates.json",
                "structures": structure_template_count,
                "blocks": structure_template_block_count,
                "non_air_blocks": structure_templates["nonAirBlocks"],
                "block_entities": structure_templates["blockEntities"],
                "entities": structure_templates["entities"],
                "palette_entries": structure_templates["paletteEntries"],
                "folders": structure_templates["folders"],
            }),
        );
        object.insert(
            "villager_trades".into(),
            serde_json::json!({
                "file": "villager-trades.json",
                "professions": villager_trades["professions"],
                "careers": villager_career_count,
                "levels": villager_trades["levels"],
                "trades": villager_trade_count,
                "kinds": villager_trades["kinds"],
            }),
        );
        object.insert(
            "nether_bridge_pieces".into(),
            serde_json::json!({
                "file": "nether-bridge-pieces.json",
                "pieces": nether_bridge_piece_count,
                "primary": nether_bridge_pieces["primaryCount"],
                "secondary": nether_bridge_pieces["secondaryCount"],
                "failures": nether_bridge_pieces["failureCount"],
            }),
        );
        object.insert(
            "note".into(),
            serde_json::Value::String(
                "M2 slice 40: block/item numeric registries, full block state tables (properties, default states, metadata mappings, per-state light values, bounding boxes and collision boxes), item properties (max stack size, max damage, subtypes, damageability, unlocalized name and creative tab), per-state block behaviour flags (face shapes, full/opaque/translucent/power/comparator/push flags, render layer/type, offset and light/AO values), per-block tool rules for 21 tools (canHarvestBlock, getDestroySpeed, tool material stats), per-item semantics (block binding, food and fish types, armor material/slot/defense, sword attack damage, records/sounds, enchantability, container items, map/full-3D/rotation flags), the entity registry (83 entity names/classes/ids and 43 spawn egg color pairs), recipes (432 crafting JSON recipes and 67 furnace recipes with input/output metadata and experience), the validated vanilla asset catalog (1595 models, 407 blockstates, 82 loot tables, 488 advancements, 113 structures, 1432 textures, 87 shaders), and the 3303-entry en_us localization table, the 62-entry biome registry (id, localized name, temperature, rainfall, base height, height variation, water color, temperature category), and the 82 vanilla loot tables (entity, chest and fishing pools with referenced item lists), the 62-biome spawn list table (798 entries across MONSTER, CREATURE, AMBIENT and WATER_CREATURE with entity class, entity name, weight and min/max group counts), and per-block default-state drop probes (254 blocks, 8 fixed seeds each, marking randomized drops and keeping the deterministic seed-0 drop plus oracle-verified item/metadata/quantity), the 12 vanilla creative inventory tabs (1726 stacks in exact Java display order with item ids, metadata, counts and variant NBT for potions, spawn eggs and enchanted books), the 30 vanilla enchantments (numeric id, registry name, type, rarity, min/max level, per-level min/max enchantability arrays, curse flag and applicable equipment slots), the 37 vanilla potion types (numeric id, registry name, instant flag and effect entries with effect name, duration, amplifier, ambient and particle flags), the 27 vanilla mob effects (numeric id, registry name, localized name, liquid color, bad-effect/beneficial/instant flags, status icon index, effectiveness and attribute modifier entries with base, level-1 and level-2 amounts), the 41 living-entity spawn placements (entity id, name, class and ON_GROUND/IN_WATER placement from the client registry), the 50 living-entity default attribute tables (attribute definitions with default/min/max values plus per-entity base/value entries constructed from the client entity classes with a fixed RNG seed), the 3 dimension types with provider flags and cloud/fog constants plus the 7 world types (generator versions and creation/versioned/amplified flags), the vanilla blockstate/model graph (407 normalized blockstate files with 2062 variant entries and 242 multipart rules, plus 1595 models with resolved parent inheritance, merged/resolved texture variables, elements, ambient occlusion, display transforms and item overrides), the vanilla brewing table (49 potion mixes, 2 container conversions and 3 potion-container ingredients), and the vanilla furnace fuel table (411 item registrations probed across metadata 0-15 with 1040 positive burn-time rows), the 12 SoundType instances (volume, pitch and break/step/place/hit/fall sound event names) and the sound type selected by each of the 254 blocks, the default width, height, eye height, step height and fire immunity of all 83 entity classes, the 62 biomes' surface and filler block states with biome and decorator classes plus snow/rain/humidity flags, the 79 default overworld ChunkGeneratorSettings scalars (terrain noise scales, feature toggles, sea level, biome/river sizes and ore vein size/count/height ranges), the configured per-biome BiomeDecorator counts for all 62 biomes (trees, extra tree chance, flowers, grass, dead bushes, mushrooms, reeds, cacti, gravel, sand, clay, waterlilies, big mushrooms and lakes), the overworld structure generation settings (stronghold distance/count and 52 allowed biomes, village 32/8 spacing with spawn biomes, mineshaft 0.004 chance, scattered-feature 32/8 spacing with 7 spawn biomes, ocean-monument 32/5 spacing with spawn/deep-ocean biomes, woodland-mansion 80/20 spacing and nether-bridge base range), the ten BlockFlower.EnumFlowerType identities and each of the 62 biomes' observed tree-generator classes, grass-generator classes and flower types probed over 64 deterministic Random seeds, the 22 distinct configured tree/grass generator templates (block-state species fields, height/width scalars, static final log/leaves states and biome membership), the configured BiomeDecorator generator instances (clay, sand, gravel, flower, brown/red mushrooms, big mushroom, reeds, cactus and waterlily) and the eleven WorldGenMinable ore generators (dirt, gravel, granite/diorite/andesite stone variants, coal, iron, gold, redstone, diamond and centered lapis) with block states, vein sizes, counts and height ranges / center-spread placement, the 11 stronghold piece weights, the seeded village piece-weight tables for sizes 0-2 (8-9 weighted buildings each) and the 5 Nether fortress structure mob spawns, the 488 vanilla advancement definitions (criteria triggers, requirements, reward recipes/experience, parent links and display metadata preserved verbatim), and the 113 decoded vanilla structure templates (gzip-NBT block arrays, palettes, block entities, entities and block-state histograms covering 21 end-city, 16 fossil, 3 igloo and 73 woodland-mansion pieces), and the 91 vanilla villager trade templates across 6 professions, 13 careers and 39 career levels (emerald-for-items, enchanted book, enchanted item, item-and-emerald conversion, item-for-emeralds and treasure-map offers with item metadata, counts and price ranges), all oracle-verified against the player's official client.jar; entity behaviour, chunk population and runtime are not exported yet".into(),
            ),
        );
    }
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|error| format!("serialize legacy-export.json: {error}"))?;
    write(&out.join("legacy-export.json"), &meta_bytes)?;
    let (files, bytes) = tree_stats(out);
    Ok(LegacyAssembled {
        blocks: registry.blocks.len(),
        block_states: total_states,
        behaviour_states,
        block_sounds: block_sound_count,
        sound_types: sound_type_count,
        materials: material_count,
        material_blocks: material_block_count,
        tool_rules: tool_rule_count,
        item_properties: item_property_count,
        item_semantics: item_semantics_count,
        entities: entity_count,
        spawn_eggs: spawn_egg_count,
        biomes: biome_count,
        biome_generation: biome_generation_count,
        biome_decorators: biome_decorator_count,
        biome_features: biome_feature_count,
        flower_types: flower_type_count,
        biome_generator_templates: biome_generator_template_count,
        biome_decorator_ores: biome_decorator_ore_count,
        biome_decorator_generators: biome_decorator_generator_count,
        stronghold_pieces: stronghold_piece_count,
        village_piece_sizes: village_piece_sizes,
        fortress_spawns: fortress_spawn_count,
        chunk_generator_settings: chunk_generator_field_count,
        structure_generators: structure_generator_count,
        biome_spawn_entries: biome_spawn_count,
        block_drops: block_drop_blocks,
        block_drops_randomized,
        creative_tabs: creative_tab_count,
        creative_tab_items: creative_tab_item_count,
        enchantments: enchantment_count,
        potion_types: potion_type_count,
        mob_effects: mob_effect_count,
        entity_spawn_placements: spawn_placement_count,
        entity_attributes: entity_attribute_count,
        entity_dimensions: entity_dimension_count,
        dimensions: dimension_count,
        world_types: world_type_count,
        brewing_mixes: brewing_mix_count,
        brewing_conversions: brewing_conversion_count,
        brewing_ingredients: brewing_ingredient_count,
        fuel_values: fuel_value_count,
        block_models: block_model_count,
        blockstate_files: blockstate_file_count,
        crafting_recipes: crafting_count,
        smelting_recipes: smelting_count,
        asset_entries: asset_count,
        lang_entries: lang_count,
        loot_tables: loot_count,
        advancements: advancement_count,
        structure_templates: structure_template_count,
        structure_template_blocks: structure_template_block_count,
        villager_trades: villager_trade_count,
        villager_careers: villager_career_count,
        nether_bridge_pieces: nether_bridge_piece_count,
        block_items: registry.block_item_count(),
        items: registry.items.len(),
        extracted_files: extracted.files,
        imported_files: imported.files,
        files,
        bytes,
    })
}

/// Check that enough of the 1.12.2 export tree exists to inspect it. This is
/// intentionally stricter than a "launchable" check and never claims the tree
/// can start a 1.12.2 world yet.
pub fn verify_legacy_1_12_2(out: &Path) -> Result<(), String> {
    for name in [
        "asset-index.json",
        "registries.json",
        "block-states.json",
        "item-properties.json",
        "block-behaviour.json",
        "block-sounds.json",
        "material-properties.json",
        "tool-rules.json",
        "item-semantics.json",
        "entity-registry.json",
        "biomes.json",
        "biome-generation.json",
        "biome-decorators.json",
        "biome-feature-selection.json",
        "biome-generator-templates.json",
        "biome-decorator-generators.json",
        "structure-piece-weights.json",
        "chunk-generator-settings.json",
        "structure-generation.json",
        "biome-spawns.json",
        "block-drops.json",
        "creative-tabs.json",
        "enchantments.json",
        "potion-types.json",
        "mob-effects.json",
        "entity-spawn-placements.json",
        "entity-attributes.json",
        "entity-dimensions.json",
        "world-profile.json",
        "brewing-recipes.json",
        "fuel-values.json",
        "block-models.json",
        "recipes.json",
        "vanilla-assets.json",
        "lang-en_us.json",
        "loot-tables.json",
        "advancements.json",
        "structure-templates.json",
        "villager-trades.json",
        "nether-bridge-pieces.json",
        "legacy-export.json",
    ] {
        if !out.join(name).is_file() {
            return Err(format!("{}: missing {name}", out.display()));
        }
    }
    if !out.join("assets").join("minecraft").join("textures").is_dir() {
        return Err(format!(
            "{}: missing assets/minecraft/textures",
            out.display()
        ));
    }
    let meta: serde_json::Value =
        serde_json::from_slice(&read(&out.join("legacy-export.json"))?)
            .map_err(|e| format!("legacy-export.json: {e}"))?;
    if meta.get("minecraft").and_then(serde_json::Value::as_str) != Some("1.12.2") {
        return Err("legacy-export.json does not describe Minecraft 1.12.2".into());
    }
    let blocks = meta
        .get("registries")
        .and_then(|value| value.get("minecraft:block"))
        .and_then(serde_json::Value::as_u64);
    let items = meta
        .get("registries")
        .and_then(|value| value.get("minecraft:item"))
        .and_then(serde_json::Value::as_u64);
    if blocks != Some(254) || items != Some(411) {
        return Err(format!(
            "1.12.2 registry counts are incomplete: blocks={blocks:?}, items={items:?}"
        ));
    }
    let states: serde_json::Value =
        serde_json::from_slice(&read(&out.join("block-states.json"))?)
            .map_err(|e| format!("block-states.json: {e}"))?;
    let state_blocks = states
        .get("blocks")
        .and_then(serde_json::Value::as_u64);
    let total_states = states
        .get("totalStates")
        .and_then(serde_json::Value::as_u64);
    let rows = states.get("data").and_then(serde_json::Value::as_array);
    let shape_states = states
        .get("shapeStates")
        .and_then(serde_json::Value::as_u64);
    if state_blocks != Some(254) || total_states != Some(5485) || shape_states != Some(5485) || rows.map(|rows| rows.len()) != Some(254) {
        return Err(format!(
            "1.12.2 block state counts are incomplete: blocks={state_blocks:?}, totalStates={total_states:?}, rows={:?}",
            rows.map(|rows| rows.len())
        ));
    }
    for block in rows.unwrap_or(&Vec::new()) {
        let name = block.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let states_len = block.get("states").and_then(serde_json::Value::as_array).map(|items| items.len());
        let state_count = block.get("stateCount").and_then(serde_json::Value::as_u64);
        if states_len.map(|len| len as u64) != state_count {
            return Err(format!(
                "block-states.json: {name} stateCount={state_count:?} but states has {states_len:?}"
            ));
        }
        let meta_len = block.get("metaStates").and_then(serde_json::Value::as_array).map(|items| items.len());
        if meta_len != Some(16) {
            return Err(format!(
                "block-states.json: {name} metaStates has {meta_len:?} entries"
            ));
        }
        if let Some(items) = block.get("states").and_then(serde_json::Value::as_array) {
            for item in items {
                let box_ok = |value: &serde_json::Value, allow_null: bool| {
                    if value.is_null() {
                        return allow_null;
                    }
                    value
                        .as_array()
                        .map(|coords| coords.len() == 6 && coords.iter().all(|coord| coord.as_f64().is_some()))
                        .unwrap_or(false)
                };
                if !box_ok(item.get("bounds").unwrap_or(&serde_json::Value::Null), false)
                    || !box_ok(item.get("collisionBox").unwrap_or(&serde_json::Value::Null), true)
                {
                    return Err(format!(
                        "block-states.json: {name} has an invalid bounding or collision box"
                    ));
                }
            }
        }
    }
    let behaviour: serde_json::Value =
        serde_json::from_slice(&read(&out.join("block-behaviour.json"))?)
            .map_err(|e| format!("block-behaviour.json: {e}"))?;
    let behaviour_blocks = behaviour.get("blocks").and_then(serde_json::Value::as_u64);
    let behaviour_states = behaviour.get("totalStates").and_then(serde_json::Value::as_u64);
    let behaviour_rows = behaviour.get("data").and_then(serde_json::Value::as_array);
    if behaviour_blocks != Some(254) || behaviour_states != Some(5485) || behaviour_rows.map(|rows| rows.len()) != Some(254) {
        return Err(format!(
            "1.12.2 block behaviour counts are incomplete: blocks={behaviour_blocks:?}, states={behaviour_states:?}, rows={:?}",
            behaviour_rows.map(|rows| rows.len())
        ));
    }
    let mut behaviour_seen = 0u64;
    for block in behaviour_rows.unwrap_or(&Vec::new()) {
        let name = block.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let items = block.get("states").and_then(serde_json::Value::as_array).ok_or_else(|| format!("block-behaviour.json: {name} has no states"))?;
        if items.len() as u64 != block.get("stateCount").and_then(serde_json::Value::as_u64).unwrap_or(u64::MAX) {
            return Err(format!("block-behaviour.json: {name} stateCount mismatch"));
        }
        if block.get("renderLayer").and_then(serde_json::Value::as_str).is_none() {
            return Err(format!("block-behaviour.json: {name} has no renderLayer"));
        }
        behaviour_seen += items.len() as u64;
        for item in items {
            let bool_fields = [
                "isFullBlock", "isFullCube", "isOpaqueCube", "isTranslucent", "canProvidePower",
                "hasComparatorInputOverride", "isBlockNormalCube", "isNormalCube", "causesSuffocation",
            ];
            let valid = bool_fields.iter().all(|key| item.get(*key).and_then(serde_json::Value::as_bool).is_some())
                && item.get("lightOpacity").and_then(serde_json::Value::as_i64).is_some()
                && item.get("lightValue").and_then(serde_json::Value::as_i64).is_some()
                && item.get("ambientOcclusionLightValue").and_then(serde_json::Value::as_f64).is_some()
                && item.get("renderType").and_then(serde_json::Value::as_str).is_some()
                && item.get("pushReaction").and_then(serde_json::Value::as_str).is_some()
                && item.get("offset").and_then(serde_json::Value::as_array).map(|coords| coords.len() == 3 && coords.iter().all(|coord| coord.as_f64().is_some())).unwrap_or(false)
                && item.get("faceShapes").and_then(serde_json::Value::as_object).map(|faces| faces.len() == 6 && faces.values().all(|shape| shape.as_str().is_some())).unwrap_or(false);
            if !valid {
                return Err(format!("block-behaviour.json: {name} has missing or invalid state behaviour fields"));
            }
        }
    }
    if behaviour_seen != 5485 {
        return Err(format!("block-behaviour.json: states sum {behaviour_seen} != 5485"));
    }
    let sounds: serde_json::Value =
        serde_json::from_slice(&read(&out.join("block-sounds.json"))?)
            .map_err(|e| format!("block-sounds.json: {e}"))?;
    if sounds.get("failureCount").and_then(serde_json::Value::as_u64) != Some(0) {
        return Err(format!("block-sounds.json: failures {}", sounds["failures"]));
    }
    let sound_types = sounds
        .get("soundTypes")
        .and_then(serde_json::Value::as_object)
        .ok_or("block-sounds.json: soundTypes missing")?;
    if sound_types.len() != 12 {
        return Err(format!("block-sounds.json: {} sound types != 12", sound_types.len()));
    }
    let sound_blocks = sounds
        .get("data")
        .and_then(serde_json::Value::as_array)
        .ok_or("block-sounds.json: data missing")?;
    if sound_blocks.len() != 254 || sounds.get("count").and_then(serde_json::Value::as_u64) != Some(254) {
        return Err(format!("block-sounds.json: {} blocks != 254", sound_blocks.len()));
    }
    for row in sound_blocks {
        let name = row.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let sound_type = row.get("soundType").and_then(serde_json::Value::as_str).unwrap_or("");
        if !sound_types.contains_key(sound_type) {
            return Err(format!("block-sounds.json: {name} references unknown sound type {sound_type:?}"));
        }
        for field in ["breakSound", "stepSound", "placeSound", "hitSound", "fallSound"] {
            let value = sound_types[sound_type].get(field).and_then(serde_json::Value::as_str).unwrap_or("");
            if !value.starts_with("minecraft:") {
                return Err(format!("block-sounds.json: {sound_type}.{field} is missing or invalid"));
            }
        }
    }
    let materials_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("material-properties.json"))?)
            .map_err(|e| format!("material-properties.json: {e}"))?;
    let material_count = materials_json.get("count").and_then(serde_json::Value::as_u64);
    let material_block_count = materials_json.get("blockCount").and_then(serde_json::Value::as_u64);
    let material_failures = materials_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let material_map = materials_json.get("materials").and_then(serde_json::Value::as_object);
    let material_rows = materials_json.get("data").and_then(serde_json::Value::as_array);
    let material_valid = material_map.map(|materials| {
        if materials.len() != 36 {
            return false;
        }
        materials.values().all(|row| {
            ["isOpaque", "isSolid", "blocksMovement", "isLiquid", "canBurn", "isReplaceable", "canBlockGrass", "requiresNoTool"]
                .iter().all(|key| row.get(*key).and_then(serde_json::Value::as_bool).is_some())
                && matches!(row.get("pushReaction").and_then(serde_json::Value::as_str), Some("NORMAL" | "DESTROY" | "BLOCK" | "PUSH_ONLY" | "IGNORE"))
                && row.get("mapColor").and_then(serde_json::Value::as_i64).is_some()
                && row.get("mapColorIndex").and_then(serde_json::Value::as_i64).is_some()
                && row.get("staticField").and_then(serde_json::Value::as_str).is_some()
        })
    }).unwrap_or(false);
    if material_count != Some(36)
        || material_failures != Some(0)
        || material_block_count != Some(254)
        || material_rows.map(|rows| rows.len()) != Some(254)
        || !material_valid
    {
        return Err(format!(
            "1.12.2 material properties are incomplete: count={material_count:?}, blocks={material_block_count:?}, failures={material_failures:?}, map={:?}, rows={:?}",
            material_map.map(|map| map.len()),
            material_rows.map(|rows| rows.len())
        ));
    }
    let materials = material_map.expect("validated material map");
    for row in material_rows.expect("validated material rows") {
        let name = row.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let material = row.get("material").and_then(serde_json::Value::as_str).unwrap_or("");
        if !materials.contains_key(material) {
            return Err(format!("material-properties.json: {name} references unknown material {material:?}"));
        }
    }
    let water_material = &materials["water"];
    let air_material = &materials["air"];
    if water_material.get("isLiquid").and_then(serde_json::Value::as_bool) != Some(true)
        || water_material.get("blocksMovement").and_then(serde_json::Value::as_bool) != Some(false)
        || water_material.get("mapColor").and_then(serde_json::Value::as_i64) != Some(4210943)
        || air_material.get("isReplaceable").and_then(serde_json::Value::as_bool) != Some(true)
        || air_material.get("requiresNoTool").and_then(serde_json::Value::as_bool) != Some(true)
        || materials["barrier"].get("pushReaction").and_then(serde_json::Value::as_str) != Some("BLOCK")
    {
        return Err("material-properties.json: spot-check material values did not match the vanilla oracle".into());
    }
    let tool_rules_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("tool-rules.json"))?)
            .map_err(|e| format!("tool-rules.json: {e}"))?;
    let tool_blocks = tool_rules_json.get("blocks").and_then(serde_json::Value::as_u64);
    let tool_count = tool_rules_json.get("tools").and_then(serde_json::Value::as_u64);
    let tool_rule_total = tool_rules_json.get("rules").and_then(serde_json::Value::as_u64);
    let tool_data = tool_rules_json.get("toolData").and_then(serde_json::Value::as_array);
    let tool_rows = tool_rules_json.get("data").and_then(serde_json::Value::as_array);
    if tool_blocks != Some(254)
        || tool_count != Some(21)
        || tool_rule_total != Some(5334)
        || tool_data.map(|rows| rows.len()) != Some(21)
        || tool_rows.map(|rows| rows.len()) != Some(254)
    {
        return Err(format!(
            "1.12.2 tool rule counts are incomplete: blocks={tool_blocks:?}, tools={tool_count:?}, rules={tool_rule_total:?}, toolData={:?}, rows={:?}",
            tool_data.map(|rows| rows.len()),
            tool_rows.map(|rows| rows.len())
        ));
    }
    let tool_names: std::collections::HashSet<String> = tool_data
        .unwrap_or(&Vec::new())
        .iter()
        .map(|tool| tool.get("name").and_then(serde_json::Value::as_str).unwrap_or("?").to_string())
        .collect();
    if tool_names.len() != 21 || tool_names.iter().any(|name| name == "?") {
        return Err("tool-rules.json: invalid toolData names".into());
    }
    for block in tool_rows.unwrap_or(&Vec::new()) {
        let name = block.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let rules = block
            .get("tools")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| format!("tool-rules.json: {name} has no tools"))?;
        if rules.len() != 21 || !rules.keys().all(|tool| tool_names.contains(tool)) {
            return Err(format!("tool-rules.json: {name} has invalid tool set"));
        }
        for rule in rules.values() {
            let valid = rule.get("harvest").and_then(serde_json::Value::as_bool).is_some()
                && rule.get("speed").and_then(serde_json::Value::as_f64).is_some();
            if !valid {
                return Err(format!("tool-rules.json: {name} has an invalid tool rule"));
            }
        }
    }
    let item_semantics_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("item-semantics.json"))?)
            .map_err(|e| format!("item-semantics.json: {e}"))?;
    let semantics_items = item_semantics_json.get("items").and_then(serde_json::Value::as_u64);
    let semantics_fish = item_semantics_json.get("fishTypes").and_then(serde_json::Value::as_u64);
    let semantics_fish_rows = item_semantics_json.get("fishTypeData").and_then(serde_json::Value::as_array);
    let semantics_rows = item_semantics_json.get("data").and_then(serde_json::Value::as_array);
    if semantics_items != Some(411)
        || semantics_fish != Some(4)
        || semantics_fish_rows.map(|rows| rows.len()) != Some(4)
        || semantics_rows.map(|rows| rows.len()) != Some(411)
    {
        return Err(format!(
            "1.12.2 item semantics counts are incomplete: items={semantics_items:?}, fishTypes={semantics_fish:?}, fishRows={:?}, rows={:?}",
            semantics_fish_rows.map(|rows| rows.len()),
            semantics_rows.map(|rows| rows.len())
        ));
    }
    for fish in semantics_fish_rows.unwrap_or(&Vec::new()) {
        let valid = fish.get("field").and_then(serde_json::Value::as_str).is_some()
            && fish.get("metadata").and_then(serde_json::Value::as_i64).is_some()
            && fish.get("translationKey").and_then(serde_json::Value::as_str).is_some()
            && fish.get("uncookedHeal").and_then(serde_json::Value::as_i64).is_some()
            && fish.get("uncookedSaturation").and_then(serde_json::Value::as_f64).is_some()
            && fish.get("cookedHeal").and_then(serde_json::Value::as_i64).is_some()
            && fish.get("cookedSaturation").and_then(serde_json::Value::as_f64).is_some()
            && fish.get("canCook").and_then(serde_json::Value::as_bool).is_some();
        if !valid {
            return Err("item-semantics.json: invalid fish type row".into());
        }
    }
    let mut semantics_stats = [0u64; 5]; // block, food, armor, sword, record
    for item in semantics_rows.unwrap_or(&Vec::new()) {
        let name = item.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let block_ok = item.get("block").map(|value| value.is_string() || value.is_null()).unwrap_or(false);
        let container_ok = item.get("containerItem").map(|value| value.is_string() || value.is_null()).unwrap_or(false);
        let flags_ok = ["isMap", "isFull3D", "shouldRotateAroundWhenRendering", "hasContainerItem"]
            .iter()
            .all(|key| item.get(*key).and_then(serde_json::Value::as_bool).is_some())
            && item.get("enchantability").and_then(serde_json::Value::as_i64).is_some();
        let food_ok = match item.get("food") {
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::Object(food)) => {
                let kind = food.get("kind").and_then(serde_json::Value::as_str);
                match kind {
                    Some("fish") => food.get("cooked").and_then(serde_json::Value::as_bool).is_some(),
                    Some("food") => {
                        food.get("heal").and_then(serde_json::Value::as_i64).is_some()
                            && food.get("saturation").and_then(serde_json::Value::as_f64).is_some()
                            && food.get("wolfFood").and_then(serde_json::Value::as_bool).is_some()
                            && food.get("alwaysEdible").and_then(serde_json::Value::as_bool).is_some()
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        let armor_ok = match item.get("armor") {
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::Object(armor)) => {
                armor.get("material").and_then(serde_json::Value::as_str).is_some()
                    && armor.get("slot").and_then(serde_json::Value::as_str).is_some()
                    && armor.get("damageReduction").and_then(serde_json::Value::as_i64).is_some()
                    && armor.get("durabilityFactor").and_then(serde_json::Value::as_i64).is_some()
                    && armor.get("enchantability").and_then(serde_json::Value::as_i64).is_some()
                    && armor.get("toughness").and_then(serde_json::Value::as_f64).is_some()
                    && armor.get("repairItem").map(|value| value.is_string() || value.is_null()).unwrap_or(false)
            }
            _ => false,
        };
        let sword_ok = match item.get("sword") {
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::Object(sword)) => {
                sword.get("attackDamage").and_then(serde_json::Value::as_f64).is_some()
                    && sword.get("toolMaterial").and_then(serde_json::Value::as_str).is_some()
            }
            _ => false,
        };
        let record_ok = match item.get("record") {
            Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::Object(record)) => {
                record.get("sound").and_then(serde_json::Value::as_str).is_some()
                    && record.get("recordName").and_then(serde_json::Value::as_str).is_some()
            }
            _ => false,
        };
        if !block_ok || !container_ok || !flags_ok || !food_ok || !armor_ok || !sword_ok || !record_ok {
            return Err(format!("item-semantics.json: {name} has missing or invalid semantics"));
        }
        if item["block"].is_string() { semantics_stats[0] += 1; }
        if item["food"].is_object() { semantics_stats[1] += 1; }
        if item["armor"].is_object() { semantics_stats[2] += 1; }
        if item["sword"].is_object() { semantics_stats[3] += 1; }
        if item["record"].is_object() { semantics_stats[4] += 1; }
    }
    if semantics_stats != [202, 30, 20, 5, 12] {
        return Err(format!(
            "item-semantics.json: role counts block={} food={} armor={} sword={} record={}; expected 202/30/20/5/12",
            semantics_stats[0], semantics_stats[1], semantics_stats[2], semantics_stats[3], semantics_stats[4]
        ));
    }
    let entity_registry_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("entity-registry.json"))?)
            .map_err(|e| format!("entity-registry.json: {e}"))?;
    let entity_count = entity_registry_json.get("entities").and_then(serde_json::Value::as_u64);
    let egg_count = entity_registry_json.get("spawnEggs").and_then(serde_json::Value::as_u64);
    let entity_rows = entity_registry_json.get("data").and_then(serde_json::Value::as_array);
    let egg_rows = entity_registry_json.get("spawnEggData").and_then(serde_json::Value::as_array);
    if entity_count != Some(83)
        || egg_count != Some(43)
        || entity_rows.map(|rows| rows.len()) != Some(83)
        || egg_rows.map(|rows| rows.len()) != Some(43)
    {
        return Err(format!(
            "1.12.2 entity registry counts are incomplete: entities={entity_count:?}, spawnEggs={egg_count:?}, rows={:?}, eggRows={:?}",
            entity_rows.map(|rows| rows.len()),
            egg_rows.map(|rows| rows.len())
        ));
    }
    let mut entity_names = std::collections::HashSet::new();
    let mut entity_ids = std::collections::HashSet::new();
    for entity in entity_rows.unwrap_or(&Vec::new()) {
        let id = entity.get("id").and_then(serde_json::Value::as_i64);
        let name = entity.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        let class = entity.get("class").and_then(serde_json::Value::as_str).unwrap_or("");
        let mcp = entity.get("mcpName").and_then(serde_json::Value::as_str).unwrap_or("");
        if id.is_none() || name.is_empty() || class.is_empty() || mcp.is_empty() {
            return Err("entity-registry.json: invalid entity row".into());
        }
        if !entity_names.insert(name.to_string()) || !entity_ids.insert(id.unwrap_or(-1)) {
            return Err(format!("entity-registry.json: duplicate entity {name}"));
        }
    }
    for egg in egg_rows.unwrap_or(&Vec::new()) {
        let entity_name = egg.get("entity").and_then(serde_json::Value::as_str).unwrap_or("");
        let valid = entity_names.contains(entity_name)
            && egg.get("primaryColor").and_then(serde_json::Value::as_i64).is_some()
            && egg.get("secondaryColor").and_then(serde_json::Value::as_i64).is_some();
        if !valid {
            return Err(format!("entity-registry.json: invalid spawn egg {entity_name}"));
        }
    }
    let recipes_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("recipes.json"))?)
            .map_err(|e| format!("recipes.json: {e}"))?;
    let recipe_counts = [
        recipes_json.get("crafting").and_then(serde_json::Value::as_u64),
        recipes_json.get("shaped").and_then(serde_json::Value::as_u64),
        recipes_json.get("shapeless").and_then(serde_json::Value::as_u64),
        recipes_json.get("smelting").and_then(serde_json::Value::as_u64),
    ];
    let recipe_rows = recipes_json.get("data").and_then(serde_json::Value::as_array);
    let smelting_rows = recipes_json.get("smeltingData").and_then(serde_json::Value::as_array);
    if recipe_counts != [Some(432), Some(342), Some(90), Some(67)]
        || recipe_rows.map(|rows| rows.len()) != Some(432)
        || smelting_rows.map(|rows| rows.len()) != Some(67)
    {
        return Err(format!(
            "1.12.2 recipe table is incomplete: counts={recipe_counts:?}, rows={:?}, smelting={:?}",
            recipe_rows.map(|rows| rows.len()),
            smelting_rows.map(|rows| rows.len())
        ));
    }
    let mut recipe_ids = std::collections::HashSet::new();
    for recipe in recipe_rows.unwrap_or(&Vec::new()) {
        let id = recipe.get("id").and_then(serde_json::Value::as_str).unwrap_or("");
        let kind = recipe.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
        let result_item = recipe
            .get("recipe")
            .and_then(|value| value.get("result"))
            .and_then(|value| value.get("item"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if id.is_empty() || !matches!(kind, "crafting_shaped" | "crafting_shapeless") || result_item.is_empty() {
            return Err("recipes.json: invalid crafting recipe row".into());
        }
        if !recipe_ids.insert(id.to_string()) {
            return Err(format!("recipes.json: duplicate recipe {id}"));
        }
    }
    for recipe in smelting_rows.unwrap_or(&Vec::new()) {
        let input = recipe.get("input").and_then(|value| value.get("item")).and_then(serde_json::Value::as_str).unwrap_or("");
        let output = recipe.get("output");
        let output_item = output.and_then(|value| value.get("item")).and_then(serde_json::Value::as_str).unwrap_or("");
        let valid = !input.is_empty()
            && !output_item.is_empty()
            && output.and_then(|value| value.get("data")).and_then(serde_json::Value::as_i64).is_some()
            && output.and_then(|value| value.get("count")).and_then(serde_json::Value::as_i64).is_some()
            && recipe.get("input").and_then(|value| value.get("data")).and_then(serde_json::Value::as_i64).is_some()
            && recipe.get("experience").and_then(serde_json::Value::as_f64).is_some();
        if !valid {
            return Err("recipes.json: invalid smelting recipe row".into());
        }
    }
    let assets_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("vanilla-assets.json"))?)
            .map_err(|e| format!("vanilla-assets.json: {e}"))?;
    let asset_counts = [
        assets_json.get("models").and_then(serde_json::Value::as_u64),
        assets_json.get("blockstates").and_then(serde_json::Value::as_u64),
        assets_json.get("lootTables").and_then(serde_json::Value::as_u64),
        assets_json.get("advancements").and_then(serde_json::Value::as_u64),
        assets_json.get("structures").and_then(serde_json::Value::as_u64),
        assets_json.get("textures").and_then(serde_json::Value::as_u64),
        assets_json.get("shaders").and_then(serde_json::Value::as_u64),
    ];
    let asset_rows = assets_json.get("data").and_then(serde_json::Value::as_array);
    if asset_counts != [Some(1595), Some(407), Some(82), Some(488), Some(113), Some(1432), Some(87)]
        || asset_rows.map(|rows| rows.len()) != Some(1595 + 407 + 82 + 488 + 113 + 1432 + 87)
    {
        return Err(format!(
            "1.12.2 vanilla asset catalog is incomplete: counts={asset_counts:?}, rows={:?}",
            asset_rows.map(|rows| rows.len())
        ));
    }
    for row in asset_rows.unwrap_or(&Vec::new()) {
        let kind = row.get("kind").and_then(serde_json::Value::as_str).unwrap_or("");
        let path = row.get("path").and_then(serde_json::Value::as_str).unwrap_or("");
        if !matches!(kind, "models" | "blockstates" | "loot_tables" | "advancements" | "structures" | "textures" | "shaders")
            || path.is_empty()
            || row.get("bytes").and_then(serde_json::Value::as_u64).unwrap_or(0) == 0
        {
            return Err("vanilla-assets.json: invalid asset catalog row".into());
        }
    }
    let lang_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("lang-en_us.json"))?)
            .map_err(|e| format!("lang-en_us.json: {e}"))?;
    let lang_entries = lang_json.get("entries").and_then(serde_json::Value::as_u64);
    let lang_data = lang_json.get("data").and_then(serde_json::Value::as_object);
    if lang_entries != Some(3303)
        || lang_data.map(|map| map.len()) != Some(3303)
        || lang_json.get("locale").and_then(serde_json::Value::as_str) != Some("en_us")
        || lang_data.and_then(|map| map.get("item.diamond.name")).and_then(serde_json::Value::as_str) != Some("Diamond")
    {
        return Err(format!("1.12.2 en_us localization table is incomplete: entries={lang_entries:?}, keys={:?}", lang_data.map(|map| map.len())));
    }
    let biomes_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biomes.json"))?)
            .map_err(|e| format!("biomes.json: {e}"))?;
    let biome_count = biomes_json.get("biomes").and_then(serde_json::Value::as_u64);
    let biome_rows = biomes_json.get("data").and_then(serde_json::Value::as_array);
    if biome_count != Some(62)
        || biome_rows.map(|rows| rows.len()) != Some(62)
        || biome_rows.and_then(|rows| rows.first()).and_then(|row| row.get("name")).and_then(serde_json::Value::as_str) != Some("Ocean")
        || biome_rows.and_then(|rows| rows.iter().find(|row| row.get("id") == Some(&serde_json::json!(1)))).and_then(|row| row.get("name")).and_then(serde_json::Value::as_str) != Some("Plains")
    {
        return Err(format!("1.12.2 biome registry is incomplete: biomes={biome_count:?}, rows={:?}", biome_rows.map(|rows| rows.len())));
    }
    let biome_generation_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-generation.json"))?)
            .map_err(|e| format!("biome-generation.json: {e}"))?;
    let generation_biomes = biome_generation_json.get("biomes").and_then(serde_json::Value::as_u64);
    let generation_failures = biome_generation_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let generation_rows = biome_generation_json.get("data").and_then(serde_json::Value::as_array);
    let generation_row = |name: &str| {
        generation_rows.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    let generation_shape_ok = generation_rows.map(|rows| rows.iter().all(|row| {
        row.get("topBlock").and_then(serde_json::Value::as_str).is_some()
            && row.get("fillerBlock").and_then(serde_json::Value::as_str).is_some()
            && row.get("topMeta").map(serde_json::Value::is_number).unwrap_or(false)
            && row.get("fillerMeta").map(serde_json::Value::is_number).unwrap_or(false)
            && row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("decoratorClass").and_then(serde_json::Value::as_str).is_some()
    })).unwrap_or(false);
    let generation_spots_ok = generation_row("Ocean").and_then(|row| row.get("topBlock")).and_then(serde_json::Value::as_str) == Some("grass")
        && generation_row("Ocean").and_then(|row| row.get("fillerBlock")).and_then(serde_json::Value::as_str) == Some("dirt")
        && generation_row("Desert").and_then(|row| row.get("topBlock")).and_then(serde_json::Value::as_str) == Some("sand")
        && generation_row("Swampland").and_then(|row| row.get("highHumidity")).and_then(serde_json::Value::as_bool) == Some(true)
        && generation_row("FrozenOcean").and_then(|row| row.get("enableSnow")).and_then(serde_json::Value::as_bool) == Some(true)
        && generation_row("FrozenOcean").and_then(|row| row.get("canRain")).and_then(serde_json::Value::as_bool) == Some(false);
    if generation_biomes != Some(62)
        || generation_failures != Some(0)
        || generation_rows.map(|rows| rows.len()) != Some(62)
        || !generation_spots_ok
        || !generation_shape_ok
    {
        return Err(format!(
            "1.12.2 biome generation table is incomplete: biomes={generation_biomes:?}, failures={generation_failures:?}, rows={:?}, spots={generation_spots_ok}, shape={generation_shape_ok}",
            generation_rows.map(|rows| rows.len())
        ));
    }
    let biome_decorators_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-decorators.json"))?)
            .map_err(|e| format!("biome-decorators.json: {e}"))?;
    let decorator_biomes = biome_decorators_json.get("biomes").and_then(serde_json::Value::as_u64);
    let decorator_failures = biome_decorators_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let decorator_rows = biome_decorators_json.get("data").and_then(serde_json::Value::as_array);
    let decorator_row = |name: &str| {
        decorator_rows.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    let decorator_int = |name: &str, key: &str| {
        decorator_row(name).and_then(|row| row.get(key)).and_then(serde_json::Value::as_i64)
    };
    let decorator_shape_ok = decorator_rows.map(|rows| rows.iter().all(|row| {
        row.get("id").and_then(serde_json::Value::as_i64).is_some()
            && row.get("name").and_then(serde_json::Value::as_str).is_some()
            && row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("decoratorClass").and_then(serde_json::Value::as_str).is_some()
            && row.get("extraTreeChance").and_then(serde_json::Value::as_f64).is_some()
            && row.get("generateLakes").and_then(serde_json::Value::as_bool).is_some()
            && [
                "waterlilyPerChunk", "treesPerChunk", "flowersPerChunk", "grassPerChunk",
                "deadBushPerChunk", "mushroomsPerChunk", "reedsPerChunk", "cactiPerChunk",
                "gravelPerChunk", "sandPerChunk", "clayPerChunk", "bigMushroomsPerChunk",
            ].iter().all(|key| row.get(*key).and_then(serde_json::Value::as_i64).is_some())
    })).unwrap_or(false);
    let decorator_spots_ok = decorator_row("Ocean").and_then(|row| row.get("decoratorClass")).and_then(serde_json::Value::as_str) == Some("ank")
        && decorator_int("Ocean", "flowersPerChunk") == Some(2)
        && decorator_int("Plains", "grassPerChunk") == Some(10)
        && decorator_int("Plains", "flowersPerChunk") == Some(4)
        && decorator_row("Mesa").and_then(|row| row.get("decoratorClass")).and_then(serde_json::Value::as_str) == Some("anw$a")
        && decorator_int("Mesa", "treesPerChunk") == Some(-999)
        && decorator_int("Mesa", "deadBushPerChunk") == Some(20)
        && decorator_int("Mesa", "cactiPerChunk") == Some(5);
    if decorator_biomes != Some(62)
        || decorator_failures != Some(0)
        || decorator_rows.map(|rows| rows.len()) != Some(62)
        || !decorator_shape_ok
        || !decorator_spots_ok
    {
        return Err(format!(
            "1.12.2 biome decorator table is incomplete: biomes={decorator_biomes:?}, failures={decorator_failures:?}, rows={:?}, shape={decorator_shape_ok}, spots={decorator_spots_ok}",
            decorator_rows.map(|rows| rows.len())
        ));
    }
    let biome_feature_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-feature-selection.json"))?)
            .map_err(|e| format!("biome-feature-selection.json: {e}"))?;
    let feature_biomes = biome_feature_json.get("biomes").and_then(serde_json::Value::as_u64);
    let feature_failures = biome_feature_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let feature_seeds = biome_feature_json.get("sampleSeeds").and_then(serde_json::Value::as_u64);
    let feature_flower_count = biome_feature_json.get("flowerTypeCount").and_then(serde_json::Value::as_u64);
    let feature_flower_rows = biome_feature_json.get("flowerTypes").and_then(serde_json::Value::as_array);
    let feature_rows = biome_feature_json.get("data").and_then(serde_json::Value::as_array);
    let feature_row = |name: &str| {
        feature_rows.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    let feature_names = |name: &str, key: &str| -> Vec<String> {
        feature_row(name)
            .and_then(|row| row.get(key))
            .and_then(serde_json::Value::as_array)
            .map(|items| items.iter().map(|item| item.as_str().unwrap_or("").to_string()).collect())
            .unwrap_or_default()
    };
    let feature_flower_shape_ok = feature_flower_rows.map(|rows| rows.iter().all(|row| {
        row.get("name").and_then(serde_json::Value::as_str).is_some()
            && row.get("color").and_then(serde_json::Value::as_str).is_some()
            && row.get("block").and_then(serde_json::Value::as_str).is_some()
            && row.get("meta").and_then(serde_json::Value::as_i64).is_some()
    })).unwrap_or(false);
    let feature_shape_ok = feature_rows.map(|rows| rows.iter().all(|row| {
        row.get("id").and_then(serde_json::Value::as_i64).is_some()
            && row.get("name").and_then(serde_json::Value::as_str).is_some()
            && row.get("treeGenerators").and_then(serde_json::Value::as_array).map(|v| !v.is_empty()).unwrap_or(false)
            && row.get("grassGenerators").and_then(serde_json::Value::as_array).map(|v| !v.is_empty()).unwrap_or(false)
            && row.get("flowerTypes").and_then(serde_json::Value::as_array).map(|v| !v.is_empty()).unwrap_or(false)
    })).unwrap_or(false);
    let feature_spots_ok = feature_names("Ocean", "treeGenerators") == vec!["azh", "bax"]
        && feature_names("Ocean", "flowerTypes") == vec!["DANDELION", "POPPY"]
        && feature_names("Plains", "flowerTypes") == vec!["DANDELION", "HOUSTONIA", "OXEYE_DAISY", "POPPY"]
        && feature_names("Taiga", "treeGenerators") == vec!["bam", "bau"]
        && feature_names("Swampland", "treeGenerators") == vec!["bav"]
        && feature_names("Swampland", "flowerTypes") == vec!["BLUE_ORCHID"];
    let feature_dandelion_ok = feature_flower_rows.map(|rows| {
        rows.iter().any(|row| row["name"] == "DANDELION" && row["block"] == "yellow_flower" && row["meta"] == 0)
            && rows.iter().any(|row| row["name"] == "POPPY" && row["block"] == "red_flower" && row["meta"] == 0)
            && rows.iter().any(|row| row["name"] == "OXEYE_DAISY" && row["block"] == "red_flower" && row["meta"] == 8)
    }).unwrap_or(false);
    if feature_biomes != Some(62)
        || feature_failures != Some(0)
        || feature_seeds != Some(64)
        || feature_flower_count != Some(10)
        || feature_flower_rows.map(|rows| rows.len()) != Some(10)
        || feature_rows.map(|rows| rows.len()) != Some(62)
        || !feature_flower_shape_ok
        || !feature_shape_ok
        || !feature_spots_ok
        || !feature_dandelion_ok
    {
        return Err(format!(
            "1.12.2 biome feature selection table is incomplete: biomes={feature_biomes:?}, failures={feature_failures:?}, seeds={feature_seeds:?}, flowers={feature_flower_count:?}, rows={:?}, flowerRows={:?}, shape={feature_shape_ok}, flowerShape={feature_flower_shape_ok}, spots={feature_spots_ok}, flowerSpots={feature_dandelion_ok}",
            feature_rows.map(|rows| rows.len()),
            feature_flower_rows.map(|rows| rows.len())
        ));
    }
    let biome_templates_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-generator-templates.json"))?)
            .map_err(|e| format!("biome-generator-templates.json: {e}"))?;
    let template_count = biome_templates_json.get("templates").and_then(serde_json::Value::as_u64);
    let template_failures = biome_templates_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let template_seeds = biome_templates_json.get("sampleSeeds").and_then(serde_json::Value::as_u64);
    let template_rows = biome_templates_json.get("data").and_then(serde_json::Value::as_array);
    let template_field = |row: &serde_json::Value, key: &str| -> Option<serde_json::Value> {
        row.get("fields").and_then(serde_json::Value::as_array).and_then(|fields| {
            fields.iter().find(|field| {
                let owner = field.get("owner").and_then(serde_json::Value::as_str).unwrap_or("");
                let name = field.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
                let kind = field.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
                format!("{owner}.{name}:{kind}") == key
            })
        }).cloned()
    };
    let template_shape_ok = template_rows.map(|rows| rows.iter().all(|row| {
        row.get("id").and_then(serde_json::Value::as_i64).is_some()
            && matches!(row.get("kind").and_then(serde_json::Value::as_str), Some("tree" | "grass"))
            && row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("fields").and_then(serde_json::Value::as_array).map(|v| !v.is_empty()).unwrap_or(false)
            && row.get("biomes").and_then(serde_json::Value::as_array).map(|v| !v.is_empty()).unwrap_or(false)
    })).unwrap_or(false);
    let template_biomes = |class: &str, predicate: &dyn Fn(&serde_json::Value) -> bool| -> Vec<String> {
        template_rows.and_then(|rows| rows.iter().find(|row| row.get("class").and_then(serde_json::Value::as_str) == Some(class) && predicate(row)))
            .and_then(|row| row.get("biomes"))
            .and_then(serde_json::Value::as_array)
            .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    let grass_fern_ok = template_rows.map(|rows| rows.iter().any(|row| {
        row.get("kind").and_then(serde_json::Value::as_str) == Some("grass")
            && template_field(row, "baw.a:state").map(|field| {
                field.get("block").and_then(serde_json::Value::as_str) == Some("tallgrass")
                    && field.get("meta").and_then(serde_json::Value::as_i64) == Some(2)
            }).unwrap_or(false)
            && row.get("biomes").and_then(serde_json::Value::as_array).map(|biomes| biomes.iter().any(|b| b == "Taiga")).unwrap_or(false)
    })).unwrap_or(false);
    let swamp_template_ok = template_rows.map(|rows| rows.iter().any(|row| {
        row.get("class").and_then(serde_json::Value::as_str) == Some("bav")
            && template_field(row, "bav.a:state").map(|field| field.get("block").and_then(serde_json::Value::as_str) == Some("log") && field.get("meta").and_then(serde_json::Value::as_i64) == Some(0)).unwrap_or(false)
            && template_field(row, "bav.b:state").map(|field| field.get("block").and_then(serde_json::Value::as_str) == Some("leaves") && field.get("meta").and_then(serde_json::Value::as_i64) == Some(0)).unwrap_or(false)
    })).unwrap_or(false) && template_biomes("bav", &|_| true) == vec!["Swampland", "Swampland M"];
    let jungle_template_ok = template_rows.map(|rows| rows.iter().any(|row| {
        row.get("class").and_then(serde_json::Value::as_str) == Some("bax")
            && template_field(row, "bax.c:int").and_then(|field| field.get("value").and_then(serde_json::Value::as_i64)) == Some(10)
            && template_field(row, "bax.d:boolean").and_then(|field| field.get("value").and_then(serde_json::Value::as_bool)) == Some(true)
            && template_field(row, "bax.e:state").map(|field| field.get("block").and_then(serde_json::Value::as_str) == Some("log") && field.get("meta").and_then(serde_json::Value::as_i64) == Some(3)).unwrap_or(false)
            && template_field(row, "bax.f:state").map(|field| field.get("block").and_then(serde_json::Value::as_str) == Some("leaves") && field.get("meta").and_then(serde_json::Value::as_i64) == Some(3)).unwrap_or(false)
    })).unwrap_or(false);
    if template_count != Some(22)
        || template_failures != Some(0)
        || template_seeds != Some(64)
        || template_rows.map(|rows| rows.len()) != Some(22)
        || !template_shape_ok
        || !grass_fern_ok
        || !swamp_template_ok
        || !jungle_template_ok
    {
        return Err(format!(
            "1.12.2 biome generator template table is incomplete: templates={template_count:?}, failures={template_failures:?}, seeds={template_seeds:?}, rows={:?}, shape={template_shape_ok}, grass={grass_fern_ok}, swamp={swamp_template_ok}, jungle={jungle_template_ok}",
            template_rows.map(|rows| rows.len())
        ));
    }
    let decorator_generators_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-decorator-generators.json"))?)
            .map_err(|e| format!("biome-decorator-generators.json: {e}"))?;
    let decorator_ore_count = decorator_generators_json.get("oreCount").and_then(serde_json::Value::as_u64);
    let decorator_generator_count = decorator_generators_json.get("generatorCount").and_then(serde_json::Value::as_u64);
    let decorator_failures = decorator_generators_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let decorator_ores = decorator_generators_json.get("ores").and_then(serde_json::Value::as_array);
    let decorator_generators = decorator_generators_json.get("generators").and_then(serde_json::Value::as_array);
    let decorator_ore_spot_ok = decorator_ores.map(|rows| {
        let find = |name: &str| rows.iter().find(|row| row.get("ore").and_then(serde_json::Value::as_str) == Some(name));
        find("dirt").map(|row| row["block"] == "dirt" && row["meta"] == 0 && row["size"] == 33 && row["count"] == 10 && row["placement"] == "range" && row["minHeight"] == 0 && row["maxHeight"] == 256).unwrap_or(false)
            && find("granite").map(|row| row["block"] == "stone" && row["meta"] == 1 && row["size"] == 33 && row["count"] == 10 && row["maxHeight"] == 80).unwrap_or(false)
            && find("coal").map(|row| row["block"] == "coal_ore" && row["size"] == 17 && row["count"] == 20 && row["maxHeight"] == 128).unwrap_or(false)
            && find("redstone").map(|row| row["block"] == "redstone_ore" && row["size"] == 8 && row["count"] == 8 && row["maxHeight"] == 16).unwrap_or(false)
            && find("lapis").map(|row| row["block"] == "lapis_ore" && row["size"] == 7 && row["count"] == 1 && row["placement"] == "center" && row["centerHeight"] == 16 && row["spread"] == 16).unwrap_or(false)
    }).unwrap_or(false);
    let decorator_generator_spot_ok = decorator_generators.map(|rows| {
        let find = |kind: &str| rows.iter().find(|row| row.get("kind").and_then(serde_json::Value::as_str) == Some(kind));
        let has_field = |row: &serde_json::Value, key: &str| row.get("fields").and_then(serde_json::Value::as_array).map(|fields| fields.iter().any(|field| {
            let owner = field.get("owner").and_then(serde_json::Value::as_str).unwrap_or("");
            let name = field.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
            let kind = field.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
            format!("{owner}.{name}:{kind}") == key
        })).unwrap_or(false);
        find("clay").map(|row| row["class"] == "azn" && has_field(row, "azn.a:block") && has_field(row, "azn.b:int")).unwrap_or(false)
            && find("sand").map(|row| row["class"] == "baq" && has_field(row, "baq.a:block") && row["fields"][0]["block"] == "sand").unwrap_or(false)
            && find("flower").map(|row| row["class"] == "azv" && has_field(row, "azv.a:block") && has_field(row, "azv.b:state")).unwrap_or(false)
            && find("brown_mushroom").map(|row| row["class"] == "azl" && has_field(row, "azl.a:block")).unwrap_or(false)
            && find("big_mushroom").map(|row| row["class"] == "bab" && row["fields"].as_array().map(|f| f.is_empty()).unwrap_or(false)).unwrap_or(false)
            && find("reeds").map(|row| row["class"] == "bao").unwrap_or(false)
            && find("cactus").map(|row| row["class"] == "azm").unwrap_or(false)
            && find("waterlily").map(|row| row["class"] == "baz").unwrap_or(false)
    }).unwrap_or(false);
    let decorator_shape_ok = decorator_ores.map(|rows| rows.iter().all(|row| {
        row.get("field").and_then(serde_json::Value::as_str).is_some()
            && row.get("ore").and_then(serde_json::Value::as_str).is_some()
            && row.get("class").and_then(serde_json::Value::as_str) == Some("bal")
            && row.get("block").and_then(serde_json::Value::as_str).is_some()
            && row.get("meta").and_then(serde_json::Value::as_i64).is_some()
            && row.get("size").and_then(serde_json::Value::as_i64).is_some()
            && row.get("count").and_then(serde_json::Value::as_i64).is_some()
    })).unwrap_or(false) && decorator_generators.map(|rows| rows.iter().all(|row| {
        row.get("field").and_then(serde_json::Value::as_str).is_some()
            && row.get("kind").and_then(serde_json::Value::as_str).is_some()
            && row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("fields").and_then(serde_json::Value::as_array).is_some()
    })).unwrap_or(false);
    if decorator_ore_count != Some(11)
        || decorator_generator_count != Some(10)
        || decorator_failures != Some(0)
        || decorator_ores.map(|rows| rows.len()) != Some(11)
        || decorator_generators.map(|rows| rows.len()) != Some(10)
        || !decorator_shape_ok
        || !decorator_ore_spot_ok
        || !decorator_generator_spot_ok
    {
        return Err(format!(
            "1.12.2 biome decorator generator table is incomplete: ores={decorator_ore_count:?}, generators={decorator_generator_count:?}, failures={decorator_failures:?}, oreRows={:?}, generatorRows={:?}, shape={decorator_shape_ok}, oreSpots={decorator_ore_spot_ok}, generatorSpots={decorator_generator_spot_ok}",
            decorator_ores.map(|rows| rows.len()),
            decorator_generators.map(|rows| rows.len())
        ));
    }
    let piece_weights_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("structure-piece-weights.json"))?)
            .map_err(|e| format!("structure-piece-weights.json: {e}"))?;
    let piece_stronghold_count = piece_weights_json.get("strongholdPieceCount").and_then(serde_json::Value::as_u64);
    let piece_village_sizes = piece_weights_json.get("villageSizes").and_then(serde_json::Value::as_u64);
    let piece_fortress_count = piece_weights_json.get("fortressSpawnCount").and_then(serde_json::Value::as_u64);
    let piece_failures = piece_weights_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let piece_stronghold = piece_weights_json.get("strongholdPieces").and_then(serde_json::Value::as_array);
    let piece_villages = piece_weights_json.get("villagePieces").and_then(serde_json::Value::as_array);
    let piece_fortress = piece_weights_json.get("fortressSpawns").and_then(serde_json::Value::as_array);
    let piece_shape_ok = piece_stronghold.map(|rows| rows.iter().all(|row| {
        row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("piece").and_then(serde_json::Value::as_str).is_some()
            && row.get("weight").and_then(serde_json::Value::as_i64).is_some()
            && row.get("placedCount").and_then(serde_json::Value::as_i64).is_some()
            && row.get("maxPlaceCount").and_then(serde_json::Value::as_i64).is_some()
    })).unwrap_or(false) && piece_villages.map(|sizes| sizes.iter().all(|size| {
        size.get("size").and_then(serde_json::Value::as_i64).is_some()
            && size.get("pieces").and_then(serde_json::Value::as_array).map(|rows| rows.len() >= 8 && rows.iter().all(|row| {
                row.get("class").and_then(serde_json::Value::as_str).is_some()
                    && row.get("piece").and_then(serde_json::Value::as_str).is_some()
                    && row.get("weight").and_then(serde_json::Value::as_i64).is_some()
                    && row.get("maxPlaceCount").and_then(serde_json::Value::as_i64).is_some()
            })).unwrap_or(false)
    })).unwrap_or(false) && piece_fortress.map(|rows| rows.iter().all(|row| {
        row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("entity").and_then(serde_json::Value::as_str).map(|s| !s.is_empty()).unwrap_or(false)
            && row.get("weight").and_then(serde_json::Value::as_i64).is_some()
            && row.get("minGroup").and_then(serde_json::Value::as_i64).is_some()
            && row.get("maxGroup").and_then(serde_json::Value::as_i64).is_some()
    })).unwrap_or(false);
    let piece_spot_ok = piece_stronghold.map(|rows| {
        rows.iter().any(|row| row["class"] == "bbt$n" && row["piece"] == "straight" && row["weight"] == 40 && row["maxPlaceCount"] == 0)
            && rows.iter().any(|row| row["class"] == "bbt$g" && row["piece"] == "portal_room" && row["weight"] == 20 && row["maxPlaceCount"] == 1)
    }).unwrap_or(false) && piece_villages.map(|sizes| {
        sizes.len() == 3
            && sizes[0]["pieces"].as_array().map(|rows| rows.len() == 8 && rows.iter().any(|row| row["class"] == "bcb$g" && row["weight"] == 4 && row["maxPlaceCount"] == 2)).unwrap_or(false)
            && sizes[1]["pieces"].as_array().map(|rows| rows.len() == 8 && rows.iter().any(|row| row["class"] == "bcb$g" && row["maxPlaceCount"] == 5)).unwrap_or(false)
            && sizes[2]["pieces"].as_array().map(|rows| rows.len() == 8 && rows.iter().any(|row| row["class"] == "bcb$h" && row["piece"] == "wood_hut" && row["maxPlaceCount"] == 8)).unwrap_or(false)
    }).unwrap_or(false) && piece_fortress.map(|rows| {
        rows.iter().any(|row| row["class"] == "acq" && row["entity"] == "blaze" && row["weight"] == 10 && row["minGroup"] == 2 && row["maxGroup"] == 3)
            && rows.iter().any(|row| row["class"] == "add" && row["entity"] == "magma_cube" && row["weight"] == 3 && row["minGroup"] == 4 && row["maxGroup"] == 4)
            && rows.iter().any(|row| row["class"] == "ads" && row["entity"] == "wither_skeleton" && row["weight"] == 8 && row["minGroup"] == 5 && row["maxGroup"] == 5)
    }).unwrap_or(false);
    if piece_stronghold_count != Some(11)
        || piece_village_sizes != Some(3)
        || piece_fortress_count != Some(5)
        || piece_failures != Some(0)
        || piece_stronghold.map(|rows| rows.len()) != Some(11)
        || piece_villages.map(|rows| rows.len()) != Some(3)
        || piece_fortress.map(|rows| rows.len()) != Some(5)
        || !piece_shape_ok
        || !piece_spot_ok
    {
        return Err(format!(
            "1.12.2 structure piece weight table is incomplete: stronghold={piece_stronghold_count:?}, villageSizes={piece_village_sizes:?}, fortress={piece_fortress_count:?}, failures={piece_failures:?}, shape={piece_shape_ok}, spots={piece_spot_ok}"
        ));
    }
    let chunk_generator_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("chunk-generator-settings.json"))?)
            .map_err(|e| format!("chunk-generator-settings.json: {e}"))?;
    let chunk_generator_fields = chunk_generator_json.get("fieldCount").and_then(serde_json::Value::as_u64);
    let chunk_generator_failures = chunk_generator_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let chunk_generator_settings = chunk_generator_json.get("settings").and_then(serde_json::Value::as_object);
    let generator_ok = chunk_generator_settings.map(|settings| {
        settings.len() == 79
            && settings.get("seaLevel").and_then(serde_json::Value::as_i64) == Some(63)
            && settings.get("useCaves").and_then(serde_json::Value::as_bool) == Some(true)
            && settings.get("useVillages").and_then(serde_json::Value::as_bool) == Some(true)
            && settings.get("useLavaOceans").and_then(serde_json::Value::as_bool) == Some(false)
            && settings.get("dirtCount").and_then(serde_json::Value::as_i64) == Some(10)
            && settings.get("coalSize").and_then(serde_json::Value::as_i64) == Some(17)
            && settings.get("coalCount").and_then(serde_json::Value::as_i64) == Some(20)
            && settings.get("diamondCount").and_then(serde_json::Value::as_i64) == Some(1)
            && settings.get("fixedBiome").and_then(serde_json::Value::as_i64) == Some(-1)
            && settings.get("coordinateScale").and_then(serde_json::Value::as_f64).map(|value| (value - 684.412).abs() < 1e-4).unwrap_or(false)
    }).unwrap_or(false);
    if chunk_generator_fields != Some(79)
        || chunk_generator_failures != Some(0)
        || chunk_generator_json.get("preset").and_then(serde_json::Value::as_str) != Some("default")
        || !generator_ok
    {
        return Err(format!(
            "1.12.2 chunk generator settings are incomplete: fields={chunk_generator_fields:?}, failures={chunk_generator_failures:?}, preset={:?}, settings={:?}",
            chunk_generator_json.get("preset"),
            chunk_generator_settings.map(|settings| settings.len())
        ));
    }
    let structure_generation_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("structure-generation.json"))?)
            .map_err(|e| format!("structure-generation.json: {e}"))?;
    let structure_generators = structure_generation_json.get("generators").and_then(serde_json::Value::as_u64);
    let structure_failures = structure_generation_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let structure_rows = structure_generation_json.get("data").and_then(serde_json::Value::as_array);
    let structure_row = |name: &str| {
        structure_rows.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    let structure_num = |name: &str, key: &str| {
        structure_row(name).and_then(|row| row.get(key)).and_then(serde_json::Value::as_f64)
    };
    let structure_list = |name: &str, key: &str| {
        structure_row(name).and_then(|row| row.get(key)).and_then(serde_json::Value::as_array)
    };
    let structure_shape_ok = structure_rows.map(|rows| rows.iter().all(|row| {
        row.get("name").and_then(serde_json::Value::as_str).is_some()
            && row.get("class").and_then(serde_json::Value::as_str).is_some()
            && row.get("range").and_then(serde_json::Value::as_i64).is_some()
    })).unwrap_or(false);
    let structure_spots_ok = structure_row("stronghold").and_then(|row| row.get("distance")).and_then(serde_json::Value::as_f64) == Some(32.0)
        && structure_num("stronghold", "count") == Some(3.0)
        && structure_list("stronghold", "allowedBiomes").map(|list| list.len()) == Some(52)
        && structure_num("village", "distance") == Some(32.0)
        && structure_num("village", "separation") == Some(8.0)
        && structure_list("village", "spawnBiomes").map(|list| list.len()) == Some(4)
        && structure_num("mineshaft", "chance").map(|value| (value - 0.004).abs() < 1e-9) == Some(true)
        && structure_num("scattered_feature", "distance") == Some(32.0)
        && structure_num("scattered_feature", "separation") == Some(8.0)
        && structure_list("scattered_feature", "spawnBiomes").map(|list| list.len()) == Some(7)
        && structure_num("ocean_monument", "distance") == Some(32.0)
        && structure_num("ocean_monument", "separation") == Some(5.0)
        && structure_list("ocean_monument", "spawnBiomes").map(|list| list.len()) == Some(5)
        && structure_list("ocean_monument", "deepOceanBiomes").map(|list| list.len()) == Some(1)
        && structure_num("woodland_mansion", "distance") == Some(80.0)
        && structure_num("woodland_mansion", "separation") == Some(20.0)
        && structure_num("nether_bridge", "range") == Some(8.0);
    if structure_generators != Some(7)
        || structure_failures != Some(0)
        || structure_rows.map(|rows| rows.len()) != Some(7)
        || !structure_shape_ok
        || !structure_spots_ok
    {
        return Err(format!(
            "1.12.2 structure generation table is incomplete: generators={structure_generators:?}, failures={structure_failures:?}, rows={:?}, shape={structure_shape_ok}, spots={structure_spots_ok}",
            structure_rows.map(|rows| rows.len())
        ));
    }
    let drops_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("block-drops.json"))?)
            .map_err(|e| format!("block-drops.json: {e}"))?;
    let drop_blocks = drops_json.get("blocks").and_then(serde_json::Value::as_u64);
    let drop_failures = drops_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let drop_rows = drops_json.get("data").and_then(serde_json::Value::as_array);
    let stone_drop = drop_rows
        .and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("stone"))))
        .and_then(|row| row.get("drops"))
        .and_then(serde_json::Value::as_array)
        .and_then(|drops| drops.first());
    if drop_blocks != Some(254)
        || drop_rows.map(|rows| rows.len()) != Some(254)
        || drop_failures != Some(0)
        || drops_json.get("randomized").and_then(serde_json::Value::as_u64).unwrap_or(0) == 0
        || stone_drop.and_then(|drop| drop.get("item")).and_then(serde_json::Value::as_str) != Some("cobblestone")
        || drop_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("coal_ore")))).and_then(|row| row.get("drops")).and_then(serde_json::Value::as_array).and_then(|drops| drops.first()).and_then(|drop| drop.get("item")).and_then(serde_json::Value::as_str) != Some("coal")
    {
        return Err(format!("1.12.2 block drop probes are incomplete: blocks={drop_blocks:?}, failures={drop_failures:?}, rows={:?}", drop_rows.map(|rows| rows.len())));
    }
    let spawns_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("biome-spawns.json"))?)
            .map_err(|e| format!("biome-spawns.json: {e}"))?;
    let spawn_biomes = spawns_json.get("biomes").and_then(serde_json::Value::as_u64);
    let spawn_entries = spawns_json.get("entries").and_then(serde_json::Value::as_u64);
    let spawn_rows = spawns_json.get("data").and_then(serde_json::Value::as_array);
    let plains_pig = spawn_rows
        .and_then(|rows| rows.iter().find(|row| row.get("id") == Some(&serde_json::json!(1))))
        .and_then(|row| row.get("spawns"))
        .and_then(|spawns| spawns.get("CREATURE"))
        .and_then(serde_json::Value::as_array)
        .and_then(|rows| rows.iter().find(|row| row.get("entity") == Some(&serde_json::json!("pig"))));
    if spawn_biomes != Some(62)
        || spawn_rows.map(|rows| rows.len()) != Some(62)
        || spawn_entries != Some(798)
        || spawns_json.get("spawnTypes") != Some(&serde_json::json!(["MONSTER", "CREATURE", "AMBIENT", "WATER_CREATURE"]))
        || plains_pig.and_then(|pig| pig.get("weight")).and_then(serde_json::Value::as_u64) != Some(10)
        || plains_pig.and_then(|pig| pig.get("minCount")).and_then(serde_json::Value::as_u64) != Some(4)
        || plains_pig.and_then(|pig| pig.get("maxCount")).and_then(serde_json::Value::as_u64) != Some(4)
    {
        return Err(format!("1.12.2 biome spawn lists are incomplete: biomes={spawn_biomes:?}, entries={spawn_entries:?}, rows={:?}", spawn_rows.map(|rows| rows.len())));
    }
    let tabs_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("creative-tabs.json"))?)
            .map_err(|e| format!("creative-tabs.json: {e}"))?;
    let tab_count = tabs_json.get("tabs").and_then(serde_json::Value::as_u64);
    let tab_item_total = tabs_json.get("items").and_then(serde_json::Value::as_u64);
    let tab_failures = tabs_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let tab_rows = tabs_json.get("data").and_then(serde_json::Value::as_array);
    let building_tab = tab_rows.and_then(|rows| rows.iter().find(|row| row.get("label") == Some(&serde_json::json!("itemGroup.buildingBlocks"))));
    let search_tab = tab_rows.and_then(|rows| rows.iter().find(|row| row.get("label") == Some(&serde_json::json!("itemGroup.search"))));
    let brewing_tab = tab_rows.and_then(|rows| rows.iter().find(|row| row.get("label") == Some(&serde_json::json!("itemGroup.brewing"))));
    let building_items = building_tab.and_then(|tab| tab.get("items")).and_then(serde_json::Value::as_array);
    let search_items = search_tab.and_then(|tab| tab.get("items")).and_then(serde_json::Value::as_array);
    let brewing_items = brewing_tab.and_then(|tab| tab.get("items")).and_then(serde_json::Value::as_array);
    if tab_count != Some(12)
        || tab_item_total != Some(1726)
        || tab_failures != Some(0)
        || tab_rows.map(|rows| rows.len()) != Some(12)
        || building_items.map(|items| items.len()) != Some(197)
        || building_items.and_then(|items| items.first()).and_then(|item| item.get("item")).and_then(serde_json::Value::as_str) != Some("stone")
        || !search_items.map(|items| items.iter().any(|item| item.get("item") == Some(&serde_json::json!("spawn_egg")) && item.get("nbt") == Some(&serde_json::json!("{EntityTag:{id:\"minecraft:pig\"}}")))).unwrap_or(false)
        || !search_items.map(|items| items.iter().any(|item| item.get("item") == Some(&serde_json::json!("enchanted_book")) && item.get("nbt").and_then(serde_json::Value::as_str).map(|tag| tag.starts_with("{StoredEnchantments:")).unwrap_or(false))).unwrap_or(false)
        || brewing_items.and_then(|items| items.get(1)).and_then(|item| item.get("item")).and_then(serde_json::Value::as_str) != Some("potion")
        || brewing_items.and_then(|items| items.get(1)).and_then(|item| item.get("nbt")) != Some(&serde_json::json!("{Potion:\"minecraft:water\"}"))
        || tab_rows.and_then(|rows| rows.get(4)).and_then(|tab| tab.get("special")).and_then(serde_json::Value::as_str) != Some("hotbar_throws_in_vanilla")
    {
        return Err(format!("1.12.2 creative tabs are incomplete: tabs={tab_count:?}, items={tab_item_total:?}, failures={tab_failures:?}, rows={:?}", tab_rows.map(|rows| rows.len())));
    }
    let enchantments_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("enchantments.json"))?)
            .map_err(|e| format!("enchantments.json: {e}"))?;
    let enchantment_count = enchantments_json.get("count").and_then(serde_json::Value::as_u64);
    let enchantment_failures = enchantments_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let enchantment_rows = enchantments_json.get("data").and_then(serde_json::Value::as_array);
    let protection = enchantment_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:protection"))));
    let mending = enchantment_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:mending"))));
    let binding_curse = enchantment_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:binding_curse"))));
    if enchantment_count != Some(30)
        || enchantment_failures != Some(0)
        || enchantment_rows.map(|rows| rows.len()) != Some(30)
        || protection.and_then(|row| row.get("maxLevel")).and_then(serde_json::Value::as_u64) != Some(4)
        || protection.and_then(|row| row.get("minEnchantability")) != Some(&serde_json::json!([1, 12, 23, 34]))
        || protection.and_then(|row| row.get("maxEnchantability")) != Some(&serde_json::json!([12, 23, 34, 45]))
        || protection.and_then(|row| row.get("slots")) != Some(&serde_json::json!(["HEAD", "CHEST", "LEGS", "FEET"]))
        || mending.and_then(|row| row.get("id")).and_then(serde_json::Value::as_u64) != Some(70)
        || mending.and_then(|row| row.get("curse")).and_then(serde_json::Value::as_bool) != Some(false)
        || binding_curse.and_then(|row| row.get("curse")).and_then(serde_json::Value::as_bool) != Some(true)
    {
        return Err(format!("1.12.2 enchantments are incomplete: count={enchantment_count:?}, failures={enchantment_failures:?}, rows={:?}", enchantment_rows.map(|rows| rows.len())));
    }
    let potions_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("potion-types.json"))?)
            .map_err(|e| format!("potion-types.json: {e}"))?;
    let potion_count = potions_json.get("count").and_then(serde_json::Value::as_u64);
    let potion_failures = potions_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let potion_rows = potions_json.get("data").and_then(serde_json::Value::as_array);
    let empty_potion = potion_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:empty"))));
    let healing_potion = potion_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:healing"))));
    let strong_strength = potion_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!("minecraft:strong_strength"))));
    if potion_count != Some(37)
        || potion_failures != Some(0)
        || potion_rows.map(|rows| rows.len()) != Some(37)
        || empty_potion.and_then(|row| row.get("effects")).and_then(serde_json::Value::as_array).map(Vec::len) != Some(0)
        || healing_potion.and_then(|row| row.get("instant")).and_then(serde_json::Value::as_bool) != Some(true)
        || healing_potion.and_then(|row| row.get("effects")).and_then(serde_json::Value::as_array).and_then(|rows| rows.first()).and_then(|effect| effect.get("effect")).and_then(serde_json::Value::as_str) != Some("effect.heal")
        || strong_strength.and_then(|row| row.get("effects")).and_then(serde_json::Value::as_array).and_then(|rows| rows.first()).and_then(|effect| effect.get("effect")).and_then(serde_json::Value::as_str) != Some("effect.damageBoost")
        || strong_strength.and_then(|row| row.get("effects")).and_then(serde_json::Value::as_array).and_then(|rows| rows.first()).and_then(|effect| effect.get("duration")).and_then(serde_json::Value::as_u64) != Some(1800)
        || strong_strength.and_then(|row| row.get("effects")).and_then(serde_json::Value::as_array).and_then(|rows| rows.first()).and_then(|effect| effect.get("amplifier")).and_then(serde_json::Value::as_u64) != Some(1)
    {
        return Err(format!("1.12.2 potion types are incomplete: count={potion_count:?}, failures={potion_failures:?}, rows={:?}", potion_rows.map(|rows| rows.len())));
    }
    let effects_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("mob-effects.json"))?)
            .map_err(|e| format!("mob-effects.json: {e}"))?;
    let effect_count = effects_json.get("count").and_then(serde_json::Value::as_u64);
    let effect_failures = effects_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let effect_attr_failures = effects_json.get("attributeFailures").and_then(serde_json::Value::as_array);
    let effect_rows = effects_json.get("data").and_then(serde_json::Value::as_array);
    let effect_row = |name: &str| {
        effect_rows.and_then(|rows| rows.iter().find(|row| row.get("name") == Some(&serde_json::json!(name))))
    };
    let speed_effect = effect_row("minecraft:speed");
    let heal_effect = effect_row("minecraft:instant_health");
    let strength_effect = effect_row("minecraft:strength");
    fn effect_modifier(row: Option<&serde_json::Value>) -> Option<&serde_json::Value> {
        row.and_then(|row| row.get("attributeModifiers"))
            .and_then(serde_json::Value::as_array)
            .and_then(|mods| mods.first())
    }
    if effect_count != Some(27)
        || effect_failures != Some(0)
        || effect_attr_failures.map(|items| !items.is_empty()).unwrap_or(true)
        || effect_rows.map(|rows| rows.len()) != Some(27)
        || speed_effect.and_then(|row| row.get("localizedName")).and_then(serde_json::Value::as_str) != Some("effect.moveSpeed")
        || speed_effect.and_then(|row| row.get("liquidColor")).and_then(serde_json::Value::as_i64) != Some(8171462)
        || speed_effect.and_then(|row| row.get("beneficial")).and_then(serde_json::Value::as_bool) != Some(true)
        || effect_modifier(speed_effect).and_then(|m| m.get("attribute")).and_then(serde_json::Value::as_str) != Some("minecraft:generic.movementSpeed")
        || effect_modifier(speed_effect).and_then(|m| m.get("effectiveAmountLevel1")).and_then(serde_json::Value::as_f64) != Some(0.20000000298023224)
        || heal_effect.and_then(|row| row.get("instant")).and_then(serde_json::Value::as_bool) != Some(true)
        || effect_modifier(strength_effect).and_then(|m| m.get("effectiveAmountLevel1")).and_then(serde_json::Value::as_f64) != Some(3.0)
        || effect_modifier(strength_effect).and_then(|m| m.get("effectiveAmountLevel2")).and_then(serde_json::Value::as_f64) != Some(6.0)
    {
        return Err(format!("1.12.2 mob effects are incomplete: count={effect_count:?}, failures={effect_failures:?}, attrFailures={effect_attr_failures:?}, rows={:?}", effect_rows.map(|rows| rows.len())));
    }
    let placements_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("entity-spawn-placements.json"))?)
            .map_err(|e| format!("entity-spawn-placements.json: {e}"))?;
    let placement_count = placements_json.get("count").and_then(serde_json::Value::as_u64);
    let placement_failures = placements_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let placement_rows = placements_json.get("data").and_then(serde_json::Value::as_array);
    let placement_of = |name: &str| -> Option<&str> {
        placement_rows
            .and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
            .and_then(|row| row.get("placement"))
            .and_then(serde_json::Value::as_str)
    };
    if placement_count != Some(41)
        || placement_failures != Some(0)
        || placement_rows.map(|rows| rows.len()) != Some(41)
        || placement_of("cow") != Some("ON_GROUND")
        || placement_of("bat") != Some("ON_GROUND")
        || placement_of("squid") != Some("IN_WATER")
        || placement_of("guardian") != Some("IN_WATER")
        || placement_rows.map(|rows| rows.iter().any(|row| !matches!(row.get("placement").and_then(serde_json::Value::as_str), Some("ON_GROUND" | "IN_AIR" | "IN_WATER")))).unwrap_or(true)
    {
        return Err(format!("1.12.2 entity spawn placements are incomplete: count={placement_count:?}, failures={placement_failures:?}, rows={:?}", placement_rows.map(|rows| rows.len())));
    }
    let attributes_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("entity-attributes.json"))?)
            .map_err(|e| format!("entity-attributes.json: {e}"))?;
    let attribute_count = attributes_json.get("count").and_then(serde_json::Value::as_u64);
    let attribute_failures = attributes_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let attribute_definitions = attributes_json.get("attributeDefinitions").and_then(serde_json::Value::as_array);
    let attribute_rows = attributes_json.get("data").and_then(serde_json::Value::as_array);
    let attribute_base = |name: &str, attribute: &str| -> Option<f64> {
        attribute_rows
            .and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
            .and_then(|row| row.get("attributes"))
            .and_then(serde_json::Value::as_array)
            .and_then(|entries| entries.iter().find(|entry| entry.get("attribute").and_then(serde_json::Value::as_str) == Some(attribute)))
            .and_then(|entry| entry.get("baseValue"))
            .and_then(serde_json::Value::as_f64)
    };
    if attribute_count != Some(50)
        || attribute_failures != Some(0)
        || attribute_rows.map(|rows| rows.len()) != Some(50)
        || attribute_definitions.map(|rows| rows.len()) != Some(10)
        || attribute_base("cow", "minecraft:generic.maxHealth") != Some(10.0)
        || attribute_base("ender_dragon", "minecraft:generic.maxHealth") != Some(200.0)
        || attribute_base("wither", "minecraft:generic.armor") != Some(4.0)
        || attribute_base("zombie", "minecraft:zombie.spawnReinforcements").map(|value| (value - 0.0637417434848368).abs() > 1e-12).unwrap_or(true)
    {
        return Err(format!("1.12.2 entity attributes are incomplete: count={attribute_count:?}, failures={attribute_failures:?}, definitions={:?}, rows={:?}", attribute_definitions.map(|rows| rows.len()), attribute_rows.map(|rows| rows.len())));
    }
    let entity_dimensions_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("entity-dimensions.json"))?)
            .map_err(|e| format!("entity-dimensions.json: {e}"))?;
    let dimension_entity_count = entity_dimensions_json.get("count").and_then(serde_json::Value::as_u64);
    let dimension_entity_failures = entity_dimensions_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let dimension_entity_rows = entity_dimensions_json.get("data").and_then(serde_json::Value::as_array);
    let dimension_entity = |name: &str| {
        dimension_entity_rows.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    if dimension_entity_count != Some(83)
        || dimension_entity_failures != Some(0)
        || dimension_entity_rows.map(|rows| rows.len()) != Some(83)
        || dimension_entity("pig").and_then(|row| row.get("width")).and_then(serde_json::Value::as_f64) != Some(0.8999999761581421)
        || dimension_entity("pig").and_then(|row| row.get("eyeHeight")).and_then(serde_json::Value::as_f64) != Some(0.7649999856948853)
        || dimension_entity("ender_dragon").and_then(|row| row.get("width")).and_then(serde_json::Value::as_f64) != Some(16.0)
        || dimension_entity("ender_dragon").and_then(|row| row.get("fireImmune")).and_then(serde_json::Value::as_bool) != Some(true)
        || dimension_entity("wither").and_then(|row| row.get("fireImmune")).and_then(serde_json::Value::as_bool) != Some(true)
        || dimension_entity_rows.map(|rows| rows.iter().any(|row| {
            let width = row.get("width").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let height = row.get("height").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let eye = row.get("eyeHeight").and_then(serde_json::Value::as_f64).unwrap_or(-1.0);
            width <= 0.0 || height <= 0.0 || eye < -1.0
                || row.get("stepHeight").and_then(serde_json::Value::as_f64).is_none()
                || row.get("fireImmune").and_then(serde_json::Value::as_bool).is_none()
        })).unwrap_or(true)
    {
        return Err(format!(
            "1.12.2 entity dimensions are incomplete: count={dimension_entity_count:?}, failures={dimension_entity_failures:?}, rows={:?}",
            dimension_entity_rows.map(|rows| rows.len())
        ));
    }
    let world_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("world-profile.json"))?)
            .map_err(|e| format!("world-profile.json: {e}"))?;
    let world_failures = world_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let world_dimensions = world_json.get("dimensions").and_then(serde_json::Value::as_array);
    let world_types = world_json.get("worldTypes").and_then(serde_json::Value::as_array);
    let world_dimension = |name: &str| {
        world_dimensions.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    let world_type = |name: &str| {
        world_types.and_then(|rows| rows.iter().find(|row| row.get("name").and_then(serde_json::Value::as_str) == Some(name)))
    };
    if world_json.get("count").and_then(serde_json::Value::as_u64) != Some(3)
        || world_json.get("worldTypeCount").and_then(serde_json::Value::as_u64) != Some(7)
        || world_json.get("worldDefaults").and_then(|v| v.get("seaLevel")).and_then(serde_json::Value::as_u64) != Some(63)
        || world_failures != Some(0)
        || world_dimensions.map(|rows| rows.len()) != Some(3)
        || world_types.map(|rows| rows.len()) != Some(7)
        || world_dimension("overworld").and_then(|row| row.get("id")).and_then(serde_json::Value::as_i64) != Some(0)
        || world_dimension("overworld").and_then(|row| row.get("provider")).and_then(|p| p.get("isSurfaceWorld")).and_then(serde_json::Value::as_bool) != Some(true)
        || world_dimension("the_nether").and_then(|row| row.get("id")).and_then(serde_json::Value::as_i64) != Some(-1)
        || world_dimension("the_nether").and_then(|row| row.get("provider")).and_then(|p| p.get("canRespawnHere")).and_then(serde_json::Value::as_bool) != Some(false)
        || world_dimension("the_end").and_then(|row| row.get("provider")).and_then(|p| p.get("cloudHeight")).and_then(serde_json::Value::as_f64) != Some(8.0)
        || world_type("default").and_then(|row| row.get("versioned")).and_then(serde_json::Value::as_bool) != Some(true)
        || world_type("amplified").and_then(|row| row.get("amplified")).and_then(serde_json::Value::as_bool) != Some(true)
        || world_type("default_1_1").and_then(|row| row.get("canBeCreated")).and_then(serde_json::Value::as_bool) != Some(false)
    {
        return Err(format!("1.12.2 world profile is incomplete: count={:?}, worldTypes={:?}, failures={world_failures:?}", world_dimensions.map(|rows| rows.len()), world_types.map(|rows| rows.len())));
    }
    let brewing_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("brewing-recipes.json"))?)
            .map_err(|e| format!("brewing-recipes.json: {e}"))?;
    let brewing_mixes_count = brewing_json.get("mixes").and_then(serde_json::Value::as_u64);
    let brewing_conversions_count = brewing_json.get("conversions").and_then(serde_json::Value::as_u64);
    let brewing_ingredients_count = brewing_json.get("ingredients").and_then(serde_json::Value::as_u64);
    let brewing_failures_count = brewing_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let brewing_mix_rows = brewing_json.get("mixData").and_then(serde_json::Value::as_array);
    let brewing_conv_rows = brewing_json.get("conversionData").and_then(serde_json::Value::as_array);
    let brewing_ing_rows = brewing_json.get("ingredientData").and_then(serde_json::Value::as_array);
    let wart_mix = brewing_mix_rows.and_then(|rows| rows.iter().find(|row| row.get("ingredient") == Some(&serde_json::json!("0:minecraft:nether_wart"))));
    let healing_mix = brewing_mix_rows.and_then(|rows| rows.iter().find(|row| row.get("input") == Some(&serde_json::json!("minecraft:awkward")) && row.get("ingredient") == Some(&serde_json::json!("0:minecraft:speckled_melon"))));
    if brewing_mixes_count != Some(49)
        || brewing_conversions_count != Some(2)
        || brewing_ingredients_count != Some(3)
        || brewing_failures_count != Some(0)
        || brewing_mix_rows.map(|rows| rows.len()) != Some(49)
        || brewing_conv_rows.map(|rows| rows.len()) != Some(2)
        || brewing_ing_rows.map(|rows| rows.len()) != Some(3)
        || wart_mix.and_then(|row| row.get("input")).and_then(serde_json::Value::as_str) != Some("minecraft:water")
        || wart_mix.and_then(|row| row.get("output")).and_then(serde_json::Value::as_str) != Some("minecraft:awkward")
        || healing_mix.and_then(|row| row.get("output")).and_then(serde_json::Value::as_str) != Some("minecraft:healing")
        || brewing_conv_rows.and_then(|rows| rows.first()).and_then(|row| row.get("inputItem")).and_then(serde_json::Value::as_str) != Some("minecraft:potion")
        || brewing_conv_rows.and_then(|rows| rows.first()).and_then(|row| row.get("outputItem")).and_then(serde_json::Value::as_str) != Some("minecraft:splash_potion")
        || brewing_conv_rows.and_then(|rows| rows.get(1)).and_then(|row| row.get("outputItem")).and_then(serde_json::Value::as_str) != Some("minecraft:lingering_potion")
        || brewing_ing_rows != Some(&vec![serde_json::json!("0:minecraft:potion"), serde_json::json!("0:minecraft:splash_potion"), serde_json::json!("0:minecraft:lingering_potion")])
    {
        return Err(format!("1.12.2 brewing recipes are incomplete: mixes={brewing_mixes_count:?}, conversions={brewing_conversions_count:?}, ingredients={brewing_ingredients_count:?}, failures={brewing_failures_count:?}"));
    }
    let fuel_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("fuel-values.json"))?)
            .map_err(|e| format!("fuel-values.json: {e}"))?;
    let fuel_count = fuel_json.get("count").and_then(serde_json::Value::as_u64);
    let fuel_failures = fuel_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let fuel_rows = fuel_json.get("data").and_then(serde_json::Value::as_array);
    let fuel_has = |name: &str, meta: u64, burn: u64| {
        fuel_rows.map(|rows| rows.iter().any(|row| {
            row.get("item").and_then(serde_json::Value::as_str) == Some(name)
                && row.get("meta").and_then(serde_json::Value::as_u64) == Some(meta)
                && row.get("burnTime").and_then(serde_json::Value::as_u64) == Some(burn)
        })).unwrap_or(false)
    };
    if fuel_count != Some(1040)
        || fuel_failures != Some(0)
        || fuel_rows.map(|rows| rows.len()) != Some(1040)
        || !fuel_has("coal", 0, 1600)
        || !fuel_has("coal_block", 0, 16000)
        || !fuel_has("planks", 5, 300)
        || !fuel_has("lava_bucket", 0, 20000)
        || !fuel_has("wooden_sword", 0, 200)
        || !fuel_has("blaze_rod", 0, 2400)
        || !fuel_has("sapling", 0, 100)
    {
        return Err(format!("1.12.2 furnace fuel values are incomplete: count={fuel_count:?}, failures={fuel_failures:?}, rows={:?}", fuel_rows.map(|rows| rows.len())));
    }
    let models_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("block-models.json"))?)
            .map_err(|e| format!("block-models.json: {e}"))?;
    let model_count = models_json.get("models").and_then(serde_json::Value::as_u64);
    let model_blockstates = models_json.get("blockstates").and_then(serde_json::Value::as_u64);
    let model_referenced = models_json.get("referencedModels").and_then(serde_json::Value::as_u64);
    let model_variant_entries = models_json.get("variantEntries").and_then(serde_json::Value::as_u64);
    let model_multipart_parts = models_json.get("multipartParts").and_then(serde_json::Value::as_u64);
    let model_failures = models_json.get("failureCount").and_then(serde_json::Value::as_u64);
    let model_rows = models_json.get("modelData").and_then(serde_json::Value::as_array);
    let blockstate_rows = models_json.get("blockstateData").and_then(serde_json::Value::as_array);
    let stone_model = model_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("block/stone"))));
    let sword_model = model_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("item/diamond_sword"))));
    let bow_model = model_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("item/bow"))));
    let stone_blockstate = blockstate_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("stone"))));
    let fence_blockstate = blockstate_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("fence"))));
    if model_count != Some(1595)
        || model_blockstates != Some(407)
        || model_referenced != Some(783)
        || model_variant_entries != Some(2062)
        || model_multipart_parts != Some(242)
        || model_failures != Some(0)
        || model_rows.map(|rows| rows.len()) != Some(1595)
        || blockstate_rows.map(|rows| rows.len()) != Some(407)
        || stone_model.and_then(|row| row.get("textures")).and_then(|textures| textures.get("all")).and_then(serde_json::Value::as_str) != Some("blocks/stone")
        || stone_model.and_then(|row| row.get("elementCount")).and_then(serde_json::Value::as_u64) != Some(1)
        || sword_model.and_then(|row| row.get("builtinParent")).and_then(serde_json::Value::as_str) != Some("builtin/generated")
        || sword_model.and_then(|row| row.get("textures")).and_then(|textures| textures.get("layer0")).and_then(serde_json::Value::as_str) != Some("items/diamond_sword")
        || bow_model.and_then(|row| row.get("overrideCount")).and_then(serde_json::Value::as_u64) != Some(3)
        || stone_blockstate.and_then(|row| row.get("variants")).and_then(|variants| variants.get("normal")).and_then(serde_json::Value::as_array).and_then(|entries| entries.first()).and_then(|entry| entry.get("model")).and_then(serde_json::Value::as_str) != Some("block/stone")
        || !fence_blockstate.and_then(|row| row.get("multipart")).map(serde_json::Value::is_array).unwrap_or(false)
    {
        return Err(format!("1.12.2 block model graph is incomplete: models={model_count:?}, blockstates={model_blockstates:?}, failures={model_failures:?}, model_rows={:?}, blockstate_rows={:?}", model_rows.map(|rows| rows.len()), blockstate_rows.map(|rows| rows.len())));
    }
    let loot_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("loot-tables.json"))?)
            .map_err(|e| format!("loot-tables.json: {e}"))?;
    let loot_count = loot_json.get("tables").and_then(serde_json::Value::as_u64);
    let loot_rows = loot_json.get("data").and_then(serde_json::Value::as_array);
    if loot_count != Some(82)
        || loot_rows.map(|rows| rows.len()) != Some(82)
        || !loot_rows.map(|rows| rows.iter().any(|row| row.get("path") == Some(&serde_json::json!("chests/abandoned_mineshaft.json")))).unwrap_or(false)
        || !loot_rows.map(|rows| rows.iter().any(|row| row.get("path") == Some(&serde_json::json!("gameplay/fishing/fish.json")))).unwrap_or(false)
    {
        return Err(format!("1.12.2 loot tables are incomplete: tables={loot_count:?}, rows={:?}", loot_rows.map(|rows| rows.len())));
    }
    let adv_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("advancements.json"))?)
            .map_err(|e| format!("advancements.json: {e}"))?;
    let adv_count = adv_json.get("advancements").and_then(serde_json::Value::as_u64);
    let adv_rows = adv_json.get("data").and_then(serde_json::Value::as_array);
    let adv_triggers = adv_json.get("triggerTypes").and_then(serde_json::Value::as_array);
    let adv_story = adv_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("story/root.json"))));
    let adv_effects = adv_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("nether/all_effects.json"))));
    let adv_recipes = adv_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("recipes/root.json"))));
    if adv_count != Some(488)
        || adv_json.get("roots").and_then(serde_json::Value::as_u64) != Some(6)
        || adv_json.get("withDisplay").and_then(serde_json::Value::as_u64) != Some(55)
        || adv_json.get("criteria").and_then(serde_json::Value::as_u64) != Some(1093)
        || adv_triggers.map(|items| items.len()) != Some(27)
        || adv_rows.map(|rows| rows.len()) != Some(488)
        || adv_story.and_then(|row| row.get("criteriaTriggers")).and_then(serde_json::Value::as_array).map(|items| items.len()) != Some(1)
        || adv_story.and_then(|row| row.get("display")).and_then(|display| display.get("frame")).and_then(serde_json::Value::as_str) != Some("task")
        || adv_effects.and_then(|row| row.get("display")).and_then(|display| display.get("frame")).and_then(serde_json::Value::as_str) != Some("challenge")
        || adv_effects.and_then(|row| row.get("display")).and_then(|display| display.get("hidden")).and_then(serde_json::Value::as_bool) != Some(true)
        || adv_effects.and_then(|row| row.get("rewardExperience")).and_then(serde_json::Value::as_i64) != Some(1000)
        || adv_recipes.and_then(|row| row.get("displayPresent")).and_then(serde_json::Value::as_bool) != Some(false)
    {
        return Err(format!("1.12.2 advancements are incomplete: advancements={adv_count:?}, rows={:?}, roots={:?}, withDisplay={:?}, criteria={:?}", adv_rows.map(|rows| rows.len()), adv_json.get("roots"), adv_json.get("withDisplay"), adv_json.get("criteria")));
    }
    let st_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("structure-templates.json"))?)
            .map_err(|e| format!("structure-templates.json: {e}"))?;
    let st_count = st_json.get("structures").and_then(serde_json::Value::as_u64);
    let st_blocks = st_json.get("blocks").and_then(serde_json::Value::as_u64);
    let st_non_air = st_json.get("nonAirBlocks").and_then(serde_json::Value::as_u64);
    let st_block_entities = st_json.get("blockEntities").and_then(serde_json::Value::as_u64);
    let st_entities = st_json.get("entities").and_then(serde_json::Value::as_u64);
    let st_palette_entries = st_json.get("paletteEntries").and_then(serde_json::Value::as_u64);
    let st_folders = st_json.get("folders").and_then(serde_json::Value::as_object);
    let st_rows = st_json.get("data").and_then(serde_json::Value::as_array);
    let st_base = st_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("endcity/base_floor.nbt"))));
    let st_ship = st_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("endcity/ship.nbt"))));
    let st_igloo = st_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("igloo/igloo_bottom.nbt"))));
    let st_mansion = st_rows.and_then(|rows| rows.iter().find(|row| row.get("path") == Some(&serde_json::json!("mansion/1x1_a1.nbt"))));
    let st_shape_ok = st_rows.map(|rows| rows.iter().all(|row| {
        let palette_ok = row.get("paletteCount").and_then(serde_json::Value::as_u64)
            == row.get("palette").and_then(serde_json::Value::as_array).map(|items| items.len() as u64);
        let blocks = row.get("blocks").and_then(serde_json::Value::as_array);
        let blocks_ok = blocks.map(|items| {
            row.get("blockCount").and_then(serde_json::Value::as_u64) == Some(items.len() as u64)
                && items.iter().all(|block| block.as_array().map(|parts| {
                    parts.len() == 4
                        && parts[0].is_i64() && parts[1].is_i64() && parts[2].is_i64()
                        && parts[3].as_u64().map(|state| state < row["paletteCount"].as_u64().unwrap_or(0)).unwrap_or(false)
                }).unwrap_or(false))
        }).unwrap_or(false);
        let entities_ok = row.get("entityCount").and_then(serde_json::Value::as_u64)
            == row.get("entities").and_then(serde_json::Value::as_array).map(|items| items.len() as u64);
        let be_ok = row.get("blockEntityCount").and_then(serde_json::Value::as_u64)
            == row.get("blockEntities").and_then(serde_json::Value::as_array).map(|items| items.len() as u64);
        palette_ok && blocks_ok && entities_ok && be_ok
    })).unwrap_or(false);
    if st_count != Some(113)
        || st_blocks != Some(91067)
        || st_non_air != Some(23306)
        || st_block_entities != Some(195)
        || st_entities != Some(2)
        || st_palette_entries != Some(1079)
        || st_folders.map(|folders| folders.len()) != Some(4)
        || st_folders.and_then(|folders| folders.get("endcity")).and_then(serde_json::Value::as_u64) != Some(21)
        || st_folders.and_then(|folders| folders.get("fossils")).and_then(serde_json::Value::as_u64) != Some(16)
        || st_folders.and_then(|folders| folders.get("igloo")).and_then(serde_json::Value::as_u64) != Some(3)
        || st_folders.and_then(|folders| folders.get("mansion")).and_then(serde_json::Value::as_u64) != Some(73)
        || st_rows.map(|rows| rows.len()) != Some(113)
        || !st_shape_ok
        || st_base.and_then(|row| row.get("size")).and_then(serde_json::Value::as_array).map(|parts| parts.len()) != Some(3)
        || st_base.and_then(|row| row.get("blockCount")).and_then(serde_json::Value::as_u64) != Some(400)
        || st_base.and_then(|row| row.get("nonAirBlocks")).and_then(serde_json::Value::as_u64) != Some(150)
        || st_base.and_then(|row| row.get("blockEntityCount")).and_then(serde_json::Value::as_u64) != Some(2)
        || st_base.and_then(|row| row.get("author")).and_then(serde_json::Value::as_str) != Some("jeb_")
        || st_ship.and_then(|row| row.get("blockCount")).and_then(serde_json::Value::as_u64) != Some(9048)
        || st_ship.and_then(|row| row.get("nonAirBlocks")).and_then(serde_json::Value::as_u64) != Some(935)
        || st_igloo.and_then(|row| row.get("entityCount")).and_then(serde_json::Value::as_u64) != Some(2)
        || st_igloo.and_then(|row| row.get("blockCount")).and_then(serde_json::Value::as_u64) != Some(244)
        || st_mansion.and_then(|row| row.get("blockCount")).and_then(serde_json::Value::as_u64) != Some(392)
        || st_mansion.and_then(|row| row.get("author")).and_then(serde_json::Value::as_str) != Some("Player63")
    {
        return Err(format!("1.12.2 structure templates are incomplete: structures={st_count:?}, blocks={st_blocks:?}, nonAir={st_non_air:?}, blockEntities={st_block_entities:?}, entities={st_entities:?}, rows={:?}", st_rows.map(|rows| rows.len())));
    }
    let vt_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("villager-trades.json"))?)
            .map_err(|e| format!("villager-trades.json: {e}"))?;
    let vt_professions = vt_json.get("professions").and_then(serde_json::Value::as_u64);
    let vt_careers = vt_json.get("careers").and_then(serde_json::Value::as_u64);
    let vt_levels = vt_json.get("levels").and_then(serde_json::Value::as_u64);
    let vt_trades = vt_json.get("trades").and_then(serde_json::Value::as_u64);
    let vt_rows = vt_json.get("data").and_then(serde_json::Value::as_array);
    let vt_shape_ok = vt_rows.map(|professions| {
        professions.len() == 6 && professions.iter().enumerate().all(|(p_index, profession)| {
            let careers = profession["careers"].as_array();
            profession["id"].as_u64() == Some(p_index as u64)
                && profession["name"].as_str().map(|name| !name.is_empty()).unwrap_or(false)
                && careers.map(|careers| {
                    profession["careerCount"].as_u64() == Some(careers.len() as u64)
                        && careers.iter().map(|career| career["levels"].as_array().map(|levels| levels.iter().map(|level| level.as_array().map(Vec::len).unwrap_or(0)).sum::<usize>()).unwrap_or(0)).sum::<usize>()
                            == profession["tradeCount"].as_u64().unwrap_or(u64::MAX) as usize
                        && careers.iter().enumerate().all(|(c_index, career)| {
                            career["id"].as_u64() == Some(c_index as u64)
                                && career["name"].as_str().map(|name| !name.is_empty()).unwrap_or(false)
                                && career["levelCount"].as_u64() == career["levels"].as_array().map(|levels| levels.len() as u64)
                                && career["levels"].as_array().map(|levels| levels.iter().all(|level| {
                                    level.as_array().map(|trades| trades.iter().all(|trade| {
                                        let kind = trade["kind"].as_str().unwrap_or("");
                                        let price_ok = |price: &serde_json::Value| {
                                            price["min"].is_i64() && price["max"].is_i64()
                                                && price["min"].as_i64().unwrap() <= price["max"].as_i64().unwrap()
                                        };
                                        let stack_ok = |stack: &serde_json::Value| {
                                            stack["item"].as_str().map(|item| !item.is_empty()).unwrap_or(false)
                                                && stack["count"].as_i64().map(|count| count > 0).unwrap_or(false)
                                                && stack["meta"].is_i64()
                                        };
                                        match kind {
                                            "emerald_for_items" => trade["item"].as_str().map(|item| !item.is_empty()).unwrap_or(false) && price_ok(&trade["price"]),
                                            "enchanted_book_for_emeralds" => true,
                                            "enchanted_item_for_emeralds" | "item_for_emeralds" => stack_ok(&trade["stack"]) && price_ok(&trade["price"]),
                                            "item_and_emerald_to_item" => stack_ok(&trade["buy"]) && price_ok(&trade["buyPrice"]) && stack_ok(&trade["sell"]) && price_ok(&trade["sellPrice"]),
                                            "treasure_map_for_emeralds" => price_ok(&trade["price"]) && trade["map"].as_str().map(|m| !m.is_empty()).unwrap_or(false) && trade["icon"].as_str().map(|i| !i.is_empty()).unwrap_or(false),
                                            _ => false,
                                        }
                                    })).unwrap_or(false)
                                })).unwrap_or(false)
                        })
                }).unwrap_or(false)
        })
    }).unwrap_or(false);
    let vt_farmer = vt_rows.and_then(|rows| rows.first()).and_then(|profession| profession["careers"].get(0)).and_then(|career| career["levels"].get(0));
    let vt_cartographer = vt_rows.and_then(|rows| rows.get(1)).and_then(|profession| profession["careers"].get(1));
    if vt_professions != Some(6)
        || vt_careers != Some(13)
        || vt_levels != Some(39)
        || vt_trades != Some(91)
        || vt_rows.map(|rows| rows.len()) != Some(6)
        || !vt_shape_ok
        || vt_json.get("kinds").and_then(serde_json::Value::as_object).map(|kinds| {
            kinds.get("emerald_for_items").and_then(serde_json::Value::as_u64) == Some(29)
                && kinds.get("enchanted_book_for_emeralds").and_then(serde_json::Value::as_u64) == Some(3)
                && kinds.get("enchanted_item_for_emeralds").and_then(serde_json::Value::as_u64) == Some(9)
                && kinds.get("item_and_emerald_to_item").and_then(serde_json::Value::as_u64) == Some(2)
                && kinds.get("item_for_emeralds").and_then(serde_json::Value::as_u64) == Some(46)
                && kinds.get("treasure_map_for_emeralds").and_then(serde_json::Value::as_u64) == Some(2)
        }).unwrap_or(false) != true
        || vt_farmer.and_then(|level| level.get(0)).and_then(|trade| trade.get("item")).and_then(serde_json::Value::as_str) != Some("wheat")
        || vt_farmer.and_then(|level| level.get(0)).and_then(|trade| trade.get("price")).and_then(|price| price.get("min")).and_then(serde_json::Value::as_i64) != Some(18)
        || vt_farmer.and_then(|level| level.get(0)).and_then(|trade| trade.get("price")).and_then(|price| price.get("max")).and_then(serde_json::Value::as_i64) != Some(22)
        || vt_cartographer.and_then(|career| career.get("levels")).and_then(|levels| levels.get(3)).and_then(|level| level.get(0)).and_then(|trade| trade.get("map")).and_then(serde_json::Value::as_str) != Some("Monument")
        || vt_cartographer.and_then(|career| career.get("levels")).and_then(|levels| levels.get(3)).and_then(|level| level.get(1)).and_then(|trade| trade.get("icon")).and_then(serde_json::Value::as_str) != Some("MANSION")
    {
        return Err(format!("1.12.2 villager trades are incomplete: professions={vt_professions:?}, careers={vt_careers:?}, levels={vt_levels:?}, trades={vt_trades:?}, rows={:?}", vt_rows.map(|rows| rows.len())));
    }
    let nb_json: serde_json::Value =
        serde_json::from_slice(&read(&out.join("nether-bridge-pieces.json"))?)
            .map_err(|e| format!("nether-bridge-pieces.json: {e}"))?;
    let nb_primary = nb_json.get("primary").and_then(serde_json::Value::as_array);
    let nb_secondary = nb_json.get("secondary").and_then(serde_json::Value::as_array);
    let nb_shape_ok = |rows: Option<&Vec<serde_json::Value>>| rows.map(|rows| rows.iter().all(|row| {
        row.get("class").and_then(serde_json::Value::as_str).map(|name| name.starts_with("bbn$")).unwrap_or(false)
            && row.get("piece").and_then(serde_json::Value::as_str).map(|name| !name.is_empty() && !name.starts_with("bbn$")).unwrap_or(false)
            && row.get("weight").and_then(serde_json::Value::as_i64).map(|value| value > 0).unwrap_or(false)
            && row.get("placedCount").and_then(serde_json::Value::as_i64).unwrap_or(-1) >= 0
            && row.get("maxPlaceCount").and_then(serde_json::Value::as_i64).unwrap_or(-1) >= 0
            && row.get("allowInRow").and_then(serde_json::Value::as_bool).is_some()
    })).unwrap_or(false);
    fn nb_row<'a>(group: Option<&'a Vec<serde_json::Value>>, class: &str) -> Option<&'a serde_json::Value> {
        group.and_then(|rows| rows.iter().find(|row| row.get("class").and_then(serde_json::Value::as_str) == Some(class)))
    }
    let nb_straight = nb_row(nb_primary, "bbn$c");
    let nb_corridor5 = nb_row(nb_secondary, "bbn$i");
    let nb_stalk = nb_row(nb_secondary, "bbn$k");
    if nb_json.get("pieceCount").and_then(serde_json::Value::as_u64) != Some(13)
        || nb_json.get("primaryCount").and_then(serde_json::Value::as_u64) != Some(6)
        || nb_json.get("secondaryCount").and_then(serde_json::Value::as_u64) != Some(7)
        || nb_json.get("failureCount").and_then(serde_json::Value::as_u64) != Some(0)
        || nb_primary.map(|rows| rows.len()) != Some(6)
        || nb_secondary.map(|rows| rows.len()) != Some(7)
        || !nb_shape_ok(nb_primary)
        || !nb_shape_ok(nb_secondary)
        || nb_straight.and_then(|row| row.get("piece")).and_then(serde_json::Value::as_str) != Some("straight")
        || nb_straight.and_then(|row| row.get("weight")).and_then(serde_json::Value::as_i64) != Some(30)
        || nb_straight.and_then(|row| row.get("allowInRow")).and_then(serde_json::Value::as_bool) != Some(true)
        || nb_corridor5.and_then(|row| row.get("piece")).and_then(serde_json::Value::as_str) != Some("corridor5")
        || nb_corridor5.and_then(|row| row.get("weight")).and_then(serde_json::Value::as_i64) != Some(25)
        || nb_stalk.and_then(|row| row.get("piece")).and_then(serde_json::Value::as_str) != Some("nether_stalk_room")
        || nb_stalk.and_then(|row| row.get("maxPlaceCount")).and_then(serde_json::Value::as_i64) != Some(2)
    {
        return Err(format!("1.12.2 Nether bridge piece weights are incomplete: pieces={:?}, primary={:?}, secondary={:?}, failures={:?}", nb_json.get("pieceCount"), nb_json.get("primaryCount"), nb_json.get("secondaryCount"), nb_json.get("failureCount")));
    }
    let item_props: serde_json::Value =
        serde_json::from_slice(&read(&out.join("item-properties.json"))?)
            .map_err(|e| format!("item-properties.json: {e}"))?;
    let item_count = item_props
        .get("items")
        .and_then(serde_json::Value::as_u64);
    let item_rows = item_props.get("data").and_then(serde_json::Value::as_array);
    if item_count != Some(411) || item_rows.map(|rows| rows.len()) != Some(411) {
        return Err(format!(
            "1.12.2 item property counts are incomplete: items={item_count:?}, rows={:?}",
            item_rows.map(|rows| rows.len())
        ));
    }
    for item in item_rows.unwrap_or(&Vec::new()) {
        let name = item.get("name").and_then(serde_json::Value::as_str).unwrap_or("?");
        let missing = item
            .get("maxStackSize")
            .and_then(serde_json::Value::as_i64)
            .is_none()
            || item.get("maxDamage").and_then(serde_json::Value::as_i64).is_none()
            || item.get("hasSubtypes").and_then(serde_json::Value::as_bool).is_none()
            || item.get("damageable").and_then(serde_json::Value::as_bool).is_none()
            || item.get("unlocalizedName").and_then(serde_json::Value::as_str).is_none()
            || item.get("creativeTab").map(|value| !(value.is_string() || value.is_null())).unwrap_or(true)
            || item.get("class").and_then(serde_json::Value::as_str).is_none();
        if missing {
            return Err(format!(
                "item-properties.json: {name} has missing or invalid item properties"
            ));
        }
    }
    Ok(())
}

fn tree_stats(root: &Path) -> (usize, u64) {
    let mut files = 0;
    let mut bytes = 0;
    let Ok(entries) = fs::read_dir(root) else {
        return (files, bytes);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (nested_files, nested_bytes) = tree_stats(&path);
            files += nested_files;
            bytes += nested_bytes;
        } else if let Ok(meta) = fs::metadata(&path) {
            files += 1;
            bytes += meta.len();
        }
    }
    (files, bytes)
}

/// Turn an I/O error into something a person can act on.
///
/// Assembling writes about 250 MB; on a phone the disk filling up is a real
/// outcome, and "No space left on device (os error 28)" alone does not tell the
/// player what to do.
pub fn explain(error: &std::io::Error) -> String {
    match error.raw_os_error() {
        // ENOSPC on Unix, ERROR_DISK_FULL / ERROR_HANDLE_DISK_FULL on Windows.
        Some(28) | Some(112) | Some(39) => format!("{error}: the device has no space left"),
        // EACCES on Unix, ERROR_ACCESS_DENIED on Windows.
        Some(13) | Some(5) => format!("{error}: this app may not write there"),
        _ => format!("{error}"),
    }
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {}", path.display(), explain(&e)))
}

fn write(path: &Path, bytes: &[u8]) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), explain(&e)))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    Ok(bytes.len() as u64)
}

/// What a verification found, for the shell's log line.
#[derive(Debug, Default, Clone)]
pub struct Verified {
    pub blocks: usize,
    pub states: usize,
    pub tables: usize,
    pub assets: usize,
    pub worldgen: usize,
}

fn count_files(root: &Path) -> usize {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total += count_files(&path);
        } else {
            total += 1;
        }
    }
    total
}

/// The first `count` bytes, for a shape check that does not parse.
fn head_bytes(path: &Path, count: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    let mut buffer = vec![0u8; count];
    let read = file
        .read(&mut buffer)
        .map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    buffer.truncate(read);
    Ok(buffer)
}

/// Read the two ends of a file without parsing it.
fn ends(path: &Path) -> Result<(u8, u8), String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    let mut first = [0u8; 1];
    file.read_exact(&mut first)
        .map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    let length = file
        .metadata()
        .map_err(|e| format!("{}: {}", path.display(), explain(&e)))?
        .len();
    if length < 2 {
        return Err(format!("{}: {length} bytes", path.display()));
    }
    file.seek(SeekFrom::End(-1))
        .map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)
        .map_err(|e| format!("{}: {}", path.display(), explain(&e)))?;
    Ok((first[0], last[0]))
}

/// Is the assembled tree actually usable?
///
/// Presence is not enough: a table can exist and be truncated, or parse and be
/// empty. This reads what the engine reads, so a broken assembly fails here
/// rather than inside the loader with no explanation.
pub fn verify(out: &Path) -> Result<Verified, String> {
    let mut counts = Verified::default();

    let facts_bytes = read(&out.join("facts.json"))?;
    let blocks = facts::block_order(&facts_bytes)?;
    if blocks.is_empty() {
        return Err("facts.json lists no blocks".into());
    }
    counts.blocks = blocks.len();

    // Shape: one entry per block, each with a `schema` and its `states`.
    let states_bytes = read(&out.join("model-states.json"))?;
    let states: serde_json::Value =
        serde_json::from_slice(&states_bytes).map_err(|e| format!("model-states.json: {e}"))?;
    let blocks_with_states = states
        .as_object()
        .ok_or("model-states.json: not an object")?;
    if blocks_with_states.is_empty() {
        return Err("model-states.json lists no blocks".into());
    }
    let mut states_total = 0;
    for (name, entry) in blocks_with_states {
        let listed = entry
            .get("states")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| format!("model-states.json: {name} has no states"))?;
        if listed.is_empty() {
            return Err(format!("model-states.json: {name} lists no states"));
        }
        states_total += listed.len();
    }
    counts.states = states_total;

    // The expanded gameplay table is tens of megabytes; parsing it on a phone
    // costs more than it proves. Truncation is what this must catch, so check
    // that it is a list that opens and closes and is the size it should be.
    let gameplay = out.join("gameplay-facts.json");
    let size = fs::metadata(&gameplay)
        .map_err(|e| format!("{}: {}", gameplay.display(), explain(&e)))?
        .len();
    if size < 1_000_000 {
        return Err(format!(
            "{}: {size} bytes, smaller than any complete table",
            gameplay.display()
        ));
    }
    // Shape: {"states":[...]}. A truncated file loses the closing brace or the
    // opening of the list, and both are visible from the two ends.
    let (first, last) = ends(&gameplay)?;
    if first != b'{' || last != b'}' {
        return Err(format!(
            "{}: does not start and end like an object",
            gameplay.display()
        ));
    }
    if !head_bytes(&gameplay, 12)?.starts_with(br#"{"states":["#) {
        return Err(format!("{}: does not open with states", gameplay.display()));
    }

    for table in [
        "occlusion.nbt",
        "cached-collision.nbt",
        "movement-properties.nbt",
        "worldgen/blocks/cached-support.nbt",
        BLOCK_PROPERTIES,
    ] {
        let path = out.join(table);
        let bytes = read(&path)?;
        let entries = nbt::entries(&bytes)?;
        if !entries.iter().any(|entry| entry.name == "states") {
            return Err(format!("{table}: no states list"));
        }
        counts.tables += 1;
    }

    counts.assets = count_files(&out.join("assets"));
    if counts.assets == 0 {
        return Err("assets/ is empty".into());
    }
    counts.worldgen = count_files(&out.join("worldgen"));
    if counts.worldgen == 0 {
        return Err("worldgen/ is empty".into());
    }
    Ok(counts)
}
/// The four tables whose `states` list is one shared blob.
const TRAILER_TABLES: [&str; 4] = [
    "occlusion.nbt",
    "cached-collision.nbt",
    "movement-properties.nbt",
    "worldgen/blocks/cached-support.nbt",
];

/// `block-properties.nbt`, which also carries an `occlusion` copy.
const BLOCK_PROPERTIES: &str = "worldgen/blocks/block-properties.nbt";

/// Assemble `bundle` plus the player's own `client_jar` into `out`.
///
/// `store` is the asset store (`objects/`), `index` its index file, both of
/// which `hzr-download` fetches. `out` must be empty or absent.
pub fn assemble(
    bundle: &Path,
    client_jar: &Path,
    index: &Path,
    store: &Path,
    out: &Path,
) -> Result<Assembled, String> {
    let mut done = Assembled::default();
    if out.is_dir() && fs::read_dir(out).map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!("{} is not empty", out.display()));
    }
    fs::create_dir_all(out).map_err(|e| format!("{}: {}", out.display(), explain(&e)))?;

    // 1) Unpack, then put the split tables back together.
    done.unpacked = hzr_pack::extract(bundle, out)?;
    let shared = out.join("_shared");
    let states = read(&shared.join("states.bin"))?;

    for table in TRAILER_TABLES {
        let path = out.join(table);
        let body = read(&path)?;
        let whole = nbt::restore(&body, &states)?;
        done.bytes += write(&path, &whole)?;
        done.restored_tables += 1;
    }
    // block-properties: its own states trailer, then the occlusion copy, which
    // is rebuilt from the occlusion table rather than carried.
    let bp = out.join(BLOCK_PROPERTIES);
    let with_states = nbt::restore(&read(&bp)?, &states)?;
    let index_bytes = read(&shared.join("occlusion.index"))?;
    let key_index = u32::from_le_bytes([
        *index_bytes.first().ok_or("occlusion.index is empty")?,
        index_bytes[1],
        index_bytes[2],
        index_bytes[3],
    ]) as usize;
    let occlusion = read(&out.join("occlusion.nbt"))?;
    let rebuilt = nbt::restore_key(
        &with_states,
        &nbt::KeySpan {
            index: key_index,
            bytes: nbt::occlusion_key(&occlusion)?,
        },
    )?;
    done.bytes += write(&bp, &rebuilt)?;
    done.restored_tables += 1;

    finish(out, client_jar, index, store, &mut done)?;
    Ok(done)
}

/// Everything after the tables are in place: the asset index, the assets and
/// data trees, the derived tables and the manifests. The bundle path and the
/// jar-only path share this half.
fn finish(
    out: &Path,
    client_jar: &Path,
    index: &Path,
    store: &Path,
    done: &mut Assembled,
) -> Result<(), String> {
    let shared = out.join("_shared");
    // The duplicate collision table is the root one, again.
    let collision = read(&out.join("cached-collision.nbt"))?;
    done.bytes += write(&out.join(staging::DUPLICATE), &collision)?;

    // The asset index is the index the download already produced.
    done.bytes += write(&out.join("asset-index.json"), &read(index)?)?;

    // 2) Derive assets, data and worldgen from the player's own copy.
    let index_bytes = read(index)?;
    let assets = hzr_fetch::AssetIndex::parse(&index_bytes)?;
    let extracted = jar::extract_jar(client_jar, out, Some(&assets), Some(store))?;
    // The worldgen trees (including the 1,511 structure templates) are a view of
    // the jar's data folder; the CLI's extract does this too.
    let mirrored = jar::mirror_worldgen(out)?;
    done.derived_files = extracted.files + mirrored;
    let imported = jar::import_indexed(
        out,
        &assets,
        store,
        &[
            jar::Import::Fonts,
            jar::Import::Languages,
            jar::Import::Panorama,
            jar::Import::Packs,
        ],
    )?;
    done.imported_files = imported.files;

    // 3) Rebuild the tables the bundle left out.
    let order = shared.join("block-order.json");
    let state_table = shared.join("model-states.json");
    let order_doc: serde_json::Value =
        serde_json::from_slice(&read(&order)?).map_err(|e| format!("{order:?}: {e}"))?;
    let names: Vec<String> = order_doc
        .get("blocks")
        .and_then(|value| value.as_array())
        .ok_or("block order has no blocks array")?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "a block name is not a string".to_string())
        })
        .collect::<Result<_, _>>()?;
    let defaults = order_doc
        .get("defaults")
        .and_then(|value| value.as_object())
        .map(|map| {
            map.iter()
                .filter_map(|(name, value)| value.as_u64().map(|id| (name.clone(), id)))
                .collect::<std::collections::BTreeMap<String, u64>>()
        });
    let states_table = facts::from_model_states(&read(&state_table)?)?;
    let built = facts::build(&facts::Table {
        order: names,
        states: states_table,
        defaults,
    })?;
    let facts_bytes = serde_json::to_vec(&built).map_err(|e| e.to_string())?;
    done.bytes += write(&out.join("facts.json"), &facts_bytes)?;

    // model-states, from the facts just built and the jar's blockstates.
    let derived_states = model_states::derive(&facts_bytes)?;
    let mut derived_states = match derived_states {
        serde_json::Value::Object(map) => map,
        _ => return Err("model-states derivation did not produce an object".into()),
    };
    let (client_only, unsupported) = model_states::synthesize_from_blockstates(
        &out.join("assets/minecraft/blockstates"),
        &derived_states,
    )?;
    for (name, entry) in client_only {
        derived_states.insert(name, entry);
    }
    if !unsupported.is_empty() {
        return Err(format!(
            "{} client-only blocks could not be rebuilt from their blockstate files",
            unsupported.len()
        ));
    }
    let states_bytes = serde_json::to_vec(&serde_json::Value::Object(derived_states))
        .map_err(|e| e.to_string())?;
    done.bytes += write(&out.join("model-states.json"), &states_bytes)?;

    // gameplay-facts, expanded from its dictionary form.
    let expanded = gameplay::expand(&read(&shared.join("gameplay.compact.json"))?)?;
    let gameplay_bytes = serde_json::to_vec(&expanded).map_err(|e| e.to_string())?;
    done.bytes += write(&out.join("gameplay-facts.json"), &gameplay_bytes)?;

    // The 20 worldgen tables, from the jar's data tree and the facts.
    let written = worldgen::write_all(out, out)?;
    done.worldgen_bundles = written.len();
    done.bytes += written.iter().map(|(_, bytes)| *bytes as u64).sum::<u64>();
    let flags = worldgen::block_flags(&facts_bytes)?;
    let flags_bytes = serde_json::to_vec(&flags).map_err(|e| e.to_string())?;
    done.bytes += write(&out.join("worldgen/block_flags.json"), &flags_bytes)?;

    // The launcher's resource manifest. The engine only reads `schema` and
    // `minecraft`; the hashes in the old Java bundle are not needed after the
    // tables are derived on device.
    let manifest = profile::MINECRAFT_26_3
        .resource_manifest()
        .ok_or("26.3 profile has no resource manifest")?;
    done.bytes += write(
        &out.join("horizon-resources.json"),
        &serde_json::to_vec(&manifest).map_err(|e| e.to_string())?,
    )?;
    let prepare = serde_json::json!({ "output_version": 4 });
    done.bytes += write(
        &out.join("horizon-prepare.json"),
        &serde_json::to_vec(&prepare).map_err(|e| e.to_string())?,
    )?;

    Ok(())
}

/// Assemble `out` from the player's own `client.jar`, with no shipped bundle:
/// every table is generated on device first, then the same asset and derived
/// pipeline runs. This is the path that lets the app stop distributing
/// Minecraft's derived data.
#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn NCLRAssemblyProgress(done: i32, total: i32);
}

fn assembly_progress(done: usize, total: usize) {
    #[cfg(target_os = "ios")]
    unsafe {
        NCLRAssemblyProgress(done as i32, total as i32);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (done, total);
}

pub fn assemble_from_jar(
    client_jar: &Path,
    index: &Path,
    store: &Path,
    out: &Path,
) -> Result<Assembled, String> {
    let mut done = Assembled::default();
    if out.is_dir() && fs::read_dir(out).map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!("{} is not empty", out.display()));
    }
    fs::create_dir_all(out).map_err(|e| format!("{}: {}", out.display(), explain(&e)))?;
    tables::generate_with_progress(client_jar, out, &|done, total| {
        assembly_progress(done, total)
    })?;
    restore_generated_tables(out)?;
    finish(out, client_jar, index, store, &mut done)?;
    Ok(done)
}

/// The exporter writes the same split form the shipped bundle used: the four
/// shape tables and `block-properties` carry a shared `states` trailer, and
/// `occlusion`/`cached-collision` are the whole tables they embed. Put them
/// back together exactly as the bundle path does.
pub fn restore_generated_tables(out: &Path) -> Result<(), String> {
    let shared = out.join("_shared");
    let states = read(&shared.join("states.bin"))?;
    for table in TRAILER_TABLES {
        let path = out.join(table);
        let body = read(&path)?;
        let whole = nbt::restore(&body, &states)?;
        write(&path, &whole)?;
    }
    let bp = out.join(BLOCK_PROPERTIES);
    let with_states = nbt::restore(&read(&bp)?, &states)?;
    let index_bytes = read(&shared.join("occlusion.index"))?;
    let key_index = u32::from_le_bytes([
        *index_bytes.first().ok_or("occlusion.index is empty")?,
        index_bytes[1],
        index_bytes[2],
        index_bytes[3],
    ]) as usize;
    let occlusion = read(&out.join("occlusion.nbt"))?;
    let rebuilt = nbt::restore_key(
        &with_states,
        &nbt::KeySpan {
            index: key_index,
            bytes: nbt::occlusion_key(&occlusion)?,
        },
    )?;
    write(&bp, &rebuilt)?;
    let collision = read(&out.join("cached-collision.nbt"))?;
    write(&out.join(staging::DUPLICATE), &collision)?;
    Ok(())
}

/// `assemble_from_jar`, staged and verified like [`assemble_clean`].
pub fn assemble_from_jar_clean(
    client_jar: &Path,
    index: &Path,
    store: &Path,
    out: &Path,
) -> Result<Assembled, String> {
    let parent = out
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", out.display()))?;
    let name = out
        .file_name()
        .ok_or_else(|| format!("{}: no folder name", out.display()))?
        .to_string_lossy()
        .into_owned();
    fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), explain(&e)))?;
    let staging = parent.join(format!(".{name}.assembling"));
    for leftover in [&staging, &parent.join(format!(".{name}.previous"))] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)
                .map_err(|e| format!("{}: {}", leftover.display(), explain(&e)))?;
        }
    }
    let done = assemble_from_jar(client_jar, index, store, &staging)?;
    forget_shared(&staging)?;
    verify(&staging)?;
    swap_into_place(&staging, out)?;
    Ok(done)
}

/// Version-checked entry point for callers that pass an explicit profile.
///
/// Only profiles whose `resource_export_ready` is true can be assembled; this
/// keeps a 1.12.2 call from accidentally receiving 26.3 tables and a 26.3
/// manifest.
pub fn assemble_from_jar_clean_for_version(
    version: &str,
    client_jar: &Path,
    index: &Path,
    store: &Path,
    out: &Path,
) -> Result<Assembled, String> {
    ensure_export_supported(version)?;
    assemble_from_jar_clean(client_jar, index, store, out)
}

/// Where the assembled tree keeps the shipped bundle's leftovers. Removed after
/// a successful assembly so the folder is exactly what the engine expects.
pub fn forget_shared(out: &Path) -> Result<(), String> {
    let shared = out.join("_shared");
    if shared.is_dir() {
        fs::remove_dir_all(&shared).map_err(|e| format!("{}: {}", shared.display(), explain(&e)))?;
    }
    Ok(())
}

/// Assemble into a sibling folder, then swap it into place.
///
/// The shell creates the destination before it calls this, and a failed first
/// run can leave files behind, so assembling in place would refuse the retry.
/// Nothing at `out` is touched until the staging folder is complete.
pub fn assemble_clean(
    bundle: &Path,
    client_jar: &Path,
    index: &Path,
    store: &Path,
    out: &Path,
) -> Result<Assembled, String> {
    let parent = out
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", out.display()))?;
    let name = out
        .file_name()
        .ok_or_else(|| format!("{}: no folder name", out.display()))?
        .to_string_lossy()
        .into_owned();
    fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), explain(&e)))?;
    let staging = parent.join(format!(".{name}.assembling"));
    for leftover in [&staging, &parent.join(format!(".{name}.previous"))] {
        if leftover.exists() {
            fs::remove_dir_all(leftover).map_err(|e| format!("{}: {}", leftover.display(), explain(&e)))?;
        }
    }

    let done = assemble(bundle, client_jar, index, store, &staging)?;
    forget_shared(&staging)?;
    // A tree that is present but broken must not replace one that works.
    verify(&staging)?;
    swap_into_place(&staging, out)?;
    Ok(done)
}

/// Remove what the download left behind once the tree is assembled.
///
/// A first run needs about 377 MiB at its peak: 142 MiB of downloads and 253 MiB
/// of assembled tree. The downloads are regenerable from Mojang's CDN, so a phone
/// can have that space back afterwards.
///
/// Refuses unless the folders look like the ones this crate produced, so a wrong
/// path cannot delete something else.
pub fn forget_downloads(jar_dir: &Path, store: &Path) -> Result<u64, String> {
    let jar = jar_dir.join("client.jar");
    if jar_dir.exists() && !jar.is_file() {
        return Err(format!(
            "{}: no client.jar, refusing to delete it",
            jar_dir.display()
        ));
    }
    if store.exists() && !store.join("objects").is_dir() {
        return Err(format!(
            "{}: no objects folder, refusing to delete it",
            store.display()
        ));
    }

    let mut freed = 0;
    for dir in [jar_dir, store] {
        if !dir.exists() {
            continue;
        }
        freed += dir_size(dir);
        fs::remove_dir_all(dir).map_err(|e| format!("{}: {}", dir.display(), explain(&e)))?;
    }
    Ok(freed)
}

fn dir_size(root: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total += dir_size(&path);
        } else if let Ok(meta) = fs::metadata(&path) {
            total += meta.len();
        }
    }
    total
}
/// Move `staging` to `out`, keeping whatever was at `out` until the move lands.
///
/// A failed swap restores the old folder, so a first run that dies halfway never
/// leaves the player with nothing.
pub fn swap_into_place(staging: &Path, out: &Path) -> Result<(), String> {
    let parent = out
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", out.display()))?;
    let name = out
        .file_name()
        .ok_or_else(|| format!("{}: no folder name", out.display()))?
        .to_string_lossy()
        .into_owned();
    let backup = parent.join(format!(".{name}.previous"));
    if backup.exists() {
        fs::remove_dir_all(&backup).map_err(|e| format!("{}: {}", backup.display(), explain(&e)))?;
    }
    if out.exists() {
        fs::rename(out, &backup).map_err(|e| format!("{}: {}", out.display(), explain(&e)))?;
    }
    if let Err(error) = fs::rename(staging, out) {
        if backup.exists() {
            let _ = fs::rename(&backup, out);
        }
        return Err(format!("{}: {error}", out.display()));
    }
    if backup.exists() {
        fs::remove_dir_all(&backup).map_err(|e| format!("{}: {}", backup.display(), explain(&e)))?;
    }
    Ok(())
}

/// The files a finished assembly must have, for a caller that wants to check
/// before launching.
pub fn missing_from(out: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    for name in [
        "facts.json",
        "model-states.json",
        "gameplay-facts.json",
        "horizon-resources.json",
    ] {
        if !out.join(name).is_file() {
            missing.push(PathBuf::from(name));
        }
    }
    if !out.join("assets").is_dir() {
        missing.push(PathBuf::from("assets"));
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hzr-device-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_swap_replaces_an_existing_tree_and_leaves_no_backup() {
        let root = scratch("swap");
        let out = root.join("resources");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("old.txt"), b"old").unwrap();
        let staging = root.join(".resources.assembling");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("new.txt"), b"new").unwrap();

        swap_into_place(&staging, &out).unwrap();
        assert!(out.join("new.txt").is_file());
        assert!(!out.join("old.txt").exists());
        assert!(!staging.exists());
        assert!(!root.join(".resources.previous").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_swap_keeps_what_the_player_already_had() {
        let root = scratch("restore");
        let out = root.join("resources");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("old.txt"), b"old").unwrap();
        // No staging folder: the move cannot land.
        let staging = root.join(".resources.assembling");

        let error = swap_into_place(&staging, &out).unwrap_err();
        assert!(error.contains("resources"), "{error}");
        assert!(out.join("old.txt").is_file(), "the old tree was lost");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_swap_makes_the_folder_when_nothing_was_there() {
        let root = scratch("fresh");
        let out = root.join("resources");
        let staging = root.join(".resources.assembling");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("new.txt"), b"new").unwrap();
        swap_into_place(&staging, &out).unwrap();
        assert!(out.join("new.txt").is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_missing_tree_is_reported_by_name() {
        let root = scratch("missing");
        let missing = missing_from(&root);
        let names: Vec<String> = missing
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        assert!(names.contains(&"facts.json".to_string()), "{names:?}");
        assert!(names.contains(&"assets".to_string()), "{names:?}");

        for name in ["facts.json", "model-states.json", "gameplay-facts.json", "horizon-resources.json"] {
            fs::write(root.join(name), b"{}").unwrap();
        }
        fs::create_dir_all(root.join("assets")).unwrap();
        assert!(missing_from(&root).is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_1_12_2_export_is_rejected_until_m2() {
        let error = ensure_export_supported("1.12.2").unwrap_err();
        assert!(error.contains("1.12.2"), "{error}");
        assert!(error.contains("M2"), "{error}");
        assert!(ensure_export_supported("26.3").is_ok());
        assert!(ensure_export_supported("1.20.1").is_err());
    }

    #[test]
    fn forget_shared_removes_only_that_folder() {
        let root = scratch("shared");
        let shared = root.join("_shared");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("states.bin"), b"x").unwrap();
        fs::write(root.join("facts.json"), b"{}").unwrap();

        forget_shared(&root).unwrap();
        assert!(!shared.exists());
        assert!(root.join("facts.json").is_file());
        // A tree without the folder is not an error.
        forget_shared(&root).unwrap();
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod verify_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hzr-verify-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_table_is_named() {
        let root = scratch("missing");
        let error = verify(&root).unwrap_err();
        assert!(error.contains("facts.json"), "{error}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn facts_without_blocks_is_refused() {
        let root = scratch("empty-facts");
        fs::write(root.join("facts.json"), br#"{"states":[]}"#).unwrap();
        let error = verify(&root).unwrap_err();
        assert!(error.contains("no blocks"), "{error}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_truncated_gameplay_table_is_refused_before_it_is_parsed() {
        let root = scratch("short-gameplay");
        fs::write(root.join("facts.json"), br#"{"states":[["minecraft:air"]]}"#).unwrap();
        fs::write(root.join("model-states.json"), br#"{"minecraft:air":{"states":[{}]}}"#).unwrap();
        fs::write(root.join("gameplay-facts.json"), b"[]").unwrap();
        let error = verify(&root).unwrap_err();
        assert!(error.contains("smaller than any complete table"), "{error}");
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn an_assembly_that_fails_leaves_the_old_tree_alone() {
        // What a full disk or a broken bundle does: the work stops partway.
        // The player's working tree must still be there afterwards.
        let root = scratch("failed-assembly");
        let out = root.join("resources");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("facts.json"), b"the tree that works").unwrap();

        let bundle = root.join("ship.hzr3");
        fs::write(&bundle, b"not an HZR3 archive").unwrap();
        let jar = root.join("client.jar");
        fs::write(&jar, b"not a jar").unwrap();
        let index = root.join("34.json");
        fs::write(&index, b"{}").unwrap();
        let store = root.join("objects");
        fs::create_dir_all(&store).unwrap();

        let error = assemble_clean(&bundle, &jar, &index, &store, &out).unwrap_err();
        assert!(!error.is_empty());

        // The old tree survived, byte for byte.
        assert_eq!(
            fs::read(out.join("facts.json")).unwrap(),
            b"the tree that works"
        );
        // And nothing replaced it.
        assert!(!root.join(".resources.previous").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_assembly_does_not_grow_without_bound() {
        // The staging folder is removed at the start of the next attempt, so a
        // player who retries after a failure does not accumulate copies.
        let root = scratch("retry-staging");
        let out = root.join("resources");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("marker"), b"keep").unwrap();
        let bundle = root.join("ship.hzr3");
        fs::write(&bundle, b"not an HZR3 archive").unwrap();
        let jar = root.join("client.jar");
        fs::write(&jar, b"x").unwrap();
        let index = root.join("34.json");
        fs::write(&index, b"{}").unwrap();
        let store = root.join("objects");
        fs::create_dir_all(&store).unwrap();

        let _ = assemble_clean(&bundle, &jar, &index, &store, &out);
        let staging = root.join(".resources.assembling");
        let first = if staging.exists() {
            (fs::read_dir(&staging).unwrap().count(), true)
        } else {
            (0, false)
        };
        let _ = assemble_clean(&bundle, &jar, &index, &store, &out);
        let second = if staging.exists() {
            (fs::read_dir(&staging).unwrap().count(), true)
        } else {
            (0, false)
        };
        assert_eq!(first, second, "the staging folder grew across attempts");
        assert!(out.join("marker").exists());
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod explain_tests {
    use super::*;

    #[test]
    fn a_full_disk_says_so() {
        for code in [28, 112, 39] {
            let text = explain(&std::io::Error::from_raw_os_error(code));
            assert!(text.contains("no space left"), "{code}: {text}");
        }
    }

    #[test]
    fn a_refused_write_says_so() {
        for code in [13, 5] {
            let text = explain(&std::io::Error::from_raw_os_error(code));
            assert!(text.contains("may not write there"), "{code}: {text}");
        }
    }

    #[test]
    fn anything_else_keeps_the_original_text() {
        let text = explain(&std::io::Error::from_raw_os_error(2));
        assert!(text.contains("os error 2"), "{text}");
        let bare = explain(&std::io::Error::new(std::io::ErrorKind::Other, "custom"));
        assert!(bare.contains("custom"), "{bare}");
    }
}

#[cfg(test)]
mod download_cleanup_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hzr-clean-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_downloads_are_removed_and_nothing_else() {
        let root = scratch("removes");
        let jar_dir = root.join("mc");
        fs::create_dir_all(&jar_dir).unwrap();
        fs::write(jar_dir.join("client.jar"), vec![0u8; 1024]).unwrap();
        let store = root.join("assets");
        fs::create_dir_all(store.join("objects")).unwrap();
        fs::write(store.join("objects").join("abc"), vec![0u8; 2048]).unwrap();
        let keep = root.join("resources");
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join("facts.json"), b"keep me").unwrap();

        let freed = forget_downloads(&jar_dir, &store).unwrap();
        assert_eq!(freed, 1024 + 2048);
        assert!(!jar_dir.exists());
        assert!(!store.exists());
        assert!(keep.join("facts.json").is_file(), "the tree was deleted");

        // Nothing left to remove is not an error.
        assert_eq!(forget_downloads(&jar_dir, &store).unwrap(), 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_folder_that_is_not_ours_is_refused() {
        let root = scratch("refuses");
        let not_jar = root.join("pictures");
        fs::create_dir_all(&not_jar).unwrap();
        fs::write(not_jar.join("holiday.jpg"), b"x").unwrap();
        let store = root.join("assets");
        fs::create_dir_all(&store).unwrap();

        let error = forget_downloads(&not_jar, &store).unwrap_err();
        assert!(error.contains("no client.jar"), "{error}");
        assert!(not_jar.join("holiday.jpg").is_file(), "it deleted anyway");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_store_without_objects_is_refused() {
        let root = scratch("refuses-store");
        let jar_dir = root.join("mc");
        fs::create_dir_all(&jar_dir).unwrap();
        fs::write(jar_dir.join("client.jar"), b"jar").unwrap();
        let store = root.join("documents");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("notes.txt"), b"mine").unwrap();

        let error = forget_downloads(&jar_dir, &store).unwrap_err();
        assert!(error.contains("no objects folder"), "{error}");
        assert!(store.join("notes.txt").is_file());
        let _ = fs::remove_dir_all(root);
    }
}


#[cfg(test)]
mod legacy_export_tests {
    use super::*;

    #[test]
    fn legacy_1_12_2_export_when_official_jar_is_available() {
        let jar = std::env::var_os("MC_1122_JAR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp/mc1122/client.jar"));
        let index = std::env::var_os("MC_1122_INDEX")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp/mc1122/asset-index-1.12.json"));
        if !jar.is_file() || !index.is_file() {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "hzr-legacy-export-test-{}",
            std::process::id()
        ));
        if root.exists() {
            fs::remove_dir_all(&root).expect("clear old test root");
        }
        fs::create_dir_all(&root).expect("create test root");
        let out = root.join("horizon-client").join("1.12.2");
        let done = assemble_legacy_1_12_2_clean(&jar, &index, None, &out)
            .expect("legacy 1.12.2 export");
        assert_eq!(done.blocks, 254);
        assert_eq!(done.block_states, 5485);
        assert_eq!(done.behaviour_states, 5485);
        assert_eq!(done.block_sounds, 254);
        assert_eq!(done.sound_types, 12);
        assert_eq!(done.materials, 36);
        assert_eq!(done.material_blocks, 254);
        assert_eq!(done.tool_rules, 5334);
        assert_eq!(done.item_properties, 411);
        assert_eq!(done.item_semantics, 411);
        assert_eq!(done.entities, 83);
        assert_eq!(done.spawn_eggs, 43);
        assert_eq!(done.biomes, 62);
        assert_eq!(done.biome_generation, 62);
        assert_eq!(done.biome_decorators, 62);
        assert_eq!(done.biome_features, 62);
        assert_eq!(done.flower_types, 10);
        assert_eq!(done.biome_generator_templates, 22);
        assert_eq!(done.biome_decorator_ores, 11);
        assert_eq!(done.biome_decorator_generators, 10);
        assert_eq!(done.stronghold_pieces, 11);
        assert_eq!(done.village_piece_sizes, 3);
        assert_eq!(done.fortress_spawns, 5);
        assert_eq!(done.chunk_generator_settings, 79);
        assert_eq!(done.structure_generators, 7);
        assert_eq!(done.biome_spawn_entries, 798);
        assert_eq!(done.block_drops, 254);
        assert_eq!(done.creative_tabs, 12);
        assert_eq!(done.creative_tab_items, 1726);
        assert_eq!(done.enchantments, 30);
        assert_eq!(done.potion_types, 37);
        assert_eq!(done.mob_effects, 27);
        assert_eq!(done.entity_spawn_placements, 41);
        assert_eq!(done.entity_attributes, 50);
        assert_eq!(done.entity_dimensions, 83);
        assert_eq!(done.dimensions, 3);
        assert_eq!(done.world_types, 7);
        assert_eq!(done.brewing_mixes, 49);
        assert_eq!(done.brewing_conversions, 2);
        assert_eq!(done.brewing_ingredients, 3);
        assert_eq!(done.fuel_values, 1040);
        assert_eq!(done.block_models, 1595);
        assert_eq!(done.blockstate_files, 407);
        assert_eq!(done.crafting_recipes, 432);
        assert_eq!(done.smelting_recipes, 67);
        assert_eq!(done.asset_entries, 4204);
        assert_eq!(done.lang_entries, 3303);
        assert_eq!(done.loot_tables, 82);
        assert_eq!(done.advancements, 488);
        assert_eq!(done.structure_templates, 113);
        assert_eq!(done.structure_template_blocks, 91067);
        assert_eq!(done.villager_trades, 91);
        assert_eq!(done.villager_careers, 13);
        assert_eq!(done.nether_bridge_pieces, 13);
        assert_eq!(done.block_items, 202);
        assert_eq!(done.items, 411);
        assert!(out.join("registries.json").is_file());
        assert!(out.join("block-states.json").is_file());
        assert!(out.join("item-properties.json").is_file());
        assert!(out.join("block-behaviour.json").is_file());
        assert!(out.join("block-sounds.json").is_file());
        assert!(out.join("material-properties.json").is_file());
        assert!(out.join("tool-rules.json").is_file());
        assert!(out.join("item-semantics.json").is_file());
        assert!(out.join("entity-registry.json").is_file());
        assert!(out.join("biomes.json").is_file());
        assert!(out.join("biome-generation.json").is_file());
        assert!(out.join("biome-decorators.json").is_file());
        assert!(out.join("biome-feature-selection.json").is_file());
        assert!(out.join("biome-generator-templates.json").is_file());
        assert!(out.join("biome-decorator-generators.json").is_file());
        assert!(out.join("structure-piece-weights.json").is_file());
        assert!(out.join("chunk-generator-settings.json").is_file());
        assert!(out.join("structure-generation.json").is_file());
        assert!(out.join("biome-spawns.json").is_file());
        assert!(out.join("block-drops.json").is_file());
        assert!(out.join("creative-tabs.json").is_file());
        assert!(out.join("enchantments.json").is_file());
        assert!(out.join("potion-types.json").is_file());
        assert!(out.join("mob-effects.json").is_file());
        assert!(out.join("entity-spawn-placements.json").is_file());
        assert!(out.join("entity-attributes.json").is_file());
        assert!(out.join("entity-dimensions.json").is_file());
        assert!(out.join("world-profile.json").is_file());
        assert!(out.join("brewing-recipes.json").is_file());
        assert!(out.join("fuel-values.json").is_file());
        assert!(out.join("block-models.json").is_file());
        assert!(out.join("recipes.json").is_file());
        assert!(out.join("vanilla-assets.json").is_file());
        assert!(out.join("lang-en_us.json").is_file());
        assert!(out.join("loot-tables.json").is_file());
        assert!(out.join("advancements.json").is_file());
        assert!(out.join("structure-templates.json").is_file());
        assert!(out.join("villager-trades.json").is_file());
        assert!(out.join("nether-bridge-pieces.json").is_file());
        assert!(out.join("legacy-export.json").is_file());
        let states_json: serde_json::Value = serde_json::from_slice(
            &read(&out.join("block-states.json")).expect("read block states"),
        )
        .expect("parse block states");
        let blocks = states_json["data"].as_array().expect("block rows");
        let stone = blocks.iter().find(|block| block["name"] == "stone").expect("stone row");
        assert_eq!(stone["states"][0]["bounds"], serde_json::json!([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]));
        let slab = blocks.iter().find(|block| block["name"] == "stone_slab").expect("stone slab row");
        let slab_bottom = slab["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|state| state["properties"]["half"] == "bottom")
            .expect("bottom slab state");
        assert_eq!(slab_bottom["collisionBox"], serde_json::json!([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]));
        let slab_top = slab["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|state| state["properties"]["half"] == "top")
            .expect("top slab state");
        assert_eq!(slab_top["collisionBox"], serde_json::json!([0.0, 0.5, 0.0, 1.0, 1.0, 1.0]));
        let air = blocks.iter().find(|block| block["name"] == "air").expect("air row");
        assert!(air["states"][0]["collisionBox"].is_null());
        let fence = blocks.iter().find(|block| block["name"] == "fence").expect("fence row");
        assert_eq!(fence["states"][0]["bounds"], serde_json::json!([0.375, 0.0, 0.375, 0.625, 1.0, 0.625]));
        let behaviour: serde_json::Value = serde_json::from_slice(
            &read(&out.join("block-behaviour.json")).expect("read block behaviour"),
        )
        .expect("parse block behaviour");
        let behaviour_rows = behaviour["data"].as_array().expect("behaviour rows");
        let find_behaviour = |name: &str| {
            behaviour_rows
                .iter()
                .find(|block| block["name"] == name)
                .unwrap_or_else(|| panic!("{name} behaviour row"))
        };
        let stone_behaviour = find_behaviour("stone");
        assert_eq!(stone_behaviour["renderLayer"], "SOLID");
        assert_eq!(stone_behaviour["states"][0]["isFullBlock"], true);
        assert_eq!(stone_behaviour["states"][0]["isOpaqueCube"], true);
        assert_eq!(stone_behaviour["states"][0]["faceShapes"]["up"], "SOLID");
        let glass_behaviour = find_behaviour("glass");
        assert_eq!(glass_behaviour["renderLayer"], "CUTOUT");
        assert_eq!(glass_behaviour["states"][0]["isOpaqueCube"], false);
        assert_eq!(glass_behaviour["states"][0]["isFullBlock"], false);
        let redstone_behaviour = find_behaviour("redstone_block");
        assert_eq!(redstone_behaviour["states"][0]["canProvidePower"], true);
        let torch_behaviour = find_behaviour("torch");
        assert_eq!(torch_behaviour["states"][0]["lightValue"], 14);
        assert_eq!(torch_behaviour["states"][0]["pushReaction"], "DESTROY");
        let tool_rules: serde_json::Value = serde_json::from_slice(
            &read(&out.join("tool-rules.json")).expect("read tool rules"),
        )
        .expect("parse tool rules");
        let tool_rows = tool_rules["data"].as_array().expect("tool rows");
        let find_tool_block = |name: &str| {
            tool_rows
                .iter()
                .find(|block| block["name"] == name)
                .unwrap_or_else(|| panic!("{name} tool row"))
        };
        let stone_tools = find_tool_block("stone");
        assert_eq!(stone_tools["tools"]["diamond_pickaxe"]["harvest"], true);
        assert_eq!(stone_tools["tools"]["diamond_pickaxe"]["speed"], 8.0);
        assert_eq!(stone_tools["tools"]["wooden_pickaxe"]["harvest"], true);
        assert_eq!(stone_tools["tools"]["wooden_pickaxe"]["speed"], 2.0);
        let obsidian_tools = find_tool_block("obsidian");
        assert_eq!(obsidian_tools["tools"]["diamond_pickaxe"]["harvest"], true);
        assert_eq!(obsidian_tools["tools"]["wooden_pickaxe"]["harvest"], false);
        let web_tools = find_tool_block("web");
        assert_eq!(web_tools["tools"]["shears"]["harvest"], true);
        assert_eq!(web_tools["tools"]["shears"]["speed"], 15.0);
        let diamond = tool_rules["toolData"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "diamond_pickaxe")
            .expect("diamond pickaxe toolData");
        assert_eq!(diamond["material"]["harvestLevel"], 3);
        assert_eq!(diamond["material"]["efficiency"], 8.0);
        assert_eq!(diamond["material"]["maxUses"], 1561);
        let semantics: serde_json::Value = serde_json::from_slice(
            &read(&out.join("item-semantics.json")).expect("read item semantics"),
        )
        .expect("parse item semantics");
        let semantics_rows = semantics["data"].as_array().expect("semantics rows");
        let find_item = |name: &str| {
            semantics_rows
                .iter()
                .find(|item| item["name"] == name)
                .unwrap_or_else(|| panic!("{name} semantics row"))
        };
        let apple = find_item("apple");
        assert_eq!(apple["food"]["heal"], 4);
        assert_eq!(apple["food"]["alwaysEdible"], false);
        let golden_apple = find_item("golden_apple");
        assert_eq!(golden_apple["food"]["alwaysEdible"], true);
        let helmet = find_item("diamond_helmet");
        assert_eq!(helmet["armor"]["slot"], "HEAD");
        assert_eq!(helmet["armor"]["damageReduction"], 3);
        assert_eq!(helmet["armor"]["toughness"], 2.0);
        assert_eq!(helmet["armor"]["repairItem"], "diamond");
        let sword = find_item("iron_sword");
        assert_eq!(sword["sword"]["attackDamage"], 2.0);
        assert_eq!(sword["isFull3D"], true);
        let record = find_item("record_13");
        assert_eq!(record["record"]["sound"], "record.13");
        let lava_bucket = find_item("lava_bucket");
        assert_eq!(lava_bucket["hasContainerItem"], true);
        assert_eq!(lava_bucket["containerItem"], "bucket");
        let stone_item = find_item("stone");
        assert_eq!(stone_item["block"], "stone");
        assert_eq!(semantics["fishTypes"], 4);
        let entities: serde_json::Value = serde_json::from_slice(
            &read(&out.join("entity-registry.json")).expect("read entity registry"),
        )
        .expect("parse entity registry");
        let entity_rows = entities["data"].as_array().expect("entity rows");
        let item_entity = entity_rows
            .iter()
            .find(|entity| entity["name"] == "item")
            .expect("item entity row");
        assert_eq!(item_entity["id"], 1);
        assert_eq!(item_entity["class"], "acl");
        assert_eq!(item_entity["mcpName"], "Item");
        let bat_egg = entities["spawnEggData"]
            .as_array()
            .unwrap()
            .iter()
            .find(|egg| egg["entity"] == "bat")
            .expect("bat spawn egg");
        assert_eq!(bat_egg["primaryColor"], 4996656);
        assert_eq!(bat_egg["secondaryColor"], 986895);
        let biomes: serde_json::Value = serde_json::from_slice(
            &read(&out.join("biomes.json")).expect("read biomes"),
        )
        .expect("parse biomes");
        assert_eq!(biomes["biomes"], 62);
        assert_eq!(biomes["data"][0]["name"], "Ocean");
        assert_eq!(biomes["data"][1]["name"], "Plains");
        let recipes: serde_json::Value = serde_json::from_slice(
            &read(&out.join("recipes.json")).expect("read recipes"),
        )
        .expect("parse recipes");
        assert_eq!(recipes["crafting"], 432);
        assert_eq!(recipes["shaped"], 342);
        assert_eq!(recipes["shapeless"], 90);
        assert_eq!(recipes["smelting"], 67);
        let boat = recipes["data"].as_array().unwrap().iter()
            .find(|row| row["id"] == "acacia_boat").expect("acacia boat recipe");
        assert_eq!(boat["recipe"]["result"]["item"], "minecraft:acacia_boat");
        let iron = recipes["smeltingData"].as_array().unwrap().iter()
            .find(|row| row["input"]["item"] == "iron_ore").expect("iron ore smelting");
        assert_eq!(iron["output"]["item"], "iron_ingot");
        let assets: serde_json::Value = serde_json::from_slice(
            &read(&out.join("vanilla-assets.json")).expect("read vanilla assets"),
        )
        .expect("parse vanilla assets");
        assert_eq!(assets["models"], 1595);
        assert_eq!(assets["blockstates"], 407);
        assert_eq!(assets["lootTables"], 82);
        assert_eq!(assets["advancements"], 488);
        assert_eq!(assets["structures"], 113);
        assert_eq!(assets["data"].as_array().unwrap().len(), 4204);
        let lang: serde_json::Value = serde_json::from_slice(&read(&out.join("lang-en_us.json")).expect("read lang")).expect("parse lang");
        assert_eq!(lang["entries"], 3303);
        assert_eq!(lang["data"]["item.diamond.name"], "Diamond");
        let drops: serde_json::Value = serde_json::from_slice(&read(&out.join("block-drops.json")).expect("read block drops")).expect("parse block drops");
        assert_eq!(drops["blocks"], 254);
        assert_eq!(drops["failureCount"], 0);
        assert!(drops["data"].as_array().unwrap().iter().any(|row| row["name"] == "stone" && row["drops"][0]["item"] == "cobblestone"));
        assert!(drops["data"].as_array().unwrap().iter().any(|row| row["name"] == "diamond_ore" && row["drops"][0]["item"] == "diamond"));
        let spawns: serde_json::Value = serde_json::from_slice(&read(&out.join("biome-spawns.json")).expect("read biome spawns")).expect("parse biome spawns");
        assert_eq!(spawns["biomes"], 62);
        assert_eq!(spawns["entries"], 798);
        assert!(spawns["data"].as_array().unwrap().iter().any(|row| row["id"] == 1 && row["spawns"]["CREATURE"].as_array().unwrap().iter().any(|spawn| spawn["entity"] == "pig" && spawn["weight"] == 10)));
        let loot: serde_json::Value = serde_json::from_slice(&read(&out.join("loot-tables.json")).expect("read loot tables")).expect("parse loot tables");
        assert_eq!(loot["tables"], 82);
        assert!(loot["data"].as_array().unwrap().iter().any(|row| row["path"] == "chests/abandoned_mineshaft.json" && row["pools"] == 3));
        let adv: serde_json::Value = serde_json::from_slice(&read(&out.join("advancements.json")).expect("read advancements")).expect("parse advancements");
        assert_eq!(adv["advancements"], 488);
        assert_eq!(adv["roots"], 6);
        assert_eq!(adv["withDisplay"], 55);
        assert!(adv["data"].as_array().unwrap().iter().any(|row| row["path"] == "nether/all_effects.json" && row["display"]["frame"] == "challenge" && row["rewardExperience"] == 1000));
        assert!(adv["data"].as_array().unwrap().iter().any(|row| row["path"] == "story/root.json" && row["root"] == true && row["display"]["title"]["translate"] == "advancements.story.root.title"));
        let templates: serde_json::Value = serde_json::from_slice(&read(&out.join("structure-templates.json")).expect("read structure templates")).expect("parse structure templates");
        assert_eq!(templates["structures"], 113);
        assert_eq!(templates["blocks"], 91067);
        assert_eq!(templates["nonAirBlocks"], 23306);
        assert_eq!(templates["blockEntities"], 195);
        assert_eq!(templates["folders"]["mansion"], 73);
        assert!(templates["data"].as_array().unwrap().iter().any(|row| row["path"] == "endcity/base_floor.nbt" && row["size"] == serde_json::json!([10, 4, 10]) && row["blockCount"] == 400 && row["blockEntityCount"] == 2));
        assert!(templates["data"].as_array().unwrap().iter().any(|row| row["path"] == "igloo/igloo_bottom.nbt" && row["entityCount"] == 2 && row["nonAirBlocks"] == 180));
        let villager: serde_json::Value = serde_json::from_slice(&read(&out.join("villager-trades.json")).expect("read villager trades")).expect("parse villager trades");
        assert_eq!(villager["professions"], 6);
        assert_eq!(villager["careers"], 13);
        assert_eq!(villager["levels"], 39);
        assert_eq!(villager["trades"], 91);
        assert_eq!(villager["kinds"]["treasure_map_for_emeralds"], 2);
        let farmer = &villager["data"][0];
        assert_eq!(farmer["name"], "farmer");
        assert_eq!(farmer["careers"][0]["levels"][0][0]["item"], "wheat");
        assert_eq!(farmer["careers"][0]["levels"][0][0]["price"], serde_json::json!({"min": 18, "max": 22}));
        assert_eq!(villager["data"][1]["careers"][1]["levels"][3][0]["icon"], "MONUMENT");
        let nether: serde_json::Value = serde_json::from_slice(&read(&out.join("nether-bridge-pieces.json")).expect("read nether bridge pieces")).expect("parse nether bridge pieces");
        assert_eq!(nether["pieceCount"], 13);
        assert_eq!(nether["primaryCount"], 6);
        assert_eq!(nether["secondaryCount"], 7);
        assert_eq!(nether["primary"][0]["class"], "bbn$c");
        assert_eq!(nether["primary"][0]["piece"], "straight");
        assert_eq!(nether["primary"][0]["weight"], 30);
        assert_eq!(nether["secondary"][0]["class"], "bbn$i");
        assert_eq!(nether["secondary"][0]["piece"], "corridor5");
        assert_eq!(nether["secondary"][0]["weight"], 25);
        assert_eq!(nether["secondary"][6]["piece"], "nether_stalk_room");
        assert!(out.join("assets").join("minecraft").join("blockstates").is_dir());
        assert!(!out.join("worldgen").exists(), "1.12.2 has no 26.3 worldgen view");
        verify_legacy_1_12_2(&out).expect("legacy export verifies");
        let registries: serde_json::Value = serde_json::from_slice(
            &read(&out.join("registries.json")).expect("read registries"),
        )
        .expect("parse registries");
        assert_eq!(
            registries["minecraft:block"]["entries"]["minecraft:observer"]["protocol_id"],
            218
        );
        assert_eq!(
            registries["minecraft:item"]["entries"]["minecraft:record_wait"]["protocol_id"],
            2267
        );
        let item_props: serde_json::Value = serde_json::from_slice(
            &read(&out.join("item-properties.json")).expect("read item properties"),
        )
        .expect("parse item properties");
        let rows = item_props["data"].as_array().expect("item property rows");
        let shield = rows.iter().find(|row| row["name"] == "shield").expect("shield row");
        assert_eq!(shield["maxStackSize"], 1);
        assert_eq!(shield["maxDamage"], 336);
        assert_eq!(shield["damageable"], true);
        assert_eq!(shield["creativeTab"], "combat");
        fs::remove_dir_all(&root).expect("remove test root");
    }
}
