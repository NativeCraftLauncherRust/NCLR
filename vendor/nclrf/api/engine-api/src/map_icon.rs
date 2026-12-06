//! Map landmark icons: the code/API side of a content pack's map decorations.

use crate::Identifier;
use serde::{Deserialize, Serialize};

/// One landmark icon: which structure it marks, which sprite draws it, and the
/// item drawn when the atlas has no such sprite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapIcon {
    /// The structure id the icon marks (`twilightforest:lich_tower`).
    pub structure: Identifier,
    /// The sprite resource in a registered atlas
    /// (`twilightforest:map/decorations/lich_tower`).
    pub sprite: Identifier,
    /// Item drawn when the sprite is not in the atlas
    /// (`twilightforest:lich_trophy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_item: Option<Identifier>,
}

/// The GUI sprite name a registered atlas stages a sprite under.
///
/// Matches the engine's rule: a sprite `sprite` of atlas `atlas` becomes
/// `<atlas namespace>:gui/atlases/<atlas path>/<sprite namespace>/<sprite path>`.
/// Tropies draw themselves with this name; see `api/engine-api` docs.
pub fn gui_sprite_name(atlas: &Identifier, sprite: &Identifier) -> Identifier {
    let path = format!(
        "gui/atlases/{}/{}/{}",
        atlas.path(),
        sprite.namespace(),
        sprite.path()
    );
    Identifier::from_parts(atlas.namespace(), &path)
        .expect("an atlas id and a sprite id compose into a valid path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_the_engine_sprite_name() {
        let atlas = Identifier::parse("twilightforest:trophies").unwrap();
        let sprite = Identifier::parse("twilightforest:block/trophy_lich_head").unwrap();
        assert_eq!(
            gui_sprite_name(&atlas, &sprite).to_string(),
            "twilightforest:gui/atlases/trophies/twilightforest/block/trophy_lich_head"
        );
    }

    #[test]
    fn map_icon_round_trips() {
        let icon = MapIcon {
            structure: Identifier::parse("twilightforest:lich_tower").unwrap(),
            sprite: Identifier::parse("twilightforest:map/decorations/lich_tower").unwrap(),
            fallback_item: Some(Identifier::parse("twilightforest:lich_trophy").unwrap()),
        };
        let json = serde_json::to_string(&icon).unwrap();
        let back: MapIcon = serde_json::from_str(&json).unwrap();
        assert_eq!(back, icon);
    }
}
