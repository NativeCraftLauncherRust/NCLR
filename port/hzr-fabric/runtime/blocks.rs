//! Store only bounded NBT snapshots of registered block entities. Decode
//! into the guest heap when a menu actually references a position.
use super::Session;
use horizon_core::nbt::{self, Tag};
use horizon_protocol::packets::play::{self, Serverbound};
use hzr_java_runtime::{Result, Value, Vm};
use std::collections::VecDeque;

const LIMITS: nbt::Limits = nbt::Limits {
    max_depth: 20,
    max_nodes: 4096,
    max_bytes: 64 * 1024,
};
const CAPACITY: usize = 64;
type Pos = [i32; 3];

/// One decision per attempted block use. Only the normal path may fall
/// through to Item.use or a second hand after the block passes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceUse {
    Normal,
    MainHandOnly,
    SupplyFromOffhand,
    Pending,
}

const SUPPLY_TIMEOUT_TICKS: u64 = 20;

impl SurfaceUse {
    /// Preflight the entire transaction, including any carried-slot change.
    /// The caller queues the returned packets in order, without re-running hooks.
    pub fn checked_packets(
        self,
        carried: Option<i16>,
        hit: play::UseItemOn,
        mut canceled: impl FnMut(&Serverbound) -> bool,
    ) -> Option<Vec<Serverbound>> {
        if hit.hand != 0 || matches!(self, Self::Normal | Self::Pending) {
            return None;
        }
        let swap = || {
            Serverbound::PlayerAction(play::PlayerAction {
                action: 7, // SWAP_ITEM_WITH_OFFHAND in the engine protocol
                pos: [0; 3],
                direction: 0,
                sequence: 0,
            })
        };
        let supply = self == Self::SupplyFromOffhand;
        let mut packets =
            Vec::with_capacity(1 + usize::from(carried.is_some()) + 2 * usize::from(supply));
        if let Some(slot) = carried {
            packets.push(Serverbound::SetCarriedItem(play::SetCarriedItem { slot }));
        }
        if supply {
            packets.push(swap());
        }
        packets.push(Serverbound::UseItemOn(hit));
        if supply {
            packets.push(swap());
        }
        (!packets.iter().any(&mut canceled)).then_some(packets)
    }
}

/// The latest server-confirmed contents of a surface block. An absent value
/// means that the snapshot was incomplete or invalid, so no hand routing is
/// attempted from it.
#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub(super) block: String,
    pub(super) stack: Option<crate::items::ItemStack>,
}

struct Snapshot {
    pos: Pos,
    kind: String,
    block: String,
    data: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Blocks(VecDeque<Snapshot>);

impl Blocks {
    fn update(&mut self, pos: Pos, kind: &str, block: &str, tag: &Tag, registered: bool) {
        // An empty, oversized or unrecognized replacement invalidates the
        // previous value too. Refreshing an existing position moves it last.
        self.forget(pos);
        if !registered || !matches!(tag, Tag::Compound(fields) if !fields.is_empty()) {
            return;
        }
        let Ok(data) = nbt::write_network(tag, LIMITS) else {
            return;
        };
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Snapshot {
            pos,
            kind: kind.to_owned(),
            block: block.to_owned(),
            data,
        });
    }
    fn forget(&mut self, pos: Pos) {
        if let Some(i) = self.0.iter().position(|s| s.pos == pos) {
            self.0.remove(i);
        }
    }
    pub(super) fn read(&self, vm: &mut Vm, pos: Pos) -> Result<Option<(String, String, Value)>> {
        let Some(s) = self.0.iter().find(|s| s.pos == pos) else {
            return Ok(None);
        };
        vm.charge(s.data.len() as u64)?;
        let (tag, _) =
            nbt::read_network(&s.data, LIMITS).map_err(|_| "invalid block entity snapshot")?;
        let mut left = LIMITS.max_nodes;
        let data = super::wire::unpack(vm, &tag, 0, &mut left)?;
        Ok(Some((s.kind.clone(), s.block.clone(), data)))
    }
}

fn slot_number(tag: &Tag) -> Option<i32> {
    match tag.get("Slot") {
        Some(Tag::Byte(value)) => Some(i32::from(*value)),
        Some(Tag::Short(value)) => Some(i32::from(*value)),
        Some(Tag::Int(value)) => Some(*value),
        _ => None,
    }
}

/// Return Some(None) for an explicit empty list and Some(Some(stack)) for
/// one valid slot-zero item. Every other shape is unknown and returns None.
fn decode_surface_slot(tag: &Tag) -> Option<Option<crate::items::ItemStack>> {
    let inventory = tag.get("Inventory").unwrap_or(tag);
    let Some(Tag::List(entries)) = inventory.get("Items") else {
        return None;
    };
    let Some(entry) = entries.first() else {
        return Some(None);
    };
    if entries.len() != 1 || slot_number(entry) != Some(0) {
        return None;
    }
    Some(Some(horizon_items::item_nbt::item_from_nbt(entry)?))
}

impl Session {
    pub fn claims_surface(&self, name: &str) -> bool {
        self.surfaces.contains_key(name)
    }

    fn main_hand_surface(&self, name: &str) -> bool {
        self.surfaces.get(name).is_some_and(|s| s.main_hand_only)
    }

    fn confirmed_empty(&self, pos: Pos, name: &str) -> bool {
        self.surface_slots
            .get(&pos)
            .is_some_and(|slot| slot.block == name && slot.stack.is_none())
    }

    fn is_tool(&self, stack: &crate::items::ItemStack, items: &crate::items::Items) -> bool {
        self.tools.contains(stack.item.as_ref())
            || items
                .get(&stack.item)
                .is_some_and(|info| !info.tool.is_empty() || info.tool_damage_per_block.is_some())
    }

    fn is_food(stack: &crate::items::ItemStack, items: &crate::items::Items) -> bool {
        items
            .get(&stack.item)
            .is_some_and(|info| info.food.is_some() || info.consumable.is_some())
    }

    /// The bytecode proof is independent of inventory NBT. A missing slot
    /// disables automatic exchange, but never makes a second hand safe.
    pub fn surface_use(
        &self,
        pos: Pos,
        name: &str,
        main: Option<&crate::items::ItemStack>,
        off: Option<&crate::items::ItemStack>,
        items: &crate::items::Items,
        may_supply: bool,
    ) -> SurfaceUse {
        if !self.main_hand_surface(name) {
            return SurfaceUse::Normal;
        }
        if self.pending_surface.contains_key(&pos) {
            return SurfaceUse::Pending;
        }
        if may_supply
            && self.confirmed_empty(pos, name)
            && main.is_some_and(|stack| self.is_tool(stack, items))
            && off.is_some_and(|stack| Self::is_food(stack, items))
        {
            SurfaceUse::SupplyFromOffhand
        } else {
            SurfaceUse::MainHandOnly
        }
    }

    /// Called only after the complete swap/use/swap group was queued.
    /// Consume the empty-slot evidence immediately. Timing out must never
    /// convert an old empty snapshot into permission for another swap.
    pub fn begin_surface_bridge(&mut self, pos: Pos, tick: u64) {
        self.surface_slots.remove(&pos);
        self.pending_surface.insert(pos, tick);
    }

    pub fn expire_surface_bridges(&mut self, tick: u64) {
        self.pending_surface.retain(|pos, started| {
            let waiting = tick.wrapping_sub(*started) < SUPPLY_TIMEOUT_TICKS;
            if !waiting {
                log::info!("Fabric surface timeout tick={tick} pos={pos:?} started={started}");
            }
            waiting
        });
    }

    pub fn surface_items(
        &self,
    ) -> impl Iterator<Item = (Pos, &str, f32, &crate::items::ItemStack)> {
        self.surface_slots.iter().filter_map(|(pos, slot)| {
            let stack = slot.stack.as_ref()?;
            Some((
                *pos,
                slot.block.as_str(),
                self.surfaces.get(&slot.block)?.height,
                stack,
            ))
        })
    }

    pub fn update_block_entity(&mut self, pos: Pos, kind: &str, block: &str, tag: &Tag) {
        self.surface_slots.remove(&pos);
        if self.claims_surface(block)
            && kind.split_once(':').map(|x| x.0) == block.split_once(':').map(|x| x.0)
            && nbt::write_network(tag, LIMITS).is_ok()
            && let Some(stack) = decode_surface_slot(tag)
            && (self.surface_slots.len() < 256 || self.surface_slots.contains_key(&pos))
        {
            if let Some(started) = self.pending_surface.remove(&pos) {
                log::info!(
                    "Fabric surface sync pos={pos:?} block={block} started={started} empty={}",
                    stack.is_none()
                );
            }
            self.surface_slots.insert(
                pos,
                Slot {
                    block: block.to_owned(),
                    stack,
                },
            );
        }
        if self.mods.is_empty() {
            return;
        }
        let registered = !kind.starts_with("minecraft:")
            && self
                .mods
                .iter()
                .any(|rt| rt.accepts_block_entity(kind, block));
        self.blocks.update(pos, kind, block, tag, registered);
    }
    pub fn forget_block(&mut self, pos: Pos) {
        self.pending_surface.remove(&pos);
        self.surface_slots.remove(&pos);
        self.blocks.forget(pos);
    }
    pub fn forget_columns(&mut self, in_set: impl Fn((i32, i32)) -> bool) {
        self.pending_surface
            .retain(|p, _| !in_set((p[0] >> 4, p[2] >> 4)));
        self.surface_slots
            .retain(|p, _| !in_set((p[0] >> 4, p[2] >> 4)));
        self.blocks
            .0
            .retain(|s| !in_set((s.pos[0] >> 4, s.pos[2] >> 4)));
    }
    pub fn clear_level(&mut self) {
        self.pending_surface.clear();
        self.surface_slots.clear();
        self.blocks.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_uses_one_synced_stack_without_a_menu_or_guest() {
        let mut s = Session::default();
        s.surfaces.insert(
            "kitchen:tray".into(),
            super::super::Surface {
                height: 0.125,
                main_hand_only: true,
            },
        );
        assert!(s.claims_surface("kitchen:tray") && !s.claims_surface("kitchen:stove"));
        let stack = Tag::compound([
            ("Slot", Tag::Byte(0)),
            ("id", Tag::String("garden:pear".into())),
            ("count", Tag::Int(1)),
        ]);
        let tag = Tag::compound([(
            "Inventory",
            Tag::compound([("Items", Tag::List(vec![stack]))]),
        )]);
        for pos in [[1, 2, 3], [-1, 2, -2]] {
            s.update_block_entity(pos, "kitchen:tray", "kitchen:tray", &tag);
        }
        assert_eq!(s.surface_items().count(), 2);
        assert!(!s.confirmed_empty([1, 2, 3], "kitchen:tray"));
        assert_eq!(
            s.surface_items().next().unwrap().3.item.as_ref(),
            "garden:pear"
        );
        s.forget_columns(|c| c == (-1, -1));
        assert_eq!(s.surface_items().count(), 1);
        s.update_block_entity(
            [1, 2, 3],
            "kitchen:tray",
            "kitchen:tray",
            &Tag::compound([("Items", Tag::List(vec![]))]),
        );
        assert_eq!(s.surface_items().count(), 0);
        assert!(s.confirmed_empty([1, 2, 3], "kitchen:tray"));
        s.update_block_entity([1, 2, 3], "foreign:tray", "kitchen:tray", &tag);
        assert_eq!(s.surface_items().count(), 0);
        s.update_block_entity([1, 2, 3], "kitchen:tray", "kitchen:tray", &tag);
        s.clear_level();
        assert_eq!(s.surface_items().count(), 0);
        assert!(!s.confirmed_empty([1, 2, 3], "kitchen:tray"));
    }

    #[test]
    fn newest_snapshots_replace_and_evict_in_update_order() {
        let mut blocks = Blocks::default();
        let tag = Tag::compound([("State", Tag::Int(2))]);
        for x in 0..CAPACITY as i32 {
            blocks.update([x, 0, 0], "test:kind", "test:first", &tag, true);
        }
        blocks.update([0, 0, 0], "test:kind", "test:second", &tag, true);
        blocks.update([100, 0, 0], "test:kind", "test:last", &tag, true);
        assert_eq!(blocks.0.len(), CAPACITY);
        let mut vm = Vm::new(Default::default(), Default::default());
        assert_eq!(
            blocks.read(&mut vm, [0, 0, 0]).unwrap().unwrap().1,
            "test:second"
        );
        assert!(blocks.read(&mut vm, [1, 0, 0]).unwrap().is_none());
        assert_eq!(
            blocks.read(&mut vm, [100, 0, 0]).unwrap().unwrap().1,
            "test:last"
        );
    }

    #[test]
    fn invalidations_and_chunk_unloads_drop_stale_data() {
        let mut s = Session::default();
        let tag = Tag::compound([("State", Tag::Int(1))]);
        for (bad, registered) in [
            (Tag::Compound(Default::default()), true),
            (Tag::Int(1), true),
            (tag.clone(), false),
            (
                Tag::compound([("big", Tag::IntArray(vec![0; 65536]))]),
                true,
            ),
        ] {
            s.blocks.update([0; 3], "t:k", "t:b", &tag, true);
            s.blocks.update([0; 3], "t:k", "t:b", &bad, registered);
            assert!(s.blocks.0.is_empty());
        }
        for x in [-17, -16, -1, 0] {
            s.blocks.update([x, 2, -17], "t:k", "t:b", &tag, true);
        }
        s.forget_columns(|column| column == (-1, -2));
        assert_eq!(
            s.blocks.0.iter().map(|s| s.pos[0]).collect::<Vec<_>>(),
            [-17, 0]
        );
        s.forget_block([-17, 2, -17]);
        assert_eq!(s.blocks.0.len(), 1);
        s.clear_level();
        assert!(s.blocks.0.is_empty());
    }
}
