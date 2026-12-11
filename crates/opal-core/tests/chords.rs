//! Chords through the core: the chord settings (`settings.set_chords`,
//! `editor.toggle_chords`), kept in the settings file, and the editor's
//! requests (`editor.transpose_up`, `editor.insert_copyright`) passed to
//! the editor for the item open in it.

use opal_api::{
    AddSongFromText, ApiError, ChordNotation, ChordSettings, CreateLibrary, EditorRequest, Event,
    GetSettings, InsertCopyright, OpenEditor, SetChords, ToggleEditorChords, TransposeDown,
    TransposeUp,
};
use opal_core::CoreBuilder;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("opal-core-chords-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn chord_settings_are_kept() {
    let dir = temp_dir("settings");
    let file = dir.join("settings.json");
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .settings_file(&file)
        .spawn();

    let receipt = core
        .dispatch(SetChords {
            notation: Some(ChordNotation::German),
            show_in_editor: None,
        })
        .await
        .unwrap();
    let german = ChordSettings {
        notation: ChordNotation::German,
        hidden_in_editor: false,
    };
    assert_eq!(receipt.events, [Event::ChordsChanged { chords: german }]);

    let receipt = core.dispatch(ToggleEditorChords {}).await.unwrap();
    let hidden = ChordSettings {
        hidden_in_editor: true,
        ..german
    };
    assert_eq!(receipt.events, [Event::ChordsChanged { chords: hidden }]);
    assert_eq!(core.ask(GetSettings {}).await.unwrap().chords, hidden);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("\"german\""), "{saved}");

    // Nothing changing announces nothing.
    let receipt = core
        .dispatch(SetChords {
            notation: Some(ChordNotation::German),
            show_in_editor: Some(false),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);

    // A new core reads them back.
    drop(core);
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .settings_file(&file)
        .spawn();
    assert_eq!(core.ask(GetSettings {}).await.unwrap().chords, hidden);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn editor_requests_go_to_the_item_open_in_the_editor() {
    let dir = temp_dir("editor");
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();

    let error = core.dispatch(TransposeUp { arrangement: None }).await;
    assert!(matches!(error, Err(ApiError::NothingInEditor)), "{error:?}");

    core.dispatch(CreateLibrary {
        path: dir.join("library").to_string_lossy().into_owned(),
        name: "Chords".into(),
    })
    .await
    .unwrap();
    let added = core
        .dispatch(AddSongFromText {
            text: "Verse 1\nAmazing [G]grace".into(),
            title: Some("Amazing Grace".into()),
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
    core.dispatch(OpenEditor {
        id: id.clone(),
        entry: None,
    })
    .await
    .unwrap();

    let receipt = core
        .dispatch(TransposeDown {
            arrangement: Some("band".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id: id.clone(),
            request: EditorRequest::Transpose {
                semitones: -1,
                arrangement: Some("band".into()),
            },
        }]
    );
    let receipt = core.dispatch(InsertCopyright {}).await.unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorRequested {
            id,
            request: EditorRequest::InsertCopyright,
        }]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
