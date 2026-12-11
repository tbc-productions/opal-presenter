//! `validate` and `reindex`: library tasks without the app.

use std::path::Path;

use opal_library::{Library, Options};
use opal_model::Item;
use opal_model::validate::validate_item;

pub const HELP: &str = concat!(
    "  opal-cli validate PATH...                       check a library folder or .opal files\n",
    "  opal-cli reindex FOLDER                         rebuild a library's search index\n",
);

fn options() -> Options {
    Options::new(
        opal_dirs::library_cache_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("opal-library-cache")),
    )
}

/// Checks library folders and item files, printing every problem. Fails if
/// any file cannot be read or has errors.
pub fn validate(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("validate needs a library folder or .opal files".into());
    }
    let mut errors = 0;
    for arg in args {
        let path = Path::new(arg);
        if path.is_dir() {
            errors += validate_library(path)?;
        } else {
            errors += validate_file(path);
        }
    }
    if errors == 0 {
        Ok(())
    } else {
        Err(format!("{errors} problem(s) need fixing"))
    }
}

fn validate_library(root: &Path) -> Result<usize, String> {
    let (library, report) = Library::open(root, &options()).map_err(|e| e.to_string())?;
    let mut errors = 0;
    for (path, problem) in &report.unreadable {
        println!("{path}: {}", problem.message);
        errors += 1;
    }
    for entry in library.entries() {
        let Ok(read) = library.read_item(&entry.summary.id) else {
            continue;
        };
        for issue in &read.issues {
            let level = if issue.is_error() { "error" } else { "warning" };
            println!("{}: {level}: {issue}", entry.path);
            errors += usize::from(issue.is_error());
        }
    }
    for id in library.conflicted_ids() {
        if let Some(conflict) = library.conflict(&id) {
            let files: Vec<&str> = conflict.files.iter().map(|f| f.path.as_str()).collect();
            println!(
                "conflict: {} files have the id {id}: {}",
                files.len(),
                files.join(", ")
            );
        }
    }
    eprintln!(
        "{}: {} items, {} files read, {} unchanged since last time",
        root.display(),
        library.len(),
        report.read,
        report.unchanged
    );
    Ok(errors)
}

fn validate_file(path: &Path) -> usize {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            println!("{}: {error}", path.display());
            return 1;
        }
    };
    match Item::from_slice(&bytes) {
        Ok(loaded) => {
            let issues = validate_item(&loaded.item);
            for issue in &issues {
                let level = if issue.is_error() { "error" } else { "warning" };
                println!("{}: {level}: {issue}", path.display());
            }
            issues.iter().filter(|issue| issue.is_error()).count()
        }
        Err(error) => {
            println!("{}: {error}", path.display());
            1
        }
    }
}

/// Rebuilds a library's search index from its files.
pub fn reindex(args: &[String]) -> Result<(), String> {
    let [folder] = args else {
        return Err("reindex needs one library folder".into());
    };
    let (mut library, _) =
        Library::open(Path::new(folder), &options()).map_err(|e| e.to_string())?;
    let items = library.reindex();
    eprintln!("indexed {items} items");
    Ok(())
}
