use crate::registry::{MAX_PACKAGE, Project, Release, message};
use horizon_mod_package::{
    Manifest, Package,
    dependencies::{self, Overrides},
    install_lock::try_lock_home,
    manifest::{MANIFEST, Side, WASM},
    mod_list::{self, ModList},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_ENTRIES: usize = 8192;
const MAX_EXPANDED: u64 = 2 << 30;
const MAX_MANIFEST: u64 = 1 << 20;
const MAX_LOCAL_PACKAGE: u64 = 256 << 20;
const MAX_INSTALLED: usize = 256;
const MAX_RESOURCE_ARCHIVE: u64 = 1 << 30;
const MAX_RESOURCE_ENTRIES: usize = 65_536;
const MAX_RESOURCE_EXPANDED: u64 = 2 << 30;
const MAX_RESOURCE_ENTRY: u64 = 512 << 20;

pub struct LocalMod {
    pub path: PathBuf,
    pub manifest: Manifest,
}

pub struct Inventory {
    pub items: Vec<LocalMod>,
    pub enabled: std::collections::BTreeSet<String>,
}

impl Inventory {
    pub fn scan(home: &Path) -> Result<Self, String> {
        let profile = mod_list::java_native_profile();
        let mut items = Vec::new();
        let mut remaining = MAX_ENTRIES;
        let normal = home.join(mod_list::DIR);
        let mut folders = vec![normal.clone()];
        if let Some(profile) = profile {
            folders.push(profile.directory(home));
            if profile == mod_list::JavaProfile::V26_3 {
                folders.push(home.join(mod_list::JAVA_DIR));
            }
        }
        for folder in folders {
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(message(err)),
            };
            for entry in entries {
                if remaining == 0 {
                    return Err("The local mods directory exceeds the browse limit.".into());
                }
                remaining -= 1;
                let path = entry.map_err(message)?.path();
                let Some(manifest) = read_manifest(&path) else {
                    continue;
                };
                if let Some(target) = mod_list::jar_version(&manifest) {
                    if Some(target) != profile
                        || (target != mod_list::JavaProfile::V26_3 && folder != target.directory(home))
                    {
                        continue;
                    }
                } else if folder != normal {
                    continue;
                }
                if items.len() >= MAX_INSTALLED {
                    return Err("The local mods directory exceeds the installed-mod limit.".into());
                }
                items.push(LocalMod { path, manifest });
            }
        }
        Ok(Self {
            items,
            enabled: ModList::load(home).enabled,
        })
    }

    pub fn by_id<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a LocalMod> + 'a {
        self.items.iter().filter(move |item| item.manifest.id == id)
    }

    pub fn is_active(&self, item: &LocalMod) -> bool {
        item.manifest.native.is_none()
            && item.manifest.side != Side::Server
            && self.enabled.contains(&item.manifest.id)
    }
}

pub fn read_manifest(path: &Path) -> Option<Manifest> {
    let metadata = path.symlink_metadata().ok()?;
    let text = if metadata.is_dir() {
        let manifest = path.join(MANIFEST);
        let file = regular_file(&manifest, MAX_MANIFEST).ok()?;
        let mut text = String::new();
        file.take(MAX_MANIFEST + 1).read_to_string(&mut text).ok()?;
        text
    } else if metadata.is_file()
        && metadata.len() <= MAX_LOCAL_PACKAGE
        && path.extension().is_some_and(|ext| ext == "hmod")
    {
        String::from_utf8(Package::entry(path, MANIFEST, MAX_MANIFEST).ok()??).ok()?
    } else {
        return None;
    };
    Manifest::parse(&text).ok()
}

fn regular_file(path: &Path, cap: u64) -> Result<File, String> {
    let metadata = path.symlink_metadata().map_err(message)?;
    if !metadata.is_file() || metadata.len() > cap {
        return Err("The file must be a regular file within the size limit.".into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(message)?;
    let metadata = file.metadata().map_err(message)?;
    if !metadata.is_file() || metadata.len() > cap {
        return Err("The file must be a regular file within the size limit.".into());
    }
    Ok(file)
}

fn digest(input: impl Read, size: u64, output: impl Write) -> Result<String, String> {
    struct HashWriter<W>(Sha256, W);
    impl<W: Write> Write for HashWriter<W> {
        fn write(&mut self, block: &[u8]) -> io::Result<usize> {
            self.1.write_all(block)?;
            self.0.update(block);
            Ok(block.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.1.flush()
        }
    }
    let mut writer = HashWriter(Sha256::new(), output);
    if io::copy(&mut input.take(size + 1), &mut writer).map_err(message)? != size {
        return Err("The package size differs from its signed Registry entry.".into());
    }
    Ok(format!("{:x}", writer.0.finalize()))
}

pub fn verify_download(stage: &Path, release: &Release) -> Result<(), String> {
    let source = regular_file(stage, release.file.size)?;
    if digest(source, release.file.size, io::sink())? != release.file.sha256 {
        return Err("The download failed its signed SHA-256 check.".into());
    }
    Ok(())
}

/// Inspect and fully stream a resource-pack archive without extracting it.
/// The game consumes the archive in place, so the launcher never writes entries
/// from an untrusted archive into its Documents tree.
pub fn validate_resource_archive(path: &Path) -> Result<(), String> {
    let file = regular_file(path, MAX_RESOURCE_ARCHIVE)?;
    let mut archive = zip::ZipArchive::new(file).map_err(message)?;
    if archive.is_empty() || archive.len() > MAX_RESOURCE_ENTRIES {
        return Err("The resource archive has an unsupported entry count.".into());
    }
    let mut names = HashSet::new();
    let mut expanded = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(message)?;
        let is_dir = entry.is_dir();
        let name = entry.name().map_err(message)?;
        let name = name.as_ref();
        let normalized = if is_dir {
            name.trim_end_matches('/')
        } else {
            name
        };
        let mode = entry.unix_mode().unwrap_or(0) & 0o170000;
        if normalized.is_empty()
            || normalized.len() > 1024
            || normalized.contains(['\\', ':', '\0'])
            || normalized
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            || entry.enclosed_name().is_none()
            || !names.insert(normalized.to_owned())
            || entry.encrypted()
            || if is_dir {
                !matches!(mode, 0 | 0o040000)
            } else {
                !matches!(mode, 0 | 0o100000)
            }
            || entry.size() > MAX_RESOURCE_ENTRY
        {
            return Err("The resource archive contains an unsafe or oversized entry.".into());
        }
        let expected = entry.size();
        let mut actual = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let count = entry.read(&mut buffer).map_err(message)? as u64;
            if count == 0 {
                break;
            }
            actual = actual.saturating_add(count);
            expanded = expanded.saturating_add(count);
            if actual > MAX_RESOURCE_ENTRY || expanded > MAX_RESOURCE_EXPANDED {
                return Err("The expanded resource archive exceeds the allowed size.".into());
            }
        }
        if actual != expected {
            return Err("The resource archive entry size is inconsistent.".into());
        }
    }
    Ok(())
}

fn archive_manifest(file: &mut File) -> Result<Manifest, String> {
    file.seek(SeekFrom::Start(0)).map_err(message)?;
    let mut archive = zip::ZipArchive::new(file).map_err(message)?;
    if archive.is_empty() || archive.len() > MAX_ENTRIES {
        return Err("The .hmod archive has an unsupported entry count.".into());
    }
    let mut names = HashSet::new();
    let mut expanded = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(message)?;
        let is_dir = entry.is_dir();
        let name = entry.name().map_err(message)?;
        let normalized = if is_dir {
            name.trim_end_matches('/')
        } else {
            name.as_ref()
        };
        let mode = entry.unix_mode().unwrap_or(0) & 0o170000;
        if normalized.len() > 1024
            || normalized.contains(['\\', ':', '\0'])
            || normalized
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            || entry.enclosed_name().is_none()
            || !names.insert(normalized.to_owned())
            || entry.encrypted()
            || if is_dir {
                !matches!(mode, 0 | 0o040000)
            } else {
                !matches!(mode, 0 | 0o100000)
            }
        {
            return Err("The .hmod archive contains an unsafe or duplicate entry.".into());
        }
        let limit = match normalized {
            MANIFEST => MAX_MANIFEST,
            WASM => horizon_mod_package::manifest::MAX_WASM,
            _ => MAX_PACKAGE,
        };
        expanded = expanded.saturating_add(entry.size());
        if entry.size() > limit || expanded > MAX_EXPANDED {
            return Err("The expanded .hmod exceeds the allowed size.".into());
        }
    }
    Package::read_zip(&mut archive).map(|package| package.manifest)
}

fn match_manifest(manifest: &Manifest, project: &Project, release: &Release) -> Result<(), String> {
    let side = serde_json::to_value(manifest.side).map_err(message)?;
    let capabilities = serde_json::to_value(&manifest.capabilities).map_err(message)?;
    let capabilities: Vec<String> = serde_json::from_value(capabilities).map_err(message)?;
    let code_matches = match (&manifest.wasm, &release.wasm) {
        (Some(actual), Some(expected)) => {
            actual.sha512() == expected.sha512
                && actual.toolchain() == expected.toolchain
                && actual.built_with() == expected.built_with.as_deref()
                && actual.linked() == &expected.linked
                && manifest.wasm_memory_mib == expected.memory_mib
                && side.as_str() == Some(&expected.side)
        }
        (None, None) => true,
        _ => false,
    };
    if manifest.id != project.internal_id
        || manifest.version != release.version
        || manifest.api != release.api_version
        || manifest.native.is_some()
        || manifest.side == Side::Server
        || !code_matches
        || capabilities.iter().collect::<HashSet<_>>() != release.capabilities.iter().collect()
    {
        return Err(
            "The Horizon manifest does not match the signed Registry entry for this device.".into(),
        );
    }
    Ok(())
}

fn require_trusted_existing(
    dest: &Path,
    project: &Project,
    installed: &LocalMod,
) -> Result<(), String> {
    if installed.path != dest {
        return Err("A local package already uses this mod ID under a different filename.".into());
    }
    let old = project
        .release(&installed.manifest.version)
        .ok_or("The existing local mod is outside the signed Registry history.")?;
    let source = regular_file(dest, old.file.size)?;
    if digest(source, old.file.size, io::sink())? != old.file.sha256 {
        return Err("The existing local mod differs from the Registry file and was kept.".into());
    }
    Ok(())
}

pub fn install(
    home: &Path,
    stage: &Path,
    project: &Project,
    release: &Release,
    expected_installed: Option<&str>,
    check_relations: impl FnOnce(&Inventory) -> Result<(), String>,
) -> Result<(), String> {
    let _lock = try_lock_home(home).ok_or("The Horizon mod directory is busy.")?;
    let inventory = Inventory::scan(home)?;
    check_relations(&inventory)?;
    let dir = home.join(mod_list::DIR);
    fs::create_dir_all(&dir).map_err(message)?;
    if !dir.symlink_metadata().map_err(message)?.is_dir() {
        return Err("The Horizon mod directory is not a regular directory.".into());
    }
    let dest = dir.join(format!("{}.hmod", project.internal_id));
    let existing: Vec<_> = inventory.by_id(&project.internal_id).collect();
    let replace = match existing.as_slice() {
        [] if expected_installed.is_none() => None,
        [item] if expected_installed == Some(item.manifest.version.as_str()) => Some(*item),
        _ => return Err("The installed version changed or the mod ID is duplicated. Review the selection again.".into()),
    };

    let source = regular_file(stage, release.file.size)?;
    let mut temp = NamedTempFile::new_in(&dir).map_err(message)?;
    if digest(source, release.file.size, temp.as_file_mut())? != release.file.sha256 {
        return Err("The staged .hmod failed its signed SHA-256 check.".into());
    }
    let manifest = archive_manifest(temp.as_file_mut())?;
    match_manifest(&manifest, project, release)?;

    // Let Horizon check both directions of conflicts and dependencies against the enabled client set.
    let active: Vec<_> = inventory
        .items
        .iter()
        .filter(|item| item.manifest.id != manifest.id && inventory.is_active(item))
        .map(|item| &item.manifest)
        .chain(std::iter::once(&manifest))
        .collect();
    dependencies::resolve_manifests(&active, Side::Client, &Overrides::default())
        .map_err(message)?;
    if let Some(wasm) = &manifest.wasm {
        for (id, expected_hash) in wasm.linked().iter().filter(|(id, _)| id.as_str() != "std") {
            let present = active.iter().any(|mod_| {
                mod_.id == *id
                    && mod_
                        .wasm
                        .as_ref()
                        .is_some_and(|declared| declared.sha512() == expected_hash)
            });
            if !present {
                return Err(format!(
                    "Horizon requires the matching linked WASM package for {id}."
                ));
            }
        }
    }

    temp.as_file().sync_all().map_err(message)?;
    if let Some(existing) = replace {
        require_trusted_existing(&dest, project, existing)?;
        temp.persist(&dest).map_err(message)?;
    } else {
        temp.persist_noclobber(&dest).map_err(message)?;
    }
    Ok(())
}

#[cfg(test)]
pub fn test_archive(manifest: &str) -> Vec<u8> {
    Package::write_files(manifest, &[]).unwrap()
}
