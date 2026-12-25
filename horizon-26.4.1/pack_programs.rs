//! Bounded expressions. No jumps, string interpolation from packs or external imports.
use super::{BTreeMap, Value, json};
pub type Program = Vec<(String, Value)>;
pub type Terrain = BTreeMap<String, Program>;

#[derive(Default)]
pub struct Programs {
    pub(super) surface: Option<(String, u32)>,
    pub(super) terrain: Terrain,
    pixel: Program,
}

fn check(p: &Program, gpu: bool) -> Result<(), String> {
    if p.is_empty() || p.len() > 24 {
        return Err("program length".into());
    }
    let (mut depth, mut inputs, mut samples) = (0i32, 0, 0);
    for (op, arg) in p {
        let zero = arg.as_i64() == Some(0);
        match op.as_str() {
            "input" if zero => {
                depth += 1;
                inputs += 1
            }
            "constant" if arg.as_f64().is_some_and(|v| v.abs() <= 4.) => depth += 1,
            "tap"
                if gpu
                    && arg.as_array().is_some_and(|a| {
                        a.len() == 2
                            && a.iter()
                                .all(|v| v.as_i64().is_some_and(|n| (-4..=4).contains(&n)))
                    }) =>
            {
                depth += 1;
                samples += 1
            }
            "noise" if !gpu && arg.is_string() => {
                depth += 1;
                samples += 1
            }
            "abs" | "square" | "negate" if zero && depth >= 1 => (),
            "add" | "mul" | "min" | "max" if zero && depth >= 2 => depth -= 1,
            _ => return Err("invalid program operation or missing operand".into()),
        }
        if depth > 8 || samples > 6 {
            return Err("program cost".into());
        }
    }
    if inputs != 1 || depth != 1 {
        return Err("program requires one input and one result".into());
    }
    Ok(())
}
impl Programs {
    pub fn checked(
        surface: Option<(String, u32)>,
        pixel: Option<Program>,
        terrain: Terrain,
    ) -> Result<Self, String> {
        if surface.as_ref().is_some_and(|(mode, n)| {
            !matches!(mode.as_str(), "auto" | "fifo" | "mailbox") || !(1..=3).contains(n)
        }) || terrain.len() > 8
        {
            return Err("invalid surface or terrain count".into());
        }
        if let Some(p) = &pixel {
            check(p, true)?
        }
        for p in terrain.values() {
            check(p, false)?
        }
        Ok(Self {
            surface,
            pixel: pixel.unwrap_or_default(),
            terrain,
        })
    }
    pub(super) fn density(&self, id: &str, base: &mut Value) {
        let Some(p) = self.terrain.get(id) else {
            return;
        };
        let mut stack = Vec::<Value>::new();
        for (op, arg) in p {
            let node = match op.as_str() {
                "input" => base.take(),
                "constant" => arg.clone(),
                "noise" => {
                    json!({"type":"minecraft:noise","noise":arg,"xz_scale":1.0,"y_scale":1.0})
                }
                "abs" | "square" | "negate" => {
                    json!({"type":format!("minecraft:{op}"),"input":stack.pop().unwrap()})
                }
                _ => {
                    let right = stack.pop().unwrap();
                    let left = stack.pop().unwrap();
                    json!({"type":format!("minecraft:{op}"),"left":left,"right":right})
                }
            };
            stack.push(if matches!(op.as_str(), "square" | "mul" | "add") {
                json!({"type":"minecraft:clamp","input":node,"min":-64.0,"max":64.0})
            } else {
                node
            });
        }
        *base = stack.pop().unwrap();
    }
    pub(super) fn shader(&self, mut source: String) -> String {
        if self.pixel.is_empty() {
            return source;
        }
        let original = source.clone();
        // Wrap only final outputs, after the host's kernel and colour stages.
        for entry in ["fs_copy", "fs_fxaa", "fs_sharpen"] {
            let Some(start) = source.find(&format!("@fragment fn {entry}(")) else {
                return original;
            };
            let Some(end) = source[start..].find("\n}") else {
                return original;
            };
            let Some(ret) = source[start..start + end].rfind("return ") else {
                return original;
            };
            let a = start + ret + 7;
            let Some(len) = source[a..start + end].find(';') else {
                return original;
            };
            let expr = format!("nclr_pixel(in.uv, {})", &source[a..a + len]);
            source.replace_range(a..a + len, &expr);
        }
        source.push_str("\nfn nclr_pixel(uv: vec2<f32>, color: vec4<f32>) -> vec4<f32> {\nlet tex = 1.0 / vec2<f32>(textureDimensions(world));\n");
        let mut stack = Vec::<usize>::new();
        for (i, (op, arg)) in self.pixel.iter().enumerate() {
            let expr = match op.as_str() {
                "input" => "color.rgb".to_string(),
                "constant" => format!("vec3<f32>({:.9})", arg.as_f64().unwrap()),
                "tap" => format!(
                    "textureSampleLevel(world, world_sampler, uv + vec2<f32>({}.0, {}.0) * tex, 0.0).rgb",
                    arg[0].as_i64().unwrap(),
                    arg[1].as_i64().unwrap()
                ),
                "abs" | "negate" | "square" => {
                    let a = stack.pop().unwrap();
                    match op.as_str() {
                        "abs" => format!("abs(v{a})"),
                        "negate" => format!("-v{a}"),
                        _ => format!("v{a} * v{a}"),
                    }
                }
                _ => {
                    let b = stack.pop().unwrap();
                    let a = stack.pop().unwrap();
                    match op.as_str() {
                        "add" => format!("v{a} + v{b}"),
                        "mul" => format!("v{a} * v{b}"),
                        "min" => format!("min(v{a}, v{b})"),
                        _ => format!("max(v{a}, v{b})"),
                    }
                }
            };
            source.push_str(&format!(
                "let v{i} = clamp({expr}, vec3<f32>(-64.0), vec3<f32>(64.0));\n"
            ));
            stack.push(i);
        }
        source.push_str(&format!(
            "return vec4<f32>(clamp(v{}, vec3<f32>(0.0), vec3<f32>(1.0)), color.a);\n}}\n",
            stack[0]
        ));
        source
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terrain_order() {
        let p = vec![
            ("input".into(), json!(0)),
            ("constant".into(), json!(0.2)),
            ("max".into(), json!(0)),
        ];
        let a = Programs::checked(None, None, BTreeMap::from([("a".into(), p)])).unwrap();
        let mut root = json!(1);
        a.density("a", &mut root);
        assert_eq!(root, json!({"type":"minecraft:max","left":1,"right":0.2}));
        assert!(check(&vec![("add".into(), json!(0))], true).is_err());
    }
}
