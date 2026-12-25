//! Runtime adapter for registry operations implemented by shared NCLR data logic.
#[path = "shared-core/registry_snapshot.rs"]
mod registry_snapshot;
pub use registry_snapshot::{apply, valid_id};
