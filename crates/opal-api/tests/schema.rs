//! Snapshot of the whole contract's JSON Schemas.
//!
//! The snapshot is `crates/opal-api/schema/opal-api.json`. When a change to
//! the contract is intended, regenerate it with
//! `OPAL_BLESS=1 cargo test -p opal-api --test integration schema` and review the diff:
//! MCP clients see every change in it.

use std::path::PathBuf;

use serde_json::Value;

fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

#[test]
fn schema_matches_snapshot() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("schema/opal-api.json");
    let current = sorted(opal_api::registry().schema_document());

    if std::env::var_os("OPAL_BLESS").is_some() {
        let text = serde_json::to_string_pretty(&current).unwrap() + "\n";
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }

    let snapshot = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "{} is missing; run `OPAL_BLESS=1 cargo test -p opal-api --test integration schema`",
            path.display()
        )
    });
    let snapshot: Value = serde_json::from_str(&snapshot).unwrap();
    assert!(
        snapshot == current,
        "the command bus schema changed. If that is intended, run \
         `OPAL_BLESS=1 cargo test -p opal-api --test integration schema` and review the diff of {}",
        path.display()
    );
}
