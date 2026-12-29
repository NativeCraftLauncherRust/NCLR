//! Version-isolated cache and resource locations for the native launcher.
//!
//! The app keeps its download cache at `.nclr-cache` for the original 26.3
//! install and puts assembled resources under `horizon-client/<version>`. New
//! profiles must never reuse another version's client jar, asset objects or
//! resource tree.

use hzr_fetch::profile::{self, VersionProfile};
use std::path::{Path, PathBuf};

/// Paths under an app's Documents directory for one version profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionLayout {
    /// Client jar, index and asset objects; safe to delete after assembly.
    pub cache: PathBuf,
    pub client_jar: PathBuf,
    pub asset_index: PathBuf,
    pub objects: PathBuf,
    /// Assembled resource tree handed to the native engine.
    pub resources: PathBuf,
}

/// Compute the isolated layout for `profile` under `documents`.
pub fn layout(documents: &Path, profile: &VersionProfile) -> VersionLayout {
    let cache = documents.join(profile.cache_dir);
    VersionLayout {
        client_jar: cache.join("client.jar"),
        asset_index: cache.join("index.json"),
        objects: cache.join("objects"),
        resources: documents.join(profile.resource_dir),
        cache,
    }
}

/// Compute the layout by Mojang version id, rejecting unknown versions.
pub fn layout_for_version(documents: &Path, version: &str) -> Result<VersionLayout, String> {
    let profile = profile::by_id(version)
        .ok_or_else(|| format!("unsupported native Minecraft version {version}"))?;
    Ok(layout(documents, profile))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_26_3_layout_matches_the_existing_launcher_paths() {
        let root = Path::new("/Documents");
        let layout = layout_for_version(root, "26.3").unwrap();
        assert_eq!(layout.cache, root.join(".nclr-cache"));
        assert_eq!(layout.client_jar, root.join(".nclr-cache/client.jar"));
        assert_eq!(layout.asset_index, root.join(".nclr-cache/index.json"));
        assert_eq!(layout.objects, root.join(".nclr-cache/objects"));
        assert_eq!(layout.resources, root.join("horizon-client/26.3"));
    }

    #[test]
    fn legacy_1_12_2_has_its_own_cache_and_resource_tree() {
        let root = Path::new("/Documents");
        let old = layout_for_version(root, "26.3").unwrap();
        let legacy = layout_for_version(root, "1.12.2").unwrap();
        assert_eq!(legacy.cache, root.join(".nclr-cache/1.12.2"));
        assert_eq!(legacy.client_jar, root.join(".nclr-cache/1.12.2/client.jar"));
        assert_eq!(legacy.objects, root.join(".nclr-cache/1.12.2/objects"));
        assert_eq!(legacy.resources, root.join("horizon-client/1.12.2"));
        for (left, right) in [
            (&old.cache, &legacy.cache),
            (&old.client_jar, &legacy.client_jar),
            (&old.asset_index, &legacy.asset_index),
            (&old.objects, &legacy.objects),
            (&old.resources, &legacy.resources),
        ] {
            assert_ne!(left, right);
        }
    }

    #[test]
    fn unknown_versions_are_rejected() {
        let error = layout_for_version(Path::new("/Documents"), "1.20.1").unwrap_err();
        assert!(error.contains("1.20.1"), "{error}");
    }
}