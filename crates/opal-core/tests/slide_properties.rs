//! How slides look, changed in the song and slides editor: the core passes
//! `editor.change_slide` and `editor.reset_slide` to the editor for the item
//! open in it, and an item with changes for the whole item, a section and a
//! slide is saved and read back unchanged, with the slide's change beating
//! the section's, the section's beating the item's and the item's beating
//! the theme.

use opal_api::{
    AddSongFromText, ApiError, ChangeSlide, CreateLibrary, EditorRequest, Event, GetItem,
    OpenEditor, ResetGroup, ResetSlide, ResetThemeGroup, SaveItem, SlideGroup, SlideScope,
    ThemeGroup,
};
use opal_core::CoreBuilder;
use opal_model::theme::item_edit::{Scope, change_overrides, clear_overrides};
use opal_model::theme::layout::LayerContent;
use opal_model::theme::{Canvas, Target, Theme, default_starter, lay_out};
use opal_model::{Item, SectionId};
use serde_json::{Value, json};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "opal-core-slide-properties-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A core with a new library holding one song of made-up words, and the
/// song's id.
async fn core_with_song(dir: &std::path::Path) -> (opal_core::CoreHandle, String) {
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .settings_file(dir.join("settings.json"))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.join("library").to_string_lossy().into_owned(),
        name: "Slides".into(),
    })
    .await
    .unwrap();
    let added = core
        .dispatch(AddSongFromText {
            text: "Verse 1\nAmber river morning\n\nQuiet harbour evening\n\nChorus\nSilver window open"
                .into(),
            title: Some("Sample".into()),
        })
        .await
        .unwrap();
    let id = added
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a song was added");
    (core, id)
}

async fn item(core: &opal_core::CoreHandle, id: &str) -> Item {
    let details = core.ask(GetItem { id: id.into() }).await.unwrap();
    Item::from_slice(&serde_json::to_vec(&details.item).unwrap())
        .unwrap()
        .item
}

#[tokio::test]
async fn slide_changes_go_to_the_item_open_in_the_editor() {
    let dir = temp_dir("requests");
    let (core, id) = core_with_song(&dir).await;

    let change = ChangeSlide {
        apply_to: SlideScope::Section,
        changes: json!({"words": {"opacity": 0.5}}),
        section: None,
        slide: None,
    };
    let error = core.dispatch(change.clone()).await;
    assert!(matches!(error, Err(ApiError::NothingInEditor)), "{error:?}");

    core.dispatch(OpenEditor {
        id: id.clone(),
        entry: None,
    })
    .await
    .unwrap();
    let receipt = core.dispatch(change).await.unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id: id.clone(),
            request: EditorRequest::ChangeSlide {
                scope: SlideScope::Section,
                changes: json!({"words": {"opacity": 0.5}}),
                section: None,
                slide: None,
            },
        }]
    );

    let receipt = core
        .dispatch(ResetSlide {
            apply_to: SlideScope::Slide,
            section: Some("v1".into()),
            slide: Some(1),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id,
            request: EditorRequest::ResetSlide {
                scope: SlideScope::Slide,
                section: Some("v1".into()),
                slide: Some(1),
            },
        }]
    );

    let error = core
        .dispatch(ChangeSlide {
            apply_to: SlideScope::Item,
            changes: json!("bigger"),
            section: None,
            slide: None,
        })
        .await;
    assert!(
        matches!(error, Err(ApiError::InvalidArguments { .. })),
        "{error:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn restoring_a_group_goes_to_the_editor() {
    let dir = temp_dir("restore-groups");
    let (core, id) = core_with_song(&dir).await;

    let reset = ResetGroup {
        apply_to: SlideScope::Section,
        group: SlideGroup::Typography,
        section: Some("v1".into()),
        slide: None,
    };
    let error = core.dispatch(reset.clone()).await;
    assert!(matches!(error, Err(ApiError::NothingInEditor)), "{error:?}");
    let error = core
        .dispatch(ResetThemeGroup {
            group: ThemeGroup::Shadow,
            layer: None,
        })
        .await;
    assert!(matches!(error, Err(ApiError::NothingInEditor)), "{error:?}");

    core.dispatch(OpenEditor {
        id: id.clone(),
        entry: None,
    })
    .await
    .unwrap();
    let receipt = core.dispatch(reset).await.unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id: id.clone(),
            request: EditorRequest::ResetGroup {
                scope: SlideScope::Section,
                group: SlideGroup::Typography,
                section: Some("v1".into()),
                slide: None,
            },
        }]
    );

    let receipt = core
        .dispatch(ResetThemeGroup {
            group: ThemeGroup::Font,
            layer: Some("lyrics".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id,
            request: EditorRequest::ResetThemeGroup {
                group: ThemeGroup::Font,
                layer: Some("lyrics".into()),
            },
        }]
    );
    let error = core
        .dispatch(ResetThemeGroup {
            group: ThemeGroup::Font,
            layer: Some(" ".into()),
        })
        .await;
    assert!(
        matches!(error, Err(ApiError::InvalidArguments { .. })),
        "{error:?}"
    );

    // The groups are named as the schema says.
    let args = serde_json::to_value(ResetGroup {
        apply_to: SlideScope::Slide,
        group: SlideGroup::TextBox,
        section: None,
        slide: None,
    })
    .unwrap();
    assert_eq!(args["group"], "text_box");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the words of slide `index` of `section` look like with Evening:
/// their size in pixels on a 1080p screen, and their opacity.
fn words(item: &Item, section: &str, index: usize) -> (f64, f64) {
    let theme = default_starter();
    let section = SectionId::from(section);
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(item).slide(&section, index),
        &Canvas::new(1920.0, 1080.0),
    );
    let lyrics = resolved.layer(&"lyrics".into()).unwrap();
    let LayerContent::Text(text) = &lyrics.content else {
        panic!("the words are text");
    };
    (text.format.size, lyrics.opacity)
}

fn change(points: Option<f64>, opacity: Option<f64>) -> Value {
    let mut lyrics = json!({});
    if let Some(points) = points {
        lyrics["format"] = json!({"size": points / 1080.0});
    }
    if let Some(opacity) = opacity {
        lyrics["opacity"] = json!(opacity);
    }
    json!({"layers": {"lyrics": lyrics}})
}

#[tokio::test]
async fn every_scope_is_saved_and_read_back_and_the_narrowest_wins() {
    let dir = temp_dir("saved");
    let (core, id) = core_with_song(&dir).await;
    let mut song = item(&core, &id).await;
    let theme_points = words(&song, "v1", 0).0;

    change_overrides(&mut song, &Scope::Item, &change(Some(50.0), Some(0.9))).unwrap();
    change_overrides(
        &mut song,
        &Scope::Section("v1".into()),
        &change(Some(60.0), None),
    )
    .unwrap();
    change_overrides(
        &mut song,
        &Scope::Slide {
            section: "v1".into(),
            index: 1,
        },
        &change(Some(70.0), Some(0.4)),
    )
    .unwrap();
    let value: Value = serde_json::from_str(&song.to_canonical_string()).unwrap();
    core.dispatch(SaveItem { item: value }).await.unwrap();

    let saved = item(&core, &id).await;
    assert_eq!(
        saved.theme, song.theme,
        "the changes came back as they went"
    );
    let near =
        |(a, b): (f64, f64), (c, d): (f64, f64)| (a - c).abs() < 1e-6 && (b - d).abs() < 1e-9;
    assert!(near(words(&saved, "v1", 1), (70.0, 0.4)), "the slide's own");
    assert!(
        near(words(&saved, "v1", 0), (60.0, 0.9)),
        "the section's size, the item's opacity"
    );
    assert!(near(words(&saved, "c", 0), (50.0, 0.9)), "the item's");

    // Reset, saved and read back again: the theme shows through.
    let mut reset = saved;
    clear_overrides(&mut reset, &Scope::Item);
    let value: Value = serde_json::from_str(&reset.to_canonical_string()).unwrap();
    core.dispatch(SaveItem { item: value }).await.unwrap();
    let saved = item(&core, &id).await;
    assert_eq!(saved.theme, None);
    assert!(
        near(words(&saved, "v1", 1), (theme_points, 1.0)),
        "the theme's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The part of a video the whole item plays (its start and end) goes to
/// the editor like any other change, is saved and read back, and goes
/// again when cleared (as undo and Reset do).
#[tokio::test]
async fn a_video_backgrounds_part_is_saved_and_cleared() {
    let dir = temp_dir("video-part");
    let (core, id) = core_with_song(&dir).await;
    core.dispatch(OpenEditor {
        id: id.clone(),
        entry: None,
    })
    .await
    .unwrap();
    let part = json!({"background": {"start": 3.0, "end": 9.5}});
    let receipt = core
        .dispatch(ChangeSlide {
            apply_to: SlideScope::Item,
            changes: part.clone(),
            section: None,
            slide: None,
        })
        .await
        .unwrap();
    assert!(matches!(
        &receipt.events[..],
        [Event::EditorRequested {
            request: EditorRequest::ChangeSlide { changes, .. },
            ..
        }] if *changes == part
    ));

    let mut song = item(&core, &id).await;
    let before = song.theme.clone();
    change_overrides(&mut song, &Scope::Item, &part).unwrap();
    let value: Value = serde_json::from_str(&song.to_canonical_string()).unwrap();
    core.dispatch(SaveItem { item: value }).await.unwrap();
    let saved = item(&core, &id).await;
    let background = saved
        .theme
        .as_ref()
        .and_then(|t| t.overrides.background.as_ref())
        .expect("the item's background change");
    assert_eq!((background.start, background.end), (Some(3.0), Some(9.5)));

    // Cleared again: nothing is left of it.
    let mut cleared = saved;
    change_overrides(
        &mut cleared,
        &Scope::Item,
        &json!({"background": {"start": null, "end": null}}),
    )
    .unwrap();
    let value: Value = serde_json::from_str(&cleared.to_canonical_string()).unwrap();
    core.dispatch(SaveItem { item: value }).await.unwrap();
    assert_eq!(item(&core, &id).await.theme, before);
    let _ = std::fs::remove_dir_all(&dir);
}
