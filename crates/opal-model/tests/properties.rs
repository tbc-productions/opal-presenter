//! Property tests: any item round-trips through its canonical form and
//! matches the schema; chords transpose consistently.

use crate::support;

use std::borrow::Cow;
use std::sync::OnceLock;

use opal_model::music::Spelling;
use opal_model::text::Caps;
use opal_model::text::{Segment, format_inline, parse_inline};
use opal_model::theme::{LayerId, LayerPatch, LayerProps, MasterId, ThemeOverrides};
use opal_model::{
    AssetRef, Author, AuthorRole, Body, Chord, Extra, Item, ItemId, Key, LanguageTag, Line,
    LyricContent, Marks, MetadataKey, Run, RunBody, Section, SectionId, SectionText, SectionType,
    SongCore, Songbook, StyleContent, StyleFallback, StyleId, ThemeRef, Timestamp, Transposition,
    Variation,
};
use proptest::collection::{btree_map, vec};
use proptest::option;
use proptest::prelude::*;
use serde_json::Value;

const STYLES: [&str; 2] = [
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11",
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a12",
];
const LANGUAGES: [&str; 5] = ["en", "es", "fr", "zh-Hans", "haw"];
const KEYS: [&str; 12] = [
    "C", "G", "D", "A", "E", "F#", "F", "Bb", "Eb", "Am", "F#m", "Cm",
];
const SUFFIXES: [&str; 10] = [
    "", "m", "7", "m7", "maj7", "sus4", "sus2", "add9", "m7b5", "6/9",
];

fn schemas() -> &'static support::Schemas {
    static SCHEMAS: OnceLock<support::Schemas> = OnceLock::new();
    SCHEMAS.get_or_init(support::Schemas::load)
}

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (-1000_i32..1000).prop_map(|n| Value::from(f64::from(n) + 0.25)),
        any::<String>().prop_map(Value::from),
    ];
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..3).prop_map(Value::from),
            btree_map("[a-z]{1,3}", inner, 0..3)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

fn extra() -> impl Strategy<Value = Extra> {
    btree_map("x-[a-z]{1,4}", json_value(), 0..2).prop_map(|m| m.into_iter().collect())
}

fn id<T: From<String> + std::fmt::Debug>() -> impl Strategy<Value = T> {
    "[a-z][a-z0-9_-]{0,4}".prop_map(T::from)
}

fn item_id() -> impl Strategy<Value = ItemId> {
    any::<u128>().prop_map(|n| ItemId::parse(&format!("{n:032x}")).unwrap())
}

fn style_id() -> impl Strategy<Value = StyleId> {
    prop::sample::select(&STYLES[..]).prop_map(|s| StyleId::parse(s).unwrap())
}

fn language() -> impl Strategy<Value = LanguageTag> {
    prop::sample::select(&LANGUAGES[..]).prop_map(LanguageTag::from)
}

fn key() -> BoxedStrategy<Key> {
    prop::sample::select(&KEYS[..])
        .prop_map(|k| Key::parse(k).unwrap())
        .boxed()
}

fn chord() -> impl Strategy<Value = Chord> {
    let note = (0_u8..12, key())
        .prop_map(|(pc, key)| key.spell(pc))
        .boxed();
    (
        note.clone(),
        prop::sample::select(&SUFFIXES[..]),
        option::of(note),
    )
        .prop_map(|(root, suffix, bass)| Chord {
            root,
            suffix: suffix.to_owned(),
            bass,
        })
}

fn colour() -> impl Strategy<Value = String> {
    "#[0-9A-F]{6}([0-9a-f]{2})?"
}

fn marks() -> impl Strategy<Value = Marks> {
    (
        (
            option::of(any::<bool>()),
            option::of(any::<bool>()),
            option::of(any::<bool>()),
        ),
        (
            option::of(any::<bool>()),
            option::of(any::<bool>()),
            option::of(any::<bool>()),
        ),
        (
            option::of(colour()),
            option::of(colour()),
            option::of(prop::sample::select(vec![
                Caps::None,
                Caps::All,
                Caps::Small,
            ])),
        ),
        (
            option::of((1_u32..400).prop_map(|n| f64::from(n) / 8.0)),
            option::of("[A-Za-z ]{1,12}"),
        ),
        (
            option::of((1_u32..10).prop_map(|n| f64::from(n * 100))),
            option::of((-8_i32..40).prop_map(|n| f64::from(n) / 100.0)),
            option::of((3_u32..20).prop_map(|n| f64::from(n) / 4.0)),
        ),
    )
        .prop_map(
            |(
                (b, i, u),
                (s, sup, sub),
                (color, highlight, caps),
                (size, font),
                (weight, letter_spacing, line_height),
            )| Marks {
                b,
                i,
                u,
                s,
                sup,
                sub,
                caps,
                weight,
                letter_spacing,
                line_height,
                color,
                highlight,
                size,
                font,
            },
        )
}

fn run() -> impl Strategy<Value = Run> {
    let body = prop_oneof![
        any::<String>().prop_map(RunBody::Text),
        chord().prop_map(|c| RunBody::Chord(c.to_string())),
        Just(RunBody::Field("date".to_owned())),
    ];
    (body, option::of(style_id()), marks(), extra()).prop_map(|(body, style, marks, extra)| {
        let format = matches!(body, RunBody::Field(_)).then(|| "short".to_owned());
        Run {
            body,
            format,
            style,
            marks,
            extra,
        }
    })
}

fn line() -> impl Strategy<Value = Line> {
    let inline_text = vec(
        prop_oneof![
            any::<String>(),
            Just(r"\[".to_owned()),
            Just(r"\\".to_owned()),
            chord().prop_map(|c| format!("[{c}]")),
        ],
        0..4,
    )
    .prop_map(|parts| parts.concat());
    prop_oneof![
        4 => inline_text.prop_map(Line::Text),
        4 => vec(run(), 1..4).prop_map(Line::Runs),
        1 => Just(Line::optional_break()),
    ]
}

fn slides() -> impl Strategy<Value = Vec<Vec<Line>>> {
    vec(vec(line(), 0..3), 0..3)
}

fn section_text() -> impl Strategy<Value = SectionText> {
    (slides(), extra()).prop_map(|(slides, extra)| SectionText { slides, extra })
}

fn section() -> impl Strategy<Value = Section> {
    let types: Vec<SectionType> = SectionType::KNOWN.to_vec();
    (
        id(),
        prop::sample::select(types),
        option::of("[A-Za-z0-9 ]{1,10}"),
        slides(),
        extra(),
    )
        .prop_map(|(id, section_type, label, slides, extra)| Section {
            id,
            section_type,
            label,
            slides,
            extra,
        })
}

fn variation() -> impl Strategy<Value = Variation> {
    (
        id(),
        "[A-Za-z][A-Za-z ]{0,9}",
        option::of(vec(id(), 0..4)),
        btree_map(id::<SectionId>(), section_text(), 0..2),
        option::of(key().prop_map(|k| k.to_string())),
        prop::sample::subsequence(LANGUAGES.to_vec(), 0..=2),
        extra(),
    )
        .prop_map(
            |(id, name, order, overrides, key, languages, extra)| Variation {
                id,
                name,
                order,
                overrides,
                key,
                languages: languages.into_iter().map(LanguageTag::from).collect(),
                extra,
            },
        )
}

fn lyrics() -> impl Strategy<Value = LyricContent> {
    (
        option::of(language()),
        vec(section(), 0..3),
        vec(variation(), 0..3),
        btree_map(
            language(),
            btree_map(id::<SectionId>(), section_text(), 0..2),
            0..2,
        ),
        extra(),
    )
        .prop_map(
            |(language, sections, variations, translations, extra)| LyricContent {
                language,
                sections,
                variations,
                translations,
                cover: None,
                extra,
            },
        )
}

fn song_core() -> impl Strategy<Value = SongCore> {
    let roles: Vec<AuthorRole> = AuthorRole::KNOWN.to_vec();
    let author = (
        "[A-Za-z][A-Za-z .]{0,12}",
        option::of(prop::sample::select(roles)),
        extra(),
    )
        .prop_map(|(name, role, extra)| Author { name, role, extra });
    let songbook = (
        "[A-Za-z][A-Za-z ]{0,8}",
        option::of("[0-9]{1,3}[a-z]?"),
        extra(),
    )
        .prop_map(|(name, entry, extra)| Songbook { name, entry, extra });
    (
        vec(any::<String>(), 0..2),
        vec(author, 0..3),
        option::of(any::<String>()),
        option::of("[0-9]{1,8}"),
        option::of(key().prop_map(|k| k.to_string())),
        option::of((1_u32..2000).prop_map(|n| f64::from(n) / 4.0)),
        vec(songbook, 0..2),
        vec(any::<String>(), 0..2),
        extra(),
    )
        .prop_map(
            |(alternate_titles, authors, copyright, ccli, key, tempo, songbooks, topics, extra)| {
                SongCore {
                    alternate_titles,
                    authors,
                    copyright,
                    ccli,
                    key,
                    tempo,
                    other_keys: Vec::new(),
                    songbooks,
                    topics,
                    tracks: Vec::new(),
                    extra,
                }
            },
        )
}

fn body() -> impl Strategy<Value = Body> {
    prop_oneof![
        (song_core(), lyrics()).prop_map(|(core, content)| Body::Song { core, content }),
        (extra(), lyrics()).prop_map(|(core, content)| Body::Slides { core, content }),
        (extra(), marks(), extra(), extra()).prop_map(|(core, marks, mark_extra, extra)| {
            Body::Style {
                core,
                content: StyleContent {
                    marks: opal_model::style::MarkSet {
                        marks,
                        extra: mark_extra,
                    },
                    extra,
                },
            }
        }),
        (extra(), media()).prop_map(|(core, content)| Body::Media { core, content }),
        (extra(), "[a-z]{1,8}", extra()).prop_map(|(core, page, extra)| Body::Web {
            core,
            content: opal_model::presentation::WebContent {
                url: format!("https://example.org/{page}"),
                zoom: None,
                extra,
            },
        }),
    ]
}

fn media() -> impl Strategy<Value = opal_model::media::MediaContent> {
    (
        prop::sample::select(vec!["image", "video", "audio"]),
        option::of("[a-z]{1,8}\\.mp4"),
        option::of(0.0..=3600.0_f64),
        option::of(any::<bool>()),
        option::of(0.0..=1.0_f64),
        option::of("#[0-9A-F]{6}"),
        extra(),
    )
        .prop_map(
            |(kind, file_name, duration, looped, volume, background, extra)| {
                opal_model::media::MediaContent {
                    media_type: opal_model::media::MediaType::from(kind),
                    asset: opal_model::AssetRef::new(format!("blake3:{}", "c".repeat(64))),
                    file_name,
                    width: None,
                    height: None,
                    duration,
                    start: None,
                    end: None,
                    looped,
                    volume,
                    fit: None,
                    focus: None,
                    background,
                    extra,
                }
            },
        )
}

fn timestamp() -> impl Strategy<Value = Timestamp> {
    prop::sample::select(vec![
        "2026-11-29T10:00:00+11:00",
        "2026-01-01T00:00:00Z",
        "2027-06-30T23:59:59.5-04:00",
    ])
    .prop_map(Timestamp::from)
}

fn item() -> impl Strategy<Value = Item> {
    let fallback = ("[A-Za-z][A-Za-z ]{0,10}", marks(), extra())
        .prop_map(|(name, marks, extra)| StyleFallback { name, marks, extra });
    let patch = (
        option::of(any::<bool>()),
        option::of(0.0..=1.0_f64),
        extra(),
    )
        .prop_map(|(hidden, opacity, extra)| LayerPatch {
            props: LayerProps {
                hidden,
                opacity,
                ..LayerProps::default()
            },
            extra,
        });
    let overrides = (
        option::of("[a-z][a-z0-9-]{0,8}".prop_map(|m| MasterId::from(m.as_str()))),
        btree_map(
            "[a-z][a-z0-9_-]{0,8}".prop_map(|l| LayerId::from(l.as_str())),
            patch,
            0..3,
        ),
        extra(),
    )
        .prop_map(|(master, layers, extra)| ThemeOverrides {
            master,
            layers,
            extra,
            ..ThemeOverrides::default()
        });
    let theme =
        (option::of(item_id()), overrides, extra()).prop_map(|(theme, overrides, extra)| {
            ThemeRef {
                theme,
                overrides,
                extra,
            }
        });
    let asset = "[0-9a-f]{64}".prop_map(|hex| AssetRef::blake3(&hex));
    (
        (
            item_id(),
            "[A-Za-z0-9][A-Za-z0-9 ]{0,20}",
            option::of(timestamp()),
            option::of(timestamp()),
        ),
        btree_map(
            "org\\.ex:[a-z]{1,5}".prop_map(MetadataKey::from),
            json_value(),
            0..3,
        ),
        body(),
        option::of(theme),
        btree_map(style_id(), fallback, 0..2),
        vec(asset, 0..2),
        (extra(), vec("[A-Za-z][A-Za-z ]{0,8}", 0..3)),
    )
        .prop_map(
            |(
                (id, title, created, modified),
                metadata,
                body,
                theme,
                style_fallbacks,
                assets,
                (extra, tags),
            )| {
                let mut item = Item::new(id, title, body);
                item.tags = tags;
                item.created = created;
                item.modified = modified;
                item.metadata = metadata;
                item.theme = theme;
                item.style_fallbacks = style_fallbacks;
                item.assets = assets
                    .iter()
                    .enumerate()
                    .map(|(n, asset)| {
                        opal_model::AssetEntry::new(asset, format!("media/File {n}.png"))
                    })
                    .collect();
                item.assets.dedup();
                item.extra = extra;
                item
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn items_round_trip_through_the_canonical_form(item in item()) {
        let text = item.to_canonical_string();
        let loaded = Item::from_slice(text.as_bytes()).unwrap();
        prop_assert_eq!(&loaded.item, &item);
        prop_assert_eq!(loaded.item.to_canonical_string(), text.clone());
        if let Err(error) = schemas().check_item(&text) {
            return Err(TestCaseError::fail(format!("{error}\n{text}")));
        }
    }

    #[test]
    fn inline_text_round_trips(parts in vec(prop_oneof![
        any::<String>().prop_map(|t| (true, t)),
        "[A-G][#b]?[a-z0-9/]{0,4}".prop_map(|c| (false, c)),
    ], 0..6)) {
        let segments: Vec<Segment<'_>> = parts
            .iter()
            .map(|(is_text, s)| if *is_text { Segment::Text(Cow::Borrowed(s)) } else { Segment::Chord(s) })
            .collect();
        let mut expected: Vec<Segment<'_>> = Vec::new();
        for segment in &segments {
            match (expected.last_mut(), segment) {
                (_, Segment::Text(t)) if t.is_empty() => {}
                (Some(Segment::Text(last)), Segment::Text(t)) => last.to_mut().push_str(t),
                (_, other) => expected.push(other.clone()),
            }
        }
        let line = format_inline(&segments);
        prop_assert_eq!(parse_inline(&line), expected);
    }

    #[test]
    fn chords_print_and_parse_back(chord in chord()) {
        prop_assert_eq!(Chord::parse(&chord.to_string()).unwrap(), chord);
    }

    #[test]
    fn transposition_keeps_pitches_and_spells_for_the_key(chord in chord(), from in key(), to in key()) {
        let there = chord.transposed(&Transposition::between(from, to));
        let shift = (to.tonic.pitch_class() + 12 - from.tonic.pitch_class()) % 12;
        prop_assert_eq!(there.root.pitch_class(), (chord.root.pitch_class() + shift) % 12);
        prop_assert_eq!(there.suffix.clone(), chord.suffix.clone());
        prop_assert_eq!(there.bass.is_some(), chord.bass.is_some());
        for note in std::iter::once(there.root).chain(there.bass) {
            prop_assert_eq!(note, to.spell(note.pitch_class()));
            if note != to.tonic {
                let accidental = note.accidental;
                match to.spelling() {
                    Spelling::Sharps => prop_assert_ne!(accidental, opal_model::music::Accidental::Flat),
                    Spelling::Flats => prop_assert_ne!(accidental, opal_model::music::Accidental::Sharp),
                    Spelling::Natural => {}
                }
            }
        }
        // There and back again gives the original, when it was spelled for
        // its own key.
        let spelled = Chord {
            root: from.spell(chord.root.pitch_class()),
            bass: chord.bass.map(|b| from.spell(b.pitch_class())),
            ..chord
        };
        let back = spelled
            .transposed(&Transposition::between(from, to))
            .transposed(&Transposition::between(to, from));
        prop_assert_eq!(back, spelled);
    }

    #[test]
    fn transposing_a_line_keeps_its_lyrics(line in line(), from in key(), to in key()) {
        let moved = line.transposed(&Transposition::between(from, to));
        prop_assert_eq!(moved.plain_text(), line.plain_text());
        prop_assert_eq!(moved.chords().len(), line.chords().len());
    }
}

#[test]
fn generated_ids_are_unique_enough() {
    let ids: std::collections::BTreeSet<_> = (0..1000).map(|_| ItemId::generate()).collect();
    assert_eq!(ids.len(), 1000);
}
