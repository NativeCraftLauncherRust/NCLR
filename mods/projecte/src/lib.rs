//! ProjectE for Horizon: transmutation.
//!
//! Slice 1: the EMC value table (`emc`) and the tooltip line every later piece
//! reads. Values come from the mod's own data files, the ones upstream ProjectE
//! ships (`data/projecte/pe_custom_conversions/*.json`, read through
//! `Host::resource`), with a small built-in fallback so a world without them
//! still prices the basics.
//!
//! Slice 2 (this file's `knowledge` module): the player's EMC and learned set
//! as a player attachment, kept across death and relog and synced to clients.
//!
//! Slice 3 and on: the transmutation table's 27-slot menu and screen, the
//! philosopher's stone, the machines, and the world transmutation recipes. The
//! order and the reason for it are in the port plan, not here.

mod knowledge;
mod table;
mod world_transmute;

pub use knowledge::{add_emc, knowledge, knowledge_of, learn, set_knowledge, Knowledge, KNOWLEDGE};
pub use table::{TransmutationBlock, TransmutationMenu};

use mod_api::{
    ClientHost, Hooks, ItemTooltipEvent, ModContainer, Registrar, RegistrationContext, ServerHost,
    ServerTickEvent, ServerTickPhase, Text,
};
mod emc;

/// The tooltip line for a value, coloured as ProjectE colours it.
pub fn emc_line(value: u64) -> String {
    format!("EMC: {value}")
}

pub use emc::{client_value_of, value_of, EmcTable, MAX_EMC};

/// The mod's hooks.
#[derive(Default)]
pub struct ProjectE;

#[mod_api::horizon_mod]
impl Hooks for ProjectE {
    /// The transmutation table's 27 slots, wired to the menu type its data file declares.
    ///
    /// Upstream's `TransmutationContainer` numbers them the same way: 0-7 the input ring, 8 the
    /// pattern lock, 9 the fuel slot, 10 the forget slot, 11-26 the 16-strong output ring. Only the
    /// outputs are take-only here (`results` in the menu declaration); what each of the others
    /// accepts is `menu_slot_rules`' job, and lands with the screen.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let table = r.block_key("projecte:transmutation_table");
        // Every face reaches every slot, so a hopper beside the table can both push and pull; what
        // it may push into and take from is `inputs`/`outputs`: the input ring, the fuel slot and
        // the forget slot take items, the 16 outputs give them. The pattern lock and the outputs
        // are never written by a hopper.
        let all: Vec<usize> = (0..27).collect();
        r.menu_part(table::MENU, TransmutationMenu);
        r.block_part(table, TransmutationBlock);
        r.block_part_tag("projecte:world_transmutable", world_transmute::WorldTransmute);
        r.block_container(
            &table,
            ModContainer {
                slots: 27,
                faces: [
                    all.clone(),
                    all.clone(),
                    all.clone(),
                    all.clone(),
                    all.clone(),
                    all,
                ],
                inputs: vec![0, 1, 2, 3, 4, 5, 6, 7, 9, 10],
                outputs: (11..27).collect(),
                menu: Some("projecte:transmutation".to_owned()),
            },
        );
    }

    /// An item's value under its name, as the transmutation table shows it.
    /// Client-side, so it reads the built-in table: a client's full table
    /// arrives with the attachment sync in slice 2.
    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        emc::load_client(host);
        let item = event.stack.item().id(host);
        let Some(value) = client_value_of(host, &item) else {
            return;
        };
        event
            .lines
            .push((Text::literal(emc_line(value)), u32::MAX));
    }

    /// Read the value files on the first server tick of the process: they are the world's data
    /// files, so only a server can read them, and a client's copy arrives another way.
    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) || emc::loaded() {
            return;
        }
        emc::load(host);
        world_transmute::load(host);
    }
}
