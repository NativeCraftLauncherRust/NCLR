//! Shared, numeric-only extension ABI. Never add package symbols to Horizon's frozen table.
use super::pack_logic::Logic;
use std::sync::{Arc, RwLock};

pub type Binding = (String, u16, u16, String);
// Separate fault state: a bad guest argument must never disable game events.
type Registry = (Vec<Binding>, Logic, Logic);
static ACTIVE: RwLock<Option<Arc<Registry>>> = RwLock::new(None);

fn resolve(rows: &[Binding], name: &str) -> Option<usize> {
    let (id, version) = name.split_once('@')?;
    let (major, minor) = version.split_once('.')?;
    let (major, minor) = (major.parse::<u16>().ok()?, minor.parse::<u16>().ok()?);
    rows.iter()
        .position(|(n, a, b, _)| n == id && *a == major && *b >= minor)
}

pub fn install(rows: Vec<Binding>, bytes: &[u8]) -> Result<(), String> {
    if rows.is_empty() || rows.len() > 6 {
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
            || !matches!(event.as_str(), "" | "heal" | "exhaustion")
        {
            return Err("invalid API declaration".into());
        }
    }
    let names: Vec<_> = rows.iter().map(|r| r.0.clone()).collect();
    let logic = Logic::load(bytes, &names)?;
    let events = Logic::load(bytes, &names)?;
    let mut active = ACTIVE.write().map_err(|_| "API lock")?;
    if active.is_some() {
        return Err("API registry in use".into());
    }
    *active = Some(Arc::new((rows, logic, events)));
    Ok(())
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
// first argument. Hold the original registry so a stale guest cannot call a new pack.
pub fn bind(
    name: &str,
) -> Option<impl Fn(f64, f64, f64, f64, f64) -> f64 + Send + Sync + 'static + use<>> {
    let optional = name.starts_with('?');
    let name = name.strip_prefix('?').unwrap_or(name);
    let target = active().and_then(|reg| resolve(&reg.0, name).map(|i| (reg, i)));
    if target.is_none() && !optional {
        return None;
    }
    Some(move |base, a, b, c, d| {
        let Some((reg, i)) = &target else {
            return base;
        };
        if !active().is_some_and(|current| Arc::ptr_eq(&current, reg)) {
            return base;
        }
        reg.1.call(&reg.0[*i].0, [base, a, b, c, d], 1_000_000_000.)
    })
}
