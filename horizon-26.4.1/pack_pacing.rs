// The renderer owns GPU state. A session module selects the trend and its required consecutive frames.
pub type Policy = (Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>, [u8; 3]);
static POLICY: std::sync::RwLock<Option<Policy>> = std::sync::RwLock::new(None);

pub fn take_parked() -> Option<Policy> {
    POLICY.write().unwrap_or_else(|e| e.into_inner()).take()
}

pub fn replace(policy: Option<Policy>) {
    *POLICY.write().unwrap_or_else(|e| e.into_inner()) = policy;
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
