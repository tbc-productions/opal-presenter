//! What's new and copying a song whose arrangement differs, against a real
//! core and two libraries, through the windows' own callbacks.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use opal_api::{
    CopyItems, CreateLibrary, GetItem, SaveItem, SetContributorName, SetLibraryHistory,
    ShowSharedChanges,
};
use opal_core::{CoreBuilder, CoreHandle};
use opal_ui::operator::Operator;
use opal_ui::{ArrangementChoiceModel, HistoryModel, OperatorModel, WhatsNewModel};
use slint::{ComponentHandle, Model};

const SONG: &str = "01a2522c-f433-71da-bc6f-01a01a781901";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("opal-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(opal_model::real_path::real_path(&dir).unwrap())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pump(millis: u64) {
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(millis),
        || {
            let _ = slint::quit_event_loop();
        },
    );
    slint::run_event_loop().unwrap();
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {what}"
        );
        pump(20);
    }
}

/// Amazing Grace, whose Youth band arrangement is in `key`.
fn song(key: &str) -> serde_json::Value {
    serde_json::json!({
        "format": "opal-item", "version": 1, "kind": "song",
        "id": SONG, "title": "Amazing Grace",
        "content": {
            "sections": [
                {"id": "v1", "type": "verse", "label": "V1",
                 "slides": [["Amazing grace! how sweet the sound"]]},
                {"id": "v2", "type": "verse", "label": "V2",
                 "slides": [["’Twas grace that taught my heart to fear"]]}
            ],
            "variations": [
                {"id": "youth", "name": "Youth band", "key": key,
                 "order": if key == "G" { vec!["v1", "v2"] } else { vec!["v1", "v2", "v1"] }}
            ]
        }
    })
}

/// Someone else, on another computer, saves `item` in the library at
/// `folder`.
fn saved_elsewhere(folder: &Path, cache: &Path, item: &serde_json::Value) {
    let options = opal_library::Options::new(cache.join("elsewhere"));
    let (mut other, _) = opal_library::Library::open(folder, &options).unwrap();
    other.set_contributor(Some("Grace Lee".into()));
    let item = opal_model::Item::from_slice(&serde_json::to_vec(item).unwrap())
        .unwrap()
        .item;
    other.save_item(item).unwrap();
}

/// A core with two libraries, Church and a shared one, where others have
/// changed the song's arrangement and added another song since Church
/// copied it.
fn shared_setup() -> (tokio::runtime::Runtime, TempDir, TempDir, CoreHandle) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("shared-libraries");
    let cache = TempDir::new("shared-libraries-cache");
    let core = CoreBuilder::new()
        .settings_file(dir.0.join("settings.json"))
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let path = |name: &str| dir.0.join(name).to_string_lossy().into_owned();
    let run = |command: opal_api::Command| runtime.block_on(core.dispatch(command)).unwrap();
    run(SetContributorName {
        name: Some("Tyler".into()),
    }
    .into());
    run(CreateLibrary {
        path: path("Shared"),
        name: "St Peter’s shared".into(),
    }
    .into());
    run(SetLibraryHistory {
        path: path("Shared"),
        shared: true,
        versions_to_keep: 10,
        require_contributor_name: false,
    }
    .into());
    run(SaveItem { item: song("G") }.into());
    // Leaving the shared library counts as having looked at it.
    run(CreateLibrary {
        path: path("Church"),
        name: "Church".into(),
    }
    .into());
    run(CopyItems {
        items: vec![SONG.into()],
        to: path("Church"),
        from: Some(path("Shared")),
        add_anyway: false,
        version: None,
        arrangements: Vec::new(),
    }
    .into());

    // Others change the song's arrangement and add another song.
    std::thread::sleep(Duration::from_millis(20));
    saved_elsewhere(&dir.0.join("Shared"), &cache.0, &song("A"));
    let mut silent = song("G");
    silent["id"] = "01a2522c-f433-71da-bc6f-01a01a781902".into();
    silent["title"] = "Silent Night".into();
    silent["content"]["sections"][0]["slides"] = serde_json::json!([["Silent night, holy night"]]);
    saved_elsewhere(&dir.0.join("Shared"), &cache.0, &silent);
    (runtime, dir, cache, core)
}

pub(super) fn whats_new_previews_copies_and_asks_about_arrangements() {
    // The folders are removed when these go.
    let (runtime, _dir, _cache, core) = shared_setup();
    let run = |command: opal_api::Command| runtime.block_on(core.dispatch(command)).unwrap();

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let news = window.global::<WhatsNewModel<'_>>();
    let ask = window.global::<ArrangementChoiceModel<'_>>();
    let history = window.global::<HistoryModel<'_>>();

    // The window reads the core first; the shared library's count shows
    // in the status bar once it has.
    let status = window.global::<OperatorModel<'_>>();
    wait_for("the status bar's count", || {
        status
            .get_status()
            .iter()
            .any(|item| item.icon == "shared" && item.text == "2")
    });
    run(ShowSharedChanges { library: None }.into());
    wait_for("What's new", || {
        news.get_open() && news.get_rows().row_count() == 2
    });
    assert_eq!(news.get_heading(), "What’s new in St Peter’s shared");
    let titles: Vec<String> = news
        .get_rows()
        .iter()
        .map(|row| row.cells.row_data(0).unwrap().to_string())
        .collect();
    assert_eq!(titles, ["Amazing Grace", "Silent Night"], "by title");
    let kinds: Vec<String> = news.get_kinds().iter().map(|k| k.to_string()).collect();
    assert_eq!(
        kinds.len(),
        2,
        "All, and only the type with news: {kinds:?}"
    );

    // The first is chosen and previewed, slide by slide.
    wait_for("the preview", || news.get_preview_words() != "");
    assert_eq!(news.get_preview_title(), "Amazing Grace");
    assert_eq!(news.get_position(), "1 of 3");
    news.invoke_step(1);
    wait_for("the second slide", || news.get_position() == "2 of 3");
    assert!(news.get_preview_words().contains("’Twas grace"));
    news.invoke_choose(1);
    wait_for("Silent Night", || {
        news.get_preview_words().contains("Silent night")
    });
    assert_eq!(news.get_copy_text(), "Copy to Church");

    // Copying the song asks about its arrangement.
    news.invoke_choose(0);
    wait_for("Amazing Grace again", || {
        news.get_preview_title() == "Amazing Grace"
    });
    news.invoke_copy();
    wait_for("the arrangement question", || ask.get_open());
    assert_eq!(ask.get_heading(), "Youth band is different in Church");
    assert_eq!(ask.get_mine().library, "Church");
    assert_eq!(ask.get_mine().detail, "Key G");
    assert_eq!(ask.get_copied().detail, "Key A");
    assert_eq!(ask.get_copied().order.row_count(), 3);
    assert_eq!(ask.get_same_text(), "", "the only one that differs");
    // However long the answer takes, the copy is still marked as done.
    pump(600);
    ask.set_choice(1);
    ask.invoke_ok();
    wait_for("the copy", || news.get_copy_text() == "Copied to Church");
    assert!(!ask.get_open());
    let copied = runtime
        .block_on(core.ask(GetItem { id: SONG.into() }))
        .unwrap()
        .item;
    assert_eq!(
        copied["content"]["variations"][0]["key"], "A",
        "used the copied one"
    );

    // History looks at the shared library's song without changing it.
    news.invoke_history();
    wait_for("its history", || {
        history.get_open() && history.get_versions().row_count() > 0
    });
    assert!(history.get_looking_only());
    history.invoke_close();
    news.invoke_close();
    drop(operator);
}
