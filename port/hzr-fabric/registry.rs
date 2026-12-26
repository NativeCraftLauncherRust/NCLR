//! Fabric registry sync v8 (26.3) and direct (1.21.1). Decode a complete configuration into
//! temporary tables. Never modify registries.json, numeric codec tables or any
//! shared registry, even when several clients are connected in one process.
use super::{
    Builtin, COMPLETE, Catalog, DUCK_ITEMS, Error, Reader, Result, SOUNDS, SYNC, TRACKED,
    duck_names, mod_protocol,
};
use horizon_protocol::{
    adapter::{
        ServerVersion,
        ids::{FabricCounts, FabricRegistry},
    },
    item::{FabricCodec, component, custom},
    packets::configuration::CustomPayload,
    registry::{Dynamic, MAX_REGISTRIES, MAX_REGISTRY_ENTRIES},
};
use std::collections::{BTreeMap, HashSet};

const DIRECT: &str = "fabric:registry/sync/direct";
const DIRECT_LIMIT: usize = 8 << 20;
const ITEMS: &str = "minecraft:item";
const BLOCKS: &str = "minecraft:block";
const COMPONENTS: &str = "minecraft:data_component_type";

fn invalid(detail: impl std::fmt::Display) -> Error {
    Error::new(format!("Fabric 注册表同步失败：{detail}"))
}

pub(super) fn valid_part(s: &str, path: bool) -> bool {
    !s.is_empty()
        && s.len() <= if path { 256 } else { 64 }
        && s.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b"_.-".contains(&b)
                || (path && b == b'/')
        })
        && s.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

fn namespace(input: &mut Reader) -> Result<String> {
    let s = input.string(64)?;
    if s.is_empty() {
        return Ok("minecraft".into());
    }
    valid_part(&s, false)
        .then_some(s)
        .ok_or_else(|| invalid("无效命名空间"))
}

fn name(input: &mut Reader, ns: &str) -> Result<String> {
    let path = input.string(256)?;
    if !valid_part(&path, true) {
        return Err(invalid("无效资源名"));
    }
    Ok(format!("{ns}:{path}"))
}

fn count(input: &mut Reader, max: usize) -> Result<usize> {
    let n = input.count(max)?;
    if n == 0 {
        return Err(invalid("空分组"));
    }
    Ok(n)
}

struct Table {
    optional: bool,
    names: Vec<String>,
}

#[cfg(test)]
fn decode(data: &[u8]) -> Result<BTreeMap<String, Table>> {
    decode_tables(data, false)
}

fn decode_tables(data: &[u8], direct: bool) -> Result<BTreeMap<String, Table>> {
    if data.len() > if direct { DIRECT_LIMIT } else { 1 << 20 } {
        return Err(invalid("同步包过大"));
    }
    let mut r = Reader::new(data);
    let mut tables = BTreeMap::new();
    let mut remaining = MAX_REGISTRY_ENTRIES;
    let mut groups = HashSet::new();
    for _ in 0..count(&mut r, MAX_REGISTRIES)? {
        let ns = namespace(&mut r)?;
        if !groups.insert(ns.clone()) {
            return Err(invalid("重复的注册表分组"));
        }
        for _ in 0..count(&mut r, MAX_REGISTRIES - tables.len())? {
            let key = name(&mut r, &ns)?;
            let optional = match if direct { 0 } else { r.u8()? } {
                0 => false,
                1 => true,
                _ => return Err(invalid("未知属性标志")),
            };
            let mut names = BTreeMap::new();
            let mut namespaces = HashSet::new();
            let mut last = 0i32;
            for _ in 0..count(&mut r, remaining)? {
                let namespace = namespace(&mut r)?;
                if !namespaces.insert(namespace.clone()) {
                    return Err(invalid("重复的条目分组"));
                }
                for _ in 0..count(&mut r, remaining)? {
                    // The delta is signed and relative to the last ID, even
                    // across namespaces. Do not size a vector from a raw ID.
                    let start = last
                        .checked_add(r.varint()?)
                        .ok_or_else(|| invalid("ID 溢出"))?;
                    let n = count(&mut r, remaining)?;
                    if start < 0 || start as usize + n > MAX_REGISTRY_ENTRIES {
                        return Err(invalid("ID 超出范围"));
                    }
                    remaining -= n;
                    for offset in 0..n {
                        last = start + offset as i32;
                        if names.insert(last, name(&mut r, &namespace)?).is_some() {
                            return Err(invalid(format!("{key} 重复 ID {last}")));
                        }
                    }
                }
            }
            if names.last_key_value().map(|(&k, _)| k as usize + 1) != Some(names.len())
                || names.values().collect::<HashSet<_>>().len() != names.len()
            {
                return Err(invalid(format!("{key} 缺少 ID 或条目重名")));
            }
            if tables
                .insert(
                    key,
                    Table {
                        optional,
                        names: names.into_values().collect(),
                    },
                )
                .is_some()
            {
                return Err(invalid("重复注册表"));
            }
        }
    }
    if r.remaining() != 0 {
        if !direct {
            return Err(invalid("多余同步数据"));
        }
        // Fabric 1.21.1 DirectRegistryPacketHandler sends slice.array(): each
        // slice can expose the same entire zero-padded Netty allocation. A
        // nonempty registry count makes the first byte of each copy nonzero.
        let used = data.len() - r.remaining();
        let padding = data[used..].iter().take_while(|&&b| b == 0).count();
        let (buffer, copies) = data.split_at(used + padding);
        if copies.chunks(buffer.len()).any(|chunk| chunk != buffer) {
            return Err(invalid("多余同步数据"));
        }
        log::info!(
            "Fabric direct registry buffer: {used} bytes, {padding} padding, {} copies",
            data.len() / buffer.len()
        );
    }
    Ok(tables)
}

#[derive(Default)]
pub(crate) struct Mapping {
    counts: FabricCounts,
    tables: Vec<(String, Vec<String>)>,
    states: Option<(u32, Vec<u32>)>,
    duck: bool,
    codecs: Vec<Option<FabricCodec>>,
}

#[cfg(test)]
fn resolve(data: &[u8], local: &Builtin, catalog: &Catalog) -> Result<Mapping> {
    resolve_tables(data, local, catalog, false)
}

// Unmodified vanilla identifiers, generated by scripts/generate-fabric-wire-names.py.
// The adapter's canonical item names are for translated packets, not for
// authenticating the server's pre-translation registry order.
const DIRECT_NAMES: &str = include_str!("wire-1.21.1.txt");

pub(super) fn wire_paths(key: &str) -> Option<impl Iterator<Item = &'static str>> {
    DIRECT_NAMES.split("\n\n").find_map(|section| {
        let (registry, paths) = section.split_once('\n')?;
        (registry == key).then(|| paths.split_ascii_whitespace())
    })
}

// The adapter has already translated vanilla IDs before the game reads a
// packet. Build the same numbering for synchronized tables, preserving the
// server's order of appended entries in both directions.
fn normalize_direct(
    tables: &mut BTreeMap<String, Table>,
    local: &Builtin,
    counts: &mut FabricCounts,
) -> Result<()> {
    let ids = ServerVersion::V1_21_1.ids().unwrap();
    for (key, table) in tables {
        let Some(registry) = FabricRegistry::for_key(key) else {
            continue;
        };
        let (wire, pinned) = registry.bases();
        let base = local
            .get(key)
            .ok_or_else(|| invalid(format!("缺少原版注册表 {key}")))?;
        let Some(vanilla) = base.names.get(..pinned as usize) else {
            return Err(invalid(format!("{key} 本地注册表不完整")));
        };
        if table.names.len() < wire as usize
            || table.names[wire as usize..]
                .iter()
                .any(|s| s.starts_with("minecraft:"))
        {
            return Err(invalid(format!("{key} 1.21.1 注册表长度或扩展条目无效")));
        }
        let mut paths =
            wire_paths(key).ok_or_else(|| invalid(format!("缺少 1.21.1 注册表 {key}")))?;
        let remap = ids.by_registry(key);
        for (id, name) in table.names[..wire as usize].iter().enumerate() {
            let expected = paths
                .next()
                .ok_or_else(|| invalid(format!("{key} 1.21.1 原版表不完整")))?;
            if name.strip_prefix("minecraft:").unwrap_or(name) != expected {
                return Err(invalid(format!(
                    "{key} 1.21.1 原版 ID {id} 应为 {expected}，收到 {name}"
                )));
            }
            // Also reject inconsistent local IDs for entries that kept their names.
            if base.id(name).is_some_and(|known| {
                known < pinned && remap.up(id as i32).is_some_and(|mapped| mapped != known)
            }) {
                return Err(invalid(format!("{key} 本地 ID 映射与 {name} 不符")));
            }
        }
        if paths.next().is_some() {
            return Err(invalid(format!("{key} 1.21.1 原版表长度不符")));
        }
        log::debug!(
            "Fabric direct registry verified: {key} {wire} -> {pinned}, {} appended",
            table.names.len() - wire as usize
        );
        counts.set(registry, table.names.len() - wire as usize);
        table.names.splice(..wire as usize, vanilla.iter().cloned());
    }
    Ok(())
}

fn resolve_tables(
    data: &[u8],
    local: &Builtin,
    catalog: &Catalog,
    direct: bool,
) -> Result<Mapping> {
    let mut tables = decode_tables(data, direct)?;
    let mut map = Mapping::default();
    if direct {
        normalize_direct(&mut tables, local, &mut map.counts)?;
        if let Some(blocks) = tables.get(BLOCKS) {
            let start = FabricRegistry::Block.bases().1 as usize;
            catalog
                .layout
                .verify(&blocks.names[start..], &mut map.counts)
                .map_err(invalid)?;
        }
    } else {
        catalog.layout.verify_prefix(&mut map.counts).map_err(invalid)?;
        if let Some(blocks) = tables.get(BLOCKS) {
            let names: Vec<String> = blocks
                .names
                .iter()
                .filter(|name| !name.starts_with("minecraft:"))
                .cloned()
                .collect();
            catalog.layout.verify_names(&names).map_err(invalid)?;
        }
        if let Some((first, states)) = catalog.layout.state_table() {
            map.states = Some((first, states));
        }
    }
    let mut seen_states = HashSet::new();
    for (key, table) in &tables {
        let ids = local.get(key);
        if matches!(key.as_str(), ITEMS | BLOCKS | COMPONENTS) && ids.is_none() {
            return Err(invalid(format!("缺少原版注册表 {key}")));
        }
        // Built-in codecs and vanilla states depend on pinned vanilla IDs.
        // Additional local content may be absent or in a different order.
        if let Some(ids) = ids {
            for (id, entry) in ids.names.iter().enumerate() {
                if entry.starts_with("minecraft:") && table.names.get(id) != Some(entry) {
                    return Err(invalid(format!("{key} 原版 ID {id} 应为 {entry}")));
                }
            }
        }
        for (id, entry) in table.names.iter().enumerate() {
            let Some((ns, _)) = entry.split_once(':') else {
                return Err(invalid("无效条目"));
            };
            // Pinned entries with other namespaces (e.g. command parsers)
            // were checked against the same versioned table above.
            if direct && FabricRegistry::for_key(key).is_some_and(|r| id < r.bases().1 as usize) {
                continue;
            }
            if ns == "minecraft" {
                if ids.is_some_and(|i| i.name(id as i32) != Some(entry)) {
                    return Err(invalid(format!("{key} 未知原版条目 {entry}")));
                }
                continue;
            }
            if key == BLOCKS {
                // The server orders blocks by registry ID. Each contributes
                // a complete run of state IDs, in Java property order.
                let states = catalog.blocks.get(entry).ok_or_else(|| {
                    if let Some(reason) = catalog.unresolved.get(entry) {
                        invalid(format!("方块 {entry} 无法映射，{reason}。请在模组转换中应用该方块的 AI 状态布局，并核对客户端与服务器的模组版本和配置"))
                    } else if catalog.namespaces.contains(ns) {
                        invalid(format!("已加载 {ns}，但未能从资源解析方块 {entry} 的状态"))
                    } else {
                        invalid(format!("缺少方块 {entry}，请核对已启用的 JAR"))
                    }
                })?;
                if states.is_empty() {
                    return Err(invalid(format!(
                        "无法确定方块 {entry} 的状态组合或枚举顺序"
                    )));
                }
                if states.len() > super::states::MAX_STATES_PER_BLOCK
                    || states.iter().any(|&id| {
                        id < catalog.vanilla_states
                            || id >= crate::mod_content::MAX_STATES
                            || !seen_states.insert(id)
                    })
                {
                    return Err(invalid(format!("方块 {entry} 的本地状态映射无效")));
                }
                let target = &mut map
                    .states
                    .get_or_insert_with(|| (catalog.vanilla_states, Vec::new()))
                    .1;
                catalog
                    .layout
                    .append(entry, states, target)
                    .map_err(invalid)?;
            } else if key == ITEMS {
                if !catalog.items.contains(entry) && ids.and_then(|i| i.id(entry)).is_none() {
                    return Err(invalid(format!(
                        "找不到物品 {entry}，请导入并启用对应版本的 JAR"
                    )));
                }
            } else if !table.optional
                && !catalog.namespaces.contains(ns)
                && !matches!(ns, "fabric" | "fabric-api")
                && ids.and_then(|i| i.id(entry)).is_none()
                && !(ns == "duckmod" && (key == COMPONENTS || key == TRACKED))
            {
                return Err(invalid(format!("{key} 缺少 {entry} 对应的 JAR")));
            }
        }
    }
    if let Some(types) = tables.get(COMPONENTS) {
        for (id, entry) in types.names.iter().enumerate().skip(component::NAMES.len()) {
            if custom::name(id as i32).is_some() {
                return Err(invalid(format!("原生组件与 {entry} 的 ID 冲突")));
            }
            map.codecs.push(
                catalog
                    .codecs
                    .get(entry)
                    .and_then(|s| FabricCodec::from_name(s)),
            );
        }
    }
    // The duck metadata decoder needs exactly the audited tracked-data
    // layout. Other registry IDs remain free to move, including duck items.
    if let Some(tracked) = tables
        .get(TRACKED)
        .filter(|t| t.names.iter().any(|n| n.starts_with("duckmod:")))
    {
        let contains = |key: &str, expected: Vec<String>| {
            tables
                .get(key)
                .is_some_and(|t| expected.iter().all(|n| t.names.contains(n)))
        };
        if !local
            .get("minecraft:entity_type")
            .is_some_and(|t| t.id(super::DUCK).is_some())
            || tracked.names != duck_names(["duck_variant", "duck_sound_variant"])
            || !contains(ITEMS, duck_names(DUCK_ITEMS.map(|(p, _)| p)))
            || !contains("minecraft:entity_type", duck_names(["duck", "white_egg"]))
            || !contains("minecraft:sound_event", duck_names(SOUNDS))
            || !contains(
                COMPONENTS,
                duck_names(["duck/variant", "duck/sound_variant"]),
            )
        {
            return Err(invalid("实体数据跟踪表不匹配"));
        }
        map.duck = true;
    }
    if direct && let Some((first, states)) = &map.states {
        if *first != FabricRegistry::State.bases().1 as u32 {
            return Err(invalid("本地方块状态表与协议基线不符"));
        }
        map.counts.set(FabricRegistry::State, states.len());
    }
    map.tables = tables.into_iter().map(|(k, v)| (k, v.names)).collect();
    Ok(map)
}

#[derive(Default)]
enum RegistrySync {
    #[default]
    Idle,
    Offered,
    Verified(Mapping),
}

#[derive(Default)]
enum ProtocolSync {
    #[default]
    Idle,
    Offered,
    Responded,
}

#[derive(Default)]
pub(crate) struct Handshake {
    // Direct sync has no flag byte and terminates with a separate empty payload.
    direct: Option<Vec<u8>>,
    programs: Option<std::sync::Arc<super::runtime::Programs>>,
    configs: Vec<(String, Vec<u8>)>,
    config_receiver: bool,
    registry: RegistrySync,
    protocol: ProtocolSync,
    catalog: Option<Catalog>,
}

pub(super) const CONFIG_FILE: &str = "forgeconfigapiport:config_file";
impl Handshake {
    pub(crate) fn use_direct_sync(&mut self, enabled: bool) {
        self.direct = enabled.then(Vec::new);
    }

    pub(crate) fn direct_counts(&self) -> Option<FabricCounts> {
        match &self.registry {
            RegistrySync::Verified(mapping) if self.direct.is_some() => {
                Some(mapping.counts.clone())
            }
            _ => None,
        }
    }

    pub(crate) fn is_direct_fragment(&self, channel: &str) -> bool {
        channel == DIRECT && self.direct.is_some()
    }

    fn sync_channel(&self) -> &'static str {
        if self.direct.is_some() { DIRECT } else { SYNC }
    }

    fn fragment<'a>(&mut self, data: &'a [u8]) -> Result<Option<std::borrow::Cow<'a, [u8]>>> {
        if !matches!(self.registry, RegistrySync::Offered) {
            return Err(invalid("未协商或重复的同步包"));
        }
        let Some(buf) = &mut self.direct else {
            return Ok(Some(data.into()));
        };
        if data.is_empty() {
            if buf.is_empty() {
                return Err(invalid("注册表分片为空"));
            }
            return Ok(Some(std::mem::take(buf).into()));
        }
        if data.len() > 1 << 20 || data.len() > DIRECT_LIMIT - buf.len() {
            return Err(invalid("注册表分片过大"));
        }
        buf.extend_from_slice(data);
        Ok(None)
    }

    pub(crate) fn bind(&mut self, programs: Option<std::sync::Arc<super::runtime::Programs>>) {
        self.programs = programs;
    }
    pub(super) fn config(data: &[u8]) -> Result<(String, Vec<u8>)> {
        let mut r = Reader::new(data);
        let name = r.string(255)?;
        let bytes = r.byte_array(256 * 1024)?;
        if r.remaining() != 0 || name.contains(['/', '\\', '\0']) || !name.ends_with(".toml") {
            return Err(invalid("无效的配置数据"));
        }
        Ok((name, bytes))
    }
    // Fabric resumes configuration on the FIRST registration response.
    // Advertise both receivers in the same packet, before the pending Pong.
    fn register(&mut self, data: &[u8]) -> Option<CustomPayload> {
        let offered = |channel: &str| data.split(|b| *b == 0).any(|id| id == channel.as_bytes());
        let mut receivers = Vec::new();
        if matches!(self.registry, RegistrySync::Idle) && offered(COMPLETE) {
            self.registry = RegistrySync::Offered;
            receivers.push(self.sync_channel());
        }
        if matches!(self.protocol, ProtocolSync::Idle) && offered(mod_protocol::RESPONSE) {
            self.protocol = ProtocolSync::Offered;
            receivers.push(mod_protocol::REQUEST);
        }
        if !self.config_receiver && self.programs.as_ref().is_some_and(|p| p.has_server_specs()) {
            self.config_receiver = true;
            receivers.push(CONFIG_FILE);
        }
        (!receivers.is_empty()).then(|| CustomPayload {
            channel: "minecraft:register".into(),
            data: receivers.join("\0").into_bytes(),
        })
    }

    fn catalog(&mut self, root: &std::path::Path) -> Result<&mut Catalog> {
        if self.catalog.is_none() {
            self.catalog = Some(match std::fs::read(root.join(Catalog::FILE)) {
                Ok(bytes) => {
                    let catalog: Catalog = serde_json::from_slice(&bytes)
                        .map_err(|_| invalid("本地 JAR 清单损坏，请重启并重新生成资源"))?;
                    catalog.check_states().map_err(invalid)?;
                    catalog
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Catalog::default(),
                Err(e) => return Err(invalid(e)),
            });
        }
        Ok(self.catalog.as_mut().unwrap())
    }

    // Fabric checks REQUIRED_ON_SERVER before answering SelectKnownPacks.
    // FinishConfiguration also covers peers that omit known packs entirely.
    pub(crate) fn check_server(&mut self, root: &std::path::Path) -> Result<()> {
        if self
            .direct
            .as_ref()
            .is_some_and(|buffer| !buffer.is_empty())
        {
            return Err(invalid("注册表分片未接收完整"));
        }
        if !matches!(self.protocol, ProtocolSync::Responded) {
            let catalog = self.catalog(root)?;
            if catalog.has_mods() {
                mod_protocol::check_absent_server(std::mem::take(&mut catalog.mods))?;
            }
        }
        Ok(())
    }

    pub(crate) fn receive(
        &mut self,
        channel: &str,
        data: &[u8],
        resources: &horizon_world::item_defaults::ItemData,
    ) -> Result<Option<CustomPayload>> {
        if channel == "minecraft:register" {
            return Ok(self.register(data));
        }
        if channel == CONFIG_FILE && self.config_receiver {
            let (name, contents) = Self::config(data)?;
            if self
                .programs
                .as_ref()
                .is_some_and(|p| p.accepts_config(&name))
            {
                if self.configs.len() >= 64
                    || self.configs.iter().map(|(_, b)| b.len()).sum::<usize>() + contents.len()
                        > 1024 * 1024
                    || self.configs.iter().any(|(k, _)| *k == name)
                {
                    return Err(invalid("重复或过大的配置数据"));
                }
                self.configs.push((name, contents));
            }
            return Ok(None);
        }
        if channel == mod_protocol::REQUEST {
            if !matches!(self.protocol, ProtocolSync::Offered) {
                return Err(Error::new("未协商或重复的 Fabric 模组协议请求"));
            }
            let mods = std::mem::take(&mut self.catalog(resources.root())?.mods);
            let response = mod_protocol::respond(data, mods)?;
            self.protocol = ProtocolSync::Responded;
            return Ok(Some(CustomPayload {
                channel: mod_protocol::RESPONSE.into(),
                data: response,
            }));
        }
        if channel != self.sync_channel() {
            return Ok(None);
        }
        let Some(data) = self.fragment(data)? else {
            return Ok(None);
        };
        let direct = self.direct.is_some();
        let local = Builtin::load(&resources.root().join("registries.json"))?;
        let map = resolve_tables(&data, &local, self.catalog(resources.root())?, direct)?;
        for (key, names) in &map.tables {
            log::info!("Fabric: mapped {} entries in {key}", names.len());
        }
        self.registry = RegistrySync::Verified(map);
        Ok(Some(CustomPayload {
            channel: COMPLETE.into(),
            data: Vec::new(),
        }))
    }

    pub(crate) fn finish(self, dynamic: &mut Dynamic) -> (bool, Vec<Option<FabricCodec>>) {
        let mut mapping = match self.registry {
            RegistrySync::Verified(mapping) => mapping,
            RegistrySync::Idle | RegistrySync::Offered => Mapping::default(),
        };
        if let Some(programs) = self.programs {
            programs.install_codecs(&mapping.tables, &mut mapping.codecs);
        }
        dynamic.fabric_configs = self.configs;
        dynamic.fabric_registries = mapping.tables;
        dynamic.fabric_states = mapping.states;
        (mapping.duck, mapping.codecs)
    }
}

#[cfg(test)]
pub(super) fn verify(data: &[u8], local: Builtin, duck: bool) -> Result<()> {
    let mapping = resolve(data, &local, &Catalog::default())?;
    if mapping.duck != duck {
        return Err(invalid("实体配置不匹配"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_protocol::{buf::Writer, registry::Ids};

    /// Optional local integration fixture. The registry bytes and JVM state
    /// dumps stay outside the project and are never part of the application.
    #[test]
    #[ignore = "requires NCLR_CAPTURE_HOME, NCLR_CAPTURE and NCLR_REGISTRIES"]
    fn replay_direct_state_capture() {
        use super::super::{Layouts, runtime, semantic};
        use horizon_mod_package::mod_list::JavaProfile;
        use std::{env, fs, path::PathBuf};

        if env::var_os("NCLR_CHECK_SHAPES").is_some() {
            struct ReplayLog;
            impl log::Log for ReplayLog {
                fn enabled(&self, _: &log::Metadata<'_>) -> bool {
                    true
                }
                fn flush(&self) {}
                fn log(&self, record: &log::Record<'_>) {
                    if record.target().contains("fabric_items") {
                        eprintln!("{} {}", record.level(), record.args());
                    }
                }
            }
            if log::set_logger(&ReplayLog).is_ok() {
                log::set_max_level(log::LevelFilter::Info);
            }
        }
        let file = |name| PathBuf::from(env::var_os(name).unwrap());
        let home = file("NCLR_CAPTURE_HOME");
        let capture = file("NCLR_CAPTURE");
        let local = Builtin::load(&file("NCLR_REGISTRIES")).unwrap();
        let profile = JavaProfile::V1_21_1;
        let _selected = semantic::FixtureProfile::select(profile);
        let mods = semantic::load_fixture(&profile.directory(&home), profile);
        let resources = env::var_os("NCLR_CAPTURE_BASE")
            .map(PathBuf::from)
            .unwrap_or_else(|| file("NCLR_REGISTRIES").parent().unwrap().to_owned());
        let layouts = Layouts::read_for_base(&mods, profile, &resources).unwrap();
        let (catalog, models) =
            crate::mod_content::fabric_plan_for_test(&resources, &mods, &layouts).unwrap();
        eprintln!(
            "Production plan: {} blocks, {} unresolved, {} local model rows",
            catalog.blocks.len(),
            catalog.unresolved.len(),
            models.len()
        );
        assert!(!catalog.blocks.is_empty() && catalog.blocks.values().all(|ids| !ids.is_empty()));
        if env::var_os("NCLR_CHECK_SHAPES").is_some() {
            for (name, ids) in &catalog.blocks {
                let block = layouts
                    .block(name)
                    .expect("block missing from production layouts");
                let shapes = &block.collision_shapes.as_ref().unwrap().0;
                let distinct = shapes
                    .values
                    .values()
                    .chain(shapes.default.iter().filter(|_| shapes.values.is_empty()))
                    .map(|boxes| serde_json::to_string(boxes).unwrap())
                    .collect::<std::collections::BTreeSet<_>>();
                let summary = &layouts.behavior.summaries[name];
                assert!(!distinct.is_empty());
                eprintln!(
                    "SHAPE {name} {} {} {:?} {}",
                    ids.len(),
                    distinct.len(),
                    summary.known,
                    distinct.first().unwrap()
                );
            }
        }
        let tmp = env::temp_dir().join(format!("nclr-plan-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let file = tmp.join(Catalog::FILE);
        fs::write(&file, serde_json::to_vec(&catalog).unwrap()).unwrap();
        assert!(Catalog::cache_valid(&tmp, &mods));
        let mut handshake = Handshake::default();
        let catalog = handshake.catalog(&tmp).unwrap();
        let mut broken = serde_json::to_value(&catalog).unwrap();
        *broken["blocks"]
            .as_object_mut()
            .unwrap()
            .values_mut()
            .next()
            .unwrap() = serde_json::json!([]);
        fs::write(&file, broken.to_string()).unwrap();
        assert!(!Catalog::cache_valid(&tmp, &mods));
        assert!(Handshake::default().catalog(&tmp).is_err());
        fs::remove_file(&file).unwrap();
        fs::remove_dir(&tmp).unwrap();
        let bytes = fs::read(capture.join("mod.bin")).unwrap();
        if env::var_os("NCLR_EXPECT_LOCAL").is_some() {
            assert!(!layouts.has_report());
        }
        let vanilla = fs::read_to_string(capture.join("van-rows.tsv")).unwrap();
        let vanilla: Vec<_> = vanilla.lines().collect();
        let (wire_prefix, _) = FabricRegistry::State.bases();
        assert_eq!(vanilla.len(), wire_prefix as usize);
        let mapping = resolve_tables(&bytes, &local, catalog, true).unwrap();
        let (start, ids) = mapping.states.unwrap();
        let layout = serde_json::to_value(&catalog.layout).unwrap();
        let prefix = layout["vanilla"].as_array().unwrap();
        let wire = fs::read_to_string(capture.join("mod-rows.tsv")).unwrap();
        assert_eq!(wire.lines().count(), prefix.len() + ids.len());
        for (i, row) in wire.lines().enumerate() {
            let (block, props) = row.split_once('\t').unwrap();
            if let Some(v) = prefix.get(i) {
                let (id, values) = vanilla[v.as_u64().unwrap() as usize]
                    .split_once('\t')
                    .unwrap();
                assert_eq!(block, id);
                for pair in values.split(',').filter(|p| !p.is_empty()) {
                    if !props.split(',').any(|p| p == pair) {
                        let (k, v) = pair.split_once('=').unwrap();
                        let value = props
                            .split(',')
                            .find_map(|p| p.strip_prefix(&format!("{k}=")))
                            .unwrap();
                        assert!(value.parse::<u32>().unwrap() > v.parse::<u32>().unwrap());
                    }
                }
            } else {
                let (id, values) = &models[(ids[i - prefix.len()] - start) as usize];
                assert_eq!(block, id);
                for (k, v) in values {
                    assert!(
                        props.split(',').any(|p| p == format!("{k}={v}")),
                        "{i} {block} {k}={v}"
                    );
                }
            }
        }
        let mut session = runtime::Programs::read(&mods).connect(&mapping.tables);
        if env::var_os("NCLR_CHECK_SURFACES").is_some() {
            runtime::surface_tests::check_negotiated(&mut session, &resources);
        }
        let menus = session.menu_ids().count();
        eprintln!(
            "{} tables, {} vanilla and {} mod states, {menus} negotiated menus",
            mapping.tables.len(),
            prefix.len(),
            ids.len()
        );
    }

    fn direct_items(with_component: bool) -> Vec<u8> {
        let mut w = Writer::new();
        w.varint(1);
        w.string("");
        w.varint(if with_component { 2 } else { 1 });
        w.string("item");
        w.varint(2);
        w.string("");
        w.varint(1);
        w.varint(0);
        w.varint(1333);
        for item in wire_paths(ITEMS).unwrap() {
            w.string(item);
        }
        w.string("demo");
        w.varint(1);
        w.varint(1);
        w.varint(1);
        w.string("example");
        if with_component {
            w.string("data_component_type");
            w.varint(2);
            w.string("");
            w.varint(1);
            w.varint(0);
            w.varint(57);
            for component in wire_paths(COMPONENTS).unwrap() {
                w.string(component);
            }
            w.string("demo");
            w.varint(1);
            w.varint(1);
            w.varint(1);
            w.string("charge");
        }
        w.data
    }

    // Exercise the network thread and both halves of the adapter. The peer
    // uses raw 767 packet layouts, including the pre-1.21.2 slot format.
    #[test]
    #[ignore = "run separately because the launcher profile is process-wide"]
    fn fabric_767_tcp_round_trip() {
        use crate::net::{Event, Session};
        use horizon_mod_package::mod_list::{self, JavaProfile};
        use horizon_protocol::{
            State,
            connection::Connection,
            ids::play as ids,
            packets::{Empty, configuration as cfg, play},
        };
        use horizon_world::native_load_context::DataLoadOrigin;
        use std::{
            fs,
            net::TcpListener,
            time::{Duration, Instant},
        };

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let entries: BTreeMap<_, _> = (0..1658)
            .map(|i| {
                (
                    format!("minecraft:base_{i}"),
                    serde_json::json!({"protocol_id": i}),
                )
            })
            .collect();
        let components: BTreeMap<_, _> = (0..122)
            .map(|i| {
                (
                    format!("minecraft:type_{i}"),
                    serde_json::json!({"protocol_id": i}),
                )
            })
            .collect();
        fs::write(
            root.join("registries.json"),
            serde_json::json!({
                "minecraft:item": {"entries": entries},
                "minecraft:data_component_type": {"entries": components}
            })
            .to_string(),
        )
        .unwrap();
        fs::write(root.join("items.json"), "{}").unwrap();
        let mut catalog = Catalog::default();
        catalog.items.insert("demo:example".into());
        catalog.namespaces.insert("demo".into());
        catalog
            .codecs
            .insert("demo:charge".into(), "VAR_INT".into());
        fs::write(
            root.join(Catalog::FILE),
            serde_json::to_vec(&catalog).unwrap(),
        )
        .unwrap();
        let resources =
            crate::test_resources::item_data(root, DataLoadOrigin::ClientPreload).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        mod_list::set_java_native_profile(Some(JavaProfile::V1_21_1));
        let mut session = Session::connect_protocol(
            &listener.local_addr().unwrap().to_string(),
            "Probe",
            None,
            cfg::ClientInformation::new(4),
            Default::default(),
            resources,
            Some(777),
        );
        let (mut rx, mut tx) = Connection::from_stream(listener.accept().unwrap().0)
            .unwrap()
            .split();
        rx.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (id, packet) = rx.recv().unwrap();
        assert_eq!(id, 0);
        assert_eq!(Reader::new(&packet).varint().unwrap(), 767);
        assert_eq!(rx.recv().unwrap().0, 0); // hello
        let mut w = Writer::new();
        w.varint(2);
        w.uuid(1);
        w.string("Probe");
        w.varint(0);
        w.bool(true);
        tx.send(&w.data).unwrap();
        assert_eq!(rx.recv().unwrap().0, 3); // login acknowledged
        assert_eq!(rx.recv().unwrap().0, 2); // brand
        assert_eq!(rx.recv().unwrap().0, 0); // client information
        let payload = |channel: &str, data: &[u8]| CustomPayload {
            channel: channel.into(),
            data: data.to_vec(),
        };
        let custom = |channel: &str, data: &[u8]| {
            cfg::Clientbound::CustomPayload(payload(channel, data)).encode()
        };
        let mut receive = || {
            let (id, data) = rx.recv().unwrap();
            cfg::Serverbound::decode(id, &data).unwrap()
        };
        tx.send(&custom("minecraft:register", COMPLETE.as_bytes()))
            .unwrap();
        assert_eq!(
            receive(),
            cfg::Serverbound::CustomPayload(payload("minecraft:register", DIRECT.as_bytes()))
        );
        let mut data = direct_items(true);
        data.resize(data.len().next_power_of_two(), 0);
        for chunk in data.chunks(4096) {
            tx.send(&custom(DIRECT, chunk)).unwrap();
        }
        tx.send(&custom(DIRECT, &[])).unwrap();
        assert_eq!(
            receive(),
            cfg::Serverbound::CustomPayload(payload(COMPLETE, &[]))
        );
        tx.send(&cfg::Clientbound::FinishConfiguration(Empty).encode())
            .unwrap();
        assert_eq!(receive(), cfg::Serverbound::FinishConfiguration(Empty));

        let version = ServerVersion::V1_21_1;
        let mut w = Writer::new();
        w.varint(
            version
                .clientbound_id_down(State::Play, ids::clientbound::CONTAINER_SET_SLOT)
                .unwrap(),
        );
        w.u8(0);
        w.varint(0);
        w.i16(36);
        w.varint(1);
        w.varint(1333);
        w.varint(1);
        w.varint(0);
        w.varint(57);
        w.varint(300);
        tx.send(&w.data).unwrap();
        let start = Instant::now();
        let mut joined = false;
        'play: loop {
            for receipt in session.poll() {
                let (event, _credit) = receipt.into_parts();
                match event {
                    Event::Joined { registries, .. } => {
                        let entry = |name: &str, id: usize| {
                            registries
                                .fabric_registries
                                .iter()
                                .find(|(k, _)| k == name)
                                .unwrap()
                                .1[id]
                                .clone()
                        };
                        assert_eq!(entry(ITEMS, 1658), "demo:example");
                        assert_eq!(entry(COMPONENTS, 122), "demo:charge");
                        joined = true;
                    }
                    Event::Packet(packet) => {
                        if let play::Clientbound::ContainerSetSlot(slot) = *packet {
                            assert!(joined);
                            let stack = slot.item.as_ref().unwrap();
                            assert_eq!(stack.item, 1658);
                            assert_eq!(stack.added[0].0, 122);
                            session.send(play::Serverbound::SetCreativeModeSlot(
                                play::SetCreativeModeSlot {
                                    slot: slot.slot,
                                    item: slot.item,
                                },
                            ));
                            break 'play;
                        }
                    }
                    Event::DecodeError(error) => panic!("{error}"),
                    Event::Disconnected { key, .. } => panic!("disconnected: {key:?}"),
                    _ => {}
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "no play slot received"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let (id, packet) = rx.recv().unwrap();
        assert_eq!(
            Some(id),
            version.serverbound_id(State::Play, ids::serverbound::SET_CREATIVE_MODE_SLOT)
        );
        let mut r = Reader::new(&packet);
        assert_eq!(r.i16().unwrap(), 36);
        assert_eq!(r.varint().unwrap(), 1);
        assert_eq!(r.varint().unwrap(), 1333);
        assert_eq!(r.varint().unwrap(), 1);
        assert_eq!(r.varint().unwrap(), 0);
        assert_eq!(r.varint().unwrap(), 57);
        assert_eq!(r.varint().unwrap(), 300);
        assert_eq!(r.remaining(), 0);
        // After registry sync the held slot and placement must still travel
        // in order, with the 767 face, cursor and sequence encoding intact.
        session.send(play::Serverbound::SetCarriedItem(play::SetCarriedItem {
            slot: 2,
        }));
        session.send(play::Serverbound::UseItemOn(play::UseItemOn {
            hand: 0,
            pos: [0, 64, 0],
            face: 1,
            cursor: [0.25, 1.0, 0.75],
            inside: false,
            world_border: false,
            sequence: 300,
        }));
        let (id, packet) = rx.recv().unwrap();
        assert_eq!(
            Some(id),
            version.serverbound_id(State::Play, ids::serverbound::SET_CARRIED_ITEM)
        );
        assert_eq!(packet.as_slice(), &[0, 2]);
        let (id, packet) = rx.recv().unwrap();
        assert_eq!(
            Some(id),
            version.serverbound_id(State::Play, ids::serverbound::USE_ITEM_ON)
        );
        let mut r = Reader::new(&packet);
        assert_eq!(r.varint().unwrap(), 0);
        assert_eq!(r.i64().unwrap(), 64);
        assert_eq!(r.varint().unwrap(), 1);
        assert_eq!(
            [r.f32().unwrap(), r.f32().unwrap(), r.f32().unwrap()],
            [0.25, 1.0, 0.75]
        );
        assert!(!r.bool().unwrap());
        assert_eq!(r.varint().unwrap(), 300);
        assert_eq!(r.remaining(), 0);
        session.disconnect();
        mod_list::set_java_native_profile(None);
    }

    #[test]
    fn direct_sync_uses_bounded_fragments_and_a_separate_terminator() {
        let mut h = Handshake::default();
        h.use_direct_sync(true);
        assert!(h.fragment(b"early").is_err());
        assert_eq!(
            h.register(COMPLETE.as_bytes()).unwrap().data,
            DIRECT.as_bytes()
        );
        assert!(h.fragment(&[]).is_err());
        assert!(h.fragment(&vec![0; (1 << 20) + 1]).is_err());
        let data = direct_items(false);
        let names = (0..1658).map(|i| format!("minecraft:base_{i}")).collect();
        let mut local = Builtin::default();
        local
            .registries
            .insert(ITEMS.into(), Ids::from_names(names));
        for part in data.chunks(256) {
            assert!(h.fragment(part).unwrap().is_none());
        }
        assert!(h.check_server(std::path::Path::new(".")).is_err());
        let complete = h.fragment(&[]).unwrap().unwrap();
        assert_eq!(complete.as_ref(), data.as_slice());
        let mut catalog = Catalog::default();
        assert!(resolve_tables(&complete, &local, &catalog, true).is_err());
        catalog.items.insert("demo:example".into());
        let map = resolve_tables(&complete, &local, &catalog, true).unwrap();
        assert_eq!(map.tables[0].1[1658], "demo:example");
        assert_eq!(map.tables[0].1[1333], "minecraft:base_1333");
        h.registry = RegistrySync::Verified(map);
        assert!(h.direct_counts().is_some());
        assert!(h.fragment(b"again").is_err());
        assert!(Handshake::default().direct_counts().is_none());
    }

    #[test]
    fn direct_checks_every_vanilla_prefix_before_translation() {
        for section in DIRECT_NAMES.split("\n\n") {
            let key = section.lines().next().unwrap();
            let (wire, pinned) = FabricRegistry::for_key(key).unwrap().bases();
            let mut names: Vec<_> = wire_paths(key)
                .unwrap()
                .map(|p| {
                    if p.contains(':') {
                        p.to_owned()
                    } else {
                        format!("minecraft:{p}")
                    }
                })
                .collect();
            assert_eq!(names.len(), wire as usize);
            names.extend(["demo:second".to_owned(), "demo:first".to_owned()]);
            let mut local = Builtin::default();
            local.registries.insert(
                key.into(),
                Ids::from_names((0..pinned).map(|i| format!("minecraft:base_{i}")).collect()),
            );
            let check = |names| {
                let mut tables = BTreeMap::from([(
                    key.to_owned(),
                    Table {
                        optional: false,
                        names,
                    },
                )]);
                normalize_direct(&mut tables, &local, &mut FabricCounts::default())?;
                Ok::<_, Error>(tables.remove(key).unwrap().names)
            };
            let mapped = check(names.clone()).unwrap();
            assert_eq!(&mapped[pinned as usize..], &names[wire as usize..]);
            names.swap(0, 1);
            assert!(check(names.clone()).is_err());
            names.swap(0, 1);
            names[wire as usize] = "minecraft:extra".into();
            assert!(check(names.clone()).is_err());
            names.truncate(wire as usize - 1);
            assert!(check(names).is_err());
        }
    }

    #[test]
    fn direct_chain_rename_preserves_item_and_block_id_checks() {
        let mut tables = decode_tables(&direct_items(false), true).unwrap();
        let blocks = wire_paths(BLOCKS)
            .unwrap()
            .map(|p| format!("minecraft:{p}"))
            .collect();
        tables.insert(
            BLOCKS.into(),
            Table {
                optional: false,
                names: blocks,
            },
        );
        let mut local = Builtin::default();
        for (key, wire_id, pinned_id, len) in [(ITEMS, 356, 473, 1658), (BLOCKS, 309, 400, 1286)] {
            assert_eq!(tables[key].names[wire_id], "minecraft:chain");
            let mut names: Vec<_> = (0..len).map(|i| format!("minecraft:base_{i}")).collect();
            names[pinned_id] = "minecraft:iron_chain".into();
            local.registries.insert(key.into(), Ids::from_names(names));
            let remap = ServerVersion::V1_21_1.ids().unwrap().by_registry(key);
            assert_eq!(remap.up(wire_id as i32), Some(pinned_id as i32));
            assert_eq!(remap.down(pinned_id as i32), Some(wire_id as i32));
        }
        // Exercise each invalid table separately. Normalization mutates tables.
        for (key, id) in [(ITEMS, 356), (BLOCKS, 309)] {
            let mut wrong = BTreeMap::from([(
                key.to_owned(),
                Table {
                    optional: false,
                    names: tables[key].names.clone(),
                },
            )]);
            wrong.get_mut(key).unwrap().names.swap(id, id + 1);
            assert!(normalize_direct(&mut wrong, &local, &mut FabricCounts::default()).is_err());
        }
        normalize_direct(&mut tables, &local, &mut FabricCounts::default()).unwrap();
        assert_eq!(tables[ITEMS].names[473], "minecraft:iron_chain");
        assert_eq!(tables[BLOCKS].names[400], "minecraft:iron_chain");
        assert_eq!(tables[ITEMS].names[1658], "demo:example");
    }

    #[test]
    fn direct_sync_accepts_only_padding_and_complete_backing_buffer_copies() {
        let data = direct_items(false);
        let expected = &decode_tables(&data, true).unwrap()[ITEMS].names;
        let mut padded = data.clone();
        padded.resize(data.len().next_power_of_two(), 0);
        assert!(padded.len() > data.len());
        for wire in [padded.clone(), data.repeat(2), padded.repeat(3)] {
            assert_eq!(&decode_tables(&wire, true).unwrap()[ITEMS].names, expected);
        }
        assert!(decode_tables(&data[..data.len() - 1], true).is_err());
        let mut repeated = padded.repeat(2);
        repeated.pop();
        assert!(decode_tables(&repeated, true).is_err());
        repeated.push(1);
        assert!(decode_tables(&repeated, true).is_err());
        padded.push(1);
        assert!(decode_tables(&padded, true).is_err());

        let (mut legacy, _, _) = fixture(false);
        assert!(decode(&legacy).is_ok());
        legacy.push(0);
        assert!(decode(&legacy).is_err());
    }

    fn table(w: &mut Writer, key: &str, entries: &[(&str, &[(i32, &str)])]) {
        w.string(key);
        w.u8(0);
        w.varint(entries.len() as i32);
        let mut last = 0;
        for (namespace, parts) in entries {
            w.string(namespace);
            w.varint(parts.len() as i32);
            for &(id, name) in *parts {
                w.varint(id - last);
                w.varint(1);
                w.string(name);
                last = id;
            }
        }
    }

    fn fixture(reversed: bool) -> (Vec<u8>, Builtin, Catalog) {
        let mut w = Writer::new();
        w.varint(1);
        w.string("");
        w.varint(3);
        let (first, last) = if reversed {
            ("blue", "red")
        } else {
            ("red", "blue")
        };
        table(
            &mut w,
            "item",
            &[
                ("", &[(0, "air")]),
                ("one", &[(1, first), (3, last)]),
                ("two", &[(2, "other")]),
            ],
        );
        table(
            &mut w,
            "block",
            &[("", &[(0, "air")]), ("one", &[(1, first), (2, last)])],
        );
        table(
            &mut w,
            "data_component_type",
            &[("", &[(0, "test")]), ("two", &[(1, "flag")])],
        );
        let mut local = Builtin::default();
        for (key, id) in [(ITEMS, "air"), (BLOCKS, "air"), (COMPONENTS, "test")] {
            local
                .registries
                .insert(key.into(), Ids::from_names(vec![format!("minecraft:{id}")]));
        }
        let catalog = Catalog {
            namespaces: ["one", "two"].map(str::to_owned).into(),
            items: ["one:red", "one:blue", "two:other"]
                .map(str::to_owned)
                .into(),
            blocks: [
                ("one:red".to_owned(), vec![601]),
                ("one:blue".to_owned(), vec![600]),
            ]
            .into(),
            vanilla_states: 600,
            ..Catalog::default()
        };
        (w.data, local, catalog)
    }

    #[test]
    fn two_servers_can_number_the_same_mods_differently() {
        for (reversed, first, states) in [
            (false, "one:red", vec![601, 600]),
            (true, "one:blue", vec![600, 601]),
        ] {
            let (wire, local, catalog) = fixture(reversed);
            let mapping = resolve(&wire, &local, &catalog).unwrap();
            let mut remote = Dynamic::default();
            assert!(
                !Handshake {
                    registry: RegistrySync::Verified(mapping),
                    ..Default::default()
                }
                .finish(&mut remote)
                .0
            );
            let names = &remote
                .fabric_registries
                .iter()
                .find(|(key, _)| key == ITEMS)
                .unwrap()
                .1;
            assert_eq!(names[1], first);
            assert_eq!(names[2], "two:other");
            assert_eq!(remote.fabric_states, Some((600, states)));
            assert_eq!(local.get(ITEMS).unwrap().names.len(), 1);
            assert!(remote.fresh_owned_heap_bytes() > 0);
        }
    }

    #[test]
    fn remote_block_order_concatenates_complete_local_state_runs() {
        for (reversed, expected) in [
            (false, vec![603, 604, 602, 601, 600]),
            (true, vec![600, 603, 604, 602, 601]),
        ] {
            let (wire, local, mut catalog) = fixture(reversed);
            catalog
                .blocks
                .insert("one:red".into(), vec![603, 604, 602, 601]);
            let serialized = serde_json::to_vec(&catalog).unwrap();
            let restored = serde_json::from_slice(&serialized).unwrap();
            assert_eq!(
                resolve(&wire, &local, &restored).unwrap().states,
                Some((600, expected))
            );
            for invalid in [vec![], vec![599], vec![600], vec![601, 601], vec![u32::MAX]] {
                catalog.blocks.insert("one:red".into(), invalid);
                assert!(resolve(&wire, &local, &catalog).is_err());
            }
        }
    }

    #[test]
    fn non_direct_26_3_declaration_maps_vanilla_and_mod_states_from_zero() {
        use super::super::{Layouts, StateOrders};
        use horizon_mod_package::mod_list::JavaProfile;
        let vanilla = super::super::layouts::VanillaStates::from_facts(
            br#"{"states":[
                ["minecraft:air",false,false,"",{"id":"minecraft:air"}],
                ["minecraft:stone",false,false,"",{"properties":{"powered":"true"},"id":"minecraft:stone"}],
                ["minecraft:stone",false,false,"",{"properties":{"powered":"false"},"id":"minecraft:stone"}]
            ],"defaults":{}}"#,
        )
        .unwrap();
        let input = br#"{"schema":1,"protocol":777,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#;
        let (id, package) =
            super::super::state_decl::package_declaration(input, JavaProfile::V26_3).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let decl_content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let mod_path = temp.path().join("demo.hmod");
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&mod_path).unwrap());
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("horizon-mod.toml", opts).unwrap();
            zip.write_all(
                br#"id = "demo"
name = "Demo (Fabric JAR)"
version = "1.0.0"
description = "Imported from a Fabric JAR for Java Native Server"
api = "0.2"
side = "both"
capabilities = ["registries"]
"#,
            )
            .unwrap();
            zip.start_file("assets/demo/blockstates/pipe.json", opts).unwrap();
            zip.write_all(
                br#"{"variants":{"mode=a":{"model":"demo:block/pipe"},"mode=b":{"model":"demo:block/pipe"}}}"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let manifest = horizon_mod_package::Package::read(&mod_path).unwrap().manifest;
        let mut content = horizon_mod_package::Content::read(&mod_path, &manifest).unwrap();
        super::super::assets::prepare_assets(&mut content).unwrap();
        assert_eq!(content.blocks.len(), 1);
        let mods = [
            crate::mod_content::ContentMod {
                id: "demo".into(),
                content,
                jars: Vec::new(),
            },
            crate::mod_content::ContentMod {
                id,
                content: decl_content,
                jars: Vec::new(),
            },
        ];
        let layouts =
            Layouts::read_for_with_vanilla(&mods, JavaProfile::V26_3, Some(&vanilla)).unwrap();
        let mut catalog = Catalog {
            namespaces: ["demo"].map(str::to_owned).into(),
            blocks: [("demo:pipe".to_owned(), vec![5, 6])].into(),
            vanilla_states: 3,
            ..Catalog::default()
        };
        let mut orders = StateOrders::default();
        layouts.apply(&mut catalog, &mut orders);

        let mut w = Writer::new();
        w.varint(1);
        w.string("");
        w.varint(3);
        table(&mut w, "item", &[("", &[(0, "air")])]);
        table(
            &mut w,
            "block",
            &[
                ("", &[(0, "air"), (1, "stone")]),
                ("demo", &[(2, "pipe")]),
            ],
        );
        table(&mut w, "data_component_type", &[("", &[(0, "test")])]);
        let mut local = Builtin::default();
        local
            .registries
            .insert(ITEMS.into(), Ids::from_names(vec!["minecraft:air".into()]));
        local.registries.insert(
            BLOCKS.into(),
            Ids::from_names(vec!["minecraft:air".into(), "minecraft:stone".into()]),
        );
        local
            .registries
            .insert(COMPONENTS.into(), Ids::from_names(vec!["minecraft:test".into()]));
        let mapping = resolve_tables(&w.data, &local, &catalog, false).unwrap();
        assert_eq!(mapping.states, Some((0, vec![0, 1, 1, 2, 2, 5, 6])));
    }

    #[test]
    fn new_configuration_resets_the_session_tables() {
        let (wire, local, catalog) = fixture(false);
        let mut dynamic = Dynamic::default();
        let mut mapping = resolve(&wire, &local, &catalog).unwrap();
        mapping.codecs.push(Some(FabricCodec::Bool));
        let (_, codecs) = Handshake {
            registry: RegistrySync::Verified(mapping),
            ..Default::default()
        }
        .finish(&mut dynamic);
        assert_eq!(codecs, [Some(FabricCodec::Bool)]);
        assert!(dynamic.fabric_states.is_some());
        assert!(!dynamic.fabric_registries.is_empty());
        assert_eq!(Handshake::default().finish(&mut dynamic), (false, vec![]));
        assert!(dynamic.fabric_states.is_none());
        assert!(dynamic.fabric_registries.is_empty());
    }

    #[test]
    fn passive_component_readers_are_session_local_and_bounded() {
        use horizon_protocol::{
            buf::Codec,
            item::{Component, DelimitedSlot, Slot},
        };
        let base = component::NAMES.len() as i32;
        let mut types = Writer::new();
        types.varint(1);
        types.string("");
        types.varint(1);
        let vanilla: Vec<_> = component::NAMES
            .iter()
            .enumerate()
            .map(|(i, name)| (i as i32, name.strip_prefix("minecraft:").unwrap_or(name)))
            .collect();
        table(
            &mut types,
            "data_component_type",
            &[
                ("", &vanilla),
                (
                    "demo",
                    &[
                        (base, "flag"),
                        (base + 1, "count"),
                        (base + 2, "text"),
                        (base + 3, "positions"),
                        (base + 4, "unknown"),
                    ],
                ),
            ],
        );
        let catalog = Catalog {
            namespaces: ["demo".to_owned()].into(),
            codecs: [
                ("flag", "BOOL"),
                ("count", "VAR_INT"),
                ("text", "STRING_UTF8"),
                ("positions", "BLOCK_POS_LIST"),
                ("unknown", "CUSTOM_STREAM"),
            ]
            .map(|(k, v)| (format!("demo:{k}"), v.to_string()))
            .into(),
            ..Default::default()
        };
        let mut local = Builtin::default();
        local.registries.insert(
            COMPONENTS.into(),
            Ids::from_names(component::NAMES.iter().map(|s| s.to_string()).collect()),
        );
        let resolved = resolve(&types.data, &local, &catalog).unwrap();
        let codecs = &resolved.codecs;
        assert_eq!(codecs.len(), 5);
        assert!(codecs[4].is_none());
        let mut w = Writer::new();
        w.varint(1);
        w.varint(2);
        w.varint(5);
        w.varint(0);
        w.varint(base);
        w.bool(true);
        w.varint(base + 1);
        w.varint(-291);
        w.varint(base + 2);
        w.string("demo:entry");
        w.varint(base + 3);
        w.varint(2);
        w.i64(9);
        w.i64(-3);
        w.varint(component::DAMAGE);
        w.varint(7);
        assert!(Slot::read(&mut Reader::new(&w.data)).is_err());
        for end in 0..w.data.len() {
            assert!(Slot::read(&mut Reader::new(&w.data[..end]).with_fabric(codecs)).is_err());
        }
        let mut r = Reader::new(&w.data).with_fabric(codecs);
        let stack = Slot::read(&mut r).unwrap();
        assert_eq!(r.remaining(), 0);
        assert_eq!(
            stack.as_ref().unwrap().added[4],
            (component::DAMAGE, Component::Int(7))
        );
        let saved = stack.as_ref().unwrap();
        let (cached, removed) =
            horizon_protocol::item::WirePatch::decode(saved.wire.0.as_deref().unwrap()).unwrap();
        assert_eq!(cached, saved.added);
        assert_eq!(removed, saved.removed);
        let mut out = Writer::new();
        DelimitedSlot::write(&stack, &mut out);
        let mut r = Reader::new(&out.data).with_fabric(codecs);
        assert_eq!(DelimitedSlot::read(&mut r).unwrap(), stack);
        assert_eq!(r.remaining(), 0);
        let mut huge = Writer::new();
        for n in [1, 2, 1, 0, base + 3, 4097] {
            huge.varint(n);
        }
        assert!(Slot::read(&mut Reader::new(&huge.data).with_fabric(codecs)).is_err());
    }

    #[test]
    fn no_partial_install_on_missing_assets_truncation_or_invalid_ids() {
        let (wire, local, mut catalog) = fixture(false);
        for i in 0..wire.len() {
            assert!(resolve(&wire[..i], &local, &catalog).is_err());
        }
        let mut extra = wire.clone();
        extra.push(0);
        assert!(resolve(&extra, &local, &catalog).is_err());
        catalog.items.remove("two:other");
        assert!(resolve(&wire, &local, &catalog).is_err());
        let (_, _, mut catalog) = fixture(false);
        catalog.blocks.remove("one:blue");
        assert!(resolve(&wire, &local, &catalog).is_err());
        for pair in [
            [(0, "x"), (0, "y")],
            [(0, "x"), (1, "x")],
            [(0, "x"), (2, "y")],
            [(0, "x"), (-1, "y")],
            [(0, "x"), (i32::MAX, "y")],
            [(0, "x"), (1, "../bad")],
        ] {
            let mut w = Writer::new();
            w.varint(1);
            w.string("");
            w.varint(1);
            table(&mut w, "item", &[("one", &pair)]);
            assert!(decode(&w.data).is_err(), "{pair:?}");
        }
    }

    #[test]
    fn flags_names_and_total_budget_are_checked() {
        let mut w = Writer::new();
        w.varint(1);
        w.string("addon");
        w.varint(1);
        w.string("sounds");
        let flag = w.data.len();
        w.u8(1);
        w.varint(1);
        w.string("other");
        w.varint(1);
        w.varint(0);
        w.varint(1);
        w.string("a/b");
        assert!(resolve(&w.data, &Builtin::default(), &Catalog::default()).is_ok());
        w.data[flag] = 0;
        assert!(resolve(&w.data, &Builtin::default(), &Catalog::default()).is_err());
        w.data[flag] = 2;
        assert!(decode(&w.data).is_err());
        assert!(decode(&vec![0; (1 << 20) + 1]).is_err());
    }
}
