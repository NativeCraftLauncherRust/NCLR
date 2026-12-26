{
    let snapshot = || {
        let health = self.health.data.get(self.health.ids.health).ok()?;
        let can_heal = rules.natural_regeneration && health > 0.0
            && health < self.attributes.clean_value_of("minecraft:max_health")? as f32;
        let mode = match crate::gameplay_knobs::food_difficulty(rules.difficulty) {
            Difficulty::Peaceful => 0,
            Difficulty::Easy => 1,
            Difficulty::Normal => 2,
            Difficulty::Hard => 3,
        };
        Some((mode, rules.natural_regeneration as i32, can_heal as i32, health))
    };
    if let Some(queries) = snapshot() {
        if pack_food_tick(&mut self.health.food, queries) {
            return Ok(());
        }
    }
}
