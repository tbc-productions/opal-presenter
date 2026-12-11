//! Shared helpers for opal-model's integration tests.

#![allow(dead_code)] // Each test file uses some of these.

use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Files in `dir` with the extension `ext`, sorted.
pub fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == ext))
        .collect();
    files.sort();
    files
}

/// The example items in `schemas/examples/`.
pub fn example_items() -> Vec<PathBuf> {
    files(&repo().join("schemas/examples"), "opal")
}

/// The item and manifest schemas, compiled with format assertions on.
pub struct Schemas {
    compiled: boon::Schemas,
    item: boon::SchemaIndex,
    manifest: boon::SchemaIndex,
}

impl Schemas {
    pub fn load() -> Self {
        let mut schemas = boon::Schemas::new();
        let mut compiler = boon::Compiler::new();
        compiler.enable_format_assertions();
        let mut add = |file: &str| {
            let path = repo().join("schemas").join(file);
            let schema: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let id = schema["$id"].as_str().unwrap().to_owned();
            compiler.add_resource(&id, schema).unwrap();
            id
        };
        let item_id = add("opal-item.v1.schema.json");
        let manifest_id = add("opal-library.v1.schema.json");
        let item = compiler.compile(&item_id, &mut schemas).unwrap();
        let manifest = compiler.compile(&manifest_id, &mut schemas).unwrap();
        Self {
            compiled: schemas,
            item,
            manifest,
        }
    }

    /// Checks item JSON text against the item schema.
    pub fn check_item(&self, json: &str) -> Result<(), String> {
        let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.compiled
            .validate(&value, self.item)
            .map_err(|error| format!("{error:#}"))
    }

    /// Checks manifest JSON text against the manifest schema.
    pub fn check_manifest(&self, json: &str) -> Result<(), String> {
        let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.compiled
            .validate(&value, self.manifest)
            .map_err(|error| format!("{error:#}"))
    }
}
