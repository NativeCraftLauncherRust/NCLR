//! Fabric imports, negotiated registries and local client callbacks for Java Native Server.
use horizon_protocol::{Error, Result, buf::Reader, registry::Builtin};

mod mod_protocol;

pub const ITEM: &str = "netherite_nugget:netherite_nugget";
const SYNC: &str = "fabric:registry/sync";
const COMPLETE: &str = "fabric:registry/sync/complete";

pub const DUCK: &str = "duckmod:duck";
pub const DUCK_TEXTURE: &str = "duckmod:entity/duck/duck_temperate";
pub const DUCK_MODEL: &str = "duckmod:duck#main";
pub const DUCK_BABY: &str = "duckmod:duck#baby";
pub const DUCK_COLD: &str = "duckmod:duck#cold";
pub const DUCK_VARIANT: &str = "duckmod:duck_variant";
// Duck Mod 5.0.1, after verifying its two registered tracked-data handlers.
pub const DUCK_FIELD: (u8, i32) = (18, 44);

pub fn duck_appearance(variant: u8, baby: bool) -> (&'static str, &'static str) {
    match (variant, baby) {
        (1, false) => (DUCK_MODEL, "duckmod:entity/duck/duck_warm"),
        (1, true) => (DUCK_BABY, "duckmod:entity/duck/duck_warm_baby"),
        (2, false) => (DUCK_COLD, "duckmod:entity/duck/duck_cold"),
        (2, true) => (DUCK_BABY, "duckmod:entity/duck/duck_cold_baby"),
        (_, true) => (DUCK_BABY, "duckmod:entity/duck/duck_temperate_baby"),
        (_, false) => (DUCK_MODEL, DUCK_TEXTURE),
    }
}

fn check_overlay_class(size: usize, indexed: usize) -> std::result::Result<(), String> {
    if size > 512 * 1024 || indexed >= 4096 {
        return Err("vanilla overlay class size or count limit exceeded".into());
    }
    Ok(())
}

fn encode_overlay(
    overlay: &std::collections::BTreeMap<String, Vec<(String, String)>>,
) -> std::result::Result<Vec<u8>, String> {
    if overlay.len() > 256 || overlay.values().any(|methods| methods.len() > 4096) {
        return Err("vanilla overlay class or method limit exceeded".into());
    }
    let data = serde_json::to_vec(overlay).map_err(|e| e.to_string())?;
    if data.len() > 512 * 1024 {
        return Err("oversized vanilla overlay index".into());
    }
    Ok(data)
}


pub const MAX_JAR: usize = 256 * 1024 * 1024;
// Registration order observed on the unmodified 5.0.1 Fabric server.
pub const DUCK_ITEMS: [(&str, &str); 6] = [
    ("duck_spawn_egg", "chicken_spawn_egg"),
    ("white_egg", "egg"),
    ("green_egg", "egg"),
    ("cream_egg", "egg"),
    ("raw_duck", "chicken"),
    ("cooked_duck", "cooked_chicken"),
];
const SOUNDS: [&str; 12] = [
    "entity.baby_duck.ambient",
    "entity.baby_duck.death",
    "entity.duck.egg",
    "entity.baby_duck.hurt",
    "entity.duck.step",
    "entity.baby_duck.step",
    "entity.duck.ambient",
    "entity.duck.hurt",
    "entity.duck.death",
    "entity.duck_plucky.ambient",
    "entity.duck_plucky.hurt",
    "entity.duck_plucky.death",
];
const TRACKED: &str = "fabric-object-builder-api-v1:tracked_data_handler";

fn duck_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    names
        .into_iter()
        .map(|path| format!("duckmod:{path}"))
        .collect()
}

// Content mods normally receive alphabetical IDs. Change the report only
// for this exact set of additions. Never reorder vanilla or unrelated items.
pub(crate) fn order_registries(registries: &mut Vec<(&'static str, Vec<String>)>) {
    let expected = duck_names(DUCK_ITEMS.map(|(path, _)| path));
    let Some((_, items)) = registries
        .iter_mut()
        .find(|(key, _)| *key == "minecraft:item")
    else {
        return;
    };
    if items.len() == expected.len() && expected.iter().all(|name| items.contains(name)) {
        *items = expected;
        registries.push(("minecraft:sound_event", duck_names(SOUNDS)));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn check_jar_size(size: u64) -> std::result::Result<(), String> {
    if size > MAX_JAR as u64 {
        return Err("单个 JAR 文件不能超过 256 MiB。".into());
    }
    Ok(())
}

/// Check the open file before allocation. Reserve one extra byte to detect
/// growth during import without doubling a large input buffer.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_file(path: &std::path::Path) -> std::result::Result<(String, Vec<u8>), String> {
    convert_file_with_client(path, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn convert_file_with_client(
    path: &std::path::Path,
    client_jar: Option<&std::path::Path>,
) -> std::result::Result<(String, Vec<u8>), String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let report = extension.eq_ignore_ascii_case("tsv");
    let declaration = extension.eq_ignore_ascii_case("json");
    let profile = horizon_mod_package::mod_list::java_native_profile();
    if report || declaration {
        use horizon_mod_package::mod_list::JavaProfile;
        if report && profile != Some(JavaProfile::V1_21_1) {
            return Err("方块状态表需要 Java Native Server · 1.21.1。".into());
        }
        if declaration && profile.is_none() {
            return Err("方块状态声明需要 Java Native Server · 26.3 或 1.21.1。".into());
        }
        if report && size > 2 << 20 {
            return Err("状态表文件不能超过 2 MiB。".into());
        }
        if declaration && size > state_decl::MAX_FILE as u64 {
            return Err("方块状态声明文件不能超过 1 MiB。".into());
        }
    }
    check_jar_size(size)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size as usize + 1)
        .map_err(|e| e.to_string())?;
    file.take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != size {
        return Err("导入期间 JAR 文件大小发生变化，请重试。".into());
    }
    if report {
        layouts::package_report(&bytes)
    } else if declaration {
        state_decl::package_declaration(
            &bytes,
            profile.ok_or("方块状态声明需要 Java Native Server。")?,
        )
    } else {
        convert_with_vanilla(&bytes, vanilla_targets(&bytes, client_jar).as_ref())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn vanilla_targets(
    bytes: &[u8],
    client_jar: Option<&std::path::Path>,
) -> Option<std::collections::BTreeMap<String, Vec<u8>>> {
    client_jar.filter(|path| path.is_file())
        .and_then(|path| collect_vanilla_targets(bytes, path).ok())
        .filter(|targets| !targets.is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_vanilla_targets(
    mod_bytes: &[u8],
    client_jar: &std::path::Path,
) -> std::result::Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::{Cursor, Read};
    use zip::ZipArchive;
    const MAX_TARGETS: usize = 256;
    const MAX_TARGET_BYTES: usize = 4 * 1024 * 1024;
    let mut map = BTreeMap::new();
    let mut jar = ZipArchive::new(Cursor::new(mod_bytes)).map_err(|e| e.to_string())?;
    let Some((_, manifest)) = mod_protocol::read_manifest(&mut jar)? else {
        return Ok(map);
    };
    let configs = read_mixin_configs(std::slice::from_mut(&mut jar), &manifest);
    if configs.is_empty() {
        return Ok(map);
    }
    let mut targets = BTreeSet::new();
    for config in &configs {
        for name in config.mixins.iter().chain(&config.client) {
            let Ok(entry) = jar.by_name(&format!("{name}.class")) else {
                continue;
            };
            if entry.size() > 512 * 1024 {
                continue;
            }
            let mut bytes = Vec::new();
            if entry.take(512 * 1024 + 1).read_to_end(&mut bytes).is_err()
                || bytes.len() > 512 * 1024
            {
                continue;
            }
            if let Ok(names) = hzr_java_runtime::mixin::target_names_with_refmap(
                &bytes,
                config.reference_map.as_ref(),
            ) {
                targets.extend(names);
            }
        }
    }
    if targets.is_empty() {
        return Ok(map);
    }
    let file = std::fs::File::open(client_jar).map_err(|e| e.to_string())?;
    let mut client = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut total = 0usize;
    for target in targets.into_iter().take(MAX_TARGETS) {
        let Ok(entry) = client.by_name(&format!("{target}.class")) else {
            continue;
        };
        let size = entry.size() as usize;
        if size > 512 * 1024 || total + size > MAX_TARGET_BYTES {
            continue;
        }
        let mut bytes = Vec::with_capacity(size);
        if entry.take(size as u64 + 1).read_to_end(&mut bytes).is_err()
            || bytes.len() != size
        {
            continue;
        }
        total += size;
        map.insert(target, bytes);
    }
    Ok(map)
}

/// Only exact audited archives use dedicated profiles.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert(bytes: &[u8]) -> std::result::Result<(String, Vec<u8>), String> {
    convert_with_vanilla(bytes, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn convert_with_vanilla(
    bytes: &[u8],
    vanilla: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
) -> std::result::Result<(String, Vec<u8>), String> {
    use serde_json::{Map, Value};
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    check_jar_size(bytes.len() as u64)?;
    let digest = format!("{:x}", Sha256::digest(bytes));
    let (id, name, version, items, languages): (_, _, _, &[(&str, &str)], &[&str]) =
        match (bytes.len(), digest.as_str()) {
            (32705, "92b837b720d557d4f8605e9f5c08e5580f7cc620925c740744ecbc0a38d1b70a") => (
                "netherite_nugget",
                "Netherite Nuggets",
                "1.7.0",
                &[("netherite_nugget", "iron_nugget")],
                &[
                    "en_us", "es_es", "es_mx", "fr_ca", "fr_fr", "lol_us", "pl_pl",
                ],
            ),
            (319974, "35f71f200cef0985012af88c55da6bd61c832c5e66f2f91b3b8f55dc84223f23") => (
                "duckmod",
                "Duck Mod",
                "5.0.1",
                &DUCK_ITEMS,
                &["ar_sa", "en_us", "es_es"],
            ),
            _ => return convert_generic_with_vanilla(
                bytes,
                horizon_mod_package::mod_list::java_native_profile()
                    .unwrap_or(horizon_mod_package::mod_list::JavaProfile::V26_3),
                vanilla,
            ),
        };
    if horizon_mod_package::mod_list::java_native_profile()
        == Some(horizon_mod_package::mod_list::JavaProfile::V1_21_1)
    {
        return Err("此 JAR 仅适用于 Java Native Server · 26.3。".into());
    }
    let mut jar = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let fabric_metadata = mod_protocol::read_manifest(&mut jar)?;
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut write = |name: &str, data: &str| -> std::result::Result<(), String> {
        out.start_file(name, options).map_err(|e| e.to_string())?;
        out.write_all(data.as_bytes()).map_err(|e| e.to_string())
    };
    write(
        "horizon-mod.toml",
        &format!(
            r#"id = "{id}"
name = "{name} (Fabric 26.3)"
version = "{version}"
description = "Imported from a Fabric JAR for Java Native Server"
api = "0.2"
side = "both"
capabilities = ["registries"]
"#
        ),
    )?;
    if let Some((_, meta)) = fabric_metadata
        && let Some(data) = mod_protocol::export(&meta, &mut jar)?
    {
        write(
            &mod_protocol::path(id),
            std::str::from_utf8(&data).map_err(|e| e.to_string())?,
        )?;
    }
    let mut assets = Vec::new();
    for (path, template) in items {
        write(
            &format!("data/{id}/horizon/item/{path}.json"),
            &format!(r#"{{"template":"minecraft:{template}"}}"#),
        )?;
        assets.extend([
            format!("items/{path}.json"),
            format!("models/item/{path}.json"),
            format!("textures/item/{path}.png"),
        ]);
    }
    assets.extend(languages.iter().map(|lang| format!("lang/{lang}.json")));
    if id == "duckmod" {
        let mut extracted = hzr_export_models::static_layers(bytes)
            .map_err(|e| format!("Duck Mod model extraction failed: {e}"))?;
        let mut models = Map::new();
        for (key, class) in [
            (DUCK_MODEL, "AdultDuckModel"),
            (DUCK_BABY, "BabyDuckModel"),
            (DUCK_COLD, "ColdDuckModel"),
        ] {
            let factory = format!("duck/modid/client/entity/{class}.createBodyLayer");
            let part = extracted
                .remove(&factory)
                .ok_or_else(|| format!("Duck Mod model factory missing: {factory}"))?;
            models.insert(key.into(), part);
        }
        write(
            "data/duckmod/horizon_entity_model/duck.json",
            &serde_json::to_string(&Value::Object(models)).map_err(|e| e.to_string())?,
        )?;
        write(
            "data/duckmod/horizon/entity_type/duck.json",
            &format!(
                r#"{{"template":"minecraft:chicken","width":0.4,"height":0.7,"eye_height":0.644,"texture":"duckmod:entity/duck/duck_temperate","model":"{DUCK_MODEL}"}}"#
            ),
        )?;
        write(
            "data/duckmod/horizon/entity_type/white_egg.json",
            r#"{"template":"minecraft:snowball","item":"duckmod:white_egg"}"#,
        )?;
        for variant in 0..3 {
            for baby in [false, true] {
                let (_, texture) = duck_appearance(variant, baby);
                assets.push(format!(
                    "textures/{}.png",
                    texture.trim_start_matches("duckmod:")
                ));
            }
        }
        assets.push("sounds.json".into());
        for entry in jar.file_names() {
            let entry = entry.map_err(|e| e.to_string())?;
            if let Some(path) = entry.strip_prefix("assets/duckmod/")
                && path.starts_with("sounds/mob/duck/")
                && path.ends_with(".ogg")
            {
                assets.push(path.to_owned());
            }
        }
    }
    for suffix in assets {
        let path = format!("assets/{id}/{suffix}");
        let mut src = jar.by_name(&path).map_err(|e| e.to_string())?;
        out.start_file(path, options).map_err(|e| e.to_string())?;
        std::io::copy(&mut src, &mut out).map_err(|e| e.to_string())?;
    }
    let data = out.finish().map_err(|e| e.to_string())?.into_inner();
    horizon_mod_package::Package::read_stream(Cursor::new(&data))?;
    Ok((id.to_owned(), data))
}

#[cfg(not(target_arch = "wasm32"))]
fn read_zip_entry<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
    budget: &mut usize,
    max_size: usize,
) -> Option<Vec<u8>> {
    use std::io::Read;
    let entry = archive.by_name(name).ok()?;
    let size = usize::try_from(entry.size()).ok()?;
    if size > max_size || size > *budget {
        return None;
    }
    *budget -= size;
    let mut data = Vec::with_capacity(size);
    if entry.take((size + 1) as u64).read_to_end(&mut data).is_err()
        || data.len() != size
    {
        return None;
    }
    Some(data)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_mixin_configs<R: std::io::Read + std::io::Seek>(
    archives: &mut [zip::ZipArchive<R>],
    manifest: &serde_json::Value,
) -> Vec<hzr_java_runtime::mixin::MixinConfig> {
    let Some(list) = manifest.get("mixins").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut configs = Vec::new();
    let mut budget = 2 * 1024 * 1024usize;
    for entry in list.iter().take(128) {
        if entry.get("environment").and_then(serde_json::Value::as_str) == Some("server") {
            continue;
        }
        let Some(file) = entry
            .as_str()
            .or_else(|| entry.get("config").and_then(serde_json::Value::as_str))
        else {
            continue;
        };
        if file.len() > 256 || file.starts_with('/') || file.contains("..") {
            continue;
        }
        let mut config_data = None;
        for archive in archives.iter_mut() {
            if let Some(data) = read_zip_entry(archive, file, &mut budget, 256 * 1024) {
                config_data = Some(data);
                break;
            }
        }
        let Some(data) = config_data else {
            continue;
        };
        let Some(value) = mod_protocol::loader_json(&data) else {
            continue;
        };
        if let Ok(mut config) = hzr_java_runtime::mixin::parse_config(file, &value) {
            if let Some(refmap) = config.refmap.clone() {
                for archive in archives.iter_mut() {
                    if let Some(data) =
                        read_zip_entry(archive, &refmap, &mut budget, 1024 * 1024)
                    {
                        if let Ok(map) = hzr_java_runtime::mixin::ReferenceMap::parse(&data) {
                            config.reference_map = Some(map);
                            break;
                        }
                    }
                }
            }
            configs.push(config);
        }
    }
    configs
}

#[cfg(all(test, not(target_arch = "wasm32")))]
fn convert_generic(
    bytes: &[u8],
    profile: horizon_mod_package::mod_list::JavaProfile,
) -> std::result::Result<(String, Vec<u8>), String> {
    convert_generic_with_vanilla(bytes, profile, None)
}

#[cfg(not(target_arch = "wasm32"))]
fn convert_generic_with_vanilla(
    bytes: &[u8],
    profile: horizon_mod_package::mod_list::JavaProfile,
    vanilla: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
) -> std::result::Result<(String, Vec<u8>), String> {
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet, HashSet};
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    const MAX_ENTRIES: usize = 131_072;
    const MAX_FILE: u64 = 16 * 1024 * 1024;
    const MAX_EXPANDED: u64 = 256 * 1024 * 1024;
    const EXPANDED_LIMIT_ERROR: &str = "JAR 解压后的模组资源总量不能超过 256 MiB。";
    const MAX_NAMESPACES: usize = 1024;

    struct Resource {
        source: usize,
        index: usize,
        name: String,
        size: u64,
    }

    let digest = format!("{:x}", Sha256::digest(bytes));
    let mut jar = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if jar.has_duplicate_names() {
        return Err("duplicate JAR entries".into());
    }
    if jar.len() > MAX_ENTRIES {
        return Err("JAR entry limit exceeded".into());
    }

    let meta = mod_protocol::read_manifest(&mut jar)?;
    use horizon_mod_package::mod_list::JavaProfile;
    if let Some(("fabric.mod.json", value)) = &meta {
        mod_protocol::check_game(value, profile.version())?;
    }
    let (raw_id, raw_name, raw_version) = match meta.as_ref() {
        Some(("fabric.mod.json", value)) => (
            value["id"].as_str().map(str::to_owned),
            value["name"].as_str().map(str::to_owned),
            value["version"].as_str().map(str::to_owned),
        ),
        Some(("quilt.mod.json", value)) => {
            let loader = &value["quilt_loader"];
            (
                loader["id"].as_str().map(str::to_owned),
                loader["metadata"]["name"].as_str().map(str::to_owned),
                loader["version"].as_str().map(str::to_owned),
            )
        }
        _ => (None, None, None),
    };

    let mut candidates = Vec::new();
    // Preserve verified class files under the package's private NCLR asset
    // namespace.  They are loaded lazily by the Java runtime and never enter
    // the normal resource graph.
    let entries = meta
        .as_ref()
        .and_then(|(_, value)| hzr_fabric_runtime::Entrypoints::read(value));
    let mut runtime_classes = Vec::new();
    let mut class_images = BTreeMap::new();
    let mut class_names = HashSet::new();
    let mut class_budget = 16 * 1024 * 1024u64;
    let mut class_count = 0;
    let mut ui = hzr_export_models::screens::ScreenScan::default();
    let mut hints = BTreeMap::<String, String>::new();
    let mut namespaces = BTreeSet::new();
    let mut namespace_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut paths = HashSet::new();
    let mut planned = 0u64;
    let mut children = Vec::new();
    let protocol = if let Some((_, descriptor)) = &meta {
        mod_protocol::export_nested(descriptor, &mut jar, &mut |bytes| {
            if profile == JavaProfile::V1_21_1 { children.push(bytes); }
        })?
    } else {
        None
    };
    let mut sources = nested::archives(jar, &children, MAX_ENTRIES)?;
    let mut mixins = BTreeMap::new();
    let mut mixin_budget = 2 * 1024 * 1024;
    let mut complete = profile == JavaProfile::V1_21_1;
    for (source, jar) in sources.iter_mut().enumerate() {
        if complete {
            if let Some(index) = local_states::mixins(jar, &mut mixin_budget) {
                mixins.extend(index);
            } else {
                complete = false;
            }
        }
        for index in 0..jar.len() {
            let entry = jar.by_index_raw(index).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|e| e.to_string())?.into_owned();
            if name.contains("/nclr/fabric_runtime/") || name.ends_with(layouts::REPORT)
                || name.ends_with(state_decl::FILE)
                || name.ends_with(semantic::ORIGIN)
                || (source != 0 && !name.ends_with(".class") && !nested::model_asset(&name))
            {
                continue;
            }
            if name.ends_with(".class") {
                if name.starts_with("META-INF/") || name.starts_with("assets/")
                    || name.starts_with("data/") || name == "module-info.class" {
                    continue;
                }
                class_count += 1;
                if entry.size() > class_budget.min(512 * 1024) || class_count > 4096 {
                    continue;
                }
                let size = entry.size();
                drop(entry);
                class_budget = class_budget.saturating_sub(size + 1);
                let mut class = Vec::new();
                if let Ok(file) = jar.by_index(index)
                    && file.take(size + 1).read_to_end(&mut class).is_ok()
                    && class.len() as u64 == size
                {
                    if source == 0 {
                        ui.scan(&class);
                        for (key, codec) in hzr_export_models::component_codecs(&class) {
                            if hints.len() >= 1024 {
                                break;
                            }
                            hints.entry(key).and_modify(|v| v.clear()).or_insert(codec);
                        }
                    }
                    if (entries.is_some() || (profile == JavaProfile::V1_21_1 && protocol.is_some()))
                        && class
                            .get(4..8)
                            .is_some_and(|v| matches!(v, [0, 0, 0, 45..=70]))
                        && let Ok(binary) = hzr_java_runtime::Classes::default().insert(&class)
                        && name.strip_suffix(".class") == Some(&binary)
                        && class_names.insert(binary.clone())
                    {
                        if source == 0 {
                            class_images.insert(binary, class.clone());
                        }
                        runtime_classes.push(Resource {
                            source,
                            index,
                            name: name.clone(),
                            size,
                        });
                    }
                }
                continue;
            }
            if name.ends_with(".class")
                || name.ends_with(mod_protocol::SUFFIX)
                || name.ends_with("/nclr/fabric_component_codecs.json")
                || name.ends_with("/nclr/fabric_screens.json")
            {
                continue;
            }
            if !(name.starts_with("assets/") || name.starts_with("data/")) {
                continue;
            }
            if horizon_mod_package::content::check_path(&name).is_err() {
                continue;
            }
            let mut parts = name.splitn(3, '/');
            let top = parts.next().unwrap_or("");
            let ns = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("");
            if is_shared_namespace(ns) {
                if !shared_path_allowed(top, ns, rest) {
                    continue;
                }
            } else if !valid_generic_namespace(ns) {
                continue;
            } else {
                if !namespaces.contains(ns) && namespaces.len() >= MAX_NAMESPACES {
                    continue;
                }
                namespaces.insert(ns.to_owned());
                *namespace_counts.entry(ns.to_owned()).or_default() += 1;
            }
            if !paths.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let size = entry.size();
            if size > MAX_FILE {
                continue;
            }
            planned = planned
                .checked_add(size)
                .ok_or("JAR resource size overflow")?;
            if planned > MAX_EXPANDED {
                return Err(EXPANDED_LIMIT_ERROR.into());
            }
            candidates.push(Resource { source, index, name, size });
        }
    }
    if meta.is_none() && candidates.is_empty() {
        return Err("JAR does not contain Fabric metadata or usable assets/data".into());
    }

    let fallback_id = namespace_counts
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(ns, _)| ns.clone());
    let id = raw_id
        .as_deref()
        .filter(|raw| !raw.trim().is_empty())
        .map(|raw| generic_mod_id(raw, &digest))
        .or_else(|| {
            fallback_id
                .as_deref()
                .map(|raw| generic_mod_id(raw, &digest))
        })
        .unwrap_or_else(|| format!("jar_{}", &digest[..12]));
    namespaces.remove(&id);
    if let Some(original) = raw_id.as_deref()
        && valid_generic_namespace(original)
    {
        namespaces.insert(original.to_owned());
    }
    namespaces.remove(&id);
    if namespaces.len() > MAX_NAMESPACES {
        return Err("Fabric JAR uses too many resource namespaces".into());
    }
    let namespaces: Vec<String> = namespaces.into_iter().collect();

    let display = format!(
        "{} (Fabric JAR)",
        generic_mod_name(raw_name.as_deref(), raw_id.as_deref(), &id)
    );
    // Keep the original 26.3 manifest byte-for-byte for in-place upgrades.
    let suffix = if profile == JavaProfile::V1_21_1 { " (1.21.1)" } else { "" };
    let mut manifest = format!(
        "id = \"{id}\"\nname = {}\nversion = {}\ndescription = \"Imported from a Fabric JAR for Java Native Server{suffix}\"\napi = \"0.2\"\nside = \"both\"\ncapabilities = [\"registries\"]\n",
        serde_json::to_string(&display).map_err(|e| e.to_string())?,
        serde_json::to_string(&generic_mod_version(raw_version.as_deref()))
            .map_err(|e| e.to_string())?,
    );
    if !namespaces.is_empty() {
        manifest.push_str(&format!(
            "namespaces = {}\n",
            serde_json::to_string(&namespaces).map_err(|e| e.to_string())?
        ));
    }

    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut expanded = manifest.len() as u64;
    out.start_file("horizon-mod.toml", opts)
        .map_err(|e| e.to_string())?;
    out.write_all(manifest.as_bytes())
        .map_err(|e| e.to_string())?;
    // Resource-only archives also need a verifiable source for a full reload.
    {
        let source = serde_json::to_vec(&serde_json::json!({
            "sha256": digest, "class_files": class_count, "retained": runtime_classes.len()
        })).map_err(|e| e.to_string())?;
        expanded += source.len() as u64;
        out.start_file(format!("assets/{id}{}", semantic::ORIGIN), opts).map_err(|e| e.to_string())?;
        out.write_all(&source).map_err(|e| e.to_string())?;
    }
    if let Some(data) = protocol {
        // A complete empty index excludes server-only and undeclared mixins.
        // Asset-only archives have no candidate classes or runtime metadata.
        if complete && class_count > 0 {
            let bytes = serde_json::to_vec(&mixins).map_err(|e| e.to_string())?;
            if bytes.len() <= 512*1024 {
                expanded += bytes.len() as u64;
                out.start_file(format!("assets/{id}{}",local_states::MIXINS),opts).map_err(|e|e.to_string())?;
                out.write_all(&bytes).map_err(|e|e.to_string())?;
            }
        }
        expanded += data.len() as u64;
        out.start_file(mod_protocol::path(&id), opts)
            .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    hints.retain(|key, codec| {
        !codec.is_empty()
            && key.split_once(':').is_some_and(|(ns, path)| {
                (ns == id || namespaces.iter().any(|s| s == ns))
                    && valid_generic_namespace(ns)
                    && registry::valid_part(path, true)
            })
    });
    if !hints.is_empty() {
        let json = serde_json::to_vec(&hints).map_err(|e| e.to_string())?;
        expanded += json.len() as u64;
        out.start_file(
            format!("assets/{id}/nclr/fabric_component_codecs.json"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&json).map_err(|e| e.to_string())?;
    }
    let mut screens = ui.finish(raw_id.as_deref().unwrap_or(&id));
    screens::checked(
        &mut screens,
        |ns| ns == id || namespaces.iter().any(|s| s == ns),
        |path| paths.contains(path),
    );
    if !screens.is_empty() {
        let json = serde_json::to_vec(&screens).map_err(|e| e.to_string())?;
        if json.len() <= 512 * 1024 {
            expanded += json.len() as u64;
            out.start_file(format!("assets/{id}/nclr/fabric_screens.json"), opts)
                .map_err(|e| e.to_string())?;
            out.write_all(&json).map_err(|e| e.to_string())?;
        }
    }
    let mut runtime_enabled = false;
    let mut vanilla_runtime: Vec<(String, Vec<u8>)> = Vec::new();
    let mut vanilla_overlay: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    if let Some(mut entrypoints) = entries.filter(|e| {
        e.main
            .iter()
            .chain(&e.client)
            .any(|s| runtime_classes.iter().any(|r| {
                r.source == 0 && r.name.strip_suffix(".class") == Some(s.as_str())
            }))
    }) {
        // Keep the loader id even if the HMOD filename was normalized.
        entrypoints.namespaces.extend(
            namespaces
                .iter()
                .filter(|ns| hzr_fabric_runtime::valid_namespace(ns))
                .cloned(),
        );
        entrypoints.namespaces.insert(id.clone());
        let data = serde_json::to_vec(&entrypoints).map_err(|e| e.to_string())?;
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        out.start_file(
            format!("assets/{id}/nclr/fabric_runtime/entrypoints.json"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
        runtime_enabled = true;
    } else if profile != JavaProfile::V1_21_1 {
        runtime_classes.clear();
    }
    if runtime_enabled
        && let Some((_, manifest)) = &meta
    {
        let configs = read_mixin_configs(&mut sources, manifest);
        if !configs.is_empty() {
            let mut vanilla_originals: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            if let Some(vanilla) = vanilla {
                let mut targets = BTreeSet::new();
                for config in &configs {
                    for name in config.mixins.iter().chain(&config.client) {
                        if let Some(bytes) = class_images.get(name) {
                            if let Ok(names) =
                                hzr_java_runtime::mixin::target_names_with_refmap(
                                    bytes,
                                    config.reference_map.as_ref(),
                                )
                            {
                                for target in names {
                                    if !class_images.contains_key(&target) {
                                        targets.insert(target);
                                    }
                                }
                            }
                        }
                    }
                }
                let mut budget = class_budget.min(4 * 1024 * 1024);
                for target in targets.into_iter().take(256) {
                    let Some(bytes) = vanilla.get(&target) else {
                        continue;
                    };
                    if bytes.len() > 512 * 1024 || bytes.len() as u64 > budget {
                        continue;
                    }
                    if hzr_java_runtime::Classes::default().insert(bytes).is_err() {
                        continue;
                    }
                    budget -= bytes.len() as u64;
                    class_images.insert(target.clone(), bytes.clone());
                    vanilla_originals.insert(target, bytes.clone());
                }
            }
            let report = hzr_java_runtime::mixin::transform(&mut class_images, &configs);
            for skipped in report.skipped.iter().take(8) {
                log::warn!("Fabric mixin: {skipped}");
            }
            if report.skipped.len() > 8 {
                log::warn!(
                    "Fabric mixin: {} more entries skipped",
                    report.skipped.len() - 8
                );
            }
            if !report.applied.is_empty() {
                log::info!("Fabric mixin applied: {}", report.applied.join(", "));
            }
            for (target, original) in &vanilla_originals {
                let Some(transformed) = class_images.get(target) else {
                    continue;
                };
                if transformed == original {
                    continue;
                }
                let Ok(original_class) = hzr_java_runtime::mixin::ClassFile::parse(original) else {
                    continue;
                };
                let Ok(transformed_class) = hzr_java_runtime::mixin::ClassFile::parse(transformed)
                else {
                    continue;
                };
                let mut methods = Vec::new();
                for method in &transformed_class.methods {
                    let changed = original_class
                        .methods
                        .iter()
                        .find(|m| m.name == method.name && m.descriptor == method.descriptor)
                        .map(|m| {
                            m.access != method.access
                                || m.code.as_ref().map(|c| &c.code)
                                    != method.code.as_ref().map(|c| &c.code)
                        })
                        .unwrap_or(true);
                    if changed {
                        methods.push((method.name.clone(), method.descriptor.clone()));
                    }
                }
                let fields_changed = transformed_class.fields.len() != original_class.fields.len()
                    || transformed_class.fields.iter().any(|field| {
                        !original_class.fields.iter().any(|original| {
                            original.name == field.name
                                && original.descriptor == field.descriptor
                                && original.access == field.access
                        })
                    });
                if methods.is_empty() && !fields_changed {
                    continue;
                }
                vanilla_runtime.push((target.clone(), transformed.clone()));
                vanilla_overlay.insert(target.clone(), methods);
            }
        }
    }
    let mut copied = 0;
    for resource in candidates {
        let mut entry = sources[resource.source].by_index(resource.index).map_err(|e| e.to_string())?;
        let mut data = Vec::with_capacity(resource.size as usize);
        entry
            .by_ref()
            .take(MAX_FILE + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 != resource.size || data.len() as u64 > MAX_FILE {
            continue;
        }
        let output = data;
        if horizon_mod_package::content::check_bytes(&resource.name, &output).is_err() {
            continue;
        }
        expanded = expanded
            .checked_add(output.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        out.start_file(&resource.name, opts)
            .map_err(|e| e.to_string())?;
        out.write_all(&output).map_err(|e| e.to_string())?;
        // 1.21.1 predates the separate items/<id>.json definitions. Keep
        // the original model and point the pinned renderer at it.
        if profile == JavaProfile::V1_21_1
            && let Some((ns, path)) = resource.name.strip_prefix("assets/")
                .and_then(|p| p.strip_suffix(".json"))
                .and_then(|p| p.split_once("/models/item/"))
            && valid_generic_namespace(ns)
            && registry::valid_part(path, true)
            && !is_shared_namespace(ns)
        {
            let definition = format!("assets/{ns}/items/{path}.json");
            if paths.insert(definition.clone()) {
                let data = serde_json::to_vec(&serde_json::json!({
                    "model": {"type": "minecraft:model", "model": format!("{ns}:item/{path}")}
                })).map_err(|e| e.to_string())?;
                expanded += data.len() as u64;
                if expanded > MAX_EXPANDED || paths.len() > MAX_ENTRIES {
                    return Err("Fabric item definitions exceed resource limits".into());
                }
                out.start_file(definition, opts).map_err(|e| e.to_string())?;
                out.write_all(&data).map_err(|e| e.to_string())?;
            }
        }
        copied += 1;
    }
    let mut class_index = BTreeMap::new();
    let mut readonly = BTreeMap::new();
    for resource in runtime_classes {
        let internal = resource.name.strip_suffix(".class").unwrap_or(&resource.name);
        let mut data = if resource.source == 0 {
            class_images.get(internal).cloned()
        } else {
            None
        };
        if data.is_none() {
            let mut entry = sources[resource.source]
                .by_index(resource.index)
                .map_err(|e| e.to_string())?;
            let mut raw = Vec::with_capacity(resource.size as usize);
            entry
                .by_ref()
                .take(resource.size + 1)
                .read_to_end(&mut raw)
                .map_err(|e| e.to_string())?;
            if raw.len() as u64 != resource.size {
                continue;
            }
            data = Some(raw);
        }
        let data = data.unwrap_or_default();
        if data.len() > 512 * 1024 {
            continue;
        }
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        let file_name = format!("{:x}.class", Sha256::digest(resource.name.as_bytes()));
        // Declared children and libraries without an entrypoint supply
        // evidence only. The Java loader reads classes.json exclusively.
        let index = if runtime_enabled && resource.source == 0 {
            &mut class_index
        } else {
            &mut readonly
        };
        index.insert(
            resource.name.trim_end_matches(".class").replace('/', "."),
            file_name.clone(),
        );
        out.start_file(
            format!("assets/{id}/nclr/fabric_runtime/classes/{file_name}"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
        copied += 1;
    }
    for (internal, data) in vanilla_runtime {
        check_overlay_class(data.len(), class_index.len())?;
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        let file_name = format!("{:x}.class", Sha256::digest(format!("{internal}.class").as_bytes()));
        class_index.insert(internal.replace('/', "."), file_name.clone());
        out.start_file(
            format!("assets/{id}/nclr/fabric_runtime/classes/{file_name}"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
        copied += 1;
    }
    if !vanilla_overlay.is_empty() {
        let data = encode_overlay(&vanilla_overlay)?;
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        out.start_file(
            format!("assets/{id}/nclr/fabric_runtime/vanilla.json"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    if runtime_enabled {
        let services = runtime::service_index(&mut sources[0]);
        let data = serde_json::to_vec(&services).map_err(|e| e.to_string())?;
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        out.start_file(format!("assets/{id}/nclr/fabric_runtime/services.json"), opts)
            .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    for (file, class_index) in [("classes.json", class_index), ("analysis.json", readonly)] {
        if class_index.is_empty() {
            continue;
        }
        let data = serde_json::to_vec(&class_index).map_err(|e| e.to_string())?;
        expanded = expanded
            .checked_add(data.len() as u64)
            .ok_or("JAR resource size overflow")?;
        if expanded > MAX_EXPANDED {
            return Err(EXPANDED_LIMIT_ERROR.into());
        }
        out.start_file(
            format!("assets/{id}/nclr/fabric_runtime/{file}"),
            opts,
        )
        .map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    if meta.is_none() && copied == 0 {
        return Err("JAR contains no usable Fabric resources".into());
    }
    let package = out.finish().map_err(|e| e.to_string())?.into_inner();
    horizon_mod_package::Package::read_stream(Cursor::new(&package))?;
    Ok((id, package))
}

/// Preserve the bytes of the entire imported archive. Apply compatible model
/// substitutions only inside this validated JAR layer, before user packs.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn resolve_models<K>(
    files: &mut std::collections::BTreeMap<K, horizon_assets::resource_source::Resource>,
) where
    K: std::borrow::Borrow<str> + Ord + Clone,
{
    use horizon_assets::resource_source::Resource;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn local<'a>(id: &'a str, namespace: &str) -> Option<&'a str> {
        let (owner, path) = id.split_once(':')?;
        (owner == namespace && registry::valid_part(path, true)).then_some(path)
    }

    // Only use native templates with an unambiguous material assignment.
    // Mixed material or dynamically supplied geometry cannot be inferred.
    fn material(model: &Value) -> Option<String> {
        let slots = model.get("textures")?.as_object()?;
        let mut keys = slots.keys().filter(|k| *k != "particle");
        let key = keys.next()?;
        if keys.next().is_some()
            || !registry::valid_part(key, false)
            || model.get("parent").is_some()
        {
            return None;
        }
        let elements = model.get("elements")?.as_array()?;
        if !(1..=256).contains(&elements.len()) {
            return None;
        }
        let reference = format!("#{key}");
        for element in elements {
            for name in ["from", "to"] {
                let coords = element.get(name)?.as_array()?;
                if coords.len() != 3
                    || !coords
                        .iter()
                        .all(|n| n.as_f64().is_some_and(|v| (-16.0..=32.0).contains(&v)))
                {
                    return None;
                }
            }
            let faces = element.get("faces")?.as_object()?;
            if faces.is_empty()
                || !faces
                    .values()
                    .all(|face| face.get("texture").and_then(Value::as_str) == Some(&reference))
            {
                return None;
            }
        }
        Some(key.clone())
    }

    fn texture<'a, K: std::borrow::Borrow<str> + Ord>(
        v: &'a Value,
        ns: &str,
        files: &BTreeMap<K, Resource>,
        in_textures: bool,
    ) -> Option<&'a str> {
        match v {
            Value::Object(o) => o.iter().find_map(|(key, v)| {
                texture(
                    v,
                    ns,
                    files,
                    in_textures || key.to_ascii_lowercase().contains("texture"),
                )
            }),
            Value::Array(a) => a.iter().find_map(|v| texture(v, ns, files, in_textures)),
            Value::String(s) if in_textures => {
                let path = local(s, ns)?;
                files
                    .contains_key(&format!("assets/{ns}/textures/{path}.png"))
                    .then_some(s.as_str())
            }
            _ => None,
        }
    }

    let mut budget = 16 * 1024 * 1024u64;
    let mut read = |name: &str| -> Option<Value> {
        let data = files.get(name)?.read_limited(budget.min(256 * 1024)).ok()?;
        budget = budget.checked_sub(data.len() as u64)?;
        serde_json::from_slice(&data).ok()
    };
    let mut templates = BTreeMap::new();
    let mut replacements = BTreeMap::new();
    for name_key in files.keys() {
        let name = name_key.borrow();
        let Some((ns, path)) = name
            .strip_prefix("assets/")
            .and_then(|p| p.strip_suffix(".json"))
            .and_then(|p| p.split_once('/'))
        else {
            continue;
        };
        if !valid_generic_namespace(ns) {
            continue;
        }
        let fallback = (|| -> Option<Value> {
            if path.starts_with("items/") {
                let mut root = read(name)?;
                let node = root.get_mut("model")?;
                local(node.get("type")?.as_str()?, ns)?;
                let base = node.get("base")?.as_str()?;
                let path = local(base, ns)?;
                if !files.contains_key(&format!("assets/{ns}/models/{path}.json")) {
                    return None;
                }
                *node = json!({"type":"minecraft:model","model":base});
                return Some(root);
            }
            if !path.starts_with("models/block/") {
                return None;
            }
            let root = read(name)?;
            if root.get("parent").is_some() || root.get("elements").is_some() {
                return None;
            }
            let loader = local(
                root.get("fabric:type")
                    .or_else(|| root.get("loader"))?
                    .as_str()?,
                ns,
            )?;
            let texture = texture(&root, ns, files, false)?;
            for suffix in ["_base", ""] {
                let parent = format!("block/{loader}{suffix}");
                let source = format!("assets/{ns}/models/{parent}.json");
                if source == *name {
                    continue;
                }
                let key = templates
                    .entry(source.clone())
                    .or_insert_with(|| material(&read(&source)?));
                if let Some(key) = key {
                    return Some(
                        json!({"parent":format!("{ns}:{parent}"),"textures":{(key.as_str()):texture,"particle":texture}}),
                    );
                }
            }
            Some(json!({"parent":"block/cube_all","textures":{"all":texture}}))
        })();
        if let Some(bytes) = fallback.and_then(|value| serde_json::to_vec(&value).ok()) {
            replacements.insert(name_key.clone(), Resource::bytes(bytes));
        }
    }
    files.extend(replacements);
}

/// A reimport may add generated protocol, codec, screen and runtime entries.
/// All previous members (including the manifest) must be identical. Compare
/// the compressed streams, so this check never expands an installed archive.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_codec_upgrade(old: &std::path::Path, new: &std::path::Path) -> bool {
    use std::{fs::File, io::Read, path::Path};
    fn compare(old: &Path, new: &Path) -> Option<bool> {
        let id = old.file_stem()?.to_str()?;
        let protocol = mod_protocol::path(id);
        let origin = format!("assets/{id}{}", semantic::ORIGIN);
        let codec = format!("assets/{id}/nclr/fabric_component_codecs.json");
        let screen = format!("assets/{id}/nclr/fabric_screens.json");
        let runtime = format!("assets/{id}/nclr/fabric_runtime/");
        for path in [old, new] {
            let m = path.symlink_metadata().ok()?;
            if !m.is_file() || m.len() > 256 * 1024 * 1024 {
                return None;
            }
        }
        let mut before = zip::ZipArchive::new(File::open(old).ok()?).ok()?;
        let mut after = zip::ZipArchive::new(File::open(new).ok()?).ok()?;
        if before.is_empty()
            || before.has_duplicate_names()
            || after.has_duplicate_names()
            || before.len() > 131072
            || !(1..=4104).contains(&after.len().checked_sub(before.len())?)
            || after.by_index_raw(0).ok()?.name_raw() != b"horizon-mod.toml"
        {
            return None;
        }
        // Linear merge. Do not expand either archive, nor allow a file to
        // shadow an existing member or be inserted twice.
        let mut added = std::collections::BTreeSet::new();
        let mut a = [0; 8192];
        let mut b = [0; 8192];
        let mut budget = 256 * 1024 * 1024u64;
        let mut index = 0;
        for j in 0..after.len() {
            let mut right = after.by_index_raw(j).ok()?;
            if !right.is_file() || right.encrypted() {
                return None;
            }
            let name = std::str::from_utf8(right.name_raw()).ok()?;
            if index == before.len()
                || before.by_index_raw(index).ok()?.name_raw() != right.name_raw()
            {
                if j == 0
                    || !(name == protocol
                        || name == origin
                        || name == codec
                        || name == screen
                        || name
                            .strip_prefix(&runtime)
                            .is_some_and(runtime::generated_path))
                    || !added.insert(name.to_owned())
                    || before.index_for_name(name).is_some()
                {
                    return None;
                }
                continue;
            }
            let mut left = before.by_index_raw(index).ok()?;
            if !left.is_file()
                || left.encrypted()
                || left.compression() != right.compression()
                || left.size() != right.size()
                || left.crc32() != right.crc32()
                || left.compressed_size() != right.compressed_size()
            {
                return None;
            }
            index += 1;
            let mut remaining = left.compressed_size();
            budget = budget.checked_sub(remaining)?;
            while remaining > 0 {
                let n = remaining.min(a.len() as u64) as usize;
                left.read_exact(&mut a[..n]).ok()?;
                right.read_exact(&mut b[..n]).ok()?;
                if a[..n] != b[..n] {
                    return None;
                }
                remaining -= n as u64;
            }
        }
        Some(index == before.len() && !added.is_empty())
    }
    compare(old, new).unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
fn generic_mod_id(raw: &str, digest: &str) -> String {
    let mut id = String::new();
    for byte in raw.bytes() {
        if id.len() == 64 {
            break;
        }
        id.push(match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'_' => byte as char,
            b'A'..=b'Z' => byte.to_ascii_lowercase() as char,
            _ => '_',
        });
    }
    if id.is_empty() {
        return format!("jar_{}", &digest[..12]);
    }
    if matches!(id.as_str(), "minecraft" | "c" | "horizon") || windows_device_name(&id) {
        return format!("jar_{}", &id[..id.len().min(60)]);
    }
    id
}

#[cfg(not(target_arch = "wasm32"))]
fn generic_mod_name(raw_name: Option<&str>, raw_id: Option<&str>, id: &str) -> String {
    let source = raw_name
        .filter(|name| !name.trim().is_empty())
        .or_else(|| raw_id.filter(|name| !name.trim().is_empty()))
        .unwrap_or(id);
    let cleaned: String = source
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        id.to_owned()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn generic_mod_version(raw: Option<&str>) -> String {
    let raw = raw.unwrap_or("").trim();
    let parsed = |value: &str| horizon_mod_package::dependencies::parse_version(value).is_ok();
    if !raw.is_empty() && parsed(raw) {
        return raw.to_owned();
    }
    let stripped = raw
        .strip_prefix('v')
        .or_else(|| raw.strip_prefix('V'))
        .unwrap_or(raw);
    if !stripped.is_empty() && parsed(stripped) {
        return stripped.to_owned();
    }
    let suffix: String = raw
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'-')
        .take(32)
        .map(char::from)
        .collect();
    let fallback = if suffix.is_empty() {
        "0.0.0+imported".to_owned()
    } else {
        format!("0.0.0+{suffix}")
    };
    if parsed(&fallback) {
        fallback
    } else {
        "0.0.0+imported".to_owned()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn windows_device_name(name: &str) -> bool {
    matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && matches!(name.as_bytes()[3], b'1'..=b'9'))
}

fn is_shared_namespace(namespace: &str) -> bool {
    matches!(namespace, "minecraft" | "c" | "horizon")
}

#[cfg(not(target_arch = "wasm32"))]
fn valid_generic_namespace(namespace: &str) -> bool {
    (1..=64).contains(&namespace.len())
        && !namespace.starts_with('.')
        && !namespace.ends_with('.')
        && !is_shared_namespace(namespace)
        && !windows_device_name(namespace)
        && namespace
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

#[cfg(not(target_arch = "wasm32"))]
fn shared_path_allowed(top: &str, namespace: &str, rest: &str) -> bool {
    match namespace {
        "minecraft" | "c" => {
            (top == "data" && rest.starts_with("tags/"))
                || (namespace == "minecraft" && top == "assets" && rest.starts_with("atlases/"))
        }
        "horizon" => {
            top == "data"
                && (rest == "tags/block/golem_heads.json"
                    || rest
                        .strip_prefix("tags/block/villager_secondary_poi/")
                        .and_then(|file| file.strip_suffix(".json"))
                        .is_some_and(|job| {
                            !job.is_empty()
                                && job.bytes().all(|b| {
                                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
                                })
                        }))
        }
        _ => false,
    }
}

mod adapt;
pub use adapt::adapt;
mod assets;
pub(crate) mod behavior;
mod layouts;
mod local_states;
#[cfg(not(target_arch = "wasm32"))]
mod nested;
mod registry;
pub mod semantic;
pub mod runtime;
pub mod screens;
mod state_decl;
mod states;

pub use assets::apply_armor_tags;
pub use behavior::item_lights;
pub(crate) use assets::{Catalog, prepare_assets};

pub fn with_local_registries(
    builtin: horizon_protocol::registry::Builtin,
    root: &std::path::Path,
) -> horizon_protocol::registry::Builtin {
    assets::with_local_registries(builtin, root)
}

pub fn local_items(root: &std::path::Path) -> Vec<String> {
    assets::local_items(root)
}
pub(crate) use registry::Handshake;
pub(crate) use states::StateOrders;
pub(crate) use layouts::Layouts;

#[cfg(test)]
mod tests {
    use super::registry::verify;
    use super::*;

    #[test]
    fn overlay_limits_match_runtime_reader() {
        assert!(check_overlay_class(512 * 1024, 4095).is_ok());
        assert!(check_overlay_class(512 * 1024 + 1, 0).is_err());
        assert!(check_overlay_class(1, 4096).is_err());
        let mut map = std::collections::BTreeMap::new();
        let method = ("ping".to_owned(), "()V".to_owned());
        map.insert("A".to_owned(), vec![method.clone(); 4096]);
        assert!(encode_overlay(&map).is_ok());
        map.get_mut("A").unwrap().push(method);
        assert!(encode_overlay(&map).is_err());
        map.insert("A".to_owned(), vec![("x".repeat(512 * 1024), "()V".into())]);
        assert!(encode_overlay(&map).is_err());
        map.clear();
        for i in 0..256 {
            map.insert(i.to_string(), vec![]);
        }
        assert!(encode_overlay(&map).is_ok());
        map.insert("extra".into(), vec![]);
        assert!(encode_overlay(&map).is_err());
    }
    use horizon_protocol::{buf::Writer, registry::Ids};

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn make_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::{Cursor, Write};
        use zip::{ZipWriter, write::SimpleFileOptions};
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            out.start_file(*name, opts).unwrap();
            out.write_all(bytes).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn package_names(package: &[u8]) -> Vec<String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut names = Vec::new();
        for i in 0..archive.len() {
            names.push(archive.by_index(i).unwrap().name().unwrap().into_owned());
        }
        names.sort();
        names
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn legacy_refresh_only_accepts_new_metadata_and_identical_original_files() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("demo.hmod");
        let new = dir.path().join("fresh.hmod");
        let manifest = ("horizon-mod.toml", b"id = \"demo\"".as_slice());
        let map = (
            "assets/demo/nclr/fabric_component_codecs.json",
            b"{}".as_slice(),
        );
        let asset = ("assets/demo/lang/en_us.json", b"abc".as_slice());
        std::fs::write(&old, make_jar(&[manifest, asset])).unwrap();
        std::fs::write(&new, make_jar(&[manifest, map, asset])).unwrap();
        assert!(is_codec_upgrade(&old, &new));
        assert!(!is_codec_upgrade(&old, &old));
        let screen = ("assets/demo/nclr/fabric_screens.json", b"{}".as_slice());
        let protocol = (
            "assets/demo/nclr/fabric_mod_protocol.json",
            b"[]".as_slice(),
        );
        for prior in [
            vec![manifest, asset],
            vec![manifest, map, asset],
            vec![manifest, map, screen, asset],
        ] {
            std::fs::write(&old, make_jar(&prior)).unwrap();
            std::fs::write(&new, make_jar(&[manifest, protocol, map, screen, asset])).unwrap();
            assert!(is_codec_upgrade(&old, &new));
        }
        for prior in [vec![manifest, asset], vec![manifest, map, asset]] {
            std::fs::write(&old, make_jar(&prior)).unwrap();
            std::fs::write(&new, make_jar(&[manifest, map, screen, asset])).unwrap();
            assert!(is_codec_upgrade(&old, &new));
            std::fs::write(&new, make_jar(&[manifest, map, screen, (asset.0, b"xyz")])).unwrap();
            assert!(!is_codec_upgrade(&old, &new));
        }
        std::fs::write(&old, make_jar(&[manifest, asset])).unwrap();
        std::fs::write(&new, make_jar(&[manifest, screen, asset])).unwrap();
        assert!(is_codec_upgrade(&old, &new));
        let entry = (
            "assets/demo/nclr/fabric_runtime/entrypoints.json",
            b"{}".as_slice(),
        );
        let index = (
            "assets/demo/nclr/fabric_runtime/classes.json",
            b"{}".as_slice(),
        );
        let class_name = format!(
            "assets/demo/nclr/fabric_runtime/classes/{}.class",
            "f".repeat(64)
        );
        let class = (class_name.as_str(), b"test".as_slice());
        std::fs::write(&new, make_jar(&[manifest, entry, index, class, asset])).unwrap();
        assert!(is_codec_upgrade(&old, &new));
        // A normal ZipWriter rejects duplicates. Rename a second same-length
        // member in both headers to exercise an archive supplied by a user.
        let shadow = entry.0.replace("entrypoints", "EntryPoints");
        let mut duplicate = make_jar(&[manifest, entry, (&shadow, b"x"), asset]);
        let mut headers = 0;
        for i in 0..=duplicate.len() - shadow.len() {
            let part = &mut duplicate[i..i + shadow.len()];
            if part == shadow.as_bytes() {
                part.copy_from_slice(entry.0.as_bytes());
                headers += 1;
            }
        }
        assert_eq!(headers, 2);
        for different in [
            duplicate,
            make_jar(&[
                manifest,
                ("assets/other/nclr/fabric_runtime/classes.json", b"{}"),
                asset,
            ]),
            make_jar(&[
                manifest,
                ("assets/demo/nclr/fabric_runtime/extra.json", b"{}"),
                asset,
            ]),
            make_jar(&[manifest, entry, index, class, (asset.0, b"xyz")]),
            make_jar(&[manifest, map, (asset.0, b"xyz")]),
            make_jar(&[
                manifest,
                ("assets/other/nclr/fabric_component_codecs.json", b"{}"),
                asset,
            ]),
            make_jar(&[manifest, map, asset, ("extra", b"")]),
            make_jar(&[("horizon-mod.toml", b"bad"), map, asset]),
            vec![0, 1, 2],
        ] {
            std::fs::write(&new, different).unwrap();
            assert!(!is_codec_upgrade(&old, &new));
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn generic_conversion_discards_injected_screens_and_invalid_class_files() {
        let jar = make_jar(&[
            ("fabric.mod.json", br#"{"id":"demo"}"#),
            ("assets/demo/nclr/fabric_source.json", br#"{"sha256":"forged"}"#),
            ("assets/demo/nclr/fabric_screens.json", b"{}"),
            ("assets/demo/nclr/fabric_runtime/classes.json", b"{}"),
            ("assets/demo/nclr/fabric_runtime/entrypoints.json", b"{}"),
            (
                "assets/foreign/nclr/fabric_runtime/classes/fake.class",
                b"bad",
            ),
            ("assets/demo/nclr/fabric_mod_protocol.json", b"{}"),
            ("assets/foreign/nclr/fabric_mod_protocol.json", b"{}"),
            ("assets/foreign/nclr/fabric_screens.json", b"{}"),
            (
                "Bad.class",
                b"net/minecraft/world/inventory/AbstractContainerMenu",
            ),
            ("assets/demo/lang/en_us.json", b"{}"),
        ]);
        let (_, pkg) = convert(&jar).unwrap();
        assert_eq!(
            package_names(&pkg),
            ["assets/demo/lang/en_us.json", "assets/demo/nclr/fabric_source.json", "horizon-mod.toml"]
        );
        use sha2::{Digest, Sha256};
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(pkg)).unwrap();
        let origin: serde_json::Value = serde_json::from_reader(
            archive.by_name("assets/demo/nclr/fabric_source.json").unwrap()
        ).unwrap();
        assert_eq!(origin["sha256"], format!("{:x}", Sha256::digest(jar)));
        assert_eq!(origin["retained"], 0);
    }

    #[test]
    fn metadata_extension_requires_an_exact_field_and_session() {
        use horizon_protocol::entity_data::{EntityData, Value};
        let data = [16, 8, 1, 18, 44, 2, 0xff];
        for field in [None, Some((17, 44)), Some((18, 43))] {
            assert_eq!(
                EntityData::read_with_id(&mut Reader::new(&data), field)
                    .unwrap()
                    .len(),
                1
            );
        }
        let values = EntityData::read_with_id(&mut Reader::new(&data), Some(DUCK_FIELD)).unwrap();
        assert!(matches!(
            values.as_slice(),
            [(16, 8, Value::Bool(true)), (18, 44, Value::Id(2))]
        ));
        assert!(EntityData::read_with_id(&mut Reader::new(&data[..5]), Some(DUCK_FIELD)).is_err());
    }

    #[test]
    fn exact_registry_required() {
        let mut local = Builtin::default();
        local.registries.insert(
            "minecraft:item".into(),
            Ids::from_names(vec!["minecraft:air".into(), ITEM.into()]),
        );
        let mut w = Writer::new();
        w.varint(1);
        w.string("");
        w.varint(1);
        w.string("item");
        w.u8(0);
        w.varint(2);
        for (ns, path, delta) in [("", "air", 0), ("netherite_nugget", "netherite_nugget", 1)] {
            w.string(ns);
            w.varint(1);
            w.varint(delta);
            w.varint(1);
            w.string(path);
        }
        verify(&w.data, local.clone(), false).unwrap();
        for n in 0..w.data.len() {
            assert!(verify(&w.data[..n], local.clone(), false).is_err());
        }
        for n in 0..w.data.len() {
            let mut bad = w.data.clone();
            bad[n] ^= 0xff;
            assert!(verify(&bad, local.clone(), false).is_err());
        }
        w.data.push(0);
        assert!(verify(&w.data, local.clone(), false).is_err());
    }

    #[test]
    fn duck_tables_are_complete_and_exclusive() {
        let mut local = Builtin::default();
        let mut w = Writer::new();
        w.varint(2);
        w.string("");
        w.varint(4);
        for (registry, paths) in [
            ("item", DUCK_ITEMS.map(|(name, _)| name).to_vec()),
            ("entity_type", vec!["duck", "white_egg"]),
            ("sound_event", SOUNDS.to_vec()),
            (
                "data_component_type",
                vec!["duck/variant", "duck/sound_variant"],
            ),
            (
                "tracked_data_handler",
                vec!["duck_variant", "duck_sound_variant"],
            ),
        ] {
            if registry == "tracked_data_handler" {
                w.string("fabric-object-builder-api-v1");
                w.varint(1);
            } else {
                let mut names = vec!["minecraft:base".to_owned()];
                if registry != "data_component_type" {
                    names.extend(duck_names(paths.iter().copied()));
                }
                local
                    .registries
                    .insert(format!("minecraft:{registry}"), Ids::from_names(names));
            }
            w.string(registry);
            w.u8(0);
            let has_base = registry != "tracked_data_handler";
            w.varint(if has_base { 2 } else { 1 });
            if has_base {
                w.string("");
                w.varint(1);
                w.varint(0);
                w.varint(1);
                w.string("base");
            }
            w.string("duckmod");
            w.varint(1);
            w.varint(i32::from(has_base));
            w.varint(paths.len() as i32);
            for path in paths {
                w.string(path);
            }
        }
        verify(&w.data, local.clone(), true).unwrap();
        assert!(verify(&w.data, local.clone(), false).is_err());
        assert!(verify(&w.data[..w.data.len() - 1], local.clone(), true).is_err());
        for key in [
            "minecraft:item",
            "minecraft:sound_event",
            "minecraft:entity_type",
        ] {
            let mut wrong = local.clone();
            wrong.registries.get_mut(key).unwrap().names.swap(0, 1);
            assert!(verify(&w.data, wrong, true).is_err());
        }
        *w.data.last_mut().unwrap() = b'!';
        assert!(verify(&w.data, local, true).is_err());
    }

    #[test]
    fn unrelated_archives_are_not_converted() {
        assert!(convert(b"PK").is_err());
        assert!(convert(&[0; 32705]).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn jar_import_limit_is_inclusive_and_checked_before_parsing() {
        let limit = 256u64 << 20;
        assert!(check_jar_size(limit).is_ok());
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(limit + 1).unwrap();
        assert!(convert_file(file.path()).unwrap_err().contains("256 MiB"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn legacy_item_models_are_mounted_only_for_their_profile() {
        use horizon_mod_package::mod_list::{JavaProfile::*, jar_version};
        let jar = make_jar(&[
            ("fabric.mod.json", br#"{"id":"demo","version":"2","depends":{"minecraft":["1.20.2","~1.21.1"]}}"#),
            ("assets/demo/models/item/widget.json", br#"{"parent":"minecraft:item/generated"}"#),
        ]);
        assert!(convert_generic(&jar, V26_3).unwrap_err().contains("26.3"));
        let (id, bytes) = convert_generic(&jar, V1_21_1).unwrap();
        assert_eq!(id, "demo");
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("demo.hmod");
        std::fs::write(&path, &bytes).unwrap();
        let manifest = horizon_mod_package::Package::read(&path).unwrap().manifest;
        assert_eq!(jar_version(&manifest), Some(V1_21_1));
        let content = horizon_mod_package::Content::read(&path, &manifest).unwrap();
        assert!(content.jar_assets_only);
        let item = content.file("assets/demo/items/widget.json").unwrap();
        let json: serde_json::Value = serde_json::from_slice(&item).unwrap();
        assert_eq!(json["model"]["model"], "demo:item/widget");
        let current = make_jar(&[
            ("fabric.mod.json", br#"{"id":"demo","version":"3","depends":{"minecraft":">=26.3"}}"#),
        ]);
        assert!(convert_generic(&current, V1_21_1).is_err());
        let (_, bytes) = convert_generic(&current, V26_3).unwrap();
        let m = horizon_mod_package::Package::read_stream(std::io::Cursor::new(bytes)).unwrap().manifest;
        assert_eq!(jar_version(&m), Some(V26_3));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn nested_libraries_supply_evidence_without_creating_guest_entrypoints() {
        use horizon_mod_package::mod_list::JavaProfile::V1_21_1;
        use std::io::Read;
        use sha2::Digest;
        // Minimal class with no methods, extends java.lang.Object.
        let class = b"\xca\xfe\xba\xbe\x00\x00\x00\x3d\x00\x05\x01\x00\x06demo/A\x07\x00\x01\x01\x00\x10java/lang/Object\x07\x00\x03\x00\x21\x00\x02\x00\x04\x00\x00\x00\x00\x00\x00\x00\x00";
        let child = make_jar(&[
            ("fabric.mod.json", br#"{"id":"shared","version":"1","entrypoints":{"main":["demo.A"]}}"#),
            ("demo/A.class", class),
            ("assets/lib/nclr/fabric_source.json", b"bad"),
        ]);
        let jar = make_jar(&[
            ("fabric.mod.json", br#"{"id":"lib","description":"a \"quoted\"
line","version":"1","jars":[{"file":"c.jar"}]}"#),
            ("c.jar", &child),
            ("demo/B.class", class),
            ("assets/lib/nclr/fabric_runtime/classes.json", b"bad"),
            ("assets/lib/nclr/fabric_source.json", b"bad"),
        ]);
        let (id, package) = convert_generic(&jar, V1_21_1).unwrap();
        assert_eq!(id, "lib");
        let names = package_names(&package);
        assert!(!names.iter().any(|n| n.ends_with("/entrypoints.json") || n.ends_with("/classes.json")));
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut read = |file: &str| {
            let mut data = Vec::new();
            zip.by_name(file).unwrap().read_to_end(&mut data).unwrap();
            serde_json::from_slice::<serde_json::Value>(&data).unwrap()
        };
        let index = read("assets/lib/nclr/fabric_runtime/analysis.json");
        assert_eq!(index.as_object().unwrap().len(), 1);
        assert!(index["demo.A"].is_string());
        let origin = read("assets/lib/nclr/fabric_source.json");
        assert_eq!(origin["class_files"], 2);
        assert_eq!(origin["retained"], 1);
        assert_eq!(origin["sha256"], format!("{:x}", sha2::Sha256::digest(&jar)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn nested_assets_require_a_declared_child_and_cannot_override_the_owner() {
        use horizon_mod_package::mod_list::JavaProfile::*;
        let child = make_jar(&[
            ("fabric.mod.json", br#"{"id":"art","version":"1"}"#),
            ("assets/art/models/item/gear.json", b"{}"),
            ("assets/art/blockstates/gear.json", br#"{"variants":{"":{"model":"art:block/gear"}}}"#),
            ("assets/art/models/block/gear.json", br#"{"child":true}"#),
            ("assets/art/nclr/state_report.json", b"{}"),
            ("assets/art/nclr/state_declaration.json", b"{}"),
            ("assets/art/nclr/fabric_runtime/entrypoints.json", b"{}"),
            ("data/art/recipes/gear.json", b"{}"),
        ]);
        let extra = make_jar(&[
            ("fabric.mod.json", br#"{"id":"extra","version":"1"}"#),
            ("assets/extra/models/item/skipped.json", b"{}"),
        ]);
        let jar = make_jar(&[
            ("fabric.mod.json", br#"{"id":"bundle","version":"1","jars":[{"file":"nested/art.jar"}]}"#),
            ("assets/bundle/nclr/state_report.json", b"{}"),
            ("assets/art/models/block/gear.json", b"{}"),
            ("nested/art.jar", &child),
            ("nested/extra.jar", &extra),
        ]);
        let (_, package) = convert_generic(&jar, V1_21_1).unwrap();
        let names = package_names(&package);
        assert!(names.iter().any(|p| p == "assets/art/items/gear.json"));
        assert!(names.iter().any(|p| p == "assets/art/blockstates/gear.json"));
        assert!(!names.iter().any(|p| p.contains("skipped") || p.contains("state_report")
            || p.contains("state_declaration") || p.contains("fabric_runtime") || p.starts_with("data/")));
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("assets/art/models/block/gear.json").unwrap(), &mut bytes).unwrap();
        assert_eq!(bytes, b"{}");
        let (_, other) = convert_generic(&jar, V26_3).unwrap();
        assert!(!package_names(&other).iter().any(|p| p.contains("/blockstates/")));
    }

    #[test]
    fn generic_fabric_export_preserves_resources_and_safe_metadata() {
        let meta = br#"{"id":"demo-mod","name":"Demo \"Mod\"","version":"1.2.3+26.3"}"#;
        let png = b"\x89PNG\r\n\x1a\n";
        let lang = br#"{"item.demo-mod.widget":"Widget"}"#;
        let recipe = br#"{"type":"minecraft:crafting_shapeless"}"#;
        let shared = br#"{"sprite":"shared-lib:item/x"}"#;
        let atlas = br#"{"sources":[]}"#;
        let tag = br#"{"values":["demo-mod:widget"]}"#;
        let jar = make_jar(&[
            ("fabric.mod.json", meta),
            ("assets/demo-mod/textures/item/widget.png", png),
            ("assets/demo-mod/lang/en_us.json", lang),
            ("data/demo-mod/recipe/widget.json", recipe),
            ("assets/shared-lib/models/item/x.json", shared),
            ("assets/minecraft/atlases/blocks.json", atlas),
            ("data/minecraft/tags/item/demo.json", tag),
            ("data/c/tags/item/demo.json", tag),
            ("data/horizon/tags/block/golem_heads.json", b"{}"),
            ("assets/demo-mod/run.sh", b"#!/bin/sh\nexit 0\n"),
            ("assets/minecraft/lang/en_us.json", b"{}"),
            ("assets/Bad/Upper.png", png),
            ("data/horizon/other.json", b"{}"),
            ("com/example/Mod.class", b"\xca\xfe\xba\xbe"),
            ("META-INF/jars/nested.jar", b"PK"),
        ]);
        let (id, package) = convert(&jar).unwrap();
        assert_eq!(id, "demo_mod");
        let parsed = horizon_mod_package::Package::read_stream(std::io::Cursor::new(&package))
            .unwrap()
            .manifest;
        assert_eq!(parsed.id, "demo_mod");
        assert_eq!(parsed.name, "Demo \"Mod\" (Fabric JAR)");
        assert_eq!(parsed.version, "1.2.3+26.3");
        assert_eq!(
            parsed.capabilities,
            [horizon_mod_package::Capability::Registries]
        );
        assert_eq!(parsed.namespaces, ["demo-mod", "shared-lib"]);
        assert!(parsed.description.starts_with("Imported from a Fabric JAR"));
        assert_eq!(
            package_names(&package),
            [
                "assets/demo-mod/lang/en_us.json",
                "assets/demo-mod/textures/item/widget.png",
                "assets/demo_mod/nclr/fabric_mod_protocol.json",
                "assets/demo_mod/nclr/fabric_source.json",
                "assets/minecraft/atlases/blocks.json",
                "assets/shared-lib/models/item/x.json",
                "data/c/tags/item/demo.json",
                "data/demo-mod/recipe/widget.json",
                "data/horizon/tags/block/golem_heads.json",
                "data/minecraft/tags/item/demo.json",
                "horizon-mod.toml",
            ]
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn generic_fabric_export_allows_empty_resources_and_normalizes_metadata() {
        let meta = br#"{"id":"con","name":"Reserved","version":"26w45a"}"#;
        let (id, package) = convert(&make_jar(&[("fabric.mod.json", meta)])).unwrap();
        assert_eq!(id, "jar_con");
        let parsed = horizon_mod_package::Package::read_stream(std::io::Cursor::new(&package))
            .unwrap()
            .manifest;
        assert_eq!(parsed.id, "jar_con");
        assert_eq!(parsed.name, "Reserved (Fabric JAR)");
        assert_eq!(parsed.version, "0.0.0+26w45a");
        assert!(parsed.namespaces.is_empty());
        assert_eq!(
            package_names(&package),
            [
                "assets/jar_con/nclr/fabric_mod_protocol.json",
                "assets/jar_con/nclr/fabric_source.json",
                "horizon-mod.toml"
            ]
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "set NCLR_TEST_RUNTIME_JAR to inspect a real Fabric JAR"]
    fn generic_fabric_export_persists_runtime_classes() {
        let path = std::env::var_os("NCLR_TEST_RUNTIME_JAR").unwrap();
        let jar = std::fs::read(path).unwrap();
        let (id, package) = convert(&jar).unwrap();
        let names = package_names(&package);
        assert!(
            names.iter().any(|name| {
                name == &format!("assets/{id}/nclr/fabric_runtime/entrypoints.json")
            })
        );
        assert!(names.iter().any(|name| {
            name.starts_with(&format!("assets/{id}/nclr/fabric_runtime/classes/"))
                && name.ends_with(".class")
        }));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn generic_resource_only_jar_uses_its_primary_namespace() {
        let png = b"\x89PNG\r\n\x1a\n";
        let jar = make_jar(&[
            ("assets/fallback-mod/textures/item/a.png", png),
            ("assets/fallback-mod/textures/item/b.png", png),
            ("assets/other/textures/item/c.png", png),
        ]);
        let (id, package) = convert(&jar).unwrap();
        assert_eq!(id, "fallback_mod");
        let parsed = horizon_mod_package::Package::read_stream(std::io::Cursor::new(&package))
            .unwrap()
            .manifest;
        assert_eq!(parsed.name, "fallback_mod (Fabric JAR)");
        assert_eq!(parsed.namespaces, ["fallback-mod", "other"]);
        assert!(
            package_names(&package).contains(&"assets/fallback-mod/textures/item/a.png".into())
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn custom_model_overlays_leave_the_archive_intact() {
        use horizon_assets::resource_source::Resource;
        use std::io::Read;
        let definition = br#"{"model":{"type":"example:carrier","base":"example:block/blue","tintSources":[]},"hand_animation_on_swap":false}"#;
        let block = br#"{"fabric:type":"example:carrier","outerTexture":"example:block/cloth"}"#;
        let jar = make_jar(&[
            ("fabric.mod.json", br#"{"id":"example"}"#),
            ("assets/example/items/blue.json", definition),
            ("assets/example/models/block/blue.json", block),
            (
                "assets/example/textures/block/cloth.png",
                b"\x89PNG\r\n\x1a\n",
            ),
        ]);
        let (_, package) = convert(&jar).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut files = std::collections::BTreeMap::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            files.insert(f.name().unwrap().into_owned(), Resource::bytes(data));
        }
        let item = "assets/example/items/blue.json";
        let model = "assets/example/models/block/blue.json";
        assert_eq!(files[item].read().unwrap(), definition);
        assert_eq!(files[model].read().unwrap(), block);
        let mut plain = files.clone();
        resolve_models(&mut plain);
        let json = |file: &Resource| {
            serde_json::from_slice::<serde_json::Value>(&file.read().unwrap()).unwrap()
        };
        assert_eq!(json(&plain[item])["model"]["type"], "minecraft:model");
        assert_eq!(json(&plain[item])["model"]["model"], "example:block/blue");
        assert_eq!(json(&plain[item])["hand_animation_on_swap"], false);
        assert_eq!(json(&plain[model])["parent"], "block/cube_all");
        assert_eq!(
            json(&plain[model])["textures"]["all"],
            "example:block/cloth"
        );
        let mut missing = files.clone();
        missing.remove("assets/example/textures/block/cloth.png");
        resolve_models(&mut missing);
        assert_eq!(missing[model].read().unwrap(), block);
        let template = "assets/example/models/block/carrier_base.json";
        files.insert(template.into(),Resource::bytes(br##"{"textures":{"skin":"minecraft:block/dirt","particle":"minecraft:block/dirt"},"elements":[{"from":[0,1,2],"to":[11,12,13],"faces":{"north":{"texture":"#skin"}}}]}"##.to_vec()));
        let mut derived = files.clone();
        resolve_models(&mut derived);
        assert_eq!(
            json(&derived[model])["parent"],
            "example:block/carrier_base"
        );
        for key in ["skin", "particle"] {
            assert_eq!(
                json(&derived[model])["textures"][key],
                "example:block/cloth"
            );
        }
        assert_eq!(files[template], derived[template]);
        for loader in [
            "minecraft:carrier",
            "foreign:carrier",
            "example:../escape",
            "broken",
        ] {
            let mut bad = files.clone();
            for file in [item, model] {
                let data = String::from_utf8(bad[file].read().unwrap())
                    .unwrap()
                    .replace("example:carrier", loader);
                bad.insert(file.into(), Resource::bytes(data.into_bytes()));
            }
            let original = bad.clone();
            resolve_models(&mut bad);
            assert_eq!(bad, original);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn mixin_config_loads_refmap_resource() {
        let jar = make_jar(&[
            (
                "demo.mixins.json",
                br#"{"package":"test","mixins":["RemapMixin"],"refmap":"demo-refmap.json"}"#,
            ),
            (
                "demo-refmap.json",
                br#"{"mappings":{"test/RemapMixin":{"run":"renamedRun"}}}"#,
            ),
        ]);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(jar)).unwrap();
        let manifest = serde_json::json!({"mixins": ["demo.mixins.json"]});
        let configs = read_mixin_configs(std::slice::from_mut(&mut archive), &manifest);
        assert_eq!(configs.len(), 1);
        let map = configs[0].reference_map.as_ref().unwrap();
        assert_eq!(map.remap("test/RemapMixin", "run"), "renamedRun");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn mixin_config_loads_refmap_from_nested_archive() {
        let nested = make_jar(&[
            (
                "demo.mixins.json",
                br#"{"package":"test","mixins":["RemapMixin"],"refmap":"demo-refmap.json"}"#,
            ),
            (
                "demo-refmap.json",
                br#"{"mappings":{"test/RemapMixin":{"run":"renamedRun"}}}"#,
            ),
        ]);
        let outer = make_jar(&[("META-INF/jars/inner.jar", nested.as_slice())]);
        let mut archives = vec![
            zip::ZipArchive::new(std::io::Cursor::new(outer)).unwrap(),
            zip::ZipArchive::new(std::io::Cursor::new(nested)).unwrap(),
        ];
        let manifest = serde_json::json!({"mixins": ["demo.mixins.json"]});
        let configs = read_mixin_configs(&mut archives, &manifest);
        assert_eq!(configs.len(), 1);
        let map = configs[0].reference_map.as_ref().unwrap();
        assert_eq!(map.remap("test/RemapMixin", "run"), "renamedRun");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn generic_jar_applies_supported_mixin_subset() {
        use hzr_java_runtime::mixin::{Annotation, AnnotationValue, ClassFile, Code};
        use std::io::Read;

        fn code(bytes: &[u8], max_stack: u16, max_locals: u16) -> Code {
            Code {
                max_stack,
                max_locals,
                code: bytes.to_vec(),
                handlers: Vec::new(),
                attributes: Vec::new(),
            }
        }
        fn u2(value: u16) -> [u8; 2] {
            value.to_be_bytes()
        }

        let mut target = ClassFile::new("test/Target", "java/lang/Object", 0x0021).unwrap();
        target.add_field(0x0002, "value", "I");
        let object_init = target
            .methodref("java/lang/Object", "<init>", "()V", false)
            .unwrap();
        target.add_method(
            0x0001,
            "<init>",
            "()V",
            Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
        );
        let value_field = target.fieldref("test/Target", "value", "I").unwrap();
        target.add_method(
            0x0001,
            "get",
            "()I",
            Some(code(&[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac], 1, 1)),
        );
        target.add_method(0x0001, "ping", "()V", Some(code(&[0xb1], 0, 1)));

        let mut mixin = ClassFile::new("test/TargetMixin", "java/lang/Object", 0x0421).unwrap();
        mixin
            .annotate_class(
                Annotation::new("org/spongepowered/asm/mixin/Mixin").value(
                    "value",
                    AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/Target;".into())]),
                ),
            )
            .unwrap();
        mixin.add_field(0x0002, "value", "I");
        mixin
            .annotate_field(
                "value",
                "I",
                Annotation::new("org/spongepowered/asm/mixin/Shadow"),
            )
            .unwrap();
        mixin.add_method(0x0401, "getValue", "()I", None);
        mixin
            .annotate_method(
                "getValue",
                "()I",
                Annotation::new("org/spongepowered/asm/mixin/gen/Accessor")
                    .value("value", AnnotationValue::String("value".into())),
            )
            .unwrap();
        let mixin_value = mixin.fieldref("test/TargetMixin", "value", "I").unwrap();
        let on_ping_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V";
        mixin.add_method(
            0x0002,
            "onPing",
            on_ping_desc,
            Some(code(&[0x2a, 0x04, 0xb5, u2(mixin_value)[0], u2(mixin_value)[1], 0xb1], 2, 2)),
        );
        mixin
            .annotate_method(
                "onPing",
                on_ping_desc,
                Annotation::new("org/spongepowered/asm/mixin/injection/Inject")
                    .value("method", AnnotationValue::String("ping".into()))
                    .value(
                        "at",
                        AnnotationValue::Annotation(
                            Annotation::new("org/spongepowered/asm/mixin/injection/At")
                                .value("value", AnnotationValue::String("HEAD".into())),
                        ),
                    ),
            )
            .unwrap();

        let jar = make_jar(&[
            (
                "fabric.mod.json",
                br#"{"id":"demo","version":"1","entrypoints":{"client":["test.Target"]},"mixins":["demo.mixins.json"]}"#,
            ),
            (
                "demo.mixins.json",
                br#"{"package":"test","mixins":["TargetMixin"]}"#,
            ),
            ("test/Target.class", &target.to_bytes().unwrap()),
            ("test/TargetMixin.class", &mixin.to_bytes().unwrap()),
        ]);
        let (id, package) =
            convert_generic(&jar, horizon_mod_package::mod_list::JavaProfile::V26_3).unwrap();
        assert_eq!(id, "demo");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut index = String::new();
        archive
            .by_name(&format!("assets/{id}/nclr/fabric_runtime/classes.json"))
            .unwrap()
            .read_to_string(&mut index)
            .unwrap();
        let index: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&index).unwrap();
        let resource = index.get("test.Target").unwrap();
        let mut bytes = Vec::new();
        archive
            .by_name(&format!("assets/{id}/nclr/fabric_runtime/classes/{resource}"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let transformed = ClassFile::parse(&bytes).unwrap();
        assert!(transformed.methods.iter().any(|m| m.name == "getValue"));
        assert!(
            transformed
                .methods
                .iter()
                .any(|m| m.name == "nclr$mixin$TargetMixin$onPing")
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn generic_jar_applies_mixin_to_vanilla_target_from_client_jar() {
        use hzr_java_runtime::mixin::{Annotation, AnnotationValue, ClassFile, Code};
        use std::io::Read;

        fn code(bytes: &[u8], max_stack: u16, max_locals: u16) -> Code {
            Code {
                max_stack,
                max_locals,
                code: bytes.to_vec(),
                handlers: Vec::new(),
                attributes: Vec::new(),
            }
        }
        fn u2(value: u16) -> [u8; 2] {
            value.to_be_bytes()
        }

        let mut target = ClassFile::new("test/VanillaTarget", "java/lang/Object", 0x0021).unwrap();
        target.add_field(0x0002, "value", "I");
        let object_init = target
            .methodref("java/lang/Object", "<init>", "()V", false)
            .unwrap();
        target.add_method(
            0x0001,
            "<init>",
            "()V",
            Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
        );
        target.add_method(0x0001, "get", "()I", Some(code(&[0x03, 0xac], 1, 1)));
        target.add_method(0x0001, "ping", "()V", Some(code(&[0xb1], 0, 1)));
        let target_bytes = target.to_bytes().unwrap();

        let mut entry = ClassFile::new("test/Entry", "java/lang/Object", 0x0021).unwrap();
        let entry_init = entry
            .methodref("java/lang/Object", "<init>", "()V", false)
            .unwrap();
        entry.add_method(
            0x0001,
            "<init>",
            "()V",
            Some(code(&[0x2a, 0xb7, u2(entry_init)[0], u2(entry_init)[1], 0xb1], 1, 1)),
        );
        entry.add_method(0x0001, "onInitializeClient", "()V", Some(code(&[0xb1], 0, 1)));

        let mut mixin = ClassFile::new("test/VanillaMixin", "java/lang/Object", 0x0421).unwrap();
        mixin
            .annotate_class(
                Annotation::new("org/spongepowered/asm/mixin/Mixin").value(
                    "value",
                    AnnotationValue::Array(vec![AnnotationValue::Class(
                        "Ltest/VanillaTarget;".into(),
                    )]),
                ),
            )
            .unwrap();
        mixin.add_field(0x0002, "value", "I");
        mixin
            .annotate_field(
                "value",
                "I",
                Annotation::new("org/spongepowered/asm/mixin/Shadow"),
            )
            .unwrap();
        mixin.add_method(0x0401, "getValue", "()I", None);
        mixin
            .annotate_method(
                "getValue",
                "()I",
                Annotation::new("org/spongepowered/asm/mixin/gen/Accessor")
                    .value("value", AnnotationValue::String("value".into())),
            )
            .unwrap();
        let mixin_value = mixin.fieldref("test/VanillaMixin", "value", "I").unwrap();
        let on_ping_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V";
        mixin.add_method(
            0x0002,
            "onPing",
            on_ping_desc,
            Some(code(&[0x2a, 0x04, 0xb5, u2(mixin_value)[0], u2(mixin_value)[1], 0xb1], 2, 2)),
        );
        mixin
            .annotate_method(
                "onPing",
                on_ping_desc,
                Annotation::new("org/spongepowered/asm/mixin/injection/Inject")
                    .value("method", AnnotationValue::String("ping".into()))
                    .value(
                        "at",
                        AnnotationValue::Annotation(
                            Annotation::new("org/spongepowered/asm/mixin/injection/At")
                                .value("value", AnnotationValue::String("HEAD".into())),
                        ),
                    ),
            )
            .unwrap();

        let jar = make_jar(&[
            (
                "fabric.mod.json",
                br#"{"id":"vanilla-demo","version":"1","entrypoints":{"client":["test.Entry"]},"mixins":["vanilla.mixins.json"]}"#,
            ),
            (
                "vanilla.mixins.json",
                br#"{"package":"test","mixins":["VanillaMixin"]}"#,
            ),
            ("test/Entry.class", &entry.to_bytes().unwrap()),
            ("test/VanillaMixin.class", &mixin.to_bytes().unwrap()),
        ]);
        let mut vanilla = std::collections::BTreeMap::new();
        vanilla.insert("test/VanillaTarget".to_owned(), target_bytes.clone());
        let (id, package) = convert_with_vanilla(&jar, Some(&vanilla)).unwrap();
        assert_eq!(id, "vanilla_demo");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
        let mut index = String::new();
        archive
            .by_name(&format!("assets/{id}/nclr/fabric_runtime/classes.json"))
            .unwrap()
            .read_to_string(&mut index)
            .unwrap();
        let index: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&index).unwrap();
        let resource = index.get("test.VanillaTarget").unwrap();
        let mut bytes = Vec::new();
        archive
            .by_name(&format!("assets/{id}/nclr/fabric_runtime/classes/{resource}"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let transformed = ClassFile::parse(&bytes).unwrap();
        assert!(transformed.methods.iter().any(|m| m.name == "getValue"));
        assert!(
            transformed
                .methods
                .iter()
                .any(|m| m.name == "nclr$mixin$VanillaMixin$onPing")
        );
        let mut overlay = String::new();
        archive
            .by_name(&format!("assets/{id}/nclr/fabric_runtime/vanilla.json"))
            .unwrap()
            .read_to_string(&mut overlay)
            .unwrap();
        let overlay: std::collections::BTreeMap<String, Vec<(String, String)>> =
            serde_json::from_str(&overlay).unwrap();
        let methods = overlay.get("test/VanillaTarget").unwrap();
        assert!(methods.iter().any(|(name, _)| name == "getValue"));
        assert!(methods.iter().any(|(name, _)| name == "ping"));
        assert!(!methods.iter().any(|(name, _)| name == "get"));

        let directory = tempfile::tempdir().unwrap();
        let mod_path = directory.path().join("mod.jar");
        let client_path = directory.path().join("client.jar");
        std::fs::write(&mod_path, &jar).unwrap();
        std::fs::write(
            &client_path,
            make_jar(&[("test/VanillaTarget.class", &target_bytes)]),
        )
        .unwrap();
        let (file_id, file_package) =
            convert_file_with_client(&mod_path, Some(&client_path)).unwrap();
        assert_eq!(file_id, "vanilla_demo");
        assert!(!file_package.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn generic_jar_without_metadata_or_resources_is_rejected() {
        let jar = make_jar(&[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n")]);
        assert!(
            convert(&jar)
                .unwrap_err()
                .contains("Fabric metadata or usable assets/data")
        );
    }
}
