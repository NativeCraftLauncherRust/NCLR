//! Block states as the engine patch series reads them.
//!
//! Content packs may spell a state three ways:
//! - `namespace:block[prop=value,...]` (the canonical string),
//! - `{"id": "...", "properties": {...}}` (the engine bundle form),
//! - `{"Name": "...", "Properties": {...}}` (the jar/vanilla form).
//!
//! [`BlockStateSpec`] normalises all three and prints the canonical string.

use crate::Identifier;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// A block state: identifier plus sorted properties.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockStateSpec {
    /// The block identifier.
    pub id: Identifier,
    /// State properties; sorted so formatting is deterministic.
    pub properties: BTreeMap<String, String>,
}

impl BlockStateSpec {
    /// A state with no properties.
    pub fn plain(id: Identifier) -> Self {
        Self {
            id,
            properties: BTreeMap::new(),
        }
    }

    /// Parse `namespace:block[k=v,...]`.
    pub fn parse(value: &str) -> Result<Self, String> {
        let (id, props) = match value.split_once('[') {
            Some((id, rest)) => {
                let inner = rest
                    .strip_suffix(']')
                    .ok_or_else(|| format!("state `{value}` has an unclosed property list"))?;
                (id, Some(inner))
            }
            None => (value, None),
        };
        let id = Identifier::parse(id)?;
        let mut properties = BTreeMap::new();
        if let Some(inner) = props {
            for part in inner.split(',').filter(|p| !p.is_empty()) {
                let (key, value) = part
                    .split_once('=')
                    .ok_or_else(|| format!("state `{value}` has a property without `=`"))?;
                if key.is_empty() || value.is_empty() {
                    return Err(format!("state `{value}` has an empty property"));
                }
                properties.insert(key.to_owned(), value.to_owned());
            }
        }
        Ok(Self { id, properties })
    }

    /// Read either engine (`id`/`properties`) or jar (`Name`/`Properties`)
    /// JSON. Returns `None` when the object holds neither spelling.
    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        let object = value.as_object()?;
        let (id, props) = if let Some(id) = object.get("id").or_else(|| object.get("Name")) {
            (id.as_str()?, object.get("properties").or_else(|| object.get("Properties")))
        } else {
            return None;
        };
        let id = Identifier::parse(id).ok()?;
        let mut properties = BTreeMap::new();
        if let Some(props) = props.and_then(|p| p.as_object()) {
            for (key, value) in props {
                let value = value.as_str()?;
                properties.insert(key.clone(), value.to_owned());
            }
        }
        Some(Self { id, properties })
    }

    /// The engine bundle spelling: `{"id": ..., "properties": {...}}`,
    /// omitting an empty property map.
    pub fn to_json(&self) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        object.insert("id".into(), self.id.to_string().into());
        if !self.properties.is_empty() {
            object.insert(
                "properties".into(),
                serde_json::Value::Object(
                    self.properties
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone().into()))
                        .collect(),
                ),
            );
        }
        serde_json::Value::Object(object)
    }
}

impl fmt::Display for BlockStateSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.properties.is_empty() {
            return write!(f, "{}", self.id);
        }
        write!(f, "{}[", self.id)?;
        for (index, (key, value)) in self.properties.iter().enumerate() {
            if index > 0 {
                f.write_str(",")?;
            }
            write!(f, "{key}={value}")?;
        }
        f.write_str("]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_properties_in_any_order_and_prints_sorted() {
        let state = BlockStateSpec::parse("twilightforest:iron_oreberry_bush[layers=0,age=3]").unwrap();
        assert_eq!(state.properties.get("age").map(String::as_str), Some("3"));
        assert_eq!(state.to_string(), "twilightforest:iron_oreberry_bush[age=3,layers=0]");
        assert_eq!(BlockStateSpec::parse(&state.to_string()).unwrap(), state);
    }

    #[test]
    fn reads_engine_and_jar_json_forms() {
        let engine = serde_json::json!({"id": "minecraft:oak_log", "properties": {"axis": "y"}});
        let jar = serde_json::json!({"Name": "minecraft:oak_log", "Properties": {"axis": "y"}});
        let from_engine = BlockStateSpec::from_json(&engine).unwrap();
        let from_jar = BlockStateSpec::from_json(&jar).unwrap();
        assert_eq!(from_engine, from_jar);
        assert_eq!(from_engine.to_string(), "minecraft:oak_log[axis=y]");
        assert_eq!(from_engine.to_json()["id"], "minecraft:oak_log");
    }

    #[test]
    fn refuses_unclosed_and_malformed_properties() {
        assert!(BlockStateSpec::parse("minecraft:stone[axis=y").is_err());
        assert!(BlockStateSpec::parse("minecraft:stone[axis]").is_err());
        assert!(BlockStateSpec::parse("minecraft:stone[=y]").is_err());
    }
}
