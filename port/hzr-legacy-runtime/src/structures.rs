//! 1.12.2 structure template library (client.jar `assets/minecraft/structures`).
//!
//! Templates are exported to `structure-templates.json` by `hzr-device`; the
//! chunk generator stamps them into chunks with blockstate resolution from
//! the normal block registry (palette names + properties).

use crate::registry::{BlockStateId, Registry};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PaletteEntry {
    pub name: String,
    #[serde(default)]
    pub properties: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StructureTemplate {
    pub path: String,
    pub size: [i32; 3],
    #[serde(default)]
    pub palette: Vec<PaletteEntry>,
    /// `[x, y, z, palette_index]` in template-local coordinates.
    #[serde(default)]
    pub blocks: Vec<[i32; 4]>,
}

#[derive(Debug, Deserialize)]
struct TemplatesFile {
    #[serde(default)]
    data: Vec<StructureTemplate>,
}

/// Load `structure-templates.json`; missing files yield an empty library so
/// tests and older exports without structures still work.
pub fn load_templates(root: &Path) -> Vec<StructureTemplate> {
    let path = root.join("structure-templates.json");
    let Ok(raw) = fs::read_to_string(&path) else { return Vec::new(); };
    match serde_json::from_str::<TemplatesFile>(&raw) {
        Ok(file) => file.data,
        Err(_) => Vec::new(),
    }
}

/// Resolve a template palette name like `minecraft:wooden_slab` to the
/// registry's numeric block id name (`wooden_slab`).
pub fn block_name(entry: &PaletteEntry) -> &str {
    entry.name.strip_prefix("minecraft:").unwrap_or(&entry.name)
}

impl Registry {
    /// Find the block state matching a template palette entry. Property keys
    /// the 1.12.2 registry does not expose (e.g. legacy `legacy_data`) are
    /// ignored; unknown blocks return `None`.
    pub fn state_for_template_palette(&self, entry: &PaletteEntry) -> Option<BlockStateId> {
        let name = block_name(entry);
        let block = self.block_by_name(name)?;
        if entry.properties.is_empty() {
            return Some(block.default_state);
        }
        let mut best: Option<(usize, BlockStateId)> = None;
        for state in &block.states {
            let mut matched = 0usize;
            let mut ok = true;
            for (key, value) in &entry.properties {
                if let Some(actual) = state.properties.get(key) {
                    if actual != value {
                        ok = false;
                        break;
                    }
                    matched += 1;
                }
            }
            if ok {
                let replace = match best {
                    Some((score, _)) => matched > score,
                    None => true,
                };
                if replace {
                    best = Some((matched, state.id));
                }
                if matched == entry.properties.len() {
                    break;
                }
            }
        }
        best.map(|(_, id)| id).or(Some(block.default_state))
    }
}

/// Extract a single template by its relative path (e.g. `igloo/igloo_top.nbt`).
pub fn find_template<'a>(templates: &'a [StructureTemplate], path: &str) -> Option<&'a StructureTemplate> {
    templates.iter().find(|template| template.path == path)
}
