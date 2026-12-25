//! Declarative replacement for runtime block state injection (Mixin,
//! conditional registration or generated properties). A declaration patches
//! locally derived state domains without running Java. It is bounded and
//! strictly validated; the server remains authoritative at join time.
use super::{
    layouts::{Domains, size},
    registry, states,
};
use horizon_mod_package::mod_list::JavaProfile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const FILE: &str = "/nclr/state_declaration.json";
pub(super) const PREFIX: &str = "state_decl_";
pub(super) const MAX_FILE: usize = 1 << 20;
const MAX_BLOCKS: usize = 65_536;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    pub schema: u32,
    pub protocol: u32,
    pub blocks: BTreeMap<String, BlockPatch>,
}

/// Ordered operations on one block's property domains. `add` introduces
/// properties that do not exist locally (Mixin builder hooks), `replace`
/// overrides an existing property's ordered values (enum order or values),
/// and `remove` drops a property. Operations are applied remove, replace,
/// add; names must not overlap and every referenced property must exist
/// (or be absent for `add`) in the locally derived base.
#[derive(Debug, Default, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BlockPatch {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub add: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub replace: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
}

// Mirrors states::property: numeric domains are ascending and consecutive.
fn domain(values: &[String]) -> bool {
    if !(2..=states::MAX_VALUES).contains(&values.len())
        || values.iter().any(|v| !states::token(v))
        || values.iter().collect::<BTreeSet<_>>().len() != values.len()
    {
        return false;
    }
    if values
        .iter()
        .any(|v| v.bytes().all(|b| b.is_ascii_digit()))
    {
        let mut previous = None;
        for value in values {
            let Ok(n) = value.parse::<i32>() else {
                return false;
            };
            if n.to_string() != *value || previous.is_some_and(|p: i32| n != p + 1) {
                return false;
            }
            previous = Some(n);
        }
    }
    true
}

impl BlockPatch {
    fn validate(&self, id: &str) -> Result<(), String> {
        if self.add.is_empty() && self.replace.is_empty() && self.remove.is_empty() {
            return Err(format!("状态声明中方块 {id} 没有任何变更"));
        }
        let mut seen = BTreeSet::new();
        for (key, values) in self.add.iter().chain(&self.replace) {
            if !states::token(key) || !domain(values) {
                return Err(format!("状态声明中方块 {id} 的属性 {key} 无效"));
            }
            if !seen.insert(key.as_str()) {
                return Err(format!("状态声明中方块 {id} 重复声明属性 {key}"));
            }
        }
        for key in &self.remove {
            if !states::token(key) || !seen.insert(key.as_str()) {
                return Err(format!("状态声明中方块 {id} 的移除属性 {key} 无效或重复"));
            }
        }
        let mut upper = 1usize;
        for values in self.add.values().chain(self.replace.values()) {
            upper = upper
                .checked_mul(values.len())
                .ok_or("方块状态声明过大")?;
        }
        if self.add.len() + self.replace.len() > states::MAX_PROPERTIES
            || upper > states::MAX_STATES_PER_BLOCK
        {
            return Err(format!("状态声明使 {id} 的属性或状态数量超限"));
        }
        Ok(())
    }

    pub(super) fn apply(&self, id: &str, base: &Domains) -> Result<Domains, String> {
        let mut out = base.clone();
        for key in &self.remove {
            if out.remove(key).is_none() {
                return Err(format!("状态声明要求删除 {id} 不存在的属性 {key}"));
            }
        }
        for (key, values) in &self.replace {
            if !out.contains_key(key) {
                return Err(format!("状态声明要求替换 {id} 不存在的属性 {key}"));
            }
            out.insert(key.clone(), values.clone());
        }
        for (key, values) in &self.add {
            if out.contains_key(key) {
                return Err(format!("状态声明要求添加 {id} 已存在的属性 {key}"));
            }
            out.insert(key.clone(), values.clone());
        }
        size(&out).ok_or_else(|| format!("状态声明使 {id} 的属性或状态数量超限"))?;
        Ok(out)
    }
}

impl Declaration {
    pub(super) fn validate(&self, profile: JavaProfile) -> Result<(), String> {
        if self.schema != 1 || self.protocol != profile.protocol() as u32 {
            return Err(format!(
                "无效的 {} 方块状态声明（schema 或协议版本不符）",
                profile.version()
            ));
        }
        if self.blocks.is_empty() || self.blocks.len() > MAX_BLOCKS {
            return Err("方块状态声明为空或包含过多方块".into());
        }
        let mut total = 0usize;
        for (id, patch) in &self.blocks {
            let Some((ns, path)) = id.split_once(':') else {
                return Err("无效的方块标识".into());
            };
            if !registry::valid_part(ns, false) || !registry::valid_part(path, true) {
                return Err(format!("无效的方块标识 {id}"));
            }
            patch.validate(id)?;
            let upper = patch
                .add
                .values()
                .chain(patch.replace.values())
                .try_fold(1usize, |n, values| n.checked_mul(values.len()))
                .ok_or("方块状态声明过大")?;
            total = total.checked_add(upper).ok_or("方块状态声明过大")?;
            if total > crate::mod_content::MAX_STATES as usize {
                return Err("方块状态声明过大".into());
            }
        }
        Ok(())
    }
}

// A user may import the declaration JSON directly. Store only the canonical
// validated form; never load code, class paths or file names from this input.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn package_declaration(
    bytes: &[u8],
    profile: JavaProfile,
) -> Result<(String, Vec<u8>), String> {
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    if bytes.len() > MAX_FILE {
        return Err("方块状态声明文件不能超过 1 MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "方块状态声明需要 UTF-8 编码")?;
    let declaration: Declaration = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("无法解析方块状态声明: {e}"))?;
    declaration.validate(profile)?;
    let data = serde_json::to_vec(&declaration).map_err(|e| e.to_string())?;
    if data.len() > MAX_FILE {
        return Err("方块状态声明超过 1 MiB".into());
    }
    let hash = format!("{:x}", Sha256::digest(&data));
    let id = format!("{PREFIX}{}", &hash[..12]);
    let mut package = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest = format!(
        r#"id = "{id}"
name = "Block state declaration (Fabric JAR)"
version = "1.0.0"
description = "Imported from a Fabric JAR state declaration ({})"
api = "0.2"
side = "both"
capabilities = ["registries"]
"#,
        profile.version()
    );
    package
        .start_file("horizon-mod.toml", opts)
        .map_err(|e| e.to_string())?;
    package
        .write_all(manifest.as_bytes())
        .map_err(|e| e.to_string())?;
    package
        .start_file(format!("assets/{id}{FILE}"), opts)
        .map_err(|e| e.to_string())?;
    package.write_all(&data).map_err(|e| e.to_string())?;
    let output = package.finish().map_err(|e| e.to_string())?.into_inner();
    horizon_mod_package::Package::read_stream(Cursor::new(&output))?;
    Ok((id, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str, profile: JavaProfile) -> Result<Declaration, String> {
        let declaration: Declaration =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        declaration.validate(profile)?;
        Ok(declaration)
    }

    fn domains(pairs: &[(&str, &[&str])]) -> Domains {
        pairs
            .iter()
            .map(|(key, values)| {
                (
                    (*key).to_owned(),
                    values.iter().map(|v| (*v).to_owned()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn declaration_applies_add_replace_remove() {
        let declaration = parse(
            r#"{
                "schema": 1,
                "protocol": 767,
                "blocks": {
                    "minecraft:oak_stairs": {
                        "add": {"soaked": ["true", "false"]},
                        "replace": {"facing": ["north", "south", "west", "east"]},
                        "remove": ["shape"]
                    },
                    "demo:pipe": {"replace": {"level": ["0", "1", "2"]}}
                }
            }"#,
            JavaProfile::V1_21_1,
        )
        .unwrap();
        let base = domains(&[
            ("facing", &["north", "south", "west", "east"]),
            ("shape", &["straight", "inner_left"]),
        ]);
        let patched = declaration.blocks["minecraft:oak_stairs"]
            .apply("minecraft:oak_stairs", &base)
            .unwrap();
        assert_eq!(patched.len(), 2);
        assert_eq!(patched["soaked"], ["true", "false"]);
        assert_eq!(patched["facing"], ["north", "south", "west", "east"]);
        assert!(!patched.contains_key("shape"));
        assert_eq!(size(&patched), Some(8));
    }

    #[test]
    fn declaration_rejects_invalid_shape_and_conflicts() {
        for text in [
            r#"{"schema": 2, "protocol": 767, "blocks": {"demo:a": {"remove": ["x"]}}}"#,
            r#"{"schema": 1, "protocol": 777, "blocks": {"demo:a": {"remove": ["x"]}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"add": {"x": ["only"]}}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"add": {"x": ["a", "a"]}}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"add": {"x": ["A", "b"]}}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"add": {"x": ["1", "3"]}}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"add": {"x": ["true", "false"]}, "replace": {"x": ["true", "false"]}}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"remove": ["x", "x"]}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"bad": {"remove": ["x"]}}}"#,
            r#"{"schema": 1, "protocol": 767, "blocks": {"demo:a": {"remove": ["x"]}}, "extra": 1}"#,
        ] {
            assert!(parse(text, JavaProfile::V1_21_1).is_err(), "{text}");
        }
    }

    #[test]
    fn declaration_26_3_accepts_mod_and_vanilla_blocks() {
        let profile = JavaProfile::V26_3;
        let declaration = parse(
            r#"{"schema":1,"protocol":777,"blocks":{"demo:pipe":{"replace":{"fluid":["empty","water","lava"]}}}}"#,
            profile,
        )
        .unwrap();
        assert_eq!(declaration.blocks.len(), 1);
        let vanilla = parse(
            r#"{"schema":1,"protocol":777,"blocks":{"minecraft:stone":{"add":{"wet":["true","false"]}}}}"#,
            profile,
        )
        .unwrap();
        assert_eq!(vanilla.blocks.len(), 1);
        assert!(parse(
            r#"{"schema":1,"protocol":767,"blocks":{"demo:pipe":{"remove":["x"]}}}"#,
            profile,
        )
        .is_err());
    }

    #[test]
    fn declaration_apply_requires_matching_base_and_limits() {
        let base = domains(&[("level", &["0", "1"])]);
        let replace = BlockPatch {
            replace: BTreeMap::from([(
                "ghost".into(),
                vec!["a".into(), "b".into()],
            )]),
            ..Default::default()
        };
        assert!(replace.apply("demo:a", &base).is_err());
        let add = BlockPatch {
            add: BTreeMap::from([("level".into(), vec!["0".into(), "1".into()])]),
            ..Default::default()
        };
        assert!(add.apply("demo:a", &base).is_err());
        let remove = BlockPatch {
            remove: vec!["ghost".into()],
            ..Default::default()
        };
        assert!(remove.apply("demo:a", &base).is_err());
        let mut wide = Domains::new();
        for i in 0..states::MAX_PROPERTIES {
            wide.insert(format!("p{i}"), vec!["a".into(), "b".into()]);
        }
        let extra = BlockPatch {
            add: BTreeMap::from([("z".into(), vec!["a".into(), "b".into()])]),
            ..Default::default()
        };
        assert!(extra.apply("demo:a", &wide).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn declaration_package_round_trip_is_canonical_and_hash_named() {
        let input = br#"{ "protocol": 767, "schema": 1, "blocks": { "demo:a": { "add": { "x": ["true","false"] } } } }"#;
        let (id, package) = package_declaration(input, JavaProfile::V1_21_1).unwrap();
        assert!(id.starts_with("state_decl_"));
        let manifest = horizon_mod_package::Package::read_stream(std::io::Cursor::new(&package))
            .unwrap()
            .manifest;
        assert_eq!(manifest.id, id);
        assert!(horizon_mod_package::mod_list::jar_profile(&manifest));
        assert_eq!(
            horizon_mod_package::mod_list::jar_version(&manifest),
            Some(horizon_mod_package::mod_list::JavaProfile::V1_21_1)
        );
        let reordered = br#"{"blocks":{"demo:a":{"add":{"x":["true","false"]}}},"protocol":767,"schema":1}"#;
        assert_eq!(package_declaration(reordered, JavaProfile::V1_21_1).unwrap().0, id);
        assert!(package_declaration(b"{}", JavaProfile::V1_21_1).is_err());
        assert!(package_declaration(&vec![b' '; MAX_FILE + 1], JavaProfile::V1_21_1).is_err());
        let input = br#"{"schema":1,"protocol":777,"blocks":{"demo:a":{"add":{"x":["true","false"]}}}}"#;
        let (id, package) = package_declaration(input, JavaProfile::V26_3).unwrap();
        let manifest = horizon_mod_package::Package::read_stream(std::io::Cursor::new(&package))
            .unwrap()
            .manifest;
        assert_eq!(manifest.id, id);
        assert_eq!(
            horizon_mod_package::mod_list::jar_version(&manifest),
            Some(JavaProfile::V26_3)
        );
        assert!(manifest.description.contains("26.3"));
        assert!(package_declaration(input, JavaProfile::V1_21_1).is_err());
    }
}
