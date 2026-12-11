//! Rewrites Opal item and manifest files in canonical form, in place.
//!
//! `cargo run -p opal-model --example canonicalise -- <file>...`

use opal_model::{Item, LibraryManifest};

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("readable file");
        let out = if path.ends_with(".opal-library") {
            LibraryManifest::from_slice(&bytes).map(|m| m.manifest.to_canonical_bytes())
        } else {
            Item::from_slice(&bytes).map(|i| i.item.to_canonical_bytes())
        };
        match out {
            Ok(out) => std::fs::write(&path, out).expect("writable file"),
            Err(error) => eprintln!("{path}: {error}"),
        }
    }
}
