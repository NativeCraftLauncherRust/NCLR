//! Only locally admitted Fabric imports can supply callbacks. The server and
//! resource packs supply no class bytes. Connections share immutable class
//! images, never statics, live menus, decoded payloads or player handles.
mod blocks;
pub use blocks::SurfaceUse;
mod form;
mod menu;
mod services;
#[cfg(test)]
pub(super) mod surface_tests;
mod translated;
pub(super) use services::{Originals, service_index};
mod wire;
use crate::mod_content::ContentMod;
use horizon_protocol::adapter::ids::{FabricCounts, FabricRegistry};
use horizon_protocol::item::{FabricCodec, component};
pub use hzr_fabric_runtime::INVENTORY_BYTES;
use hzr_fabric_runtime::{Entrypoints, Runtime};
use hzr_java_runtime::{Classes, VirtualFs};
pub use menu::{Draw, Layout, OPEN, Player, Request, Stack, is_open, needs_player};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
pub use translated::Label;

const PREFIX: &str = "nclr/fabric_runtime/";
const INDEX_LIMIT: usize = 1024 * 1024;
const CLASS_LIMIT: usize = 512 * 1024;
pub(super) const TOTAL_LIMIT: usize = 32 * 1024 * 1024;

/// Client-only evidence for a registered block that renders an item on its
/// upper surface. `main_hand_only` is extracted from the handler bytecode,
/// rather than inferred from a mod id.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Surface {
    height: f32,
    main_hand_only: bool,
}

pub(super) fn binary_name(name: &str) -> bool {
    name.len() <= 512
        && name.split('.').all(|s| {
            let mut chars = s.chars();
            chars
                .next()
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '$' | '_'))
                && chars.all(|c| c.is_alphanumeric() || matches!(c, '$' | '_'))
        })
}

pub(super) fn generated_path(path: &str) -> bool {
    matches!(
        path,
        "entrypoints.json" | "classes.json" | "analysis.json" | "services.json" | "mixins.json" | "vanilla.json"
    ) || path
        .strip_prefix("classes/")
        .and_then(|p| p.strip_suffix(".class"))
        .is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
}

pub(super) fn visit_analysis(
    m: &ContentMod,
    owner: &str,
    left: &mut usize,
    selected: Option<&BTreeSet<String>>,
    mut visit: impl FnMut(&str, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let prefix = format!("assets/{}/{PREFIX}", m.id);
    let main = m
        .content
        .files
        .binary_search(&format!("{prefix}classes.json"))
        .is_ok();
    let extra = m
        .content
        .files
        .binary_search(&format!("{prefix}analysis.json"))
        .is_ok();
    if main {
        visit_classes(m, owner, left, false, selected, &mut visit)?;
    }
    if extra {
        visit_classes(m, owner, left, true, selected, &mut visit)?;
    }
    if !main && !extra {
        return Err("missing class index".into());
    }
    Ok(())
}

fn visit_classes(
    m: &ContentMod,
    owner: &str,
    left: &mut usize,
    analysis: bool,
    selected: Option<&BTreeSet<String>>,
    mut visit: impl FnMut(&str, &[u8]) -> Result<(), String>,
) -> Result<Entrypoints, String> {
    let mut reader = m.content.reader()?;
    let prefix = format!("assets/{}/{PREFIX}", m.id);
    let mut load = |name: &str, limit: usize| {
        let file = format!("{prefix}{name}");
        if m.content.files.binary_search(&file).is_err() {
            return Err(format!("missing {name}"));
        }
        let bytes = reader.read(&file)?;
        if bytes.len() > limit {
            return Err(format!("oversized {name}"));
        }
        Ok(bytes)
    };
    let entries: Entrypoints = if analysis {
        Entrypoints {
            namespace: owner.into(),
            ..Default::default()
        }
    } else {
        serde_json::from_slice(&load("entrypoints.json", INDEX_LIMIT)?)
            .map_err(|_| "malformed entrypoints")?
    };
    if entries.namespace != owner
        || !entries
            .namespaces
            .iter()
            .all(|ns| m.content.namespaces.contains(ns))
    {
        return Err("unowned namespace".into());
    }
    let index: BTreeMap<String, String> = serde_json::from_slice(&load(
        if analysis {
            "analysis.json"
        } else {
            "classes.json"
        },
        INDEX_LIMIT,
    )?)
    .map_err(|_| "malformed class index")?;
    if !(1..=4096).contains(&index.len()) {
        return Err("class count".into());
    }
    for (binary, resource) in index {
        let name = binary.replace('.', "/");
        if selected.is_some_and(|names| !names.contains(&name)) {
            continue;
        }
        if binary.contains('/')
            || binary.len() > 512
            || resource
                != format!(
                    "{:x}.class",
                    Sha256::digest(format!("{name}.class").as_bytes())
                )
        {
            return Err("invalid class reference".into());
        }
        let image = load(&format!("classes/{resource}"), CLASS_LIMIT)?;
        *left = left
            .checked_sub(image.len())
            .ok_or("session class budget")?;
        visit(&name, &image)?;
    }
    Ok(entries)
}

pub(super) fn service_declarations(
    m: &ContentMod,
) -> Result<Option<BTreeMap<String, Vec<String>>>, String> {
    let path = format!("assets/{}/{PREFIX}services.json", m.id);
    if m.content.files.binary_search(&path).is_err() {
        return Ok(None);
    }
    let bytes = m.content.reader()?.read(&path)?;
    if bytes.len() > 256 * 1024 {
        return Err("oversized service index".into());
    }
    let index = serde_json::from_slice::<BTreeMap<String, Vec<String>>>(&bytes)
        .map_err(|_| "malformed service index")?;
    if index.len() > 256
        || index.iter().any(|(key, names)| {
            !binary_name(key) || names.len() > 64 || names.iter().any(|name| !binary_name(name))
        })
    {
        return Err("invalid service descriptor".into());
    }
    Ok(Some(index))
}

fn read_program(
    m: &ContentMod,
    owner: &str,
    enabled: &BTreeSet<String>,
    left: &mut usize,
    archives: &mut services::Originals,
) -> Result<Runtime, String> {
    let mut classes = Classes::default();
    let entries = visit_classes(m, owner, left, false, None, |name, image| {
        if classes.insert(image).map_err(|e| e.to_string())? != name {
            return Err("class index name mismatch".into());
        }
        Ok(())
    })?;
    if !entries
        .main
        .iter()
        .chain(&entries.client)
        .any(|name| classes.contains(name))
    {
        return Err("missing entrypoint class".into());
    }
    let services = service_declarations(m)?.unwrap_or_else(|| archives.recover(m, &classes));
    for (service, providers) in services {
        let name = service.replace('.', "/");
        for provider in providers {
            if let Err(e) = classes.register_service(&name, &provider.replace('.', "/")) {
                log::warn!("Fabric runtime {owner}: skipped {service} provider {provider}: {e}");
            }
        }
    }
    let overlay_path = format!("assets/{owner}/nclr/fabric_runtime/vanilla.json");
    if m.content.files.binary_search(&overlay_path).is_ok() {
        let bytes = m.content.reader()?.read(&overlay_path)?;
        if bytes.len() > 512 * 1024 {
            return Err("oversized vanilla overlay index".into());
        }
        let overlays: BTreeMap<String, Vec<(String, String)>> =
            serde_json::from_slice(&bytes).map_err(|_| "malformed vanilla overlay index")?;
        if overlays.len() > 256 {
            return Err("vanilla overlay limit".into());
        }
        for (class, methods) in overlays {
            if methods.len() > 4096 {
                return Err("vanilla overlay method limit".into());
            }
            classes.set_overlay_methods(&class, methods);
        }
    }
    let fs = m
        .content
        .source()
        .parent()
        .and_then(|profile| profile.parent())
        .filter(|mods| mods.file_name().is_some_and(|name| name == "mods-java"))
        .and_then(|mods| mods.parent())
        .map(|home| VirtualFs::sandboxed(home.to_path_buf()))
        .unwrap_or_default();
    let mut resources = BTreeMap::new();
    let mut resource_bytes = 0usize;
    if let Ok(mut reader) = m.content.reader() {
        for file in &m.content.files {
            if !(file.starts_with("assets/") || file.starts_with("data/")) {
                continue;
            }
            if resources.len() >= 4096 || resource_bytes >= 8 * 1024 * 1024 {
                break;
            }
            if let Ok(bytes) = reader.read(file) {
                if resource_bytes + bytes.len() <= 8 * 1024 * 1024 {
                    resource_bytes += bytes.len();
                    resources.insert(file.clone(), bytes);
                }
            }
        }
    }
    let item_tags = collect_item_tags(&resources);
    Runtime::load_with_resources(classes, &entries, enabled.clone(), fs, resources, item_tags, |warning| {
        log::warn!("Fabric runtime {owner}: {warning}");
    })
    .map_err(|e| e.to_string())
}

fn normalize_tag_id(id: &str) -> String {
    let id = id.trim();
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn collect_item_tags(resources: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, BTreeSet<String>> {
    let mut raw: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, bytes) in resources {
        let Some(rest) = path.strip_prefix("data/") else { continue };
        let Some((ns, tail)) = rest.split_once("/tags/item/") else { continue };
        let Some(file) = tail.strip_suffix(".json") else { continue };
        if ns.is_empty() || file.is_empty() || bytes.len() > 256 * 1024 {
            continue;
        }
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(bytes) else { continue };
        let Some(values) = json.get("values").and_then(|v| v.as_array()) else { continue };
        let tag = format!("{ns}:{file}");
        let entry = raw.entry(tag).or_default();
        for value in values {
            let id = match value {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Object(o) => o.get("id").and_then(|x| x.as_str()).map(str::to_owned),
                _ => None,
            };
            if let Some(id) = id {
                if id.len() <= 256 {
                    if let Some(ref_tag) = id.strip_prefix('#') {
                        entry.push(format!("#{}", normalize_tag_id(ref_tag)));
                    } else {
                        entry.push(normalize_tag_id(&id));
                    }
                }
            }
        }
    }
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (tag, values) in &raw {
        let set = out.entry(tag.clone()).or_default();
        for value in values {
            if !value.starts_with('#') {
                set.insert(value.clone());
            }
        }
    }
    for _ in 0..8 {
        let mut changed = false;
        for (tag, values) in &raw {
            let mut add = Vec::new();
            for value in values {
                if let Some(ref_tag) = value.strip_prefix('#') {
                    if let Some(src) = out.get(ref_tag) {
                        add.extend(src.iter().cloned());
                    }
                }
            }
            let set = out.entry(tag.clone()).or_default();
            for item in add {
                if set.insert(item) {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    out
}

/// Built once alongside an admitted content generation. Parsing never occurs
/// on a render or tick callback.
#[derive(Default)]
pub struct Programs {
    surfaces: BTreeMap<String, Surface>,
    tools: BTreeSet<String>,
    passive: BTreeMap<String, String>,
    plans: BTreeMap<String, super::semantic::Plan>,
    templates: Vec<Runtime>,
    stack_limits: BTreeMap<String, Option<u32>>,
}

impl Programs {
    pub fn read(mods: &[ContentMod]) -> Self {
        let mut result = Self {
            plans: super::semantic::plans(mods),
            passive: super::Catalog::passive_codecs(mods),
            ..Self::default()
        };
        let mut metadata = Vec::new();
        let mut imports = Vec::new();
        for m in mods.iter().filter(|m| m.content.jar_profile) {
            if let Some(surfaces) = m.content.fabric_evidence["surfaces"].as_object() {
                for (name, evidence) in surfaces {
                    if let Some(height) = evidence["height"].as_f64()
                        && (0.0..=1.0).contains(&height)
                    {
                        result.surfaces.insert(
                            name.clone(),
                            Surface {
                                height: height as f32,
                                main_hand_only: evidence["main_hand_only"] == true,
                            },
                        );
                    }
                }
            }
            if let Some(tools) = m.content.fabric_evidence["tools"].as_array() {
                result
                    .tools
                    .extend(tools.iter().filter_map(|v| v.as_str().map(str::to_owned)));
            }
            let descriptors = super::mod_protocol::read_import(m);
            if m.content.jar_assets_only
                && let Some(root) = descriptors.first()
                && m.content
                    .files
                    .binary_search(&format!("assets/{}/{PREFIX}entrypoints.json", m.id))
                    .is_ok()
            {
                imports.push((m, root.id.clone()));
            }
            metadata.extend(descriptors);
        }
        if imports.is_empty() {
            return result;
        }
        let enabled = super::mod_protocol::enabled(metadata);
        // Limit retained programs independently of temporary class images.
        // Failed initializers and data-only mods release their allocations.
        let mut retained = TOTAL_LIMIT;
        let mut work = 4 * TOTAL_LIMIT;
        let mut archives = services::Originals::default();
        for (m, owner) in imports {
            if !enabled.contains(&owner) {
                continue;
            }
            if result.templates.len() >= 64 || work == 0 {
                log::warn!("Fabric runtime generation limit");
                break;
            }
            let allowance = work.min(16 << 20);
            let mut left = allowance;
            let program = read_program(m, &owner, &enabled, &mut left, &mut archives);
            let used = allowance - left;
            work -= used;
            match program {
                Ok(rt) => {
                    log::info!(
                        "Fabric runtime {owner}: {} menus, {} receivers, {} configs",
                        rt.host.menus.len(),
                        rt.host.receivers.len(),
                        rt.host.config.files.len()
                    );
                    for (id, limit) in rt.stack_limits() {
                        result
                            .stack_limits
                            .entry(id.to_owned())
                            .and_modify(|v| *v = None)
                            .or_insert(Some(limit));
                    }
                    if !rt.host.menus.is_empty()
                        || !rt.host.receivers.is_empty()
                        || !rt.host.events.is_empty()
                        || !rt.host.config.files.is_empty()
                    {
                        if used <= retained {
                            retained -= used;
                            result.templates.push(rt);
                        } else {
                            log::warn!(
                                "Fabric runtime {owner}: retained class limit, skipping callbacks"
                            );
                        }
                    }
                }
                Err(e) => log::warn!("Fabric runtime {owner} disabled: {e}"),
            }
        }
        result
    }

    pub fn apply_stack_limits<'a>(
        &self,
        table: &mut crate::items::Items,
        extra: impl Iterator<Item = &'a String>,
    ) {
        for id in extra {
            if let Some(&Some(n)) = self.stack_limits.get(id)
                && table.get(id).is_some_and(|i| i.max_stack != n)
                && let Some(info) = Arc::make_mut(&mut table.items).get_mut(id.as_str())
            {
                info.max_stack = n;
            }
        }
    }
    pub(crate) fn accepts_config(&self, name: &str) -> bool {
        self.templates
            .iter()
            .filter(|m| m.accepts_config(name))
            .count()
            == 1
    }
    pub(crate) fn has_server_specs(&self) -> bool {
        self.templates
            .iter()
            .any(|m| m.host.config.files.keys().any(|s| m.accepts_config(s)))
    }
    pub(crate) fn install_codecs(
        &self,
        tables: &[(String, Vec<String>)],
        codecs: &mut Vec<Option<FabricCodec>>,
    ) {
        let Some((_, names)) = tables
            .iter()
            .find(|(key, _)| key == "minecraft:data_component_type")
        else {
            return;
        };
        let names = names.get(component::NAMES.len()..).unwrap_or_default();
        codecs.resize(names.len(), None);
        let mut declared = BTreeMap::new();
        for rt in &self.templates {
            for (name, &ty) in &rt.host.game.components {
                let shape = rt
                    .vm
                    .obj(ty)
                    .ok()
                    .and_then(|o| o.get("#codec"))
                    .and_then(|codec| hzr_fabric_runtime::Codec::read(&rt.vm, codec).ok())
                    .and_then(|declaration| wire_shape(&declaration));
                declared
                    .entry(name)
                    .and_modify(|v| *v = None)
                    .or_insert(shape);
            }
        }
        for (codec, name) in codecs.iter_mut().zip(names) {
            if let Some(decl) = declared.get(name) {
                // An ambiguous or unsupported active registration must never
                // inherit a guessed primitive from a different import.
                *codec = decl.clone();
            }
        }
    }
    pub fn connect(&self, tables: &[(String, Vec<String>)]) -> Session {
        self.connect_with_config(tables, &[])
    }
    pub fn connect_with_config(
        &self,
        tables: &[(String, Vec<String>)],
        configs: &[(String, Vec<u8>)],
    ) -> Session {
        let mut session = Session::default();
        if tables.is_empty() {
            return session;
        }
        let names: BTreeSet<_> = tables
            .iter()
            .filter(|(key, _)| key == "minecraft:menu")
            .flat_map(|(_, values)| values.iter().map(String::as_str))
            .collect();
        for name in tables
            .iter()
            .filter(|(key, _)| key == "minecraft:block")
            .flat_map(|(_, v)| v)
        {
            if let Some(height) = self.surfaces.get(name) {
                session.surfaces.insert(name.clone(), *height);
            }
        }
        session.tools = tables
            .iter()
            .filter(|(key, _)| key == "minecraft:item")
            .flat_map(|(_, v)| v)
            .filter(|name| self.tools.contains(*name))
            .cloned()
            .collect();
        session.plans = self
            .plans
            .iter()
            .filter(|(k, _)| names.contains(k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // These tables have already been normalized to the pinned prefix by
        // registry sync. Do not inherit extension counts from another session.
        for (key, values) in tables {
            if let Some(registry) = FabricRegistry::for_key(key) {
                let base = registry.bases().1 as usize;
                session
                    .counts
                    .set(registry, values.len().saturating_sub(base));
                if key == "minecraft:data_component_type" {
                    session.codecs = values
                        .iter()
                        .skip(base)
                        .map(|name| {
                            self.passive
                                .get(name)
                                .and_then(|v| FabricCodec::from_name(v))
                        })
                        .collect();
                }
            }
        }
        self.install_codecs(tables, &mut session.codecs);
        let mut known = BTreeMap::new();
        for (key, values) in tables {
            if let Some(name) = key.strip_prefix("minecraft:")
                && matches!(
                    name,
                    "item" | "block" | "fluid" | "entity_type" | "data_component_type"
                )
            {
                known.insert(
                    name.to_ascii_uppercase(),
                    values.iter().cloned().collect::<BTreeSet<_>>(),
                );
            }
        }
        let known = Arc::new(known);
        for template in &self.templates {
            let mut rt = template.clone();
            rt.host.game.registry = known.clone();
            if let Err(e) = rt.configure(configs, false) {
                log::warn!(
                    "Fabric {} configuration not applied: {e}",
                    rt.host.namespace
                );
                rt = template.clone();
                rt.host.game.registry = known.clone();
            }
            rt.host.menus.retain(|k, _| names.contains(k.as_str()));
            rt.host.screens.retain(|k, _| rt.host.menus.contains_key(k));
            if !rt.host.screens.is_empty()
                || !rt.host.receivers.is_empty()
                || !rt.host.events.is_empty()
            {
                session.mods.push(rt);
            }
        }
        session
    }
}

fn wire_shape(codec: &hzr_fabric_runtime::Codec) -> Option<FabricCodec> {
    use hzr_fabric_runtime::Codec;
    Some(match codec {
        Codec::Scalar(s) if s.starts_with("STRING_UTF8/") => FabricCodec::Utf8,
        Codec::Scalar(s) => FabricCodec::from_name(s)?,
        Codec::Unit => FabricCodec::Unit,
        Codec::List(t) => FabricCodec::List(Arc::new(wire_shape(t)?)),
        Codec::Optional(t) => FabricCodec::Optional(Arc::new(wire_shape(t)?)),
        Codec::Record(v) => {
            FabricCodec::Record(v.iter().map(wire_shape).collect::<Option<Vec<_>>>()?.into())
        }
    })
}
#[derive(Default)]
pub struct Session {
    surfaces: BTreeMap<String, Surface>,
    tools: BTreeSet<String>,
    surface_slots: BTreeMap<[i32; 3], blocks::Slot>,
    pending_surface: BTreeMap<[i32; 3], u64>,
    counts: FabricCounts,
    plans: BTreeMap<String, super::semantic::Plan>,
    blocks: blocks::Blocks,
    active: Option<Layout>,
    opening: bool,
    allowed: BTreeSet<String>,
    codecs: Vec<Option<FabricCodec>>,
    mods: Vec<Runtime>,
}
impl Session {
    pub fn menu_ids(&self) -> impl Iterator<Item = &str> {
        self.mods
            .iter()
            .flat_map(|rt| rt.host.screens.keys().map(String::as_str))
            .chain(
                self.plans
                    .keys()
                    .map(String::as_str)
                    .filter(|k| !self.mods.iter().any(|rt| rt.host.screens.contains_key(*k))),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_paths_are_exact_and_portable() {
        assert!(generated_path(&format!("classes/{}.class", "a".repeat(64))));
        assert!(generated_path("vanilla.json"));
        for name in [
            "../bad.class",
            "entrypoints.json/info",
            "classes/info.json",
            "classes/../info.class",
        ] {
            assert!(!generated_path(name));
        }
        assert!(!generated_path(&format!(
            "classes/{}.class",
            "A".repeat(64)
        )));
        assert!(!generated_path(&format!(
            "classes/{}中.class",
            "a".repeat(61)
        )));
    }
    #[test]
    #[ignore = "NCLR_TEST_RUNTIME_JARS points to enabled Fabric JARs"]
    fn import_register_connect_and_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let mut mods = Vec::new();
        for path in std::env::split_paths(&std::env::var_os("NCLR_TEST_RUNTIME_JARS").unwrap()) {
            let (id, bytes) = super::super::convert(&std::fs::read(path).unwrap()).unwrap();
            let path = dir.path().join(format!("{id}.hmod"));
            std::fs::write(&path, bytes).unwrap();
            let package = horizon_mod_package::Package::read(&path).unwrap();
            let content = horizon_mod_package::Content::read(&path, &package.manifest).unwrap();
            mods.push(ContentMod {
                id,
                content,
                jars: Vec::new(),
            });
        }
        let images = Programs::read(&mods);
        let ids: Vec<_> = images
            .templates
            .iter()
            .flat_map(|v| v.host.screens.keys().cloned())
            .collect();
        let files = images
            .templates
            .iter()
            .map(|v| v.host.config.files.len())
            .sum::<usize>();
        let receivers = images
            .templates
            .iter()
            .map(|v| v.host.receivers.len())
            .sum::<usize>();
        eprintln!("Imported {ids:?} with {files} configs, {receivers} receivers");
        assert!(!ids.is_empty());
        let tables = [("minecraft:menu".to_owned(), ids.clone())];
        let mut first = images.connect(&tables);
        assert_eq!(first.menu_ids().count(), ids.len());
        first.mods.clear();
        assert_eq!(images.connect(&tables).menu_ids().count(), ids.len());
        assert_eq!(images.connect(&[]).menu_ids().count(), 0);
    }
}
