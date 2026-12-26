// Adapted from Horizon 26.4.1 horizon-mod-host/src/loading.rs.
// Both signed iOS engines load user code through WASM. No native mods are bundled.
fn load_mobile_mods(
    native: &horizon_mod_package::runtime::Runtime,
    launch: &horizon_mod_package::selection::LaunchArguments,
) -> Result<
    (
        horizon_mod_package::selection::StartupPackages,
        horizon_mod_wasm::Loaded,
    ),
    String,
> {
    let prepared = prepare_mobile_mods(native, launch)?;
    prepared.publish()
}

// Resolve and initialize guests before publishing any callbacks or save metadata.
struct PreparedMobileMods {
    _pending_guests: horizon_mod_wasm::PendingGuests,
    packages: horizon_mod_package::selection::StartupPackages,
    wasm: horizon_mod_wasm::Loaded,
    mods: mod_api::Mods,
    profile: Option<horizon_client::version_rules::Pending>,
    unrecorded: Vec<String>,
    records: Vec<horizon_client::save::level_mods::ModRecord>,
}

impl PreparedMobileMods {
    fn publish(self) -> Result<(horizon_mod_package::selection::StartupPackages, horizon_mod_wasm::Loaded), String> {
        use horizon_client::save::level_mods;
        if let Some(profile) = self.profile { profile.activate()?; }
        level_mods::set_unrecorded(Some(self.unrecorded));
        level_mods::set_loaded(Some(self.records));
        level_mods::leave_out(self.wasm.refused.iter().map(|(id, _)| id.clone()));
        self.wasm.report(&[]);
        self.wasm.publish();
        mod_api::__private::install(self.mods);
        Ok((self.packages, self.wasm))
    }
}

fn prepare_mobile_mods(
    native: &horizon_mod_package::runtime::Runtime,
    launch: &horizon_mod_package::selection::LaunchArguments,
) -> Result<PreparedMobileMods, String> {
    use mod_api::__private::game::Fields as _;
    use horizon_mod_package::{dependencies as deps, mod_list, selection};
    horizon_client::version_rules::Pending::ensure_inactive()?;
    let mut pending = match launch.context.dev_mods.as_slice() {
        [] => None,
        [path] => horizon_client::version_rules::Pending::read(path)?,
        _ => return Err("Multiple iOS runtime packs".into()),
    };
    if let Some(profile) = pending.as_mut() {
        profile.bind_food(|bytes| {
            let guest = horizon_mod_wasm::pack_logic::food_host::FoodModule::load(bytes)?;
            Ok(move |input, queries| guest.step(input, queries))
        })?;
        profile.bind_logic(|bytes, names| {
            let logic = horizon_mod_wasm::pack_logic::Logic::load(bytes, names)?;
            Ok(move |name: &str, values: [f64; 5], limit: f64| logic.call(name, values, limit))
        })?;
    }
    let dir = &launch.context.game_dir;
    let settings = mod_list::ModList::load(dir);
    let side = launch.installation_side();
    let overrides = deps::Overrides::read(&dir.join(mod_list::DIR))?;
    let mut failed = Vec::new();
    loop {
        let (mut wasm, packages) = horizon_mod_wasm::load_installed(
            launch,
            &horizon_client::logging::player_dir(),
            &[],
            &[],
            &failed,
        );
        let pending_guests = wasm.pending_guests();
        let selected: Vec<_> = selection::content_packages_with_snapshot(
            dir,
            &settings.enabled,
            &launch.context.dev_mods,
            Some(&packages),
        )
        .filter(|p| {
            !wasm
                .refused
                .iter()
                .any(|(id, _)| id == &p.package.manifest.id)
        })
        .collect();
        let code: std::collections::HashSet<_> = wasm.mods.iter().map(|m| m.fields().id).collect();
        if code.len() != wasm.mods.len() {
            return Err("Duplicate WASM dispatch id".into());
        }
        // Explicit iOS version modules are mandatory. Never open an existing
        // world if its module was disabled, refused, duplicated or failed init.
        for path in &launch.context.dev_mods {
            let required = selected.iter().find(|p| &p.path == path)
                .ok_or_else(|| "Required version pack not admitted".to_owned())?;
            let manifest = &required.package.manifest;
            if manifest.wasm.is_none() || !code.contains(manifest.id.as_str())
                || selected.iter().filter(|p| p.package.manifest.id == manifest.id).count() != 1
            {
                return Err(format!("Required version module unavailable: {}", manifest.id));
            }
        }
        let code_manifests: Vec<_> = wasm
            .manifests
            .iter()
            .filter(|m| code.contains(m.id.as_str()))
            .collect();
        let checked_ids: std::collections::HashSet<_> =
            code_manifests.iter().map(|m| m.id.as_str()).collect();
        if code_manifests.len() != code.len() || checked_ids != code {
            return Err("WASM dispatch does not match checked manifests".into());
        }
        // Match the desktop host: a content-only package with a conflicting
        // id must reach dependency resolution instead of being silently hidden.
        let manifests: Vec<_> = code_manifests.iter().copied().chain(
            selected.iter().map(|p| &p.package.manifest).filter(|m| {
                let has_code = m.native.is_some() || m.wasm.is_some();
                !(has_code && code.contains(m.id.as_str()))
            }),
        ).collect();
        let declared: Vec<_> = code_manifests
            .iter()
            .map(|m| deps::from_manifest(&m.dependencies, side))
            .collect();
        let inputs: Vec<_> = code_manifests
            .iter()
            .zip(&declared)
            .map(|(m, dependencies)| deps::Mod {
                id: &m.id,
                version: &m.version,
                has_api: true,
                code: true,
                dependencies,
            })
            .collect();
        let order = match deps::resolve_manifests(&manifests, side, &overrides)
            .and_then(|order| deps::resolve_links(&inputs).map(|_| order))
        {
            Ok(order) => order,
            Err(error) => {
                let Some((id, why)) = horizon_mod_wasm::needs_refused(&error, &wasm.refused)
                    .or_else(|| horizon_mod_wasm::without_library(&error, &manifests, side))
                else {
                    return Err(error.to_string());
                };
                if failed.iter().any(|(known, _)| known == &id) {
                    return Err(error.to_string());
                }
                failed.push((id, why));
                continue;
            }
        };
        let loaded: Vec<_> = order
            .order
            .iter()
            .map(|&i| manifests[i])
            .filter(|m| code.contains(m.id.as_str()))
            .collect();
        let ids: Vec<_> = loaded.iter().map(|m| m.id.as_str()).collect();
        let inventory = horizon_client::entry::package_inventory(native, &selected, &ids);
        if let Err(more) = wasm.initialize(&inventory) {
            let count = failed.len();
            for (id, why) in more {
                if !failed.iter().any(|(known, _)| known == &id) {
                    failed.push((id, why));
                }
            }
            if failed.len() == count {
                return Err("WASM initialization made no progress".into());
            }
            continue;
        }
        let mut entries: std::collections::HashMap<_, _> = std::mem::take(&mut wasm.mods)
            .into_iter()
            .map(|m| (m.fields().id, m))
            .collect();
        let mods: Vec<_> = ids
            .iter()
            .map(|id| {
                entries
                    .remove(*id)
                    .ok_or_else(|| format!("Missing dispatch entry {id}"))
            })
            .collect::<Result<_, _>>()?;
        if !entries.is_empty() {
            return Err("Incomplete WASM dispatch order".into());
        }
        use horizon_client::save::level_mods;
        let unrecorded = loaded.iter()
            .filter(|m| m.builtin && m.side == horizon_mod_package::manifest::Side::Client)
            .map(|m| m.id.clone()).collect();
        let records = loaded.iter().map(|m| level_mods::ModRecord {
            id: m.id.clone(), version: m.version.clone(),
        }).collect();
        return Ok(PreparedMobileMods {
            _pending_guests: pending_guests,
            packages, wasm, mods: mods.into(), profile: pending, unrecorded, records,
        });
    }
}

// The legacy parser ignores invalid values. A restart must not interpret
// a partially written selection as permission to drop a guest.
fn mobile_mod_selection_valid(text: &str) -> bool {
    text.lines().all(|line| {
        let line = line.trim();
        if !line.starts_with("mod.") { return true; }
        let Some((field, value)) = line.split_once(':') else { return false; };
        !field[4..].trim().is_empty() && matches!(value.trim(), "true" | "false")
    })
}

#[cfg(test)]
#[test]
fn restart_requires_complete_mod_selection() {
    for text in ["", "# legacy", "mod.old:false\r\nkey.old.jump:key.keyboard.x", " mod.old : true ", "mod.a:false\nmod.a:true"] {
        assert!(mobile_mod_selection_valid(text));
    }
    for text in ["mod.old", "mod.old:", "mod.:false", "mod.old:tru", "mod.old:false:true", "mod.a:false\n mod.b : t"] {
        assert!(!mobile_mod_selection_valid(text));
    }
}

// Consult the live host too: a directory scan alone cannot see a guest
// that was deleted after launch but still owns registered callbacks.
fn mobile_session_can_resume(home: &std::path::Path) -> bool {
    use horizon_client::save::level_mods;
    use horizon_mod_package::{mod_list, selection};
    if level_mods::loaded().is_none() || !mod_api::runtime::ParkedModSwitch::can_replace_callbacks()
        || !horizon_mod_wasm::refused().is_empty()
    {
        return false;
    }
    // A malformed or unreadable mod list must not silently disable a required guest.
    let settings = match std::fs::read_to_string(home.join(mod_list::FILE)) {
        Ok(text) if mobile_mod_selection_valid(&text) => mod_list::ModList::parse(&text),
        Ok(_) => return false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => mod_list::ModList::default(),
        Err(_) => return false,
    };
    let selected: Vec<_> = selection::content_packages(home, &settings.enabled, &[]).collect();
    selection::session_selection(home, &settings.enabled, &selected)
}

// The parked main thread sees the staged table. All other threads retain the
// old table until renderer startup succeeds. Dropping the closure cancels both.
fn stage_mobile_callbacks(
    launch: &horizon_mod_package::selection::LaunchArguments,
    packages: &[mod_api::PackageInfo],
) -> Option<Box<dyn FnOnce()>> {
    use horizon_client::save::level_mods;
    use mod_api::runtime::ParkedModSwitch;
    let code: Vec<_> = packages.iter().filter(|p| matches!(p.kind(), mod_api::PackageKind::Code)).collect();
    if code.is_empty() && mod_api::__private::mods().is_empty() {
        return Some(Box::new(|| {}));
    }
    let native = horizon_mod_package::runtime::Runtime::default();
    let prepared = prepare_mobile_mods(&native, launch).ok()?;
    if prepared.profile.is_some() || !prepared.wasm.refused.is_empty()
        || !prepared.wasm.stopped_modules().is_empty()
        || prepared.records.len() != code.len()
        || !code.iter().all(|p| prepared.records.iter().any(|m| m.id == p.id() && m.version == p.version()))
    {
        return None;
    }
    let switch = ParkedModSwitch::callbacks(prepared.mods.clone())?;
    Some(Box::new(move || {
        // Both table references were initialized before the renderer was started.
        assert!(switch.commit());
        level_mods::set_unrecorded(Some(prepared.unrecorded));
        level_mods::set_loaded(Some(prepared.records));
        prepared.wasm.publish();
        drop(prepared._pending_guests);
    }))
}
