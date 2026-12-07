//! Resource identifiers (`namespace:path`), the spelling every content pack
//! and the engine share.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A validated `namespace:path` identifier.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Identifier {
    namespace: String,
    path: String,
}

impl Identifier {
    /// Parse `namespace:path`.
    ///
    /// The namespace is `[a-z0-9_.-]+`; the path is `[a-z0-9_./-]+` and may
    /// contain `/`. Uppercase and empty halves are refused, matching the
    /// engine's resource identifiers.
    pub fn parse(value: &str) -> Result<Self, String> {
        let (namespace, path) = value
            .split_once(':')
            .ok_or_else(|| format!("identifier `{value}` has no namespace"))?;
        Self::from_parts(namespace, path)
            .ok_or_else(|| format!("identifier `{value}` is not a valid resource id"))
    }

    /// Build an identifier from two halves, validating both.
    pub fn from_parts(namespace: &str, path: &str) -> Option<Self> {
        let namespace_ok = !namespace.is_empty()
            && namespace
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'));
        let path_ok = !path.is_empty()
            && path
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/'));
        (namespace_ok && path_ok).then(|| Self {
            namespace: namespace.to_owned(),
            path: path.to_owned(),
        })
    }

    /// The namespace half.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The path half.
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.namespace, self.path)
    }
}

impl TryFrom<String> for Identifier {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Identifier> for String {
    fn from(value: Identifier) -> Self {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_round_trips() {
        let id = Identifier::parse("twilightforest:tree/selector/canopy_trees").unwrap();
        assert_eq!(id.namespace(), "twilightforest");
        assert_eq!(id.path(), "tree/selector/canopy_trees");
        assert_eq!(id.to_string(), "twilightforest:tree/selector/canopy_trees");
    }

    #[test]
    fn refuses_uppercase_and_missing_halves() {
        assert!(Identifier::parse("TwilightForest:trophy").is_err());
        assert!(Identifier::parse("twilightforest").is_err());
        assert!(Identifier::parse(":path").is_err());
        assert!(Identifier::parse("ns:").is_err());
    }

    #[test]
    fn serde_uses_the_string_form() {
        let id = Identifier::parse("twilightforest:lich").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"twilightforest:lich\"");
        let back: Identifier = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }
}
