//! `hzr-device`: assemble a runnable resource tree from a shipped bundle.

use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "\
hzr-device: assemble a runnable resource tree on the device

Usage:
  hzr-device assemble <ship.hzr3> <client.jar> <index.json> <objects/> <OUT> [--keep-shared] [--version V]
  hzr-device legacy-export <client.jar> <index.json> <OUT> [--store <objects/>]
  hzr-device check    <OUT>

  assemble     Unpack the bundle, rebuild its split tables, derive assets/data/
               worldgen from the player's own jar, then rebuild the tables the
               bundle left out. OUT must be empty or absent.
  --version   Minecraft version profile (default: 26.3). 1.12.2 full assembly
              is still refused until the remaining M2 tables/runtime land.
  --keep-shared  Leave the bundle's `_shared/` folder in place (debugging).
  legacy-export  M2 slice 1 for 1.12.2: read the official client.jar's block and
              item registries and extract its bundled assets into OUT. Pass
              --store to also verify/import the indexed sound/lang/font assets.
              The output is inspectable, not launchable yet.
  check        Report which files a finished tree is missing.
";

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("hzr-device: error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(command) = args.first().map(String::as_str) else {
        print!("{HELP}");
        return Ok(ExitCode::from(2));
    };
    match command {
        "-h" | "--help" | "help" => {
            print!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }
        "assemble" => {
            let mut keep_shared = false;
            let mut version = "26.3".to_string();
            let mut positional = Vec::new();
            let mut iter = args.iter().skip(1);
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--keep-shared" => keep_shared = true,
                    "--version" => {
                        version = iter.next().ok_or("--version needs a value")?.clone();
                    }
                    flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
                    _ => positional.push(arg.clone()),
                }
            }
            let [bundle, jar, index, store, out] = positional.as_slice() else {
                return Err("assemble takes <ship.hzr3> <client.jar> <index.json> <objects/> <OUT>".into());
            };
            hzr_device::ensure_export_supported(&version)?;
            let started = std::time::Instant::now();
            let done = if keep_shared {
                hzr_device::assemble(
                    Path::new(bundle),
                    Path::new(jar),
                    Path::new(index),
                    Path::new(store),
                    Path::new(out),
                )?
            } else {
                hzr_device::assemble_clean(
                    Path::new(bundle),
                    Path::new(jar),
                    Path::new(index),
                    Path::new(store),
                    Path::new(out),
                )?
            };
            println!(
                "assembled {} files in {:.1}s: {} unpacked, {} tables restored",
                done.unpacked + done.derived_files + done.imported_files,
                started.elapsed().as_secs_f32(),
                done.unpacked,
                done.restored_tables
            );
            println!(
                "  derived {} files, imported {}, {} worldgen bundles",
                done.derived_files, done.imported_files, done.worldgen_bundles
            );
            println!("  {} bytes written into {out}", done.bytes);
            let missing = hzr_device::missing_from(Path::new(out));
            if !missing.is_empty() {
                eprintln!("  still missing: {missing:?}");
                return Ok(ExitCode::FAILURE);
            }
            Ok(ExitCode::SUCCESS)
        }
        "legacy-export" => {
            let mut store: Option<String> = None;
            let mut positional = Vec::new();
            let mut iter = args.iter().skip(1);
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--store" => {
                        store = Some(iter.next().ok_or("--store needs a value")?.clone());
                    }
                    flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
                    _ => positional.push(arg.clone()),
                }
            }
            let [jar, index, out] = positional.as_slice() else {
                return Err("legacy-export takes <client.jar> <index.json> <OUT> [--store <objects/>]".into());
            };
            let store_path = store.as_deref().map(Path::new);
            let done = hzr_device::assemble_legacy_1_12_2_clean(
                Path::new(jar),
                Path::new(index),
                store_path,
                Path::new(out),
            )?;
            println!(
                "legacy 1.12.2 export: {} blocks, {} block states, {} behaviour states, {} block sound rows / {} sound types, {} materials / {} material blocks, {} tool rules, {} item properties, {} item semantics, {} entities, {} spawn eggs, {} biomes, {} biome generation rows, {} biome decorators, {} biome feature rows / {} flower types, {} generator templates, {} decorator ores / {} decorator generators, {} stronghold pieces / {} village sizes / {} fortress spawns, {} chunk generator settings, {} structure generators, {} biome spawn entries, {} block drops ({} randomized probes), {} creative tabs / {} creative stacks, {} enchantments, {} potion types, {} mob effects, {} entity spawn placements, {} entity attributes, {} entity dimensions, {} dimensions / {} world types, {} brewing mixes / {} conversions / {} ingredients, {} furnace fuel values, {} block models / {} blockstate files, {} crafting recipes, {} smelting recipes, {} asset entries, {} lang entries, {} loot tables, {} advancements, {} structure templates / {} structure blocks, {} villager trades / {} villager careers, {} Nether bridge pieces, {} block items, {} items; {} files, {} bytes ({} extracted, {} imported)",
                done.blocks,
                done.block_states,
                done.behaviour_states,
                done.block_sounds,
                done.sound_types,
                done.materials,
                done.material_blocks,
                done.tool_rules,
                done.item_properties,
                done.item_semantics,
                done.entities,
                done.spawn_eggs,
                done.biomes,
                done.biome_generation,
                done.biome_decorators,
                done.biome_features,
                done.flower_types,
                done.biome_generator_templates,
                done.biome_decorator_ores,
                done.biome_decorator_generators,
                done.stronghold_pieces,
                done.village_piece_sizes,
                done.fortress_spawns,
                done.chunk_generator_settings,
                done.structure_generators,
                done.biome_spawn_entries,
                done.block_drops,
                done.block_drops_randomized,
                done.creative_tabs,
                done.creative_tab_items,
                done.enchantments,
                done.potion_types,
                done.mob_effects,
                done.entity_spawn_placements,
                done.entity_attributes,
                done.entity_dimensions,
                done.dimensions,
                done.world_types,
                done.brewing_mixes,
                done.brewing_conversions,
                done.brewing_ingredients,
                done.fuel_values,
                done.block_models,
                done.blockstate_files,
                done.crafting_recipes,
                done.smelting_recipes,
                done.asset_entries,
                done.lang_entries,
                done.loot_tables,
                done.advancements,
                done.structure_templates,
                done.structure_template_blocks,
                done.villager_trades,
                done.villager_careers,
                done.nether_bridge_pieces,
                done.block_items,
                done.items,
                done.files,
                done.bytes,
                done.extracted_files,
                done.imported_files
            );
            Ok(ExitCode::SUCCESS)
        }
        "clean" => {
            let [jar_dir, store] = args[1..].get(0..2).unwrap_or_default() else {
                return Err("clean takes <JAR_DIR> <ASSETS_DIR>".into());
            };
            let freed = hzr_device::forget_downloads(Path::new(jar_dir), Path::new(store))?;
            println!("freed {freed} bytes");
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            let [out] = args[1..].as_ref() else {
                return Err("check takes <OUT>".into());
            };
            let missing = hzr_device::missing_from(Path::new(out));
            if missing.is_empty() {
                println!("ok");
                Ok(ExitCode::SUCCESS)
            } else {
                for name in missing {
                    println!("{}", name.display());
                }
                Ok(ExitCode::FAILURE)
            }
        }
        other => Err(format!("unrecognized command {other}\n\n{HELP}")),
    }
}
