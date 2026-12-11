//! Static metadata attached to every command and query.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Command, Query, QueryResponse, Scope, Shortcut};

/// Whether an entry changes state (a command) or only reads it (a query).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Changes state. Dispatched to the core and answered with a
    /// [`Receipt`](crate::Receipt).
    Command,
    /// Reads state. Has a typed output.
    Query,
}

/// What every command and query declares about itself. Menus, shortcuts, the
/// command palette, MCP tools and documentation are all generated from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Meta {
    /// Command or query.
    pub kind: Kind,
    /// The stable id, `area.action`, such as `live.next_slide`. Ids are part
    /// of the MCP and file formats: never rename one.
    pub id: &'static str,
    /// The Fluent message holding the title. Its `.description` attribute
    /// holds the longer help text.
    pub fluent_id: &'static str,
    /// The scope a caller needs.
    pub scope: Scope,
    /// Whether the core records it for undo.
    pub undoable: bool,
    /// Default keyboard shortcuts, most prominent first. Often empty.
    pub shortcuts: &'static [Shortcut],
}

impl Meta {
    /// The area: the part of the id before the first dot, such as `live`.
    /// MCP groups tools by area.
    #[must_use]
    pub fn area(&self) -> &'static str {
        self.id.split_once('.').map_or(self.id, |(area, _)| area)
    }

    /// The Fluent key for the short title shown in menus and the palette.
    #[must_use]
    pub const fn title_key(&self) -> FluentKey {
        FluentKey {
            message: self.fluent_id,
            attribute: None,
        }
    }

    /// The Fluent key for the description shown as help text.
    #[must_use]
    pub const fn description_key(&self) -> FluentKey {
        FluentKey {
            message: self.fluent_id,
            attribute: Some("description"),
        }
    }

    /// The Fluent message id this entry should use, derived from its id:
    /// `live.next_slide` becomes `command-live-next-slide`.
    #[must_use]
    pub fn expected_fluent_id(&self) -> String {
        format!("command-{}", self.id.replace(['.', '_'], "-"))
    }
}

/// A Fluent message, or one of its attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FluentKey {
    /// The message id, such as `command-live-next-slide`.
    pub message: &'static str,
    /// The attribute, such as `description`, or `None` for the message value.
    pub attribute: Option<&'static str>,
}

impl fmt::Display for FluentKey {
    /// Writes `message` or `message.attribute`, as Fluent references do.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.attribute {
            Some(attribute) => write!(f, "{}.{attribute}", self.message),
            None => f.write_str(self.message),
        }
    }
}

/// Implemented by every command payload.
pub trait CommandSpec:
    Into<Command> + Serialize + DeserializeOwned + JsonSchema + Send + 'static
{
    /// This command's metadata.
    const META: Meta;
}

/// Implemented by every query payload.
pub trait QuerySpec:
    Into<Query> + Serialize + DeserializeOwned + JsonSchema + Send + 'static
{
    /// What the query returns.
    type Output: Serialize + DeserializeOwned + JsonSchema + Send + 'static;

    /// This query's metadata.
    const META: Meta;

    /// Takes this query's output out of a [`QueryResponse`], handing the
    /// response back if it belongs to a different query.
    #[allow(
        clippy::result_large_err,
        reason = "the error is the response itself, handed back unchanged"
    )]
    fn output_from(response: QueryResponse) -> Result<Self::Output, QueryResponse>;
}
