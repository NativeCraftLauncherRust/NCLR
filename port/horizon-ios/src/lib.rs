//! C ABI used by the iOS UIKit shell.
//!
//! This first milestone only reports what was compiled and linked. The game
//! entry point will replace it once the client library builds for iOS.

pub use hzr_community::{
    nclr_community_asset_redirect, nclr_community_call, nclr_community_free, nclr_community_link,
    nclr_community_open, nclr_community_validate_archive,
};

use std::ffi::{c_char, CStr, CString};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static DIAGNOSTICS: OnceLock<CString> = OnceLock::new();

/// The engine's process-wide installs happen once. Quit Game ends a run, not
/// the app, so a second launch must not redo them: they would fail with
/// "already installed" and the shell would report that the engine refused to
/// start.
static ENGINE_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Free a C string returned by this library.
///
/// Several entry points below hand a heap-allocated `CString` to the caller via
/// `CString::into_raw`. Those pointers are owned by the caller and must be
/// released with this function (or, for the community helpers, with
/// `nclr_community_free`). The one process-owned string intended to live forever
/// (`horizon_ios_diagnostics`, backed by a `OnceLock`) must never be passed here.
/// Passing a null pointer is a no-op.
///
/// # Safety
/// `value` must be either null or a pointer previously returned by one of the
/// allocating entry points in this library, and must not be freed twice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_free_string(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_mod_target_versions() -> *mut c_char {
    CString::new(
        serde_json::json!({
            "api": horizon_mod_package::manifest::API,
            "game": horizon_core::VANILLA_VERSION,
        })
        .to_string(),
    )
    .expect("JSON escapes NUL")
    .into_raw()
}

/// Synchronize the selected built-in profile before discovery or import.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_java_native_server(enabled: u8) {
    horizon_mod_package::mod_list::set_java_native_server(enabled != 0);
}

/// Select the Java Native Server compatibility profile. A null or unknown
/// profile disables the Java Native Server mode.
///
/// # Safety
/// A non-null pointer must reference a NUL-terminated string for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_set_java_native_profile(profile: *const c_char) {
    let profile = if profile.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(profile) }.to_str().ok()
    };
    use horizon_mod_package::mod_list::{JavaProfile, set_java_native_profile};
    set_java_native_profile(profile.and_then(JavaProfile::from_version));
}

/// Relative mod-list directory, empty for ordinary launches. Free with nclr_community_free.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_java_mod_directory() -> *mut c_char {
    let path = horizon_mod_package::mod_list::mod_list_directory(std::path::Path::new(""));
    CString::new(path.to_string_lossy().as_bytes()).unwrap().into_raw()
}

/// Profile-scoped inspection and validated UI choices. No global profile
/// mutation even when the user switches versions while a request is in flight.
///
/// # Safety
/// All pointers reference NUL-terminated UTF-8 for this call. The caller
/// releases the returned JSON string with horizon_ios_free_string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_fabric_semantic(
    home: *const c_char,
    profile: *const c_char,
    request: *const c_char,
) -> *mut c_char {
    let result = (|| -> Result<String, String> {
        let home = text(home).ok_or("无效的游戏目录")?;
        let profile = text(profile).ok_or("无效的版本")?;
        let request = text(request).ok_or("无效的请求")?;
        horizon_client_lib::fabric_items::semantic::request(home.as_ref(), &profile, &request)
    })();
    CString::new(result.unwrap_or_else(|e| {
        if let Some(reason) = e.strip_prefix("state_layout:") {
            serde_json::json!({"error":"属性顺序、条件或引用与当前本机证据不符，已保留先前布局。","layout_feedback":reason}).to_string()
        } else {
            serde_json::json!({"error":e}).to_string()
        }
    }))
        .expect("JSON escapes NUL")
        .into_raw()
}

/// Validate a staged report without publishing files or altering switches.
///
/// # Safety
/// All four strings must be NUL-terminated UTF-8. Free errors with nclr_community_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_validate_fabric_report(
    home: *const c_char,
    profile: *const c_char,
    path: *const c_char,
    resources: *const c_char,
) -> *mut c_char {
    let validate = || -> Result<(), String> {
        let home = text(home).ok_or("无效的游戏目录")?;
        let version = text(profile).ok_or("无效的版本")?;
        let path = text(path).ok_or("无效的报告路径")?;
        let resources = text(resources).ok_or("无效的资源目录")?;
        horizon_client_lib::fabric_items::semantic::validate_state_report(
            home.as_ref(), &version, path.as_ref(), resources.as_ref(),
        )
    };
    match validate() {
        Ok(()) => std::ptr::null_mut(),
        Err(error) => CString::new(error.replace('\0', "?")).unwrap().into_raw(),
    }
}

/// Convert a user-selected Fabric archive to a content-only package.
/// The shell publishes the temporary output atomically after success.
///
/// # Safety
/// Both paths are NUL-terminated UTF-8. duck must point to a writable byte.
/// Free a non-null error with nclr_community_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_convert_fabric_item(
    input: *const c_char,
    output: *const c_char,
    duck: *mut u8,
) -> *mut c_char {
    unsafe { horizon_ios_convert_fabric_item_with_client(input, output, std::ptr::null(), duck) }
}

/// Convert a Fabric archive while using the player's own `client.jar` to
/// resolve vanilla Mixin targets. A missing client JAR falls back to the
/// bounded class pool from the archive itself.
///
/// # Safety
/// All paths are NUL-terminated UTF-8; client_jar may be null. duck must point
/// to a writable byte. Free a non-null error with nclr_community_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_convert_fabric_item_with_client(
    input: *const c_char,
    output: *const c_char,
    client_jar: *const c_char,
    duck: *mut u8,
) -> *mut c_char {
    use std::io::Write;
    let convert = || -> Result<(), String> {
        if !horizon_mod_package::mod_list::java_native_server() {
            return Err("请先在版本页选择 Java Native Server".into());
        }
        let input = text(input).ok_or("无效的 JAR 路径")?;
        let output = text(output).ok_or("无效的模组路径")?;
        let client_jar = text(client_jar).map(std::path::PathBuf::from);
        let (id, package) = horizon_client_lib::fabric_items::convert_file_with_client(
            input.as_ref(),
            client_jar.as_deref(),
        )?;
        unsafe { *duck = u8::from(id == "duckmod") };
        std::fs::File::create_new(output)
            .and_then(|mut file| file.write_all(&package))
            .map_err(|e| e.to_string())
    };
    match convert() {
        Ok(()) => std::ptr::null_mut(),
        Err(error) => CString::new(error.replace('\0', "?")).unwrap().into_raw(),
    }
}

/// Only called with a temporary package just produced by the JAR converter.
///
/// # Safety
/// Both paths must be NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_fabric_codec_upgrade(
    installed: *const c_char,
    converted: *const c_char,
) -> u8 {
    let (Some(installed), Some(converted)) = (text(installed), text(converted)) else {
        return 0;
    };
    u8::from(horizon_client_lib::fabric_items::is_codec_upgrade(
        std::path::Path::new(&installed),
        std::path::Path::new(&converted),
    ))
}

/// Configure a private, purgeable directory supplied by NSFileManager. The
/// game and installer use the same cache even when switching instances.
///
/// # Safety
/// root is null or a NUL-terminated UTF-8 path from the launcher.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_wasm_cache_root(root: *const c_char) -> i32 {
    if root.is_null() {
        return 0;
    }
    let Ok(path) = unsafe { CStr::from_ptr(root) }.to_str() else {
        return 0;
    };
    i32::from(horizon_mod_wasm::install_cache_root(PathBuf::from(path)))
}

/// Called from a serial utility queue, never from UIKit's main thread. A GCD
/// worker's small stack is not sufficient for the Wasmtime compiler. No guest
/// code runs here. Returns compiled member count, zero for a hit, -1 on error.
///
/// # Safety
/// path is null or a NUL-terminated UTF-8 path of a committed local package.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_precompile_mod(path: *const c_char) -> i32 {
    if path.is_null() {
        return -1;
    }
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return -1;
    };
    let path = PathBuf::from(path);
    let worker = std::thread::Builder::new()
        .name("NCLR mod compiler".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            horizon_guest_stack::refresh_ios_budget();
            horizon_mod_wasm::precompile_installed(&path)
        });
    match worker.map(|t| t.join()) {
        Ok(Ok(Ok(count))) => count as i32,
        Ok(Ok(Err(why))) => {
            eprintln!("NCLR: WASM precompile skipped: {why}");
            -1
        }
        _ => -1,
    }
}

/// Reads an installed mod's ID and version warning for the launcher list.
///
/// # Safety
/// path is a NUL-terminated UTF-8 string. Free the result with nclr_community_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_local_mod_info(path: *const c_char) -> *mut c_char {
    let info = || {
        if path.is_null() {
            return None;
        }
        let path = unsafe { CStr::from_ptr(path) }.to_str().ok()?;
        let manifest = hzr_community::local_mod_manifest(std::path::Path::new(path))?;
        let version_mismatch = manifest.api != horizon_mod_package::manifest::API
            || manifest
                .wasm
                .as_ref()
                .is_some_and(|wasm| horizon_mod_wasm::layout_mismatch(&manifest.id, wasm.sha512()));
        let side = match manifest.side {
            horizon_mod_package::manifest::Side::Client => "client",
            horizon_mod_package::manifest::Side::Both => "both",
            horizon_mod_package::manifest::Side::Server => "server",
            _ => "client",
        };
        CString::new(
            serde_json::json!({
                "id": manifest.id, "version": manifest.version, "side": side,
                "versionMismatch": version_mismatch,
                "wasmHash": manifest.wasm.as_ref().map(|w| w.sha512()),
                "stateReport": horizon_client_lib::fabric_items::semantic::is_state_report(
                    path.as_ref(), &manifest.id
                ),
                "stateDeclaration": horizon_client_lib::fabric_items::semantic::is_state_declaration(
                    path.as_ref(), &manifest.id
                ),
                "jarProfile": horizon_mod_package::mod_list::jar_profile(&manifest),
                "jarVersion": horizon_mod_package::mod_list::jar_version(&manifest).map(|p| p.version()),
            })
            .to_string(),
        )
        .ok()
    };
    info().map_or(std::ptr::null_mut(), CString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_add_motion(x: f64, y: f64) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::add_ios_motion(x, y);
    #[cfg(not(target_os = "ios"))]
    let _ = (x, y);
}

/// Hardware keyboard/mouse presence, pushed by the UIKit shell's
/// GameController observers. `own_pointer` selects the game's drawn
/// menu cursor driven by GCMouse on iPhone and iPad.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_hardware_input(attached: i32, mouse: i32, own_pointer: i32) {
    #[cfg(target_os = "ios")]
    {
        horizon_client::entry::set_ios_hardware_input(attached != 0, mouse != 0);
        horizon_client::entry::set_ios_hardware_pointer_own(own_pointer != 0);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (attached, mouse, own_pointer);
}

/// The old shell bridge's key entry point: the text view's Enter and Backspace
/// still travel through it. UIKit `UIKey` presses are the keyboard (winit's
/// view), so the only thing left here is the IME's own two keys.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_key(usage: u16, pressed: i32, repeat: i32, modifiers: u8) {
    #[cfg(target_os = "ios")]
    {
        let _ = (repeat, modifiers);
        winit::platform::ios::send_ime_key(usage, pressed != 0);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (usage, pressed, repeat, modifiers);
}

/// A key synthesized by the UIKit shell's native touch-control view (USB HID
/// usage). The game's bindings see the same physical-key event as a hardware
/// keyboard, but it is marked synthetic so it cannot take an iPhone out of
/// touch mode. On-screen click/ scroll/ look use the existing mouse and
/// `horizon_ios_add_motion` entry points.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_synthetic_key(usage: u16, pressed: i32, repeat: i32) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_synthetic_key(usage, pressed != 0, repeat != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = (usage, pressed, repeat);
}

/// A mouse button from the shell's native touch controls. The patched world
/// input path lets an iOS press act at once without first grabbing a pointer
/// (Horizon PE behavior), so this is the same winit mouse-button event a
/// hardware mouse sends.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_synthetic_mouse_button(button: i32, pressed: i32) {
    #[cfg(target_os = "ios")]
    {
        if !(0..=2).contains(&button) {
            return;
        }
        winit::platform::ios::send_mouse_button(button as u8, pressed != 0);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (button, pressed);
}

/// The shell's GameController mouse handlers are gone (winit's own `GCMouse`
/// handlers in `hardware_mouse.rs` deliver the pointer), so these stay as
/// linkable no-ops for the code the shell still carries.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_mouse_motion(dx: f64, dy: f64, x: f64, y: f64) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_mouse_motion(dx, dy, x, y);
    #[cfg(not(target_os = "ios"))]
    let _ = (dx, dy, x, y);
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_mouse_delta(dx: f64, dy: f64) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_mouse_delta(dx, dy);
    #[cfg(not(target_os = "ios"))]
    let _ = (dx, dy);
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_mouse_position(x: f64, y: f64) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_mouse_position(x, y);
    #[cfg(not(target_os = "ios"))]
    let _ = (x, y);
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_mouse_button(button: i32, pressed: i32) {
    if button == 0 { hzr_menu::PRESSED.store(pressed != 0, Ordering::Relaxed); }
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_mouse_button(button.clamp(0, 255) as u8, pressed != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = (button, pressed);
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_hardware_mouse_scroll(dx: f64, dy: f64) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_mouse_scroll(dx, dy);
    #[cfg(not(target_os = "ios"))]
    let _ = (dx, dy);
}

/// High-frequency main-thread heartbeat from the iOS shell: sample GCMouse
/// buttons and reinstall motion, wheel and button handlers that stopped firing.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_poll_hardware_mouse() {
    #[cfg(target_os = "ios")]
    winit::platform::ios::poll_hardware_mouse();
}

/// External-mouse look multiplier from the launcher. It changes only the
/// GameController motion sent to the game, not the menu pointer.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_mouse_look_sensitivity(sensitivity: f64) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::set_mouse_look_sensitivity(sensitivity);
    #[cfg(not(target_os = "ios"))]
    let _ = sensitivity;
}

/// A missing keyboard or a background transition can suppress UIKit's key-up.
/// Release every held hardware key in the view that actually owns keyboard input.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_release_hardware_keys() {
    #[cfg(target_os = "ios")]
    winit::platform::ios::release_hardware_keys();
}

/// An AssistiveTouch or trackpad contact used to be turned into the mouse by the
/// shell; the mouse now comes from winit, so the flag only has to link.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_indirect_pointer_as_mouse(enabled: i32) {
    let _ = enabled;
}

/// Keyboard presence only. Key events are supplied by UIKit UIKey in winit.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_keyboard_connected(connected: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_hardware_keyboard(connected != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = connected;
}

/// Whether the game currently holds the pointer, so the shell can hide its
/// system cursor while playing and restore it for menus.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_pointer_hidden() -> i32 {
    #[cfg(target_os = "ios")]
    {
        i32::from(horizon_client::entry::ios_pointer_hidden())
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// Update display timing without changing the player's frame cap.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_display_hint(hz: u32) {
    #[cfg(target_os = "ios")]
    if (1..=259).contains(&hz) {
        horizon_client::entry::DISPLAY_HINT.store(hz, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = hz;
}

#[cfg(target_os = "ios")]
fn install_native_ui() {
    use horizon_client::entry::ios_launcher::{NATIVE_UI, NativeUi};
    unsafe extern "C" {
        fn nclr_glass_frame(bytes: *const u8, len: usize) -> i32;
        fn nclr_present_mod_panel(owner: *const u8, owner_len: usize, bytes: *const u8, len: usize) -> i32;
    }
    // Both UIKit handlers consume or copy the UTF-8 slices synchronously.
    // SAFETY: pointers and byte lengths come from the same borrowed strings
    // and remain valid for the entire duration of the native calls.
    NATIVE_UI.get_or_init(|| NativeUi {
        glass_frame: |frame| unsafe { nclr_glass_frame(frame.as_ptr(), frame.len()) != 0 },
        mod_panel: |owner, frame| unsafe {
            nclr_present_mod_panel(owner.as_ptr(), owner.len(), frame.as_ptr(), frame.len())
        },
    });
}

/// Only the full launcher has a window to return to.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_attach_launcher() {
    #[cfg(target_os = "ios")]
    {
        install_native_ui();
        horizon_client::entry::ios_launcher::attach();
    }
}

/// Acknowledge only after the event loop has checked the title and drained rendering.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_launcher_parked() -> i32 {
    #[cfg(target_os = "ios")]
    {
        use horizon_client::entry::ios_launcher;
        if ios_launcher::launch_failed() { 2 } else { i32::from(ios_launcher::parked()) }
    }
    #[cfg(not(target_os = "ios"))]
    { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_resume_title() -> i32 {
    #[cfg(target_os = "ios")]
    { i32::from(horizon_client::entry::ios_launcher::resume()) }
    #[cfg(not(target_os = "ios"))]
    { 0 }
}

/// Read the startup checkpoint, or reset it before starting another session.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_boot_stage(reset: i32) -> u32 {
    #[cfg(target_os = "ios")]
    { horizon_client::entry::ios_boot_stage(reset != 0) }
    #[cfg(not(target_os = "ios"))]
    { let _ = reset; 11 }
}

/// Independent completion bits for the launcher. World loading may continue
/// after the title is interactive, so it is not part of the menu denominator.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_menu_tasks(reset: i32) -> u32 {
    #[cfg(target_os = "ios")]
    { horizon_client::entry::ios_menu_tasks(reset != 0) }
    #[cfg(not(target_os = "ios"))]
    { let _ = reset; 0 }
}

/// Whether a screen owns the fingers (the title, a menu, a dialog): the only
/// state in which the shell's virtual mouse sends a right click.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_menu_open() -> i32 {
    #[cfg(target_os = "ios")]
    {
        i32::from(horizon_client::entry::ios_menu_open())
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// What the panel asked the shell to change: a kind in the low 16 bits, the
/// value's bits above (1 = the virtual mouse's speed).
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_take_hub_value() -> u64 {
    #[cfg(target_os = "ios")]
    {
        horizon_client::entry::take_ios_hub_value()
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// The shell's virtual mouse speed, so the panel can show the real value.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_virtual_mouse_speed(speed: f64) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_virtual_mouse_speed(speed as f32);
    #[cfg(not(target_os = "ios"))]
    let _ = speed;
}

/// The shell's native menu pointer owns the menu's raw touches: while the
/// flag is on, the game stops drawing its own L/R pair (the shell's overlay
/// draws one) and keeps its raw-touch routing as a fallback for overlays
/// that never appear.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_native_menu_pointer(enabled: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_native_menu_pointer(enabled != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = enabled;
}

/// Forwards a native overlay touch to the engine's `touch_input` mod hook
/// (phase: 0 land, 1 move, 2 lift, 3 cancel; point: 0..1 fractions). The
/// mod's claim result is read with `horizon_ios_touch_claim_result` on the
/// following frame.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_touch_claim(id: u64, phase: i32, x: f32, y: f32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::push_ios_touch_claim(id, phase, [x, y]);
    #[cfg(not(target_os = "ios"))]
    let _ = (id, phase, x, y);
}

/// `1` claimed by a mod, `0` free for the shell's relay, `-1` until the
/// game ran the hook for this finger.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_touch_claim_result(id: u64) -> i32 {
    #[cfg(target_os = "ios")]
    match horizon_client::entry::ios_touch_claimed(id) {
        Some(true) => 1,
        Some(false) => 0,
        None => -1,
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = id;
        -1
    }
}

/// Drops the claim result of a finger that ended, so a reused touch id
/// cannot inherit a stale mod decision.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_touch_claim_clear(id: u64) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::clear_ios_touch_claim(id);
    #[cfg(not(target_os = "ios"))]
    let _ = id;
}

/// Tells the game whether to build and publish the touch snapshot at all.
/// Disabled while the shell's relay is off (a hardware mouse took over), so
/// the game skips the per-frame JSON work.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_touch_snapshot_enabled(enabled: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_touch_snapshot_enabled(enabled != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = enabled;
}

/// Registers a callback the game invokes on the main thread whenever the
/// menu/title state changes, replacing the shell's 80 ms menu poll.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_register_menu_open_callback(
    callback: Option<unsafe extern "C" fn(i32)>,
) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::register_ios_menu_open_callback(callback);
    #[cfg(not(target_os = "ios"))]
    let _ = callback;
}

/// The keypad's menu grid (ESC box and menu buttons) while a menu is open,
/// as JSON rows with screen-fraction rects and the keys they press. Caller
/// owns the string and must free it; NULL when no menu grid was published.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_menu_controls_json() -> *mut c_char {
    #[cfg(target_os = "ios")]
    {
        let json = horizon_client::entry::ios_menu_snapshot();
        if json.is_empty() {
            return std::ptr::null_mut();
        }
        match CString::new(json) {
            Ok(text) => text.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        std::ptr::null_mut()
    }
}

/// The world controls the game is showing this frame, as the JSON snapshot
/// `TouchControls::ios_snapshot` built (rows with screen-fraction rects,
/// pressed states and the keys each row presses). The shell's native relay
/// hit-tests against it and presses the same keys synthetically. The caller
/// owns the returned C string and must free it; NULL when the game showed
/// no touch HUD this frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_touch_controls_json() -> *mut c_char {
    #[cfg(target_os = "ios")]
    {
        let json = horizon_client::entry::ios_touch_snapshot();
        if json.is_empty() {
            return std::ptr::null_mut();
        }
        match CString::new(json) {
            Ok(text) => text.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        std::ptr::null_mut()
    }
}

/// The shell reactivated the audio session after a call, keyboard dictation or a
/// route change: open the output again, since the Core Audio unit may have stopped
/// without an error cpal can see.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_audio_output_changed() {
    #[cfg(target_os = "ios")]
    horizon_client::audio::request_output_reopen();
}

/// The shell's bubble opened or closed the in-game touch settings panel.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_touch_hub(open: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_touch_hub(open != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = open;
}

/// What the panel asked the shell to do: 1 toggle the virtual mouse, 2 close.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_take_touch_hub_action() -> u32 {
    #[cfg(target_os = "ios")]
    {
        horizon_client::entry::take_ios_hub_action()
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// A touch setting changed in the shell's floating panel: 1 hitbox, 2 attack
/// speed, 3 layout editor, 4 look sensitivity. The game applies it next frame.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_touch_option(option: i32, value: f64) {
    #[cfg(target_os = "ios")]
    {
        if (1..=12).contains(&option) && value.is_finite() {
            horizon_client::entry::push_ios_touch_option(option as u16, value as f32);
        }
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (option, value);
}

/// A pad pulse waiting for the shell: intensity in the low 16 bits, the
/// milliseconds in the next 16, zero when there is none. iOS has no motor call
/// on `GCController`, so the shell plays it through Core Haptics.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_take_rumble() -> u64 {
    #[cfg(target_os = "ios")]
    {
        horizon_client::entry::take_ios_rumble()
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// A touch control's haptic tick waiting for the shell: 0 none, 1 light,
/// 2 selection, 3 rigid, cleared once taken. The shell reads it every frame
/// and plays it on the phone's own haptics, as Horizon PE does.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_take_touch_haptic() -> u32 {
    u32::from(horizon_client::entry::take_ios_touch_haptic())
}

#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_locked_mouse_cursor(locked: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_locked_mouse_cursor(locked != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = locked;
}

/// Selects the engine-owned relative menu pointer. Gameplay retains native touch.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_virtual_mouse_mode(enabled: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_virtual_mouse_mode(enabled != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = enabled;
}

/// Enter and Backspace from the native composition view. Hardware keyboards
/// are handled exclusively by Horizon PE's UIKit press route in winit.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_text_key(usage: u16, pressed: i32) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::send_ime_key(usage, pressed != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = (usage, pressed);
}

/// Lifecycle state for pacing, independent of the key window and input capture.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_game_foreground(active: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_game_foreground(active != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = active;
}

/// UIKit knows when the last finger or pencil has left the display.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_touches_idle(idle: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_touches_idle(idle != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = idle;
}

/// Reset the iOS gamepad input when the native profile changes or stops.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_gamepad_device(family: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_gamepad_device(family);
    #[cfg(not(target_os = "ios"))]
    let _ = family;
}

/// Full state of the current iOS GameController extended gamepad.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_gamepad_state(
    buttons: u32,
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
    left_trigger: f32,
    right_trigger: f32,
) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_gamepad_state(
        buttons,
        [left_x, left_y],
        [right_x, right_y],
        [left_trigger, right_trigger],
    );
    #[cfg(not(target_os = "ios"))]
    let _ = (
        buttons,
        left_x,
        left_y,
        right_x,
        right_y,
        left_trigger,
        right_trigger,
    );
}

/// Committed text from the shell's IME view. The game sees the same
/// `WindowEvent::Ime(Commit)` a desktop input method sends, so the text lands
/// in the focused box through `ime_commit` (dialog fields and Chinese both).
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_text_commit(value: *const c_char) {
    #[cfg(target_os = "ios")]
    if let Some(value) = text(value) {
        winit::platform::ios::send_ime_commit(&value);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = value;
}

/// Vertical edges are fractions of view height, horizontal insets of view width.
/// Equal edges clear the keyboard when it leaves the window.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_keyboard_layout(
    top: f64,
    bottom: f64,
    safe_top: f64,
    safe_bottom: f64,
    safe_left: f64,
    safe_right: f64,
) {
    hzr_menu::safe_area([safe_left as f32, safe_top as f32, safe_right as f32, safe_bottom as f32]);
    #[cfg(target_os = "ios")]
    horizon_client::chat::set_ios_keyboard_frame(
        [top, bottom, safe_top, safe_bottom],
        [safe_left, safe_right],
    );
    #[cfg(not(target_os = "ios"))]
    let _ = (top, bottom, safe_top, safe_bottom, safe_left, safe_right);
}

/// Hands the text-input view to the UIKit shell. While these hooks are
/// installed, `set_ime_allowed` shows the shell's IME-capable view (a real
/// UITextView, so a Chinese keyboard can compose) instead of winit's plain
/// key-input view.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_text_input_hooks(
    begin: Option<extern "C" fn()>,
    end: Option<extern "C" fn()>,
) {
    #[cfg(target_os = "ios")]
    winit::platform::ios::set_ime_hooks(begin, end);
    #[cfg(not(target_os = "ios"))]
    let _ = (begin, end);
}

/// The shell's native file picker hook for a client mod's `ClientHost::pick_data_files`:
/// `request` names the import, `destination` is the absolute directory the chosen files are
/// copied into (the mod's `data_files()` root), and `extensions` is a comma-separated list of
/// lowercase extensions without dots. Called on the game thread.
type FilePickerHook = extern "C" fn(request: u64, destination: *const c_char, extensions: *const c_char);

static FILE_PICKER_HOOK: OnceLock<FilePickerHook> = OnceLock::new();

/// Hands the shell's native file picker to the engine. While installed, a client mod's
/// `ClientHost::pick_data_files` call reaches `hook`; the shell reports the outcome back
/// with [`horizon_ios_file_picker_done`].
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_file_picker_hook(hook: Option<FilePickerHook>) {
    let Some(hook) = hook else {
        horizon_client::data_import::set_picker(None);
        return;
    };
    let _ = FILE_PICKER_HOOK.set(hook);
    horizon_client::data_import::set_picker(Some(|request, destination, extensions| {
        let Some(hook) = FILE_PICKER_HOOK.get() else {
            horizon_client::data_import::complete(request, -1);
            return;
        };
        let Ok(destination) = CString::new(destination) else {
            horizon_client::data_import::complete(request, -1);
            return;
        };
        let Ok(extensions) = CString::new(extensions.join(",")) else {
            horizon_client::data_import::complete(request, -1);
            return;
        };
        hook(request, destination.as_ptr(), extensions.as_ptr());
    }));
}

/// Reports the shell's file picker outcome for request `request`: how many files it copied
/// into the destination directory, `0` when the player cancelled, or a negative number when
/// the picker could not be shown.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_file_picker_done(request: u64, copied: i32) {
    horizon_client::data_import::complete(request, copied);
}

/// A touch from the shell's window-level forwarder: id, phase (0 started,
/// 1 moved, 2 ended, 3 cancelled) and physical pixels. Used when iOS 17/18
/// does not deliver touches to winit's view itself.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_touch(id: u64, phase: i32, x: f64, y: f64) {
    hzr_menu::PRESSED.store(phase <= 1, Ordering::Relaxed);
    #[cfg(target_os = "ios")]
    {
        use std::sync::atomic::{AtomicU32, Ordering};
        // The shell's bridge already logs that it forwarded; this line proves
        // the event crossed the C ABI into winit's queue. stderr is redirected
        // to Documents/engine.log while the engine runs.
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let phase = phase.clamp(0, 3) as u8;
        if phase == 0 {
            let count = STARTS.fetch_add(1, Ordering::Relaxed);
            if count < 10 {
                eprintln!("Horizon: shell touch start id={id} at {x:.0},{y:.0} (#{count})");
            }
        }
        winit::platform::ios::send_touch(id, phase, x, y);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (id, phase, x, y);
}

/// The shell's virtual-mouse drag is active: one finger is turning the view.
/// The touch layer leaves that finger's look to the shell's own motion.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_virtual_mouse(active: i32) {
    #[cfg(target_os = "ios")]
    horizon_client::entry::set_ios_virtual_mouse(active != 0);
    #[cfg(not(target_os = "ios"))]
    let _ = active;
}

/// Returns a NUL-terminated UTF-8 diagnostics string owned by this library.
///
/// The pointer stays valid for the lifetime of the process.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_diagnostics() -> *const c_char {
    DIAGNOSTICS
        .get_or_init(|| {
            let mappings = horizon_client_lib::keybinds::all_mappings().count();
            let text = format!(
                "NCLR iOS development shell\n\
                 Rust core: {}\n\
                 Minecraft target: {}\n\
                 Build arch: {}\n\
                 Input mappings: {mappings}\n\
                 Status: client library linked, game entry not wired yet",
                env!("CARGO_PKG_VERSION"),
                horizon_core::VANILLA_VERSION,
                std::env::consts::ARCH,
            );
            CString::new(text).expect("diagnostics contain no NUL")
        })
        .as_ptr()
}

/// A trivial linked-core check the UIKit shell can display.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_self_test() -> i32 {
    // Read a real value from horizon-core so the linker cannot drop the crate.
    if horizon_core::VANILLA_VERSION.is_empty() {
        1
    } else {
        0
    }
}

/// Starts the game on the launcher's UIKit main thread. A container may
/// have started that thread with a much smaller stack than our IPA requests.
///
/// `resources` must point at a directory prepared by `horizon-prepare`;
/// `game_dir` must be writable (the app's Documents directory).
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_run(resources: *const c_char, game_dir: *const c_char) -> i32 {
    if resources.is_null() || game_dir.is_null() {
        return 2;
    }
    #[cfg(target_os = "ios")]
    {
        horizon_guest_stack::refresh_ios_budget();
        horizon_guest_stack::run_ios_main(|| run_engine(resources, game_dir)).unwrap_or_else(|error| {
            eprintln!("Horizon: iOS main stack unavailable: {error}");
            5
        })
    }
    #[cfg(not(target_os = "ios"))]
    run_engine(resources, game_dir)
}

fn load_session(
    launch: &horizon_mod_package::selection::LaunchArguments,
) -> horizon_mod_package::selection::StartupPackages {
    // Content and behaviour are one mod: load the wasm group before the
    // game selects content, so a refused behaviour also hides its
    // models and items (`code_startup_refused`).
    let (mut wasm, packages) =
        horizon_mod_wasm::load_installed(launch, &horizon_client::logging::player_dir());
    // The launcher's Mods page reads this after the run; a refused
    // behaviour also disables that mod's content (`startup_refused`).
    let _ = WASM_REFUSAL_REPORT.set(launch.context.game_dir.join("nclr-wasm-refusals.txt"));
    let report: String = wasm
        .refused
        .iter()
        .map(|(id, why)| format!("{id}\t{why}\n"))
        .collect();
    let _ = std::fs::write(
        launch.context.game_dir.join("nclr-wasm-refusals.txt"),
        report,
    );
    let mods = std::mem::take(&mut wasm.mods);
    mod_api::__private::install(mods.into());
    packages
}

// Keep the startup frame off the host stack even with release LTO.
#[inline(never)]
fn run_engine(resources: *const c_char, game_dir: *const c_char) -> i32 {
    let resources = match unsafe { CStr::from_ptr(resources) }.to_str() {
        Ok(path) => PathBuf::from(path),
        Err(_) => return 2,
    };
    let game_dir = match unsafe { CStr::from_ptr(game_dir) }.to_str() {
        Ok(path) => PathBuf::from(path),
        Err(_) => return 2,
    };
    let entry_started = std::time::Instant::now();
    eprintln!("Horizon: iOS run: entering game directory");
    // Game::game_dir() is the process working directory. The iOS shell keeps
    // resources in the bundle but all writable packs/mods live in game_dir;
    // without this the game looks in the app bundle for shaderpacks/ and
    // resourcepacks and never sees the launcher's copies.
    if let Err(error) = std::env::set_current_dir(&game_dir) {
        eprintln!("Horizon: cannot enter game directory: {error}");
        return 4;
    }
    let startup = match horizon_client::entry::prepare_ios(resources.clone(), game_dir) {
        Ok(startup) => startup,
        Err(error) => {
            eprintln!("Horizon: {error}");
            return 2;
        }
    };
    eprintln!(
        "Horizon: iOS run: startup options ready after {} ms",
        entry_started.elapsed().as_millis()
    );
    if !ENGINE_INSTALLED.load(Ordering::SeqCst) {
        if let Err(error) = mod_api::__private::initialize() {
            eprintln!("Horizon: mod instrumentation unavailable: {error}");
            return 3;
        }
        if let Err(error) = horizon_engine_slots::install_platform(horizon_engine_slots::Platform {
            install_packages: mod_api::__private::install_packages,
            install_registration_data: mod_api::__private::install_registration_data,
            install_parts: mod_api::__private::install_parts,
            profiler_is_enabled: mod_api::__private::profiler::is_enabled,
            profiler_start: mod_api::__private::profiler::start,
            profiler_stop: mod_api::__private::profiler::stop,
            profiler_summary: mod_api::__private::profiler::summary,
            profiler_firefox_profile: mod_api::__private::profiler::firefox_profile,
            profiler_rotate: mod_api::__private::profiler::rotate,
            profiler_trace_set: mod_api::__private::profiler::trace_set,
            profiler_trace_take: mod_api::__private::profiler::trace_take,
            profiler_set_turn: mod_api::__private::profiler::set_turn,
        }) {
            eprintln!("Horizon: engine platform unavailable: {error}");
            return 3;
        }
        mod_render::render::install();
        ENGINE_INSTALLED.store(true, Ordering::SeqCst);
    }
    eprintln!(
        "Horizon: iOS run: platform installed; entering entry::start after {} ms",
        entry_started.elapsed().as_millis()
    );
    horizon_client::entry::install_ios_sessions(horizon_client::entry::IosSessions {
        resources,
        load: load_session,
        unload: horizon_mod_wasm::shutdown_session,
    });
    horizon_client::entry::start(
        horizon_mod_package::runtime::Runtime::default(),
        |_, launch| (load_session(launch), ()),
        horizon_client::entry::CodeRuntime {
            initialize: |inventory| {
                horizon_mod_wasm::initialize(inventory);
                if let Some(path) = WASM_REFUSAL_REPORT.get() {
                    let report: String = horizon_mod_wasm::refused()
                        .iter()
                        .map(|(id, why)| format!("{id}\t{why}\n"))
                        .collect();
                    if let Err(error) = std::fs::write(path.as_ref(), report) {
                        eprintln!("write wasm initialization refusals: {error}");
                    }
                }
            },
            refusal: |id| horizon_mod_wasm::refusal(id).map(|reason| reason.to_string()),
            startup_refused: |id| {
                horizon_mod_wasm::refused()
                    .iter()
                    .any(|(owner, _)| owner == id)
            },
        },
        startup,
    );
    eprintln!(
        "Horizon: iOS run: entry::start returned after {} ms",
        entry_started.elapsed().as_millis()
    );
    0
}
static WASM_REFUSAL_REPORT: horizon_core::session::Slot<PathBuf> = horizon_core::session::Slot::new();

/// The resource tables a prepared folder cannot boot without (`route3/AUDIT.md`).
///
/// Only the ones the device cannot derive: `assets/`, `data/` and most of
/// `worldgen/` are produced from the player's own jar.
const REQUIRED_TABLES: [&str; 16] = [
    "facts.json",
    "gameplay-facts.json",
    "block-behaviours.json",
    "model-states.json",
    "occlusion.nbt",
    "cached-collision.nbt",
    "movement-properties.nbt",
    "render-definitions.json",
    "attributes.json",
    "landing-definitions.json",
    "items.json",
    "entity-types.json",
    "command-registries.json",
    "commands.json",
    "registries.json",
    "player-float-ids.json",
];

/// Why `resources` cannot boot, or null when it can.
///
/// The UIKit shell calls this before `horizon_ios_run`, so a half-copied folder
/// names what is missing instead of failing inside the loader. The returned
/// string is owned by this library and never freed.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_check_resources(resources: *const c_char) -> *const c_char {
    if resources.is_null() {
        // A NULL path is a caller bug, not a prepared folder: say so instead of
        // answering "fine" and letting the loader fail later.
        return CString::new("resources path is null")
            .expect("no NUL")
            .into_raw();
    }
    let Ok(text) = (unsafe { CStr::from_ptr(resources) }).to_str() else {
        return CString::new("resources path is not UTF-8")
            .expect("no NUL")
            .into_raw();
    };
    let root = std::path::Path::new(text);
    let mut gaps: Vec<String> = Vec::new();
    if !root.join("horizon-resources.json").is_file() {
        gaps.push("horizon-resources.json is missing: the folder was never prepared".to_owned());
    }
    if !root.join("horizon-prepare.json").is_file() {
        gaps.push("horizon-prepare.json is missing: another preparer made this folder".to_owned());
    }
    for name in REQUIRED_TABLES {
        if !root.join(name).is_file() {
            gaps.push(name.to_owned());
        }
    }
    if !root.join("assets").is_dir() {
        gaps.push("assets/ is missing".to_owned());
    }
    if gaps.is_empty() {
        return std::ptr::null();
    }
    match CString::new(gaps.join("; ")) {
        Ok(message) => message.into_raw() as *const c_char,
        Err(_) => std::ptr::null(),
    }
}

/// Assembles a resource tree from a shipped bundle and the player's own copy.
///
/// `hzr-device` does the work (`assemble_clean`); this is the C ABI the UIKit
/// shell calls before `horizon_ios_run`. Returns null on success, otherwise a
/// message owned by this library.
///
/// This needs `hzr-device` vendored at `crates/hzr-device` and depended on by
/// this crate; see `route3/patches/002-NOTES.md`.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_assemble(
    bundle: *const c_char,
    client_jar: *const c_char,
    index: *const c_char,
    store: *const c_char,
    out: *const c_char,
) -> *const c_char {
    let text = |pointer: *const c_char| -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .ok()
            .map(str::to_owned)
    };
    let (Some(bundle), Some(client_jar), Some(index), Some(store), Some(out)) = (
        text(bundle),
        text(client_jar),
        text(index),
        text(store),
        text(out),
    ) else {
        return message("assemble needs five UTF-8 paths");
    };
    match hzr_device::assemble_clean(
        std::path::Path::new(&bundle),
        std::path::Path::new(&client_jar),
        std::path::Path::new(&index),
        std::path::Path::new(&store),
        std::path::Path::new(&out),
    ) {
        Ok(_) => std::ptr::null(),
        Err(error) => message(&error),
    }
}

/// Assembles the resource tree from the player's own `client.jar` alone:
/// every table is generated on device, so no Mojang-derived data ships in the
/// bundle. Returns null on success, otherwise a message owned by the library.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_assemble_from_jar(
    client_jar: *const c_char,
    index: *const c_char,
    store: *const c_char,
    out: *const c_char,
) -> *const c_char {
    let text = |pointer: *const c_char| -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .ok()
            .map(str::to_owned)
    };
    let (Some(client_jar), Some(index), Some(store), Some(out)) =
        (text(client_jar), text(index), text(store), text(out))
    else {
        return message("assemble needs four UTF-8 paths");
    };
    match hzr_device::assemble_from_jar_clean(
        std::path::Path::new(&client_jar),
        std::path::Path::new(&index),
        std::path::Path::new(&store),
        std::path::Path::new(&out),
    ) {
        Ok(_) => std::ptr::null(),
        Err(error) => message(&error),
    }
}

/// A C string this library owns for the rest of the process.
fn message(text: &str) -> *const c_char {
    CString::new(text.replace('\0', " "))
        .map(|value| value.into_raw() as *const c_char)
        .unwrap_or(std::ptr::null())
}

/// Downloads the player's own Minecraft from Mojang: the version's jar, its asset
/// index, and the asset subtrees the assembly imports.
///
/// `hzr-download` does the work, verifying every file against the SHA-1 the
/// version JSON or the asset index publishes. Returns null on success, otherwise
/// a message owned by this library.
///
/// The download needs no account: Mojang's CDN is public. Checking that the
/// player owns the game is the shell's business, before it calls this.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_fetch(
    version: *const c_char,
    jar_dir: *const c_char,
    store_dir: *const c_char,
) -> *const c_char {
    let text = |pointer: *const c_char| -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .ok()
            .map(str::to_owned)
    };
    let (Some(version), Some(jar_dir), Some(store_dir)) =
        (text(version), text(jar_dir), text(store_dir))
    else {
        return message("fetch needs three UTF-8 paths");
    };
    match fetch_into(&version, &jar_dir, &store_dir) {
        Ok(()) => std::ptr::null(),
        Err(error) => message(&error),
    }
}

fn fetch_into(version: &str, jar_dir: &str, store_dir: &str) -> Result<(), String> {
    use std::path::Path;
    let jar_dir = Path::new(jar_dir);
    let store = Path::new(store_dir);
    std::fs::create_dir_all(jar_dir).map_err(|e| format!("{}: {e}", jar_dir.display()))?;
    std::fs::create_dir_all(store).map_err(|e| format!("{}: {e}", store.display()))?;

    let transport = hzr_download::HttpTransport::new();
    let concurrency = std::env::var("NCLR_RESOURCE_DOWNLOAD_CONCURRENCY")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .map(|value| value.clamp(1, 64))
        .unwrap_or(4);
    // The download itself is public. A release build sets HORIZON_ACCESS_TOKEN
    // once the player signs in, and then a first run has to prove ownership
    // before a single byte is fetched.
    if let Ok(token) = std::env::var("HORIZON_ACCESS_TOKEN") {
        let token = token.trim();
        if !token.is_empty() && !hzr_download::owns_game(&transport, token)? {
            return Err("this account does not own Minecraft: Java Edition".into());
        }
    }
    let reference = hzr_download::resolve(&transport, version)?;
    let json = hzr_download::version_json(&transport, &reference)?;

    // The jar and the asset index first: the index lists the objects.
    let root = hzr_download::root_files(&json, jar_dir, store);
    let report = hzr_download::download_with_concurrency(&transport, &root, concurrency, |_, _| {});
    if !report.is_clean() {
        let (what, why) = &report.failures[0];
        return Err(format!("{what}: {why}"));
    }

    let index_path = store
        .join("indexes")
        .join(format!("{}.json", json.asset_index.id));
    let bytes = std::fs::read(&index_path).map_err(|e| format!("{}: {e}", index_path.display()))?;
    let index = hzr_fetch::AssetIndex::parse(&bytes)?;
    // Only what the assembly imports: fonts, languages, the panorama and the
    // built-in packs. Everything else comes out of the jar.
    let objects = hzr_download::plan::object_files_where(&index, store, |name| {
        name.starts_with("minecraft/font/")
            || name.starts_with("minecraft/lang/")
            || name.starts_with("minecraft/textures/gui/title/background/")
            || name.starts_with("minecraft/resourcepacks/")
            || name == "pack.mcmeta"
    });
    let report =
        hzr_download::download_with_concurrency(&transport, &objects, concurrency, |_, _| {});
    if !report.is_clean() {
        let (what, why) = &report.failures[0];
        return Err(format!("{what}: {why}"));
    }
    Ok(())
}

/// Starts the device-code sign-in: the shell shows `user_code` and opens
/// `verification_uri`, then polls.
///
/// Answers one string, newline-separated, because the shell parses it without a
/// JSON dependency:
///
/// ```text
/// ok
/// <device_code>        kept by the shell, never shown
/// <user_code>          what the player types
/// <verification_uri>   where they type it
/// <interval>           seconds between polls
/// ```
///
/// or `error` and a message on the next line.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_auth_start(client_id: *const c_char) -> *const c_char {
    let Some(client_id) = text(client_id) else {
        return auth_message("auth: client id is not UTF-8");
    };
    let transport = hzr_download::HttpTransport::new();
    match hzr_download::auth::start(&transport, &client_id) {
        Ok(code) => auth_message(&format!(
            "ok\n{}\n{}\n{}\n{}",
            code.device_code, code.user_code, code.verification_uri, code.interval
        )),
        Err(error) => auth_message(&format!("error\n{}", error.replace(['\r', '\n'], " "))),
    }
}

/// Polls the token endpoint once.
///
/// Answers `pending`, `slow_down`, `token` and the token on the next line, or
/// `error` and a message on the next line.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_auth_poll(
    client_id: *const c_char,
    device_code: *const c_char,
) -> *const c_char {
    let (Some(client_id), Some(device_code)) = (text(client_id), text(device_code)) else {
        return auth_message("error\nauth: paths are not UTF-8");
    };
    let transport = hzr_download::HttpTransport::new();
    match hzr_download::auth::poll(&transport, &client_id, &device_code) {
        Ok(hzr_download::auth::Poll::Pending) => auth_message("pending"),
        Ok(hzr_download::auth::Poll::SlowDown) => auth_message("slow_down"),
        Ok(hzr_download::auth::Poll::Token(token)) => auth_message(&format!("token\n{token}")),
        Err(error) => auth_message(&format!("error\n{}", error.replace(['\r', '\n'], " "))),
    }
}

/// A Microsoft access token 鈫?the Minecraft access token, which is what the
/// player's identity and `owns_game` use. Answers `token` and the token on the
/// next line, or `error` and a message on the next line.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_auth_minecraft(microsoft_token: *const c_char) -> *const c_char {
    let Some(microsoft_token) = text(microsoft_token) else {
        return auth_message("error\nauth: the token is not UTF-8");
    };
    let transport = hzr_download::HttpTransport::new();
    match hzr_download::auth::from_microsoft(&transport, &microsoft_token) {
        Ok(token) => auth_message(&format!("token\n{token}")),
        Err(error) => auth_message(&format!("error\n{}", error.replace(['\r', '\n'], " "))),
    }
}

/// A NUL-terminated UTF-8 argument, or None.
fn text(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .ok()
        .map(str::to_owned)
}

/// A string this library owns, exactly as built.
///
/// Newlines are the protocol here, so this must not touch them. Error messages
/// are flattened where they are built, not here.
fn auth_message(text: &str) -> *const c_char {
    CString::new(text.replace('\0', " "))
        .map(|value| value.into_raw() as *const c_char)
        .unwrap_or(std::ptr::null())
}

/// Deletes the downloads once the tree is assembled.
///
/// About 142 MiB that the player's device can have back, and that Mojang's CDN
/// can supply again. Refuses unless the folders look like the ones
/// `horizon_ios_fetch` wrote. Returns null on success, otherwise a message.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_forget_downloads(
    jar_dir: *const c_char,
    store_dir: *const c_char,
) -> *const c_char {
    let (Some(jar_dir), Some(store_dir)) = (text(jar_dir), text(store_dir)) else {
        return message("clean needs two UTF-8 paths");
    };
    let jar = std::path::Path::new(&jar_dir);
    let store = std::path::Path::new(&store_dir);
    match hzr_device::forget_downloads(jar, store) {
        Ok(_) => std::ptr::null(),
        Err(error) => message(&error),
    }
}

/// Read or stage a menu. `activate` is only used by the launcher at a new game
/// session. Inspecting another instance never changes the running game's menu.
///
/// # Safety
/// All three inputs must be valid, NUL-terminated UTF-8 strings for this call.
/// Release the result with horizon_ios_free_string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_game_menu(
    op: *const c_char,
    src: *const c_char,
    dst: *const c_char,
) -> *mut c_char {
    if op.is_null() || src.is_null() || dst.is_null() {
        return std::ptr::null_mut();
    }
    let (Ok(op), Ok(src), Ok(dst)) = (unsafe {
        (CStr::from_ptr(op).to_str(), CStr::from_ptr(src).to_str(), CStr::from_ptr(dst).to_str())
    }) else { return std::ptr::null_mut() };
    let root = std::path::Path::new(src);
    let result = if matches!(op, "activate" | "activate-fabric") {
        let (player, version) = dst.split_once('\n').unwrap_or(("", dst));
        hzr_menu::activate_for(root, player, version, op == "activate-fabric");
        hzr_menu::active().map(|m| m.info()).unwrap_or_else(|| serde_json::json!({"active":false}))
    } else if op == "press" {
        serde_json::json!({"queued":hzr_menu::surface::submit(src, dst)})
    } else {
        hzr_menu::request(op, root, std::path::Path::new(dst))
    };
    CString::new(result.to_string()).unwrap_or_default().into_raw()
}

/// Called by the full launcher before starting the game loop. A true result
/// means UIKit has covered this specific frame with a custom page.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_set_menu_presenter(presenter: extern "C" fn(u64) -> bool) {
    hzr_menu::surface::set_presenter(presenter);
}

/// Current foreground menu and available native actions. No allocation per display tick.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_menu_surface() -> u64 {
    hzr_menu::surface::visible()
}

/// True while the last submitted HUD still has an opaque menu cover.
#[unsafe(no_mangle)]
pub extern "C" fn horizon_ios_menu_covered() -> bool {
    hzr_menu::surface::covered()
}

/// Decode imported local Vorbis audio on a worker. Restrict duration, number
/// of channels and decoded bytes independently of compressed file size.
/// # Safety
/// Input is a readable span of len bytes. out_len points to writable storage.
/// The caller releases a non-null result with horizon_ios_free_menu_audio.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_menu_audio(
    input: *const u8,
    len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if input.is_null() || out_len.is_null() || len > 32 * 1024 * 1024 {
        return std::ptr::null_mut();
    }
    let bytes = unsafe { std::slice::from_raw_parts(input, len) };
    let Some(data) = std::panic::catch_unwind(|| menu_vorbis(bytes)).ok().flatten() else {
        return std::ptr::null_mut();
    };
    unsafe { *out_len = data.len() };
    Box::into_raw(data.into_boxed_slice()).cast()
}

/// # Safety
/// Pass exactly the pointer and length returned by horizon_ios_menu_audio, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn horizon_ios_free_menu_audio(data: *mut u8, len: usize) {
    if !data.is_null() {
        unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len))) };
    }
}

fn menu_vorbis(bytes: &[u8]) -> Option<Vec<u8>> {
    use symphonia::core::{audio::SampleBuffer, io::MediaSourceStream, probe::Hint};
    if !bytes.starts_with(b"OggS") { return None }
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes.to_vec())), Default::default());
    let mut reader = symphonia::default::get_probe()
        .format(&Hint::new(), stream, &Default::default(), &Default::default()).ok()?.format;
    let track = reader.default_track()?;
    let id = track.id;
    let rate = track.codec_params.sample_rate?;
    if !(8000..=96000).contains(&rate) { return None }
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &Default::default()).ok()?;
    let mut wav = b"RIFF....WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data....");
    let cap = (rate as usize * 2 * 480).min(48 * 1024 * 1024);
    for _ in 0..100_000 {
        let Ok(packet) = reader.next_packet() else { break };
        if packet.track_id() != id { continue }
        let decoded = decoder.decode(&packet).ok()?;
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if spec.rate != rate || !(1..=8).contains(&channels) || decoded.capacity() > 65536 { return None }
        let mut buffer = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        for chunk in buffer.samples().chunks_exact(channels) {
            let x = chunk.iter().map(|v| i32::from(*v)).sum::<i32>() / channels as i32;
            wav.extend((x as i16).to_le_bytes());
        }
        if wav.len() >= cap { break }
    }
    let n = u32::try_from(wav.len()).ok()?;
    if n <= 44 { return None }
    wav[4..8].copy_from_slice(&(n - 8).to_le_bytes());
    wav[40..44].copy_from_slice(&(n - 44).to_le_bytes());
    Some(wav)
}
