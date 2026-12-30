//! Runtime for local Fabric imports. Registration collects data only. No
//! callback is granted a socket, file system access or a native pointer.
#![forbid(unsafe_code)]
mod advancement;
mod bindings;
mod block;
mod codec;
mod components;
mod config;
mod fluid;
mod game;
mod gson;
mod input;
mod misc;
mod recipe;
mod registry;
mod render;
mod screen;
mod serialization;
mod state;
pub use components::typed;
pub use screen::{Draw, Screen};
pub mod tag;
mod wire;
pub use game::{Game, INVENTORY_BYTES, Player, Slot, Stack, stack};
pub use wire::NativeWire;

use hzr_java_runtime::{
    Bindings, Classes, Error, Limits, Method, Result, VirtualFs,
    Value::{self, *},
    Vm,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use codec::Codec;
pub use config::Config;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Entrypoints {
    pub namespace: String,
    #[serde(default)]
    pub namespaces: BTreeSet<String>,
    pub main: Vec<String>,
    pub client: Vec<String>,
}
impl Entrypoints {
    pub fn read(meta: &serde_json::Value) -> Option<Self> {
        if meta
            .get("environment")
            .is_some_and(|env| env != "*" && env != "client")
        {
            return None;
        }
        let namespace = meta["id"].as_str()?;
        if !valid_namespace(namespace) {
            return None;
        }
        let entries = |phase: &str| {
            meta["entrypoints"][phase]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    e.as_str().or_else(|| {
                        if !e["adapter"].is_null() && e["adapter"] != "default" {
                            return None;
                        }
                        e["value"].as_str()
                    })
                })
                .filter(|e| !e.is_empty() && e.len() <= 512 && !e.contains(':'))
                .take(16)
                .map(|e| e.replace('.', "/"))
                .collect::<Vec<_>>()
        };
        let result = Self {
            namespace: namespace.to_owned(),
            namespaces: [namespace.to_owned()].into_iter().collect(),
            main: entries("main"),
            client: entries("client"),
        };
        if result.main.is_empty() && result.client.is_empty() {
            None
        } else {
            Some(result)
        }
    }
}
pub fn valid_namespace(ns: &str) -> bool {
    !matches!(
        ns,
        "" | "." | ".." | "minecraft" | "fabric" | "nclr" | "horizon"
    ) && ns.len() <= 64
        && ns
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}
fn owned(ns: &str, id: &str) -> bool {
    id.split_once(':').is_some_and(|(domain, path)| {
        domain == ns
            && valid_namespace(domain)
            && id.len() <= 256
            && path.split('/').all(|p| {
                !matches!(p, "" | "." | "..")
                    && p.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)
                    })
            })
    })
}
fn normalize_tag_id(id: &str) -> String {
    let id = id.trim();
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}
fn collect_block_tags(resources: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, BTreeSet<String>> {
    let mut raw: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, bytes) in resources {
        let Some(rest) = path.strip_prefix("data/") else { continue };
        let Some((ns, tail)) = rest.split_once("/tags/block/") else { continue };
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
#[derive(Default, Clone)]
pub struct Host {
    pub namespace: String,
    pub namespaces: BTreeSet<String>,
    pub enabled: BTreeSet<String>,
    pub menus: BTreeMap<String, Value>,
    pub screens: BTreeMap<String, Value>,
    pub incoming: BTreeMap<String, Value>,
    pub outgoing: BTreeMap<String, Value>,
    pub receivers: BTreeMap<String, Value>,
    pub events: BTreeMap<String, Vec<Value>>,
    pub config: Config,
    pub game: Game,
    pub resources: BTreeMap<String, Vec<u8>>,
    pub item_tags: BTreeMap<String, BTreeSet<String>>,
    pub block_tags: BTreeMap<String, BTreeSet<String>>,
    pub recipes: Vec<Value>,
}

impl Host {
    pub fn owns_namespace(&self, namespace: &str) -> bool {
        self.namespaces.contains(namespace)
    }

    pub fn owns_id(&self, id: &str) -> bool {
        self.namespaces.iter().any(|namespace| owned(namespace, id))
    }
}

#[derive(Clone)]
pub struct Runtime {
    pub vm: Vm,
    pub host: Host,
}

impl Runtime {
    pub fn load(
        classes: Classes,
        entries: &Entrypoints,
        enabled: BTreeSet<String>,
        warn: impl FnMut(&str),
    ) -> Result<Self> {
        Self::load_with_fs(classes, entries, enabled, VirtualFs::default(), warn)
    }

    pub fn load_with_fs(
        classes: Classes,
        entries: &Entrypoints,
        enabled: BTreeSet<String>,
        fs: VirtualFs,
        warn: impl FnMut(&str),
    ) -> Result<Self> {
        Self::load_with_resources(classes, entries, enabled, fs, BTreeMap::new(), BTreeMap::new(), warn)
    }

    pub fn load_with_resources(
        classes: Classes,
        entries: &Entrypoints,
        enabled: BTreeSet<String>,
        fs: VirtualFs,
        resources: BTreeMap<String, Vec<u8>>,
        item_tags: BTreeMap<String, BTreeSet<String>>,
        mut warn: impl FnMut(&str),
    ) -> Result<Self> {
        if !valid_namespace(&entries.namespace)
            || entries.namespaces.is_empty()
            || entries.namespaces.len() > 1025
            || !entries.namespaces.contains(&entries.namespace)
            || entries.namespaces.iter().any(|ns| !valid_namespace(ns))
            || entries.main.len() + entries.client.len() > 32
        {
            return Err("invalid entrypoints".into());
        }
        let block_tags = collect_block_tags(&resources);
        let mut vm = Vm::new(classes, Limits::default());
        vm.fs = fs;
        let mut rt = Self {
            vm,
            host: Host {
                namespace: entries.namespace.clone(),
                namespaces: entries.namespaces.clone(),
                enabled,
                resources,
                item_tags,
                block_tags,
                ..Default::default()
            },
        };
        rt.host.enabled.insert(entries.namespace.clone());
        for (list, method) in [
            (&entries.main, "onInitialize"),
            (&entries.client, "onInitializeClient"),
        ] {
            for class in list {
                let init = Method::new(class, method, "()V");
                if !rt.vm.classes.contains(class) {
                    continue;
                }
                let result = rt
                    .vm
                    .construct(&mut rt.host, class, "()V", &[])
                    .and_then(|this| rt.vm.call(&mut rt.host, this, &init, &[]));
                if let Err(error) = result {
                    warn(&format!("{method}: {error}"));
                    // Keep a passive registration path for a mod whose entrypoint
                    // also installs unsupported server-only game logic. Only
                    // replay direct parameterless calls in its linear prefix.
                    let Some(pc) = error.stopped_at(&init) else {
                        continue;
                    };
                    for helper in rt
                        .vm
                        .classes
                        .remaining_initializers(&init, Some(pc))
                        .unwrap_or_default()
                    {
                        let Ok(calls) = rt.vm.classes.calls(&helper) else {
                            continue;
                        };
                        if !calls.iter().any(|m|matches!((m.owner.as_str(),m.name.as_str()),
                            ("net/fabricmc/fabric/api/client/keymapping/v1/KeyMappingHelper","registerKeyMapping")|
                            ("net/fabricmc/fabric/api/event/Event","register")|
                            ("net/minecraft/core/Registry","register")|
                            ("net/fabricmc/fabric/api/networking/v1/PayloadTypeRegistry","register")|
                            ("net/fabricmc/fabric/api/client/networking/v1/ClientPlayNetworking","registerGlobalReceiver"))){continue;}
                        if let Err(err) = rt.vm.call_static(&mut rt.host, &helper, &[]) {
                            warn(&format!(
                                "registration {}.{}: {err}",
                                helper.owner, helper.name
                            ));
                        }
                    }
                }
            }
        }
        rt.collect(&[])?;
        Ok(rt)
    }
    pub fn collect(&mut self, extra: &[Value]) -> Result<usize> {
        let h = &self.host;
        let mut roots = extra.to_vec();
        for map in [&h.menus, &h.screens, &h.incoming, &h.outgoing, &h.receivers] {
            roots.extend(map.values().copied());
        }
        roots.extend(h.events.values().flatten().copied());
        roots.extend(h.config.roots());
        roots.extend(h.game.roots());
        self.vm.collect(&roots)
    }
    pub fn menu_codec(&self, id: &str) -> Result<Codec> {
        let menu = *self.host.menus.get(id).ok_or("unknown menu")?;
        Codec::read(
            &self.vm,
            self.vm
                .obj(menu)?
                .get("#codec")
                .ok_or("missing menu codec")?,
        )
    }
    pub fn menu_factory(&self, id: &str) -> Result<Value> {
        let menu = *self.host.menus.get(id).ok_or("unknown menu")?;
        self.vm
            .obj(menu)?
            .get("#factory")
            .ok_or_else(|| "missing factory".into())
    }
}
