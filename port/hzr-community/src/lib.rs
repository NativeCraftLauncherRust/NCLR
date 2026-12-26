//! NCLR Mod Community client. Network I/O belongs to the launcher transport.
mod package;
mod registry;

use horizon_mod_package::{dependencies, manifest, mod_list};
use package::{Inventory, LocalMod};
use registry::{Author, Project, Release, Snapshot, Trust, Wire, message};
use semver::{Version, VersionReq};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::{CStr, CString, c_char},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    ptr,
    time::{Duration, Instant},
};

// Keep the signed V2 checkpoint separate from any previous registry schema.
const CACHE: &str = "snapshot-v2.json";
// Cache JSON stores the three UTF-8 documents as strings, doubling escaped bytes.
const MAX_CACHE: u64 =
    2 * (registry::MAX_ROOT + registry::MAX_CATALOG + registry::MAX_REVOCATIONS) as u64 + 1024;
const INSTALL_FRESHNESS: Duration = Duration::from_secs(120);
const PAGE_SIZE: usize = 50;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    support: PathBuf,
    game_home: PathBuf,
    public_key: String,
    root_url: Option<String>,
    #[serde(default)]
    minimum_revision: u64,
    #[serde(default)]
    nclr_version: Option<String>,
    platform: String,
    wasm_standard_library: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Command {
    Root,
    Targets {
        envelope: String,
    },
    Accept {
        envelope: String,
        catalog: String,
        revocations: String,
    },
    Inventory,
    View {
        query: String,
        category: Option<String>,
        compatible_only: bool,
        page: usize,
    },
    Project {
        id: String,
    },
    Warnings,
    Plan {
        id: String,
        version: String,
        sha256: String,
        installed: Option<String>,
    },
    VerifyDownload {
        id: String,
        version: String,
        sha256: String,
        installed: Option<String>,
        staging: PathBuf,
    },
    Install {
        id: String,
        version: String,
        sha256: String,
        installed: Option<String>,
        staging: PathBuf,
    },
}

pub struct Client {
    settings: Settings,
    trust: Trust,
    snapshot: Option<Snapshot>,
    verified_at: Option<Instant>,
    inventory: Option<Inventory>,
}

impl Client {
    fn open(settings: Settings) -> Result<Self, String> {
        if !matches!(settings.platform.as_str(), "ios" | "ipados") {
            return Err("The community client requires an iOS or iPadOS platform.".into());
        }
        let trust = Trust::new(
            settings.root_url.as_deref(),
            &settings.public_key,
            settings.minimum_revision,
        )?;
        fs::create_dir_all(settings.support.join("staging")).map_err(message)?;
        let snapshot = match File::open(settings.support.join(CACHE)) {
            Ok(file) => {
                let mut cache = Vec::new();
                file.take(MAX_CACHE + 1)
                    .read_to_end(&mut cache)
                    .map_err(message)?;
                if cache.len() as u64 > MAX_CACHE {
                    return Err("The saved Registry checkpoint exceeds the size limit.".into());
                }
                let wire: Wire = serde_json::from_slice(&cache)
                    .map_err(|_| "The saved Registry checkpoint is unreadable.")?;
                Some(trust.verify(&wire, None).map_err(|err| {
                    format!("The saved Registry checkpoint cannot be verified. {err}")
                })?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(message(error)),
        };
        Ok(Self {
            settings,
            trust,
            snapshot,
            verified_at: None,
            inventory: None,
        })
    }

    fn accept(&mut self, wire: Wire) -> Result<(), String> {
        let next = self.trust.verify(&wire, self.snapshot.as_ref())?;
        if self
            .snapshot
            .as_ref()
            .is_none_or(|last| last.revision != next.revision)
        {
            let mut temp =
                tempfile::NamedTempFile::new_in(&self.settings.support).map_err(message)?;
            serde_json::to_writer(temp.as_file_mut(), &wire).map_err(message)?;
            temp.as_file().sync_all().map_err(message)?;
            temp.persist(self.settings.support.join(CACHE))
                .map_err(message)?;
        }
        self.snapshot = Some(next);
        self.verified_at = Some(Instant::now());
        Ok(())
    }

    fn versions_match(&self, release: &Release) -> bool {
        release.api_version == manifest::API
            && (release.game_versions.is_empty()
                || release
                    .game_versions
                    .iter()
                    .any(|version| version == horizon_core::VANILLA_VERSION))
            && (release.nclr_versions.is_empty()
                || self.settings.nclr_version.as_ref().is_some_and(|current| {
                    release
                        .nclr_versions
                        .iter()
                        .any(|version| version == current)
                }))
    }

    fn supports_device(&self, release: &Release) -> bool {
        (release.platforms.is_empty()
            || release.platforms.iter().any(|platform| {
                platform == &self.settings.platform
                    || self.settings.platform == "ipados" && platform == "ios"
            }))
            && release
                .wasm
                .as_ref()
                .is_none_or(|wasm| wasm.side != "server" && self.settings.wasm_standard_library)
    }

    fn installed<'a>(&'a self, project: &'a Project) -> Option<&'a LocalMod> {
        let mut matches = self.inventory.as_ref()?.by_id(&project.internal_id);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    fn available<'a>(
        &self,
        snapshot: &'a Snapshot,
        project: &'a Project,
    ) -> impl Iterator<Item = &'a Release> {
        project.versions.iter().filter(move |release| {
            self.supports_device(release)
                && release.available
                && !release.revoked
                && snapshot.revocation(&project.id, &release.version).is_none()
        })
    }

    fn summary(&self, snapshot: &Snapshot, project: &Project) -> Value {
        let installed = self.installed(project);
        let update = installed
            .and_then(|item| dependencies::parse_version(&item.manifest.version).ok())
            .and_then(|installed| {
                self.available(snapshot, project)
                    .filter(|release| release.channel == "stable")
                    .filter_map(|release| Version::parse(&release.version).ok())
                    .filter(|candidate| candidate.cmp_precedence(&installed).is_gt())
                    .max_by(Version::cmp_precedence)
            })
            .map(|version| version.to_string());
        json!({
            "id": project.id, "name": project.name, "summary": project.summary,
            "installed": installed.map(|item| item.manifest.version.as_str()),
            "compatible": self.available(snapshot, project).any(|release| self.versions_match(release)),
            "update": update,
        })
    }

    fn warnings(&self) -> Vec<Value> {
        let (Some(snapshot), Some(inventory)) = (&self.snapshot, &self.inventory) else {
            return Vec::new();
        };
        snapshot
            .projects
            .iter()
            .flat_map(|project| {
                inventory
                    .by_id(&project.internal_id)
                    .filter_map(move |item| {
                        let version = &item.manifest.version;
                        let reason = snapshot
                            .revocation(&project.id, version)
                            .map(|record| record.reason.as_str())
                            .or_else(|| {
                                project
                                    .release(version)
                                    .filter(|release| release.revoked)
                                    .map(|_| "Registry revocation")
                            });
                        reason.map(|reason| json!({
                    "id": project.id, "name": project.name, "version": version, "reason": reason,
                    "enabled": inventory.is_active(item),
                }))
                    })
            })
            .collect()
    }

    fn view(
        &self,
        query: &str,
        category: Option<&str>,
        compatible_only: bool,
        page: usize,
    ) -> Value {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return json!({"projects": [], "categories": [], "warnings": []});
        };
        let query = query
            .trim()
            .chars()
            .take(120)
            .collect::<String>()
            .to_lowercase();
        let mut projects: Vec<_> = snapshot
            .projects
            .iter()
            .filter(|project| {
                project.status == "published"
                    && !snapshot
                        .revoked
                        .iter()
                        .any(|entry| entry.project_id == project.id && entry.version.is_none())
                    && category.is_none_or(|category| {
                        project.category.as_deref() == Some(category)
                            || project.categories.iter().any(|id| id == category)
                    })
                    && (!compatible_only || self.available(snapshot, project).any(|release| self.versions_match(release)))
                    && (query.is_empty()
                        || [
                            project.id.as_str(),
                            &project.internal_id,
                            &project.name,
                            &project.summary,
                        ]
                        .into_iter()
                        .chain(project.tags.iter().map(String::as_str))
                        .chain(project.authors.iter().map(|author| author.name()))
                        .any(|value| value.to_lowercase().contains(&query)))
            })
            .collect();
        projects.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        let offset = page.saturating_mul(PAGE_SIZE);
        let results: Vec<_> = projects
            .iter()
            .skip(offset)
            .take(PAGE_SIZE)
            .map(|project| self.summary(snapshot, project))
            .collect();
        json!({
            "revision": snapshot.revision, "generatedAt": snapshot.generated_at,
            "projects": results, "categories": snapshot.categories,
            "game": horizon_core::VANILLA_VERSION, "api": manifest::API,
            "hasMore": projects.len() > offset.saturating_add(PAGE_SIZE), "warnings": self.warnings(),
            "registryIssues": snapshot.quarantined,
        })
    }

    fn project(&self, id: &str) -> Result<Value, String> {
        let snapshot = self
            .snapshot
            .as_ref()
            .ok_or("No verified Registry snapshot is available.")?;
        let project = snapshot
            .project(id)
            .ok_or("This project is absent from the verified Registry.")?;
        let installed = self
            .installed(project)
            .map(|item| item.manifest.version.as_str());
        let mut versions: Vec<_> = project.versions.iter().collect();
        versions.sort_by(|a, b| {
            b.published_at
                .cmp(&a.published_at)
                .then(b.version.cmp(&a.version))
        });
        let versions: Vec<_> = versions.iter().map(|release| {
            let revoked = snapshot.revocation(id, &release.version);
            json!({
                "version": release.version, "channel": release.channel, "sha256": release.file.sha256,
                "size": release.file.size, "publishedAt": release.published_at,
                "compatible": self.supports_device(release) && self.versions_match(release),
                "versionMismatch": !self.versions_match(release),
                "supportedDevice": self.supports_device(release),
                "available": project.available()
                    && release.available
                    && revoked.is_none()
                    && !release.revoked,
                "revocation": revoked.map(|entry| entry.reason.as_str()),
                "gameVersions": release.game_versions, "apiVersion": release.api_version,
                "platforms": release.platforms, "capabilities": release.capabilities, "changelog": release.changelog,
            })
        }).collect();
        Ok(json!({
            "id": project.id, "internalId": project.internal_id,
            "name": project.name, "summary": project.summary, "description": project.description,
            "authors": project.authors.iter().map(Author::name).collect::<Vec<_>>(),
            "license": project.license, "installed": installed, "versions": versions,
        }))
    }

    fn selection(
        &self,
        id: &str,
        version: &str,
        sha256: &str,
    ) -> Result<(&Snapshot, &Project, &Release), String> {
        let Some(snapshot) = self.snapshot.as_ref().filter(|_| {
            self.verified_at
                .is_some_and(|instant| instant.elapsed() <= INSTALL_FRESHNESS)
        }) else {
            return Err("Refresh the Registry successfully before installing.".into());
        };
        let project = snapshot
            .project(id)
            .filter(|project| project.available())
            .ok_or("This project is unavailable.")?;
        let release = project
            .release(version)
            .ok_or("This release is unavailable.")?;
        if let Some(record) = snapshot.revocation(id, version) {
            return Err(format!("This release was revoked. {}", record.reason));
        }
        if !release.available || release.revoked {
            return Err("This release is unavailable or revoked.".into());
        }
        if !self.supports_device(release) {
            return Err("This release is incompatible with this platform or WASM runtime.".into());
        }
        if release.file.sha256 != sha256 {
            return Err("The signed file changed. Review the release before trying again.".into());
        }
        Ok((snapshot, project, release))
    }

    fn check_installed(
        &self,
        project: &Project,
        expected_installed: Option<&str>,
    ) -> Result<(), String> {
        if self
            .installed(project)
            .map(|item| item.manifest.version.as_str())
            != expected_installed
        {
            return Err("The local mod changed. Review the release before trying again.".into());
        }
        Ok(())
    }

    fn check_relations(
        snapshot: &Snapshot,
        release: &Release,
        inventory: &Inventory,
    ) -> Result<(), String> {
        let affects_client =
            |relation: &&registry::Relation| relation.side.as_deref() != Some("server");
        let satisfies = |relation: &registry::Relation, include_revoked: bool| {
            let (internal_id, target) = match relation.project_id.as_deref() {
                Some(id) => {
                    let Some(target) = snapshot.project(id) else {
                        return false;
                    };
                    (target.internal_id.as_str(), Some(target))
                }
                None => {
                    let Some(id) = relation.internal_id.as_deref() else {
                        return false;
                    };
                    let target = snapshot
                        .projects
                        .iter()
                        .find(|project| project.internal_id == id);
                    (id, target)
                }
            };
            inventory.by_id(internal_id).any(|item| {
                let version = &item.manifest.version;
                inventory.is_active(item)
                    && dependencies::parse_version(version).is_ok_and(|v| {
                        relation
                            .version
                            .as_ref()
                            .unwrap_or(&VersionReq::STAR)
                            .matches(&v)
                    })
                    && (include_revoked
                        || (!snapshot.revoked.iter().any(|entry| {
                            (entry.internal_id.as_deref() == Some(internal_id)
                                || target.is_some_and(|project| entry.project_id == project.id))
                                && entry.version.as_deref().is_none_or(|v| v == version)
                        }) && !target
                            .and_then(|project| project.release(version))
                            .is_some_and(|release| release.revoked)))
            })
        };
        for relationship in release.dependencies.iter().filter(affects_client) {
            if relationship.kind.as_deref() != Some("optional") && !satisfies(relationship, false) {
                return Err(format!(
                    "Install and enable the required mod {} first.",
                    relationship.label()
                ));
            }
        }
        for relationship in release.conflicts.iter().filter(affects_client) {
            if relationship.kind.as_deref() != Some("discouraged") && satisfies(relationship, true)
            {
                return Err(format!(
                    "Disable the incompatible mod {} before installing.",
                    relationship.label()
                ));
            }
        }
        Ok(())
    }

    fn staging(&self, stage: &Path) -> Result<(), String> {
        let folder = fs::canonicalize(self.settings.support.join("staging")).map_err(message)?;
        let parent = stage
            .parent()
            .ok_or("Missing download staging directory.")?;
        if fs::canonicalize(parent).map_err(message)? != folder {
            return Err("The download is outside the private staging directory.".into());
        }
        Ok(())
    }

    fn execute(&mut self, request: Command) -> Result<Value, String> {
        match request {
            Command::Root => {
                self.verified_at = None;
                Ok(json!({"url": self.trust.root_url(), "limit": registry::MAX_ROOT}))
            }
            Command::Targets { envelope } => {
                self.verified_at = None;
                if let Some(targets) = self.trust.targets(&envelope, self.snapshot.as_ref())? {
                    serde_json::to_value(targets).map_err(message)
                } else {
                    self.verified_at = Some(Instant::now());
                    Ok(json!({"unchanged": true}))
                }
            }
            Command::Accept {
                envelope,
                catalog,
                revocations,
            } => {
                self.accept(Wire {
                    envelope,
                    catalog,
                    revocations,
                })?;
                Ok(json!({}))
            }
            Command::Inventory => {
                let inventory = Inventory::scan(&self.settings.game_home)?;
                let (names, ids): (Vec<_>, Vec<_>) = inventory.items.iter().filter_map(|item| {
                    let manifest = &item.manifest;
                    let mismatch = manifest.api != manifest::API
                        || self.snapshot.as_ref().is_some_and(|snapshot| {
                            snapshot.projects.iter().any(|project| {
                                project.internal_id == manifest.id
                                    && project.release(&manifest.version).is_some_and(|release| {
                                        !self.versions_match(release)
                                    })
                            })
                        });
                    if !mismatch { return None; }
                    Some((item.path.file_name()?.to_str()?, &manifest.id))
                }).unzip();
                let result = json!({"versionMismatches": names, "versionMismatchIds": ids});
                self.inventory = Some(inventory);
                Ok(result)
            }
            Command::View {
                query,
                category,
                compatible_only,
                page,
            } => Ok(self.view(&query, category.as_deref(), compatible_only, page)),
            Command::Project { id } => self.project(&id),
            Command::Warnings => Ok(json!({"items": self.warnings()})),
            Command::Plan {
                id,
                version,
                sha256,
                installed,
            } => {
                let (snapshot, project, release) = self.selection(&id, &version, &sha256)?;
                self.check_installed(project, installed.as_deref())?;
                let inventory = self
                    .inventory
                    .as_ref()
                    .ok_or("Read the local mod inventory first.")?;
                Self::check_relations(snapshot, release, inventory)?;
                let urls: Vec<_> = std::iter::once(&release.file.url)
                    .chain(release.file.mirrors.iter().map(|mirror| &mirror.url))
                    .collect();
                Ok(json!({"urls": urls, "size": release.file.size}))
            }
            Command::VerifyDownload {
                id,
                version,
                sha256,
                installed,
                staging,
            } => {
                self.staging(&staging)?;
                let (_, project, release) = self.selection(&id, &version, &sha256)?;
                self.check_installed(project, installed.as_deref())?;
                package::verify_download(&staging, release)?;
                Ok(json!({}))
            }
            Command::Install {
                id,
                version,
                sha256,
                installed,
                staging,
            } => {
                self.staging(&staging)?;
                let (snapshot, project, release) = self.selection(&id, &version, &sha256)?;
                // The installer scans and checks the expected installed version with the lock held.
                package::install(
                    &self.settings.game_home,
                    &staging,
                    project,
                    release,
                    installed.as_deref(),
                    |inventory| Self::check_relations(snapshot, release, inventory),
                )?;
                let enabled = mod_list::ModList::load(&self.settings.game_home)
                    .enabled
                    .contains(&project.internal_id);
                self.inventory = Inventory::scan(&self.settings.game_home).ok();
                Ok(json!({"enabled": enabled}))
            }
        }
    }
}

// The launcher owns the opaque handle and queues every call on a single serial queue.
unsafe fn utf8<'a>(pointer: *const c_char) -> Result<&'a str, String> {
    if pointer.is_null() {
        return Err("Missing launcher input.".into());
    }
    unsafe { CStr::from_ptr(pointer) }.to_str().map_err(message)
}

fn encode(value: Value) -> *mut c_char {
    CString::new(value.to_string())
        .expect("JSON escapes NUL")
        .into_raw()
}

/// # Safety
/// settings is a NUL-terminated UTF-8 string. error, when supplied, points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_open(
    settings: *const c_char,
    error: *mut *mut c_char,
) -> *mut Client {
    let outcome = unsafe { utf8(settings) }
        .and_then(|settings| serde_json::from_str(settings).map_err(message))
        .and_then(Client::open);
    match outcome {
        Ok(client) => Box::into_raw(Box::new(client)),
        Err(err) => {
            if !error.is_null() {
                unsafe {
                    *error = encode(json!({"error": err}));
                }
            }
            ptr::null_mut()
        }
    }
}

/// # Safety
/// client is a live handle with exclusive access. request is a NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_call(
    client: *mut Client,
    request: *const c_char,
) -> *mut c_char {
    let outcome = unsafe { utf8(request) }
        .and_then(|request| serde_json::from_str(request).map_err(message))
        .and_then(|request| {
            unsafe { client.as_mut() }
                .ok_or("Registry client is unavailable.".into())
                .and_then(|client| client.execute(request))
        });
    encode(match outcome {
        Ok(value) => json!({"value": value}),
        Err(error) => json!({"error": error}),
    })
}

/// # Safety
/// link is a NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_link(link: *const c_char) -> *mut c_char {
    let parsed = unsafe { utf8(link) }.ok().and_then(registry::parse_link);
    parsed.map_or(ptr::null_mut(), |link| encode(json!(link)))
}

/// # Safety
/// Both URL inputs are NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_asset_redirect(
    original: *const c_char,
    target: *const c_char,
) -> bool {
    match (unsafe { utf8(original) }, unsafe { utf8(target) }) {
        (Ok(original), Ok(target)) => registry::asset_redirect_allowed(original, target),
        _ => false,
    }
}

/// # Safety
/// path is a NUL-terminated UTF-8 path to a downloaded resource archive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_validate_archive(path: *const c_char) -> *mut c_char {
    let outcome =
        unsafe { utf8(path) }.and_then(|path| package::validate_resource_archive(Path::new(path)));
    encode(match outcome {
        Ok(()) => json!({"value": {}}),
        Err(error) => json!({"error": error}),
    })
}

/// Reads local package metadata without requiring a community connection.
pub fn local_mod_manifest(path: &Path) -> Option<manifest::Manifest> {
    package::read_manifest(path)
}

/// # Safety
/// text is a result allocated by the community Rust bridge or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nclr_community_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[cfg(test)]
mod tests;
