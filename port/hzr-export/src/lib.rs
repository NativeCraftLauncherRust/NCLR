//! Shared core of `hzr-export`.
//!
//! The exporter used to be a single binary that pulled every table module into
//! one rustc codegen unit. With 46 path-included modules that made LLVM run out
//! of memory. It is now split:
//!
//! * this library holds the small, dependency-free helpers and the cheap
//!   jar/JSON commands;
//! * `src/main.rs` is a thin dispatcher for those cheap commands and forwards
//!   the heavy table commands to one of the per-group binaries in `src/bin/`;
//! * each `src/bin/hzr-export-<group>.rs` path-includes only the modules its own
//!   commands need (the same pattern the integration tests use), so no single
//!   rustc invocation sees all 46 modules.
//!
//! The table logic itself is untouched; the `export_*` functions below are the
//! bodies that used to live in `main.rs`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value};

/// Read the identity from the actual input, including on the device-only path.
/// Never mark a cached 26.3 jar as a freshly prepared 26.4.1 installation.
pub fn resource_manifest(path: &Path) -> Result<Value, String> {
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut jar = zip::ZipArchive::new(file).map_err(|e| format!("client jar: {e}"))?;
    let entry = jar.by_name("version.json").map_err(|e| format!("version.json: {e}"))?;
    if entry.size() > 65536 {
        return Err("version.json exceeds 64 KiB".into());
    }
    let version: Value = serde_json::from_reader(entry.take(65537))
        .map_err(|e| format!("version.json: {e}"))?;
    manifest_for_version(&version)
}

fn manifest_for_version(version: &Value) -> Result<Value, String> {
    let id = version["id"].as_str().unwrap_or_default();
    let data = version["world_version"].as_i64();
    match (id, data) {
        ("26.3", Some(5023)) | ("26.4.1", Some(5141)) => Ok(serde_json::json!({
            "schema": 7, "minecraft": id, "data_version": data,
        })),
        _ => Err(format!("unsupported client version {id:?}, world_version {data:?}")),
    }
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    #[test]
    fn keeps_release_and_data_version_together() {
        for (id, data) in [("26.3", 5023), ("26.4.1", 5141)] {
            let input = serde_json::json!({"id": id, "world_version": data});
            let manifest = manifest_for_version(&input).unwrap();
            assert_eq!(manifest["minecraft"], id);
            assert_eq!(manifest["data_version"], data);
            assert_eq!(manifest["schema"], 7);
        }
        for input in [
            serde_json::json!({"id": "26.4.1", "world_version": 5023}),
            serde_json::json!({"id": "26.3", "world_version": 5141}),
            serde_json::json!({"id": "26.4.1"}),
            Value::Null,
        ] {
            assert!(manifest_for_version(&input).is_err());
        }
    }
}

/// Pretty JSON exactly as the old binary wrote it.
pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("JSON is serializable")
}

/// Read every non-directory entry of a jar (zip) into memory.
pub fn read_zip(path: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_selected(path, |_| true)
}

fn read_selected(
    path: &str,
    accept: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let file = fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{path}: {e}"))?;
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| e.to_string())?.to_string();
        if !accept(&name) {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        files.insert(name, data);
    }
    Ok(files)
}

/// Serialize a `String -> String` map pretty with sorted keys and a trailing
/// newline, creating the parent directory.
pub fn write_string_map(out: &str, map: BTreeMap<String, String>) -> Result<(), String> {
    let mut object = Map::new();
    for (key, value) in map {
        object.insert(key, Value::String(value));
    }
    let text = pretty(&Value::Object(object));
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, text + "\n").map_err(|e| format!("{out}: {e}"))
}

type Documents = BTreeMap<String, Value>;

fn documents(jar: &str, prefixes: &[&str]) -> Result<Documents, String> {
    let files = read_selected(jar, |name| {
        name.ends_with(".json") && prefixes.iter().any(|prefix| name.starts_with(prefix))
    })?;
    files
        .into_iter()
        .map(|(name, data)| {
            let value = serde_json::from_slice(&data).map_err(|e| format!("{name}: {e}"))?;
            Ok((name, value))
        })
        .collect()
}

fn entries<'a>(
    docs: &'a Documents,
    prefix: &'a str,
) -> impl Iterator<Item = (&'a str, &'a str, &'a Value)> {
    docs.iter().filter_map(move |(name, value)| {
        let id = name.strip_prefix(prefix)?.strip_suffix(".json")?;
        Some((name.as_str(), id, value))
    })
}

fn write_documents(docs: &Documents, prefix: &str, out: &str) -> Result<(), String> {
    write_string_map(
        out,
        entries(docs, prefix)
            .map(|(_, id, value)| (format!("minecraft:{id}"), pretty(value)))
            .collect(),
    )
}

const DAMAGE: &str = "data/minecraft/damage_type/";

/// One ZIP scan for the four device tables. Keep the sorted order and last duplicate.
pub fn export_metadata(jar: &str, out: [&str; 4]) -> Result<(), String> {
    let prefixes = [
        "data/minecraft/tags/block/",
        "data/minecraft/tags/damage_type/",
        DAMAGE,
    ];
    let docs = documents(jar, &prefixes)?;
    for (prefix, path) in prefixes.into_iter().zip(out) {
        write_documents(&docs, prefix, path)?;
    }
    write_catalog(&docs, out[3], resource_manifest(Path::new(jar))?["data_version"].clone())
}

pub fn export_tags(jar: &str, out: &str, kind: &str) -> Result<(), String> {
    let prefix = format!("data/minecraft/tags/{kind}/");
    write_documents(&documents(jar, &[&prefix])?, &prefix, out)
}

pub fn export_damage_types(jar: &str, out: &str) -> Result<(), String> {
    write_documents(&documents(jar, &[DAMAGE])?, DAMAGE, out)
}

pub fn export_damage_catalog(jar: &str, out: &str) -> Result<(), String> {
    write_catalog(&documents(jar, &[DAMAGE])?, out, resource_manifest(Path::new(jar))?["data_version"].clone())
}

fn write_catalog(docs: &Documents, out: &str, data_version: Value) -> Result<(), String> {
    let mut types = Vec::new();
    for (name, id, value) in entries(docs, DAMAGE) {
        let object = value
            .as_object()
            .ok_or_else(|| format!("{name}: not an object"))?;
        let message = object
            .get("message_id")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name}: no message_id"))?;
        let scaling = object
            .get("scaling")
            .and_then(Value::as_str)
            .unwrap_or("when_caused_by_living_non_player");
        let exhaustion = object
            .get("exhaustion")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let effects = object
            .get("effects")
            .and_then(Value::as_str)
            .unwrap_or("hurt");
        let death = object
            .get("death_message_type")
            .and_then(Value::as_str)
            .unwrap_or("default");
        types.push((
            format!("minecraft:{id}"),
            message.to_owned(),
            scaling.to_owned(),
            format!("{:08x}", exhaustion.to_bits()),
            effects.to_owned(),
            death.to_owned(),
        ));
    }
    types.sort_by(|a, b| a.0.cmp(&b.0));
    let mut array = Vec::new();
    for (id, message, scaling, exhaustion, effects, death) in types {
        let mut row = Map::new();
        row.insert("id".into(), Value::String(id));
        row.insert("message_id".into(), Value::String(message));
        row.insert("exhaustion".into(), Value::String(exhaustion));
        row.insert("scaling".into(), Value::String(scaling));
        row.insert("effects".into(), Value::String(effects));
        row.insert("death_message_type".into(), Value::String(death));
        array.push(Value::Object(row));
    }
    let mut root = Map::new();
    root.insert("data_version".into(), data_version);
    root.insert("types".into(), Value::Array(array));
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(
        path,
        serde_json::to_string(&Value::Object(root)).map_err(|e| e.to_string())? + "\n",
    )
    .map_err(|e| format!("{out}: {e}"))
}

/// `player-float-ids.json`: a fixed constant table.
pub fn export_player_float_ids(out: &str) -> Result<(), String> {
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, "{\"health\":9,\"absorption\":17}\n").map_err(|e| format!("{out}: {e}"))
}

/// `_shared/occlusion.index`: a four-byte stamp.
pub fn export_occlusion_index(out: &str) -> Result<(), String> {
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, [1u8, 0, 0, 0]).map_err(|e| format!("{out}: {e}"))
}

/// `horizon-prepare.json`: the prepare stamp.
pub fn export_prepare_stamp(out: &str) -> Result<(), String> {
    let path = Path::new(out);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, "{\r\n  \"output_version\": 6\r\n}\r\n").map_err(|e| format!("{out}: {e}"))
}

/// Commands handled by the library itself (no table module needed).
pub fn run_light(args: &[String]) -> Option<Result<(), String>> {
    let result = match args {
        [cmd, jar, out] if cmd == "block-tags" => export_tags(jar, out, "block"),
        [cmd, jar, out] if cmd == "damage-tags" => export_tags(jar, out, "damage_type"),
        [cmd, jar, out] if cmd == "damage-types" => export_damage_types(jar, out),
        [cmd, jar, out] if cmd == "damage-catalog" => export_damage_catalog(jar, out),
        [cmd, _jar, out] if cmd == "player-float-ids" => export_player_float_ids(out),
        [cmd, _jar, out] if cmd == "occlusion-index" => export_occlusion_index(out),
        [cmd, _jar, out] if cmd == "prepare-stamp" => export_prepare_stamp(out),
        _ => return None,
    };
    Some(result)
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn metadata_ignores_unrelated_json_and_keeps_nested_ids() {
        let root = std::env::temp_dir().join(format!("hzr-meta-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let jar = root.join("client.jar");
        let mut zip = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
        for (path, data) in [
            ("data/minecraft/tags/block/a/b.json", r#"{"values":[]}"#),
            ("data/minecraft/tags/damage_type/c.json", r#"{"values":[]}"#),
            (
                "data/minecraft/damage_type/d.json",
                r#"{"message_id":"burn"}"#,
            ),
            ("version.json", r#"{"id":"26.4.1","world_version":5141}"#),
            ("assets/unused.json", "invalid"),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let paths = ["a", "b", "c", "d"].map(|name| root.join(name).to_string_lossy().into_owned());
        export_metadata(jar.to_str().unwrap(), paths.each_ref().map(String::as_str)).unwrap();
        let docs =
            paths.map(|path| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap());
        assert!(docs[0]["minecraft:a/b"].is_string());
        assert!(docs[1]["minecraft:c"].is_string());
        assert!(docs[2]["minecraft:d"].is_string());
        assert_eq!(docs[3]["data_version"], 5141);
        assert_eq!(docs[3]["types"][0]["message_id"], "burn");
        fs::remove_dir_all(root).unwrap();
    }
}
