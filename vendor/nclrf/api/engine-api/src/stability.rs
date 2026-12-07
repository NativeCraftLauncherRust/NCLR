//! Stability tiers for the shared API surface.

/// How much downstream code may rely on an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stability {
    /// Downstream launchers may depend on it; breaking changes need a major
    /// version and a migration note.
    Stable,
    /// May change within one engine pin; announced in the pin's changelog.
    Experimental,
    /// Not an API: only guaranteed to compile with the matching patches.
    Private,
}

impl Stability {
    /// The tier name used in docs and in `build-info.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Experimental => "experimental",
            Self::Private => "private",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_are_ordered_stable_first() {
        assert!(Stability::Stable < Stability::Experimental);
        assert_eq!(Stability::Stable.as_str(), "stable");
    }
}
