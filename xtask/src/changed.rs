//! Works out which workspace packages a branch's changes can affect, for
//! `cargo xtask ci --changed`.
//!
//! A changed file inside a package selects that package. A changed file
//! outside every package (such as `i18n/en-AU/opal.ftl`) selects the
//! packages whose Rust sources name its path or a folder it is in, below the
//! top level (`i18n/en-AU`, not `i18n`), since they read it with
//! `include_str!` or at test time. A file straight inside a top-level folder,
//! such as `docs/architecture.md`, needs its own path named. Every package that depends on a selected
//! package, directly or not and including through dev-dependencies, is
//! selected too. Changes to the toolchain, the lock file, Cargo's
//! configuration or the workspace manifest select everything.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The branch `--changed` compares with, unless `OPAL_CI_BASE` names another.
const DEFAULT_BASE: &str = "origin/master";

/// Files whose change affects every package.
const EVERYTHING: [&str; 5] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "clippy.toml",
    ".cargo/",
];

/// What to check.
pub enum Selection {
    /// Every package: the change touches the whole build.
    Everything(String),
    /// Only these packages, by name. May be empty.
    Packages(BTreeSet<String>),
}

struct Package {
    name: String,
    /// The package's folder, relative to the workspace root, with `/`.
    dir: String,
    /// The names of the workspace packages it depends on.
    depends_on: BTreeSet<String>,
}

/// Selects the packages the changes since the merge base with the base
/// branch can affect, uncommitted and untracked files included.
pub fn select(root: &Path) -> Result<Selection, String> {
    let base_branch = std::env::var("OPAL_CI_BASE").unwrap_or_else(|_| DEFAULT_BASE.to_owned());
    let base = git(root, &["merge-base", "HEAD", &base_branch]).map_err(|error| {
        format!(
            "Couldn't find where this branch left {base_branch}: {error}\n\
             Fetch it with `git fetch origin master`, or name another base with OPAL_CI_BASE."
        )
    })?;
    let mut files: BTreeSet<String> = BTreeSet::new();
    for listing in [
        git(root, &["diff", "--name-only", base.trim()])?,
        git(root, &["ls-files", "--others", "--exclude-standard"])?,
    ] {
        files.extend(listing.lines().map(str::to_owned));
    }
    println!(
        "{} changed files since {}",
        files.len(),
        &base.trim()[..base.trim().len().min(10)]
    );

    if let Some(file) = files
        .iter()
        .find(|file| EVERYTHING.iter().any(|whole| touches(file, whole)))
    {
        return Ok(Selection::Everything(file.clone()));
    }

    let packages = workspace(root)?;
    let mut selected = BTreeSet::new();
    let mut outside: BTreeSet<String> = BTreeSet::new();
    for file in &files {
        let owner = packages
            .iter()
            .filter(|package| file.starts_with(&format!("{}/", package.dir)))
            .max_by_key(|package| package.dir.len());
        match owner {
            Some(package) => {
                selected.insert(package.name.clone());
            }
            None => outside.extend(names_for(file)),
        }
    }
    if !outside.is_empty() {
        for package in &packages {
            if names_any(&root.join(&package.dir), &outside) {
                selected.insert(package.name.clone());
            }
        }
    }

    // Add everything that depends on what's selected, until nothing changes.
    loop {
        let before = selected.len();
        for package in &packages {
            if package
                .depends_on
                .iter()
                .any(|name| selected.contains(name))
            {
                selected.insert(package.name.clone());
            }
        }
        if selected.len() == before {
            break;
        }
    }
    Ok(Selection::Packages(selected))
}

/// Whether `file` is `whole`, or inside it when `whole` ends with `/`.
fn touches(file: &str, whole: &str) -> bool {
    if whole.ends_with('/') {
        file.starts_with(whole)
    } else {
        file == whole
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| format!("couldn't run git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The workspace's packages and how they depend on each other, read from
/// `cargo tree`: each package at depth 0, with its direct dependencies,
/// dev- and build-dependencies included, at depth 1. Workspace packages are
/// the ones shown with a path.
fn workspace(root: &Path) -> Result<Vec<Package>, String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "tree",
            "--workspace",
            "--edges",
            "normal,build,dev",
            "--depth",
            "1",
            "--no-dedupe",
            "--prefix",
            "depth",
            "--format",
            "{p}",
        ])
        .output()
        .map_err(|error| format!("couldn't run cargo tree: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut packages: Vec<Package> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((depth, name, path)) = parse_tree_line(line) else {
            continue;
        };
        let Some(path) = path else {
            continue;
        };
        if depth == 0 {
            let path = fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
            let Ok(relative) = path.strip_prefix(&root) else {
                continue;
            };
            packages.push(Package {
                name: name.to_owned(),
                dir: relative.to_string_lossy().replace('\\', "/"),
                depends_on: BTreeSet::new(),
            });
        } else if let Some(package) = packages.last_mut() {
            package.depends_on.insert(name.to_owned());
        }
    }
    if packages.is_empty() {
        return Err("cargo tree listed no workspace packages".to_owned());
    }
    Ok(packages)
}

/// Splits a `cargo tree --prefix depth --format {p}` line, such as
/// `1opal-i18n v0.1.0 (/path/crates/opal-i18n) (*)`, into its depth, package
/// name and path (only path dependencies have one).
fn parse_tree_line(line: &str) -> Option<(u32, &str, Option<&str>)> {
    let digits = line.find(|c: char| !c.is_ascii_digit())?;
    let depth = line[..digits].parse().ok()?;
    let rest = &line[digits..];
    let (name, rest) = rest.split_once(' ')?;
    let path = rest
        .split_once(" (")
        .and_then(|(_, after)| after.split_once(')'))
        .map(|(path, _)| path)
        .filter(|path| path.starts_with('/') || path.contains(":\\") || path.starts_with("\\\\"));
    Some((depth, name, path))
}

/// The paths that, named in a package's sources, mean it reads `file`: the
/// file itself and each folder it is in, except the top-level one.
fn names_for(file: &str) -> Vec<String> {
    let mut names = vec![file.to_owned()];
    let mut path = file;
    while let Some((parent, _)) = path.rsplit_once('/') {
        if !parent.contains('/') {
            break;
        }
        names.push(parent.to_owned());
        path = parent;
    }
    names
}

/// Whether any Rust file in the package names one of `paths`, such as
/// `"../../i18n/en-AU"` or `"i18n/en-AU/opal.ftl"`.
fn names_any(package: &Path, paths: &BTreeSet<String>) -> bool {
    let mut files = Vec::new();
    rust_files(package, &mut files);
    files.iter().any(|file| {
        fs::read_to_string(file).is_ok_and(|text| {
            paths.iter().any(|path| {
                text.match_indices(path.as_str()).any(|(at, _)| {
                    let before = text[..at].chars().next_back();
                    let after = text[at + path.len()..].chars().next();
                    matches!(before, Some('"' | '/')) && matches!(after, Some('"' | '/'))
                })
            })
        })
    })
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                rust_files(&path, files);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{names_for, parse_tree_line, touches};

    #[test]
    fn tree_lines() {
        assert_eq!(
            parse_tree_line("0opal-ui v0.1.0-alpha.5 (/w/crates/opal-ui)"),
            Some((0, "opal-ui", Some("/w/crates/opal-ui")))
        );
        assert_eq!(
            parse_tree_line("1opal-i18n v0.1.0 (C:\\w\\crates\\opal-i18n) (*)"),
            Some((1, "opal-i18n", Some("C:\\w\\crates\\opal-i18n")))
        );
        assert_eq!(
            parse_tree_line("1serde v1.0.229 (*)"),
            Some((1, "serde", None))
        );
        assert_eq!(parse_tree_line(""), None);
    }

    #[test]
    fn names_for_outside_files() {
        assert_eq!(
            names_for("i18n/en-AU/opal.ftl"),
            ["i18n/en-AU/opal.ftl", "i18n/en-AU"]
        );
        assert_eq!(names_for("docs/architecture.md"), ["docs/architecture.md"]);
        assert_eq!(
            names_for("docs/user-guide/images/a.png"),
            [
                "docs/user-guide/images/a.png",
                "docs/user-guide/images",
                "docs/user-guide"
            ]
        );
    }

    #[test]
    fn whole_build_files() {
        assert!(touches("Cargo.toml", "Cargo.toml"));
        assert!(!touches("crates/opal-ui/Cargo.toml", "Cargo.toml"));
        assert!(touches(".cargo/config.toml", ".cargo/"));
        assert!(!touches("crates/.cargo-like/x", ".cargo/"));
    }
}
