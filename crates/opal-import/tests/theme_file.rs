//! OpenLP theme files (`.otz`): a zip of one theme's folder becomes a
//! theme, with its background picture.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use opal_import::{Format, Importer, TextFormat};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openlp/themes")
}

/// A zip holding `files` (name and contents).
fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_theme_file_becomes_a_theme() {
    let xml = std::fs::read(fixtures().join("Test Picture/Test Picture.xml")).unwrap();
    let bytes = zipped(&[
        ("Test Picture/Test Picture.xml", &xml),
        ("Test Picture/picture.jpg", b"not really a picture"),
        // A name that would leave the folder is skipped.
        ("../escape.txt", b"no"),
    ]);
    let head = &bytes[..bytes.len().min(512)];
    assert_eq!(
        opal_import::detect_text("otz", head),
        Some(TextFormat::OpenLpTheme)
    );
    assert_eq!(
        Format::from_name("openlp-theme"),
        Some(Format::File(TextFormat::OpenLpTheme))
    );
    let mut importer = Importer::default();
    let out = importer.import_bytes(TextFormat::OpenLpTheme, &bytes, "Test Picture.otz");
    assert_eq!(out.items.len(), 1, "{:?}", out.skipped);
    let theme = &out.items[0].item;
    assert_eq!(theme.kind(), opal_model::Kind::Theme);
    assert_eq!(theme.title, "Test Picture");
    // The background picture came with it.
    assert_eq!(out.assets.len(), 1);
}

#[test]
fn a_broken_theme_file_is_skipped() {
    let mut importer = Importer::default();
    let out = importer.import_bytes(TextFormat::OpenLpTheme, b"PK\x03\x04 not a zip", "x.otz");
    assert_eq!(out.items.len(), 0);
    assert_eq!(out.skipped.len(), 1);
    assert_eq!(out.skipped[0].source, "x.otz");
    // A zip with no theme in it says so.
    let empty = zipped(&[("readme.txt", b"hello")]);
    let out = importer.import_bytes(TextFormat::OpenLpTheme, &empty, "y.otz");
    assert_eq!(out.items.len(), 0);
    assert_eq!(out.skipped.len(), 1, "{:?}", out.skipped);
}

/// A JSON theme whose `background_filename` is `filename`, in the folder
/// `Pic` with its picture beside it.
fn json_theme_with(filename: &str) -> opal_import::ImportOutput {
    let json = format!(
        r##"{{"theme_name": "Pic", "background_type": "image", "background_color": "#ffffff",
        "background_filename": {filename}}}"##
    );
    let bytes = zipped(&[
        ("Pic/Pic.json", json.as_bytes()),
        ("Pic/Background.png", b"not really a picture"),
    ]);
    Importer::default().import_bytes(TextFormat::OpenLpTheme, &bytes, "Pic.otz")
}

#[test]
fn a_background_stored_as_a_list_of_parts_is_found() {
    // OpenLP 3 writes the path relative to the themes folder.
    let out = json_theme_with(
        r#"{"parts": ["Pic", "Background.png"], "json_meta": {"class": "Path", "version": 1}}"#,
    );
    assert_eq!(out.items.len(), 1, "{:?}", out.skipped);
    assert_eq!(out.assets.len(), 1);
}

#[test]
fn a_background_stored_as_a_path_object_is_found() {
    let out = json_theme_with(r#"{"__Path__": ["Pic", "Background.png"]}"#);
    assert_eq!(out.assets.len(), 1);
}

#[test]
fn a_background_stored_as_a_plain_name_is_found() {
    let out = json_theme_with(r#""Background.png""#);
    assert_eq!(out.assets.len(), 1);
}
