//! A content mod's level registration, as the engine patch layer consumes it.

use crate::Identifier;
use crate::diagnostic::Issue;
use serde::{Deserialize, Serialize};

/// One content dimension: the id plus the level stem and dimension-type JSON
/// that the engine patch layer feeds to `overrides`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentDimension {
    /// Dimension id (`namespace:path`), the id `/execute in` accepts.
    pub id: Identifier,
    /// Level stem JSON object (generator and its settings).
    pub level_stem: String,
    /// Dimension-type JSON object (the fields the mod sets).
    pub dimension_type: String,
    /// Sea level for generators that read no noise settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sea_level: Option<i32>,
}

impl ContentDimension {
    /// Check the JSON fragments and the sea level.
    ///
    /// A level stem must be a JSON object; so must the dimension type. The
    /// generator is not interpreted here (the engine owns that), only the
    /// shape that would otherwise panic deep inside world loading.
    pub fn validate(&self) -> Result<(), Issue> {
        let stem = serde_json::from_str::<serde_json::Value>(&self.level_stem).map_err(|error| {
            Issue::error(
                "nclrf.engine.dimension.level_stem",
                format!("`{}` level stem is not JSON: {error}", self.id),
            )
            .with_target(self.id.to_string())
        })?;
        if !stem.is_object() {
            return Err(Issue::error(
                "nclrf.engine.dimension.level_stem",
                format!("`{}` level stem is not a JSON object", self.id),
            )
            .with_target(self.id.to_string()));
        }
        let dimension_type = serde_json::from_str::<serde_json::Value>(&self.dimension_type)
            .map_err(|error| {
                Issue::error(
                    "nclrf.engine.dimension.dimension_type",
                    format!("`{}` dimension type is not JSON: {error}", self.id),
                )
                .with_target(self.id.to_string())
            })?;
        if !dimension_type.is_object() {
            return Err(Issue::error(
                "nclrf.engine.dimension.dimension_type",
                format!("`{}` dimension type is not a JSON object", self.id),
            )
            .with_target(self.id.to_string()));
        }
        if let Some(sea_level) = self.sea_level
            && !(-64..=320).contains(&sea_level)
        {
            return Err(Issue::error(
                "nclrf.engine.dimension.sea_level",
                format!("`{}` sea level {sea_level} is outside -64..=320", self.id),
            )
            .with_target(self.id.to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dimension(stem: &str, kind: &str) -> ContentDimension {
        ContentDimension {
            id: Identifier::parse("twilightforest:twilight_forest").unwrap(),
            level_stem: stem.into(),
            dimension_type: kind.into(),
            sea_level: Some(64),
        }
    }

    #[test]
    fn accepts_objects() {
        let dim = dimension(
            r#"{"generator":{"type":"minecraft:noise"}}"#,
            r#"{"has_skylight":false}"#,
        );
        assert_eq!(dim.validate(), Ok(()));
    }

    #[test]
    fn rejects_non_json_and_non_objects() {
        let bad_json = dimension("not json", "{}");
        assert_eq!(
            bad_json.validate().unwrap_err().code,
            "nclrf.engine.dimension.level_stem"
        );
        let not_object = dimension("[]", "{}");
        assert!(not_object.validate().is_err());
    }

    #[test]
    fn rejects_an_out_of_range_sea_level() {
        let mut dim = dimension("{}", "{}");
        dim.sea_level = Some(400);
        assert_eq!(
            dim.validate().unwrap_err().code,
            "nclrf.engine.dimension.sea_level"
        );
    }
}
