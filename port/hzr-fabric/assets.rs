//! Resolve passive JAR assets before building the render graph. These keys are
//! candidates only: the server's configuration decides which ones are items.
use crate::mod_content::ContentMod;
use horizon_mod_package::content::{Block, Content, Item};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Catalog {
    pub namespaces: BTreeSet<String>,
    pub items: BTreeSet<String>,
    /// Local state IDs in Java enumeration order, one list per block.
    pub blocks: BTreeMap<String, Vec<u32>>,
    // Never publish an empty vector as a state mapping. A resource-only
    // block may have no Java ordinal proof and need not exist on this server.
    pub(super) unresolved: BTreeMap<String, String>,
    pub vanilla_states: u32,
    #[serde(default)]
    pub(super) layout: super::layouts::Mapping,
    #[serde(default)]
    pub codecs: BTreeMap<String, String>,
    #[serde(default)]
    pub screens: super::screens::Screens,
    #[serde(default)]
    pub(super) mods: Vec<super::mod_protocol::Metadata>,
}

impl Catalog {
    pub const FILE: &'static str = "nclr-fabric-catalog.json";

    pub(crate) fn has_mods(&self) -> bool {
        !self.mods.is_empty()
    }

    pub(crate) fn local_registry_entries(root: &std::path::Path) -> (Vec<String>, Vec<String>) {
        if !horizon_mod_package::mod_list::java_native_server() {
            return (Vec::new(), Vec::new());
        }
        let Ok(bytes) = std::fs::read(root.join(Self::FILE)) else {
            return (Vec::new(), Vec::new());
        };
        let Ok(catalog) = serde_json::from_slice::<Self>(&bytes) else {
            return (Vec::new(), Vec::new());
        };
        (
            catalog.items.into_iter().collect(),
            catalog.blocks.into_keys().collect(),
        )
    }

    pub(crate) fn owns_block(&self, id: &str) -> bool {
        self.blocks.contains_key(id) || self.unresolved.contains_key(id)
    }

    /// Bind the rows that Plan actually allocated, including default rotations,
    /// other content mods and projected properties. Never allocate a second ID
    /// range in asset order or reorder the render tables to match a server.
    pub(crate) fn bind_states<'a, I>(
        &mut self,
        orders: &super::StateOrders,
        rows: impl IntoIterator<Item = (&'a Block, u32, I)>,
    ) -> Result<(), String>
    where
        I: Iterator<Item = &'a [(String, String)]>,
    {
        let mut end = self.vanilla_states;
        for (block, first, combos) in rows {
            let id = &block.id;
            if !self.owns_block(id) {
                continue;
            }
            let reason = self.unresolved.get_mut(id)
                .filter(|reason| reason.is_empty())
                .ok_or_else(|| format!("重复的 Fabric 方块状态声明 {id}"))?;
            let props = &block.state_properties;
            let count = props.values().try_fold(1u32, |n, p| {
                n.checked_mul(p.values().len() as u32)
            }).filter(|&n| (1..=super::states::MAX_STATES_PER_BLOCK as u32).contains(&n))
              .ok_or_else(|| format!("方块 {id} 状态数量无效"))?;
            end = first.checked_add(count)
                .filter(|&next| first >= end && next <= crate::mod_content::MAX_STATES)
                .ok_or_else(|| format!("方块 {id} 状态范围重叠或越界"))?;
            if let Some(key) = orders.unknown_enum(id, props) {
                *reason = format!("属性 {key} 的枚举顺序未经验证");
                continue;
            }
            let ids = orders.wire_ids_for(id, props, first, combos)
                .filter(|ids| ids.len() == count as usize)
                .ok_or_else(|| format!("方块 {id} 的模型行与 Java 状态声明不一致"))?;
            self.unresolved.remove(id);
            self.blocks.insert(id.clone(), ids);
        }
        self.check_states()?;
        log::info!(
            "Fabric catalog bound: {} blocks, {} local states, {} unresolved, {} vanilla wire states",
            self.blocks.len(), self.blocks.values().map(Vec::len).sum::<usize>(),
            self.unresolved.len(), self.layout.prefix_len()
        );
        if let Some((id, reason)) = self.unresolved.first_key_value() {
            log::warn!("Fabric catalog unresolved: {id} {reason}");
        }
        Ok(())
    }

    pub(super) fn check_states(&self) -> Result<(), String> {
        let mut used = BTreeSet::new();
        for (block, ids) in &self.blocks {
            if ids.is_empty() || ids.len() > super::states::MAX_STATES_PER_BLOCK
                || self.unresolved.contains_key(block)
                || ids.iter().any(|&id| id < self.vanilla_states
                    || id >= crate::mod_content::MAX_STATES || !used.insert(id))
                || ids.iter().max().unwrap() - ids.iter().min().unwrap() != ids.len() as u32 - 1
            {
                return Err(format!("方块 {block} 的本地状态映射无效"));
            }
        }
        if let Some((id, _)) = self.unresolved.iter().find(|(_, reason)| reason.is_empty()) {
            return Err(format!("方块 {id} 未分配模型状态"));
        }
        self.layout.check_blocks(&self.blocks)
    }

    pub(crate) fn cache_valid(root: &std::path::Path, mods: &[ContentMod]) -> bool {
        let jars = || mods.iter().filter(|m| m.content.jar_profile && m.content.jar_assets_only);
        if jars().next().is_none() {
            return true;
        }
        let Ok(bytes) = std::fs::read(root.join(Self::FILE)) else { return false };
        let Ok(catalog) = serde_json::from_slice::<Self>(&bytes) else { return false };
        let mut blocks = jars().flat_map(|m| &m.content.blocks);
        let expected = blocks.clone().count();
        expected == catalog.blocks.len() + catalog.unresolved.len()
            && blocks.all(|b| catalog.owns_block(&b.id))
            && catalog.check_states().is_ok()
    }

    pub(super) fn passive_codecs(mods: &[ContentMod]) -> BTreeMap<String, String> {
        let mut result = BTreeMap::new();
        for m in mods.iter().filter(|m| m.content.jar_profile && m.content.jar_assets_only) {
            let key = format!("assets/{}/nclr/fabric_component_codecs.json", m.id);
            if m.content.files.binary_search(&key).is_ok()
                && let Ok(data) = m.content.file(&key)
                && data.len() <= 512 * 1024
                && let Ok(codecs) = serde_json::from_slice::<BTreeMap<String, String>>(&data)
            {
                for (id, codec) in codecs.into_iter().take(1024) {
                    if id.split_once(':').is_some_and(|(ns, path)| {
                        ns != "minecraft"
                            && m.content.namespaces.iter().any(|s| s == ns)
                            && super::registry::valid_part(path, true)
                    }) {
                        result.insert(id, codec);
                    }
                }
            }
        }
        result
    }

    pub fn new(mods: &[ContentMod], vanilla_states: u32) -> Self {
        let mut c = Self {
            vanilla_states,
            codecs: Self::passive_codecs(mods),
            ..Self::default()
        };
        let mut seen_screens = BTreeSet::new();
        for m in mods.iter().filter(|m| m.content.jar_profile) {
            c.mods.extend(super::mod_protocol::read_import(m));
            if !m.content.jar_assets_only {
                continue;
            }
            if let Some(screens) = super::screens::read(&m.content, &m.id) {
                for (key, screen) in screens {
                    if seen_screens.insert(key.clone()) {
                        c.screens.insert(key, screen);
                    } else {
                        c.screens.remove(&key);
                    }
                }
            }
            c.namespaces.extend(m.content.namespaces.iter().cloned());
            c.items.extend(m.content.items.iter().map(|i| i.id.clone()));
            for b in &m.content.blocks {
                c.unresolved.insert(b.id.clone(), String::new());
                if b.item {
                    c.items.insert(b.id.clone());
                }
            }
        }
        c
    }
}

fn append_registry(
    builtin: &mut horizon_protocol::registry::Builtin,
    registry: &str,
    names: Vec<String>,
) {
    let Some(ids) = builtin.registries.get_mut(registry) else {
        return;
    };
    // Preserve both existing numeric IDs and any aliases in the reverse map.
    for name in names {
        if ids.id(&name).is_none() {
            ids.ids.insert(name.clone(), ids.names.len() as i32);
            ids.names.push(name);
        }
    }
}

pub(crate) fn with_local_registries(
    mut builtin: horizon_protocol::registry::Builtin,
    root: &std::path::Path,
) -> horizon_protocol::registry::Builtin {
    let (items, blocks) = Catalog::local_registry_entries(root);
    append_registry(&mut builtin, "minecraft:item", items);
    append_registry(&mut builtin, "minecraft:block", blocks);
    builtin
}

pub(crate) fn local_items(root: &std::path::Path) -> Vec<String> {
    Catalog::local_registry_entries(root).0
}

fn asset_id(file: &str, folder: &str) -> Option<String> {
    let (namespace, rest) = file.strip_prefix("assets/")?.split_once('/')?;
    let path = rest.strip_prefix(folder)?.strip_suffix(".json")?;
    if matches!(namespace, "minecraft" | "horizon" | "c")
        || !super::registry::valid_part(namespace, false)
        || !super::registry::valid_part(path, true)
    {
        return None;
    }
    Some(format!("{namespace}:{path}"))
}

// Registry sync sends identifiers, not the default components built by
// Item.Properties.humanoidArmor. A slot tag is useful independently of any
// naming convention. A name alone is never enough to equip an item.
const ARMOR: [(&str, &str, &str); 4] = [
    ("minecraft:head_armor", "head", "helmet"),
    ("minecraft:chest_armor", "chest", "chestplate"),
    ("minecraft:leg_armor", "legs", "leggings"),
    ("minecraft:foot_armor", "feet", "boots"),
];

fn armor<'a>(
    id: &'a str,
    tagged: impl Fn(&str) -> bool,
    has_layer: impl Fn(&str, &str) -> bool,
) -> Option<(&'static str, Option<&'a str>)> {
    let mut tags = ARMOR.iter().filter(|(tag, _, _)| tagged(tag));
    let tagged = tags.next();
    if tags.next().is_some() {
        return None; // Conflicting slot declarations.
    }
    let (family, piece) = id.rsplit_once(['_', '/']).unwrap_or((id, ""));
    let &(_, slot, _) = tagged.or_else(|| ARMOR.iter().find(|(_, _, part)| *part == piece))?;
    let kind = if slot == "legs" {
        "humanoid_leggings"
    } else {
        "humanoid"
    };
    let asset = [id, family]
        .into_iter()
        .find(|candidate| has_layer(candidate, kind));
    (tagged.is_some() || asset.is_some()).then_some((slot, asset))
}

/// Resolve nested and data-pack tags after raw IDs have been remapped. Only
/// the session's additional items are eligible. Leave the shared prototypes,
/// attributes, stack patches and server's own durability calculations alone.
pub fn apply_armor_tags<'a>(
    table: &mut crate::items::Items,
    ids: impl Iterator<Item = &'a String>,
    has_layer: impl Fn(&str, &str) -> bool,
) {
    for id in ids {
        let tagged = |key: &str| table.item_tags.get(key).is_some_and(|set| set.contains(id));
        let Some((slot, asset)) = armor(id, tagged, &has_layer) else {
            continue;
        };
        let Some(info) = table.get(id) else { continue };
        if info.equip_slot.as_deref() == Some(slot) && info.equip_asset.as_deref() == asset {
            continue;
        }
        let info = std::sync::Arc::make_mut(&mut table.items)
            .get_mut(id.as_str())
            .unwrap();
        info.equip_slot = Some(slot.into());
        info.equip_asset = asset.map(str::to_owned);
        info.swappable = true;
    }
}

pub(crate) fn prepare_assets(content: &mut Content) -> crate::Result<()> {
    let mut items = BTreeSet::new();
    let mut blocks = Vec::new();
    let mut state_budget = super::states::MAX_STATES_PER_JAR;
    let mut reader = content.reader()?;
    // Older imports retain these files in the archive. Read just the four
    // direct membership lists as hints, without installing a local data pack.
    // Nested tags are expanded authoritatively by the server at login.
    let mut tags = BTreeMap::<_, BTreeSet<String>>::new();
    for (key, _, _) in ARMOR {
        let path = format!(
            "data/minecraft/tags/item/{}.json",
            &key["minecraft:".len()..]
        );
        if let Ok(bytes) = reader.read(&path)
            && bytes.len() <= 512 * 1024
            && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(values) = json["values"].as_array()
        {
            tags.insert(
                key,
                values
                    .iter()
                    .filter_map(|v| v.as_str().or_else(|| v["id"].as_str()))
                    .take(8192)
                    .map(str::to_owned)
                    .collect(),
            );
        }
    }
    let mut equipment = BTreeMap::new();
    for file in &content.files {
        if let Some(id) = asset_id(file, "items/") {
            items.insert(id);
        } else if let Some(id) = asset_id(file, "equipment/") {
            let data = reader.read(file)?;
            if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data) {
                let layers = ["humanoid", "humanoid_leggings"].map(|kind| {
                    json["layers"][kind]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                });
                equipment.insert(id, layers);
            }
        } else if let Some(id) = asset_id(file, "blockstates/") {
            let data = reader.read(file)?;
            if let Some((properties, count)) = super::states::infer(&data) {
                state_budget = state_budget
                    .checked_sub(count)
                    .ok_or("Fabric JAR exceeds the block state limit")?;
                blocks.push((id, properties));
            }
        }
        if items.len() > 8192 || blocks.len() > 1024 {
            return Err("Fabric JAR exceeds the model or block limit".into());
        }
    }
    drop(reader);
    for (id, state_properties) in blocks {
        content.blocks.push(Block {
            item: items.remove(&id),
            id,
            state_properties,
            // One stateless registry row. Geometry, light and visibility are
            // resolved independently in Layouts, never inferred from the model.
            template: "minecraft:stone".into(),
            properties: horizon_mod_package::content::BlockProperties {
                occludes: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
    }
    for id in items {
        // Preserve the neutral model/name prototype. Copying a whole vanilla
        // armour template would also invent its protection, durability and recipe.
        let mut components = BTreeMap::new();
        if let Some((slot, asset)) = armor(
            &id,
            |tag| tags.get(tag).is_some_and(|ids| ids.contains(&id)),
            |key, kind| {
                equipment
                    .get(key)
                    .is_some_and(|layers| layers[usize::from(kind == "humanoid_leggings")])
            },
        ) {
            let mut equippable = serde_json::json!({"slot": slot});
            if let Some(asset) = asset {
                equippable["asset_id"] = asset.into();
            }
            components.insert("minecraft:equippable".into(), equippable);
        }
        content.items.push(Item {
            id,
            components,
            template: "minecraft:iron_nugget".into(),
            // The sync table carries no default components. A tool may have
            // a limit of one. Never manufacture a full stack from its model.
            max_stack_size: Some(1),
            ..Default::default()
        });
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armor_requires_a_slot_tag_or_matching_layer_not_a_suffix_alone() {
        let has = |asset: &str, kind: &str| {
            matches!(
                (asset, kind),
                ("metal:opal", "humanoid") | ("metal:visor", "humanoid")
            )
        };
        let none = |_: &str| false;
        assert_eq!(armor("toy:opal_helmet", none, has), None);
        assert_eq!(armor("metal:opal_leggings", none, has), None);
        assert_eq!(
            armor("metal:opal_helmet", none, has),
            Some(("head", Some("metal:opal")))
        );
        assert_eq!(armor("metal:opal_sword", none, has), None);
        let tagged = |tag: &str| tag == "minecraft:head_armor";
        assert_eq!(
            armor("metal:visor", tagged, has),
            Some(("head", Some("metal:visor")))
        );
        assert_eq!(armor("metal:mask", tagged, has), Some(("head", None)));
        assert_eq!(armor("metal:visor", |_| true, has), None);
    }

    #[test]
    fn server_only_tags_are_session_local_and_patches_override_them() {
        use crate::items::{ItemInfo, ItemStack, Items};
        let mut base = Items::for_tests(Default::default());
        let id = "suit:opal_greaves".to_string();
        let vanilla = "minecraft:stick";
        for name in [id.as_str(), vanilla] {
            std::sync::Arc::make_mut(&mut base.items).insert(name.into(), ItemInfo::default());
        }
        let mut table = base.with_tags(
            None,
            Some(
                [(
                    "minecraft:leg_armor".to_owned(),
                    vec![id.clone(), vanilla.into()],
                )]
                .into(),
            ),
            None,
        );
        apply_armor_tags(&mut table, std::iter::once(&id), |asset, kind| {
            asset == "suit:opal" && kind == "humanoid_leggings"
        });
        assert!(base.get(&id).unwrap().equip_slot.is_none());
        assert!(table.get(vanilla).unwrap().equip_slot.is_none());
        let mut stack = ItemStack::new(id.as_str(), 1);
        let eq = crate::item_sync::equippable(&stack, &table).unwrap();
        assert_eq!(eq.slot, "legs");
        assert_eq!(eq.asset_id.as_deref(), Some("suit:opal"));
        assert!(eq.swappable && stack.wire_patch().is_none());
        stack.data_mut().set_other(
            "!minecraft:equippable",
            Some(horizon_core::nbt::Tag::Byte(1)),
        );
        assert!(crate::item_sync::equippable(&stack, &table).is_none());
    }
}
