use std::{collections::BTreeMap, sync::OnceLock};
pub type Bundles = BTreeMap<String, BTreeMap<String, String>>;
use serde_json::{Value, json};
pub type Density = BTreeMap<String, Vec<(String, Value)>>;
// source, horizontal warp sources, frequency, displacement, gain, octaves, persistence
pub type Octaves = BTreeMap<String, (f64, f64, u32)>;
pub type Warps = BTreeMap<String, (String, String, String, f64, f64, f64, u8, f64)>;
pub type Layers = BTreeMap<String, Vec<(String, String, f64, f64, f64)>>;
pub type Light = Vec<(String, f32)>;
#[path = "pack_device.rs"]
mod pack_device;
#[path = "pack_programs.rs"]
mod pack_programs;
pub use pack_device::{Command, Commands, DevicePlan, Handle, Recovery, Rules};
fn host_graphics() -> bool {
    ACTIVE.get().is_some_and(|(_, a)| a.device.disabled())
}
pub fn recovery_delays(default: &[std::time::Duration]) -> &[std::time::Duration] {
    if cfg!(target_os = "ios") {
        if let Some(delays) = ACTIVE.get().and_then(|(_, a)| a.device.lost()) {
            return delays;
        }
    }
    default
}
pub fn device_plan() -> Option<&'static DevicePlan> {
    if host_graphics() {
        return None;
    }
    Some(&ACTIVE.get()?.1.device)
}
pub use pack_programs::{Program, Programs, Terrain};
pub fn surface() -> Option<(&'static str, u32)> {
    if host_graphics() {
        return None;
    }
    let (mode, n) = ACTIVE.get()?.1.programs.surface.as_ref()?;
    Some((mode.as_str(), *n))
}
#[derive(Default)]
pub struct Algorithms {
    device: DevicePlan,
    programs: Programs,
    density: Density,
    light: Light,
    sampler: (bool, bool, u8),
    octaves: Octaves,
    kernel: Option<[f32; 9]>,
    warps: Warps,
    layers: Layers,
    gpu: Light,
}
impl Algorithms {
    pub fn device(mut self, plan: DevicePlan) -> Self {
        self.device = plan;
        self
    }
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
    pub fn filters(mut self, kernel: Option<[f32; 9]>, warps: Warps) -> Result<Self, String> {
        if let Some(k) = kernel {
            if !k.iter().all(|n| n.is_finite() && n.abs() <= 4.)
                || k.iter().map(|n| n.abs()).sum::<f32>() > 8.
                || k.iter().all(|n| *n == 0.)
            {
                return Err("invalid GPU kernel".into());
            }
        }
        if warps.len() > 8 {
            return Err("too many warped settings".into());
        }
        for (_, _, _, freq, shift, gain, count, falloff) in warps.values() {
            if !(0.001..=2.).contains(freq)
                || !(0.0..=64.).contains(shift)
                || !(0.0..=2.).contains(&gain.abs())
                || !(1..=4).contains(count)
                || !(0.0..=1.).contains(falloff)
            {
                return Err("invalid warped noise".into());
            }
        }
        self.kernel = kernel;
        self.warps = warps;
        Ok(self)
    }
    pub fn octaves(&self, bundles: &Bundles, name: &str, raw: &str) -> Option<(f64, f64, u32)> {
        let settings = self.octaves.get(name)?;
        (bundles.get("noises")?.get(name)? == raw).then_some(*settings)
    }
    pub fn native(
        mut self,
        sampler: Option<(String, String, String)>,
        octaves: Octaves,
    ) -> Result<Self, String> {
        if let Some((mag, min, edge)) = sampler {
            let filter = |s: &str| match s {
                "linear" => Ok(false),
                "nearest" => Ok(true),
                _ => Err("invalid sampler filter"),
            };
            self.sampler = (
                filter(&mag)?,
                filter(&min)?,
                match edge.as_str() {
                    "clamp" => 0,
                    "repeat" => 1,
                    "mirror" => 2,
                    _ => return Err("invalid address mode".into()),
                },
            );
        }
        if octaves.len() > 32
            || octaves
                .values()
                .any(|(s, r, _)| !(0.125..=4.).contains(s) || !(0.5..=2.).contains(r))
        {
            return Err("invalid octave sampler".into());
        }
        self.octaves = octaves;
        Ok(self)
    }
    pub fn programs(mut self, value: Programs) -> Self {
        self.programs = value;
        self
    }
    fn terrain(&self, bundle: &mut BTreeMap<String, String>) {
        let ids: std::collections::BTreeSet<_> = self
            .density
            .keys()
            .chain(self.layers.keys())
            .chain(self.warps.keys())
            .chain(self.programs.terrain.keys())
            .collect();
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
            if let Some((src, x, z, freq, shift, gain, count, falloff)) = self.warps.get(id) {
                let mut scale = *freq;
                let mut amplitude = *gain;
                for _ in 0..*count {
                    let offset = |name: &str| json!({"type":"minecraft:mul","left":shift,"right":{"type":"minecraft:noise","noise":name,"xz_scale":scale*0.5,"y_scale":0.0}});
                    let field = json!({"type":"minecraft:noise","noise":src,"xz_scale":scale,"y_scale":scale,"shift_x":offset(x),"shift_z":offset(z)});
                    let left = base.take();
                    *base = json!({"type":"minecraft:add","left":left,"right":{"type":"minecraft:mul","left":amplitude,"right":field}});
                    scale *= 2.;
                    amplitude *= *falloff;
                }
            }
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
            self.programs.density(id, base);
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
// Generate only finite numeric weights and fixed texture accesses. No pack WGSL.
fn convolution(mut source: String, kernel: Option<[f32; 9]>) -> String {
    let Some(weights) = kernel else { return source };
    let copy = "return textureSampleLevel(world, world_sampler, in.uv, 0.0);";
    let fx = "filter_edges(in.uv, 1.0)";
    if !source.contains(copy) || !source.contains(fx) {
        return source;
    }
    source = source
        .replace(
            copy,
            "return nclr_kernel(in.uv, textureSampleLevel(world, world_sampler, in.uv, 0.0));",
        )
        .replace(fx, "nclr_kernel(in.uv, filter_edges(in.uv, 1.0))");
    source.push_str("\nfn nclr_kernel(uv: vec2<f32>, base: vec4<f32>) -> vec4<f32> {\nlet step_uv = 1.0 / vec2<f32>(textureDimensions(world));\n");
    source.push_str(&format!("var acc = base.rgb * ({:.9});\n", weights[4]));
    for (i, w) in weights.iter().enumerate() {
        if i == 4 || *w == 0. {
            continue;
        }
        let x = i as i32 % 3 - 1;
        let y = i as i32 / 3 - 1;
        source.push_str(&format!("acc += textureSampleLevel(world, world_sampler, uv + vec2<f32>({x}.0, {y}.0) * step_uv, 0.0).rgb * ({w:.9});\n"));
    }
    source.push_str("return vec4<f32>(clamp(acc, vec3<f32>(0.0), vec3<f32>(1.0)), base.a);\n}\n");
    source
}
pub fn sampler() -> (bool, bool, u8) {
    if host_graphics() {
        return Default::default();
    }
    ACTIVE.get().map(|(_, a)| a.sampler).unwrap_or_default()
}
pub(super) fn octaves(name: &str, raw: &str) -> Option<(f64, f64, u32)> {
    let (bundles, a) = ACTIVE.get()?;
    a.octaves(bundles, name, raw)
}
pub fn post_shader(source: String) -> String {
    if host_graphics() {
        return source;
    }
    match ACTIVE.get() {
        Some((_, a)) => a
            .programs
            .shader(convolution(stages(source, &a.gpu), a.kernel)),
        None => source,
    }
}
pub fn shade(pixels: &mut [u8; 1024]) {
    if host_graphics() {
        return;
    }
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
    fn kernel_and_warp() {
        assert!(
            Algorithms::default()
                .filters(Some([0.; 9]), Warps::new())
                .is_err()
        );
        let a = Algorithms::default()
            .filters(
                Some([0., -0.1, 0., -0.1, 1.4, -0.1, 0., -0.1, 0.]),
                BTreeMap::from([(
                    "minecraft:overworld".into(),
                    (
                        "a:b".into(),
                        "a:x".into(),
                        "a:z".into(),
                        0.25,
                        2.,
                        0.1,
                        2,
                        0.5,
                    ),
                )]),
            )
            .unwrap();
        let mut b = BTreeMap::from([(
            "minecraft:overworld".into(),
            r#"{"noise_router":{"final_density":1}}"#.into(),
        )]);
        a.terrain(&mut b);
        assert_eq!(b["minecraft:overworld"].matches("shift_z").count(), 2);
        let src = convolution(
            "return textureSampleLevel(world, world_sampler, in.uv, 0.0); filter_edges(in.uv, 1.0)"
                .into(),
            a.kernel,
        );
        assert_eq!(src.matches("acc +=").count(), 4);
    }
    #[test]
    fn post_and_noise() {
        let algorithms = Algorithms::default()
            .native(
                None,
                BTreeMap::from([("nclr_runtime:ridge".into(), (0.75, 1.125, 42))]),
            )
            .unwrap();
        let bundles = BTreeMap::from([(
            "noises".into(),
            BTreeMap::from([("nclr_runtime:ridge".into(), r#"{"base_octave":-6}"#.into())]),
        )]);
        assert_eq!(algorithms.octaves(&bundles, "nclr_runtime:ridge", r#"{"base_octave":-6}"#), Some((0.75, 1.125, 42)));
        assert_eq!(algorithms.octaves(&bundles, "nclr_runtime:ridge", "mod-replacement"), None);
        assert_eq!(algorithms.octaves(&bundles, "mod-added-noise", "raw"), None);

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
