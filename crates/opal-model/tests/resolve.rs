//! Variation resolution: order, repeats, omissions, overrides, keys and
//! languages.

use crate::support;

use opal_model::resolve::ResolveError;
use opal_model::{
    Item, LanguageChoice, LanguageTag, Line, ResolvedVariation, TextSource, VariationId,
};

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

fn resolve(
    item: &Item,
    variation: Option<&str>,
    languages: Option<&LanguageChoice>,
) -> ResolvedVariation {
    item.resolve(variation.map(VariationId::from).as_ref(), languages)
        .unwrap()
}

fn text(line: &Line) -> String {
    match line {
        Line::Text(text) => text.clone(),
        other => format!("{other:?}"),
    }
}

fn first_lines(resolved: &ResolvedVariation) -> Vec<String> {
    resolved
        .slides
        .iter()
        .map(|slide| text(&slide.primary.lines[0]))
        .collect()
}

fn lang(tag: &str) -> LanguageTag {
    LanguageTag::from(tag)
}

#[test]
fn the_default_variation_is_the_first() {
    let song = example("amazing-grace.opal");
    let resolved = resolve(&song, None, None);
    assert_eq!(resolved.variation, Some(VariationId::from("default")));
    assert_eq!(resolved.key.unwrap().to_string(), "G");
    assert!(!resolved.transposed);
    let sections: Vec<_> = resolved
        .slides
        .iter()
        .map(|s| (s.section.as_str(), s.slide_index))
        .collect();
    assert_eq!(sections, [("v1", 0), ("v1", 1), ("v2", 0)]);
    let first = &resolved.slides[0];
    assert_eq!(first.slide_count, 2);
    assert_eq!(first.label.as_deref(), Some("Verse 1"));
    assert_eq!(first.primary.source, TextSource::Original);
    assert!(first.secondary.is_none());
}

#[test]
fn repeats_transposition_and_two_languages() {
    let song = example("amazing-grace.opal");
    let resolved = resolve(&song, Some("youth"), None);
    assert!(resolved.transposed);
    assert_eq!(resolved.key.unwrap().to_string(), "A");
    let order: Vec<_> = resolved
        .slides
        .iter()
        .map(|s| (s.section.as_str(), s.position, s.occurrence, s.slide_index))
        .collect();
    assert_eq!(
        order,
        [
            ("v1", 0, 0, 0),
            ("v1", 0, 0, 1),
            ("v2", 1, 0, 0),
            ("v1", 2, 1, 0),
            ("v1", 2, 1, 1)
        ]
    );
    let first = &resolved.slides[0];
    assert_eq!(
        text(&first.primary.lines[0]),
        "Amazing [A]grace, how [D]sweet the [A]sound"
    );
    assert_eq!(first.primary.language, Some(lang("en")));
    let secondary = first.secondary.as_ref().unwrap();
    assert_eq!(secondary.source, TextSource::Translation);
    assert_eq!(text(&secondary.lines[0]), "Sublime [A]gracia del [D]Señor");
    // The translation has one slide where the original has two.
    assert_eq!(resolved.slides[1].secondary.as_ref().unwrap().lines, []);
    // Verse 2 has no Spanish, and showing the English twice would be silly.
    assert!(resolved.slides[2].secondary.is_none());
    // Runs are transposed too.
    let Line::Runs(runs) = &resolved.slides[1].primary.lines[1] else {
        panic!("runs expected")
    };
    assert_eq!(runs[1].body, opal_model::RunBody::Chord("E".into()));
}

#[test]
fn overrides_replace_the_original_text() {
    let song = example("amazing-grace.opal");
    let resolved = resolve(&song, Some("short"), None);
    assert_eq!(resolved.slides.len(), 1);
    assert_eq!(resolved.slides[0].primary.source, TextSource::Override);
    assert_eq!(
        text(&resolved.slides[0].primary.lines[1]),
        "That saved a [D]soul like me"
    );
}

#[test]
fn a_missing_translation_falls_back_to_the_original() {
    let song = example("amazing-grace.opal");
    let resolved = resolve(&song, None, Some(&LanguageChoice::one(lang("ES"))));
    let sources: Vec<_> = resolved.slides.iter().map(|s| s.primary.source).collect();
    assert_eq!(sources, [TextSource::Translation, TextSource::Fallback]);
    assert_eq!(
        first_lines(&resolved),
        [
            "Sublime [G]gracia del [C]Señor",
            "'Twas [G]grace that taught my [C]heart to [G]fear"
        ]
    );
    // The original language asked for by name is the original.
    let english = resolve(&song, None, Some(&LanguageChoice::one(lang("en"))));
    assert!(
        english
            .slides
            .iter()
            .all(|s| s.primary.source == TextSource::Original)
    );
    // Spanish first with English second shows both.
    let both = resolve(
        &song,
        None,
        Some(&LanguageChoice::two(lang("es"), lang("en"))),
    );
    let first = &both.slides[0];
    assert_eq!(first.primary.source, TextSource::Translation);
    assert_eq!(
        first.secondary.as_ref().unwrap().source,
        TextSource::Original
    );
    // Where Spanish falls back, the English second line would repeat it.
    assert!(both.slides[2].secondary.is_none());
}

#[test]
fn no_order_shows_every_section_once() {
    let song = example("be-thou-my-vision.opal");
    let resolved = resolve(&song, None, None);
    let sections: Vec<_> = resolved.slides.iter().map(|s| s.section.as_str()).collect();
    assert_eq!(sections, ["v1", "v1", "v2", "ref"]);
}

#[test]
fn transposing_to_a_flat_key() {
    let song = example("be-thou-my-vision.opal");
    let resolved = resolve(&song, Some("low"), None);
    assert_eq!(resolved.key.unwrap().to_string(), "Bb");
    assert_eq!(
        text(&resolved.slides[0].primary.lines[0]),
        "[Bb]Be Thou my [Eb]vision, O [Bb]Lord of my heart"
    );
    let Line::Runs(runs) = &resolved.slides[0].primary.lines[1] else {
        panic!("runs expected")
    };
    let chords: Vec<_> = runs
        .iter()
        .filter_map(|run| match &run.body {
            opal_model::RunBody::Chord(chord) => Some(chord.as_str()),
            opal_model::RunBody::Text(_) | opal_model::RunBody::Field(_) => None,
        })
        .collect();
    assert_eq!(chords, ["Gm", "F/A"]);
}

#[test]
fn slides_items_resolve_without_keys() {
    let slides = example("welcome.opal");
    let resolved = resolve(&slides, None, None);
    assert_eq!(resolved.key, None);
    assert_eq!(resolved.slides.len(), 5);
    assert_eq!(resolved.slides.last().unwrap().occurrence, 1);
    let short = resolve(&slides, Some("short"), None);
    assert_eq!(short.slides.len(), 1);
    let secondary = short.slides[0].secondary.as_ref().unwrap();
    assert_eq!(secondary.language, Some(lang("zh-Hans")));
    assert_eq!(text(&secondary.lines[0]), "欢迎来到教会！");
}

#[test]
fn errors() {
    let song = example("amazing-grace.opal");
    let error = song
        .resolve(Some(&VariationId::from("missing")), None)
        .unwrap_err();
    assert_eq!(
        error,
        ResolveError::UnknownVariation {
            variation: "missing".into()
        }
    );
    assert_eq!(error.fluent_id(), "library-resolve-unknown-variation");
    let style = example("emphasis.opal");
    assert!(matches!(
        style.resolve(None, None),
        Err(ResolveError::NotLyrics { .. })
    ));
}

#[test]
fn unknown_sections_in_an_order_are_skipped() {
    let mut song = example("amazing-grace.opal");
    let content = song.body.lyrics_mut().unwrap();
    content.variations[0].order = Some(vec!["v2".into(), "gone".into(), "v2".into()]);
    let resolved = resolve(&song, None, None);
    let positions: Vec<_> = resolved
        .slides
        .iter()
        .map(|s| (s.position, s.occurrence))
        .collect();
    assert_eq!(positions, [(0, 0), (2, 1)]);
}

#[test]
fn a_song_with_no_variations() {
    let mut song = example("amazing-grace.opal");
    song.body.lyrics_mut().unwrap().variations.clear();
    let resolved = resolve(&song, None, None);
    assert_eq!(resolved.variation, None);
    assert_eq!(resolved.slides.len(), 3);
}

#[test]
fn optional_breaks_are_split_points() {
    use opal_model::Line;
    let text = |t: &str| Line::Text(t.into());
    let mut song = example("welcome.opal");
    let lyrics = song.body.lyrics_mut().unwrap();
    lyrics.sections[0].slides[0] = vec![
        Line::optional_break(),
        text("One"),
        text("Two"),
        Line::optional_break(),
        Line::optional_break(),
        text("Three"),
        Line::optional_break(),
    ];
    let resolved = song.resolve(None, None).unwrap();
    let first = &resolved.slides[0].primary;
    // Breaks are taken out of the lines; the useful one is kept as a split
    // point before "Three".
    assert_eq!(first.lines, [text("One"), text("Two"), text("Three")]);
    assert_eq!(first.breaks, [2]);
    let parts = first.parts();
    assert_eq!(parts, [&first.lines[..2], &first.lines[2..]]);
    // They have no text of their own.
    assert_eq!(Line::optional_break().plain_text(), "");
    // Validation warns about the ones that do nothing.
    let pointless = opal_model::validate::validate_item(&song)
        .into_iter()
        .filter(|i| matches!(i.problem, opal_model::Problem::PointlessBreak {}))
        .count();
    assert_eq!(pointless, 3);
}
