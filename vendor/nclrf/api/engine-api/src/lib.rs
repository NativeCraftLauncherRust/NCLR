//! Stable API surface shared by NclRf and the Horizon engine patches.
//!
//! Stability tiers (see [`Stability`]):
//! - [`Stability::Stable`]: downstream launchers may depend on it; breaking
//!   changes need a major version and a migration note.
//! - [`Stability::Experimental`]: may change within one engine pin.
//! - [`Stability::Private`]: not an API; only guaranteed to compile together
//!   with the engine patch series.

#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod block_state;
pub mod diagnostic;
pub mod dimension;
pub mod identifier;
pub mod map_icon;
pub mod stability;
pub mod worldgen;

pub use block_state::BlockStateSpec;
pub use diagnostic::{Issue, Severity};
pub use dimension::ContentDimension;
pub use identifier::Identifier;
pub use map_icon::{gui_sprite_name, MapIcon};
pub use stability::Stability;
pub use worldgen::{dedupe_by, dedupe_step, validate_biome_steps};
