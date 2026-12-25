use std::{collections::BTreeMap, sync::OnceLock};
pub type Bundles = BTreeMap<String, BTreeMap<String, String>>;
use serde_json::{Value, json};
pub type Density = BTreeMap<String, Vec<(String, Value)>>;
pub type Light = Vec<(String, f32)>;
#[derive(Default)]
pub struct Algorithms {
    density: Density,
    light: Light,
}
impl Algorithms {
    pub fn checked(density: Density, light: Light) -> Result<Self, String> {
        if density.len() > 32 || light.len() > 32 {
            return Err("algorithm limit".into());
        }
        for chain in density.values() {
            if chain.is_empty() || chain.len() > 12 {
                return Err("density chain length".into());
            }
            for (op, arg) in chain {
                if !matches!(op.as_str(), "add" | "mul" | "min" | "max")
                    || !(arg.is_string() || arg.as_f64().is_some_and(|n| n.abs() <= 64.))
                {
                    return Err("density operand".into());
                }
            }
        }
        let mut depth = 0;
        for (op, n) in &light {
            match op.as_str() {
                "constant" if n.abs() <= 4. => depth += 1,
                "channel" | "red" | "green" | "blue" | "u" | "v" if *n == 0. => depth += 1,
                "add" | "mul" | "min" | "max" | "sub" if *n == 0. && depth >= 2 => depth -= 1,
                "sqrt" | "square" | "invert" if *n == 0. && depth >= 1 => (),
                _ => return Err("invalid lightmap operation".into()),
            }
            if depth > 8 {
                return Err("lightmap stack overflow".into());
            }
        }
        if !light.is_empty() && depth != 1 {
            return Err("lightmap result count".into());
        }
        Ok(Self { density, light })
    }
    fn terrain(&self, bundle: &mut BTreeMap<String, String>) {
        for (id, chain) in &self.density {
            let Some(raw) = bundle.get_mut(id) else {
                continue;
            };
            let Ok(mut settings) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            let Some(base) = settings.pointer_mut("/noise_router/final_density") else {
                continue;
            };
            for (op, arg) in chain {
                let left = base.take();
                *base = json!({"type":format!("minecraft:{op}"),"left":left,"right":arg});
            }
            *raw = settings.to_string();
        }
    }
    fn pixel(&self, rgb: [f32; 3], channel: f32, u: f32, v: f32) -> u8 {
        let mut stack = [0f32; 8];
        let mut top = 0usize;
        for (op, n) in &self.light {
            let value = match op.as_str() {
                "constant" => *n,
                "channel" => channel,
                "red" => rgb[0],
                "green" => rgb[1],
                "blue" => rgb[2],
                "u" => u,
                "v" => v,
                "sqrt" | "square" | "invert" => {
                    top -= 1;
                    let a = stack[top];
                    match op.as_str() {
                        "sqrt" => a.max(0.).sqrt(),
                        "square" => a * a,
                        _ => 1. - a,
                    }
                }
                _ => {
                    top -= 2;
                    let a = stack[top];
                    let b = stack[top + 1];
                    match op.as_str() {
                        "add" => a + b,
                        "sub" => a - b,
                        "mul" => a * b,
                        "min" => a.min(b),
                        _ => a.max(b),
                    }
                }
            };
            stack[top] = value.clamp(-64., 64.);
            top += 1;
        }
        (stack[0].clamp(0., 1.) * 255.).round() as u8
    }
}
pub fn shade(pixels: &mut [u8; 1024]) {
    let Some((_, a)) = ACTIVE.get() else { return };
    if a.light.is_empty() {
        return;
    }
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        let rgb = [p[0], p[1], p[2]].map(|v| v as f32 / 255.);
        for c in 0..3 {
            p[c] = a.pixel(rgb, rgb[c], (i % 16) as f32 / 15., (i / 16) as f32 / 15.)
        }
    }
}
static ACTIVE: OnceLock<(Bundles, Algorithms)> = OnceLock::new();
pub fn install(data: Bundles, algorithms: Algorithms) -> Result<(), String> {
    ACTIVE
        .set((data, algorithms))
        .map_err(|_| "world generation profile already active".to_string())
}
pub(super) fn apply(name: &str, bundle: &mut BTreeMap<String, String>) {
    let Some((b, a)) = ACTIVE.get() else { return };
    if let Some(entries) = b.get(name) {
        for (key, value) in entries {
            if bundle.contains_key(key) || (name != "biomes" && key.starts_with("nclr_runtime:")) {
                bundle.insert(key.clone(), value.clone());
            }
        }
    }
    if name == "settings" {
        a.terrain(bundle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn algorithms() {
        assert!(Algorithms::checked(Density::new(), vec![("mul".into(), 0.)]).is_err());
        let a = Algorithms::checked(
            BTreeMap::from([(
                "minecraft:overworld".into(),
                vec![("add".into(), json!(0.25))],
            )]),
            vec![("channel".into(), 0.), ("square".into(), 0.)],
        )
        .unwrap();
        assert_eq!(a.pixel([0.; 3], 0.5, 0., 0.), 64);
        let mut b = BTreeMap::from([(
            "minecraft:overworld".into(),
            r#"{"noise_router":{"final_density":1}}"#.into(),
        )]);
        a.terrain(&mut b);
        let v: Value = serde_json::from_str(&b["minecraft:overworld"]).unwrap();
        assert_eq!(v["noise_router"]["final_density"]["left"], 1);
    }
}
