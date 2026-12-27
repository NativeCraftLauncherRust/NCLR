// The renderer owns GPU state. A session module selects the trend and its required consecutive frames.
pub type Policy = (Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>, [u8; 3]);
static POLICY: std::sync::RwLock<Option<Policy>> = std::sync::RwLock::new(None);

use std::sync::atomic::{AtomicU64, Ordering};
static REVISION: AtomicU64 = AtomicU64::new(0);

pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

pub fn take_parked() -> Option<Policy> {
    let mut slot = POLICY.write().unwrap_or_else(|e| e.into_inner());
    let parked = slot.take();
    REVISION.fetch_add(1, Ordering::Release);
    parked
}

pub fn replace(policy: Option<Policy>) {
    let mut slot = POLICY.write().unwrap_or_else(|e| e.into_inner());
    *slot = policy;
    REVISION.fetch_add(1, Ordering::Release);
}

pub fn raw_interval(previous: std::time::Duration, sample: std::time::Duration) -> Option<std::time::Duration> {
    let a = previous.as_nanos();
    if a == 0 || a > 250_000_064 { return None; }
    let b = sample.as_nanos().min(u32::MAX as u128);
    let slot = POLICY.try_read().ok()?;
    let (call, _) = slot.as_ref()?;
    let n = call([16., a as f64, b as f64, 0., 0.])?;
    // Allow f32 rounding near either endpoint, never an unbounded presenter delay.
    let capped = b.min(250_000_000);
    let low = a.min(capped).saturating_sub(64).max(1);
    let high = (a.max(capped) + 64).min(250_000_064);
    (n.fract() == 0. && (low as f64..=high as f64).contains(&n))
        .then(|| std::time::Duration::from_nanos(n as u64))
}

pub fn interval(previous: std::time::Duration, sample: std::time::Duration) -> Option<std::time::Duration> {
    let (a, b) = (previous.as_nanos(), sample.as_nanos());
    if a == 0 || b == 0 || a.max(b) > 100_000_000 { return None; }
    let slot = POLICY.try_read().ok()?;
    let (call, _) = slot.as_ref()?;
    let n = call([8., a as f64, b as f64, 0., 0.])?;
    // A smoothing policy cannot extrapolate outside the two observed intervals.
    (n.fract() == 0. && (a.min(b) as f64..=a.max(b) as f64).contains(&n))
        .then(|| std::time::Duration::from_nanos(n as u64))
}

pub fn real_limit(hz: u32, ratio: f32) -> Option<u32> {
    if hz == 0 || hz > 10000 { return None; }
    let slot = POLICY.try_read().ok()?;
    let (call, _) = slot.as_ref()?;
    let n = call([4., hz.into(), ratio.into(), 0., 0.])?;
    (n.fract() == 0. && (f64::from(hz / 2)..=f64::from(hz)).contains(&n)).then_some(n as u32)
}

pub fn decision(active: bool, level: u8, budget: f32, gpu: bool, work: f32, frame: f32) -> Option<(u8, u32)> {
    let flags = u8::from(active) | (u8::from(gpu) << 1);
    let slot = POLICY.try_read().ok()?;
    let (call, streaks) = slot.as_ref()?;
    let n = call([flags.into(), level.into(), budget.into(), work.into(), frame.into()])?;
    let trend = match n {
        0. => Some(0),
        1. => Some(1),
        2. if active && level > 0 => Some(2),
        3. if active && gpu => Some(3),
        _ => None,
    }?;
    let frames = if trend == 0 { 0 } else { u32::from(streaks[trend as usize - 1]) };
    Some((trend, frames))
}
