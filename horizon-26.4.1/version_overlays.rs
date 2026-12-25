use std::{collections::BTreeMap, sync::OnceLock};
pub type Bundles = BTreeMap<String, BTreeMap<String, String>>;
static ACTIVE: OnceLock<Bundles> = OnceLock::new();
pub fn install(data: Bundles) -> Result<(), String> {
    ACTIVE
        .set(data)
        .map_err(|_| "world generation profile already active".to_string())
}
pub(super) fn apply(name: &str, bundle: &mut BTreeMap<String, String>) {
    if let Some(entries) = ACTIVE.get().and_then(|b| b.get(name)) {
        for (key, value) in entries {
            if bundle.contains_key(key) || (name != "biomes" && key.starts_with("nclr_runtime:")) {
                bundle.insert(key.clone(), value.clone());
            }
        }
    }
}
