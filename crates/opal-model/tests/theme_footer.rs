//! Which theme a song is laid out with, and what its copyright footer
//! shows.

use crate::support;

use opal_model::Item;
use opal_model::theme::{Canvas, Target, Theme, lay_out};

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

#[test]
fn the_laid_out_theme_says_which_rule_picked_it() {
    use opal_model::theme::{LibraryThemes, ThemeRule, ThemeSource};
    let dark = example("opal-dark.opal");
    let manifest = opal_model::LibraryManifest::from_slice(
        &std::fs::read(support::repo().join("schemas/examples/library.opal-library")).unwrap(),
    )
    .unwrap()
    .manifest;
    assert_eq!(manifest.themes.default, Some(dark.id));
    // A song with no theme of its own, in a service with none: the
    // library's default.
    let mut song = example("amazing-grace.opal");
    song.theme = None;
    let rule = ThemeRule::library(&manifest.themes);
    let choice = rule.choose(None, false, |id| *id == dark.id);
    assert_eq!(choice.source, ThemeSource::Default);
    let theme = Theme::from_item(&dark).unwrap().picked_by(choice.source);
    let r = lay_out(theme, &Target::item(&song), &Canvas::new(1920.0, 1080.0));
    assert_eq!(
        (r.source, r.title.as_str()),
        (ThemeSource::Default, "Opal Dark")
    );
    assert!(LibraryThemes::default().is_empty());
}

#[test]
fn copyright_placeholders_show_the_footer() {
    use opal_model::theme::layout::LayerContent;
    use opal_model::theme::{FooterText, Placeholder};
    let dark = example("opal-dark.opal");
    let mut song = example("amazing-grace.opal");
    if let opal_model::Body::Song { core, .. } = &mut song.body {
        core.ccli = Some("22025".into());
    }
    song.theme = Some(opal_model::ThemeRef {
        overrides: serde_json::from_str(r#"{"master": "title"}"#).unwrap(),
        ..Default::default()
    });
    let target = Target::item(&song).with_ccli_licence(Some(" 123456 "));
    let r = lay_out(
        Theme::from_item(&dark).unwrap(),
        &target,
        &Canvas::new(1920.0, 1080.0),
    );
    let layer = r.placeholder(&Placeholder::Copyright).unwrap();
    let LayerContent::Text(text) = &layer.content else {
        panic!("not text")
    };
    let Some(FooterText::Default(footer)) = &text.footer else {
        panic!("no footer: {:?}", text.footer)
    };
    assert_eq!(
        footer.fill("CCLI song {ccli} · CCLI licence {licence}"),
        ["CCLI song 22025 · CCLI licence 123456"]
    );
    // A template on the placeholder replaces the standard wording.
    let mut templated = song.clone();
    templated.theme = Some(opal_model::ThemeRef {
        overrides: serde_json::from_str(
            r#"{"master": "title", "layers": {"copyright": {"text": "{title} · {copyright}\nLicence {licence}"}}}"#,
        )
        .unwrap(),
        ..Default::default()
    });
    let r = lay_out(
        Theme::from_item(&dark).unwrap(),
        &Target::item(&templated),
        &Canvas::new(1920.0, 1080.0),
    );
    let LayerContent::Text(text) = &r.placeholder(&Placeholder::Copyright).unwrap().content else {
        panic!()
    };
    // No licence number was given, so its line is left out.
    assert_eq!(
        text.footer,
        Some(FooterText::Template(vec![
            "Amazing Grace · Public domain".into()
        ]))
    );
}
