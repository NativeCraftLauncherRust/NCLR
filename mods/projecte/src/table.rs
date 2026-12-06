//! The transmutation table's behaviour, on the 6-patch SDK.
//!
//! Slot numbers are upstream `TransmutationContainer`'s: 0-7 the input ring,
//! 8 the pattern lock, 9 the fuel slot, 10 the forget slot, 11-26 the 16-slot
//! output ring.
//!
//! The global `menu_clicked` hook cannot safely drive a block menu: it is only
//! fired for menus a mod opened with `open_menu`, and it carries no menu type.
//! The table is instead driven by `contents_changed`, a block-part hook with a
//! mutable server host and the backing block entity's position. A player's
//! click writes an item slot; the notice sees the write, applies the ProjectE
//! rule, and writes the resulting slots back. A re-entrancy guard keeps our own
//! writes from being interpreted as another player action.
//!
//! This is a deliberate 6-patch-compatible degradation: the vanilla container
//! screen shows the 27 slots and the player takes output stacks normally; the
//! search field, paged GUI and EMC bar of upstream's custom screen are not
//! drawn. Page state still lives in data slot 0, so a later client screen can
//! take over without changing the server contract.

use crate::{emc, knowledge};
use mod_api::{
    BlockEntityRef, BlockPart, ContentsChangedEvent, Host, HostTransaction, MenuPart,
    MenuSlotRulesEvent, PlayerRef, ServerHost,
};
use std::cell::Cell;

/// The menu type the table's container opens.
pub const MENU: &str = "projecte:transmutation";

/// The table's menu, attached to `projecte:transmutation`.
pub struct TransmutationMenu;

/// The table's backing-block state machine, attached to the table block.
pub struct TransmutationBlock;

/// Slots 0-8, 9 and 10 as upstream names them.
const INPUTS: std::ops::RangeInclusive<usize> = 0..=7;
const LOCK: usize = 8;
const FUEL: usize = 9;
const FORGET: usize = 10;
const OUTPUTS: std::ops::RangeInclusive<usize> = 11..=26;
const OUTPUT_COUNT: usize = 16;
const PAGE_DATA_SLOT: u32 = 0;

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Clears the re-entrancy guard even if a hook panics.
struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.with(|busy| busy.set(false));
    }
}

#[mod_api::horizon_mod]
impl MenuPart for TransmutationMenu {
    /// What each slot takes. A query on both sides; never writes.
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.menu != MENU {
            return;
        }
        let slot = event.slot;
        if OUTPUTS.contains(&slot) {
            // Belt and braces beside `results`: no placing into the outputs.
            event.may_place = false;
            return;
        }
        if !(INPUTS.contains(&slot) || slot == LOCK || slot == FUEL || slot == FORGET) {
            // The player's own slots are not ours to rule.
            return;
        }
        let item = event.stack.item().id(host);
        event.may_place = emc::value_of(host, &item).is_some();
    }
}

/// The id of a stack in this side's registry.
fn item_id(host: &dyn Host, stack: &mod_api::ItemStack) -> String {
    stack.item().id(host)
}

/// Build a one-item stack from an id. Ids in the knowledge set were read from
/// the registry, so the SNBT form is both valid and cheapest here.
fn stack_of(host: &dyn Host, id: &str) -> Option<mod_api::ItemStack> {
    host.item_from_snbt(&format!("{{id:{id:?},count:1}}"))
}

fn page_of(entity: BlockEntityRef, host: &dyn Host) -> usize {
    entity
        .data_slots(host)
        .and_then(|slots| slots.get(PAGE_DATA_SLOT as usize).copied())
        .unwrap_or(0)
        .max(0) as usize
}

/// The 16 learned ids shown on the current page, in stable sorted order.
fn page_items(host: &mut dyn Host, player: PlayerRef, page: usize) -> Vec<String> {
    let start = page.saturating_mul(OUTPUT_COUNT);
    knowledge::knowledge_of(host, player.uuid())
        .map(|known| {
            known
                .learned
                .into_iter()
                .skip(start)
                .take(OUTPUT_COUNT)
                .collect()
        })
        .unwrap_or_default()
}

#[mod_api::horizon_part]
impl BlockPart for TransmutationBlock {
    /// Apply the table's rules after the backing container changed.
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        if BUSY.with(|busy| busy.replace(true)) {
            return;
        }
        let _guard = BusyGuard;
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let Some(entity) = host.block_entity(event.level, pos) else {
            return;
        };
        let Some(player) = entity
            .viewers(host)
            .and_then(|viewers| viewers.into_iter().next())
        else {
            return;
        };

        let _ = host.transaction(|host, tx| {
            let mut clear = Vec::new();
            let mut take = Vec::new();

            // Input ring: learn the item and bank its EMC, as upstream's
            // SlotInput does when a stack is dropped in.
            for slot in INPUTS {
                if let Ok(Some(stack)) = entity.item_slot(host, slot as u32) {
                    let id = item_id(host, &stack);
                    if let Some(value) = emc::value_of(host, &id) {
                        let _ = knowledge::learn(host, player.uuid(), &id);
                        let _ = knowledge::add_emc(host, player.uuid(), value);
                        clear.push(slot as u32);
                    }
                }
            }
            // Fuel: bank the EMC without learning, as upstream's SlotConsume.
            if let Ok(Some(stack)) = entity.item_slot(host, FUEL as u32) {
                let id = item_id(host, &stack);
                if let Some(value) = emc::value_of(host, &id) {
                    let _ = knowledge::add_emc(host, player.uuid(), value);
                    clear.push(FUEL as u32);
                }
            }
            // Forget: remove the item from knowledge without refunding EMC.
            if let Ok(Some(stack)) = entity.item_slot(host, FORGET as u32) {
                let id = item_id(host, &stack);
                let _ = knowledge::unlearn(host, player.uuid(), &id);
                clear.push(FORGET as u32);
            }

            // Output ring: a slot that was emptied means the player took the
            // learned item. Charge its EMC; if the balance is short, put it back.
            let page = page_of(entity, host);
            let items = page_items(host, player, page);
            for (at, id) in items.iter().enumerate() {
                let slot = *OUTPUTS.start() + at;
                if entity.item_slot(host, slot as u32).ok().flatten().is_some() {
                    continue;
                }
                let cost = emc::value_of(host, id).unwrap_or(0);
                let mut value = knowledge::knowledge(host, player.uuid());
                if value.spend(cost) {
                    let _ = knowledge::set_knowledge(host, player.uuid(), value);
                    take.push((slot as u32, id.clone()));
                } else if let Some(stack) = stack_of(host, id) {
                    let _ = entity.set_item_slot(host, tx, slot as u32, Some(stack));
                }
            }

            // Rebuild the ring from the (possibly updated) knowledge set.
            if !clear.is_empty() || !take.is_empty() {
                let fresh = page_items(host, player, page);
                for (at, slot) in OUTPUTS.clone().enumerate() {
                    let stack = fresh.get(at).and_then(|id| stack_of(host, id));
                    let _ = entity.set_item_slot(host, tx, slot as u32, stack);
                }
            }
            for slot in clear {
                let _ = entity.set_item_slot(host, tx, slot, None);
            }
            let _ = entity.set_data_slot(host, PAGE_DATA_SLOT, page as i32);
            Ok::<(), ()>(())
        });
        let _ = entity.set_changed(host);
    }
}
