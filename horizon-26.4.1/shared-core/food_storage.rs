//! FoodData fields and FoodRules in a vanilla player NBT compound.
use {
    crate::food::{FoodData, FoodRules},
    horizon_core::nbt::{Compound, JavaString, Tag},
};
fn int(tag: Option<&Tag>, default: i32) -> i32 {
    match tag {
        Some(Tag::Byte(v)) => i32::from(*v),
        Some(Tag::Short(v)) => i32::from(*v),
        Some(Tag::Int(v)) => *v,
        Some(Tag::Long(v)) => *v as i32,
        Some(Tag::Float(v)) => f32::from_bits(*v).floor() as i32,
        Some(Tag::Double(v)) => f64::from_bits(*v).floor() as i32,
        _ => default,
    }
}
fn float(tag: Option<&Tag>, default: f32) -> f32 {
    match tag {
        Some(Tag::Byte(v)) => f32::from(*v),
        Some(Tag::Short(v)) => f32::from(*v),
        Some(Tag::Int(v)) => *v as f32,
        Some(Tag::Long(v)) => *v as f32,
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        _ => default,
    }
}
/// Java float tag factories normalize both signed zeros to the shared positive zero.
fn float_tag(v: f32) -> Tag {
    Tag::Float(if v == 0.0 { 0 } else { v.to_bits() })
}
impl FoodRules {
    /// Top-level player compound key holding the rules as a compound.
    pub const NBT_KEY: &str = "horizon:food_rules";
    /// Schema version written into the rules compound.
    pub const NBT_VERSION: i32 = 1;
    /// Reads rules from a player compound.
    ///
    /// A missing or non-compound `horizon:food_rules` value, and each missing
    /// or non-numeric field, falls back to its default; the result is then
    /// passed through [`FoodRules::sanitized`], so out-of-range and non-finite
    /// saved values never reach gameplay. `version` and unknown fields are
    /// ignored on read, so older and newer saves both load.
    pub fn read_nbt(tag: &Compound) -> FoodRules {
        let mut rules = FoodRules::default();
        let Some(Tag::Compound(data)) = tag.get(&JavaString::from(Self::NBT_KEY)) else {
            return rules;
        };
        let get = |name: &str| data.get(&JavaString::from(name));
        rules.max_level = int(get("max_level"), rules.max_level);
        rules.sprint_threshold = float(get("sprint_threshold"), rules.sprint_threshold);
        rules.saturated_regen_min_food = int(
            get("saturated_regen_min_food"),
            rules.saturated_regen_min_food,
        );
        rules.natural_regen_min_food =
            int(get("natural_regen_min_food"), rules.natural_regen_min_food);
        rules.peaceful_saturation_cap = float(
            get("peaceful_saturation_cap"),
            rules.peaceful_saturation_cap,
        );
        rules.sanitized()
    }
    /// Writes the rules as a compound under `horizon:food_rules`, or removes a
    /// stale key when these are the default rules so vanilla saves stay
    /// unchanged. The rules are written as given: sanitize or validate rules
    /// from untrusted input before storing them.
    pub fn write_nbt(&self, tag: &mut Compound) {
        if *self == FoodRules::default() {
            tag.remove(&JavaString::from(Self::NBT_KEY));
            return;
        }
        let mut data = Compound::new();
        data.insert("version".into(), Tag::Int(Self::NBT_VERSION));
        data.insert("max_level".into(), Tag::Int(self.max_level));
        data.insert("sprint_threshold".into(), float_tag(self.sprint_threshold));
        data.insert(
            "saturated_regen_min_food".into(),
            Tag::Int(self.saturated_regen_min_food),
        );
        data.insert(
            "natural_regen_min_food".into(),
            Tag::Int(self.natural_regen_min_food),
        );
        data.insert(
            "peaceful_saturation_cap".into(),
            float_tag(self.peaceful_saturation_cap),
        );
        tag.insert(Self::NBT_KEY.into(), Tag::Compound(data));
    }
}
impl FoodData {
    /// Missing or nonnumeric values reset each field to its native default.
    /// Numeric values are converted without clamping the resulting food state.
    /// Rules come from the top-level `horizon:food_rules` compound and are
    /// sanitized; a missing or malformed value resets them to vanilla defaults,
    /// so old saves load with vanilla rules.
    pub fn read_nbt(&mut self, tag: &Compound) {
        let get = |s: &str| tag.get(&JavaString::from(s));
        self.food = int(get("foodLevel"), 20);
        self.timer = int(get("foodTickTimer"), 0);
        self.saturation = float(get("foodSaturationLevel"), 5.0);
        self.exhaustion = float(get("foodExhaustionLevel"), 0.0);
        self.rules = FoodRules::read_nbt(tag);
    }
    /// Writes these four fields and the rules while preserving other player
    /// data. Java float tag factories normalize both signed zeros to the shared
    /// positive zero. Default rules write no rules key and remove a stale one.
    pub fn write_nbt(&self, tag: &mut Compound) {
        tag.insert("foodLevel".into(), Tag::Int(self.food));
        tag.insert("foodTickTimer".into(), Tag::Int(self.timer));
        tag.insert("foodSaturationLevel".into(), float_tag(self.saturation));
        tag.insert("foodExhaustionLevel".into(), float_tag(self.exhaustion));
        self.rules.write_nbt(tag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> JavaString {
        JavaString::from(name)
    }
    fn non_default_rules() -> FoodRules {
        FoodRules {
            max_level: 6,
            sprint_threshold: 5.0,
            saturated_regen_min_food: 6,
            natural_regen_min_food: 5,
            peaceful_saturation_cap: 7.5,
        }
    }

    #[test]
    fn non_default_rules_round_trip_through_the_player_compound() {
        let rules = non_default_rules();
        let food = FoodData {
            food: 7,
            saturation: 3.5,
            exhaustion: 1.25,
            timer: 4,
            rules,
        };
        let mut tag = Compound::new();
        tag.insert("unrelated".into(), Tag::String("keep".into()));
        food.write_nbt(&mut tag);

        let Tag::Compound(saved) = tag.get(&key(FoodRules::NBT_KEY)).unwrap() else {
            panic!("rules are saved as a compound");
        };
        assert_eq!(saved.get(&key("version")), Some(&Tag::Int(1)));
        assert_eq!(saved.get(&key("max_level")), Some(&Tag::Int(6)));
        assert_eq!(
            saved.get(&key("sprint_threshold")),
            Some(&Tag::Float(5.0f32.to_bits()))
        );
        assert_eq!(
            saved.get(&key("saturated_regen_min_food")),
            Some(&Tag::Int(6))
        );
        assert_eq!(
            saved.get(&key("natural_regen_min_food")),
            Some(&Tag::Int(5))
        );
        assert_eq!(
            saved.get(&key("peaceful_saturation_cap")),
            Some(&Tag::Float(7.5f32.to_bits()))
        );

        // Unknown fields inside the rules compound and at the top level are ignored.
        if let Some(Tag::Compound(saved)) = tag.get_mut(&key(FoodRules::NBT_KEY)) {
            saved.insert("future_field".into(), Tag::String("ignored".into()));
        }
        tag.insert("another:mod".into(), Tag::Int(9));

        let mut loaded = FoodData::default();
        loaded.read_nbt(&tag);
        assert_eq!(
            (
                loaded.food,
                loaded.saturation,
                loaded.exhaustion,
                loaded.timer
            ),
            (7, 3.5, 1.25, 4)
        );
        assert_eq!(loaded.rules, rules);
        assert_eq!(
            tag.get(&key("unrelated")),
            Some(&Tag::String("keep".into()))
        );
    }

    #[test]
    fn absent_or_malformed_rules_fall_back_to_vanilla_defaults() {
        // Default rules write no key; old saves have none either.
        let mut tag = Compound::new();
        FoodData::default().write_nbt(&mut tag);
        assert_eq!(tag.len(), 4);
        assert!(tag.get(&key(FoodRules::NBT_KEY)).is_none());
        let mut loaded = FoodData {
            rules: non_default_rules(),
            ..FoodData::default()
        };
        loaded.read_nbt(&tag);
        assert_eq!(loaded.rules, FoodRules::default());
        assert_eq!(FoodRules::read_nbt(&Compound::new()), FoodRules::default());

        // A non-compound value is ignored as a whole.
        for bad in [
            Tag::Int(5),
            Tag::String("rules".into()),
            Tag::List(vec![Tag::Int(1)]),
        ] {
            let mut tag = Compound::new();
            tag.insert(FoodRules::NBT_KEY.into(), bad);
            assert_eq!(FoodRules::read_nbt(&tag), FoodRules::default());
        }

        // Wrong types fall back per field; numeric tags convert like the vanilla fields.
        let mut data = Compound::new();
        data.insert("max_level".into(), Tag::String("six".into()));
        data.insert("sprint_threshold".into(), Tag::Int(5));
        data.insert("saturated_regen_min_food".into(), Tag::Byte(6));
        data.insert("natural_regen_min_food".into(), Tag::Short(5));
        data.insert(
            "peaceful_saturation_cap".into(),
            Tag::Double(7.5f64.to_bits()),
        );
        let mut tag = Compound::new();
        tag.insert(FoodRules::NBT_KEY.into(), Tag::Compound(data));
        assert_eq!(
            FoodRules::read_nbt(&tag),
            FoodRules {
                max_level: 20,
                sprint_threshold: 5.0,
                saturated_regen_min_food: 6,
                natural_regen_min_food: 5,
                peaceful_saturation_cap: 7.5,
            }
        );
    }

    #[test]
    fn invalid_saved_rules_are_sanitized_when_read() {
        let mut data = Compound::new();
        data.insert("version".into(), Tag::Int(1));
        data.insert("max_level".into(), Tag::Int(-3));
        data.insert(
            "sprint_threshold".into(),
            Tag::Float(f32::INFINITY.to_bits()),
        );
        data.insert("saturated_regen_min_food".into(), Tag::Int(99));
        data.insert("natural_regen_min_food".into(), Tag::Int(-4));
        data.insert(
            "peaceful_saturation_cap".into(),
            Tag::Float(f32::NAN.to_bits()),
        );
        let mut tag = Compound::new();
        tag.insert(FoodRules::NBT_KEY.into(), Tag::Compound(data));
        let rules = FoodRules::read_nbt(&tag);
        assert_eq!(
            rules,
            FoodRules {
                max_level: 1,
                sprint_threshold: 6.0,
                saturated_regen_min_food: 20,
                natural_regen_min_food: 0,
                peaceful_saturation_cap: 20.0,
            }
        );
        assert!(rules.is_valid());
    }

    #[test]
    fn default_rules_remove_a_stale_key_and_leave_the_vanilla_fields() {
        // A compound written with custom rules, then rewritten with defaults.
        let mut tag = Compound::new();
        tag.insert("unrelated".into(), Tag::Int(42));
        non_default_rules().write_nbt(&mut tag);
        assert!(tag.get(&key(FoodRules::NBT_KEY)).is_some());
        FoodRules::default().write_nbt(&mut tag);
        assert!(tag.get(&key(FoodRules::NBT_KEY)).is_none());
        assert_eq!(tag.get(&key("unrelated")), Some(&Tag::Int(42)));

        // FoodData::write_nbt keeps other player data and writes no rules key for defaults.
        let mut saved = Compound::new();
        saved.insert("unrelated".into(), Tag::Int(42));
        saved.insert(FoodRules::NBT_KEY.into(), Tag::String("stale".into()));
        FoodData::default().write_nbt(&mut saved);
        assert_eq!(saved.len(), 5);
        assert!(saved.get(&key(FoodRules::NBT_KEY)).is_none());
        assert_eq!(saved.get(&key("unrelated")), Some(&Tag::Int(42)));
        assert_eq!(saved.get(&key("foodLevel")), Some(&Tag::Int(20)));
        assert_eq!(
            saved.get(&key("foodSaturationLevel")),
            Some(&Tag::Float(5.0f32.to_bits()))
        );
        assert_eq!(saved.get(&key("foodExhaustionLevel")), Some(&Tag::Float(0)));
        assert_eq!(saved.get(&key("foodTickTimer")), Some(&Tag::Int(0)));
    }
}
