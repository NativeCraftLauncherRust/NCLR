use std::{collections::BTreeMap, sync::OnceLock};
pub type Bundles = BTreeMap<String, BTreeMap<String, String>>;
use serde_json::{Value, json};
pub type Density = BTreeMap<String, Vec<(String, Value)>>;
pub type Layers = BTreeMap<String, Vec<(String, String, f64, f64, f64)>>;
pub type Light = Vec<(String, f32)>;
#[derive(Default)]
pub struct Algorithms {
    density: Density,
    light: Light,
    layers: Layers,
    gpu: Light,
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
        Ok(Self {
            density,
            light,
            ..Default::default()
        })
    }
    pub fn extend(mut self, layers: Layers, gpu: Light) -> Result<Self, String> {
        if layers.len() > 16 || gpu.len() > 8 {
            return Err("too many v5 stages".into());
        }
        for rows in layers.values() {
            if rows.is_empty() || rows.len() > 8 {
                return Err("noise layer count".into());
            }
            for (op, _, xz, y, gain) in rows {
                if !matches!(op.as_str(), "add" | "ridge" | "min" | "max")
                    || !(0.0001..=16.).contains(xz)
                    || !(0.0..=16.).contains(y)
                    || !(0.0..=4.).contains(&gain.abs())
                {
                    return Err("invalid noise layer".into());
                }
            }
        }
        for (op, n) in &gpu {
            if !matches!(
                op.as_str(),
                "exposure" | "saturation" | "contrast" | "gamma"
            ) || !(0.125..=3.).contains(n)
            {
                return Err("invalid gpu stage".into());
            }
        }
        self.layers = layers;
        self.gpu = gpu;
        Ok(self)
    }
    fn terrain(&self, bundle: &mut BTreeMap<String, String>) {
        let ids: std::collections::BTreeSet<_> =
            self.density.keys().chain(self.layers.keys()).collect();
        for id in ids {
            let Some(raw) = bundle.get_mut(id) else {
                continue;
            };
            let Ok(mut settings) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            let Some(base) = settings.pointer_mut("/noise_router/final_density") else {
                continue;
            };
            for (op, noise, xz, y, gain) in self.layers.get(id).into_iter().flatten() {
                let mut signal =
                    json!({"type":"minecraft:noise","noise":noise,"xz_scale":xz,"y_scale":y});
                let kind = if op == "ridge" {
                    signal = json!({"type":"minecraft:add","left":1.0,"right":{"type":"minecraft:negate","input":{"type":"minecraft:abs","input":signal}}});
                    "add"
                } else {
                    op.as_str()
                };
                let left = base.take();
                *base = json!({"type":format!("minecraft:{kind}"),"left":left,"right":{"type":"minecraft:mul","left":signal,"right":gain}});
            }
            for (op, arg) in self.density.get(id).into_iter().flatten() {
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
// Only host-defined WGSL templates and bounded decimal literals reach the driver.
fn stages(mut source: String, gpu: &Light) -> String {
    if gpu.is_empty() {
        return source;
    }
    let fx = "return filter_edges(in.uv, 1.0);";
    let sharp = "return vec4(clamp(sharp, lo, hi), centre.a);";
    if !source.contains(fx) || !source.contains(sharp) {
        return source;
    }
    source = source
        .replace(fx, "return nclr_post(filter_edges(in.uv, 1.0));")
        .replace(
            sharp,
            "return nclr_post(vec4(clamp(sharp, lo, hi), centre.a));",
        );
    source.push_str(
        "
fn nclr_post(p: vec4<f32>) -> vec4<f32> {
var rgb = p.rgb;
",
    );
    for (op, value) in gpu {
        let n = format!("{value:.8}");
        let line = match op.as_str() {
            "exposure" => format!("rgb = rgb * {n};"),
            "contrast" => format!("rgb = (rgb - vec3<f32>(0.5)) * {n} + vec3<f32>(0.5);"),
            "saturation" => format!(
                "rgb = mix(vec3<f32>(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722))), rgb, vec3<f32>({n}));"
            ),
            _ => format!("rgb = pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / {n}));"),
        };
        source.push_str(&line);
        source.push_str(
            "rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
",
        );
    }
    source.push_str(
        "return vec4<f32>(rgb, p.a);
}
",
    );
    source
}
pub fn post_shader(source: String) -> String {
    match ACTIVE.get() {
        Some((_, a)) => stages(source, &a.gpu),
        None => source,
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
    fn post_and_noise() {
        let a = Algorithms::default()
            .extend(
                BTreeMap::from([(
                    "minecraft:overworld".into(),
                    vec![("ridge".into(), "minecraft:test".into(), 1., 0., 0.3)],
                )]),
                vec![("contrast".into(), 1.2)],
            )
            .unwrap();
        let s = stages(
            "return filter_edges(in.uv, 1.0); return vec4(clamp(sharp, lo, hi), centre.a);".into(),
            &a.gpu,
        );
        assert_eq!(s.matches("return nclr_post(").count(), 2);
        let mut b = BTreeMap::from([(
            "minecraft:overworld".into(),
            r#"{"noise_router":{"final_density":1}}"#.into(),
        )]);
        a.terrain(&mut b);
        assert!(b["minecraft:overworld"].contains("minecraft:abs"));
    }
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
