//! Bible passages keep the words they show: stored when added and when
//! their range or translation changes, shown from what they keep (so a
//! service never changes under the operator), and taken again from the
//! Bible only when asked.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddPassageToService, CreateLibrary, GetEntrySlides, GetPassageStatus, GetServiceState,
    ImportBible, NewService, OpenService, RefreshPassage, SaveServiceAs, SetServiceEntry, Undo,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-passage-text-{name}-{}-{}",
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
    _cache: TempDir,
}

impl Setup {
    /// A library with two translations of John 3:16–18: `smp` and `oth`.
    async fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let cache = TempDir::new(&format!("{name}-cache"));
        let core = CoreBuilder::new()
            .library_cache_dir(&cache.0)
            .library_watching(false, opal_library::watch::DEBOUNCE)
            .spawn();
        core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        })
        .await
        .unwrap();
        for (file, title, short, words) in [
            (
                "smp.xml",
                "Sample Bible",
                "SMP",
                ["Sixteen.", "Seventeen.", "Eighteen."],
            ),
            (
                "oth.xml",
                "Other Bible",
                "OTH",
                ["Seize.", "Dix-sept.", "Dix-huit."],
            ),
        ] {
            let path = dir.0.join(file);
            std::fs::write(
                &path,
                format!(
                    r#"<XMLBIBLE biblename="{title}">
                      <INFORMATION><title>{title}</title><identifier>{short}</identifier><rights>Public domain</rights></INFORMATION>
                      <BIBLEBOOK bnumber="43" bname="John"><CHAPTER cnumber="3">
                        <VERS vnumber="16">{}</VERS><VERS vnumber="17">{}</VERS><VERS vnumber="18">{}</VERS>
                      </CHAPTER></BIBLEBOOK>
                    </XMLBIBLE>"#,
                    words[0], words[1], words[2]
                ),
            )
            .unwrap();
            core.dispatch(ImportBible {
                paths: vec![path.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .await
            .unwrap();
        }
        Self {
            core,
            dir,
            _cache: cache,
        }
    }

    fn bible_file(&self, id: &str) -> PathBuf {
        self.dir
            .0
            .join("Library/bibles")
            .join(format!("{id}.opal-bible"))
    }

    /// A new service with John 3:16–17 from `smp` (and `oth` under it).
    async fn passage(&self) -> String {
        self.core
            .dispatch(NewService {
                title: Some("Sunday".into()),
                date: None,
            })
            .await
            .unwrap();
        self.core
            .dispatch(AddPassageToService {
                bible: "smp".into(),
                reference: "John 3:16-17".into(),
                verse_layout: Some(opal_api::VerseLayout::VersePerLine),
                second_bible: Some("oth".into()),
                at: None,
            })
            .await
            .unwrap();
        self.state().await.entries[0].id.clone()
    }

    async fn state(&self) -> opal_api::ServiceInfo {
        self.core
            .ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
    }

    /// The passage as saved: saves the service as a file and reads it back.
    async fn saved_passage(&self) -> Value {
        let file = self.dir.0.join("Sunday.opal-service");
        self.core
            .dispatch(SaveServiceAs {
                path: file.to_string_lossy().into_owned(),
                without_media: false,
            })
            .await
            .unwrap();
        service_in(&file)["content"]["entries"][0]["passage"].clone()
    }

    async fn slides(&self, entry: &str) -> String {
        self.core
            .ask(GetEntrySlides {
                entry: entry.to_owned(),
            })
            .await
            .unwrap()
            .slides
            .join(" / ")
    }

    async fn status(&self, entry: &str) -> opal_api::PassageStatus {
        self.core
            .ask(GetPassageStatus {
                entry: entry.to_owned(),
            })
            .await
            .unwrap()
    }
}

/// The verse numbers and words a passage keeps from its `n`th Bible.
fn kept(passage: &Value, n: usize) -> Vec<(u64, String)> {
    passage["carried"][n]["books"][0]["chapters"][0]["verses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["number"].as_u64().unwrap(),
                v["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn change(entry: &str) -> SetServiceEntry {
    SetServiceEntry {
        entry: entry.to_owned(),
        ..Default::default()
    }
}

#[tokio::test]
async fn the_words_are_kept_when_added_and_when_the_range_or_translation_changes() {
    let setup = Setup::new("kept").await;
    let entry = setup.passage().await;
    let passage = setup.saved_passage().await;
    assert_eq!(passage["reference"], "John 3:16-17", "the reference stays");
    assert_eq!(passage["carried"][0]["info"]["name"], "Sample Bible");
    assert_eq!(passage["carried"][1]["info"]["abbreviation"], "OTH");
    assert_eq!(
        kept(&passage, 0),
        [(16, "Sixteen.".to_owned()), (17, "Seventeen.".to_owned())]
    );
    assert_eq!(kept(&passage, 1)[1].1, "Dix-sept.");

    // Another range: its words, and its title.
    setup
        .core
        .dispatch(SetServiceEntry {
            passage_reference: Some("John 3:17-18".into()),
            ..change(&entry)
        })
        .await
        .unwrap();
    let passage = setup.saved_passage().await;
    assert_eq!(passage["reference"], "John 3:17-18");
    assert_eq!(kept(&passage, 0)[1], (18, "Eighteen.".to_owned()));
    assert!(setup.state().await.entries[0].title.contains("17"));

    // No second translation, then the other Bible first.
    setup
        .core
        .dispatch(SetServiceEntry {
            second_bible: Some(String::new()),
            ..change(&entry)
        })
        .await
        .unwrap();
    let passage = setup.saved_passage().await;
    assert_eq!(passage["carried"].as_array().unwrap().len(), 1);
    setup
        .core
        .dispatch(SetServiceEntry {
            passage_bible: Some("oth".into()),
            ..change(&entry)
        })
        .await
        .unwrap();
    let passage = setup.saved_passage().await;
    assert_eq!(passage["bible"], "oth");
    assert_eq!(kept(&passage, 0)[0], (17, "Dix-sept.".to_owned()));
    // A reference the Bible doesn't read is refused, and nothing changes.
    assert!(
        setup
            .core
            .dispatch(SetServiceEntry {
                passage_reference: Some("Nowhere 99".into()),
                ..change(&entry)
            })
            .await
            .is_err()
    );
    assert_eq!(setup.saved_passage().await["reference"], "John 3:17-18");
}

#[tokio::test]
async fn a_deleted_bible_leaves_the_passage_showing() {
    let setup = Setup::new("deleted").await;
    let entry = setup.passage().await;
    std::fs::remove_file(setup.bible_file("smp")).unwrap();
    std::fs::remove_file(setup.bible_file("oth")).unwrap();
    let slides = setup.slides(&entry).await;
    assert!(
        slides.contains("Sixteen.") && slides.contains("Seize."),
        "{slides}"
    );
    setup
        .core
        .dispatch(opal_api::GoToEntry {
            entry: entry.clone(),
        })
        .await
        .unwrap();
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert!(live.slides.join(" ").contains("Seventeen."));
    // No hint: there is nothing to compare with.
    assert_eq!(
        setup.status(&entry).await,
        opal_api::PassageStatus {
            changed: false,
            bible_missing: true
        }
    );
}

#[tokio::test]
async fn a_changed_bible_is_noticed_and_refresh_takes_its_words_with_undo() {
    let setup = Setup::new("changed").await;
    let entry = setup.passage().await;
    assert_eq!(
        setup.status(&entry).await,
        opal_api::PassageStatus::default()
    );

    // The Bible's words for verse 16 are corrected.
    let file = setup.bible_file("smp");
    let mut bible =
        opal_bible::Bible::read(std::io::Cursor::new(std::fs::read(&file).unwrap())).unwrap();
    bible.books[0].chapters[0].verses[0].text = "Sixteen, corrected.".into();
    let mut bytes = std::io::Cursor::new(Vec::new());
    bible.write(&mut bytes).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&file, bytes.into_inner()).unwrap();

    // The service keeps showing what it had, and says the Bible changed.
    assert!(setup.slides(&entry).await.contains("Sixteen."));
    assert!(setup.status(&entry).await.changed);

    setup
        .core
        .dispatch(RefreshPassage {
            entry: entry.clone(),
        })
        .await
        .unwrap();
    assert!(setup.slides(&entry).await.contains("Sixteen, corrected."));
    assert!(!setup.status(&entry).await.changed);

    // One step to undo.
    setup.core.dispatch(Undo {}).await.unwrap();
    let slides = setup.slides(&entry).await;
    assert!(
        slides.contains("Sixteen.") && !slides.contains("corrected"),
        "{slides}"
    );
    assert!(setup.status(&entry).await.changed);
}

#[tokio::test]
async fn a_service_without_its_words_takes_them_when_opened() {
    let setup = Setup::new("older").await;
    // A service file whose passage doesn't carry its words.
    let file = setup.dir.0.join("Older.opal-service");
    let service = json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a99",
        "kind": "service",
        "title": "Older",
        "content": {"entries": [{
            "id": "e1",
            "type": "passage",
            "title": "John 3:16",
            "passage": {"bible": "smp", "reference": "John 3:16"}
        }]}
    });
    {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", options).unwrap();
        std::io::Write::write_all(
            &mut zip,
            json!({"format": "opal-service", "version": 1, "items": [
                {"id": service["id"], "kind": "service", "title": "Older"}
            ]})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        zip.start_file(
            format!("items/{}.opal", service["id"].as_str().unwrap()),
            options,
        )
        .unwrap();
        std::io::Write::write_all(&mut zip, service.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    let path = file.to_string_lossy().into_owned();
    setup
        .core
        .dispatch(OpenService { path: path.clone() })
        .await
        .unwrap();
    // Filled in: a change, saved like any other.
    assert!(!setup.state().await.saved);
    assert!(setup.slides("e1").await.contains("Sixteen."));
    let passage = setup.saved_passage().await;
    assert_eq!(kept(&passage, 0), [(16, "Sixteen.".to_owned())]);

    // Once kept, the words show without the Bible.
    std::fs::remove_file(setup.bible_file("smp")).unwrap();
    setup
        .core
        .dispatch(OpenService {
            path: setup
                .dir
                .0
                .join("Sunday.opal-service")
                .to_string_lossy()
                .into_owned(),
        })
        .await
        .unwrap();
    assert!(setup.slides("e1").await.contains("Sixteen."));
}

/// The service in the service file at `path`, as its file holds it.
fn service_in(path: &std::path::Path) -> serde_json::Value {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("manifest.json").unwrap(), &mut text).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let id = manifest["items"][0]["id"].as_str().unwrap().to_owned();
    let mut item = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name(&format!("items/{id}.opal")).unwrap(),
        &mut item,
    )
    .unwrap();
    serde_json::from_str(&item).unwrap()
}
