//! Bounded virtual filesystem for guest `java.nio.file` calls. Without a
//! host root every file lives in memory for the current runtime. A host may
//! provide a sandbox root; only `config/` and `game/` paths are reachable and
//! symlinks or parent traversal are rejected.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_system_time() -> Option<SystemTime> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(SystemTime::now())
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

pub const MAX_FILE: usize = 1024 * 1024;
pub const MAX_FILES: usize = 4096;
pub const MAX_WATCHES: usize = 64;
pub const MAX_WATCH_EVENTS: usize = 256;
pub const MAX_XATTR: usize = MAX_FILE;
pub const MAX_XATTRS: usize = 64;

#[derive(Clone, Debug)]
pub struct FsMetadata {
    pub is_file: bool,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub permissions: u16,
    pub owner: String,
    pub group: String,
    pub readonly: bool,
    pub hidden: bool,
    pub archive: bool,
    pub system: bool,
    pub file_key: String,
}

impl FsMetadata {
    fn file(size: u64, file_key: String) -> Self {
        let now = now_system_time();
        Self {
            is_file: true,
            is_dir: false,
            is_symlink: false,
            size,
            modified: now,
            accessed: now,
            created: now,
            permissions: 0o644,
            owner: "owner".into(),
            group: "group".into(),
            readonly: false,
            hidden: false,
            archive: false,
            system: false,
            file_key,
        }
    }

    fn dir(file_key: String) -> Self {
        let now = now_system_time();
        Self {
            is_file: false,
            is_dir: true,
            is_symlink: false,
            size: 0,
            modified: now,
            accessed: now,
            created: now,
            permissions: 0o755,
            owner: "owner".into(),
            group: "group".into(),
            readonly: false,
            hidden: false,
            archive: false,
            system: false,
            file_key,
        }
    }

    fn symlink(target: &str, file_key: String) -> Self {
        let now = now_system_time();
        Self {
            is_file: false,
            is_dir: false,
            is_symlink: true,
            size: target.len() as u64,
            modified: now,
            accessed: now,
            created: now,
            permissions: 0o777,
            owner: "owner".into(),
            group: "group".into(),
            readonly: false,
            hidden: false,
            archive: false,
            system: false,
            file_key,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub truncate: bool,
    pub create: bool,
    pub create_new: bool,
    pub delete_on_close: bool,
    pub sync: bool,
    pub dsync: bool,
    pub sparse: bool,
}

#[derive(Clone, Debug)]
pub struct WatchEntry {
    pub name: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub fingerprint: u64,
}

#[derive(Clone, Default)]
pub struct VirtualFs {
    root: Option<PathBuf>,
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    symlinks: BTreeMap<String, String>,
    meta: BTreeMap<String, FsMetadata>,
    xattrs: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    temp_counter: u64,
}

impl VirtualFs {
    pub fn sandboxed(root: PathBuf) -> Self {
        Self {
            root: Some(root),
            ..Self::default()
        }
    }

    pub fn normalize(path: &str) -> Option<String> {
        if path.len() > 1024 || path.contains('\0') || path.contains('\\') {
            return None;
        }
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                other => {
                    if other.len() > 255 {
                        return None;
                    }
                    parts.push(other);
                }
            }
        }
        if parts.is_empty() {
            return None;
        }
        let normalized = parts.join("/");
        if !matches!(parts.first().copied(), Some("config" | "game")) {
            return None;
        }
        Some(normalized)
    }

    fn real(&self, path: &str) -> Result<Option<PathBuf>, String> {
        self.real_entry(path, false)
    }

    fn real_entry(&self, path: &str, allow_final_symlink: bool) -> Result<Option<PathBuf>, String> {
        let Some(root) = &self.root else {
            return Ok(None);
        };
        let parts: Vec<&str> = path.split('/').collect();
        let mut current = root.clone();
        for (index, part) in parts.iter().enumerate() {
            current.push(part);
            let last = index + 1 == parts.len();
            match std::fs::symlink_metadata(&current) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    if last && allow_final_symlink {
                        return Ok(Some(current));
                    }
                    return Err("symlink path".into());
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(Some(current))
    }

    fn parent_dirs(path: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut current = String::new();
        for part in path.split('/') {
            if !current.is_empty() {
                out.push(current.clone());
            }
            if current.is_empty() {
                current.push_str(part);
            } else {
                current.push('/');
                current.push_str(part);
            }
        }
        out
    }

    fn parent_is_dir(&self, path: &str) -> bool {
        match path.rsplit_once('/') {
            Some((parent, _)) => self.is_dir(parent),
            None => true,
        }
    }

    fn real_metadata(path: &Path, follow: bool) -> Result<FsMetadata, String> {
        let meta = if follow {
            std::fs::metadata(path)
        } else {
            std::fs::symlink_metadata(path)
        }
        .map_err(|e| e.to_string())?;
        let file_type = meta.file_type();
        #[cfg(unix)]
        let permissions = {
            use std::os::unix::fs::PermissionsExt;
            (meta.permissions().mode() & 0o7777) as u16
        };
        #[cfg(not(unix))]
        let permissions = if meta.permissions().readonly() { 0o444 } else { 0o644 };
        #[cfg(unix)]
        let (owner, group, file_key) = {
            use std::os::unix::fs::MetadataExt;
            (
                format!("uid:{}", meta.uid()),
                format!("gid:{}", meta.gid()),
                format!("{}:{}", meta.dev(), meta.ino()),
            )
        };
        #[cfg(not(unix))]
        let (owner, group, file_key) = (
            "owner".to_owned(),
            "group".to_owned(),
            path.to_string_lossy().into_owned(),
        );
        let hidden = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.'));
        Ok(FsMetadata {
            is_file: file_type.is_file(),
            is_dir: file_type.is_dir(),
            is_symlink: file_type.is_symlink(),
            size: meta.len(),
            modified: meta.modified().ok(),
            accessed: meta.accessed().ok(),
            created: meta.created().ok(),
            permissions,
            owner,
            group,
            readonly: permissions & 0o222 == 0,
            hidden,
            archive: false,
            system: false,
            file_key,
        })
    }

    fn memory_metadata(&self, path: &str) -> Option<FsMetadata> {
        if let Some(target) = self.symlinks.get(path) {
            return Some(FsMetadata::symlink(
                target,
                format!("mem:{}", path.len()),
            ));
        }
        if let Some(data) = self.files.get(path) {
            let mut meta = self
                .meta
                .get(path)
                .cloned()
                .unwrap_or_else(|| FsMetadata::file(data.len() as u64, format!("mem:{path}")));
            meta.is_file = true;
            meta.is_dir = false;
            meta.is_symlink = false;
            meta.size = data.len() as u64;
            return Some(meta);
        }
        if self.dirs.contains(path) {
            let mut meta = self
                .meta
                .get(path)
                .cloned()
                .unwrap_or_else(|| FsMetadata::dir(format!("mem:{path}")));
            meta.is_file = false;
            meta.is_dir = true;
            meta.is_symlink = false;
            return Some(meta);
        }
        let prefix = format!("{path}/");
        if self.files.keys().any(|key| key.starts_with(&prefix))
            || self.dirs.iter().any(|key| key.starts_with(&prefix))
            || self.symlinks.keys().any(|key| key.starts_with(&prefix))
        {
            return Some(FsMetadata::dir(format!("mem:{path}")));
        }
        None
    }

    pub fn metadata(&self, path: &str, follow: bool) -> Result<Option<FsMetadata>, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real_entry(&path, !follow)? {
            return match std::fs::symlink_metadata(&real) {
                Ok(meta) if meta.file_type().is_symlink() && follow => {
                    Err("symlink path".into())
                }
                Ok(_) => Ok(Some(Self::real_metadata(&real, follow)?)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            };
        }
        if follow && self.symlinks.contains_key(&path) {
            return Err("symlink path".into());
        }
        Ok(self.memory_metadata(&path))
    }

    pub fn exists(&self, path: &str) -> bool {
        self.metadata(path, true).ok().flatten().is_some()
    }

    pub fn is_file(&self, path: &str) -> bool {
        self.metadata(path, true)
            .ok()
            .flatten()
            .is_some_and(|meta| meta.is_file)
    }

    pub fn is_dir(&self, path: &str) -> bool {
        self.metadata(path, true)
            .ok()
            .flatten()
            .is_some_and(|meta| meta.is_dir)
    }

    pub fn is_symlink(&self, path: &str) -> bool {
        self.metadata(path, false)
            .ok()
            .flatten()
            .is_some_and(|meta| meta.is_symlink)
    }

    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            return match std::fs::read(real) {
                Ok(data) if data.len() <= MAX_FILE => Ok(Some(data)),
                Ok(_) => Err("file too large".into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            };
        }
        if self.symlinks.contains_key(&path) {
            return Err("symlink path".into());
        }
        Ok(self.files.get(&path).cloned())
    }

    pub fn read_range(&self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        let data = self.read(path)?.unwrap_or_default();
        let start = usize::try_from(offset).map_err(|_| "offset overflow")?;
        if start > data.len() {
            return Ok(Vec::new());
        }
        let end = start.saturating_add(len).min(data.len());
        Ok(data[start..end].to_vec())
    }

    pub fn write(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if data.len() > MAX_FILE {
            return Err("file too large".into());
        }
        if let Some(real) = self.real(&path)? {
            if let Some(parent) = real.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            return std::fs::write(real, data).map_err(|e| e.to_string());
        }
        if self.symlinks.contains_key(&path) {
            return Err("symlink path".into());
        }
        if self.memory_metadata(&path).is_some_and(|meta| meta.is_dir) {
            return Err("is a directory".into());
        }
        if !self.files.contains_key(&path) && self.files.len() >= MAX_FILES {
            return Err("file limit".into());
        }
        let parents = Self::parent_dirs(&path);
        for dir in &parents {
            if self.files.contains_key(dir)
                || self.symlinks.contains_key(dir)
                || self.meta.get(dir).is_some_and(|meta| meta.is_file)
            {
                return Err("not a directory".into());
            }
        }
        for dir in parents {
            self.dirs.insert(dir.clone());
            self.meta
                .entry(dir)
                .or_insert_with(|| FsMetadata::dir(format!("mem:{path}")));
        }
        let now = now_system_time();
        let meta = self
            .meta
            .entry(path.clone())
            .or_insert_with(|| FsMetadata::file(data.len() as u64, format!("mem:{path}")));
        meta.is_file = true;
        meta.is_dir = false;
        meta.is_symlink = false;
        meta.size = data.len() as u64;
        meta.modified = now;
        meta.accessed = now;
        self.files.insert(path, data.to_vec());
        Ok(())
    }

    pub fn write_range(
        &mut self,
        path: &str,
        offset: u64,
        data: &[u8],
        append: bool,
    ) -> Result<usize, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if data.is_empty() {
            return Ok(0);
        }
        let mut existing = self.read(&path)?.unwrap_or_default();
        let start = if append {
            existing.len()
        } else {
            usize::try_from(offset).map_err(|_| "offset overflow")?
        };
        let end = start
            .checked_add(data.len())
            .ok_or("file offset overflow")?;
        if end > MAX_FILE {
            return Err("file too large".into());
        }
        if existing.len() < end {
            existing.resize(end, 0);
        }
        existing[start..end].copy_from_slice(data);
        self.write(&path, &existing)?;
        Ok(data.len())
    }

    pub fn write_with_options(
        &mut self,
        path: &str,
        data: &[u8],
        options: &OpenOptions,
    ) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        let exists = self.exists(&path);
        if options.create_new && exists {
            return Err("file exists".into());
        }
        if !exists && !options.create && !options.create_new {
            return Err("no such file".into());
        }
        if options.append {
            let mut existing = self.read(&path)?.unwrap_or_default();
            if existing.len() + data.len() > MAX_FILE {
                return Err("file too large".into());
            }
            existing.extend_from_slice(data);
            return self.write(&path, &existing);
        }
        if options.truncate || !exists {
            return self.write(&path, data);
        }
        self.write_range(&path, 0, data, false).map(|_| ())
    }

    pub fn create_file(&mut self, path: &str) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if self.exists(&path) || self.is_symlink(&path) {
            return Err("file exists".into());
        }
        if let Some(real) = self.real(&path)? {
            if let Some(parent) = real.parent() {
                if !parent.is_dir() {
                    return Err("no such file".into());
                }
            }
            return std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(real)
                .map(|_| ())
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::AlreadyExists => "file exists".to_owned(),
                    std::io::ErrorKind::NotFound => "no such file".to_owned(),
                    _ => e.to_string(),
                });
        }
        if let Some(parent) = path.rsplit_once('/').map(|(p, _)| p) {
            if !self.is_dir(parent) {
                return Err("no such file".into());
            }
        }
        if self.files.len() >= MAX_FILES {
            return Err("file limit".into());
        }
        let now = now_system_time();
        self.files.insert(path.clone(), Vec::new());
        let mut meta = FsMetadata::file(0, format!("mem:{path}"));
        meta.modified = now;
        meta.accessed = now;
        self.meta.insert(path, meta);
        Ok(())
    }

    pub fn create_dir_all(&mut self, path: &str) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            return std::fs::create_dir_all(real).map_err(|e| e.to_string());
        }
        if self.files.contains_key(&path) || self.symlinks.contains_key(&path) {
            return Err("not a directory".into());
        }
        let parents = Self::parent_dirs(&path);
        for dir in &parents {
            if self.files.contains_key(dir)
                || self.symlinks.contains_key(dir)
                || self.meta.get(dir).is_some_and(|meta| meta.is_file)
            {
                return Err("not a directory".into());
            }
        }
        for dir in parents {
            self.dirs.insert(dir.clone());
            self.meta
                .entry(dir)
                .or_insert_with(|| FsMetadata::dir(format!("mem:{path}")));
        }
        self.dirs.insert(path.clone());
        let key = format!("mem:{path}");
        self.meta
            .entry(path)
            .or_insert_with(|| FsMetadata::dir(key));
        Ok(())
    }

    pub fn create_directory(&mut self, path: &str) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if self.exists(&path) || self.is_symlink(&path) {
            return Err("file exists".into());
        }
        if let Some(real) = self.real(&path)? {
            if let Some(parent) = real.parent() {
                if !parent.is_dir() {
                    return Err("no such file".into());
                }
            }
            return std::fs::create_dir(real).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => "file exists".to_owned(),
                std::io::ErrorKind::NotFound => "no such file".to_owned(),
                _ => e.to_string(),
            });
        }
        if let Some(parent) = path.rsplit_once('/').map(|(p, _)| p) {
            if !self.is_dir(parent) {
                return Err("no such file".into());
            }
        }
        self.dirs.insert(path.clone());
        let key = format!("mem:{path}");
        self.meta
            .entry(path)
            .or_insert_with(|| FsMetadata::dir(key));
        Ok(())
    }

    pub fn create_temp_file(
        &mut self,
        dir: &str,
        prefix: &str,
        suffix: &str,
    ) -> Result<String, String> {
        let Some(dir) = Self::normalize(dir) else {
            return Err("invalid path".into());
        };
        if !self.exists(&dir) {
            return Err("no such file".into());
        }
        if !self.is_dir(&dir) {
            return Err("not a directory".into());
        }
        let prefix = prefix.chars().take(64).collect::<String>();
        let suffix = suffix.chars().take(64).collect::<String>();
        for _ in 0..64 {
            self.temp_counter = self.temp_counter.wrapping_add(1);
            let name = format!("{prefix}{}{suffix}", self.temp_counter);
            let path = format!("{dir}/{name}");
            if !self.exists(&path) {
                self.create_file(&path)?;
                return Ok(path);
            }
        }
        Err("temp file limit".into())
    }

    pub fn create_temp_dir(
        &mut self,
        dir: &str,
        prefix: &str,
    ) -> Result<String, String> {
        let Some(dir) = Self::normalize(dir) else {
            return Err("invalid path".into());
        };
        if !self.exists(&dir) {
            return Err("no such file".into());
        }
        if !self.is_dir(&dir) {
            return Err("not a directory".into());
        }
        let prefix = prefix.chars().take(64).collect::<String>();
        for _ in 0..64 {
            self.temp_counter = self.temp_counter.wrapping_add(1);
            let path = format!("{dir}/{prefix}{}", self.temp_counter);
            if !self.exists(&path) {
                self.create_directory(&path)?;
                return Ok(path);
            }
        }
        Err("temp directory limit".into())
    }

    pub fn create_symlink(&mut self, link: &str, target: &str) -> Result<(), String> {
        let Some(link) = Self::normalize(link) else {
            return Err("invalid path".into());
        };
        if target.is_empty() || target.starts_with('/') || target.contains('\\') {
            return Err("symlink target escapes sandbox".into());
        }
        let parent = link.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        let joined = if parent.is_empty() {
            target.to_owned()
        } else {
            format!("{parent}/{target}")
        };
        if Self::normalize(&joined).is_none() {
            return Err("symlink target escapes sandbox".into());
        }
        if self.exists(&link) || self.is_symlink(&link) {
            return Err("file exists".into());
        }
        if !self.parent_is_dir(&link) {
            return Err("no such file".into());
        }
        if let Some(real) = self.real(&link)? {
            #[cfg(unix)]
            {
                return std::os::unix::fs::symlink(target, real).map_err(|e| match e.kind() {
                    std::io::ErrorKind::AlreadyExists => "file exists".to_owned(),
                    std::io::ErrorKind::NotFound => "no such file".to_owned(),
                    _ => e.to_string(),
                });
            }
            #[cfg(not(unix))]
            {
                return Err("symlinks are not supported".into());
            }
        }
        self.symlinks.insert(link.clone(), target.to_owned());
        self.meta.insert(
            link.clone(),
            FsMetadata::symlink(target, format!("mem:{link}")),
        );
        Ok(())
    }

    pub fn hard_link(&mut self, link: &str, existing: &str) -> Result<(), String> {
        let Some(link) = Self::normalize(link) else {
            return Err("invalid path".into());
        };
        let Some(existing) = Self::normalize(existing) else {
            return Err("invalid path".into());
        };
        if self.exists(&link) || self.is_symlink(&link) {
            return Err("file exists".into());
        }
        if !self.parent_is_dir(&link) {
            return Err("no such file".into());
        }
        if let (Some(source), Some(target)) = (self.real(&existing)?, self.real(&link)?) {
            return std::fs::hard_link(source, target).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => "file exists".to_owned(),
                std::io::ErrorKind::NotFound => "no such file".to_owned(),
                _ => e.to_string(),
            });
        }
        let existing_meta = self.metadata(&existing, true)?;
        let data = self.read(&existing)?.ok_or("no such file")?;
        self.write(&link, &data)?;
        if let Some(meta) = existing_meta {
            if let Some(entry) = self.meta.get_mut(&link) {
                entry.file_key = meta.file_key;
            }
        }
        Ok(())
    }

    pub fn read_symlink(&self, path: &str) -> Result<String, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real_entry(&path, true)? {
            // Windows reports a platform-specific error for ordinary files.
            #[cfg(windows)]
            if std::fs::symlink_metadata(&real).is_ok_and(|m| !m.is_symlink()) {
                return Err("not a symbolic link".into());
            }
            return std::fs::read_link(real)
                .map(|target| target.to_string_lossy().into_owned())
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => "no such file".to_owned(),
                    std::io::ErrorKind::InvalidInput => "not a symbolic link".to_owned(),
                    _ => e.to_string(),
                });
        }
        if let Some(target) = self.symlinks.get(&path) {
            return Ok(target.clone());
        }
        if self.memory_metadata(&path).is_some() {
            Err("not a symbolic link".into())
        } else {
            Err("no such file".into())
        }
    }

    fn clear_xattrs(&mut self, path: &str) {
        self.xattrs.remove(path);
        let prefix = format!("{path}/");
        self.xattrs.retain(|key, _| !key.starts_with(&prefix));
    }

    fn move_xattrs(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let moved: Vec<_> = self
            .xattrs
            .iter()
            .filter(|(key, _)| *key == from || key.starts_with(&prefix))
            .map(|(key, attrs)| (key.clone(), attrs.clone()))
            .collect();
        for (key, attrs) in moved {
            self.xattrs.remove(&key);
            let new_key = if key == from {
                to.to_owned()
            } else {
                format!("{to}{}", &key[from.len()..])
            };
            self.xattrs.insert(new_key, attrs);
        }
    }

    pub fn remove(&mut self, path: &str) -> Result<bool, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real_entry(&path, true)? {
            let meta = match std::fs::symlink_metadata(&real) {
                Ok(meta) => meta,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error.to_string()),
            };
            if meta.file_type().is_dir() {
                std::fs::remove_dir_all(real).map_err(|e| e.to_string())?;
            } else {
                std::fs::remove_file(real).map_err(|e| e.to_string())?;
            }
            self.clear_xattrs(&path);
            return Ok(true);
        }
        let mut removed = self.files.remove(&path).is_some();
        removed |= self.dirs.remove(&path);
        removed |= self.symlinks.remove(&path).is_some();
        removed |= self.meta.remove(&path).is_some();
        removed |= self.xattrs.remove(&path).is_some();
        let prefix = format!("{path}/");
        let keys: Vec<_> = self
            .files
            .keys()
            .filter(|key| key.starts_with(&prefix))
            .cloned()
            .collect();
        for key in keys {
            self.files.remove(&key);
            self.meta.remove(&key);
            self.xattrs.remove(&key);
            removed = true;
        }
        let dirs: Vec<_> = self
            .dirs
            .iter()
            .filter(|key| key.starts_with(&prefix))
            .cloned()
            .collect();
        for key in dirs {
            self.dirs.remove(&key);
            self.meta.remove(&key);
            self.xattrs.remove(&key);
            removed = true;
        }
        let links: Vec<_> = self
            .symlinks
            .keys()
            .filter(|key| key.starts_with(&prefix))
            .cloned()
            .collect();
        for key in links {
            self.symlinks.remove(&key);
            self.meta.remove(&key);
            self.xattrs.remove(&key);
            removed = true;
        }
        Ok(removed)
    }

    pub fn remove_entry(&mut self, path: &str) -> Result<bool, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real_entry(&path, true)? {
            let meta = match std::fs::symlink_metadata(&real) {
                Ok(meta) => meta,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error.to_string()),
            };
            if meta.file_type().is_dir() {
                let mut entries = std::fs::read_dir(&real).map_err(|e| e.to_string())?;
                if entries.next().is_some() {
                    return Err("directory not empty".into());
                }
                std::fs::remove_dir(real).map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => "no such file".to_owned(),
                    _ => e.to_string(),
                })?;
            } else {
                std::fs::remove_file(real).map_err(|e| e.to_string())?;
            }
            self.clear_xattrs(&path);
            return Ok(true);
        }
        if self.files.remove(&path).is_some() || self.symlinks.remove(&path).is_some() {
            self.meta.remove(&path);
            self.xattrs.remove(&path);
            return Ok(true);
        }
        if self.dirs.contains(&path) {
            let prefix = format!("{path}/");
            if self.files.keys().any(|key| key.starts_with(&prefix))
                || self.dirs.iter().any(|key| key.starts_with(&prefix))
                || self.symlinks.keys().any(|key| key.starts_with(&prefix))
            {
                return Err("directory not empty".into());
            }
            self.dirs.remove(&path);
            self.meta.remove(&path);
            self.xattrs.remove(&path);
            return Ok(true);
        }
        if self.memory_metadata(&path).is_some_and(|meta| meta.is_dir) {
            return Err("directory not empty".into());
        }
        Ok(false)
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.rename_with_options(from, to, true, false)
    }

    pub fn rename_with_options(
        &mut self,
        from: &str,
        to: &str,
        replace: bool,
        atomic: bool,
    ) -> Result<(), String> {
        let Some(from) = Self::normalize(from) else {
            return Err("invalid path".into());
        };
        let Some(to) = Self::normalize(to) else {
            return Err("invalid path".into());
        };
        if !self.exists(&from) && !self.is_symlink(&from) {
            return Err("no such file".into());
        }
        if from == to {
            return Ok(());
        }
        if !self.parent_is_dir(&to) {
            return Err("no such file".into());
        }
        let from_real = self.real_entry(&from, true)?;
        let to_real = self.real_entry(&to, true)?;
        if let (Some(source), Some(target)) = (&from_real, &to_real) {
            let target_exists = self.exists(&to) || self.is_symlink(&to);
            if target_exists && !replace {
                return Err("file exists".into());
            }
            if target_exists && !atomic {
                self.remove_entry(&to)?;
            }
            let map_rename = |error: std::io::Error| match error.kind() {
                std::io::ErrorKind::AlreadyExists => "file exists".to_owned(),
                std::io::ErrorKind::NotFound => "no such file".to_owned(),
                _ => error.to_string(),
            };
            if atomic {
                std::fs::rename(source, target).map_err(map_rename)?;
                self.clear_xattrs(&to);
                self.move_xattrs(&from, &to);
                return Ok(());
            }
            if std::fs::rename(source, target).is_ok() {
                self.clear_xattrs(&to);
                self.move_xattrs(&from, &to);
                return Ok(());
            }
            let data = std::fs::read(source).map_err(|e| e.to_string())?;
            std::fs::write(target, data).map_err(|e| e.to_string())?;
            std::fs::remove_file(source).map_err(|e| e.to_string())?;
            self.clear_xattrs(&to);
            self.move_xattrs(&from, &to);
            return Ok(());
        }
        if self.exists(&to) || self.is_symlink(&to) {
            if !replace {
                return Err("file exists".into());
            }
            self.remove_entry(&to)?;
        }
        if let Some(target) = self.symlinks.remove(&from) {
            self.symlinks.insert(to.clone(), target);
            if let Some(meta) = self.meta.remove(&from) {
                self.meta.insert(to.clone(), meta);
            }
            if let Some(attrs) = self.xattrs.remove(&from) {
                self.xattrs.insert(to, attrs);
            }
            return Ok(());
        }
        if let Some(data) = self.files.remove(&from) {
            let meta = self.meta.remove(&from);
            self.write(&to, &data)?;
            if let Some(meta) = meta {
                self.meta.insert(to.clone(), meta);
            }
            if let Some(attrs) = self.xattrs.remove(&from) {
                self.xattrs.insert(to, attrs);
            }
            return Ok(());
        }
        if self.dirs.contains(&from) {
            let prefix = format!("{from}/");
            let files: Vec<_> = self
                .files
                .iter()
                .filter(|(key, _)| key.starts_with(&prefix))
                .map(|(key, data)| (key.clone(), data.clone()))
                .collect();
            let dirs: Vec<_> = self
                .dirs
                .iter()
                .filter(|key| key.starts_with(&prefix) || *key == &from)
                .cloned()
                .collect();
            let links: Vec<_> = self
                .symlinks
                .iter()
                .filter(|(key, _)| key.starts_with(&prefix))
                .map(|(key, target)| (key.clone(), target.clone()))
                .collect();
            let file_metas: Vec<_> = files
                .iter()
                .filter_map(|(key, _)| self.meta.get(key).cloned().map(|meta| (key.clone(), meta)))
                .collect();
            let dir_metas: Vec<_> = dirs
                .iter()
                .filter_map(|key| self.meta.get(key).cloned().map(|meta| (key.clone(), meta)))
                .collect();
            let dir_xattrs: Vec<_> = dirs
                .iter()
                .filter_map(|key| self.xattrs.get(key).cloned().map(|attrs| (key.clone(), attrs)))
                .collect();
            let file_xattrs: Vec<_> = files
                .iter()
                .filter_map(|(key, _)| self.xattrs.get(key).cloned().map(|attrs| (key.clone(), attrs)))
                .collect();
            let link_xattrs: Vec<_> = links
                .iter()
                .filter_map(|(key, _)| self.xattrs.get(key).cloned().map(|attrs| (key.clone(), attrs)))
                .collect();
            for key in &dirs {
                self.dirs.remove(key);
                self.meta.remove(key);
                self.xattrs.remove(key);
            }
            for (key, data) in files {
                self.files.remove(&key);
                self.meta.remove(&key);
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.write(&new_key, &data)?;
            }
            for (key, target) in links {
                self.symlinks.remove(&key);
                self.meta.remove(&key);
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.symlinks.insert(new_key, target);
            }
            for key in dirs {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.dirs.insert(new_key.clone());
                self.meta
                    .entry(new_key)
                    .or_insert_with(|| FsMetadata::dir(format!("mem:{to}")));
            }
            for (key, meta) in file_metas {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.meta.insert(new_key, meta);
            }
            for (key, meta) in dir_metas {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.meta.insert(new_key, meta);
            }
            for (key, attrs) in dir_xattrs {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.xattrs.insert(new_key, attrs);
            }
            for (key, attrs) in file_xattrs {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.xattrs.insert(new_key, attrs);
            }
            for (key, attrs) in link_xattrs {
                let new_key = format!("{to}{}", &key[from.len()..]);
                self.xattrs.insert(new_key, attrs);
            }
            return Ok(());
        }
        Err("no such file".into())
    }

    pub fn copy(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.copy_with_options(from, to, true, false)
    }

    pub fn copy_with_options(
        &mut self,
        from: &str,
        to: &str,
        replace: bool,
        copy_attributes: bool,
    ) -> Result<(), String> {
        let Some(from) = Self::normalize(from) else {
            return Err("invalid path".into());
        };
        let Some(to) = Self::normalize(to) else {
            return Err("invalid path".into());
        };
        if !self.exists(&from) && !self.is_symlink(&from) {
            return Err("no such file".into());
        }
        if from == to {
            return Ok(());
        }
        if !self.parent_is_dir(&to) {
            return Err("no such file".into());
        }
        if self.exists(&to) || self.is_symlink(&to) {
            if !replace {
                return Err("file exists".into());
            }
            self.remove_entry(&to)?;
        }
        let link_meta = self.metadata(&from, false)?;
        if link_meta.as_ref().is_some_and(|m| m.is_symlink) {
            let target = self.read_symlink(&from)?;
            self.create_symlink(&to, &target)?;
        } else {
            let meta = self.metadata(&from, true)?.ok_or("no such file")?;
            if meta.is_dir {
                self.create_directory(&to)?;
            } else {
                let data = self.read(&from)?.ok_or("no such file")?;
                self.write(&to, &data)?;
            }
        }
        if copy_attributes && !link_meta.as_ref().is_some_and(|m| m.is_symlink) {
            if let Some(meta) = self.metadata(&from, false)? {
                self.set_metadata(&to, &meta)?;
            }
            if let Some(attrs) = self.xattrs.get(&from).cloned() {
                self.xattrs.insert(to.clone(), attrs);
            }
        }
        Ok(())
    }

    pub fn set_metadata(&mut self, path: &str, meta: &FsMetadata) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            let map_error = |error: std::io::Error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "no such file".to_owned()
                } else {
                    error.to_string()
                }
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let permissions = std::fs::Permissions::from_mode(meta.permissions as u32);
                std::fs::set_permissions(&real, permissions).map_err(map_error)?;
            }
            #[cfg(not(unix))]
            {
                let mut permissions = std::fs::metadata(&real)
                    .map_err(map_error)?
                    .permissions();
                permissions.set_readonly(meta.readonly);
                std::fs::set_permissions(&real, permissions).map_err(map_error)?;
            }
            let _ = self.set_times(&path, meta.modified, meta.accessed, meta.created);
            let _ = self.set_owner(&path, &meta.owner, Some(&meta.group));
            return Ok(());
        }
        if self.memory_metadata(&path).is_none() {
            return Err("no such file".into());
        }
        let entry = self
            .meta
            .entry(path.clone())
            .or_insert_with(|| FsMetadata::file(0, format!("mem:{path}")));
        entry.permissions = meta.permissions;
        entry.owner = meta.owner.clone();
        entry.group = meta.group.clone();
        entry.readonly = meta.readonly;
        entry.hidden = meta.hidden;
        entry.archive = meta.archive;
        entry.system = meta.system;
        entry.modified = meta.modified;
        entry.accessed = meta.accessed;
        entry.created = meta.created;
        Ok(())
    }

    pub fn set_permissions(&mut self, path: &str, permissions: u16) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            let map_error = |error: std::io::Error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "no such file".to_owned()
                } else {
                    error.to_string()
                }
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let permissions = std::fs::Permissions::from_mode(permissions as u32);
                return std::fs::set_permissions(real, permissions).map_err(map_error);
            }
            #[cfg(not(unix))]
            {
                let mut perms = std::fs::metadata(&real)
                    .map_err(map_error)?
                    .permissions();
                perms.set_readonly(permissions & 0o222 == 0);
                return std::fs::set_permissions(real, perms).map_err(map_error);
            }
        }
        if self.memory_metadata(&path).is_none() {
            return Err("no such file".into());
        }
        let entry = self
            .meta
            .entry(path.clone())
            .or_insert_with(|| FsMetadata::file(0, format!("mem:{path}")));
        entry.permissions = permissions;
        entry.readonly = permissions & 0o222 == 0;
        Ok(())
    }

    pub fn set_owner(&mut self, path: &str, owner: &str, group: Option<&str>) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            #[cfg(unix)]
            {
                let parse = |value: &str, prefix: &str| -> Option<u32> {
                    value.strip_prefix(prefix).and_then(|v| v.parse().ok())
                };
                let uid = parse(owner, "uid:");
                let gid = group.and_then(|g| parse(g, "gid:"));
                if uid.is_none() && gid.is_none() {
                    return Err("unsupported owner".into());
                }
                return std::os::unix::fs::chown(real, uid, gid).map_err(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        "no such file".to_owned()
                    } else {
                        e.to_string()
                    }
                });
            }
            #[cfg(not(unix))]
            {
                let _ = (owner, group);
                return Err("owner changes are not supported".into());
            }
        }
        if self.memory_metadata(&path).is_none() {
            return Err("no such file".into());
        }
        let entry = self
            .meta
            .entry(path.clone())
            .or_insert_with(|| FsMetadata::file(0, format!("mem:{path}")));
        entry.owner = owner.to_owned();
        if let Some(group) = group {
            entry.group = group.to_owned();
        }
        Ok(())
    }

    pub fn set_times(
        &mut self,
        path: &str,
        modified: Option<SystemTime>,
        accessed: Option<SystemTime>,
        created: Option<SystemTime>,
    ) -> Result<(), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            let map_error = |error: std::io::Error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "no such file".to_owned()
                } else {
                    error.to_string()
                }
            };
            let mut times = std::fs::FileTimes::new();
            if let Some(modified) = modified {
                times = times.set_modified(modified);
            }
            if let Some(accessed) = accessed {
                times = times.set_accessed(accessed);
            }
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(&real)
                .or_else(|_| std::fs::OpenOptions::new().read(true).open(&real))
                .map_err(map_error)?;
            return file.set_times(times).map_err(map_error);
        }
        if self.memory_metadata(&path).is_none() {
            return Err("no such file".into());
        }
        let entry = self
            .meta
            .entry(path.clone())
            .or_insert_with(|| FsMetadata::file(0, format!("mem:{path}")));
        if modified.is_some() {
            entry.modified = modified;
        }
        if accessed.is_some() {
            entry.accessed = accessed;
        }
        if created.is_some() {
            entry.created = created;
        }
        Ok(())
    }

    fn xattr_path(&self, path: &str) -> Result<String, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if self.metadata(&path, false)?.is_none() && !self.is_symlink(&path) {
            return Err("no such file".into());
        }
        Ok(path)
    }

    fn xattr_name(name: &str) -> Result<String, String> {
        if name.is_empty() || name.len() > 255 || name.contains('\0') || name.contains('/') {
            return Err("invalid attribute name".into());
        }
        Ok(name.to_owned())
    }

    pub fn user_attr_list(&self, path: &str) -> Result<Vec<String>, String> {
        let path = self.xattr_path(path)?;
        Ok(self
            .xattrs
            .get(&path)
            .map(|attrs| attrs.keys().cloned().collect())
            .unwrap_or_default())
    }

    pub fn user_attr_size(&self, path: &str, name: &str) -> Result<Option<usize>, String> {
        let path = self.xattr_path(path)?;
        let name = Self::xattr_name(name)?;
        Ok(self
            .xattrs
            .get(&path)
            .and_then(|attrs| attrs.get(&name))
            .map(Vec::len))
    }

    pub fn user_attr_read(&self, path: &str, name: &str) -> Result<Option<Vec<u8>>, String> {
        let path = self.xattr_path(path)?;
        let name = Self::xattr_name(name)?;
        Ok(self
            .xattrs
            .get(&path)
            .and_then(|attrs| attrs.get(&name))
            .cloned())
    }

    pub fn user_attr_write(&mut self, path: &str, name: &str, data: &[u8]) -> Result<(), String> {
        let path = self.xattr_path(path)?;
        let name = Self::xattr_name(name)?;
        if data.len() > MAX_XATTR {
            return Err("attribute too large".into());
        }
        let attrs = self.xattrs.entry(path).or_default();
        if !attrs.contains_key(&name) && attrs.len() >= MAX_XATTRS {
            return Err("attribute limit".into());
        }
        attrs.insert(name, data.to_vec());
        Ok(())
    }

    pub fn user_attr_delete(&mut self, path: &str, name: &str) -> Result<bool, String> {
        let path = self.xattr_path(path)?;
        let name = Self::xattr_name(name)?;
        let Some(attrs) = self.xattrs.get_mut(&path) else {
            return Ok(false);
        };
        let removed = attrs.remove(&name).is_some();
        if attrs.is_empty() {
            self.xattrs.remove(&path);
        }
        Ok(removed)
    }

    pub fn truncate(&mut self, path: &str, len: u64) -> Result<(), String> {
        let len = usize::try_from(len).map_err(|_| "size overflow")?;
        if len > MAX_FILE {
            return Err("file too large".into());
        }
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        let mut data = self.read(&path)?.ok_or("no such file")?;
        data.resize(len, 0);
        self.write(&path, &data)
    }

    pub fn list(&self, path: &str) -> Result<Vec<String>, String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            let mut out = Vec::new();
            for entry in std::fs::read_dir(real).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                if let Some(name) = entry.file_name().to_str() {
                    out.push(format!("{path}/{name}"));
                }
            }
            out.sort();
            return Ok(out);
        }
        let prefix = format!("{path}/");
        let mut out = BTreeSet::new();
        for key in self
            .files
            .keys()
            .chain(self.dirs.iter())
            .chain(self.symlinks.keys())
        {
            if let Some(rest) = key.strip_prefix(&prefix) {
                if let Some(name) = rest.split('/').next() {
                    out.insert(format!("{path}/{name}"));
                }
            }
        }
        Ok(out.into_iter().collect())
    }

    pub fn watch_snapshot(&self, path: &str) -> Result<Vec<WatchEntry>, String> {
        let mut out = Vec::new();
        for entry in self.list(path)? {
            let name = entry.rsplit('/').next().unwrap_or(&entry).to_owned();
            let meta = self.metadata(&entry, false)?;
            let fingerprint = if meta.as_ref().is_some_and(|m| m.is_file) {
                let data = self.read(&entry).ok().flatten().unwrap_or_default();
                data.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
                    (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
                })
            } else {
                0
            };
            out.push(WatchEntry {
                name,
                size: meta.as_ref().map_or(0, |m| m.size),
                modified: meta.and_then(|m| m.modified),
                fingerprint,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn file_store(&self, path: &str) -> Result<(String, String, bool, u64, u64, u64), String> {
        let Some(path) = Self::normalize(path) else {
            return Err("invalid path".into());
        };
        if let Some(real) = self.real(&path)? {
            let readonly = std::fs::metadata(&real)
                .map(|meta| meta.permissions().readonly())
                .unwrap_or(false);
            return Ok((
                "sandbox".into(),
                "sandbox".into(),
                readonly,
                0,
                0,
                0,
            ));
        }
        let used: u64 = self.files.values().map(|data| data.len() as u64).sum();
        let total = (MAX_FILE as u64).saturating_mul(MAX_FILES as u64);
        Ok((
            "memory".into(),
            "memory".into(),
            false,
            total,
            total.saturating_sub(used),
            total.saturating_sub(used),
        ))
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
}

pub fn epoch_millis(time: Option<SystemTime>) -> i64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}
