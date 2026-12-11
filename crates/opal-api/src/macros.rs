//! The macro that turns the declarations in `commands.rs` into types.

/// Declares every command and query in one place.
///
/// For each command it generates the payload struct (with serde and a JSON
/// Schema), its [`CommandSpec`](crate::CommandSpec) implementation, a
/// [`Command`](crate::Command) variant and a registry entry. Queries are the
/// same, plus an `output` type and a [`QueryResponse`](crate::QueryResponse)
/// variant.
macro_rules! define_api {
    (
        commands {
            $(
                $(#[doc = $cdoc:literal])*
                $cname:ident {
                    id: $cid:literal,
                    fluent: $cfluent:literal,
                    scope: $cscope:ident,
                    undoable: $cundo:literal,
                    shortcuts: [$($cshort:literal),* $(,)?],
                    args: { $( $(#[$cfmeta:meta])* $cfield:ident : $cfty:ty ),* $(,)? } $(,)?
                }
            )*
        }
        queries {
            $(
                $(#[doc = $qdoc:literal])*
                $qname:ident {
                    id: $qid:literal,
                    fluent: $qfluent:literal,
                    scope: $qscope:ident,
                    shortcuts: [$($qshort:literal),* $(,)?],
                    output: $qout:ty,
                    args: { $( $(#[$qfmeta:meta])* $qfield:ident : $qfty:ty ),* $(,)? } $(,)?
                }
            )*
        }
    ) => {
        $(
            $(#[doc = $cdoc])*
            #[doc = ""]
            #[doc = concat!("Command id: `", $cid, "`.")]
            #[derive(Debug, Clone, Default, PartialEq, ::serde::Serialize, ::serde::Deserialize, ::schemars::JsonSchema)]
            #[serde(deny_unknown_fields)]
            pub struct $cname {
                $( $(#[$cfmeta])* pub $cfield: $cfty, )*
            }

            impl $crate::CommandSpec for $cname {
                const META: $crate::Meta = $crate::Meta {
                    kind: $crate::Kind::Command,
                    id: $cid,
                    fluent_id: $cfluent,
                    scope: $crate::Scope::$cscope,
                    undoable: $cundo,
                    shortcuts: &[$($crate::Shortcut::new($cshort)),*],
                };
            }

            impl From<$cname> for Command {
                fn from(command: $cname) -> Self {
                    Self::$cname(command)
                }
            }
        )*

        $(
            $(#[doc = $qdoc])*
            #[doc = ""]
            #[doc = concat!("Query id: `", $qid, "`.")]
            #[derive(Debug, Clone, Default, PartialEq, ::serde::Serialize, ::serde::Deserialize, ::schemars::JsonSchema)]
            #[serde(deny_unknown_fields)]
            pub struct $qname {
                $( $(#[$qfmeta])* pub $qfield: $qfty, )*
            }

            impl $crate::QuerySpec for $qname {
                type Output = $qout;

                const META: $crate::Meta = $crate::Meta {
                    kind: $crate::Kind::Query,
                    id: $qid,
                    fluent_id: $qfluent,
                    scope: $crate::Scope::$qscope,
                    undoable: false,
                    shortcuts: &[$($crate::Shortcut::new($qshort)),*],
                };

                #[allow(clippy::result_large_err, reason = "the error is the response itself")]
                fn output_from(response: QueryResponse) -> Result<$qout, QueryResponse> {
                    #[allow(unreachable_patterns)]
                    match response {
                        QueryResponse::$qname(output) => Ok(output),
                        other => Err(other),
                    }
                }
            }

            impl From<$qname> for Query {
                fn from(query: $qname) -> Self {
                    Self::$qname(query)
                }
            }
        )*

        /// A change to make. Serialised as `{ "command": id, "args": { ... } }`.
        #[derive(Debug, Clone, PartialEq, ::serde::Serialize, ::serde::Deserialize)]
        #[serde(tag = "command", content = "args")]
        pub enum Command {
            $(
                $(#[doc = $cdoc])*
                #[serde(rename = $cid)]
                $cname($cname),
            )*
        }

        impl Command {
            /// This command's metadata.
            #[must_use]
            pub const fn meta(&self) -> &'static $crate::Meta {
                match self {
                    $( Self::$cname(_) => &<$cname as $crate::CommandSpec>::META, )*
                }
            }

            /// This command's id.
            #[must_use]
            pub const fn id(&self) -> &'static str {
                self.meta().id
            }
        }

        /// Something to read. Serialised as `{ "query": id, "args": { ... } }`.
        #[derive(Debug, Clone, PartialEq, ::serde::Serialize, ::serde::Deserialize)]
        #[serde(tag = "query", content = "args")]
        pub enum Query {
            $(
                $(#[doc = $qdoc])*
                #[serde(rename = $qid)]
                $qname($qname),
            )*
        }

        impl Query {
            /// This query's metadata.
            #[must_use]
            pub const fn meta(&self) -> &'static $crate::Meta {
                match self {
                    $( Self::$qname(_) => &<$qname as $crate::QuerySpec>::META, )*
                }
            }

            /// This query's id.
            #[must_use]
            pub const fn id(&self) -> &'static str {
                self.meta().id
            }
        }

        /// The answer to a [`Query`]. Serialises as the output alone.
        #[derive(Debug, Clone, PartialEq, ::serde::Serialize)]
        #[serde(untagged)]
        #[allow(
            clippy::large_enum_variant,
            reason = "an answer is made once and moved to its caller, never stored in bulk"
        )]
        pub enum QueryResponse {
            $(
                #[doc = concat!("The answer to `", $qid, "`.")]
                $qname($qout),
            )*
        }

        /// Every command and query, commands first, in declaration order.
        pub(crate) static DESCRIPTORS: &[$crate::Descriptor] = &[
            $( $crate::Descriptor::command::<$cname>(), )*
            $( $crate::Descriptor::query::<$qname>(), )*
        ];
    };
}

pub(crate) use define_api;
