//! The philosopher's stone's world transmutation, from upstream's
//! `pe_world_transmutations/*.json`. Only string ids are used: a block state
//! with properties is matched by its block id, and the result is the default
//! state of the mapped block. That is a deliberate 6-patch-compatible
//! degradation of upstream's property-exact states.

use mod_api::{
    BlockPart, BlockUpdateFlags, InteractionResult, PackType, ServerHost, UseItemOnEvent,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

static MAP: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
static LOADED: OnceLock<()> = OnceLock::new();

fn map() -> &'static RwLock<HashMap<String, String>> {
    MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Load the four shipped world-transmutation files once, on the first server tick.
pub fn load(host: &mut dyn ServerHost) {
    if LOADED.set(()).is_err() {
        return;
    }
    let mut entries = map().write().expect("world transmutation lock poisoned");
    for path in [
        "projecte:pe_world_transmutations/defaults.json",
        "projecte:pe_world_transmutations/colors.json",
        "projecte:pe_world_transmutations/oxidization.json",
        "projecte:pe_world_transmutations/wood.json",
    ] {
        let identifier = match mod_api::Identifier::parse(path) {
            Ok(id) => id,
            Err(error) => {
                log::warn!("projecte: bad world transmutation path {path}: {error}");
                continue;
            }
        };
        let Some(bytes) = host.resource(PackType::ServerData, &identifier) else {
            continue;
        };
        let json: Value = match serde_json::from_slice(&bytes) {
            Ok(json) => json,
            Err(error) => {
                log::warn!("projecte: {path} is not JSON: {error}");
                continue;
            }
        };
        let Some(list) = json.get("transmutations").and_then(Value::as_array) else {
            continue;
        };
        for row in list {
            let (Some(origin), Some(result)) = (
                id_of(row.get("origin")),
                id_of(row.get("result")),
            ) else {
                continue;
            };
            entries.insert(origin, result);
        }
    }
    log::info!("projecte: loaded {} world transmutations", entries.len());
}

/// A string id, or an object with a `Name` (upstream's property-bearing form).
fn id_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(id) => Some(id.clone()),
        Value::Object(object) => object.get("Name")?.as_str().map(str::to_owned),
        _ => None,
    }
}

fn result_for(origin: &str) -> Option<String> {
    map().read().ok()?.get(origin).cloned()
}

/// The block part that answers right-clicks with a ProjectE hand item.
pub struct WorldTransmute;

#[mod_api::horizon_part]
impl BlockPart for WorldTransmute {
    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let stack = event.click.stack?;
        let held = stack.item().id(host);
        if !matches!(
            held.as_str(),
            "projecte:philosophers_stone" | "projecte:transmutation_tablet"
        ) {
            return None;
        }
        let full = host.block_state_string(event.state)?;
        let origin = full.split('[').next()?;
        let result = result_for(origin)?;
        let state = host.block_state_id(&result)?;
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        level
            .set_block(host, event.click.pos, state, BlockUpdateFlags::NEIGHBORS)
            .ok()?;
        Some(InteractionResult::SuccessServer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_of_accepts_both_upstream_shapes() {
        let plain = Value::String("minecraft:stone".into());
        assert_eq!(id_of(Some(&plain)).as_deref(), Some("minecraft:stone"));
        let object: Value = serde_json::from_str(
            r#"{"Name":"minecraft:water","Properties":{"level":"0"}}"#,
        )
        .unwrap();
        assert_eq!(id_of(Some(&object)).as_deref(), Some("minecraft:water"));
        assert_eq!(id_of(None), None);
    }
}
