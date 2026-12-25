//! Signed baseline logic, independent of the user mod registration inventory.
use std::io::Read;
use std::sync::RwLock;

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
    heal_ticks: i32,
    food_ticks: i32,
}

type Schedule = Box<dyn Fn([f64; 5]) -> f64 + Send + Sync>;
type Dispatch = fn(&str, [f64; 5]) -> f64;
static ACTIVE: RwLock<Option<(Rules, Schedule, Dispatch)>> = RwLock::new(None);

pub fn install<F>(
    path: &std::path::Path,
    load: impl FnOnce(&[u8]) -> Result<F, String>,
    register: impl FnOnce(Vec<(String, u16, u16, String)>, &[u8]) -> Result<(), String>,
    dispatch: Dispatch,
) -> Result<(), String>
where
    F: Fn([f64; 5]) -> f64 + Send + Sync + 'static,
{
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    // Engine packages use .nclr. Keep .hmod accepted only for pre-migration
    // caches and old release objects so existing installations can recover.
    let typed = path.ends_with("runtime-v14.nclr");
    let extended = typed || path.ends_with("runtime-v13.nclr") || path.ends_with("runtime-v13.hmod");
    if archive.len() != if extended { 3 } else { 2 } {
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
    let rules: Rules =
        serde_json::from_slice(&read("nclr-engine.json")?).map_err(|e| e.to_string())?;
    let expected = match horizon_protocol::PROTOCOL_VERSION {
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
        || rules.protocol != horizon_protocol::PROTOCOL_VERSION
        || rules.mod_abi != 1
        || !(1..=12000).contains(&rules.heal_ticks)
        || !(1..=12000).contains(&rules.food_ticks)
    {
        return Err("wrong engine or invalid schedule".into());
    }
    let schedule = load(&read("logic.wasm")?)?;
    let mut slot = ACTIVE.write().map_err(|_| "engine schedule unavailable")?;
    if slot.is_some() {
        return Err("engine already running".into());
    }
    if extended {
        register(rules.apis.clone(), &read("api.wasm")?)?;
    }
    *slot = Some((rules, Box::new(schedule), dispatch));
    Ok(())
}

pub fn clear() {
    if let Ok(mut slot) = ACTIVE.write() {
        *slot = None;
    }
}

pub(super) fn event(name: &str, amount: f32, tick: i32, food: i32, saturation: f32) -> f32 {
    let Ok(slot) = ACTIVE.read() else {
        return amount;
    };
    let Some((r, _, dispatch)) = slot.as_ref() else {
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
        if let Some((r, _, dispatch)) = slot.as_ref() {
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
    let fallback = u8::from(tick % heal == 0) | (u8::from(tick % food == 0) << 1);
    let Ok(slot) = ACTIVE.read() else {
        return fallback;
    };
    let Some((r, schedule, _)) = slot.as_ref() else {
        return fallback;
    };
    let value = schedule([
        fallback as f64,
        tick as f64,
        r.heal_ticks as f64,
        r.food_ticks as f64,
        0.,
    ]);
    if (0.0..=3.0).contains(&value) && value.fract() == 0.0 {
        value as u8
    } else {
        fallback
    }
}
