// Called from UIKit on the dormant event loop thread. A zero result only
// acknowledges queuing. Renderer startup owns the final commit.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn nclr_run_baseline_264_resume(resources: *const c_char, home: *const c_char,
    pack: *const c_char, selected: i32, metadata: *const c_char) -> i32 {
    use horizon_client::entry::{ios_launcher, prepare_ios};
    use std::path::PathBuf;
    if !ios_launcher::parked() || resources.is_null() || home.is_null() || metadata.is_null() {
        return 4;
    }
    let Ok(resources) = unsafe { CStr::from_ptr(resources) }.to_str() else { return 4 };
    let Ok(home) = unsafe { CStr::from_ptr(home) }.to_str() else { return 4 };
    let root = PathBuf::from(resources);
    let home = PathBuf::from(home);
    let Ok(cwd) = std::env::current_dir().and_then(|p| p.canonicalize()) else { return 4 };
    if !root.is_absolute() || !root.is_dir() || !home.is_absolute() || !home.is_dir() ||
        home.canonicalize().ok() != Some(cwd) {
        return 4;
    }
    if !horizon_client::hunger::baseline_rules::resources_match(&root, selected) { return 4; }
    // Reject incompatible guests before touching active callbacks or the network generation.
    if !mobile_session_can_resume(&home) { return 7; }
    let bytes = unsafe { CStr::from_ptr(metadata) }.to_bytes();
    let Ok(guard) = ParkedPack::stage(pack, selected, bytes) else { return 4 };
    let Ok(startup) = prepare_ios(root.clone(), home) else { return 2 };
    if !startup.launch().context.dev_mods.is_empty() || !mobile_session_can_resume(&startup.launch().context.game_dir) { return 7; }
    // Only the iOS host links the authoring runtime. Keep its inventory
    // transaction and the pack guard together until renderer startup succeeds.
    let launch = startup.launch().clone();
    let stage: ios_launcher::StageRestart = Box::new(move |data, packages| {
        let Some(callbacks) = stage_mobile_callbacks(&launch, &packages) else {
            ios_launcher::reject_restart_callbacks();
            return None;
        };
        let inventory = mod_api::__private::stage_inventory(packages.into(), data)?;
        Some(Box::new(move || {
            callbacks();
            inventory.commit();
            guard.commit();
        }))
    });
    if ios_launcher::resume_pack(startup, root, stage) { 0 } else { 4 }
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn nclr_run_baseline_264_resume_status() -> i32 {
    horizon_client::entry::ios_launcher::restart_status()
}
