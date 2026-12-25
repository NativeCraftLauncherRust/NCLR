//! Read one immutable profile from the signed version module, never from player mods.
//! Each embedded framework owns its own OnceLock. Activate only after WASM admission.
use horizon_protocol::adapter::pre_config::{self, pack_layouts::Layouts};
use horizon_world::living_air::ClimbMotion;
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read, path::Path, sync::OnceLock};

const ENTRY: &str = "assets/nclr_runtime/runtime-v2.json";
const LIMIT: u64 = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema: u32,
    core_protocol: i32,
    #[serde(default)]
    gameplay: Gameplay,
    #[serde(default)]
    protocols: Vec<Protocol>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gameplay {
    pub hive_capacity: Option<usize>,
    pub berry_pricks: Option<bool>,
    pub peaceful_regeneration: Option<bool>,
    pub heal_ticks: Option<i32>,
    pub food_ticks: Option<i32>,
    pub heal_amount: Option<f32>,
    pub villager_food: BTreeMap<String, i32>,
    pub villager_pickup: BTreeMap<String, bool>,
    pub weapon_bonus: BTreeMap<String, f64>,
    pub strength_factor: Option<f64>,
    pub weakness_penalty: Option<f64>,
    pub climb_horizontal: Option<f64>,
    pub climb_descent: Option<f64>,
    pub climb_ascent: Option<f64>,
    pub climb_collision: Option<bool>,
}

impl Gameplay {
    fn validate(&self) -> Result<(), String> {
        let good_id = |id: &String| {
            id.len() <= 128
                && id.split_once(':').is_some_and(|(a, b)| {
                    !a.is_empty()
                        && !b.is_empty()
                        && !b.contains(':')
                        && id.bytes().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.:-/".contains(&c)
                        })
                })
        };
        if !(1..=64).contains(&self.hive_capacity.unwrap_or(3))
            || [self.heal_ticks, self.food_ticks]
                .into_iter()
                .flatten()
                .any(|t| !(1..=12000).contains(&t))
            || !(0.0..=20.0).contains(&self.heal_amount.unwrap_or(1.0))
            || [self.climb_horizontal, self.climb_descent, self.climb_ascent]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=2.0).contains(&v))
            || [self.strength_factor, self.weakness_penalty]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=10.0).contains(&v))
            || self.villager_food.values().any(|v| !(0..=64).contains(v))
            || self
                .weapon_bonus
                .values()
                .any(|v| !(0.0..=128.0).contains(v))
            || !self
                .weapon_bonus
                .keys()
                .chain(self.villager_food.keys())
                .chain(self.villager_pickup.keys())
                .all(good_id)
        {
            return Err("invalid version gameplay rules".into());
        }
        Ok(())
    }
    pub fn climb(&self, mut motion: ClimbMotion) -> ClimbMotion {
        if let Some(v) = self.climb_horizontal {
            motion.horizontal_limit = v;
        }
        if let Some(v) = self.climb_descent {
            motion.max_fall_speed = v;
        }
        if let Some(v) = self.climb_ascent {
            motion.climb_up_speed = v;
        }
        if let Some(v) = self.climb_collision {
            motion.climb_on_collision = v;
        }
        motion
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    wire: i32,
    same_layout_as: Option<i32>,
    pub label: Option<String>,
    pub chat_limit: Option<usize>,
    pub local_chunk_center: Option<bool>,
    pub allow_transfer: Option<bool>,
    #[serde(default)]
    incoming: Vec<(String, u16)>,
    #[serde(default)]
    outgoing: Vec<(String, u16)>,
    #[serde(default)]
    incoming_swaps: Vec<(i32, i32)>,
    #[serde(default)]
    outgoing_swaps: Vec<(i32, i32)>,
}

#[derive(Default)]
struct Profile {
    gameplay: Gameplay,
    protocols: BTreeMap<i32, Protocol>,
}
pub struct Pending(Profile, Layouts);
static ACTIVE: OnceLock<Profile> = OnceLock::new();
static DEFAULTS: std::sync::LazyLock<Gameplay> = std::sync::LazyLock::new(Gameplay::default);

pub fn rules() -> &'static Gameplay {
    ACTIVE.get().map(|p| &p.gameplay).unwrap_or(&DEFAULTS)
}
pub fn protocol(wire: i32) -> Option<&'static Protocol> {
    ACTIVE.get()?.protocols.get(&wire)
}

impl Pending {
    fn parse(data: &[u8]) -> Result<Self, String> {
        let doc: Document =
            serde_json::from_slice(data).map_err(|e| format!("version profile: {e}"))?;
        if doc.schema != 2
            || doc.core_protocol != horizon_protocol::PROTOCOL_VERSION
            || doc.protocols.len() > 128
        {
            return Err("unsupported version profile".into());
        }
        doc.gameplay.validate()?;
        let mut layouts = Layouts::default();
        let mut protocols = BTreeMap::new();
        for p in doc.protocols {
            let max_chat = if p.wire < 315 { 100 } else { 256 };
            if (p.same_layout_as.is_none() && !pre_config::supported(p.wire))
                || protocols.contains_key(&p.wire)
                || p.chat_limit.is_some_and(|v| v == 0 || v > max_chat)
                || (p.allow_transfer == Some(true) && p.wire < 766)
                || p.label.as_ref().is_some_and(|s| {
                    s.is_empty() || s.len() > 64 || s.chars().any(char::is_control)
                })
            {
                return Err(format!("invalid protocol profile {}", p.wire));
            }
            if !p.incoming.is_empty() || !p.outgoing.is_empty() {
                layouts.add(p.wire, &p.incoming, &p.outgoing)?;
            }
            if let Some(base) = p.same_layout_as {
                if base != horizon_protocol::PROTOCOL_VERSION {
                    return Err("unknown base layout".into());
                }
                layouts.add_compatible(
                    p.wire,
                    p.label.as_deref().ok_or("missing release label")?,
                    &p.incoming_swaps,
                    &p.outgoing_swaps,
                )?;
            } else if !p.incoming_swaps.is_empty() || !p.outgoing_swaps.is_empty() {
                layouts.add_modern(p.wire, &p.incoming_swaps, &p.outgoing_swaps)?;
            }
            protocols.insert(p.wire, p);
        }
        Ok(Self(
            Profile {
                gameplay: doc.gameplay,
                protocols,
            },
            layouts,
        ))
    }

    pub fn ensure_inactive() -> Result<(), String> {
        if ACTIVE.get().is_some() {
            return Err("Restart required to change runtime".into());
        }
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut count = 0;
        for entry in archive.file_names() {
            let name = entry.map_err(|e| e.to_string())?;
            if name.as_ref() == ENTRY {
                count += 1;
            } else if name
                .to_ascii_lowercase()
                .starts_with("assets/nclr_runtime/runtime-")
            {
                return Err("unknown runtime entry".into());
            }
        }
        if count == 0 && path.ends_with("runtime.hmod") {
            return Ok(None);
        }
        if count != 1 || !path.ends_with("runtime-v2.hmod") {
            return Err("version pack ABI does not match profile".into());
        }
        let mut bytes = Vec::new();
        archive
            .by_name(ENTRY)
            .map_err(|e| e.to_string())?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("version profile too large".into());
        }
        Self::parse(&bytes).map(Some)
    }

    pub fn activate(self) -> Result<(), String> {
        if ACTIVE.get().is_some() {
            return Err("version profile already installed".into());
        }
        self.1.activate()?;
        ACTIVE
            .set(self.0)
            .map_err(|_| "version profile already installed".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_are_checked_before_activation() {
        let parsed = Pending::parse(br#"{"schema":2,"core_protocol":779,"gameplay":{"heal_ticks":12},"protocols":[{"wire":47,"chat_limit":80}]}"#).unwrap();
        assert_eq!(parsed.0.gameplay.heal_ticks, Some(12));
        assert_eq!(parsed.0.protocols[&47].chat_limit, Some(80));
        assert_eq!(rules().heal_ticks, None);
        for bad in [
            r#""gameplay":{"food_ticks":0}"#,
            r#""gameplay":{"bad":1}"#,
            r#""protocols":[{"wire":47,"chat_limit":101}]"#,
            r#""protocols":[{"wire":47},{"wire":47}]"#,
            r#""protocols":[{"wire":99999}]"#,
            r#""protocols":[{"wire":47,"allow_transfer":true}]"#,
        ] {
            let data = format!(r#"{{"schema":2,"core_protocol":779,{bad}}}"#);
            assert!(Pending::parse(data.as_bytes()).is_err());
        }
    }
}
