//! Errors from reading files.
//!
//! Like the command bus's errors, each error has an English `Display` for
//! logs and assistants, and a Fluent message for the interface
//! ([`LoadError::fluent_id`], in `i18n/en-AU/library.ftl`) whose variables
//! are [`LoadError::fluent_args`].

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// The bytes are not JSON.
    #[error("the file is not valid JSON (line {line}, column {column}): {problem}")]
    NotJson {
        /// The line of the problem, from 1.
        line: usize,
        /// The column of the problem, from 1.
        column: usize,
        /// What was wrong, in English.
        problem: String,
    },
    /// The JSON is not an object with the expected `format`.
    #[error("the file is not an {expected} file (its format is {found:?})")]
    WrongFormat {
        /// The format expected, such as `opal-item`.
        expected: &'static str,
        /// The format the file names, if any.
        found: Option<String>,
    },
    /// There is no `version`.
    #[error("the file does not say which format version it uses")]
    MissingVersion,
    /// `version` is not a whole number from 1.
    #[error("the format version `{version}` is not valid")]
    InvalidVersion {
        /// The value as written.
        version: String,
    },
    /// A migration step failed.
    #[error("the file could not be updated from format version {from}: {problem}")]
    Migration {
        /// The version the failed step reads.
        from: u32,
        /// What went wrong, in English.
        problem: String,
    },
    /// A value has the wrong shape, such as a number where text belongs.
    #[error("{path}: {problem}")]
    Invalid {
        /// Where, as a JSON Pointer such as `/content/sections/0/slides`.
        path: String,
        /// What was wrong, in English.
        problem: String,
    },
    /// The file is from a newer version of Opal and this version cannot
    /// read even the parts it knows.
    #[error(
        "the file uses format version {version}, which is newer than this version of Opal understands"
    )]
    TooNew {
        /// The file's version.
        version: u32,
    },
}

impl LoadError {
    /// Every Fluent message these errors use.
    pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] = &[
        ("library-load-not-json", &["line", "column"]),
        ("library-load-wrong-format", &["expected"]),
        ("library-load-missing-version", &[]),
        ("library-load-invalid-version", &["version"]),
        ("library-load-migration", &["from", "problem"]),
        ("library-load-invalid", &["path", "problem"]),
        ("library-load-too-new", &["version"]),
    ];

    /// The Fluent message shown to users.
    #[must_use]
    pub const fn fluent_id(&self) -> &'static str {
        match self {
            Self::NotJson { .. } => "library-load-not-json",
            Self::WrongFormat { .. } => "library-load-wrong-format",
            Self::MissingVersion => "library-load-missing-version",
            Self::InvalidVersion { .. } => "library-load-invalid-version",
            Self::Migration { .. } => "library-load-migration",
            Self::Invalid { .. } => "library-load-invalid",
            Self::TooNew { .. } => "library-load-too-new",
        }
    }

    /// The variables for the Fluent message.
    #[must_use]
    pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::NotJson { line, column, .. } => {
                vec![("line", line.to_string()), ("column", column.to_string())]
            }
            Self::WrongFormat { expected, .. } => vec![("expected", (*expected).to_owned())],
            Self::MissingVersion => vec![],
            Self::InvalidVersion { version } => vec![("version", version.clone())],
            Self::Migration { from, problem } => {
                vec![("from", from.to_string()), ("problem", problem.clone())]
            }
            Self::Invalid { path, problem } => {
                vec![("path", path.clone()), ("problem", problem.clone())]
            }
            Self::TooNew { version } => vec![("version", version.to_string())],
        }
    }

    /// An `Invalid` error from a serde error at `path` (JSON Pointer).
    pub(crate) fn invalid(path: String, problem: &impl std::fmt::Display) -> Self {
        Self::Invalid {
            path,
            problem: problem.to_string(),
        }
    }
}

/// Converts `serde_path_to_error`'s `a.b[0].c` into a JSON Pointer under
/// `prefix`.
pub(crate) fn pointer(prefix: &str, path: &serde_path_to_error::Path) -> String {
    use serde_path_to_error::Segment;
    let mut out = prefix.to_owned();
    for segment in path {
        out.push('/');
        match segment {
            Segment::Seq { index } => out.push_str(&index.to_string()),
            Segment::Map { key } | Segment::Enum { variant: key } => {
                out.push_str(&escape_pointer(key));
            }
            Segment::Unknown => out.push('?'),
        }
    }
    out
}

/// Escapes a JSON Pointer token.
pub(crate) fn escape_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}
