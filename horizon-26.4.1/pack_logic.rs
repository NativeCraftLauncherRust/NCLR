//! Stateless signed engine logic. Separate from guest mod stores and imports.
use std::sync::Mutex;
use wasmparser::{Parser, Payload};
use wasmtime::{Engine, Instance, Module, Store, TypedFunc};
type Args = (f64, f64, f64, f64, f64);
type Hook = TypedFunc<Args, f64>;
const BUDGET: u64 = 20_000;

pub struct Logic {
    store: Mutex<Store<()>>,
    hooks: Vec<(String, Hook, std::sync::atomic::AtomicBool)>,
}
impl Logic {
    pub fn pacing(bytes: &[u8]) -> Result<(Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>, [u8; 3]), String> {
        // Optional custom section keeps old hosts able to run the same trend export.
        let mut streaks = None;
        let mut raw = false;
        let mut interval = false;
        let mut limit = false;
        for part in Parser::new(0).parse_all(bytes) {
            let Payload::CustomSection(s) = part.map_err(|e| e.to_string())? else { continue };
            if s.name() == "nclr.raw_interval.v1" {
                if raw || !s.data().is_empty() { return Err("invalid raw interval policy".into()); }
                raw = true;
            }
            if s.name() == "nclr.interval.v1" {
                if interval || !s.data().is_empty() { return Err("invalid frame interval policy".into()); }
                interval = true;
            }
            if s.name() == "nclr.limit.v1" {
                if limit || !s.data().is_empty() { return Err("invalid frame limit policy".into()); }
                limit = true;
            }
            if s.name() == "nclr.streak.v1" {
                if streaks.is_some() || s.data().len() != 3 ||
                    !s.data().iter().all(|v| (5..=240).contains(v)) {
                    return Err("invalid frame streak policy".into());
                }
                streaks = Some([s.data()[0], s.data()[1], s.data()[2]]);
            }
        }
        let module = Self::load(bytes, &["frame_trend".into()])?;
        Ok((Box::new(move |args: [f64; 5]| {
            if args[0] == 16. {
                if !raw { return None; }
                return module.checked("frame_trend", args, 0., 250_000_064.);
            }
            if args[0] == 8. {
                if !interval { return None; }
                return module.checked("frame_trend", args, 1., 100_000_000.);
            }
            if args[0] == 4. {
                if !limit { return None; }
                return module.checked("frame_trend", args, 0., args[1]);
            }
            module.checked("frame_trend", args, 0., 3.)
        }),
            streaks.unwrap_or([30, 180, 120])))
    }
    pub fn ingress(bytes: &[u8]) -> Result<Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>, String> {
        let mut batch = false;
        for part in Parser::new(0).parse_all(bytes) {
            if let Payload::CustomSection(s) = part.map_err(|e| e.to_string())?
                && s.name() == "nclr.batch.v1" {
                if batch || !s.data().is_empty() { return Err("invalid batch policy".into()); }
                batch = true;
            }
        }
        let module = Self::load(bytes, &["ingress_us".into()])?;
        Ok(Box::new(move |args| {
            if args[4] < 0. {
                if !batch { return None; }
                return module.checked("ingress_us", args, 0.01_f32.into(), 512.);
            }
            let value = module.checked("ingress_us", args, args[2], args[3])?;
            (value.fract() == 0.).then_some(value)
        }))
    }
    pub fn clock(bytes: &[u8]) -> Result<(Box<dyn Fn([f64; 5]) -> Option<f64> + Send + Sync>, bool), String> {
        let mut names = vec!["clock_step".into()];
        for part in Parser::new(0).parse_all(bytes) {
            if let Payload::ExportSection(exports) = part.map_err(|e| e.to_string())? {
                for export in exports {
                    let name = export.map_err(|e| e.to_string())?.name;
                    if matches!(name, "level_flags" | "weather_step") {
                        names.push(name.into());
                    }
                }
            }
        }
        let module = Self::load(bytes, &names)?;
        let weather = names.iter().any(|n| n == "weather_step");
        if weather && !names.iter().any(|n| n == "level_flags") {
            return Err("weather requires level flags".into());
        }
        Ok((Box::new(move |mut args| {
            if args[4] == 3. {
                args[4] = 0.;
                module.checked("weather_step", args, -2147483648., 2147483648.)
            } else if args[4] == 2. {
                args[4] = 0.;
                module.checked("weather_step", args, 0., 1.)
            } else if args[4] == 1. {
                args[4] = 0.;
                module.checked("level_flags", args, 0., 3.)
            } else {
                module.checked("clock_step", args, f64::MIN, f64::MAX)
            }
        }), weather))
    }
    pub fn load(bytes: &[u8], names: &[String]) -> Result<Self, String> {
        if bytes.len() > 65536 || names.is_empty() || names.len() > 6 {
            return Err("invalid logic module size or exports".into());
        }
        for part in Parser::new(0).parse_all(bytes) {
            match part.map_err(|e| e.to_string())? {
                Payload::Version { .. }
                | Payload::TypeSection(_)
                | Payload::ExportSection(_)
                | Payload::CodeSectionStart { .. }
                | Payload::CodeSectionEntry(_)
                | Payload::CustomSection(_)
                | Payload::End(_) => (),
                Payload::FunctionSection(s) if s.count() <= 64 => (),
                _ => return Err("logic modules cannot import, start, or retain guest state".into()),
            }
        }
        let mut config = crate::runtime::engine_config();
        config
            .epoch_interruption(false)
            .consume_fuel(true)
            .max_wasm_stack(64 * 1024);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        let module = Module::new(&engine, bytes).map_err(|e| e.to_string())?;
        if module.exports().count() != names.len() {
            return Err("unexpected logic exports".into());
        }
        let mut store = Store::new(&engine, ());
        store.set_fuel(BUDGET).map_err(|e| e.to_string())?;
        let instance = Instance::new(&mut store, &module, &[]).map_err(|e| e.to_string())?;
        let mut hooks = Vec::new();
        for name in names {
            let function = instance
                .get_typed_func::<Args, f64>(&mut store, name)
                .map_err(|e| format!("{name}: {e}"))?;
            hooks.push((
                name.clone(),
                function,
                std::sync::atomic::AtomicBool::new(false),
            ));
        }
        Ok(Self {
            store: Mutex::new(store),
            hooks,
        })
    }
    pub fn call(&self, name: &str, values: [f64; 5], limit: f64) -> f64 {
        self.checked(name, values, 0., limit).unwrap_or(values[0])
    }
    pub fn checked(&self, name: &str, values: [f64; 5], min: f64, limit: f64) -> Option<f64> {
        use std::sync::atomic::Ordering;
        let [base, a, b, c, d] = values;
        let Some((_, hook, disabled)) = self.hooks.iter().find(|(n, _, _)| n == name) else {
            return None;
        };
        if disabled.load(Ordering::Relaxed) || !values.iter().all(|v| v.is_finite()) {
            return None;
        }
        let Ok(mut store) = self.store.lock() else {
            return None;
        };
        if disabled.load(Ordering::Relaxed) {
            return None;
        }
        match store
            .set_fuel(BUDGET)
            .and_then(|_| hook.call(&mut *store, (base, a, b, c, d)))
        {
            Ok(n) if n.is_finite() && (min..=limit).contains(&n) => Some(n),
            _ => {
                disabled.store(true, Ordering::Relaxed);
                eprintln!("NCLR: disabled failing version hook {name}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Single export (heal), five f64 arguments, one f64 result.
    fn fixture(body: &[u8]) -> Vec<u8> {
        let mut bytes = b"\0asm\x01\0\0\0\x01\x0a\x01\x60\x05\x7c\x7c\x7c\x7c\x7c\x01\x7c\x03\x02\x01\0\x07\x08\x01\x04heal\0\0".to_vec();
        bytes.extend([10, (body.len() + 2) as u8, 1, body.len() as u8]);
        bytes.extend_from_slice(body);
        bytes
    }
    #[test]
    fn invalid_result_disables_only_this_instance() {
        let bytes = fixture(&[0, 0x20, 1, 0x0b]);
        let names = ["heal".to_owned()];
        let logic = Logic::load(&bytes, &names).unwrap();
        let call = |l: &Logic, n| l.call("heal", [1., n, 0., 0., 0.], 20.);
        assert_eq!(call(&logic, 3.), 3.);
        assert_eq!(call(&logic, 21.), 1.);
        assert_eq!(call(&logic, 3.), 1.);
        assert_eq!(call(&Logic::load(&bytes, &names).unwrap(), 3.), 3.);
        assert!(Logic::load(&bytes, &["climb".into()]).is_err());
    }
    #[test]
    fn fuel_exhaustion_returns_base() {
        let bytes = fixture(&[0, 0x03, 0x40, 0x0c, 0, 0x0b, 0x20, 0, 0x0b]);
        let logic = Logic::load(&bytes, &["heal".into()]).unwrap();
        assert_eq!(logic.call("heal", [2., 0., 0., 0., 0.], 20.), 2.);
        assert!(logic.hooks[0].2.load(std::sync::atomic::Ordering::Relaxed));
    }
}

#[path = "food_host.rs"]
pub mod food_host;
