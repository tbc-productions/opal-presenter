//! The application's own settings: View › Display output
//! (`live.set_display_output`), View › Lock panels (`layout.set_locked`),
//! the general settings (`settings.set_general`) and exporting and
//! importing this computer's settings (`settings.export`,
//! `settings.check_import`, `settings.import`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    ApiError, ApplyLayoutPreset, BlankMode, BlankToDesktop, CheckSettingsImport, ClosePanel,
    EditorSplit, Event, ExportSettings, GeneralSettings, GetLayout, GetLiveState, GetSettings,
    ImportSettings, LayoutPreset, MovePanel, PanelId, ResizeSplit, SetAppearance, SetCcliLicence,
    SetDisplayOutput, SetEditorSplit, SetGeneral, SetKeepPointerOff, SetPanelsLocked,
    SetRemoteControl, SetReopen, SetShortcuts, ShowPanel, Unblank,
};
use opal_core::CoreBuilder;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-app-settings-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(opal_model::real_path::real_path(&dir).unwrap())
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn panel(id: &str) -> PanelId {
    PanelId::new(id)
}

#[tokio::test]
async fn display_output_steps_the_outputs_aside_and_back() {
    let core = CoreBuilder::new().spawn();
    let blank = || async { core.ask(GetLiveState {}).await.unwrap().blank };

    // Switching hides them, as blanking to the desktop does.
    let receipt = core
        .dispatch(SetDisplayOutput { shown: None })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::BlankChanged {
            blank: Some(BlankMode::Desktop)
        }]
    );
    // Switching again shows them.
    core.dispatch(SetDisplayOutput { shown: None })
        .await
        .unwrap();
    assert_eq!(blank().await, None);

    // Shown while blanked to black: they count as shown, and stay black.
    core.dispatch(opal_api::Blank {
        mode: BlankMode::Black,
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(SetDisplayOutput { shown: Some(true) })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    assert_eq!(blank().await, Some(BlankMode::Black));
    core.dispatch(SetDisplayOutput { shown: Some(false) })
        .await
        .unwrap();
    assert_eq!(blank().await, Some(BlankMode::Desktop));

    // Hidden by the desktop key, shown by the menu.
    core.dispatch(Unblank {}).await.unwrap();
    core.dispatch(BlankToDesktop {}).await.unwrap();
    core.dispatch(SetDisplayOutput { shown: Some(true) })
        .await
        .unwrap();
    assert_eq!(blank().await, None);
}

#[tokio::test]
async fn locked_panels_stay_where_they_are() {
    let dir = TempDir::new("lock");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    // Panels start locked; unlocked, they can be closed.
    assert!(!core.ask(GetSettings {}).await.unwrap().panels_unlocked);
    core.dispatch(SetPanelsLocked {
        locked: Some(false),
    })
    .await
    .unwrap();
    core.dispatch(ClosePanel {
        panel: panel("themes"),
    })
    .await
    .unwrap();

    let receipt = core
        .dispatch(SetPanelsLocked { locked: None })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::PanelsLockedChanged { locked: true }]
    );
    let layout = core.ask(GetLayout {}).await.unwrap();
    assert!(layout.locked);
    assert!(!core.ask(GetSettings {}).await.unwrap().panels_unlocked);

    let refused = |result: Result<opal_api::Receipt, ApiError>| {
        assert_eq!(result.unwrap_err(), ApiError::PanelsLocked);
    };
    refused(
        core.dispatch(ClosePanel {
            panel: panel("songs"),
        })
        .await,
    );
    refused(
        core.dispatch(MovePanel {
            panel: panel("songs"),
            target: opal_api::DockTarget::default(),
        })
        .await,
    );
    // Locked panels still resize: the dividers stay live.
    let split = layout.splits[0].id;
    core.dispatch(ResizeSplit {
        split,
        handle: 0,
        position: 0.3,
    })
    .await
    .unwrap();
    let resized = core.ask(GetLayout {}).await.unwrap();
    assert_ne!(resized.splits[0].weights, layout.splits[0].weights);
    // A closed panel stays closed; an open one still comes forward.
    refused(
        core.dispatch(ShowPanel {
            panel: panel("themes"),
        })
        .await,
    );
    core.dispatch(ShowPanel {
        panel: panel("songs"),
    })
    .await
    .unwrap();
    // The ready-made layouts are a deliberate choice, so they still work.
    core.dispatch(ApplyLayoutPreset {
        preset: LayoutPreset::Live.name().into(),
    })
    .await
    .unwrap();
    assert_ne!(core.ask(GetLayout {}).await.unwrap().tree, layout.tree);

    // Remembered on this computer.
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    assert!(again.ask(GetLayout {}).await.unwrap().locked);
    again
        .dispatch(SetPanelsLocked {
            locked: Some(false),
        })
        .await
        .unwrap();
    again
        .dispatch(ClosePanel {
            panel: panel("songs"),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn remote_control_starts_off_and_is_remembered() {
    let dir = TempDir::new("remote");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(!core.ask(GetSettings {}).await.unwrap().remote_control);
    let receipt = core
        .dispatch(SetRemoteControl { enabled: true })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::RemoteControlChanged { enabled: true }]
    );
    // Asking again changes nothing.
    let again = core
        .dispatch(SetRemoteControl { enabled: true })
        .await
        .unwrap();
    assert_eq!(again.events, []);
    drop(core);
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(core.ask(GetSettings {}).await.unwrap().remote_control);
}

#[tokio::test]
async fn the_pointer_is_kept_off_output_screens_until_turned_off() {
    let dir = TempDir::new("pointer");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(!core.ask(GetSettings {}).await.unwrap().pointer_free);
    let receipt = core.dispatch(SetKeepPointerOff { on: None }).await.unwrap();
    assert_eq!(receipt.events, [Event::KeepPointerOffChanged { on: false }]);
    drop(core);
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(core.ask(GetSettings {}).await.unwrap().pointer_free);
    let receipt = core
        .dispatch(SetKeepPointerOff { on: Some(true) })
        .await
        .unwrap();
    assert_eq!(receipt.events, [Event::KeepPointerOffChanged { on: true }]);
}

#[tokio::test]
async fn editor_dividers_are_remembered_and_put_back() {
    let dir = TempDir::new("splits");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .editor_splits
            .is_empty()
    );

    let receipt = core
        .dispatch(SetEditorSplit {
            divider: EditorSplit::ThemeInspector,
            width: Some(420),
        })
        .await
        .unwrap();
    let theme = BTreeMap::from([(EditorSplit::ThemeInspector, 420)]);
    assert_eq!(
        receipt.events,
        [Event::EditorSplitsChanged {
            splits: theme.clone()
        }]
    );
    // The same width again changes nothing.
    let receipt = core
        .dispatch(SetEditorSplit {
            divider: EditorSplit::ThemeInspector,
            width: Some(420),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    core.dispatch(SetEditorSplit {
        divider: EditorSplit::LibraryFolders,
        width: Some(380),
    })
    .await
    .unwrap();
    core.dispatch(SetEditorSplit {
        divider: EditorSplit::Words,
        width: Some(480),
    })
    .await
    .unwrap();

    // Widths out of range are refused, and change nothing.
    for width in [0, 99, 4001] {
        let error = core
            .dispatch(SetEditorSplit {
                divider: EditorSplit::LibraryFolders,
                width: Some(width),
            })
            .await
            .unwrap_err();
        assert!(
            matches!(error, ApiError::InvalidArguments { .. }),
            "{error:?}"
        );
    }

    // Written with snake-case names, and read back at the next start.
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        written["editor_splits"],
        serde_json::json!({"theme_inspector": 420, "words": 480, "library_folders": 380})
    );
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    let splits = again.ask(GetSettings {}).await.unwrap().editor_splits;
    assert_eq!(splits.get(&EditorSplit::Words), Some(&480));
    assert_eq!(splits.get(&EditorSplit::LibraryFolders), Some(&380));

    // Null puts a divider back; with none moved, the field is left out.
    again
        .dispatch(SetEditorSplit {
            divider: EditorSplit::Words,
            width: None,
        })
        .await
        .unwrap();
    let receipt = again
        .dispatch(SetEditorSplit {
            divider: EditorSplit::LibraryFolders,
            width: None,
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::EditorSplitsChanged { splits: theme }]
    );
    again
        .dispatch(SetEditorSplit {
            divider: EditorSplit::ThemeInspector,
            width: None,
        })
        .await
        .unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(written.get("editor_splits").is_none(), "{written}");
}

#[tokio::test]
async fn a_divider_opal_no_longer_has_is_dropped_and_the_rest_kept() {
    let dir = TempDir::new("old-splits");
    let file = dir.0.join("settings.json");
    std::fs::write(
        &file,
        serde_json::json!({
            "ccli_licence": "123456",
            "editor_splits": {"words_slides": 240, "library_folders": 400},
        })
        .to_string(),
    )
    .unwrap();
    let core = CoreBuilder::new().settings_file(&file).spawn();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.ccli_licence.as_deref(), Some("123456"));
    assert_eq!(
        settings.editor_splits,
        BTreeMap::from([(EditorSplit::LibraryFolders, 400)])
    );
}

#[tokio::test]
async fn theme_editor_shapes_are_remembered() {
    let dir = TempDir::new("shapes");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert_eq!(
        core.ask(GetSettings {}).await.unwrap().theme_shapes,
        Vec::<String>::new()
    );
    // 16:9 is always shown, and repeats are dropped.
    let receipt = core
        .dispatch(opal_api::SetThemeShapes {
            shapes: vec!["4:3".into(), "16:9".into(), " 9 : 16 ".into(), "4:3".into()],
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::ThemeShapesChanged {
            shapes: vec!["4:3".into(), "9:16".into()]
        }]
    );
    for wrong in ["wide", "0:3", "1920:1080"] {
        let error = core
            .dispatch(opal_api::SetThemeShapes {
                shapes: vec![wrong.into()],
            })
            .await
            .unwrap_err();
        assert!(
            matches!(error, ApiError::InvalidArguments { .. }),
            "{error:?}"
        );
    }
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    let shapes = again.ask(GetSettings {}).await.unwrap().theme_shapes;
    assert_eq!(shapes, ["4:3", "9:16"]);
}

#[tokio::test]
async fn service_times_are_shown_until_hidden_and_remembered() {
    let dir = TempDir::new("times");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(!core.ask(GetSettings {}).await.unwrap().service_times_hidden);
    let receipt = core
        .dispatch(opal_api::ToggleServiceTimes {})
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::ServiceTimesChanged { shown: false }]
    );
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    assert!(
        again
            .ask(GetSettings {})
            .await
            .unwrap()
            .service_times_hidden
    );
    let receipt = again
        .dispatch(opal_api::ToggleServiceTimes {})
        .await
        .unwrap();
    assert_eq!(receipt.events, [Event::ServiceTimesChanged { shown: true }]);
}

#[tokio::test]
async fn general_settings_change_one_at_a_time_and_are_remembered() {
    let dir = TempDir::new("general");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    let defaults = core.ask(GetSettings {}).await.unwrap().general;
    assert_eq!(defaults, GeneralSettings::default());
    assert!(
        defaults.search_as_you_type
            && defaults.confirm_quit
            && defaults.check_for_updates
            && defaults.window_backdrop
    );

    let receipt = core
        .dispatch(SetGeneral {
            recent_services: Some(4),
            search_as_you_type: Some(false),
            confirm_quit: None,
            check_for_updates: Some(false),
            check_plugin_updates: Some(true),
            developer_mode: Some(true),
            message_seconds: Some(4),
            window_backdrop: Some(false),
        })
        .await
        .unwrap();
    let general = GeneralSettings {
        recent_services: 4,
        search_as_you_type: false,
        confirm_quit: true,
        check_for_updates: false,
        check_plugin_updates: true,
        developer_mode: true,
        message_seconds: 4,
        window_backdrop: false,
    };
    assert_eq!(receipt.events, [Event::GeneralSettingsChanged { general }]);
    // The same again changes nothing.
    let receipt = core
        .dispatch(SetGeneral {
            recent_services: Some(4),
            search_as_you_type: None,
            confirm_quit: None,
            check_for_updates: None,
            check_plugin_updates: None,
            developer_mode: None,
            message_seconds: None,
            window_backdrop: None,
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    // Too many is refused.
    assert!(matches!(
        core.dispatch(SetGeneral {
            recent_services: Some(21),
            search_as_you_type: None,
            confirm_quit: None,
            check_for_updates: None,
            check_plugin_updates: None,
            developer_mode: None,
            message_seconds: None,
            window_backdrop: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // So is a message gone in a blink, or one that never goes.
    for seconds in [1, 61] {
        assert!(matches!(
            core.dispatch(SetGeneral {
                recent_services: None,
                search_as_you_type: None,
                confirm_quit: None,
                check_for_updates: None,
                check_plugin_updates: None,
                developer_mode: None,
                message_seconds: Some(seconds),
                window_backdrop: None,
            })
            .await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }

    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    assert_eq!(again.ask(GetSettings {}).await.unwrap().general, general);
}

/// A computer with a few settings changed, which it has exported; and the
/// file.
async fn exported_from_here(dir: &TempDir) -> (opal_core::CoreHandle, String) {
    let here = CoreBuilder::new()
        .settings_file(dir.0.join("here.json"))
        .spawn();
    here.dispatch(SetCcliLicence {
        licence: Some("123456".into()),
    })
    .await
    .unwrap();
    here.dispatch(SetShortcuts {
        command: "live.blank".into(),
        keys: Some(vec!["B".into()]),
    })
    .await
    .unwrap();
    here.dispatch(SetGeneral {
        recent_services: Some(6),
        search_as_you_type: None,
        confirm_quit: Some(false),
        check_for_updates: None,
        check_plugin_updates: None,
        developer_mode: None,
        message_seconds: None,
        window_backdrop: None,
    })
    .await
    .unwrap();
    here.dispatch(SetPanelsLocked {
        locked: Some(false),
    })
    .await
    .unwrap();
    here.dispatch(SetAppearance {
        appearance: opal_api::Appearance::Dark,
    })
    .await
    .unwrap();
    let exported = dir.file("Church.opal-settings");
    here.dispatch(ExportSettings {
        path: exported.clone(),
    })
    .await
    .unwrap();
    (here, exported)
}

#[tokio::test]
async fn settings_go_to_a_file_and_come_back() {
    let dir = TempDir::new("round-trip");
    let (here, exported) = exported_from_here(&dir).await;
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&exported).unwrap()).unwrap();
    assert_eq!(file["format"], "opal-settings");
    assert_eq!(file["version"], 1);
    assert_eq!(file["settings"]["shortcuts"]["live.blank"][0], "B");

    // Another computer, with its own settings.
    let there_file = dir.0.join("there.json");
    let there = CoreBuilder::new().settings_file(&there_file).spawn();
    there.dispatch(SetReopen { reopen: false }).await.unwrap();
    let check = there
        .ask(CheckSettingsImport {
            path: exported.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        check.changed,
        [
            "appearance",
            "ccli_licence",
            "general",
            "panels_unlocked",
            "shortcuts",
            "start_empty"
        ]
    );
    // Checking changes nothing.
    assert_eq!(there.ask(GetSettings {}).await.unwrap().ccli_licence, None);

    let receipt = there
        .dispatch(ImportSettings {
            path: exported.clone(),
        })
        .await
        .unwrap();
    assert!(receipt.events.contains(&Event::ShortcutsChanged {
        command: "live.blank".into()
    }));
    assert!(
        receipt
            .events
            .contains(&Event::ReopenChanged { reopen: true })
    );
    assert!(
        receipt
            .events
            .contains(&Event::PanelsLockedChanged { locked: false })
    );
    let mut mine = here.ask(GetSettings {}).await.unwrap();
    let theirs = there.ask(GetSettings {}).await.unwrap();
    // Everything but this computer's own came across.
    mine.last_library = None;
    mine.last_service = None;
    assert_eq!(theirs, mine);

    // Kept after a restart, and importing again changes nothing.
    drop(there);
    let again = CoreBuilder::new().settings_file(&there_file).spawn();
    assert_eq!(again.ask(GetSettings {}).await.unwrap(), theirs);
    let check = again
        .ask(CheckSettingsImport {
            path: exported.clone(),
        })
        .await
        .unwrap();
    assert_eq!(check.changed, Vec::<String>::new());
    let receipt = again
        .dispatch(ImportSettings { path: exported })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
}

#[tokio::test]
async fn files_that_are_not_settings_are_refused() {
    let dir = TempDir::new("refused");
    let core = CoreBuilder::new().spawn();
    let not_json = dir.file("notes.txt");
    std::fs::write(&not_json, "Bring the projector remote").unwrap();
    let other = dir.file("song.json");
    std::fs::write(&other, r#"{"kind": "song", "title": "Amazing Grace"}"#).unwrap();
    let newer = dir.file("newer.opal-settings");
    std::fs::write(
        &newer,
        r#"{"format": "opal-settings", "version": 99, "settings": {}}"#,
    )
    .unwrap();
    for path in [not_json, other, newer] {
        assert!(
            matches!(
                core.ask(CheckSettingsImport { path: path.clone() }).await,
                Err(ApiError::InvalidSettingsFile { .. })
            ),
            "{path} was read"
        );
        assert!(matches!(
            core.dispatch(ImportSettings { path }).await,
            Err(ApiError::InvalidSettingsFile { .. })
        ));
    }
    assert!(matches!(
        core.dispatch(ImportSettings {
            path: dir.file("missing.opal-settings")
        })
        .await,
        Err(ApiError::FileError { .. })
    ));
}

#[tokio::test]
async fn the_chosen_bibles_are_remembered_for_the_next_start() {
    let dir = TempDir::new("bible-choice");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .bible_choice
            .is_default()
    );

    let receipt = core
        .dispatch(opal_api::SetBibleChoice {
            bible: Some("bsb".into()),
            second_bible: Some("kjv".into()),
        })
        .await
        .unwrap();
    let choice = opal_api::BibleChoice {
        bible: Some("bsb".into()),
        second_bible: Some("kjv".into()),
    };
    assert_eq!(receipt.events, [Event::BibleChoiceChanged { choice }]);
    // The same again changes nothing.
    let receipt = core
        .dispatch(opal_api::SetBibleChoice {
            bible: Some("bsb".into()),
            second_bible: Some("kjv".into()),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    drop(core);

    // A new start, as after a restart, finds them in the settings file.
    let core = CoreBuilder::new().settings_file(&file).spawn();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.bible_choice.bible.as_deref(), Some("bsb"));
    assert_eq!(settings.bible_choice.second_bible.as_deref(), Some("kjv"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"bible_choice\""), "{text}");
}

#[tokio::test]
async fn paths_saved_with_the_verbatim_prefix_read_back_plain() {
    // Earlier builds saved Windows library folders as `\\?\C:\…`, and later
    // ones as `C:\…`, so a settings file can name one library both ways.
    let dir = TempDir::new("verbatim");
    let file = dir.0.join("settings.json");
    let text = serde_json::json!({
        "last_library": r"\\?\C:\Users\Op\Opal",
        "libraries": [r"\\?\C:\Users\Op\Opal", r"C:\Users\Op\Opal", r"\\?\UNC\church\media\Opal"],
        "last_service": r"\\?\C:\Users\Op\Sunday.opal-service",
        "recent_services": [r"\\?\C:\Users\Op\Sunday.opal-service", r"C:\Users\Op\Sunday.opal-service"],
    });
    std::fs::write(&file, text.to_string()).unwrap();

    let core = CoreBuilder::new().settings_file(&file).spawn();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.last_library.as_deref(), Some(r"C:\Users\Op\Opal"));
    assert_eq!(
        settings.libraries,
        [r"C:\Users\Op\Opal", r"\\church\media\Opal"]
    );
    assert_eq!(
        settings.last_service.as_deref(),
        Some(r"C:\Users\Op\Sunday.opal-service")
    );
    assert_eq!(
        settings.recent_services,
        [r"C:\Users\Op\Sunday.opal-service"]
    );
}
