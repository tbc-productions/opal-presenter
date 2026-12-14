//! Kept versions of items, Your name, and a library that requires a
//! name, through the core.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddSongFromText, ApiError, CompareVersions, CopyVersionAsNew, CreateLibrary, Event, GetItem,
    GetVersion, ListVersions, MakeVersionCurrent, SaveItem, SetContributorName, SetLibraryHistory,
};
use opal_core::{CoreBuilder, CoreHandle};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-versions-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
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

struct Setup {
    core: CoreHandle,
    dir: TempDir,
}

impl Setup {
    async fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let core = CoreBuilder::new()
            .settings_file(dir.0.join("settings.json"))
            .library_cache_dir(dir.0.join("cache"))
            .spawn();
        core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        })
        .await
        .unwrap();
        Self { core, dir }
    }

    fn library(&self) -> String {
        self.dir.0.join("Library").to_string_lossy().into_owned()
    }

    async fn song(&self, text: &str) -> String {
        let receipt = self
            .core
            .dispatch(AddSongFromText {
                text: text.into(),
                title: Some("Morning song".into()),
            })
            .await
            .unwrap();
        receipt
            .events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap()
    }

    async fn retitle(&self, id: &str, title: &str) -> Result<(), ApiError> {
        let mut item = self.core.ask(GetItem { id: id.into() }).await.unwrap().item;
        item["title"] = title.into();
        self.core.dispatch(SaveItem { item }).await.map(|_| ())
    }

    async fn title(&self, id: &str) -> String {
        let item = self.core.ask(GetItem { id: id.into() }).await.unwrap().item;
        item["title"].as_str().unwrap().to_owned()
    }
}

#[tokio::test]
async fn saves_are_kept_with_who_made_them() {
    let setup = Setup::new("kept").await;
    setup
        .core
        .dispatch(SetContributorName {
            name: Some("  Office  ".into()),
        })
        .await
        .unwrap();
    let id = setup.song("Morning has broken").await;
    setup.retitle(&id, "Morning has broken").await.unwrap();

    let versions = setup
        .core
        .ask(ListVersions {
            id: id.clone(),
            library: None,
        })
        .await
        .unwrap();
    assert_eq!(versions.versions_to_keep, 10);
    // The same person's saves collapse into their newest version.
    assert_eq!(versions.versions.len(), 1);
    let newest = &versions.versions[0];
    assert!(newest.current);
    assert_eq!(newest.by.as_deref(), Some("Office"));

    let kept = setup
        .core
        .ask(GetVersion {
            id: id.clone(),
            version: newest.version.clone(),
            library: None,
        })
        .await
        .unwrap();
    assert_eq!(kept.item["title"], "Morning has broken");

    let missing = setup
        .core
        .ask(GetVersion {
            id: id.clone(),
            version: "nothing.opal".into(),
            library: None,
        })
        .await;
    assert!(matches!(missing, Err(ApiError::VersionNotFound { .. })));
}

#[tokio::test]
async fn an_earlier_version_can_be_made_current_or_copied() {
    let setup = Setup::new("restore").await;
    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Office".into()),
        })
        .await
        .unwrap();
    let id = setup.song("Amazing grace").await;
    // Another person's change keeps the office's version apart.
    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Kate".into()),
        })
        .await
        .unwrap();
    setup.retitle(&id, "Grace").await.unwrap();

    let versions = setup
        .core
        .ask(ListVersions {
            id: id.clone(),
            library: None,
        })
        .await
        .unwrap();
    assert_eq!(versions.versions.len(), 2);
    let first = versions.versions.last().unwrap().clone();
    assert!(!first.current);
    assert_eq!(first.by.as_deref(), Some("Office"));

    setup
        .core
        .dispatch(CopyVersionAsNew {
            id: id.clone(),
            version: first.version.clone(),
            title: Some("Morning song (old)".into()),
        })
        .await
        .unwrap();

    setup
        .core
        .dispatch(MakeVersionCurrent {
            id: id.clone(),
            version: first.version.clone(),
        })
        .await
        .unwrap();
    assert_eq!(setup.title(&id).await, "Morning song");
    let versions = setup
        .core
        .ask(ListVersions {
            id: id.clone(),
            library: None,
        })
        .await
        .unwrap();
    assert!(versions.versions[0].current);
}

#[tokio::test]
async fn a_library_can_require_a_name() {
    let setup = Setup::new("require").await;
    let id = setup.song("Be thou my vision").await;
    setup
        .core
        .dispatch(SetLibraryHistory {
            path: setup.library(),
            shared: true,
            versions_to_keep: 5,
            require_contributor_name: true,
        })
        .await
        .unwrap();

    let refused = setup.retitle(&id, "Vision").await;
    assert!(matches!(refused, Err(ApiError::NameRequired { .. })));

    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Office".into()),
        })
        .await
        .unwrap();
    setup.retitle(&id, "Vision").await.unwrap();
    let versions = setup
        .core
        .ask(ListVersions { id, library: None })
        .await
        .unwrap();
    assert_eq!(versions.versions_to_keep, 5);

    let too_many = setup
        .core
        .dispatch(SetLibraryHistory {
            path: setup.library(),
            shared: true,
            versions_to_keep: 51,
            require_contributor_name: true,
        })
        .await;
    assert!(too_many.is_err());
}

#[tokio::test]
async fn versions_compare_by_detail_and_section() {
    let setup = Setup::new("compare").await;
    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Office".into()),
        })
        .await
        .unwrap();
    let id = setup
        .song("Verse 1\nAmazing grace\n\nChorus\nMy chains are gone")
        .await;
    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Kate".into()),
        })
        .await
        .unwrap();
    let mut item = setup
        .core
        .ask(GetItem { id: id.clone() })
        .await
        .unwrap()
        .item;
    item["title"] = "Grace".into();
    item["notes"] = "Slower".into();
    let sections = item["content"]["sections"].as_array_mut().unwrap();
    sections.retain(|section| section["type"] != "chorus");
    sections[0]["slides"] = serde_json::json!([["Amazing grace, how sweet"]]);
    setup.core.dispatch(SaveItem { item }).await.unwrap();

    let versions = setup
        .core
        .ask(ListVersions {
            id: id.clone(),
            library: None,
        })
        .await
        .unwrap();
    let first = versions.versions.last().unwrap().version.clone();
    let compared = setup
        .core
        .ask(CompareVersions {
            id: id.clone(),
            version: first.clone(),
            other: None,
            library: None,
        })
        .await
        .unwrap();
    assert!(!compared.same);
    // Notes don't count; the title does.
    let fields: Vec<&str> = compared.details.iter().map(|d| d.field.as_str()).collect();
    assert_eq!(fields, ["title"]);
    assert_eq!(compared.details[0].version.as_deref(), Some("Morning song"));
    assert_eq!(compared.details[0].other.as_deref(), Some("Grace"));
    assert_eq!(compared.sections.len(), 2);
    assert!(compared.sections[0].changed);
    assert!(
        compared.sections[1].other.is_none(),
        "the chorus isn't in the current version"
    );

    let itself = setup
        .core
        .ask(CompareVersions {
            id,
            version: first.clone(),
            other: Some(first),
            library: None,
        })
        .await
        .unwrap();
    assert!(itself.same);
}

#[tokio::test]
async fn whats_new_lists_what_others_saved_in_a_shared_library() {
    let setup = Setup::new("shared").await;
    let core = &setup.core;
    let church = setup.library();
    let shared = setup.dir.0.join("Shared").to_string_lossy().into_owned();
    core.dispatch(SetContributorName {
        name: Some("Tyler".into()),
    })
    .await
    .unwrap();
    core.dispatch(CreateLibrary {
        path: shared.clone(),
        name: "Diocese".into(),
    })
    .await
    .unwrap();
    core.dispatch(SetLibraryHistory {
        path: shared.clone(),
        shared: true,
        versions_to_keep: 10,
        require_contributor_name: false,
    })
    .await
    .unwrap();
    setup.song("Amazing grace\n\nHow sweet the sound").await;
    // Leaving it counts as looking at it.
    core.dispatch(opal_api::OpenLibrary { path: church })
        .await
        .unwrap();
    let listed = |changes: opal_api::SharedChanges| -> Vec<(String, String, Option<String>)> {
        changes
            .libraries
            .into_iter()
            .flat_map(|library| library.changes)
            .map(|row| (row.title, row.change, row.by))
            .collect()
    };
    let first = core
        .ask(opal_api::ListSharedChanges { library: None })
        .await
        .unwrap();
    assert_eq!(first.libraries.len(), 1);
    assert_eq!(first.libraries[0].name, "Diocese");
    assert_eq!(listed(first), []);

    // Someone else adds a song there.
    std::thread::sleep(std::time::Duration::from_millis(20));
    {
        let options = opal_library::Options::new(setup.dir.0.join("other-cache"));
        let (mut other, _) =
            opal_library::Library::open(std::path::Path::new(&shared), &options).unwrap();
        other.set_contributor(Some("Mia Thompson".into()));
        let song = opal_model::Item::from_slice(&serde_json::to_vec(&serde_json::json!({
            "format": "opal-item", "version": 1, "kind": "song",
            "id": "01a2522c-f433-71da-bc6f-01a01a781900", "title": "How great thou art",
            "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["O Lord my God"]]}]}
        }))
        .unwrap())
        .unwrap()
        .item;
        other.save_item(song).unwrap();
    }
    let changes = core
        .ask(opal_api::ListSharedChanges { library: None })
        .await
        .unwrap();
    assert_eq!(
        listed(changes),
        [(
            "How great thou art".to_owned(),
            "new".to_owned(),
            Some("Mia Thompson".to_owned())
        )]
    );

    let mut events = core.subscribe();
    core.dispatch(opal_api::MarkSharedSeen {
        library: shared.clone(),
    })
    .await
    .unwrap();
    let counted = loop {
        if let Event::SharedChangesCounted { libraries } = events.recv().await.unwrap().event {
            break libraries;
        }
    };
    assert_eq!(counted[0].count, 0);
    let after = core
        .ask(opal_api::ListSharedChanges { library: None })
        .await
        .unwrap();
    assert_eq!(listed(after), []);
}

#[tokio::test]
async fn turning_sharing_off_needs_a_name_and_is_logged() {
    let setup = Setup::new("settings-log").await;
    let set = |shared: bool, named: bool| SetLibraryHistory {
        path: setup.library(),
        shared,
        versions_to_keep: 5,
        require_contributor_name: named,
    };
    // Turning on needs no name.
    setup.core.dispatch(set(true, true)).await.unwrap();

    let refused = setup.core.dispatch(set(false, true)).await;
    assert!(matches!(refused, Err(ApiError::NameRequired { .. })));
    let refused = setup.core.dispatch(set(true, false)).await;
    assert!(matches!(refused, Err(ApiError::NameRequired { .. })));

    setup
        .core
        .dispatch(SetContributorName {
            name: Some("Sam".into()),
        })
        .await
        .unwrap();
    setup.core.dispatch(set(false, false)).await.unwrap();

    let log = opal_library::settings_log::log_file(std::path::Path::new(&setup.library()));
    let text = std::fs::read_to_string(log).unwrap();
    let lines: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let tail: Vec<_> = lines.iter().map(|line| line[1..].to_vec()).collect();
    assert_eq!(
        tail,
        vec![
            vec!["Unknown", "shared", "on"],
            vec!["Unknown", "require_name", "on"],
            vec!["Unknown", "versions_to_keep", "5"],
            vec!["Sam", "shared", "off"],
            vec!["Sam", "require_name", "off"],
        ]
    );
}

/// The arrangements copying item `id` from the open library to `to`
/// would find differing.
async fn differing(setup: &Setup, id: &str, to: &str) -> opal_api::ArrangementDifferences {
    setup
        .core
        .ask(opal_api::DifferingArrangements {
            items: vec![id.to_owned()],
            to: to.to_owned(),
            from: None,
            version: None,
        })
        .await
        .unwrap()
}

/// How many versions of item `id` the library at `library` keeps.
async fn kept(setup: &Setup, id: &str, library: &str) -> usize {
    setup
        .core
        .ask(ListVersions {
            id: id.to_owned(),
            library: Some(library.to_owned()),
        })
        .await
        .unwrap()
        .versions
        .len()
}

/// Sets item `id`'s "youth" arrangement (the open library's) to `key`.
async fn set_youth(setup: &Setup, id: &str, key: &str) {
    let mut item = setup
        .core
        .ask(GetItem { id: id.into() })
        .await
        .unwrap()
        .item;
    if item["content"]["variations"].is_null() {
        item["content"]["variations"] = serde_json::json!([]);
    }
    let variations = item["content"]["variations"].as_array_mut().unwrap();
    variations.retain(|v| v["id"] != "youth");
    variations.push(serde_json::json!({"id": "youth", "name": "Youth band", "key": key}));
    setup.core.dispatch(SaveItem { item }).await.unwrap();
}

#[tokio::test]
async fn an_arrangement_that_differs_is_asked_about_and_another_library_is_read() {
    use opal_api::{ArrangementChoice, ArrangementKeep, CopyItems, GetItemPreview};
    let setup = Setup::new("arrangements").await;
    let id = setup
        .song("Morning has broken\nLike the first morning")
        .await;
    set_youth(&setup, &id, "G").await;
    let church = setup.library();
    let shared = setup.dir.0.join("Shared").to_string_lossy().into_owned();
    setup
        .core
        .dispatch(CreateLibrary {
            path: shared.clone(),
            name: "Shared".into(),
        })
        .await
        .unwrap();
    let copy = |to: &str, from: Option<&str>, arrangements: Vec<ArrangementChoice>| CopyItems {
        items: vec![id.clone()],
        to: to.into(),
        from: from.map(Into::into),
        add_anyway: false,
        version: None,
        arrangements,
    };
    setup
        .core
        .dispatch(copy(&shared, Some(&church), Vec::new()))
        .await
        .unwrap();
    set_youth(&setup, &id, "A").await;

    let stopped = setup.core.dispatch(copy(&church, None, Vec::new())).await;
    assert!(
        matches!(stopped, Err(ApiError::ArrangementsDiffer { ref library, count: 1, .. }) if library == "Church"),
        "{stopped:?}"
    );
    let found = differing(&setup, &id, &church).await;
    assert_eq!(
        (found.to.as_str(), found.from.as_str()),
        ("Church", "Shared")
    );
    assert_eq!(found.arrangements.len(), 1);
    assert_eq!(found.arrangements[0].mine.key.as_deref(), Some("G"));
    assert_eq!(found.arrangements[0].copied.key.as_deref(), Some("A"));

    // The other library is read without opening it.
    let preview = setup
        .core
        .ask(GetItemPreview {
            id: id.clone(),
            library: Some(church.clone()),
            arrangement: None,
        })
        .await
        .unwrap();
    assert_eq!(preview.title, "Morning song");
    assert!(
        preview
            .slides
            .iter()
            .any(|slide| slide.contains("Morning has broken"))
    );
    let before = kept(&setup, &id, &church).await;

    setup
        .core
        .dispatch(copy(
            &church,
            None,
            vec![ArrangementChoice {
                item: id.clone(),
                arrangement: "youth".into(),
                keep: ArrangementKeep::Copied,
            }],
        ))
        .await
        .unwrap();
    assert!(
        differing(&setup, &id, &church)
            .await
            .arrangements
            .is_empty(),
        "the copied one is used"
    );
    assert_eq!(
        kept(&setup, &id, &church).await,
        before + 1,
        "the earlier one stays in History"
    );
}
