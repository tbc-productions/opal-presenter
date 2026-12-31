//! `library.add_presentation`: presentation files imported one at a time,
//! each downloaded first when it is still in cloud storage, then converted
//! to pictures, and only then added to the library. Every step is
//! announced (`presentation_import_changed`) and can be stopped
//! (`library.cancel_import`); a file that fails or is stopped leaves
//! nothing behind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use opal_api::{ApiError, Event, ImportStage, PresentationImport, Receipt};
use opal_model::presentation::PresentationType;
use tokio::sync::oneshot;

use super::{CoreHandle, Message};
use crate::library::Job;
use crate::ports::Progress;

/// The imports waiting or running, and the turn they take one at a time.
#[derive(Debug, Default)]
pub(crate) struct Imports {
    next: AtomicU64,
    /// Each import's stop switch, by its job, until it finishes.
    running: Mutex<BTreeMap<u64, Progress>>,
    /// Held by the import whose turn it is.
    turn: tokio::sync::Mutex<()>,
    /// Held by the added presentation whose slides are being drawn.
    drawing: tokio::sync::Mutex<()>,
}

impl Imports {
    /// Stops the import `job`, or every one.
    pub(crate) fn cancel(&self, job: Option<u64>) {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        for (each, progress) in running.iter() {
            if job.is_none_or(|job| job == *each) {
                progress.stop();
            }
        }
    }

    /// Registers a `library.import`, returning its job and the switch
    /// that stops it. [`Imports::finish`] it once it's done.
    pub(crate) fn start_library_import(&self) -> (u64, Progress) {
        let progress = Progress::default();
        (self.start(progress.clone()), progress)
    }

    fn start(&self, progress: Progress) -> u64 {
        let job = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(job, progress);
        job
    }

    pub(crate) fn finish(&self, job: u64) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&job);
    }
}

/// One file's import, and how its announcements are made.
struct Import {
    report: PresentationImport,
    progress: Progress,
    announce: Announcer,
}

/// Sends announcements to the actor from any thread.
#[derive(Clone)]
struct Announcer(tokio::sync::mpsc::Sender<Message>);

impl Announcer {
    fn send(&self, import: &PresentationImport) {
        let event = Event::PresentationImportChanged {
            import: import.clone(),
        };
        // Progress may be dropped when the actor is busy; the next comes soon.
        let _ = self.0.try_send(Message::Announce(vec![event]));
    }

    /// Sends one that must arrive (a change of stage).
    async fn send_surely(&self, import: &PresentationImport) {
        let event = Event::PresentationImportChanged {
            import: import.clone(),
        };
        let _ = self.0.send(Message::Announce(vec![event])).await;
    }
}

impl Import {
    async fn stage(&mut self, stage: ImportStage) {
        self.report.stage = stage;
        self.report.done = None;
        self.report.total = None;
        self.announce.send_surely(&self.report).await;
    }

    fn name(&self) -> String {
        self.report.name.clone()
    }
}

/// What stopped an import: a failure, or being cancelled.
enum Stop {
    Failed(ApiError),
    Cancelled,
}

impl From<ApiError> for Stop {
    fn from(error: ApiError) -> Self {
        Self::Failed(error)
    }
}

impl CoreHandle {
    /// `library.add_presentation`.
    pub(super) async fn add_presentations(&self, paths: &[String]) -> Result<Receipt, ApiError> {
        const COMMAND: &str = "library.add_presentation";
        if paths.is_empty() {
            return Err(ApiError::InvalidArguments {
                command: COMMAND.into(),
                problem: "no files were given".into(),
            });
        }
        let announce = Announcer(self.requests.clone());
        let mut imports = Vec::with_capacity(paths.len());
        for path in paths {
            let progress = Progress::default();
            let job = self.imports.start(progress.clone());
            let report = PresentationImport {
                job,
                path: path.clone(),
                name: Path::new(path)
                    .file_name()
                    .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
                stage: ImportStage::Queued,
                done: None,
                total: None,
                id: None,
                error: None,
            };
            announce.send_surely(&report).await;
            imports.push(Import {
                report,
                progress,
                announce: announce.clone(),
            });
        }
        let mut events = Vec::new();
        let mut revision = 0;
        let mut first_error = None;
        for mut import in imports {
            let job = import.report.job;
            let outcome = {
                let _turn = self.imports.turn.lock().await;
                Box::pin(self.import_one(&mut import)).await
            };
            self.imports.finish(job);
            match outcome {
                Ok(receipt) => {
                    import.report.id = receipt.events.iter().find_map(|event| match event {
                        Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                        _ => None,
                    });
                    revision = receipt.revision;
                    events.extend(receipt.events);
                    import.stage(ImportStage::Added).await;
                }
                Err(Stop::Cancelled) => import.stage(ImportStage::Cancelled).await,
                Err(Stop::Failed(error)) => {
                    import.report.error = Some(error.clone());
                    import.stage(ImportStage::Failed).await;
                    first_error.get_or_insert(error);
                }
            }
        }
        if events.is_empty() {
            return Err(first_error.unwrap_or_else(|| ApiError::InvalidArguments {
                command: COMMAND.into(),
                problem: "the import was cancelled".into(),
            }));
        }
        Ok(Receipt { revision, events })
    }

    /// Downloads, converts and adds one file.
    async fn import_one(&self, import: &mut Import) -> Result<Receipt, Stop> {
        let path = PathBuf::from(&import.report.path);
        let name = import.name();
        let not_imported = |reason: &str| {
            Stop::Failed(ApiError::PresentationNotImported {
                file: name.clone(),
                reason: reason.to_owned(),
            })
        };
        if import.progress.stopped() {
            return Err(Stop::Cancelled);
        }
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(PresentationType::from_extension)
            .ok_or_else(|| not_imported("unknown"))?;
        // A file still in cloud storage is fetched first.
        let path = match crate::cloud::placeholder(&path) {
            Some(placeholder) => {
                import.stage(ImportStage::Downloading).await;
                let progress = Self::reporting(import);
                let fetched = self
                    .runtime
                    .spawn_blocking(move || crate::cloud::fetch(&placeholder, &progress))
                    .await
                    .map_err(|_| not_imported("offline"))?;
                if import.progress.stopped() {
                    return Err(Stop::Cancelled);
                }
                fetched.map_err(|()| not_imported("offline"))?
            }
            None => path,
        };
        if import.progress.stopped() {
            return Err(Stop::Cancelled);
        }
        if !path.is_file() {
            return Err(not_imported("missing"));
        }
        import.stage(ImportStage::Converting).await;
        let hashed = path.clone();
        let from = self
            .runtime
            .spawn_blocking(move || opal_library::file_hash(&hashed))
            .await
            .map_err(|_| not_imported("missing"))?
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => not_imported("missing"),
                _ => Stop::Failed(ApiError::FileError {
                    path: import.report.path.clone(),
                    problem: error.to_string(),
                }),
            })?;
        // Opal draws the files it can read itself, with no app, so one
        // is added at once: its slides are drawn afterwards, out of the
        // way. Only a file it can't read is converted first, like the
        // rest.
        let drawable = opal_model::presentation::is_drawable(&name) && {
            let read = path.clone();
            self.runtime
                .spawn_blocking(move || opal_pptx::Presentation::open(&read).is_some())
                .await
                .unwrap_or(false)
        };
        if import.progress.stopped() {
            return Err(Stop::Cancelled);
        }
        let pictures = if drawable {
            None
        } else {
            self.converted(import, &path, kind.clone()).await?
        };
        let (reply, response) = oneshot::channel();
        self.library
            .send(Job::AddPresentationFile {
                path: path.clone(),
                from: from.clone(),
                pictures,
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        let receipt = response.await.map_err(|_| ApiError::CoreStopped)??;
        let added = receipt.events.iter().find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => opal_model::ItemId::parse(id).ok(),
            _ => None,
        });
        if let (true, Some(id)) = (drawable, added) {
            self.draw_later(path, from, name, kind, id);
        }
        Ok(receipt)
    }

    /// Draws the slides of the presentation just added as item `id` from
    /// the file at `path`, out of the way, so they are ready when it is
    /// first shown. A slide with something Opal doesn't draw then gets
    /// the picture an app makes of it, where there is an app to make one,
    /// kept with the item; so does a file Opal can't draw after all.
    fn draw_later(
        &self,
        path: PathBuf,
        from: opal_model::AssetRef,
        title: String,
        kind: PresentationType,
        id: opal_model::ItemId,
    ) {
        let core = self.clone();
        self.runtime.spawn(async move {
            // One presentation at a time.
            let _turn = core.imports.drawing.lock().await;
            let fonts = crate::ports::DrawFonts::default();
            let drawn = core
                .drawn_from(path.clone(), &from, &title, fonts, Progress::default())
                .await;
            if drawn.as_ref().is_some_and(|drawn| !drawn.wants_pictures()) {
                return;
            }
            let Ok(options) = core.show_options(false).await else {
                return;
            };
            let made = core
                .ports
                .shows
                .pictures(path, kind, options, Progress::default())
                .await;
            let Ok(pictures) = made else {
                return;
            };
            let fits = drawn.is_none_or(|drawn| drawn.pages.len() == pictures.pages.len());
            if fits && !pictures.pages.is_empty() {
                let _ = core.library.send(Job::KeepPictures {
                    id,
                    from,
                    pictures,
                    reply: None,
                });
            }
        });
    }

    /// The pictures an app makes of the file at `path`, to keep with its
    /// item: none for a PDF, which draws anywhere.
    async fn converted(
        &self,
        import: &Import,
        path: &std::path::Path,
        kind: PresentationType,
    ) -> Result<Option<crate::ports::SlidePictures>, Stop> {
        let options = self.show_options(false).await?;
        let port = Arc::clone(&self.ports.shows);
        let progress = Self::reporting(import);
        let (target, pdf) = (path.to_owned(), kind == PresentationType::Pdf);
        let converted = self
            .runtime
            .spawn(async move { port.pictures(target, kind, options, progress).await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the conversion task failed: {error}"),
            })?;
        if import.progress.stopped() {
            return Err(Stop::Cancelled);
        }
        let pictures = converted?;
        if pictures.pages.is_empty() {
            return Err(Stop::Failed(ApiError::PresentationNotImported {
                file: import.name(),
                reason: "no_slides".to_owned(),
            }));
        }
        Ok((!pdf).then_some(pictures))
    }

    /// Progress that announces how far `import` has got, sharing its stop
    /// switch.
    fn reporting(import: &Import) -> Progress {
        let announce = import.announce.clone();
        let report = Arc::new(Mutex::new(import.report.clone()));
        Progress::new(move |done, total| {
            let mut report = report.lock().unwrap_or_else(PoisonError::into_inner);
            report.done = Some(done);
            report.total = total;
            announce.send(&report);
        })
        .with_stop_of(&import.progress)
    }
}
