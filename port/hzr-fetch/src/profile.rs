//! Version profiles supported by the native launcher.
//!
//! The native engine started with a single 26.3 profile. A profile owns every
//! path and artifact that must not be shared across Minecraft versions: the
//! downloaded client jar/asset cache, the assembled resource tree and the
//! launcher instance profile key. 1.12.2 is download-only until its exporter
//! and runtime stages land; keeping that fact in the profile prevents a 26.3
//! resource tree from ever being written under the 1.12.2 name.

use serde_json::{json, Value};

/// One native Minecraft version profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionProfile {
    /// Mojang version id, e.g. `26.3` or `1.12.2`.
    pub id: &'static str,
    /// Profile key used by the launcher's instance editor (`native26.3`).
    pub native_profile: &'static str,
    /// Display name of the built-in native instance (`Native26.3`).
    pub native_instance: &'static str,
    /// Resource tree, relative to the app's Documents directory.
    pub resource_dir: &'static str,
    /// Download cache (client jar, asset index, objects), relative to Documents.
    pub cache_dir: &'static str,
    /// Whether `hzr-device` can assemble a resource tree for this version yet.
    pub resource_export_ready: bool,
}

/// The existing 26.3 native profile. Paths are unchanged from before profiles
/// existed so existing installs keep their downloaded cache and resources.
pub const MINECRAFT_26_3: VersionProfile = VersionProfile {
    id: "26.3",
    native_profile: "native26.3",
    native_instance: "Native26.3",
    resource_dir: "horizon-client/26.3",
    cache_dir: ".nclr-cache",
    resource_export_ready: true,
};

/// Minecraft Java Edition 1.12.2. M1 isolates its download/cache paths; the
/// exporter (M2) and runtime (M3) are not ready yet.
pub const MINECRAFT_1_12_2: VersionProfile = VersionProfile {
    id: "1.12.2",
    native_profile: "native1.12.2",
    native_instance: "Native1.12.2",
    resource_dir: "horizon-client/1.12.2",
    cache_dir: ".nclr-cache/1.12.2",
    resource_export_ready: false,
};

/// Every native version profile, in display order.
pub const PROFILES: [VersionProfile; 2] = [MINECRAFT_26_3, MINECRAFT_1_12_2];

/// Look up a profile by Mojang version id.
pub fn by_id(id: &str) -> Option<&'static VersionProfile> {
    PROFILES.iter().find(|profile| profile.id == id)
}

/// Look up a profile by the launcher instance profile key.
pub fn by_native_profile(key: &str) -> Option<&'static VersionProfile> {
    PROFILES.iter().find(|profile| profile.native_profile == key)
}

impl VersionProfile {
    /// Asset-index subtrees `hzr-download` needs before assembly can run.
    ///
    /// 1.12.2 keeps the same Mojang asset layout, but its index carries
    /// languages and sounds rather than the 26.3 panorama/font/pack subtrees.
    pub fn wants_asset(&self, name: &str) -> bool {
        match self.id {
            "26.3" => {
                name.starts_with("minecraft/font/")
                    || name.starts_with("minecraft/lang/")
                    || name.starts_with("minecraft/textures/gui/title/background/")
                    || name.starts_with("minecraft/resourcepacks/")
                    || name == "pack.mcmeta"
            }
            "1.12.2" => {
                name.starts_with("minecraft/lang/")
                    || name.starts_with("minecraft/sounds/")
                    || name == "minecraft/sounds.json"
                    || name == "pack.mcmeta"
            }
            _ => false,
        }
    }

    /// The `horizon-resources.json` manifest this profile's exporter writes.
    ///
    /// `None` means resource export for this version has not been built yet;
    /// callers must fail explicitly instead of writing a 26.3 manifest.
    pub fn resource_manifest(&self) -> Option<Value> {
        match self.id {
            "26.3" => Some(json!({
                "schema": 7,
                "minecraft": "26.3",
                "data_version": 5023,
            })),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_found_by_version_and_instance_key() {
        assert_eq!(by_id("26.3").unwrap().native_profile, "native26.3");
        assert_eq!(by_id("1.12.2").unwrap().native_profile, "native1.12.2");
        assert_eq!(by_native_profile("native1.12.2").unwrap().id, "1.12.2");
        assert!(by_id("1.21.1").is_none());
    }

    #[test]
    fn version_paths_are_isolated() {
        let old = by_id("26.3").unwrap();
        let native = by_id("1.12.2").unwrap();
        assert_ne!(old.resource_dir, native.resource_dir);
        assert_ne!(old.cache_dir, native.cache_dir);
        assert!(native.cache_dir.starts_with(old.cache_dir));
        assert_eq!(old.cache_dir, ".nclr-cache");
        assert_eq!(old.resource_dir, "horizon-client/26.3");
        assert_eq!(native.resource_dir, "horizon-client/1.12.2");
        assert_ne!(old.native_instance, native.native_instance);
    }

    #[test]
    fn only_26_3_claims_to_be_export_ready_yet() {
        assert!(by_id("26.3").unwrap().resource_export_ready);
        assert!(by_id("26.3").unwrap().resource_manifest().is_some());
        assert!(!by_id("1.12.2").unwrap().resource_export_ready);
        assert!(by_id("1.12.2").unwrap().resource_manifest().is_none());
    }

    #[test]
    fn asset_subtrees_follow_the_versions_own_index() {
        let old = by_id("26.3").unwrap();
        let legacy = by_id("1.12.2").unwrap();
        assert!(old.wants_asset("minecraft/font/default.png"));
        assert!(!old.wants_asset("minecraft/sounds/mob/pig/say.ogg"));
        assert!(legacy.wants_asset("minecraft/lang/zh_cn.json"));
        assert!(legacy.wants_asset("minecraft/sounds/mob/pig/say.ogg"));
        assert!(legacy.wants_asset("minecraft/sounds.json"));
        assert!(!legacy.wants_asset("minecraft/textures/gui/title/background/panorama_0.png"));
    }
}