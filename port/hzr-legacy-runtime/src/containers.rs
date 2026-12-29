//! Block entities used by the runtime: chests, furnaces and signs, plus the
//! small container-transfer helpers the gameplay layer and future UI share.

use crate::inventory::ItemStack;
use crate::recipes::RecipeBook;
use crate::registry::Registry;

#[derive(Debug, Clone)]
pub struct Chest {
    pub slots: Vec<Option<ItemStack>>,
}

impl Chest {
    pub fn single() -> Self {
        Self { slots: vec![None; 27] }
    }
    pub fn double() -> Self {
        Self { slots: vec![None; 54] }
    }
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|slot| slot.is_none())
    }
    pub fn first_empty(&self) -> Option<usize> {
        self.slots.iter().position(|slot| slot.is_none())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Furnace {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    /// Remaining burn ticks of the current fuel item.
    pub burn_remaining: u32,
    /// Total burn time of the current fuel item (0 when unlit).
    pub burn_total: u32,
    /// Smelting progress in ticks (0..=200).
    pub cook_ticks: u16,
    /// Experience accumulated by smelting output taken out.
    pub experience: f32,
}

impl Furnace {
    pub const COOK_TOTAL: u16 = 200;

    pub fn can_smelt<'a>(&self, recipes: &'a RecipeBook) -> Option<&'a crate::recipes::SmeltingRecipe> {
        let input = self.input.as_ref()?;
        if input.count == 0 {
            return None;
        }
        let recipe = recipes.smelting_for(input)?;
        if let Some(output) = &self.output {
            if output.item_id != recipe.output.item_id
                || output.meta != recipe.output.meta
                || output.count + recipe.output.count > 64
            {
                return None;
            }
        }
        Some(recipe)
    }

    /// Advance one furnace tick. Returns true if the furnace's visual state
    /// changed (lit, progressed or produced output).
    pub fn tick(&mut self, recipes: &RecipeBook) -> bool {
        self.tick_internal(recipes, None)
    }

    /// Furnace tick with item registry lookup so lava buckets leave an empty
    /// bucket behind in the fuel slot (vanilla `TileEntityFurnace.update`).
    pub fn tick_with_registry(&mut self, recipes: &RecipeBook, registry: &Registry) -> bool {
        let lava_bucket = registry.item_id("lava_bucket").zip(registry.item_id("bucket"));
        self.tick_internal(recipes, lava_bucket)
    }

    fn tick_internal(&mut self, recipes: &RecipeBook, lava_bucket: Option<(u16, u16)>) -> bool {
        let mut changed = false;
        let was_burning = self.burn_remaining > 0;
        if self.burn_remaining > 0 {
            self.burn_remaining -= 1;
            changed = true;
        }
        let can_smelt = self.can_smelt(recipes).is_some();
        // Start burning new fuel if needed and smelting is possible.
        if self.burn_remaining == 0 && can_smelt {
            if let Some(fuel) = self.fuel.clone() {
                let burn = recipes.fuel_for(fuel.item_id, fuel.meta);
                if burn > 0 {
                    self.burn_remaining = burn;
                    self.burn_total = burn;
                    // Lava buckets leave an empty bucket behind in the fuel slot.
                    let is_lava_bucket = lava_bucket.is_some_and(|(lava, _)| fuel.item_id == lava);
                    if is_lava_bucket {
                        if let Some((_, bucket)) = lava_bucket {
                            self.fuel = Some(ItemStack::new(bucket, 1, 0));
                        }
                    } else if let Some(slot) = self.fuel.as_mut() {
                        slot.count = slot.count.saturating_sub(1);
                        if slot.count == 0 {
                            self.fuel = None;
                        }
                    }
                    changed = true;
                }
            }
        }
        let lit = self.burn_remaining > 0;
        if lit && can_smelt {
            self.cook_ticks = self.cook_ticks.saturating_add(1);
            changed = true;
            if self.cook_ticks >= Self::COOK_TOTAL {
                self.cook_ticks = 0;
                if let Some(input) = self.input.as_mut() {
                    let recipe_output = recipes
                        .smelting_for(&ItemStack::new(input.item_id, 1, input.meta))
                        .map(|recipe| (recipe.output.clone(), recipe.experience));
                    if let Some((output, exp)) = recipe_output {
                        input.count = input.count.saturating_sub(1);
                        if input.count == 0 {
                            self.input = None;
                        }
                        match self.output.as_mut() {
                            Some(existing) => existing.count = existing.count.saturating_add(output.count),
                            None => {
                                self.output = Some(ItemStack::new(output.item_id, output.count, output.meta));
                            }
                        }
                        self.experience += exp;
                    }
                }
                changed = true;
            }
        } else if !lit && self.cook_ticks > 0 {
            self.cook_ticks = 0;
            changed = true;
        }
        if was_burning != (self.burn_remaining > 0) {
            changed = true;
        }
        changed
    }
}

#[derive(Debug, Clone, Default)]
pub struct Sign {
    pub lines: [String; 4],
}

#[derive(Debug, Clone)]
pub enum TileEntity {
    Chest(Chest),
    Furnace(Furnace),
    Sign(Sign),
}

impl TileEntity {
    pub fn tick(&mut self, recipes: &RecipeBook, registry: &Registry) -> bool {
        match self {
            TileEntity::Furnace(furnace) => furnace.tick_with_registry(recipes, registry),
            _ => false,
        }
    }

    pub fn chest(&self) -> Option<&Chest> {
        match self {
            TileEntity::Chest(chest) => Some(chest),
            _ => None,
        }
    }

    pub fn chest_mut(&mut self) -> Option<&mut Chest> {
        match self {
            TileEntity::Chest(chest) => Some(chest),
            _ => None,
        }
    }

    pub fn furnace(&self) -> Option<&Furnace> {
        match self {
            TileEntity::Furnace(furnace) => Some(furnace),
            _ => None,
        }
    }

    pub fn furnace_mut(&mut self) -> Option<&mut Furnace> {
        match self {
            TileEntity::Furnace(furnace) => Some(furnace),
            _ => None,
        }
    }
}

/// Move up to `count` items from a chest slot into `inventory`.
pub fn take_from_chest(
    chest: &mut Chest,
    slot: usize,
    inventory: &mut crate::inventory::Inventory,
    registry: &Registry,
    count: u8,
) -> Option<ItemStack> {
    let stack = chest.slots.get_mut(slot)?.take()?;
    let stack = if count >= stack.count {
        stack
    } else {
        let mut kept = stack.clone();
        kept.count = stack.count - count;
        let mut moved = stack;
        moved.count = count;
        chest.slots[slot] = Some(kept);
        moved
    };
    let moved = stack.clone();
    if let Some(leftover) = inventory.add_item(stack, registry) {
        // Put back whatever did not fit.
        *chest.slots.get_mut(slot).unwrap() = Some(leftover);
    }
    Some(moved)
}

/// Move the player's selected stack into the first compatible chest slot.
pub fn put_selected_into_chest(
    chest: &mut Chest,
    inventory: &mut crate::inventory::Inventory,
    registry: &Registry,
) -> bool {
    let selected_index = inventory.selected_slot();
    let Some(stack) = inventory.slots[selected_index].clone() else { return false; };
    // First try merging into existing stacks.
    for slot in chest.slots.iter_mut() {
        if let Some(existing) = slot {
            if existing.item_id == stack.item_id && existing.meta == stack.meta && existing.count < 64 {
                let space = 64 - existing.count;
                let moved = space.min(stack.count);
                existing.count += moved;
                inventory.slots[selected_index].as_mut().unwrap().count -= moved;
                if inventory.slots[selected_index].as_ref().unwrap().count == 0 {
                    inventory.slots[selected_index] = None;
                }
                return true;
            }
        }
    }
    if let Some(empty) = chest.slots.iter_mut().find(|slot| slot.is_none()) {
        *empty = inventory.slots[selected_index].take();
        return true;
    }
    let _ = registry;
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::RecipeBook;
    use crate::registry::Registry;
    use std::path::Path;

    #[test]
    fn furnace_smelts_iron_with_coal() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let recipes = RecipeBook::load_from_dir(Path::new(&root), &registry).unwrap();
        let iron_ore = registry.item_id("iron_ore").unwrap();
        let coal = registry.item_id("coal").unwrap();
        let iron = registry.item_id("iron_ingot").unwrap();
        let mut furnace = Furnace {
            input: Some(ItemStack::new(iron_ore, 3, 0)),
            fuel: Some(ItemStack::new(coal, 1, 0)),
            ..Furnace::default()
        };
        for _ in 0..210 {
            furnace.tick(&recipes);
        }
        assert_eq!(furnace.output.as_ref().map(|s| (s.item_id, s.count)), Some((iron, 1)));
        assert_eq!(furnace.input.as_ref().unwrap().count, 2);
        assert!(furnace.burn_remaining > 0);
        // Another 200 ticks produces a second ingot.
        for _ in 0..200 {
            furnace.tick(&recipes);
        }
        assert_eq!(furnace.output.as_ref().unwrap().count, 2);
        assert!(furnace.experience > 0.0);
    }

    #[test]
    fn lava_bucket_fuel_leaves_empty_bucket() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
        let recipes = RecipeBook::load_from_dir(Path::new(&root), &registry).unwrap();
        let iron_ore = registry.item_id("iron_ore").unwrap();
        let lava_bucket = registry.item_id("lava_bucket").unwrap();
        let bucket = registry.item_id("bucket").unwrap();
        let mut furnace = Furnace {
            input: Some(ItemStack::new(iron_ore, 1, 0)),
            fuel: Some(ItemStack::new(lava_bucket, 1, 0)),
            ..Furnace::default()
        };
        assert!(furnace.tick_with_registry(&recipes, &registry));
        assert_eq!(furnace.burn_remaining, 20000);
        assert_eq!(furnace.fuel.as_ref().map(|s| (s.item_id, s.count)), Some((bucket, 1)));
    }
}
