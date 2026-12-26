//! Hunger, saturation, exhaustion and server-side natural regeneration.
//!
//! [`FoodData`] keeps vanilla's four persisted fields and a [`FoodRules`]
//! value: the tunable limits used for that player. [`FoodRules::default`] is
//! vanilla, so a default `FoodData` eats and ticks exactly as vanilla does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}
/// Highest food level accepted, and the ceiling of every threshold and cap.
const MAX_FOOD: i32 = 20;
/// Highest value accepted for a floating-point threshold or cap.
const MAX_RATIO: f32 = 20.0;
/// Whether a floating-point threshold or cap is finite and within `0..=20`.
fn valid_ratio(value: f32) -> bool {
    value.is_finite() && (0.0..=MAX_RATIO).contains(&value)
}
/// Tunable limits for a player's [`FoodData`].
///
/// The fields are independent: changing [`max_level`](Self::max_level) does not
/// rescale the thresholds, and replacing [`FoodData::rules`] never clamps the
/// current food or saturation. Rules from untrusted input (NBT, imports,
/// commands) should be checked with [`FoodRules::is_valid`] or passed through
/// [`FoodRules::sanitized`] before use.
///
/// Valid ranges: `max_level` is `1..=20`; `sprint_threshold` and
/// `peaceful_saturation_cap` are finite and `0.0..=20.0`;
/// `saturated_regen_min_food` and `natural_regen_min_food` are `0..=20`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodRules {
    /// Highest food level; eating clamps food to `0..=max_level`.
    pub max_level: i32,
    /// [`FoodData::has_enough_food`] is `food as f32 > sprint_threshold`.
    pub sprint_threshold: f32,
    /// Food level from which natural regeneration with saturation may heal.
    pub saturated_regen_min_food: i32,
    /// Food level from which natural regeneration without saturation may heal.
    pub natural_regen_min_food: i32,
    /// Saturation ceiling for peaceful-difficulty regeneration. The gameplay
    /// layer applies it; it lives here so a player's rules travel together.
    pub peaceful_saturation_cap: f32,
}
impl Default for FoodRules {
    fn default() -> Self {
        Self {
            max_level: MAX_FOOD,
            sprint_threshold: 6.0,
            saturated_regen_min_food: 20,
            natural_regen_min_food: 18,
            peaceful_saturation_cap: 20.0,
        }
    }
}
impl FoodRules {
    /// Whether every field is in the valid range documented on [`FoodRules`].
    pub fn is_valid(&self) -> bool {
        (1..=MAX_FOOD).contains(&self.max_level)
            && valid_ratio(self.sprint_threshold)
            && (0..=MAX_FOOD).contains(&self.saturated_regen_min_food)
            && (0..=MAX_FOOD).contains(&self.natural_regen_min_food)
            && valid_ratio(self.peaceful_saturation_cap)
    }
    /// Clamps finite values into their valid range and replaces non-finite
    /// floats with their defaults. The result always satisfies
    /// [`is_valid`](Self::is_valid); thresholds are never rescaled to fit a
    /// changed `max_level`.
    pub fn sanitized(self) -> Self {
        let defaults = Self::default();
        let ratio = |value: f32, default: f32| {
            if value.is_finite() {
                value.clamp(0.0, MAX_RATIO)
            } else {
                default
            }
        };
        Self {
            max_level: self.max_level.clamp(1, MAX_FOOD),
            sprint_threshold: ratio(self.sprint_threshold, defaults.sprint_threshold),
            saturated_regen_min_food: self.saturated_regen_min_food.clamp(0, MAX_FOOD),
            natural_regen_min_food: self.natural_regen_min_food.clamp(0, MAX_FOOD),
            peaceful_saturation_cap: ratio(
                self.peaceful_saturation_cap,
                defaults.peaceful_saturation_cap,
            ),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct FoodData {
    pub food: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub timer: i32,
    /// Limits used by this player's eating and natural regeneration. Changing
    /// them does not clamp the current food or saturation.
    pub rules: FoodRules,
}
impl Default for FoodData {
    fn default() -> Self {
        Self {
            food: MAX_FOOD,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
            rules: FoodRules::default(),
        }
    }
}
fn min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        f32::from_bits(a.to_bits() | b.to_bits())
    } else {
        a.min(b)
    }
}
fn max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        f32::from_bits(a.to_bits() & b.to_bits())
    } else {
        a.max(b)
    }
}
/// `java.lang.Math.clamp` (26.4): `min(max(v, lo), hi)`, so clamping -0.0
/// into [0, hi] yields +0.0. Bounds here are 0 and the clamped food level,
/// so the inverted-range exception is unreachable.
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    min(max(v, lo), hi)
}
impl FoodData {
    pub fn eat(&mut self, nutrition: i32, saturation_modifier: f32) {
        self.eat_properties(nutrition, nutrition as f32 * saturation_modifier * 2.0);
    }
    pub fn eat_properties(&mut self, nutrition: i32, saturation: f32) {
        // `i32::clamp` panics when its bounds are inverted, so fold malformed
        // rules into `0..=20` first: a negative maximum cannot panic and a
        // maximum above 20 cannot push food past vanilla's cap.
        let ceiling = self.rules.max_level.clamp(0, MAX_FOOD);
        self.food = nutrition.wrapping_add(self.food).clamp(0, ceiling);
        self.saturation = clamp(saturation + self.saturation, 0.0, self.food as f32);
    }
    pub fn add_exhaustion(&mut self, value: f32) {
        self.exhaustion = min(self.exhaustion + value, 40.0);
    }
    pub fn has_enough_food(&self) -> bool {
        self.food as f32 > self.rules.sprint_threshold
    }
    pub fn needs_food(&self) -> bool {
        self.food < self.rules.max_level
    }
    pub fn tick<W: FoodWorld>(&mut self, world: &mut W) -> Result<(), W::Error> {
        let level = world.level(self)?;
        let difficulty = world.difficulty(level, self)?;
        if self.exhaustion > 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = max(self.saturation - 1.0, 0.0);
            } else if difficulty != Difficulty::Peaceful {
                self.food = self.food.wrapping_sub(1).max(0);
            }
        }
        let regenerate = world.natural_regeneration(level, self)?;
        if regenerate
            && self.saturation > 0.0
            && world.can_heal_naturally(self)?
            && self.food >= self.rules.saturated_regen_min_food
        {
            self.timer = self.timer.wrapping_add(1);
            if self.timer >= 10 {
                let amount = min(self.saturation, 6.0);
                world.heal_naturally(self, amount / 6.0)?;
                self.add_exhaustion(amount);
                self.timer = 0;
            }
        } else if regenerate
            && self.food >= self.rules.natural_regen_min_food
            && world.can_heal_naturally(self)?
        {
            self.timer = self.timer.wrapping_add(1);
            if self.timer >= 80 {
                world.heal_naturally(self, 1.0)?;
                self.add_exhaustion(6.0);
                self.timer = 0;
            }
        } else if self.food <= 0 {
            self.timer = self.timer.wrapping_add(1);
            if self.timer >= 80 {
                if world.health(self)? > 10.0
                    || difficulty == Difficulty::Hard
                    || (world.health(self)? > 1.0 && difficulty == Difficulty::Normal)
                {
                    world.hurt_starvation(level, self, 1.0)?;
                }
                self.timer = 0;
            }
        } else {
            self.timer = 0;
        }
        Ok(())
    }
}
/// World hooks preserve short-circuit query order. Callbacks can mutate food
/// state; errors retain earlier writes and effects. The level is captured once.
pub trait FoodWorld {
    type Error;
    type Level: Copy;
    fn level(&mut self, food: &mut FoodData) -> Result<Self::Level, Self::Error>;
    fn difficulty(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
    ) -> Result<Difficulty, Self::Error>;
    fn natural_regeneration(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
    ) -> Result<bool, Self::Error>;
    fn can_heal_naturally(&mut self, food: &mut FoodData) -> Result<bool, Self::Error>;
    fn heal_naturally(&mut self, food: &mut FoodData, amount: f32) -> Result<(), Self::Error>;
    fn health(&mut self, food: &mut FoodData) -> Result<f32, Self::Error>;
    /// Resolve the player's starvation damage source and dispatch hurtServer on
    /// the captured level; the native boolean hurt result is ignored.
    fn hurt_starvation(
        &mut self,
        level: Self::Level,
        food: &mut FoodData,
        amount: f32,
    ) -> Result<(), Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    fn food(food: i32, saturation: f32, rules: FoodRules) -> FoodData {
        FoodData {
            food,
            saturation,
            rules,
            ..FoodData::default()
        }
    }

    fn max_level(max_level: i32) -> FoodRules {
        FoodRules {
            max_level,
            ..FoodRules::default()
        }
    }

    /// Records the callbacks `tick` makes, in order, and the heal/starvation amounts.
    struct World {
        difficulty: Difficulty,
        natural_regeneration: bool,
        hurt: bool,
        health: f32,
        calls: Vec<&'static str>,
        healed: Vec<f32>,
        starved: Vec<f32>,
    }
    impl World {
        fn new() -> Self {
            Self {
                difficulty: Difficulty::Normal,
                natural_regeneration: false,
                hurt: false,
                health: 20.0,
                calls: Vec::new(),
                healed: Vec::new(),
                starved: Vec::new(),
            }
        }
    }
    impl FoodWorld for World {
        type Error = Infallible;
        type Level = ();
        fn level(&mut self, _: &mut FoodData) -> Result<(), Infallible> {
            self.calls.push("level");
            Ok(())
        }
        fn difficulty(&mut self, _: (), _: &mut FoodData) -> Result<Difficulty, Infallible> {
            self.calls.push("difficulty");
            Ok(self.difficulty)
        }
        fn natural_regeneration(&mut self, _: (), _: &mut FoodData) -> Result<bool, Infallible> {
            self.calls.push("natural_regeneration");
            Ok(self.natural_regeneration)
        }
        fn can_heal_naturally(&mut self, _: &mut FoodData) -> Result<bool, Infallible> {
            self.calls.push("is_hurt");
            Ok(self.hurt)
        }
        fn heal_naturally(&mut self, _: &mut FoodData, amount: f32) -> Result<(), Infallible> {
            self.calls.push("heal");
            self.healed.push(amount);
            Ok(())
        }
        fn health(&mut self, _: &mut FoodData) -> Result<f32, Infallible> {
            self.calls.push("health");
            Ok(self.health)
        }
        fn hurt_starvation(
            &mut self,
            _: (),
            _: &mut FoodData,
            amount: f32,
        ) -> Result<(), Infallible> {
            self.calls.push("hurt_starvation");
            self.starved.push(amount);
            Ok(())
        }
    }

    #[test]
    fn vanilla_defaults_keep_eating_and_sprint_boundaries() {
        // Sprinting needs more than 6 food; eating is offered below 20.
        assert!(!food(6, 0.0, FoodRules::default()).has_enough_food());
        assert!(food(7, 0.0, FoodRules::default()).has_enough_food());
        assert!(food(19, 0.0, FoodRules::default()).needs_food());
        assert!(!food(20, 0.0, FoodRules::default()).needs_food());

        // Vanilla eating: food caps at 20, saturation gains by 2x the modifier
        // times nutrition and caps at the food level.
        let mut f = food(16, 0.0, FoodRules::default());
        f.eat(4, 1.0);
        assert_eq!((f.food, f.saturation), (20, 8.0));
        f.eat(4, 10.0);
        assert_eq!((f.food, f.saturation), (20, 20.0));
    }

    #[test]
    fn vanilla_defaults_keep_regeneration_thresholds() {
        // With saturation, healing starts at food 20 (timer 10 heals min(sat, 6) / 6).
        let mut f = food(20, 3.0, FoodRules::default());
        f.timer = 9;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert_eq!(world.healed, [0.5]);
        assert_eq!(f.timer, 0);
        assert_eq!(f.exhaustion, 3.0);
        assert_eq!(f.food, 20);

        // At 19 the saturated branch does not fire; the slow branch only counts.
        let mut f = food(19, 3.0, FoodRules::default());
        f.timer = 9;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert!(world.healed.is_empty());
        assert_eq!(f.timer, 10);

        // Without saturation, slow healing starts at food 18 (timer 80 heals 1).
        let mut f = food(18, 0.0, FoodRules::default());
        f.timer = 79;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert_eq!(world.healed, [1.0]);
        assert_eq!(f.timer, 0);
        assert_eq!(f.exhaustion, 6.0);

        // At 17 neither regeneration branch applies.
        let mut f = food(17, 0.0, FoodRules::default());
        f.timer = 79;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert!(world.healed.is_empty());
        assert_eq!(f.timer, 0);
    }

    #[test]
    fn custom_max_level_clamps_eating_and_queries() {
        let rules = max_level(6);

        // Eating stops at 6 and saturation stays at or below the food level.
        let mut f = food(3, 1.5, rules);
        f.eat(5, 0.2);
        assert_eq!((f.food, f.saturation), (6, 3.5));
        let mut f = food(3, 1.5, rules);
        f.eat_properties(5, 10.0);
        assert_eq!((f.food, f.saturation), (6, 6.0));
        assert!(!f.needs_food());
        assert!(!f.has_enough_food());
        assert!(food(5, 0.0, rules).needs_food());

        // Eating again at the ceiling keeps both values capped.
        f.eat_properties(2, 3.0);
        assert_eq!((f.food, f.saturation), (6, 6.0));

        // A food level above a newly lowered ceiling is pulled down by the next meal.
        let mut f = food(14, 12.0, rules);
        f.eat_properties(1, 0.0);
        assert_eq!((f.food, f.saturation), (6, 6.0));

        // Wrapping addition and negative nutrition stay inside 0..=6.
        let mut f = food(5, 0.0, rules);
        f.eat_properties(i32::MAX, 0.0);
        assert_eq!(f.food, 0);
        let mut f = food(6, 0.0, rules);
        f.eat_properties(i32::MIN, 0.0);
        assert_eq!(f.food, 0);
        let mut f = food(5, 4.0, rules);
        f.eat_properties(-2, 0.0);
        assert_eq!((f.food, f.saturation), (3, 3.0));
    }

    #[test]
    fn odd_and_malformed_max_levels_stay_safe() {
        // max_level = 1: one point of food and at most one of saturation.
        let one = max_level(1);
        let mut f = food(0, 0.0, one);
        f.eat_properties(4, 100.0);
        assert_eq!((f.food, f.saturation), (1, 1.0));
        assert!(!f.needs_food());
        assert!(!f.has_enough_food());
        assert!(food(0, 0.0, one).needs_food());

        // Non-positive maxima cannot panic in `clamp` and keep food at zero.
        for bad in [0, -1, i32::MIN] {
            let mut f = food(10, 5.0, max_level(bad));
            f.eat_properties(1, 1.0);
            assert_eq!((f.food, f.saturation), (0, 0.0), "max_level {bad}");
            assert!(!max_level(bad).is_valid());
        }

        // A maximum above 20 is invalid and cannot lift food past vanilla's 20.
        let high = max_level(21);
        assert!(!high.is_valid());
        let mut f = food(19, 0.0, high);
        f.eat_properties(5, 0.0);
        assert_eq!(f.food, 20);
    }

    #[test]
    fn sprint_threshold_controls_has_enough_food() {
        let rules = FoodRules {
            sprint_threshold: 3.0,
            ..FoodRules::default()
        };
        assert!(!food(3, 0.0, rules).has_enough_food());
        assert!(food(4, 0.0, rules).has_enough_food());

        // A malformed NaN threshold never reports enough food (sanitize repairs it).
        let nan = FoodRules {
            sprint_threshold: f32::NAN,
            ..FoodRules::default()
        };
        assert!(!food(20, 0.0, nan).has_enough_food());
    }

    #[test]
    fn saturated_regeneration_uses_rule_threshold() {
        let rules = FoodRules {
            saturated_regen_min_food: 15,
            natural_regen_min_food: 10,
            ..FoodRules::default()
        };
        let mut f = food(15, 2.0, rules);
        f.timer = 9;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert_eq!(world.healed, [2.0 / 6.0]);
        assert_eq!(f.timer, 0);
        assert_eq!(f.exhaustion, 2.0);
        assert_eq!(f.food, 15);
        assert_eq!(
            world.calls,
            vec![
                "level",
                "difficulty",
                "natural_regeneration",
                "is_hurt",
                "heal"
            ]
        );

        // The same state does nothing under vanilla thresholds.
        let mut vanilla = food(15, 2.0, FoodRules::default());
        vanilla.timer = 9;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        vanilla.tick(&mut world).unwrap();
        assert!(world.healed.is_empty());
        assert_eq!(vanilla.timer, 0);
    }

    #[test]
    fn natural_regeneration_uses_rule_threshold() {
        let rules = FoodRules {
            natural_regen_min_food: 10,
            ..FoodRules::default()
        };
        let mut f = food(12, 0.0, rules);
        f.timer = 79;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        f.tick(&mut world).unwrap();
        assert_eq!(world.healed, [1.0]);
        assert_eq!(f.timer, 0);
        assert_eq!(f.exhaustion, 6.0);
        assert_eq!(f.food, 12);

        // Vanilla's 18 threshold does not regenerate at 12.
        let mut vanilla = food(12, 0.0, FoodRules::default());
        vanilla.timer = 79;
        let mut world = World::new();
        world.natural_regeneration = true;
        world.hurt = true;
        vanilla.tick(&mut world).unwrap();
        assert!(world.healed.is_empty());
        assert_eq!(vanilla.timer, 0);
    }

    #[test]
    fn validation_accepts_boundaries_and_rejects_out_of_range() {
        assert!(FoodRules::default().is_valid());
        assert!(
            FoodRules {
                max_level: 1,
                sprint_threshold: 0.0,
                saturated_regen_min_food: 0,
                natural_regen_min_food: 20,
                peaceful_saturation_cap: 20.0,
            }
            .is_valid()
        );
        for bad in [0, 21, -5] {
            assert!(!max_level(bad).is_valid(), "max_level {bad}");
        }
        for bad in [-0.1, 20.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(
                !FoodRules {
                    sprint_threshold: bad,
                    ..FoodRules::default()
                }
                .is_valid()
            );
            assert!(
                !FoodRules {
                    peaceful_saturation_cap: bad,
                    ..FoodRules::default()
                }
                .is_valid()
            );
        }
        for bad in [-1, 21] {
            assert!(
                !FoodRules {
                    saturated_regen_min_food: bad,
                    ..FoodRules::default()
                }
                .is_valid()
            );
            assert!(
                !FoodRules {
                    natural_regen_min_food: bad,
                    ..FoodRules::default()
                }
                .is_valid()
            );
        }

        // A lower max_level keeps the default thresholds valid: nothing is rescaled.
        let small = max_level(6);
        assert!(small.is_valid());
        assert_eq!(small.sanitized(), small);
        assert_eq!(
            (
                small.sprint_threshold,
                small.saturated_regen_min_food,
                small.natural_regen_min_food,
            ),
            (6.0, 20, 18)
        );
    }

    #[test]
    fn sanitize_clamps_finite_values_and_replaces_non_finite() {
        let clamped = FoodRules {
            max_level: 0,
            sprint_threshold: 25.0,
            saturated_regen_min_food: -2,
            natural_regen_min_food: 30,
            peaceful_saturation_cap: -1.0,
        };
        assert_eq!(
            clamped.sanitized(),
            FoodRules {
                max_level: 1,
                sprint_threshold: 20.0,
                saturated_regen_min_food: 0,
                natural_regen_min_food: 20,
                peaceful_saturation_cap: 0.0,
            }
        );
        let non_finite = FoodRules {
            max_level: 99,
            sprint_threshold: f32::INFINITY,
            saturated_regen_min_food: 21,
            natural_regen_min_food: -1,
            peaceful_saturation_cap: f32::NAN,
        };
        let sanitized = non_finite.sanitized();
        assert_eq!(
            sanitized,
            FoodRules {
                max_level: 20,
                sprint_threshold: 6.0,
                saturated_regen_min_food: 20,
                natural_regen_min_food: 0,
                peaceful_saturation_cap: 20.0,
            }
        );
        assert!(sanitized.is_valid());
        assert_eq!(sanitized.sanitized(), sanitized);
    }

    #[test]
    fn changing_rules_leaves_current_food_and_saturation_alone() {
        let mut f = food(20, 18.0, FoodRules::default());
        f.rules = max_level(6);
        assert_eq!((f.food, f.saturation), (20, 18.0));
        // Only the next meal applies the new ceiling.
        f.eat_properties(0, 0.0);
        assert_eq!((f.food, f.saturation), (6, 6.0));
    }

    #[test]
    fn food_data_and_rules_are_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<FoodData>();
        assert_copy::<FoodRules>();
        let mut original = FoodData::default();
        let snapshot = original;
        original.eat(4, 1.0);
        assert_eq!(snapshot.food, 20);
        assert_eq!(snapshot.rules, FoodRules::default());
    }
}
