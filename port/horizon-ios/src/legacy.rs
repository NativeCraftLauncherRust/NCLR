//! C ABI bridge for the native Minecraft 1.12.2 runtime (`hzr-legacy-runtime`).
//!
//! The UIKit shell can open a 1.12.2 world, feed per-tick input, render a
//! chunk mesh and save without going through the 26.3 Horizon client. Every
//! function returning `*mut c_char` hands ownership to the caller; free it
//! with `hzr_legacy_free_string` (or `horizon_ios_free_string`).

use hzr_legacy_runtime::world::ChunkPos;
use hzr_legacy_runtime::session::{LegacySession, SessionInput};
use hzr_legacy_runtime::software::SoftwareRenderer;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type SessionHandle = Arc<Mutex<LegacySession>>;

static SESSIONS: OnceLock<Mutex<HashMap<i32, SessionHandle>>> = OnceLock::new();
static RENDERERS: OnceLock<Mutex<HashMap<i32, SoftwareRenderer>>> = OnceLock::new();
static NEXT_HANDLE: AtomicI32 = AtomicI32::new(1);
static LAST_ERROR: OnceLock<Mutex<String>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<i32, SessionHandle>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn renderers() -> &'static Mutex<HashMap<i32, SoftwareRenderer>> {
    RENDERERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn last_error() -> &'static Mutex<String> {
    LAST_ERROR.get_or_init(|| Mutex::new(String::new()))
}

fn set_error(message: impl Into<String>) -> *mut c_char {
    let message = message.into();
    if let Ok(mut slot) = last_error().lock() {
        *slot = message.clone();
    }
    json_string(&json!({ "ok": false, "error": message }))
}

fn json_string(value: &Value) -> *mut c_char {
    CString::new(value.to_string().replace('\0', " "))
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_text(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .ok()
        .map(str::to_owned)
}

fn lookup(handle: i32) -> Option<SessionHandle> {
    sessions().lock().ok()?.get(&handle).cloned()
}

fn with_session<F: FnOnce(&mut LegacySession) -> Value>(handle: i32, action: F) -> *mut c_char {
    let Some(session) = lookup(handle) else {
        return set_error(format!("unknown legacy session handle {handle}"));
    };
    let mut guard = match session.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    json_string(&action(&mut guard))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hzr_legacy_free_string(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

/// Open an existing 1.12.2 world or create a new one from the exported
/// resource directory (`legacy-export` output). Returns a handle > 0, or 0
/// on failure (details in `hzr_legacy_last_error`).
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_open(
    export_dir: *const c_char,
    world_dir: *const c_char,
    seed: i64,
) -> i32 {
    let (Some(export_dir), Some(world_dir)) = (read_text(export_dir), read_text(world_dir)) else {
        let _ = set_error("legacy open: paths are not valid UTF-8");
        return 0;
    };
    match LegacySession::open(Path::new(&export_dir), Path::new(&world_dir), seed) {
        Ok(session) => {
            let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut map) = sessions().lock() {
                let renderer = SoftwareRenderer::new(Path::new(&export_dir));
                map.insert(handle, Arc::new(Mutex::new(session)));
                if let Ok(mut table) = renderers().lock() {
                    table.insert(handle, renderer);
                }
                return handle;
            }
            let _ = set_error("legacy open: session table unavailable");
            0
        }
        Err(error) => {
            let _ = set_error(error);
            0
        }
    }
}

/// Last open/operation error message (JSON string).
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_last_error() -> *mut c_char {
    let message = last_error().lock().map(|s| s.clone()).unwrap_or_default();
    CString::new(message.replace('\0', " "))
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_close(handle: i32) -> u8 {
    let removed = sessions().lock().ok().and_then(|mut map| map.remove(&handle)).is_some();
    if let Ok(mut table) = renderers().lock() {
        table.remove(&handle);
    }
    u8::from(removed)
}

/// Advance one tick with movement/look input and return the status JSON.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_tick(
    handle: i32,
    forward: f32,
    strafe: f32,
    jump: u8,
    sneak: u8,
    sprint: u8,
    yaw_delta: f32,
    pitch_delta: f32,
    primary: u8,
    hotbar_slot: i32,
) -> *mut c_char {
    with_session(handle, |session| {
        session.step(SessionInput {
            forward,
            strafe,
            jump: jump != 0,
            sneak: sneak != 0,
            sprint: sprint != 0,
            yaw_delta,
            pitch_delta,
            primary: primary != 0,
            hotbar_slot: if (0..9).contains(&hotbar_slot) { Some(hotbar_slot as u8) } else { None },
        });
        session.status_json()
    })
}

/// Use the held item / interact with the targeted block.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_use(handle: i32) -> *mut c_char {
    with_session(handle, |session| {
        let used = session.use_action();
        let mut status = session.status_json();
        status["used"] = json!(used);
        status
    })
}

/// Immediately break the targeted block.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_break(handle: i32) -> *mut c_char {
    with_session(handle, |session| {
        let broken = session.break_target();
        let mut status = session.status_json();
        status["broken"] = json!(broken);
        status
    })
}

/// Perform an inventory/container/crafting action (`select`,
/// `chest_take`, `chest_take_one`, `chest_store`, `furnace_input`,
/// `furnace_fuel`, `furnace_take`, `craft_place`, `craft_take`,
/// `craft_clear`, `close`). `arg` is the slot index where applicable.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_ui_action(handle: i32, action: *const c_char, arg: i32) -> *mut c_char {
    with_session(handle, |session| {
        let name = if action.is_null() { "" } else { unsafe { std::ffi::CStr::from_ptr(action) }.to_str().unwrap_or("") };
        let ok = session.ui_action(name, arg);
        let mut status = session.status_json();
        status["uiActionOk"] = json!(ok);
        status
    })
}

/// Query the player/inventory/target status JSON.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_status(handle: i32) -> *mut c_char {
    with_session(handle, |session| session.status_json())
}

/// Save `level.dat` and region files, returning the updated status JSON.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_save(handle: i32) -> *mut c_char {
    with_session(handle, |session| {
        let result = match session.save() {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        let mut status = session.status_json();
        status["save"] = result;
        status
    })
}

/// Render the player's current view with the CPU software renderer into a
/// caller-owned RGBA8 buffer (`width * height * 4` bytes, top-left origin).
/// Returns 1 on success, 0 on failure (details in `hzr_legacy_last_error`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hzr_legacy_render_frame(
    handle: i32,
    width: u32,
    height: u32,
    chunk_radius: i32,
    rgba: *mut u8,
) -> i32 {
    if rgba.is_null() || width == 0 || height == 0 || width > 1024 || height > 1024 {
        let _ = set_error("legacy render_frame: invalid output buffer or size");
        return 0;
    }
    let Some(session) = lookup(handle) else {
        let _ = set_error(format!("unknown legacy session handle {handle}"));
        return 0;
    };
    let mut table = match renderers().lock() {
        Ok(table) => table,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(renderer) = table.get_mut(&handle) else {
        let _ = set_error(format!("legacy renderer missing for handle {handle}"));
        return 0;
    };
    let mut guard = match session.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let frame = renderer.render_session(&mut guard, width, height, chunk_radius.clamp(1, 8));
    let byte_len = (frame.width as usize) * (frame.height as usize) * 4;
    if frame.pixels.len() != byte_len {
        let _ = set_error("legacy render_frame: renderer returned an incomplete frame");
        return 0;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(frame.pixels.as_ptr(), rgba, byte_len);
    }
    1
}

/// Build a chunk mesh and encode it as JSON vertex arrays.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_render_chunk(handle: i32, chunk_x: i32, chunk_z: i32) -> *mut c_char {
    with_session(handle, |session| session.render_chunk_json(ChunkPos::new(chunk_x, chunk_z)))
}

/// Debug/scripting block setter; returns the updated status JSON.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_set_block(
    handle: i32,
    x: i32,
    y: i32,
    z: i32,
    block: *const c_char,
    meta: u8,
) -> *mut c_char {
    let Some(block) = read_text(block) else {
        return set_error("legacy set_block: block name is not UTF-8");
    };
    with_session(handle, |session| {
        let applied = session.set_block_by_name(x, y, z, &block, meta);
        let mut status = session.status_json();
        status["applied"] = json!(applied);
        status
    })
}

/// Headless smoke test used by the shell diagnostics: opens a session, ticks
/// it `ticks` times, renders the spawn chunk, saves and returns a summary.
#[unsafe(no_mangle)]
pub extern "C" fn hzr_legacy_headless_smoke(
    export_dir: *const c_char,
    world_dir: *const c_char,
    seed: i64,
    ticks: i32,
) -> *mut c_char {
    let (Some(export_dir), Some(world_dir)) = (read_text(export_dir), read_text(world_dir)) else {
        return set_error("legacy smoke: paths are not valid UTF-8");
    };
    let mut session = match LegacySession::open(Path::new(&export_dir), Path::new(&world_dir), seed) {
        Ok(session) => session,
        Err(error) => return set_error(error),
    };
    for _ in 0..ticks.max(0) {
        session.step(SessionInput::default());
    }
    let chunk_x = (session.game.player.pos[0].floor() as i32) >> 4;
    let chunk_z = (session.game.player.pos[2].floor() as i32) >> 4;
    let mesh = session.render_chunk(ChunkPos::new(chunk_x, chunk_z));
    let save_result = session.save();
    let mut status = session.status_json();
    status["chunk"] = json!([chunk_x, chunk_z]);
    status["meshVertices"] = json!(mesh.total_vertices());
    status["save"] = match save_result {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    json_string(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_abi_opens_ticks_renders_and_saves() {
        let Ok(export) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let world = std::env::temp_dir().join(format!("hzr-bridge-world-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&world);
        let export_c = CString::new(export).unwrap();
        let world_c = CString::new(world.to_string_lossy().as_bytes()).unwrap();
        let handle = hzr_legacy_open(export_c.as_ptr(), world_c.as_ptr(), 777);
        assert!(handle > 0, "open failed: {}", last_error().lock().unwrap());
        let tick = hzr_legacy_tick(handle, 0.0, 0.0, 0, 0, 0, 0.0, 0.0, 0, -1);
        assert!(!tick.is_null());
        unsafe { hzr_legacy_free_string(tick); }
        let width = 96u32;
        let height = 54u32;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let ok = unsafe { hzr_legacy_render_frame(handle, width, height, 1, rgba.as_mut_ptr()) };
        assert_eq!(ok, 1, "render failed");
        assert!(rgba.chunks_exact(4).any(|p| p[0] != rgba[0] || p[1] != rgba[1] || p[2] != rgba[2]));
        let save = hzr_legacy_save(handle);
        assert!(!save.is_null());
        let saved = unsafe { CStr::from_ptr(save) }.to_str().unwrap().to_owned();
        unsafe { hzr_legacy_free_string(save); }
        assert!(saved.contains("\"ok\":true"), "save status: {saved}");
        assert_eq!(hzr_legacy_close(handle), 1);
        let _ = std::fs::remove_dir_all(&world);
    }
}
