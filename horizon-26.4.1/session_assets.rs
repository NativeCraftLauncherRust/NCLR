/// Only independent client assets can change without rebuilding native registries.
pub fn session_assets(manifest: &crate::Manifest, files: &[String]) -> bool {
    manifest.side == crate::manifest::Side::Client
        && manifest.wasm.is_none() && manifest.native.is_none()
        // Horizon 0.2 requires this capability even for a texture-only package.
        && manifest.capabilities == [crate::Capability::Registries] && manifest.jar.is_empty()
        && manifest.dependencies.is_empty() && manifest.incompatible.is_empty()
        && !files.is_empty()
        && files.iter().all(|file| file.starts_with("assets/")
            && !file.contains('\\')
            && file.split('/').all(|part| !matches!(part, "" | "." | "..")))
}

/// Missing or duplicate packages must not turn a requested modded launch into vanilla.
pub fn session_selection(enabled: &BTreeSet<String>, selected: &[SelectedPackage]) -> bool {
    let mut remaining = enabled.clone();
    selected.iter().all(|p| {
        let manifest = &p.package.manifest;
        remaining.remove(&manifest.id)
            && crate::Content::read(&p.path, manifest)
                .is_ok_and(|content| session_assets(manifest, &content.files))
    }) && remaining.is_empty()
}

#[cfg(test)]
#[test]
fn session_asset_packages() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("horizon-mods");
    std::fs::create_dir(&folder).unwrap();
    let enabled = BTreeSet::from(["cosmetic".to_string()]);
    let inspect = || {
        let selected: Vec<_> = content_packages(home.path(), &enabled, &[]).collect();
        session_selection(&enabled, &selected)
    };
    assert!(!inspect());
    let manifest = "id='cosmetic'\nname='Cosmetic'\nversion='1'\napi='0.2'\nside='client'\ncapabilities=['registries']\n";
    let path = folder.join("cosmetic.hmod");
    let asset = "assets/cosmetic/lang/en_us.json";
    let bytes = Package::write_files(manifest, &[(asset, b"{}")]).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(inspect());
    let duplicate = folder.join("duplicate.hmod");
    std::fs::write(&duplicate, &bytes).unwrap();
    assert!(!inspect());
    std::fs::remove_file(duplicate).unwrap();
    let parsed = crate::Manifest::parse(manifest).unwrap();
    for bad in ["data/cosmetic/item.json", "assets/../data/a", "assets//bad"] {
        assert!(!session_assets(&parsed, &[bad.into()]));
    }
    std::fs::write(&path, Package::write_files(manifest, &[
        (asset, b"{}"), ("data/cosmetic/recipes/item.json", b"{}"),
    ]).unwrap()).unwrap();
    assert!(!inspect());
    let registry = manifest.replace("'client'", "'both'");
    std::fs::write(&path, Package::write_files(&registry, &[(asset, b"{}")]).unwrap()).unwrap();
    assert!(!inspect());
}
