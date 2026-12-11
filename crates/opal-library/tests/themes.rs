//! Which theme an item is shown with, and the library's default and Bible
//! themes saved in its manifest.

use crate::support;

use opal_model::theme::{LibraryThemes, ThemeSource};
use opal_model::{Item, ItemId, ThemeRef};
use support::{Fixture, song};

const LIGHT: &[u8] = include_bytes!("../../../schemas/examples/opal-light.opal");
const DARK: &[u8] = include_bytes!("../../../schemas/examples/opal-dark.opal");

fn example(bytes: &[u8]) -> Item {
    Item::from_slice(bytes).unwrap().item
}

#[test]
fn the_theme_rule_picks_the_item_then_the_library_default() {
    let fixture = Fixture::new("theme-rule");
    let mut library = fixture.create();
    let light = example(LIGHT);
    let dark = example(DARK);
    library.save_item(light.clone()).unwrap();
    library.save_item(dark.clone()).unwrap();

    // No default and no theme of its own: Opal's built-in theme.
    let plain = song("Plain", "Words");
    let (theme, choice) = library.theme_for(&plain, false, None);
    assert!(theme.is_none());
    assert_eq!(choice.source, ThemeSource::Builtin);

    // The library's default.
    library
        .set_themes(LibraryThemes {
            default: Some(light.id),
            ..LibraryThemes::default()
        })
        .unwrap();
    let (theme, choice) = library.theme_for(&plain, false, None);
    assert_eq!(theme.map(|d| d.id), Some(light.id));
    assert_eq!(choice.source, ThemeSource::Default);

    // The item's own theme wins.
    let mut own = song("Own", "Words");
    own.theme = Some(ThemeRef {
        theme: Some(dark.id),
        ..ThemeRef::default()
    });
    let (theme, choice) = library.theme_for(&own, false, None);
    assert_eq!(theme.map(|d| d.id), Some(dark.id));
    assert_eq!(choice.source, ThemeSource::Item);

    // A theme the library does not have is skipped, and reported.
    let mut missing = song("Missing", "Words");
    let gone = ItemId::generate();
    missing.theme = Some(ThemeRef {
        theme: Some(gone),
        ..ThemeRef::default()
    });
    let (theme, choice) = library.theme_for(&missing, false, None);
    assert_eq!(theme.map(|d| d.id), Some(light.id));
    assert_eq!(choice.missing, [(ThemeSource::Item, gone)]);

    // Something that is not a theme is never used as one.
    library
        .set_themes(LibraryThemes {
            default: Some(plain.id),
            ..LibraryThemes::default()
        })
        .unwrap();
    library.save_item(plain.clone()).unwrap();
    assert!(library.theme_for(&plain, false, None).0.is_none());
}

#[test]
fn default_and_bible_themes_are_saved_in_the_manifest() {
    let fixture = Fixture::new("theme-manifest");
    let mut library = fixture.create();
    let light = example(LIGHT);
    let dark = example(DARK);
    library.save_item(light.clone()).unwrap();
    library.save_item(dark.clone()).unwrap();
    library
        .set_themes(LibraryThemes {
            default: Some(light.id),
            bible: Some(dark.id),
            ..LibraryThemes::default()
        })
        .unwrap();
    drop(library);

    let (library, _) = fixture.open();
    assert_eq!(library.manifest().themes.default, Some(light.id));
    assert_eq!(library.manifest().themes.bible, Some(dark.id));
    // Scripture uses the Bible theme; songs the default.
    let passage = song("Psalm 23", "The Lord is my shepherd");
    assert_eq!(
        library.theme_for(&passage, true, None).0.map(|d| d.id),
        Some(dark.id)
    );
    assert_eq!(
        library.theme_for(&passage, false, None).0.map(|d| d.id),
        Some(light.id)
    );
}
