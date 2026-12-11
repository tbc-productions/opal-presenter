//! Finding the songs a library already has from words, a title or a CCLI
//! number.

use crate::support;

use opal_library::{Library, MatchedOn, SongMatch, SongQuery};
use opal_model::{Body, SongCore};
use support::{Fixture, song};

const EXAMPLES: [(&str, &[u8]); 3] = [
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
];

fn library(name: &str) -> (Fixture, Library) {
    let fixture = Fixture::new(name);
    fixture.create();
    for (path, bytes) in EXAMPLES {
        fixture.write(path, bytes);
    }
    let (mut library, _) = fixture.open();
    // A made-up song with a made-up CCLI number.
    let mut lantern = song(
        "Lantern on the Hill",
        "A lantern on the hill is burning bright\nIt calls the weary travellers home tonight",
    );
    if let Body::Song { core, .. } = &mut lantern.body {
        *core = SongCore {
            ccli: Some("9876543".into()),
            ..SongCore::default()
        };
    }
    library.save_item(lantern).unwrap();
    (fixture, library)
}

/// No titles.
const NONE: [&str; 0] = [];

fn find(library: &Library, text: &str, title: &str, ccli: &str) -> Vec<SongMatch> {
    library
        .match_songs(&SongQuery {
            text: text.into(),
            title: title.into(),
            ccli: ccli.into(),
            limit: 5,
        })
        .unwrap()
}

fn titles(matches: &[SongMatch]) -> Vec<&str> {
    matches
        .iter()
        .map(|found| found.entry.summary.title.as_str())
        .collect()
}

#[test]
fn words_from_a_verse_find_their_song_with_its_variations() {
    let (_fixture, library) = library("match-words");
    // Pasted from an email: different punctuation and case, no chords.
    let matches = find(
        &library,
        "amazing grace!  How sweet the sound, that saved a wretch like me",
        "",
        "",
    );
    assert_eq!(titles(&matches), ["Amazing Grace"]);
    let best = &matches[0];
    assert!(best.score > 0.9, "{}", best.score);
    assert_eq!(best.matched, [MatchedOn::Words]);
    let variations: Vec<&str> = best
        .variations
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(variations, ["Default", "Youth band", "Short"]);
    assert_eq!(best.variations[0].0, "default");
}

#[test]
fn the_same_ccli_number_is_certain() {
    let (_fixture, library) = library("match-ccli");
    let matches = find(&library, "", "", "CCLI #9876543");
    assert_eq!(titles(&matches), ["Lantern on the Hill"]);
    assert!((matches[0].score - 1.0).abs() < f64::EPSILON);
    assert_eq!(matches[0].matched, [MatchedOn::Ccli]);
    // A song without variations shows every section once.
    assert_eq!(matches[0].variations, Vec::new());
}

#[test]
fn titles_match_alone_including_alternate_titles() {
    let (_fixture, library) = library("match-title");
    let matches = find(&library, "", "be thou my vision", "");
    assert_eq!(titles(&matches), ["Be Thou My Vision"]);
    assert_eq!(matches[0].matched, [MatchedOn::Title]);
    let matches = find(&library, "", "Rob tu mo bhoile", "");
    assert_eq!(titles(&matches), ["Be Thou My Vision"]);
}

#[test]
fn songs_that_are_not_alike_are_left_out() {
    let (_fixture, library) = library("match-none");
    assert_eq!(
        titles(&find(
            &library,
            "the river runs to the sea in the morning",
            "",
            ""
        )),
        NONE
    );
    assert_eq!(titles(&find(&library, "", "Morning Has Come", "")), NONE);
    assert_eq!(titles(&find(&library, "", "", "1234")), NONE);
    // Slides are not songs, even when their words match.
    let welcome = find(&library, "", "Welcome", "");
    assert_eq!(titles(&welcome), NONE);
}

#[test]
fn a_new_title_with_known_words_still_finds_the_song() {
    let (_fixture, library) = library("match-both");
    let matches = find(
        &library,
        "A lantern on the hill is burning bright",
        "Hill Lantern (Live)",
        "",
    );
    assert_eq!(titles(&matches)[0], "Lantern on the Hill");
    assert!(matches[0].score > 0.9);
    assert_eq!(matches[0].matched[0], MatchedOn::Words);
}
