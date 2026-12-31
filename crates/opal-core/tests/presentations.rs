//! Presentations through the core with a pretend show port: pictures kept
//! with the item and made again when the file changes, Convert to PDF,
//! PowerPoint's Set Up Show, and the presentation settings reaching the
//! apps.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use opal_api::{
    AddPresentation, ApiError, ConvertToPdf, CreateLibrary, Event, GetItem, GetSettings,
    ImportStage, ListPresentationApps, PresentationApp, PreviewItem, SaveItem, SetPresentations,
    SetUpSlideShow,
};
use opal_core::CoreBuilder;
use opal_core::ports::{BoxFuture, OpenedShow, ShowOptions, ShowPlace, ShowStep, SlidePictures};
use opal_model::presentation::PresentationType;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-presentations-{name}-{}-{}",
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

/// What the pretend app does when asked for pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Makes two, reporting each.
    Pictures,
    /// Makes none, as for a file with no slides.
    Nothing,
    /// Fails, as for a damaged file.
    Fail,
    /// Reports the first slide, then waits until it is stopped.
    WaitForStop,
    /// Deletes the file part-way, then makes its pictures.
    DeleteFile,
    /// Takes its time, then makes its pictures.
    Slow,
    /// Makes three, the third the same picture as the first, as for a
    /// slide shown twice.
    Repeated,
}

/// A pretend app. Its pictures are real files (one per slide, each the
/// file's first bytes and the page number), and its PDFs start as PDFs do.
struct FakeApps {
    log: Mutex<Vec<String>>,
    /// Where it writes pictures, laid out like a library's assets.
    root: PathBuf,
    /// Whether it can convert anything, as when no app is installed.
    installed: AtomicBool,
    /// What converting does, for the import tests.
    mode: Mutex<Mode>,
    /// The options it was last given.
    options: Mutex<Option<ShowOptions>>,
    /// Whether it steps to a chosen slide through those between, as
    /// PowerPoint does on macOS.
    steps: AtomicBool,
}

impl FakeApps {
    fn new(root: &Path) -> Self {
        Self {
            log: Mutex::new(Vec::new()),
            root: root.to_owned(),
            installed: AtomicBool::new(true),
            mode: Mutex::new(Mode::Pictures),
            options: Mutex::new(None),
            steps: AtomicBool::new(false),
        }
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn installed(&self) -> bool {
        self.installed.load(Ordering::Relaxed)
    }

    fn no_app(kind: &PresentationType) -> ApiError {
        ApiError::NoPresentationApp {
            kind: kind.to_string(),
        }
    }
}

impl opal_core::ports::ShowPort for FakeApps {
    fn open(
        &self,
        _path: PathBuf,
        kind: PresentationType,
        options: ShowOptions,
    ) -> BoxFuture<'_, Result<OpenedShow, ApiError>> {
        Box::pin(async move {
            self.log.lock().unwrap().push(format!("open {kind}"));
            *self.options.lock().unwrap() = Some(options);
            Ok(OpenedShow {
                app: "PowerPoint".into(),
                place: ShowPlace { slide: 1, count: 2 },
                animated: Vec::new(),
                notes: Vec::new(),
                notes_marks: Vec::new(),
            })
        })
    }

    fn steps_to_slides(&self) -> bool {
        self.steps.load(Ordering::Relaxed)
    }

    fn step(&self, step: ShowStep) -> BoxFuture<'_, Result<ShowPlace, ApiError>> {
        Box::pin(async move {
            let slide = match step {
                ShowStep::Slide(slide) => slide,
                _ => 1,
            };
            if self.steps_to_slides() {
                self.log.lock().unwrap().push(format!("step to {slide}"));
            }
            Ok(ShowPlace { slide, count: 2 })
        })
    }

    fn place(&self) -> BoxFuture<'_, Option<ShowPlace>> {
        Box::pin(async { None })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    fn pictures(
        &self,
        path: PathBuf,
        kind: PresentationType,
        _options: ShowOptions,
        progress: opal_core::ports::Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        Box::pin(async move {
            if !self.installed() {
                return Err(Self::no_app(&kind));
            }
            self.log.lock().unwrap().push(format!("pictures {kind}"));
            let file = std::fs::read(&path).unwrap();
            let mode = *self.mode.lock().unwrap();
            match mode {
                Mode::Fail => {
                    return Err(ApiError::PresentationAppFailed {
                        app: "PowerPoint".into(),
                        problem: "the file is damaged".into(),
                    });
                }
                Mode::Nothing => {
                    return Ok(SlidePictures {
                        root: self.root.clone(),
                        pages: Vec::new(),
                        ..SlidePictures::default()
                    });
                }
                Mode::WaitForStop => {
                    progress.report(1, Some(2));
                    while !progress.stopped() {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }
                }
                Mode::DeleteFile => std::fs::remove_file(&path).unwrap(),
                Mode::Slow => tokio::time::sleep(std::time::Duration::from_millis(400)).await,
                Mode::Pictures | Mode::Repeated => {}
            }
            progress.report(2, Some(2));
            let slides: &[u8] = if mode == Mode::Repeated {
                &[1, 2, 1]
            } else {
                &[1, 2]
            };
            let mut pages = Vec::new();
            for &page in slides {
                let mut png = file.clone();
                png.push(page);
                let hash = blake3::hash(&png).to_hex().to_string();
                let folder = self.root.join("assets").join(&hash[..2]);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join(format!("{hash}.png")), &png).unwrap();
                pages.push(hash);
            }
            Ok(SlidePictures {
                root: self.root.clone(),
                pages,
                ..SlidePictures::default()
            })
        })
    }

    fn to_pdf(
        &self,
        _path: PathBuf,
        kind: PresentationType,
        out: PathBuf,
        _options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if !self.installed() {
                return Err(Self::no_app(&kind));
            }
            self.log.lock().unwrap().push(format!("pdf {kind}"));
            std::fs::write(out, b"%PDF-1.7 made").unwrap();
            Ok(())
        })
    }

    fn set_up_show(
        &self,
        _path: PathBuf,
        kind: PresentationType,
        _options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.log.lock().unwrap().push(format!("set up {kind}"));
            Ok(())
        })
    }

    fn installed_apps(&self) -> BoxFuture<'_, Vec<PresentationApp>> {
        Box::pin(async { vec![PresentationApp::Powerpoint] })
    }
}

/// Pretend outputs, which note in the apps' log when they cover the app's
/// slide show and when they uncover it.
struct FakeOutputs(Arc<FakeApps>);

impl opal_core::ports::OutputPort for FakeOutputs {
    fn screenshot(
        &self,
        _output: Option<opal_api::OutputId>,
    ) -> BoxFuture<'_, Result<opal_api::Screenshot, ApiError>> {
        Box::pin(async { Err(ApiError::OutputUnavailable) })
    }

    fn cover_show(&self, covered: bool) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let note = if covered { "cover" } else { "uncover" };
            self.0.log.lock().unwrap().push(note.into());
            covered
        })
    }
}

struct Setup {
    core: opal_core::CoreHandle,
    apps: Arc<FakeApps>,
    library: PathBuf,
    dir: TempDir,
    _cache: TempDir,
    _converted: TempDir,
}

impl Setup {
    async fn new(name: &str, installed: bool) -> Self {
        Self::with(name, installed, None).await
    }

    /// As [`Setup::new`], with something that draws presentations.
    async fn with(
        name: &str,
        installed: bool,
        drawer: Option<Arc<dyn opal_core::ports::DrawPort>>,
    ) -> Self {
        let dir = TempDir::new(name);
        let cache = TempDir::new(&format!("{name}-cache"));
        let converted = TempDir::new(&format!("{name}-converted"));
        let apps = FakeApps::new(&converted.0);
        apps.installed.store(installed, Ordering::Relaxed);
        let apps = Arc::new(apps);
        let mut core = CoreBuilder::new()
            .library_cache_dir(&cache.0)
            .library_watching(false, opal_library::watch::DEBOUNCE)
            .show_port(apps.clone())
            .output_port(Arc::new(FakeOutputs(apps.clone())));
        if let Some(drawer) = drawer {
            core = core.draw_port(drawer);
        }
        let core = core.spawn();
        let library = dir.0.join("Library");
        core.dispatch(CreateLibrary {
            path: library.to_string_lossy().into_owned(),
            name: "Church".into(),
        })
        .await
        .unwrap();
        Self {
            core,
            apps,
            library,
            dir,
            _cache: cache,
            _converted: converted,
        }
    }

    /// Adds a presentation file with `bytes` and returns its item's id.
    /// What the app was asked while adding it is forgotten.
    async fn add(&self, name: &str, bytes: &[u8]) -> String {
        let installed = self.apps.installed();
        self.apps.installed.store(true, Ordering::Relaxed);
        let receipt = self.import(name, bytes).await.unwrap();
        self.apps.installed.store(installed, Ordering::Relaxed);
        self.apps.log.lock().unwrap().clear();
        receipt
            .events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap()
    }

    /// Imports a presentation file with `bytes`.
    async fn import(&self, name: &str, bytes: &[u8]) -> Result<opal_api::Receipt, ApiError> {
        let file = self.dir.0.join(name);
        std::fs::write(&file, bytes).unwrap();
        self.core
            .dispatch(AddPresentation {
                paths: vec![file.to_string_lossy().into_owned()],
            })
            .await
    }

    /// How many presentation items the library holds.
    async fn presentations(&self) -> usize {
        let state = self.core.ask(opal_api::GetLibraryState {}).await.unwrap();
        let root = PathBuf::from(state.library.unwrap().root).join("presentations");
        std::fs::read_dir(root).map_or(0, Iterator::count)
    }

    async fn item(&self, id: &str) -> opal_api::ItemDetails {
        self.core.ask(GetItem { id: id.into() }).await.unwrap()
    }

    /// Shows the item as pictures from now on.
    async fn as_pictures(&self, id: &str) {
        self.show(id, "images").await;
    }

    /// Shows the item in its own app from now on.
    async fn in_its_app(&self, id: &str) {
        self.show(id, "live").await;
    }

    async fn show(&self, id: &str, show: &str) {
        let mut item = self.item(id).await.item;
        item["content"]["show"] = show.into();
        self.core.dispatch(SaveItem { item }).await.unwrap();
    }

    async fn preview(&self, id: &str) -> Result<opal_api::Receipt, ApiError> {
        let path = self.library.join(self.item(id).await.info.path);
        self.core
            .dispatch(PreviewItem {
                path: path.to_string_lossy().into_owned(),
                variation: None,
                languages: None,
            })
            .await
    }

    /// The file the item shows, in the library's assets.
    async fn file(&self, id: &str) -> PathBuf {
        let item = self.item(id).await.item;
        let asset: opal_model::AssetRef =
            serde_json::from_value(item["content"]["asset"].clone()).unwrap();
        opal_library::asset_path(&self.library, &asset).unwrap()
    }
}

/// Waits up to five seconds for the item's `images` to be made from the
/// file with `hash`.
async fn kept(setup: &Setup, id: &str, hash: &str) -> serde_json::Value {
    for _ in 0..50 {
        let item = setup.item(id).await.item;
        if item["content"]["imagesFrom"] == hash {
            return item;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the pictures were not kept with {id}");
}

fn hash_of(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

/// The import events for each file, in order: (job, stage, done, total).
fn imports(
    events: &mut tokio::sync::broadcast::Receiver<opal_api::EventRecord>,
) -> Vec<opal_api::PresentationImport> {
    let mut seen = Vec::new();
    while let Ok(record) = events.try_recv() {
        if let Event::PresentationImportChanged { import } = record.event {
            seen.push(import);
        }
    }
    seen
}

/// The import's last report, once it has finished: the error can come back
/// a moment before the event that says so.
async fn settled(
    events: &mut tokio::sync::broadcast::Receiver<opal_api::EventRecord>,
) -> opal_api::PresentationImport {
    let wait = async {
        loop {
            let record = events.recv().await.unwrap();
            if let Event::PresentationImportChanged { import } = record.event
                && matches!(import.stage, ImportStage::Failed | ImportStage::Added)
            {
                return import;
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), wait)
        .await
        .expect("the import finishes")
}

fn stages(seen: &[opal_api::PresentationImport]) -> Vec<ImportStage> {
    let mut stages: Vec<ImportStage> = seen.iter().map(|import| import.stage).collect();
    stages.dedup();
    stages
}

#[tokio::test]
async fn an_import_makes_its_slides_first_and_says_how_far_it_has_got() {
    let setup = Setup::new("import", true).await;
    let mut events = setup.core.subscribe();
    let receipt = setup.import("Notices.pptx", b"PK slides").await.unwrap();
    let id = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    // The pictures are made and kept as it is added: Preview has slides
    // straight away, even though it shows live in its own app.
    let item = setup.item(&id).await.item;
    assert_eq!(item["content"]["images"].as_array().unwrap().len(), 2);
    assert_eq!(item["content"]["imagesFrom"], hash_of(b"PK slides"));
    setup.preview(&id).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);
    assert_eq!(setup.apps.log(), ["pictures powerpoint"]);

    let seen = imports(&mut events);
    assert_eq!(
        stages(&seen),
        [
            ImportStage::Queued,
            ImportStage::Converting,
            ImportStage::Added
        ]
    );
    assert!(seen.iter().all(|import| import.name == "Notices.pptx"));
    assert!(
        seen.iter()
            .any(|import| import.done == Some(2) && import.total == Some(2)),
        "slide by slide: {seen:?}"
    );
    assert_eq!(seen.last().unwrap().id.as_deref(), Some(id.as_str()));
}

#[tokio::test]
async fn slides_that_look_the_same_share_a_picture() {
    let setup = Setup::new("repeated", true).await;
    *setup.apps.mode.lock().unwrap() = Mode::Repeated;
    let receipt = setup.import("Sermon.pptx", b"PK repeated").await.unwrap();
    let id = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let read = setup.item(&id).await;
    assert_eq!(read.issues, []);
    let images: Vec<String> =
        serde_json::from_value(read.item["content"]["images"].clone()).unwrap();
    assert_eq!(images.len(), 3, "every slide keeps its place");
    assert_eq!(images[0], images[2]);
    let assets = asset_refs(&read.item);
    assert_eq!(assets.len(), 3, "the file and two pictures: {assets:?}");

    // The same when the pictures are made again for a changed file.
    std::fs::write(setup.file(&id).await, b"PK repeated again").unwrap();
    setup.preview(&id).await.unwrap();
    let item = kept(&setup, &id, &hash_of(b"PK repeated again")).await;
    assert_eq!(item["content"]["images"].as_array().unwrap().len(), 3);
    assert_eq!(item["assets"].as_array().unwrap().len(), 3);
    assert_eq!(setup.item(&id).await.issues, []);
}

#[tokio::test]
async fn a_file_that_fails_is_not_added_and_says_why() {
    let setup = Setup::new("fail", true).await;
    let mut events = setup.core.subscribe();
    *setup.apps.mode.lock().unwrap() = Mode::Fail;
    let error = setup.import("Broken.pptx", b"garbage").await.unwrap_err();
    assert!(matches!(error, ApiError::PresentationAppFailed { .. }));
    assert_eq!(setup.presentations().await, 0, "nothing was added");
    let last = settled(&mut events).await;
    assert_eq!(last.stage, ImportStage::Failed);
    assert_eq!(last.error, Some(error));

    // A file with no slides is never added either.
    *setup.apps.mode.lock().unwrap() = Mode::Nothing;
    assert_eq!(
        setup.import("Blank.pptx", b"no slides").await,
        Err(ApiError::PresentationNotImported {
            file: "Blank.pptx".into(),
            reason: "no_slides".into()
        })
    );
    // Nor is one nothing here can convert.
    setup.apps.installed.store(false, Ordering::Relaxed);
    *setup.apps.mode.lock().unwrap() = Mode::Pictures;
    assert_eq!(
        setup.import("Talk.odp", b"impress").await,
        Err(ApiError::NoPresentationApp {
            kind: "impress".into()
        })
    );
    // Nor what isn't a presentation.
    assert!(matches!(
        setup.import("Clip.mp4", b"video").await,
        Err(ApiError::PresentationNotImported { reason, .. }) if reason == "unknown"
    ));
    assert_eq!(setup.presentations().await, 0);
}

#[tokio::test]
async fn a_file_removed_part_way_is_not_added() {
    let setup = Setup::new("removed", true).await;
    *setup.apps.mode.lock().unwrap() = Mode::DeleteFile;
    assert_eq!(
        setup.import("Notices.pptx", b"slides").await,
        Err(ApiError::PresentationNotImported {
            file: "Notices.pptx".into(),
            reason: "missing".into()
        })
    );
    assert_eq!(setup.presentations().await, 0);
    // Nor one that isn't there at all.
    let gone = setup.dir.0.join("Gone.pdf");
    assert!(matches!(
        setup
            .core
            .dispatch(AddPresentation {
                paths: vec![gone.to_string_lossy().into_owned()],
            })
            .await,
        Err(ApiError::PresentationNotImported { reason, .. }) if reason == "missing"
    ));
}

#[tokio::test]
async fn cancelling_part_way_leaves_nothing_and_queued_files_wait_their_turn() {
    let setup = Setup::new("cancel", true).await;
    *setup.apps.mode.lock().unwrap() = Mode::WaitForStop;
    let mut events = setup.core.subscribe();
    let paths: Vec<String> = ["One.pptx", "Two.pptx"]
        .iter()
        .map(|name| {
            let file = setup.dir.0.join(name);
            std::fs::write(&file, name.as_bytes()).unwrap();
            file.to_string_lossy().into_owned()
        })
        .collect();
    let core = setup.core.clone();
    let importing = tokio::spawn(async move { core.dispatch(AddPresentation { paths }).await });

    // Wait until the first file is part-way through.
    let mut seen = Vec::new();
    let first = loop {
        let record = events.recv().await.unwrap();
        if let Event::PresentationImportChanged { import } = record.event {
            seen.push(import.clone());
            if import.done == Some(1) {
                break import;
            }
        }
    };
    // The second is waiting its turn.
    assert!(
        seen.iter()
            .any(|import| import.name == "Two.pptx" && import.stage == ImportStage::Queued)
    );
    assert!(
        !seen
            .iter()
            .any(|import| import.name == "Two.pptx" && import.stage == ImportStage::Converting)
    );
    setup
        .core
        .dispatch(opal_api::CancelImport {
            job: Some(first.job),
        })
        .await
        .unwrap();
    // The second goes on once the first has stopped; then it is stopped too.
    loop {
        let record = events.recv().await.unwrap();
        if let Event::PresentationImportChanged { import } = record.event
            && import.name == "Two.pptx"
            && import.done == Some(1)
        {
            break;
        }
    }
    setup
        .core
        .dispatch(opal_api::CancelImport { job: None })
        .await
        .unwrap();
    assert!(importing.await.unwrap().is_err(), "nothing was added");
    let mut finished: Vec<ImportStage> = imports(&mut events)
        .into_iter()
        .filter(|import| import.stage.finished())
        .map(|import| import.stage)
        .collect();
    finished.dedup();
    assert_eq!(finished, [ImportStage::Cancelled]);
    assert_eq!(setup.presentations().await, 0);
    let incoming = setup.library.join(opal_library::INCOMING_DIR);
    let stored = std::fs::read_dir(&incoming).map_or(0, Iterator::count);
    assert_eq!(stored, 0, "no files were copied into the library");
}

#[tokio::test]
async fn pictures_are_kept_with_the_item_and_made_again_when_its_file_changes() {
    let setup = Setup::new("keep", true).await;
    let sermon = setup.add("sermon.pptx", b"first version").await;
    setup.as_pictures(&sermon).await;
    let item = kept(&setup, &sermon, &hash_of(b"first version")).await;
    let images: Vec<String> = serde_json::from_value(item["content"]["images"].clone()).unwrap();
    assert_eq!(images.len(), 2);
    let assets = asset_refs(&item);
    for image in &images {
        assert!(
            assets.contains(image),
            "{image} is one of the item's assets"
        );
        let asset = opal_model::AssetRef::new(image.clone());
        let stored = opal_library::asset_path(&setup.library, &asset).unwrap();
        assert!(stored.is_file(), "the picture is in the library");
    }
    assert_eq!(setup.item(&sermon).await.issues, []);
    // They're in the item's own folder, named by slide.
    let paths: Vec<&str> = item["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    assert!(
        paths.iter().any(|p| p.ends_with(".opal.files/Slide 1.png")),
        "{paths:?}"
    );

    // The kept pictures show from now on, without the app.
    setup.preview(&sermon).await.unwrap();
    assert_eq!(setup.apps.log(), Vec::<String>::new());

    // The file changed in place (saved in PowerPoint): new pictures.
    std::fs::write(setup.file(&sermon).await, b"second version").unwrap();
    setup.preview(&sermon).await.unwrap();
    let item = kept(&setup, &sermon, &hash_of(b"second version")).await;
    let again: Vec<String> = serde_json::from_value(item["content"]["images"].clone()).unwrap();
    assert_eq!(again.len(), 2);
    assert!(again.iter().all(|image| !images.contains(image)));
    let assets = asset_refs(&item);
    assert_eq!(assets.len(), 3, "the file and its new pictures: {assets:?}");
    assert_eq!(setup.apps.log(), ["pictures powerpoint"]);
}

#[tokio::test]
async fn kept_pictures_show_where_no_app_can_make_them() {
    // Made on one computer…
    let setup = Setup::new("travel", true).await;
    let sermon = setup.add("sermon.key", b"keynote file").await;
    setup.as_pictures(&sermon).await;
    setup.preview(&sermon).await.unwrap();
    kept(&setup, &sermon, &hash_of(b"keynote file")).await;
    let library = setup.library.clone();
    let file = setup.file(&sermon).await;

    // …and opened on another, with no app at all.
    let other = Setup::new("travel-other", false).await;
    other
        .core
        .dispatch(opal_api::OpenLibrary {
            path: library.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let path = library.join(other.item(&sermon).await.info.path);
    other
        .core
        .dispatch(PreviewItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
        .unwrap();
    let preview = other.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);

    // Even out of date, they are better than nothing.
    std::fs::write(&file, b"changed elsewhere").unwrap();
    other
        .core
        .dispatch(PreviewItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
        .unwrap();
    assert_eq!(other.apps.log(), Vec::<String>::new());
    drop(setup);
}

#[tokio::test]
async fn a_slow_presentation_gives_way_to_what_was_chosen_for_preview_after_it() {
    let setup = Setup::new("late", true).await;
    // One whose three pictures are already kept…
    *setup.apps.mode.lock().unwrap() = Mode::Repeated;
    let quick = setup.add("quick.key", b"quick file").await;
    setup.as_pictures(&quick).await;
    setup.preview(&quick).await.unwrap();
    // …and one an app is slow to make pictures of.
    *setup.apps.mode.lock().unwrap() = Mode::Pictures;
    let slow = setup.add("slow.key", b"slow file").await;
    setup.as_pictures(&slow).await;
    std::fs::write(setup.file(&slow).await, b"slow file, changed").unwrap();
    *setup.apps.mode.lock().unwrap() = Mode::Slow;

    let path = setup.library.join(setup.item(&slow).await.info.path);
    let core = setup.core.clone();
    let late = tokio::spawn(async move {
        core.dispatch(PreviewItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    setup.preview(&quick).await.unwrap();

    // The slow one, ready at last, changes nothing: Preview keeps what
    // was chosen after it.
    assert_eq!(late.await.unwrap().unwrap().events, Vec::new());
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 3);
}

#[tokio::test]
async fn pdf_pages_are_not_kept() {
    let setup = Setup::new("pdf", true).await;
    let handout = setup.add("handout.pdf", b"%PDF-1.4 handout").await;
    let receipt = setup.preview(&handout).await.unwrap();
    assert_ne!(receipt.events, []);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let item = setup.item(&handout).await.item;
    assert!(item["content"].get("images").is_none());
    assert_eq!(setup.apps.log(), ["pictures pdf"]);
}

#[tokio::test]
async fn presentations_convert_to_pdf_as_new_items() {
    let setup = Setup::new("convert", true).await;
    let sermon = setup.add("Easter sermon.pptx", b"slides").await;
    let receipt = setup
        .core
        .dispatch(ConvertToPdf { id: sermon.clone() })
        .await
        .unwrap();
    let added = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, title, .. } => Some((id.clone(), title.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(added.1, "Easter sermon");
    let pdf = setup.item(&added.0).await;
    assert_eq!(pdf.item["content"]["type"], "pdf");
    assert_eq!(pdf.item["content"]["fileName"], "Easter sermon.pdf");
    assert_eq!(
        std::fs::read(setup.file(&added.0).await).unwrap(),
        b"%PDF-1.7 made"
    );
    // The PDF is made into pictures as it is added.
    assert_eq!(setup.apps.log(), ["pdf powerpoint", "pictures pdf"]);

    // A PDF is one already; nothing else is a presentation.
    assert!(matches!(
        setup.core.dispatch(ConvertToPdf { id: added.0 }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let song = setup
        .core
        .dispatch(SaveItem {
            item: serde_json::json!({"kind": "song", "title": "Grace", "content": {"sections": []}}),
        })
        .await
        .unwrap();
    let song = song
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    assert!(matches!(
        setup.core.dispatch(ConvertToPdf { id: song }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
async fn converting_says_when_no_app_can() {
    let setup = Setup::new("no-app", false).await;
    let talk = setup.add("talk.odp", b"impress").await;
    assert_eq!(
        setup.core.dispatch(ConvertToPdf { id: talk }).await,
        Err(ApiError::NoPresentationApp {
            kind: "impress".into()
        })
    );
}

#[tokio::test]
async fn set_up_show_opens_powerpoint_and_changes_nothing() {
    let setup = Setup::new("setup", true).await;
    let sermon = setup.add("sermon.pptx", b"slides").await;
    let receipt = setup
        .core
        .dispatch(SetUpSlideShow { id: sermon })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    assert_eq!(setup.apps.log(), ["set up powerpoint"]);
}

#[tokio::test]
async fn presentation_settings_are_kept_and_reach_the_apps() {
    let setup = Setup::new("settings", true).await;
    let apps = setup.core.ask(ListPresentationApps {}).await.unwrap();
    assert_eq!(apps.apps.len(), 3);
    assert!(apps.apps.iter().all(|app| app.used));
    assert!(apps.apps[0].installed && !apps.apps[1].installed);

    let receipt = setup
        .core
        .dispatch(SetPresentations {
            keynote: Some(false),
            slide_timings: Some(true),
            presenter_view: Some(true),
            ..SetPresentations::default()
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::PresentationSettingsChanged { presentations }]
            if presentations.slide_timings && presentations.apps_off == [PresentationApp::Keynote]
    ));
    // The same again changes nothing.
    let again = setup
        .core
        .dispatch(SetPresentations {
            keynote: Some(false),
            ..SetPresentations::default()
        })
        .await
        .unwrap();
    assert_eq!(again.events, []);
    let settings = setup.core.ask(GetSettings {}).await.unwrap();
    assert!(settings.presentations.presenter_view);
    let apps = setup.core.ask(ListPresentationApps {}).await.unwrap();
    assert!(!apps.apps[1].used);

    // A presentation shown live gets them.
    let sermon = setup.add("sermon.pptx", b"slides").await;
    setup.in_its_app(&sermon).await;
    let path = setup.library.join(setup.item(&sermon).await.info.path);
    setup
        .core
        .dispatch(opal_api::LoadItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
        .unwrap();
    let options = setup.apps.options.lock().unwrap().clone().unwrap();
    assert!(options.settings.slide_timings && options.settings.presenter_view);
}

/// Runs `future` on this thread with no runtime around it, as the
/// interface's thread does.
fn block_on<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut context = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(done) = future.as_mut().poll(&mut context) {
            return done;
        }
        std::thread::park();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_show_has_its_pictures_and_is_covered_while_it_steps_to_a_slide() {
    let setup = Setup::new("cover", true).await;
    setup.apps.steps.store(true, Ordering::Relaxed);
    // Added with its pictures, and shown live in its own app.
    let sermon = setup.add("sermon.pptx", b"slides").await;
    setup.in_its_app(&sermon).await;
    let path = setup.library.join(setup.item(&sermon).await.info.path);
    setup
        .core
        .dispatch(opal_api::LoadItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
        .unwrap();
    // Live and the stage display draw each slide's picture.
    let live = setup.core.live_item().borrow().clone().unwrap();
    assert_eq!(live.info.shown_in.as_deref(), Some("PowerPoint"));
    assert_eq!(live.pictures.as_ref().unwrap().pages.len(), 2);

    // Choosing another slide covers the app with a still, steps there, and
    // only then uncovers it. The interface asks from its own thread,
    // outside the runtime.
    setup.apps.log.lock().unwrap().clear();
    let core = setup.core.clone();
    let receipt = std::thread::spawn(move || {
        block_on(core.dispatch(opal_api::GoToSlide { index: 1 })).unwrap()
    })
    .join()
    .unwrap();
    assert!(
        matches!(
            receipt.events[..],
            [Event::LiveSlideChanged { index: Some(1), .. }]
        ),
        "{:?}",
        receipt.events
    );
    assert_eq!(setup.apps.log(), ["cover", "step to 2", "uncover"]);

    // The slide showing needs no cover, and nor does an app that goes
    // straight to a slide.
    setup.apps.log.lock().unwrap().clear();
    setup
        .core
        .dispatch(opal_api::GoToSlide { index: 1 })
        .await
        .unwrap();
    assert_eq!(setup.apps.log(), ["step to 2"]);
    setup.apps.steps.store(false, Ordering::Relaxed);
    setup
        .core
        .dispatch(opal_api::GoToSlide { index: 0 })
        .await
        .unwrap();
    assert_eq!(setup.apps.log(), ["step to 2"]);
}

/// A PowerPoint file with a slide for each of `notes`, in order: `None`
/// for a slide with no notes page, and `hidden` slides left out of a show.
fn pptx(notes: &[Option<&str>], hidden: &[usize]) -> Vec<u8> {
    pptx_timed(notes, hidden, &[])
}

/// [`pptx`], with each slide's `transition` element from `timings` (none
/// for a slide past their end).
fn pptx_timed(notes: &[Option<&str>], hidden: &[usize], timings: &[&str]) -> Vec<u8> {
    use std::fmt::Write as _;
    use std::io::Write as _;
    const NS: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut part = |name: String, text: String| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    };
    let (mut ids, mut links) = (String::new(), String::new());
    for (at, notes) in notes.iter().enumerate() {
        let n = at + 1;
        let _ = write!(ids, r#"<p:sldId id="{}" r:id="rId{n}"/>"#, 255 + n);
        let _ = write!(
            links,
            r#"<Relationship Id="rId{n}" Type="slide" Target="slides/slide{n}.xml"/>"#
        );
        let show = if hidden.contains(&at) {
            r#" show="0""#
        } else {
            ""
        };
        part(
            format!("ppt/slides/slide{n}.xml"),
            format!(
                "<p:sld {NS}{show}><p:cSld/>{}</p:sld>",
                timings.get(at).copied().unwrap_or_default()
            ),
        );
        let Some(notes) = notes else { continue };
        part(
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            format!(
                r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide{n}.xml"/></Relationships>"#
            ),
        );
        let mut paragraphs = String::new();
        for line in notes.lines() {
            // A line after "!" is bold.
            let (look, line) = match line.strip_prefix('!') {
                Some(line) => (r#"<a:rPr b="1"/>"#, line),
                None => ("", line),
            };
            let _ = write!(paragraphs, "<a:p><a:r>{look}<a:t>{line}</a:t></a:r></a:p>");
        }
        part(
            format!("ppt/notesSlides/notesSlide{n}.xml"),
            format!(
                r#"<p:notes {NS}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr><p:txBody>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#
            ),
        );
    }
    part(
        "ppt/presentation.xml".into(),
        format!("<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"),
    );
    part(
        "ppt/_rels/presentation.xml.rels".into(),
        format!(r#"<Relationships xmlns="{RELS}">{links}</Relationships>"#),
    );
    zip.finish().unwrap().into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slide_its_file_times_moves_on_by_itself() {
    let setup = Setup::new("timed", true).await;
    // The first slide moves on after a twentieth of a second; the second
    // (the third in the file, whose second is hidden) waits. The pretend
    // app makes two pictures.
    let file = pptx_timed(
        &[None, None, None],
        &[1],
        &[r#"<p:transition advTm="50"><p:push dir="u"/></p:transition>"#],
    );
    let talk = setup.add("timed.pptx", &file).await;
    setup.as_pictures(&talk).await;
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load).await.unwrap();
    let mut index = None;
    for _ in 0..100 {
        index = setup
            .core
            .ask(opal_api::GetLiveState {})
            .await
            .unwrap()
            .index;
        if index == Some(1) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(index, Some(1), "the first slide moved on");
    // The second has no time of its own, so it stays.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.index, Some(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_font_that_may_not_be_embedded_is_listed_before_its_item_is_sent() {
    let setup = Setup::new("restricted-font", false).await;
    let talk = setup.add("talk.pptx", &pptx(&[None, None], &[])).await;
    let restricted = || async {
        let ask = opal_api::ListRestrictedFonts {
            items: vec![talk.clone()],
        };
        setup.core.ask(ask).await.unwrap().fonts
    };
    let add = |name: &str, kind: u16| {
        // A font file with only the table that says who may embed it.
        let mut font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        font.extend_from_slice(b"OS/2");
        font.extend_from_slice(&[0; 4]);
        font.extend_from_slice(&28_u32.to_be_bytes());
        font.extend_from_slice(&10_u32.to_be_bytes());
        font.extend_from_slice(&[0; 8]);
        font.extend_from_slice(&kind.to_be_bytes());
        let file = setup.dir.0.join(format!("{name}.ttf"));
        std::fs::write(&file, font).unwrap();
        setup.core.dispatch(opal_api::SetPresentationFont {
            id: talk.clone(),
            font: name.to_owned(),
            replacement: None,
            file: Some(file.to_string_lossy().into_owned()),
        })
    };
    assert_eq!(restricted().await, [] as [&str; 0]);
    // One anyone may embed, and one its maker keeps to its buyers.
    add("Open", 0).await.unwrap();
    assert_eq!(restricted().await, [] as [&str; 0]);
    add("Closed", 0x0002).await.unwrap();
    assert_eq!(restricted().await, ["Closed"]);
    let fonts = setup.item(&talk).await.item["content"]["fonts"].clone();
    assert_eq!(fonts[0]["faces"][0]["embeddable"], true);
    assert_eq!(fonts[1]["faces"][0]["embeddable"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slides_video_in_preview_takes_the_preview_media_controls() {
    let setup = Setup::new("slide-video-preview", true).await;
    let play = || {
        setup.core.dispatch(opal_api::PreviewControlMedia {
            action: opal_api::MediaAction::Play,
            seconds: None,
            volume: None,
        })
    };
    // Nothing in Preview plays yet.
    assert!(matches!(
        play().await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let talk = setup.add("talk.pptx", &pptx(&[None, None], &[])).await;
    setup.as_pictures(&talk).await;
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let preview = PreviewItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(preview).await.unwrap();
    // A slide may have a video or sound of its own, which the outputs
    // know of: the controls reach them.
    let events = play().await.unwrap().events;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::PreviewMediaControlled { .. })),
        "{events:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_timed_presentation_plays_through_in_preview_when_asked() {
    let setup = Setup::new("timed-preview", true).await;
    let play = |on| setup.core.dispatch(opal_api::PlayPreviewTimings { on });
    // Nothing in Preview is timed yet.
    assert!(matches!(
        play(None).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // The first slide moves on after a twentieth of a second; the second
    // waits.
    let file = pptx_timed(&[None, None], &[], &[r#"<p:transition advTm="50"/>"#]);
    let talk = setup.add("timed.pptx", &file).await;
    setup.as_pictures(&talk).await;
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let preview = || async {
        setup
            .core
            .dispatch(PreviewItem {
                path: path.to_string_lossy().into_owned(),
                variation: None,
                languages: None,
            })
            .await
            .unwrap();
    };
    let state = || async { setup.core.ask(opal_api::GetPreviewState {}).await.unwrap() };
    preview().await;
    // It waits in Preview until its timings are played.
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let now = state().await;
    assert_eq!((now.index, now.timings_playing), (Some(0), false));
    assert_eq!(now.timing_left, None);

    let receipt = play(None).await.unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::PreviewChanged { .. }))
    );
    let mut now = state().await;
    assert!(now.timings_playing);
    for _ in 0..100 {
        if now.index == Some(1) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        now = state().await;
    }
    assert_eq!(now.index, Some(1), "the first slide moved on");
    // The last slide stays, with nothing left to count. Nothing went live.
    assert_eq!(now.timing_left, None);
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.index, None);

    // Stopped, and stopped again by another item coming to Preview.
    play(Some(false)).await.unwrap();
    assert!(!state().await.timings_playing);
    play(Some(true)).await.unwrap();
    preview().await;
    let now = state().await;
    assert_eq!((now.index, now.timings_playing), (Some(0), false));
}

#[tokio::test(flavor = "multi_thread")]
async fn slide_timings_can_be_turned_off_for_what_is_live_a_presentation_or_the_computer() {
    let setup = Setup::new("timings-off", true).await;
    // Nothing live is timed yet, so there is nothing to turn off.
    assert!(matches!(
        setup
            .core
            .dispatch(opal_api::SetLiveTimings { on: None })
            .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // The first slide moves on after a minute; the second waits.
    let file = pptx_timed(&[None, None], &[], &[r#"<p:transition advTm="60000"/>"#]);
    let talk = setup.add("timed.pptx", &file).await;
    setup.as_pictures(&talk).await;
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = || {
        setup.core.dispatch(opal_api::LoadItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
    };
    let live = || async { setup.core.ask(opal_api::GetLiveState {}).await.unwrap() };
    load().await.unwrap();
    let now = live().await;
    assert_eq!(now.timings, [Some(60.0), None]);
    assert!(now.timings_on);
    assert!(
        now.timing_left
            .is_some_and(|left| left > 50.0 && left <= 60.0)
    );

    // Off for what is live: nothing is left to count, and it says so.
    let receipt = setup
        .core
        .dispatch(opal_api::SetLiveTimings { on: None })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::AdvanceChanged { .. }))
    );
    let now = live().await;
    assert!(!now.timings_on);
    assert_eq!(now.timing_left, None);
    assert_eq!(now.timings, [Some(60.0), None], "the times are still known");
    // The next item to go live keeps its times again.
    load().await.unwrap();
    assert!(live().await.timings_on);

    // Off for the computer: it waits, in Preview too.
    setup
        .core
        .dispatch(opal_api::SetPresentations {
            powerpoint: None,
            keynote: None,
            libreoffice: None,
            slide_timings: None,
            timings_off: Some(true),
            notes_off: None,
            presenter_view: None,
            click_plays_builds: None,
            app_chooses_screen: None,
        })
        .await
        .unwrap();
    let now = live().await;
    assert!(!now.timings_on);
    assert_eq!(now.timing_left, None);
    // It can still be turned on for what is live.
    setup
        .core
        .dispatch(opal_api::SetLiveTimings { on: Some(true) })
        .await
        .unwrap();
    assert!(live().await.timing_left.is_some());

    // The presentation's own choice wins over the computer's.
    let choose = |timings: Option<bool>| {
        setup.core.dispatch(opal_api::SetPresentationTimings {
            id: talk.clone(),
            timings,
        })
    };
    choose(Some(true)).await.unwrap();
    assert_eq!(setup.item(&talk).await.item["content"]["timings"], true);
    load().await.unwrap();
    assert!(live().await.timings_on);
    setup.preview(&talk).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.timings, [Some(60.0), None]);
    assert!(preview.timings_on);
    choose(None).await.unwrap();
    assert_eq!(setup.item(&talk).await.item["content"].get("timings"), None);
    load().await.unwrap();
    assert!(!live().await.timings_on);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_timed_slide_waits_while_its_timings_are_off() {
    let setup = Setup::new("timings-wait", true).await;
    let file = pptx_timed(&[None, None], &[], &[r#"<p:transition advTm="50"/>"#]);
    let talk = setup.add("timed.pptx", &file).await;
    setup.as_pictures(&talk).await;
    setup
        .core
        .dispatch(opal_api::SetPresentationTimings {
            id: talk.clone(),
            timings: Some(false),
        })
        .await
        .unwrap();
    let path = setup.library.join(setup.item(&talk).await.info.path);
    setup
        .core
        .dispatch(opal_api::LoadItem {
            path: path.to_string_lossy().into_owned(),
            variation: None,
            languages: None,
        })
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.index, Some(0), "it waited");
    // Turned on, it has its whole time again and then moves on.
    setup
        .core
        .dispatch(opal_api::SetLiveTimings { on: Some(true) })
        .await
        .unwrap();
    let mut index = None;
    for _ in 0..100 {
        index = setup
            .core
            .ask(opal_api::GetLiveState {})
            .await
            .unwrap()
            .index;
        if index == Some(1) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(index, Some(1));
}

/// A files port that remembers what it was asked to open.
#[derive(Default)]
struct Opened(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Opened {
    fn reveal(&self, _path: &std::path::Path) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, path: &std::path::Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

/// An entry of a service says what sort of file its presentation is, so
/// the entry's menu can offer to open it.
#[tokio::test]
async fn a_service_entry_says_what_sort_of_presentation_it_is() {
    let dir = TempDir::new("entry-type");
    let cache = TempDir::new("entry-type-cache");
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
    let source = dir.0.join("talk.pptx");
    std::fs::write(&source, pptx(&[None], &[])).unwrap();
    let receipt = core
        .dispatch(AddPresentation {
            paths: vec![source.to_string_lossy().into_owned()],
        })
        .await
        .unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    core.dispatch(opal_api::NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(opal_api::AddToService {
        item: talk,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let service = core
        .ask(opal_api::GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(service.entries[0].item_type.as_deref(), Some("powerpoint"));
}

#[tokio::test]
async fn a_presentation_opens_to_be_edited_and_follows_its_file_once_saved() {
    let dir = TempDir::new("edit-file");
    let cache = TempDir::new("edit-file-cache");
    let opened = Arc::new(Opened::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(opened.clone())
        .spawn();
    let library = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: library.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let source = dir.0.join("talk.pptx");
    let first = pptx(&[None], &[]);
    std::fs::write(&source, &first).unwrap();
    let receipt = core
        .dispatch(AddPresentation {
            paths: vec![source.to_string_lossy().into_owned()],
        })
        .await
        .unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let item = || async {
        core.ask(opal_api::GetItem { id: talk.clone() })
            .await
            .unwrap()
            .item
    };
    assert_eq!(item().await["content"]["asset"], hash_of(&first));

    // It is the library's own copy that opens, not the file it came from.
    core.dispatch(opal_api::EditPresentationFile { id: talk.clone() })
        .await
        .unwrap();
    let file = opened.0.lock().unwrap().pop().unwrap();
    assert!(file.starts_with(&library), "{file:?}");
    assert_eq!(std::fs::read(&file).unwrap(), first);

    // Saved again in its app: the item follows what the file holds now,
    // and says so as a change from outside.
    let second = pptx(&[None, None], &[]);
    std::fs::write(&file, &second).unwrap();
    let receipt = core.dispatch(opal_api::Rescan {}).await.unwrap();
    assert!(
        receipt.events.iter().any(|event| matches!(
            event,
            Event::LibraryItemChanged { id, external: true, .. } if *id == talk
        )),
        "{:?}",
        receipt.events
    );
    let now = item().await;
    assert_eq!(now["content"]["asset"], hash_of(&second));
    assert_eq!(
        now["assets"][0]["blake3"],
        hash_of(&second).trim_start_matches("blake3:")
    );
    assert_eq!(
        now["assets"].as_array().unwrap().len(),
        1,
        "still the one file: {now}"
    );
    // Nothing more to follow.
    let receipt = core.dispatch(opal_api::Rescan {}).await.unwrap();
    assert!(
        !receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::LibraryItemChanged { .. }))
    );

    // Only a presentation has a file to edit this way.
    assert!(
        core.dispatch(opal_api::EditPresentationFile {
            id: "01a2b70b-5a41-7182-b0ef-16a8c83d9224".into()
        })
        .await
        .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn speaker_notes_go_with_the_slides_in_preview_and_live() {
    let setup = Setup::new("notes", true).await;
    // Three slides, the second hidden: the show (and the pretend app's
    // two pictures) has the first and the third.
    let file = pptx(
        &[
            Some("Welcome everyone\n!Mention the picnic"),
            Some("Hidden"),
            None,
        ],
        &[1],
    );
    let talk = setup.add("talk.pptx", &file).await;
    setup.in_its_app(&talk).await;

    // Shown in its own app: Preview has its pictures, and its notes.
    setup.preview(&talk).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);
    assert_eq!(preview.notes, ["Welcome everyone\nMention the picnic", ""]);
    // The bold line is marked, counted in characters.
    let bold = opal_api::TextMark {
        start: 17,
        end: 35,
        bold: true,
        ..opal_api::TextMark::default()
    };
    assert_eq!(preview.notes_marks, [vec![bold], vec![]]);

    // Live in its app, the notes still go with its slides.
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load.clone()).await.unwrap();
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().shown_in.as_deref(), Some("PowerPoint"));
    assert_eq!(live.notes, ["Welcome everyone\nMention the picnic", ""]);
    assert_eq!(live.notes_marks, [vec![bold], vec![]]);

    // And shown as pictures.
    setup.as_pictures(&talk).await;
    setup.core.dispatch(load).await.unwrap();
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().shown_in, None);
    assert_eq!(live.notes, ["Welcome everyone\nMention the picnic", ""]);
    assert_eq!(live.notes_marks, [vec![bold], vec![]]);

    // A presentation without notes has none, and nor does a file whose
    // slides don't match the slides shown (here four, for two pictures).
    for (name, file) in [
        ("plain.pptx", pptx(&[None, None], &[])),
        (
            "long.pptx",
            pptx(&[Some("One"), None, None, Some("Four")], &[]),
        ),
    ] {
        let other = setup.add(name, &file).await;
        setup.preview(&other).await.unwrap();
        let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
        assert_eq!(preview.slides.len(), 2, "{name}");
        assert_eq!(preview.notes, Vec::<String>::new(), "{name}");
    }
}

/// Something that draws presentations: two slides for any file whose
/// bytes start `PK`, the second with a chart it leaves out. It notes each
/// file it is asked to draw.
struct FakeDrawer {
    root: PathBuf,
    asked: Mutex<Vec<String>>,
    /// The font choices it was last asked to draw with.
    fonts: Mutex<opal_core::ports::DrawFonts>,
}

impl opal_core::ports::DrawPort for FakeDrawer {
    fn draw(
        &self,
        path: PathBuf,
        hash: String,
        fonts: opal_core::ports::DrawFonts,
        _progress: opal_core::ports::Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(hash.clone());
            *self.fonts.lock().unwrap() = fonts.clone();
            let bytes = std::fs::read(&path).unwrap_or_default();
            if !bytes.starts_with(b"PK") {
                return Err(ApiError::PresentationNotImported {
                    file: "it".into(),
                    reason: "unreadable".into(),
                });
            }
            let mut pages = Vec::new();
            for page in 1..=2 {
                let png = format!("drawn {hash} {page}").into_bytes();
                let name = hash_of(&png).trim_start_matches("blake3:").to_owned();
                let folder = self.root.join("assets").join(&name[..2]);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join(format!("{name}.png")), &png).unwrap();
                pages.push(name);
            }
            Ok(SlidePictures {
                root: self.root.clone(),
                pages,
                missing: vec![Vec::new(), vec!["chart".to_owned()]],
                // It names one font, which nothing here has.
                fonts: vec![opal_api::PresentationFont {
                    name: "Gotham".into(),
                    slides: 2,
                    source: if fonts.files.iter().any(|(name, _)| name == "Gotham") {
                        "added"
                    } else if fonts.replacements.contains_key("Gotham") {
                        "replaced"
                    } else {
                        "missing"
                    }
                    .into(),
                    other: fonts.replacements.get("Gotham").cloned(),
                }],
                ..SlidePictures::default()
            })
        })
    }

    fn fonts_missing(&self, files: &[(String, opal_core::ports::DrawFonts)]) -> Vec<Vec<String>> {
        // Known for the files it has drawn, as it drew them.
        let asked = self.asked.lock().unwrap();
        files
            .iter()
            .map(|(hash, fonts)| {
                let chosen = fonts.files.iter().any(|(name, _)| name == "Gotham")
                    || fonts.replacements.contains_key("Gotham");
                if chosen || !asked.contains(hash) {
                    Vec::new()
                } else {
                    vec!["Gotham".to_owned()]
                }
            })
            .collect()
    }
}

/// Waits until `done` says so, for a couple of seconds at most: for work
/// that goes on after a command has answered.
async fn soon(mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if done().await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Why slide `index` of item `id` has no thumbnail, if it has none.
async fn thumbnail_missing(
    setup: &Setup,
    id: &str,
    index: u32,
) -> Option<opal_api::ThumbnailMissing> {
    let thumbnail = opal_api::GetThumbnail {
        id: id.to_owned(),
        index: Some(index),
        library: None,
    };
    setup.core.ask(thumbnail).await.unwrap().missing
}

#[tokio::test(flavor = "multi_thread")]
async fn opal_draws_the_powerpoint_files_it_can_read_with_no_app() {
    let drawn = TempDir::new("drawn-pictures");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    // No app is installed.
    let setup = Setup::with("drawn", false, Some(drawer.clone())).await;
    let file = pptx(&[Some("Welcome everyone"), None], &[]);
    let receipt = setup.import("talk.pptx", &file).await.unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    // No app was asked for pictures, and none are kept with the item: the
    // file is all that is needed to draw it anywhere.
    assert_eq!(setup.apps.log.lock().unwrap().as_slice(), [] as [String; 0]);
    let item = setup.item(&talk).await.item;
    assert_eq!(item["content"].get("images"), None);
    assert_eq!(item["content"].get("show"), None);
    // It was added without waiting for its slides: they are drawn
    // afterwards, out of the way.
    soon(async || !drawer.asked.lock().unwrap().is_empty()).await;
    assert_eq!(
        drawer.asked.lock().unwrap().as_slice(),
        [hash_of(&file).trim_start_matches("blake3:")]
    );

    // Preview and Live show Opal's pictures, with the file's notes and
    // what each slide is missing.
    setup.preview(&talk).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);
    assert_eq!(preview.notes, ["Welcome everyone", ""]);
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load.clone()).await.unwrap();
    let live = setup.core.live_item().borrow().clone().unwrap();
    assert_eq!(live.info.shown_in, None);
    let pictures = live.pictures.as_ref().unwrap();
    assert_eq!(pictures.pages.len(), 2);
    assert_eq!(pictures.missing, [vec![], vec!["chart".to_owned()]]);
    assert_eq!(pictures.notes, ["Welcome everyone", ""]);
    assert_eq!(setup.apps.log.lock().unwrap().as_slice(), [] as [String; 0]);

    // Its thumbnails are drawn from the file too, not looked for among
    // pictures kept with it (nothing here draws them).
    assert_eq!(
        thumbnail_missing(&setup, &talk, 1).await,
        Some(opal_api::ThumbnailMissing::Unreadable)
    );

    // The older format isn't read: it needs an app, as before.
    let error = setup.import("old.ppt", b"slides").await.unwrap_err();
    assert!(
        matches!(error, ApiError::NoPresentationApp { .. }),
        "{error:?}"
    );

    // A file Opal can't read after all is converted by an app instead,
    // and its pictures kept.
    let other = setup.add("damaged.pptx", b"slides").await;
    let kept = setup.item(&other).await.item;
    assert_eq!(kept["content"]["images"].as_array().map(Vec::len), Some(2));
    setup.preview(&other).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);

    // Nothing stood in for the slide with a chart, with no app to make
    // its picture.
    assert_eq!(pictures.stand_ins, Vec::<usize>::new());
    an_apps_picture_stands_in_for_a_chart(&setup, &talk).await;
}

#[tokio::test]
async fn opal_draws_a_powerpoint_files_pictures_where_no_app_can() {
    let drawn = TempDir::new("drawn-fallback");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    // No app is installed.
    let setup = Setup::with("fallback", false, Some(drawer.clone())).await;
    let file = pptx(&[None, None], &[]);
    let receipt = setup.import("talk.pptx", &file).await.unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    // Shown as pictures, it still shows: Opal draws them.
    setup.as_pictures(&talk).await;
    setup.preview(&talk).await.unwrap();
    let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides.len(), 2);
    // Those pictures aren't kept with the item: an app's are made once
    // one can.
    let item = setup.item(&talk).await.item;
    assert_eq!(item["content"].get("images"), None);
}

/// Added where there is an app, a slide with a chart shows the app's
/// picture of it, kept with the item, and the other is still Opal's.
async fn an_apps_picture_stands_in_for_a_chart(setup: &Setup, talk: &str) {
    setup.apps.installed.store(true, Ordering::Relaxed);
    let charts = setup.add("charts.pptx", &pptx(&[None, None], &[])).await;
    setup.apps.installed.store(true, Ordering::Relaxed);
    // That picture is made once the item is in the library.
    soon(async || {
        let item = setup.item(&charts).await.item;
        item["content"].get("images").is_some()
    })
    .await;
    setup.apps.installed.store(false, Ordering::Relaxed);
    setup.apps.log.lock().unwrap().clear();
    let kept = setup.item(&charts).await.item["content"]["images"].clone();
    let kept: Vec<String> = serde_json::from_value(kept).unwrap();
    assert_eq!(kept.len(), 2);
    let path = setup.library.join(setup.item(&charts).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load).await.unwrap();
    let live = setup.core.live_item().borrow().clone().unwrap();
    assert_eq!(live.info.stand_ins, [1]);
    assert_eq!(live.info.undrawn, [vec![], vec!["chart".to_owned()]]);
    let pictures = live.pictures.as_ref().unwrap();
    assert_eq!(format!("blake3:{}", pictures.pages[1]), kept[1]);
    assert_ne!(format!("blake3:{}", pictures.pages[0]), kept[0]);
    assert!(
        pictures
            .pages
            .iter()
            .all(|page| pictures.picture(page).is_file())
    );

    // How it is shown can be chosen, and put back to the usual way.
    let choose = |show: Option<&str>| {
        setup.core.dispatch(opal_api::SetPresentationShow {
            id: talk.to_owned(),
            show: show.map(str::to_owned),
        })
    };
    choose(Some("live")).await.unwrap();
    assert_eq!(setup.item(talk).await.item["content"]["show"], "live");
    assert!(matches!(
        choose(Some("sideways")).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    choose(None).await.unwrap();
    assert_eq!(setup.item(talk).await.item["content"].get("show"), None);
}

#[tokio::test]
async fn a_linked_sound_found_beside_the_file_is_kept_with_the_item() {
    // The file links to a sound on another computer's drive.
    const FILE: &[u8] = include_bytes!("../../opal-pptx-draw/tests/presentations/linked.pptx");
    let drawn = TempDir::new("drawn-linked");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    let setup = Setup::with("linked", false, Some(drawer)).await;
    std::fs::write(setup.dir.0.join("Opening song.mp3"), b"a song").unwrap();
    let receipt = setup.import("linked.pptx", FILE).await.unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let item = setup.item(&talk).await.item;
    let linked = item["content"]["linked"].as_array().unwrap();
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0]["link"], "file:///D:/Music/Opening%20song.mp3");
    // The copy is one of the item's files, under the sound's own name.
    let hash = linked[0]["asset"]
        .as_str()
        .unwrap()
        .trim_start_matches("blake3:");
    let entry = item["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["blake3"] == hash)
        .expect("the sound is listed");
    let path = entry["path"].as_str().unwrap();
    assert!(path.ends_with("Opening song.mp3"), "{path}");
    assert_eq!(std::fs::read(setup.library.join(path)).unwrap(), b"a song");
}

/// The `blake3:` references of the files an item (as JSON) lists.
#[tokio::test]
async fn next_plays_a_drawn_slides_builds_before_it_moves_on() {
    // Two clicks on the first slide: each brings a shape in.
    const CLICK: &str = r#"<p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn presetID="1" presetClass="entr" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:cTn dur="1"/><p:tgtEl><p:spTgt spid="SHAPE"/></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#;
    let timing = format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn nodeType="mainSeq"><p:childTnLst>{}{}</p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#,
        CLICK.replace("SHAPE", "2"),
        CLICK.replace("SHAPE", "3"),
    );
    let drawn = TempDir::new("drawn-builds");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    let setup = Setup::with("builds", false, Some(drawer)).await;
    let file = pptx_timed(&[None, None], &[], &[&timing]);
    let receipt = setup.import("builds.pptx", &file).await.unwrap();
    let talk = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load).await.unwrap();
    let at = || async {
        let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
        (live.index, live.build)
    };
    assert_eq!(at().await, (Some(0), 0));
    let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.builds, 2);
    // Each press plays a build, and says so; then the next slide comes.
    let receipt = setup.core.dispatch(opal_api::NextSlide {}).await.unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::LiveSlideChanged {
            index: Some(0),
            build: 1,
            ..
        }
    )));
    setup.core.dispatch(opal_api::NextSlide {}).await.unwrap();
    assert_eq!(at().await, (Some(0), 2));
    setup.core.dispatch(opal_api::NextSlide {}).await.unwrap();
    assert_eq!(at().await, (Some(1), 0));
    // Back shows the slide before as it was left, and undoes its builds
    // one by one.
    setup
        .core
        .dispatch(opal_api::PreviousSlide {})
        .await
        .unwrap();
    assert_eq!(at().await, (Some(0), 2));
    setup
        .core
        .dispatch(opal_api::PreviousSlide {})
        .await
        .unwrap();
    assert_eq!(at().await, (Some(0), 1));
    // Going to a slide shows it from its start, the live one too.
    let again = opal_api::GoToSlide { index: 0 };
    setup.core.dispatch(again).await.unwrap();
    assert_eq!(at().await, (Some(0), 0));

    // Preview steps through them the same way, on its own count.
    setup.preview(&talk).await.unwrap();
    let previewed = || async {
        let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
        (preview.index, preview.build, preview.builds)
    };
    let next = opal_api::PreviewNextSlide {};
    let back = opal_api::PreviewPreviousSlide {};
    assert_eq!(previewed().await, (Some(0), 0, 2));
    let receipt = setup.core.dispatch(next.clone()).await.unwrap();
    assert!(receipt.events.contains(&Event::PreviewChanged {
        count: 2,
        index: Some(0),
        build: 1,
    }));
    setup.core.dispatch(next.clone()).await.unwrap();
    setup.core.dispatch(next.clone()).await.unwrap();
    assert_eq!(previewed().await, (Some(1), 0, 0));
    // It stays at the last slide.
    setup.core.dispatch(next).await.unwrap();
    assert_eq!(previewed().await, (Some(1), 0, 0));
    setup.core.dispatch(back.clone()).await.unwrap();
    assert_eq!(previewed().await, (Some(0), 2, 2));
    setup.core.dispatch(back).await.unwrap();
    assert_eq!(previewed().await, (Some(0), 1, 2));
    // A slide chosen by hand starts again, and Live kept its own place.
    let other = opal_api::PreviewGoToSlide { index: 1 };
    setup.core.dispatch(other).await.unwrap();
    let first = opal_api::PreviewGoToSlide { index: 0 };
    setup.core.dispatch(first).await.unwrap();
    assert_eq!(previewed().await, (Some(0), 0, 2));
    assert_eq!(at().await, (Some(0), 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_timings_wait_for_a_slides_builds() {
    // The first slide moves on a twentieth of a second after its click.
    const TIMED: &str = r#"<p:transition advTm="50"/><p:timing><p:tnLst><p:par><p:cTn nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn nodeType="mainSeq"><p:childTnLst><p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn presetID="1" presetClass="entr" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:cTn dur="1"/><p:tgtEl><p:spTgt spid="2"/></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;
    let drawn = TempDir::new("drawn-timed-builds");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    let setup = Setup::with("timed-builds", false, Some(drawer)).await;
    let file = pptx_timed(&[None, None], &[], &[TIMED]);
    let talk = setup.add("timed-builds.pptx", &file).await;
    setup.preview(&talk).await.unwrap();
    let on = opal_api::PlayPreviewTimings { on: Some(true) };
    setup.core.dispatch(on).await.unwrap();
    let state = || async { setup.core.ask(opal_api::GetPreviewState {}).await.unwrap() };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let now = state().await;
    assert_eq!((now.index, now.build, now.builds), (Some(0), 0, 1));
    // Its click played, the slide's time runs.
    let next = opal_api::PreviewNextSlide {};
    setup.core.dispatch(next).await.unwrap();
    let mut now = state().await;
    for _ in 0..100 {
        if now.index == Some(1) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        now = state().await;
    }
    assert_eq!(now.index, Some(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn speaker_notes_show_as_the_presentation_the_computer_or_the_panel_says() {
    let setup = Setup::new("notes-shown", true).await;
    let talk = setup
        .add("talk.pptx", &pptx(&[Some("Welcome"), None], &[]))
        .await;
    let shown = || async {
        let preview = setup.core.ask(opal_api::GetPreviewState {}).await.unwrap();
        let live = setup.core.ask(opal_api::GetLiveState {}).await.unwrap();
        (preview.notes_on, live.notes_on)
    };
    setup.preview(&talk).await.unwrap();
    setup.core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(shown().await, (true, true));
    // Each panel hides them for what it holds.
    let hide = opal_api::ShowPreviewNotes { on: None };
    let receipt = setup.core.dispatch(hide).await.unwrap();
    assert!(receipt.events.contains(&Event::SlideNotesShown {
        preview: true,
        on: false,
    }));
    assert_eq!(shown().await, (false, true));
    let hide = opal_api::ShowLiveNotes { on: Some(false) };
    setup.core.dispatch(hide).await.unwrap();
    assert_eq!(shown().await, (false, false));
    // Another item starts as the presentation says, else the computer.
    setup.preview(&talk).await.unwrap();
    setup.core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(shown().await, (true, true));
    let off = opal_api::SetPresentations {
        powerpoint: None,
        keynote: None,
        libreoffice: None,
        slide_timings: None,
        timings_off: None,
        notes_off: Some(true),
        presenter_view: None,
        click_plays_builds: None,
        app_chooses_screen: None,
    };
    setup.core.dispatch(off).await.unwrap();
    assert_eq!(shown().await, (false, false));
    let own = opal_api::SetPresentationNotes {
        id: talk.clone(),
        notes: Some(true),
    };
    setup.core.dispatch(own).await.unwrap();
    setup.preview(&talk).await.unwrap();
    assert!(shown().await.0);
    assert_eq!(setup.item(&talk).await.item["content"]["notes"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_presentations_file_says_its_size_and_slides() {
    let setup = Setup::new("file-details", true).await;
    // Three slides, one hidden: two are shown.
    let file = pptx(&[None, None, None], &[1]);
    let talk = setup.add("talk.pptx", &file).await;
    let ask = opal_api::GetFileDetails { id: talk.clone() };
    let details = setup.core.ask(ask).await.unwrap();
    assert_eq!(details.size, Some(file.len() as u64));
    assert_eq!(details.slides, Some(2));
    assert_eq!((details.format, details.codec), (None, None));
}

fn asset_refs(item: &serde_json::Value) -> Vec<String> {
    item["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| format!("blake3:{}", entry["blake3"].as_str().unwrap()))
        .collect()
}

#[tokio::test]
async fn a_drawn_presentations_fonts_are_listed_and_dealt_with_in_its_item() {
    let drawn = TempDir::new("font-pictures");
    let drawer = Arc::new(FakeDrawer {
        root: drawn.0.clone(),
        asked: Mutex::new(Vec::new()),
        fonts: Mutex::default(),
    });
    let setup = Setup::with("fonts", false, Some(drawer.clone())).await;
    let talk = setup.add("talk.pptx", &pptx(&[None, None], &[])).await;
    let fonts = || async {
        let ask = opal_api::GetPresentationFonts { id: talk.clone() };
        let fonts = setup.core.ask(ask).await.unwrap().fonts;
        assert_eq!(fonts.len(), 1);
        assert_eq!((fonts[0].name.as_str(), fonts[0].slides), ("Gotham", 2));
        (fonts[0].source.clone(), fonts[0].other.clone())
    };
    let change = |replacement: Option<&str>, file: Option<&Path>| {
        setup.core.dispatch(opal_api::SetPresentationFont {
            id: talk.clone(),
            font: "Gotham".into(),
            replacement: replacement.map(str::to_owned),
            file: file.map(|file| file.to_string_lossy().into_owned()),
        })
    };
    let missing = || async {
        let ids = vec![talk.clone(), "not an item".to_owned()];
        let ask = opal_api::GetMissingFonts { items: ids };
        setup.core.ask(ask).await.unwrap().presentations
    };
    // Nothing here has its font, and the item on air says so. A list can
    // ask without drawing it, for what was last found.
    assert_eq!(fonts().await, ("missing".to_owned(), None));
    assert_eq!(
        missing().await,
        [(talk.clone(), vec!["Gotham".to_owned()])].into()
    );
    let path = setup.library.join(setup.item(&talk).await.info.path);
    let load = opal_api::LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    setup.core.dispatch(load.clone()).await.unwrap();
    let live = setup.core.live_item().borrow().clone().unwrap();
    assert_eq!(live.info.fonts_missing, ["Gotham"]);

    // Another font in its place is kept in the item.
    change(Some("Inter"), None).await.unwrap();
    let content = setup.item(&talk).await.item["content"].clone();
    assert_eq!(
        content["fontReplacements"],
        serde_json::json!({ "Gotham": "Inter" })
    );
    assert_eq!(
        fonts().await,
        ("replaced".to_owned(), Some("Inter".to_owned()))
    );
    setup.core.dispatch(load).await.unwrap();
    let live = setup.core.live_item().borrow().clone().unwrap();
    assert_eq!(live.info.fonts_missing, [] as [&str; 0]);
    assert_eq!(missing().await, [(talk.clone(), Vec::new())].into());

    // The font's own file goes into the library and is listed by the
    // item, in place of the other font.
    let file = setup.dir.0.join("Gotham-Book.otf");
    std::fs::write(&file, b"a made-up font").unwrap();
    change(None, Some(&file)).await.unwrap();
    let item = setup.item(&talk).await.item;
    let content = &item["content"];
    assert_eq!(content.get("fontReplacements"), None);
    assert_eq!(content["fonts"][0]["family"], "Gotham");
    let asset = content["fonts"][0]["faces"][0]["asset"].as_str().unwrap();
    assert_eq!(asset, hash_of(b"a made-up font"));
    let listed = item["assets"].as_array().unwrap();
    let entry = listed
        .iter()
        .find(|entry| asset.ends_with(entry["blake3"].as_str().unwrap()))
        .expect("the font is one of the item's files");
    assert!(
        entry["path"].as_str().unwrap().starts_with("fonts/"),
        "{entry}"
    );
    assert_eq!(fonts().await, ("added".to_owned(), None));
    let asked = drawer.fonts.lock().unwrap().clone();
    assert_eq!(asked.files.len(), 1);
    assert_eq!(asked.files[0].0, "Gotham");
    assert!(asked.files[0].1.starts_with(&setup.library), "{asked:?}");

    // With neither, the font is looked for on each computer again.
    change(None, None).await.unwrap();
    let item = setup.item(&talk).await.item;
    assert_eq!(item["content"].get("fonts"), None);
    let fonts_listed = item["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["path"].as_str().unwrap().starts_with("fonts/"))
        .count();
    assert_eq!(fonts_listed, 0, "{}", item["assets"]);
    assert_eq!(fonts().await, ("missing".to_owned(), None));
}
