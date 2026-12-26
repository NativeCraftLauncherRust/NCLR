
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_abi() -> u32 { 21 } // Host capability level, package schemas remain 12..14.

#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE(resources: *const c_char, home: *const c_char, pack: *const c_char) -> i32 {
    RUN_BASELINE_selected(resources, home, pack, horizon_client::hunger::baseline_rules::native_protocol())
}

#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_selected(resources: *const c_char, home: *const c_char, pack: *const c_char, selected: i32) -> i32 {
    use horizon_client::hunger::baseline_rules;
    // Keep unbound ABI 18 launches restricted to their original core.
    if selected != baseline_rules::native_protocol() { return 4; }
    RUN_BASELINE_start(resources, home, pack, selected, None)
}

// The launcher passes the contract derived from the authenticated catalog.
// Only the modern client has the reverse LAN adapter and both disk codecs.
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_verified(resources: *const c_char, home: *const c_char,
    pack: *const c_char, selected: i32, metadata: *const c_char) -> i32 {
    let native = horizon_client::hunger::baseline_rules::native_protocol();
    if metadata.is_null() || !horizon_client::hunger::baseline_rules::verified_target(native, selected) {
        return 4;
    }
    let bytes = unsafe { CStr::from_ptr(metadata) }.to_bytes();
    if bytes.is_empty() || bytes.len() > 8192 { return 4; }
    RUN_BASELINE_start(resources, home, pack, selected, Some(bytes))
}

#[allow(non_snake_case)]
fn RUN_BASELINE_start(resources: *const c_char, home: *const c_char, pack: *const c_char,
    selected: i32, metadata: Option<&[u8]>) -> i32 {
    use horizon_client::hunger::baseline_rules;
    if resources.is_null() || home.is_null() { return 4; }
    if metadata.is_some() {
        let Ok(path) = unsafe { CStr::from_ptr(resources) }.to_str() else { return 4 };
        if !baseline_rules::resources_match(std::path::Path::new(path), selected) { return 4; }
    }
    if RUN_BASELINE_load(pack, selected, false, metadata) != 0 {
        return 4;
    }
    let status = horizon_ios_run(resources, home);
    baseline_rules::clear();
    horizon_mod_wasm::dynamic_api::clear();
    status
}

// Called exclusively while the session is dormant. The caller owns the
// rollback guard until the new loading screen has acquired its surface.
struct ParkedPack(Option<Box<dyn FnOnce()>>);
impl Drop for ParkedPack {
    fn drop(&mut self) {
        if let Some(restore) = self.0.take() { restore(); }
    }
}
impl ParkedPack {
    fn commit(mut self) { self.0 = None; }
    fn stage(pack: *const c_char, selected: i32, metadata: &[u8]) -> Result<Self, i32> {
        use horizon_client::hunger::baseline_rules;
        if metadata.is_empty() || metadata.len() > 8192 ||
            !baseline_rules::verified_target(baseline_rules::native_protocol(), selected) {
            return Err(4);
        }
        let rules = baseline_rules::detach_parked().map_err(|_| 4)?;
        let apis = match horizon_mod_wasm::dynamic_api::detach_parked() {
            Ok(restore) => restore,
            Err(_) => { rules(); return Err(4); }
        };
        let guard = Self(Some(Box::new(move || { apis(); rules(); })));
        if RUN_BASELINE_load(pack, selected, false, Some(metadata)) != 0 { return Err(4); }
        Ok(guard)
    }
}

// The statically linked host can validate either pack without entering a game.
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_preflight(pack: *const c_char, selected: i32) -> i32 {
    RUN_BASELINE_load(pack, selected, true, None)
}

// Keep the original preflight ABI available to existing callers.
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_catalog(pack: *const c_char, selected: i32, metadata: *const c_char) -> i32 {
    if metadata.is_null() { return 4; }
    let bytes = unsafe { CStr::from_ptr(metadata) }.to_bytes();
    if bytes.is_empty() || bytes.len() > 8192 { return 4; }
    RUN_BASELINE_load(pack, selected, true, Some(bytes))
}

#[allow(non_snake_case)]
fn RUN_BASELINE_load(pack: *const c_char, selected: i32, preflight: bool, metadata: Option<&[u8]>) -> i32 {
    use horizon_client::hunger::baseline_rules;
    if pack.is_null() { return 4; }
    let Ok(text) = unsafe { CStr::from_ptr(pack) }.to_str() else { return 4; };
    let path = std::path::Path::new(text);
    if !path.is_absolute() || !(path.ends_with("runtime-v12.nclr") || path.ends_with("runtime-v13.nclr") || path.ends_with("runtime-v14.nclr") || path.ends_with("runtime-v12.hmod") || path.ends_with("runtime-v13.hmod")) { return 4; }
    let result = baseline_rules::load_selected(selected, path, |bytes| {
        let module = horizon_mod_wasm::pack_logic::Logic::load(bytes, &["regeneration".into()])?;
        Ok(move |args| module.call("regeneration", args, 3.0))
    }, |rows, bytes| if preflight {
        horizon_mod_wasm::dynamic_api::validate(rows, bytes)
    } else {
        horizon_mod_wasm::dynamic_api::install(rows, bytes)
    }, horizon_mod_wasm::dynamic_api::dispatch, |bytes| {
        let guest = horizon_mod_wasm::pack_logic::food_host::FoodModule::load(bytes)?;
        Ok(Box::new(move |input, queries| guest.step(input, queries)))
    }, horizon_mod_wasm::pack_logic::Logic::clock, horizon_mod_wasm::pack_logic::Logic::pacing,
    horizon_mod_wasm::pack_logic::Logic::ingress, preflight, metadata);
    if let Err(e) = result {
        eprintln!("NCLR engine pack refused: {e}");
        return 4;
    }
    0
}
