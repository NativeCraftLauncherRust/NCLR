//! Typed, immutable device preferences. Never pass raw handles to the archive.
use std::collections::BTreeMap;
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
    pub fn commands(&self, key: &str) -> Option<&[Command]> {
        self.passes.get(key).map(Vec::as_slice)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
