//! Each fixture's import is compared with checked-in canonical `.opal`
//! files and a report of its warnings, skipped items and assets, in
//! `tests/expected/<format>/<fixture>/`.
//!
//! Run with `OPAL_BLESS=1` to write the expected files after a deliberate
//! change, then review the diff.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use opal_import::{Format, Ids, ImportOutput, Importer};
use opal_model::Item;
use opal_model::validate::validate_item;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixtures() -> PathBuf {
    crate_dir().join("tests/fixtures")
}

fn bless() -> bool {
    std::env::var_os("OPAL_BLESS").is_some()
}

/// Paths in reports, the same on every computer and platform.
fn normalise(text: &str, roots: &[(&Path, &str)]) -> String {
    let mut text = text.replace('\\', "/");
    for (root, name) in roots {
        text = text.replace(&root.display().to_string().replace('\\', "/"), name);
    }
    text
}

/// Fluent arguments as `{name=value, …}`, with paths normalised.
fn args(args: &[(&str, String)], roots: &[(&Path, &str)]) -> String {
    let list: Vec<String> = args
        .iter()
        .map(|(name, value)| format!("{name}={}", normalise(value, roots)))
        .collect();
    format!("{{{}}}", list.join(", "))
}

/// The files and report an import produces.
fn render(format: Format, out: &ImportOutput, roots: &[(&Path, &str)]) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut report = format!("format: {}\n", format.name());
    let mut taken = BTreeSet::new();
    for (index, imported) in out.items.iter().enumerate() {
        let slug = opal_model::slug::unique_slug(&imported.item.title, |s| taken.contains(s));
        taken.insert(slug.clone());
        let name = format!("{:02}-{slug}.opal", index + 1);
        writeln!(
            report,
            "item: {name} from {}",
            normalise(&imported.source, roots)
        )
        .unwrap();
        files.push((name, imported.item.to_canonical_bytes()));
    }
    for asset in &out.assets {
        writeln!(
            report,
            "asset: {}.{} ({})",
            asset.hash, asset.extension, asset.name
        )
        .unwrap();
    }
    for bible in &out.bibles {
        writeln!(
            report,
            "bible: {} ({}, {}) from {}",
            bible.id,
            bible.bible.info.name,
            bible.bible.info.abbreviation,
            normalise(&bible.source, roots)
        )
        .unwrap();
    }
    for warning in &out.warnings {
        writeln!(
            report,
            "warning: {} {} | {}",
            warning.message.fluent_id(),
            args(&warning.message.fluent_args(), roots),
            normalise(&warning.to_string(), roots)
        )
        .unwrap();
    }
    for skipped in &out.skipped {
        writeln!(
            report,
            "skipped: {} {} | {}",
            skipped.reason.fluent_id(),
            args(&skipped.reason.fluent_args(), roots),
            normalise(&skipped.to_string(), roots)
        )
        .unwrap();
    }
    files.push((
        "report.txt".to_owned(),
        normalise(&report, roots).into_bytes(),
    ));
    files
}

fn check_items(out: &ImportOutput) {
    for imported in &out.items {
        let item: &Item = &imported.item;
        let errors: Vec<_> = validate_item(item)
            .into_iter()
            .filter(opal_model::Issue::is_error)
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", item.title);
        let bytes = item.to_canonical_bytes();
        let loaded = Item::from_slice(&bytes).unwrap();
        assert_eq!(&loaded.item, item, "{} does not round-trip", item.title);
    }
}

fn compare(expected_dir: &Path, files: &[(String, Vec<u8>)]) {
    if bless() {
        let _ = std::fs::remove_dir_all(expected_dir);
        std::fs::create_dir_all(expected_dir).unwrap();
        for (name, bytes) in files {
            std::fs::write(expected_dir.join(name), bytes).unwrap();
        }
        return;
    }
    let mut on_disk: Vec<String> = std::fs::read_dir(expected_dir)
        .unwrap_or_else(|e| panic!("{}: {e} (run with OPAL_BLESS=1)", expected_dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut produced: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
    produced.sort();
    assert_eq!(on_disk, produced, "files in {}", expected_dir.display());
    for (name, bytes) in files {
        let expected = std::fs::read(expected_dir.join(name)).unwrap();
        assert_eq!(
            String::from_utf8_lossy(bytes),
            String::from_utf8_lossy(&expected),
            "{} differs from {} (run with OPAL_BLESS=1 to update)",
            name,
            expected_dir.display()
        );
    }
}

fn import(path: &Path) -> (Format, ImportOutput) {
    let format = Format::detect(path).unwrap_or_else(|| panic!("{} not detected", path.display()));
    let out = Importer::new(Ids::sequential()).import_path(path).unwrap();
    let again = Importer::new(Ids::sequential()).import_path(path).unwrap();
    assert_eq!(out, again, "{} imports differently twice", path.display());
    (format, out)
}

fn file_fixtures(folder: &str) {
    let dir = fixtures().join(folder);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert_ne!(paths, [] as [std::path::PathBuf; 0]);
    for path in paths {
        let (format, out) = import(&path);
        check_items(&out);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let files = render(format, &out, &[(&dir, "<fixtures>")]);
        compare(
            &crate_dir().join("tests/expected").join(folder).join(name),
            &files,
        );
    }
}

#[test]
fn openlyrics() {
    file_fixtures("openlyrics");
}

#[test]
fn chordpro() {
    file_fixtures("chordpro");
}

#[test]
fn songselect() {
    file_fixtures("songselect");
}

#[test]
fn songshowplus() {
    file_fixtures("songshowplus");
}

#[test]
fn easyworship() {
    file_fixtures("easyworship");
}

/// A temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("opal-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn database(path: &Path, sql: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(&std::fs::read_to_string(sql).unwrap())
        .unwrap();
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A service file: `service.osj` and the files it holds, zipped.
fn service_file(path: &Path, osj: &[u8], files: &[(&str, &[u8])]) {
    use std::io::Write as _;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("service_data.osj", options).unwrap();
    zip.write_all(osj).unwrap();
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

/// A plugin database listing `rows` of (name, stored path, folder).
fn plugin_database(path: &Path, fixtures: &Path, rows: &[(&str, &str, Option<i64>)]) {
    database(path, &fixtures.join("files.sql"));
    let conn = rusqlite::Connection::open(path).unwrap();
    for (n, (name, stored, folder)) in rows.iter().enumerate() {
        conn.execute(
            "INSERT INTO item VALUES (?1, ?2, '', ?3, ?4)",
            rusqlite::params![name, stored, folder, i64::try_from(n).unwrap() + 1],
        )
        .unwrap();
    }
}

/// The parts of a data folder both database formats share.
fn data_folder(data: &Path, fixtures: &Path) {
    database(
        &data.join("songs/songs.sqlite"),
        &fixtures.join("songs.sql"),
    );
    database(
        &data.join("custom/custom.sqlite"),
        &fixtures.join("custom.sql"),
    );
    write(&data.join("songs/audio/1/holy.mp3"), b"not really an mp3");
    // Themes: OpenLP 3 JSON, and OpenLP 2 XML with its picture beside it.
    for name in [
        "Test Gradient/Test Gradient.json",
        "Test Picture/Test Picture.xml",
    ] {
        let theme = std::fs::read(fixtures.join("themes").join(name)).unwrap();
        write(&data.join("themes").join(name), &theme);
    }
    write(
        &data.join("themes/Test Picture/picture.jpg"),
        b"not really a picture",
    );
    write(&data.join("themes/thumbnails/x.png"), b"");
    write(&data.join("themes/Not A Theme/notes.txt"), b"");
    database(
        &data.join("bibles/Test King James (TKJ).sqlite"),
        &fixtures.join("bible.sql"),
    );
    write(&data.join("bibles/alternative_book_names.sqlite"), b"");
    write(&data.join("bibles/Broken.sqlite"), b"not a database");
    // Listed files: moved with the data folder, stored as OpenLP's JSON
    // path, missing, a disc and a file of no known type.
    write(&data.join("images/sunrise.jpg"), b"a sunrise");
    write(&data.join("images/banner.png"), b"a banner");
    write(&data.join("media/intro_loop.mp4"), b"an intro");
    write(&data.join("media/notes.txt"), b"notes");
    write(&data.join("presentations/library/sermon.pdf"), b"a sermon");
    let banner = format!(
        "{{\"__Path__\": [{}]}}",
        data.join("images/banner.png")
            .iter()
            .map(|part| format!("\"{}\"", part.to_string_lossy().replace('\\', "/")))
            .collect::<Vec<_>>()
            .join(", ")
    );
    plugin_database(
        &data.join("images/images.sqlite"),
        fixtures,
        &[
            ("sunrise.jpg", "/old/computer/Data/images/sunrise.jpg", None),
            ("banner.png", &banner, Some(2)),
            ("gone.jpg", "/nowhere/gone.jpg", None),
        ],
    );
    plugin_database(
        &data.join("media/media.sqlite"),
        fixtures,
        &[
            (
                "intro_loop.mp4",
                "/old/computer/Data/media/intro_loop.mp4",
                None,
            ),
            (
                "First DVD Clip",
                "optical:1:5:3:0:1000:First DVD Clip:/dev/sr0",
                None,
            ),
            ("notes.txt", "/old/computer/Data/media/notes.txt", None),
        ],
    );
    plugin_database(
        &data.join("presentations/presentations.sqlite"),
        fixtures,
        &[(
            "sermon.pdf",
            "/old/computer/Data/presentations/library/sermon.pdf",
            Some(1),
        )],
    );
    // A service: its pictures and video inside it by hash, the
    // presentation where it was on disk.
    service_file(
        &data.join("servicemanager/Morning 2026-11-29 09-30.osz"),
        &std::fs::read(fixtures.join("service.osj")).unwrap(),
        &[
            ("aaa.jpg", b"a sunrise"),
            ("ccc.png", b"a different banner"),
            ("ddd.mp4", b"an intro"),
        ],
    );
    write(
        &data.join("servicemanager/Broken.osz"),
        b"PK\x03\x04 not a zip",
    );
    std::fs::create_dir_all(data.join("alerts")).unwrap();
    let alerts = rusqlite::Connection::open(data.join("alerts/alerts.sqlite")).unwrap();
    alerts
        .execute_batch("CREATE TABLE alerts (id INTEGER PRIMARY KEY, text TEXT); INSERT INTO alerts VALUES (1, 'x'), (2, 'y');")
        .unwrap();
}

#[test]
fn openlp() {
    let temp = TempDir::new("openlp");
    // The parent folder is given, as people often pick it.
    let data = temp.0.join("Data");
    let fixtures = fixtures().join("openlp");
    data_folder(&data, &fixtures);
    let (format, out) = import(&temp.0);
    assert_eq!(format, Format::OpenLp);
    check_items(&out);
    let files = render(format, &out, &[(&temp.0, "<temp>")]);
    compare(&crate_dir().join("tests/expected/openlp"), &files);
}

#[test]
fn a_service_file_on_its_own_uses_the_library() {
    let temp = TempDir::new("openlp-service");
    let fixtures = fixtures().join("openlp");
    let path = temp.0.join("Evening.osz");
    service_file(
        &path,
        &std::fs::read(fixtures.join("service.osj")).unwrap(),
        &[("aaa.jpg", b"a sunrise")],
    );
    assert_eq!(
        Format::detect(&path),
        Some(Format::File(opal_import::TextFormat::OpenLpService))
    );
    assert!(opal_import::uses_library(&path));
    // The library has the first song, the custom slides and a Bible.
    let song = opal_model::ItemId::generate();
    let welcome = opal_model::ItemId::generate();
    let known = |id, kind, title: &str, authors: &[&str]| opal_import::KnownItem {
        id,
        kind,
        title: title.to_owned(),
        authors: authors.iter().map(|a| (*a).to_owned()).collect(),
        ccli: None,
        assets: Vec::new(),
    };
    let library = opal_import::LibraryContext {
        items: vec![
            known(
                song,
                opal_model::Kind::Song,
                "Holy Holy Holy",
                &["Reginald Heber"],
            ),
            known(welcome, opal_model::Kind::Slides, "Welcome", &[]),
        ],
        bibles: vec![opal_import::KnownBible {
            id: "tkj".into(),
            name: "Test King James".into(),
            abbreviation: "TKJ".into(),
        }],
    };
    let out = Importer::new(Ids::sequential())
        .with_library(library)
        .import_path(&path)
        .unwrap();
    check_items(&out);
    let service = out
        .items
        .iter()
        .find(|i| i.item.kind() == opal_model::Kind::Service)
        .expect("a service");
    let json: serde_json::Value =
        serde_json::from_slice(&service.item.to_canonical_bytes()).unwrap();
    let entries = json["content"]["entries"].as_array().unwrap();
    assert_eq!(entries[0]["item"], song.to_string());
    assert_eq!(entries[3]["item"], welcome.to_string());
    assert_eq!(entries[5]["passage"]["bible"], "tkj");
    assert_eq!(json["title"], "Evening");
    // Without the data folder, the presentation can't be found.
    assert!(
        out.skipped
            .iter()
            .any(|s| s.item.as_deref() == Some("sermon.pdf"))
    );
}

#[test]
fn a_folder_of_files_imports_each() {
    let out = Importer::new(Ids::sequential())
        .import_path(&fixtures().join("chordpro"))
        .unwrap();
    assert!(out.items.len() >= 3);
}

#[test]
fn missing_and_unknown_sources_are_errors() {
    let mut importer = Importer::new(Ids::sequential());
    assert!(
        importer
            .import_path(Path::new("/no/such/file.cho"))
            .is_err()
    );
    assert!(
        importer
            .import_path(&fixtures().join("openlp/songs.sql"))
            .is_err()
    );
}

#[test]
fn openlp_media_keep_their_real_names() {
    // OpenLP 3 copies media into `library/` under a hash and keeps the
    // name it was added with in `item.name`.
    let temp = TempDir::new("openlp-media-names");
    let data = temp.0.join("Data");
    let fixtures = fixtures().join("openlp");
    data_folder(&data, &fixtures);
    let hashed = "ddb7754cf49531232243036bf485dd2861ad8d1df91df2f9990152e25c8bd1ba";
    write(
        &data.join(format!("media/library/{hashed}.mp4")),
        b"alpha stories",
    );
    write(&data.join("images/library/0a1b2c.png"), b"a notice");
    let media = rusqlite::Connection::open(data.join("media/media.sqlite")).unwrap();
    media
        .execute(
            "INSERT INTO item VALUES (?1, ?2, '', NULL, 100)",
            rusqlite::params![
                "Alpha Stories.mp4",
                format!("/Users/someone/openlp/Data/media/library/{hashed}.mp4")
            ],
        )
        .unwrap();
    let images = rusqlite::Connection::open(data.join("images/images.sqlite")).unwrap();
    // Images added from elsewhere keep their whole path as the name.
    images
        .execute(
            "INSERT INTO item VALUES (?1, ?2, '', NULL, 100)",
            rusqlite::params![
                "/Users/someone/Notices/Men's Convention.png",
                "/Users/someone/openlp/Data/images/library/0a1b2c.png"
            ],
        )
        .unwrap();
    let (_, out) = import(&temp.0);
    let titles: Vec<&str> = out.items.iter().map(|i| i.item.title.as_str()).collect();
    assert!(titles.contains(&"Alpha Stories"), "{titles:?}");
    assert!(titles.contains(&"Men's Convention"), "{titles:?}");
    assert!(!titles.iter().any(|t| t.contains(hashed)), "{titles:?}");
}
