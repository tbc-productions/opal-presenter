//! Loading documents of any version: format checks and in-memory
//! migrations.
//!
//! Each migration takes a document from version `n` to `n + 1`, working on
//! the raw JSON object, so later versions of the model never need to read old
//! shapes. Files are only rewritten in the current version when they are next
//! saved.

use serde_json::{Map, Value};

use crate::error::LoadError;

/// A step from one format version to the next.
#[derive(Clone, Copy)]
pub struct Migration {
    /// The version this step reads; it writes `from + 1`.
    pub from: u32,
    /// Changes the document in place. The `version` field is updated by the
    /// caller.
    pub apply: fn(&mut Map<String, Value>) -> Result<(), String>,
}

impl std::fmt::Debug for Migration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Migration")
            .field("from", &self.from)
            .finish_non_exhaustive()
    }
}

/// How a loaded file's version compares with this version of Opal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionStatus {
    /// Already the current version.
    Current,
    /// Migrated in memory from an older version. Saving writes the current
    /// version.
    Migrated {
        /// The version the file was written in.
        from: u32,
    },
    /// Written by a newer version of Opal. Fields this version knows were
    /// read and everything else is kept, but the library should open it
    /// read-only and suggest an update.
    Newer {
        /// The version the file was written in.
        version: u32,
    },
}

impl VersionStatus {
    /// Whether the file must not be saved by this version.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::Newer { .. })
    }
}

/// Reads JSON bytes as an object of the given `format`, a UTF-8 byte-order
/// mark allowed.
pub(crate) fn read_object(
    bytes: &[u8],
    format: &'static str,
) -> Result<Map<String, Value>, LoadError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let value: Value = serde_json::from_slice(bytes).map_err(|error| LoadError::NotJson {
        line: error.line(),
        column: error.column(),
        problem: error.to_string(),
    })?;
    let Value::Object(doc) = value else {
        return Err(LoadError::WrongFormat {
            expected: format,
            found: None,
        });
    };
    match doc.get("format") {
        Some(Value::String(found)) if found == format => Ok(doc),
        found => Err(LoadError::WrongFormat {
            expected: format,
            found: found.map(|value| match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            }),
        }),
    }
}

/// Runs `chain` on `doc` until it reaches `current`, and says how its version
/// compared.
pub fn migrate(
    doc: &mut Map<String, Value>,
    chain: &[Migration],
    current: u32,
) -> Result<VersionStatus, LoadError> {
    let version = match doc.get("version") {
        None => return Err(LoadError::MissingVersion),
        Some(value) => value
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v >= 1)
            .ok_or_else(|| LoadError::InvalidVersion {
                version: value.to_string(),
            })?,
    };
    if version > current {
        return Ok(VersionStatus::Newer { version });
    }
    for from in version..current {
        let step =
            chain
                .iter()
                .find(|step| step.from == from)
                .ok_or_else(|| LoadError::Migration {
                    from,
                    problem: format!("no migration from version {from}"),
                })?;
        (step.apply)(doc).map_err(|problem| LoadError::Migration { from, problem })?;
        doc.insert("version".into(), Value::from(from + 1));
    }
    Ok(if version == current {
        VersionStatus::Current
    } else {
        VersionStatus::Migrated { from: version }
    })
}

/// Migrations for item files. Version 1 is the first, so there are none
/// yet; the step from 1 to 2 goes here with `from: 1`.
pub const ITEM_MIGRATIONS: &[Migration] = &[];

/// Migrations for library manifests. None yet.
pub const MANIFEST_MIGRATIONS: &[Migration] = &[];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(value: Value) -> Map<String, Value> {
        let Value::Object(map) = value else { panic!() };
        map
    }

    // A pretend history: v1 called the field `name`, v2 renamed it to
    // `title`, v3 wrapped `tags` in an object.
    const CHAIN: &[Migration] = &[
        Migration {
            from: 2,
            apply: |doc| {
                let tags = doc.remove("tags").unwrap_or_else(|| json!([]));
                doc.insert("labels".into(), json!({ "tags": tags }));
                Ok(())
            },
        },
        Migration {
            from: 1,
            apply: |doc| {
                let name = doc.remove("name").ok_or("no name")?;
                doc.insert("title".into(), name);
                Ok(())
            },
        },
    ];

    #[test]
    fn runs_each_step_in_order() {
        let mut d = doc(json!({"version": 1, "name": "A", "tags": ["x"], "keep": true}));
        assert_eq!(
            migrate(&mut d, CHAIN, 3).unwrap(),
            VersionStatus::Migrated { from: 1 }
        );
        assert_eq!(
            Value::Object(d),
            json!({"version": 3, "title": "A", "labels": {"tags": ["x"]}, "keep": true})
        );
    }

    #[test]
    fn current_and_newer_files() {
        let mut d = doc(json!({"version": 3}));
        assert_eq!(migrate(&mut d, CHAIN, 3).unwrap(), VersionStatus::Current);
        let mut d = doc(json!({"version": 4}));
        let status = migrate(&mut d, CHAIN, 3).unwrap();
        assert_eq!(status, VersionStatus::Newer { version: 4 });
        assert!(status.is_read_only());
    }

    #[test]
    fn bad_versions_and_failed_steps() {
        assert!(matches!(
            migrate(&mut doc(json!({})), CHAIN, 3),
            Err(LoadError::MissingVersion)
        ));
        for bad in [json!(0), json!("1"), json!(1.5), json!(-1)] {
            let result = migrate(&mut doc(json!({ "version": bad })), CHAIN, 3);
            assert!(
                matches!(result, Err(LoadError::InvalidVersion { .. })),
                "{bad}"
            );
        }
        let result = migrate(&mut doc(json!({"version": 1})), CHAIN, 3);
        assert!(matches!(result, Err(LoadError::Migration { from: 1, .. })));
        let result = migrate(&mut doc(json!({"version": 1, "name": "A"})), &CHAIN[1..], 3);
        assert!(matches!(result, Err(LoadError::Migration { from: 2, .. })));
    }
}
