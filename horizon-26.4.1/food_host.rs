//! Bounded snapshot execution. Never invoke mod callbacks inside a guest call.
use wasmparser::{Parser, Payload};
use wasmtime::{Engine, Instance, Module, Store, StoreLimitsBuilder};

pub struct FoodModule(Module);
pub type Snapshot = (i32, f32, f32, i32, i32, i32);
pub type Queries = (i32, i32, i32, f32);
pub type Outcome = (i32, f32, f32, i32, f32);

impl FoodModule {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 65536 {
            return Err("oversized food module".into());
        }
        for part in Parser::new(0).parse_all(bytes) {
            match part.map_err(|e| e.to_string())? {
                // Rust wasm-ld emits one fixed null funcref slot.
                Payload::TableSection(t) => {
                    let range = t.range();
                    let start = usize::try_from(range.start).map_err(|_| "invalid table start")?;
                    let end = usize::try_from(range.end).map_err(|_| "invalid table end")?;
                    if bytes.get(start..end) != Some(&[1, 0x70, 1, 1, 1][..]) {
                        return Err("unexpected food table".into());
                    }
                }
                Payload::ImportSection(_)
                | Payload::StartSection { .. }
                | Payload::ElementSection(_) => {
                    return Err("unexpected food module capability".into());
                }
                Payload::FunctionSection(f) if f.count() > 64 => {
                    return Err("too many functions".into());
                }
                _ => {}
            }
        }
        let mut config = crate::runtime::engine_config();
        config
            .epoch_interruption(false)
            .consume_fuel(true)
            .max_wasm_stack(65536);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        let guest = Self(Module::new(&engine, bytes).map_err(|e| e.to_string())?);
        guest
            .step((20, 5., 0., 0, 20, 18), (2, 0, 0, 20.))
            .ok_or("invalid food ABI")?;
        Ok(guest)
    }

    /// Fresh store prevents hidden guest state crossing players. None leaves the
    /// host snapshot untouched so native tick may run once on the original data.
    pub fn step(&self, input: Snapshot, queries: Queries) -> Option<Outcome> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(2097152)
            .memories(1)
            .tables(1)
            .table_elements(1)
            .instances(1)
            .build();
        let mut store = Store::new(self.0.engine(), limits);
        store.limiter(|s| s);
        store.set_fuel(20000).ok()?;
        let instance = Instance::new(&mut store, &self.0, &[]).ok()?;
        let load = instance
            .get_typed_func::<Snapshot, i32>(&mut store, "food_load")
            .ok()?;
        let tick = instance
            .get_typed_func::<Queries, f32>(&mut store, "food_tick")
            .ok()?;
        let field = instance
            .get_typed_func::<i32, f64>(&mut store, "food_field")
            .ok()?;
        if load.call(&mut store, input).ok()? != 1 {
            return None;
        }
        let effect = tick.call(&mut store, queries).ok()?;
        let mut read = |i| field.call(&mut store, i).ok();
        let (food, sat, ex, timer) = (read(0)?, read(1)?, read(2)?, read(3)?);
        if !(0.0..=20.).contains(&food)
            || food.fract() != 0.
            || !(0.0..=20.).contains(&sat)
            || !(0.0..=40.).contains(&ex)
            || !(0.0..=12000.).contains(&timer)
            || timer.fract() != 0.
            || !(-1.0..=1.).contains(&effect)
        {
            return None;
        }
        Some((food as i32, sat as f32, ex as f32, timer as i32, effect))
    }
}
