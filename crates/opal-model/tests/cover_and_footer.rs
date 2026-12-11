//! A song's cover slide and the computer's footer template, as layout
//! sees them: which master a cover uses, when the footer is left empty, and
//! which template a footer follows.

use opal_model::theme::layout::LayerContent;
use opal_model::theme::{
    Canvas, FooterText, Placeholder, ResolvedTheme, Target, Theme, lay_out, starters,
};
use opal_model::{Item, SectionId};

fn song() -> Item {
    Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-5747a27e00c1",
        "kind":"song","title":"Amazing Grace",
        "core":{"authors":[{"name":"John Newton","role":"words"}],"copyright":"Public domain",
                "ccli":"22025","songbooks":[{"name":"Hymns","entry":"103"}]},
        "content":{"sections":[{"id":"v1","type":"verse","slides":[["Amazing grace"]]}]}}"#,
    )
    .unwrap()
    .item
}

fn evening() -> Item {
    starters().remove(0)
}

fn footer(resolved: &ResolvedTheme) -> Option<FooterText> {
    let layer = resolved.placeholder(&Placeholder::Copyright)?;
    match &layer.content {
        LayerContent::Text(text) => text.footer.clone(),
        _ => None,
    }
}

fn lay(theme: &Item, target: &Target<'_>) -> ResolvedTheme {
    lay_out(
        Theme::from_item(theme).unwrap(),
        target,
        &Canvas::new(1920.0, 1080.0),
    )
}

#[test]
fn the_computers_template_fills_footers_without_their_own() {
    let song = song();
    let theme = evening();
    let mut target = Target::item(&song).with_ccli_licence(Some("123456"));
    target.footer = target
        .footer
        .map(|f| f.with_template(Some("{title} · {songbook}\nCCLI {ccli} · {licence}")));
    let resolved = lay(&theme, &target.slide(&SectionId::from("v1"), 0));
    assert_eq!(
        footer(&resolved),
        Some(FooterText::Template(vec![
            "Amazing Grace · Hymns 103".into(),
            "CCLI 22025 · 123456".into()
        ]))
    );
}

#[test]
fn every_song_shows_the_licence_and_nothing_else_does() {
    let theme = evening();
    let template = "CCLI song {ccli} · CCLI licence {licence}";
    let filled = |item: &Item| {
        let mut target = Target::item(item).with_ccli_licence(Some("123456"));
        target.footer = target.footer.map(|f| f.with_template(Some(template)));
        let section = SectionId::from("v1");
        footer(&lay(&theme, &target.slide(&section, 0)))
    };
    // A song without a CCLI number of its own still shows the licence.
    let mut song = song();
    if let opal_model::Body::Song { core, .. } = &mut song.body {
        core.ccli = None;
    }
    assert_eq!(
        filled(&song),
        Some(FooterText::Template(vec!["CCLI licence 123456".into()]))
    );
    // Custom slides never do.
    let slides = Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b11",
        "kind":"slides","title":"Notices",
        "content":{"sections":[{"id":"v1","type":"verse","slides":[["Morning tea after"]]}]}}"#,
    )
    .unwrap()
    .item;
    assert_eq!(filled(&slides), Some(FooterText::Template(Vec::new())));
}

#[test]
fn a_cover_slide_leaves_the_footer_to_itself_without_a_cover_master() {
    let song = song();
    let theme = evening();
    let cover = SectionId::from(opal_model::cover::SECTION);
    let resolved = lay(&theme, &Target::item(&song).slide(&cover, 0));
    assert_eq!(resolved.master.as_ref().unwrap().id.as_str(), "lyrics");
    assert!(resolved.placeholder(&Placeholder::Copyright).is_some());
    assert_eq!(footer(&resolved), None);
    // Other slides keep their footer.
    let verse = SectionId::from("v1");
    let resolved = lay(&theme, &Target::item(&song).slide(&verse, 0));
    assert!(matches!(footer(&resolved), Some(FooterText::Default(_))));
}

#[test]
fn a_theme_can_draw_covers_with_its_cover_master() {
    let song = song();
    let mut theme = evening();
    if let opal_model::Body::Theme { content, .. } = &mut theme.body {
        // The cover master first, so it must not become every slide's.
        let cover: opal_model::theme::Master = serde_json::from_value(serde_json::json!({
            "id": "cover", "name": "Cover",
            "layers": [
                {"id": "cover-title", "type": "text", "placeholder": "title"},
                {"id": "cover-footer", "type": "text", "placeholder": "copyright"}
            ]
        }))
        .unwrap();
        content.masters.insert(0, cover);
    } else {
        panic!("not a theme");
    }
    let cover = SectionId::from(opal_model::cover::SECTION);
    // The cover master wins even over a master the song names.
    let mut named = song.clone();
    named.theme = Some(opal_model::ThemeRef {
        overrides: serde_json::from_str(r#"{"master": "lyrics"}"#).unwrap(),
        ..Default::default()
    });
    let resolved = lay(&theme, &Target::item(&named).slide(&cover, 0));
    assert_eq!(resolved.master.as_ref().unwrap().id.as_str(), "cover");
    // Its footer is drawn.
    assert!(matches!(footer(&resolved), Some(FooterText::Default(_))));
    // The words use the song's master.
    let verse = SectionId::from("v1");
    let resolved = lay(&theme, &Target::item(&song).slide(&verse, 0));
    assert_eq!(resolved.master.as_ref().unwrap().id.as_str(), "lyrics");
}
