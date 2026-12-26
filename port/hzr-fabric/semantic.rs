//! The report and game validate the same typed choices and ordered property
//! domains. Only the engine binds model rows and computes registry ordinals.
use super::{mod_protocol, runtime};
use crate::mod_content::{self, ContentMod};
use horizon_mod_package::{
    Content, Package,
    content::Block,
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
const ABI: &str = "nclr-static-10/ui-ir-3/block-ir-4/content-ir-1/layout-3";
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
    StateLayout {
        block: String,
        properties: BTreeMap<String, Vec<String>>,
        basis: Vec<String>,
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
        match choice.clone() {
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
    let mut settings = Vec::new();
    if let Some(folder) = mods
        .iter()
        .find(|m| m.content.jar_profile)
        .and_then(|m| m.content.source().parent())
    {
        if let Some(marker) = read_limited(&storage(folder)?.join("reload-generation"), 64) {
            settings.push((
                "reload-generation".to_owned(),
                format!("{:x}", Sha256::digest(marker)),
            ));
        }
        for path in super::local_states::config_files(folder) {
            settings.push((
                path.strip_prefix(folder.parent().and_then(Path::parent).unwrap_or(folder))
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .to_string(),
                digest(&path)?,
            ));
        }
    }
    let bytes = serde_json::to_vec(&(ABI, profile.version(), &items, settings))
        .map_err(|e| e.to_string())?;
    Ok((format!("{:x}", Sha256::digest(bytes)), items))
}

// Only process-local immutable proofs may be reused. Never deserialize a
// plan from Files or the model. Per-generation decisions are revalidated.
type Cache = BTreeMap<(String, String), Arc<Analysis>>;
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
fn analyze(m: &ContentMod, namespace: &str, fingerprint: &str) -> Result<Arc<Analysis>, String> {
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
    #[serde(default)]
    layouts: BTreeMap<String, LayoutOrigin>,
}

const LAYOUT_PROMPT: &str = "layout-3";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutOrigin {
    model: String,
    prompt: String,
    key: String,
}

impl LayoutOrigin {
    // The inspection envelope is added after generating the block evidence.
    // The generation already includes all enabled JARs and config digests.
    fn new(
        generation: &str,
        input: &str,
        model: &str,
        prompt: &str,
        choice: &Choice,
    ) -> Option<Self> {
        if prompt != LAYOUT_PROMPT
            || model.trim().is_empty()
            || model.len() > 512
            || model.chars().any(char::is_control)
        {
            return None;
        }
        let mut evidence = serde_json::from_str::<Value>(input).ok()?;
        evidence.as_object_mut()?.remove("generation");
        evidence.as_object_mut()?.remove("jar_sha256");
        let bytes = serde_json::to_vec(&(generation, model, prompt, evidence, choice)).ok()?;
        Some(Self {
            model: model.into(),
            prompt: prompt.into(),
            key: format!("{:x}", Sha256::digest(bytes)),
        })
    }

    fn matches(&self, generation: &str, input: &str, choice: &Choice) -> bool {
        Self::new(generation, input, &self.model, &self.prompt, choice)
            .is_some_and(|origin| origin.key == self.key)
            && valid_state_layout(choice, input)
    }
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
            .and_then(|dir| read_limited(&dir.join(DECISIONS), 4 * 1024 * 1024))
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok());
        found
            .filter(|s| s.generation == generation && s.entries.len() <= MAX_CHOICES)
            .unwrap_or_else(|| Self {
                generation: generation.to_owned(),
                entries: Default::default(),
                layouts: Default::default(),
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
            if file.metadata().map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
                return Err("已达到辅助转换缓存大小限制".into());
            }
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

// A state report or reimport can keep the file size and modification time.
// Include the actual enabled content in the generated resource root identity.
pub(crate) fn catalog_stamp(mods: &[ContentMod]) -> Result<String, String> {
    let mut hash = Sha256::new();
    for m in mods.iter().filter(|m| m.content.jar_profile) {
        hash.update(digest(m.content.source())?);
    }
    if let Some(profile) = mod_list::java_native_profile() {
        let (generation, _) = identity(mods, profile)?;
        hash.update(&generation);
        let choices = StateChoices::load(mods, profile);
        hash.update(serde_json::to_vec(&choices.0).map_err(|e| e.to_string())?);
    }
    Ok(format!("fabric-state-catalog-v2:{:x}", hash.finalize()))
}

#[derive(Default)]
pub(super) struct StateChoices(Store);
impl StateChoices {
    pub(super) fn load(mods: &[ContentMod], profile: JavaProfile) -> Self {
        let Some(folder) = mods
            .iter()
            .find(|m| m.content.jar_profile)
            .and_then(|m| m.content.source().parent())
        else {
            return Self::default();
        };
        if !folder.join(STORE).join(DECISIONS).is_file() {
            return Self::default();
        }
        let Ok((generation, _)) = identity(mods, profile) else {
            return Self::default();
        };
        let mut store = Store::read(folder, &generation);
        store
            .entries
            .retain(|_, c| matches!(c, Choice::StateLayout { .. }));
        Self(store)
    }
    pub(super) fn checked(&self, block: &str, input: &str) -> Option<super::layouts::Domains> {
        let id = state_feature_id(block);
        let choice = self.0.entries.get(&id)?;
        let Choice::StateLayout { properties, .. } = choice else {
            return None;
        };
        if !self
            .0
            .layouts
            .get(&id)?
            .matches(&self.0.generation, input, choice)
        {
            return None;
        }
        Some(
            properties
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    }
}

fn state_feature_id(block: &str) -> String {
    format!("state-layout/{block}")
}

pub(super) fn state_layout_input(block: &Block, evidence: &Value) -> Option<String> {
    let properties: BTreeMap<_, _> = block
        .state_properties
        .iter()
        .map(|(key, property)| {
            (
                key.clone(),
                property
                    .values()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    domain_input(&block.id, &properties, evidence)
}

pub(super) fn domain_input(
    block: &str,
    properties: &super::layouts::Domains,
    evidence: &Value,
) -> Option<String> {
    let count = properties
        .values()
        .try_fold(1usize, |n, values| n.checked_mul(values.len()))?;
    if properties.is_empty()
        || properties.len() > 12
        || count > super::states::MAX_STATES_PER_BLOCK
        || properties.iter().any(|(key, values)| {
            key.is_empty()
                || values.len() < 2
                || values.iter().any(|v| v.is_empty())
                || values.iter().collect::<BTreeSet<_>>().len() != values.len()
        })
    {
        return None;
    }
    let mut refs = BTreeSet::new();
    if let Some(class) = evidence["registration_class"].as_str() {
        if !class.is_empty() {
            refs.insert(format!("class:{class}"));
        }
    }
    if let Some(hierarchy) = evidence["hierarchy"].as_array() {
        for class in hierarchy.iter().filter_map(Value::as_str).take(32) {
            if !class.is_empty() {
                refs.insert(format!("class:{class}"));
            }
        }
    }
    for field in evidence["fields"].as_array()?.iter().take(128) {
        if let (Some(owner), Some(name)) = (field["owner"].as_str(), field["field"].as_str()) {
            refs.insert(format!("field:{owner}.{name}"));
        }
    }
    if let Some(items) = evidence["evidence_refs"].as_array() {
        refs.extend(
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|item| !item.is_empty() && item.len() <= 512)
                .take(64)
                .map(str::to_owned),
        );
    }
    let evidence_refs: Vec<String> = refs.into_iter().take(64).collect();
    if evidence_refs.is_empty() {
        return None;
    }
    let mut class_evidence = evidence.clone();
    if let Some(obj) = class_evidence.as_object_mut() {
        obj.remove("resource_evidence");
    }
    let mut data = json!({
        "kind":"state_layout", "block":block, "profile":"1.21.1",
        "optional_properties":evidence["optional_properties"],
        "conditions":evidence["hooks"],
        "state_count":count, "properties":properties,
        "class_evidence":class_evidence, "evidence_refs":evidence_refs,
        "resource_evidence":evidence["resource_evidence"],
        "rule":"Keep every property. Only optional_properties may be disabled with an empty array when a condition does not hold. Otherwise return every value exactly once. Infer Java registration order only from class_evidence and the local version/state evidence. basis must cite one or more exact entries from evidence_refs that support the proposal. Never sort values alphabetically unless the class evidence proves that order."
    });
    if data.to_string().len() > 30 * 1024 {
        data["resource_evidence"] = Value::Null;
    }
    if data.to_string().len() > 30 * 1024 {
        data["class_evidence"]["hooks"] = Value::Null;
    }
    let input = data.to_string();
    (input.len() <= 30 * 1024).then_some(input)
}

fn state_domains_match(allowed: &Value, properties: &BTreeMap<String, Vec<String>>) -> bool {
    let Some(allowed) = allowed.as_object() else {
        return false;
    };
    if allowed.len() != properties.len() {
        return false;
    }
    let mut total = 1usize;
    for (key, values) in properties {
        let Some(wanted) = allowed.get(key).and_then(Value::as_array) else {
            return false;
        };
        let mut expected: Vec<_> = wanted.iter().filter_map(Value::as_str).collect();
        let mut actual: Vec<_> = values.iter().map(String::as_str).collect();
        if expected.len() != wanted.len()
            || values.len() != expected.len()
            || actual.iter().collect::<BTreeSet<_>>().len() != actual.len()
        {
            return false;
        }
        expected.sort_unstable();
        actual.sort_unstable();
        if actual != expected {
            return false;
        }
        let Some(next) = total.checked_mul(values.len()) else {
            return false;
        };
        total = next;
        if total > super::states::MAX_STATES_PER_BLOCK {
            return false;
        }
    }
    total > 0
}

fn valid_state_layout(choice: &Choice, input: &str) -> bool {
    let Choice::StateLayout {
        block,
        properties,
        basis,
    } = choice
    else {
        return false;
    };
    let Ok(evidence) = serde_json::from_str::<Value>(input) else {
        return false;
    };
    let Some(refs) = evidence["evidence_refs"].as_array() else {
        return false;
    };
    let allowed: BTreeSet<_> = refs.iter().filter_map(Value::as_str).collect();
    if basis.is_empty()
        || basis.len() > 16
        || basis.iter().collect::<BTreeSet<_>>().len() != basis.len()
        || basis.iter().any(|item| !allowed.contains(item.as_str()))
    {
        return false;
    }
    let mut expanded = properties.clone();
    for (key, values) in &mut expanded {
        if values.is_empty()
            && evidence["optional_properties"]
                .as_array()
                .is_some_and(|list| list.iter().any(|k| k.as_str() == Some(key.as_str())))
        {
            let Ok(known) = serde_json::from_value(evidence["properties"][key].clone()) else {
                return false;
            };
            *values = known;
        }
    }
    if evidence["kind"] != "state_layout"
        || evidence["block"] != *block
        || !state_domains_match(&evidence["properties"], &expanded)
        || expanded
            .values()
            .try_fold(1usize, |n, values| n.checked_mul(values.len()))
            != evidence["state_count"].as_u64().map(|n| n as usize)
    {
        return false;
    }
    // When the class scanner recovered a complete Java value order, require
    // that exact order. LLM inference only fills gaps that static evidence
    // cannot resolve, while retaining a cited bytecode basis for replay.
    let Some(fields) = evidence["class_evidence"]["fields"].as_array() else {
        return false;
    };
    for (key, proposed) in &expanded {
        let known: Vec<_> = fields
            .iter()
            .filter(|field| field["property"] == *key)
            .filter_map(|field| field["values"].as_array())
            .filter(|values| values.len() == proposed.len())
            .filter_map(|values| values.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
            .collect();
        if !known.is_empty()
            && known.iter().any(|order| {
                order
                    .iter()
                    .copied()
                    .ne(proposed.iter().map(String::as_str))
            })
        {
            return false;
        }
    }
    true
}

pub(crate) fn behavior_stamp(mods: &[ContentMod]) -> String {
    let mut hash = Sha256::new();
    hash.update(ABI);
    hash.update(b"shared-property-domains-v2");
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
        if let Ok(dir) = storage(folder)
            && let Some(marker) = read_limited(&dir.join("reload-generation"), 64)
        {
            hash.update(marker);
        }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    dependency: Option<mod_protocol::DependencyIssue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    report_status: Option<&'static str>,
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
            dependency: None,
            report_status: None,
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

// These integration fixtures run individually because the game profile is
// process-wide. Keep the runtime and dependency resolver on the same version
// as the packet decoder, including when returning early from a static replay.
#[cfg(test)]
pub(super) struct FixtureProfile(Option<JavaProfile>);
#[cfg(test)]
impl FixtureProfile {
    pub(super) fn select(profile: JavaProfile) -> Self {
        let old = Self(mod_list::java_native_profile());
        mod_list::set_java_native_profile(Some(profile));
        old
    }
}
#[cfg(test)]
impl Drop for FixtureProfile {
    fn drop(&mut self) {
        mod_list::set_java_native_profile(self.0);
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
    ReloadJars { client_jar: Option<PathBuf> },
    Inspect {
        resources: Option<PathBuf>,
    },
    Check {
        generation: String,
    },
    Apply {
        generation: String,
        id: String,
        output: String,
        model: Option<String>,
        prompt: Option<String>,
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
    paths.extend(super::local_states::config_files(folder));
    if let Some(base) = resources {
        paths.extend(
            [
                "facts.json",
                "gameplay-facts.json",
                "cached-collision.nbt",
                "worldgen/blocks/cached-support.nbt",
                "occlusion.nbt",
            ]
            .into_iter()
            .map(|name| base.join(name))
            .filter(|path| path.is_file()),
        );
    }
    if let Ok(dir) = storage(folder) {
        let marker = dir.join("reload-generation");
        if marker.is_file() {
            paths.push(marker);
        }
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
    state_evidence: BTreeMap<String, String>,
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
        let geometry = c.source.starts_with("model:");
        if geometry {
            f.evidence = format!(
                "模型几何可补充以下未知状态。{improvements}。仅当模型形状符合实际交互时采用此近似值。"
            );
        }
        let input=json!({
            "kind":"behavior","block":b.id,"source":symbol(&c.source),"state_count":summary.states,
            "evidence":c.sample,
            "channels":["outline","collision","occlusion","interaction","emission","support"],
            "confirmed":summary.known,"candidate_gain":c.gained,
            "rule":if geometry {"Assess whether the bound local model cuboids represent physical geometry of this block. C00 fills unknown channels only. Skip for passable, decorative, animated or context-dependent models or uncertainty."} else {"Select only invariant results for pure state queries. No known result may change. Abstain for uncertain external dependencies."},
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

fn inspect(
    folder: &Path,
    profile: JavaProfile,
    files: Vec<Stamp>,
    resources: Option<PathBuf>,
) -> Result<Inspection, String> {
    let (mods, mut rows) = enabled(folder, profile)?;
    let (generation, hashes) = identity(&mods, profile)?;
    let (excluded, dependencies) = mod_protocol::exclusions(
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
    let layouts = match resources
        .as_deref()
        .filter(|dir| dir.join("facts.json").is_file())
    {
        Some(base) => super::Layouts::read_for_base(&mods, profile, base),
        None => super::Layouts::read_for(&mods, profile),
    };
    let mut state_evidence = BTreeMap::new();

    let mut behavior_slots = MAX_CHOICES / 2;
    let has_report = layouts.as_ref().is_ok_and(|l| l.has_report());
    let has_declaration = layouts.as_ref().is_ok_and(|l| l.has_declaration());
    let has_state_override = has_report || has_declaration;
    let verified = has_report
        && resources
            .as_ref()
            .is_some_and(|r| r.join("facts.json").is_file());
    let changes_states = !has_state_override && layouts.as_ref().is_ok_and(|l| l.has_state_hooks());
    let report_status = match &layouts {
        Err(_) => "conflict",
        Ok(_) if has_declaration => "declared",
        Ok(_) if verified => "verified",
        Ok(_) if has_report => "unverified",
        Ok(_) if changes_states => "local_review",
        Ok(l) if l.prefix_len() > 0 => "local",
        _ => "absent",
    };
    for m in &mods {
        let meta = mod_protocol::read_import(m);
        let id = meta.first().map_or(&m.id, |r| &r.id);
        let source = origin(m);
        if m.content
            .files
            .iter()
            .any(|path| path.ends_with(super::layouts::REPORT))
        {
            let mut feature = match &layouts {
                Ok(_) if verified => Feature::new(
                    "state_report",
                    "客户端导出状态表",
                    "EXACT",
                    "已核对版本、原版状态顺序和本地方块模型。进服时还会核对服务器方块集合。",
                    false,
                ),
                Ok(_) if has_report => Feature::new(
                    "state_report",
                    "客户端导出状态表",
                    "AMBIGUOUS",
                    "已检查报告格式，缺少基础游戏资源。请先完成资源下载并重新分析。",
                    true,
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
            feature.report_status = Some(report_status);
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
            let mut feature = Feature::new(
                "dependencies",
                "依赖和握手",
                "MISSING",
                format!("{reason}。完整回调和握手声明不可用，独立界面仍可协商。"),
                true,
            );
            feature.dependency = dependencies.get(id).cloned();
            features.push(feature);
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
                        .filter(|b| {
                            layouts.declared(&b.id) && !layouts.local.unresolved.contains_key(&b.id)
                        })
                        .count();
                    let count = m.content.blocks.len();
                    let status = if count < declared {
                        "MISSING"
                    } else if exact < count || (has_report && !verified) {
                        "AMBIGUOUS"
                    } else {
                        "EXACT"
                    };
                    let samples = m
                        .content
                        .blocks
                        .iter()
                        .filter(|b| {
                            !layouts.declared(&b.id) || layouts.local.unresolved.contains_key(&b.id)
                        })
                        .take(4)
                        .map(|b| b.id.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    let note = if has_report {
                        "已使用本地导出表，仍需核对服务器的方块集合。"
                    } else if has_declaration {
                        "已应用运行时状态声明，仍需核对服务器的方块集合与属性顺序。"
                    } else if changes_states {
                        "已从本机原版状态表和模组资源生成基线。检测到可能改变运行时状态的注入，AI 可结合可用属性布局给出版本和配置建议，最终仍需联机核验。"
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
            for (block, (owner, source)) in &layouts.local.proposals {
                if owner != id {
                    continue;
                }
                let mut prompt =
                    serde_json::from_str::<Value>(source).map_err(|e| e.to_string())?;
                prompt["generation"] = json!(generation);
                prompt["jar_sha256"] = json!(source_hash(m));
                let key = state_feature_id(block);
                let input = prompt.to_string();
                let mut feature = Feature::new(
                    &key,
                    format!("{block} · 方块状态布局"),
                    "AMBIGUOUS",
                    if prompt["conditions"].is_array() {
                        "已生成本机布局，可结合注入方法、条件和默认配置复核。"
                    } else {
                        "可依据本机类和资源补全 Java 状态顺序。"
                    },
                    false,
                );
                state_evidence.insert(key, input.clone());
                feature.input = Some(input);
                features.push(feature);
            }
            if let Some(findings) = layouts.local.findings.get(id) {
                let detail = findings
                    .iter()
                    .filter(|s| s.starts_with("方块 "))
                    .chain(findings.iter().filter(|s| !s.starts_with("方块 ")))
                    .take(12)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("；");
                features.push(Feature::new("state_hooks","状态变更分析","RUNTIME",
                    format!("本机已分析 {} 组变更，原版状态映射共 {} 行。{detail}。请核对服务器配置是否和本机一致。",findings.len(),layouts.prefix_len()),true));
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
                    features.push(Feature::new("mixins","注入逻辑","PARTIAL",
                    format!("检测到 {} 个 Mixin 类；导入时应用有界 Mixin 语义（refmap/remap、@Accessor/@Invoker/@Shadow(prefix/aliases)、@Inject/@Redirect/@Overwrite(aliases)、@ModifyVariable/@ModifyArg/@ModifyArgs/@ModifyConstant/@ModifyReceiver/@WrapWithCondition、@Desc 目标选择器、命名/多 Slice、require/allow、@Implements/@Pseudo/@Final/priority/setSourceFile、MixinExtras 常用注解、构造器和静态初始化块），未支持的选择器、类池外目标或未覆盖的注解会跳过并记录诊断。提供 client.jar 时原版目标类以 overlay 方式加载。",a.mixins),false));
                }
                if !a.state_mixins.is_empty()
                    && !has_state_override
                    && !features.iter().any(|f| f.id == "state_hooks")
                {
                    let examples = a
                        .state_mixins
                        .iter()
                        .take(3)
                        .map(|c| symbol(c))
                        .collect::<Vec<_>>()
                        .join("、");
                    let evidence = format!(
                        "有 {} 处注入可能改变方块状态，包含 {examples}。本机已生成原版基线和可证明的模组状态布局。AI 可进一步分析本机版本、属性证据和状态候选，并给出服务器配置核对步骤。",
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
        for feature in &mut features {
            if matches!(feature.id.as_str(), "states" | "state_hooks") {
                feature.report_status = Some(report_status);
            }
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
        state_evidence,
    })
}

impl Inspection {
    fn verifies(&self, id: &str, choice: &Choice) -> bool {
        if let Some(input) = self.state_evidence.get(id) {
            return valid_state_layout(choice, input)
                && matches!(choice, Choice::StateLayout { block, .. }
                    if id == state_feature_id(block));
        }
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
            Command::Inspect { .. } | Command::ReloadJars { .. } => (),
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
                        if self.state_evidence.get(&feature.id).is_some_and(|input| {
                            store.layouts.get(&feature.id).is_some_and(|origin| {
                                origin.matches(&self.generation, input, choice)
                            })
                        }) {
                            feature.applied = Some(choice.clone());
                            continue;
                        }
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
            Command::Apply {
                id,
                output,
                model,
                prompt,
                ..
            } => {
                if output.len() > 64 * 1024 {
                    return Err("模型输出超过限制".into());
                }
                let choice: Choice = serde_json::from_str(&output)
                    .map_err(|_| "未通过候选格式验证，已保留静态结果")?;
                if !self.verifies(&id, &choice) {
                    if let Some(input) = self.state_evidence.get(&id) {
                        let data = serde_json::from_str::<Value>(input).unwrap_or_default();
                        let reason = match &choice {
                            Choice::StateLayout { block, .. } if data["block"] != *block => {
                                "target_mismatch"
                            }
                            Choice::StateLayout { basis, .. }
                                if basis.is_empty()
                                    || basis.iter().any(|r| {
                                        !data["evidence_refs"].as_array().is_some_and(|refs| {
                                            refs.iter()
                                                .any(|item| item.as_str() == Some(r.as_str()))
                                        })
                                    }) =>
                            {
                                "missing_or_unknown_evidence_reference"
                            }
                            Choice::StateLayout { properties, .. } => {
                                if let Some(key) = data["class_evidence"]["fields"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|f| {
                                        Some((f["property"].as_str()?, f["values"].as_array()?))
                                    })
                                    .find_map(|(k, v)| {
                                        properties
                                            .get(k)
                                            .filter(|p| {
                                                !p.is_empty()
                                                    && p.len() == v.len()
                                                    && p.iter()
                                                        .map(String::as_str)
                                                        .ne(v.iter().filter_map(Value::as_str))
                                            })
                                            .map(|_| k)
                                    })
                                {
                                    return Err(format!("state_layout:field_order_mismatch:{key}"));
                                }
                                "property_domain_or_condition_mismatch"
                            }
                            _ => "invalid_layout_type",
                        };
                        return Err(format!("state_layout:{reason}"));
                    }
                    return Err("模型选择超出本地候选范围，已保留静态结果".into());
                }
                if let Some(input) = self.state_evidence.get(&id) {
                    let origin = LayoutOrigin::new(
                        &self.generation,
                        input,
                        model.as_deref().unwrap_or("local"),
                        prompt.as_deref().unwrap_or(LAYOUT_PROMPT),
                        &choice,
                    )
                    .ok_or("模型或提示词版本已变化，请重新分析")?;
                    store.layouts.insert(id.clone(), origin);
                }
                store.entries.insert(id, choice);
            }
            Command::Reset { id, .. } => {
                if let Some(id) = id {
                    store.entries.remove(&id);
                    store.layouts.remove(&id);
                } else {
                    store.entries.clear();
                    store.layouts.clear();
                }
            }
            Command::Check { .. } | Command::ReloadJars { .. } => unreachable!(),
        }
        store.write(folder)?;
        Ok(json!({"ok":true}))
    }
}

/// Validate the replacement against the same enabled imports, model selectors,
/// projection budget and vanilla adapter that will be used on game launch.
pub fn validate_state_report(
    home: &Path,
    version: &str,
    path: &Path,
    base: &Path,
) -> Result<(), String> {
    let profile = JavaProfile::from_version(version).ok_or("不支持的 Java 版本")?;
    if profile != JavaProfile::V1_21_1 {
        return Err("状态报告只适用于 Java 1.21.1".into());
    }
    let manifest = Package::read(path)?.manifest;
    if mod_list::jar_version(&manifest) != Some(profile) {
        return Err("请选择与当前游戏版本匹配的状态报告".into());
    }
    let content = Content::read(path, &manifest)?;
    let candidate = ContentMod {
        id: manifest.id,
        content,
        jars: vec![],
    };
    if !super::layouts::is_report(&candidate) {
        return Err("请选择 nclr-states.tsv 或状态报告 HMOD".into());
    }
    let (mut mods, _) = enabled(&profile.directory(home), profile)?;
    mods.retain(|m| !super::layouts::is_report(m));
    if mods.iter().any(|m| m.id == candidate.id) {
        return Err("状态报告与已有模组 ID 冲突".into());
    }
    mods.push(candidate);
    if base.join("facts.json").is_file() {
        super::Layouts::read_for_base(&mods, profile, base)?;
    } else {
        super::Layouts::read_for(&mods, profile)?;
    }
    Ok(())
}

pub fn is_state_report(path: &Path, id: &str) -> bool {
    if !id.starts_with("state_report_") {
        return false;
    }
    Package::read(path)
        .ok()
        .and_then(|p| Content::read(path, &p.manifest).ok())
        .is_some_and(|c| c.files.iter().any(|p| p.ends_with(super::layouts::REPORT)))
}

pub fn is_state_declaration(path: &Path, id: &str) -> bool {
    if !id.starts_with(super::state_decl::PREFIX) {
        return false;
    }
    Package::read(path)
        .ok()
        .and_then(|p| Content::read(path, &p.manifest).ok())
        .is_some_and(|c| c.files.iter().any(|p| p.ends_with(super::state_decl::FILE)))
}

// Rebuild installed conversions, including disabled ones. Deleted mods can still
// have archived originals, so only match an installed package by source digest.
// Publish only after all archives have converted and the inventory is unchanged.
fn reload_jars(folder: &Path, profile: JavaProfile, client_jar: Option<&Path>) -> Result<usize, String> {
    let convert = |bytes: &[u8], legacy: bool| {
        let targets = super::vanilla_targets(bytes, client_jar);
        if legacy && mod_list::java_native_profile() == Some(profile) {
            super::convert_with_vanilla(bytes, targets.as_ref())
        } else {
            super::convert_generic_with_vanilla(bytes, profile, targets.as_ref())
        }
    };
    let before = inventory(folder, None)?;
    let mut jars = BTreeMap::new();
    for jar in originals(folder) {
        jars.insert(digest(&jar)?, jar);
    }
    let dir = storage(folder)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos()
        .to_string();
    let staging = dir.join(format!(".reload-{stamp}"));
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let mut restore_failed = false;
    let result = (|| {
        let mut files = Vec::new();
        let mut legacy = BTreeMap::new();
        for entry in &before {
            let target = &entry.path;
            if target.parent() != Some(folder) || !target.extension().is_some_and(|x| x == "hmod") {
                continue;
            }
            let meta = target.symlink_metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() {
                return Err("模组路径已变化".into());
            }
            let manifest = Package::read(target).map_err(|e| e.to_string())?.manifest;
            if !mod_list::jar_profile(&manifest)
                || mod_list::jar_version(&manifest) != Some(profile)
            {
                continue;
            }
            let content = Content::read(target, &manifest).map_err(|e| e.to_string())?;
            let m = ContentMod {
                id: manifest.id.clone(),
                content,
                jars: vec![],
            };
            if super::layouts::is_report(&m)
                || m.content.files.iter().any(|p| p.ends_with(super::state_decl::FILE))
            {
                continue;
            }
            let hash = source_hash(&m);
            if hash.is_empty() {
                if legacy.insert(m.id.clone(), target.clone()).is_some() {
                    return Err(format!("重复的转换包 ID {}", m.id));
                }
                continue;
            }
            let jar = jars
                .get(&hash)
                .ok_or_else(|| format!("{} 缺少匹配的原始 JAR，请重新导入对应版本。", m.id))?;
            let bytes = read_limited(jar, super::MAX_JAR as u64).ok_or("原始 JAR 不可用")?;
            if format!("{:x}", Sha256::digest(&bytes)) != hash {
                return Err("原始 JAR 在重载期间发生变化".into());
            }
            let (id, data) =
                convert(&bytes, false).map_err(|e| format!("{} · {e}", m.id))?;
            drop(bytes);
            let temp = staging.join(format!("{}.hmod", files.len()));
            fs::write(&temp, data).map_err(|e| e.to_string())?;
            let new = Package::read(&temp).map_err(|e| e.to_string())?.manifest;
            if id != m.id || new.id != id || mod_list::jar_version(&new) != Some(profile) {
                return Err(format!("{} 的模组 ID 或目标版本已变化", m.id));
            }
            Content::read(&temp, &new).map_err(|e| e.to_string())?;
            files.push((temp, target.clone()));
        }
        // Older resource-only conversions have no source digest. Accept
        // exactly one archive reproducing all original members. Never infer
        // identity from the JAR filename or an ID match alone.
        if !legacy.is_empty() {
            let mut matches = BTreeMap::new();
            for (hash, jar) in &jars {
                let Some(bytes) = read_limited(jar, super::MAX_JAR as u64) else {
                    continue;
                };
                if format!("{:x}", Sha256::digest(&bytes)) != *hash {
                    return Err("原始 JAR 在重载期间发生变化".into());
                }
                let Ok((id, data)) = convert(&bytes, true) else {
                    continue;
                };
                let Some(target) = legacy.get(&id) else {
                    continue;
                };
                let temp = staging.join(format!("legacy-{hash}.hmod"));
                fs::write(&temp, data).map_err(|e| e.to_string())?;
                if !super::is_codec_upgrade(target, &temp) && digest(target)? != digest(&temp)? {
                    fs::remove_file(temp).map_err(|e| e.to_string())?;
                    continue;
                }
                let new = Package::read(&temp).map_err(|e| e.to_string())?.manifest;
                if id != new.id || mod_list::jar_version(&new) != Some(profile) {
                    return Err(format!("{} 的模组 ID 或目标版本已变化", id));
                }
                Content::read(&temp, &new).map_err(|e| e.to_string())?;
                if matches.insert(id.clone(), temp).is_some() {
                    return Err(format!("{} 匹配多个原始 JAR，请重新导入对应版本。", id));
                }
            }
            for (id, target) in legacy {
                let temp = matches
                    .remove(&id)
                    .ok_or_else(|| format!("{} 缺少匹配的原始 JAR，请重新导入对应版本。", id))?;
                files.push((temp, target));
            }
        }
        if files.is_empty() {
            return Err("当前版本没有可重载的 JAR 转换包。".into());
        }
        if before != inventory(folder, None)? {
            return Err("分析期间模组已变化，请重试。".into());
        }
        let count = files.len();
        // A fresh analysis generation invalidates choices, checkpoints and
        // generated content even for byte-identical deterministic conversions.
        let token = staging.join("generation");
        fs::write(&token, &stamp).map_err(|e| e.to_string())?;
        files.push((token, dir.join("reload-generation")));
        let mut published: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (i, (from, to)) in files.into_iter().enumerate() {
            let backup = staging.join(format!("{i}.bak"));
            let publish = || -> std::io::Result<()> {
                if i < count {
                    fs::hard_link(&to, &backup)?;
                }
                fs::rename(&from, &to)
            };
            if let Err(e) = publish() {
                for (old, target) in published.into_iter().rev() {
                    if fs::rename(old, target).is_err() {
                        restore_failed = true;
                    }
                }
                if restore_failed {
                    return Err(format!(
                        "恢复部分文件失败，已保留备份目录 .reload-{stamp}。"
                    ));
                }
                return Err(e.to_string());
            }
            published.push((backup, to));
        }
        Ok(count)
    })();
    if !restore_failed {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

pub fn request(home: &Path, version: &str, command: &str) -> Result<String, String> {
    static PROOFS: Mutex<BTreeMap<PathBuf, Inspection>> = Mutex::new(BTreeMap::new());
    if command.len() > 128 * 1024 {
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
    if let Command::ReloadJars { ref client_jar } = action {
        if mod_list::java_native_profile() != Some(profile) {
            return Err("当前 Fabric 版本已变化".into());
        }
        let count = reload_jars(&folder, profile, client_jar.as_deref())?;
        cache.remove(&folder);
        if let Some(cache) = CACHE.get()
            && let Ok(mut cache) = cache.lock()
        {
            cache.clear();
        }
        return Ok(json!({"ok":true,"count":count}).to_string());
    }
    let resources = match &action {
        Command::Inspect { resources } => resources.clone(),
        _ => cache.get(&folder).and_then(|entry| entry.resources.clone()),
    };
    let files = inventory(&folder, resources.as_deref())?;
    if cache
        .get(&folder)
        .is_none_or(|proof| proof.files != files || proof.resources != resources)
    {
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
    #[test]
    fn reload_matches_original_even_when_disabled_and_invalidates_old_choices() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = JavaProfile::V1_21_1;
        let dir = profile.directory(tmp.path());
        let src = dir.join("originals");
        fs::create_dir_all(&src).unwrap();
        let jar = super::super::tests::make_jar(&[
            (
                "fabric.mod.json",
                br#"{"id":"demo","version":"2","depends":{"minecraft":"1.21.1"}}"#,
            ),
            (
                "assets/demo/models/item/widget.json",
                br#"{"parent":"minecraft:item/generated"}"#,
            ),
        ]);
        let (id, bytes) = super::super::convert_generic(&jar, profile).unwrap();
        let pkg = dir.join(format!("{id}.hmod"));
        fs::write(&pkg, &bytes).unwrap();
        fs::write(dir.join(mod_list::FILE), "mod.demo:false\n").unwrap();
        fs::write(src.join("unrelated.jar"), b"invalid").unwrap();
        assert!(reload_jars(&dir, profile, None).is_err());
        assert_eq!(fs::read(&pkg).unwrap(), bytes);
        fs::write(src.join("archive (2).JAR"), &jar).unwrap();
        assert_eq!(reload_jars(&dir, profile, None).unwrap(), 1);
        let marker = dir.join("semantic/reload-generation");
        let first = fs::read(&marker).unwrap();
        assert_eq!(reload_jars(&dir, profile, None).unwrap(), 1);
        assert_ne!(fs::read(marker).unwrap(), first);
        assert_eq!(
            fs::read_to_string(dir.join(mod_list::FILE)).unwrap(),
            "mod.demo:false\n"
        );
        assert_eq!(fs::read(src.join("archive (2).JAR")).unwrap(), jar);
        assert_eq!(fs::read(&pkg).unwrap(), bytes);
    }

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
    fn state_layout_requires_complete_domains_and_cited_local_evidence() {
        let input = json!({
            "kind":"state_layout",
            "block":"demo:machine",
            "state_count":6,
            "properties":{"facing":["north","south","west"],"powered":["true","false"]},
            "evidence_refs":["class:demo/MachineBlock","field:demo/MachineBlock.FACING"],
            "class_evidence":{"fields":[
                {"property":"facing","values":["north","south","west"]},
                {"property":"powered","values":[]}
            ]}
        })
        .to_string();
        let make = |properties, basis: Vec<String>| Choice::StateLayout {
            block: "demo:machine".into(),
            properties,
            basis,
        };
        let original = BTreeMap::from([
            (
                "facing".into(),
                vec!["north".into(), "south".into(), "west".into()],
            ),
            ("powered".into(), vec!["true".into(), "false".into()]),
        ]);
        let valid = make(
            original.clone(),
            vec!["field:demo/MachineBlock.FACING".into()],
        );
        assert!(valid_state_layout(&valid, &input));
        let origin =
            LayoutOrigin::new("generation", &input, "alpha", LAYOUT_PROMPT, &valid).unwrap();
        assert!(origin.matches("generation", &input, &valid));
        assert!(!origin.matches("other", &input, &valid));
        assert!(LayoutOrigin::new("generation", &input, "alpha", "old", &valid).is_none());
        let second =
            LayoutOrigin::new("generation", &input, "beta", LAYOUT_PROMPT, &valid).unwrap();
        assert_ne!(origin.key, second.key);
        let mut conditional: Value = serde_json::from_str(&input).unwrap();
        conditional["optional_properties"] = json!(["powered"]);
        let conditional = conditional.to_string();
        assert!(!origin.matches("generation", &conditional, &valid));
        let mut disabled = original.clone();
        disabled.get_mut("powered").unwrap().clear();
        let disabled = make(disabled, vec!["class:demo/MachineBlock".into()]);
        assert!(!valid_state_layout(&disabled, &input));
        assert!(valid_state_layout(&disabled, &conditional));
        let key = state_feature_id("demo:machine");
        let mut cache = Store::default();
        cache.generation = "generation".into();
        cache.layouts.insert(
            key.clone(),
            LayoutOrigin::new(
                "generation",
                &conditional,
                "alpha",
                LAYOUT_PROMPT,
                &disabled,
            )
            .unwrap(),
        );
        cache.entries.insert(key, disabled);
        let decisions = StateChoices(cache);
        let layout = decisions.checked("demo:machine", &conditional).unwrap();
        assert_eq!(layout.len(), 1);
        assert_eq!(layout["facing"].len(), 3);
        assert!(decisions.checked("demo:machine", &input).is_none());
        assert!(decisions.checked("demo:other", &conditional).is_none());
        let uncited = make(original.clone(), vec![]);
        assert!(!valid_state_layout(&uncited, &input));
        let wrong_reference = make(original.clone(), vec!["field:other/Block.FACING".into()]);
        assert!(!valid_state_layout(&wrong_reference, &input));
        let repeated_reference = make(
            original.clone(),
            vec![
                "class:demo/MachineBlock".into(),
                "class:demo/MachineBlock".into(),
            ],
        );
        assert!(!valid_state_layout(&repeated_reference, &input));
        let wrong_domain = make(
            BTreeMap::from([
                ("facing".into(), vec!["west".into(), "north".into()]),
                ("powered".into(), vec!["true".into(), "false".into()]),
            ]),
            vec!["field:demo/MachineBlock.FACING".into()],
        );
        assert!(!valid_state_layout(&wrong_domain, &input));
        let wrong_known_order = make(
            BTreeMap::from([
                (
                    "facing".into(),
                    vec!["south".into(), "west".into(), "north".into()],
                ),
                ("powered".into(), vec!["true".into(), "false".into()]),
            ]),
            vec!["field:demo/MachineBlock.FACING".into()],
        );
        assert!(!valid_state_layout(&wrong_known_order, &input));
    }

    #[test]
    fn state_layout_candidate_uses_imported_domains_without_class_index() {
        let block = Block {
            id: "demo:machine".into(),
            state_properties: BTreeMap::from([(
                "mode".into(),
                horizon_mod_package::content::StateProperty::Enum {
                    values: vec!["z".into(), "a".into()],
                },
            )]),
            ..Block::default()
        };
        let evidence = json!({
            "registration_class":"", "hierarchy":[], "fields":[],
            "evidence_refs":["block-properties:demo:machine"],
            "property_domains_source":"imported_block_model"
        });
        let input = state_layout_input(&block, &evidence)
            .expect("local state domains should offer an AI candidate");
        assert!(input.contains("block-properties:demo:machine"));
        let choice = Choice::StateLayout {
            block: block.id.clone(),
            properties: BTreeMap::from([("mode".into(), vec!["z".into(), "a".into()])]),
            basis: vec!["block-properties:demo:machine".into()],
        };
        assert!(valid_state_layout(&choice, &input));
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
        let _selected = FixtureProfile::select(profile);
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
            if std::env::var_os("NCLR_TEST_RELOAD").is_some() {
                fs::create_dir_all(dir.join("originals")).unwrap();
                fs::write(dir.join("originals").join(format!("{id}.jar")), &jar).unwrap();
            }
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
        let previous = if std::env::var_os("NCLR_TEST_RELOAD").is_some() {
            let initial = invoke(json!({"op":"inspect","resources":std::env::var_os("NCLR_CAPTURE_BASE").map(PathBuf::from)})).unwrap();
            let count = invoke(json!({"op":"reload_jars"})).unwrap()["count"]
                .as_u64()
                .unwrap();
            assert_eq!(count as usize, originals(&dir).len());
            assert!(invoke(json!({"op":"check","generation":initial["generation"]})).is_err());
            assert_eq!(
                fs::read_to_string(dir.join(mod_list::FILE)).unwrap(),
                switches
            );
            eprintln!("Verified {count} rebuilt packages");
            Some(initial["generation"].clone())
        } else {
            None
        };
        let report = invoke(json!({"op":"inspect", "resources":std::env::var_os("NCLR_CAPTURE_BASE").map(PathBuf::from)})).unwrap();
        assert_ne!(previous.as_ref(), Some(&report["generation"]));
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
                let kind = prompt["kind"].as_str().unwrap();
                let output = match kind {
                    "state_layout" => {
                        let mut properties = prompt["properties"].as_object().unwrap().clone();
                        if let Some(fields) = prompt["class_evidence"]["fields"].as_array() {
                            for (key, values) in properties.iter_mut() {
                                let Some(known) = fields
                                    .iter()
                                    .find(|field| field["property"] == *key)
                                    .and_then(|field| field["values"].as_array())
                                else {
                                    continue;
                                };
                                let allowed: BTreeSet<_> = values
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect();
                                let proposed: BTreeSet<_> =
                                    known.iter().filter_map(Value::as_str).collect();
                                if allowed == proposed && known.len() == allowed.len() {
                                    *values = Value::Array(known.clone());
                                }
                            }
                        }
                        let basis = prompt["evidence_refs"].as_array().unwrap()[0].clone();
                        json!({"kind":"state_layout", "block":prompt["block"],
                            "properties":properties, "basis":[basis]})
                    }
                    "list" => {
                        json!({"kind":"list","primary":prompt["primaryCandidates"][0]["index"],"secondary":-1,"alphabetical":true})
                    }
                    "appearance" | "motion" => prompt["choices"]["C01"].clone(),
                    "form" | "options" | "behavior" => prompt["choices"]["C00"].clone(),
                    "meter" => json!({"kind":"meter","index":0,"role":"time","style":"percent"}),
                    _ => json!({"kind":"background","index":0}),
                };
                if kind == "state_layout" {
                    let candidate: Choice = serde_json::from_value(output.clone()).unwrap();
                    assert!(valid_state_layout(&candidate, f["input"].as_str().unwrap()));
                } else {
                    assert!(
                        prompt["choices"]
                            .as_object()
                            .unwrap()
                            .values()
                            .any(|v| v == &output)
                    );
                }
                let output = match std::env::var_os("NCLR_LLM_DIR") {
                    Some(folder) => {
                        let key = kind;
                        let bytes =
                            fs::read(Path::new(&folder).join(format!("llm-{key}.json"))).unwrap();
                        let decision: Value = serde_json::from_slice(&bytes).unwrap();
                        if kind == "state_layout" {
                            let candidate: Choice =
                                serde_json::from_value(decision.clone()).unwrap();
                            assert!(valid_state_layout(&candidate, f["input"].as_str().unwrap()));
                        } else {
                            assert!(
                                prompt["choices"]
                                    .as_object()
                                    .unwrap()
                                    .values()
                                    .any(|v| v == &decision)
                            );
                        }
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
        let applied = invoke(json!({"op":"inspect","resources":std::env::var_os("NCLR_CAPTURE_BASE").map(PathBuf::from)})).unwrap();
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
