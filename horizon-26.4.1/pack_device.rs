//! Typed, immutable device preferences. Never pass raw handles to the archive.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
pub type Rules = BTreeMap<String, Vec<(u32, u32, String, String, u8)>>;
pub type Recovery = (Vec<u64>, String);
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Current,
    Copy,
    Fxaa,
    Sharpen,
}
struct Rule {
    width: u32,
    height: u32,
    handle: Handle,
    code: [Command; 3],
}
pub type Commands = BTreeMap<String, Vec<(String, u8)>>;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Pipeline,
    Texture,
    Draw,
    Rows(u8),
    Columns(u8),
}
#[derive(Default)]
pub struct DevicePlan {
    pub low_power: bool,
    pub compact: bool,
    pub split_uploads: bool,
    passes: BTreeMap<String, Vec<Command>>,
    rules: BTreeMap<String, Vec<Rule>>,
    delays: Vec<Duration>,
    use_host: bool,
    fallback: AtomicBool,
}
impl DevicePlan {
    pub fn checked(
        device: Option<(String, String, String)>,
        passes: Commands,
    ) -> Result<Self, String> {
        let mut plan = Self::default();
        if let Some((power, memory, queue)) = device {
            if !matches!(power.as_str(), "performance" | "low_power")
                || !matches!(memory.as_str(), "default" | "compact")
                || !matches!(queue.as_str(), "batch" | "uploads_first")
            {
                return Err("invalid Metal device preference".into());
            }
            plan.low_power = power == "low_power";
            plan.compact = memory == "compact";
            plan.split_uploads = queue == "uploads_first";
        }
        for (key, ops) in passes {
            if !matches!(key.as_str(), "copy" | "fxaa" | "sharpen") || ops.len() != 3 {
                return Err("invalid post pass".into());
            }
            let mut code = Vec::new();
            for (i, (op, n)) in ops.into_iter().enumerate() {
                let cmd = match (op.as_str(), n) {
                    ("pipeline", 0) if i < 2 && !code.contains(&Command::Pipeline) => {
                        Command::Pipeline
                    }
                    ("texture", 0) if i < 2 && !code.contains(&Command::Texture) => {
                        Command::Texture
                    }
                    ("draw", 0) if i == 2 => Command::Draw,
                    ("rows", 2..=8) if i == 2 => Command::Rows(n),
                    ("columns", 2..=8) if i == 2 => Command::Columns(n),
                    _ => return Err("invalid post instruction order or operand".into()),
                };
                code.push(cmd);
            }
            plan.passes.insert(key, code);
        }
        Ok(plan)
    }
    pub fn with_recovery(mut self, policy: Option<Recovery>, rules: Rules) -> Result<Self, String> {
        if let Some((ms, action)) = policy {
            if ms.is_empty()
                || ms.len() > 4
                || ms.iter().any(|t| !(100..=1500).contains(t))
                || ms.windows(2).any(|p| p[0] > p[1])
                || ms.iter().sum::<u64>() > 3250
                || !matches!(action.as_str(), "host" | "rebind")
            {
                return Err("invalid recovery policy".into());
            }
            self.delays = ms.into_iter().map(Duration::from_millis).collect();
            self.use_host = action == "host";
        }
        for (pass, rows) in rules {
            if !matches!(pass.as_str(), "copy" | "fxaa" | "sharpen")
                || rows.is_empty()
                || rows.len() > 8
            {
                return Err("invalid pass rule count".into());
            }
            let mut compiled = Vec::<Rule>::new();
            for (width, height, target, draw, n) in rows {
                if !(1..=16384).contains(&width)
                    || !(1..=16384).contains(&height)
                    || compiled
                        .iter()
                        .any(|r| width >= r.width && height >= r.height)
                {
                    return Err("unreachable pass rule or invalid size".into());
                }
                let handle = match target.as_str() {
                    "current" => Handle::Current,
                    "copy" => Handle::Copy,
                    "fxaa" => Handle::Fxaa,
                    "sharpen" => Handle::Sharpen,
                    _ => return Err("unknown pass handle".into()),
                };
                let cmd = match (draw.as_str(), n) {
                    ("draw", 0) => Command::Draw,
                    ("rows", 2..=8) => Command::Rows(n),
                    ("columns", 2..=8) => Command::Columns(n),
                    _ => return Err("invalid pass draw".into()),
                };
                compiled.push(Rule {
                    width,
                    height,
                    handle,
                    code: [Command::Pipeline, Command::Texture, cmd],
                });
            }
            self.rules.insert(pass, compiled);
        }
        Ok(self)
    }
    pub(super) fn lost(&self) -> Option<&[Duration]> {
        if self.use_host {
            self.fallback.store(true, Ordering::Release)
        }
        (!self.delays.is_empty()).then_some(self.delays.as_slice())
    }
    pub(super) fn disabled(&self) -> bool {
        self.fallback.load(Ordering::Acquire)
    }
    pub fn resolve(&self, key: &str, width: u32, height: u32) -> Option<(Handle, &[Command])> {
        if self.disabled() {
            return None;
        }
        if let Some(r) = self
            .rules
            .get(key)
            .and_then(|rows| rows.iter().find(|r| width >= r.width && height >= r.height))
        {
            return Some((r.handle, &r.code));
        }
        self.commands(key).map(|code| (Handle::Current, code))
    }
    pub fn commands(&self, key: &str) -> Option<&[Command]> {
        self.passes.get(key).map(Vec::as_slice)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_releases_routes() {
        let rules = BTreeMap::from([(
            "copy".into(),
            vec![(1024, 1, "fxaa".into(), "rows".into(), 2)],
        )]);
        let p = DevicePlan::default()
            .with_recovery(Some((vec![250, 500], "host".into())), rules)
            .unwrap();
        assert!(p.resolve("copy", 1023, 100).is_none());
        assert_eq!(p.resolve("copy", 1024, 100).unwrap().0, Handle::Fxaa);
        assert_eq!(p.lost().unwrap().len(), 2);
        assert!(p.resolve("copy", 1024, 100).is_none());
    }
    #[test]
    fn draw_requires_both_bindings() {
        let plan = |a: &str, b: &str, n| {
            DevicePlan::checked(
                None,
                BTreeMap::from([(
                    "copy".into(),
                    vec![(a.into(), 0), (b.into(), 0), ("rows".into(), n)],
                )]),
            )
        };
        assert!(plan("pipeline", "texture", 4).is_ok());
        assert!(plan("texture", "pipeline", 2).is_ok());
        assert!(plan("pipeline", "pipeline", 3).is_err());
        assert!(plan("texture", "texture", 3).is_err());
        assert!(plan("pipeline", "texture", 9).is_err());
    }
}
