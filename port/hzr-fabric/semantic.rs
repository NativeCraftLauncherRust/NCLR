//! The report and the game use the same local proof. Model output is a
//! choice among local proofs. It can never specify a channel, slot,
//! packet, registry ordinal, class, arbitrary text, asset path or program.
use super::{mod_protocol, runtime};
use crate::mod_content::{self, ContentMod};
use horizon_mod_package::{
    Content, Package,
    mod_list::{self, JavaProfile, ModList},
};
use hzr_export_models::semantic::{Analysis, Menu, Scalar, Scan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

pub(super) const ORIGIN: &str = "/nclr/fabric_source.json";
const ABI: &str = "nclr-static-7/ui-ir-3/block-ir-1/content-ir-1";
const STORE: &str = "semantic";
const DECISIONS: &str = "choices.json";
const MAX_CHOICES: usize = 2048;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Progress,
    Heat,
    Energy,
    Time,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Progress => "进度",
            Self::Heat => "热量",
            Self::Energy => "能量",
            Self::Time => "时间",
        }
    }
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Percent,
    Ratio,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
enum Choice {
    Appearance {
        index: usize,
    },
    Motion {
        index: usize,
    },
    Behavior {
        index: usize,
    },
    Options {
        role: OptionRole,
    },
    Form {
        role: FieldRole,
        style: OptionStyle,
        secondary: i16,
    },
    List {
        primary: usize,
        secondary: i16,
        alphabetical: bool,
    },
    Meter {
        index: usize,
        role: Role,
        style: Style,
    },
    Background {
        index: usize,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldRole {
    #[default]
    Text,
    Name,
    Title,
    Description,
}
impl FieldRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Name => "名称",
            Self::Title => "标题",
            Self::Description => "描述",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionStyle {
    #[default]
    Cycle,
    Buttons,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionRole {
    #[default]
    Options,
    Visibility,
    Mode,
    Category,
    Color,
    Priority,
}
impl OptionRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Options => "选项",
            Self::Visibility => "可见范围",
            Self::Mode => "模式",
            Self::Category => "类别",
            Self::Color => "颜色",
            Self::Priority => "优先级",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FormStyle {
    pub role: FieldRole,
    pub style: OptionStyle,
    pub secondary: Option<usize>,
    pub option_role: OptionRole,
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub form_style: FormStyle,
    pub menu: Menu,
    pub columns: Option<(usize, Option<usize>, bool)>,
    pub meter: Option<(usize, Role, Style)>,
}

fn symbol(s: &str) -> String {
    s.rsplit('/')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$' || *c == '.')
        .take(64)
        .collect()
}

// Build the entire allowed output vocabulary here, before invoking either
// language model. A model only ever chooses an opaque local key or abstains.
fn numbered(choices: Vec<Choice>) -> BTreeMap<String, Choice> {
    choices
        .into_iter()
        .enumerate()
        .map(|(i, c)| (format!("C{i:02}"), c))
        .collect()
}

fn offered(evidence: &Value, choice: &Choice) -> bool {
    let Some(options) = evidence["choices"].as_object() else {
        return false;
    };
    let Ok(wanted) = serde_json::to_value(choice) else {
        return false;
    };
    options.len() <= 96
        && evidence.to_string().len() <= 8192
        && options.values().any(|v| *v == wanted)
}

impl Plan {
    fn new(menu: Menu) -> Self {
        Self {
            menu,
            form_style: Default::default(),
            columns: None,
            meter: None,
        }
    }
    // No dynamic packet contents, names of servers, file paths or raw bytes
    // are needed to distinguish alternative presentations.
    fn alternatives(&self) -> Vec<(&'static str, &'static str, Value)> {
        let m = &self.menu;
        let mut out = Vec::new();
        if let Some(form) = &m.form {
            let details: Vec<_> = form
                .fields
                .iter()
                .enumerate()
                .filter(|(i, f)| {
                    *i != form.text && matches!(f.format, Scalar::Identifier | Scalar::Position)
                })
                .take(6)
                .map(|(i, f)| json!({"index":i,"getter":symbol(&f.getter),"type":f.format}))
                .collect();
            let mut choices = Vec::new();
            for role in [
                FieldRole::Text,
                FieldRole::Name,
                FieldRole::Title,
                FieldRole::Description,
            ] {
                for style in [OptionStyle::Cycle, OptionStyle::Buttons] {
                    if style == OptionStyle::Buttons && form.option.is_none() {
                        continue;
                    }
                    for secondary in std::iter::once(-1)
                        .chain(details.iter().map(|v| v["index"].as_i64().unwrap() as i16))
                    {
                        choices.push(Choice::Form {
                            role,
                            style,
                            secondary,
                        });
                    }
                }
            }
            if let Some(i) = form.option {
                let options = [
                    OptionRole::Options,
                    OptionRole::Visibility,
                    OptionRole::Mode,
                    OptionRole::Category,
                    OptionRole::Color,
                    OptionRole::Priority,
                ];
                out.push(("options","枚举控件含义",json!({
                    "kind":"options","screen":symbol(&m.class),
                    "getter":symbol(&form.fields[i].getter),
                    "symbols":form.variants.iter().take(12).map(|s|symbol(s)).collect::<Vec<_>>(),
                    "choices":numbered(options.into_iter().map(|role|Choice::Options{role}).collect()),
                    "rule":"Choose the option group label from static enum symbols. Use options if ambiguous. No values or permissions can be changed."
                })));
            }
            out.push(("form","输入框含义、辅助信息和选项布局",json!({
                "kind":"form","screen":symbol(&m.class),"inputGetter":symbol(&form.fields[form.text].getter),
                "optionGetter":form.option.map(|i|symbol(&form.fields[i].getter)),
                "enumSize":form.variants.len(), "callback":symbol(&form.callback),
                "context":details,"choices":numbered(choices),
                "rule":"Infer the editable label from its getter. Choose one useful read-only context index or -1. Prefer buttons for short alternatives, cycle for long enumerations. Never change the value."
            })));
        }
        if let Some(list) = &m.list {
            let mut labels = Vec::new();
            let mut details = Vec::new();
            for (i, f) in list.fields.iter().enumerate() {
                let getter = symbol(&f.getter).chars().take(32).collect::<String>();
                let field = json!({"index":i,"getter":getter,"type":f.format});
                if matches!(f.format, Scalar::String(_) | Scalar::Text) {
                    labels.push(field.clone());
                }
                if matches!(
                    f.format,
                    Scalar::Identifier | Scalar::Position | Scalar::Text | Scalar::String(_)
                ) {
                    details.push(field);
                }
            }
            if !labels.is_empty() {
                // Keep both sort orders for every primary before allocating
                // remaining prompt space to optional secondary columns.
                let mut choices = Vec::new();
                'details: for secondary in std::iter::once(-1)
                    .chain(details.iter().map(|d| d["index"].as_i64().unwrap() as i16))
                {
                    for label in &labels {
                        let primary = label["index"].as_u64().unwrap() as usize;
                        if choices.len() >= 96 {
                            break 'details;
                        }
                        if secondary as usize == primary {
                            continue;
                        }
                        for alphabetical in [false, true] {
                            choices.push(Choice::List {
                                primary,
                                secondary,
                                alphabetical,
                            });
                        }
                    }
                }
                let mut evidence = json!({
                    "kind":"list","primaryCandidates":labels,"secondaryCandidates":details,
                    "rule":"Pick a display name and a distinct useful detail, or -1 for no detail. Use alphabetical only for an unordered name directory."
                });
                let mut room = 8192usize.saturating_sub(evidence.to_string().len() + 16);
                let mut kept = Vec::new();
                for pair in choices.chunks_exact(2) {
                    let size = pair
                        .iter()
                        .map(|choice| json!(choice).to_string().len() + 7)
                        .sum();
                    let Some(left) = room.checked_sub(size) else {
                        break;
                    };
                    kept.extend_from_slice(pair);
                    room = left;
                }
                evidence["choices"] = json!(numbered(kept));
                out.push(("list", "列表标题、副标题和排序", evidence));
            }
        }
        if !m.meters.is_empty() {
            let meters: Vec<_> = m.meters.iter().enumerate().map(|(i, v)| json!({
                "index":i,"method":symbol(&v.method),"range":v.scale,"sprite":v.sprite.is_some()
            })).collect();
            let mut choices = Vec::new();
            for index in 0..meters.len() {
                for role in [Role::Progress, Role::Heat, Role::Energy, Role::Time] {
                    for style in [Style::Percent, Style::Ratio] {
                        choices.push(Choice::Meter { index, role, style });
                    }
                }
            }
            out.push(("meter", "进度含义和数值显示", json!({
                "kind":"meter","candidates":meters,
                "choices":numbered(choices),
                "rule":"Identify the most useful continuous progress indicator. Use progress if the physical unit is ambiguous."
            })));
        }
        if m.panel.texture.is_none() && !m.textures.is_empty() {
            let textures: Vec<_> = m
                .textures
                .iter()
                .enumerate()
                .map(|(i, t)| json!({"index":i,"file":symbol(t)}))
                .collect();
            let choices = (0..textures.len())
                .map(|index| Choice::Background { index })
                .collect();
            out.push(("background", "从界面资源中选择背景", json!({
                "kind":"background","screen":symbol(&m.class),"size":m.panel.size,"candidates":textures,
                "choices":numbered(choices),
                "rule":"Choose the main GUI backdrop, excluding icons, sprites and overlays. Abstain when uncertain."
            })));
        }
        out
    }
    fn accept(&mut self, kind: &str, choice: &Choice) -> bool {
        match *choice {
            Choice::Options { role }
                if kind == "options"
                    && self.menu.form.as_ref().is_some_and(|f| f.option.is_some()) =>
            {
                self.form_style.option_role = role;
            }
            Choice::Form {
                role,
                style,
                secondary,
            } if kind == "form" => {
                let Some(form) = &self.menu.form else {
                    return false;
                };
                if style == OptionStyle::Buttons && form.option.is_none() {
                    return false;
                }
                let context =
                    if secondary == -1 {
                        None
                    } else {
                        let i = secondary as usize;
                        if !form.fields.get(i).is_some_and(|f| {
                            matches!(f.format, Scalar::Identifier | Scalar::Position)
                        }) {
                            return false;
                        }
                        Some(i)
                    };
                self.form_style = FormStyle {
                    role,
                    style,
                    secondary: context,
                    ..self.form_style
                };
            }
            Choice::List {
                primary,
                secondary,
                alphabetical,
            } if kind == "list" => {
                let Some(list) = &self.menu.list else {
                    return false;
                };
                if !list
                    .fields
                    .get(primary)
                    .is_some_and(|f| matches!(f.format, Scalar::Text | Scalar::String(_)))
                {
                    return false;
                }
                let detail = if secondary == -1 {
                    None
                } else {
                    let i = secondary as usize;
                    if i == primary
                        || !list.fields.get(i).is_some_and(|f| {
                            matches!(
                                f.format,
                                Scalar::Identifier
                                    | Scalar::Position
                                    | Scalar::Text
                                    | Scalar::String(_)
                            )
                        })
                    {
                        return false;
                    }
                    Some(i)
                };
                self.columns = Some((primary, detail, alphabetical));
            }
            Choice::Meter { index, role, style }
                if kind == "meter" && index < self.menu.meters.len() =>
            {
                self.meter = Some((index, role, style));
            }
            Choice::Background { index }
                if kind == "background" && self.menu.panel.texture.is_none() =>
            {
                let Some(texture) = self.menu.textures.get(index) else {
                    return false;
                };
                self.menu.panel.texture = Some(texture.clone());
            }
            _ => return false,
        }
        true
    }
}

fn read_limited(path: &Path, max: u64) -> Option<Vec<u8>> {
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

pub(super) fn digest(path: &Path) -> Result<String, String> {
    const LIMIT: u64 = 256 * 1024 * 1024;
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("无效的模组包".into());
    }
    let mut hash = Sha256::new();
    let mut file = fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(LIMIT + 1);
    if std::io::copy(&mut file, &mut hash).map_err(|e| e.to_string())? != meta.len() {
        return Err("模组包在分析时发生变化".into());
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Deserialize, Default)]
struct Origin {
    sha256: String,
    class_files: usize,
    retained: usize,
}
pub(super) fn source_hash(m: &ContentMod) -> String {
    origin(m).sha256
}
pub(super) fn incomplete_import(m: &ContentMod) -> bool {
    let o = origin(m);
    o.class_files > o.retained
}
fn origin(m: &ContentMod) -> Origin {
    let name = format!("assets/{}{ORIGIN}", m.id);
    m.content
        .file(&name)
        .ok()
        .filter(|bytes| bytes.len() <= 512)
        .and_then(|data| serde_json::from_slice::<Origin>(&data).ok())
        .filter(|o| o.sha256.len() == 64 && o.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_default()
}
fn identity(
    mods: &[ContentMod],
    profile: JavaProfile,
) -> Result<(String, BTreeMap<String, String>), String> {
    let mut items = BTreeMap::new();
    for m in mods.iter().filter(|m| m.content.jar_profile) {
        let id = format!("{}:{}", origin(m).sha256, digest(m.content.source())?);
        if items.insert(m.id.clone(), id).is_some() {
            return Err("重复模组 ID".into());
        }
    }
    let bytes = serde_json::to_vec(&(ABI, profile.version(), &items)).map_err(|e| e.to_string())?;
    Ok((format!("{:x}", Sha256::digest(bytes)), items))
}

// Only process-local immutable proofs may be reused. Never deserialize a
// plan from Files or the model. Per-generation decisions are revalidated.
type Cache = BTreeMap<(String, String), Arc<Analysis>>;
fn analyze(m: &ContentMod, namespace: &str, fingerprint: &str) -> Result<Arc<Analysis>, String> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = (fingerprint.to_owned(), namespace.to_owned());
    if !fingerprint.is_empty()
        && let Ok(cache) = cache.lock()
        && let Some(found) = cache.get(&key)
    {
        return Ok(found.clone());
    }
    let mut scan = Scan::default();
    let mut budget = 16 * 1024 * 1024;
    runtime::visit_analysis(m, namespace, &mut budget, None, |_, bytes| {
        scan.scan(bytes);
        Ok(())
    })?;
    let mut result = scan.finish(namespace);
    // Keep only presentations whose resources are actually in this import.
    for menu in result.menus.values_mut() {
        menu.textures.retain(|id| {
            id.split_once(':').is_some_and(|(ns, path)| {
                ns == namespace
                    && path.starts_with("textures/gui/")
                    && path.ends_with(".png")
                    && super::registry::valid_part(path, true)
                    && m.content
                        .files
                        .binary_search(&format!("assets/{ns}/{path}"))
                        .is_ok()
            })
        });
        if !menu
            .panel
            .texture
            .as_ref()
            .is_some_and(|t| menu.textures.contains(t))
        {
            menu.panel.texture = None;
        }
    }
    let result = Arc::new(result);
    if !fingerprint.is_empty()
        && let Ok(mut cache) = cache.lock()
    {
        if cache.len() >= 128 {
            cache.clear()
        }
        cache.insert(key, result.clone());
    }
    Ok(result)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    generation: String,
    entries: BTreeMap<String, Choice>,
}
fn storage(folder: &Path) -> Result<std::path::PathBuf, String> {
    let dir = folder.join(STORE);
    if folder.symlink_metadata().is_ok_and(|m| !m.is_dir())
        || dir.symlink_metadata().is_ok_and(|m| !m.is_dir())
    {
        return Err("转换目录不可用".into());
    }
    Ok(dir)
}
impl Store {
    fn read(folder: &Path, generation: &str) -> Self {
        let found = storage(folder)
            .ok()
            .and_then(|dir| read_limited(&dir.join(DECISIONS), 1024 * 1024))
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok());
        found
            .filter(|s| s.generation == generation && s.entries.len() <= MAX_CHOICES)
            .unwrap_or_else(|| Self {
                generation: generation.to_owned(),
                entries: Default::default(),
            })
    }
    fn write(&self, folder: &Path) -> Result<(), String> {
        if self.entries.len() > MAX_CHOICES {
            return Err("已达到辅助转换数量限制".into());
        }
        let dir = storage(folder)?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!(
            ".choices-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
        let write = || -> Result<(), String> {
            serde_json::to_writer(&file, self).map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
            fs::rename(&tmp, dir.join(DECISIONS)).map_err(|e| e.to_string())
        };
        let result = write();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

fn feature_id(id: &str, kind: &str) -> String {
    format!("{id}#{kind}")
}

// Choices store only a local candidate index. The key includes a digest of
// the actual state tuples and both analyses, checked again during generation.
pub(super) fn behavior_choices(mods: &[ContentMod], profile: JavaProfile) -> BTreeSet<String> {
    let Some(folder) = mods
        .iter()
        .find(|m| m.content.jar_assets_only)
        .and_then(|m| m.content.source().parent())
    else {
        return BTreeSet::new();
    };
    if !folder.join(STORE).join(DECISIONS).is_file() {
        return BTreeSet::new();
    }
    let Ok((generation, _)) = identity(mods, profile) else {
        return BTreeSet::new();
    };
    Store::read(folder, &generation)
        .entries
        .into_iter()
        .filter_map(|(key, v)| {
            (key.ends_with("#behavior") && matches!(v, Choice::Behavior { index: 0 }))
                .then_some(key)
        })
        .collect()
}

fn originals(folder: &Path) -> Vec<PathBuf> {
    let dir = folder.join("originals");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let Ok(list) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut files = list
        .take(2048)
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("jar"))
                && p.symlink_metadata().is_ok_and(|m| m.is_file())
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

pub(super) fn visual_choices(mods: &[ContentMod], profile: JavaProfile) -> BTreeMap<String, usize> {
    let Some(folder) = mods
        .iter()
        .find(|m| m.content.jar_assets_only)
        .and_then(|m| m.content.source().parent())
        .filter(|folder| folder.join(STORE).join(DECISIONS).is_file())
    else {
        return BTreeMap::new();
    };
    let Ok((generation, _)) = identity(mods, profile) else {
        return BTreeMap::new();
    };
    Store::read(folder, &generation)
        .entries
        .into_iter()
        .filter_map(|(key, choice)| match choice {
            Choice::Appearance { index } if key.ends_with("#appearance") => Some((key, index)),
            Choice::Motion { index } if key.ends_with("#motion") => Some((key, index)),
            _ => None,
        })
        .collect()
}

pub(crate) fn behavior_stamp(mods: &[ContentMod]) -> String {
    let mut hash = Sha256::new();
    hash.update(ABI);
    hash.update(b"shared-property-domains-v1");
    if let Some(profile) = mod_list::java_native_profile() {
        hash.update(profile.version());
        for (key, index) in visual_choices(mods, profile) {
            hash.update(key);
            hash.update((index as u64).to_le_bytes());
        }
        for key in behavior_choices(mods, profile) {
            hash.update(key);
            hash.update([0]);
        }
    }
    let folders = mods
        .iter()
        .filter(|m| m.content.jar_assets_only)
        .filter_map(|m| m.content.source().parent())
        .collect::<BTreeSet<_>>();
    for folder in folders {
        for path in originals(folder) {
            if let Ok(meta) = path.symlink_metadata() {
                hash.update(format!(
                    "{path:?} {} {:?}",
                    meta.len(),
                    meta.modified().ok()
                ));
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    hash.update(format!(
                        "{} {} {}",
                        meta.ino(),
                        meta.ctime(),
                        meta.ctime_nsec()
                    ));
                }
            }
        }
    }
    format!("{:x}", hash.finalize())
}

pub(super) fn plans(mods: &[ContentMod]) -> BTreeMap<String, Plan> {
    let jars = || mods.iter().filter(|m| m.content.jar_assets_only);
    let Some(folder) = jars().next().and_then(|m| m.content.source().parent()) else {
        return BTreeMap::new();
    };
    let profile = mod_list::java_native_profile()
        .or_else(|| JavaProfile::from_version(folder.file_name()?.to_str()?));
    let (generation, hashes) = profile
        .and_then(|p| identity(mods, p).ok())
        .unwrap_or_default();
    let store = if generation.is_empty() {
        Store::default()
    } else {
        Store::read(folder, &generation)
    };
    let mut candidates = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for m in jars() {
        let Some(root) = mod_protocol::read_import(m).into_iter().next() else {
            continue;
        };
        let found = match analyze(m, &root.id, hashes.get(&m.id).map_or("", String::as_str)) {
            Ok(found) => found,
            Err(e) => {
                log::warn!("Fabric {}: local UI analysis unavailable: {e}", root.id);
                continue;
            }
        };
        // Include only resolved registry names. Never record form values or packet contents.
        for (id, reason) in found
            .unresolved
            .iter()
            .filter(|(k, _)| k.contains(':'))
            .take(16)
        {
            log::info!("Fabric: no translated layout for {id}: {reason}");
        }
        for (id, menu) in &found.menus {
            if candidates.len() >= MAX_CHOICES || conflicts.contains(id) {
                continue;
            }
            let mut plan = Plan::new(menu.clone());
            if let Some(form) = &menu.form {
                log::info!(
                    "Fabric: reconstructed editor {id}, limit={}, enum={}",
                    form.limit,
                    form.option.is_some()
                );
            }
            for (kind, _, evidence) in plan.alternatives() {
                if let Some(c) = store.entries.get(&feature_id(id, kind)) {
                    if offered(&evidence, c) {
                        plan.accept(kind, c);
                    }
                }
            }
            if candidates.insert(id.clone(), plan).is_some() {
                conflicts.insert(id.clone());
                candidates.remove(id);
            }
        }
    }
    log::info!(
        "Fabric: {} locally reconstructed menus, {} conflicts",
        candidates.len(),
        conflicts.len()
    );
    candidates
}

#[derive(Serialize)]
struct Feature {
    id: String,
    name: String,
    status: &'static str,
    evidence: String,
    affects_join: bool,
    input: Option<String>,
    applied: Option<Choice>,
}
impl Feature {
    fn new(
        id: &str,
        name: impl Into<String>,
        status: &'static str,
        evidence: impl Into<String>,
        affects_join: bool,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            status,
            evidence: evidence.into(),
            affects_join,
            input: None,
            applied: None,
        }
    }
}
#[derive(Serialize)]
struct Row {
    id: String,
    version: String,
    sha256: String,
    features: Vec<Feature>,
}
impl Row {
    fn refused(id: String, message: String) -> Self {
        Self {
            id,
            version: String::new(),
            sha256: String::new(),
            features: vec![Feature::new("package", "模组包", "CONFLICT", message, true)],
        }
    }
}

#[cfg(test)]
pub(super) fn load_fixture(folder: &Path, profile: JavaProfile) -> Vec<ContentMod> {
    let (mods, refused) = enabled(folder, profile).unwrap();
    assert!(refused.is_empty());
    mods
}

fn enabled(folder: &Path, profile: JavaProfile) -> Result<(Vec<ContentMod>, Vec<Row>), String> {
    let switches = folder.join(mod_list::FILE);
    let selection = if switches.exists() {
        let data = read_limited(&switches, 4 * 1024 * 1024).ok_or("无法读取模组开关")?;
        ModList::parse(std::str::from_utf8(&data).map_err(|_| "模组开关损坏")?).enabled
    } else {
        BTreeSet::new()
    };
    let mut mods = Vec::new();
    let mut rows = Vec::new();
    if !folder.exists() {
        return Ok((mods, rows));
    }
    let mut paths = fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|s| s == "hmod"))
        .take(1025)
        .collect::<Vec<_>>();
    if paths.len() > 1024 {
        return Err("一次最多检查 1024 个模组包".into());
    }
    paths.sort();
    let mut seen = BTreeSet::new();
    for path in paths {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024 * 1024)
        {
            if selection.contains(stem) {
                rows.push(Row::refused(
                    stem.into(),
                    "无法读取文件或文件超过限制".into(),
                ));
            }
            continue;
        }
        let manifest = match Package::read(&path) {
            Ok(p) => p.manifest,
            Err(e) => {
                if selection.contains(stem) {
                    rows.push(Row::refused(stem.to_owned(), e));
                }
                continue;
            }
        };
        if !selection.contains(&manifest.id) || !mod_list::jar_profile(&manifest) {
            continue;
        }
        let id = manifest.id.clone();
        seen.insert(id.clone());
        if mod_list::jar_version(&manifest) != Some(profile) {
            rows.push(Row::refused(id, "模组包与所选游戏版本不符".into()));
            continue;
        }
        let result = Content::read(&path, &manifest).and_then(|content| {
            mod_content::accept_mod(
                &mut mods,
                ContentMod {
                    id: id.clone(),
                    content,
                    jars: vec![],
                },
                &BTreeSet::new(),
            )
            .map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            rows.push(Row::refused(id, e));
        }
    }
    for id in selection.difference(&seen) {
        if !rows.iter().any(|r| &r.id == id)
            && id.len() <= 64
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !folder.join(format!("{id}.hmod")).exists()
        {
            rows.push(Row::refused(id.clone(), "已启用但没有找到模组包".into()));
        }
    }
    super::adapt(&mut mods, profile);
    Ok((mods, rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "op", rename_all = "snake_case")]
enum Command {
    Inspect { resources: Option<PathBuf> },
    Check {
        generation: String,
    },
    Apply {
        generation: String,
        id: String,
        output: String,
    },
    Reset {
        generation: String,
        id: Option<String>,
    },
}

// Reopening and applying a batch must not parse every nested archive for
// every menu. This stamp is only a quick invalidation check for in-process
// proofs. The game independently re-hashes all packages before using choices.
#[derive(PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    changed: (u64, u64, i64, i64),
}

fn inventory(folder: &Path, resources: Option<&Path>) -> Result<Vec<Stamp>, String> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    let mut paths = originals(folder);
    if let Some(facts) = resources.map(|dir| dir.join("facts.json")).filter(|path| path.is_file()) {
        paths.push(facts);
    }
    let limit = paths.len() + 1025;
    for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.extension().is_some_and(|e| e == "hmod")
            && path.file_name().is_none_or(|s| s != mod_list::FILE)
        {
            continue;
        }
        if paths.len() >= limit {
            return Err("一次最多检查 1024 个模组包".into());
        }
        paths.push(path);
    }
    for path in paths {
        let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
        files.push(Stamp {
            path,
            size: meta.len(),
            modified: meta.modified().map_err(|e| e.to_string())?,
            #[cfg(unix)]
            changed: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
            },
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

struct Inspection {
    resources: Option<PathBuf>,
    files: Vec<Stamp>,
    generation: String,
    rows: Vec<Row>,
    menus: BTreeMap<String, Menu>,
}

fn behavior_features(
    features: &mut Vec<Feature>,
    m: &ContentMod,
    t: &super::behavior::Tables,
    remaining: &mut usize,
) {
    let mut counts = [0usize; 6];
    let (mut states, mut conditional, mut limited) = (0usize, 0usize, 0usize);
    let mut samples = vec![];
    let labels = ["轮廓", "碰撞", "遮挡", "交互形状", "发光", "支撑"];
    for b in &m.content.blocks {
        let Some(summary) = t.summaries.get(&b.id) else {
            continue;
        };
        states += summary.states;
        conditional += summary.dynamic;
        limited += usize::from(summary.limited);
        for (n, known) in counts.iter_mut().zip(summary.known) {
            *n += known;
        }
        if samples.len() < 4 && summary.known.iter().any(|n| *n != summary.states) {
            let missing = labels
                .iter()
                .zip(summary.known)
                .filter_map(|(label, n)| (n != summary.states).then_some(*label))
                .collect::<Vec<_>>();
            samples.push(format!("{}（{}）", b.id, missing.join("、")));
        }
        let Some(c) = &summary.candidate else {
            continue;
        };
        if *remaining == 0 {
            continue;
        }
        let improvements = labels
            .iter()
            .zip(c.gained)
            .filter_map(|(label, n)| (n > 0).then(|| format!("{label} {n}")))
            .collect::<Vec<_>>()
            .join("、");
        let mut f = Feature::new(
            &c.key,
            format!("{} · 方块行为", b.id),
            "AMBIGUOUS",
            format!(
                "静态首轮存在未知分支。额外枚举后，各路径返回值一致，可补充以下状态数。{improvements}。可跳过，保留首轮结果。"
            ),
            false,
        );
        let input=json!({
            "kind":"behavior","source":symbol(&c.source),"state_count":summary.states,
            "channels":["outline","collision","occlusion","interaction","emission","support"],
            "confirmed":summary.known,"additional_path_invariant":c.gained,
            "rule":"Only select the local path-invariant result for pure state queries. Both arms of up to two unknown guards were evaluated. No known result may change. Abstain for uncertain external dependencies.",
            "choices":numbered(vec![Choice::Behavior{index:0}])
        }).to_string();
        if input.len() <= 8192 {
            f.input = Some(input);
            features.push(f);
            *remaining -= 1;
        }
    }
    if states > 0 {
        let recovered = t.recovered.get(&m.id).copied().unwrap_or_default();
        let status = if counts == [states; 6] {
            "EXACT"
        } else {
            "MISSING"
        };
        let coverage = labels
            .iter()
            .zip(counts)
            .map(|(label, n)| format!("{label} {n}/{states}"))
            .collect::<Vec<_>>()
            .join("，");
        let mut proof = format!(
            "静态首轮按状态统计，{coverage}。邻格条件碰撞 {conditional} 项，分析受限 {limited} 个方块。从校验一致的原始 JAR 补读 {recovered} 个类。"
        );
        if !samples.is_empty() {
            proof.push_str(&format!(
                "未确认的遮挡保留相邻面，未知碰撞按整格处理，未知亮度不标注。示例有 {}。",
                samples.join("、")
            ));
        }
        features.push(Feature::new(
            "block_facts",
            "方块形状与光照",
            status,
            proof,
            false,
        ));
    }
    let items = m
        .content
        .blocks
        .iter()
        .filter(|b| b.item)
        .map(|b| &b.id)
        .chain(m.content.items.iter().map(|i| &i.id))
        .collect::<BTreeSet<_>>();
    let (mut count, mut emitting, mut unresolved, mut conflicts) = (0usize, 0usize, 0usize, 0usize);
    let mut samples = Vec::new();
    for id in items {
        if let Some(Some((value, _))) = t.lights.get(id) {
            count += 1;
            emitting += usize::from(*value > 0);
        } else if t.unresolved_items.contains(id) || t.conflicts.contains(id) {
            unresolved += usize::from(t.unresolved_items.contains(id));
            conflicts += usize::from(t.conflicts.contains(id));
            if samples.len() < 4 {
                samples.push(id.as_str());
            }
        }
    }
    let skipped = t.unsupported_lights.get(&m.id).copied().unwrap_or_default();
    let missing = skipped + unresolved + conflicts;
    if count + missing > 0 {
        let mut detail = format!(
            "已确认 {count} 个物品的亮度，其中 {emitting} 个会发光。{unresolved} 个方块物品的默认亮度未知，{conflicts} 个物品的声明冲突，跳过 {skipped} 份不支持的光源配置。手持和掉落照明遵循动态光源开关。"
        );
        if !samples.is_empty() {
            detail.push_str(&format!("未标注的物品包括 {}。", samples.join("、")));
        }
        features.push(Feature::new(
            "item_lights",
            "物品发光强度",
            if missing == 0 { "EXACT" } else { "MISSING" },
            detail,
            false,
        ));
    }
}

fn derived_features(features: &mut Vec<Feature>, m: &ContentMod) {
    let e = &m.content.fabric_evidence;
    let count = |k: &str| e[k].as_u64().unwrap_or(0);
    let foods = count("foods");
    let eggs = count("icons");
    if foods > 0 {
        features.push(Feature::new(
            "consumables",
            "食物与饮品",
            "EXACT",
            format!("已识别 {foods} 种可食用物品。饱食度、效果与返还物以服务器为准。"),
            false,
        ));
    }
    if eggs > 0 {
        features.push(Feature::new(
            "egg_icons",
            "刷怪蛋图标",
            "EXACT",
            format!("已按原配色生成 {eggs} 个旧版图标。"),
            false,
        ));
    }
    if let Some(map) = e["surfaces"].as_object().filter(|v| !v.is_empty()) {
        features.push(Feature::new(
            "surfaces",
            "台面物品交互",
            "EXACT",
            format!(
                "{}{}",
                if map.values().any(|v| v["main_hand_only"] == true) {
                    "空台面上可用副手放食材，已有食材时用主手工具加工。操作结果以服务器为准。"
                } else {
                    "主手点击由服务器处理，按同步槽位显示物品。"
                },
                map.keys().cloned().collect::<Vec<_>>().join("、")
            ),
            false,
        ));
    }
    let (full, shared, partial, placeholder) = (
        count("full"),
        count("shared"),
        count("partial"),
        count("placeholder"),
    );
    if full + shared + partial + placeholder > 0 {
        features.push(Feature::new("creatures","生物外观",if partial+placeholder>0{"PARTIAL"}else{"EXACT"},
            format!("提取模型 {full} 个，复用原版骨架 {shared} 个，部分几何 {partial} 个，替代外观 {placeholder} 个。动态变体与动作需进服验证。"),false));
    }
    if e["scan_complete"] == false {
        features.push(Feature::new(
            "content_scan",
            "物品和模型分析",
            "PARTIAL",
            "类索引不完整或超出分析预算，已保留可用资源。",
            false,
        ));
    }
    for (id, candidate) in e["offers"].as_object().into_iter().flatten() {
        let Some((name, kind)) = id.rsplit_once('#') else {
            continue;
        };
        let Some(options) = candidate["candidates"].as_array() else {
            continue;
        };
        let (label, rule, make): (&str, &str, fn(usize) -> Choice) = match kind {
            "appearance" => (
                "生物外观",
                "Select the default adult base skin and matching geometry, avoiding effects and alternate overlays. When only proxies exist use body size and species.",
                |index| Choice::Appearance { index },
            ),
            "motion" => (
                "生物动作",
                "Select movement fitting the species and listed parts. Use still if movement is unsuitable.",
                |index| Choice::Motion { index },
            ),
            _ => continue,
        };
        let mut input = candidate.clone();
        input["choices"] = json!(numbered((0..options.len()).map(make).collect()));
        input["rule"] = json!(rule);
        let data = input.to_string();
        if data.len() > 8192 {
            continue;
        }
        let mut f = Feature::new(
            id,
            format!("{name} · {label}"),
            "AMBIGUOUS",
            format!(
                "已使用本地默认方案。模型可从 {} 种方案中选择，跳过则保留默认值。",
                options.len()
            ),
            false,
        );
        f.input = Some(data);
        features.push(f);
    }
}

fn inspect(folder: &Path, profile: JavaProfile, files: Vec<Stamp>, resources: Option<PathBuf>) -> Result<Inspection, String> {
    let (mods, mut rows) = enabled(folder, profile)?;
    let (generation, hashes) = identity(&mods, profile)?;
    let excluded = mod_protocol::exclusions(
        mods.iter().flat_map(mod_protocol::read_import).collect(),
        profile,
    );
    let mut inspected = BTreeMap::new();
    let mut occurrences = BTreeMap::new();
    for m in &mods {
        let meta = mod_protocol::read_import(m);
        let Some(root) = meta.first() else { continue };
        let result = analyze(m, &root.id, &hashes[&m.id]);
        if let Ok(a) = &result {
            for id in a.menus.keys() {
                *occurrences.entry(id.clone()).or_insert(0usize) += 1;
            }
        }
        inspected.insert(m.id.clone(), result);
    }
    let mut menus = BTreeMap::new();
    let layouts = match resources.as_deref().filter(|dir| dir.join("facts.json").is_file()) {
        Some(base) => super::Layouts::read_for_base(&mods, profile, base),
        None => super::Layouts::read_for(&mods, profile),
    };
    let mut behavior_slots = MAX_CHOICES / 2;
    let has_report = layouts.as_ref().is_ok_and(|l| l.has_report());
    let has_declaration = layouts.as_ref().is_ok_and(|l| l.has_declaration());
    let has_state_override = has_report || has_declaration;
    let changes_states = !has_state_override
        && inspected
            .values()
            .filter_map(|a| a.as_ref().ok())
            .any(|a| !a.state_mixins.is_empty());
    for m in &mods {
        let meta = mod_protocol::read_import(m);
        let id = meta.first().map_or(&m.id, |r| &r.id);
        let source = origin(m);
        if m.content
            .files
            .iter()
            .any(|path| path.ends_with(super::layouts::REPORT))
        {
            let feature = match &layouts {
                Ok(l) if l.has_report() => Feature::new(
                    "state_report",
                    "客户端导出状态表",
                    "EXACT",
                    "已核对导出表格式。启动时核对版本与原版状态顺序，进服时核对服务器方块集合。请确保导出环境使用相同配置。",
                    false,
                ),
                other => Feature::new(
                    "state_report",
                    "客户端导出状态表",
                    "CONFLICT",
                    other
                        .as_ref()
                        .err()
                        .map_or("当前版本不使用此表", String::as_str),
                    true,
                ),
            };
            rows.push(Row {
                id: id.clone(),
                version: profile.version().into(),
                sha256: String::new(),
                features: vec![feature],
            });
            continue;
        }
        if m.content
            .files
            .iter()
            .any(|path| path.ends_with(super::state_decl::FILE))
        {
            let feature = match &layouts {
                Ok(l) if l.has_declaration() => Feature::new(
                    "state_declaration",
                    "运行时状态声明",
                    "EXACT",
                    "已核对声明格式并应用方块属性变更。启动时核对原版映射，进服时核对服务器方块集合与状态顺序。声明只覆盖已列出的方块与属性。",
                    false,
                ),
                other => Feature::new(
                    "state_declaration",
                    "运行时状态声明",
                    "CONFLICT",
                    other
                        .as_ref()
                        .err()
                        .map_or("当前版本不使用此声明", String::as_str),
                    true,
                ),
            };
            rows.push(Row {
                id: id.clone(),
                version: profile.version().into(),
                sha256: String::new(),
                features: vec![feature],
            });
            continue;
        }
        let mut features = vec![Feature::new(
            "assets",
            "资源收录",
            "EXACT",
            format!(
                "已接纳 {} 个资源文件，{} 个方块及 {} 个独立物品。",
                m.content.files.len(),
                m.content.blocks.len(),
                m.content.items.len()
            ),
            false,
        )];
        derived_features(&mut features, m);
        if meta.is_empty() {
            features.push(Feature::new(
                "metadata",
                "Fabric 声明",
                "MISSING",
                "未找到加载器元数据，无法判断依赖。",
                true,
            ));
        } else if let Some(reason) = excluded.get(id) {
            features.push(Feature::new(
                "dependencies",
                "依赖和握手",
                "MISSING",
                format!("{reason}。完整回调和握手声明不可用，独立界面仍可协商。"),
                true,
            ));
        } else {
            features.push(Feature::new(
                "dependencies",
                "依赖和握手",
                "RUNTIME",
                format!(
                    "本地依赖检查通过，含 {} 个内嵌声明。仍需与服务器协商注册表和协议。",
                    meta.len() - 1
                ),
                false,
            ));
        }
        let declared = m
            .content
            .files
            .iter()
            .filter(|p| p.contains("/blockstates/") && p.ends_with(".json"))
            .count();
        if declared > 0 {
            match &layouts {
                Err(reason) => features.push(Feature::new(
                    "states",
                    "方块状态",
                    "CONFLICT",
                    reason.clone(),
                    true,
                )),
                Ok(layouts) => {
                    let exact = m
                        .content
                        .blocks
                        .iter()
                        .filter(|b| layouts.declared(&b.id))
                        .count();
                    let count = m.content.blocks.len();
                    let status = if count < declared {
                        "MISSING"
                    } else if exact < count || changes_states {
                        "AMBIGUOUS"
                    } else {
                        "EXACT"
                    };
                    let samples = m
                        .content
                        .blocks
                        .iter()
                        .filter(|b| !layouts.declared(&b.id))
                        .take(4)
                        .map(|b| b.id.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    let note = if has_report {
                        "已使用本地导出表，仍需核对服务器的方块集合。"
                    } else if has_declaration {
                        "已应用运行时状态声明，仍需核对服务器的方块集合与属性顺序。"
                    } else if changes_states {
                        "存在可能改变状态顺序的注入。基础声明不能证明最终编号，可导入配置一致的客户端状态表或编写运行时状态声明。"
                    } else {
                        "仍需核对服务端方块集合与属性顺序。"
                    };
                    let evidence = format!(
                        "共 {declared} 份模型，{count} 份可展开，{exact} 份有状态声明。{note}{samples}"
                    );
                    features.push(Feature::new(
                        "states",
                        "方块状态",
                        status,
                        evidence,
                        status != "EXACT",
                    ));
                }
            }
        }
        if let Ok(layouts) = &layouts {
            behavior_features(&mut features, m, &layouts.behavior, &mut behavior_slots);
        }
        if source.class_files > source.retained {
            features.push(Feature::new(
                "incomplete",
                "字节码覆盖",
                "MISSING",
                format!(
                    "{} 个类文件中保留了 {} 个，报告可能缺少功能。",
                    source.class_files, source.retained
                ),
                false,
            ));
        }
        match inspected.get(&m.id) {
            Some(Ok(a)) => {
                features.push(Feature::new("program","客户端逻辑","RUNTIME",
                    format!("扫描 {} 个类，发现 {} 个通道声明，{} 个类未能分析。回调和配置需在运行时验证。",a.classes,a.channels.len(),a.failed),false));
                if a.uses_service_loader {
                    let (status,note) = match runtime::service_declarations(m) {
                        Ok(Some(index)) if !index.is_empty() => ("RUNTIME", format!(
                            "已提取 {} 个服务接口和 {} 个提供者声明。启动时检查同包实现、类型和构造函数。",
                            index.len(), index.values().map(Vec::len).sum::<usize>())),
                        Ok(Some(_)) => ("MISSING","包内未发现可用的服务声明。跨包实现暂不支持。".to_owned()),
                        Ok(None) => ("RUNTIME","转换包缺少服务索引。启动时仅从同版本目录中摘要一致的原始 JAR 恢复声明，缺少原件时请重新导入。".to_owned()),
                        Err(_) => ("MISSING","服务索引无效，请重新导入原始 JAR。".to_owned()),
                    };
                    features.push(Feature::new(
                        "services",
                        "Java 服务发现",
                        status,
                        note,
                        false,
                    ));
                }
                if a.mixins > 0 {
                    features.push(Feature::new("mixins","注入逻辑","UNSUPPORTED",
                    format!("检测到 {} 个 Mixin 类，通用客户端只读取能证明的声明，未执行任意注入逻辑。",a.mixins),false));
                }
                if !a.state_mixins.is_empty() && !has_state_override {
                    let examples = a
                        .state_mixins
                        .iter()
                        .take(3)
                        .map(|c| symbol(c))
                        .collect::<Vec<_>>()
                        .join("、");
                    let evidence = format!(
                        "有 {} 处注入可能改变方块状态，包含 {examples}。若配置会改变属性，请从相同组合的可信 Java 客户端导出并导入 nclr-states.tsv，或导入描述这些变更的方块状态声明。",
                        a.state_mixins.len()
                    );
                    features.push(Feature::new(
                        "state_hooks",
                        "运行时状态变更",
                        "AMBIGUOUS",
                        evidence,
                        true,
                    ));
                } else if !a.state_mixins.is_empty() && has_declaration {
                    let evidence = format!(
                        "有 {} 处注入可能改变方块状态；已启用运行时状态声明，进服时按声明核对服务器方块集合与状态顺序。若声明未覆盖全部注入，请补充声明或改用客户端导出状态表。",
                        a.state_mixins.len()
                    );
                    features.push(Feature::new(
                        "state_hooks",
                        "运行时状态变更",
                        "PARAMETRIC",
                        evidence,
                        false,
                    ));
                }
                for (key, reason) in &a.unresolved {
                    features.push(Feature::new(
                        &format!("missing:{key}"),
                        key,
                        "AMBIGUOUS",
                        reason,
                        false,
                    ));
                }
                for (key, menu) in &a.menus {
                    if occurrences.get(key) != Some(&1) {
                        features.push(Feature::new(
                            key,
                            key,
                            "CONFLICT",
                            "多个模组声明同一菜单，已禁用。",
                            false,
                        ));
                        continue;
                    }
                    let (status, proof) = if let Some(form) = &menu.form {
                        (
                            "PARAMETRIC",
                            format!(
                                "已识别编辑表单，文本上限 {} 个 UTF-16 单元，{}。提交需服务端确认窗口并声明 {}。",
                                form.limit,
                                if form.option.is_some() {
                                    "选项由服务端提供"
                                } else {
                                    "单行输入"
                                },
                                form.channel
                            ),
                        )
                    } else if let Some(l) = &menu.list {
                        (
                            "PARAMETRIC",
                            format!(
                                "已确定 {} 列、标识列 {} 及回调 {}，需服务端下发列表并声明 {}。",
                                l.fields.len(),
                                l.key,
                                symbol(&l.callback),
                                l.channel
                            ),
                        )
                    } else {
                        (
                            "EXACT",
                            format!(
                                "已还原 {} 个容器槽和 36 个背包槽，{} 个计量器。追踪了 {} 步，仍需核对服务端窗口。",
                                menu.panel.slots.len(),
                                menu.meters.len(),
                                menu.steps
                            ),
                        )
                    };
                    features.push(Feature::new(key, key, status, proof, false));
                    if menus.len() >= MAX_CHOICES {
                        features.push(Feature::new(
                            key,
                            key,
                            "UNSUPPORTED",
                            "已达到界面分析上限。",
                            false,
                        ));
                        continue;
                    }
                    menus.insert(key.clone(), menu.clone());
                    for (kind, title, evidence) in Plan::new(menu.clone()).alternatives() {
                        let feature = feature_id(key, kind);
                        let mut f = Feature::new(
                            &feature,
                            format!("{key} · {title}"),
                            "AMBIGUOUS",
                            "存在多种显示方式。默认使用静态界面，可让模型从已验证的选项中选择。",
                            false,
                        );
                        let input = evidence.to_string();
                        if input.len() <= 8192
                            && evidence["choices"]
                                .as_object()
                                .is_some_and(|c| !c.is_empty() && c.len() <= 96)
                        {
                            f.input = Some(input);
                        } else {
                            f.evidence = "候选证据过大，保留静态界面。".into();
                        }
                        features.push(f);
                    }
                }
            }
            Some(Err(e)) if m.content.jar_assets_only => features.push(Feature::new(
                "program",
                "客户端逻辑",
                "MISSING",
                format!("未获得可分析的入口或字节码（{e}），仅确认资源。旧包可重导原始 JAR。"),
                false,
            )),
            _ => (),
        }
        rows.push(Row {
            id: id.clone(),
            version: meta.first().map(|r| r.version.clone()).unwrap_or_default(),
            sha256: source.sha256,
            features,
        });
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    if inventory(folder, resources.as_deref())? != files {
        return Err("分析中模组已变化，请重新分析".into());
    }
    Ok(Inspection {
        resources,
        files,
        generation,
        rows,
        menus,
    })
}

impl Inspection {
    fn verifies(&self, id: &str, choice: &Choice) -> bool {
        let Some((name, kind)) = id.rsplit_once('#') else {
            return false;
        };
        if matches!(kind, "behavior" | "appearance" | "motion") {
            return matches!(
                (kind, choice),
                ("behavior", Choice::Behavior { index: 0 })
                    | ("appearance", Choice::Appearance { .. })
                    | ("motion", Choice::Motion { .. })
            ) && self.rows.iter().flat_map(|r| &r.features).any(|f| {
                f.id == id
                    && f.input
                        .as_ref()
                        .and_then(|s| serde_json::from_str::<Value>(s).ok())
                        .is_some_and(|e| offered(&e, choice))
            });
        }
        let Some(menu) = self.menus.get(name) else {
            return false;
        };
        let mut plan = Plan::new(menu.clone());
        plan.alternatives()
            .iter()
            .any(|(k, _, e)| *k == kind && offered(e, choice))
            && plan.accept(kind, choice)
    }

    fn review(
        &mut self,
        folder: &Path,
        profile: JavaProfile,
        action: Command,
    ) -> Result<Value, String> {
        match &action {
            Command::Inspect { .. } => (),
            Command::Check { generation }
            | Command::Apply { generation, .. }
            | Command::Reset { generation, .. } => {
                if generation != &self.generation {
                    return Err("模组或版本已变化，请重新分析".into());
                }
            }
        }
        if matches!(action, Command::Check { .. }) {
            return Ok(json!({"ok":true}));
        }
        let mut store = Store::read(folder, &self.generation);
        match action {
            Command::Inspect { .. } => {
                for row in &mut self.rows {
                    for feature in &mut row.features {
                        feature.applied = None;
                        let Some(choice) = store.entries.get(&feature.id) else {
                            continue;
                        };
                        let Some((name, kind)) = feature.id.rsplit_once('#') else {
                            continue;
                        };
                        if feature
                            .input
                            .as_ref()
                            .and_then(|s| serde_json::from_str::<Value>(s).ok())
                            .is_some_and(|e| offered(&e, choice))
                            && (matches!(
                                (kind, choice),
                                ("appearance", Choice::Appearance { .. })
                                    | ("motion", Choice::Motion { .. })
                            ) || (kind == "behavior"
                                && matches!(choice, Choice::Behavior { index: 0 }))
                                || self.menus.get(name).is_some_and(|menu| {
                                    Plan::new(menu.clone()).accept(kind, choice)
                                }))
                        {
                            feature.applied = Some(choice.clone());
                        }
                    }
                }
                return Ok(
                    json!({"generation":self.generation,"profile":profile.version(),"analyzer":ABI,"mods":self.rows}),
                );
            }
            Command::Apply { id, output, .. } => {
                if output.len() > 2048 {
                    return Err("模型输出超过限制".into());
                }
                let choice: Choice = serde_json::from_str(&output)
                    .map_err(|_| "未通过候选格式验证，已保留静态结果")?;
                if !self.verifies(&id, &choice) {
                    return Err("模型选择超出本地候选范围，已保留静态结果".into());
                }
                store.entries.insert(id, choice);
            }
            Command::Reset { id, .. } => {
                if let Some(id) = id {
                    store.entries.remove(&id);
                } else {
                    store.entries.clear();
                }
            }
            Command::Check { .. } => unreachable!(),
        }
        store.write(folder)?;
        Ok(json!({"ok":true}))
    }
}

pub fn request(home: &Path, version: &str, command: &str) -> Result<String, String> {
    static PROOFS: Mutex<BTreeMap<PathBuf, Inspection>> = Mutex::new(BTreeMap::new());
    if command.len() > 8192 {
        return Err("请求过大".into());
    }
    let profile = JavaProfile::from_version(version).ok_or("不支持的 Java 版本")?;
    let root = home.join(mod_list::JAVA_DIR);
    if root.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err("模组目录不可用".into());
    }
    let folder = profile.directory(home);
    storage(&folder)?;
    let action = serde_json::from_str(command).map_err(|_| "无效的转换请求")?;
    let mut cache = PROOFS.lock().map_err(|_| "分析器不可用")?;
    let resources = match &action {
        Command::Inspect { resources } => resources.clone(),
        _ => cache.get(&folder).and_then(|entry| entry.resources.clone()),
    };
    let files = inventory(&folder, resources.as_deref())?;
    if cache.get(&folder).is_none_or(|proof| proof.files != files) {
        cache.remove(&folder);
        if !matches!(action, Command::Inspect { .. }) {
            return Err("模组或版本已变化，请重新分析".into());
        }
        if cache.len() >= 2 {
            cache.clear();
        }
        cache.insert(folder.clone(), inspect(&folder, profile, files, resources)?);
    }
    let response = cache
        .get_mut(&folder)
        .ok_or("请先分析")?
        .review(&folder, profile, action)?
        .to_string();
    if response.len() > 8 * 1024 * 1024 {
        return Err("报告超出大小限制，请减少启用的模组".into());
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hzr_export_models::{
        screens::StaticScreen,
        semantic::{ChoiceList, Column, Meter},
    };
    fn list_plan() -> Plan {
        Plan::new(Menu {
            class: "test/SomeMenu".into(),
            panel: StaticScreen::selection(),
            meters: vec![],
            textures: vec![],
            form: None,
            list: Some(ChoiceList {
                fields: vec![
                    Column {
                        getter: "id".into(),
                        format: Scalar::Uuid,
                    },
                    Column {
                        getter: "label".into(),
                        format: Scalar::Text,
                    },
                    Column {
                        getter: "position".into(),
                        format: Scalar::Position,
                    },
                ],
                key: 0,
                prefix_record: false,
                suffix_item: false,
                channel: "test:send".into(),
                callback: "click".into(),
            }),
            steps: 0,
            extended: true,
        })
    }
    #[test]
    fn directives_cannot_replace_channels_ids_codecs_or_invent_features() {
        let mut p = list_plan();
        for json in [
            r#"{"kind":"list","primary":1,"secondary":2,"alphabetical":false,"channel":"test:other"}"#,
            r#"{"kind":"list","primary":1,"secondary":2,"alphabetical":false,"raw":""}"#,
            r#"{"kind":"script","code":""}"#,
            r#"{"kind":"list","primary":1,"secondary":2,"alphabetical":0}"#,
            r#"{"kind":"list","primary":1,"primary":0,"secondary":-1,"alphabetical":false}"#,
        ] {
            assert!(serde_json::from_str::<Choice>(json).is_err());
        }
        for (primary, secondary) in [(0, 1), (1, 0), (1, 1), (7, -1), (1, -2), (1, 8)] {
            assert!(!p.accept(
                "list",
                &Choice::List {
                    primary,
                    secondary,
                    alphabetical: false
                }
            ));
        }
        assert!(!p.accept(
            "meter",
            &Choice::Meter {
                index: 0,
                role: Role::Time,
                style: Style::Ratio
            }
        ));
        assert!(!p.accept("background", &Choice::Background { index: 0 }));
        assert!(p.accept(
            "list",
            &Choice::List {
                primary: 1,
                secondary: 2,
                alphabetical: true
            }
        ));
        assert_eq!(p.columns, Some((1, Some(2), true)));
        assert_eq!(p.menu, list_plan().menu);
        p.menu.meters.push(Meter {
            read: [1, 2],
            scale: 24,
            method: "progress".into(),
            sprite: None,
        });
        assert!(!p.accept(
            "list",
            &Choice::Meter {
                index: 0,
                role: Role::Progress,
                style: Style::Percent
            }
        ));
        assert!(p.accept(
            "meter",
            &Choice::Meter {
                index: 0,
                role: Role::Progress,
                style: Style::Percent
            }
        ));
    }
    #[test]
    fn decisions_invalidated_on_generation_change_or_corruption() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut cache = Store::read(root, "a");
        cache.entries.insert(
            "test:demo#list".to_owned(),
            Choice::List {
                primary: 1,
                secondary: 2,
                alphabetical: true,
            },
        );
        cache.write(root).unwrap();
        assert_eq!(Store::read(root, "a").entries, cache.entries);
        assert!(Store::read(root, "b").entries.is_empty());
        fs::write(root.join(STORE).join(DECISIONS), b"{").unwrap();
        assert!(Store::read(root, "a").entries.is_empty());
    }
    #[cfg(unix)]
    #[test]
    fn storage_rejects_symlink_destination() {
        let temp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(temp.path(), temp.path().join(STORE)).unwrap();
        assert!(Store::default().write(temp.path()).is_err());
    }
    #[test]
    #[ignore = "requires local NCLR_SEMANTIC_JARS; optional output under NCLR_REPORT_DIR"]
    fn local_import_report_and_game() {
        use horizon_core::nbt::Tag;
        use horizon_protocol::{
            buf::Writer,
            packets::configuration::CustomPayload,
            registry::{Builtin, Ids},
        };
        use hzr_export_models::semantic::{FormPart, FormValue};
        let temp = tempfile::tempdir().unwrap();
        let home = std::env::var_os("NCLR_REPORT_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| temp.path().to_owned());
        let profile = JavaProfile::V1_21_1;
        let dir = profile.directory(&home);
        fs::create_dir_all(&dir).unwrap();
        let mut switches = String::new();
        for path in std::env::split_paths(&std::env::var_os("NCLR_SEMANTIC_JARS").unwrap()) {
            let jar = fs::read(&path).unwrap();
            let (id, package) = match super::super::convert_generic(&jar, profile) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("Refused {path:?} {e}");
                    continue;
                }
            };
            let path = dir.join(format!("{id}.hmod"));
            fs::write(&path, package).unwrap();
            switches.push_str(&format!("mod.{id}:true\n"));
            let manifest = Package::read(&path).unwrap().manifest;
            let content = Content::read(&path, &manifest).unwrap();
            let source = origin(&ContentMod {
                id: id.clone(),
                content,
                jars: vec![],
            });
            if !source.sha256.is_empty() {
                assert_eq!(source.sha256, format!("{:x}", Sha256::digest(&jar)));
            }
        }
        if let Some(file) = std::env::var_os("NCLR_TSV") {
            let (id, bytes) =
                super::super::layouts::package_report(&fs::read(file).unwrap()).unwrap();
            fs::write(dir.join(format!("{id}.hmod")), bytes).unwrap();
            switches.push_str(&format!("mod.{id}:true\n"));
        }
        fs::write(dir.join(mod_list::FILE), &switches).unwrap();
        let invoke = |j: Value| {
            request(&home, profile.version(), &j.to_string())
                .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string()))
        };
        let report = invoke(json!({"op":"inspect", "resources":std::env::var_os("NCLR_CAPTURE_BASE").map(PathBuf::from)})).unwrap();
        fs::write(home.join("report.json"), report.to_string()).unwrap();
        if std::env::var_os("NCLR_TSV").is_some() {
            assert!(
                report["mods"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|m| m["features"].as_array().unwrap())
                    .any(|f| f["id"] == "state_report" && f["status"] == "EXACT"),
                "state report validation failed"
            );
        }
        let mut tested = 0;
        let mut expected_visual = BTreeMap::new();
        let generation = &report["generation"];
        invoke(json!({"op":"check","generation":generation})).unwrap();
        assert!(invoke(json!({"op":"check","generation":"obsolete"})).is_err());
        for row in report["mods"].as_array().unwrap() {
            for f in row["features"].as_array().unwrap() {
                let Some(prompt) = f["input"].as_str() else {
                    continue;
                };
                let prompt: Value = serde_json::from_str(prompt).unwrap();
                let output = match prompt["kind"].as_str().unwrap() {
                    "list" => {
                        json!({"kind":"list","primary":prompt["primaryCandidates"][0]["index"],"secondary":-1,"alphabetical":true})
                    }
                    "appearance" | "motion" => prompt["choices"]["C01"].clone(),
                    "form" | "options" | "behavior" => prompt["choices"]["C00"].clone(),
                    "meter" => json!({"kind":"meter","index":0,"role":"time","style":"percent"}),
                    _ => json!({"kind":"background","index":0}),
                };
                assert!(
                    prompt["choices"]
                        .as_object()
                        .unwrap()
                        .values()
                        .any(|v| v == &output)
                );
                let output = match std::env::var_os("NCLR_LLM_DIR") {
                    Some(folder) => {
                        let key = prompt["kind"].as_str().unwrap();
                        let bytes =
                            fs::read(Path::new(&folder).join(format!("llm-{key}.json"))).unwrap();
                        let decision: Value = serde_json::from_slice(&bytes).unwrap();
                        assert!(
                            prompt["choices"]
                                .as_object()
                                .unwrap()
                                .values()
                                .any(|v| v == &decision)
                        );
                        decision
                    }
                    None => output,
                };
                if matches!(prompt["kind"].as_str(), Some("appearance" | "motion")) {
                    let key = f["id"].as_str().unwrap();
                    expected_visual
                        .insert(key.to_string(), output["index"].as_u64().unwrap() as usize);
                    let invalid = json!({"kind":prompt["kind"],"index":9999});
                    assert!(invoke(json!({"op":"apply","generation":generation,"id":key,"output":invalid.to_string()})).is_err());
                }
                if tested < 2 {
                    assert!(
                        invoke(
                            json!({"op":"apply","generation":generation,"id":f["id"],"output":"{}"})
                        )
                        .is_err()
                    );
                    assert!(invoke(json!({"op":"apply","generation":"old","id":f["id"],"output":output.to_string()})).is_err());
                }
                if std::env::var_os("NCLR_STATIC_ONLY").is_none() {
                    invoke(json!({"op":"apply","generation":generation,"id":f["id"],"output":output.to_string()})).unwrap();
                }
                tested += 1;
            }
        }
        let (mods, errors) = enabled(&dir, profile).unwrap();
        let plans = plans(&mods);
        eprintln!(
            "REPORT {} accepted {} refused {} menus {} opportunities",
            mods.len(),
            errors.len(),
            plans.len(),
            tested
        );
        if std::env::var_os("NCLR_STATIC_ONLY").is_some() {
            return;
        }
        assert!(tested > 0);
        assert_eq!(visual_choices(&mods, profile), expected_visual);
        let applied = invoke(json!({"op":"inspect"})).unwrap();
        for f in applied["mods"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["features"].as_array().unwrap())
        {
            if let Some(index) = expected_visual.get(f["id"].as_str().unwrap()) {
                assert_eq!(f["applied"]["index"], *index);
                if let Some(id) = f["id"].as_str().unwrap().strip_suffix("#appearance") {
                    let input: Value = serde_json::from_str(f["input"].as_str().unwrap()).unwrap();
                    let entity = mods
                        .iter()
                        .flat_map(|m| &m.content.entity_types)
                        .find(|t| t.id == id)
                        .unwrap();
                    assert_eq!(
                        entity.texture.as_deref(),
                        input["candidates"][*index]["texture"].as_str()
                    );
                }
            }
        }
        let programs = runtime::Programs::read(&mods);
        let names: Vec<_> = plans.keys().cloned().collect();
        let tables = vec![("minecraft:menu".to_owned(), names.clone())];
        let builtin = Builtin {
            registries: [("minecraft:menu".to_owned(), Ids::from_names(names.clone()))].into(),
        };
        let mut s = programs.connect(&tables);
        assert!(s.registration().is_some());
        assert!(s.listens("fabric-screen-handler-api-v1:open_screen"));
        assert!(programs.connect(&[]).menu_ids().next().is_none());
        let mut sent = 0;
        for (id, plan) in plans.iter().filter(|(_, p)| p.menu.extended) {
            let mut wire = Writer::new();
            wire.string(id);
            wire.i8(1);
            wire.nbt(&Tag::String("Test".into()));
            let row = |w: &mut Writer, fields: &[Column], key: u128, label: &str| {
                for column in fields {
                    match column.format {
                        Scalar::Uuid => w.uuid(key),
                        Scalar::Text => w.nbt(&Tag::String(label.into())),
                        Scalar::Identifier => w.string("demo:test"),
                        Scalar::Position => w.i64(0),
                        Scalar::String(_) => w.string(label),
                        Scalar::VarInt => w.varint(0),
                        Scalar::Int => w.i32(0),
                        Scalar::Boolean => w.bool(false),
                        Scalar::Byte => w.i8(0),
                        Scalar::Long => w.i64(0),
                    }
                }
            };
            if let Some(form) = &plan.menu.form {
                for part in &form.parts {
                    match part {
                        FormPart::Position => wire.i64(0),
                        FormPart::Int => wire.i32(1),
                        FormPart::Record => row(&mut wire, &form.fields, 91, "X"),
                        FormPart::OptionalText => wire.bool(false),
                        FormPart::Options => {
                            wire.varint(1);
                            wire.varint(0);
                        }
                    }
                }
            } else if let Some(l) = &plan.menu.list {
                if l.prefix_record {
                    row(&mut wire, &l.fields, 77, "Home");
                }
                wire.varint(2);
                row(&mut wire, &l.fields, 19, "Zulu");
                row(&mut wire, &l.fields, 23, "Alpha");
                if l.suffix_item {
                    wire.data.extend([1, 1, 0, 0]);
                }
            } else {
                wire.i64(0)
            }
            let open = |s: &mut runtime::Session, wire: &[u8]| {
                let req = runtime::Request::parse(wire).unwrap();
                let open = s.stage_open(req, "Test", &Default::default(), &builtin)?;
                s.finish_open(true);
                Ok::<_, hzr_java_runtime::Error>(open)
            };
            if plan.menu.list.is_some() || plan.menu.form.is_some() {
                assert!(open(&mut s, &wire.data[..wire.data.len() - 1]).is_err());
                let mut bad = wire.data.clone();
                bad.push(5);
                assert!(open(&mut s, &bad).is_err());
            }
            open(&mut s, &wire.data).unwrap();
            let active = s.active().unwrap();
            if let Some(form) = &plan.menu.form {
                assert_eq!(active.form_field().unwrap().value, "X");
                assert!(active.wire(0).is_none());
                let submit = |s: &mut runtime::Session, window, right| {
                    s.click(window, [150., 174.], right, &builtin).unwrap().1
                };
                assert!(submit(&mut s, 1, false).is_empty());
                s.receive(
                    "minecraft:register",
                    form.channel.as_bytes(),
                    &Default::default(),
                    &builtin,
                )
                .unwrap();
                assert!(submit(&mut s, 2, false).is_empty());
                assert!(submit(&mut s, 1, true).is_empty());
                s.click(1, [18., 48.], false, &builtin).unwrap();
                s.edit_form(1, |field| field.set_value("A"));
                let sent_form = submit(&mut s, 1, false);
                assert_eq!(sent_form.len(), 1);
                assert_eq!(sent_form[0].channel, form.channel);
                let mut expected = Writer::new();
                for value in &form.output {
                    match value {
                        FormValue::Key => expected.uuid(91),
                        FormValue::Text => expected.string("A"),
                        FormValue::Option => expected.varint(0),
                    }
                }
                assert_eq!(sent_form[0].data, expected.data);
                assert!(submit(&mut s, 1, false).is_empty());
                sent += 1;
                open(&mut s, &wire.data).unwrap();
                assert!(
                    s.click(1, [30., 174.], false, &builtin)
                        .unwrap()
                        .1
                        .is_empty()
                );
                assert!(s.active().unwrap().form_should_close());
                assert!(submit(&mut s, 1, false).is_empty());
                s.receive(
                    "minecraft:unregister",
                    form.channel.as_bytes(),
                    &Default::default(),
                    &builtin,
                )
                .unwrap();
            } else if let Some(l) = &plan.menu.list {
                assert!(active.is_selection());
                assert!(active.labels.iter().any(|v| v.text == "Alpha"));
                assert!(active.wire(0).is_none());
                let click = |s: &mut runtime::Session, w: i32, right: bool| {
                    s.click(w, [10., 24.], right, &builtin).unwrap().1
                };
                assert!(click(&mut s, 1, false).is_empty());
                let advertised = |s: &mut runtime::Session, channel: &str| {
                    let p = CustomPayload {
                        channel: channel.into(),
                        data: l.channel.as_bytes().to_vec(),
                    };
                    s.receive(&p.channel, &p.data, &Default::default(), &builtin)
                        .unwrap()
                };
                advertised(&mut s, "minecraft:register");
                assert!(click(&mut s, 2, false).is_empty());
                assert!(click(&mut s, 1, true).is_empty());
                let packets = click(&mut s, 1, false);
                assert_eq!(packets.len(), 1);
                assert_eq!(packets[0].channel, l.channel);
                let expected = if plan.columns.unwrap().2 {
                    23u128
                } else {
                    19u128
                };
                assert_eq!(packets[0].data, expected.to_be_bytes());
                assert!(click(&mut s, 1, false).is_empty());
                sent += 1;
                advertised(&mut s, "minecraft:unregister");
                open(&mut s, &wire.data).unwrap();
                assert!(click(&mut s, 1, false).is_empty());
            } else {
                for i in 0..plan.menu.panel.wire_len() {
                    assert_eq!(active.wire(active.internal(i).unwrap()), Some(i));
                }
                if let Some(m) = plan.menu.meters.first() {
                    let mut v = vec![0; 256];
                    v[m.read[0] as usize] = 1;
                    v[m.read[1] as usize] = 2;
                    s.update_menu_data(1, &v);
                    let panel = s.active().unwrap();
                    let expected = if plan.meter.unwrap().2 == Style::Percent {
                        "50%"
                    } else {
                        "1/2"
                    };
                    assert!(panel.labels.iter().any(|v| v.text.contains(expected)));
                    if m.sprite.is_some() && panel.panel.texture.is_some() {
                        assert!(!panel.draws.is_empty())
                    }
                }
            }
            s.close();
            assert!(s.active().is_none());
        }
        eprintln!("WIRE {} server-gated menu flows verified", sent);
        invoke(json!({"op":"reset","generation":generation})).unwrap();
        assert!(plans_are_static(&mods));
        assert!(visual_choices(&mods, profile).is_empty());
        fs::write(dir.join(mod_list::FILE), "").unwrap();
        assert_ne!(
            invoke(json!({"op":"inspect"})).unwrap()["generation"],
            *generation
        );
        fs::write(dir.join(mod_list::FILE), switches).unwrap();
    }
    fn plans_are_static(mods: &[ContentMod]) -> bool {
        plans(mods).values().all(|p| {
            p.columns.is_none() && p.meter.is_none() && p.form_style == FormStyle::default()
        })
    }
}
