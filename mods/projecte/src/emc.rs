//! The EMC value table: what an item is worth.
//!
//! Read from the mod's own data files, the same ones upstream ProjectE ships
//! (`pe_custom_conversions/*.json`), in two forms:
//!
//! - an explicit value for one item (`{"type": "projecte:item", "id": "…", "emc_value": 256}`);
//! - an explicit value for every item in a tag (`{"type": "projecte:item", "tag": "c:ingots/iron",
//!   "emc_value": 256}`), kept as a tag rule and answered at lookup time, because the engine
//!   cannot enumerate a tag's members from a mod (that is issue #12's sibling, the reverse lookup).
//!
//! A `"free"` value is a value of nothing: the entry is kept but answers 0, as upstream's
//! `FREE` does for water and lava.
//!
//! Conversion groups (`groups.*.conversions`) derive a value from ingredients. This slice reads
//! their shape but does not solve them: a conversion's output is worth the sum of its ingredients,
//! which needs every ingredient's value already known, and the shipped files state those
//! explicitly anyway. Solving is M9's balance work, not the loader's.
//!
//! Loading runs on the first server tick and once per world open: the files belong to the world's
//! data packs, so a client cannot read them and a client's copy arrives through the attachment
//! sync instead.

use mod_api::{ClientHost, Host, PackType, ServerHost};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// The highest EMC an item may be worth. Upstream keeps a `BigInteger` and never overflows; a
/// `u64` at one quadrillion is far past any recipe, and saturating keeps the arithmetic total.
pub const MAX_EMC: u64 = 1_000_000_000_000_000;

/// The value table. `ids` answers a named item; `tags` answers by membership and is only consulted
/// when no id rule matched.
#[derive(Clone, Debug, Default)]
pub struct EmcTable {
    ids: HashMap<String, u64>,
    tags: Vec<(String, u64)>,
}

impl EmcTable {
    /// What `item` is worth, or `None` when the table does not price it. A tag rule is answered
    /// through `host`, which knows this side's merged tags: on a client, the set its server sent.
    pub fn value_of(&self, host: &dyn Host, item: &str) -> Option<u64> {
        if let Some(value) = self.ids.get(item) {
            return Some(*value).filter(|value| *value > 0);
        }
        self.value_by_tag(host, item).filter(|value| *value > 0)
    }

    /// The highest tag rule that names `item`, as upstream's most specific value does.
    fn value_by_tag(&self, host: &dyn Host, item: &str) -> Option<u64> {
        if self.tags.is_empty() {
            return None;
        }
        let entry = host.registry_entry("minecraft:item", item)?;
        let mut best: Option<(usize, u64)> = None;
        for (tag, value) in &self.tags {
            if host.registry_entry_in_tag(&entry, tag) == Some(true) {
                // A longer tag path is the more specific one (`c:ingots/iron` over `c:ingots`).
                let depth = tag.matches('/').count();
                if best.is_none_or(|(seen, _)| depth > seen) {
                    best = Some((depth, *value));
                }
            }
        }
        best.map(|(_, value)| value)
    }

    /// How many items and tags the table priced: what the log line and the tests read.
    pub fn len(&self) -> (usize, usize) {
        (self.ids.len(), self.tags.len())
    }

    /// Whether nothing is priced, which only the built-in fallback is not.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.tags.is_empty()
    }
}

/// Values the mod ships before any data pack is read, so a world without the files still prices
/// the basics. Upstream's own numbers for these items.
const BUILTIN: &[(&str, u64)] = &[
    ("minecraft:cobblestone", 1),
    ("minecraft:flint", 4),
    ("minecraft:coal", 32),
    ("minecraft:iron_ingot", 256),
    ("minecraft:gold_ingot", 2048),
    ("minecraft:diamond", 8192),
    ("minecraft:emerald", 16384),
    ("minecraft:netherite_ingot", 139264),
    ("minecraft:redstone", 64),
    ("minecraft:lapis_lazuli", 192),
    ("minecraft:quartz", 128),
];

/// The files the table reads, in the order later ones override earlier ones.
const FILES: &[&str] = &[
    "projecte:pe_custom_conversions/defaults.json",
    "projecte:pe_custom_conversions/metals.json",
];

/// Whether `load` has run this process: the first server tick asks once, and a second world open
/// in the same process re-reads only if the files changed.
fn loaded_flag() -> &'static std::sync::OnceLock<bool> {
    static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    &LOADED
}

/// Whether `load` has run this process.
pub fn loaded() -> bool {
    loaded_flag().get().copied().unwrap_or(false)
}

/// The table in force. Loaded once per process, then read by both sides' lookups.
fn table_slot() -> &'static RwLock<EmcTable> {
    static TABLE: OnceLock<RwLock<EmcTable>> = OnceLock::new();
    TABLE.get_or_init(|| RwLock::new(builtin()))
}

/// The table in force, as a lock. Named apart from the local tables the loaders build.

/// The built-in table, as a table.
fn builtin() -> EmcTable {
    EmcTable {
        ids: BUILTIN.iter().map(|(id, value)| ((*id).to_owned(), *value)).collect(),
        tags: Vec::new(),
    }
}

/// Read the value files and replace the table. Called once per world open on the server; a file
/// that is missing or malformed leaves what the files before it and the built-in table gave.
pub fn load(host: &mut dyn ServerHost) {
    if let Some(table) = load_from(host, PackType::ServerData, FILES) {
        let (items, tags) = table.len();
        log::info!("projecte: priced {items} items and {tags} tags");
        if let Ok(mut slot) = table_slot().write() {
            *slot = table;
        }
    }
    let _ = loaded_flag().set(true);
}

fn client_table_slot() -> &'static RwLock<EmcTable> {
    static TABLE: OnceLock<RwLock<EmcTable>> = OnceLock::new();
    TABLE.get_or_init(|| RwLock::new(builtin()))
}

fn client_loaded_flag() -> &'static OnceLock<bool> {
    static LOADED: OnceLock<bool> = OnceLock::new();
    &LOADED
}

/// A remote client cannot read the server's data stack. The same values are
/// shipped as mod assets, so tooltips still show the full table; a server's
/// custom `pe_custom_conversions` override still wins on the server side.
pub fn load_client(host: &dyn ClientHost) {
    if client_loaded_flag().set(true).is_err() {
        return;
    }
    let paths: Vec<String> = FILES
        .iter()
        .map(|path| path.replace("pe_custom_conversions/", "emc/"))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    if let Some(table) = load_from(host, PackType::ClientResources, &paths)
        && let Ok(mut slot) = client_table_slot().write()
    {
        *slot = table;
    }
}

fn load_from(
    host: &dyn Host,
    pack: PackType,
    paths: &[&str],
) -> Option<EmcTable> {
    let mut table = builtin();
    let mut read_any = false;
    for path in paths {
        let Some(bytes) = read(host, pack, path) else {
            continue;
        };
        read_any = true;
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(json) => merge(&mut table, &json),
            Err(error) => log::warn!("projecte: {path} is not JSON: {error}"),
        }
    }
    read_any.then_some(table)
}

/// `path`'s bytes from `pack`.
fn read(host: &dyn Host, pack: PackType, path: &str) -> Option<Vec<u8>> {
    let identifier = mod_api::Identifier::parse(path).ok()?;
    host.resource(pack, &identifier)
}

/// Fold one value file into `table`. `values.before` and `values.after` are read in that order;
/// upstream applies `after` once the conversions ran, which this slice has no reason to separate.
fn merge(table: &mut EmcTable, json: &Value) {
    for phase in ["before", "after"] {
        let Some(entries) = json.pointer(&format!("/values/{phase}")).and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            merge_entry(table, entry);
        }
    }
}

/// One `values` entry: an item id or a tag, with a numeric value or `"free"`.
fn merge_entry(table: &mut EmcTable, entry: &Value) {
    let Some(value) = entry.get("emc_value") else {
        return;
    };
    // `"free"` is a real statement: what it names costs nothing, which is 0. An entry with any
    // other non-numeric value is not one this loader understands, and is skipped rather than
    // guessed at.
    let value = match value {
        Value::Number(number) => match number.as_u64() {
            Some(value) => value.min(MAX_EMC),
            None => return,
        },
        Value::String(text) if text == "free" => 0,
        _ => return,
    };
    // Fluids and fake entries are not item keys: upstream's `projecte:fluid` names a fluid tag and
    // `projecte:fake` names a conversion stand-in. Neither is priced here.
    if entry.get("type").and_then(Value::as_str) != Some("projecte:item") {
        return;
    }
    if let Some(id) = entry.get("id").and_then(Value::as_str) {
        table.ids.insert(id.to_owned(), value);
    } else if let Some(tag) = entry.get("tag").and_then(Value::as_str) {
        table.tags.push((tag.to_owned(), value));
    }
}

/// What `item` is worth on this side, or `None` when nothing prices it.
pub fn value_of(host: &dyn Host, item: &str) -> Option<u64> {
    let table = table_slot().read().ok()?;
    table.value_of(host, item)
}

/// What a client's tooltip shows: its own shipped table once loaded, else the
/// built-in table. A singleplayer client shares the server process, where the
/// server table is already authoritative.
pub fn client_value_of(host: &dyn Host, item: &str) -> Option<u64> {
    if !client_loaded_flag().get().copied().unwrap_or(false) {
        return value_of(host, item);
    }
    client_table_slot()
        .read()
        .ok()?
        .value_of(host, item)
}

/// Replace the table from a JSON document without a server host: the tests' entry point, and what
/// a future client sync will call with the document the server sent.
#[allow(dead_code)]
pub fn install_from_json(json: &Value) {
    let mut table = builtin();
    merge(&mut table, json);
    if let Ok(mut slot) = table_slot().write() {
        *slot = table;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_from(json: &str) -> EmcTable {
        let mut table = EmcTable::default();
        merge(&mut table, &serde_json::from_str(json).unwrap());
        table
    }

    #[test]
    fn explicit_values_read_before_and_after() {
        let table = table_from(
            r#"{"values": {
                "before": [{"type": "projecte:item", "id": "minecraft:iron_ingot", "emc_value": 256}],
                "after": [{"type": "projecte:item", "id": "minecraft:iron_ingot", "emc_value": 257}]
            }}"#,
        );
        assert_eq!(table.ids.get("minecraft:iron_ingot"), Some(&257));
    }

    #[test]
    fn free_is_zero_and_other_kinds_are_skipped() {
        let table = table_from(
            r#"{"values": {"before": [
                {"type": "projecte:item", "tag": "minecraft:water", "emc_value": "free"},
                {"type": "projecte:fluid", "tag": "minecraft:water", "emc_value": 5},
                {"type": "projecte:fake", "description": "single_emc", "emc_value": 1},
                {"type": "projecte:item", "id": "minecraft:dirt", "emc_value": -4}
            ]}}"#,
        );
        assert_eq!(table.tags, vec![("minecraft:water".to_owned(), 0)]);
        assert!(table.ids.is_empty(), "fluid, fake and a negative value price nothing");
    }

    #[test]
    fn tag_rules_are_kept_for_lookup_not_expanded() {
        let table = table_from(
            r#"{"values": {"before": [
                {"type": "projecte:item", "tag": "c:ingots", "emc_value": 128},
                {"type": "projecte:item", "tag": "c:ingots/iron", "emc_value": 256}
            ]}}"#,
        );
        assert_eq!(table.len(), (0, 2));
    }

    #[test]
    fn a_value_above_the_ceiling_saturates() {
        let table = table_from(
            r#"{"values": {"before": [
                {"type": "projecte:item", "id": "minecraft:diamond", "emc_value": 18446744073709551615}
            ]}}"#,
        );
        assert_eq!(table.ids.get("minecraft:diamond"), Some(&MAX_EMC));
    }
}
