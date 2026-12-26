//! Shared, typed extension ABI. Never add package symbols to Horizon's frozen table.
use super::pack_logic::Logic;
use std::sync::{Arc, RwLock};

pub type Binding = (String, u16, u16, String);
// Separate fault state: a bad guest argument must never disable game events.
type Registry = (
    Vec<Binding>,
    Logic,
    Logic,
    RwLock<[Option<(u64, [i32; 3], i32)>; 3]>,
);
const EVENTS: [&str; 3] = ["item.use", "block.break", "entity.attack"];
fn numeric(kind: &str) -> bool {
    matches!(kind, "" | "heal" | "exhaustion")
}
static ACTIVE: RwLock<Option<Arc<Registry>>> = RwLock::new(None);

fn resolve(rows: &[Binding], name: &str) -> Option<usize> {
    let (id, version) = name.split_once('@')?;
    let (major, minor) = version.split_once('.')?;
    let (major, minor) = (major.parse::<u16>().ok()?, minor.parse::<u16>().ok()?);
    rows.iter()
        .position(|(n, a, b, _)| n == id && *a == major && *b >= minor)
}

fn prepare(rows: Vec<Binding>, bytes: &[u8]) -> Result<Registry, String> {
    if rows.is_empty() || rows.len() > 11 {
        return Err("invalid API count".into());
    }
    for (i, (id, major, _, event)) in rows.iter().enumerate() {
        if *major == 0
            || id.len() > 48
            || !id.starts_with("ext_")
            || id.len() == 4
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || rows[..i].iter().any(|r| r.0 == *id)
            || !(numeric(event)
                || EVENTS.contains(&event.as_str())
                || matches!(event.as_str(), "uppercase" | "json.pointer"))
        {
            return Err("invalid API declaration".into());
        }
    }
    let names: Vec<_> = rows
        .iter()
        .filter(|r| numeric(&r.3))
        .map(|r| r.0.clone())
        .collect();
    if !(1..=6).contains(&names.len()) || rows.len() - names.len() > 5 {
        return Err("invalid typed API count".into());
    }
    let logic = Logic::load(bytes, &names)?;
    let events = Logic::load(bytes, &names)?;
    Ok((rows, logic, events, RwLock::new([None; 3])))
}

pub fn validate(rows: Vec<Binding>, bytes: &[u8]) -> Result<(), String> {
    prepare(rows, bytes).map(drop)
}

pub fn install(rows: Vec<Binding>, bytes: &[u8]) -> Result<(), String> {
    let registry = prepare(rows, bytes)?;
    let mut active = ACTIVE.write().map_err(|_| "API lock")?;
    if active.is_some() {
        return Err("API registry in use".into());
    }
    *active = Some(Arc::new(registry));
    Ok(())
}

pub fn detach_parked() -> Result<impl FnOnce(), String> {
    let previous = ACTIVE.write().map_err(|_| "API lock")?.take();
    Ok(move || {
        *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = previous;
    })
}

pub fn clear() {
    if let Ok(mut active) = ACTIVE.write() {
        *active = None;
    }
}

fn active() -> Option<Arc<Registry>> {
    ACTIVE.read().ok()?.clone()
}

pub fn dispatch(event: &str, mut args: [f64; 5]) -> f64 {
    if let Some(index) = EVENTS.iter().position(|&e| e == event) {
        if let Some(reg) = active() {
            if let Ok(mut slots) = reg.3.write() {
                let seq = slots[index].map_or(1, |s| s.0.wrapping_add(1));
                slots[index] = Some((
                    seq,
                    [args[0] as i32, args[1] as i32, args[2] as i32],
                    args[4] as i32,
                ));
            }
        }
        return args[0];
    }
    let limit = match event {
        "heal" => 20.,
        "exhaustion" => 40.,
        _ => return args[0],
    };
    if let Some(reg) = active() {
        for (name, _, _, subscription) in &reg.0 {
            if subscription == event {
                args[0] = reg.2.call(name, args, limit);
            }
        }
    }
    args[0]
}

// Required imports refuse linkage if absent. Optional imports return the caller's
// first argument. Weak identity keeps stale imports inert without retaining unloaded WASM stores.
pub fn bind(
    name: &str,
) -> Option<impl Fn(f64, f64, f64, f64, f64) -> f64 + Send + Sync + 'static + use<>> {
    let optional = name.starts_with('?');
    let name = name.strip_prefix('?').unwrap_or(name);
    let target = active().and_then(|reg| {
        resolve(&reg.0, name)
            .filter(|&i| numeric(&reg.0[i].3))
            .map(|i| (Arc::downgrade(&reg), i))
    });
    if target.is_none() && !optional {
        return None;
    }
    Some(move |base, a, b, c, d| {
        let Some((reg, i)) = &target else {
            return base;
        };
        let Some(reg) = active().filter(|current| reg.ptr_eq(&Arc::downgrade(current))) else {
            return base;
        };
        reg.1.call(&reg.0[*i].0, [base, a, b, c, d], 1_000_000_000.)
    })
}

pub fn bind_text(
    name: &str,
) -> Option<impl Fn(&str) -> Result<String, i32> + Send + Sync + 'static + use<>> {
    let target = active().and_then(|reg| {
        resolve(&reg.0, name.strip_prefix('?').unwrap_or(name))
            .filter(|&i| !numeric(&reg.0[i].3))
            .map(|i| (Arc::downgrade(&reg), i))
    });
    if target.is_none() && !name.starts_with('?') {
        return None;
    }
    Some(move |input: &str| {
        let (reg, i) = target.as_ref().ok_or(-1)?;
        let reg = active().filter(|current| reg.ptr_eq(&Arc::downgrade(current))).ok_or(-1)?;
        match reg.0[*i].3.as_str() {
            "uppercase" => Ok(input.to_uppercase()),
            "json.pointer" => {
                let (doc, path): (serde_json::Value, String) =
                    serde_json::from_str(input).map_err(|_| -2)?;
                Ok(doc.pointer(&path).ok_or(-3)?.to_string())
            }
            kind => {
                let index = EVENTS.iter().position(|&e| e == kind).ok_or(-1)?;
                let (seq, data, protocol) = reg.3.read().map_err(|_| -1)?[index].ok_or(-3)?;
                Ok(serde_json::json!({"event":kind,"sequence":seq,"data":data,"protocol":protocol}).to_string())
            }
        }
    })
}

pub fn transfer(
    mem: &mut [u8],
    p: i32,
    n: i32,
    q: i32,
    cap: i32,
    call: &impl Fn(&str) -> Result<String, i32>,
) -> i32 {
    if !(0..=4096).contains(&n) || !(0..=16384).contains(&cap) {
        return -4;
    }
    let Some(input) = mem
        .get(p as u32 as usize..)
        .and_then(|s| s.get(..n as usize))
    else {
        return -4;
    };
    let Ok(text) = std::str::from_utf8(input) else {
        return -2;
    };
    let result = match call(text) {
        Ok(s) => s,
        Err(e) => return e,
    };
    if result.len() > 16384 {
        return -4;
    }
    if result.len() <= cap as usize && !result.is_empty() {
        let Some(out) = mem
            .get_mut(q as u32 as usize..)
            .and_then(|s| s.get_mut(..result.len()))
        else {
            return -4;
        };
        out.copy_from_slice(result.as_bytes());
    }
    result.len() as i32
}
