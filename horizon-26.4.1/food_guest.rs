//! One isolated instance per player. Host owns health, save data and mod effects.
//! Snapshot mode requires pure queries. Keep mutable mod callbacks on native tick.
#[allow(dead_code)]
#[path = "shared-core/world_simulation.rs"]
mod food;
use food::*;
use std::cell::Cell;
thread_local! { static STATE: Cell<Option<FoodData>> = const {Cell::new(None)}; }

struct World {
    difficulty: Difficulty,
    regen: bool,
    can_heal: bool,
    health: f32,
    effect: f32,
}
impl FoodWorld for World {
    type Error = ();
    type Level = ();
    fn level(&mut self, _: &mut FoodData) -> Result<(), ()> {
        Ok(())
    }
    fn difficulty(&mut self, _: (), _: &mut FoodData) -> Result<Difficulty, ()> {
        Ok(self.difficulty)
    }
    fn natural_regeneration(&mut self, _: (), _: &mut FoodData) -> Result<bool, ()> {
        Ok(self.regen)
    }
    fn can_heal_naturally(&mut self, _: &mut FoodData) -> Result<bool, ()> {
        Ok(self.can_heal)
    }
    fn health(&mut self, _: &mut FoodData) -> Result<f32, ()> {
        Ok(self.health)
    }
    fn heal_naturally(&mut self, _: &mut FoodData, n: f32) -> Result<(), ()> {
        self.effect = n;
        Ok(())
    }
    fn hurt_starvation(&mut self, _: (), _: &mut FoodData, n: f32) -> Result<(), ()> {
        self.effect = -n;
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn food_load(
    food: i32,
    saturation: f32,
    exhaustion: f32,
    timer: i32,
    fast: i32,
    slow: i32,
) -> i32 {
    let rules = FoodRules {
        saturated_regen_min_food: fast,
        natural_regen_min_food: slow,
        ..Default::default()
    };
    if !rules.is_valid() || !saturation.is_finite() || !exhaustion.is_finite() {
        return 0;
    }
    STATE.set(Some(FoodData {
        food,
        saturation,
        exhaustion,
        timer,
        rules,
    }));
    1
}

/// Positive for healing, negative for starvation. NaN rejects the tick without writes.
#[unsafe(no_mangle)]
pub extern "C" fn food_tick(mode: i32, regen: i32, can_heal: i32, health: f32) -> f32 {
    let Some(mut data) = STATE.get() else {
        return f32::NAN;
    };
    let difficulty = match mode {
        0 => Difficulty::Peaceful,
        1 => Difficulty::Easy,
        2 => Difficulty::Normal,
        3 => Difficulty::Hard,
        _ => return f32::NAN,
    };
    if !health.is_finite() || !matches!(regen, 0 | 1) || !matches!(can_heal, 0 | 1) {
        return f32::NAN;
    }
    let mut world = World {
        difficulty,
        regen: regen == 1,
        can_heal: can_heal == 1,
        health,
        effect: 0.,
    };
    if data.tick(&mut world).is_err() {
        return f32::NAN;
    }
    STATE.set(Some(data));
    world.effect
}

#[unsafe(no_mangle)]
pub extern "C" fn food_field(index: i32) -> f64 {
    let Some(data) = STATE.get() else {
        return f64::NAN;
    };
    match index {
        0 => data.food as f64,
        1 => data.saturation as f64,
        2 => data.exhaustion as f64,
        3 => data.timer as f64,
        _ => f64::NAN,
    }
}
