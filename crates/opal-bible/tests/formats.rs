//! CSV, OpenSong, SWORD and `WordProject` Bibles, from small hand-made files
//! (in `tests/data`) and modules and zips built here. The words are the
//! public-domain King James Version.

use std::fmt::Write as _;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use opal_bible::Bible;
use opal_bible::import::{Format, ImportError, detect, import_files, unrecognised_books};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn verse(bible: &Bible, book: &str, chapter: u16, verse: u16) -> String {
    bible
        .book(book)
        .and_then(|b| b.chapters.iter().find(|c| c.number == chapter))
        .and_then(|c| c.verses.iter().find(|v| v.number == verse))
        .map_or_default(|v| v.text.clone())
}

fn count(bible: &Bible) -> usize {
    bible
        .books
        .iter()
        .flat_map(|b| &b.chapters)
        .map(|c| c.verses.len())
        .sum()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("opal-bible-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn reads_csv_books_and_verses_in_either_order() {
    let books = data("sample-books.csv");
    let verses = data("sample-verses.csv");
    for paths in [[&books, &verses], [&verses, &books]] {
        let refs: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
        let bible = import_files(&refs).unwrap().bible;
        assert_eq!(count(&bible), 5);
        let ids: Vec<&str> = bible.books.iter().map(|b| b.id.as_str()).collect();
        // Johannes is named by its number (43), Tobit is outside the 66.
        assert_eq!(ids[..2], ["Gen", "John"]);
        assert_eq!(bible.books[1].name, "Johannes");
        assert_eq!(
            verse(&bible, "Gen", 1, 1),
            "In the beginning God created the heaven and the earth."
        );
        // A quoted field may run over two lines.
        assert_eq!(
            verse(&bible, "Gen", 1, 2),
            "And the earth was without form, and void; and darkness was upon the face of the deep. And the Spirit of God moved upon the face of the waters."
        );
        assert!(verse(&bible, "John", 3, 17).starts_with("For God sent not his Son"));
        assert_eq!(unrecognised_books(&bible), ["Tobit"]);
        // The files give no name: the first file's name is offered.
        assert_eq!(
            bible.info.name,
            paths[0].file_stem().unwrap().to_string_lossy()
        );
    }
}

#[test]
fn csv_verses_can_name_their_books_and_need_no_books_file() {
    let text = "Genesis,1,1,\"In the beginning.\"\nJn,3,16,\"For God so loved the world.\"\n";
    let bible = opal_bible::import::import(&[text]).unwrap();
    assert_eq!(verse(&bible, "Gen", 1, 1), "In the beginning.");
    assert_eq!(verse(&bible, "John", 3, 16), "For God so loved the world.");
    assert_eq!(detect(text), Some(Format::Csv));
    // Bad rows are reported.
    let bad = "Genesis,1,1,\"a\"\nthis is not a verse\n";
    assert!(matches!(
        opal_bible::import::import(&[bad]),
        Err(ImportError::Unreadable(_))
    ));
    // A books file alone has no verses to import.
    assert!(opal_bible::import::import(&["1,1,Genesis,Gen\n"]).is_err());
}

#[test]
fn reads_opensong() {
    let read = import_files(&[data("sample-opensong.xml").as_path()]).unwrap();
    let bible = read.bible;
    assert_eq!(bible.info.name, "Sample OpenSong Bible");
    assert_eq!(count(&bible), 6);
    assert_eq!(
        verse(&bible, "Gen", 1, 2),
        "And the earth was without form, and void; and darkness was upon the face of the deep."
    );
    // A verse with no number follows the one before.
    assert_eq!(
        verse(&bible, "Gen", 1, 3),
        "And God said, Let there be light: and there was light."
    );
    // `Psalm 23` is chapter 23, and `2-3` starts verse 2.
    assert_eq!(
        verse(&bible, "Ps", 23, 1),
        "The LORD is my shepherd; I shall not want."
    );
    assert!(verse(&bible, "Ps", 23, 2).starts_with("He maketh me"));
    // Johannes cannot be told by name in a file of three books: it is
    // kept, and reported.
    assert_eq!(unrecognised_books(&bible), ["Johannes"]);
    assert_eq!(bible.books.last().unwrap().chapters[0].verses[0].number, 16);
    let text = std::fs::read_to_string(data("sample-opensong.xml")).unwrap();
    assert_eq!(detect(&text), Some(Format::OpenSong));
}

#[test]
fn opensong_whole_bibles_are_placed_by_their_order() {
    let mut text = String::from("<bible>");
    for n in 1..=66 {
        write!(
            text,
            "<b n=\"Libro {n}\"><c n=\"1\"><v n=\"1\">Verso {n}.</v></c></b>"
        )
        .unwrap();
    }
    text.push_str("</bible>");
    let bible = opal_bible::import::import(&[&text]).unwrap();
    assert_eq!(bible.books.len(), 66);
    assert_eq!(verse(&bible, "Gen", 1, 1), "Verso 1.");
    assert_eq!(verse(&bible, "Rev", 1, 1), "Verso 66.");
    assert_eq!(bible.book("John").unwrap().name, "Libro 43");
    assert_eq!(unrecognised_books(&bible), Vec::<String>::new());
}

// WordProject.

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const WP_INDEX: &str = r#"<html><head><title>The Holy Bible - KJV</title></head><body>
<div class="textOptions"><div class="textHeader"><h2>English Bible </h2><span class="faded">King James Version</span></div>
<ul><li>[1] <a href="01/1.htm">Genesis <i class="icon"></i></a></li>
<li><a href="43/1.htm">[43] John <i class="icon"></i></a></li>
<li><a href="67/1.htm" title="[67] Tobit">Tobit</a></li></ul></div></body></html>"#;

fn wp_chapter(book: &str, verses: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (n, text) in verses {
        writeln!(
            body,
            "<span class=\"verse\" id=\"{n}\">{n}</span> {text} <br />"
        )
        .unwrap();
    }
    format!(
        "<html><body><div class=\"textHeader\"><h2>{book}</h2><p>Chapter: <span class=\"c1\">1</span><a href=\"2.htm#0\">2</a></p></div>\n<div class=\"textBody\" id=\"textBody\"><h3>Chapter 1</h3>\n<p>{body}</p></div><div>Footer 99 notes</div></body></html>"
    )
}

#[test]
fn reads_wordproject_zips() {
    let dir = scratch("wordproject");
    let path = dir.join("kjv.zip");
    let chapter_one = wp_chapter(
        "Genesis",
        &[
            (
                "1",
                "In the beginning God created the heaven and the earth.",
            ),
            ("02.", "And the earth was without form, &amp; void."),
        ],
    );
    let chapter_two = wp_chapter(
        "Genesis",
        &[("1", "Thus the heavens and the earth were finished.")],
    );
    let john = wp_chapter("John", &[("16", "For God so loved the world.")]);
    let tobit = wp_chapter("Tobit", &[("1", "The book of the words of Tobit.")]);
    std::fs::write(
        &path,
        zip_of(&[
            ("kjv/index.htm", WP_INDEX),
            ("kjv/01/1.htm", &chapter_one),
            ("kjv/01/2.htm", &chapter_two),
            ("kjv/43/3.htm", &john),
            (
                "kjv/43/1.htm",
                &wp_chapter("John", &[("1", "In the beginning was the Word.")]),
            ),
            ("kjv/67/1.htm", &tobit),
            ("kjv/_assets/css/css.css", "body {}"),
        ]),
    )
    .unwrap();
    let bible = import_files(&[path.as_path()]).unwrap().bible;
    assert_eq!(bible.info.name, "King James Version");
    assert_eq!(bible.info.abbreviation, "KJV");
    assert_eq!(count(&bible), 5);
    assert_eq!(
        verse(&bible, "Gen", 1, 2),
        "And the earth was without form, & void."
    );
    assert_eq!(
        verse(&bible, "Gen", 2, 1),
        "Thus the heavens and the earth were finished."
    );
    assert_eq!(
        verse(&bible, "John", 1, 1),
        "In the beginning was the Word."
    );
    assert_eq!(bible.book("Gen").unwrap().name, "Genesis");
    // Chapters run on from 1 until a page is missing, so John 3 (after a
    // gap at chapter 2) is not reached; the footer is not a verse.
    assert_eq!(verse(&bible, "John", 3, 16), "");
    assert_eq!(unrecognised_books(&bible), ["Tobit"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_zip_that_is_not_wordproject_is_not_taken_for_one() {
    let dir = scratch("plainzip");
    let path = dir.join("bible.zip");
    std::fs::write(
        &path,
        zip_of(&[(
            "rut.usfm",
            "\\id RUT\n\\c 1\n\\p\n\\v 1 In the days when the judges ruled.\n",
        )]),
    )
    .unwrap();
    let bible = import_files(&[path.as_path()]).unwrap().bible;
    assert_eq!(
        verse(&bible, "Ruth", 1, 1),
        "In the days when the judges ruled."
    );
    std::fs::remove_dir_all(dir).unwrap();
}

// SWORD: modules built here in the layout the format describes, with the
// KJV's verse counts taken from the Bible that ships with Opal.

#[derive(Clone, Copy)]
enum Store {
    Zip,
    Raw,
}

fn kjv() -> Bible {
    let (_, bytes) = opal_bible::bundled::BUNDLED
        .iter()
        .find(|(name, _)| name.contains("kjv"))
        .expect("the KJV ships with Opal");
    Bible::read(Cursor::new(bytes)).unwrap()
}

/// The files of a module holding Genesis and John, as (path, bytes).
fn module_files(store: Store, conf_extra: &str) -> Vec<(String, Vec<u8>)> {
    let kjv = kjv();
    let (driver, path) = match store {
        Store::Zip => ("zText", "ztext"),
        Store::Raw => ("RawText", "rawtext"),
    };
    let mut files = vec![(
        "mods.d/kjvt.conf".to_owned(),
        format!(
            "[KJVT]\nDescription=Test King James Version\nModDrv={driver}\nDataPath=./modules/texts/{path}/kjvt/\nLang=en\nDistributionLicense=Public Domain\n{conf_extra}"
        )
        .into_bytes(),
    )];
    for (testament, books) in [("ot", &kjv.books[..39]), ("nt", &kjv.books[39..])] {
        let mut entries: Vec<String> = vec!["Module heading".into(), "Testament heading".into()];
        for book in books {
            entries.push(format!("<title>{} heading</title>", book.name));
            for chapter in &book.chapters {
                entries.push("<title>Chapter heading</title>".into());
                let last = chapter.verses.last().unwrap().number;
                for number in 1..=last {
                    let text = chapter.verses.iter().find(|v| v.number == number);
                    let keep = matches!(book.id.as_str(), "Gen" | "John");
                    entries.push(match text {
                        // Markup as OSIS modules carry it.
                        Some(v) if keep => format!(
                            "<w lemma=\"x\">{}</w><note type=\"x\">a note</note>",
                            v.text.replace('&', "&amp;")
                        ),
                        _ => String::new(),
                    });
                }
            }
        }
        // The headings are not verses: blank them in the files, but keep
        // one in the first book so they are known to be skipped.
        let base = format!("modules/texts/{path}/kjvt/{testament}");
        let all: Vec<u8> = entries.iter().flat_map(|e| e.bytes()).collect();
        match store {
            Store::Raw => {
                let mut index = Vec::new();
                let mut start = 0_u32;
                for e in &entries {
                    index.extend(start.to_le_bytes());
                    index.extend(u16::try_from(e.len()).unwrap().to_le_bytes());
                    start += u32::try_from(e.len()).unwrap();
                }
                files.push((format!("{base}.vss"), index));
                files.push((base, all));
            }
            Store::Zip => {
                let mut index = Vec::new();
                let mut start = 0_u32;
                for e in &entries {
                    index.extend(0_u32.to_le_bytes());
                    index.extend(start.to_le_bytes());
                    index.extend(u16::try_from(e.len()).unwrap().to_le_bytes());
                    start += u32::try_from(e.len()).unwrap();
                }
                let mut packed =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                packed.write_all(&all).unwrap();
                let packed = packed.finish().unwrap();
                let mut blocks = Vec::new();
                blocks.extend(0_u32.to_le_bytes());
                blocks.extend(u32::try_from(packed.len()).unwrap().to_le_bytes());
                blocks.extend(u32::try_from(all.len()).unwrap().to_le_bytes());
                files.push((format!("{base}.bzv"), index));
                files.push((format!("{base}.bzs"), blocks));
                files.push((format!("{base}.bzz"), packed));
            }
        }
    }
    files
}

fn check_module(bible: &Bible) {
    let kjv = kjv();
    assert_eq!(bible.info.name, "Test King James Version");
    assert_eq!(bible.info.abbreviation, "KJVT");
    assert_eq!(bible.info.language.as_deref(), Some("en"));
    assert_eq!(bible.info.copyright.as_deref(), Some("Public Domain"));
    let ids: Vec<&str> = bible.books.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["Gen", "John"]);
    // Gen 1:1, Gen 50:26, John 1:1 and John 21:25, from their places.
    for (book, chapter, number) in [
        ("Gen", 1, 1),
        ("Gen", 50, 26),
        ("John", 1, 1),
        ("John", 3, 16),
        ("John", 21, 25),
    ] {
        let want = kjv
            .verses(&opal_bible::parse(&format!("{book} {chapter}:{number}")).unwrap()[0])[0]
            .text
            .to_owned();
        assert_eq!(
            verse(bible, book, chapter, number),
            want,
            "{book} {chapter}:{number}"
        );
    }
    assert_eq!(count(bible), 1533 + 879);
    assert!(!verse(bible, "Gen", 1, 1).contains("note"));
}

fn write_tree(dir: &Path, files: &[(String, Vec<u8>)]) {
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn reads_sword_modules_installed_or_zipped_compressed_or_not() {
    for store in [Store::Zip, Store::Raw] {
        let files = module_files(
            store,
            if matches!(store, Store::Zip) {
                "CompressType=ZIP\n"
            } else {
                ""
            },
        );
        let dir = scratch("sword");
        write_tree(&dir, &files);
        let conf = dir.join("mods.d/kjvt.conf");
        let bible = import_files(&[conf.as_path()]).unwrap().bible;
        check_module(&bible);

        let zip_path = dir.join("KJVT.zip");
        let entries: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        std::fs::write(&zip_path, zip.finish().unwrap().into_inner()).unwrap();
        let bible = import_files(&[zip_path.as_path()]).unwrap().bible;
        check_module(&bible);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn refusal(extra: &str, store: Store) -> String {
    let dir = scratch("sword-refused");
    let mut files = module_files(store, extra);
    files.truncate(1);
    write_tree(&dir, &files);
    let conf = dir.join("mods.d/kjvt.conf");
    let error = import_files(&[conf.as_path()])
        .err()
        .expect("refused")
        .to_string();
    std::fs::remove_dir_all(dir).unwrap();
    error
}

#[test]
fn sword_modules_opal_cannot_read_say_why() {
    assert!(refusal("CipherKey=\n", Store::Raw).contains("locked"));
    assert!(refusal("Versification=German\n", Store::Raw).contains("German versification"));
    // zText with no CompressType is LZSS; bzip2 and xz are not read either.
    assert!(refusal("", Store::Zip).contains("LZSS"));
    assert!(refusal("CompressType=BZIP2\n", Store::Zip).contains("BZIP2"));
    // A module whose files are missing.
    assert!(refusal("", Store::Raw).contains("not found"));
}

#[test]
fn a_sword_index_for_another_versification_is_refused() {
    let dir = scratch("sword-short");
    let mut files = module_files(Store::Raw, "");
    // Drop an entry from the Old Testament index.
    for (name, bytes) in &mut files {
        if name.ends_with("ot.vss") {
            bytes.truncate(bytes.len() - 6);
        }
    }
    write_tree(&dir, &files);
    let conf = dir.join("mods.d/kjvt.conf");
    let error = import_files(&[conf.as_path()]).err().unwrap().to_string();
    assert!(error.contains("KJV versification"), "{error}");
    std::fs::remove_dir_all(dir).unwrap();
}
