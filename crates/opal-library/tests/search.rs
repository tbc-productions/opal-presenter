//! Searching a library, keeping the index up to date, and speed.

use crate::support;

use std::time::{Duration, Instant};

use opal_library::{Library, SearchQuery, Sort};
use opal_model::{
    Author, Body, Item, ItemId, Kind, LyricContent, MetadataKey, Section, SectionType, SongCore,
    Songbook, text::Line,
};
use support::{Fixture, song};

const EXAMPLES: [(&str, &[u8]); 5] = [
    (
        "songs/amazing-grace.opal",
        include_bytes!("../../../schemas/examples/amazing-grace.opal"),
    ),
    (
        "songs/be-thou-my-vision.opal",
        include_bytes!("../../../schemas/examples/be-thou-my-vision.opal"),
    ),
    (
        "slides/welcome.opal",
        include_bytes!("../../../schemas/examples/welcome.opal"),
    ),
    (
        "styles/emphasis.opal",
        include_bytes!("../../../schemas/examples/emphasis.opal"),
    ),
    (
        "media/sunrise-loop.opal",
        include_bytes!("../../../schemas/examples/sunrise-loop.opal"),
    ),
];

fn examples(name: &str) -> (Fixture, Library) {
    let fixture = Fixture::new(name);
    fixture.create();
    for (path, bytes) in EXAMPLES {
        fixture.write(path, bytes);
    }
    let (library, _) = fixture.open();
    (fixture, library)
}

fn query(text: &str) -> SearchQuery {
    SearchQuery {
        text: text.to_owned(),
        limit: 50,
        ..SearchQuery::default()
    }
}

fn titles(library: &Library, query: &SearchQuery) -> Vec<String> {
    library
        .search(query)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.entry.summary.title)
        .collect()
}

#[test]
fn finds_items_by_the_start_of_any_word_ignoring_case_and_accents() {
    let (_fixture, library) = examples("words");
    assert_eq!(titles(&library, &query("amaz")), ["Amazing Grace"]);
    assert_eq!(titles(&library, &query("GRACE amazing")), ["Amazing Grace"]);
    assert_eq!(titles(&library, &query("vision")), ["Be Thou My Vision"]);
    // Lyrics, without the chords in them.
    let results = library.search(&query("wretch")).unwrap();
    assert_eq!(results.total, 1);
    assert!(
        results.hits[0]
            .snippet
            .as_deref()
            .unwrap()
            .contains("[wretch]")
    );
    // A translation, typed without the accent.
    assert_eq!(titles(&library, &query("senor")), ["Amazing Grace"]);
    // Authors, songbooks, topics and metadata.
    assert_eq!(titles(&library, &query("newton")), ["Amazing Grace"]);
    assert_eq!(titles(&library, &query("hymns 103")), ["Amazing Grace"]);
    assert_eq!(titles(&library, &query("easter")), ["Amazing Grace"]);
    assert_eq!(
        titles(&library, &query("nothing like this")),
        Vec::<String>::new()
    );
}

#[test]
fn an_empty_query_lists_everything_by_title() {
    let (_fixture, library) = examples("list");
    assert_eq!(
        titles(&library, &query("")),
        [
            "Amazing Grace",
            "Be Thou My Vision",
            "Emphasis",
            "Sunrise loop",
            "Welcome"
        ]
    );
    let mut paged = query("");
    paged.limit = 2;
    paged.offset = 1;
    let results = library.search(&paged).unwrap();
    assert_eq!(results.total, 5);
    assert_eq!(results.hits.len(), 2);
    assert_eq!(results.hits[0].entry.summary.title, "Be Thou My Vision");
    paged.descending = true;
    paged.offset = 0;
    assert_eq!(titles(&library, &paged), ["Welcome", "Sunrise loop"]);
}

#[test]
fn filters_favourites_and_finds_notes() {
    let (_fixture, library) = examples("favourites");
    let mut favourites = query("");
    favourites.favourites = true;
    assert_eq!(titles(&library, &favourites), ["Be Thou My Vision"]);
    assert_eq!(titles(&library, &query("capo")), ["Be Thou My Vision"]);
    let hit = &library.search(&favourites).unwrap().hits[0];
    assert!(hit.entry.summary.favourite);
}

#[test]
fn filters_by_kind_and_custom_fields() {
    let (_fixture, library) = examples("filters");
    let mut songs = query("");
    songs.kinds = vec![Kind::Song];
    assert_eq!(
        titles(&library, &songs),
        ["Amazing Grace", "Be Thou My Vision"]
    );
    songs.kinds = vec![Kind::Style, Kind::Media];
    assert_eq!(titles(&library, &songs), ["Emphasis", "Sunrise loop"]);

    let mut campus = query("");
    campus.fields = vec![(MetadataKey::new("org.mychurch:campus"), "north".into())];
    assert_eq!(titles(&library, &campus), ["Amazing Grace"]);
    // A tags field matches any of its tags.
    campus.fields = vec![(MetadataKey::new("org.mychurch:season"), "Lent".into())];
    assert_eq!(titles(&library, &campus), ["Amazing Grace"]);
    campus
        .fields
        .push((MetadataKey::new("org.mychurch:campus"), "South".into()));
    assert_eq!(titles(&library, &campus), Vec::<String>::new());
}

#[test]
fn sorts_by_dates_and_fields() {
    let fixture = Fixture::new("sort");
    let mut library = fixture.create();
    for (n, title) in ["Charlie", "alpha", "Bravo"].into_iter().enumerate() {
        let mut item = song(title, "words");
        item.metadata.insert(
            MetadataKey::new("org.mychurch:number"),
            serde_json::json!([10, 9, 100][n]),
        );
        library.save_item(item).unwrap();
        fixture.clock.advance(Duration::from_secs(60));
    }
    let mut by = query("");
    by.sort = Sort::Title;
    assert_eq!(titles(&library, &by), ["alpha", "Bravo", "Charlie"]);
    by.sort = Sort::Modified;
    assert_eq!(titles(&library, &by), ["Bravo", "alpha", "Charlie"]);
    by.sort = Sort::Created;
    by.descending = true;
    assert_eq!(titles(&library, &by), ["Charlie", "alpha", "Bravo"]);
    by.sort = Sort::Field(MetadataKey::new("org.mychurch:number"));
    by.descending = false;
    // Numbers sort as numbers, not as text.
    assert_eq!(titles(&library, &by), ["alpha", "Charlie", "Bravo"]);
}

#[test]
fn the_index_follows_every_change() {
    let fixture = Fixture::new("follow");
    let mut library = fixture.create();
    let item = song("Amazing Grace", "how sweet the sound");
    let id = item.id;
    let saved = library.save_item(item.clone()).unwrap();
    assert_eq!(titles(&library, &query("sweet")), ["Amazing Grace"]);

    let mut edited = library.read_item(&id).unwrap().item;
    edited.title = "Glorious Grace".into();
    library.save_item(edited.clone()).unwrap();
    assert_eq!(titles(&library, &query("amazing")), Vec::<String>::new());
    assert_eq!(titles(&library, &query("glor")), ["Glorious Grace"]);

    // Edited outside Opal.
    let mut theirs = edited.clone();
    theirs.title = "Outside Grace".into();
    fixture.write("songs/amazing-grace.opal", theirs.to_canonical_bytes());
    library.refresh(&[fixture.file("songs/amazing-grace.opal")]);
    assert_eq!(titles(&library, &query("outside")), ["Outside Grace"]);

    // A conflicted copy does not show up twice.
    fixture.write("songs/amazing-grace 2.opal", edited.to_canonical_bytes());
    library.refresh(&[fixture.file("songs/amazing-grace 2.opal")]);
    assert_eq!(library.search(&query("grace")).unwrap().total, 1);

    library.delete_item(&id).unwrap();
    assert_eq!(library.search(&query("")).unwrap().total, 0);
    drop(saved);
}

#[test]
fn the_index_survives_restarts_and_can_be_rebuilt() {
    let (fixture, library) = examples("rebuild");
    let cache = fixture.cache.path().join(library.id().to_string());
    drop(library);
    fixture.settle();

    // Reopened with nothing changed: no file is read, search still works.
    let (mut library, report) = fixture.open();
    assert_eq!(report.read, 0);
    assert_eq!(titles(&library, &query("amaz")), ["Amazing Grace"]);
    assert_eq!(library.reindex(), 5);
    assert_eq!(titles(&library, &query("amaz")), ["Amazing Grace"]);
    drop(library);

    // The whole cache deleted: rebuilt from the files.
    std::fs::remove_dir_all(&cache).unwrap();
    let (library, report) = fixture.open();
    assert_eq!(report.read, 5);
    assert_eq!(titles(&library, &query("vision")), ["Be Thou My Vision"]);
}

/// Words to make songs from.
const WORDS: &[&str] = &[
    "grace",
    "love",
    "lord",
    "glory",
    "holy",
    "king",
    "light",
    "praise",
    "heaven",
    "mercy",
    "faith",
    "hope",
    "joy",
    "peace",
    "spirit",
    "cross",
    "saviour",
    "worthy",
    "rise",
    "shine",
    "mountain",
    "river",
    "ocean",
    "morning",
    "eternal",
    "kingdom",
    "redeemer",
    "wonderful",
    "majesty",
    "hallelujah",
    "forever",
    "everlasting",
    "almighty",
    "shepherd",
    "fountain",
];

/// A made-up song, different for each `n`.
fn generated(n: usize) -> Item {
    let word = |k: usize| WORDS[(n * 7 + k * 13 + k * k) % WORDS.len()];
    let line = |k: usize| {
        Line::Text(format!(
            "[G]{} {} and [C]{} the {} of {}",
            word(k),
            word(k + 1),
            word(k + 2),
            word(k + 3),
            word(k + 4)
        ))
    };
    let section = |id: &str, k: usize| Section {
        id: id.into(),
        section_type: SectionType::Verse,
        label: None,
        slides: vec![vec![line(k), line(k + 5)], vec![line(k + 10), line(k + 15)]],
        extra: opal_model::Extra::new(),
    };
    let mut item = Item::new(
        ItemId::generate(),
        format!("{} {} {n}", capitalise(word(0)), word(1)),
        Body::Song {
            core: SongCore {
                authors: vec![Author {
                    name: format!("Writer {}", n % 97),
                    role: None,
                    extra: opal_model::Extra::new(),
                }],
                ccli: Some(format!("{}", 1_000_000 + n)),
                songbooks: vec![Songbook {
                    name: "Songs of Praise".into(),
                    entry: Some(n.to_string()),
                    extra: opal_model::Extra::new(),
                }],
                ..SongCore::default()
            },
            content: LyricContent {
                sections: vec![section("v1", 0), section("v2", 3), section("c", 6)],
                ..LyricContent::default()
            },
        },
    );
    item.metadata.insert(
        MetadataKey::new("org.mychurch:campus"),
        serde_json::json!(if n.is_multiple_of(2) {
            "North"
        } else {
            "South"
        }),
    );
    item
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Search as you type must be fast on a few thousand songs. Each query is
/// timed; the budget is generous for slow CI machines and debug builds
/// (`OPAL_SEARCH_BUDGET_MS` changes it).
#[test]
fn search_as_you_type_is_fast_on_thousands_of_songs() {
    const SONGS: usize = 3000;
    let fixture = Fixture::new("speed");
    fixture.create();
    for n in 0..SONGS {
        fixture.write(
            &format!("songs/song-{n}.opal"),
            generated(n).to_canonical_bytes(),
        );
    }
    let opening = Instant::now();
    let (library, report) = fixture.open();
    let opened = opening.elapsed();
    assert_eq!(report.files, SONGS);
    assert_eq!(library.len(), SONGS);

    let budget = Duration::from_millis(
        std::env::var("OPAL_SEARCH_BUDGET_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
            .unwrap_or(150),
    );
    // Someone typing "how great the king", then filtering and sorting.
    let mut typed = Vec::new();
    for text in [
        "h",
        "ha",
        "hal",
        "hall",
        "hallelujah",
        "hallelujah k",
        "hallelujah king",
    ] {
        typed.push(query(text));
    }
    for text in [
        "g",
        "gr",
        "gra",
        "grace",
        "1000",
        "1000123",
        "writer 5",
        "praise 12",
    ] {
        typed.push(query(text));
    }
    let mut filtered = query("glory");
    filtered.kinds = vec![Kind::Song];
    filtered.fields = vec![(MetadataKey::new("org.mychurch:campus"), "North".into())];
    filtered.sort = Sort::Title;
    typed.push(filtered);
    typed.push(query(""));

    let mut slowest = Duration::ZERO;
    let mut total = Duration::ZERO;
    for query in &typed {
        let started = Instant::now();
        let results = library.search(query).unwrap();
        let took = started.elapsed();
        assert!(
            took < budget,
            "searching for {:?} took {took:?} (budget {budget:?})",
            query.text
        );
        assert!(results.hits.len() <= 50);
        slowest = slowest.max(took);
        total += took;
    }
    let one = library.search(&query("1000123")).unwrap();
    assert_eq!(one.total, 1);
    assert_eq!(one.hits[0].entry.summary.title, generated(123).title);
    eprintln!(
        "{SONGS} songs: opened and indexed in {opened:?}; {} searches, slowest {slowest:?}, \
         average {:?}",
        typed.len(),
        total / u32::try_from(typed.len()).unwrap()
    );
}
