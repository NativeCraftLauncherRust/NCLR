//! Fabric Mod Protocol API v1 for Java Native Server. The only inputs are
//! enabled imports and the current game's compatibility profile. No classes
//! are loaded, and no remote version is echoed as a local declaration.
use super::registry::valid_part;
use horizon_protocol::{
    Error, Result,
    buf::{Reader, Writer},
    packets::custom_payload::SERVERBOUND_LIMIT,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const SUFFIX: &str = "/nclr/fabric_mod_protocol.json";
pub(super) const REQUEST: &str = "fabric:mod_protocol/request/v1";
pub(super) const RESPONSE: &str = "fabric:mod_protocol/response/v1";
const MAX_ENTRIES: usize = 2048;
const MAX_STRING: usize = 32_767;
const MAX_METADATA: usize = 1024 * 1024;

// Dependency checks only, never reported as installed protocols. An explicit
// API import, even an incompatible one, takes precedence.
fn platform(
    profile: Option<horizon_mod_package::mod_list::JavaProfile>,
) -> [(&'static str, &'static str); 4] {
    use horizon_mod_package::mod_list::JavaProfile;
    // Highest stable Loader listed by Fabric Meta for both 1.21.1 and 26.3.
    const LOADER: &str = "0.20.1";
    if profile == Some(JavaProfile::V1_21_1) {
        [
            ("minecraft", "1.21.1"),
            ("java", "21"),
            ("fabricloader", LOADER),
            ("fabric-api", "0.107.0+1.21.1"),
        ]
    } else {
        [
            ("minecraft", horizon_protocol::GAME_VERSION),
            ("java", "25"),
            ("fabricloader", LOADER),
            ("fabric-api", "0.170.0+26.3"),
        ]
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct Dependency {
    id: String,
    alternatives: Vec<String>,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
enum Kind {
    Required,
    Breaks,
    Recommends,
    Conflicts,
}

#[derive(Debug, Deserialize, Serialize)]
struct Protocol {
    id: String,
    name: String,
    version: String,
    require_client: String,
    require_server: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Metadata {
    pub(super) id: String,
    pub(super) version: String,
    provides: Vec<String>,
    dependencies: Vec<Dependency>,
    protocols: Vec<Protocol>,
    nested: bool,
}

pub(super) fn path(id: &str) -> String {
    format!("assets/{id}{SUFFIX}")
}

fn mod_id(id: &str) -> bool {
    valid_part(id, false) && id.starts_with(|c: char| c.is_ascii_lowercase()) && !id.contains('.')
}

fn identifier(raw: &str) -> Option<String> {
    let (ns, path) = raw.split_once(':').unwrap_or(("minecraft", raw));
    (valid_part(ns, false) && valid_part(path, true)).then(|| format!("{ns}:{path}"))
}

fn string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_STRING)
}

fn protocol(value: &Value, id: &str, name: &str, version: &str, full: bool) -> Option<Protocol> {
    let default_id = format!("mod:{id}");
    if !full && let Some(require) = value.as_str() {
        return Some(Protocol {
            id: default_id,
            name: name.into(),
            version: version.into(),
            require_client: require.into(),
            require_server: require.into(),
        });
    }
    let object = value.as_object()?;
    let field = |key: &str, default: &str, required: bool| -> Option<String> {
        match object.get(key) {
            Some(v) => v
                .as_str()
                .filter(|s| s.len() <= MAX_STRING)
                .map(str::to_owned),
            None if !required => Some(default.to_owned()),
            _ => None,
        }
    };
    let both = field("require", "", false)?;
    Some(Protocol {
        id: identifier(&field("id", &default_id, full)?)?,
        name: field("name", name, full)?,
        version: field("version", version, full)?,
        require_client: field("require_client", &both, false)?,
        require_server: field("require_server", &both, false)?,
    })
}

fn alternatives(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(s) => Some(vec![s.clone()]),
        Value::Array(a) if !a.is_empty() => {
            a.iter().map(|v| v.as_str().map(str::to_owned)).collect()
        }
        _ => None,
    }
}

impl Metadata {
    fn parse(value: &Value, nested: bool) -> Option<Self> {
        let root = value.get("quilt_loader").unwrap_or(value);
        let id = string(root, "id").filter(|s| mod_id(s))?;
        let version = string(root, "version")?;
        if value
            .get("environment")
            .is_some_and(|env| env != "*" && env != "client")
        {
            return None;
        }
        let name = string(root, "name")
            .or_else(|| string(&root["metadata"], "name"))
            .unwrap_or(id);
        let mut dependencies = Vec::new();
        for (key, kind) in [
            ("depends", Kind::Required),
            ("breaks", Kind::Breaks),
            ("recommends", Kind::Recommends),
            ("conflicts", Kind::Conflicts),
        ] {
            let Some(entries) = root.get(key) else {
                continue;
            };
            if let Some(map) = entries.as_object() {
                for (target, requirement) in map {
                    dependencies.push(Dependency {
                        id: target.clone(),
                        alternatives: alternatives(requirement)?,
                        kind,
                    });
                }
            } else if value.get("quilt_loader").is_some() {
                for dep in entries.as_array()? {
                    let target = dep.as_str().or_else(|| string(dep, "id"))?;
                    dependencies.push(Dependency {
                        id: target.into(),
                        alternatives: match dep.get("versions") {
                            Some(v) => alternatives(v)?,
                            None => vec!["*".into()],
                        },
                        kind: if dep["optional"] == true {
                            Kind::Recommends
                        } else {
                            kind
                        },
                    });
                }
            } else if matches!(kind, Kind::Required | Kind::Breaks) {
                return None;
            }
        }
        let provides = root["provides"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| mod_id(s))
            .map(str::to_owned)
            .collect();
        let protocols = match value["custom"].get("fabric:mod_protocol_v1") {
            None => Vec::new(),
            Some(Value::Array(array)) => array
                .iter()
                .map(|v| protocol(v, id, name, version, true))
                .collect::<Option<_>>()?,
            Some(v) => vec![protocol(v, id, name, version, false)?],
        };
        Some(Self {
            id: id.into(),
            version: version.into(),
            dependencies,
            provides,
            protocols,
            nested,
        })
    }
}

// Some loader manifests contain literal newlines in the description. Escape
// only JSON whitespace inside strings, leaving structural syntax untouched.
// Reparse the whole document and still apply every normal metadata check.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn loader_json(data: &[u8]) -> Option<Value> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    if let Ok(value) = serde_json::from_slice(data) {
        return Some(value);
    }
    let mut clean = Vec::with_capacity(data.len());
    let (mut string, mut escaped) = (false, false);
    for &b in data {
        match b {
            _ if escaped => {
                escaped = false;
                clean.push(b);
            }
            b'\\' if string => {
                escaped = true;
                clean.push(b);
            }
            b'"' => {
                string = !string;
                clean.push(b);
            }
            b'\n' if string => clean.extend_from_slice(b"\\n"),
            b'\r' if string => clean.extend_from_slice(b"\\r"),
            b'\t' if string => clean.extend_from_slice(b"\\t"),
            _ => clean.push(b),
        }
        if clean.len() > MAX_METADATA {
            return None;
        }
    }
    serde_json::from_slice(&clean).ok()
}

// Read only loader descriptors. Never scan arbitrary embedded ZIPs or run
// JVM code. Bound both decompression and nesting across the entire import.
#[cfg(not(target_arch = "wasm32"))]
type Archive<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read_manifest(
    jar: &mut Archive<'_>,
) -> std::result::Result<Option<(&'static str, Value)>, String> {
    use std::io::Read;
    for name in ["fabric.mod.json", "quilt.mod.json"] {
        let Ok(entry) = jar.by_name(name) else {
            continue;
        };
        if entry.size() > MAX_METADATA as u64 {
            continue;
        }
        let mut data = Vec::new();
        entry
            .take(MAX_METADATA as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() <= MAX_METADATA
            && let Some(value) = loader_json(&data)
        {
            return Ok(Some((name, value)));
        }
    }
    Ok(None)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export(
    meta: &Value,
    jar: &mut Archive<'_>,
) -> std::result::Result<Option<Vec<u8>>, String> {
    export_nested(meta, jar, &mut |_| {})
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn export_nested(
    meta: &Value,
    jar: &mut Archive<'_>,
    visit: &mut dyn FnMut(Vec<u8>),
) -> std::result::Result<Option<Vec<u8>>, String> {
    fn collect(
        meta: &Value,
        jar: &mut Archive<'_>,
        depth: usize,
        budget: &mut u64,
        entries: &mut usize,
        mods: &mut Vec<Metadata>,
        visit: &mut dyn FnMut(Vec<u8>),
    ) {
        use std::io::Read;
        let Some(metadata) = Metadata::parse(meta, depth != 0) else {
            return;
        };
        mods.push(metadata);
        if depth == 4 {
            return;
        }
        for nested in meta["jars"].as_array().into_iter().flatten() {
            if *entries == 0 {
                break;
            }
            *entries -= 1;
            let Some(file) = string(nested, "file") else {
                continue;
            };
            let Ok(entry) = jar.by_name(file) else {
                continue;
            };
            let size = entry.size();
            if size == 0 || size > *budget {
                continue;
            }
            *budget -= size;
            let mut bytes = Vec::new();
            if entry.take(size + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 != size {
                continue;
            }
            if let Ok(mut child) = Archive::new(std::io::Cursor::new(bytes.as_slice()))
                && let Ok(Some((_, descriptor))) = read_manifest(&mut child)
            {
                collect(
                    &descriptor,
                    &mut child,
                    depth + 1,
                    budget,
                    entries,
                    mods,
                    visit,
                );
                if Metadata::parse(&descriptor, true).is_some()
                    && child
                        .file_names()
                        .flatten()
                        .any(|name| super::nested::model_asset(&name) || name.ends_with(".class"))
                {
                    drop(child);
                    visit(bytes);
                }
            }
        }
    }
    let mut mods = Vec::new();
    let mut budget = 32 * 1024 * 1024;
    let mut entries = 128;
    collect(meta, jar, 0, &mut budget, &mut entries, &mut mods, visit);
    if mods.is_empty() {
        return Ok(None);
    }
    let data = serde_json::to_vec(&mods).map_err(|e| e.to_string())?;
    if data.len() > MAX_METADATA {
        return Err("Fabric metadata exceeds 1 MiB".to_owned());
    }
    Ok(Some(data))
}

pub(super) fn read_import(m: &crate::mod_content::ContentMod) -> Vec<Metadata> {
    let key = path(&m.id);
    if m.content.files.binary_search(&key).is_err() {
        return vec![];
    }
    if let Ok(data) = m.content.file(&key)
        && data.len() <= MAX_METADATA
        && let Ok(mods) = serde_json::from_slice::<Vec<Metadata>>(&data)
        && mods.len() <= 129
        && mods.first().is_some_and(|root| !root.nested)
        && mods.iter().skip(1).all(|dep| dep.nested)
        && mods.iter().all(|entry| {
            mod_id(&entry.id)
                && !entry.version.is_empty()
                && entry.protocols.iter().all(|p| {
                    identifier(&p.id).as_ref() == Some(&p.id) && p.version.len() <= MAX_STRING
                })
        })
    {
        return mods;
    }
    log::warn!("Invalid Fabric metadata for {}", m.id);
    vec![]
}

// Fabric compares a variable number of numeric components, pads missing
// components with zeros, and accepts an empty prerelease (e.g. "~2.4-").
#[derive(Debug)]
struct Version<'a> {
    components: Vec<u32>,
    pre: Option<&'a str>,
}

impl<'a> Version<'a> {
    fn parse(value: &'a str) -> Option<Self> {
        let value = value.split('+').next()?;
        let (core, pre) = value
            .split_once('-')
            .map_or((value, None), |(c, p)| (c, Some(p)));
        let components = core
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<Vec<_>>>()?;
        Some(Self { components, pre })
    }

    fn component(&self, i: usize) -> u32 {
        self.components.get(i).copied().unwrap_or(0)
    }

    fn compare(&self, rhs: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        for i in 0..self.components.len().max(rhs.components.len()) {
            let order = self.component(i).cmp(&rhs.component(i));
            if order != Equal {
                return order;
            }
        }
        match (self.pre, rhs.pre) {
            (None, None) => Equal,
            (None, _) => Greater,
            (_, None) => Less,
            (Some(a), Some(b)) => {
                let mut right = b.split('.');
                for x in a.split('.') {
                    let Some(y) = right.next() else {
                        return Greater;
                    };
                    let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), _) => Less,
                        (_, Ok(_)) => Greater,
                        _ => x.cmp(y),
                    };
                    if order != Equal {
                        return order;
                    }
                }
                if right.next().is_some() { Less } else { Equal }
            }
        }
    }
}

/// Reject an explicit, incompatible Minecraft requirement before publishing
/// the archive. A missing requirement still allows resource-only imports.
pub(super) fn check_game(meta: &Value, game: &str) -> std::result::Result<(), String> {
    if let Some(requirement) = meta.get("depends").and_then(|d| d.get("minecraft")) {
        let allowed = alternatives(requirement)
            .is_some_and(|values| values.iter().any(|v| matches_version(v, game)));
        if !allowed {
            return Err(format!(
                "此 JAR 要求 Minecraft {requirement}，当前选择的是 {game}。"
            ));
        }
    }
    Ok(())
}

fn matches_version(predicate: &str, installed: &str) -> bool {
    use std::cmp::Ordering::*;
    if predicate.is_empty() {
        return true;
    }
    let current = Version::parse(installed);
    predicate.split("||").any(|alternative| {
        let mut terms = alternative
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .peekable();
        terms.peek().is_some()
            && terms.all(|term| {
                if term == "*" {
                    return true;
                }
                let op = [">=", "<=", ">", "<", "=", "~", "^"]
                    .into_iter()
                    .find(|op| term.starts_with(op))
                    .unwrap_or("");
                let raw = &term[op.len()..];
                if raw.is_empty() {
                    return false;
                }
                let wild = [".x", ".X", ".*"]
                    .iter()
                    .any(|suffix| raw.ends_with(suffix));
                if wild {
                    if !matches!(op, "" | "=") {
                        return false;
                    }
                    let Some(actual) = &current else { return false };
                    let mut wildcard = false;
                    for (i, part) in raw.split('.').enumerate() {
                        if matches!(part, "*" | "x" | "X") {
                            wildcard = true
                        } else if wildcard || part.parse::<u32>().ok() != Some(actual.component(i))
                        {
                            return false;
                        }
                    }
                    return wildcard;
                }
                let (Some(actual), Some(target)) = (&current, Version::parse(raw)) else {
                    return matches!(op, "" | "=" | ">=" | "<=") && installed == raw;
                };
                let order = actual.compare(&target);
                match op {
                    ">=" => order != Less,
                    "<=" => order != Greater,
                    ">" => order == Greater,
                    "<" => order == Less,
                    "^" => order != Less && actual.component(0) == target.component(0),
                    "~" => {
                        order != Less
                            && actual.component(0) == target.component(0)
                            && actual.component(1) == target.component(1)
                    }
                    _ => order == Equal,
                }
            })
    })
}

#[derive(Clone, Serialize)]
pub(super) struct DependencyIssue {
    id: String,
    required: Vec<String>,
    installed: Vec<String>,
    incompatible: bool,
}

#[derive(Default)]
struct Inventory {
    issues: BTreeMap<String, DependencyIssue>,
    loaded: BTreeSet<String>,
    protocols: BTreeMap<String, Protocol>,
    excluded: BTreeMap<String, String>,
}

// Select explicit imports first. The same library can be bundled by
// multiple imports, so select one nested version deterministically.
pub(super) fn enabled(mods: Vec<Metadata>) -> BTreeSet<String> {
    resolve(mods).loaded
}

fn resolve(mods: Vec<Metadata>) -> Inventory {
    resolve_for(mods, horizon_mod_package::mod_list::java_native_profile())
}

pub(super) fn exclusions(
    mods: Vec<Metadata>,
    profile: horizon_mod_package::mod_list::JavaProfile,
) -> (BTreeMap<String, String>, BTreeMap<String, DependencyIssue>) {
    let inventory = resolve_for(mods, Some(profile));
    (inventory.excluded, inventory.issues)
}

fn resolve_for(
    mods: Vec<Metadata>,
    profile: Option<horizon_mod_package::mod_list::JavaProfile>,
) -> Inventory {
    let mut inventory = Inventory::default();
    let mut selected = BTreeMap::<String, Metadata>::new();
    let mut duplicates = BTreeSet::new();
    for m in mods {
        if let Some(prior) = selected.get(&m.id) {
            if !m.nested && !prior.nested {
                duplicates.insert(m.id.clone());
                continue;
            }
            if m.nested
                && (!prior.nested || !matches_version(&format!(">{}", prior.version), &m.version))
            {
                continue;
            }
        }
        selected.insert(m.id.clone(), m);
    }
    let mut active: BTreeSet<_> = selected.keys().cloned().collect();
    for id in duplicates {
        active.remove(&id);
        inventory.excluded.insert(id, "duplicate mod id".into());
    }
    // Recompute aliases after each round. Failed providers must not
    // satisfy transitive dependencies, regardless of import order.
    loop {
        let mut versions = BTreeMap::<&str, Vec<&str>>::new();
        for (id, version) in platform(profile) {
            if !selected.contains_key(id) {
                versions.insert(id, vec![version]);
            }
        }
        for id in &active {
            let m = &selected[id];
            for key in std::iter::once(&m.id).chain(&m.provides) {
                versions.entry(key).or_default().push(&m.version);
            }
        }
        let mut failed = Vec::new();
        for id in &active {
            for dep in &selected[id].dependencies {
                let targets = versions.get(dep.id.as_str());
                let matches = targets.is_some_and(|versions| {
                    versions
                        .iter()
                        .any(|v| dep.alternatives.iter().any(|spec| matches_version(spec, v)))
                });
                let reason = match (dep.kind, matches) {
                    (Kind::Required, false) => match targets {
                        Some(v) => format!(
                            "需要 {} {}，当前版本 {}",
                            dep.id,
                            dep.alternatives.join(" 或 "),
                            v.join(", ")
                        ),
                        None => format!("缺少依赖 {} {}，请启用或重新导入对应 JAR", dep.id, dep.alternatives.join(" 或 ")),
                    },
                    (Kind::Breaks, true) => format!("与 {} {} 不兼容，当前版本 {}", dep.id,
                        dep.alternatives.join(" 或 "), targets.unwrap().join(", ")),
                    (Kind::Conflicts, true) | (Kind::Recommends, false) => {
                        log::debug!(
                            "Fabric {}: advisory dependency {} {:?}",
                            id,
                            dep.id,
                            dep.kind
                        );
                        continue;
                    }
                    _ => continue,
                };
                inventory.issues.insert(id.clone(), DependencyIssue {
                    id: dep.id.clone(),
                    required: dep.alternatives.clone(),
                    installed: targets.into_iter().flatten().map(|s| s.to_string()).collect(),
                    incompatible: dep.kind == Kind::Breaks,
                });
                failed.push((id.clone(), reason));
                break;
            }
        }
        if failed.is_empty() {
            inventory.loaded = versions.keys().map(|s| s.to_string()).collect();
            break;
        }
        for (id, reason) in failed {
            active.remove(&id);
            inventory.excluded.insert(id, reason);
        }
    }
    let mut seen = BTreeSet::new();
    for (id, m) in selected {
        if !active.contains(&id) {
            let reason = inventory.excluded[&id].clone();
            log::warn!("Fabric {id} omitted from handshake: {reason}");
            for p in m.protocols {
                inventory.excluded.insert(p.id, format!("{id} {reason}"));
            }
            continue;
        }
        for p in m.protocols {
            if seen.insert(p.id.clone()) {
                inventory.protocols.insert(p.id.clone(), p);
            } else {
                inventory.protocols.remove(&p.id);
                inventory.excluded.insert(p.id, "重复的协议 ID".into());
            }
        }
    }
    inventory
}

pub(super) fn check_absent_server(mods: Vec<Metadata>) -> Result<()> {
    let required = resolve(mods)
        .protocols
        .into_values()
        .filter(|p| !p.require_server.is_empty())
        .take(5)
        .map(|p| format!("{} ({}) {}", p.name, p.id, p.require_server))
        .collect::<Vec<_>>();
    if required.is_empty() {
        Ok(())
    } else {
        Err(Error::new(format!(
            "服务端未协商 Fabric 模组协议，客户端需要 {}",
            required.join("、")
        )))
    }
}

fn request(data: &[u8]) -> Result<(Vec<Protocol>, bool)> {
    let mut reader = Reader::new(data);
    let count = reader.count(MAX_ENTRIES)?;
    let mut entries = Vec::with_capacity(reader.initial_capacity(count));
    let mut seen = BTreeSet::new();
    for _ in 0..count {
        let id = identifier(&reader.string(MAX_STRING)?)
            .ok_or_else(|| Error::new("invalid Fabric protocol identifier"))?;
        if !seen.insert(id.clone()) {
            return Err(Error::new("duplicate Fabric protocol id"));
        }
        entries.push(Protocol {
            id,
            name: reader.string(MAX_STRING)?,
            version: reader.string(MAX_STRING)?,
            require_client: reader.string(MAX_STRING)?,
            require_server: String::new(),
        });
    }
    let disconnect = reader.bool()?;
    if reader.remaining() != 0 {
        return Err(Error::new("trailing Fabric protocol request data"));
    }
    Ok((entries, disconnect))
}

pub(super) fn respond(data: &[u8], mods: Vec<Metadata>) -> Result<Vec<u8>> {
    let (remote, disconnect) = request(data)?;
    let inventory = resolve(mods);
    let mut supported = BTreeMap::new();
    let mut failed = BTreeSet::new();
    let mut missing_server = Vec::new();
    let mut issues = Vec::new();
    let remote_by_id: BTreeMap<_, _> = remote.iter().map(|p| (&p.id, p)).collect();
    for p in &remote {
        let local = inventory.protocols.get(&p.id);
        if let Some(local) = local
            && matches_version(&p.require_client, &local.version)
        {
            supported.insert(&p.id, &local.version);
        } else if !p.require_client.is_empty() {
            failed.insert(&p.id);
            let found = local
                .map(|v| v.version.as_str())
                .or_else(|| inventory.excluded.get(&p.id).map(String::as_str))
                .unwrap_or("未找到有效声明，请检查启用状态或重新导入原始 JAR");
            issues.push(format!(
                "{} ({}) 客户端需要 {}，本地 {}",
                p.name, p.id, p.require_client, found
            ));
        }
    }
    for (id, local) in &inventory.protocols {
        if local.require_server.is_empty() || failed.contains(id) {
            continue;
        }
        let server = remote_by_id.get(id);
        if server.is_none_or(|p| !matches_version(&local.require_server, &p.version)) {
            missing_server.push(id);
            issues.push(format!(
                "{} ({id}) 服务端需要 {}，实际 {}",
                local.name,
                local.require_server,
                server.map_or("缺失", |p| p.version.as_str())
            ));
        }
    }
    if !issues.is_empty() {
        issues.truncate(5);
        let msg = format!("Fabric 模组协议不匹配\n{}", issues.join("\n"));
        if disconnect {
            return Err(Error::new(msg));
        }
        log::warn!("{msg}");
    }
    if missing_server.len() > MAX_ENTRIES {
        return Err(Error::new("too many missing Fabric protocols"));
    }
    let mut writer = Writer::new();
    writer.varint(supported.len() as i32);
    for (id, version) in &supported {
        writer.string(id);
        writer.string(version);
        if writer.data.len() > SERVERBOUND_LIMIT {
            return Err(Error::new("Fabric protocol response too large"));
        }
    }
    writer.varint(missing_server.len() as i32);
    for id in &missing_server {
        writer.string(id);
    }
    if writer.data.len() > SERVERBOUND_LIMIT {
        return Err(Error::new("Fabric protocol response too large"));
    }
    log::info!(
        "Fabric Mod Protocol v1: {} supported, {} missing on server",
        supported.len(),
        missing_server.len()
    );
    Ok(writer.data)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "mod_protocol_tests.rs"]
mod tests;
