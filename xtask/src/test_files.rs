//! Checks that every integration test file is built.
//!
//! A crate with `autotests = false` builds only the test programs its
//! manifest names, and each of those takes in the files under `tests/` as
//! modules. A file left out of every `mod` list compiles nowhere, so its
//! tests never run and nothing says so. This finds those files.

use std::fs;
use std::path::{Path, PathBuf};

/// The test files under `crates/` and `apps/` that no test program takes
/// in, each with what to do about it.
pub fn unlisted(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for group in ["crates", "apps"] {
        let Ok(entries) = fs::read_dir(root.join(group)) else {
            continue;
        };
        for entry in entries.flatten() {
            let package = entry.path();
            let Ok(manifest) = fs::read_to_string(package.join("Cargo.toml")) else {
                continue;
            };
            if !manifest
                .lines()
                .any(|line| line.trim() == "autotests = false")
            {
                continue;
            }
            let roots = test_roots(&manifest);
            let mut files = Vec::new();
            rust_files(&package.join("tests"), &mut files);
            for file in files {
                let relative = relative_path(&package, &file);
                if roots.contains(&relative) || is_listed(&file) {
                    continue;
                }
                let module = module_name(&file);
                problems.push(format!(
                    "{}/{relative} is in no test program: add `mod {module};` to the \
                     test program beside it, or name it in a [[test]] section of {}/Cargo.toml.",
                    relative_path(root, &package),
                    relative_path(root, &package),
                ));
            }
        }
    }
    problems.sort();
    problems
}

/// The `path` of each `[[test]]` section, as written.
fn test_roots(manifest: &str) -> Vec<String> {
    let mut roots = Vec::new();
    let mut in_test = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_test = line == "[[test]]";
        } else if in_test
            && let Some(value) = line.strip_prefix("path")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            roots.push(value.trim().trim_matches('"').to_owned());
        }
    }
    roots
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// The module a file is, as a `mod` item names it: `support` for
/// `support/mod.rs`, `loops` for `loops.rs`.
fn module_name(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default();
    let name = if stem == "mod" {
        file.parent().and_then(Path::file_name).unwrap_or_default()
    } else {
        stem
    };
    name.to_string_lossy().into_owned()
}

/// Whether a file beside it (or, for `mod.rs`, beside its folder) has
/// `mod <name>;` for it.
fn is_listed(file: &Path) -> bool {
    let name = module_name(file);
    let Some(mut dir) = file.parent() else {
        return false;
    };
    if file.file_stem().is_some_and(|stem| stem == "mod") {
        match dir.parent() {
            Some(parent) => dir = parent,
            None => return false,
        }
    }
    let declaration = format!("mod {name};");
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().map(|entry| entry.path()).any(|other| {
        other != file
            && other.extension().is_some_and(|ext| ext == "rs")
            && fs::read_to_string(&other).is_ok_and(|text| {
                text.lines().any(|line| {
                    let line = line.trim();
                    let line = line
                        .strip_prefix("pub(crate) ")
                        .or_else(|| line.strip_prefix("pub "))
                        .unwrap_or(line);
                    line == declaration
                })
            })
    })
}

/// `path` relative to `base`, with `/` between its parts on every platform.
fn relative_path(base: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(base).unwrap_or(path);
    relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
