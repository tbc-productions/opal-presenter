//! Validation finds the problems it should, where it should.

use opal_model::validate::{has_errors, validate_item, validate_item_in, validate_manifest};
use opal_model::{Item, LibraryManifest, Problem, Severity};

fn problems(json: &str) -> Vec<(String, Problem)> {
    let item = Item::from_slice(json.as_bytes()).unwrap().item;
    validate_item(&item)
        .into_iter()
        .map(|issue| (issue.path, issue.problem))
        .collect()
}

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
#[allow(clippy::too_many_lines)] // One table of every problem a song can have.
fn a_broken_song() {
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c01","kind":"song",
        "title":" ","created":"2026-02-30T10:00:00Z","metadata":{"campus":"North"},
        "assets":[{"path":"songs/x.opal.files/a.mp3","blake3":"abc"},
                  {"path":"../outside.mp3","blake3":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                  {"path":"songs/x.opal.files/b.mp3","blake3":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],
        "core":{"key":"Gm","ccli":"12-34","tempo":0,"authors":[{"name":""}]},
        "content":{"language":"english",
          "sections":[
            {"id":"v1","type":"verse","slides":[["[G]ok [N.C.]", [{"text":"x","color":"red","size":-1},{"chord":""},{"chord":"Q"}], []]]},
            {"id":"v1","type":"rap","slides":[]},
            {"id":"bad id","type":"chorus","slides":[[[{"text":"s","style":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11","chord":"D"}]]]}
          ],
          "variations":[
            {"id":"a","name":"","order":["v1","nope"],"key":"A","languages":["en","EN","es"],
             "overrides":{"gone":{"slides":[]}}},
            {"id":"a","name":"Again","order":[],"key":"X"}
          ],
          "translations":{"es":{"zz":{"slides":[]}},"ES":{},"e_s":{}}}}"#,
    );
    let expected = [
        (s("/title"), Problem::EmptyTitle {}),
        (
            s("/created"),
            Problem::InvalidTimestamp {
                value: s("2026-02-30T10:00:00Z"),
            },
        ),
        (
            s("/metadata/campus"),
            Problem::InvalidMetadataKey { key: s("campus") },
        ),
        (
            s("/assets/0/blake3"),
            Problem::InvalidAssetHash { value: s("abc") },
        ),
        (
            s("/assets/1/path"),
            Problem::InvalidAssetPath {
                value: s("../outside.mp3"),
            },
        ),
        (
            s("/assets/2"),
            Problem::DuplicateAsset {
                value: format!("blake3:{}", "a".repeat(64)),
            },
        ),
        (
            s("/styleFallbacks"),
            Problem::MissingStyleFallback {
                style: s("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11"),
            },
        ),
        (s("/core/authors/0/name"), Problem::EmptyAuthorName {}),
        (s("/core/ccli"), Problem::InvalidCcli { value: s("12-34") }),
        (s("/core/tempo"), Problem::InvalidTempo { value: s("0") }),
        (
            s("/content/language"),
            Problem::InvalidLanguage {
                value: s("english"),
            },
        ),
        (
            s("/content/sections/0/slides/0/0"),
            Problem::UnrecognisedChord { chord: s("N.C.") },
        ),
        (
            s("/content/sections/0/slides/0/1/0/color"),
            Problem::InvalidColour { value: s("red") },
        ),
        (
            s("/content/sections/0/slides/0/1/0/size"),
            Problem::InvalidSize { value: s("-1") },
        ),
        (
            s("/content/sections/0/slides/0/1/1"),
            Problem::EmptyChord {},
        ),
        (
            s("/content/sections/0/slides/0/1/2"),
            Problem::UnrecognisedChord { chord: s("Q") },
        ),
        (s("/content/sections/0/slides/0/2"), Problem::EmptyRuns {}),
        (
            s("/content/sections/1/id"),
            Problem::DuplicateSectionId { id: s("v1") },
        ),
        (
            s("/content/sections/1/type"),
            Problem::UnknownSectionType {
                section_type: s("rap"),
            },
        ),
        (
            s("/content/sections/1/slides"),
            Problem::EmptySection { id: s("v1") },
        ),
        (
            s("/content/sections/2/id"),
            Problem::InvalidSectionId { id: s("bad id") },
        ),
        (
            s("/content/sections/2/slides/0/0/0"),
            Problem::RunTextAndChord {},
        ),
        (
            s("/content/variations/0/name"),
            Problem::EmptyVariationName { id: s("a") },
        ),
        (
            s("/content/variations/0/order/1"),
            Problem::UnknownSectionInOrder {
                variation: s("a"),
                section: s("nope"),
            },
        ),
        (
            s("/content/variations/0/overrides/gone"),
            Problem::UnknownSectionInOverride {
                variation: s("a"),
                section: s("gone"),
            },
        ),
        (
            s("/content/variations/0/key"),
            Problem::KeyModeMismatch {
                variation: s("a"),
                key: s("A"),
                song_key: s("Gm"),
            },
        ),
        (
            s("/content/variations/0/languages"),
            Problem::TooManyLanguages {
                variation: s("a"),
                count: 3,
            },
        ),
        (
            s("/content/variations/0/languages/1"),
            Problem::DuplicateLanguage {
                variation: s("a"),
                language: s("EN"),
            },
        ),
        (
            s("/content/variations/1/id"),
            Problem::DuplicateVariationId { id: s("a") },
        ),
        (
            s("/content/variations/1/order"),
            Problem::EmptyOrder { variation: s("a") },
        ),
        (
            s("/content/variations/1/key"),
            Problem::InvalidKey { value: s("X") },
        ),
        (
            s("/content/translations/es"),
            Problem::DuplicateTranslation { language: s("es") },
        ),
        (
            s("/content/translations/e_s"),
            Problem::InvalidLanguage { value: s("e_s") },
        ),
        (
            s("/content/translations/es/zz"),
            Problem::UnknownSectionInTranslation {
                language: s("es"),
                section: s("zz"),
            },
        ),
    ];
    for item in &expected {
        assert!(found.contains(item), "missing {item:?}\nfound {found:#?}");
    }
    for item in &found {
        assert!(expected.contains(item), "unexpected {item:?}");
    }
}

#[test]
fn severities() {
    assert_eq!(
        Problem::UnrecognisedChord { chord: s("x") }.severity(),
        Severity::Warning
    );
    assert_eq!(
        Problem::DuplicateSectionId { id: s("x") }.severity(),
        Severity::Error
    );
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c02","kind":"song",
        "title":"Only warnings","content":{"sections":[{"id":"v1","type":"verse","slides":[["[x2]"]]}],
        "variations":[{"id":"d","name":"D","key":"A"}]}}"#,
    );
    assert_eq!(
        found,
        [
            (
                s("/content/sections/0/slides/0/0"),
                Problem::UnrecognisedChord { chord: s("x2") }
            ),
            (
                s("/content/variations/0/key"),
                Problem::VariationKeyWithoutSongKey { variation: s("d") }
            ),
        ]
    );
}

#[test]
fn a_styles_weight_and_spacing_are_kept_and_checked() {
    let good = r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c05","kind":"style",
        "title":"Spaced","content":{"marks":{"weight":300,"letterSpacing":-0.02,"lineHeight":1.4,"caps":"small"}}}"#;
    assert_eq!(problems(good), []);
    let item = opal_model::Item::from_slice(good.as_bytes()).unwrap().item;
    let written = item.to_canonical_string();
    for kept in [
        r#""weight":300"#,
        r#""letterSpacing":-0.02"#,
        r#""lineHeight":1.4"#,
    ] {
        assert!(
            written.replace([' ', '\n'], "").contains(kept),
            "{kept} isn't kept"
        );
    }
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c06","kind":"style",
        "title":"Bad","content":{"marks":{"weight":1200,"lineHeight":0}}}"#,
    );
    assert_eq!(
        found,
        [
            (
                s("/content/marks/weight"),
                Problem::MarkOutOfRange {
                    mark: s("weight"),
                    value: s("1200")
                }
            ),
            (
                s("/content/marks/lineHeight"),
                Problem::MarkOutOfRange {
                    mark: s("lineHeight"),
                    value: s("0")
                }
            ),
        ]
    );
}

#[test]
fn style_items_and_unknown_kinds() {
    let found = problems(
        r##"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c03","kind":"style",
        "title":"Bad","content":{"marks":{"highlight":"#12345","size":0}}}"##,
    );
    assert_eq!(
        found,
        [
            (
                s("/content/marks/highlight"),
                Problem::InvalidColour { value: s("#12345") }
            ),
            (
                s("/content/marks/size"),
                Problem::InvalidSize { value: s("0") }
            ),
        ]
    );
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c04","kind":"hologram","title":"H"}"#,
    );
    assert_eq!(
        found,
        [(
            s("/kind"),
            Problem::UnknownKind {
                kind: s("hologram")
            }
        )]
    );
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c05","kind":"web","title":"M","content":{"url":"https://example.org"}}"#,
    );
    assert_eq!(found, []);
    let found = problems(
        r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c06","kind":"web","title":"M","content":{"url":"javascript:alert(1)"}}"#,
    );
    assert_eq!(
        found,
        [(
            s("/content/url"),
            Problem::InvalidWebUrl {
                value: s("javascript:alert(1)")
            }
        )]
    );
}

#[test]
fn media_and_live_feeds() {
    let asset = format!("blake3:{}", "d".repeat(64));
    let media = |content: &str, assets: &str| {
        problems(&format!(
            r#"{{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c06","kind":"media","title":"M","content":{content},"assets":{assets}}}"#
        ))
    };
    let listed = format!(
        r#"[{{"path":"media/M.mp4","blake3":"{}"}}]"#,
        "d".repeat(64)
    );
    assert_eq!(
        media(
            &format!(r#"{{"type":"video","asset":"{asset}","loop":true}}"#),
            &listed
        ),
        []
    );
    let found = media(
        &format!(r#"{{"type":"hologram","asset":"{asset}","start":5,"end":2,"volume":2}}"#),
        "[]",
    );
    let seen: Vec<&Problem> = found.iter().map(|(_, p)| p).collect();
    assert!(seen.contains(&&Problem::UnknownMediaType {
        value: s("hologram")
    }));
    assert!(seen.contains(&&Problem::AssetNotListed {
        value: asset.clone()
    }));
    assert!(seen.contains(&&Problem::InvalidMediaTimes {}));
    assert!(seen.contains(&&Problem::InvalidVolume {}));

    let feed = |content: &str| {
        problems(&format!(
            r#"{{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c07","kind":"camera","title":"C","content":{content}}}"#
        ))
    };
    assert_eq!(feed(r#"{"device":"Studio Camera"}"#), []);
    assert_eq!(feed(r#"{"url":"srt://10.0.0.5:9000"}"#), []);
    assert_eq!(feed("{}"), [(s("/content"), Problem::LiveFeedSource {})]);
    assert_eq!(feed(r#"{"ndi":"STUDIO-PC (Camera 1)"}"#), []);
    assert_eq!(
        feed(r#"{"ndi":"STUDIO-PC (Camera 1)","device":"Studio Camera"}"#),
        [(s("/content"), Problem::LiveFeedSource {})]
    );
    assert_eq!(
        feed(r#"{"ndi":" "}"#),
        [(s("/content"), Problem::LiveFeedSource {})]
    );
    assert_eq!(
        feed(r#"{"url":"file:///etc/passwd"}"#),
        [(
            s("/content/url"),
            Problem::InvalidStreamUrl {
                value: s("file:///etc/passwd")
            }
        )]
    );
}

#[test]
fn manifests_and_metadata() {
    let manifest = LibraryManifest::from_slice(
        br#"{"format":"opal-library","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c10","name":"L",
        "fields":[{"key":"org.x:campus","label":"Campus","type":"choice","choices":["North"],"kinds":["song"]},
                  {"key":"org.x:campus","label":"","type":"choice"},
                  {"key":"bad","label":"B","type":"colour"},
                  {"key":"org.x:when","label":"When","type":"date"},
                  {"key":"org.x:tags","label":"Tags","type":"tags"},
                  {"key":"org.x:count","label":"Count","type":"number"}]}"#,
    )
    .unwrap()
    .manifest;
    let found: Vec<_> = validate_manifest(&manifest)
        .into_iter()
        .map(|issue| (issue.path, issue.problem))
        .collect();
    assert_eq!(
        found,
        [
            (
                s("/fields/1/key"),
                Problem::DuplicateFieldKey {
                    key: s("org.x:campus")
                }
            ),
            (
                s("/fields/1/label"),
                Problem::EmptyFieldLabel {
                    key: s("org.x:campus")
                }
            ),
            (
                s("/fields/1/choices"),
                Problem::ChoiceWithoutChoices {
                    key: s("org.x:campus")
                }
            ),
            (
                s("/fields/2/key"),
                Problem::InvalidMetadataKey { key: s("bad") }
            ),
            (
                s("/fields/2/type"),
                Problem::UnknownFieldType {
                    key: s("bad"),
                    field_type: s("colour")
                }
            ),
        ]
    );

    let item = Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c11","kind":"slides",
        "title":"S","metadata":{"org.x:campus":"East","org.x:when":"2026-13-01","org.x:tags":["a",1],
        "org.x:count":3,"org.x:undeclared":{"any":"thing"}}}"#,
    )
    .unwrap()
    .item;
    let found: Vec<_> = validate_item_in(&item, &manifest)
        .into_iter()
        .map(|issue| (issue.path, issue.problem))
        .collect();
    assert_eq!(
        found,
        [
            (
                s("/metadata/org.x:campus"),
                Problem::MetadataNotForKind {
                    key: s("org.x:campus"),
                    kind: s("slides")
                }
            ),
            (
                s("/metadata/org.x:campus"),
                Problem::MetadataTypeMismatch {
                    key: s("org.x:campus"),
                    expected: s("choice")
                }
            ),
            (
                s("/metadata/org.x:tags"),
                Problem::MetadataTypeMismatch {
                    key: s("org.x:tags"),
                    expected: s("tags")
                }
            ),
            (
                s("/metadata/org.x:when"),
                Problem::MetadataTypeMismatch {
                    key: s("org.x:when"),
                    expected: s("date")
                }
            ),
        ]
    );
    assert!(has_errors(&validate_item_in(&item, &manifest)));
}

#[test]
fn issues_print_their_path() {
    let item = Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7c12","kind":"slides","title":""}"#,
    )
    .unwrap()
    .item;
    let issues = validate_item(&item);
    assert_eq!(issues[0].to_string(), "/title: the title is empty");
    assert_eq!(issues[0].problem.fluent_id(), "library-problem-empty-title");
}
