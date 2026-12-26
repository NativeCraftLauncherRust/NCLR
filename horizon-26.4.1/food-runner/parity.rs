use crate::{baseline_rules, food::*};

#[derive(Clone, Copy)]
struct World(Difficulty, bool, f32, f32);
impl FoodWorld for World {
    type Error = ();
    type Level = ();
    fn level(&mut self, _: &mut FoodData) -> Result<(), ()> { Ok(()) }
    fn difficulty(&mut self, _: (), _: &mut FoodData) -> Result<Difficulty, ()> { Ok(self.0) }
    fn natural_regeneration(&mut self, _: (), _: &mut FoodData) -> Result<bool, ()> { Ok(self.1) }
    fn can_heal_naturally(&mut self, _: &mut FoodData) -> Result<bool, ()> { Ok(self.2 < 20.) }
    fn health(&mut self, _: &mut FoodData) -> Result<f32, ()> { Ok(self.2) }
    fn heal_naturally(&mut self, _: &mut FoodData, amount: f32) -> Result<(), ()> {
        self.3 += amount;
        Ok(())
    }
    fn hurt_starvation(&mut self, _: (), _: &mut FoodData, amount: f32) -> Result<(), ()> {
        self.3 -= amount;
        Ok(())
    }
}

pub fn compare(enabled: bool) {
    use Difficulty::*;
    for (mode, difficulty) in [Peaceful, Easy, Normal, Hard].into_iter().enumerate() {
        for (food, saturation, exhaustion, timer) in [
            (0, 0., 0., 79), (1, 0., 5., 79), (20, 0.5, 4., 9),
            (20, 1., 5., 9), (18, 0., 0., 79), (19, 0., 6., 78),
        ] {
            for health in [1., 10., 20.] {
                for regen in [false, true] {
                    let mut expected = FoodData { food, saturation, exhaustion, timer, rules: Default::default() };
                    let mut actual = expected;
                    let mut reference = World(difficulty, regen, health, 0.);
                    let mut host = reference;
                    expected.tick(&mut reference).unwrap();
                    let queries = (mode as i32, regen as i32, (health < 20.) as i32, health);
                    let used = baseline_rules::pack_food_tick(&mut actual, queries);
                    assert_eq!(used, enabled && reference.3 == 0.);
                    if !used {
                        actual.tick(&mut host).unwrap();
                    }
                    let fields = |d: FoodData| (d.food, d.saturation, d.exhaustion, d.timer);
                    assert_eq!((fields(actual), host.3), (fields(expected), reference.3));
                }
            }
        }
    }
}
