//! Style resolution and fallback snapshots.

use crate::support;

use std::collections::BTreeMap;

use opal_model::style::{
    MarkSource, NoStyles, StyleOrigin, StyleSources, refresh_style_fallbacks, resolve_marks,
};
use opal_model::{Item, Line, MarkProperty, Marks, Run, StyleDefinition, StyleFallback, StyleId};

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

fn emphasis_id() -> StyleId {
    StyleId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11").unwrap()
}

fn library() -> BTreeMap<StyleId, StyleDefinition> {
    let mut styles = BTreeMap::new();
    for name in ["emphasis.opal", "scripture-reference.opal"] {
        let style = StyleDefinition::from_item(&example(name)).unwrap();
        styles.insert(style.id, style);
    }
    styles
}

fn styled_run() -> Run {
    let mut run = Run::text("presence");
    run.style = Some(emphasis_id());
    run.marks.color = Some("#FFFFFF".into());
    run
}

#[test]
fn the_run_wins_then_the_theme_then_the_style() {
    let styles = library();
    let mut overrides = BTreeMap::new();
    overrides.insert(
        emphasis_id(),
        Marks {
            u: Some(true),
            i: Some(false),
            color: Some("#000000".into()),
            ..Marks::default()
        },
    );
    let sources = StyleSources {
        theme_overrides: &overrides,
        library: &styles,
        fallbacks: &BTreeMap::new(),
        palette: None,
    };
    let effective = resolve_marks(&styled_run(), &sources);
    assert_eq!(
        effective.marks,
        Marks {
            i: Some(false),
            u: Some(true),
            color: Some("#FFFFFF".into()),
            ..Marks::default()
        }
    );
    assert_eq!(effective.sources[&MarkProperty::Color], MarkSource::Run);
    assert_eq!(
        effective.sources[&MarkProperty::Italic],
        MarkSource::ThemeOverride
    );
    assert_eq!(
        effective.sources[&MarkProperty::Underline],
        MarkSource::ThemeOverride
    );
    assert!(!effective.sources.contains_key(&MarkProperty::Bold));
    let style = effective.style.unwrap();
    assert_eq!(style.origin, StyleOrigin::Library);
    assert_eq!(style.name.as_deref(), Some("Emphasis"));
    assert!(style.theme_override);
}

#[test]
fn the_library_style_beats_the_fallback_without_mixing() {
    let mut styles = library();
    // The library's Emphasis no longer sets a colour.
    styles.get_mut(&emphasis_id()).unwrap().marks.marks.color = None;
    let song = example("amazing-grace.opal");
    let mut run = styled_run();
    run.marks = Marks::default();
    let sources = StyleSources {
        theme_overrides: &BTreeMap::new(),
        library: &styles,
        fallbacks: &song.style_fallbacks,
        palette: None,
    };
    let effective = resolve_marks(&run, &sources);
    assert_eq!(effective.marks.i, Some(true));
    assert_eq!(
        effective.marks.color, None,
        "the old snapshot's colour must not come back"
    );
    assert_eq!(
        effective.sources[&MarkProperty::Italic],
        MarkSource::LibraryStyle
    );
}

#[test]
fn the_fallback_is_used_when_the_library_lacks_the_style() {
    let song = example("amazing-grace.opal");
    let mut run = styled_run();
    run.marks = Marks::default();
    let sources = StyleSources {
        theme_overrides: &BTreeMap::new(),
        library: &NoStyles,
        fallbacks: &song.style_fallbacks,
        palette: None,
    };
    let effective = resolve_marks(&run, &sources);
    assert_eq!(effective.marks.color.as_deref(), Some("#F5C542"));
    assert_eq!(
        effective.sources[&MarkProperty::Color],
        MarkSource::Fallback
    );
    assert_eq!(effective.style.unwrap().origin, StyleOrigin::Fallback);

    let nothing = StyleSources {
        theme_overrides: &BTreeMap::new(),
        library: &NoStyles,
        fallbacks: &BTreeMap::new(),
        palette: None,
    };
    let effective = resolve_marks(&run, &nothing);
    assert!(effective.marks.is_empty());
    let style = effective.style.unwrap();
    assert_eq!((style.origin, style.name), (StyleOrigin::Missing, None));
    assert_eq!(resolve_marks(&Run::text("plain"), &nothing).style, None);
}

#[test]
fn refreshing_fallbacks() {
    let styles = library();
    let mut song = example("be-thou-my-vision.opal");
    // Snapshots come from the library and match what is there.
    assert!(!refresh_style_fallbacks(&mut song, &styles));

    // A changed library style refreshes the snapshot.
    let mut changed = styles.clone();
    changed.get_mut(&emphasis_id()).unwrap().marks.marks.b = Some(true);
    changed.get_mut(&emphasis_id()).unwrap().name = "Strong emphasis".into();
    assert!(refresh_style_fallbacks(&mut song, &changed));
    let snapshot = &song.style_fallbacks[&emphasis_id()];
    assert_eq!(
        (snapshot.name.as_str(), snapshot.marks.b),
        ("Strong emphasis", Some(true))
    );

    // A style the library lacks keeps its snapshot.
    let before = song.style_fallbacks.clone();
    assert!(!refresh_style_fallbacks(&mut song, &NoStyles));
    assert_eq!(song.style_fallbacks, before);

    // A style no longer used loses its snapshot; a new one gains one.
    let content = song.body.lyrics_mut().unwrap();
    content.sections.retain(|s| s.id.as_str() != "ref");
    content.sections[1].slides[0][0] = Line::Runs(vec![{
        let mut run = Run::text("new");
        run.style = Some(StyleId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a12").unwrap());
        run
    }]);
    for section in &mut content.sections {
        for slide in &mut section.slides {
            for line in slide.iter_mut() {
                if let Line::Runs(runs) = line {
                    for run in runs {
                        if run.style == Some(emphasis_id()) {
                            run.style = None;
                        }
                    }
                }
            }
        }
    }
    assert!(refresh_style_fallbacks(&mut song, &styles));
    let ids: Vec<_> = song
        .style_fallbacks
        .keys()
        .map(ToString::to_string)
        .collect();
    assert_eq!(ids, ["0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a12"]);
}

#[test]
fn snapshots_carry_unknown_marks() {
    let item = Item::from_slice(
        &std::fs::read(support::fixtures().join("unknown-fields-style.opal")).unwrap(),
    )
    .unwrap()
    .item;
    let style = StyleDefinition::from_item(&item).unwrap();
    let snapshot: StyleFallback = style.snapshot();
    assert_eq!(snapshot.name, "Glowing");
    assert_eq!(snapshot.marks.u, Some(true));
    assert!(snapshot.extra.contains_key("glow"));
}
