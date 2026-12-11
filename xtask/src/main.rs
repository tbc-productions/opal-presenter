//! Project automation for Opal Presenter.
//!
//! Run `cargo xtask help` for the list of tasks.

mod changed;
mod dist;
mod test_files;

use std::path::Path;
use std::process::{Command, ExitCode};

const HELP: &str = "\
cargo xtask <task>

Tasks:
  ci          Run the same checks as CI: formatting, lints and tests
  ci --changed
              The same, but lint and test only the packages this branch
              changes since it left origin/master, and the packages that
              depend on them (set OPAL_CI_BASE to compare with another
              branch)
  changed     List the packages `ci --changed` would lint and test
  dist        Build the installers for this platform into dist/ (see
              packaging/README.md)
  notices     Write the third-party licence file [to FILE, default
              target/Third-party licences.txt], as the Linux installer
              carries it (the macOS and Windows installers add the
              libraries they bundle)
  user-guide  Write the user guide as HTML pages [into DIR, default
              target/user-guide], as the app shows it
  help        Show this message
";

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    match task.as_deref() {
        Some("ci") => ci(std::env::args().nth(2).as_deref() == Some("--changed")),
        Some("changed") => list_changed(),
        Some("dist") => match dist::run_dist() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        },
        Some("notices") => notices(std::env::args().nth(2)),
        Some("user-guide") => user_guide(std::env::args().nth(2)),
        Some("help") | None => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("Unknown task `{other}`.\n\n{HELP}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the third-party licence file to `file`, without bundled
/// libraries: the Flatpak's runtime brings GStreamer, and pdfium's licence
/// is installed beside it.
fn notices(file: Option<String>) -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let file = file.map_or_else(
        || root.join("target").join(dist::notices::FILE_NAME),
        std::path::PathBuf::from,
    );
    match dist::notices::write(root, &file, &[]) {
        Ok(count) => {
            println!("Listed {count} crates in {}", file.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the user guide's HTML pages into `dir`, for checking them in a
/// browser or putting them on a website. The app writes the same pages
/// itself when Help › User Guide is chosen.
fn user_guide(dir: Option<String>) -> ExitCode {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let dir = dir.map_or_else(|| root.join("target/user-guide"), std::path::PathBuf::from);
    match opal_guide::write(&dir, None) {
        Ok(contents) => {
            println!("Wrote the user guide. Open {}", contents.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "Couldn't write the user guide to {}: {error}",
                dir.display()
            );
            ExitCode::FAILURE
        }
    }
}

/// Prints the packages `ci --changed` would lint and test, one a line.
fn list_changed() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    match changed::select(root) {
        Ok(changed::Selection::Everything(file)) => {
            println!("Every package ({file} changed)");
        }
        Ok(changed::Selection::Packages(names)) => {
            for name in names {
                println!("{name}");
            }
        }
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// Runs CI's checks. With `changed`, lints and tests only the packages the
/// branch's changes can affect (see the `changed` module).
fn ci(changed: bool) -> ExitCode {
    println!("==> every test file is in a test program");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let unlisted = test_files::unlisted(root);
    if !unlisted.is_empty() {
        for problem in &unlisted {
            eprintln!("{problem}");
        }
        return ExitCode::FAILURE;
    }

    let packages: Vec<String> = if changed {
        match changed::select(root) {
            Ok(changed::Selection::Everything(file)) => {
                println!("{file} changed, so checking every package");
                vec!["--workspace".to_owned()]
            }
            Ok(changed::Selection::Packages(names)) if names.is_empty() => {
                println!("No package is affected: checking formatting only");
                Vec::new()
            }
            Ok(changed::Selection::Packages(names)) => {
                println!(
                    "Checking {} affected packages: {}",
                    names.len(),
                    names.iter().cloned().collect::<Vec<_>>().join(", ")
                );
                names
                    .into_iter()
                    .flat_map(|name| ["-p".to_owned(), name])
                    .collect()
            }
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        vec!["--workspace".to_owned()]
    };

    let mut steps: Vec<Vec<String>> = vec![words(&["fmt", "--all", "--check"])];
    if !packages.is_empty() {
        let mut clippy = words(&["clippy"]);
        clippy.extend(packages.iter().cloned());
        clippy.extend(words(&["--all-targets", "--", "-D", "warnings"]));
        let mut test = words(&["test"]);
        test.extend(packages.iter().cloned());
        steps.push(clippy);
        steps.push(test);
    }
    for args in steps {
        println!("==> cargo {}", args.join(" "));
        let ok = Command::new(env!("CARGO"))
            .args(&args)
            .status()
            .is_ok_and(|status| status.success());
        if !ok {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}
