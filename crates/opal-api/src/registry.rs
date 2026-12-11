//! The registry of every command and query.

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::commands::DESCRIPTORS;
use crate::{
    ApiError, Command, CommandInfo, CommandList, CommandSpec, Envelope, ErrorBody, EventRecord,
    Kind, Meta, Query, QuerySpec, Receipt, Scope,
};

/// A parsed command or query, ready for the core.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "a request is made once per action and moved, never kept in bulk"
)]
pub enum Request {
    /// A command to dispatch.
    Command(Command),
    /// A query to answer.
    Query(Query),
}

/// One registry entry: metadata, schemas and a parser.
#[derive(Clone, Copy)]
pub struct Descriptor {
    meta: Meta,
    args_schema: fn() -> Schema,
    output_schema: fn() -> Schema,
    parse: fn(Value) -> Result<Request, ApiError>,
}

impl Descriptor {
    pub(crate) const fn command<C: CommandSpec>() -> Self {
        Self {
            meta: C::META,
            args_schema: args_schema_for::<C>,
            output_schema: output_schema_for::<Receipt>,
            parse: parse_command::<C>,
        }
    }

    pub(crate) const fn query<Q: QuerySpec>() -> Self {
        Self {
            meta: Q::META,
            args_schema: args_schema_for::<Q>,
            output_schema: output_schema_for::<Q::Output>,
            parse: parse_query::<Q>,
        }
    }

    /// The entry's metadata.
    #[must_use]
    pub const fn meta(&self) -> &Meta {
        &self.meta
    }

    /// The JSON Schema (draft 2020-12) of the arguments object.
    #[must_use]
    pub fn args_schema(&self) -> Schema {
        (self.args_schema)()
    }

    /// The JSON Schema of the result: a [`Receipt`] for commands, the output
    /// type for queries.
    #[must_use]
    pub fn output_schema(&self) -> Schema {
        (self.output_schema)()
    }

    /// Parses JSON arguments. `null` counts as an empty object, since MCP
    /// clients often omit arguments for commands that take none.
    pub fn parse(&self, args: Value) -> Result<Request, ApiError> {
        (self.parse)(args)
    }

    /// The entry in a form that can be sent over MCP.
    #[must_use]
    pub fn info(&self) -> CommandInfo {
        let meta = &self.meta;
        CommandInfo {
            id: meta.id.to_owned(),
            kind: meta.kind,
            area: meta.area().to_owned(),
            title_key: meta.title_key().to_string(),
            description_key: meta.description_key().to_string(),
            scope: meta.scope,
            undoable: meta.undoable,
            shortcuts: meta.shortcuts.iter().map(ToString::to_string).collect(),
            args_schema: self.args_schema().to_value(),
            output_schema: self.output_schema().to_value(),
        }
    }
}

impl std::fmt::Debug for Descriptor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Descriptor")
            .field("meta", &self.meta)
            .finish_non_exhaustive()
    }
}

/// Every command and query, with metadata and schemas. Menus, shortcuts, the
/// command palette, MCP tools and documentation are generated from this.
#[derive(Debug)]
pub struct Registry {
    descriptors: &'static [Descriptor],
}

static REGISTRY: Registry = Registry {
    descriptors: DESCRIPTORS,
};

/// The registry.
#[must_use]
pub fn registry() -> &'static Registry {
    &REGISTRY
}

impl Registry {
    /// Every entry, commands first, in declaration order.
    pub fn iter(&self) -> impl Iterator<Item = &'static Descriptor> {
        self.descriptors.iter()
    }

    /// Every command.
    pub fn commands(&self) -> impl Iterator<Item = &'static Descriptor> {
        self.iter().filter(|d| d.meta.kind == Kind::Command)
    }

    /// Every query.
    pub fn queries(&self) -> impl Iterator<Item = &'static Descriptor> {
        self.iter().filter(|d| d.meta.kind == Kind::Query)
    }

    /// The entry with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&'static Descriptor> {
        self.descriptors.iter().find(|d| d.meta.id == id)
    }

    /// Looks up an id, checks the caller's scope and parses the arguments.
    /// This is the path for MCP, the CLI and anything else that speaks JSON.
    pub fn parse(&self, id: &str, args: Value, granted: Scope) -> Result<Request, ApiError> {
        let descriptor = self.get(id).ok_or_else(|| ApiError::UnknownCommand {
            command: id.to_owned(),
        })?;
        if !granted.grants(descriptor.meta.scope) {
            return Err(ApiError::PermissionDenied {
                command: id.to_owned(),
                required: descriptor.meta.scope,
            });
        }
        descriptor.parse(args)
    }

    /// The answer to `commands.list`.
    #[must_use]
    pub fn command_list(&self) -> CommandList {
        CommandList {
            commands: self.iter().map(Descriptor::info).collect(),
        }
    }

    /// The ids of entries that `covered` rejects.
    ///
    /// This is the hook for coverage tests in the crates that build on the
    /// registry. For example, `opal-mcp` should assert that
    /// `registry().uncovered(|meta| tool_for(meta.id).is_some())` is empty,
    /// and `opal-ui` the same for its menu and palette bindings, so that a
    /// new command fails the build until it is reachable everywhere.
    pub fn uncovered(&self, mut covered: impl FnMut(&Meta) -> bool) -> Vec<&'static str> {
        self.iter()
            .filter(|d| !covered(&d.meta))
            .map(|d| d.meta.id)
            .collect()
    }

    /// One JSON document describing the whole contract: each entry's
    /// metadata and schemas, plus the event, error and envelope schemas.
    /// Checked in as `crates/opal-api/schema/opal-api.json`.
    ///
    /// # Panics
    ///
    /// Only if a [`CommandInfo`] fails to serialise, which would be a bug.
    #[must_use]
    pub fn schema_document(&self) -> Value {
        let entries: Map<String, Value> = self
            .iter()
            .map(|d| {
                let mut info = serde_json::to_value(d.info()).expect("command info serialises");
                if let Some(object) = info.as_object_mut() {
                    object.remove("id");
                }
                (d.meta.id.to_owned(), info)
            })
            .collect();
        json!({
            "entries": entries,
            "event": output_schema_for::<EventRecord>().to_value(),
            "error": output_schema_for::<ErrorBody>().to_value(),
            "envelope": output_schema_for::<Envelope<Value>>().to_value(),
        })
    }
}

fn args_schema_for<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_deserialize()
        .into_generator()
        .into_root_schema_for::<T>()
}

fn output_schema_for<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
}

fn parse_args<T: DeserializeOwned>(id: &str, args: Value) -> Result<T, ApiError> {
    let args = if args.is_null() {
        Value::Object(Map::new())
    } else {
        args
    };
    serde_json::from_value(args).map_err(|error| ApiError::InvalidArguments {
        command: id.to_owned(),
        problem: error.to_string(),
    })
}

fn parse_command<C: CommandSpec>(args: Value) -> Result<Request, ApiError> {
    parse_args::<C>(C::META.id, args).map(|command| Request::Command(command.into()))
}

fn parse_query<Q: QuerySpec>(args: Value) -> Result<Request, ApiError> {
    parse_args::<Q>(Q::META.id, args).map(|query| Request::Query(query.into()))
}
