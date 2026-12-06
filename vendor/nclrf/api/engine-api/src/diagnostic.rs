//! A dependency-free diagnostic shape.
//!
//! NclRf maps these onto its richer `nclrf_domain::Diagnostic`; the engine only
//! logs them. Keeping the type here lets the crate compile both inside the
//! NclRf workspace and inside the engine workspace with no path dependency.

use serde::{Deserialize, Serialize};

/// How serious an issue is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The content is refused.
    Error,
    /// The content loads but is probably wrong.
    Warning,
}

/// One finding from validating content data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// Severity.
    pub severity: Severity,
    /// Stable code (`nclrf.engine.worldgen.duplicate_step_feature`).
    pub code: String,
    /// Human-readable detail.
    pub message: String,
    /// The resource the issue is about, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Issue {
    /// An error with a stable code.
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            target: None,
        }
    }

    /// A warning with a stable code.
    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(code, message)
        }
    }

    /// Attach the resource the issue is about.
    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_and_warning_differ_only_in_severity() {
        let error = Issue::error("x.y", "boom").with_target("ns:thing");
        let warning = Issue::warning("x.y", "hmm");
        assert_eq!(error.severity, Severity::Error);
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(error.target.as_deref(), Some("ns:thing"));
        assert_eq!(warning.target, None);
    }
}
