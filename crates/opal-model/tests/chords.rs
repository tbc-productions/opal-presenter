//! Chords: transposing songs and arrangements, and reading and writing
//! chords in English, German and neo-Latin notation.

use opal_model::music::{Accidental, Letter, Note};
use opal_model::{
    Chord, Key, Line, LyricContent, Notation, Section, SectionId, SectionText, SectionType,
    TransposeProblem, Variation, VariationId, transpose_song, transpose_variation,
};

fn key(text: &str) -> Key {
    Key::parse(text).unwrap()
}

/// The 24 keys Opal offers, majors then minors.
const KEYS: [&str; 24] = [
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B", "Cm", "C#m", "Dm", "Ebm",
    "Em", "Fm", "F#m", "Gm", "G#m", "Am", "Bbm", "Bm",
];

/// Chords a song in `key` might use, written for that key: its primary
/// chords, a relative minor, slash chords and some suffixes.
fn progression(key: Key) -> Vec<String> {
    let name = |k: Key| k.tonic.to_string();
    // Spelled as the key itself spells them.
    let spell = |semitones: u8| key.spell(key.tonic.pitch_class() + semitones).to_string();
    if key.minor {
        vec![
            format!("{}m", name(key)),
            format!("{}m7", spell(5)),
            format!("{}7", spell(7)),
            format!("{}maj7/{}", spell(3), spell(7)),
            format!("{}sus4", spell(10)),
            format!("{}m/{}", name(key), spell(3)),
        ]
    } else {
        vec![
            name(key),
            format!("{}/{}", spell(5), spell(9)),
            format!("{}7", spell(7)),
            format!("{}m7", spell(9)),
            format!("{}sus2", spell(2)),
            format!("{}add9/{}", name(key), spell(4)),
            format!("{}6/9", spell(5)),
        ]
    }
}

fn song_in(key: &str, chords: &[String]) -> (LyricContent, Option<String>) {
    let line: String = chords.iter().map(|c| ["[", c, "]la "].concat()).collect();
    let lyrics = LyricContent {
        sections: vec![Section {
            id: SectionId::new("v1"),
            section_type: SectionType::Verse,
            label: None,
            slides: vec![vec![Line::Text(line)]],
            extra: opal_model::Extra::new(),
        }],
        ..LyricContent::default()
    };
    (lyrics, Some(key.to_owned()))
}

fn chords_of(lyrics: &LyricContent) -> Vec<String> {
    lyrics
        .lines()
        .flat_map(Line::chords)
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_key_moves_up_and_down_by_every_interval() {
    for name in KEYS {
        let from = key(name);
        for semitones in -11..=11 {
            let (mut lyrics, mut song_key) = song_in(name, &progression(from));
            let to = transpose_song(&mut lyrics, &mut song_key, semitones).unwrap();
            assert_eq!(song_key.as_deref(), Some(to.to_string().as_str()));
            // The key is one Opal offers, a whole number of semitones away.
            assert!(
                KEYS.contains(&to.to_string().as_str()),
                "{name} {semitones}: {to}"
            );
            assert_eq!(
                i32::from(to.tonic.pitch_class()),
                (i32::from(from.tonic.pitch_class()) + semitones).rem_euclid(12)
            );
            assert_eq!(to.minor, from.minor);
            // Every chord is the progression as the new key spells it.
            assert_eq!(
                chords_of(&lyrics),
                progression(to),
                "{name} moved {semitones} to {to}"
            );
        }
    }
}

#[test]
fn transposing_there_and_back_restores_the_chords() {
    for name in KEYS {
        let original = progression(key(name));
        for semitones in 1..=11 {
            let (mut lyrics, mut song_key) = song_in(name, &original);
            transpose_song(&mut lyrics, &mut song_key, semitones).unwrap();
            transpose_song(&mut lyrics, &mut song_key, -semitones).unwrap();
            assert_eq!(chords_of(&lyrics), original, "{name} by {semitones}");
            assert_eq!(song_key.as_deref(), Some(name));
        }
    }
}

#[test]
fn slash_chords_suffixes_and_sharps_and_flats() {
    let cases: &[(&str, i32, &[&str], &[&str])] = &[
        // Up a semitone into a flat key.
        (
            "G",
            1,
            &[
                "G", "D/F#", "Em7", "Cadd9", "Gsus4", "C6/9", "F#m7b5", "Bb7#9",
            ],
            &[
                "Ab", "Eb/G", "Fm7", "Dbadd9", "Absus4", "Db6/9", "Gm7b5", "B7#9",
            ],
        ),
        // Down into a sharp key.
        (
            "F",
            -1,
            &["F", "Bb/D", "C7sus4", "Dm", "Ebmaj7"],
            &["E", "A/C#", "B7sus4", "C#m", "Dmaj7"],
        ),
        // F to F#: B flat becomes B, E flat D sharp.
        ("F", 1, &["Bb", "Eb", "Ab/C"], &["B", "E", "A/C#"]),
        // Db down to C uses the usual C mix.
        (
            "Db",
            -1,
            &["Db", "Gb", "Ab7", "Bbm", "Fm/Ab"],
            &["C", "F", "G7", "Am", "Em/G"],
        ),
        // Minor keys.
        (
            "Am",
            2,
            &["Am", "Dm", "E7", "F", "G/B"],
            &["Bm", "Em", "F#7", "G", "A/C#"],
        ),
        (
            "Em",
            -2,
            &["Em", "C", "D/F#", "B7"],
            &["Dm", "Bb", "C/E", "A7"],
        ),
        // Text in brackets that is not a chord is left alone.
        ("C", 2, &["N.C.", "C", "x2"], &["N.C.", "D", "x2"]),
    ];
    for (from, semitones, before, after) in cases {
        let before: Vec<String> = before.iter().map(|c| (*c).to_owned()).collect();
        let (mut lyrics, mut song_key) = song_in(from, &before);
        transpose_song(&mut lyrics, &mut song_key, *semitones).unwrap();
        assert_eq!(chords_of(&lyrics), *after, "{from} by {semitones}");
    }
}

#[test]
fn a_song_without_a_key_follows_its_first_chord() {
    let chords = ["Em7", "C", "G/B", "D"].map(str::to_owned);
    let (mut lyrics, _) = song_in("G", &chords);
    let mut song_key = None;
    let to = transpose_song(&mut lyrics, &mut song_key, 1).unwrap();
    // Em7 suggests E minor; up a semitone is F minor, a flat key.
    assert_eq!(to.to_string(), "Fm");
    assert_eq!(song_key, None);
    assert_eq!(chords_of(&lyrics), ["Fm7", "Db", "Ab/C", "Eb"]);

    let mut empty = LyricContent::default();
    assert_eq!(
        transpose_song(&mut empty, &mut None, 1),
        Err(TransposeProblem::NoChords)
    );
    // A key alone still moves.
    let mut song_key = Some("G".to_owned());
    assert_eq!(
        transpose_song(&mut empty, &mut song_key, -2)
            .unwrap()
            .to_string(),
        "F"
    );
    assert_eq!(song_key.as_deref(), Some("F"));
}

#[test]
fn everything_in_a_song_moves_together() {
    let (mut lyrics, mut song_key) = song_in("D", &["D".to_owned(), "A/C#".to_owned()]);
    let v1 = SectionId::new("v1");
    lyrics.variations.push(Variation {
        id: VariationId::new("band"),
        name: "Band".into(),
        order: None,
        overrides: [(
            v1.clone(),
            SectionText {
                slides: vec![vec![Line::Runs(vec![
                    opal_model::Run::chord("G"),
                    opal_model::Run::text("Own words"),
                ])]],
                extra: opal_model::Extra::new(),
            },
        )]
        .into(),
        key: Some("A".into()),
        languages: Vec::new(),
        extra: opal_model::Extra::new(),
    });
    lyrics.translations.insert(
        opal_model::LanguageTag::new("es"),
        [(
            v1,
            SectionText {
                slides: vec![vec![Line::Text("[Bm]Sé tú mi [G]visión".into())]],
                extra: opal_model::Extra::new(),
            },
        )]
        .into(),
    );
    transpose_song(&mut lyrics, &mut song_key, 2).unwrap();
    assert_eq!(song_key.as_deref(), Some("E"));
    assert_eq!(chords_of(&lyrics), ["E", "B/D#", "A", "C#m", "A"]);
    // The arrangement is still played in A.
    assert_eq!(lyrics.variations[0].key.as_deref(), Some("A"));
}

#[test]
fn arrangements_move_their_own_key() {
    let mut variation = Variation {
        id: VariationId::new("low"),
        name: "Low".into(),
        order: None,
        overrides: std::collections::BTreeMap::new(),
        key: None,
        languages: Vec::new(),
        extra: opal_model::Extra::new(),
    };
    assert_eq!(
        transpose_variation(None, &mut variation, 1),
        Err(TransposeProblem::NoSongKey)
    );
    let to = transpose_variation(Some("G"), &mut variation, -1).unwrap();
    assert_eq!(to.to_string(), "F#");
    assert_eq!(variation.key.as_deref(), Some("F#"));
    transpose_variation(Some("G"), &mut variation, -1).unwrap();
    assert_eq!(variation.key.as_deref(), Some("F"));
    // Back to the song's own key: the arrangement no longer sets one.
    transpose_variation(Some("G"), &mut variation, 2).unwrap();
    assert_eq!(variation.key, None);
}

#[test]
fn keys_spell_themselves_the_usual_way() {
    for name in KEYS {
        let k = key(name);
        assert_eq!(Key::standard(k.tonic.pitch_class(), k.minor), k, "{name}");
        assert_eq!(k.shifted(12), k);
        assert_eq!(k.shifted(-24), k);
    }
    // Enharmonic keys come back as Opal offers them.
    assert_eq!(key("Gb").shifted(0).to_string(), "F#");
    assert_eq!(key("C#").shifted(0).to_string(), "Db");
    assert_eq!(key("D#m").shifted(0).to_string(), "Ebm");
    assert_eq!(key("A#m").shifted(0).to_string(), "Bbm");
    assert_eq!(key("Cb").shifted(0).to_string(), "B");
    assert_eq!(
        Key::of_chord(&Chord::parse("Am7").unwrap()).to_string(),
        "Am"
    );
    assert_eq!(
        Key::of_chord(&Chord::parse("Cmaj7").unwrap()).to_string(),
        "C"
    );
    assert_eq!(
        Key::of_chord(&Chord::parse("E-7").unwrap()).to_string(),
        "Em"
    );
}

#[test]
fn german_notation() {
    let german = Notation::German;
    for (stored, shown) in [
        ("B", "H"),
        ("Bb", "B"),
        ("Bm7", "Hm7"),
        ("F#/B", "F#/H"),
        ("Gm/Bb", "Gm/B"),
        ("A#", "A#"),
        ("B#dim", "H#dim"),
        ("Ebmaj7", "Ebmaj7"),
        ("N.C.", "N.C."),
    ] {
        assert_eq!(german.show(stored), shown, "{stored}");
        assert_eq!(german.read(shown), stored, "{shown}");
    }
    // B flat may be typed the English way too.
    assert_eq!(german.read("Bb7"), "Bb7");
    assert_eq!(german.read("Hb"), "Bb");
    assert!(german.parse_chord("B#").is_err());
    assert_eq!(german.key_name(key("Bm")), "Hm");
    assert_eq!(german.key_name(key("Bb")), "B");
}

#[test]
fn neo_latin_notation() {
    let latin = Notation::NeoLatin;
    for (stored, shown) in [
        ("C", "Do"),
        ("Am", "Lam"),
        ("D/F#", "Re/Fa#"),
        ("Bb", "Sib"),
        ("G7", "Sol7"),
        ("Ebmaj7/G", "Mibmaj7/Sol"),
        ("Em", "Mim"),
        ("C#m7b5", "Do#m7b5"),
        ("N.C.", "N.C."),
    ] {
        assert_eq!(latin.show(stored), shown, "{stored}");
        assert_eq!(latin.read(shown), stored, "{shown}");
    }
    assert_eq!(latin.read("SOL/SI"), "G/B");
    assert_eq!(latin.read("Lab"), "Ab");
    // English chords typed while showing neo-Latin are kept.
    assert_eq!(latin.read("D/F#"), "D/F#");
    assert!(latin.parse_chord("Ut").is_err());
    assert_eq!(latin.key_name(key("F#m")), "Fa#m");
}

#[test]
fn english_notation_keeps_chords_as_written() {
    let english = Notation::English;
    for chord in ["G", "F♯m", "Bb", "N.C.", "D/F#"] {
        assert_eq!(english.show(chord), chord);
        assert_eq!(english.read(chord), chord);
    }
}

#[test]
fn every_note_reads_back_in_every_notation() {
    use Accidental::{Flat, Natural, Sharp};
    for notation in [Notation::English, Notation::German, Notation::NeoLatin] {
        for letter in [
            Letter::C,
            Letter::D,
            Letter::E,
            Letter::F,
            Letter::G,
            Letter::A,
            Letter::B,
        ] {
            for accidental in [Natural, Sharp, Flat] {
                let note = Note::new(letter, accidental);
                let chord = Chord {
                    root: note,
                    suffix: "m7".into(),
                    bass: Some(note),
                };
                let name = notation.chord_name(&chord);
                assert_eq!(
                    notation.parse_chord(&name),
                    Ok(chord),
                    "{notation:?} {name}"
                );
            }
        }
    }
}
