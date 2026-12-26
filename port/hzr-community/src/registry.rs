use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use url::{Host, Url};

pub const DEFAULT_ROOT: &str = "https://nclauncher.top/api/v1/registry/root.json";
pub const MAX_ROOT: usize = 2 << 20;
pub const MAX_CATALOG: usize = 16 << 20;
pub const MAX_REVOCATIONS: usize = 16 << 20;
/// Maximum compressed community `.hmod` size and per-entry payload cap.
///
/// 64 MiB accommodates real texture-heavy mods such as TaCZ 0.1.27
/// (45,839,926 bytes), while the expanded archive stays bounded by
/// `MAX_EXPANDED` in `package.rs`.
pub const MAX_PACKAGE: u64 = 512 << 20;
pub const MAX_REVISION: u64 = (1 << 53) - 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    schema_version: u32,
    revision: u64,
    generated_at: String,
    catalog: Descriptor,
    catalog_json: Descriptor,
    revocations: Descriptor,
    mods: HashMap<String, Descriptor>,
}

#[derive(Deserialize)]
struct Descriptor {
    path: String,
    sha256: String,
    size: usize,
}

impl Descriptor {
    fn check(&self, path: &str, limit: usize) -> Result<(), String> {
        if self.path != path || !hex(&self.sha256, 64) || !(1..=limit).contains(&self.size) {
            return Err(format!("Invalid Registry descriptor for {path}."));
        }
        Ok(())
    }

    fn verify(&self, data: &str) -> Result<(), String> {
        if data.len() != self.size || format!("{:x}", Sha256::digest(data)) != self.sha256 {
            return Err(format!(
                "Registry artifact failed size or SHA-256 verification: {}.",
                self.path
            ));
        }
        Ok(())
    }

    fn target(&self, root_url: &Url) -> Result<Target, String> {
        let url = root_url.join(&self.path).map_err(message)?;
        Ok(Target {
            url: url.into(),
            size: self.size,
        })
    }
}

#[derive(Serialize)]
struct Target {
    url: String,
    size: usize,
}

#[derive(Serialize)]
pub struct Targets {
    catalog: Target,
    revocations: Target,
}

#[derive(Serialize, Deserialize)]
pub struct Wire {
    pub envelope: String,
    pub catalog: String,
    pub revocations: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    schema_version: u32,
    revision: u64,
    categories: Vec<Category>,
    mods: Vec<Project>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub name_zh: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Revocations {
    schema_version: u32,
    revocations: Vec<Revocation>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct Revocation {
    pub project_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_id: Option<String>,
    pub version: Option<String>,
    pub reason: String,
    pub revoked_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub internal_id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    #[serde(default = "published_status")]
    pub status: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub authors: Vec<Author>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub versions: Vec<Release>,
}

fn published_status() -> String {
    "published".into()
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Author {
    Name(String),
    Detail { name: String },
}

impl Author {
    pub fn name(&self) -> &str {
        match self {
            Self::Name(name) => name,
            Self::Detail { name } => name,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub nclr_versions: Vec<String>,
    pub api_version: String,
    pub wasm: Option<Wasm>,
    pub platforms: Vec<String>,
    pub capabilities: Vec<String>,
    pub dependencies: Vec<Relation>,
    pub conflicts: Vec<Relation>,
    pub channel: String,
    pub changelog: String,
    pub published_at: String,
    pub file: Asset,
    #[serde(default = "available_by_default")]
    pub available: bool,
    #[serde(default)]
    pub revoked: bool,
}

fn available_by_default() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wasm {
    pub sha512: String,
    pub toolchain: String,
    pub side: String,
    pub built_with: Option<String>,
    #[serde(rename = "memoryMiB")]
    pub memory_mib: Option<u32>,
    #[serde(default)]
    pub linked: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
    #[serde(default)]
    pub mirrors: Vec<Mirror>,
}

#[derive(Deserialize)]
pub struct Mirror {
    pub url: String,
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    pub project_id: Option<String>,
    pub internal_id: Option<String>,
    pub version: Option<VersionReq>,
    pub kind: Option<String>,
    pub side: Option<String>,
}

impl Relation {
    pub fn label(&self) -> &str {
        self.project_id
            .as_deref()
            .or(self.internal_id.as_deref())
            .unwrap_or_default()
    }
}

pub struct Trust {
    root_url: Url,
    key: [u8; 32],
    floor: u64,
}

pub struct Snapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub generated_at: String,
    pub categories: Vec<Category>,
    pub projects: Vec<Project>,
    pub revoked: Vec<Revocation>,
    positions: HashMap<String, usize>,
    digest: [u8; 32],
}

impl Trust {
    pub fn new(root_url: Option<&str>, key: &str, floor: u64) -> Result<Self, String> {
        let root_url = https(root_url.unwrap_or(DEFAULT_ROOT))
            .filter(|url| url.path().ends_with("/root.json") && url.query().is_none())
            .ok_or("The configured Registry must be an HTTPS root.json URL.")?;
        let key = URL_SAFE_NO_PAD
            .decode(key)
            .ok()
            .and_then(|key| key.try_into().ok())
            .ok_or("A trusted 32-byte Ed25519 Registry public key is required.")?;
        if floor > MAX_REVISION {
            return Err("The configured minimum Registry revision is out of range.".into());
        }
        Ok(Self {
            root_url,
            key,
            floor,
        })
    }

    pub fn root_url(&self) -> &str {
        self.root_url.as_str()
    }

    pub fn targets(&self, wire: &str, previous: Option<&Snapshot>) -> Result<Option<Targets>, String> {
        let (root, digest) = self.verify_root(wire, previous)?;
        if previous.is_some_and(|snapshot| snapshot.digest == digest) {
            return Ok(None);
        }
        Ok(Some(Targets {
            catalog: root.catalog_json.target(&self.root_url)?,
            revocations: root.revocations.target(&self.root_url)?,
        }))
    }

    pub fn verify(&self, wire: &Wire, previous: Option<&Snapshot>) -> Result<Snapshot, String> {
        let (root, digest) = self.verify_root(&wire.envelope, previous)?;
        root.catalog_json.verify(&wire.catalog)?;
        root.revocations.verify(&wire.revocations)?;
        let catalog: Catalog = serde_json::from_str(&wire.catalog).map_err(message)?;
        let revocations: Revocations = serde_json::from_str(&wire.revocations).map_err(message)?;
        if catalog.schema_version != root.schema_version
            || catalog.revision != root.revision
            || revocations.schema_version != root.schema_version
        {
            return Err("Registry artifact schema or revision mismatch.".into());
        }
        validate_catalog(&catalog, &root.mods, root.schema_version, &self.root_url)?;
        let mut revoked = HashSet::new();
        for item in &revocations.revocations {
            if !project_id(&item.project_id)
                || item
                    .internal_id
                    .as_deref()
                    .is_some_and(|id| !internal_id(id))
                || item.version.as_deref().is_some_and(|v| !valid_version(v))
                || item.reason.trim().is_empty()
                || item.revoked_at.trim().is_empty()
                || !revoked.insert((item.project_id.as_str(), item.version.as_deref()))
            {
                return Err("Invalid or duplicate Registry revocation.".into());
            }
        }
        if let Some(previous) = previous {
            if previous.schema_version != root.schema_version {
                return Err(
                    "Registry schema changes require a separate revision checkpoint.".into(),
                );
            }
            let current: HashSet<_> = revocations.revocations.iter().collect();
            if previous.revoked.iter().any(|item| !current.contains(item)) {
                return Err("The Registry removed or changed an existing revocation.".into());
            }
            let current: HashMap<_, _> = catalog
                .mods
                .iter()
                .map(|project| (project.id.as_str(), project))
                .collect();
            for old in &previous.projects {
                let project = current
                    .get(old.id.as_str())
                    .ok_or_else(|| format!("The Registry removed published project {}.", old.id))?;
                if project.internal_id != old.internal_id {
                    return Err(format!(
                        "The Registry changed the internal ID of {}.",
                        project.id
                    ));
                }
                for prior in &old.versions {
                    let unchanged = project.release(&prior.version).is_some_and(|release| {
                        prior.file.sha256 == release.file.sha256
                            && prior.file.size == release.file.size
                            && prior.file.id == release.file.id
                    });
                    if !unchanged {
                        return Err(format!(
                            "The Registry removed or replaced {} {}.",
                            project.id, prior.version
                        ));
                    }
                }
            }
        }
        let positions = catalog
            .mods
            .iter()
            .enumerate()
            .map(|(index, project)| (project.id.clone(), index))
            .collect();
        Ok(Snapshot {
            schema_version: root.schema_version,
            revision: root.revision,
            generated_at: root.generated_at,
            categories: catalog.categories,
            projects: catalog.mods,
            revoked: revocations.revocations,
            positions,
            digest,
        })
    }

    fn verify_root(
        &self,
        wire: &str,
        previous: Option<&Snapshot>,
    ) -> Result<(Root, [u8; 32]), String> {
        if wire.len() > MAX_ROOT {
            return Err("The Registry root exceeds the size limit.".into());
        }
        let envelope: Envelope = serde_json::from_str(wire).map_err(message)?;
        let bytes = URL_SAFE_NO_PAD.decode(envelope.payload).map_err(message)?;
        let signature = URL_SAFE_NO_PAD
            .decode(envelope.signature)
            .map_err(message)?;
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(&bytes, &signature)
            .map_err(|_| "The Registry root has an invalid Ed25519 signature.")?;
        let root: Root = serde_json::from_slice(&bytes).map_err(message)?;
        let digest = Sha256::digest(&bytes).into();
        if !matches!(root.schema_version, 1 | 2)
            || !(1..=MAX_REVISION).contains(&root.revision)
            || root.revision < self.floor
            || root.generated_at.trim().is_empty()
        {
            return Err("Unsupported Registry schema, timestamp or revision.".into());
        }
        if let Some(last) = previous {
            if root.revision < last.revision {
                return Err("Registry rollback rejected.".into());
            }
            if root.revision == last.revision && digest != last.digest {
                return Err("A different Registry payload reused the active revision.".into());
            }
        }
        let base = format!("snapshots/{}", root.revision);
        root.catalog
            .check(&format!("{base}/catalog.json.zst"), MAX_CATALOG)?;
        root.catalog_json
            .check(&format!("{base}/catalog.json"), MAX_CATALOG)?;
        root.revocations
            .check(&format!("{base}/revocations.json"), MAX_REVOCATIONS)?;
        for (id, descriptor) in &root.mods {
            if !project_id(id) {
                return Err("Registry root contains an invalid project ID.".into());
            }
            descriptor.check(&format!("{base}/mods/{id}.json.zst"), MAX_CATALOG)?;
        }
        Ok((root, digest))
    }
}

impl Snapshot {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.positions
            .get(id)
            .and_then(|index| self.projects.get(*index))
    }

    pub fn revocation(&self, id: &str, version: &str) -> Option<&Revocation> {
        self.revoked.iter().find(|entry| {
            entry.project_id == id && entry.version.as_deref().is_none_or(|v| v == version)
        })
    }
}

impl Project {
    pub fn release(&self, version: &str) -> Option<&Release> {
        self.versions
            .iter()
            .find(|release| release.version == version)
    }

    pub fn available(&self) -> bool {
        matches!(self.status.as_str(), "published" | "unlisted")
    }
}

fn validate_catalog(
    catalog: &Catalog,
    descriptors: &HashMap<String, Descriptor>,
    schema_version: u32,
    root_url: &Url,
) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut internal = HashSet::new();
    let mut files = HashSet::new();
    let mut categories = HashSet::new();
    if catalog
        .categories
        .iter()
        .any(|c| !project_id(&c.id) || !categories.insert(&c.id))
    {
        return Err("The Registry has an invalid or duplicate category ID.".into());
    }
    for project in &catalog.mods {
        if !project_id(&project.id)
            || !internal_id(&project.internal_id)
            || !ids.insert(&project.id)
            || !internal.insert(&project.internal_id)
            || !descriptors.contains_key(&project.id)
        {
            return Err("The Registry has an invalid, duplicate or unindexed project.".into());
        }
        if project
            .category
            .as_ref()
            .is_some_and(|category| !categories.contains(category))
            || project
                .categories
                .iter()
                .any(|category| !categories.contains(category))
        {
            return Err("The Registry project references an unknown category.".into());
        }
        let mut versions = HashSet::new();
        for release in &project.versions {
            let asset = &release.file;
            let invalid = if !valid_version(&release.version) {
                Some("version")
            } else if !versions.insert(&release.version) {
                Some("duplicate version")
            } else if !files.insert(&asset.id) {
                Some("duplicate file.id")
            } else if !(1..=MAX_PACKAGE).contains(&asset.size) {
                Some("file.size")
            } else if !hex(&asset.sha256, 64) {
                Some("file.sha256")
            } else if !safe_file_name(&asset.name) {
                Some("file.name")
            } else if !trusted_asset_url(&asset.url, &asset.id, schema_version, root_url) {
                Some("file.url")
            } else if asset.mirrors.len() > 8 {
                Some("file.mirrors count")
            } else if asset
                .mirrors
                .iter()
                .any(|m| m.sha256 != asset.sha256 || https(&m.url).is_none())
            {
                Some("file.mirrors")
            } else if release.wasm.as_ref().is_some_and(|wasm| {
                !hex(&wasm.sha512, 128)
                    || wasm.toolchain.is_empty()
                    || !matches!(wasm.side.as_str(), "client" | "server" | "both")
                    || wasm
                        .linked
                        .iter()
                        .any(|(id, hash)| !internal_id(id) || !hex(hash, 128))
            }) {
                Some("wasm")
            } else {
                None
            };
            if let Some(field) = invalid {
                let detail = if field == "file.size" {
                    format!("file.size={} bytes, expected 1..={MAX_PACKAGE}", asset.size)
                } else {
                    field.to_owned()
                };
                return Err(format!(
                    "The Registry has invalid metadata for {} {}: {detail}.",
                    project.id, release.version
                ));
            }
            if release
                .dependencies
                .iter()
                .chain(&release.conflicts)
                .any(|relation| {
                    let has_valid_target = match relation.project_id.as_deref() {
                        Some(id) => project_id(id),
                        None => schema_version == 2 && relation.internal_id.is_some(),
                    };
                    !has_valid_target
                        || relation
                            .internal_id
                            .as_deref()
                            .is_some_and(|id| !internal_id(id))
                        || !valid_side(relation.side.as_deref())
                })
            {
                return Err(format!(
                    "The Registry has an invalid relation for {} {}.",
                    project.id, release.version
                ));
            }
        }
    }
    if descriptors.len() != ids.len() {
        return Err("The Registry catalog and mod descriptors disagree.".into());
    }
    Ok(())
}

fn trusted_asset_url(value: &str, file_id: &str, schema_version: u32, root_url: &Url) -> bool {
    let Some(url) = https(value) else {
        return false;
    };
    match schema_version {
        1 => github_release(&url),
        2 => {
            let segments: Vec<_> = url.path_segments().into_iter().flatten().collect();
            url.origin() == root_url.origin()
                && url.query().is_none()
                && matches!(segments.as_slice(), ["files", id] if *id == file_id)
        }
        _ => false,
    }
}

fn valid_side(side: Option<&str>) -> bool {
    side.is_none_or(|side| matches!(side, "client" | "server" | "both"))
}

fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn project_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.split(['-', '_']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

pub fn internal_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn safe_file_name(value: &str) -> bool {
    value.strip_suffix(".hmod").is_some_and(|stem| {
        (1..=240).contains(&stem.len())
            && stem.chars().next().is_some_and(|c| c.is_alphanumeric())
            && stem
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    })
}

fn valid_version(value: &str) -> bool {
    value.len() <= 96 && Version::parse(value).is_ok()
}

fn https(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    let host = match url.host()? {
        Host::Domain(host) => host,
        _ => return None,
    };
    (url.scheme() == "https"
        && host.contains('.')
        && !host.ends_with('.')
        && !host.ends_with(".localhost")
        && !host.ends_with(".local")
        && !host.ends_with(".internal")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn github_release(url: &Url) -> bool {
    let segments: Vec<_> = url.path_segments().into_iter().flatten().collect();
    url.host_str() == Some("github.com")
        && url.query().is_none()
        && matches!(segments.as_slice(), [owner, repo, "releases", "download", tag, file]
            if !owner.is_empty() && !repo.is_empty() && !tag.is_empty() && !file.is_empty())
}

pub fn asset_redirect_allowed(original: &str, target: &str) -> bool {
    let (Some(original), Some(target)) = (https(original), https(target)) else {
        return false;
    };
    original.origin() == target.origin()
        || github_release(&original)
            && matches!(
                target.host_str(),
                Some(
                    "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            )
}

#[derive(Serialize)]
pub struct Link {
    pub id: String,
    pub version: Option<String>,
}

pub fn parse_link(value: &str) -> Option<Link> {
    let rest = value.strip_prefix("nclr://mods/")?;
    let (id, query) = rest
        .split_once('?')
        .map_or((rest, None), |(id, q)| (id, Some(q)));
    if !project_id(id) {
        return None;
    }
    let version = match query {
        None => None,
        Some(query) => {
            // Simpler than URL decoding an arbitrary, potentially ambiguous query.
            let version = query.strip_prefix("version=")?;
            let version = version.replace("%2B", "+").replace("%2b", "+");
            if !valid_version(&version) {
                return None;
            }
            Some(version)
        }
    };
    Some(Link {
        id: id.into(),
        version,
    })
}

pub fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
