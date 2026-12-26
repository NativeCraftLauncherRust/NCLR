
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_abi() -> u32 { 18 } // Host capability level, package schemas remain 12..14.

#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE(resources: *const c_char, home: *const c_char, pack: *const c_char) -> i32 {
    RUN_BASELINE_selected(resources, home, pack, horizon_client::hunger::baseline_rules::native_protocol())
}

#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_selected(resources: *const c_char, home: *const c_char, pack: *const c_char, selected: i32) -> i32 {
    use horizon_client::hunger::baseline_rules;
    // Native packet codecs still belong to the pinned client.
    if selected != baseline_rules::native_protocol() { return 4; }
    if pack.is_null() { return 4; }
    let Ok(text) = unsafe { CStr::from_ptr(pack) }.to_str() else { return 4; };
    let path = std::path::Path::new(text);
    if !path.is_absolute() || !(path.ends_with("runtime-v12.nclr") || path.ends_with("runtime-v13.nclr") || path.ends_with("runtime-v14.nclr") || path.ends_with("runtime-v12.hmod") || path.ends_with("runtime-v13.hmod")) { return 4; }
    let result = baseline_rules::install_selected(selected, path, |bytes| {
        let module = horizon_mod_wasm::pack_logic::Logic::load(bytes, &["regeneration".into()])?;
        Ok(move |args| module.call("regeneration", args, 3.0))
    }, horizon_mod_wasm::dynamic_api::install, horizon_mod_wasm::dynamic_api::dispatch, |bytes| {
        let guest = horizon_mod_wasm::pack_logic::food_host::FoodModule::load(bytes)?;
        Ok(Box::new(move |input, queries| guest.step(input, queries)))
    }, horizon_mod_wasm::pack_logic::Logic::clock, horizon_mod_wasm::pack_logic::Logic::pacing);
    if let Err(e) = result {
        eprintln!("NCLR engine pack refused: {e}");
        return 4;
    }
    let status = horizon_ios_run(resources, home);
    baseline_rules::clear();
    horizon_mod_wasm::dynamic_api::clear();
    status
}
