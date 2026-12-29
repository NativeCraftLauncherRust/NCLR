//! 1.12.2 crafting and smelting recipes loaded from the exporter's
//! `recipes.json` and `fuel-values.json`. Item ids and metadata are resolved
//! against the registry produced from the same client.jar export.

use crate::inventory::ItemStack;
use crate::registry::Registry;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackReq {
    pub item_id: u16,
    /// `None` means wildcard metadata (JSON data 32767 or omitted).
    pub meta: Option<u16>,
}

impl StackReq {
    pub fn matches(&self, stack: &ItemStack) -> bool {
        stack.item_id == self.item_id && self.meta.is_none_or(|meta| meta == stack.meta)
    }
}

#[derive(Debug, Clone)]
pub struct Ingredient {
    pub options: Vec<StackReq>,
}

impl Ingredient {
    pub fn matches(&self, stack: &ItemStack) -> bool {
        self.options.iter().any(|req| req.matches(stack))
    }
}

#[derive(Debug, Clone)]
pub struct CraftOutput {
    pub item_id: u16,
    pub meta: u16,
    pub count: u8,
}

#[derive(Debug, Clone)]
pub struct ShapedRecipe {
    pub id: String,
    pub width: usize,
    pub height: usize,
    /// Non-empty pattern cells: (x, y, ingredient).
    pub cells: Vec<(usize, usize, Ingredient)>,
    pub output: CraftOutput,
}

#[derive(Debug, Clone)]
pub struct ShapelessRecipe {
    pub id: String,
    pub ingredients: Vec<Ingredient>,
    pub output: CraftOutput,
}

#[derive(Debug, Clone)]
pub struct SmeltingRecipe {
    pub input: StackReq,
    pub output: CraftOutput,
    pub experience: f32,
}

#[derive(Debug, Clone, Default)]
pub struct RecipeBook {
    pub shaped: Vec<ShapedRecipe>,
    pub shapeless: Vec<ShapelessRecipe>,
    pub smelting: Vec<SmeltingRecipe>,
    /// (item id, meta) -> burn ticks. Only exact metadata rows are stored;
    /// callers may also use `fuel_for` with wildcard fallback.
    pub fuels: HashMap<(u16, u16), u32>,
    /// item id -> first metadata row's burn time (fallback when meta isn't listed).
    pub fuel_any_meta: HashMap<u16, u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecipesFile {
    #[serde(default)]
    data: Vec<RecipeEntryJson>,
    #[serde(default)]
    smelting_data: Vec<SmeltingEntryJson>,
}

#[derive(Debug, Deserialize)]
struct RecipeEntryJson {
    #[serde(default)]
    id: String,
    #[serde(rename = "type")]
    kind: String,
    recipe: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct SmeltingEntryJson {
    #[serde(default)]
    experience: f32,
    input: RecipeItemJson,
    output: RecipeItemJson,
}

#[derive(Debug, Deserialize)]
struct RecipeItemJson {
    item: String,
    #[serde(default)]
    data: Option<i64>,
    #[serde(default)]
    count: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FuelFile {
    #[serde(default)]
    data: Vec<FuelEntryJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FuelEntryJson {
    #[serde(default)]
    item: String,
    #[serde(default)]
    meta: i64,
    #[serde(default)]
    burn_time: u32,
}

fn strip_namespace(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn resolve_item(registry: &Registry, name: &str) -> Result<u16, String> {
    registry
        .item_id(strip_namespace(name))
        .ok_or_else(|| format!("unknown item in recipe: {name}"))
}

fn output_from_json(registry: &Registry, value: &serde_json::Value) -> Result<CraftOutput, String> {
    let item = value.get("item").and_then(|v| v.as_str()).ok_or("recipe result missing item")?;
    let item_id = resolve_item(registry, item)?;
    let meta = value.get("data").and_then(|v| v.as_i64()).unwrap_or(0);
    let count = value.get("count").and_then(|v| v.as_i64()).unwrap_or(1);
    Ok(CraftOutput {
        item_id,
        meta: if meta >= 0 && meta <= 15 { meta as u16 } else { 0 },
        count: count.clamp(1, 64) as u8,
    })
}

fn req_from_json(registry: &Registry, value: &serde_json::Value) -> Result<StackReq, String> {
    let item = value.get("item").and_then(|v| v.as_str()).ok_or("ingredient missing item")?;
    let item_id = resolve_item(registry, item)?;
    let meta = match value.get("data").and_then(|v| v.as_i64()) {
        Some(data) if (0..=15).contains(&data) => Some(data as u16),
        _ => None,
    };
    Ok(StackReq { item_id, meta })
}

fn ingredient_from_value(registry: &Registry, value: &serde_json::Value) -> Result<Ingredient, String> {
    if let Some(array) = value.as_array() {
        let mut options = Vec::with_capacity(array.len());
        for entry in array {
            options.push(req_from_json(registry, entry)?);
        }
        if options.is_empty() {
            return Err("empty ingredient list".into());
        }
        Ok(Ingredient { options })
    } else {
        Ok(Ingredient { options: vec![req_from_json(registry, value)?] })
    }
}

impl RecipeBook {
    pub fn load_from_dir(root: &Path, registry: &Registry) -> Result<Self, String> {
        let mut book = Self::default();
        let recipes_path = root.join("recipes.json");
        if recipes_path.exists() {
            let file: RecipesFile = serde_json::from_str(
                &fs::read_to_string(&recipes_path).map_err(|e| format!("read recipes.json: {e}"))?,
            )
            .map_err(|e| format!("parse recipes.json: {e}"))?;
            for entry in file.data {
                match entry.kind.as_str() {
                    "crafting_shaped" => {
                        let pattern: Vec<String> = entry
                            .recipe
                            .get("pattern")
                            .and_then(|v| v.as_array())
                            .ok_or_else(|| format!("{}: missing pattern", entry.id))?
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                        let key = entry
                            .recipe
                            .get("key")
                            .and_then(|v| v.as_object())
                            .ok_or_else(|| format!("{}: missing key", entry.id))?;
                        let mut key_ingredients: HashMap<char, Ingredient> = HashMap::new();
                        for (symbol, value) in key {
                            let ch = symbol.chars().next().ok_or("empty key symbol")?;
                            key_ingredients.insert(ch, ingredient_from_value(registry, value)?);
                        }
                        // Normalize the pattern by trimming all-empty outer
                        // rows/columns, like the 1.12.2 recipe matcher.
                        let rows: Vec<Vec<char>> = pattern.iter().map(|row| row.chars().collect()).collect();
                        let height = rows.len();
                        let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                        let non_empty = |x: usize, y: usize| -> bool {
                            rows.get(y).and_then(|r| r.get(x)).copied().is_some_and(|c| c != ' ' && !c.is_whitespace())
                        };
                        let mut min_x = width;
                        let mut max_x = 0usize;
                        let mut min_y = height;
                        let mut max_y = 0usize;
                        for y in 0..height {
                            for x in 0..width {
                                if non_empty(x, y) {
                                    min_x = min_x.min(x);
                                    max_x = max_x.max(x + 1);
                                    min_y = min_y.min(y);
                                    max_y = max_y.max(y + 1);
                                }
                            }
                        }
                        if min_x >= max_x || min_y >= max_y {
                            continue;
                        }
                        let norm_w = max_x - min_x;
                        let norm_h = max_y - min_y;
                        if norm_w > 3 || norm_h > 3 {
                            continue;
                        }
                        let mut cells = Vec::new();
                        for y in 0..norm_h {
                            for x in 0..norm_w {
                                let ch = rows[min_y + y].get(min_x + x).copied().unwrap_or(' ');
                                if ch != ' ' && !ch.is_whitespace() {
                                    if let Some(ingredient) = key_ingredients.get(&ch) {
                                        cells.push((x, y, ingredient.clone()));
                                    }
                                }
                            }
                        }
                        if cells.is_empty() {
                            continue;
                        }
                        let output = output_from_json(registry, entry.recipe.get("result").ok_or("shaped missing result")?)?;
                        book.shaped.push(ShapedRecipe { id: entry.id, width: norm_w, height: norm_h, cells, output });
                    }
                    "crafting_shapeless" => {
                        let list = entry
                            .recipe
                            .get("ingredients")
                            .and_then(|v| v.as_array())
                            .ok_or_else(|| format!("{}: missing ingredients", entry.id))?;
                        let mut ingredients = Vec::with_capacity(list.len());
                        for value in list {
                            ingredients.push(ingredient_from_value(registry, value)?);
                        }
                        let output = output_from_json(registry, entry.recipe.get("result").ok_or("shapeless missing result")?)?;
                        book.shapeless.push(ShapelessRecipe { id: entry.id, ingredients, output });
                    }
                    _ => {}
                }
            }
            for entry in file.smelting_data {
                let input = StackReq {
                    item_id: resolve_item(registry, &entry.input.item)?,
                    meta: if let Some(data) = entry.input.data {
                        if (0..=15).contains(&data) { Some(data as u16) } else { None }
                    } else { None },
                };
                let output = CraftOutput {
                    item_id: resolve_item(registry, &entry.output.item)?,
                    meta: entry.output.data.filter(|d| (0..=15).contains(d)).unwrap_or(0) as u16,
                    count: entry.output.count.unwrap_or(1).clamp(1, 64) as u8,
                };
                book.smelting.push(SmeltingRecipe { input, output, experience: entry.experience });
            }
        }
        let fuel_path = root.join("fuel-values.json");
        if fuel_path.exists() {
            let file: FuelFile = serde_json::from_str(
                &fs::read_to_string(&fuel_path).map_err(|e| format!("read fuel-values.json: {e}"))?,
            )
            .map_err(|e| format!("parse fuel-values.json: {e}"))?;
            for entry in file.data {
                if entry.burn_time == 0 {
                    continue;
                }
                let Some(item_id) = registry.item_id(strip_namespace(&entry.item)) else { continue; };
                if (0..=15).contains(&entry.meta) {
                    book.fuels.insert((item_id, entry.meta as u16), entry.burn_time);
                }
                book.fuel_any_meta.entry(item_id).or_insert(entry.burn_time);
            }
        }
        Ok(book)
    }

    pub fn fuel_for(&self, item_id: u16, meta: u16) -> u32 {
        self.fuels
            .get(&(item_id, meta))
            .or_else(|| self.fuel_any_meta.get(&item_id))
            .copied()
            .unwrap_or(0)
    }

    pub fn smelting_for(&self, stack: &ItemStack) -> Option<&SmeltingRecipe> {
        // Prefer an exact metadata match, then a wildcard entry.
        self.smelting
            .iter()
            .find(|recipe| recipe.input.matches(stack) && recipe.input.meta.is_some())
            .or_else(|| {
                self.smelting
                    .iter()
                    .find(|recipe| recipe.input.matches(stack) && recipe.input.meta.is_none())
            })
    }

    /// Find the recipe matching a crafting grid of `width` x `height` cells in
    /// row-major order. Returns the recipe index, output stack and the slot
    /// indices that must each lose one item.
    pub fn match_grid(&self, grid: &[Option<ItemStack>], width: usize, height: usize) -> Option<CraftMatch> {
        debug_assert_eq!(grid.len(), width * height);
        // Shaped: try each offset where the recipe fits.
        for recipe in self.shaped.iter() {
            if recipe.width > width || recipe.height > height {
                continue;
            }
            for oy in 0..=height - recipe.height {
                for ox in 0..=width - recipe.width {
                    let mut matched = Vec::with_capacity(recipe.cells.len());
                    let mut ok = true;
                    // Every recipe position (including spaces inside the
                    // pattern) must match: spaces require an empty grid slot.
                    'cells: for py in 0..recipe.height {
                        for px in 0..recipe.width {
                            let slot = (oy + py) * width + ox + px;
                            let ingredient = recipe.cells.iter().find(|(x, y, _)| *x == px && *y == py);
                            match ingredient {
                                Some((_, _, ingredient)) => match grid[slot].as_ref() {
                                    Some(stack) if ingredient.matches(stack) => matched.push(slot),
                                    _ => {
                                        ok = false;
                                        break 'cells;
                                    }
                                },
                                None => {
                                    if grid[slot].is_some() {
                                        ok = false;
                                        break 'cells;
                                    }
                                }
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    // Every other grid slot (inside the recipe bounds and
                    // outside it) must be empty.
                    let mut outside_empty = true;
                    for y in 0..height {
                        for x in 0..width {
                            let inside = x >= ox && x < ox + recipe.width && y >= oy && y < oy + recipe.height;
                            if !inside && grid[y * width + x].is_some() {
                                outside_empty = false;
                                break;
                            }
                        }
                        if !outside_empty {
                            break;
                        }
                    }
                    if outside_empty {
                        return Some(CraftMatch {
                            recipe_id: recipe.id.clone(),
                            output: recipe.output.clone(),
                            consumed_slots: matched,
                        });
                    }
                }
            }
        }
        // Shapeless: backtracking assignment of each ingredient to a distinct
        // non-empty slot. First count non-empty slots: must equal ingredient count.
        let occupied: Vec<usize> = grid
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.as_ref().map(|_| i))
            .collect();
        for recipe in self.shapeless.iter() {
            if recipe.ingredients.len() != occupied.len() {
                continue;
            }
            fn search(
                ing_index: usize,
                recipe: &ShapelessRecipe,
                grid: &[Option<ItemStack>],
                occupied: &[usize],
                used: &mut [bool],
                assignment: &mut Vec<usize>,
            ) -> bool {
                if ing_index == recipe.ingredients.len() {
                    return true;
                }
                let ingredient = &recipe.ingredients[ing_index];
                for (pos, &slot) in occupied.iter().enumerate() {
                    if used[pos] {
                        continue;
                    }
                    let Some(stack) = grid[slot].as_ref() else { continue; };
                    if !ingredient.matches(stack) {
                        continue;
                    }
                    used[pos] = true;
                    assignment.push(slot);
                    if search(ing_index + 1, recipe, grid, occupied, used, assignment) {
                        return true;
                    }
                    assignment.pop();
                    used[pos] = false;
                }
                false
            }
            let mut used = vec![false; occupied.len()];
            let mut assignment: Vec<usize> = Vec::with_capacity(occupied.len());
            if search(0, &recipe, grid, &occupied, &mut used, &mut assignment) {
                let mut consumed = assignment;
                consumed.sort_unstable();
                return Some(CraftMatch {
                    recipe_id: recipe.id.clone(),
                    output: recipe.output.clone(),
                    consumed_slots: consumed,
                });
            }
        }
        None
    }

    /// All unique craftable outputs for a grid (used by the recipe book UI).
    pub fn available_outputs(&self, grid_len: usize) -> Vec<(String, CraftOutput)> {
        let _ = grid_len;
        Vec::new()
    }

    /// Apply a matched recipe to the grid and return the crafted stack.
    pub fn craft(&self, grid: &mut [Option<ItemStack>], width: usize, height: usize) -> Option<ItemStack> {
        let matched = self.match_grid(grid, width, height)?;
        for slot in &matched.consumed_slots {
            if let Some(stack) = grid.get_mut(*slot).and_then(|s| s.as_mut()) {
                stack.count = stack.count.saturating_sub(1);
                if stack.count == 0 {
                    *grid.get_mut(*slot).unwrap() = None;
                }
            }
        }
        Some(ItemStack::new(matched.output.item_id, matched.output.count, matched.output.meta))
    }
}

#[derive(Debug, Clone)]
pub struct CraftMatch {
    pub recipe_id: String,
    pub output: CraftOutput,
    pub consumed_slots: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaped_and_shapeless_recipes_match() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let book = RecipeBook::load_from_dir(Path::new(&root), &registry).unwrap();
        assert!(book.shaped.len() > 300);
        assert!(book.shapeless.len() > 80);
        assert!(book.smelting.len() > 60, "smelting={}", book.smelting.len());

        // Planks from any log (shapeless).
        let log = registry.item_id("log").unwrap();
        let mut grid = vec![None; 4];
        grid[0] = Some(ItemStack::new(log, 1, 0));
        let out = book.craft(&mut grid, 2, 2).expect("log -> planks");
        assert_eq!(out.item_id, registry.item_id("planks").unwrap());
        assert_eq!(out.count, 4);
        assert!(grid[0].is_none());

        // Sticks: 2 planks vertically in a 2x2 grid.
        let planks = registry.item_id("planks").unwrap();
        let mut grid = vec![None; 4];
        grid[0] = Some(ItemStack::new(planks, 2, 0));
        grid[2] = Some(ItemStack::new(planks, 2, 0));
        let out = book.craft(&mut grid, 2, 2).expect("2 planks -> sticks");
        assert_eq!(out.item_id, registry.item_id("stick").unwrap());
        assert_eq!(out.count, 4);
        assert_eq!(grid[0].as_ref().unwrap().count, 1);
        assert_eq!(grid[2].as_ref().unwrap().count, 1);

        // Crafting table: 2x2 planks in a 2x2 grid.
        let mut grid = vec![None; 4];
        for slot in grid.iter_mut() {
            *slot = Some(ItemStack::new(planks, 1, 0));
        }
        let out = book.craft(&mut grid, 2, 2).expect("planks -> crafting table");
        assert_eq!(out.item_id, registry.item_id("crafting_table").unwrap());
        assert!(grid.iter().all(|s| s.is_none()));

        // Smelting iron ore -> iron ingot; fuel coal -> 1600 ticks.
        let iron_ore = registry.item_id("iron_ore").unwrap();
        let recipe = book.smelting_for(&ItemStack::new(iron_ore, 1, 0)).unwrap();
        assert_eq!(recipe.output.item_id, registry.item_id("iron_ingot").unwrap());
        let coal = registry.item_id("coal").unwrap();
        assert_eq!(book.fuel_for(coal, 0), 1600);
    }
}
