//! Permission scopes.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a caller is allowed to do. Every command and query declares the
/// scope it needs, and MCP tokens carry the scope they grant.
///
/// Scopes are ordered: `edit` grants `control`, and `control` grants `read`.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Look at state, outputs and the library without changing anything.
    /// The default, as the least a token can do.
    #[default]
    Read,
    /// Run the live output: move between slides, blank and unblank.
    Control,
    /// Change the library and services.
    Edit,
}

impl Scope {
    /// Every scope, from least to most powerful.
    pub const ALL: [Self; 3] = [Self::Read, Self::Control, Self::Edit];

    /// Whether a caller holding this scope may run something that needs
    /// `required`.
    #[must_use]
    pub fn grants(self, required: Self) -> bool {
        self >= required
    }

    /// The stable name used on the wire, such as `control`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Control => "control",
            Self::Edit => "edit",
        }
    }

    /// The Fluent message naming this scope. Its `.description` attribute
    /// explains it, for example when creating an MCP token.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Read => "scope-read",
            Self::Control => "scope-control",
            Self::Edit => "scope-edit",
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::Scope;

    #[test]
    fn higher_scopes_grant_lower_ones() {
        assert!(Scope::Edit.grants(Scope::Control));
        assert!(Scope::Edit.grants(Scope::Read));
        assert!(Scope::Control.grants(Scope::Read));
        assert!(Scope::Control.grants(Scope::Control));
        assert!(!Scope::Read.grants(Scope::Control));
        assert!(!Scope::Control.grants(Scope::Edit));
    }

    #[test]
    fn wire_names_match_serde() {
        for scope in Scope::ALL {
            let json = serde_json::to_value(scope).unwrap();
            assert_eq!(json, scope.as_str());
        }
    }
}
