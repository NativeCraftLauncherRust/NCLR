/// Check files only. The host separately checks the initialized guest hook list.
pub fn session_assets(manifest: &crate::Manifest, files: &[String]) -> bool {
    manifest.side == crate::manifest::Side::Client
        && manifest.native.is_none()
        // Horizon 0.2 requires this capability even for a texture-only package.
        && manifest.capabilities == [crate::Capability::Registries] && manifest.jar.is_empty()
        && (!files.is_empty() || manifest.wasm.is_some())
        && files.iter().all(|file| file.starts_with("assets/")
            && !file.contains('\\')
            && file.split('/').all(|part| !matches!(part, "" | "." | "..")))
}

/// Missing or duplicate packages must not turn a requested modded launch into vanilla.
pub fn session_selection(home: &Path, enabled: &BTreeSet<String>, selected: &[SelectedPackage]) -> bool {
    let mut remaining = enabled.clone();
    let valid = selected.iter().all(|p| {
        let manifest = &p.package.manifest;
        remaining.remove(&manifest.id)
            && crate::Content::read(&p.path, manifest)
                .is_ok_and(|content| session_assets(manifest, &content.files))
    });
    if !valid || !remaining.is_empty() { return false; }
    // Resolve against this instance only, before replacing registration or starting
    // a renderer. The overlay builder applies the same client rules and ordering.
    let Ok(overrides) = crate::dependencies::Overrides::read(&home.join(crate::mod_list::DIR)) else {
        return false;
    };
    let manifests: Vec<_> = selected.iter().map(|p| &p.package.manifest).collect();
    crate::dependencies::resolve_manifests(&manifests, crate::manifest::Side::Client, &overrides).is_ok()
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
        session_selection(home.path(), &enabled, &selected)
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

#[cfg(test)]
#[test]
fn session_asset_dependency_graph() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join(crate::mod_list::DIR);
    std::fs::create_dir(&folder).unwrap();
    let write = |id: &str, version: &str, rules: &str| {
        let manifest = format!("id='{id}'\nname='{id}'\nversion='{version}'\napi='0.2'\nside='client'\ncapabilities=['registries']\n{rules}");
        let file = format!("assets/{id}/lang/en_us.json");
        let bytes = Package::write_files(&manifest, &[(&file, b"{}")]).unwrap();
        std::fs::write(folder.join(format!("{id}.hmod")), bytes).unwrap();
    };
    let inspect = |ids: &[&str]| {
        let enabled = ids.iter().map(|id| id.to_string()).collect();
        let selected: Vec<_> = content_packages(home.path(), &enabled, &[]).collect();
        session_selection(home.path(), &enabled, &selected)
    };
    let both = &["addon", "base"];
    write("addon", "1", "[dependencies]\nbase='^1'");
    assert!(!inspect(&["addon"]));
    write("base", "2", "");
    assert!(!inspect(both));
    write("base", "1", "");
    assert!(inspect(both));
    write("base", "1", "[dependencies]\naddon='^1'");
    assert!(!inspect(both));
    write("base", "1", "[incompatible]\naddon='*'");
    assert!(!inspect(both));
    write("addon", "1", "[dependencies]\nbase={version='^1',optional=true}");
    assert!(inspect(&["addon"]));
    std::fs::write(folder.join(crate::dependencies::OVERRIDES), "[").unwrap();
    assert!(!inspect(&["addon"]));
}
