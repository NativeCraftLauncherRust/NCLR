//! 1.12.2 item stacks and player inventory (36 main slots + 4 armor + offhand).

use crate::registry::Registry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStack {
    pub item_id: u16,
    pub count: u8,
    pub meta: u16,
    /// Raw NBT bytes for item components; `None` means no compound tag.
    pub nbt: Option<Vec<u8>>,
}

impl ItemStack {
    pub fn new(item_id: u16, count: u8, meta: u16) -> Self {
        Self { item_id, count, meta, nbt: None }
    }

    pub fn empty() -> Self {
        Self::new(0, 0, 0)
    }

    pub fn is_empty(&self) -> bool {
        self.item_id == 0 || self.count == 0
    }

    pub fn max_stack_size(&self, registry: &Registry) -> u8 {
        registry.item(self.item_id).map_or(64, |item| item.max_stack_size.max(1))
    }

    pub fn max_damage(&self, registry: &Registry) -> u16 {
        registry.item(self.item_id).map_or(0, |item| item.max_damage)
    }

    pub fn same_type(&self, other: &ItemStack) -> bool {
        self.item_id == other.item_id && self.meta == other.meta && self.nbt == other.nbt
    }
}

#[derive(Debug, Clone)]
pub struct Inventory {
    /// 0..=8 hotbar, 9..=35 main inventory (1.12.2 PlayerInventory layout).
    pub slots: Vec<Option<ItemStack>>,
    /// 0 boots, 1 leggings, 2 chestplate, 3 helmet.
    pub armor: [Option<ItemStack>; 4],
    pub offhand: Option<ItemStack>,
    pub selected: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub const MAIN_SIZE: usize = 36;
    pub const HOTBAR: usize = 9;

    pub fn new() -> Self {
        Self {
            slots: vec![None; Self::MAIN_SIZE],
            armor: [None, None, None, None],
            offhand: None,
            selected: 0,
        }
    }

    pub fn selected_slot(&self) -> usize {
        self.selected % Self::HOTBAR
    }

    pub fn set_selected(&mut self, slot: usize) {
        self.selected = slot % Self::HOTBAR;
    }

    pub fn selected(&self) -> Option<&ItemStack> {
        self.slots[self.selected_slot()].as_ref().filter(|stack| !stack.is_empty())
    }

    pub fn selected_mut(&mut self) -> Option<&mut ItemStack> {
        let index = self.selected_slot();
        self.slots[index].as_mut().filter(|stack| !stack.is_empty())
    }

    pub fn hotbar(&self) -> &[Option<ItemStack>] {
        &self.slots[..Self::HOTBAR]
    }

    /// `InventoryPlayer.addItemStackToInventory` (1.12.2): first merge into
    /// existing matching stacks scanning slots 0..36, then fill empty slots
    /// from 0..36 (hotbar first, verified against the client jar). Returns the
    /// leftover stack when the inventory is full.
    pub fn add_item(&mut self, mut stack: ItemStack, registry: &Registry) -> Option<ItemStack> {
        if stack.is_empty() {
            return None;
        }
        let max = stack.max_stack_size(registry);
        for index in 0..Self::MAIN_SIZE {
            if stack.is_empty() {
                return None;
            }
            if let Some(existing) = self.slots[index].as_mut() {
                if existing.same_type(&stack) && existing.count < max {
                    let room = max - existing.count;
                    let moved = room.min(stack.count);
                    existing.count += moved;
                    stack.count -= moved;
                }
            }
        }
        for index in 0..Self::MAIN_SIZE {
            if stack.is_empty() {
                return None;
            }
            if self.slots[index].is_none() {
                let moved = stack.count.min(max);
                let mut placed = stack.clone();
                placed.count = moved;
                self.slots[index] = Some(placed);
                stack.count -= moved;
            }
        }
        if stack.is_empty() {
            None
        } else {
            Some(stack)
        }
    }

    /// Add to a specific slot (used by shift-click/creative), returns leftover.
    pub fn add_to_slot(&mut self, index: usize, stack: ItemStack) -> Option<ItemStack> {
        if stack.is_empty() || index >= Self::MAIN_SIZE {
            return Some(stack);
        }
        match self.slots[index].take() {
            None => {
                self.slots[index] = Some(stack);
                None
            }
            Some(mut existing) => {
                if existing.same_type(&stack) {
                    existing.count = existing.count.saturating_add(stack.count);
                    self.slots[index] = Some(existing);
                    None
                } else {
                    self.slots[index] = Some(existing);
                    Some(stack)
                }
            }
        }
    }

    pub fn consume_selected(&mut self, amount: u8) {
        let index = self.selected_slot();
        if let Some(stack) = self.slots[index].as_mut() {
            stack.count = stack.count.saturating_sub(amount);
            if stack.count == 0 {
                self.slots[index] = None;
            }
        }
    }

    /// Apply mining/movement durability loss to the selected tool. Returns true
    /// if the tool broke.
    pub fn damage_selected(&mut self, registry: &Registry, amount: u16) -> bool {
        let index = self.selected_slot();
        let Some(stack) = self.slots[index].as_mut() else { return false; };
        let item = match registry.item(stack.item_id) {
            Some(item) if item.damageable && item.max_damage > 0 => item,
            _ => return false,
        };
        if amount == 0 {
            return false;
        }
        // Unbreaking: chance to ignore durability loss is level/(level+1).
        let unbreaking = crate::enchant::enchantment_level(stack, registry, "unbreaking");
        if unbreaking > 0 {
            static UNBREAKING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let seq = UNBREAKING_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mixed = seq.wrapping_mul(6364136223846793005)
                .wrapping_add(stack.meta as u64 + stack.item_id as u64)
                ^ (seq >> 17);
            if mixed % (unbreaking as u64 + 1) != 0 {
                return false;
            }
        }
        // In 1.12.2 ItemStack metadata stores accumulated damage for damageable
        // items; breaking occurs when damage exceeds max damage.
        let current = stack.meta as u32;
        let next = current.saturating_add(amount as u32);
        if next >= item.max_damage as u32 {
            self.slots[index] = None;
            true
        } else {
            stack.meta = next as u16;
            false
        }
    }

    pub fn armor_points(&self, registry: &Registry) -> i32 {
        self.armor
            .iter()
            .flatten()
            .filter_map(|stack| registry.item(stack.item_id).and_then(|item| item.armor.as_ref()))
            .map(|armor| armor.damage_reduction)
            .sum()
    }

    pub fn armor_toughness(&self, registry: &Registry) -> f32 {
        self.armor
            .iter()
            .flatten()
            .filter_map(|stack| registry.item(stack.item_id).and_then(|item| item.armor.as_ref()))
            .map(|armor| armor.toughness)
            .sum()
    }

    pub fn equip_armor(&mut self, stack: ItemStack, registry: &Registry) -> Option<ItemStack> {
        let slot = registry
            .item(stack.item_id)
            .and_then(|item| item.armor.as_ref())
            .and_then(|armor| match armor.slot.as_str() {
                "HEAD" => Some(3),
                "CHEST" => Some(2),
                "LEGS" => Some(1),
                "FEET" => Some(0),
                _ => None,
            })?;
        let old = self.armor[slot].take();
        self.armor[slot] = Some(stack);
        old
    }

    /// Vanilla `InventoryPlayer.storeItemStack`: first matching existing stack
    /// (hotbar only) then first empty hotbar slot.
    pub fn store_item_stack(&mut self, stack: ItemStack) {
        if stack.is_empty() {
            return;
        }
        if let Some(index) = (0..Self::HOTBAR).find(|&index| {
            self.slots[index].as_ref().is_some_and(|existing| existing.same_type(&stack))
        }) {
            let slot = self.slots[index].as_mut().unwrap();
            slot.count = slot.count.saturating_add(stack.count);
            return;
        }
        if let Some(index) = (0..Self::HOTBAR).find(|&index| self.slots[index].is_none()) {
            self.slots[index] = Some(stack);
            self.selected = index;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
            && self.armor.iter().all(Option::is_none)
            && self.offhand.is_none()
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        for slot in &mut self.armor {
            *slot = None;
        }
        self.offhand = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacking_merges_and_respects_max_size() {
        // Minimal registry is only needed for max stack lookup; pass a registry
        // built from synthetic JSON via the public loader tests below.
        // Here use the export when available.
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let stone = registry.item_id("stone").unwrap();
        let mut inv = Inventory::new();
        let leftover = inv.add_item(ItemStack::new(stone, 64, 0), &registry);
        assert!(leftover.is_none());
        let leftover = inv.add_item(ItemStack::new(stone, 10, 0), &registry);
        assert!(leftover.is_none());
        let total: u32 = inv.slots.iter().flatten().map(|stack| stack.count as u32).sum();
        assert_eq!(total, 74);
        let pick = registry.item_id("diamond_pickaxe").unwrap();
        let leftover = inv.add_item(ItemStack::new(pick, 1, 0), &registry);
        assert!(leftover.is_none());
        assert_eq!(inv.slots.iter().flatten().filter(|stack| stack.item_id == pick).count(), 1);
    }

    #[test]
    fn add_item_fills_hotbar_slots_first_like_vanilla() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let registry = Registry::load_from_dir(std::path::Path::new(&root)).unwrap();
        let stone = registry.item_id("stone").unwrap();
        let dirt = registry.item_id("dirt").unwrap();
        let cobble = registry.item_id("cobblestone").unwrap();
        let mut inv = Inventory::new();
        assert!(inv.add_item(ItemStack::new(stone, 64, 0), &registry).is_none());
        assert_eq!(inv.slots[0].as_ref().map(|s| (s.item_id, s.count)), Some((stone, 64)));
        assert!(inv.add_item(ItemStack::new(dirt, 64, 0), &registry).is_none());
        assert_eq!(inv.slots[1].as_ref().map(|s| (s.item_id, s.count)), Some((dirt, 64)));
        // Full stone stack cannot merge: a new slot is used.
        assert!(inv.add_item(ItemStack::new(stone, 10, 0), &registry).is_none());
        assert_eq!(inv.slots[2].as_ref().map(|s| (s.item_id, s.count)), Some((stone, 10)));
        // Adding more merges into the partial stone stack before empty slots.
        assert!(inv.add_item(ItemStack::new(stone, 5, 0), &registry).is_none());
        assert_eq!(inv.slots[2].as_ref().map(|s| s.count), Some(15));
        assert_eq!(inv.slots[3], None);
        // Splitting across two partial slots: make slot 0 have 60, slot 2 10.
        inv.slots[0].as_mut().unwrap().count = 60;
        assert!(inv.add_item(ItemStack::new(stone, 64, 0), &registry).is_none());
        // 4 fill slot0 (64), 49 fill slot2 (64), remaining 11 goes to slot3.
        assert_eq!(inv.slots[0].as_ref().map(|s| s.count), Some(64));
        assert_eq!(inv.slots[2].as_ref().map(|s| s.count), Some(64));
        assert_eq!(inv.slots[3].as_ref().map(|s| (s.item_id, s.count)), Some((stone, 11)));
        // Full inventory returns the leftover count.
        let mut full = Inventory::new();
        for i in 0..36 {
            full.slots[i] = Some(ItemStack::new(cobble + 10 + i as u16, 1, 0));
        }
        let leftover = full.add_item(ItemStack::new(stone, 7, 0), &registry);
        assert_eq!(leftover.map(|s| s.count), Some(7));
    }
}
