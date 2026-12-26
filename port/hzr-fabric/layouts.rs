//! Reconcile a local Java state definition with a model's selectors. A server
//! only numbers blocks. State IDs are the concatenation of their state spaces.
use super::{Catalog, StateOrders, behavior, registry, state_decl, states};
use crate::mod_content::ContentMod;
use horizon_mod_package::content::Block;
use horizon_protocol::adapter::{
    ServerVersion,
    ids::{FabricCounts, FabricRegistry, Remap},
};
use hzr_export_models::block_states::Scan;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[cfg(test)]
const TEST_VANILLA: &str = include_str!("vanilla-states-1.21.1.txt");
pub(super) const REPORT: &str = "/nclr/state_report.json";
pub(super) type Domains = BTreeMap<String, Vec<String>>;

#[derive(Clone, Default)]
pub(super) struct VanillaStates {
    blocks: BTreeMap<String, Domains>,
    rows: Vec<(String, Domains)>,
}

impl VanillaStates {
    pub(super) fn from_facts(bytes: &[u8]) -> Result<Self, String> {
        let root: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| format!("无法读取原版 facts.json: {e}"))?;
        let rows = root
            .get("states")
            .and_then(serde_json::Value::as_array)
            .ok_or("facts.json 缺少 states")?;
        if rows.len() > crate::mod_content::MAX_STATES as usize {
            return Err("facts.json 的方块状态过多".into());
        }
        let mut result = Self::default();
        let mut closed = BTreeSet::new();
        let mut previous = None;
        for row in rows {
            let values = row.as_array().ok_or("facts.json 的状态行无效")?;
            let name = values
                .first()
                .and_then(serde_json::Value::as_str)
                .ok_or("facts.json 的状态行缺少方块名")?;
            if previous != Some(name) && !closed.insert(name.to_owned()) {
                return Err(format!("facts.json 中方块 {name} 的状态行不连续"));
            }
            previous = Some(name);
            let detail = values
                .get(4)
                .and_then(serde_json::Value::as_object)
                .ok_or("facts.json 的状态行缺少 detail")?;
            let mut properties = Domains::new();
            if let Some(object) = detail.get("properties") {
                let object = object
                    .as_object()
                    .ok_or("facts.json 的 properties 不是对象")?;
                for (key, value) in object {
                    let value = value.as_str().ok_or("facts.json 的状态属性值不是字符串")?;
                    properties
                        .entry(key.clone())
                        .or_default()
                        .push(value.to_owned());
                }
            }
            result.rows.push((name.to_owned(), properties.clone()));
            let entry = result.blocks.entry(name.to_owned()).or_default();
            for (key, value) in properties {
                let values = entry.entry(key).or_default();
                if !values.contains(&value[0]) {
                    values.push(value[0].clone());
                }
            }
        }
        result.check_order()?;
        Ok(result)
    }

    fn check_order(&self) -> Result<(), String> {
        for (name, domains) in &self.blocks {
            if size(domains).is_none() {
                return Err(format!("facts.json 的原版状态声明无效 {name}"));
            }
        }
        for group in self.rows.chunk_by(|a, b| a.0 == b.0) {
            let name = group.first().map(|(name, _)| name.as_str()).unwrap();
            let expected = self
                .blocks
                .get(name)
                .ok_or("facts.json 的状态行缺少方块声明")?;
            if group.len() != size(expected).ok_or("facts.json 的状态空间无效")? {
                return Err(format!("facts.json 的方块 {name} 状态数量不匹配"));
            }
            for (index, (_, actual)) in group.iter().enumerate() {
                let mut stride = group.len();
                let mut expected_row = Domains::new();
                for (key, values) in expected {
                    stride /= values.len();
                    expected_row.insert(
                        key.clone(),
                        vec![values[(index / stride) % values.len()].clone()],
                    );
                }
                if actual != &expected_row {
                    return Err(format!("facts.json 的 {name} 状态行顺序不是属性笛卡尔积"));
                }
            }
        }
        Ok(())
    }

    fn from_base(base: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(base.join("facts.json"))
            .map_err(|e| format!("无法读取原版 facts.json: {e}"))?;
        Self::from_facts(&bytes)?.protocol_baseline()
    }

    // 26.3 keeps the pinned state table, so its facts rows already are the
    // pinned 26.3 state IDs. A declaration patches those domains directly.
    fn from_base_pinned(base: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(base.join("facts.json"))
            .map_err(|e| format!("无法读取原版 facts.json: {e}"))?;
        let vanilla = Self::from_facts(&bytes)?;
        if vanilla.rows.len() != FabricRegistry::State.bases().1 as usize {
            return Err("基础资源与版本适配表的状态总数不一致".into());
        }
        if vanilla.blocks.keys().any(|name| !name.starts_with("minecraft:")) {
            return Err("facts.json 包含非原版方块".into());
        }
        Ok(vanilla)
    }

    // Both launch profiles share the pinned engine's facts. State reports use
    // Java protocol order, including blocks renamed or reordered since then.
    // Resolve both registries independently and require them to agree.
    fn protocol_baseline(self) -> Result<Self, String> {
        let ids = ServerVersion::V1_21_1.ids().ok_or("缺少 Java 版本适配表")?;
        let (wire, pinned) = ids.states;
        if self.rows.len() != pinned as usize {
            return Err("基础资源与版本适配表的状态总数不一致".into());
        }
        let unscoped = |m| match m {
            Remap::Fabric(base, _) => *base,
            other => other,
        };
        let blocks = unscoped(ids.block);
        let states = unscoped(ids.block_state);
        let pinned_names: Vec<_> = self
            .rows
            .chunk_by(|a, b| a.0 == b.0)
            .map(|g| g[0].0.as_str())
            .collect();
        let mut names = registry::wire_paths("minecraft:block")
            .ok_or("缺少协议方块名")?
            .enumerate();
        let mut result = Self::default();
        let mut previous = None;
        let mut name = String::new();
        for old in 0..wire {
            let index = states.up(old as i32).ok_or("原版状态缺少版本映射")?;
            let (source, props) = self.rows.get(index as usize).ok_or("原版状态映射越界")?;
            if previous != Some(source) {
                let (id, path) = names.next().ok_or("原版方块分组过多")?;
                let block = blocks.up(id as i32).ok_or("原版方块缺少版本映射")?;
                if pinned_names.get(block as usize).copied() != Some(source.as_str()) {
                    return Err(format!("原版方块与状态映射不一致 {source}"));
                }
                name = format!("minecraft:{path}");
                previous = Some(source);
            }
            let domains = result.blocks.entry(name.clone()).or_default();
            for (key, values) in props {
                let order = domains.entry(key.clone()).or_default();
                if !order.contains(&values[0]) {
                    order.push(values[0].clone());
                }
            }
            result.rows.push((name.clone(), props.clone()));
        }
        if names.next().is_some() {
            return Err("原版方块分组不完整".into());
        }
        result.check_order()?;
        Ok(result)
    }

    #[cfg(test)]
    fn baseline_mapping(&self) -> Result<Vec<i32>, String> {
        let count = i32::try_from(self.rows.len()).map_err(|_| "原版状态数量超限")?;
        Ok((0..count).collect())
    }

    #[cfg(test)]
    fn test_embedded() -> Self {
        let (fields, rows) = TEST_VANILLA.split_once("\n\n").unwrap();
        let mut result = Self::default();
        let _ = fields;
        for line in rows.lines() {
            let mut parts = line.split_ascii_whitespace();
            let name = parts.next().unwrap().to_owned();
            let domains: Domains = parts.map(vanilla_property).collect();
            result.rows.extend(std::iter::repeat_n(
                (name.clone(), domains.clone()),
                size(&domains).unwrap(),
            ));
            result.blocks.insert(name, domains);
        }
        result
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    blocks: BTreeMap<String, Domains>,
    protocol: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<String>,
}

// A user may supply the trusted Java client's StateReport TSV directly.
// Preserve only its validated identifiers and ordered domains in the HMOD.
// Never load code, class paths, or file names from this input.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn package_report(bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    if bytes.len() > 2 << 20 {
        return Err("状态表文件不能超过 2 MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "状态表需要 UTF-8 编码")?;
    let mut blocks = BTreeMap::new();
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let bad = || format!("第 {} 行的状态声明无效，请检查客户端导出文件", n + 1);
        let mut parts = line.split('\t');
        let id = parts.next().ok_or_else(bad)?;
        let _class = parts.next().ok_or_else(bad)?;
        let count: usize = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let fields = parts.next().ok_or_else(bad)?;
        if n >= 65536 || id.len() > 321 || fields.len() > 32768 || parts.next().is_some() {
            return Err(bad());
        }
        let mut props = Domains::new();
        for item in fields.split_ascii_whitespace() {
            let (key, values) = item.split_once('=').ok_or_else(bad)?;
            if props.len() >= states::MAX_PROPERTIES
                || props
                    .last_key_value()
                    .is_some_and(|(k, _)| k.as_str() >= key)
            {
                return Err(bad());
            }
            props.insert(
                key.to_owned(),
                values
                    .split(',')
                    .take(states::MAX_VALUES + 1)
                    .map(str::to_owned)
                    .collect(),
            );
        }
        if size(&props) != Some(count) || blocks.insert(id.to_owned(), props).is_some() {
            return Err(bad());
        }
    }
    let report = Report {
        blocks,
        protocol: 767,
        sources: vec![],
    };
    report.validate()?;
    report.check_prefix()?;
    let data = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    if data.len() > 1 << 20 {
        return Err("状态声明超过 1 MiB".into());
    }
    let hash = format!("{:x}", Sha256::digest(&data));
    let id = format!("state_report_{}", &hash[..12]);
    let mut package = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest = format!(
        r#"id = "{id}"
name = "Block state report (Fabric JAR)"
version = "1.0.0"
description = "Imported from a Fabric JAR state report (1.21.1)"
api = "0.2"
side = "both"
capabilities = ["registries"]
"#
    );
    package
        .start_file("horizon-mod.toml", opts)
        .map_err(|e| e.to_string())?;
    package
        .write_all(manifest.as_bytes())
        .map_err(|e| e.to_string())?;
    package
        .start_file(format!("assets/{id}{REPORT}"), opts)
        .map_err(|e| e.to_string())?;
    package.write_all(&data).map_err(|e| e.to_string())?;
    let output = package.finish().map_err(|e| e.to_string())?.into_inner();
    horizon_mod_package::Package::read_stream(Cursor::new(&output))?;
    Ok((id, output))
}

fn default_pinned() -> usize {
    FabricRegistry::State.bases().0 as usize
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Mapping {
    // Only the unmodified version adapter knows how to translate a vanilla
    // state. Supply its input ordinal even for blocks changed by mixins.
    vanilla: Vec<i32>,
    expected: BTreeSet<String>,
    // Wire ordinal -> rendered ordinal for model-independent axes.
    projection: BTreeMap<String, Vec<u16>>,
    // Number of pinned states the vanilla mapping covers: the 1.21.1 wire
    // table (26684) or the pinned 26.3 table (35723).
    #[serde(default = "default_pinned")]
    pinned: usize,
    #[serde(default)]
    state_hook: Option<String>,
    #[serde(default)]
    generated: bool,
    #[serde(default)]
    unresolved_hooks: BTreeMap<String, String>,
}

impl Mapping {
    pub(super) fn prefix_len(&self) -> usize {
        self.vanilla.len()
    }

    pub(super) fn check_blocks(&self, blocks: &BTreeMap<String, Vec<u32>>) -> Result<(), String> {
        for id in self.expected.iter().chain(self.projection.keys()) {
            if let Some(indices) = self.projection.get(id) {
                let n = blocks.get(id).map_or(0, Vec::len);
                if indices.is_empty()
                    || indices.len() > states::MAX_STATES_PER_BLOCK
                    || indices.iter().any(|&v| usize::from(v) >= n)
                {
                    return Err(format!("状态报告中的 {id} 投影无效"));
                }
            }
            if !blocks.contains_key(id) {
                return Err(format!(
                    "状态报告中的 {id} 缺少可验证的本地状态，请核对已启用的 JAR"
                ));
            }
        }
        Ok(())
    }

    pub(super) fn verify(&self, names: &[String], counts: &mut FabricCounts) -> Result<(), String> {
        self.verify_names(names)?;
        self.verify_prefix(counts)
    }

    pub(super) fn verify_names(&self, names: &[String]) -> Result<(), String> {
        if !self.unresolved_hooks.is_empty() {
            let active: BTreeSet<_> = names.iter().collect();
            if let Some((_, reason)) = self
                .unresolved_hooks
                .iter()
                .find(|(id, _)| id.starts_with("minecraft:") || active.contains(*id))
            {
                return Err(reason.clone());
            }
        }
        if self.vanilla.is_empty() {
            if let Some(owner) = &self.state_hook {
                log::warn!(
                    "Fabric state baseline is unavailable for {owner}; continuing with the native adapter and retaining the state-hook warning"
                );
            }
            return Ok(());
        }
        if !self.generated
            && (names.len() != self.expected.len()
                || names.iter().any(|b| !self.expected.contains(b)))
        {
            let detail = names
                .iter()
                .find(|b| !self.expected.contains(*b))
                .or_else(|| self.expected.iter().find(|b| !names.contains(b)));
            return Err(format!(
                "方块状态映射与服务器不符，请更新或停用状态报告或声明 ({})",
                detail.map_or("数量不同", String::as_str)
            ));
        }
        Ok(())
    }

    pub(super) fn verify_prefix(&self, counts: &mut FabricCounts) -> Result<(), String> {
        if self.vanilla.is_empty() {
            return Ok(());
        }
        if !counts.state_prefix_for(&self.vanilla, self.pinned) {
            return Err("原版方块状态映射无效".into());
        }
        Ok(())
    }

    // 26.3 maps its wire states directly to the pinned 26.3 table, so the
    // server's block table starts at zero and covers every vanilla state.
    // The 1.21.1 mapping targets the old wire table and is applied by the
    // version adapter instead.
    pub(super) fn state_table(&self) -> Option<(u32, Vec<u32>)> {
        (self.pinned != FabricRegistry::State.bases().0 as usize && !self.vanilla.is_empty())
            .then(|| (0, self.vanilla.iter().map(|&id| id as u32).collect()))
    }

    pub(super) fn append(&self, id: &str, local: &[u32], out: &mut Vec<u32>) -> Result<(), String> {
        let projection = self.projection.get(id);
        let n = projection.map_or(local.len(), Vec::len);
        if n == 0
            || n > states::MAX_STATES_PER_BLOCK
            || out.len() + n > crate::mod_content::MAX_STATES as usize
        {
            return Err(format!("方块 {id} 的状态数量超限"));
        }
        if let Some(indices) = projection {
            let mut seen = vec![false; local.len()];
            for &i in indices {
                let i = usize::from(i);
                out.push(
                    *local
                        .get(i)
                        .ok_or_else(|| format!("方块 {id} 的状态投影越界"))?,
                );
                seen[i] = true;
            }
            if seen.contains(&false) {
                return Err(format!("方块 {id} 的状态投影不完整"));
            }
        } else {
            out.extend_from_slice(local);
        }
        Ok(())
    }
}

pub(super) fn size(domains: &Domains) -> Option<usize> {
    if domains.len() > states::MAX_PROPERTIES {
        return None;
    }
    let mut count = 1usize;
    for (key, values) in domains {
        if !states::token(key)
            || !(2..=states::MAX_VALUES).contains(&values.len())
            || values.iter().any(|v| !states::token(v))
            || values.iter().collect::<BTreeSet<_>>().len() != values.len()
        {
            return None;
        }
        count = count.checked_mul(values.len())?;
        if count > states::MAX_STATES_PER_BLOCK {
            return None;
        }
    }
    Some(count)
}

// The inputs are ordered by property name. Dropping an axis does not drop
// its wire stride. A mod can also extend a vanilla integer interval. Values
// beyond its endpoints use the endpoint model, never a neighbouring block.
fn project(wire: &Domains, model: &Domains) -> Option<Vec<u16>> {
    let count = size(wire)?;
    let local_count = size(model)?;
    if model.keys().any(|k| !wire.contains_key(k)) {
        return None;
    }
    let mut indices = vec![0usize; count];
    let mut stride = count;
    for (key, values) in wire {
        stride /= values.len();
        let Some(local) = model.get(key) else {
            continue;
        };
        if !local.iter().all(|v| values.contains(v)) {
            return None;
        }
        let digits: Vec<_> = values
            .iter()
            .map(|v| {
                local.iter().position(|s| s == v).or_else(|| {
                    let i = v.parse::<u32>().ok()?;
                    let lo = local.first()?.parse::<u32>().ok()?;
                    let hi = local.last()?.parse::<u32>().ok()?;
                    if i < lo {
                        Some(0)
                    } else if i > hi {
                        Some(local.len() - 1)
                    } else {
                        None
                    }
                })
            })
            .collect::<Option<_>>()?;
        for (n, index) in indices.iter_mut().enumerate() {
            *index = *index * local.len() + digits[n / stride % values.len()];
        }
    }
    (indices.iter().all(|&n| n < local_count))
        .then(|| indices.into_iter().map(|n| n as u16).collect())
}

#[cfg(test)]
fn vanilla_property(token: &str) -> (String, Vec<String>) {
    let (key, values) = token.split_once('=').unwrap();
    (
        key.to_owned(),
        values.split(',').map(str::to_owned).collect(),
    )
}

impl Report {
    fn check_prefix(&self) -> Result<(), String> {
        let mut vanilla = self
            .blocks
            .keys()
            .filter(|k| k.starts_with("minecraft:"))
            .count();
        for path in registry::wire_paths("minecraft:block").ok_or("缺少协议方块名")? {
            if !self.blocks.contains_key(&format!("minecraft:{path}")) {
                return Err(format!(
                    "状态报告缺少原版方块 minecraft:{path}，请导入完整的 1.21.1 导出文件"
                ));
            }
            vanilla -= 1;
        }
        if vanilla != 0 {
            return Err("状态报告包含其他版本的原版方块".into());
        }
        Ok(())
    }

    fn check_sources(&self, mods: &[ContentMod]) -> Result<(), String> {
        if self.sources.is_empty() {
            return Ok(());
        }
        let mut hashes: Vec<_> = mods
            .iter()
            .filter(|m| m.content.jar_profile && !is_report(m))
            .map(super::semantic::source_hash)
            .collect();
        hashes.sort_unstable();
        if hashes != self.sources {
            return Err("状态报告与已启用的原始 JAR 指纹不匹配，请核对模组版本并重新导出".into());
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.protocol != 767 || self.blocks.len() > 65536 {
            return Err("无效的 1.21.1 方块状态报告".into());
        }
        if self.sources.len() > 1024
            || self.sources.windows(2).any(|w| w[0] >= w[1])
            || self
                .sources
                .iter()
                .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("状态报告的 JAR 指纹无效".into());
        }
        let mut total = 0usize;
        for (id, props) in &self.blocks {
            let Some((ns, path)) = id.split_once(':') else {
                return Err("无效的方块标识".into());
            };
            if !registry::valid_part(ns, false) || !registry::valid_part(path, true) {
                return Err("无效的方块标识".into());
            }
            total += size(props).ok_or_else(|| format!("无效的方块状态声明 {id}"))?;
        }
        if total > crate::mod_content::MAX_STATES as usize {
            return Err("方块状态报告过大".into());
        }
        Ok(())
    }

    fn mapping(&self, vanilla: &VanillaStates) -> Result<Mapping, String> {
        self.validate()?;
        compute_mapping(&self.blocks, vanilla)
    }
}

// Both a full client export and a local declaration resolve vanilla blocks
// against the same facts table. A declaration may only patch some vanilla
// blocks; the untouched ones keep their exact facts domains.
fn compute_mapping(
    blocks: &BTreeMap<String, Domains>,
    vanilla: &VanillaStates,
) -> Result<Mapping, String> {
    let mut mapping = Mapping::default();
    for id in blocks.keys() {
        if id.split_once(':').is_some_and(|(ns, _)| ns != "minecraft") {
            mapping.expected.insert(id.clone());
        }
    }
    let mut start = 0;
    if vanilla.blocks.len() + mapping.expected.len() != blocks.len() {
        return Err("方块状态映射的原版条目数量无效".into());
    }
    for group in vanilla.rows.chunk_by(|a, b| a.0 == b.0) {
        let name = group.first().map(|(name, _)| name.as_str()).unwrap();
        let base = vanilla
            .blocks
            .get(name)
            .ok_or_else(|| format!("原版状态 facts 缺少 {name}"))?;
        if group.len() != size(base).ok_or_else(|| format!("原版状态 facts 无效 {name}"))? {
            return Err(format!("原版状态 facts 的 {name} 数量不匹配"));
        }
        let map = blocks
            .get(name)
            .and_then(|wire| project(wire, base))
            .ok_or_else(|| format!("方块状态映射与原版 {name} 不兼容"))?;
        mapping
            .vanilla
            .extend(map.into_iter().map(|i| start + i32::from(i)));
        start += group.len() as i32;
    }
    mapping.pinned = vanilla.rows.len();
    Ok(mapping)
}

// The pinned vanilla table must stay fully reachable, so a declaration may
// add properties or reorder/extend values but never drop a property or a
// base value.
fn patch_vanilla(
    vanilla: &VanillaStates,
    decl: &state_decl::Declaration,
) -> Result<BTreeMap<String, Domains>, String> {
    let mut blocks = vanilla.blocks.clone();
    let mut total = vanilla.rows.len();
    for (id, patch) in &decl.blocks {
        let Some(base) = blocks.get(id) else {
            continue;
        };
        let patched = patch.apply(id, base)?;
        if base.iter().any(|(key, values)| {
            patched
                .get(key)
                .is_none_or(|next| values.iter().any(|v| !next.contains(v)))
        }) {
            return Err(format!("状态声明不能删除原版方块 {id} 的属性或取值"));
        }
        let base_size = size(base).ok_or("原版状态 facts 无效")?;
        let patched_size = size(&patched).ok_or("方块状态声明的状态空间无效")?;
        total = total
            .checked_sub(base_size)
            .and_then(|n| n.checked_add(patched_size))
            .ok_or("方块状态声明过大")?;
        if total > crate::mod_content::MAX_STATES as usize {
            return Err("方块状态声明过大".into());
        }
        blocks.insert(id.clone(), patched);
    }
    Ok(blocks)
}

fn read_declaration<'a>(
    jars: impl Iterator<Item = &'a ContentMod>,
    profile: horizon_mod_package::mod_list::JavaProfile,
) -> Result<Option<state_decl::Declaration>, String> {
    let mut declaration = None;
    for m in jars {
        let file = format!("assets/{}{}", m.id, state_decl::FILE);
        if m.content.files.binary_search(&file).is_err() {
            continue;
        }
        if declaration.is_some() {
            return Err("只能启用一份 Fabric 方块状态声明".into());
        }
        let data = m.content.file(&file)?;
        if data.len() > state_decl::MAX_FILE {
            return Err("方块状态声明过大".into());
        }
        let hash = format!("{:x}", Sha256::digest(&data));
        if m.id != format!("{}{}", state_decl::PREFIX, &hash[..12])
            || m.content.files.len() != 1
            || !m.content.blocks.is_empty()
            || !m.content.items.is_empty()
        {
            return Err("方块状态声明的包标识或内容不符".into());
        }
        let parsed: state_decl::Declaration =
            serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        parsed.validate(profile)?;
        declaration = Some(parsed);
    }
    Ok(declaration)
}

fn resource_domains(b: &Block) -> Domains {
    b.state_properties
        .iter()
        .map(|(key, property)| {
            (
                key.clone(),
                property.values().into_iter().map(str::to_owned).collect(),
            )
        })
        .collect()
}

pub(super) fn is_report(m: &ContentMod) -> bool {
    m.content.files.iter().any(|p| p.ends_with(REPORT))
}

fn read_report(m: &ContentMod) -> Result<Report, String> {
    let file = format!("assets/{}{REPORT}", m.id);
    if !m.content.jar_assets_only
        || m.content.files.as_slice() != [file.as_str()]
        || !m.content.blocks.is_empty()
        || !m.content.items.is_empty()
    {
        return Err("状态报告只能包含一份本包的状态声明".into());
    }
    let data = m.content.file(&file)?;
    if data.len() > 1 << 20 {
        return Err("方块状态报告过大".into());
    }
    let hash = format!("{:x}", Sha256::digest(&data));
    if m.id != format!("state_report_{}", &hash[..12]) {
        return Err("方块状态报告的包标识或内容不符".into());
    }
    let report: Report = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    report.validate()?;
    report.check_prefix()?;
    Ok(report)
}

#[derive(Default)]
pub(crate) struct Layouts {
    blocks: BTreeMap<String, Block>,
    orders: BTreeMap<String, Domains>,
    mapping: Mapping,
    report: bool,
    declaration: bool,
    pub(super) local: super::local_states::Local,
    pub(super) behavior: behavior::Tables,
}

impl Layouts {
    pub(super) fn prefix_len(&self) -> usize {
        self.mapping.prefix_len()
    }
    pub(super) fn has_report(&self) -> bool {
        self.report
    }

    pub(super) fn has_declaration(&self) -> bool {
        self.declaration
    }
    pub(super) fn has_state_hooks(&self) -> bool {
        self.mapping.state_hook.is_some()
    }

    pub(super) fn declared(&self, id: &str) -> bool {
        self.orders.contains_key(id)
    }

    pub(crate) fn extra(&self, id: &str) -> Option<&behavior::Extra> {
        self.behavior.extras.get(id)
    }
    pub(crate) fn lights(&self) -> &BTreeMap<String, Option<(u8, bool)>> {
        &self.behavior.lights
    }

    pub(crate) fn block(&self, id: &str) -> Option<&Block> {
        self.blocks.get(id)
    }

    pub(crate) fn apply(&self, catalog: &mut Catalog, orders: &mut StateOrders) {
        orders.declared.clone_from(&self.orders);
        catalog.layout = self.mapping.clone();
    }

    // 26.3 maps its wire states directly to the pinned 26.3 table. A
    // declaration may patch vanilla blocks too; the patched domains feed the
    // same block layout and state-order path the 1.21.1 declaration uses.
    fn apply_26_3_declarations(
        &mut self,
        mods: &[ContentMod],
        vanilla: Option<&VanillaStates>,
    ) -> Result<(), String> {
        use horizon_mod_package::mod_list::JavaProfile;
        let jars = || mods.iter().filter(|m| m.content.jar_assets_only);
        let Some(decl) = read_declaration(jars(), JavaProfile::V26_3)? else {
            return Ok(());
        };
        let local_blocks: BTreeSet<String> = jars()
            .filter(|m| !m.content.blocks.is_empty())
            .flat_map(|m| m.content.blocks.iter().map(|b| b.id.clone()))
            .collect();
        for id in decl.blocks.keys() {
            if id.starts_with("minecraft:") {
                let Some(vanilla) = vanilla else {
                    return Err("方块状态声明修改原版方块，需要完整资源目录".into());
                };
                if !vanilla.blocks.contains_key(id) {
                    return Err(format!("状态声明引用了未知的原版方块 {id}"));
                }
            } else if !local_blocks.contains(id) {
                return Err(format!("状态声明引用了未启用的方块 {id}"));
            }
        }
        if let Some(vanilla) = vanilla {
            let mut blocks = patch_vanilla(vanilla, &decl)?;
            for id in &local_blocks {
                blocks.entry(id.clone()).or_default();
            }
            self.mapping = compute_mapping(&blocks, vanilla)?;
        }
        for m in jars().filter(|m| !m.content.blocks.is_empty()) {
            let mut reader = m.content.reader()?;
            let mut budget = states::MAX_STATES_PER_JAR * 4;
            for b in &m.content.blocks {
                let base = resource_domains(b);
                let patch = decl.blocks.get(&b.id);
                let layout = match patch {
                    Some(patch) => patch.apply(&b.id, &base)?,
                    None => base,
                };
                let n = size(&layout)
                    .ok_or_else(|| format!("Invalid Fabric state space for {}", b.id))?;
                budget = budget
                    .checked_sub(n)
                    .ok_or_else(|| format!("方块 {} 的状态数量超限", b.id))?;
                if patch.is_none() {
                    continue;
                }
                let (ns, path) = b.id.split_once(':').ok_or("Invalid Fabric block name")?;
                let bytes = reader.read(&format!("assets/{ns}/blockstates/{path}.json"))?;
                let mut block = b.clone();
                block.state_properties = states::infer_declared(&bytes, Some(&layout))
                    .ok_or_else(|| format!("方块 {} 的模型与状态声明不符", b.id))?
                    .0;
                self.orders.insert(b.id.clone(), layout);
                self.blocks.insert(b.id.clone(), block);
            }
        }
        self.declaration = true;
        Ok(())
    }

    pub(crate) fn read_with_base(base: &Path, mods: &[ContentMod]) -> Result<Self, String> {
        let Some(profile) = horizon_mod_package::mod_list::java_native_profile() else {
            return Ok(Self::default());
        };
        Self::read_for_base(mods, profile, base)
    }

    pub(super) fn read_for_base(
        mods: &[ContentMod],
        profile: horizon_mod_package::mod_list::JavaProfile,
        base: &Path,
    ) -> Result<Self, String> {
        use horizon_mod_package::mod_list::JavaProfile;
        let has_declaration = mods.iter().any(|m| {
            m.content
                .files
                .iter()
                .any(|path| path.ends_with(state_decl::FILE))
        });
        let has_content = mods.iter().any(|m| {
            !m.content.blocks.is_empty()
                || m.content
                    .files
                    .iter()
                    .any(|path| path.ends_with(REPORT) || path.ends_with(state_decl::FILE))
        });
        match profile {
            JavaProfile::V1_21_1 if has_content => {
                let vanilla = VanillaStates::from_base(base)?;
                Self::read_for_with_vanilla(mods, profile, Some(&vanilla))
            }
            JavaProfile::V26_3 if has_declaration => {
                let vanilla = VanillaStates::from_base_pinned(base)?;
                Self::read_for_with_vanilla(mods, profile, Some(&vanilla))
            }
            _ => Self::read_for(mods, profile),
        }
    }

    pub(super) fn read_for(
        mods: &[ContentMod],
        profile: horizon_mod_package::mod_list::JavaProfile,
    ) -> Result<Self, String> {
        Self::read_for_with_vanilla(mods, profile, None)
    }

    pub(super) fn read_for_with_vanilla(
        mods: &[ContentMod],
        profile: horizon_mod_package::mod_list::JavaProfile,
        vanilla: Option<&VanillaStates>,
    ) -> Result<Self, String> {
        use horizon_mod_package::mod_list::JavaProfile;
        let mut result = Self::default();
        if profile != JavaProfile::V1_21_1 {
            result.behavior.items(mods, &BTreeMap::new());
            if profile == JavaProfile::V26_3 {
                result.apply_26_3_declarations(mods, vanilla)?;
            }
            return Ok(result);
        }
        let jars = || mods.iter().filter(|m| m.content.jar_assets_only);
        let mut report = None;
        for m in jars().filter(|m| is_report(m)) {
            if report.is_some() {
                return Err("只能启用一份 Fabric 方块状态报告".into());
            }
            let parsed = read_report(m)?;
            parsed.check_sources(mods)?;
            let ids: BTreeSet<_> = jars()
                .flat_map(|m| &m.content.blocks)
                .map(|b| b.id.as_str())
                .collect();
            if let Some(id) = parsed
                .blocks
                .keys()
                .find(|id| !id.starts_with("minecraft:") && !ids.contains(id.as_str()))
            {
                return Err(format!("状态报告与已启用的方块集合不符，缺少 {id}"));
            }
            if let Some(vanilla) = vanilla {
                result.mapping = parsed.mapping(vanilla)?;
            }
            result.report = true;
            report = Some(parsed);
        }
        let declaration = read_declaration(jars(), profile)?;
        if report.is_some() && declaration.is_some() {
            return Err("方块状态声明与客户端导出状态表不能同时启用".into());
        }
        let local_blocks: BTreeSet<String> = jars()
            .filter(|m| !m.content.blocks.is_empty())
            .flat_map(|m| m.content.blocks.iter().map(|b| b.id.clone()))
            .collect();
        if let Some(decl) = &declaration {
            for id in decl.blocks.keys() {
                if id.starts_with("minecraft:") {
                    let Some(vanilla) = vanilla else {
                        return Err("方块状态声明修改原版方块，需要完整资源目录".into());
                    };
                    if !vanilla.blocks.contains_key(id) {
                        return Err(format!("状态声明引用了未知的原版方块 {id}"));
                    }
                } else if !local_blocks.contains(id) {
                    return Err(format!("状态声明引用了未启用的方块 {id}"));
                }
            }
            if let Some(vanilla) = vanilla {
                let mut blocks = patch_vanilla(vanilla, decl)?;
                for id in &local_blocks {
                    blocks.entry(id.clone()).or_default();
                }
                result.mapping = compute_mapping(&blocks, vanilla)?;
            }
            result.declaration = true;
        }
        // The scanner resolves vanilla class ABI facts from its own versioned
        // class index. BlockStateProperties aliases are completed from each
        // block's resource domains below, so no compiled vanilla state table
        // is needed here.
        let mut scan = Scan::default();
        let approved = super::semantic::StateChoices::load(mods, profile);
        if let Some(folder) = jars().next().and_then(|m| m.content.source().parent()) {
            scan.configure_states(super::local_states::config(folder));
        }
        if let Some(vanilla) = vanilla {
            for domains in vanilla.blocks.values() {
                scan.observe_domains(domains);
            }
            scan.link_properties();
        }
        // An exported state report contains no geometry or light values.
        // Always analyze local code, but never replace its wire order.
        {
            let mut left = super::runtime::TOTAL_LIMIT;
            let mut supplement = 8 * 1024 * 1024;
            let mut originals = super::runtime::Originals::default();
            let mut libraries = Vec::new();
            for m in jars()
                .filter(|m| !m.content.blocks.is_empty())
                .chain(jars().filter(|m| m.content.blocks.is_empty()))
            {
                let Some(root) = super::mod_protocol::read_import(m).into_iter().next() else {
                    continue;
                };
                let file = format!("assets/{}{}", m.id, super::local_states::MIXINS);
                if let Ok(bytes) = m.content.file(&file)
                    && bytes.len() <= 512 * 1024
                    && let Ok(index) = serde_json::from_slice(&bytes)
                {
                    scan.mixin_configs(&root.id, index);
                }
                if m.content.blocks.is_empty() && m.content.items.is_empty() {
                    libraries.push((m, root.id));
                    continue;
                }
                let n = behavior::scan_jar(
                    m,
                    &root.id,
                    &mut scan,
                    &mut left,
                    &mut originals,
                    &mut supplement,
                );
                if n > 0 {
                    result.behavior.recovered.insert(m.id.clone(), n);
                }
            }
            // A library can modify a vanilla property without providing its
            // own block models. Do not consume the registration analysis budget.
            if report.is_none() {
                // Inspect all state-related libraries, even if an earlier JAR
                // already contributed a hook. Do not index unrelated methods.
                let mut budget = 128 * 1024 * 1024;
                for (m, owner) in &libraries {
                    let mut part = Scan::default();
                    let read = super::runtime::visit_analysis(
                        m,
                        owner,
                        &mut budget,
                        None,
                        |name, bytes| {
                            if bytes
                                .windows(b"asm/mixin/Mixin".len())
                                .any(|s| s == b"asm/mixin/Mixin")
                            {
                                let _ = part.scan(owner, name, bytes);
                            }
                            Ok(())
                        },
                    );
                    if read.is_ok() {
                        scan.merge(part);
                    }
                }
            }
            // Do not spend the class budget on unrelated code from libraries
            // that sort earlier in the directory. Follow only referenced types.
            let mut tried = BTreeSet::new();
            for _ in 0..8 {
                let mut need = scan.dependencies();
                need.retain(|name| tried.insert(name.clone()));
                if need.is_empty() || left == 0 || libraries.is_empty() {
                    break;
                }
                for (m, owner) in &libraries {
                    let mut part = Scan::default();
                    let read = super::runtime::visit_analysis(
                        m,
                        owner,
                        &mut left,
                        Some(&need),
                        |name, bytes| {
                            let _ = part.scan_dependency(name, bytes);
                            Ok(())
                        },
                    );
                    if read.is_ok() {
                        scan.merge(part);
                    }
                }
            }
        }
        if report.is_none() {
            result.mapping.state_hook = scan.state_hooks.first().cloned();
            if let Some(hook) = &result.mapping.state_hook {
                log::warn!("Fabric state hooks need connection validation: {hook}");
            }
        }
        scan.resolve();
        if report.is_none() && !result.declaration && profile == horizon_mod_package::mod_list::JavaProfile::V1_21_1
            && let Some(vanilla) = vanilla
        {
            let mut local = Report {
                protocol: 767,
                sources: vec![],
                blocks: BTreeMap::new(),
            };
            for (id, base) in &vanilla.blocks {
                let layout =
                    result
                        .local
                        .resolve(&scan, "minecraft", id, base.clone(), base, &approved);
                local.blocks.insert(id.clone(), layout);
            }
            let hook = result.mapping.state_hook.take();
            result.mapping = local.mapping(vanilla)?;
            result.mapping.generated = true;
            result.mapping.state_hook = hook;
            log::info!(
                "Fabric local state plan: {} vanilla blocks, {} wire states, {} edits",
                local.blocks.len(),
                result.mapping.prefix_len(),
                result.local.changes
            );
        }
        if report.is_none() {
            for m in jars().filter(|m| !m.content.blocks.is_empty()) {
                let metadata = super::mod_protocol::read_import(m);
                let namespace = metadata.first().map_or(&m.id, |entry| &entry.id);
                for block in &m.content.blocks {
                    scan.observe_layout(namespace, &block.id, &resource_domains(block));
                }
            }
        }
        let choices = super::semantic::behavior_choices(mods, profile);
        let mut fuel = 12_000_000;
        let mut refinement = 4_000_000;
        let mut state_budget = crate::mod_content::MAX_STATES as usize;
        for m in jars().filter(|m| !m.content.blocks.is_empty()) {
            let metadata = super::mod_protocol::read_import(m);
            let namespace = metadata.first().map_or(&m.id, |entry| &entry.id);
            let mut reader = m.content.reader()?;
            let mut domains = BTreeMap::new();
            let mut full = 0;
            for b in &m.content.blocks {
                let mut layout = if let Some(report) = &report {
                    report.blocks.get(&b.id).cloned()
                } else {
                    let base = scan.layout(namespace, &b.id).or_else(|| {
                        let hints = resource_domains(b);
                        scan.layout_with_hints(namespace, &b.id, &hints)
                    });
                    match (&declaration, base) {
                        (Some(decl), base) => match decl.blocks.get(&b.id) {
                            Some(patch) => {
                                let base = base.unwrap_or_else(|| resource_domains(b));
                                Some(patch.apply(&b.id, &base)?)
                            }
                            None => base,
                        },
                        (None, base) => base,
                    }
                };
                if report.is_none() && layout.is_none() {
                    let mut value = scan.layout_evidence(namespace, &b.id)
                        .map(|evidence| serde_json::json!({
                            "registration_class": evidence.registration_class,
                            "hierarchy": evidence.hierarchy,
                            "fields": evidence.fields.into_iter().map(|field| serde_json::json!({
                                "owner": field.owner,
                                "field": field.field,
                                "descriptor": field.descriptor,
                                "declaration": field.declaration,
                                "property": field.property,
                                "values": field.values,
                            })).collect::<Vec<_>>(),
                            "evidence_refs": [format!("block-properties:{}", b.id)],
                            "property_domains_source": "imported_block_model"
                        }))
                        .unwrap_or_else(|| serde_json::json!({
                            "registration_class": "",
                            "hierarchy": [],
                            "fields": [],
                            "evidence_refs": [format!("block-properties:{}", b.id)],
                            "property_domains_source": "imported_block_model"
                        }));
                    if let Some((ns, path)) = b.id.split_once(':') {
                        let resource_path = format!("assets/{ns}/blockstates/{path}.json");
                        if let Ok(bytes) = reader.read(&resource_path) {
                            if bytes.len() <= 16 * 1024
                                && let Ok(text) = std::str::from_utf8(&bytes)
                                && let Some(object) = value.as_object_mut()
                            {
                                if let Some(refs) = object
                                    .get_mut("evidence_refs")
                                    .and_then(serde_json::Value::as_array_mut)
                                {
                                    refs.push(serde_json::Value::String(format!(
                                        "resource:{resource_path}"
                                    )));
                                }
                                object.insert(
                                    "resource_evidence".into(),
                                    serde_json::Value::String(text.to_owned()),
                                );
                            }
                        }
                    }
                    if let Some(input) = super::semantic::state_layout_input(b, &value) {
                        if let Some(accepted) = approved.checked(&b.id, &input) {
                            result.local.applied.insert(b.id.clone());
                            layout = Some(accepted);
                        }
                        result
                            .local
                            .proposals
                            .insert(b.id.clone(), (namespace.clone(), input));
                    }
                }
                if let Some(layout) = layout {
                    let layout = if report.is_none() {
                        result.local.resolve(
                            &scan,
                            namespace,
                            &b.id,
                            layout,
                            &resource_domains(b),
                            &approved,
                        )
                    } else {
                        layout
                    };
                    full += size(&layout)
                        .ok_or_else(|| format!("Invalid Fabric state space for {}", b.id))?;
                    domains.insert(&b.id, layout);
                } else {
                    full += b
                        .state_properties
                        .values()
                        .map(|p| p.values().len())
                        .product::<usize>();
                }
            }
            // Source models still have the original per-JAR limit. A confirmed
            // Java domain may include many additional behavior-only states.
            let mut budget = states::MAX_STATES_PER_JAR * 4;
            for b in &m.content.blocks {
                let declared = domains.remove(&b.id);
                let exact = declared.is_some();
                let wire = declared.unwrap_or_else(|| resource_domains(b));
                let data = scan.behavior(&b.id, &wire, &mut fuel).unwrap_or_default();
                let refined = if data.ambiguous && !data.incomplete && refinement > 0 {
                    scan.refine_behavior(&b.id, &wire, &mut refinement)
                } else {
                    None
                };
                let mut layout = wire.clone();
                let mut block = b.clone();
                if exact {
                    if full > states::MAX_STATES_PER_JAR {
                        layout.retain(|k, _| {
                            k == "waterlogged"
                                || b.state_properties.contains_key(k)
                                || !behavior::invariant(&data, &wire, k)
                        });
                        if wire.len() != layout.len() {
                            let indices =
                                project(&wire, &layout).ok_or("Invalid state projection")?;
                            result.mapping.projection.insert(b.id.clone(), indices);
                        }
                    }
                    let (ns, path) = b.id.split_once(':').ok_or("Invalid Fabric block name")?;
                    let bytes = reader.read(&format!("assets/{ns}/blockstates/{path}.json"))?;
                    block.state_properties = states::infer_declared(&bytes, Some(&layout))
                        .ok_or_else(|| format!("方块 {} 的模型与状态声明不符", b.id))?
                        .0;
                    result.orders.insert(b.id.clone(), layout.clone());
                }
                let n = layout.values().map(Vec::len).product::<usize>();
                state_budget = state_budget
                    .checked_sub(n)
                    .ok_or("Fabric 方块状态总数超限")?;
                budget = budget.checked_sub(n).ok_or_else(|| {
                    format!(
                        "方块 {} 的状态数量超限，无法安全合并行为不同或未知的状态",
                        b.id
                    )
                })?;
                result
                    .behavior
                    .install(&mut block, &wire, &layout, exact, data, refined, &choices);
                result.blocks.insert(b.id.clone(), block);
            }
        }
        result
            .mapping
            .unresolved_hooks
            .clone_from(&result.local.unresolved);
        result.behavior.items(mods, &scan.item_bindings());
        log::info!(
            "Fabric state layouts: {} blocks, {} vanilla states, {} projections",
            result.orders.len(),
            result.mapping.vanilla.len(),
            result.mapping.projection.len()
        );
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(rows: &str) -> Vec<u8> {
        format!("{{\"states\":[{}],\"defaults\":{{}}}}", rows).into_bytes()
    }

    fn domains(keys: &[&str]) -> Domains {
        keys.iter().map(|key| vanilla_property(key)).collect()
    }

    #[test]
    fn projection_preserves_the_next_block_and_rejects_missing_states() {
        let wire = domains(&["extra=true,false", "mode=c,b,a"]);
        let model = domains(&["mode=a,b,c"]);
        let indices = project(&wire, &model).unwrap();
        assert_eq!(indices, [2, 1, 0, 2, 1, 0]);
        let mut mapping = Mapping::default();
        mapping.projection.insert("a:b".into(), indices);
        let mut out = vec![];
        mapping.append("a:b", &[11, 12, 13], &mut out).unwrap();
        mapping.append("c:d", &[20], &mut out).unwrap();
        assert_eq!(out, [13, 12, 11, 13, 12, 11, 20]);
        assert!(mapping.append("a:b", &[0, 1], &mut vec![]).is_err());
        assert!(mapping.append("a:b", &[0, 1, 2, 3], &mut vec![]).is_err());
        assert!(project(&wire, &domains(&["mode=a,x"])).is_none());
        assert!(project(&domains(&["mode=a,a"]), &model).is_none());
        assert!(project(&domains(&["x=1,2"]), &model).is_none());
        assert_eq!(
            project(&domains(&["n=0,1,2,3"]), &domains(&["n=1,2"])).unwrap(),
            [0, 0, 1, 1]
        );
    }

    #[test]
    fn facts_preserve_runtime_value_order_and_validate_cartesian_rows() {
        let bytes = facts(
            r#"["minecraft:air",false,false,"",{"id":"minecraft:air"}],
            ["minecraft:button",false,false,"",{"properties":{"facing":"north","powered":"true"},"id":"minecraft:button"}],
            ["minecraft:button",false,false,"",{"properties":{"facing":"north","powered":"false"},"id":"minecraft:button"}],
            ["minecraft:button",false,false,"",{"properties":{"facing":"south","powered":"true"},"id":"minecraft:button"}],
            ["minecraft:button",false,false,"",{"properties":{"facing":"south","powered":"false"},"id":"minecraft:button"}]"#,
        );
        let vanilla = VanillaStates::from_facts(&bytes).unwrap();
        assert_eq!(
            vanilla.blocks["minecraft:button"]["facing"],
            ["north", "south"]
        );
        assert_eq!(
            vanilla.blocks["minecraft:button"]["powered"],
            ["true", "false"]
        );
        assert_eq!(vanilla.rows.len(), 5);
    }

    #[test]
    fn pinned_facts_require_the_pinned_state_count() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("facts.json"),
            facts(r#"["minecraft:air",false,false,"",{"id":"minecraft:air"}]"#),
        )
        .unwrap();
        let error = VanillaStates::from_base_pinned(temp.path()).err().unwrap();
        assert!(error.contains("状态总数不一致"));
    }

    #[test]
    fn facts_reject_non_contiguous_blocks_count_mismatch_and_wrong_order() {
        let non_contiguous = facts(
            r#"["a:a",false,false,"",{"id":"a:a"}],
            ["b:b",false,false,"",{"id":"b:b"}],
            ["a:a",false,false,"",{"id":"a:a"}]"#,
        );
        assert!(VanillaStates::from_facts(&non_contiguous).is_err());

        let count_mismatch = facts(
            r#"["a:a",false,false,"",{"properties":{"powered":"true"},"id":"a:a"}],
            ["a:a",false,false,"",{"properties":{"powered":"false"},"id":"a:a"}],
            ["a:a",false,false,"",{"properties":{"powered":"false"},"id":"a:a"}]"#,
        );
        assert!(VanillaStates::from_facts(&count_mismatch).is_err());

        let wrong_order = facts(
            r#"["a:a",false,false,"",{"properties":{"facing":"north","powered":"true"},"id":"a:a"}],
            ["a:a",false,false,"",{"properties":{"facing":"south","powered":"true"},"id":"a:a"}],
            ["a:a",false,false,"",{"properties":{"facing":"north","powered":"false"},"id":"a:a"}],
            ["a:a",false,false,"",{"properties":{"facing":"south","powered":"false"},"id":"a:a"}]"#,
        );
        assert!(VanillaStates::from_facts(&wrong_order).is_err());
    }

    #[test]
    fn table_import_checks_structure_order_sizes_and_version_before_packaging() {
        let vanilla = VanillaStates::test_embedded();
        let mut input = String::new();
        for (id, domains) in &vanilla.blocks {
            let count = size(domains).unwrap();
            let fields = domains
                .iter()
                .map(|(key, values)| format!("{key}={}", values.join(",")))
                .collect::<Vec<_>>();
            input.push_str(&format!("{id}\tX\t{count}\t{}\r\n", fields.join(" ")));
        }
        let (id, package) = package_report(input.as_bytes()).unwrap();
        assert!(id.starts_with("state_report_"));
        assert!(package.len() < input.len());
        for row in [
            "demo:ok\tX\t4\tb=true,false a=x,y",
            "demo:ok\tX\t2\tflag=on,on",
            "demo:ok\tX\t1\tflag=true,false",
            "minecraft:air\tX\t1\t",
            "test:../x\tX\t1\t",
            "other:x\tX\t1\t\toverflow",
        ] {
            assert!(package_report(format!("{input}{row}").as_bytes()).is_err());
        }
        assert!(package_report(b"demo:t\tX\t2\t").is_err());
        assert!(package_report(&vec![0; (2 << 20) + 1]).is_err());
    }

    #[test]
    fn reported_prefix_is_total_and_server_controls_extension_order() {
        let vanilla = VanillaStates::test_embedded();
        let baseline = Mapping {
            generated: true,
            vanilla: vanilla.baseline_mapping().unwrap(),
            ..Mapping::default()
        };
        assert_eq!(
            baseline.vanilla,
            (0..vanilla.rows.len() as i32).collect::<Vec<_>>()
        );
        assert!(
            baseline
                .verify(&["demo:x".into()], &mut FabricCounts::default())
                .is_ok()
        );
        let mut blocks = vanilla.blocks.clone();
        blocks.insert("minecraft:stone".into(), domains(&["hidden=true,false"]));
        for id in ["demo:x", "sample:y"] {
            blocks.insert(id.into(), Domains::new());
        }
        let reported_vanilla_states: usize = blocks
            .iter()
            .filter(|(id, _)| id.starts_with("minecraft:"))
            .map(|(_, domains)| size(domains).unwrap())
            .sum();
        let mut report = Report {
            protocol: 767,
            sources: vec![],
            blocks,
        };
        let m = report.mapping(&vanilla).unwrap();
        assert_eq!(m.vanilla.len(), reported_vanilla_states);
        assert_eq!(&m.vanilla[..4], &[0, 1, 1, 2]);
        let mut counts = FabricCounts::default();
        assert!(
            m.verify(&["sample:y".to_string(), "demo:x".to_string()], &mut counts)
                .is_ok()
        );
        assert!(
            m.verify(
                &["different:y".to_string(), "demo:x".to_string()],
                &mut counts
            )
            .is_err()
        );
        assert!(m.verify(&["demo:x".to_string()], &mut counts).is_err());
        report.blocks.remove("minecraft:air");
        assert!(report.mapping(&vanilla).is_err());
        report.protocol = 0;
        assert!(report.mapping(&vanilla).is_err());
    }

    #[test]
    fn report_mapping_uses_facts_rows_without_the_embedded_table() {
        let vanilla = VanillaStates::from_facts(&facts(
            r#"["minecraft:air",false,false,"",{"id":"minecraft:air"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"true"},"id":"minecraft:stone"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"false"},"id":"minecraft:stone"}]"#,
        ))
        .unwrap();
        let report = Report {
            protocol: 767,
            sources: vec![],
            blocks: [
                ("minecraft:air".into(), Domains::new()),
                ("minecraft:stone".into(), domains(&["powered=false,true"])),
                ("demo:block".into(), Domains::new()),
            ]
            .into_iter()
            .collect(),
        };
        let mapping = report.mapping(&vanilla).unwrap();
        assert_eq!(mapping.vanilla, [0, 2, 1]);
        assert_eq!(mapping.expected, BTreeSet::from(["demo:block".into()]));
    }

    #[test]
    fn declaration_patches_vanilla_domains_and_keeps_expected_blocks() {
        let vanilla = VanillaStates::from_facts(&facts(
            r#"["minecraft:air",false,false,"",{"id":"minecraft:air"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"true"},"id":"minecraft:stone"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"false"},"id":"minecraft:stone"}]"#,
        ))
        .unwrap();
        let patch: state_decl::BlockPatch =
            serde_json::from_str(r#"{"add": {"wet": ["true", "false"]}}"#).unwrap();
        let mut blocks = vanilla.blocks.clone();
        blocks.insert(
            "minecraft:stone".into(),
            patch
                .apply("minecraft:stone", &vanilla.blocks["minecraft:stone"])
                .unwrap(),
        );
        blocks.insert("demo:block".into(), Domains::new());
        let mapping = compute_mapping(&blocks, &vanilla).unwrap();
        // stone keeps its two base ordinals while gaining a `wet` axis.
        assert_eq!(mapping.vanilla, [0, 1, 1, 2, 2]);
        assert_eq!(mapping.expected, BTreeSet::from(["demo:block".into()]));
        let mut counts = FabricCounts::default();
        assert!(mapping
            .verify(&["other:block".to_string()], &mut counts)
            .is_err());
    }

    #[test]
    fn declaration_package_is_loaded_and_resolves_vanilla_mapping() {
        let vanilla = VanillaStates::test_embedded();
        let input = br#"{"schema":1,"protocol":767,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#;
        let (id, package) = state_decl::package_declaration(
            input,
            horizon_mod_package::mod_list::JavaProfile::V1_21_1,
        )
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let mods = [ContentMod {
            id: id.clone(),
            content,
            jars: Vec::new(),
        }];
        let layouts =
            Layouts::read_for_with_vanilla(&mods, horizon_mod_package::mod_list::JavaProfile::V1_21_1, Some(&vanilla))
                .unwrap();
        assert!(layouts.has_declaration());
        assert!(!layouts.has_report());
        // stone gains a two-value axis, adding one wire state to the table.
        assert_eq!(layouts.mapping.vanilla.len(), vanilla.rows.len() + 1);
        let mut counts = FabricCounts::default();
        assert!(layouts.mapping.verify(&[], &mut counts).is_ok());
        let (id, package) = state_decl::package_declaration(
            br#"{"schema":1,"protocol":767,"blocks":{"demo:ghost":{"remove":["x"]}}}"#,
            horizon_mod_package::mod_list::JavaProfile::V1_21_1,
        )
        .unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let ghost = [ContentMod {
            id,
            content,
            jars: Vec::new(),
        }];
        let error = Layouts::read_for_with_vanilla(
            &ghost,
            horizon_mod_package::mod_list::JavaProfile::V1_21_1,
            Some(&vanilla),
        )
        .err()
        .unwrap();
        assert!(error.contains("未启用的方块"));
    }

    #[test]
    fn declaration_rejects_removing_vanilla_properties() {
        let vanilla = VanillaStates::test_embedded();
        let input = br#"{"schema":1,"protocol":767,"blocks":{"minecraft:oak_stairs":{"remove":["shape"]}}}"#;
        let (id, package) = state_decl::package_declaration(
            input,
            horizon_mod_package::mod_list::JavaProfile::V1_21_1,
        )
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let mods = [ContentMod {
            id,
            content,
            jars: Vec::new(),
        }];
        let error = Layouts::read_for_with_vanilla(
            &mods,
            horizon_mod_package::mod_list::JavaProfile::V1_21_1,
            Some(&vanilla),
        )
        .err()
        .unwrap();
        assert!(error.contains("不能删除原版方块"));
    }

    #[test]
    fn declaration_patches_26_3_mod_block_layout() {
        use horizon_mod_package::mod_list::JavaProfile;
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let mod_path = temp.path().join("demo.hmod");
        {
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
        let input = br#"{"schema":1,"protocol":777,"blocks":{"demo:pipe":{"replace":{"mode":["b","a"]},"add":{"wet":["true","false"]}}}}"#;
        let (id, package) = state_decl::package_declaration(input, JavaProfile::V26_3).unwrap();
        let decl_path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&decl_path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&decl_path).unwrap().manifest;
        let decl_content = horizon_mod_package::Content::read(&decl_path, &manifest).unwrap();
        let mods = [
            ContentMod {
                id: "demo".into(),
                content,
                jars: Vec::new(),
            },
            ContentMod {
                id,
                content: decl_content,
                jars: Vec::new(),
            },
        ];
        let layouts = Layouts::read_for_with_vanilla(&mods, JavaProfile::V26_3, None).unwrap();
        assert!(layouts.has_declaration());
        assert!(layouts.declared("demo:pipe"));
        let block = layouts.block("demo:pipe").unwrap();
        assert_eq!(block.state_properties["mode"].values(), vec!["a", "b"]);
        assert!(block.state_properties.contains_key("wet"));
        let mut orders = StateOrders::default();
        let mut catalog = Catalog::default();
        layouts.apply(&mut catalog, &mut orders);
        assert_eq!(
            orders.declared["demo:pipe"]["mode"],
            vec!["b".to_string(), "a".to_string()]
        );
        assert_eq!(
            orders.declared["demo:pipe"]["wet"],
            vec!["true".to_string(), "false".to_string()]
        );
        let vanilla = br#"{"schema":1,"protocol":777,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#;
        assert!(state_decl::package_declaration(vanilla, JavaProfile::V26_3).is_ok());
        let wrong = br#"{"schema":1,"protocol":767,"blocks":{"demo:pipe":{"remove":["mode"]}}}"#;
        assert!(state_decl::package_declaration(wrong, JavaProfile::V26_3).is_err());
    }

    #[test]
    fn declaration_patches_26_3_vanilla_block_and_maps_the_whole_table() {
        use horizon_mod_package::mod_list::JavaProfile;
        let vanilla = VanillaStates::from_facts(&facts(
            r#"["minecraft:air",false,false,"",{"id":"minecraft:air"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"true"},"id":"minecraft:stone"}],
            ["minecraft:stone",false,false,"",{"properties":{"powered":"false"},"id":"minecraft:stone"}]"#,
        ))
        .unwrap();
        let input = br#"{"schema":1,"protocol":777,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#;
        let (id, package) = state_decl::package_declaration(input, JavaProfile::V26_3).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let mods = [ContentMod {
            id,
            content,
            jars: Vec::new(),
        }];
        let layouts =
            Layouts::read_for_with_vanilla(&mods, JavaProfile::V26_3, Some(&vanilla)).unwrap();
        assert!(layouts.has_declaration());
        // stone keeps its two base ordinals while gaining a `wet` axis.
        assert_eq!(layouts.mapping.vanilla, [0, 1, 1, 2, 2]);
        assert_eq!(layouts.mapping.pinned, vanilla.rows.len());
        assert_eq!(
            layouts.mapping.state_table(),
            Some((0, vec![0, 1, 1, 2, 2]))
        );
        let mut counts = FabricCounts::default();
        assert!(layouts.mapping.verify_prefix(&mut counts).is_ok());
        let mut orders = StateOrders::default();
        let mut catalog = Catalog::default();
        layouts.apply(&mut catalog, &mut orders);
        assert_eq!(catalog.layout.vanilla, [0, 1, 1, 2, 2]);
        let missing = br#"{"schema":1,"protocol":777,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#;
        let (id, package) = state_decl::package_declaration(missing, JavaProfile::V26_3).unwrap();
        let path = temp.path().join(format!("{id}.hmod"));
        std::fs::write(&path, package).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        let mods = [ContentMod {
            id,
            content,
            jars: Vec::new(),
        }];
        let error = Layouts::read_for_with_vanilla(&mods, JavaProfile::V26_3, None)
            .err()
            .unwrap();
        assert!(error.contains("需要完整资源目录"));
    }
}
