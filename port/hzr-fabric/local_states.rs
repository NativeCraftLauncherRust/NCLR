//! Build the connection layout from the enabled inputs. Class names and
//! control flow are evidence, never instructions to execute a mod.
use super::{layouts::Domains, semantic};
use hzr_export_models::block_states::Scan;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(super) const MIXINS: &str = "/nclr/fabric_runtime/mixins.json";

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn mixins<R: std::io::Read + std::io::Seek>(
    jar: &mut zip::ZipArchive<R>,
    budget: &mut usize,
) -> Option<BTreeMap<String, String>> {
    use std::io::Read;
    let mut read = |name: &str| -> Option<Value> {
        let mut file = jar.by_name(name).ok()?;
        let size = usize::try_from(file.size()).ok()?;
        if size > 256 * 1024 || size > *budget {
            return None;
        }
        *budget -= size;
        let mut data = Vec::new();
        (&mut file)
            .take((size + 1) as u64)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() != size {
            return None;
        }
        super::mod_protocol::loader_json(&data)
    };
    let meta = read("fabric.mod.json")?;
    let mut result = BTreeMap::new();
    let Some(list) = meta.get("mixins") else {
        return Some(result);
    };
    let entries = list.as_array()?;
    if entries.len() > 128 {
        return None;
    }
    for entry in entries {
        if entry.get("environment").and_then(Value::as_str) == Some("server") {
            continue;
        }
        let file = entry.as_str().or_else(|| entry.get("config")?.as_str())?;
        if file.len() > 256 || file.starts_with('/') || file.contains("..") {
            return None;
        }
        let cfg = read(file)?;
        let base = cfg.get("package").and_then(Value::as_str).unwrap_or("");
        for key in ["mixins", "client"] {
            for path in cfg.get(key).and_then(Value::as_array).into_iter().flatten() {
                let path = path.as_str()?;
                let class = if base.is_empty() {
                    path.to_owned()
                } else {
                    format!("{base}.{path}")
                };
                if !super::runtime::binary_name(&class) || result.len() >= 4096 {
                    return None;
                }
                result.insert(class.replace('.', "/"), file.to_owned());
            }
        }
    }
    Some(result)
}

// Only the selected version and this instance's config are considered.
// Record all inputs in the generation fingerprint even if their parse fails.
pub(super) fn config_files(folder: &Path) -> Vec<PathBuf> {
    fn collect(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(root) else {
            return;
        };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).take(2048).collect();
        paths.sort();
        for path in paths {
            if out.len() >= 256 {
                return;
            }
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            if meta.is_dir() && depth > 0 {
                collect(&path, depth - 1, out);
            } else if meta.is_file()
                && meta.len() <= 512 * 1024
                && path.extension().is_some_and(|e| e == "json")
            {
                out.push(path);
            }
        }
    }
    let mut out = vec![];
    collect(&folder.join("config"), 1, &mut out);
    if let Some(mods) = folder
        .parent()
        .filter(|dir| dir.file_name().is_some_and(|n| n == "mods-java"))
        && let Some(instance) = mods.parent()
    {
        collect(&instance.join("config"), 1, &mut out);
    }
    out
}

pub(super) fn config(folder: &Path) -> BTreeMap<String, bool> {
    fn collect(
        prefix: &str,
        value: &Value,
        depth: usize,
        out: &mut BTreeMap<String, Option<bool>>,
    ) {
        if depth > 12 || out.len() >= 4096 {
            return;
        }
        if let Some(object) = value.as_object() {
            for (name, item) in object {
                if name.len() > 256 {
                    continue;
                }
                if let Some(v) = item.as_bool() {
                    let key = format!("{prefix}/{name}");
                    out.entry(key)
                        .and_modify(|p| {
                            if *p != Some(v) {
                                *p = None
                            }
                        })
                        .or_insert(Some(v));
                } else {
                    collect(prefix, item, depth + 1, out)
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    let mut remaining = 8 * 1024 * 1024;
    for path in config_files(folder) {
        let Some(dir) = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|v| v.to_str())
        else {
            continue;
        };
        let Some(name) = path.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        let owner = if dir == "config" { name } else { dir };
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        if data.len() > remaining {
            break;
        }
        remaining -= data.len();
        if let Ok(json) = serde_json::from_slice(&data) {
            collect(owner, &json, 0, &mut out);
        }
    }
    out.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

#[derive(Default)]
pub(super) struct Local {
    pub proposals: BTreeMap<String, (String, String)>,
    pub applied: BTreeSet<String>,
    pub findings: BTreeMap<String, BTreeSet<String>>,
    pub changes: usize,
    pub unresolved: BTreeMap<String, String>,
}

impl Local {
    /// Apply verified edits before computing any strides. The server selects
    /// the participating blocks and their order during registry sync.
    pub fn resolve(
        &mut self,
        scan: &Scan,
        owner: &str,
        id: &str,
        layout: Domains,
        resource: &Domains,
        accepted: &semantic::StateChoices,
    ) -> Domains {
        match self.try_resolve(scan, owner, id, layout.clone(), resource, accepted) {
            Ok(result) => result,
            Err(reason) => {
                self.unresolved.insert(id.to_owned(), reason.clone());
                self.findings
                    .entry(owner.into())
                    .or_default()
                    .insert(reason);
                layout
            }
        }
    }

    fn try_resolve(
        &mut self,
        scan: &Scan,
        owner: &str,
        id: &str,
        mut layout: Domains,
        resource: &Domains,
        accepted: &semantic::StateChoices,
    ) -> Result<Domains, String> {
        let changes = scan.state_changes(owner, id);
        if changes.is_empty() {
            return Ok(layout);
        }
        let mut hooks = vec![];
        let mut refs = BTreeSet::new();
        let mut optional = BTreeSet::new();
        let mut uncertain = false;
        let mut review_owner = owner.to_owned();
        let initial = layout.clone();
        for change in changes {
            let origin = if change.owner.is_empty() {
                owner
            } else {
                &change.owner
            };
            if owner == "minecraft" {
                review_owner = origin.to_owned();
            }
            let method = format!("method:{}.{}", change.class, change.method);
            refs.insert(method.clone());
            for field in &change.calls {
                refs.insert(format!("reference:{field}"));
            }
            let trace = json!({"mixin_config":change.config,"source":change.class,"method":change.method,
                "target":change.target,"type":change.action,"calls":change.calls,
                "conditions":change.guards,"unresolved":change.missing,"active":change.active,
                "properties":change.affected});
            let status = if !change.active {
                "跳过"
            } else if !change.missing.is_empty() {
                "条件待核实"
            } else {
                "启用"
            };
            let keys = change
                .affected
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            self.findings
                .entry(origin.into())
                .or_default()
                .insert(format!(
                    "{} · {} · {keys} · {status}",
                    change.target, change.method
                ));
            if !change.active {
                continue;
            }
            if change.affected.is_empty()
                || change.missing.iter().any(|s| !change.guards.contains(s))
            {
                let reason = format!(
                    "方块 {id} 的状态注入 {method} 缺少可验证的声明或条件，{}",
                    change.missing.join("、")
                );
                self.findings
                    .entry(origin.into())
                    .or_default()
                    .insert(reason.clone());
                return Err(reason);
            }
            uncertain |= change.conditional;
            for (key, values) in change.affected {
                if let Some(old) = layout.get(&key) {
                    if old != &values
                        && (!change.replacement || !old.iter().all(|v| values.contains(v)))
                    {
                        return Err(format!("方块 {id} 的属性 {key} 有冲突的状态注入 {method}"));
                    }
                } else if change.conditional
                    && !resource.contains_key(&key)
                    && !change.missing.is_empty()
                {
                    optional.insert(key.clone());
                }
                layout.insert(key, values);
            }
            hooks.push(trace);
        }
        if layout != initial {
            self.changes += 1;
        }
        if uncertain && !hooks.is_empty() && !layout.is_empty() {
            let refs = refs.into_iter().take(48).collect::<Vec<_>>();
            let fields = layout
                .iter()
                .map(|(key, values)| json!({"property":key,"values":values}))
                .collect::<Vec<_>>();
            let evidence = json!({"fields":fields,"evidence_refs":refs,"hooks":hooks,
                "base_properties":initial,"resource_domains":resource,"optional_properties":optional});
            if let Some(input) = semantic::domain_input(id, &layout, &evidence) {
                if let Some(proposal) = accepted.checked(id, &input) {
                    self.applied.insert(id.to_owned());
                    layout = proposal;
                }
                self.proposals.insert(id.to_owned(), (review_owner, input));
            } else {
                self.findings
                    .entry(review_owner)
                    .or_default()
                    .insert(format!("{id} 的证据或状态数量超过分析额度，保留本机推断。"));
            }
        }
        Ok(layout)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn loader_metadata_and_client_mixins_use_the_same_json_rules() {
        use std::io::{Cursor, Write};
        use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (file, text) in [
            (
                "fabric.mod.json",
                r#"{"description":"a
b","mixins":["demo.json",{"config":"unused.json","environment":"server"}]}"#,
            ),
            (
                "demo.json",
                r#"{"package":"demo.mix","mixins":["All"],"client":["Client"],"server":["Server"]}"#,
            ),
        ] {
            zip.start_file(file, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let mut jar = ZipArchive::new(zip.finish().unwrap()).unwrap();
        let mut budget = 8192;
        let index = mixins(&mut jar, &mut budget).unwrap();
        assert_eq!(index.len(), 2);
        assert_eq!(index["demo/mix/Client"], "demo.json");
        assert_eq!(index["demo/mix/All"], "demo.json");
        assert!(mixins(&mut jar, &mut 1).is_none());
    }
    #[test]
    fn overrides_are_scoped_and_conflicting_booleans_are_not_guessed() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("mods-java/1.21.1");
        let dir = profile.join("config");
        std::fs::create_dir_all(&dir).unwrap();
        let instance = temp.path().join("config");
        std::fs::create_dir_all(&instance).unwrap();
        std::fs::write(
            dir.join("sample.json"),
            r#"{"general":{"enabled":false,"unique":true}}"#,
        )
        .unwrap();
        std::fs::write(instance.join("sample.json"), r#"{"enabled":true}"#).unwrap();
        std::fs::write(dir.join("other.json"), r#"{"enabled":false}"#).unwrap();
        let flags = config(&profile);
        assert!(!flags.contains_key("sample/enabled"));
        assert!(flags["sample/unique"]);
        assert!(!flags["other/enabled"]);
    }
}
