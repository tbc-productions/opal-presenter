//! The third-party licence file every installer carries.
//!
//! It lists the fonts, icons and Bibles built into Opal, the libraries an
//! installer bundles beside it (such as GStreamer), and every crate compiled
//! into Opal's two programs, with each one's licence text. Crates come from
//! `cargo metadata`, resolved for this computer's platform with the features
//! the installers build with; build-time and test-only crates are left out.
//! A licence text many crates share is written once and referred to by
//! number.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::describe;

/// The file's name inside an installer's licences folder.
pub const FILE_NAME: &str = "Third-party licences.txt";

/// Something an installer bundles that is not a crate, such as GStreamer.
pub struct Bundled {
    pub name: String,
    pub licence: &'static str,
    pub source: &'static str,
    /// Its licence texts.
    pub texts: Vec<PathBuf>,
}

/// The fonts, icons and Bibles built into Opal, on every platform.
const BUILT_IN: &[(&str, &[&str])] = &[
    (
        "Fonts: Inter, Noto Sans, Source Serif 4, Carlito, Caladea and Liberation",
        &[
            "crates/opal-render/fonts/NOTICE",
            "crates/opal-render/fonts/Inter-OFL.txt",
            "crates/opal-render/fonts/NotoSans-OFL.txt",
            "crates/opal-render/fonts/SourceSerif4-OFL.txt",
            "crates/opal-render/fonts/Carlito-OFL.txt",
            "crates/opal-render/fonts/Caladea-OFL.txt",
            "crates/opal-render/fonts/Liberation-OFL.txt",
        ],
    ),
    (
        "Icons: Fluent UI System Icons",
        &[
            "crates/opal-ui-slint/icons/NOTICE",
            "crates/opal-ui-slint/icons/LICENSE-MIT.txt",
        ],
    ),
    ("Bibles", &["crates/opal-bible/bundled/NOTICE"]),
];

/// The programs the installers ship, whose crates are listed.
const PROGRAMS: &[&str] = &["opal-presenter", "opal-mcp-stdio"];

/// The features the installers build with (see `Context::build`).
const FEATURES: &str = "opal-presenter/video";

struct Crate {
    name: String,
    version: String,
    licence: String,
    repository: Option<String>,
    texts: Vec<String>,
}

/// Writes the licence file to `to`, with `bundled` after the built-in
/// fonts, icons and Bibles, and returns how many crates it lists.
pub fn write(root: &Path, to: &Path, bundled: &[Bundled]) -> Result<usize, String> {
    let crates = shipped_crates(root)?;
    let mut texts = Texts::default();
    let mut out = String::from(
        "Opal Presenter includes the work of others\n\
         ==========================================\n\n\
         Opal Presenter is licensed under the Mozilla Public Licence, version\n\
         2.0 (see the licence file beside this one). It includes the fonts,\n\
         icons, Bibles, libraries and Rust crates below, each under its own\n\
         licence. Licence texts are numbered and written out in full at the\n\
         end; a text many crates share is written once.\n\n\
         Where a crate offers a choice of licences, Opal takes one that is\n\
         not GPL: it uses Slint under the Slint Royalty-free Desktop, Mobile\n\
         and Web Applications Licence, version 2.0.\n\n",
    );

    heading(&mut out, "Built into Opal");
    for (name, files) in BUILT_IN {
        let paths: Vec<PathBuf> = files.iter().map(|file| root.join(file)).collect();
        let numbers = texts.add_files(&paths)?;
        let _ = writeln!(out, "{name}\n  Texts: {}\n", list(&numbers));
    }

    if !bundled.is_empty() {
        heading(&mut out, "Libraries bundled with Opal");
        for library in bundled {
            let numbers = texts.add_files(&library.texts)?;
            let _ = writeln!(
                out,
                "{}\n  Licence: {}\n  Source: {}\n  Texts: {}\n",
                library.name,
                library.licence,
                library.source,
                list(&numbers)
            );
        }
    }

    heading(&mut out, "Rust crates");
    let mut without_text = 0;
    for krate in &crates {
        let _ = writeln!(
            out,
            "{} {}\n  Licence: {}",
            krate.name, krate.version, krate.licence
        );
        if let Some(repository) = &krate.repository {
            let _ = writeln!(out, "  Source: {repository}");
        }
        if krate.texts.is_empty() {
            without_text += 1;
            out.push_str("  The crate carries no licence text; its licence is named above.\n\n");
        } else {
            let numbers: Vec<usize> = krate.texts.iter().map(|text| texts.add(text)).collect();
            let _ = writeln!(out, "  Texts: {}\n", list(&numbers));
        }
    }

    heading(&mut out, "Licence texts");
    for (index, text) in texts.all.iter().enumerate() {
        let _ = writeln!(out, "[{}]\n\n{text}\n\n{}\n", index + 1, "-".repeat(72));
    }

    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(|error| describe(folder, &error))?;
    }
    fs::write(to, out).map_err(|error| describe(to, &error))?;
    if without_text > 0 {
        println!("{without_text} crates carry no licence text; the file names their licence.");
    }
    Ok(crates.len())
}

fn heading(out: &mut String, title: &str) {
    let _ = writeln!(out, "{title}\n{}\n", "-".repeat(title.chars().count()));
}

fn list(numbers: &[usize]) -> String {
    let unique: BTreeSet<usize> = numbers.iter().copied().collect();
    unique
        .iter()
        .map(|number| format!("[{number}]"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Licence texts, each kept once, numbered from 1 in the order first seen.
#[derive(Default)]
struct Texts {
    all: Vec<String>,
    numbers: HashMap<String, usize>,
}

impl Texts {
    fn add(&mut self, text: &str) -> usize {
        if let Some(&number) = self.numbers.get(text) {
            return number;
        }
        self.all.push(text.to_owned());
        let number = self.all.len();
        self.numbers.insert(text.to_owned(), number);
        number
    }

    fn add_files(&mut self, files: &[PathBuf]) -> Result<Vec<usize>, String> {
        files
            .iter()
            .map(|file| read_text(file).map(|text| self.add(&text)))
            .collect()
    }
}

/// A licence file's text, with Windows line endings and trailing blank
/// lines removed, so that copies which differ only in those match.
fn read_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| describe(path, &error))?;
    Ok(String::from_utf8_lossy(&bytes)
        .replace("\r\n", "\n")
        .trim_end()
        .to_owned())
}

/// Every crate compiled into the shipped programs, sorted by name and
/// version, without Opal's own.
fn shipped_crates(root: &Path) -> Result<Vec<Crate>, String> {
    let metadata = cargo_metadata(root)?;
    let packages: HashMap<&str, &Value> = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata listed no packages.")?
        .iter()
        .filter_map(|package| Some((package["id"].as_str()?, package)))
        .collect();
    let nodes: HashMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or("cargo metadata resolved no dependencies.")?
        .iter()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();

    // Walk from the programs through normal dependencies only: build
    // scripts and tests don't ship.
    let mut queue: Vec<&str> = packages
        .iter()
        .filter(|(_, package)| {
            package["source"].is_null()
                && package["name"]
                    .as_str()
                    .is_some_and(|name| PROGRAMS.contains(&name))
        })
        .map(|(id, _)| *id)
        .collect();
    let mut seen: BTreeSet<&str> = queue.iter().copied().collect();
    while let Some(id) = queue.pop() {
        let Some(deps) = nodes.get(id).and_then(|node| node["deps"].as_array()) else {
            continue;
        };
        for dep in deps {
            let normal = dep["dep_kinds"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind["kind"].is_null()));
            if let (true, Some(dep_id)) = (normal, dep["pkg"].as_str())
                && seen.insert(dep_id)
            {
                queue.push(dep_id);
            }
        }
    }

    let mut crates = BTreeMap::new();
    for id in seen {
        let Some(package) = packages.get(id) else {
            continue;
        };
        // Opal's own crates come from this repository and have no source.
        if package["source"].is_null() {
            continue;
        }
        let krate = describe_crate(root, package)?;
        crates.insert((krate.name.clone(), krate.version.clone()), krate);
    }
    Ok(crates.into_values().collect())
}

fn cargo_metadata(root: &Path) -> Result<Value, String> {
    let host = host_triple()?;
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--features",
            FEATURES,
        ])
        .args(["--filter-platform", &host])
        .output()
        .map_err(|error| format!("Couldn't run cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Couldn't read cargo metadata's output: {error}"))
}

/// The platform the installers are built for: this computer's.
fn host_triple() -> Result<String, String> {
    let output = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|error| format!("Couldn't run rustc -vV: {error}"))?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::to_owned)
        .ok_or_else(|| "rustc -vV named no host platform.".to_owned())
}

fn describe_crate(root: &Path, package: &Value) -> Result<Crate, String> {
    let name = package["name"].as_str().unwrap_or_default().to_owned();
    let manifest = PathBuf::from(package["manifest_path"].as_str().unwrap_or_default());
    let folder = manifest
        .parent()
        .ok_or_else(|| format!("{name} has no folder."))?;

    let licence = package["license"].as_str().unwrap_or_default();
    let mut files = BTreeSet::new();
    // The licence files at the top of the crate.
    for path in files_in(folder) {
        let file_name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().to_uppercase());
        let is_licence = [
            "LICENSE",
            "LICENCE",
            "COPYING",
            "NOTICE",
            "UNLICENSE",
            "COPYRIGHT",
        ]
        .iter()
        .any(|prefix| file_name.starts_with(prefix));
        if is_licence {
            files.insert(path);
        }
    }
    // A `LICENSES` folder holds one text for each licence offered. Opal
    // never takes a GPL-family licence when another is on offer, so those
    // texts are left out.
    for path in files_in(&folder.join("LICENSES")) {
        let stem = path
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        let gpl = ["GPL", "LGPL", "AGPL"]
            .iter()
            .any(|prefix| stem.starts_with(prefix));
        if !(gpl && licence.contains(" OR ")) {
            files.insert(path);
        }
    }
    // And the one its manifest names, if that is elsewhere.
    if let Some(file) = package["license_file"].as_str() {
        let path = folder.join(file);
        if path.is_file() {
            files.insert(path);
        }
    }
    let mut texts = files
        .iter()
        .map(|file| read_text(file))
        .collect::<Result<Vec<_>, _>>()?;
    // A crate that carries no text gets the standard text of the first
    // licence it offers that has one in `packaging/licences`.
    if texts.is_empty()
        && let Some(standard) = standard_text(root, licence)
    {
        texts.push(read_text(&standard)?);
    }

    Ok(Crate {
        name,
        version: package["version"].as_str().unwrap_or_default().to_owned(),
        licence: if licence.is_empty() {
            "named in its licence text".to_owned()
        } else {
            licence.to_owned()
        },
        repository: package["repository"].as_str().map(str::to_owned),
        texts,
    })
}

/// The files directly in `folder`, if there is one.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect()
        },
    )
}

/// The standard text in `packaging/licences` for the first licence
/// `expression` offers that has one.
fn standard_text(root: &Path, expression: &str) -> Option<PathBuf> {
    expression
        .split(|c: char| c == '/' || c == '(' || c == ')' || c.is_whitespace())
        .filter(|id| !id.is_empty() && *id != "OR" && *id != "AND")
        .map(|id| root.join("packaging/licences").join(format!("{id}.txt")))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_text_is_kept_once() {
        let mut texts = Texts::default();
        assert_eq!(texts.add("MIT"), 1);
        assert_eq!(texts.add("Apache"), 2);
        assert_eq!(texts.add("MIT"), 1);
        assert_eq!(texts.all.len(), 2);
    }

    #[test]
    fn a_crate_without_a_text_gets_the_first_standard_one_offered() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let named = |expression| {
            standard_text(root, expression).and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
        };
        assert_eq!(named("MIT OR Apache-2.0").as_deref(), Some("MIT.txt"));
        assert_eq!(named("Apache-2.0/MIT").as_deref(), Some("Apache-2.0.txt"));
        assert_eq!(
            named("Zlib OR (Apache-2.0 OR MIT)").as_deref(),
            Some("Apache-2.0.txt")
        );
        assert_eq!(named("BSD-2-Clause"), None);
    }
}
