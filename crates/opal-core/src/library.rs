//! The library lane: the thread that owns the open library and does its IO.
//!
//! The actor never waits on IO, so a slow disk or a sync client holding a
//! file can never hold up the next slide. Library commands go to this
//! thread instead. It handles them one at a time (so it is the only writer
//! of the library, as the actor is of the rest of the state), then hands its
//! events and undo records to the actor, which stamps them with a revision,
//! records them and broadcasts them like any other change.
//!
//! Undo and redo come through here too, so they stay in order with library
//! changes: a live change is undone by the actor at once; a library change
//! is taken off the history, reversed here, and then handed back.

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use opal_api::{
    AddAsset, ApiError, Command, CreateLibrary, DeleteItem, DuplicateItem, Event, FileIssue,
    GetItem, IssueSeverity, ItemDetails, ItemInfo, ItemIssue, LibraryInfo, LibraryState,
    OpenLibrary, Problem, Query, QueryResponse, Receipt, ResolveConflict, SaveItem,
};
use opal_library::{
    Batch, Change, Conflict, ConflictKind, CopyName, FileProblem, ItemEntry, Library, LibraryError,
    Options, Outcome, Resolution, ScanReport, SyncClient, Watcher,
};
use opal_model::{Issue, Item, ItemId, LoadError, Severity};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use crate::actor::Message;
use crate::state::UndoStep;

/// Work for the library lane.
pub(crate) enum Job {
    Command {
        command: Command,
        reply: oneshot::Sender<Result<Receipt, ApiError>>,
    },
    Query {
        query: Query,
        reply: oneshot::Sender<Result<QueryResponse, ApiError>>,
    },
    /// The watcher saw changes in the open library's folder.
    Files { library: ItemId, batch: Batch },
    /// What an item shown live needs from the open library: its styles and
    /// its theme. Answers with nothing when no library is open.
    /// A Bible passage, made into an item to show live.
    Passage {
        bible: String,
        reference: String,
        /// How the verses are written: numbers, brackets, layout.
        style: crate::scripture::VerseStyle,
        /// Another Bible whose words go under the first's.
        second: Option<String>,
        /// The words a service entry carries, for Bibles the library
        /// lacks.
        carried: Vec<opal_model::service::CarriedBible>,
        reply: oneshot::Sender<Result<opal_model::Item, ApiError>>,
    },
    /// A Bible query, with references written and read in `style`.
    Bible {
        query: Query,
        style: crate::scripture::VerseStyle,
        reply: oneshot::Sender<Result<QueryResponse, ApiError>>,
    },
    LiveContext {
        item: Box<opal_model::Item>,
        /// The outputs with themes of their own, and those themes' ids.
        outputs: Vec<(opal_api::OutputId, opal_model::ItemId)>,
        /// The service entry's own theme and the service's themes, when
        /// the item comes from a service.
        inputs: crate::items::ThemeInputs,
        /// Whose theme wins.
        level: opal_model::theme::ThemeLevel,
        reply: oneshot::Sender<LiveContext>,
    },
    /// The verses a passage shows, taken from each of its Bibles in the
    /// library.
    Carry {
        passage: Box<opal_model::service::PassageRef>,
        style: crate::scripture::VerseStyle,
        reply: oneshot::Sender<Result<Vec<opal_model::service::CarriedBible>, ApiError>>,
    },
    /// `service.save` and `service.save_as`: the open service, as it is
    /// now, written to a service file with everything it uses.
    SaveServiceFile {
        service: Box<opal_model::Item>,
        path: PathBuf,
        without_media: bool,
        /// How the passages' references are read.
        style: crate::scripture::VerseStyle,
        /// Whose theme wins on this computer.
        level: opal_model::theme::ThemeLevel,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    /// `service.open`: a service file read, and what the library lacks of
    /// it added. Replies with the service and whether the file was saved
    /// without its media.
    OpenServiceFile {
        path: PathBuf,
        reply: oneshot::Sender<Result<(opal_model::Item, bool), ApiError>>,
    },
    /// Where services that come in with an import (from other programs)
    /// are saved as files.
    ServiceFolder(PathBuf),
    /// The next `library.import`'s job, for its progress announcements,
    /// and the switch that stops it (`library.cancel_import`).
    Import(u64, crate::ports::Progress),
    /// The name recorded with changes (Your name), sent before each
    /// library command.
    Contributor(Option<String>),
    /// What a library item's thumbnail pictures: slide `index` of a
    /// presentation (`library.thumbnail`).
    ThumbnailPlan {
        id: String,
        index: u32,
        /// Another library, by folder; `None` for the open one.
        library: Option<String>,
        reply: oneshot::Sender<Result<crate::thumbnails::ThumbnailPlan, ApiError>>,
    },
    /// Which of the items `ids` are presentations Opal draws
    /// (`library.missing_fonts`): each one's id, its file's hash and what
    /// its item says about its fonts.
    DrawnFiles {
        ids: Vec<String>,
        reply: oneshot::Sender<Vec<(String, String, crate::ports::DrawFonts)>>,
    },
    /// The theme a library item is shown with on its own, at `level`
    /// (`library.theme_for`).
    ItemTheme {
        id: String,
        /// The theme the item chooses, saved or not yet.
        own: OwnTheme,
        level: opal_model::theme::ThemeLevel,
        reply: oneshot::Sender<Result<opal_api::ItemTheme, ApiError>>,
    },
    /// `library.add_presentation`: a presentation file, already converted
    /// by the handle, copied into the library with an item named after
    /// it, and its pictures with it (none for a PDF). `from` is the file's
    /// hash when it was converted; a file that has changed since is not
    /// added.
    AddPresentationFile {
        path: PathBuf,
        from: opal_model::AssetRef,
        pictures: Option<crate::ports::SlidePictures>,
        reply: oneshot::Sender<Result<Receipt, ApiError>>,
    },
    /// A presentation was converted to pictures: they are kept with the
    /// item in the library, so it shows without the app that made them.
    /// Not an edit the operator made, so there is nothing to undo.
    KeepPictures {
        id: ItemId,
        /// The hash of the presentation file they were made from.
        from: opal_model::AssetRef,
        /// The pictures, as the show port made them.
        pictures: crate::ports::SlidePictures,
        /// Says whether they were kept, for tests.
        reply: Option<oneshot::Sender<Result<(), ApiError>>>,
    },
}

/// The theme an item chooses for itself, when asking what it is shown
/// with.
#[derive(Clone, Copy)]
pub(crate) enum OwnTheme {
    /// As its file says.
    Saved,
    /// A choice not saved yet: this theme, or none of its own.
    Chosen(Option<ItemId>),
}

/// What the open library adds to an item shown live.
#[derive(Debug, Clone, Default)]
pub(crate) struct LiveContext {
    /// The library's reusable styles.
    pub styles: std::collections::BTreeMap<opal_model::StyleId, opal_model::style::StyleDefinition>,
    /// The item's theme, by the theme rule.
    pub theme: Option<crate::items::LiveTheme>,
    /// Themes higher in the rule that the library does not have.
    pub missing: Vec<(opal_model::theme::ThemeSource, ItemId)>,
    /// The themes of outputs with themes of their own.
    pub output_themes: std::collections::BTreeMap<opal_api::OutputId, crate::items::LiveTheme>,
    /// The library's folder, where the item's own pictures and fonts are.
    pub root: Option<std::path::PathBuf>,
}

/// The answer to `library.theme_for` and `service.entry_theme`.
pub(crate) fn theme_answer(
    theme: Option<&Item>,
    source: opal_model::theme::ThemeSource,
    level: opal_model::theme::ThemeLevel,
    missing: &[(opal_model::theme::ThemeSource, ItemId)],
) -> Result<opal_api::ItemTheme, ApiError> {
    let json = theme
        .map(|theme| serde_json::from_slice(&theme.to_canonical_bytes()))
        .transpose()
        .map_err(|error| ApiError::Internal {
            problem: format!("a theme did not read back as JSON: {error}"),
        })?;
    Ok(opal_api::ItemTheme {
        theme: theme.map(|d| d.id.to_string()),
        title: theme.map(|d| d.title.clone()),
        source: source.as_str().to_owned(),
        level: api_level(level),
        item: json,
        missing: missing
            .iter()
            .map(|(source, id)| opal_api::MissingTheme {
                source: source.as_str().to_owned(),
                id: id.to_string(),
            })
            .collect(),
    })
}

/// The theme level as the model has it.
pub(crate) const fn model_level(level: opal_api::ThemeLevel) -> opal_model::theme::ThemeLevel {
    match level {
        opal_api::ThemeLevel::Item => opal_model::theme::ThemeLevel::Item,
        opal_api::ThemeLevel::Service => opal_model::theme::ThemeLevel::Service,
        opal_api::ThemeLevel::Global => opal_model::theme::ThemeLevel::Global,
    }
}

/// The theme level as the command bus has it.
pub(crate) const fn api_level(level: opal_model::theme::ThemeLevel) -> opal_api::ThemeLevel {
    match level {
        opal_model::theme::ThemeLevel::Item => opal_api::ThemeLevel::Item,
        opal_model::theme::ThemeLevel::Service => opal_api::ThemeLevel::Service,
        opal_model::theme::ThemeLevel::Global => opal_api::ThemeLevel::Global,
    }
}

/// How the lane watches library folders.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Watching {
    /// Whether to watch at all.
    pub enabled: bool,
    /// How long the folder must be quiet before changes are looked at.
    pub debounce: std::time::Duration,
}

/// How many songs `library.match_songs` returns unless asked for more,
/// and the most it returns.
const MATCH_LIMIT: usize = 5;
const MAX_MATCHES: usize = 50;

/// Whether two paths name the same folder.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (a.canonicalize(), b.canonicalize()),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Whether the library lane handles this command rather than the actor.
#[allow(clippy::too_many_lines, reason = "one line for each command")]
pub(crate) const fn handles(command: &Command) -> bool {
    match command {
        Command::OpenLibrary(_)
        | Command::CreateLibrary(_)
        | Command::SaveItem(_)
        | Command::DeleteItem(_)
        | Command::TrashUnreadableFiles(_)
        | Command::DuplicateItem(_)
        | Command::RenameItem(_)
        | Command::SetPresentationShow(_)
        | Command::SetPresentationTimings(_)
        | Command::SetPresentationNotes(_)
        | Command::SetPresentationFont(_)
        | Command::NewTheme(_)
        | Command::SetFavourite(_)
        | Command::ChangeTheme(_)
        | Command::ChangeThemeLayer(_)
        | Command::SetThemeBackground(_)
        | Command::AddAsset(_)
        | Command::AddMedia(_)
        | Command::AddTrack(_)
        | Command::AddLiveFeed(_)
        | Command::AddWebPage(_)
        | Command::NewLibraryLoop(_)
        | Command::ResolveConflict(_)
        | Command::Reindex(_)
        | Command::ExportPack(_)
        | Command::RenameLibrary(_)
        | Command::ImportPack(_)
        | Command::Rescan(_)
        | Command::ExportSongList(_)
        | Command::ExportOpenLyrics(_)
        | Command::SetDefaultTheme(_)
        | Command::SetBibleTheme(_)
        | Command::AddStarterThemes(_)
        | Command::AddStarterStyles(_)
        | Command::AddBundledBibles(_)
        | Command::ImportFiles(_)
        | Command::ImportBible(_)
        | Command::SetBibleDetails(_)
        | Command::RemoveBible(_)
        | Command::AddSongFromText(_)
        | Command::AddSong(_)
        | Command::RenameSharedValue(_)
        | Command::CreateFolder(_)
        | Command::RenameFolder(_)
        | Command::DeleteFolder(_)
        | Command::MoveToFolder(_)
        | Command::SetTags(_)
        | Command::SaveFilter(_)
        | Command::DeleteFilter(_)
        | Command::AddLanguage(_)
        | Command::SetLibraryHistory(_)
        | Command::MakeVersionCurrent(_)
        | Command::CopyItems(_)
        | Command::CopyVersionAsNew(_)
        // Undo and redo are ordered with library changes.
        | Command::Undo(_)
        | Command::Redo(_) => true,
        Command::NextSlide(_)
        | Command::PreviousSlide(_)
        | Command::GoToSlide(_)
        | Command::Blank(_)
        | Command::SetLanguageModel(_)
        | Command::ToggleSectionNumbering(_)
        | Command::ToggleServiceTimes(_)
        | Command::DownloadLanguageModel(_)
        | Command::CancelLanguageModel(_)
        | Command::MarkSharedSeen(_)
        | Command::ShowSharedChanges(_)
        | Command::RemoveLanguageModel(_)
        | Command::InstallPlugin(_)
        | Command::NewPlugin(_)
        | Command::LoadPluginFolder(_)
        | Command::PackPlugin(_)
        | Command::RemovePlugin(_)
        | Command::SetPluginEnabled(_)
        | Command::SetPluginSetting(_)
        | Command::RunPlugin(_)
        | Command::ShowPluginFolder(_)
        | Command::NotifyFromPlugin(_)
        | Command::OpenPluginWebsite(_)
        | Command::OpenNdiWebsite(_)
        | Command::BlankToBlack(_) | Command::BlankToBackground(_)
        | Command::BlankToLogo(_)
        | Command::BlankToDesktop(_)
        | Command::Unblank(_)
        | Command::ClearLive(_)
        | Command::LoadSlides(_)
        | Command::LoadItem(_)
        | Command::ShowPassage(_)
        | Command::AddPassageToService(_)
        | Command::ShowPanel(_)
        | Command::ClosePanel(_)
        | Command::MovePanel(_)
        | Command::ResizeSplit(_)
        | Command::ResetLayout(_)
        | Command::ApplyLayoutPreset(_)
        | Command::SaveLayoutPreset(_)
        | Command::RenameLayoutPreset(_)
        | Command::DeleteLayoutPreset(_)
        | Command::RestoreLayout(_)
        | Command::SetOutputMonitor(_)
        | Command::SetScreenRole(_)
        | Command::OpenEditor(_)
        | Command::CloseEditor(_)
        | Command::SetCcliLicence(_)
        | Command::SetContributorName(_)
        | Command::SetLogo(_)
        | Command::FinishSetup(_)
        | Command::StartTour(_)
        | Command::EndTour(_)
        | Command::CreateMcpToken(_)
        | Command::RevokeMcpToken(_)
        | Command::SetMcpNetwork(_)
        | Command::SetObs(_)
        | Command::SetObsEnabled(_)
        | Command::SetNdi(_)
        | Command::SetNdiStream(_)
        | Command::SetObsTextSource(_)
        | Command::SetObsScene(_)
        | Command::SwitchObsScene(_)
        | Command::DownloadBible(_)
        | Command::ExportCcliUsage(_)
        | Command::ExportServiceOrder(_)
        | Command::PrintServiceOrder(_)
        | Command::ExportServiceSlides(_)
        | Command::ExportItemSlides(_)
        | Command::ShowInFolder(_)
        | Command::ShowLibraryFiles(_)
        | Command::ShowLibraryFolder(_)
        | Command::OpenUserGuide(_)
        | Command::OpenDownloadPage(_)
        | Command::ShowCrashReport(_)
        | Command::DismissCrashReports(_)
        | Command::SetServiceTheme(_)
        | Command::SetReopen(_)
        | Command::SetShortcuts(_)
        | Command::SetSectionColours(_)
        | Command::SetUsageTracking(_)
        | Command::SetLogoLook(_)
        | Command::SetAppearance(_)
        | Command::SetThemeLevel(_)
        | Command::SetChords(_)
        | Command::TransposeUp(_)
        | Command::TransposeDown(_)
        | Command::ToggleEditorChords(_)
        | Command::InsertCopyright(_)
        | Command::ChangeSlide(_)
        | Command::ResetSlide(_)
        | Command::ResetGroup(_)
        | Command::ResetThemeGroup(_)
        | Command::SetLiveBehaviour(_)
        | Command::SetGeneral(_)
        | Command::SetSpelling(_)
        | Command::IgnoreSpelling(_)
        | Command::LearnSpelling(_)
        | Command::SetBibleChoice(_)
        | Command::ExportSettings(_)
        | Command::ImportSettings(_)
        | Command::SetPanelsLocked(_)
        | Command::SetRemoteControl(_)
        | Command::SetKeepPointerOff(_)
        | Command::SetEditorSplit(_)
        | Command::SetThemeShapes(_)
        | Command::SetDisplayOutput(_)
        | Command::SetPresentations(_)
        | Command::AddPresentation(_)
        | Command::CancelImport(_)
        | Command::ForgetLibrary(_)
        | Command::MoveLibrary(_)
        | Command::ConvertToPdf(_)
        | Command::SetUpSlideShow(_)
        | Command::EditPresentationFile(_)
        | Command::DeleteUsage(_)
        | Command::SetLibraryColumns(_)
        | Command::SetLibraryView(_)
        | Command::SetDefaults(_)
        | Command::SetSoundOutput(_)
        | Command::ControlMedia(_)
        | Command::PreviewControlMedia(_)
        | Command::PlayTrack(_)
        | Command::IdentifyScreens(_)
        | Command::SetOutputRegion(_)
        | Command::SetOutputKeying(_)
        | Command::GoToSection(_)
        | Command::SetAdvance(_)
        | Command::ShowAlert(_)
        | Command::HideAlert(_)
        | Command::SaveAlert(_)
        | Command::DeleteAlert(_)
        | Command::SetAlertStyle(_)
        | Command::SetOutputTheme(_)
        | Command::SetOutputSafeArea(_)
        | Command::SetOutputStage(_)
        | Command::NewService(_)
        | Command::DiscardServiceChanges(_)
        | Command::OpenService(_)
        | Command::AddToService(_)
        | Command::AddServiceHeading(_)
        | Command::RemoveFromService(_)
        | Command::MoveInService(_)
        | Command::ExpandEntries(_)
        | Command::EditHere(_)
        | Command::UseLibraryCopy(_)
        | Command::NewLoop(_)
        | Command::AddToLoop(_)
        | Command::SaveLoopToLibrary(_)
        | Command::SetServiceDetails(_)
        | Command::ControlLoop(_)
        | Command::SetLiveTimings(_)
        | Command::PlayPreviewTimings(_)
        | Command::ShowLiveNotes(_)
        | Command::ShowPreviewNotes(_)
        | Command::PreviewControlLoop(_)
        | Command::AddLoopItems(_)
        | Command::RemoveLoopItems(_)
        | Command::MoveLoopItems(_)
        | Command::SetLoopTiming(_)
        | Command::SetLoopTransition(_)
        | Command::ResetLoopItems(_)
        | Command::SetLoopRepeat(_)
        | Command::SetLoopItem(_)
        | Command::OpenPalette(_)
        | Command::ShowHistory(_)
        | Command::CollapseEntries(_)
        | Command::SetServiceEntry(_)
        | Command::SetEntryBackground(_)
        | Command::SaveService(_)
        | Command::SaveServiceAs(_)
        | Command::RefreshPassage(_)
        | Command::GoToEntry(_)
        | Command::PreviewEntry(_)
        | Command::PreviewItem(_)
        | Command::PreviewPassage(_)
        | Command::SetPreviewTheme(_)
        | Command::SetLiveTheme(_)
        | Command::SetPreviewBackground(_)
        | Command::SetLiveBackground(_)
        | Command::PreviewGoToSlide(_)
        | Command::PreviewNextSlide(_)
        | Command::PreviewPreviousSlide(_)
        | Command::GoLive(_)
        | Command::NextItem(_)
        | Command::PreviousItem(_) => false,
    }
}

/// Starts the lane on its own thread. It stops when every sender is gone.
pub(crate) fn spawn(
    options: Options,
    watching: Watching,
    media: Arc<dyn crate::ports::MediaProbe>,
    actor: mpsc::WeakSender<Message>,
) -> mpsc::UnboundedSender<Job> {
    let (jobs, mut inbox) = mpsc::unbounded_channel();
    let mut lane = Lane {
        library: None,
        watcher: None,
        watching,
        media,
        jobs: jobs.downgrade(),
        options,
        actor,
        revision: 0,
        report: ScanReport::default(),
        bibles: Vec::new(),
        search_index: None,
        service_folder: crate::service_name::default_folder(""),
        contributor: None,
        import: None,
    };
    std::thread::Builder::new()
        .name("opal-library".into())
        .stack_size(crate::STACK_SIZE)
        .spawn(move || {
            while let Some(job) = inbox.blocking_recv() {
                lane.handle(job);
            }
        })
        .expect("the library thread starts");
    jobs
}

struct Lane {
    library: Option<Library>,
    /// Watches the open library's folder.
    watcher: Option<Watcher>,
    watching: Watching,
    /// Reads media files' sizes and lengths.
    media: Arc<dyn crate::ports::MediaProbe>,
    /// For the watcher to send to. Weak, so the lane still stops when every
    /// handle is dropped.
    jobs: mpsc::WeakUnboundedSender<Job>,
    options: Options,
    actor: mpsc::WeakSender<Message>,
    /// The revision of the last library change, for query snapshots.
    revision: u64,
    report: ScanReport,
    /// Bibles read lately, by id, for passages.
    /// Each with when its file last changed, so a Bible replaced on disk is
    /// read again.
    bibles: Vec<(
        String,
        Option<std::time::SystemTime>,
        Arc<opal_bible::Bible>,
    )>,
    /// The Bible searched last and its words, made the first time it is
    /// searched, so a search as each letter is typed is quick.
    search_index: Option<(Arc<opal_bible::Bible>, Arc<opal_bible::SearchIndex>)>,
    /// Where services that come in with an import are saved as files.
    service_folder: PathBuf,
    /// The name recorded with changes (Your name).
    contributor: Option<String>,
    /// The running (or next) `library.import`'s job and stop switch.
    import: Option<(u64, crate::ports::Progress)>,
}

impl Lane {
    #[allow(clippy::too_many_lines, reason = "one arm for each job")]
    fn handle(&mut self, job: Job) {
        match job {
            Job::Command { command, reply } => {
                let id = command.id();
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| self.command(command)))
                    .unwrap_or_else(|_| Err(panicked(id)));
                let _ = reply.send(result);
            }
            Job::Query { query, reply } => {
                let id = query.id();
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| self.query(query)))
                    .unwrap_or_else(|_| Err(panicked(id)));
                let _ = reply.send(result);
            }
            Job::Passage {
                bible,
                reference,
                style,
                second,
                carried,
                reply,
            } => {
                let _ = reply.send(self.passage_item(
                    &bible,
                    &reference,
                    &style,
                    second.as_deref(),
                    &carried,
                ));
            }
            Job::Bible {
                query,
                style,
                reply,
            } => {
                let id = query.id();
                let result =
                    std::panic::catch_unwind(AssertUnwindSafe(|| self.bible_query(query, &style)))
                        .unwrap_or_else(|_| Err(panicked(id)));
                let _ = reply.send(result);
            }
            Job::LiveContext {
                item,
                outputs,
                inputs,
                level,
                reply,
            } => {
                let _ = reply.send(self.live_context(&item, &outputs, &inputs, level));
            }
            Job::ItemTheme {
                id,
                own,
                level,
                reply,
            } => {
                let _ = reply.send(self.item_theme(&id, own, level));
            }
            Job::ThumbnailPlan {
                id,
                index,
                library,
                reply,
            } => {
                let plan = self.with_library(library.as_deref(), "library.thumbnail", |library| {
                    Self::thumbnail_plan_of(library, &id, index)
                });
                let _ = reply.send(plan);
            }
            Job::DrawnFiles { ids, reply } => {
                let files = self
                    .library()
                    .map_or_default(|library| Self::drawn_files_of(library, &ids));
                let _ = reply.send(files);
            }
            Job::KeepPictures {
                id,
                from,
                pictures,
                reply,
            } => {
                let kept = self.keep_pictures(id, &from, &pictures);
                if let Err(error) = &kept {
                    eprintln!("[opal-core] the pictures of {id} were not kept: {error}");
                }
                if let Some(reply) = reply {
                    let _ = reply.send(kept);
                }
            }
            Job::AddPresentationFile {
                path,
                from,
                pictures,
                reply,
            } => {
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    self.add_presentation_file(&path, &from, pictures.as_ref())
                }))
                .unwrap_or_else(|_| Err(panicked("library.add_presentation")));
                let _ = reply.send(result);
            }
            Job::Carry {
                passage,
                style,
                reply,
            } => {
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    self.carry_from_bibles(&passage, &style)
                }))
                .unwrap_or_else(|_| Err(panicked("service.add_passage")));
                let _ = reply.send(result);
            }
            Job::SaveServiceFile {
                service,
                path,
                without_media,
                style,
                level,
                reply,
            } => {
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    self.save_service_file(*service, &path, without_media, &style, level)
                }))
                .unwrap_or_else(|_| Err(panicked("service.save")));
                let _ = reply.send(result);
            }
            Job::OpenServiceFile { path, reply } => {
                let result =
                    std::panic::catch_unwind(AssertUnwindSafe(|| self.open_service_file(&path)))
                        .unwrap_or_else(|_| Err(panicked("service.open")));
                let _ = reply.send(result);
            }
            Job::ServiceFolder(folder) => self.service_folder = folder,
            Job::Import(job, stop) => self.import = Some((job, stop)),
            Job::Contributor(name) => {
                if let Some(library) = &mut self.library {
                    library.set_contributor(name.clone());
                }
                self.contributor = name;
            }
            Job::Files { library, batch } => self.files_changed(library, batch),
        }
    }

    /// Looks at what the watcher saw in the open library's folder, and
    /// announces items and folders that changed outside Opal.
    fn files_changed(&mut self, library: ItemId, batch: Batch) {
        let current = self.library.as_mut().filter(|open| open.id() == library);
        let Some(open) = current else {
            return; // From a library that has since been closed.
        };
        // Presentations whose files were saved again in their apps.
        let saved;
        let (changes, folders) = match batch {
            Batch::Paths(paths) => {
                let folders = folder_tabs(open.root(), &paths);
                let changes = open.refresh(&paths);
                saved = open.follow_saved_files(Some(&paths));
                (changes, folders)
            }
            Batch::Rescan => {
                let (report, changes) = open.rescan();
                saved = open.follow_saved_files(None);
                self.report = report;
                (
                    changes,
                    vec![
                        opal_api::FolderTab::Presentations,
                        opal_api::FolderTab::Media,
                    ],
                )
            }
        };
        let mut events = events(changes);
        events.extend(saved_events(saved));
        events.extend(folders.into_iter().map(|tab| Event::LibraryFoldersChanged {
            tab,
            external: true,
        }));
        if !events.is_empty() {
            let _ = self.send(None, events, None);
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one short arm per command reads best"
    )]
    fn command(&mut self, command: Command) -> Result<Receipt, ApiError> {
        let id = command.id();
        if changes_items(&command)
            && let Some(library) = &self.library
            && library.manifest().require_contributor_name
            && library.contributor().is_none()
        {
            return Err(ApiError::NameRequired {
                library: library.manifest().name.clone(),
            });
        }
        match command {
            Command::SetLibraryHistory(opal_api::SetLibraryHistory {
                path,
                shared,
                versions_to_keep,
                require_contributor_name,
            }) => {
                if versions_to_keep > opal_model::manifest::MAX_VERSIONS_TO_KEEP {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: format!(
                            "versions_to_keep must be from 0 to {}, not {versions_to_keep}",
                            opal_model::manifest::MAX_VERSIONS_TO_KEEP
                        ),
                    });
                }
                let folder = Path::new(&path);
                let before = match &self.library {
                    Some(library) if same_folder(library.root(), folder) => {
                        Some(library.manifest().clone())
                    }
                    _ => opal_library::read_manifest(folder),
                };
                // Turning sharing or names off is something everyone using
                // the library should be able to see was done, and by whom.
                if let Some(before) = &before
                    && ((before.shared && !shared)
                        || (before.require_contributor_name && !require_contributor_name))
                    && self.contributor.is_none()
                {
                    return Err(ApiError::NameRequired {
                        library: before.name.clone(),
                    });
                }
                let open = self
                    .library
                    .as_mut()
                    .filter(|library| same_folder(library.root(), folder));
                let set = match open {
                    Some(library) => library.set_history_settings(
                        shared,
                        versions_to_keep,
                        require_contributor_name,
                    ),
                    None => opal_library::set_history_settings_at(
                        folder,
                        shared,
                        versions_to_keep,
                        require_contributor_name,
                    ),
                };
                set.map_err(|error| api_error(error, id))?;
                if let (Some(before), Some(after)) = (&before, opal_library::read_manifest(folder))
                {
                    let changes = opal_library::settings_log::changes(before, &after);
                    let at = opal_library::fsio::rfc3339_utc(std::time::SystemTime::now());
                    // The log never stops a change.
                    let _ = opal_library::settings_log::record(
                        folder,
                        &at,
                        self.contributor.as_deref(),
                        &changes,
                    );
                }
                self.send(Some(id), vec![Event::LibrariesChanged {}], None)
            }
            Command::CopyItems(opal_api::CopyItems {
                items,
                to,
                from,
                add_anyway,
                version,
                arrangements,
            }) => {
                let choices = copy_choices(add_anyway, &arrangements, id)?;
                self.copy_items(
                    id,
                    &items,
                    version.as_deref(),
                    &to,
                    from.as_deref(),
                    &choices,
                )
            }
            Command::MakeVersionCurrent(opal_api::MakeVersionCurrent { id: item, version }) => {
                let item = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let current = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                let chosen = read_version(library, &item, &version)?;
                let restored = crate::versions::restore(&current, chosen);
                let outcome = self
                    .library_mut()?
                    .save_item(restored)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::CopyVersionAsNew(opal_api::CopyVersionAsNew {
                id: item,
                version,
                title,
            }) => {
                let item = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let mut copy = read_version(library, &item, &version)?;
                copy.id = ItemId::generate();
                copy.history = None;
                copy.created = None;
                if let Some(title) = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) {
                    copy.title = title;
                }
                let outcome = library
                    .save_item(copy)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::OpenLibrary(OpenLibrary { path }) => {
                let opened = Library::open(Path::new(&path), &self.options)
                    .map_err(|error| open_error(error, &path, id))?;
                self.install(opened)
            }
            Command::CreateLibrary(CreateLibrary { path, name }) => {
                let created = Library::create(Path::new(&path), &name, &self.options)
                    .map_err(|error| open_error(error, &path, id))?;
                self.install(created)
            }
            Command::SaveItem(SaveItem { item }) => {
                let item = parse_item(item)?;
                // The only Bible theme keeps a use that shows passages.
                if let opal_model::Body::Theme { content, .. } = &item.body
                    && !matches!(
                        content.use_for,
                        opal_model::theme::ThemeUse::Bible | opal_model::theme::ThemeUse::All
                    )
                    && let [only] = bible_themes(self.library_mut()?).as_slice()
                    && only.0 == item.id
                {
                    return Err(ApiError::LastBibleTheme {
                        title: only.1.clone(),
                    });
                }
                let outcome = self
                    .library_mut()?
                    .save_item(item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::DeleteItem(DeleteItem { id: item, others }) => {
                let items = parse_ids(&item, &others, id)?;
                // A default theme stays until another takes its place.
                let library = self.library_mut()?;
                let themes = library.manifest().themes.clone();
                for item in &items {
                    let default_for =
                        match (themes.default == Some(*item), themes.bible == Some(*item)) {
                            (true, true) => "both",
                            (true, false) => "songs",
                            (false, true) => "bible",
                            (false, false) => continue,
                        };
                    let title = library
                        .read_item(item)
                        .map_or_else(|_| String::new(), |read| read.item.title);
                    return Err(ApiError::ThemeIsDefault {
                        title,
                        default_for: default_for.into(),
                    });
                }
                let bible = bible_themes(library);
                if let [only] = bible.as_slice()
                    && items.contains(&only.0)
                {
                    return Err(ApiError::LastBibleTheme {
                        title: only.1.clone(),
                    });
                }
                self.each_item(id, &items, Library::delete_item)
            }
            Command::SetFavourite(opal_api::SetFavourite {
                id: item,
                favourite,
                others,
            }) => {
                let items = parse_ids(&item, &others, id)?;
                self.each_item(id, &items, |library, item| {
                    let mut read = library.read_item(item)?.item;
                    // Saving an unchanged item changes nothing.
                    read.favourite = favourite;
                    library.save_item(read)
                })
            }
            Command::ChangeTheme(opal_api::ChangeTheme { id: item, changes }) => {
                self.change_theme(id, &item, |theme| {
                    opal_model::theme::edit::change_theme(
                        opal_model::theme::edit::content_mut(theme)?,
                        &changes,
                    )
                })
            }
            Command::ChangeThemeLayer(opal_api::ChangeThemeLayer {
                id: item,
                layer,
                changes,
            }) => self.change_theme(id, &item, |theme| {
                opal_model::theme::edit::change_layer(
                    opal_model::theme::edit::content_mut(theme)?,
                    &layer,
                    &changes,
                )
            }),
            Command::SetThemeBackground(background) => self.set_theme_background(id, background),
            Command::CreateFolder(opal_api::CreateFolder { tab, path }) => {
                self.library_mut()?
                    .create_folder(folder_root(tab), &path)
                    .map_err(|error| api_error(error, id))?;
                let event = Event::LibraryFoldersChanged {
                    tab,
                    external: false,
                };
                self.send(Some(id), vec![event], None)
            }
            Command::RenameFolder(opal_api::RenameFolder { tab, path, name }) => {
                let (_, outcome) = self
                    .library_mut()?
                    .rename_folder(folder_root(tab), &path, &name)
                    .map_err(|error| api_error(error, id))?;
                let mut events = events(outcome.changes);
                events.push(Event::LibraryFoldersChanged {
                    tab,
                    external: false,
                });
                // Renaming back is the way to undo it.
                self.send(Some(id), events, None)
            }
            Command::DeleteFolder(opal_api::DeleteFolder { tab, path }) => {
                let outcome = self
                    .library_mut()?
                    .delete_folder(folder_root(tab), &path)
                    .map_err(|error| api_error(error, id))?;
                let mut events = events(outcome.changes);
                events.push(Event::LibraryFoldersChanged {
                    tab,
                    external: false,
                });
                self.send(Some(id), events, Some(outcome.edits))
            }
            Command::MoveToFolder(opal_api::MoveToFolder { items, folder }) => {
                let items = items
                    .iter()
                    .map(|item| parse_id(item, id))
                    .collect::<Result<Vec<_>, _>>()?;
                let outcome = self
                    .library_mut()?
                    .move_to_folder(&items, &folder)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::SetTags(opal_api::SetTags {
                id: item,
                tags,
                others,
                merge,
                remove,
            }) => {
                let items = parse_ids(&item, &others, id)?;
                self.each_item(id, &items, |library, item| {
                    let mut read = library.read_item(item)?.item;
                    // Saving an unchanged item changes nothing.
                    read.tags = if merge {
                        let kept = read
                            .tags
                            .iter()
                            .filter(|tag| {
                                !remove
                                    .iter()
                                    .any(|r| r.trim().eq_ignore_ascii_case(tag.trim()))
                            })
                            .cloned();
                        opal_model::normalise_tags(
                            kept.chain(tags.iter().cloned()).collect::<Vec<_>>(),
                        )
                    } else {
                        opal_model::normalise_tags(&tags)
                    };
                    library.save_item(read)
                })
            }
            Command::SaveFilter(filter) => self.save_filter(id, filter),
            Command::AddLanguage(language) => self.add_language(id, &language),
            Command::DeleteFilter(opal_api::DeleteFilter { tab, name }) => {
                let library = self.library_mut()?;
                let mut filters = library.manifest().saved_filters.clone();
                let before = filters.len();
                filters.retain(|f| !(f.tab == tab.as_str() && same_name(&f.name, &name)));
                if filters.len() == before {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: format!(
                            "the {} tab has no saved search called {name:?}",
                            tab.as_str()
                        ),
                    });
                }
                library
                    .set_saved_filters(filters)
                    .map_err(|error| api_error(error, id))?;
                let event = Event::LibraryFiltersChanged {
                    filters: saved_filters(library),
                };
                self.send(Some(id), vec![event], None)
            }
            Command::DuplicateItem(DuplicateItem { id: item, title }) => {
                let item = parse_id(&item, id)?;
                let (_, outcome) = self
                    .library_mut()?
                    .duplicate_item(&item, title)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::RenameItem(opal_api::RenameItem { id: item, title }) => {
                let item = parse_id(&item, id)?;
                let title = title.trim();
                if title.is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "an item needs a title".into(),
                    });
                }
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                title.clone_into(&mut read.title);
                let outcome = library
                    .save_item(read)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::SetPresentationShow(opal_api::SetPresentationShow { id: item, show }) => {
                let item = parse_id(&item, id)?;
                let invalid = |problem: &str| ApiError::InvalidArguments {
                    command: id.into(),
                    problem: problem.into(),
                };
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                let opal_model::Body::Presentation { content, .. } = &mut read.body else {
                    return Err(invalid("the item isn't a presentation"));
                };
                content.choose_show(show.as_deref()).map_err(invalid)?;
                let outcome = library
                    .save_item(read)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::SetPresentationTimings(opal_api::SetPresentationTimings {
                id: item,
                timings,
            }) => {
                let item = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                let opal_model::Body::Presentation { content, .. } = &mut read.body else {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "the item isn't a presentation".into(),
                    });
                };
                content.timings = timings;
                let outcome = library
                    .save_item(read)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::SetPresentationNotes(opal_api::SetPresentationNotes { id: item, notes }) => {
                let item = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                let opal_model::Body::Presentation { content, .. } = &mut read.body else {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "the item isn't a presentation".into(),
                    });
                };
                content.notes = notes;
                let outcome = library
                    .save_item(read)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::SetPresentationFont(change) => {
                let item = parse_id(&change.id, id)?;
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&item)
                    .map_err(|error| api_error(error, id))?
                    .item;
                // Whether its maker lets it be sent on is kept with it.
                let embeddable = change
                    .file
                    .as_deref()
                    .and_then(|path| std::fs::read(path).ok())
                    .and_then(|font| opal_model::theme::font_embeddable(&font));
                // The font's file goes in the library first.
                let file = match change.file.as_deref() {
                    Some(path) => Some(
                        library
                            .add_asset(Path::new(path))
                            .map_err(|error| api_error(error, id))?,
                    ),
                    None => None,
                };
                set_presentation_font(&mut read, &change, file, embeddable).map_err(|problem| {
                    ApiError::InvalidArguments {
                        command: id.into(),
                        problem: problem.into(),
                    }
                })?;
                let outcome = library
                    .save_item(read)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::NewTheme(opal_api::NewTheme { title, starter }) => {
                let item = new_theme(id, &title, starter.as_deref())?;
                let outcome = self
                    .library_mut()?
                    .save_item(item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::AddAsset(AddAsset { path }) => {
                let stored = self
                    .library_mut()?
                    .add_asset(Path::new(&path))
                    .map_err(|error| api_error(error, id))?;
                let event = Event::LibraryAssetAdded {
                    asset: stored.asset.as_str().to_owned(),
                    path: stored.path,
                    existing: stored.existing,
                };
                self.send(None, vec![event], None)
            }
            Command::AddMedia(opal_api::AddMedia { paths }) => self.add_media(id, &paths),
            Command::AddWebPage(opal_api::AddWebPage { title, url }) => {
                let invalid = |problem: &str| ApiError::InvalidArguments {
                    command: id.into(),
                    problem: problem.into(),
                };
                let url = url.trim();
                if !opal_model::presentation::is_web_url(url) {
                    return Err(invalid("a web page's address starts https:// or http://"));
                }
                let title = title.trim();
                if title.is_empty() {
                    return Err(invalid("a web page needs a title"));
                }
                let item = parse_item(serde_json::json!({
                    "kind": "web",
                    "title": title,
                    "content": { "url": url },
                }))?;
                let outcome = self
                    .library_mut()?
                    .save_item(item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::NewLibraryLoop(opal_api::NewLibraryLoop { title }) => {
                let title = title.trim();
                if title.is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "a loop needs a title".into(),
                    });
                }
                let item = parse_item(serde_json::json!({
                    "kind": "loop",
                    "title": title,
                    "content": { "items": [] },
                }))?;
                let outcome = self
                    .library_mut()?
                    .save_item(item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::AddLiveFeed(opal_api::AddLiveFeed {
                title,
                camera,
                url,
                ndi,
            }) => {
                let invalid = |problem: &str| ApiError::InvalidArguments {
                    command: id.into(),
                    problem: problem.into(),
                };
                let camera = camera
                    .map(|c| c.trim().to_owned())
                    .filter(|c| !c.is_empty());
                let url = url.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty());
                let ndi = ndi.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
                let content = match (camera, url, ndi) {
                    (Some(camera), None, None) => serde_json::json!({ "device": camera }),
                    (None, Some(url), None) if opal_model::media::is_stream_url(url.as_str()) => {
                        serde_json::json!({ "url": url })
                    }
                    (None, Some(_), None) => {
                        return Err(invalid(
                            "a stream's address starts srt://, rtmp://, rtsp:// or https://",
                        ));
                    }
                    (None, None, Some(ndi)) => serde_json::json!({ "ndi": ndi }),
                    _ => {
                        return Err(invalid(
                            "give one source: a camera, a stream's address or an NDI source",
                        ));
                    }
                };
                let title = title.trim();
                if title.is_empty() {
                    return Err(invalid("a live feed needs a title"));
                }
                let item = parse_item(serde_json::json!({
                    "kind": "camera",
                    "title": title,
                    "content": content,
                }))?;
                let outcome = self
                    .library_mut()?
                    .save_item(item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::AddTrack(opal_api::AddTrack { item, path, name }) => {
                let song = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let mut read = library
                    .read_item(&song)
                    .map_err(|error| api_error(error, id))?;
                let opal_model::Body::Song { core, .. } = &mut read.item.body else {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "tracks go with songs".into(),
                    });
                };
                let path = Path::new(&path);
                if opal_model::media::MediaType::from_extension(
                    path.extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or_default(),
                ) != Some(opal_model::media::MediaType::Audio)
                {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: format!("{} isn't a sound file Opal knows", path.display()),
                    });
                }
                let stored = library
                    .add_asset(path)
                    .map_err(|error| api_error(error, id))?;
                core.tracks.push(opal_model::song::Track {
                    asset: stored.asset.clone(),
                    name: name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()),
                    volume: None,
                    extra: opal_model::Extra::new(),
                });
                read.item.add_asset(&stored.asset);
                let outcome = library
                    .save_item(read.item)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::ResolveConflict(ResolveConflict {
                id: item,
                action,
                file,
                into,
                name,
            }) => {
                let item = parse_id(&item, id)?;
                let library = self.library_mut()?;
                let resolution = resolution(library, &item, action, file, into, name);
                let outcome = library
                    .resolve_conflict(&item, &resolution)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::AddStarterThemes(_) => self.add_starters(id),
            Command::AddStarterStyles(_) => self.add_starter_styles(id),
            Command::AddBundledBibles(opal_api::AddBundledBibles { bible }) => {
                let added = self
                    .library()?
                    .add_bundled_bibles(bible.as_deref())
                    .map_err(|error| api_error(error, id))?;
                let events = added
                    .into_iter()
                    .map(|entry| Event::BibleAdded {
                        id: entry.id,
                        name: entry.info.name,
                    })
                    .collect();
                self.send(None, events, None)
            }
            Command::ImportBible(opal_api::ImportBible {
                paths,
                name,
                abbreviation,
                language,
                attribution,
                copyright,
            }) => {
                let files: Vec<&Path> = paths.iter().map(Path::new).collect();
                let mut read = opal_bible::import::import_files(&files).map_err(|error| {
                    ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: error.to_string(),
                    }
                })?;
                let info = &mut read.bible.info;
                let given = |value: Option<String>| value.filter(|v| !v.trim().is_empty());
                if let Some(name) = given(name) {
                    info.name = name;
                }
                if let Some(abbreviation) = given(abbreviation) {
                    info.abbreviation = abbreviation;
                }
                if let Some(language) = given(language) {
                    info.language = Some(language);
                }
                if let Some(attribution) = given(attribution) {
                    info.attribution = Some(attribution);
                }
                if let Some(copyright) = given(copyright) {
                    info.copyright = Some(copyright);
                }
                let entry = self
                    .library()?
                    .add_bible(read.bible)
                    .map_err(|error| api_error(error, id))?;
                self.send(
                    None,
                    vec![Event::BibleAdded {
                        id: entry.id,
                        name: entry.info.name,
                    }],
                    None,
                )
            }
            Command::ImportFiles(opal_api::ImportFiles { path, format }) => {
                let shown = path.clone();
                let path = Path::new(&path);
                // An Opal item file, opened from outside a library (a
                // double-click in the file manager): added as it is.
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("opal"))
                    && path.is_file()
                {
                    let output = opal_item_file(path, self.library()?).map_err(|problem| {
                        ApiError::NotImported {
                            path: path.display().to_string(),
                            reason: "unreadable".to_owned(),
                            problem,
                        }
                    })?;
                    return self.save_imported(id, output);
                }
                let format = match format.as_deref() {
                    None => None,
                    Some(name) => Some(opal_import::Format::from_name(name).ok_or_else(|| {
                        ApiError::InvalidArguments {
                            command: id.to_owned(),
                            problem: format!("Opal can't import the format `{name}`"),
                        }
                    })?),
                };
                let (job, stop) = self.import.take().unwrap_or_default();
                let progress = ImportProgress::new(self.actor.clone(), job, shown, stop);
                let mut importer = opal_import::Importer::new(opal_import::Ids::random())
                    .with_progress(progress.reading());
                // Services use the songs, slides and files the library has.
                if opal_import::uses_library(path) {
                    importer = importer.with_library(import_context(self.library()?));
                }
                let read = match format {
                    Some(format) => importer.import_as(format, path),
                    None => importer.import_path(path),
                };
                let output = match read {
                    // Stopped while reading: nothing was added.
                    Err(opal_import::ImportError::Stopped) => {
                        return self.send(
                            Some(id),
                            vec![Event::LibraryImported {
                                added: std::collections::BTreeMap::new(),
                                skipped: Vec::new(),
                                not_imported: std::collections::BTreeMap::new(),
                                warnings: 0,
                                duplicates: 0,
                                stopped: true,
                            }],
                            None,
                        );
                    }
                    read => read.map_err(not_imported)?,
                };
                self.save_imported_with(id, output, &progress)
            }
            Command::RenameSharedValue(opal_api::RenameSharedValue {
                field,
                name: from,
                new_name: to,
            }) => {
                if to.trim().is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: "give the new name".into(),
                    });
                }
                let outcome = self
                    .library_mut()?
                    .rename_shared_value(shared_field(field), &from, &to)
                    .map_err(|error| api_error(error, id))?;
                if outcome.edits.is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: format!("no song has `{from}`"),
                    });
                }
                self.send(Some(id), events(outcome.changes), Some(outcome.edits))
            }
            Command::AddSongFromText(opal_api::AddSongFromText { text, title }) => {
                let format = opal_import::detect_pasted(&text);
                let mut output = opal_import::Importer::new(opal_import::Ids::random())
                    .import_bytes(format, text.as_bytes(), "pasted text");
                if output.items.is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: "there are no words to make a song from".into(),
                    });
                }
                if let Some(title) = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) {
                    for imported in &mut output.items {
                        imported.item.title.clone_from(&title);
                    }
                }
                self.save_imported(id, output)
            }
            Command::AddSong(opal_api::AddSong { song }) => {
                if song
                    .sections
                    .iter()
                    .all(|section| section.slides.is_empty())
                {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: "the song has no words; give at least one section with a slide"
                            .into(),
                    });
                }
                let output = opal_import::copied::song(
                    &mut opal_import::Importer::new(opal_import::Ids::random()),
                    &song,
                );
                self.save_imported(id, output)
            }
            Command::SetDefaultTheme(opal_api::SetDefaultTheme { theme }) => {
                self.set_theme(id, theme.as_deref(), false)
            }
            Command::SetBibleTheme(opal_api::SetBibleTheme { theme }) => {
                self.set_theme(id, theme.as_deref(), true)
            }
            Command::ExportPack(opal_api::ExportPack { items, all, path }) => {
                let ids = if all {
                    self.library()?
                        .entries()
                        .into_iter()
                        .map(|entry| entry.summary.id)
                        .collect()
                } else {
                    items
                        .iter()
                        .map(|item| parse_id(item, id))
                        .collect::<Result<Vec<_>, _>>()?
                };
                let report = self
                    .library()?
                    .export_pack(&ids, Path::new(&path))
                    .map_err(|error| api_error(error, id))?;
                let event = Event::LibraryPackExported {
                    path,
                    items: report.items,
                    assets: report.assets,
                };
                self.send(None, vec![event], None)
            }
            Command::RenameLibrary(opal_api::RenameLibrary { path, name }) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(ApiError::InvalidArguments {
                        command: id.into(),
                        problem: "a library needs a name".into(),
                    });
                }
                let folder = Path::new(&path);
                let open = self
                    .library
                    .as_mut()
                    .filter(|library| same_folder(library.root(), folder));
                let renamed = match open {
                    Some(library) => library.rename(name),
                    None => opal_library::rename_library_at(folder, name),
                };
                renamed.map_err(|error| api_error(error, id))?;
                self.send(Some(id), vec![Event::LibrariesChanged {}], None)
            }
            Command::ImportPack(opal_api::ImportPack {
                path,
                items,
                styles,
            }) => {
                let choices = import_choices(items, styles, id)?;
                let (outcome, report) = self
                    .library_mut()?
                    .import_pack(
                        Path::new(&path),
                        &choices,
                        opal_library::PackLimits::default(),
                    )
                    .map_err(|error| api_error(error, id))?;
                let mut events = events(outcome.changes);
                events.push(Event::LibraryPackImported {
                    added: report.added,
                    updated: report.updated,
                    skipped: report.skipped,
                    new_assets: report.new_assets,
                });
                self.send(Some(id), events, Some(outcome.edits))
            }
            Command::Reindex(_) => {
                let items = self.library_mut()?.reindex();
                self.send(None, vec![Event::LibraryReindexed { items }], None)
            }
            Command::TrashUnreadableFiles(opal_api::TrashUnreadableFiles { paths }) => {
                let outcome = self
                    .library_mut()?
                    .trash_unreadable(&paths)
                    .map_err(|error| api_error(error, id))?;
                self.commit(id, outcome)
            }
            Command::Rescan(_) => {
                let library = self.library_mut()?;
                let (report, changes) = library.rescan();
                let saved = library.follow_saved_files(None);
                self.report = report;
                let mut events = events(changes);
                events.extend(saved_events(saved));
                self.send(None, events, None)
            }
            Command::ExportSongList(opal_api::ExportSongList { path }) => {
                let csv = self.song_list()?;
                std::fs::write(path.trim(), csv).map_err(|error| ApiError::Internal {
                    problem: format!("could not write {}: {error}", path.trim()),
                })?;
                self.send(None, Vec::new(), None)
            }
            Command::ExportOpenLyrics(opal_api::ExportOpenLyrics { items, path }) => {
                self.export_openlyrics(id, &items, path.trim())?;
                self.send(None, Vec::new(), None)
            }
            Command::SetBibleDetails(change) => self.set_bible_details(id, change),
            Command::RemoveBible(opal_api::RemoveBible { bible }) => {
                self.library()?
                    .remove_bible(&bible)
                    .map_err(|error| api_error(error, id))?;
                // Passages stop reading it.
                self.bibles.retain(|(kept, ..)| *kept != bible);
                self.send(None, vec![Event::BibleRemoved { id: bible }], None)
            }
            Command::Undo(_) => self.undo(false),
            Command::Redo(_) => self.undo(true),
            other => Err(ApiError::Internal {
                problem: format!("`{}` is not a library command", other.id()),
            }),
        }
    }

    /// `library.export_openlyrics`: writes songs or custom slides as
    /// OpenLyrics files, into a folder (each named after its title and
    /// authors, never over another file) or, for one item, to a file.
    /// Every song when `items` is empty.
    fn export_openlyrics(
        &self,
        command: &str,
        items: &[String],
        path: &str,
    ) -> Result<(), ApiError> {
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem,
        };
        let library = self.library()?;
        let ids = if items.is_empty() {
            library
                .entries()
                .into_iter()
                .filter(|entry| entry.summary.kind == opal_model::Kind::Song)
                .map(|entry| entry.summary.id)
                .collect()
        } else {
            items
                .iter()
                .map(|item| parse_id(item, command))
                .collect::<Result<Vec<_>, _>>()?
        };
        if ids.is_empty() {
            return Err(invalid("the library has no songs to export".into()));
        }
        let target = Path::new(path);
        if !target.is_absolute() {
            return Err(invalid(format!("`{path}` is not an absolute path")));
        }
        let folder = target.is_dir();
        if !folder && ids.len() > 1 {
            return Err(invalid(format!(
                "`{path}` is not a folder; several items go in a folder"
            )));
        }
        let styles = library.styles();
        let application = format!("Opal Presenter {}", env!("CARGO_PKG_VERSION"));
        let mut written = std::collections::BTreeSet::new();
        for id in ids {
            let item = library
                .read_item(&id)
                .map_err(|error| api_error(error, command))?
                .item;
            let xml = opal_import::openlyrics_export::export(&item, &styles, &application)
                .ok_or_else(|| {
                    invalid(format!(
                        "“{}” is a {}; only songs and custom slides can be exported as OpenLyrics",
                        item.title,
                        item.kind()
                    ))
                })?;
            let file = if folder {
                free_name(
                    target,
                    &opal_import::openlyrics_export::file_name(&item),
                    &written,
                )
            } else {
                target.to_path_buf()
            };
            std::fs::write(&file, xml).map_err(|error| ApiError::FileError {
                path: file.to_string_lossy().into_owned(),
                problem: error.to_string(),
            })?;
            written.insert(file);
        }
        Ok(())
    }

    /// `service.save` and `service.save_as`: writes `service` and
    /// everything it uses to a service file.
    fn save_service_file(
        &mut self,
        mut service: opal_model::Item,
        path: &Path,
        without_media: bool,
        style: &crate::scripture::VerseStyle,
        level: opal_model::theme::ThemeLevel,
    ) -> Result<(), ApiError> {
        let id = "service.save";
        self.carry_passages(&mut service, style);
        self.library()?
            .write_service_file(&service, path, without_media, level)
            .map_err(|error| match error {
                opal_library::LibraryError::Io { path, source } => ApiError::FileError {
                    path: path.display().to_string(),
                    problem: source.to_string(),
                },
                other => api_error(other, id),
            })?;
        Ok(())
    }

    /// `service.open`: reads a service file, adding what the library lacks
    /// of it (announced, but not a change to undo).
    fn open_service_file(&mut self, path: &Path) -> Result<(opal_model::Item, bool), ApiError> {
        let id = "service.open";
        let opened = self
            .library_mut()?
            .open_service_file(path, opal_library::PackLimits::default())
            .map_err(|error| match error {
                opal_library::LibraryError::Pack(problem) => ApiError::FileError {
                    path: path.display().to_string(),
                    problem: problem.to_string(),
                },
                other => api_error(other, id),
            })?;
        let changes = events(opened.outcome.changes);
        if !changes.is_empty() {
            self.send(None, changes, None)?;
        }
        Ok((opened.service, opened.without_media))
    }

    /// Saves a service that came in with an import as a file in the
    /// service folder, under its title (numbered when the name is taken).
    fn save_imported_service(&mut self, service: &opal_model::Item) -> Result<PathBuf, ApiError> {
        let folder = self.service_folder.clone();
        std::fs::create_dir_all(&folder).map_err(|error| ApiError::FileError {
            path: folder.display().to_string(),
            problem: error.to_string(),
        })?;
        let name = crate::service_name::file_name(&service.title);
        let mut path = folder.join(format!("{name}.opal-service"));
        let mut n = 2;
        while path.exists() {
            path = folder.join(format!("{name} {n}.opal-service"));
            n += 1;
        }
        let library = self.library()?;
        library
            .write_service_file(
                service,
                &path,
                false,
                opal_model::theme::ThemeLevel::default(),
            )
            .map_err(|error| api_error(error, "library.import"))?;
        Ok(path)
    }

    /// `bible.set_details`: a Bible's name, short name, language,
    /// copyright and permissions.
    fn set_bible_details(
        &mut self,
        id: &'static str,
        change: opal_api::SetBibleDetails,
    ) -> Result<Receipt, ApiError> {
        let opal_api::SetBibleDetails {
            bible,
            name,
            abbreviation,
            attribution,
            copyright,
            language,
        } = change;
        let invalid = |problem: &str| ApiError::InvalidArguments {
            command: id.to_owned(),
            problem: problem.to_owned(),
        };
        let name = name.map(|name| name.trim().to_owned());
        if name.as_deref() == Some("") {
            return Err(invalid("a Bible needs a name"));
        }
        let language = language.map(|language| language.trim().to_owned());
        if language.as_deref() == Some("") {
            return Err(invalid("a Bible's language can't be empty"));
        }
        let text = |value: String| Some(value.trim().to_owned()).filter(|v| !v.is_empty());
        let info = self
            .library()?
            .set_bible_details(&bible, |info| {
                if let Some(name) = name {
                    info.name = name;
                }
                if let Some(abbreviation) = abbreviation {
                    abbreviation.trim().clone_into(&mut info.abbreviation);
                }
                if let Some(attribution) = attribution {
                    info.attribution = text(attribution);
                }
                if let Some(copyright) = copyright {
                    info.copyright = text(copyright);
                }
                if let Some(language) = language {
                    info.language = Some(language);
                }
            })
            .map_err(|error| api_error(error, id))?;
        // Passages read it again.
        self.bibles.retain(|(kept, ..)| *kept != bible);
        self.send(
            None,
            vec![Event::BibleChanged {
                id: bible,
                name: info.name,
            }],
            None,
        )
    }

    /// `bible.list` and `bible.passage`, with references written and read
    /// in `style`.
    fn bible_query(
        &mut self,
        query: Query,
        style: &crate::scripture::VerseStyle,
    ) -> Result<QueryResponse, ApiError> {
        match query {
            Query::GetBibleBooks(opal_api::GetBibleBooks { bible }) => {
                let read = self.bible(&bible, "bible.books")?;
                Ok(QueryResponse::GetBibleBooks(opal_api::BibleBooks {
                    books: read
                        .books
                        .iter()
                        .map(|book| opal_api::BibleBook {
                            id: book.id.clone(),
                            names: crate::scripture::typed_names(&read, &book.id),
                            name: style.book_name(&read, &book.id),
                            chapters: book.chapters.iter().map(|c| c.number).collect(),
                        })
                        .collect(),
                }))
            }
            Query::SearchBible(opal_api::SearchBible { bible, text, limit }) => {
                let read = self.bible(&bible, "bible.search")?;
                let limit = limit.map_or(100, |l| usize::try_from(l).unwrap_or(usize::MAX));
                let index = match &self.search_index {
                    Some((indexed, index)) if Arc::ptr_eq(indexed, &read) => index.clone(),
                    _ => {
                        let index = Arc::new(opal_bible::SearchIndex::new(&read));
                        self.search_index = Some((read.clone(), index.clone()));
                        index
                    }
                };
                let (found, total) = read.search_in(&index, &text, limit);
                Ok(QueryResponse::SearchBible(opal_api::BibleSearchResults {
                    verses: found
                        .into_iter()
                        .map(|v| opal_api::FoundVerseText {
                            reference: format!(
                                "{} {}{}{}",
                                style.book_name(&read, &v.book.id),
                                v.chapter,
                                style.separators.verse_mark(),
                                v.verse
                            ),
                            book: v.book.id.clone(),
                            chapter: v.chapter,
                            verse: v.verse,
                            text: v.text.to_owned(),
                        })
                        .collect(),
                    total: u32::try_from(total).unwrap_or(u32::MAX),
                }))
            }
            Query::ListBibles(_) => Ok(QueryResponse::ListBibles(opal_api::BibleList {
                bibles: self
                    .library()?
                    .bibles()
                    .into_iter()
                    .map(|entry| opal_api::BibleSummary {
                        id: entry.id,
                        name: entry.info.name,
                        abbreviation: entry.info.abbreviation,
                        language: entry.info.language,
                        attribution: entry.info.attribution,
                        copyright: entry.info.copyright,
                        paragraphs: entry.info.paragraphs,
                        words_of_jesus: entry.info.words_of_jesus,
                        headings: entry.info.headings,
                        notes: entry.info.notes,
                        books: u32::try_from(entry.books).unwrap_or(u32::MAX),
                    })
                    .collect(),
            })),
            Query::GetPassage(opal_api::GetPassage { bible, reference }) => {
                let command = "bible.passage";
                let read = self.bible(&bible, command)?;
                let passages =
                    style
                        .parse(&reference, &read)
                        .map_err(|error| ApiError::InvalidArguments {
                            command: command.into(),
                            problem: error.to_string(),
                        })?;
                let passages = crate::scripture::ended(passages, &read);
                let verses = passages
                    .iter()
                    .flat_map(|passage| {
                        read.verses(passage)
                            .into_iter()
                            .map(|v| passage_verse_text(passage.book.osis, &v))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                Ok(QueryResponse::GetPassage(opal_api::PassageText {
                    reference: style.reference(&passages, &read),
                    abbreviation: read.info.abbreviation.clone(),
                    verses,
                }))
            }
            other => Err(ApiError::Internal {
                problem: format!("{} is not a Bible query", other.meta().id),
            }),
        }
    }

    /// The fonts the items `items` carry that may not be embedded
    /// (`library.list_restricted_fonts`), by name, each once.
    fn restricted_fonts(&self, items: &[String]) -> Result<QueryResponse, ApiError> {
        const ID: &str = "library.list_restricted_fonts";
        let library = self.library()?;
        let mut fonts = Vec::new();
        for item in items {
            let read = library
                .read_item(&parse_id(item, ID)?)
                .map_err(|error| api_error(error, ID))?;
            fonts.extend(restricted_fonts(&read.item));
        }
        fonts.sort_unstable();
        fonts.dedup();
        Ok(QueryResponse::ListRestrictedFonts(
            opal_api::RestrictedFonts { fonts },
        ))
    }

    /// `library.get_state`: the open library, if there is one.
    fn library_state(&self) -> LibraryState {
        LibraryState {
            revision: self.revision,
            library: self
                .library
                .as_ref()
                .map(|library| library_info(library, &self.report)),
        }
    }

    /// `library.file_details`: what the item's file says about itself.
    fn file_details(&self, item: &str) -> Result<opal_api::FileDetails, ApiError> {
        let id = query_id(item)?;
        let library = self.library()?;
        let read = library
            .read_item(&id)
            .map_err(|error| api_error(error, "library.file_details"))?;
        let (asset, pages) = match &read.item.body {
            opal_model::Body::Media { content, .. } => (Some(&content.asset), 0),
            opal_model::Body::Presentation { content, .. } => {
                (Some(&content.asset), content.images.len())
            }
            _ => (None, 0),
        };
        let mut details = asset
            .and_then(|asset| opal_library::asset_path(library.root(), asset))
            .map_or_default(|path| crate::file_details::read(&path));
        // A file Opal doesn't read has the pictures made of it.
        if details.slides.is_none() && pages > 0 {
            details.slides = u32::try_from(pages).ok();
        }
        Ok(details)
    }

    fn query(&mut self, query: Query) -> Result<QueryResponse, ApiError> {
        match query {
            Query::GetLibraryState(_) => Ok(QueryResponse::GetLibraryState(self.library_state())),
            query @ (Query::ListBibles(_)
            | Query::GetBibleBooks(_)
            | Query::GetPassage(_)
            | Query::SearchBible(_)) => {
                let style = crate::scripture::VerseStyle::of(&opal_api::ItemDefaults::default());
                self.bible_query(query, &style)
            }
            // The handle adds the theme level (`Job::ItemTheme`).
            Query::GetItemTheme(_) => Err(ApiError::Internal {
                problem: "`library.theme_for` is handled by the core handle".into(),
            }),
            Query::CompareLibraries(opal_api::CompareLibraries { with }) => {
                self.compare_libraries(&with)
            }
            query @ (Query::ListVersions(_)
            | Query::CompareVersions(_)
            | Query::GetVersion(_)
            | Query::DifferingArrangements(_)
            | Query::GetItemPreview(_)) => self.versions_query(query),
            Query::GetFileDetails(opal_api::GetFileDetails { id }) => {
                self.file_details(&id).map(QueryResponse::GetFileDetails)
            }
            Query::GetItem(GetItem { id: item }) => {
                let id = query_id(&item)?;
                let library = self.library()?;
                let entry = library
                    .entry(&id)
                    .ok_or_else(|| ApiError::ItemNotFound { id: item.clone() })?;
                let read = library
                    .read_item(&id)
                    .map_err(|error| api_error(error, "library.get_item"))?;
                let item =
                    serde_json::from_slice(&read.item.to_canonical_bytes()).map_err(|error| {
                        ApiError::Internal {
                            problem: format!("an item did not read back as JSON: {error}"),
                        }
                    })?;
                Ok(QueryResponse::GetItem(ItemDetails {
                    revision: self.revision,
                    info: item_info(&entry),
                    item,
                    issues: read.issues.iter().map(item_issue).collect(),
                }))
            }
            Query::Search(search) => self.search(search),
            Query::ListFolders(opal_api::ListFolders { tab }) => self.list_folders(tab),
            Query::ListTags(opal_api::ListTags { tab }) => self.list_tags(tab),
            Query::MatchSongs(args) => self.match_songs(args).map(QueryResponse::MatchSongs),
            Query::FindDuplicates(_) => self.find_duplicates(),
            Query::ListSharedValues(opal_api::ListSharedValues { field }) => {
                self.shared_values(field)
            }
            Query::InspectBibleFiles(opal_api::InspectBibleFiles { paths }) => {
                inspect_bible_files(&paths).map(QueryResponse::InspectBibleFiles)
            }
            Query::InspectPack(opal_api::InspectPack { path }) => {
                let preview = self
                    .library()?
                    .inspect_pack(Path::new(&path), opal_library::PackLimits::default())
                    .map_err(|error| api_error(error, "library.inspect_pack"))?;
                Ok(QueryResponse::InspectPack(pack_contents(preview)))
            }
            Query::ReadItemFile(opal_api::ReadItemFile { path, item_kind }) => {
                self.read_item_file(&path, &item_kind)
            }
            Query::GetThemeUsage(opal_api::GetThemeUsage { id: theme }) => {
                let id = query_id(&theme)?;
                let library = self.library()?;
                let themes = &library.manifest().themes;
                Ok(QueryResponse::GetThemeUsage(opal_api::ThemeUsage {
                    default: themes.default == Some(id),
                    bible: themes.bible == Some(id),
                    users: library
                        .theme_users(&id)
                        .into_iter()
                        .map(|entry| opal_api::ThemeUser {
                            id: entry.summary.id.to_string(),
                            title: entry.summary.title,
                            kind: entry.summary.kind.to_string(),
                        })
                        .collect(),
                }))
            }
            Query::ListRestrictedFonts(ask) => self.restricted_fonts(&ask.items),
            Query::ListConflicts(_) => {
                let library = self.library()?;
                Ok(QueryResponse::ListConflicts(opal_api::ConflictList {
                    revision: self.revision,
                    conflicts: library.conflicts().iter().map(conflict_info).collect(),
                }))
            }
            other => Err(ApiError::Internal {
                problem: format!("`{}` is not a library query", other.id()),
            }),
        }
    }

    /// The queries about kept versions and copying between libraries.
    fn versions_query(&self, query: Query) -> Result<QueryResponse, ApiError> {
        match query {
            Query::ListVersions(opal_api::ListVersions { id, library }) => {
                self.with_library(library.as_deref(), "item.list_versions", |library| {
                    Self::list_versions(library, id)
                })
            }
            Query::CompareVersions(opal_api::CompareVersions {
                id,
                version,
                other,
                library,
            }) => self.with_library(library.as_deref(), "item.compare_versions", |library| {
                Self::compare_versions(library, &id, &version, other)
            }),
            Query::GetVersion(opal_api::GetVersion {
                id,
                version,
                library,
            }) => self.with_library(library.as_deref(), "item.get_version", |library| {
                Self::get_version(library, &id, &version)
            }),
            Query::DifferingArrangements(opal_api::DifferingArrangements {
                items,
                to,
                from,
                version,
            }) => self.differing_arrangements(&items, &to, from.as_deref(), version.as_deref()),
            Query::GetItemPreview(opal_api::GetItemPreview {
                id,
                library,
                arrangement,
            }) => self.with_library(library.as_deref(), "library.item_preview", |library| {
                crate::item_preview::preview(library, &id, arrangement.as_deref())
                    .map(QueryResponse::GetItemPreview)
            }),
            other => Err(ApiError::Internal {
                problem: format!("`{}` is not a versions query", other.meta().id),
            }),
        }
    }

    /// Runs `read` on the open library, or with `library` on that one,
    /// opened for the read.
    fn with_library<T>(
        &self,
        library: Option<&str>,
        command: &str,
        read: impl FnOnce(&Library) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let open = self.library()?;
        match library.filter(|folder| !same_folder(open.root(), Path::new(folder))) {
            None => read(open),
            Some(folder) => read(&self.open_other(folder, command)?),
        }
    }

    /// Opens the library at `folder` beside the open one, to read it.
    fn open_other(&self, folder: &str, command: &str) -> Result<Library, ApiError> {
        let path = Path::new(folder);
        match Library::open(path, &self.options) {
            Ok((other, _)) => Ok(other),
            Err(error) if path.is_dir() => Err(api_error(error, command)),
            Err(_) => Err(ApiError::LibraryUnavailable {
                library: path.file_name().map_or_else(
                    || folder.to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                path: folder.to_owned(),
            }),
        }
    }

    /// `library.differing_arrangements`: what copying `items` would find
    /// differing, read as `library.copy_items` would copy them.
    fn differing_arrangements(
        &self,
        items: &[String],
        to: &str,
        from: Option<&str>,
        version: Option<&str>,
    ) -> Result<QueryResponse, ApiError> {
        const COMMAND: &str = "library.differing_arrangements";
        let Some((first, others)) = items.split_first() else {
            return Err(ApiError::InvalidArguments {
                command: COMMAND.into(),
                problem: "no items were given".into(),
            });
        };
        let ids = parse_ids(first, others, COMMAND)?;
        let open = self.library()?;
        let other = self.open_other(from.unwrap_or(to), COMMAND)?;
        let (source, target) = if from.is_some() {
            (&other, open)
        } else {
            (open, &other)
        };
        let found = opal_library::transfer::differing_arrangements(source, target, &ids, version)
            .map_err(|error| api_error(error, COMMAND))?;
        let outline =
            |side: opal_library::transfer::ArrangementSide| opal_api::ArrangementOutline {
                name: side.name,
                key: side.key,
                order: side.order,
            };
        Ok(QueryResponse::DifferingArrangements(
            opal_api::ArrangementDifferences {
                to: target.manifest().name.clone(),
                from: source.manifest().name.clone(),
                arrangements: found
                    .into_iter()
                    .map(|row| opal_api::ArrangementDifference {
                        item: row.item.to_string(),
                        title: row.title,
                        arrangement: row.arrangement,
                        mine: outline(row.mine),
                        copied: outline(row.copied),
                    })
                    .collect(),
            },
        ))
    }

    /// `item.list_versions`.
    fn list_versions(library: &Library, item: String) -> Result<QueryResponse, ApiError> {
        let id = query_id(&item)?;
        let current = library
            .read_item(&id)
            .map(|read| opal_model::version_hash(&read.item))
            .ok();
        let versions = library
            .versions(&id)
            .iter()
            .map(|version| crate::versions::info(version, current.as_ref()))
            .collect();
        Ok(QueryResponse::ListVersions(opal_api::ItemVersions {
            id: item,
            versions,
            versions_to_keep: library.manifest().versions_to_keep,
        }))
    }

    /// `library.compare`: what each library has that the other hasn't.
    fn compare_libraries(&self, with: &str) -> Result<QueryResponse, ApiError> {
        let library = self.library()?;
        let folder = Path::new(&with);
        if same_folder(library.root(), folder) {
            return Err(ApiError::InvalidArguments {
                command: "library.compare".into(),
                problem: "that is the open library; choose another".into(),
            });
        }
        let other = self.open_other(with, "library.compare")?;
        let rows = |rows: Vec<opal_library::compare::Missing>| {
            rows.into_iter()
                .map(|row| opal_api::LibraryDifference {
                    id: row.id.to_string(),
                    title: row.title,
                    kind: row.kind.as_str().to_owned(),
                    arrangement: row.arrangement,
                    size: row.size,
                    by: row.by,
                    changed: row.changed,
                })
                .collect()
        };
        Ok(QueryResponse::CompareLibraries(
            opal_api::LibraryComparison {
                mine: library.manifest().name.clone(),
                theirs: other.manifest().name.clone(),
                only_theirs: rows(opal_library::compare::missing(&other, library)),
                only_mine: rows(opal_library::compare::missing(library, &other)),
            },
        ))
    }

    /// `item.compare_versions`.
    fn compare_versions(
        library: &Library,
        item: &str,
        version: &str,
        other: Option<String>,
    ) -> Result<QueryResponse, ApiError> {
        let id = query_id(item)?;
        let chosen = read_version(library, &id, version)?;
        let other = match other.filter(|other| !other.is_empty()) {
            Some(other) => read_version(library, &id, &other)?,
            None => {
                library
                    .read_item(&id)
                    .map_err(|error| api_error(error, "item.compare_versions"))?
                    .item
            }
        };
        Ok(QueryResponse::CompareVersions(crate::versions::compare(
            &chosen, &other,
        )))
    }

    /// `item.get_version`.
    fn get_version(
        library: &Library,
        item: &str,
        version: &str,
    ) -> Result<QueryResponse, ApiError> {
        let id = query_id(item)?;
        let current = library
            .read_item(&id)
            .map(|read| opal_model::version_hash(&read.item))
            .ok();
        let kept = library
            .versions(&id)
            .into_iter()
            .find(|kept| kept.file == version)
            .ok_or_else(|| ApiError::VersionNotFound {
                id: item.to_owned(),
                version: version.to_owned(),
            })?;
        let chosen = read_version(library, &id, version)?;
        let json = serde_json::from_slice(&chosen.to_canonical_bytes()).map_err(|error| {
            ApiError::Internal {
                problem: format!("a version did not read back as JSON: {error}"),
            }
        })?;
        Ok(QueryResponse::GetVersion(opal_api::ItemVersion {
            info: crate::versions::info(&kept, current.as_ref()),
            item: json,
        }))
    }

    /// Answers `library.folders`.
    fn list_folders(&self, tab: opal_api::FolderTab) -> Result<QueryResponse, ApiError> {
        let library = self.library()?;
        Ok(QueryResponse::ListFolders(opal_api::FolderList {
            revision: self.revision,
            folders: library
                .folders(folder_root(tab))
                .into_iter()
                .map(|folder| opal_api::FolderInfo {
                    name: folder
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    path: folder.path,
                    items: folder.items,
                })
                .collect(),
        }))
    }

    /// Answers `library.tags`.
    fn list_tags(&self, tab: Option<opal_api::FolderTab>) -> Result<QueryResponse, ApiError> {
        let library = self.library()?;
        let kinds: Vec<opal_model::Kind> = tab.map_or_else(Vec::new, |tab| {
            tab.tab()
                .kinds()
                .iter()
                .map(|kind| opal_model::Kind::from(*kind))
                .collect()
        });
        let tags = library.tags(&kinds).map_err(|error| ApiError::Internal {
            problem: format!("the search index failed: {error}"),
        })?;
        Ok(QueryResponse::ListTags(opal_api::TagList {
            revision: self.revision,
            tags: tags
                .into_iter()
                .map(|(tag, items)| opal_api::TagCount { tag, items })
                .collect(),
        }))
    }

    /// Answers `library.find_duplicates`.
    fn find_duplicates(&self) -> Result<QueryResponse, ApiError> {
        let groups = self
            .library()?
            .find_duplicates()
            .map_err(|error| ApiError::Internal {
                problem: format!("the search index failed: {error}"),
            })?;
        Ok(QueryResponse::FindDuplicates(opal_api::Duplicates {
            revision: self.revision,
            groups: groups
                .into_iter()
                .map(|group| opal_api::DuplicateSongs {
                    songs: group.songs.iter().map(item_info).collect(),
                    same_ccli: group.same_ccli,
                    same_title: group.same_title,
                    words: group.words,
                })
                .collect(),
        }))
    }

    /// The library's songs as CSV, by title: a header row, then one row a
    /// song, every field quoted.
    fn song_list(&self) -> Result<String, ApiError> {
        let library = self.library()?;
        let mut songs: Vec<Vec<String>> = library
            .entries()
            .into_iter()
            .filter(|entry| entry.summary.kind == opal_model::Kind::Song)
            .filter_map(|entry| library.read_item(&entry.summary.id).ok())
            .filter_map(|read| {
                let item = read.item;
                let opal_model::Body::Song { core, .. } = &item.body else {
                    return None;
                };
                let join = |values: Vec<String>| values.join("; ");
                Some(vec![
                    item.title.clone(),
                    join(core.alternate_titles.clone()),
                    join(core.authors.iter().map(|a| a.name.clone()).collect()),
                    core.ccli.clone().unwrap_or_default(),
                    core.copyright.clone().unwrap_or_default(),
                    join(
                        core.songbooks
                            .iter()
                            .map(|b| match &b.entry {
                                Some(entry) => format!("{} {entry}", b.name),
                                None => b.name.clone(),
                            })
                            .collect(),
                    ),
                    join(core.topics.clone()),
                ])
            })
            .collect();
        songs.sort_by_key(|row| row[0].to_lowercase());
        let header = [
            "Title",
            "Other titles",
            "Authors",
            "CCLI number",
            "Copyright",
            "Songbooks",
            "Topics",
        ];
        let quote = |field: &str| format!("\"{}\"", field.replace('"', "\"\""));
        let mut csv = header.map(quote).join(",");
        csv.push_str("\r\n");
        for row in songs {
            csv.push_str(&row.iter().map(|f| quote(f)).collect::<Vec<_>>().join(","));
            csv.push_str("\r\n");
        }
        Ok(csv)
    }

    /// Answers `library.list_shared_values`.
    fn shared_values(&self, field: opal_api::SharedField) -> Result<QueryResponse, ApiError> {
        let values = self.library()?.shared_values(shared_field(field));
        Ok(QueryResponse::ListSharedValues(opal_api::SharedValues {
            revision: self.revision,
            values: values
                .into_iter()
                .map(|v| opal_api::SharedValue {
                    value: v.value,
                    songs: v.songs,
                    song_titles: v.titles,
                })
                .collect(),
        }))
    }

    /// Answers `library.match_songs`.
    fn match_songs(&self, args: opal_api::MatchSongs) -> Result<opal_api::SongMatches, ApiError> {
        let library = self.library()?;
        let query = opal_library::SongQuery {
            text: args.text.unwrap_or_default(),
            title: args.title.unwrap_or_default(),
            ccli: args.ccli.unwrap_or_default(),
            limit: args.limit.unwrap_or(MATCH_LIMIT).clamp(1, MAX_MATCHES),
        };
        if [&query.text, &query.title, &query.ccli]
            .iter()
            .all(|given| given.trim().is_empty())
        {
            return Err(ApiError::InvalidArguments {
                command: "library.match_songs".into(),
                problem: "give some words, a title or a CCLI number".into(),
            });
        }
        let matches = library
            .match_songs(&query)
            .map_err(|error| ApiError::Internal {
                problem: format!("the search index failed: {error}"),
            })?;
        Ok(opal_api::SongMatches {
            revision: self.revision,
            matches: matches
                .into_iter()
                .map(|found| opal_api::SongMatch {
                    item: item_info(&found.entry),
                    score: found.score,
                    matched: found
                        .matched
                        .iter()
                        .map(|on| match on {
                            opal_library::MatchedOn::Ccli => opal_api::MatchedOn::Ccli,
                            opal_library::MatchedOn::Title => opal_api::MatchedOn::Title,
                            opal_library::MatchedOn::Words => opal_api::MatchedOn::Words,
                        })
                        .collect(),
                    variations: found
                        .variations
                        .into_iter()
                        .map(|(id, name)| opal_api::VariationSummary { id, name })
                        .collect(),
                })
                .collect(),
        })
    }

    /// Answers `library.search`.
    fn search(&self, search: opal_api::Search) -> Result<QueryResponse, ApiError> {
        let library = self.library()?;
        let query = search_query(search)?;
        let results = library.search(&query).map_err(|error| ApiError::Internal {
            problem: format!("the search index failed: {error}"),
        })?;
        Ok(QueryResponse::Search(opal_api::SearchResults {
            revision: self.revision,
            total: results.total,
            hits: results
                .hits
                .iter()
                .map(|hit| opal_api::SearchHit {
                    item: item_info(&hit.entry),
                    snippet: hit.snippet.clone(),
                    item_type: hit.item_type.clone(),
                    columns: hit.columns.clone(),
                })
                .collect(),
        }))
    }

    /// Saves a search under a name (`library.save_filter`), replacing one
    /// of the same name in the same tab.
    fn save_filter(
        &mut self,
        id: &'static str,
        args: opal_api::SaveFilter,
    ) -> Result<Receipt, ApiError> {
        let name = args.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(ApiError::InvalidArguments {
                command: id.to_owned(),
                problem: "a saved search needs a name".into(),
            });
        }
        let folder = match args.folder {
            Some(folder) => {
                Some(opal_library::folder_path(&folder).map_err(|error| api_error(error, id))?)
            }
            None => None,
        };
        let filter = opal_model::SavedFilter {
            name,
            tab: args.tab.as_str().to_owned(),
            query: args.query.trim().to_owned(),
            folder,
            tags: opal_model::normalise_tags(&args.tags),
            types: args.types,
            favourites: args.favourites,
            extra: opal_model::Extra::new(),
        };
        let library = self.library_mut()?;
        let mut filters = library.manifest().saved_filters.clone();
        match filters
            .iter_mut()
            .find(|f| f.tab == filter.tab && same_name(&f.name, &filter.name))
        {
            Some(existing) => {
                // Keep what a newer Opal added to it.
                let extra = std::mem::take(&mut existing.extra);
                *existing = opal_model::SavedFilter { extra, ..filter };
            }
            None => filters.push(filter),
        }
        library
            .set_saved_filters(filters)
            .map_err(|error| api_error(error, id))?;
        let event = Event::LibraryFiltersChanged {
            filters: saved_filters(library),
        };
        self.send(Some(id), vec![event], None)
    }

    /// Adds a language of the library's own, or renames one
    /// (`library.add_language`).
    fn add_language(
        &mut self,
        id: &'static str,
        args: &opal_api::AddLanguage,
    ) -> Result<Receipt, ApiError> {
        let name = args.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let tag = opal_model::LanguageTag::new(args.tag.trim());
        if name.is_empty() || name.chars().count() > 60 {
            return Err(ApiError::InvalidArguments {
                command: id.to_owned(),
                problem: "a language needs a name of at most 60 characters".into(),
            });
        }
        if !tag.is_valid() || !tag.is_private() {
            return Err(ApiError::InvalidArguments {
                command: id.to_owned(),
                problem: format!(
                    "{:?} is not a tag of the library's own, such as en-x-kriol",
                    args.tag
                ),
            });
        }
        let library = self.library_mut()?;
        let mut languages = library.manifest().languages.clone();
        match languages.iter_mut().find(|l| l.tag.matches(&tag)) {
            Some(existing) if existing.name == name => {
                return self.send(Some(id), Vec::new(), None);
            }
            Some(existing) => existing.name = name,
            None => languages.push(opal_model::CustomLanguage {
                tag,
                name,
                extra: opal_model::Extra::new(),
            }),
        }
        library
            .set_languages(languages)
            .map_err(|error| api_error(error, id))?;
        let event = Event::LibraryLanguagesChanged {
            languages: custom_languages(library),
        };
        self.send(Some(id), vec![event], None)
    }

    fn library(&self) -> Result<&Library, ApiError> {
        self.library.as_ref().ok_or(ApiError::NoLibrary)
    }

    fn library_mut(&mut self) -> Result<&mut Library, ApiError> {
        self.library.as_mut().ok_or(ApiError::NoLibrary)
    }

    /// Sets the library's default theme, or its Bible theme.
    fn set_theme(
        &mut self,
        id: &'static str,
        theme: Option<&str>,
        bible: bool,
    ) -> Result<Receipt, ApiError> {
        let theme = theme
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| parse_id(text, id))
            .transpose()?;
        let library = self.library_mut()?;
        if let Some(theme) = theme {
            let is_theme = library
                .entry(&theme)
                .is_some_and(|entry| entry.summary.kind == opal_model::Kind::Theme);
            if !is_theme {
                return Err(ApiError::InvalidArguments {
                    command: id.to_owned(),
                    problem: format!("{theme} is not a theme in this library"),
                });
            }
        }
        let mut themes = library.manifest().themes.clone();
        if bible {
            themes.bible = theme;
        } else {
            themes.default = theme;
        }
        library
            .set_themes(themes.clone())
            .map_err(|error| api_error(error, id))?;
        let event = Event::LibraryThemesChanged {
            default: themes.default.map(|d| d.to_string()),
            bible: themes.bible.map(|d| d.to_string()),
        };
        self.send(Some(id), vec![event], None)
    }

    /// Adds the starter text styles the library does not have.
    fn add_starter_styles(&mut self, id: &'static str) -> Result<Receipt, ApiError> {
        let library = self.library_mut()?;
        let mut changes = Vec::new();
        for style in opal_model::style::starters::starters() {
            if library.entry(&style.id).is_some() {
                continue;
            }
            let outcome = library
                .save_item(style)
                .map_err(|error| api_error(error, id))?;
            changes.extend(outcome.changes);
        }
        self.send(Some(id), events(changes), None)
    }

    /// Adds the starter themes the library does not have, and makes the
    /// first the default when there is none.
    fn add_starters(&mut self, id: &'static str) -> Result<Receipt, ApiError> {
        let library = self.library_mut()?;
        let mut changes = Vec::new();
        for theme in opal_model::theme::starters() {
            if library.entry(&theme.id).is_some() {
                continue;
            }
            let outcome = library
                .save_item(theme)
                .map_err(|error| api_error(error, id))?;
            changes.extend(outcome.changes);
        }
        let mut events = events(changes);
        let mut themes = library.manifest().themes.clone();
        // Plain Bible shows passages when nothing else is chosen.
        let bible_unset = themes.bible.is_none();
        if bible_unset {
            themes.bible = Some(opal_model::theme::bible_starter().id);
        }
        if themes.default.is_none() || bible_unset {
            themes.default = themes
                .default
                .or_else(|| Some(opal_model::theme::default_starter().id));
            library
                .set_themes(themes.clone())
                .map_err(|error| api_error(error, id))?;
            events.push(Event::LibraryThemesChanged {
                default: themes.default.map(|d| d.to_string()),
                bible: themes.bible.map(|d| d.to_string()),
            });
        }
        self.send(Some(id), events, None)
    }

    /// Saves imported items (and their files) into the open library.
    /// Stores each file and saves a media item for it.
    /// Stores each presentation file and saves an item for it.
    fn add_presentation_file(
        &mut self,
        path: &Path,
        from: &opal_model::AssetRef,
        pictures: Option<&crate::ports::SlidePictures>,
    ) -> Result<Receipt, ApiError> {
        const COMMAND: &str = "library.add_presentation";
        let not_imported = |reason: &str| ApiError::PresentationNotImported {
            file: path
                .file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned()),
            reason: reason.to_owned(),
        };
        let library = self.library_mut()?;
        if !path.is_file() {
            return Err(not_imported("missing"));
        }
        let stored = library
            .add_asset(path)
            .map_err(|error| api_error(error, COMMAND))?;
        if stored.asset != *from {
            // Not what was converted: the copy just made goes again.
            if !stored.existing {
                let _ = std::fs::remove_file(library.root().join(&stored.path));
            }
            return Err(not_imported("changed"));
        }
        let mut json = opal_library::media::presentation_item(path, &stored)
            .ok_or_else(|| not_imported("unknown"))?;
        if let Some(pictures) = pictures {
            let mut images = Vec::with_capacity(pictures.pages.len());
            let mut entries = Vec::new();
            for (n, page) in pictures.pages.iter().enumerate() {
                let kept = library
                    .add_asset_named(&pictures.picture(page), &format!("Slide {}.png", n + 1))
                    .map_err(|error| api_error(error, COMMAND))?;
                images.push(serde_json::Value::from(kept.asset.as_str()));
                let entry = serde_json::json!({
                    "path": kept.path,
                    "blake3": kept.asset.hash().unwrap_or_default(),
                });
                // Slides that look the same share a picture: list it once.
                if !entries.contains(&entry) {
                    entries.push(entry);
                }
            }
            if let Some(assets) = json["assets"].as_array_mut() {
                assets.extend(entries);
            }
            json["content"]["images"] = serde_json::Value::Array(images);
            json["content"]["imagesFrom"] = from.as_str().into();
        }
        // The videos and sounds the file only links to come with it, so
        // the item plays on any computer. One that can't be found is left
        // out, and its slide says so.
        let mut linked = Vec::new();
        let beside = path.parent().unwrap_or(Path::new(""));
        for link in opal_pptx::linked_media(path) {
            let found = opal_pptx::linked_places(&link, beside)
                .into_iter()
                .find(|place| place.is_file());
            let Some(found) = found else { continue };
            let Ok(kept) = library.add_asset_named(&found, &opal_pptx::linked_name(&link)) else {
                continue;
            };
            let entry = serde_json::json!({
                "path": kept.path,
                "blake3": kept.asset.hash().unwrap_or_default(),
            });
            if let Some(assets) = json["assets"].as_array_mut()
                && !assets.contains(&entry)
            {
                assets.push(entry);
            }
            linked.push(serde_json::json!({ "link": link, "asset": kept.asset.as_str() }));
        }
        if !linked.is_empty() {
            json["content"]["linked"] = serde_json::Value::Array(linked);
        }
        // Opal made this item, so nothing the operator can change would
        // make it one that saves.
        let fault = |error: ApiError| match error {
            ApiError::InvalidItem { .. } => not_imported("fault"),
            other => other,
        };
        let item = parse_item(json).map_err(fault)?;
        let outcome = library
            .save_item(item)
            .map_err(|error| fault(api_error(error, COMMAND)))?;
        self.send(Some(COMMAND), events(outcome.changes), None)
    }

    /// Reads the theme `item`, changes it with `change` and saves it.
    fn change_theme(
        &mut self,
        id: &'static str,
        item: &str,
        change: impl FnOnce(&mut Item) -> Result<(), opal_model::theme::edit::EditError>,
    ) -> Result<Receipt, ApiError> {
        let item = parse_id(item, id)?;
        let library = self.library_mut()?;
        let mut read = library
            .read_item(&item)
            .map_err(|error| api_error(error, id))?
            .item;
        change(&mut read).map_err(|error| ApiError::InvalidArguments {
            command: id.to_owned(),
            problem: error.to_string(),
        })?;
        // Saving an unchanged theme changes nothing.
        let outcome = library
            .save_item(read)
            .map_err(|error| api_error(error, id))?;
        self.commit(id, outcome)
    }

    fn set_theme_background(
        &mut self,
        id: &'static str,
        args: opal_api::SetThemeBackground,
    ) -> Result<Receipt, ApiError> {
        use opal_model::theme::edit::{Background, BackgroundKind};
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: id.to_owned(),
            problem,
        };
        let gradient = args
            .gradient
            .map(serde_json::from_value::<opal_model::theme::Gradient>)
            .transpose()
            .map_err(|error| invalid(format!("the gradient is not as the format says: {error}")))?;
        if gradient.as_ref().is_some_and(|g| g.stops.len() < 2) {
            return Err(invalid("a gradient needs at least two stops".into()));
        }
        let asset = args.asset.map(opal_model::AssetRef::from);
        if let Some(asset) = &asset {
            let root = self.library()?.root().to_owned();
            if !asset.is_valid() || opal_library::asset_path(&root, asset).is_none() {
                return Err(invalid(format!(
                    "the library has no file {}; add it with library.add_asset first",
                    asset.as_str()
                )));
            }
        }
        let fit = args.fit.as_deref().map(opal_model::theme::MediaFit::from);
        if fit.as_ref().is_some_and(|f| !f.is_known()) {
            return Err(invalid("fit is cover, contain or stretch".into()));
        }
        let focus = (args.focus_x.is_some() || args.focus_y.is_some()).then(|| {
            let clamp = |v: Option<f64>| Some(v.unwrap_or(0.5).clamp(0.0, 1.0));
            opal_model::theme::Focus {
                x: clamp(args.focus_x),
                y: clamp(args.focus_y),
                extra: opal_model::Extra::new(),
            }
        });
        let seconds = |v: Option<f64>| v.filter(|s| s.is_finite() && *s >= 0.0);
        if seconds(args.start) != args.start || seconds(args.end) != args.end {
            return Err(invalid("start and end are seconds, 0 or more".into()));
        }
        if let (Some(start), Some(end)) = (args.start, args.end)
            && end <= start
        {
            return Err(invalid("the end must be after the start".into()));
        }
        let wanted = Background {
            colour: args.colour,
            gradient,
            asset,
            fit,
            focus,
            start: args.start,
            end: args.end,
            device: args.device.filter(|d| !d.trim().is_empty()),
            url: args.url.filter(|u| !u.trim().is_empty()),
            ndi: args.ndi.filter(|n| !n.trim().is_empty()),
            ..Background::new(BackgroundKind::from(args.kind.as_str()))
        };
        if wanted
            .url
            .as_deref()
            .is_some_and(|url| !opal_model::media::is_stream_url(url))
        {
            return Err(invalid(
                "a stream's address starts srt://, rtmp://, rtmps://, rtsp://, https:// or http://"
                    .into(),
            ));
        }
        self.change_theme(id, &args.id, |theme| {
            opal_model::theme::edit::set_background(theme, wanted)
        })
    }

    /// Keeps a presentation's pictures with it: each goes into the asset
    /// store, and the item lists them (`images`) with the hash of the file
    /// they were made from (`imagesFrom`). Pictures it had before are
    /// dropped from its assets, so the library tidies them away.
    fn keep_pictures(
        &mut self,
        id: ItemId,
        from: &opal_model::AssetRef,
        pictures: &crate::ports::SlidePictures,
    ) -> Result<(), ApiError> {
        const COMMAND: &str = "library.keep_pictures";
        let library = self.library_mut()?;
        let mut item = library
            .read_item(&id)
            .map_err(|error| api_error(error, COMMAND))?
            .item;
        let opal_model::Body::Presentation { content, .. } = &mut item.body else {
            return Ok(());
        };
        if content.images_from.as_ref() == Some(from) && !content.images.is_empty() {
            return Ok(()); // Kept already.
        }
        let mut images = Vec::with_capacity(pictures.pages.len());
        for (n, page) in pictures.pages.iter().enumerate() {
            let stored = library
                .add_asset_named(&pictures.picture(page), &format!("Slide {}.png", n + 1))
                .map_err(|error| api_error(error, COMMAND))?;
            images.push(stored.asset);
        }
        let old = std::mem::replace(&mut content.images, images.clone());
        content.images_from = Some(from.clone());
        let source = content.asset.clone();
        item.assets.retain(|entry| {
            let asset = entry.asset();
            asset == source || !old.contains(&asset)
        });
        for image in &images {
            item.add_asset(image);
        }
        let outcome = library
            .save_item(item)
            .map_err(|error| api_error(error, COMMAND))?;
        if !outcome.changes.is_empty() {
            self.send(None, events(outcome.changes), None)?;
        }
        Ok(())
    }

    fn add_media(&mut self, id: &'static str, paths: &[String]) -> Result<Receipt, ApiError> {
        let media = self.media.clone();
        let library = self.library_mut()?;
        let mut changes = Vec::new();
        // Files Opal doesn't know by their extension, and the first other
        // reason a file wasn't added.
        let mut unknown = Vec::new();
        let mut failed = None;
        for path in paths {
            let path = Path::new(path);
            if opal_model::media::MediaType::from_extension(
                path.extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default(),
            )
            .is_none()
            {
                unknown.push(path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                ));
                continue;
            }
            let stored = match library.add_asset(path) {
                Ok(stored) => stored,
                Err(error) => {
                    failed.get_or_insert_with(|| api_error(error, id));
                    continue;
                }
            };
            let Some(mut json) = opal_library::media::media_item(path, &stored) else {
                continue;
            };
            // Video and sound: their size and length, if this copy of Opal
            // can read them.
            if json["content"]["type"] != "image" {
                let facts = media.probe(path);
                let content = &mut json["content"];
                if let (Some(width), Some(height)) = (facts.width, facts.height) {
                    content["width"] = width.into();
                    content["height"] = height.into();
                }
                if let Some(duration) = facts.duration.filter(|d| d.is_finite() && *d > 0.0) {
                    content["duration"] = duration.into();
                }
            }
            match parse_item(json).and_then(|item| {
                library
                    .save_item(item)
                    .map_err(|error| api_error(error, id))
            }) {
                Ok(outcome) => changes.extend(outcome.changes),
                Err(error) => {
                    failed.get_or_insert(error);
                }
            }
        }
        if changes.is_empty() {
            // A file that couldn't be copied or saved says more than one
            // Opal doesn't know.
            return Err(failed.unwrap_or_else(|| match unknown.split_first() {
                Some((file, others)) => ApiError::NotMedia {
                    file: file.clone(),
                    others: others.len(),
                },
                None => ApiError::InvalidArguments {
                    command: id.to_owned(),
                    problem: "no files were given".to_owned(),
                },
            }));
        }
        self.send(Some(id), events(changes), None)
    }

    /// The first item of `kind` in a file, for replacing an item being
    /// edited (`library.read_item_file`).
    fn read_item_file(&mut self, path: &str, kind: &str) -> Result<QueryResponse, ApiError> {
        let id = "library.read_item_file";
        let problem = |problem: String| ApiError::InvalidArguments {
            command: id.to_owned(),
            problem,
        };
        let file = Path::new(path);
        let is_opal = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("opal"));
        let item = if is_opal {
            let bytes = std::fs::read(file).map_err(|e| problem(e.to_string()))?;
            let mut item = opal_model::Item::from_slice(&bytes)
                .map_err(|e| problem(e.to_string()))?
                .item;
            item.id = opal_model::ItemId::generate();
            Some(item)
        } else {
            let output = opal_import::Importer::new(opal_import::Ids::random())
                .import_path(file)
                .map_err(|error| problem(error.to_string()))?;
            let library = self.library_mut()?;
            for asset in &output.assets {
                let stored = match &asset.data {
                    opal_import::AssetData::Path(path) => {
                        library.add_asset_named(path, &asset.file_name())
                    }
                    opal_import::AssetData::Bytes(bytes) => {
                        library.add_asset_bytes(bytes, &asset.file_name())
                    }
                };
                if let Err(error) = stored {
                    eprintln!("[opal-core] a file from {path} could not be stored: {error}");
                }
            }
            output
                .items
                .into_iter()
                .map(|imported| imported.item)
                .find(|item| item.kind().as_str() == kind)
        };
        let item = item
            .filter(|item| item.kind().as_str() == kind)
            .ok_or_else(|| problem(format!("there is no {kind} in the file")))?;
        let item = serde_json::from_slice(&item.to_canonical_bytes()).map_err(|error| {
            ApiError::Internal {
                problem: format!("an item did not read back as JSON: {error}"),
            }
        })?;
        Ok(QueryResponse::ReadItemFile(opal_api::ItemFromFile { item }))
    }

    fn save_imported(
        &mut self,
        id: &'static str,
        output: opal_import::ImportOutput,
    ) -> Result<Receipt, ApiError> {
        // Songs added one at a time, and item files, are added even when
        // the library has the same song: someone asked for that one.
        let quiet = ImportProgress::new(
            mpsc::WeakSender::clone(&self.actor),
            0,
            String::new(),
            crate::ports::Progress::default(),
        );
        self.save_imported_with(id, output, &quiet)
    }

    /// Adds what an import read to the library, saying how far it has got
    /// and stopping when asked to. In a `library.import` (one with a job),
    /// songs the library already has (the same title and words) are left
    /// out.
    #[allow(
        clippy::too_many_lines,
        reason = "each kind of thing imported is added in turn"
    )]
    fn save_imported_with(
        &mut self,
        id: &'static str,
        mut output: opal_import::ImportOutput,
        progress: &ImportProgress,
    ) -> Result<Receipt, ApiError> {
        let library = self.library_mut()?;
        for asset in &output.assets {
            let stored = match &asset.data {
                opal_import::AssetData::Path(path) => {
                    library.add_asset_named(path, &asset.file_name())
                }
                opal_import::AssetData::Bytes(bytes) => {
                    library.add_asset_bytes(bytes, &asset.file_name())
                }
            };
            if let Err(error) = stored {
                eprintln!("[opal-core] an imported file could not be stored: {error}");
            }
        }
        let mut added: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        let mut skipped: Vec<opal_api::ImportSkip> = output.skipped.iter().map(skip).collect();
        let mut events_out = Vec::new();
        let renamed = add_bibles(
            library,
            std::mem::take(&mut output.bibles),
            &mut added,
            &mut skipped,
            &mut events_out,
        );
        let mut changes = Vec::new();
        theme_imported_slides(library, &mut output.items);
        // Songs already here, by their title and words.
        let skip_known = progress.job != 0;
        let mut known = if skip_known {
            library.song_fingerprints().unwrap_or_default()
        } else {
            std::collections::HashSet::new()
        };
        let mut duplicates = 0;
        let mut stopped = false;
        let total = output.items.len();
        // Services become files of their own, once what they use is in.
        let mut services = Vec::new();
        for (done, mut imported) in std::mem::take(&mut output.items).into_iter().enumerate() {
            if !progress.adding(done, total) {
                stopped = true;
                break;
            }
            if skip_known
                && let Some(fingerprint) = opal_library::song_fingerprint(&imported.item)
                && !known.insert(fingerprint)
            {
                duplicates += 1;
                continue;
            }
            if let opal_model::Body::Service { content, .. } = &mut imported.item.body {
                for entry in &mut content.entries {
                    if let Some(passage) = &mut entry.passage
                        && let Some(actual) = renamed.get(&passage.bible)
                    {
                        passage.bible.clone_from(actual);
                    }
                }
                services.push(imported);
                continue;
            }
            let title = imported.item.title.clone();
            let kind = imported.item.kind().as_str().to_owned();
            match library.save_item(imported.item) {
                Ok(outcome) => {
                    *added.entry(kind).or_default() += 1;
                    changes.extend(outcome.changes);
                }
                Err(error) => {
                    skipped.push(refused(&imported.source, Some(title), &error.to_string()));
                }
            }
        }
        for imported in services {
            if stopped {
                break;
            }
            match self.save_imported_service(&imported.item) {
                Ok(_) => *added.entry("service".to_owned()).or_default() += 1,
                Err(error) => skipped.push(refused(
                    &imported.source,
                    Some(imported.item.title.clone()),
                    &error.to_string(),
                )),
            }
        }
        if changes.is_empty() && added.is_empty() && duplicates == 0 && !stopped {
            let mut reasons: Vec<String> = skipped
                .iter()
                .take(5)
                .map(|s| match &s.item {
                    Some(item) => format!("{item}: {}", s.reason.message),
                    None => format!("{}: {}", s.source, s.reason.message),
                })
                .collect();
            if reasons.is_empty() {
                reasons.push("nothing there could be imported".to_owned());
            }
            return Err(ApiError::InvalidArguments {
                command: id.to_owned(),
                problem: reasons.join("; "),
            });
        }
        let not_imported = output.not_imported();
        let warnings = output
            .warnings
            .iter()
            .filter(|w| {
                !matches!(
                    w.message,
                    opal_import::Message::Import(opal_import::Notice::NotImported { .. })
                )
            })
            .count();
        let mut all = events(changes);
        all.extend(events_out);
        all.push(Event::LibraryImported {
            added,
            skipped,
            not_imported,
            warnings,
            duplicates,
            stopped,
        });
        self.send(Some(id), all, None)
    }

    /// The open library's styles, `item`'s theme, and the themes of
    /// outputs with themes of their own.
    /// Reads `bible` (keeping the last few read) and makes `reference`
    /// into a slides item.
    fn passage_item(
        &mut self,
        bible: &str,
        reference: &str,
        style: &crate::scripture::VerseStyle,
        second: Option<&str>,
        carried: &[opal_model::service::CarriedBible],
    ) -> Result<opal_model::Item, ApiError> {
        let command = "live.show_passage";
        let read = self.passage_bible(bible, carried, command)?;
        let passages =
            style
                .parse(reference, &read)
                .map_err(|error| ApiError::InvalidArguments {
                    command: command.into(),
                    problem: error.to_string(),
                })?;
        let passages = crate::scripture::ended(passages, &read);
        let other = match second.filter(|id| !id.is_empty() && *id != bible) {
            Some(id) => Some((self.passage_bible(id, carried, command)?, id)),
            None => None,
        };
        // Reading the second may have let the first go from the cache, but
        // `read` still holds it.
        let other = other.as_ref().map(|(b, id)| (&**b, *id));
        crate::scripture::passage_item(&read, bible, &passages, style, other).ok_or_else(|| {
            ApiError::InvalidArguments {
                command: command.into(),
                problem: format!("{} has none of {reference}", read.info.name),
            }
        })
    }

    /// The Bible `id` for a passage: the words it keeps, so it never
    /// changes under the operator; the library's Bible only for a passage
    /// that keeps none.
    fn passage_bible(
        &mut self,
        id: &str,
        carried: &[opal_model::service::CarriedBible],
        command: &str,
    ) -> Result<Arc<opal_bible::Bible>, ApiError> {
        match carried.iter().find(|c| c.bible == id) {
            Some(words) => Ok(Arc::new(crate::scripture::carried_bible(words))),
            None => self.bible(id, command),
        }
    }

    /// The verses `passage` shows, from each of its Bibles in the library
    /// (not the words it keeps).
    fn carry_from_bibles(
        &mut self,
        passage: &opal_model::service::PassageRef,
        style: &crate::scripture::VerseStyle,
    ) -> Result<Vec<opal_model::service::CarriedBible>, ApiError> {
        let command = "service.add_passage";
        let first = self.bible(&passage.bible, command)?;
        let passages = style.parse(&passage.reference, &first).map_err(|error| {
            ApiError::InvalidArguments {
                command: command.into(),
                problem: error.to_string(),
            }
        })?;
        let passages = crate::scripture::ended(passages, &first);
        let mut carried = vec![crate::scripture::carry(&passage.bible, &first, &passages)];
        if let Some(second) = passage
            .second_bible
            .as_deref()
            .filter(|id| !id.is_empty() && *id != passage.bible)
        {
            let other = self.bible(second, command)?;
            carried.push(crate::scripture::carry(second, &other, &passages));
        }
        Ok(carried)
    }

    /// Gives each Bible passage in `service` the words of the verses it
    /// shows from each of its Bibles, for sending it as a pack. A passage
    /// whose Bible the library lacks keeps the words it carries.
    fn carry_passages(
        &mut self,
        service: &mut opal_model::Item,
        style: &crate::scripture::VerseStyle,
    ) {
        let opal_model::Body::Service { content, .. } = &mut service.body else {
            return;
        };
        for passage in content
            .entries
            .iter_mut()
            .filter_map(|e| e.passage.as_mut())
            .filter(|p| p.carried.is_empty())
        {
            let mut carried = Vec::new();
            let Ok(first) = self.passage_bible(&passage.bible, &passage.carried, "service.export")
            else {
                continue;
            };
            let Ok(passages) = style.parse(&passage.reference, &first) else {
                continue;
            };
            let passages = crate::scripture::ended(passages, &first);
            carried.push(crate::scripture::carry(&passage.bible, &first, &passages));
            if let Some(second) = passage
                .second_bible
                .clone()
                .filter(|id| !id.is_empty() && *id != passage.bible)
                && let Ok(other) = self.passage_bible(&second, &passage.carried, "service.export")
            {
                carried.push(crate::scripture::carry(&second, &other, &passages));
            }
            passage.carried = carried;
        }
    }

    /// The Bible `id`, read once and kept while it is used.
    fn bible(&mut self, id: &str, command: &str) -> Result<Arc<opal_bible::Bible>, ApiError> {
        let changed = self.library()?.bible_modified(id);
        if let Some((.., bible)) = self
            .bibles
            .iter()
            .find(|(kept, when, _)| kept == id && *when == changed)
        {
            return Ok(bible.clone());
        }
        self.bibles.retain(|(kept, ..)| kept != id);
        let bible = Arc::new(
            self.library()?
                .read_bible(id)
                .map_err(|error| api_error(error, command))?,
        );
        // A couple of translations are kept: each can be several megabytes.
        if self.bibles.len() >= 2 {
            self.bibles.remove(0);
        }
        self.bibles.push((id.to_owned(), changed, bible.clone()));
        Ok(bible)
    }

    /// The theme library item `id` is shown with on its own (not from
    /// a service), at `level`.
    /// What item `id`'s thumbnail pictures: a picture, a frame of a
    /// video, or slide `index` of a presentation (a PDF's page, or the
    /// picture kept for another kind of file).
    /// The presentations Opal draws among `ids`: each with its file's hash
    /// and what its item says about its fonts. Anything else, and
    /// anything that can't be read, is left out.
    fn drawn_files_of(
        library: &Library,
        ids: &[String],
    ) -> Vec<(String, String, crate::ports::DrawFonts)> {
        use opal_model::presentation::{PresentationShow, PresentationType};
        let root = library.root();
        ids.iter()
            .filter_map(|id| {
                let read = library.read_item(&query_id(id).ok()?).ok()?;
                let opal_model::Body::Presentation { content, .. } = &read.item.body else {
                    return None;
                };
                let drawn = content.presentation_type != PresentationType::Pdf
                    && content.shown() == PresentationShow::Drawn;
                let hash = content.asset.hash().filter(|_| drawn)?.to_owned();
                Some((id.clone(), hash, crate::ports::DrawFonts::of(root, content)))
            })
            .collect()
    }

    fn thumbnail_plan_of(
        library: &Library,
        id: &str,
        index: u32,
    ) -> Result<crate::thumbnails::ThumbnailPlan, ApiError> {
        use crate::ports::ThumbnailSource;
        use crate::thumbnails::ThumbnailPlan;
        use opal_api::ThumbnailMissing;
        use opal_model::media::MediaType;
        use opal_model::presentation::PresentationType;
        let read = library
            .read_item(&query_id(id)?)
            .map_err(|error| api_error(error, "library.thumbnail"))?;
        let root = library.root();
        let file = |asset: &opal_model::AssetRef| {
            opal_library::asset_path(root, asset).filter(|path| path.is_file())
        };
        let plan = match &read.item.body {
            opal_model::Body::Media { content, .. } => match content.media_type {
                MediaType::Audio | MediaType::Unknown(_) => {
                    ThumbnailPlan::None(ThumbnailMissing::NoPicture)
                }
                _ if index > 0 => ThumbnailPlan::None(ThumbnailMissing::NoPicture),
                MediaType::Image => file(&content.asset)
                    .map_or(ThumbnailPlan::None(ThumbnailMissing::FileMissing), |path| {
                        ThumbnailPlan::Draw(ThumbnailSource::Picture(path))
                    }),
                MediaType::Video => file(&content.asset).map_or(
                    ThumbnailPlan::None(ThumbnailMissing::FileMissing),
                    |path| {
                        ThumbnailPlan::Draw(ThumbnailSource::Video {
                            path,
                            at: crate::thumbnails::video_moment(content.start, content.duration),
                        })
                    },
                ),
            },
            opal_model::Body::Presentation { content, .. } => {
                if content.presentation_type == PresentationType::Pdf {
                    file(&content.asset)
                        .map_or(ThumbnailPlan::None(ThumbnailMissing::FileMissing), |path| {
                            ThumbnailPlan::Draw(ThumbnailSource::PdfPage { path, page: index })
                        })
                } else if content.shown() == opal_model::presentation::PresentationShow::Drawn
                    && let Some(path) = file(&content.asset)
                {
                    ThumbnailPlan::Draw(ThumbnailSource::DrawnSlide {
                        path,
                        slide: index,
                        fonts: crate::ports::DrawFonts::of(root, content),
                    })
                } else {
                    // Other kinds show the pictures kept with them.
                    match usize::try_from(index)
                        .ok()
                        .and_then(|i| content.images.get(i))
                    {
                        Some(picture) => file(picture)
                            .map_or(ThumbnailPlan::None(ThumbnailMissing::FileMissing), |path| {
                                ThumbnailPlan::Draw(ThumbnailSource::Picture(path))
                            }),
                        None => ThumbnailPlan::None(ThumbnailMissing::NoPicture),
                    }
                }
            }
            opal_model::Body::Slides { .. } => {
                let slides = read.item.body.lyrics().map_or(0, |lyrics| {
                    lyrics
                        .sections
                        .iter()
                        .map(|section| section.slides.len())
                        .sum()
                });
                if usize::try_from(index).map_or(true, |index| index >= slides) {
                    return Ok(ThumbnailPlan::None(ThumbnailMissing::NoPicture));
                }
                let (theme, _) =
                    library.theme_in(&read.item, false, opal_model::theme::ThemeRule::default());
                // A background video shows its frame; a missing one, the
                // slide without it.
                let video = match slide_backdrop(&read.item, theme.as_ref(), index) {
                    Some(Backdrop::Video(asset, start)) => file(&asset)
                        .map(|path| (path, crate::thumbnails::video_moment(start, None))),
                    _ => None,
                };
                ThumbnailPlan::Draw(ThumbnailSource::Slide(Box::new(
                    crate::ports::SlideThumbnail {
                        item: read.item.clone(),
                        theme,
                        root: root.to_path_buf(),
                        index,
                        video,
                    },
                )))
            }
            _ => ThumbnailPlan::None(ThumbnailMissing::NoPicture),
        };
        Ok(plan)
    }

    fn item_theme(
        &self,
        id: &str,
        own: OwnTheme,
        level: opal_model::theme::ThemeLevel,
    ) -> Result<opal_api::ItemTheme, ApiError> {
        let library = self.library()?;
        let mut read = library
            .read_item(&query_id(id)?)
            .map_err(|error| api_error(error, "library.theme_for"))?;
        if let OwnTheme::Chosen(own) = own {
            read.item.theme.get_or_insert_with(Default::default).theme = own;
        }
        let rule = opal_model::theme::ThemeRule {
            level,
            ..opal_model::theme::ThemeRule::default()
        };
        let (theme, choice) = library.theme_in(&read.item, false, rule);
        theme_answer(theme.as_ref(), choice.source, level, &choice.missing)
    }

    fn live_context(
        &self,
        item: &opal_model::Item,
        outputs: &[(opal_api::OutputId, ItemId)],
        inputs: &crate::items::ThemeInputs,
        level: opal_model::theme::ThemeLevel,
    ) -> LiveContext {
        let Some(library) = &self.library else {
            return LiveContext::default();
        };
        let live = |item: opal_model::Item, source| crate::items::LiveTheme {
            item,
            source,
            root: Some(library.root().to_path_buf()),
        };
        let scripture = crate::scripture::is_passage(item);
        let service = inputs.service.clone().unwrap_or_default();
        let rule = opal_model::theme::ThemeRule {
            service: service.default,
            service_bible: service.bible,
            entry: inputs.chosen.or(inputs.entry),
            level,
            ..opal_model::theme::ThemeRule::default()
        };
        let (theme, choice) = library.theme_in(item, scripture, rule);
        // A media file is shown on its own, whatever the theme rule says.
        if let Some(picture) = media_theme(item) {
            return LiveContext {
                styles: library.styles(),
                theme: Some(live(picture, opal_model::theme::ThemeSource::Item)),
                missing: Vec::new(),
                output_themes: std::collections::BTreeMap::new(),
                root: Some(library.root().to_path_buf()),
            };
        }
        let output_themes = outputs
            .iter()
            .filter_map(|(output, id)| {
                let read = library.read_item(id).ok()?;
                (read.item.kind() == opal_model::Kind::Theme).then(|| {
                    (
                        output.clone(),
                        live(read.item, opal_model::theme::ThemeSource::Output),
                    )
                })
            })
            .collect();
        LiveContext {
            styles: library.styles(),
            theme: theme.map(|item| live(item, choice.source)),
            missing: choice.missing,
            output_themes,
            root: Some(library.root().to_path_buf()),
        }
    }

    /// Makes a newly opened library the open one.
    fn install(
        &mut self,
        (mut library, report): (Library, ScanReport),
    ) -> Result<Receipt, ApiError> {
        self.bibles.clear();
        library.set_contributor(self.contributor.clone());
        let event = Event::LibraryOpened {
            id: library.id().to_string(),
            name: library.manifest().name.clone(),
            root: library.root().to_string_lossy().into_owned(),
            items: library.len(),
        };
        let id = library.id();
        // Stop watching the old folder before watching the new one.
        self.watcher = None;
        if self.watching.enabled {
            let jobs = self.jobs.clone();
            let started = Watcher::start(library.root(), self.watching.debounce, move |batch| {
                if let Some(jobs) = jobs.upgrade() {
                    let _ = jobs.send(Job::Files { library: id, batch });
                }
            });
            // Without a watcher, `library.rescan` still picks up changes.
            self.watcher = started.ok();
        }
        self.library = Some(library);
        self.report = report;
        let receipt = self.ask(|reply| Message::LibraryOpened {
            library: id,
            events: vec![event],
            reply,
        })?;
        self.revision = receipt.revision;
        Ok(receipt)
    }

    /// Hands an operation's events and undo record to the actor.
    /// Changes each of `items` with `change`, as one change to undo. If one
    /// fails, those already changed stay changed (and can be undone), and
    /// the error is returned.
    fn each_item(
        &mut self,
        command: &'static str,
        items: &[ItemId],
        mut change: impl FnMut(&mut Library, &ItemId) -> Result<Outcome, LibraryError>,
    ) -> Result<Receipt, ApiError> {
        let library = self.library_mut()?;
        let mut all: Option<Outcome> = None;
        let mut failed = None;
        for item in items {
            match change(library, item) {
                Ok(outcome) => match &mut all {
                    Some(all) => {
                        all.changes.extend(outcome.changes);
                        all.edits.files.extend(outcome.edits.files);
                        all.edits.renames.extend(outcome.edits.renames);
                    }
                    None => all = Some(outcome),
                },
                Err(error) => {
                    failed = Some(api_error(error, command));
                    break;
                }
            }
        }
        match (all, failed) {
            (Some(all), None) => self.commit(command, all),
            (Some(all), Some(error)) => {
                self.commit(command, all)?;
                Err(error)
            }
            (None, Some(error)) => Err(error),
            (None, None) => Err(ApiError::InvalidArguments {
                command: command.to_owned(),
                problem: "no items were given".into(),
            }),
        }
    }

    fn commit(&mut self, command: &'static str, outcome: Outcome) -> Result<Receipt, ApiError> {
        self.send(Some(command), events(outcome.changes), Some(outcome.edits))
    }

    /// `library.copy_items`: copies items from the open library into the
    /// library at `to`, or, with `from`, from that library into the open
    /// one. The other library is opened beside the open one for the copy.
    fn copy_items(
        &mut self,
        id: &'static str,
        items: &[String],
        version: Option<&str>,
        to: &str,
        from: Option<&str>,
        choices: &opal_library::transfer::CopyChoices,
    ) -> Result<Receipt, ApiError> {
        let Some((first, others)) = items.split_first() else {
            return Err(ApiError::InvalidArguments {
                command: id.into(),
                problem: "no items were given".into(),
            });
        };
        let ids = parse_ids(first, others, id)?;
        let open_root = self.library()?.root().to_owned();
        let into_open = from.is_some();
        let other_path = from.unwrap_or(to);
        let folder = Path::new(other_path);
        if same_folder(&open_root, folder) || (into_open && !same_folder(&open_root, Path::new(to)))
        {
            return Err(ApiError::InvalidArguments {
                command: id.into(),
                problem: "copy from the open library to another, or from another into the open one"
                    .into(),
            });
        }
        let unavailable = || ApiError::LibraryUnavailable {
            library: folder.file_name().map_or_else(
                || other_path.to_owned(),
                |name| name.to_string_lossy().into_owned(),
            ),
            path: other_path.to_owned(),
        };
        let (mut other, _) = match Library::open(folder, &self.options) {
            Ok(opened) => opened,
            Err(_) if !folder.is_dir() => return Err(unavailable()),
            Err(opal_library::LibraryError::NotALibrary { .. }) => return Err(unavailable()),
            Err(error) => return Err(api_error(error, id)),
        };
        other.set_contributor(self.contributor.clone());
        let staging = self.options.cache_root.join("copying");
        let other_name = other.manifest().name.clone();
        let open_name = self.library()?.manifest().name.clone();
        let (target_name, result) = if into_open {
            let target = self.library_mut()?;
            if target.manifest().require_contributor_name && target.contributor().is_none() {
                return Err(ApiError::NameRequired { library: open_name });
            }
            let result = opal_library::transfer::copy_items(
                &other,
                target,
                &ids,
                version,
                &other_name,
                &staging,
                choices,
            );
            (open_name, result)
        } else {
            if other.manifest().require_contributor_name && other.contributor().is_none() {
                return Err(ApiError::NameRequired {
                    library: other_name,
                });
            }
            let source = self.library()?;
            if let (Some(version), [only]) = (version, ids.as_slice()) {
                read_version(source, only, version)?;
            }
            let result = opal_library::transfer::copy_items(
                source, &mut other, &ids, version, &open_name, &staging, choices,
            );
            (other_name, result)
        };
        let result = result.map_err(|error| api_error(error, id))?;
        self.copy_result(id, target_name, into_open, result)
    }

    /// What `library.copy_items` did, as events, or why it stopped.
    fn copy_result(
        &mut self,
        id: &'static str,
        target_name: String,
        into_open: bool,
        result: opal_library::transfer::CopyResult,
    ) -> Result<Receipt, ApiError> {
        match result {
            opal_library::transfer::CopyResult::Lookalikes(found) => {
                Err(ApiError::LookalikeFound {
                    library: target_name,
                    title: found[0].title.clone(),
                    theirs: found[0].theirs_title.clone(),
                    count: u32::try_from(found.len()).unwrap_or(u32::MAX),
                })
            }
            opal_library::transfer::CopyResult::ArrangementsDiffer(found) => {
                Err(ApiError::ArrangementsDiffer {
                    library: target_name,
                    title: found[0].title.clone(),
                    arrangement: found[0].mine.name.clone(),
                    count: u32::try_from(found.len()).unwrap_or(u32::MAX),
                })
            }
            opal_library::transfer::CopyResult::Copied { items, outcomes } => {
                use opal_library::transfer::CopyOutcome;
                let count = |wanted: &[CopyOutcome]| {
                    u32::try_from(items.iter().filter(|i| wanted.contains(&i.outcome)).count())
                        .unwrap_or(u32::MAX)
                };
                let kept_both = items.iter().map(|i| i.kept_both).sum::<usize>();
                let mut changed = Vec::new();
                if into_open {
                    // The open library's lists follow what came in.
                    for outcome in outcomes {
                        changed.extend(events(outcome.changes));
                    }
                }
                changed.push(Event::ItemsCopied {
                    library: target_name,
                    added: count(&[CopyOutcome::Added]),
                    updated: count(&[CopyOutcome::AddedVersion, CopyOutcome::MadeCurrent]),
                    unchanged: count(&[CopyOutcome::AlreadyCurrent]),
                    kept_both: u32::try_from(kept_both).unwrap_or(u32::MAX),
                });
                self.send(Some(id), changed, None)
            }
        }
    }

    fn send(
        &mut self,
        command: Option<&'static str>,
        events: Vec<Event>,
        edits: Option<opal_library::Edits>,
    ) -> Result<Receipt, ApiError> {
        let receipt = self.ask(|reply| Message::Commit {
            command,
            events,
            edits,
            reply,
        })?;
        self.revision = receipt.revision;
        Ok(receipt)
    }

    fn undo(&mut self, redo: bool) -> Result<Receipt, ApiError> {
        let step = self.ask(|reply| Message::BeginUndo { redo, reply })??;
        let entry = match step {
            UndoStep::Done(receipt) => return Ok(receipt),
            UndoStep::Library(entry) => entry,
        };
        let edits = entry.change.library().cloned();
        let result = match (edits, self.library.as_mut()) {
            (Some(edits), Some(library)) => if redo {
                library.redo(&edits)
            } else {
                library.undo(&edits)
            }
            .map_err(|error| api_error(error, if redo { "edit.redo" } else { "edit.undo" })),
            (_, None) => Err(ApiError::NoLibrary),
            (None, _) => Err(ApiError::Internal {
                problem: "an undo step without library edits reached the library".into(),
            }),
        };
        match result {
            Ok(changes) => {
                let events = events(changes);
                let receipt = self.ask(|reply| Message::FinishUndo {
                    redo,
                    entry,
                    events,
                    reply,
                })?;
                self.revision = receipt.revision;
                Ok(receipt)
            }
            Err(error) => {
                if let Some(actor) = self.actor.upgrade() {
                    let _ = actor.blocking_send(Message::AbortUndo { redo, entry });
                }
                Err(error)
            }
        }
    }

    /// Sends the actor a message and waits for its answer.
    fn ask<T>(&self, message: impl FnOnce(oneshot::Sender<T>) -> Message) -> Result<T, ApiError> {
        let actor = self.actor.upgrade().ok_or(ApiError::CoreStopped)?;
        let (reply, answer) = oneshot::channel();
        actor
            .blocking_send(message(reply))
            .map_err(|_| ApiError::CoreStopped)?;
        drop(actor);
        answer.blocking_recv().map_err(|_| ApiError::CoreStopped)
    }
}

fn panicked(id: &str) -> ApiError {
    // Shown as the command's error, so its crash report is seen.
    let _ = opal_crash::handled();
    ApiError::Internal {
        problem: format!("`{id}` panicked"),
    }
}

/// The theme a media item, live feed or web page is shown with, whatever
/// the theme rule says: a theme item with the item's id and its file in
/// its assets; `None` for other items.
fn media_theme(item: &Item) -> Option<Item> {
    let (theme, assets) = match &item.body {
        opal_model::Body::Media { content, .. } => (content.theme(), vec![content.asset.clone()]),
        // A live feed shows its pictures where the background would be,
        // and a web page lies over black.
        opal_model::Body::Camera { .. } | opal_model::Body::Web { .. } => {
            (opal_model::theme::ThemeContent::playing(), Vec::new())
        }
        _ => return None,
    };
    let mut shown = Item::new(
        item.id,
        item.title.clone(),
        opal_model::Body::Theme {
            core: opal_model::Extra::new(),
            content: Box::new(theme),
        },
    );
    shown.set_assets(&assets);
    for entry in &mut shown.assets {
        if let Some(path) = item.asset_path(&entry.asset()) {
            path.clone_into(&mut entry.path);
        }
    }
    Some(shown)
}

/// Reads an item given as JSON. A missing `format` or `version` is filled
/// in, and a missing `id` gets a new one, so assistants can send a new item
/// without making a UUID.
/// A new theme titled `title`: a copy of the starter theme `starter`
/// names (by title, ignoring case, or id), or a plain theme.
/// The library's themes whose use is Bible, with their titles.
fn bible_themes(library: &Library) -> Vec<(opal_model::ItemId, String)> {
    library
        .entries()
        .into_iter()
        .filter(|entry| entry.summary.kind == opal_model::item::Kind::Theme)
        .filter_map(|entry| library.read_item(&entry.summary.id).ok())
        .filter_map(|read| match &read.item.body {
            opal_model::Body::Theme { content, .. }
                if content.use_for == opal_model::theme::ThemeUse::Bible =>
            {
                Some((read.item.id, read.item.title.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The fonts `item` carries (a presentation's added fonts, a theme's)
/// whose files say they may not be embedded, by name.
fn restricted_fonts(item: &Item) -> Vec<String> {
    let fonts = match &item.body {
        opal_model::Body::Presentation { content, .. } => &content.fonts,
        opal_model::Body::Theme { content, .. } => &content.fonts,
        _ => return Vec::new(),
    };
    fonts
        .iter()
        .filter(|family| {
            family
                .faces
                .iter()
                .any(|face| face.embeddable == Some(false))
        })
        .map(|family| family.family.clone())
        .collect()
}

/// Changes what the presentation `item` does about one of its fonts, as
/// `library.set_presentation_font` asks: `file` is the font file the
/// command named, once it is in the library.
fn set_presentation_font(
    item: &mut Item,
    change: &opal_api::SetPresentationFont,
    file: Option<opal_library::StoredAsset>,
    embeddable: Option<bool>,
) -> Result<(), &'static str> {
    let font = change.font.trim();
    if font.is_empty() {
        return Err("font is the name of a font the presentation uses");
    }
    let opal_model::Body::Presentation { content, .. } = &mut item.body else {
        return Err("the item isn't a presentation");
    };
    let same = |name: &str| name.trim().eq_ignore_ascii_case(font);
    content.font_replacements.retain(|from, _| !same(from));
    let dropped: Vec<String> = content
        .fonts
        .iter()
        .filter(|family| same(&family.family))
        .flat_map(|family| &family.faces)
        .filter_map(|face| face.asset.hash().map(str::to_owned))
        .collect();
    content.fonts.retain(|family| !same(&family.family));
    let replacement = change.replacement.as_deref().map(str::trim);
    if let Some(replacement) = replacement.filter(|other| !other.is_empty()) {
        content
            .font_replacements
            .insert(font.to_owned(), replacement.to_owned());
    }
    if let Some(stored) = &file {
        content.fonts.push(opal_model::theme::FontFamily {
            family: font.to_owned(),
            faces: vec![opal_model::theme::FontFace {
                asset: stored.asset.clone(),
                weight: None,
                italic: None,
                embeddable,
                extra: opal_model::Extra::default(),
            }],
            ..opal_model::theme::FontFamily::default()
        });
    }
    let kept: Vec<&str> = content
        .fonts
        .iter()
        .flat_map(|family| &family.faces)
        .filter_map(|face| face.asset.hash())
        .collect();
    item.assets
        .retain(|entry| !dropped.contains(&entry.blake3) || kept.contains(&entry.blake3.as_str()));
    if let Some(stored) = file {
        item.add_asset(&stored.asset);
    }
    Ok(())
}

fn new_theme(command: &str, title: &str, starter: Option<&str>) -> Result<Item, ApiError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(ApiError::InvalidArguments {
            command: command.into(),
            problem: "a theme needs a title".into(),
        });
    }
    let starter = starter.map(str::trim).filter(|s| !s.is_empty());
    let content = match starter {
        Some(name) => {
            let starters = opal_model::theme::starters();
            let found = starters
                .into_iter()
                .find(|item| item.title.eq_ignore_ascii_case(name) || item.id.to_string() == name);
            let Some(found) = found else {
                let names: Vec<String> = opal_model::theme::starters()
                    .into_iter()
                    .map(|item| item.title)
                    .collect();
                return Err(ApiError::InvalidArguments {
                    command: command.into(),
                    problem: format!(
                        "there is no starter theme `{name}`; the starters are {}",
                        names.join(", ")
                    ),
                });
            };
            match found.body {
                opal_model::Body::Theme { content, .. } => serde_json::to_value(content),
                _ => serde_json::to_value(opal_model::theme::ThemeContent::basic()),
            }
        }
        // A theme made from scratch starts with the Default palette.
        None => serde_json::to_value(opal_model::theme::ThemeContent {
            palette: Some(opal_model::theme::Palette::default_palette()),
            background: Some("background".into()),
            ..opal_model::theme::ThemeContent::basic()
        }),
    }
    .map_err(|error| ApiError::Internal {
        problem: format!("a theme did not write as JSON: {error}"),
    })?;
    parse_item(serde_json::json!({
        "kind": "theme",
        "title": title,
        "content": content,
    }))
}

fn parse_item(mut item: Value) -> Result<Item, ApiError> {
    let invalid = |path: String, problem: String| ApiError::InvalidItem {
        count: 1,
        path,
        problem,
        problem_id: String::new(),
        problem_args: std::collections::BTreeMap::new(),
    };
    let Some(object) = item.as_object_mut() else {
        return Err(invalid(String::new(), "an item is a JSON object".into()));
    };
    object
        .entry("format")
        .or_insert_with(|| Value::from(opal_model::ITEM_FORMAT));
    object
        .entry("version")
        .or_insert_with(|| Value::from(opal_model::ITEM_VERSION));
    object
        .entry("id")
        .or_insert_with(|| Value::from(ItemId::generate().to_string()));
    let bytes =
        serde_json::to_vec(&item).map_err(|error| invalid(String::new(), error.to_string()))?;
    match Item::from_slice(&bytes) {
        Ok(loaded) if loaded.is_read_only() => Err(ApiError::ItemReadOnly {
            id: loaded.item.id.to_string(),
        }),
        Ok(loaded) => Ok(loaded.item),
        Err(LoadError::Invalid { path, problem }) => Err(invalid(path, problem)),
        Err(error) => Err(invalid(String::new(), error.to_string())),
    }
}

/// `name` in `folder`, or `name-2`, `name-3`… when a file of that name is
/// there already (or was written by this export).
fn free_name(
    folder: &Path,
    name: &str,
    written: &std::collections::BTreeSet<std::path::PathBuf>,
) -> std::path::PathBuf {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let extension = path
        .extension()
        .map_or_else(String::new, |e| e.to_string_lossy().into_owned());
    let mut candidate = folder.join(name);
    let mut n = 2;
    while candidate.exists() || written.contains(&candidate) {
        candidate = folder.join(format!("{stem}-{n}.{extension}"));
        n += 1;
    }
    candidate
}

fn parse_id(text: &str, command: &str) -> Result<ItemId, ApiError> {
    ItemId::parse(text).map_err(|error| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem: error.to_string(),
    })
}

/// An item's id and the others given with it, each once, in order.
fn parse_ids(first: &str, others: &[String], command: &str) -> Result<Vec<ItemId>, ApiError> {
    let mut ids: Vec<ItemId> = Vec::with_capacity(others.len() + 1);
    for text in std::iter::once(first).chain(others.iter().map(String::as_str)) {
        let id = parse_id(text, command)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Whether a lane command adds, changes or removes items, and so needs a
/// name in a library that requires one. Opening, exporting, settings of
/// the library itself, and undo and redo don't.
const fn changes_items(command: &Command) -> bool {
    handles(command)
        && !matches!(
            command,
            Command::OpenLibrary(_)
                | Command::CreateLibrary(_)
                | Command::Reindex(_)
                | Command::Rescan(_)
                | Command::ExportPack(_)
                | Command::ExportSongList(_)
                | Command::ExportOpenLyrics(_)
                | Command::RenameLibrary(_)
                | Command::SetLibraryHistory(_)
                | Command::CopyItems(_)
                | Command::Undo(_)
                | Command::Redo(_)
        )
}

/// The copy's choices from `library.copy_items`' arguments.
fn copy_choices(
    add_anyway: bool,
    arrangements: &[opal_api::ArrangementChoice],
    command: &str,
) -> Result<opal_library::transfer::CopyChoices, ApiError> {
    use opal_library::transfer::ArrangementKeep as Keep;
    let mut choices = opal_library::transfer::CopyChoices {
        add_anyway,
        ..Default::default()
    };
    for choice in arrangements {
        let item = ItemId::parse(&choice.item).map_err(|_| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: format!("`{}` is not an item id", choice.item),
        })?;
        let keep = match choice.keep {
            opal_api::ArrangementKeep::Both => Keep::Both,
            opal_api::ArrangementKeep::Copied => Keep::Copied,
            opal_api::ArrangementKeep::Mine => Keep::Mine,
        };
        choices
            .arrangements
            .insert((item, choice.arrangement.clone()), keep);
    }
    Ok(choices)
}

/// A kept version of an item, read whole.
fn read_version(
    library: &Library,
    id: &ItemId,
    version: &str,
) -> Result<opal_model::Item, ApiError> {
    library
        .read_version(id, version)
        .map_err(|_| ApiError::VersionNotFound {
            id: id.to_string(),
            version: version.to_owned(),
        })
}

pub(crate) fn query_id(text: &str) -> Result<ItemId, ApiError> {
    // An id that is not a UUID names no item.
    ItemId::parse(text).map_err(|_| ApiError::ItemNotFound {
        id: text.to_owned(),
    })
}

/// The error for a library that could not be opened.
fn open_error(error: LibraryError, path: &str, command: &str) -> ApiError {
    match error {
        LibraryError::Manifest { error } => ApiError::LibraryUnreadable {
            path: path.to_owned(),
            problem: error.to_string(),
        },
        other => api_error(other, command),
    }
}

/// The command bus's error for a library error.
/// Why a file or folder couldn't be imported, for the operator.
fn not_imported(error: opal_import::ImportError) -> ApiError {
    use opal_import::ImportError;
    let (path, reason, problem) = match error {
        ImportError::UnknownFormat { path } => (path, "unknown_format", String::new()),
        ImportError::Database { path, problem } => (path, "database", problem),
        ImportError::Unreadable { path, problem } => (path, "unreadable", problem),
        ImportError::WrongFolder { path, format } => (
            path,
            if format == "easyworship-2009" {
                "easyworship_2009"
            } else if format == "openlp" {
                "not_openlp"
            } else {
                "not_easyworship"
            },
            String::new(),
        ),
        ImportError::Stopped => (String::new(), "stopped", String::new()),
    };
    ApiError::NotImported {
        path,
        reason: reason.to_owned(),
        problem,
    }
}

pub(crate) fn api_error(error: LibraryError, command: &str) -> ApiError {
    match error {
        LibraryError::NotALibrary { path } => ApiError::NotALibrary {
            path: path.to_string_lossy().into_owned(),
        },
        LibraryError::AlreadyALibrary { path } => ApiError::AlreadyALibrary {
            path: path.to_string_lossy().into_owned(),
        },
        LibraryError::Manifest { error } => ApiError::LibraryUnreadable {
            path: String::new(),
            problem: error.to_string(),
        },
        LibraryError::Io { path, source } => ApiError::FileError {
            path: path.to_string_lossy().into_owned(),
            problem: source.to_string(),
        },
        LibraryError::ItemNotFound(id) => ApiError::ItemNotFound { id: id.to_string() },
        LibraryError::ReadOnly(id) => ApiError::ItemReadOnly { id: id.to_string() },
        LibraryError::Invalid { issues } => {
            let first = issues.first();
            ApiError::InvalidItem {
                count: issues.len(),
                path: first.map_or_else(String::new, |i| i.path.clone()),
                problem: first.map_or_else(String::new, |i| i.problem.to_string()),
                problem_id: first.map_or_else(String::new, |i| i.problem.fluent_id().to_owned()),
                problem_args: first.map_or_default(|i| {
                    i.problem
                        .fluent_args()
                        .into_iter()
                        .map(|(name, value)| (name.to_owned(), value))
                        .collect()
                }),
            }
        }
        LibraryError::Unreadable { path, problem } => ApiError::ItemUnreadable {
            path,
            problem: problem.message,
        },
        LibraryError::ChangedOutside { path } => ApiError::ChangedOutside { path },
        LibraryError::Pack(error) => ApiError::InvalidPack {
            problem: error.to_string(),
        },
        LibraryError::BadRequest(problem) => ApiError::InvalidArguments {
            command: command.to_owned(),
            problem,
        },
        error @ (LibraryError::FolderExists(_)
        | LibraryError::FolderNotFound(_)
        | LibraryError::InvalidFolderName(_)) => ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: error.to_string(),
        },
        error @ LibraryError::OtherLibrary => ApiError::Internal {
            problem: error.to_string(),
        },
    }
}

fn shared_field(field: opal_api::SharedField) -> opal_library::SharedField {
    match field {
        opal_api::SharedField::Authors => opal_library::SharedField::Authors,
        opal_api::SharedField::Topics => opal_library::SharedField::Topics,
        opal_api::SharedField::Songbooks => opal_library::SharedField::Songbooks,
    }
}

/// Adds an import's Bibles, or uses the library's own when it has the same
/// one (by name and abbreviation). Returns the ids that differ from those
/// the import's services expected, by expected id.
fn add_bibles(
    library: &opal_library::Library,
    bibles: Vec<opal_import::ImportedBible>,
    added: &mut std::collections::BTreeMap<String, usize>,
    skipped: &mut Vec<opal_api::ImportSkip>,
    events: &mut Vec<Event>,
) -> std::collections::BTreeMap<String, String> {
    let mut renamed = std::collections::BTreeMap::new();
    // Bibles: the library's own when it has the same one, else added.
    // Services in this import name each by the id the importer
    // expected, which changes if the library gives it another.
    let have = library.bibles();
    for imported in bibles {
        let info = &imported.bible.info;
        let same = have
            .iter()
            .find(|b| b.info.name == info.name && b.info.abbreviation == info.abbreviation)
            .map(|b| b.id.clone());
        let actual = match same {
            Some(existing) => existing,
            None => match library.add_bible(imported.bible) {
                Ok(entry) => {
                    events.push(Event::BibleAdded {
                        id: entry.id.clone(),
                        name: entry.info.name,
                    });
                    entry.id
                }
                Err(error) => {
                    skipped.push(refused(&imported.source, None, &error.to_string()));
                    continue;
                }
            },
        };
        *added.entry("bible".to_owned()).or_default() += 1;
        if actual != imported.id {
            renamed.insert(imported.id, actual);
        }
    }
    renamed
}

/// What the library has that an imported service can use: its songs (with
/// their authors and CCLI numbers), slides, themes, media and
/// presentations, and its Bibles.
fn import_context(library: &opal_library::Library) -> opal_import::LibraryContext {
    use opal_model::Kind;
    let items = library
        .entries()
        .into_iter()
        .filter(|entry| entry.problem.is_none())
        .filter_map(|entry| {
            let summary = entry.summary;
            match summary.kind {
                Kind::Song => library
                    .read_item(&summary.id)
                    .ok()
                    .map(|read| opal_import::KnownItem::of(&read.item)),
                Kind::Slides | Kind::Theme | Kind::Media | Kind::Presentation => {
                    Some(opal_import::KnownItem {
                        id: summary.id,
                        kind: summary.kind,
                        title: summary.title,
                        authors: Vec::new(),
                        ccli: None,
                        assets: summary
                            .assets
                            .iter()
                            .map(|hash| opal_model::AssetRef::blake3(hash))
                            .collect(),
                    })
                }
                _ => None,
            }
        })
        .collect();
    let bibles = library
        .bibles()
        .into_iter()
        .map(|entry| opal_import::KnownBible {
            id: entry.id,
            name: entry.info.name,
            abbreviation: entry.info.abbreviation,
        })
        .collect();
    opal_import::LibraryContext { items, bibles }
}

/// Something an import left out, for the `library_imported` event.
/// Imported custom slides that name the theme they were shown with in
/// the other app (OpenLP chooses one for each) use it: the theme imported
/// with them under that name, else the library's theme of that name. Slides
/// naming no theme, or one that isn't there, keep the library's default.
fn theme_imported_slides(library: &Library, items: &mut [opal_import::ImportedItem]) {
    let key = opal_model::MetadataKey::from(opal_import::meta::THEME);
    let mut themes: std::collections::HashMap<String, ItemId> = library
        .entries()
        .into_iter()
        .filter(|entry| entry.summary.kind == opal_model::Kind::Theme && entry.problem.is_none())
        .map(|entry| (entry.summary.title, entry.summary.id))
        .collect();
    // What comes in with them wins over what the library had.
    themes.extend(
        items
            .iter()
            .filter(|imported| imported.item.kind() == opal_model::Kind::Theme)
            .map(|imported| (imported.item.title.clone(), imported.item.id)),
    );
    for imported in items {
        let item = &mut imported.item;
        if item.kind() != opal_model::Kind::Slides {
            continue;
        }
        let Some(theme) = item
            .metadata
            .get(&key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .and_then(|name| themes.get(name))
        else {
            continue;
        };
        let chosen = item.theme.get_or_insert_with(Default::default);
        if chosen.theme.is_none() {
            chosen.theme = Some(*theme);
        }
    }
}

fn skip(skipped: &opal_import::Skipped) -> opal_api::ImportSkip {
    opal_api::ImportSkip {
        source: skipped.source.clone(),
        item: skipped.item.clone(),
        reason: opal_api::Problem {
            fluent_id: skipped.reason.fluent_id().to_owned(),
            args: skipped
                .reason
                .fluent_args()
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            message: skipped.reason.to_string(),
        },
    }
}

/// The events for presentations that followed their files, saved again in
/// their apps ([`opal_library::Library::follow_saved_files`]): Opal wrote
/// those items, but for a change made outside it.
fn saved_events(changes: Vec<opal_library::Change>) -> Vec<Event> {
    let mut events = events(changes);
    for event in &mut events {
        if let Event::LibraryItemChanged { external, .. } = event {
            *external = true;
        }
    }
    events
}

/// An imported item or Bible the library would not take.
fn refused(source: &str, item: Option<String>, problem: &str) -> opal_api::ImportSkip {
    skip(&opal_import::Skipped {
        source: source.to_owned(),
        item,
        reason: opal_import::SkipReason::InvalidItem {
            problem: problem.to_owned(),
        },
    })
}

fn events(changes: Vec<Change>) -> Vec<Event> {
    changes.into_iter().map(event).collect()
}

fn event(change: Change) -> Event {
    match change {
        Change::Added { entry, external } => Event::LibraryItemAdded {
            id: entry.summary.id.to_string(),
            kind: entry.summary.kind.to_string(),
            title: entry.summary.title,
            path: entry.path,
            external,
        },
        Change::Changed { entry, external } => Event::LibraryItemChanged {
            id: entry.summary.id.to_string(),
            kind: entry.summary.kind.to_string(),
            title: entry.summary.title,
            path: entry.path,
            external,
        },
        Change::Removed { id, external } => Event::LibraryItemRemoved {
            id: id.to_string(),
            external,
        },
        Change::ConflictFound { id, files } => Event::LibraryConflictFound {
            id: id.to_string(),
            files,
        },
        Change::ConflictResolved { id } => Event::LibraryConflictResolved { id: id.to_string() },
        Change::Unreadable { path, problem } => Event::LibraryFileUnreadable {
            path,
            problem: api_problem(problem),
        },
    }
}

fn api_problem(problem: FileProblem) -> Problem {
    Problem {
        fluent_id: problem.fluent_id,
        args: problem.args.into_iter().collect(),
        message: problem.message,
    }
}

pub(crate) fn item_info(entry: &ItemEntry) -> ItemInfo {
    ItemInfo {
        id: entry.summary.id.to_string(),
        kind: entry.summary.kind.to_string(),
        title: entry.summary.title.clone(),
        path: entry.path.clone(),
        read_only: entry.summary.read_only,
        errors: entry.summary.errors,
        warnings: entry.summary.warnings,
        created: entry.summary.created.clone(),
        modified: entry.summary.modified.clone(),
        problem: entry.problem.clone().map(api_problem),
        conflict: entry.files > 1,
        favourite: entry.summary.favourite,
        folder: opal_library::folder_of(&entry.path, &entry.summary.kind),
        theme_for: entry.summary.theme_for.clone(),
    }
}

/// The library's folder tab for the command bus's.
const fn folder_root(tab: opal_api::FolderTab) -> opal_library::FolderRoot {
    match tab {
        opal_api::FolderTab::Media => opal_library::FolderRoot::Media,
        opal_api::FolderTab::Presentations => opal_library::FolderRoot::Presentations,
    }
}

/// Whether two names are the same, ignoring case.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The library's own languages, as the command bus gives them.
fn custom_languages(library: &Library) -> Vec<opal_api::LanguageInfo> {
    library
        .manifest()
        .languages
        .iter()
        .map(|language| opal_api::LanguageInfo {
            tag: language.tag.to_string(),
            name: language.name.clone(),
        })
        .collect()
}

/// The library's saved searches, as the command bus gives them. Ones for a
/// tab this version doesn't know are left out.
fn saved_filters(library: &Library) -> Vec<opal_api::SavedFilterInfo> {
    library
        .manifest()
        .saved_filters
        .iter()
        .filter_map(|filter| {
            Some(opal_api::SavedFilterInfo {
                name: filter.name.clone(),
                tab: opal_api::FolderTab::from_name(&filter.tab)?,
                query: filter.query.clone(),
                folder: filter.folder.clone(),
                tags: filter.tags.clone(),
                types: filter.types.clone(),
                favourites: filter.favourites,
            })
        })
        .collect()
}

/// The tabs whose folders a watcher's paths may have changed: folders (not
/// item files) in or under `media/` and `presentations/`, there or gone.
fn folder_tabs(root: &Path, paths: &[PathBuf]) -> Vec<opal_api::FolderTab> {
    let mut tabs = Vec::new();
    for path in paths {
        let Ok(rest) = path.strip_prefix(root) else {
            continue;
        };
        let mut parts = rest
            .components()
            .filter_map(|part| part.as_os_str().to_str());
        let tab = match parts.next() {
            Some("media") => opal_api::FolderTab::Media,
            Some("presentations") => opal_api::FolderTab::Presentations,
            _ => continue,
        };
        let names: Vec<&str> = parts.collect();
        let is_item = names.last().is_some_and(|name| {
            name.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("opal"))
        });
        let hidden = names.iter().any(|name| name.starts_with('.'));
        if names.is_empty() || is_item || hidden || path.is_file() {
            continue;
        }
        if !tabs.contains(&tab) {
            tabs.push(tab);
        }
    }
    tabs
}

fn item_issue(issue: &Issue) -> ItemIssue {
    ItemIssue {
        path: issue.path.clone(),
        severity: match issue.severity() {
            Severity::Error => IssueSeverity::Error,
            Severity::Warning => IssueSeverity::Warning,
        },
        problem: Problem {
            fluent_id: issue.problem.fluent_id().to_owned(),
            args: issue
                .problem
                .fluent_args()
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            message: issue.problem.to_string(),
        },
    }
}

fn library_info(library: &Library, report: &ScanReport) -> LibraryInfo {
    LibraryInfo {
        id: library.id().to_string(),
        name: library.manifest().name.clone(),
        root: library.root().to_string_lossy().into_owned(),
        items: library.len(),
        conflicts: library.conflicted_ids().len(),
        unreadable: library
            .unreadable()
            .into_iter()
            .map(|(path, problem)| FileIssue {
                path,
                problem: api_problem(problem),
            })
            .collect(),
        placeholders: report.placeholders,
        fields: library
            .manifest()
            .fields
            .iter()
            .filter_map(|field| serde_json::to_value(field).ok())
            .collect(),
        default_theme: library.manifest().themes.default.map(|d| d.to_string()),
        bible_theme: library.manifest().themes.bible.map(|d| d.to_string()),
        saved_filters: saved_filters(library),
        languages: custom_languages(library),
        shared: library.manifest().shared,
        versions_to_keep: library.manifest().versions_to_keep,
        require_contributor_name: library.manifest().require_contributor_name,
    }
}

/// The library's import choices for `library.import_pack`'s arguments.
fn import_choices(
    items: std::collections::BTreeMap<String, opal_api::PackItemChoice>,
    styles: std::collections::BTreeMap<String, opal_api::PackStyleChoice>,
    command: &str,
) -> Result<opal_library::ImportChoices, ApiError> {
    let mut choices = opal_library::ImportChoices::default();
    for (item, choice) in items {
        choices.items.insert(
            parse_id(&item, command)?,
            match choice {
                opal_api::PackItemChoice::Update => opal_library::ItemChoice::Update,
                opal_api::PackItemChoice::Copy => opal_library::ItemChoice::Copy,
                opal_api::PackItemChoice::Skip => opal_library::ItemChoice::Skip,
            },
        );
    }
    for (style, choice) in styles {
        choices.styles.insert(
            parse_id(&style, command)?,
            match choice {
                opal_api::PackStyleChoice::UseTheirs => opal_library::StyleChoice::UseTheirs,
                opal_api::PackStyleChoice::KeepBoth => opal_library::StyleChoice::KeepBoth,
                opal_api::PackStyleChoice::MapToMine => opal_library::StyleChoice::MapToMine,
            },
        );
    }
    Ok(choices)
}

fn pack_contents(preview: opal_library::PackPreview) -> opal_api::PackContents {
    opal_api::PackContents {
        items: preview
            .items
            .into_iter()
            .map(|item| {
                let mut info = opal_api::PackItemInfo {
                    id: item.id.to_string(),
                    kind: item.kind.to_string(),
                    title: item.title,
                    clash: opal_api::PackClash::None,
                    library_item: None,
                    identical: false,
                    default_item: None,
                    default_style: None,
                };
                match item.clash {
                    opal_library::Clash::None => {}
                    opal_library::Clash::SameId {
                        title,
                        identical,
                        default,
                    } => {
                        info.clash = opal_api::PackClash::SameId;
                        info.library_item = Some(title);
                        info.identical = identical;
                        info.default_item = Some(match default {
                            opal_library::ItemChoice::Update => opal_api::PackItemChoice::Update,
                            opal_library::ItemChoice::Copy => opal_api::PackItemChoice::Copy,
                            opal_library::ItemChoice::Skip => opal_api::PackItemChoice::Skip,
                        });
                    }
                    opal_library::Clash::StyleName {
                        style,
                        identical,
                        default,
                    } => {
                        info.clash = opal_api::PackClash::StyleName;
                        info.library_item = Some(style.to_string());
                        info.identical = identical;
                        info.default_style = Some(match default {
                            opal_library::StyleChoice::UseTheirs => {
                                opal_api::PackStyleChoice::UseTheirs
                            }
                            opal_library::StyleChoice::KeepBoth => {
                                opal_api::PackStyleChoice::KeepBoth
                            }
                            opal_library::StyleChoice::MapToMine => {
                                opal_api::PackStyleChoice::MapToMine
                            }
                        });
                    }
                }
                info
            })
            .collect(),
        assets: preview.assets,
        new_assets: preview.new_assets,
    }
}

/// The library's query for `library.search`'s arguments.
fn search_query(search: opal_api::Search) -> Result<opal_library::SearchQuery, ApiError> {
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: "library.search".into(),
        problem,
    };
    let sort = match search.sort {
        opal_api::SearchSort::Relevance => opal_library::Sort::Relevance,
        opal_api::SearchSort::Title => opal_library::Sort::Title,
        opal_api::SearchSort::Modified => opal_library::Sort::Modified,
        opal_api::SearchSort::Created => opal_library::Sort::Created,
        opal_api::SearchSort::Field => opal_library::Sort::Field(
            search
                .sort_field
                .map(opal_model::MetadataKey::new)
                .ok_or_else(|| invalid("sorting by `field` needs `sort_field`".into()))?,
        ),
        opal_api::SearchSort::Column => match search.sort_field {
            Some(field) if opal_api::columns::is_metadata_column(&field) => {
                opal_library::Sort::Field(opal_model::MetadataKey::new(field))
            }
            Some(field) if field == opal_api::columns::TITLE => opal_library::Sort::Title,
            Some(field) if field == opal_api::columns::MODIFIED => opal_library::Sort::Modified,
            Some(field) if field == opal_api::columns::CREATED => opal_library::Sort::Created,
            Some(field)
                if field == opal_api::columns::TYPE
                    || opal_library::COLUMNS.contains(&field.as_str()) =>
            {
                opal_library::Sort::Column(field)
            }
            Some(field) => return Err(invalid(format!("there is no `{field}` column"))),
            None => return Err(invalid("sorting by `column` needs `sort_field`".into())),
        },
    };
    Ok(opal_library::SearchQuery {
        text: search.query,
        kinds: search
            .kinds
            .iter()
            .map(|kind| opal_model::Kind::from(kind.as_str()))
            .collect(),
        types: search.types,
        fields: search
            .fields
            .into_iter()
            .map(|filter| (opal_model::MetadataKey::new(filter.key), filter.value))
            .collect(),
        favourites: search.favourites,
        tags: search.tags,
        folder: match search.folder {
            Some(folder) => Some(
                opal_library::folder_path(&folder)
                    .map_err(|_| invalid(format!("{folder:?} is not a folder path")))?,
            ),
            None => None,
        },
        subfolders: search.subfolders,
        sort,
        descending: search.descending,
        limit: search.limit.unwrap_or(50),
        offset: search.offset,
    })
}

/// The library's resolution for the command's arguments.
fn resolution(
    library: &Library,
    item: &ItemId,
    action: opal_api::ConflictAction,
    file: String,
    into: Option<String>,
    name: Option<String>,
) -> Resolution {
    match action {
        opal_api::ConflictAction::Keep => Resolution::KeepOne { keep: file },
        opal_api::ConflictAction::KeepSeparate => Resolution::KeepSeparate { file },
        opal_api::ConflictAction::AddAsVariation => {
            let into = into.unwrap_or_else(|| {
                let primary = library
                    .entry(item)
                    .map_or_else(String::new, |entry| entry.path);
                if primary == file {
                    // The other file, if there is just one other.
                    library
                        .conflict(item)
                        .and_then(|conflict| {
                            conflict
                                .files
                                .into_iter()
                                .map(|f| f.path)
                                .find(|p| *p != file)
                        })
                        .unwrap_or(primary)
                } else {
                    primary
                }
            });
            Resolution::AddAsVariation {
                from: file,
                into,
                name,
            }
        }
    }
}

fn conflict_info(conflict: &Conflict) -> opal_api::ConflictInfo {
    let suggested = match &conflict.suggested {
        Resolution::KeepOne { keep } => opal_api::ConflictSuggestion {
            action: opal_api::ConflictAction::Keep,
            file: keep.clone(),
            into: None,
        },
        Resolution::KeepSeparate { file } => opal_api::ConflictSuggestion {
            action: opal_api::ConflictAction::KeepSeparate,
            file: file.clone(),
            into: None,
        },
        Resolution::AddAsVariation { from, into, .. } => opal_api::ConflictSuggestion {
            action: opal_api::ConflictAction::AddAsVariation,
            file: from.clone(),
            into: Some(into.clone()),
        },
    };
    opal_api::ConflictInfo {
        id: conflict.id.to_string(),
        kind: match conflict.kind {
            ConflictKind::SyncConflict => opal_api::ConflictKind::SyncConflict,
            ConflictKind::Copy => opal_api::ConflictKind::Copy,
            ConflictKind::DuplicateId => opal_api::ConflictKind::DuplicateId,
        },
        suggested,
        files: conflict
            .files
            .iter()
            .map(|file| opal_api::ConflictFileInfo {
                path: file.path.clone(),
                primary: file.primary,
                sync_client: match file.name {
                    Some(CopyName::SyncConflict(client)) => Some(
                        match client {
                            SyncClient::Dropbox => "dropbox",
                            SyncClient::OneDrive => "one_drive",
                            SyncClient::ICloud => "i_cloud",
                            SyncClient::Syncthing => "syncthing",
                            SyncClient::Nextcloud => "nextcloud",
                        }
                        .to_owned(),
                    ),
                    _ => None,
                },
                copy_name: file.name == Some(CopyName::Copy),
                size: file.size,
                file_modified: file.file_modified.map(opal_library::fsio::rfc3339_utc),
                identical: file.identical,
                read_only: file.read_only,
                problem: file.problem.clone().map(api_problem),
                item: file
                    .item
                    .as_ref()
                    .and_then(|item| serde_json::from_slice(&item.to_canonical_bytes()).ok()),
            })
            .collect(),
    }
}

/// The default cache folder for libraries.
pub(crate) fn default_cache_root() -> PathBuf {
    opal_dirs::library_cache_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("opal-library-cache"))
}

/// What Bible files hold (`bible.inspect`), with a well-known translation's
/// proper name when the files give only a code such as `ENGLISHNLT`.
fn inspect_bible_files(paths: &[String]) -> Result<opal_api::BibleFileInfo, ApiError> {
    let files: Vec<&Path> = paths.iter().map(Path::new).collect();
    let read =
        opal_bible::import::import_files(&files).map_err(|error| ApiError::InvalidArguments {
            command: "bible.inspect".to_owned(),
            problem: error.to_string(),
        })?;
    let bible = &read.bible;
    // A code such as ENGLISHNLT is offered as the translation
    // it names.
    let known = opal_bible::known::suggest(&bible.info.name)
        .or_else(|| opal_bible::known::suggest(&bible.info.abbreviation));
    let (abbreviation, name) = known.map_or_else(
        || (bible.info.abbreviation.clone(), bible.info.name.clone()),
        |(short, full)| (short.to_owned(), full.to_owned()),
    );
    Ok(opal_api::BibleFileInfo {
        name,
        abbreviation,
        language: bible.info.language.clone(),
        attribution: bible.info.attribution.clone(),
        books: u32::try_from(bible.books.len()).unwrap_or(u32::MAX),
        unrecognised_books: opal_bible::import::unrecognised_books(bible),
        paragraphs: bible.has_paragraphs(),
        words_of_jesus: bible.has_words_of_jesus(),
        headings: bible.has_headings(),
        notes: bible.has_notes(),
    })
}

/// The picture or video behind a slide.
#[derive(Debug, PartialEq)]
enum Backdrop {
    Picture(opal_model::AssetRef),
    /// The video, and where it is set to start.
    Video(opal_model::AssetRef, Option<f64>),
}

/// What is behind slide `index` of a slides item (counting through its
/// sections in order): its theme's background (Opal's built-in theme's
/// with none) with the item's own changes for the item, the section and
/// the slide. `None` for a colour, a gradient or no such slide.
fn slide_backdrop(
    item: &opal_model::Item,
    theme: Option<&opal_model::Item>,
    index: u32,
) -> Option<Backdrop> {
    use opal_model::theme::{LayerType, ThemeContent, edit};
    let (section, slide) = item
        .body
        .lyrics()?
        .sections
        .iter()
        .flat_map(|section| (0..section.slides.len()).map(move |i| (&section.id, i)))
        .nth(usize::try_from(index).ok()?)?;
    let mut content = match theme.map(|theme| &theme.body) {
        Some(opal_model::Body::Theme { content, .. }) => (**content).clone(),
        _ => ThemeContent::basic(),
    };
    if let Some(overrides) = item.theme.as_ref().map(|theme| &theme.overrides) {
        let section_changes = overrides.sections.get(section);
        let slide_changes = section_changes.and_then(|s| s.slides.get(&slide.to_string()));
        let mut merged: Option<opal_model::theme::BackgroundChange> = None;
        for change in [
            overrides.background.as_ref(),
            section_changes.and_then(|s| s.background.as_ref()),
            slide_changes.and_then(|s| s.background.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            merged.get_or_insert_with(Default::default).merge(change);
        }
        if let Some(merged) = merged {
            edit::apply_background_change(&mut content, &merged);
        }
    }
    let layer = &content.layers[edit::background_layer(&content)?];
    let asset = layer.props.asset.clone()?;
    match layer.layer_type {
        LayerType::Image => Some(Backdrop::Picture(asset)),
        LayerType::Video => Some(Backdrop::Video(asset, layer.props.start)),
        _ => None,
    }
}

/// An Opal item file from outside the library, ready to add: a new id if
/// the library has its own already, and the files it uses where they are
/// found, from the library folder it sits in (each folder above it is
/// tried, as an item's files are kept by their place in its library).
fn opal_item_file(
    path: &Path,
    library: &opal_library::Library,
) -> Result<opal_import::ImportOutput, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let mut item = opal_model::Item::from_slice(&bytes)
        .map_err(|error| error.to_string())?
        .item;
    if library.entry(&item.id).is_some() {
        item.id = opal_model::ItemId::generate();
    }
    let mut output = opal_import::ImportOutput::default();
    for entry in &mut item.assets {
        let found = path
            .ancestors()
            .skip(1)
            .map(|folder| folder.join(&entry.path))
            .find(|candidate| !entry.path.is_empty() && candidate.is_file());
        if let Some(file) = found {
            let name = file
                .file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned());
            let extension = file
                .extension()
                .map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
            output.assets.push(opal_import::ImportAsset {
                hash: entry.blake3.clone(),
                extension,
                name,
                data: opal_import::AssetData::Path(file),
            });
        }
        // The library places it afresh.
        entry.path.clear();
    }
    output.items.push(opal_import::ImportedItem {
        item,
        source: path.display().to_string(),
    });
    Ok(output)
}

/// A verse of a passage as `bible.passage` gives it.
fn passage_verse_text(book: &str, v: &opal_bible::PassageVerse<'_>) -> opal_api::PassageVerseText {
    opal_api::PassageVerseText {
        book: book.to_owned(),
        chapter: v.chapter,
        verse: v.verse,
        text: v.text.to_owned(),
        wj: v
            .wj
            .iter()
            .map(|r| (chars(v.text, r.start), chars(v.text, r.end)))
            .collect(),
        headings: v.headings.iter().map(|h| h.text.clone()).collect(),
        notes: v
            .notes
            .iter()
            .map(|n| (chars(v.text, n.at), n.text.clone()))
            .collect(),
    }
}

/// How many characters of `text` come before byte `at`.
fn chars(text: &str, at: usize) -> usize {
    text.get(..at.min(text.len()))
        .map_or(0, |before| before.chars().count())
}

/// Tells the actor how a `library.import` is getting on, and whether it
/// has been asked to stop.
struct ImportProgress {
    actor: mpsc::WeakSender<Message>,
    job: u64,
    path: String,
    stop: crate::ports::Progress,
    /// When the last announcement went, so they come at most every
    /// [`ImportProgress::EVERY`].
    last: std::sync::Mutex<Option<std::time::Instant>>,
}

impl ImportProgress {
    /// How often progress is announced at most.
    const EVERY: std::time::Duration = std::time::Duration::from_millis(100);

    fn new(
        actor: mpsc::WeakSender<Message>,
        job: u64,
        path: String,
        stop: crate::ports::Progress,
    ) -> Arc<Self> {
        Arc::new(Self {
            actor,
            job,
            path,
            stop,
            last: std::sync::Mutex::new(None),
        })
    }

    /// Says how far it has got (unless it said so a moment ago, or this
    /// is an import nobody follows), and whether to go on.
    fn announce(&self, step: opal_api::ImportStep, done: usize, total: usize) -> bool {
        if self.stop.stopped() {
            return false;
        }
        if self.job == 0 {
            return true;
        }
        let now = std::time::Instant::now();
        {
            let mut last = self
                .last
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // The first and last always go; the rest every so often.
            if done != 0
                && done + 1 != total
                && last.is_some_and(|last| now.duration_since(last) < Self::EVERY)
            {
                return true;
            }
            *last = Some(now);
        }
        if let Some(actor) = self.actor.upgrade() {
            let event = Event::LibraryImportProgress {
                job: self.job,
                path: self.path.clone(),
                step,
                done: done as u64,
                total: total as u64,
            };
            // Progress may be dropped when the actor is busy; more comes.
            let _ = actor.try_send(Message::Announce(vec![event]));
        }
        true
    }

    /// Progress for the importer as it reads.
    fn reading(self: &Arc<Self>) -> opal_import::Progress {
        let this = Arc::clone(self);
        opal_import::Progress::new(move |done, total| {
            this.announce(opal_api::ImportStep::Reading, done, total)
        })
    }

    /// Says `done` of `total` items have been added; false to stop.
    fn adding(&self, done: usize, total: usize) -> bool {
        self.announce(opal_api::ImportStep::Adding, done, total)
    }
}

#[cfg(test)]
mod tests {
    use super::{Backdrop, slide_backdrop};

    fn slides(overrides: &serde_json::Value) -> opal_model::Item {
        let item = serde_json::json!({
            "format": "opal-item",
            "version": 1,
            "id": "01a24725-b37e-7509-88c3-55de474b5b96",
            "kind": "slides",
            "title": "Welcome",
            "content": {"sections": [
                {"id": "s1", "type": "other", "slides": [[[{"field": "date"}]], [[{"field": "time"}]]]}
            ]},
            "theme": {"overrides": overrides},
        });
        opal_model::Item::from_slice(&serde_json::to_vec(&item).unwrap())
            .unwrap()
            .item
    }

    fn asset(c: char) -> opal_model::AssetRef {
        opal_model::AssetRef::new(format!("blake3:{}", c.to_string().repeat(64)))
    }

    #[test]
    fn a_slides_own_picture_background_is_its_backdrop() {
        let item = slides(&serde_json::json!({
            "background": {"kind": "picture", "asset": asset('a').as_str()},
            "sections": {"s1": {"slides": {"0": {
                "background": {"kind": "picture", "asset": asset('b').as_str()}
            }}}}
        }));
        // The slide's own picture wins over the item's.
        assert_eq!(
            slide_backdrop(&item, None, 0),
            Some(Backdrop::Picture(asset('b')))
        );
        assert_eq!(
            slide_backdrop(&item, None, 1),
            Some(Backdrop::Picture(asset('a')))
        );
        assert_eq!(slide_backdrop(&item, None, 2), None);
        // With no picture anywhere, there is nothing to show.
        assert_eq!(
            slide_backdrop(&slides(&serde_json::json!({})), None, 0),
            None
        );
    }
}
