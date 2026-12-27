//! Signed baseline logic, independent of the user mod registration inventory.
use std::io::Read;
use std::sync::RwLock;
#[path = "regeneration.rs"]
mod regeneration;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Rules {
    schema: u32,
    #[serde(default)]
    apis: Vec<(String, u16, u16, String)>,
    core: String,
    protocol: i32,
    mod_abi: u32,
    profile_sha256: String,
    #[serde(default = "default_autosave")]
    autosave: Vec<[u16; 2]>,
    #[serde(default = "default_known_core")]
    known_core: Vec<i32>,
    heal_ticks: i32,
    food_ticks: i32,
    #[serde(default = "default_fluid_ticks")]
    fluid_ticks: [u16; 3],
    #[serde(default)]
    fluid_registry: Option<Vec<[u8; 2]>>,
    #[serde(default)]
    ingress: Option<Ingress>,
    #[serde(skip)]
    ingress_hook: Option<Clock>,
    #[serde(default)]
    aliases: Vec<Alias>,
    #[serde(default)]
    nbt_transforms: Vec<pack_nbt::NbtTransform>,
}

#[path = "pack_nbt.rs"]
pub mod pack_nbt;

pub fn transform_nbt(scope: &str, name: &str, data: horizon_core::nbt::Tag, write: bool) -> horizon_core::nbt::Tag {
    let Ok(slot) = ACTIVE.read() else { return data };
    let Some(session) = slot.as_ref() else { return data };
    pack_nbt::transform(&session.0.nbt_transforms, scope, name, data, write)
}

pub fn transform_chunk_read(data: &mut horizon_core::nbt::Tag) {
    let Ok(slot) = ACTIVE.read() else { return };
    if let Some(session) = slot.as_ref() {
        pack_nbt::transform_mut(&session.0.nbt_transforms, "chunk", "root", data, false);
    }
}

#[path = "shared-core/registry_snapshot.rs"]
mod snapshot;
use std::collections::BTreeMap;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Alias {
    // Zero is reserved for saved ticks, never a network wildcard.
    wire: i32,
    registry: String,
    names: BTreeMap<String, String>,
}

fn valid_aliases(rows: &[Alias]) -> bool {
    use std::collections::BTreeSet;
    let mut seen = BTreeSet::new();
    rows.len() <= 64 && rows.iter().all(|row| {
        let mut targets = BTreeSet::new();
        let scope = match row.wire {
            0 => matches!(row.registry.as_str(), "minecraft:block" | "minecraft:fluid"),
            777 | 779 => true,
            _ => false,
        };
        scope && snapshot::valid_id(&row.registry) && seen.insert((row.wire, &row.registry))
            && (1..=4096).contains(&row.names.len())
            && row.names.iter().all(|(old, new)| {
                snapshot::valid_id(old) && snapshot::valid_id(new) && !row.names.contains_key(new)
                    && targets.insert(new)
            })
    })
}

pub fn apply_registry_aliases<T>(wire: i32, registry: &str, entries: &mut [T],
    id: impl Fn(&T) -> &str, set_id: impl FnMut(&mut T, String)) -> Result<(), String> {
    if wire == 0 { return Ok(()); }
    let slot = ACTIVE.read().map_err(|_| "registry unavailable")?;
    let Some(row) = slot.as_ref().and_then(|s| s.0.aliases.iter()
        .find(|r| r.wire == wire && r.registry == registry)) else { return Ok(()) };
    snapshot::apply_entries(entries, &row.names, id, set_id)
}

pub fn saved_tick_id(registry: &str, name: &str, lookup: impl Fn(&str) -> Option<u32>) -> Option<u32> {
    if let Some(id) = lookup(name) { return Some(id); }
    let mapped = {
        let slot = ACTIVE.read().ok()?;
        slot.as_ref()?.0.aliases.iter().find(|r| r.wire == 0 && r.registry == registry)?
            .names.get(name)?.clone()
    };
    lookup(&mapped)

}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Ingress {
    overdue_ms: u32,
    frame_us: u32,
    catchup_us: u32,
}

impl Ingress {
    fn valid(self) -> bool {
        (10..=100).contains(&self.overdue_ms)
            && (250..=2000).contains(&self.frame_us)
            && (self.frame_us..=6000).contains(&self.catchup_us)
    }
}

// Snapshot once per network turn. No registry lock during packet processing.
fn default_autosave() -> Vec<[u16; 2]> { vec![[0, 300]] }

fn valid_autosave(rows: &[[u16; 2]]) -> bool {
    (1..=8).contains(&rows.len()) && rows[0][0] == 0
        && rows.windows(2).all(|pair| pair[0][0] < pair[1][0])
        && rows.iter().all(|&[rate, secs]| rate <= 10000 && (60..=300).contains(&secs))
}

fn scheduled_ticks(rows: &[[u16; 2]], rate: f32) -> Option<i64> {
    let row = rows.iter().rev().find(|row| rate >= f32::from(row[0]))?;
    Some(i64::from((rate * f32::from(row[1])) as i32).max(100))
}

pub fn autosave_ticks(rate: f32) -> Option<i64> {
    let slot = ACTIVE.read().ok()?;
    scheduled_ticks(&slot.as_ref()?.0.autosave, rate)
}

pub fn ingress_budget() -> Option<(std::time::Duration, std::time::Duration, std::time::Duration)> {
    use std::time::Duration;
    let policy = ACTIVE.read().ok()?.as_ref()?.0.ingress?;
    Some((Duration::from_millis(policy.overdue_ms.into()),
          Duration::from_micros(policy.frame_us.into()),
          Duration::from_micros(policy.catchup_us.into())))
}

// One bounded guest call per nonempty frame, never per packet or inside a bundle.
pub fn ingress_turn(age: std::time::Duration, queued: usize, frame: bool)
    -> Option<(std::time::Duration, std::time::Duration, std::time::Duration)> {
    use std::time::Duration;
    let slot = ACTIVE.read().ok()?;
    let rules = &slot.as_ref()?.0;
    let policy = rules.ingress?;
    let limit = Duration::from_millis(policy.overdue_ms.into());
    let fallback = if age >= limit { policy.catchup_us } else { policy.frame_us };
    let mut budget = fallback;
    if frame && queued != 0 && let Some(hook) = &rules.ingress_hook {
        let args = [age.as_micros().min(u32::MAX as u128) as f64,
            f64::from(policy.overdue_ms) * 1000., policy.frame_us.into(),
            policy.catchup_us.into(), queued.min(u32::MAX as usize) as f64];
        if let Some(value) = hook(args)
            && value.fract() == 0. && (args[2]..=args[3]).contains(&value) {
            budget = value as u32;
        }
    }
    Some((limit, Duration::from_micros(budget.into()), Duration::from_micros(policy.catchup_us.into())))
}

// One admission for both decisions. Never apply half of an ACK policy.
pub fn batch_ack(request: f32, previous: f32, busy: bool, window: u32) -> Option<(f32, u32)> {
    let slot = ACTIVE.read().ok()?;
    let rules = &slot.as_ref()?.0;
    let call = rules.ingress_hook.as_ref()?;
    if !(0.01..=512.).contains(&request) || !(1..=10).contains(&window) { return None; }
    let decide = |op| call([request.into(), previous.into(), busy as u8 as f64, window.into(), op]);
    let rate = decide(-1.)?;
    let next = decide(-2.)?;
    let ceiling = if rules.protocol == 777 { request.min(64.) } else { request };
    if !(f64::from(0.01_f32)..=f64::from(ceiling)).contains(&rate)
        || !(1.0..=10.).contains(&next) || next.fract() != 0. { return None; }
    Some((rate as f32, next as u32))
}

type Schedule = Box<dyn Fn([f64; 5]) -> f64 + Send + Sync>;
type Dispatch = fn(&str, [f64; 5]) -> f64;
pub type Food = Box<dyn Fn((i32,f32,f32,i32,i32,i32), (i32,i32,i32,f32)) -> Option<(i32,f32,f32,i32,f32)> + Send + Sync>;
pub(crate) fn food_step(input:(i32,f32,f32,i32,i32,i32), mode:i32) -> Option<(i32,f32,f32,i32,f32)> {
    let slot = ACTIVE.read().ok()?;
    let call = slot.as_ref()?.3.as_ref()?;
    call(input, (mode,0,0,0.0))
}
pub(crate) fn pack_food_tick(data: &mut horizon_world::food::FoodData, queries: (i32,i32,i32,f32)) -> bool {
    let Ok(slot) = ACTIVE.read() else { return false };
    let Some((_, _, _, Some(call), _)) = slot.as_ref() else { return false };
    commit_food(data, queries, call)
}

// The guest may advance timers but cannot perform health or mod callbacks.
// Replay effect ticks exactly once in the native world on the original snapshot.
pub(crate) fn commit_food(data: &mut horizon_world::food::FoodData,
    queries: (i32,i32,i32,f32), call: &Food) -> bool {
    if !(0..=20).contains(&data.food) || !(0..80).contains(&data.timer)
        || !(0.0..=40.0).contains(&data.exhaustion)
        || !(0.0..=20.0).contains(&data.saturation) || !queries.3.is_finite() {
        return false;
    }
    let input = (data.food, data.saturation, data.exhaustion, data.timer,
        data.rules.saturated_regen_min_food, data.rules.natural_regen_min_food);
    let Some((food, sat, ex, timer, 0.0)) = call(input, queries) else { return false };
    if !(0..80).contains(&timer) || (timer != 0 && timer != data.timer + 1)
        || (data.exhaustion <= 4.0 && (food, sat, ex) != (data.food, data.saturation, data.exhaustion))
        || !(0.max(data.food - 1)..=data.food).contains(&food)
        || !((data.saturation - 1.0).max(0.0)..=data.saturation).contains(&sat)
        || !(0.0..=data.exhaustion).contains(&ex)
        || (data.exhaustion > 4.0 && ex >= data.exhaustion) {
        return false;
    }
    (data.food, data.saturation, data.exhaustion, data.timer) = (food, sat, ex, timer);
    true
}

pub type Clock = Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>;

// Internal selector in slot 4 never crosses the guest boundary.
pub fn level_flags(running: bool, still: bool) -> Option<(bool, bool)> {
    let slot = ACTIVE.read().ok()?;
    let call = slot.as_ref()?.4.as_ref()?;
    let bits = call([running as u8 as f64, still as u8 as f64, 0., 0., 1.])?;
    if !(0.0..=3.0).contains(&bits) || bits.fract() != 0. { return None; }
    Some((!running && bits as u8 & 1 != 0, bits as u8 & 2 != 0))
}

// Leave forced clear and random reseeding ticks entirely native so the
// world's random stream is consumed exactly once, in its original order.
pub fn weather_timers(clear: i32, rain: i32, raining: bool, thunder: i32, thundering: bool)
    -> Option<((i32, bool), (i32, bool))>
{
    if clear > 0 || rain <= 0 || thunder <= 0 { return None; }
    let slot = ACTIVE.read().ok()?;
    let call = slot.as_ref()?.4.as_ref()?;
    let tick = |ticks: i32, active: bool, channel: f64| {
        let value = call([ticks.into(), active as u8 as f64, channel, 1., 3.])?;
        let remaining = value.abs() - 2.;
        if remaining.fract() != 0. || !(0.0..f64::from(ticks)).contains(&remaining) {
            return None;
        }
        Some((remaining as i32, value < 0.))
    };
    let storm = tick(thunder, thundering, 1.)?;
    Some((tick(rain, raining, 0.)?, storm))
}

// Both samples use the same admitted guest and the same input tick. The
// caller commits neither channel if a trap or invalid result occurs.
pub fn weather_levels(rain: f32, raining: bool, thunder: f32, thundering: bool) -> Option<(f32, f32)> {
    let slot = ACTIVE.read().ok()?;
    let call = slot.as_ref()?.4.as_ref()?;
    let step = |level: f32, rising: bool, channel: f64| {
        let next = call([level.into(), rising as u8 as f64, channel, 0., 2.])?;
        (0.0..=1.0).contains(&next).then_some(next as f32)
    };
    Some((step(rain, raining, 0.)?, step(thunder, thundering, 1.)?))
}

// Keep the absolute i64 world time out of floating point guest arguments.
// A remote tick can advance by one or hold. Freeze and invalid results
// never let a guest accelerate server time.
pub fn remote_time_delta(running: bool) -> i64 {
    if !running { return 0; }
    match clock_step(0., 1, 1.) {
        Some(0.) => 0,
        _ => 1,
    }
}

pub fn clock_step(partial: f32, delta: i64, rate: f32) -> Option<f64> {
    let slot = ACTIVE.read().ok()?;
    let call = slot.as_ref()?.4.as_ref()?;
    call([partial.into(), delta as f64, rate.into(), 0., 0.])
}

static ACTIVE: RwLock<Option<(Rules, Schedule, Dispatch, Option<Food>, Option<Clock>)>> = RwLock::new(None);

// Read under ACTIVE so a protocol and its cache generation always travel together.
// Zero identifies the built-in client outside a pack session.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn network_session() -> (u64, i32) {
    if let Ok(slot) = ACTIVE.read() {
        if let Some(active) = slot.as_ref() {
            return (GENERATION.load(std::sync::atomic::Ordering::Relaxed), active.0.protocol);
        }
    }
    (0, native_protocol())
}

/// Both protocols and their profile hashes were checked at admission.
/// The native codec is the maximum supported upgrade target.
pub fn save_target(native: i32) -> i32 {
    match network_session() {
        (0, _) => native,
        (_, 777) => 5023,
        (_, 779) => 5141,
        _ => native,
    }
}

fn default_fluid_ticks() -> [u16; 3] { [5, 30, 10] }

pub fn separate_fluid_holders() -> bool {
    ACTIVE.read().ok().and_then(|slot| slot.as_ref().map(|s| {
        s.0.fluid_registry.as_ref().map_or(s.0.protocol == 777,
            |rows| rows.iter().all(|[flow, source]| flow == source))
    })).unwrap_or_else(|| native_protocol() == 777)
}

// One validated snapshot per behaviour table, never a lock per block.
pub fn fluid_registry() -> Option<Vec<[u8; 2]>> {
    ACTIVE.read().ok()?.as_ref()?.0.fluid_registry.clone()
}

pub fn fluid_ticks() -> [u16; 3] {
    ACTIVE.read().ok().and_then(|slot| slot.as_ref().map(|s| s.0.fluid_ticks))
        .unwrap_or_else(default_fluid_ticks)
}

fn default_known_core() -> Vec<i32> { vec![777, 779] }

// A pack can decline registry elision, never claim a different resource set.
pub fn negotiated_core() -> Option<&'static str> {
    let slot = ACTIVE.read().ok()?;
    let wire = match slot.as_ref() {
        Some(session) if session.0.known_core.contains(&session.0.protocol) => session.0.protocol,
        Some(_) => return None,
        None => native_protocol(),
    };
    match wire { 777 => Some("26.3"), 779 => Some("26.4.1"), _ => None }
}

/// Only advertise resources this host can actually supply.
pub fn offer_core(native_resource: &str) -> bool {
    negotiated_core() == Some(native_resource)
}

pub fn game_identity() -> (i32, &'static str) {
    match network_session().1 {
        777 => (777, "26.3"),
        779 => (779, "26.4.1"),
        _ => unreachable!("unsupported baseline protocol"),
    }
}

// Validate the prepared resource identity before mutating the active session.
pub fn resources_match(root: &std::path::Path, selected: i32) -> bool {
    #[derive(serde::Deserialize)]
    struct Identity {
        minecraft: String,
        data_version: i32,
        schema: u32,
        #[serde(default)]
        nclr_table_schema: Option<u32>,
    }
    let path = root.join("horizon-resources.json");
    if !root.is_absolute() || !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= 65536) {
        return false;
    }
    let Ok(file) = std::fs::File::open(path) else { return false };
    let mut bytes = Vec::new();
    if file.take(65537).read_to_end(&mut bytes).is_err() || bytes.len() > 65536 { return false; }
    let Ok(doc) = serde_json::from_slice::<Identity>(&bytes) else { return false };
    // A dedicated 26.3 engine predates the shared table layout.
    if doc.schema != 7 || (native_protocol() == 779 && doc.nclr_table_schema != Some(2)) {
        return false;
    }
    if native_protocol() == 779 {
        // Older schema-2 caches could stamp a modern catalog with the legacy default.
        #[derive(serde::Deserialize)]
        struct DamageStamp { data_version: i32 }
        let table = root.join("damage-catalog.json");
        if !table.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= 1048576) {
            return false;
        }
        let Ok(file) = std::fs::File::open(table) else { return false };
        bytes.clear();
        if file.take(1048577).read_to_end(&mut bytes).is_err() || bytes.len() > 1048576 {
            return false;
        }
        if !serde_json::from_slice::<DamageStamp>(&bytes).is_ok_and(|s| s.data_version == doc.data_version) {
            return false;
        }
    }
    matches!((selected, doc.minecraft.as_str(), doc.data_version),
        (777, "26.3", 5023) | (779, "26.4.1", 5141))
}

pub fn verified_target(native: i32, selected: i32) -> bool {
    selected == native || (native == 779 && selected == 777)
}

pub fn protocol_name(protocol: i32) -> Option<&'static str> {
    let (active, name) = game_identity();
    (protocol == active).then_some(name)
}

pub fn native_protocol() -> i32 { horizon_protocol::PROTOCOL_VERSION }

pub fn install<F>(
    path: &std::path::Path,
    load: impl FnOnce(&[u8]) -> Result<F, String>,
    register: impl FnOnce(Vec<(String, u16, u16, String)>, &[u8]) -> Result<(), String>,
    dispatch: Dispatch,
    load_food: impl FnOnce(&[u8]) -> Result<Food, String>,
    load_clock: impl FnOnce(&[u8]) -> Result<(Clock, bool), String>,
    load_pacing: impl FnOnce(&[u8]) -> Result<horizon_client_render::pack_pacing::Policy, String>,
    load_ingress: impl FnOnce(&[u8]) -> Result<Clock, String>,
) -> Result<(), String>
where
    F: Fn([f64; 5]) -> f64 + Send + Sync + 'static,
{
    install_selected(horizon_protocol::PROTOCOL_VERSION, path, load, register, dispatch, load_food, load_clock, load_pacing, load_ingress)
}

/// The caller supplies the selected protocol independently of the package.
/// Switching the baseline does not switch the native network transport.
pub fn install_selected<F>(
    selected: i32,
    path: &std::path::Path,
    load: impl FnOnce(&[u8]) -> Result<F, String>,
    register: impl FnOnce(Vec<(String, u16, u16, String)>, &[u8]) -> Result<(), String>,
    dispatch: Dispatch,
    load_food: impl FnOnce(&[u8]) -> Result<Food, String>,
    load_clock: impl FnOnce(&[u8]) -> Result<(Clock, bool), String>,
    load_pacing: impl FnOnce(&[u8]) -> Result<horizon_client_render::pack_pacing::Policy, String>,
    load_ingress: impl FnOnce(&[u8]) -> Result<Clock, String>,
) -> Result<(), String>
where
    F: Fn([f64; 5]) -> f64 + Send + Sync + 'static,
{
    load_selected(selected, path, load, register, dispatch, load_food, load_clock, load_pacing, load_ingress, false, None)
}

#[derive(serde::Deserialize)]
struct CatalogApi {
    name: String,
    major: u16,
    minor: u16,
    event: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogContract {
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    protocol: Option<i32>,
    apis: Vec<CatalogApi>,
    requires: Vec<String>,
}

// Keep this in sync with inspect-pack.py --identity. Compare sets, including
// cardinality, so a duplicate cannot stand in for a missing declaration.
fn verify_catalog(bytes: &[u8], manifest: &[u8], rules: &Rules, food: bool, clock: bool,
                  pacing: bool, ingress_hook: bool, weather: bool) -> Result<(), String> {
    let catalog: CatalogContract = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let fields: serde_json::Value = serde_json::from_slice(manifest).map_err(|e| e.to_string())?;
    let mut features = vec!["engine-rules-v12", "regeneration-wasm-v1"];
    for (present, feature) in [
        (rules.schema >= 13, "numeric-api-v1"),
        (rules.schema >= 14, "text-api-v1"),
        (weather, "weather-wasm-v1"), (ingress_hook, "ingress-wasm-v1"), (food, "food-wasm-v1"), (clock, "clock-wasm-v1"), (pacing, "frame-pacing-v1"),
        (rules.fluid_registry.is_some(), "fluid-registry-v1"),
        (fields.get("fluid_ticks").is_some(), "fluid-ticks-v1"),
        (fields.get("autosave").is_some(), "autosave-v1"),
        (fields.get("known_core").is_some(), "known-core-v1"),
        (fields.get("aliases").is_some(), "registry-aliases-v1"),
        (fields.get("ingress").is_some(), "chunk-ingress-v1"),
        (fields.get("nbt_transforms").is_some(), "session-nbt-v1"),
    ] {
        if present { features.push(feature); }
    }
    if features.len() != catalog.requires.len()
        || !features.iter().all(|feature| catalog.requires.iter().any(|v| v == feature))
        || rules.apis.len() != catalog.apis.len()
        || !rules.apis.iter().all(|(name, major, minor, event)| catalog.apis.iter().any(|api|
            api.name == *name && api.major == *major && api.minor == *minor && api.event == *event))
    {
        return Err("signed API or capability mismatch".into());
    }
    Ok(())
}

/// Preflight constructs the same guest modules as launch without publishing
/// any bindings, schedule, pacing policy or network session.
pub fn load_selected<F>(
    selected: i32,
    path: &std::path::Path,
    load: impl FnOnce(&[u8]) -> Result<F, String>,
    register: impl FnOnce(Vec<(String, u16, u16, String)>, &[u8]) -> Result<(), String>,
    dispatch: Dispatch,
    load_food: impl FnOnce(&[u8]) -> Result<Food, String>,
    load_clock: impl FnOnce(&[u8]) -> Result<(Clock, bool), String>,
    load_pacing: impl FnOnce(&[u8]) -> Result<horizon_client_render::pack_pacing::Policy, String>,
    load_ingress: impl FnOnce(&[u8]) -> Result<Clock, String>,
    preflight: bool,
    metadata: Option<&[u8]>,
) -> Result<(), String>
where
    F: Fn([f64; 5]) -> f64 + Send + Sync + 'static,
{
    // Read once so promotion or replacement cannot change the bytes after validation.
    use sha2::{Digest, Sha256};
    const LIMIT: u64 = 64 * 1024 * 1024;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || !(1..=LIMIT).contains(&info.len()) {
        return Err("invalid engine package size".into());
    }
    let mut bytes = Vec::new();
    file.take(info.len() + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 != info.len() {
        return Err("engine changed while loading".into());
    }
    if let Some(raw) = metadata {
        let contract: CatalogContract = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
        match (contract.sha256.as_deref(), contract.size, contract.protocol) {
            (Some(hash), Some(size), Some(protocol)) => {
                if protocol != selected {
                    return Err("engine protocol does not match signed release".into());
                }
                if size != info.len() || hash != format!("{:x}", Sha256::digest(&bytes)) {
                    return Err("engine does not match signed release".into());
                }
            }
            (None, None, None) if preflight => {} // ABI 18 catalog preflight
            _ => return Err("incomplete signed release binding".into()),
        }
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    // Engine packages use .nclr. Keep .hmod accepted only for pre-migration
    // caches and old release objects so existing installations can recover.
    let typed = path.ends_with("runtime-v14.nclr");
    let extended = typed || path.ends_with("runtime-v13.nclr") || path.ends_with("runtime-v13.hmod");
    let has_food = archive.by_name("food_guest.wasm").is_ok();
    let has_clock = archive.by_name("clock.wasm").is_ok();
    let has_pacing = archive.by_name("pacing.wasm").is_ok();
    let has_ingress = archive.by_name("ingress.wasm").is_ok();
    if archive.len() != 2 + usize::from(has_ingress) + usize::from(has_pacing) + usize::from(has_clock) + usize::from(extended) + usize::from(has_food) {
        return Err("unexpected engine files".into());
    }
    let mut read = |name: &str| -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        archive
            .by_name(name)
            .map_err(|e| e.to_string())?
            .take(65537)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 65536 {
            return Err("oversized engine entry".into());
        }
        Ok(bytes)
    };
    let manifest = read("nclr-engine.json")?;
    let mut rules: Rules = serde_json::from_slice(&manifest).map_err(|e| e.to_string())?;
    pack_nbt::validate_session(&rules.nbt_transforms)?;
    let expected = match selected {
        777 => (
            "26.3",
            "e40ca94eb0d16d2bc2aaf7ea8220b68eebc84ef87aa7255dbff8b7a371b9168f",
        ),
        779 => (
            "26.4.1",
            "dfb6e1c7563c7027114e2879f15bc6e5663a380b1724b2f1f7f2e0ff74ed0b0e",
        ),
        _ => return Err("unsupported engine".into()),
    };
    if rules.schema
        != (if typed {
            14
        } else if extended {
            13
        } else {
            12
        })
        || extended == rules.apis.is_empty()
        || typed
            != rules
                .apis
                .iter()
                .any(|row| !matches!(row.3.as_str(), "" | "heal" | "exhaustion"))
        || rules.core != expected.0
        || rules.profile_sha256 != expected.1
        || rules.protocol != selected
        || !matches!(rules.known_core.as_slice(), [] | [777] | [779] | [777, 779])
        || !valid_aliases(&rules.aliases)
        || rules.ingress.is_some_and(|v| !v.valid())
        || rules.mod_abi != 1
        || rules.fluid_registry.as_ref().is_some_and(|rows| match selected {
            777 => rows.as_slice() != [[0,0],[1,1],[2,2],[3,3],[4,4]],
            779 => rows.as_slice() != [[0,0],[1,2],[3,4]],
            _ => true,
        })
        || rules.fluid_ticks.iter().any(|v| !(1..=1200).contains(v))
        || !valid_autosave(&rules.autosave)
        || !(1..=12000).contains(&rules.heal_ticks)
        || !(1..=12000).contains(&rules.food_ticks)
    {
        return Err("wrong engine or invalid schedule".into());
    }
    if has_ingress {
        if rules.ingress.is_none() { return Err("missing ingress limits".into()); }
        rules.ingress_hook = Some(load_ingress(&read("ingress.wasm")?)?);
    }
    let food = if has_food { Some(load_food(&read("food_guest.wasm")?)?) } else { None };
    let (clock, weather) = if has_clock {
        let (call, weather) = load_clock(&read("clock.wasm")?)?;
        (Some(call), weather)
    } else { (None, false) };
    if let Some(metadata) = metadata {
        verify_catalog(metadata, &manifest, &rules, has_food, has_clock, has_pacing, has_ingress, weather)?;
    }
    let pacing = if has_pacing { Some(load_pacing(&read("pacing.wasm")?)?) } else { None };
    let schedule = load(&read("logic.wasm")?)?;
    if preflight {
        if extended {
            register(rules.apis, &read("api.wasm")?)?;
        }
        return Ok(());
    }
    let mut slot = ACTIVE.write().map_err(|_| "engine schedule unavailable")?;
    if slot.is_some() {
        return Err("engine already running".into());
    }
    if extended {
        register(rules.apis.clone(), &read("api.wasm")?)?;
    }
    horizon_client_render::pack_pacing::replace(pacing);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *slot = Some((rules, Box::new(schedule), dispatch, food, clock));
    Ok(())
}

// Only the dormant event loop may detach a session. Keep the actual WASM
// instances alive until the replacement renderer has acknowledged startup.
pub fn detach_parked() -> Result<impl FnOnce(), String> {
    let mut slot = ACTIVE.write().map_err(|_| "engine schedule unavailable")?;
    let previous = slot.take().ok_or("no parked engine")?;
    let pacing = horizon_client_render::pack_pacing::take_parked();
    Ok(move || {
        let mut slot = ACTIVE.write().unwrap_or_else(|e| e.into_inner());
        horizon_client_render::pack_pacing::replace(pacing);
        // Never reuse a network generation after a candidate has run.
        GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *slot = Some(previous);
    })
}

pub fn clear() {
    if let Ok(mut slot) = ACTIVE.write() {
        horizon_client_render::pack_pacing::replace(None);
        *slot = None;
    }
}

pub(super) fn event(name: &str, amount: f32, tick: i32, food: i32, saturation: f32) -> f32 {
    let Ok(slot) = ACTIVE.read() else {
        return amount;
    };
    let Some((r, _, dispatch, _, _)) = slot.as_ref() else {
        return amount;
    };
    if r.schema < 13 {
        return amount;
    }
    dispatch(
        name,
        [
            amount as f64,
            tick as f64,
            food as f64,
            saturation as f64,
            r.protocol as f64,
        ],
    ) as f32
}

pub(crate) fn observe(name: &str, data: [i32; 3]) {
    if let Ok(slot) = ACTIVE.read() {
        if let Some((r, _, dispatch, _, _)) = slot.as_ref() {
            if r.schema == 14 {
                dispatch(
                    name,
                    [
                        data[0] as f64,
                        data[1] as f64,
                        data[2] as f64,
                        0.,
                        r.protocol as f64,
                    ],
                );
            }
        }
    }
}

pub(super) fn due(tick: i32, heal: i32, food: i32) -> u8 {
    let Ok(slot) = ACTIVE.read() else {
        return regeneration::due(tick, heal, food, None);
    };
    let Some((r, schedule, _, _, _)) = slot.as_ref() else {
        return regeneration::due(tick, heal, food, None);
    };
    regeneration::due(tick, heal, food, Some((r.heal_ticks, r.food_ticks, &**schedule)))
}
