//! The core actor and the handles used to talk to it.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use opal_api::{
    ApiError, Command, EditorState, EventRecord, GetItem, LayoutState, LiveState, LoadItem,
    OpenEditor, OutputId, OutputInfo, OutputList, OutputState, Query, QueryResponse, QuerySpec,
    Receipt, Request, Scope, Screenshot, SetOutputMonitor, TakeScreenshot, registry,
};
use opal_docking::Layout;
use serde_json::Value;
use tokio::runtime;
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::history::Entry;
use crate::items::{DeckItem, ItemFile, LiveLogo, Logo};
use crate::library::{self, Job};
use crate::ports::{ItemPort, OutputPort, OutputReport, Ports};
use crate::state::{State, UndoStep};

/// The pictures kept with a presentation, when the library in `root` holds
/// every one of them.
fn kept_pictures(
    root: &std::path::Path,
    content: &opal_model::presentation::PresentationContent,
) -> Option<Vec<String>> {
    let kept: Option<Vec<String>> = content
        .images
        .iter()
        .map(|image| {
            let hash = image.hash()?;
            opal_library::asset_path(root, image)
                .filter(|path| path.is_file())
                .map(|_| hash.to_owned())
        })
        .collect();
    kept.filter(|pages| !pages.is_empty())
}

/// How long an app that has stepped to a slide is given to draw it before
/// the still covering it comes off.
const UNCOVER_AFTER_ARRIVING: Duration = Duration::from_millis(250);

mod imports;
mod language;
mod loop_edits;
pub(crate) use language::default_instructions as default_language_instructions;
mod libraries;

/// Where the copy of the logo is kept: `logo` beside the settings file.
fn logo_file(settings: &std::path::Path) -> std::path::PathBuf {
    settings.with_file_name("logo")
}

/// Reads and checks a logo picture, keeping a copy in `copy`.
fn read_logo(path: &str, copy: Option<&std::path::Path>) -> Result<Logo, ApiError> {
    let problem = |problem: String| ApiError::InvalidArguments {
        command: "settings.set_logo".into(),
        problem,
    };
    let bytes =
        std::fs::read(path).map_err(|error| problem(format!("could not read {path}: {error}")))?;
    let logo = Logo::from_bytes(bytes).map_err(|why| problem(why.into()))?;
    if let Some(copy) = copy {
        opal_library::fsio::write_atomic(copy, &logo.bytes).map_err(|error| {
            ApiError::Internal {
                problem: format!(
                    "could not keep a copy of the logo in {}: {error}",
                    copy.display()
                ),
            }
        })?;
    }
    Ok(logo)
}

/// Sets up and starts the core.
#[derive(Debug)]
pub struct CoreBuilder {
    ports: Ports,
    layout: Option<Layout>,
    outputs: Vec<(OutputId, Option<usize>)>,
    history_limit: usize,
    queue_capacity: usize,
    event_capacity: usize,
    screenshot_timeout: Duration,
    library: opal_library::Options,
    watching: library::Watching,
    settings_file: Option<std::path::PathBuf>,
    autosave_dir: Option<std::path::PathBuf>,
    usage_log: Option<std::path::PathBuf>,
    user_guide_dir: Option<std::path::PathBuf>,
    crash_dir: Option<std::path::PathBuf>,
    thumbnail_dir: Option<std::path::PathBuf>,
    language_model_dir: Option<std::path::PathBuf>,
    shared_looks: Option<std::path::PathBuf>,
    plugin_dir: Option<std::path::PathBuf>,
}

impl Default for CoreBuilder {
    fn default() -> Self {
        Self {
            ports: Ports::default(),
            layout: None,
            outputs: Vec::new(),
            history_limit: 100,
            queue_capacity: 256,
            event_capacity: 1024,
            screenshot_timeout: Duration::from_secs(5),
            library: opal_library::Options::new(library::default_cache_root()),
            watching: library::Watching {
                enabled: true,
                debounce: opal_library::watch::DEBOUNCE,
            },
            settings_file: None,
            autosave_dir: None,
            usage_log: None,
            user_guide_dir: opal_dirs::cache_dir().map(|dir| dir.join("user-guide")),
            crash_dir: None,
            thumbnail_dir: opal_dirs::cache_dir().map(|dir| dir.join("thumbnails")),
            language_model_dir: opal_dirs::data_dir().map(|dir| dir.join("language-model")),
            shared_looks: None,
            plugin_dir: opal_dirs::data_dir().map(|dir| dir.join("plugins")),
        }
    }
}

impl CoreBuilder {
    /// A builder with the default settings and no outputs.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Plugs in the outputs.
    #[must_use]
    pub fn output_port(mut self, port: Arc<dyn OutputPort>) -> Self {
        self.ports.output = port;
        self
    }

    /// Plugs in what reads video and sound files' sizes and lengths when
    /// they are added. The default reads nothing.
    #[must_use]
    pub fn media_probe(mut self, probe: Arc<dyn crate::ports::MediaProbe>) -> Self {
        self.ports.media = probe;
        self
    }

    /// Plugs in what measures slides' text the way the outputs draw it, so
    /// Bible passages can put as many whole verses on a slide as fit. By
    /// default it can't tell ([`crate::ports::NoTextFit`]).
    #[must_use]
    pub fn text_fit(mut self, port: Arc<dyn crate::ports::TextFit>) -> Self {
        self.ports.text = port;
        self
    }

    /// Keeps the CCLI usage log in `file`: each song with a CCLI number
    /// that goes live is noted, once a day. Without it nothing is logged
    /// and `ccli.usage_report` is empty.
    #[must_use]
    pub fn usage_log(mut self, file: impl Into<std::path::PathBuf>) -> Self {
        self.usage_log = Some(file.into());
        self
    }

    /// Plugs in who may use the MCP server (`opal-mcp`'s token store). By
    /// default there are no tokens ([`crate::ports::NoAccess`]).
    #[must_use]
    pub fn access_port(mut self, port: Arc<dyn crate::ports::AccessPort>) -> Self {
        self.ports.access = port;
        self
    }

    /// Plugs in OBS. By default Opal can't reach it
    /// ([`crate::ports::NoObs`]).
    #[must_use]
    pub fn obs_port(mut self, port: Arc<dyn crate::ports::ObsPort>) -> Self {
        self.ports.obs = port;
        self
    }

    /// Plugs in what runs plugin code. By default it never runs.
    #[must_use]
    pub fn plugin_code_port(mut self, port: Arc<dyn crate::ports::PluginCodePort>) -> Self {
        self.ports.plugin_code = port;
        self
    }

    /// Plugs in what writes presentation files. By default nothing can
    /// ([`crate::ports::NoSlides`]).
    #[must_use]
    pub fn slides_port(mut self, port: Arc<dyn crate::ports::SlidesPort>) -> Self {
        self.ports.slides = port;
        self
    }

    /// Plugs in what makes printable running orders. By default nothing
    /// can ([`crate::ports::NoPrint`]).
    #[must_use]
    pub fn print_port(mut self, port: Arc<dyn crate::ports::PrintPort>) -> Self {
        self.ports.print = port;
        self
    }

    /// Plugs in what shows files in the computer's file manager. By default
    /// nothing can ([`crate::ports::NoFiles`]).
    #[must_use]
    pub fn files_port(mut self, port: Arc<dyn crate::ports::FilesPort>) -> Self {
        self.ports.files = port;
        self
    }

    /// Plugs in the computer's spell checker. By default there is none
    /// ([`crate::ports::NoSpelling`]).
    #[must_use]
    pub fn spell_port(mut self, port: Arc<dyn crate::ports::SpellPort>) -> Self {
        self.ports.spelling = port;
        self
    }

    /// Plugs in what shows presentations in their own apps. By default
    /// nothing can ([`crate::ports::NoShows`]).
    #[must_use]
    pub fn show_port(mut self, port: Arc<dyn crate::ports::ShowPort>) -> Self {
        self.ports.shows = port;
        self
    }

    /// Plugs in what draws presentations Opal reads itself. By default
    /// nothing does ([`crate::ports::NoDrawings`]), and they show as
    /// pictures an app makes.
    #[must_use]
    pub fn draw_port(mut self, port: Arc<dyn crate::ports::DrawPort>) -> Self {
        self.ports.drawings = port;
        self
    }

    /// Plugs in where items come from. The default reads files
    /// ([`crate::ports::FileItems`]).
    #[must_use]
    pub fn item_port(mut self, port: Arc<dyn ItemPort>) -> Self {
        self.ports.items = port;
        self
    }

    /// Starts with this panel layout, for example the one saved for the
    /// current screens, instead of the default. It is fitted to the panels
    /// this version offers.
    #[must_use]
    pub fn layout(mut self, layout: Layout) -> Self {
        self.layout = Some(layout);
        self
    }

    /// The outputs and the monitor each covers (`None`: an ordinary window).
    /// The first is the main audience output. The default is one output,
    /// `main`, in a window.
    #[must_use]
    pub fn outputs(mut self, outputs: Vec<(OutputId, Option<usize>)>) -> Self {
        self.outputs = outputs;
        self
    }

    /// How many changes undo can reverse. The default is 100.
    #[must_use]
    pub fn history_limit(mut self, limit: usize) -> Self {
        self.history_limit = limit;
        self
    }

    /// How many events a subscriber can fall behind by before it misses
    /// some. The default is 1024.
    ///
    /// # Panics
    ///
    /// When starting the core, if this is zero.
    #[must_use]
    pub fn event_capacity(mut self, capacity: usize) -> Self {
        self.event_capacity = capacity;
        self
    }

    /// How long to wait for an output to return a screenshot. The default is
    /// five seconds.
    #[must_use]
    pub fn screenshot_timeout(mut self, timeout: Duration) -> Self {
        self.screenshot_timeout = timeout;
        self
    }

    /// Where this computer's settings (such as the CCLI licence number) are
    /// read from and saved. The default keeps them in memory only; the app
    /// passes `settings.json` in `opal_dirs::config_dir()`.
    #[must_use]
    pub fn settings_file(mut self, file: impl Into<std::path::PathBuf>) -> Self {
        self.settings_file = Some(file.into());
        self
    }

    /// Where the open service is kept while it has unsaved changes, so it
    /// can be recovered if Opal stops unexpectedly. A service found there at
    /// start is opened again, marked as recovered. The default keeps
    /// nothing; the app passes a folder in `opal_dirs::data_dir()`.
    #[must_use]
    pub fn autosave_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.autosave_dir = Some(dir.into());
        self
    }

    /// Where libraries keep their caches (the search index, and what
    /// start-up found), one folder per library id. The default is
    /// `opal_dirs::library_cache_dir()`. Never a library folder.
    #[must_use]
    pub fn library_cache_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.library.cache_root = dir.into();
        self
    }

    /// Where the user guide's pages are written before they are shown
    /// (`app.open_user_guide`). The default is `user-guide` in
    /// `opal_dirs::cache_dir()`. Never a library folder.
    #[must_use]
    pub fn user_guide_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.user_guide_dir = Some(dir.into());
        self
    }

    /// Where crash reports are written (`opal_crash::install`), for
    /// `app.crash_reports` and the commands that act on them. The default
    /// keeps none; the app passes a folder in `opal_dirs::data_dir()`.
    #[must_use]
    pub fn crash_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.crash_dir = Some(dir.into());
        self
    }

    /// Where the optional language model and its engine are kept once
    /// downloaded (`language_model.download`). The default is
    /// `language-model` in `opal_dirs::data_dir()`.
    #[must_use]
    pub fn language_model_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.language_model_dir = Some(dir.into());
        self
    }

    /// Where plugins are installed. The default is `plugins` in
    /// `opal_dirs::data_dir()`; never a library folder.
    #[must_use]
    pub fn plugin_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.plugin_dir = Some(dir.into());
        self
    }

    /// Where this computer keeps when it last looked at each shared
    /// library (`library.list_changes`). The default keeps them in memory
    /// only; the app passes `shared-libraries.json` in
    /// `opal_dirs::data_dir()`. Never a library folder.
    #[must_use]
    pub fn shared_looks_file(mut self, file: impl Into<std::path::PathBuf>) -> Self {
        self.shared_looks = Some(file.into());
        self
    }

    /// Where thumbnails are kept (`library.thumbnail`). The default is
    /// `thumbnails` in `opal_dirs::cache_dir()`. Never a library folder.
    #[must_use]
    pub fn thumbnail_cache_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.thumbnail_dir = Some(dir.into());
        self
    }

    /// Plugs in what draws thumbnails of pictures, videos and PDF pages.
    /// By default nothing can ([`crate::ports::NoThumbnails`]), and items
    /// have none.
    #[must_use]
    pub fn thumbnail_port(mut self, port: Arc<dyn crate::ports::ThumbnailPort>) -> Self {
        self.ports.thumbnails = port;
        self
    }

    /// Whether to watch the open library's folder for changes made outside
    /// Opal (on by default), and how long the folder must be quiet before
    /// they are looked at.
    #[must_use]
    pub fn library_watching(mut self, enabled: bool, debounce: Duration) -> Self {
        self.watching = library::Watching { enabled, debounce };
        self
    }

    /// Uses another clock for library timestamps and the trash, for tests.
    #[must_use]
    pub fn library_clock(mut self, clock: opal_library::Clock) -> Self {
        self.library.clock = clock;
        self
    }

    /// Starts the core on the current tokio runtime.
    ///
    /// # Panics
    ///
    /// If called outside a tokio runtime.
    #[must_use]
    pub fn spawn(self) -> CoreHandle {
        self.spawn_on(&runtime::Handle::current())
    }

    /// Starts the core on the given tokio runtime. The core runs until every
    /// [`CoreHandle`] has been dropped.
    #[must_use]
    pub fn spawn_on(self, runtime: &runtime::Handle) -> CoreHandle {
        let (requests, inbox) = mpsc::channel(self.queue_capacity);
        let (events, _) = broadcast::channel(self.event_capacity);
        let plugins = Arc::new(crate::plugins::Plugins::load(self.plugin_dir));
        let mut state = State::new(self.history_limit)
            .with_outputs(self.outputs)
            .with_text_fit(Arc::clone(&self.ports.text))
            .with_plugins(Arc::clone(&plugins));
        let logo_file = self.settings_file.as_deref().map(logo_file);
        if let Some(file) = self.settings_file {
            state = state.with_settings_file(file);
        }
        // The copy kept when the logo was set.
        let logo = logo_file
            .as_deref()
            .filter(|_| state.settings().logo.is_some())
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| Logo::from_bytes(bytes).ok())
            .map(|logo| Arc::new(logo.styled(&state.settings())));
        if let Some(layout) = &self.layout {
            state = state.with_layout(layout);
        }
        if let Some(dir) = &self.autosave_dir {
            if let Some((service, file)) = crate::autosave::recover(dir) {
                state = state.with_recovered_service(service, file);
            }
            state = state.with_autosave_dir(dir.clone());
        }
        let live_item = state.watch_live_item();
        let preview_item = state.watch_preview_item();
        if let Some(dir) = self.autosave_dir.clone() {
            runtime.spawn(crate::autosave::run(
                dir,
                requests_for_autosave(&requests),
                events.subscribe(),
            ));
        }
        let usage_on = Arc::new(std::sync::atomic::AtomicBool::new(
            !state.settings().usage_off,
        ));
        runtime.spawn(run(state, inbox, events.clone()));
        if let Some(file) = self.usage_log.clone() {
            runtime.spawn(crate::usage::follow(
                file,
                live_item.clone(),
                Arc::clone(&usage_on),
                crate::usage::today,
            ));
        }
        runtime.spawn(crate::shows::follow(
            Arc::clone(&self.ports.shows),
            live_item.clone(),
            requests.downgrade(),
        ));
        let shared = Arc::new(crate::shared::Shared::new(self.shared_looks));
        runtime.spawn(crate::shared::run(
            Arc::clone(&shared),
            requests.downgrade(),
            events.subscribe(),
        ));
        let library = library::spawn(
            self.library,
            self.watching,
            self.ports.media.clone(),
            requests.downgrade(),
        );
        let handle = CoreHandle {
            library,
            requests,
            events,
            live_item,
            preview_item,
            bible_catalogue: Arc::default(),
            logo: Arc::new(watch::Sender::new(logo)),
            logo_file,
            thumbnails: Arc::new(crate::thumbnails::Thumbnails::new(
                self.thumbnail_dir,
                self.ports.thumbnails.clone(),
            )),
            ports: self.ports,
            runtime: runtime.clone(),
            screenshot_timeout: self.screenshot_timeout,
            usage_log: self.usage_log,
            usage_on,
            user_guide_dir: self.user_guide_dir,
            crash_dir: self.crash_dir,
            imports: Arc::default(),
            previews: Arc::default(),
            carried_theme: Arc::default(),
            carried_background: Arc::default(),
            shared,
            plugins,
            language_model: Arc::new(opal_lm::LanguageModel::new(
                self.language_model_dir
                    .unwrap_or_else(|| std::env::temp_dir().join("opal-language-model")),
            )),
        };
        handle.stop_idle_language_model();
        handle
    }
}

/// Makes the future `make` returns on the heap, in this function's own
/// frame, and returns it to be awaited.
///
/// The handle's methods await one another a few levels deep, and each
/// `async fn` is one big function with a slot for every future it awaits.
/// Awaited directly, a future is built in its caller's frame first (in a
/// debug build, every call site its own slot), so the frames of the
/// handle's larger methods grew to hundreds of kilobytes and a deep command
/// came near a thread's stack. Built here instead, the caller keeps only a
/// pointer, and its own future stays small. A command allocates a few small
/// boxes; it is never on a per-frame path.
#[inline(never)]
fn boxed<F, Fut>(make: F) -> std::pin::Pin<Box<Fut>>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future,
{
    Box::pin(make())
}

/// fetch.bible's catalogue and when it was fetched, shared by the handle's
/// clones.
type CatalogueCache =
    Arc<std::sync::Mutex<Option<(std::time::Instant, Arc<opal_bible::fetch::Catalogue>)>>>;

/// An MCP access change to make off the core's thread, and the event that
/// announces it.
type AccessWork = Box<dyn FnOnce() -> Result<opal_api::Event, ApiError> + Send>;

pub(crate) enum Message {
    Dispatch {
        /// Boxed: some commands are large.
        command: Box<Command>,
        /// What the handle fetched through a port for the command.
        item: Option<Arc<ItemFile>>,
        reply: oneshot::Sender<Result<Receipt, ApiError>>,
    },
    /// Reads something from the state.
    Read(Box<dyn FnOnce(&State) + Send>),
    /// The library lane's events, and its undo record for an undoable
    /// command.
    Commit {
        command: Option<&'static str>,
        events: Vec<opal_api::Event>,
        edits: Option<opal_library::Edits>,
        reply: oneshot::Sender<Receipt>,
    },
    /// The library lane opened a library.
    LibraryOpened {
        library: opal_model::ItemId,
        events: Vec<opal_api::Event>,
        reply: oneshot::Sender<Receipt>,
    },
    /// The library lane starts an undo or redo.
    BeginUndo {
        redo: bool,
        reply: oneshot::Sender<Result<UndoStep, ApiError>>,
    },
    /// The library lane reversed a library change.
    FinishUndo {
        redo: bool,
        entry: Entry,
        events: Vec<opal_api::Event>,
        reply: oneshot::Sender<Receipt>,
    },
    /// The library lane could not reverse a library change.
    AbortUndo { redo: bool, entry: Entry },
    /// Live's item (or Preview's) with the themes the theme level now
    /// picks.
    Retheme {
        preview: bool,
        before: Arc<crate::items::ItemSlides>,
        after: Box<crate::items::ItemSlides>,
        reply: oneshot::Sender<Receipt>,
    },
    /// Preview's item goes live as Preview shows it.
    PreviewLive {
        reply: oneshot::Sender<Result<Receipt, ApiError>>,
    },
    /// Live's item (or Preview's) with its words as saved since.
    Reword {
        preview: bool,
        before: Arc<crate::items::ItemSlides>,
        after: Box<crate::items::ItemSlides>,
        reply: oneshot::Sender<Receipt>,
    },
    /// A song or custom slides was saved: the open service keeps its own
    /// copy (`before`, the item as it was) or follows the library's
    /// (`after`), as `follow` (the setting) and each entry's arrangement
    /// say.
    ItemEdited {
        id: opal_model::ItemId,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
        follow: bool,
        reply: oneshot::Sender<Receipt>,
    },
    /// A presentation shown in its own app reached this place.
    ShowMoved {
        place: crate::ports::ShowPlace,
        reply: Option<oneshot::Sender<Receipt>>,
    },
    /// The loop showing in Live or Preview changed: `file` is it as it is
    /// now, to show from its next round.
    LoopChanged {
        preview: bool,
        file: Box<ItemFile>,
        reply: oneshot::Sender<()>,
    },
    /// The outputs say the video showing at `slide` reached its end.
    MediaEnded { preview: bool, slide: usize },
    /// Events that change nothing in the state, such as an import's
    /// progress, broadcast at the current revision.
    Announce(Vec<opal_api::Event>),
}

/// The actor: owns the state and handles one message at a time, so changes
/// never race. Handling is synchronous and never waits on IO; anything slow
/// goes through a port outside the actor.
#[allow(clippy::too_many_lines, reason = "one arm for each message")]
async fn run(
    mut state: State,
    mut inbox: mpsc::Receiver<Message>,
    events: broadcast::Sender<EventRecord>,
) {
    loop {
        // What the core does by itself (moving the slide on, hiding an
        // alert) happens here, between messages.
        let due = state.next_due();
        let message = tokio::select! {
            message = inbox.recv() => message,
            () = sleep_until(due), if due.is_some() => {
                let receipt = state.on_due(std::time::Instant::now());
                broadcast(&events, &receipt);
                continue;
            }
        };
        let Some(message) = message else { break };
        match message {
            Message::Dispatch {
                command,
                item,
                reply,
            } => {
                let command = *command;
                let id = command.id();
                // A bug in one command must not stop the core for the rest
                // of the service. Commands check before they change, so the
                // state is still usable.
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    state.dispatch_with(command, item)
                }))
                .unwrap_or_else(|_| {
                    // Shown as this command's error, so its report is seen.
                    let _ = opal_crash::handled();
                    Err(ApiError::Internal {
                        problem: format!("`{id}` panicked"),
                    })
                });
                if let Ok(receipt) = &result {
                    broadcast(&events, receipt);
                }
                // The caller may have stopped waiting; the change stands.
                let _ = reply.send(result);
            }
            Message::Read(read) => read(&state),
            Message::Commit {
                command,
                events: changes,
                edits,
                reply,
            } => {
                let receipt = state.commit(command, changes, edits);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::LibraryOpened {
                library,
                events: changes,
                reply,
            } => {
                let receipt = state.library_opened(library, changes);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::BeginUndo { redo, reply } => {
                let step = state.begin_undo(redo);
                if let Ok(UndoStep::Done(receipt)) = &step {
                    broadcast(&events, receipt);
                }
                let _ = reply.send(step);
            }
            Message::FinishUndo {
                redo,
                entry,
                events: changes,
                reply,
            } => {
                let receipt = state.finish_undo(redo, entry, changes);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::AbortUndo { redo, entry } => state.abort_undo(redo, entry),
            Message::Retheme {
                preview,
                before,
                after,
                reply,
            } => {
                let receipt = state.retheme(preview, &before, *after);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::PreviewLive { reply } => {
                let result = state.preview_live();
                if let Ok(receipt) = &result {
                    broadcast(&events, receipt);
                }
                let _ = reply.send(result);
            }
            Message::Reword {
                preview,
                before,
                after,
                reply,
            } => {
                let receipt = state.reword(preview, &before, *after);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::ItemEdited {
                id,
                before,
                after,
                follow,
                reply,
            } => {
                let receipt = state.item_edited(id, before.as_ref(), after.as_ref(), follow);
                broadcast(&events, &receipt);
                let _ = reply.send(receipt);
            }
            Message::LoopChanged {
                preview,
                file,
                reply,
            } => {
                state.loop_changed(preview, &file);
                let _ = reply.send(());
            }
            Message::MediaEnded { preview, slide } => {
                let receipt = state.media_ended(preview, slide);
                broadcast(&events, &receipt);
            }
            Message::Announce(announced) => {
                broadcast(
                    &events,
                    &Receipt {
                        revision: state.revision(),
                        events: announced,
                    },
                );
            }
            Message::ShowMoved { place, reply } => {
                let receipt = state.show_moved(place);
                broadcast(&events, &receipt);
                if let Some(reply) = reply {
                    let _ = reply.send(receipt);
                }
            }
        }
    }
}

/// Where a live slide show goes: the screen the main audience output is
/// on, and, when its picture is `frame` and that doesn't cover the whole
/// screen (it is in an ordinary window), that part of it.
fn show_place(
    list: &OutputList,
    frame: Option<opal_api::ScreenArea>,
) -> (Option<opal_api::Monitor>, Option<opal_api::ScreenArea>) {
    let chosen = list
        .outputs
        .first()
        .and_then(|output| output.monitor)
        .and_then(|monitor| list.monitors.iter().find(|m| m.index == monitor));
    let holds = |m: &&opal_api::Monitor, x: f64, y: f64| {
        x >= f64::from(m.x)
            && y >= f64::from(m.y)
            && x < f64::from(m.x) + f64::from(m.width)
            && y < f64::from(m.y) + f64::from(m.height)
    };
    // A window goes by the screen holding its middle.
    let screen = frame
        .filter(|f| f.width >= 1.0 && f.height >= 1.0)
        .and_then(|f| {
            let (x, y) = (f.x + f.width / 2.0, f.y + f.height / 2.0);
            list.monitors.iter().find(|m| holds(m, x, y))
        })
        .or(chosen)
        .cloned();
    let area = frame.filter(|f| {
        screen.as_ref().is_some_and(|m| {
            // Within a pixel of the screen's edges is the whole screen.
            (f.x - f64::from(m.x)).abs() > 1.0
                || (f.y - f64::from(m.y)).abs() > 1.0
                || (f.width - f64::from(m.width)).abs() > 1.0
                || (f.height - f64::from(m.height)).abs() > 1.0
        })
    });
    (screen, area)
}

/// Sleeps until `due` (never, when it is `None`).
async fn sleep_until(due: Option<std::time::Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(tokio::time::Instant::from_std(due)).await,
        None => std::future::pending().await,
    }
}

fn broadcast(events: &broadcast::Sender<EventRecord>, receipt: &Receipt) {
    for event in &receipt.events {
        // Sending fails only when nobody is subscribed.
        let _ = events.send(EventRecord {
            revision: receipt.revision,
            event: event.clone(),
        });
    }
}

/// A connection to the core. Cheap to clone: give one to the interface, the
/// MCP server and anything else that needs it.
///
/// Every method works from any async executor (including Slint's event
/// loop), not only tokio. The core stops once every handle is dropped.
#[derive(Debug, Clone)]
pub struct CoreHandle {
    requests: mpsc::Sender<Message>,
    library: mpsc::UnboundedSender<Job>,
    events: broadcast::Sender<EventRecord>,
    live_item: watch::Receiver<DeckItem>,
    preview_item: watch::Receiver<DeckItem>,
    /// fetch.bible's catalogue, when last fetched.
    bible_catalogue: CatalogueCache,
    /// The church logo, for outputs blanked to it.
    logo: Arc<watch::Sender<LiveLogo>>,
    /// Where the copy of the logo is kept, beside the settings file.
    logo_file: Option<std::path::PathBuf>,
    ports: Ports,
    runtime: runtime::Handle,
    screenshot_timeout: Duration,
    /// The CCLI usage log, if one is kept.
    usage_log: Option<std::path::PathBuf>,
    /// Whether songs going live are logged (`ccli.set_tracking`).
    usage_on: Arc<std::sync::atomic::AtomicBool>,
    /// Where the user guide's pages are written before they are opened.
    user_guide_dir: Option<std::path::PathBuf>,
    /// Where crash reports are written, if they are kept.
    crash_dir: Option<std::path::PathBuf>,
    /// Presentation files being imported, one at a time.
    imports: Arc<imports::Imports>,
    /// How many times something has been chosen for Preview: one that
    /// takes long to get ready gives way to whatever was chosen after it.
    previews: Arc<std::sync::atomic::AtomicU64>,
    /// Thumbnails, kept in the cache.
    thumbnails: Arc<crate::thumbnails::Thumbnails>,
    /// The optional language model, for `library.prepare_song`.
    language_model: Arc<opal_lm::LanguageModel>,
    /// The installed plugins: the run-time registry.
    plugins: Arc<crate::plugins::Plugins>,
    /// When this computer last looked at each shared library.
    shared: Arc<crate::shared::Shared>,
    /// A theme chosen for Preview, carried to Live by `preview.go_live`: the
    /// next item loaded takes it, so it goes live already in that theme.
    carried_theme: Arc<std::sync::Mutex<Option<opal_model::ItemId>>>,
    /// A background chosen for Preview, carried to Live the same way.
    carried_background: Arc<std::sync::Mutex<Option<Box<opal_model::theme::BackgroundChange>>>>,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dispatch { command, .. } => f.debug_tuple("Dispatch").field(command).finish(),
            Self::Read(_) => f.write_str("Read"),
            Self::Commit { command, .. } => f.debug_tuple("Commit").field(command).finish(),
            Self::LibraryOpened { library, .. } => {
                f.debug_tuple("LibraryOpened").field(library).finish()
            }
            Self::BeginUndo { redo, .. } => f.debug_tuple("BeginUndo").field(redo).finish(),
            Self::FinishUndo { redo, .. } => f.debug_tuple("FinishUndo").field(redo).finish(),
            Self::AbortUndo { redo, .. } => f.debug_tuple("AbortUndo").field(redo).finish(),
            Self::Retheme { preview, .. } => f.debug_tuple("Retheme").field(preview).finish(),
            Self::Reword { preview, .. } => f.debug_tuple("Reword").field(preview).finish(),
            Self::PreviewLive { .. } => f.write_str("PreviewLive"),
            Self::ItemEdited { id, .. } => f.debug_tuple("ItemEdited").field(id).finish(),
            Self::LoopChanged { preview, .. } => {
                f.debug_tuple("LoopChanged").field(preview).finish()
            }
            Self::ShowMoved { place, .. } => f.debug_tuple("ShowMoved").field(place).finish(),
            Self::MediaEnded { preview, slide } => f
                .debug_tuple("MediaEnded")
                .field(preview)
                .field(slide)
                .finish(),
            Self::Announce(events) => f.debug_tuple("Announce").field(events).finish(),
        }
    }
}

impl CoreHandle {
    /// Carries out a command. Callers are trusted: check scopes first (or
    /// use [`CoreHandle::call`]) when acting for someone else.
    #[allow(clippy::too_many_lines, reason = "routes each kind of command")]
    pub async fn dispatch(&self, command: impl Into<Command>) -> Result<Receipt, ApiError> {
        let command = command.into();
        // A tour's sample service is never saved. Checked here too, as
        // saving writes the file before the state hears of it.
        if crate::state::refused_while_touring(&command)
            && boxed(|| self.read(State::touring)).await?
        {
            return Err(ApiError::TourShowing);
        }
        if library::handles(&command) {
            // Changes are recorded with this computer's name, and libraries
            // that require one refuse changes without it.
            let name = boxed(|| self.read(|state| state.settings().contributor_name.clone()))
                .await
                .unwrap_or_default();
            let _ = self.library.send(Job::Contributor(name));
            // Services that come in with an import are saved as files in
            // the folder chosen for them.
            if matches!(command, Command::ImportFiles(_)) {
                let chosen = boxed(|| self.read(|state| state.settings().defaults.service_folder))
                    .await
                    .unwrap_or_default();
                let _ = self
                    .library
                    .send(Job::ServiceFolder(crate::service_name::default_folder(
                        &chosen,
                    )));
            }
            // An import can be stopped (`library.cancel_import`), which
            // reaches it through its job's switch while the lane is busy.
            let import = if let Command::ImportFiles(opal_api::ImportFiles { path, .. }) = &command
            {
                let (job, stop) = self.imports.start_library_import();
                let _ = self.library.send(Job::Import(job, stop));
                Some((job, path.clone()))
            } else {
                None
            };
            let kept = boxed(|| self.service_copy(&command)).await;
            let (reply, response) = oneshot::channel();
            let sent = self
                .library
                .send(Job::Command { command, reply })
                .map_err(|_| ApiError::CoreStopped);
            let answer = match sent {
                Ok(()) => response.await.map_err(|_| ApiError::CoreStopped),
                Err(error) => Err(error),
            };
            if let Some((job, path)) = import {
                self.imports.finish(job);
                // Whoever shows its progress (and may not have started it)
                // learns here that it is over, so this one must arrive. It
                // queues behind the job's progress, so it comes last.
                let over = opal_api::Event::LibraryImportProgress {
                    job,
                    path,
                    step: opal_api::ImportStep::Finished,
                    done: 0,
                    total: 0,
                };
                let _ = self.requests.send(Message::Announce(vec![over])).await;
            }
            let receipt = answer??;
            boxed(|| self.after_edits(&receipt, kept)).await?;
            boxed(|| self.follow(&receipt)).await?;
            // A new default or Bible theme shows in Preview and Live at
            // once.
            if receipt
                .events
                .iter()
                .any(|event| matches!(event, opal_api::Event::LibraryThemesChanged { .. }))
            {
                boxed(|| self.retheme_decks()).await?;
            }
            return Ok(receipt);
        }
        if let Command::SetPreviewTheme(opal_api::SetPreviewTheme { theme }) = &command {
            return boxed(|| self.set_shown_theme(true, theme.as_deref(), command.id())).await;
        }
        if let Command::SetLiveTheme(opal_api::SetLiveTheme { theme }) = &command {
            return boxed(|| self.set_shown_theme(false, theme.as_deref(), command.id())).await;
        }
        if let Command::SetPreviewBackground(opal_api::SetPreviewBackground { item }) = &command {
            return boxed(|| self.set_shown_background(true, item, command.id())).await;
        }
        if let Command::SetLiveBackground(opal_api::SetLiveBackground { item }) = &command {
            return boxed(|| self.set_shown_background(false, item, command.id())).await;
        }
        if matches!(command, Command::GoLive(_)) {
            return boxed(|| self.go_live()).await;
        }
        if matches!(command, Command::NextItem(_) | Command::PreviousItem(_)) {
            return boxed(|| self.step_item(matches!(command, Command::NextItem(_)))).await;
        }
        if let Command::DeleteUsage(opal_api::DeleteUsage { before }) = &command {
            return boxed(|| self.delete_usage(before.trim())).await;
        }
        if let Command::SetLogo(opal_api::SetLogo { path, .. }) = &command {
            let path = path.clone();
            return boxed(|| self.set_logo(path, command)).await;
        }
        if let Command::ExportCcliUsage(opal_api::ExportCcliUsage {
            path,
            first_day,
            last_day,
            times,
        }) = &command
        {
            let mut report = boxed(|| self.ccli_usage(first_day.clone(), last_day.clone())).await?;
            crate::usage::correct(&mut report, times);
            let path = std::path::PathBuf::from(path.trim());
            let written = self
                .runtime
                .spawn_blocking(move || std::fs::write(&path, crate::usage::csv_of(&report)))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the export task failed: {error}"),
                })?;
            written.map_err(|error| ApiError::FileError {
                path: match &command {
                    Command::ExportCcliUsage(export) => export.path.clone(),
                    _ => String::new(),
                },
                problem: error.to_string(),
            })?;
            return self.send(command, None).await;
        }
        if let Command::ExportServiceSlides(opal_api::ExportServiceSlides { path }) = &command {
            boxed(|| self.export_service_slides(path)).await?;
            return self.send(command, None).await;
        }
        if let Command::ExportItemSlides(opal_api::ExportItemSlides { items, path }) = &command {
            boxed(|| self.export_item_slides(items, path)).await?;
            return self.send(command, None).await;
        }
        if let Command::ExportServiceOrder(opal_api::ExportServiceOrder { path, options }) =
            &command
        {
            boxed(|| self.export_order(path, *options)).await?;
            return self.send(command, None).await;
        }
        if let Command::PrintServiceOrder(opal_api::PrintServiceOrder { options }) = &command {
            boxed(|| self.print_order(*options)).await?;
            return self.send(command, None).await;
        }
        if let Some(receipt) = boxed(|| self.access_command(&command)).await {
            return receipt;
        }
        match &command {
            Command::DownloadLanguageModel(_) => {
                boxed(|| self.download_language_model()).await?;
                return self.send(command, None).await;
            }
            Command::CancelLanguageModel(_) => {
                self.cancel_language_model();
                return self.send(command, None).await;
            }
            Command::InstallPlugin(opal_api::InstallPlugin { path }) => {
                let path = std::path::PathBuf::from(path.trim());
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || plugins.install(&path)).await?;
                return self.send(command, None).await;
            }
            Command::NewPlugin(opal_api::NewPlugin {
                folder,
                plugin,
                name,
                code,
            }) => {
                let (folder, plugin, name, code) = (
                    std::path::PathBuf::from(folder.trim()),
                    plugin.clone(),
                    name.clone(),
                    *code,
                );
                self.blocking(move || {
                    crate::plugins::Plugins::new_plugin(&folder, &plugin, &name, code)
                })
                .await?;
                return self.send(command, None).await;
            }
            Command::PackPlugin(opal_api::PackPlugin { folder, file }) => {
                let folder = std::path::PathBuf::from(folder.trim());
                let file = std::path::PathBuf::from(file.trim());
                self.blocking(move || crate::plugins::Plugins::pack(&folder, &file))
                    .await?;
                return self.send(command, None).await;
            }
            Command::LoadPluginFolder(opal_api::LoadPluginFolder { folder }) => {
                let folder = std::path::PathBuf::from(folder.trim());
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || plugins.load_folder(&folder)).await?;
                return self.send(command, None).await;
            }
            Command::RemovePlugin(opal_api::RemovePlugin { id }) => {
                let plugins = Arc::clone(&self.plugins);
                let id = id.clone();
                self.blocking(move || plugins.remove(&id)).await?;
                return self.send(command, None).await;
            }
            Command::RunPlugin(opal_api::RunPlugin { command: id, args }) => {
                boxed(|| self.run_plugin(id, args)).await?;
                return self.send(command, None).await;
            }
            Command::RemoveLanguageModel(_) => {
                boxed(|| self.remove_language_model()).await?;
                return self.send(command, None).await;
            }
            _ => {}
        }
        if let Command::DownloadBible(opal_api::DownloadBible { translation }) = &command {
            return boxed(|| self.download_bible(translation.clone())).await;
        }
        if let Command::AddPresentation(opal_api::AddPresentation { paths }) = &command {
            return boxed(|| self.add_presentations(paths)).await;
        }
        if let Command::MarkSharedSeen(opal_api::MarkSharedSeen { library }) = &command {
            boxed(|| self.mark_shared_seen(library)).await?;
            return self.send(command, None).await;
        }
        if let Command::MoveLibrary(opal_api::MoveLibrary { path, into }) = &command {
            boxed(|| self.move_library(path, into)).await?;
            return self.send(command, None).await;
        }
        if let Command::CancelImport(opal_api::CancelImport { job }) = &command {
            self.imports.cancel(*job);
            return self.send(command, None).await;
        }
        if let Command::ConvertToPdf(opal_api::ConvertToPdf { id }) = &command {
            return boxed(|| self.convert_to_pdf(id)).await;
        }
        if let Command::SwitchObsScene(opal_api::SwitchObsScene { scene }) = &command {
            let connection = boxed(|| self.read(State::obs_connection))
                .await?
                .ok_or_else(|| ApiError::ObsUnavailable {
                    problem: "Opal isn't set up to use OBS (settings.set_obs)".into(),
                })?;
            let port = Arc::clone(&self.ports.obs);
            let scene = scene.trim().to_owned();
            self.runtime
                .spawn(async move { port.switch_scene(connection, scene).await })
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the OBS task failed: {error}"),
                })??;
            return self.send(command, None).await;
        }
        if let Some(receipt) = boxed(|| self.past_the_end(&command)).await? {
            return Ok(receipt);
        }
        let step = crate::shows::step_for(&command, &self.live_item.borrow())?;
        if let Some(step) = step {
            return boxed(|| self.move_show(step)).await;
        }
        let turn = fills_preview(&command).then(|| {
            self.previews
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1
        });
        let item = boxed(|| self.preflight(&command)).await?;
        if turn.is_some_and(|turn| self.previews.load(std::sync::atomic::Ordering::SeqCst) != turn)
        {
            // Something chosen since is on its way to Preview, or there
            // already: this one, slower to get ready, is too late.
            let (_, revision) = boxed(|| self.read(State::live_entry)).await?;
            return Ok(Receipt {
                revision,
                events: Vec::new(),
            });
        }
        let restyle = restyles_logo(&command);
        let receipt = boxed(|| self.send_and_follow(command, item)).await?;
        if restyle && receipt.changed() {
            let settings = boxed(|| self.read(State::settings)).await?;
            self.logo.send_modify(|logo| {
                if let Some(current) = logo {
                    *logo = Some(Arc::new(Logo::clone(current).styled(&settings)));
                }
            });
        }
        boxed(|| self.follow(&receipt)).await?;
        Ok(receipt)
    }

    /// What the handle does after a change: the usage log turned on or
    /// off, and Preview and Live shown again for a new theme level.
    async fn follow(&self, receipt: &Receipt) -> Result<(), ApiError> {
        // A loop showing that changed takes the change from its next round.
        if receipt.events.iter().any(|event| {
            matches!(event, opal_api::Event::ServiceChanged { .. })
                || matches!(event, opal_api::Event::LibraryItemChanged { kind, .. } if kind == "loop")
        }) {
            boxed(|| self.follow_loops()).await?;
        }
        if receipt
            .events
            .iter()
            .any(|event| matches!(event, opal_api::Event::ServiceChanged { .. }))
        {
            boxed(|| self.follow_entry_backgrounds()).await?;
        }
        for event in &receipt.events {
            match event {
                opal_api::Event::UsageTrackingChanged { on } => {
                    self.usage_on
                        .store(*on, std::sync::atomic::Ordering::Relaxed);
                }
                opal_api::Event::ThemeLevelChanged { .. } => boxed(|| self.retheme_decks()).await?,
                opal_api::Event::LanguageModelChanged { .. } => {
                    boxed(|| self.announce_language_status()).await?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn send(
        &self,
        command: Command,
        item: Option<Arc<ItemFile>>,
    ) -> Result<Receipt, ApiError> {
        let (reply, response) = oneshot::channel();
        self.requests
            .send(Message::Dispatch {
                command: Box::new(command),
                item,
                reply,
            })
            .await
            .map_err(|_| ApiError::CoreStopped)?;
        response.await.map_err(|_| ApiError::CoreStopped)?
    }

    /// Carries out a command from synchronous code, waiting for the result.
    ///
    /// # Panics
    ///
    /// If called from inside an async context; use
    /// [`CoreHandle::dispatch`] there.
    pub fn blocking_dispatch(&self, command: impl Into<Command>) -> Result<Receipt, ApiError> {
        self.runtime.block_on(self.dispatch(command))
    }

    /// Answers a query.
    #[allow(clippy::too_many_lines, reason = "one arm for each query")]
    pub async fn query(&self, query: impl Into<Query>) -> Result<QueryResponse, ApiError> {
        match query.into() {
            Query::GetLiveState(_) => boxed(|| self.live_state())
                .await
                .map(QueryResponse::GetLiveState),
            Query::GetBibleCatalogue(_) => boxed(|| self.bible_catalogue())
                .await
                .map(QueryResponse::GetBibleCatalogue),
            Query::CheckForUpdates(_) => boxed(|| self.check_for_updates())
                .await
                .map(QueryResponse::CheckForUpdates),
            Query::ListCrashReports(_) => Ok(QueryResponse::ListCrashReports(self.crash_reports())),
            Query::GetPreviewState(_) => boxed(|| self.preview_state())
                .await
                .map(QueryResponse::GetPreviewState),
            Query::GetLayout(_) => boxed(|| self.layout_state())
                .await
                .map(QueryResponse::GetLayout),
            Query::GetEditorState(_) => boxed(|| self.editor_state())
                .await
                .map(QueryResponse::GetEditorState),
            Query::ListOutputs(_) => boxed(|| self.output_list())
                .await
                .map(QueryResponse::ListOutputs),
            Query::ListPresentationApps(_) => boxed(|| self.presentation_apps())
                .await
                .map(QueryResponse::ListPresentationApps),
            Query::ListSpellingLanguages(_) => {
                let port = Arc::clone(&self.ports.spelling);
                self.runtime
                    .spawn_blocking(move || port.languages())
                    .await
                    .map(QueryResponse::ListSpellingLanguages)
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the spell checker task failed: {error}"),
                    })
            }
            Query::ListCommands(_) => Ok(QueryResponse::ListCommands(registry().command_list())),
            Query::PrepareSong(opal_api::PrepareSong { text, path }) => {
                boxed(|| self.prepare_song(text, path))
                    .await
                    .map(QueryResponse::PrepareSong)
            }
            Query::GetLanguageModelStatus(opal_api::GetLanguageModelStatus { model }) => {
                boxed(|| self.language_status(model))
                    .await
                    .map(QueryResponse::GetLanguageModelStatus)
            }
            Query::ListSharedChanges(opal_api::ListSharedChanges { library }) => {
                boxed(|| self.shared_changes(library))
                    .await
                    .map(QueryResponse::ListSharedChanges)
            }
            Query::ListPlugins(_) => {
                let settings = boxed(|| self.read(State::settings)).await?;
                Ok(QueryResponse::ListPlugins(self.plugins.list(&settings)))
            }
            Query::ValidatePlugin(opal_api::ValidatePlugin { folder }) => {
                let folder = std::path::PathBuf::from(folder.trim());
                self.blocking(move || Ok(crate::plugins::Plugins::validate(&folder)))
                    .await
                    .map(QueryResponse::ValidatePlugin)
            }
            Query::GetPluginLog(opal_api::GetPluginLog { id }) => {
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || plugins.log(&id))
                    .await
                    .map(QueryResponse::GetPluginLog)
            }
            Query::CheckPluginUpdates(_) => {
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || Ok(plugins.check_updates()))
                    .await
                    .map(QueryResponse::CheckPluginUpdates)
            }
            Query::DownloadPluginUpdate(opal_api::DownloadPluginUpdate { id }) => {
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || plugins.download_update(&id))
                    .await
                    .map(QueryResponse::DownloadPluginUpdate)
            }
            Query::InspectPlugin(opal_api::InspectPlugin { path }) => {
                let path = std::path::PathBuf::from(path.trim());
                let plugins = Arc::clone(&self.plugins);
                self.blocking(move || plugins.inspect(&path))
                    .await
                    .map(QueryResponse::InspectPlugin)
            }
            Query::ListLibraries(_) => boxed(|| self.libraries())
                .await
                .map(QueryResponse::ListLibraries),
            Query::GetLibraryStats(opal_api::GetLibraryStats { path }) => {
                boxed(|| self.library_stats(&path))
                    .await
                    .map(QueryResponse::GetLibraryStats)
            }
            Query::GetBibleUsage(opal_api::GetBibleUsage { bible }) => {
                let (default, open, recent) = boxed(|| {
                    self.read(|state| {
                        let settings = state.settings();
                        let open = state
                            .open_service()
                            .map(|service| (service, state.service_file().map(|(path, _)| path)));
                        (settings.bible_choice.bible, open, settings.recent_services)
                    })
                })
                .await?;
                let default = default.as_deref() == Some(bible.as_str());
                let services = self
                    .runtime
                    .spawn_blocking(move || crate::bible_usage::services(&bible, open, &recent))
                    .await
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the Bible usage task failed: {error}"),
                    })?;
                Ok(QueryResponse::GetBibleUsage(opal_api::BibleUsage {
                    default,
                    services,
                }))
            }
            Query::GetSettings(_) => boxed(|| self.read(State::settings))
                .await
                .map(QueryResponse::GetSettings),
            Query::CheckSettingsImport(opal_api::CheckSettingsImport { path }) => {
                let path = std::path::PathBuf::from(path.trim());
                let imported = self
                    .runtime
                    .spawn_blocking(move || crate::settings_file::read(&path))
                    .await
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the settings task failed: {error}"),
                    })??;
                let current = boxed(|| self.read(State::settings)).await?;
                let next = crate::settings_file::merged(&current, imported);
                Ok(QueryResponse::CheckSettingsImport(
                    opal_api::SettingsImport {
                        changed: crate::settings_file::changes(&current, &next),
                    },
                ))
            }
            Query::ListAlerts(_) => boxed(|| self.read(State::saved_alerts))
                .await
                .map(QueryResponse::ListAlerts),
            Query::GetServiceState(_) => boxed(|| self.service_state())
                .await
                .map(QueryResponse::GetServiceState),
            Query::GetEntryTheme(opal_api::GetEntryTheme { entry }) => {
                boxed(|| self.entry_theme(&entry))
                    .await
                    .map(QueryResponse::GetEntryTheme)
            }
            Query::GetItemTheme(opal_api::GetItemTheme { id, unsaved, theme }) => {
                let level = boxed(|| self.theme_level()).await?;
                let own = if unsaved {
                    library::OwnTheme::Chosen(theme.as_deref().map(library::query_id).transpose()?)
                } else {
                    library::OwnTheme::Saved
                };
                let (reply, answer) = oneshot::channel();
                self.library
                    .send(Job::ItemTheme {
                        id,
                        own,
                        level,
                        reply,
                    })
                    .map_err(|_| ApiError::CoreStopped)?;
                answer
                    .await
                    .map_err(|_| ApiError::CoreStopped)?
                    .map(QueryResponse::GetItemTheme)
            }
            Query::GetPassageStatus(opal_api::GetPassageStatus { entry }) => {
                boxed(|| self.passage_status(&entry))
                    .await
                    .map(QueryResponse::GetPassageStatus)
            }
            Query::GetEntrySlides(opal_api::GetEntrySlides { entry }) => {
                boxed(|| self.entry_slides(&entry))
                    .await
                    .map(QueryResponse::GetEntrySlides)
            }
            Query::GetLoopItems(opal_api::GetLoopItems { id }) => {
                boxed(|| self.library_loop_items(&id))
                    .await
                    .map(QueryResponse::GetLoopItems)
            }
            Query::GetEntryItem(opal_api::GetEntryItem { entry }) => {
                boxed(|| self.entry_item(&entry))
                    .await
                    .map(QueryResponse::GetEntryItem)
            }
            Query::CcliUsageReport(opal_api::CcliUsageReport {
                first_day,
                last_day,
            }) => boxed(|| self.ccli_usage(first_day, last_day))
                .await
                .map(QueryResponse::CcliUsageReport),
            Query::GetMcpAccess(_) => {
                let port = Arc::clone(&self.ports.access);
                self.runtime
                    .spawn_blocking(move || port.access())
                    .await
                    .map(QueryResponse::GetMcpAccess)
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the MCP access task failed: {error}"),
                    })
            }
            Query::GetNdiStatus(_) => {
                let port = Arc::clone(&self.ports.output);
                self.blocking(move || Ok(port.ndi_status()))
                    .await
                    .map(QueryResponse::GetNdiStatus)
            }
            Query::GetObsState(_) => {
                let connection = boxed(|| self.read(State::obs_connection)).await?;
                let port = Arc::clone(&self.ports.obs);
                self.runtime
                    .spawn(async move { port.state(connection).await })
                    .await
                    .map(QueryResponse::GetObsState)
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the OBS task failed: {error}"),
                    })
            }
            // Bible references are written and read as the defaults say.
            query @ (Query::GetBibleBooks(_) | Query::GetPassage(_) | Query::SearchBible(_)) => {
                boxed(|| self.bible_query(query)).await
            }
            Query::GetThumbnail(opal_api::GetThumbnail { id, index, library }) => {
                let (reply, answer) = oneshot::channel();
                self.library
                    .send(Job::ThumbnailPlan {
                        id,
                        index: index.unwrap_or(0),
                        library,
                        reply,
                    })
                    .map_err(|_| ApiError::CoreStopped)?;
                let plan = answer.await.map_err(|_| ApiError::CoreStopped)??;
                Ok(QueryResponse::GetThumbnail(
                    self.thumbnails.get(plan, &self.runtime).await,
                ))
            }
            Query::GetPresentationFonts(opal_api::GetPresentationFonts { id }) => {
                boxed(|| self.presentation_fonts(id))
                    .await
                    .map(QueryResponse::GetPresentationFonts)
            }
            Query::GetMissingFonts(opal_api::GetMissingFonts { items: ids }) => {
                boxed(|| self.missing_fonts(ids))
                    .await
                    .map(QueryResponse::GetMissingFonts)
            }
            Query::PreviewServiceOrder(opal_api::PreviewServiceOrder { options, longest }) => {
                boxed(|| self.preview_order(options, longest))
                    .await
                    .map(QueryResponse::PreviewServiceOrder)
            }
            Query::TakeScreenshot(TakeScreenshot { output }) => boxed(|| self.screenshot(output))
                .await
                .map(QueryResponse::TakeScreenshot),
            query @ (Query::GetLibraryState(_)
            | Query::GetItem(_)
            | Query::GetFileDetails(_)
            | Query::ListVersions(_)
            | Query::GetVersion(_)
            | Query::CompareVersions(_)
            | Query::CompareLibraries(_)
            | Query::DifferingArrangements(_)
            | Query::GetItemPreview(_)
            | Query::ListConflicts(_)
            | Query::ListRestrictedFonts(_)
            | Query::Search(_)
            | Query::MatchSongs(_)
            | Query::FindDuplicates(_)
            | Query::ListSharedValues(_)
            | Query::ListFolders(_)
            | Query::ListTags(_)
            | Query::ListBibles(_)
            | Query::InspectBibleFiles(_)
            | Query::InspectPack(_)
            | Query::GetThemeUsage(_)
            | Query::ReadItemFile(_)) => {
                let (reply, response) = oneshot::channel();
                self.library
                    .send(Job::Query { query, reply })
                    .map_err(|_| ApiError::CoreStopped)?;
                response.await.map_err(|_| ApiError::CoreStopped)?
            }
        }
    }

    /// Answers a query with its typed output, for example
    /// `handle.ask(GetLiveState {})` returns a [`LiveState`].
    pub async fn ask<Q: QuerySpec>(&self, query: Q) -> Result<Q::Output, ApiError> {
        let response = boxed(|| self.query(query)).await?;
        Q::output_from(response).map_err(|other| ApiError::Internal {
            problem: format!("`{}` was answered with {other:?}", Q::META.id),
        })
    }

    /// Runs `work` on a blocking thread of the core's runtime.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        self.runtime
            .spawn_blocking(work)
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("a background task failed: {error}"),
            })?
    }

    /// `plugin.run`: runs a plugin command's steps in order, each parsed
    /// with the plugin's scope, stopping at the first error.
    async fn run_plugin(&self, id: &str, args: &Value) -> Result<(), ApiError> {
        let found = self
            .plugins
            .command(id)
            .ok_or_else(|| ApiError::PluginNotFound { id: id.into() })?;
        let settings = boxed(|| self.read(State::settings)).await?;
        let choice = settings.plugins.get(&found.plugin);
        if choice.is_some_and(|choice| choice.off) {
            return Err(ApiError::PluginUnavailable {
                name: found.name,
                command: id.into(),
                reason: "off".into(),
                problem: "the plugin is turned off".into(),
            });
        }
        let Some(steps) = found.steps else {
            let port = Arc::clone(&self.ports.plugin_code);
            let ran = port
                .run(found.plugin.clone(), id.to_owned(), args.clone())
                .await;
            return ran.map_err(|error| match error {
                crate::ports::PluginCodeError::Failed(message) => ApiError::PluginCommandFailed {
                    name: found.name,
                    message,
                },
                crate::ports::PluginCodeError::Stopped(problem) => ApiError::PluginStopped {
                    name: found.name,
                    problem,
                },
                crate::ports::PluginCodeError::Unavailable(problem) => {
                    ApiError::PluginUnavailable {
                        name: found.name,
                        command: id.into(),
                        reason: "code".into(),
                        problem,
                    }
                }
            });
        };
        let values = crate::plugins::settings_values(found.settings.as_ref(), choice);
        for step in steps {
            let step_args = crate::plugins::fill(&step.args, args, &values);
            match registry().parse(&step.command, step_args, found.scope)? {
                Request::Command(Command::RunPlugin(_)) => {
                    return Err(ApiError::PermissionDenied {
                        command: step.command,
                        required: Scope::Edit,
                    });
                }
                Request::Command(command) => {
                    boxed(|| self.dispatch(command)).await?;
                }
                Request::Query(query) => {
                    boxed(|| self.query(query)).await?;
                }
            }
        }
        Ok(())
    }

    /// Runs a command or query by id with JSON arguments, after checking the
    /// caller's scope, and returns the JSON result. This is the path for MCP
    /// and the CLI; wrap the result in an [`opal_api::Envelope`] to send it.
    pub async fn call(&self, id: &str, args: Value, granted: Scope) -> Result<Value, ApiError> {
        let request = registry().parse(id, args, granted)?;
        // A plugin command needs its plugin's scope, not just `plugin.run`'s.
        if let Request::Command(Command::RunPlugin(run)) = &request
            && let Some(found) = self.plugins.command(&run.command)
            && !granted.grants(found.scope)
        {
            return Err(ApiError::PermissionDenied {
                command: run.command.clone(),
                required: found.scope,
            });
        }
        let value = match request {
            Request::Command(command) => {
                serde_json::to_value(boxed(|| self.dispatch(command)).await?)
            }
            Request::Query(query) => serde_json::to_value(boxed(|| self.query(query)).await?),
        };
        value.map_err(|error| ApiError::Internal {
            problem: format!("the result of `{id}` did not serialise: {error}"),
        })
    }

    /// Subscribes to events. Events arrive in order, each stamped with the
    /// revision it produced.
    ///
    /// A subscriber that falls more than the event capacity behind gets
    /// [`broadcast::error::RecvError::Lagged`]; it should then query
    /// `live.state` and ignore events at or below that snapshot's revision.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<EventRecord> {
        self.events.subscribe()
    }

    /// `settings.set_logo`: reads and checks the picture and keeps a copy
    /// beside the settings, then records where it came from. The outputs
    /// get the new logo before the event announcing it.
    async fn set_logo(&self, path: Option<String>, command: Command) -> Result<Receipt, ApiError> {
        let path = path.filter(|path| !path.trim().is_empty());
        let file = self.logo_file.clone();
        let logo = if let Some(path) = path {
            let logo = self
                .runtime
                .spawn_blocking(move || read_logo(path.trim(), file.as_deref()))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the logo task failed: {error}"),
                })??;
            let settings = boxed(|| self.read(State::settings)).await?;
            Some(Arc::new(logo.styled(&settings)))
        } else {
            if let Some(file) = file {
                let _ = std::fs::remove_file(file);
            }
            None
        };
        let before = self.logo.send_replace(logo);
        let result = self.send(command, None).await;
        if result.is_err() {
            self.logo.send_replace(before);
        }
        result
    }

    /// The address and secret for an MCP token just made, for Opal's own
    /// interface to show once (as text and a QR code). Deliberately not a
    /// query: secrets never go through the API, where a read-only client
    /// could pick one up.
    pub async fn mcp_pairing(&self, token: &str) -> Result<opal_api::McpPairing, ApiError> {
        let port = Arc::clone(&self.ports.access);
        let token = token.trim().to_owned();
        self.runtime
            .spawn_blocking(move || port.pairing(&token))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the MCP access task failed: {error}"),
            })?
    }

    /// Where OBS is and its password, when Opal uses OBS. For
    /// `opal-integrations`, which keeps OBS in step with the live output;
    /// the password is never part of the API.
    pub async fn obs_connection(&self) -> Option<crate::ports::ObsConnection> {
        boxed(|| self.read(State::obs_connection))
            .await
            .ok()
            .flatten()
    }

    /// Follows the church logo, for outputs blanked to it. It changes
    /// before [`opal_api::Event::LogoChanged`] is sent.
    #[must_use]
    pub fn live_logo(&self) -> watch::Receiver<LiveLogo> {
        self.logo.subscribe()
    }

    /// Follows the loaded item's formatted slides, for outputs. Holds
    /// `None` while text slides (or nothing) are loaded. It changes before
    /// the events announcing a new deck are sent, so a subscriber handling
    /// [`opal_api::Event::LiveSlideChanged`] finds the slide here; check it
    /// with [`crate::items::ItemSlides::slide`].
    #[must_use]
    pub fn live_item(&self) -> watch::Receiver<DeckItem> {
        self.live_item.clone()
    }

    /// Follows the preview's formatted slides, for the interface's preview
    /// picture. Holds `None` while Preview is empty.
    #[must_use]
    pub fn preview_item(&self) -> watch::Receiver<DeckItem> {
        self.preview_item.clone()
    }

    /// A snapshot of what is in Preview, with how far its video or sound
    /// has got.
    pub async fn preview_state(&self) -> Result<opal_api::PreviewState, ApiError> {
        let mut state = boxed(|| self.read(State::preview_state)).await?;
        if state.item.as_ref().is_some_and(|item| item.plays) {
            state.media = self.ports.output.preview_media();
        }
        Ok(state)
    }

    /// fetch.bible's catalogue, fetched off the core's thread (and kept for
    /// an hour).
    async fn catalogue(&self) -> Result<Arc<opal_bible::fetch::Catalogue>, ApiError> {
        const FRESH: std::time::Duration = std::time::Duration::from_hours(1);
        if let Some((at, catalogue)) = self
            .bible_catalogue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            && at.elapsed() < FRESH
        {
            return Ok(Arc::clone(catalogue));
        }
        let fetched = self
            .runtime
            .spawn_blocking(|| opal_bible::fetch::Fetcher::new().catalogue())
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the catalogue task failed: {error}"),
            })?
            .map_err(|error| ApiError::DownloadFailed {
                problem: error.to_string(),
            })?;
        let fetched = Arc::new(fetched);
        *self
            .bible_catalogue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((std::time::Instant::now(), Arc::clone(&fetched)));
        Ok(fetched)
    }

    /// The Bibles `bible.download` can fetch.
    pub async fn bible_catalogue(&self) -> Result<opal_api::BibleCatalogue, ApiError> {
        let catalogue = boxed(|| self.catalogue()).await?;
        Ok(opal_api::BibleCatalogue {
            translations: catalogue
                .translations
                .iter()
                .map(|t| opal_api::CatalogueBible {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    local_name: t.local_name.clone(),
                    abbreviation: t.abbreviation.clone(),
                    language: t.language.clone(),
                    language_name: t.language_name.clone(),
                    year: t.year,
                    licence: t.licence.clone(),
                    licence_url: t.licence_url.clone(),
                    attribution: t.attribution.clone(),
                    whole: t.whole(),
                    books: u32::try_from(t.books.len()).unwrap_or(u32::MAX),
                    recommended: t.recommended,
                })
                .collect(),
        })
    }

    /// Downloads `translation` from fetch.bible and adds it to the library
    /// as `bible.import` would, named and credited as the catalogue says.
    async fn download_bible(&self, translation: String) -> Result<Receipt, ApiError> {
        let catalogue = boxed(|| self.catalogue()).await?;
        let Some(found) = catalogue.get(&translation).cloned() else {
            return Err(ApiError::InvalidArguments {
                command: "bible.download".into(),
                problem: format!("fetch.bible has no translation `{translation}`"),
            });
        };
        let folder =
            std::env::temp_dir().join(format!("opal-bible-{}-{}", std::process::id(), found.id));
        let books = found.clone();
        let target = folder.clone();
        let paths = self
            .runtime
            .spawn_blocking(move || -> Result<Vec<String>, ApiError> {
                let texts = opal_bible::fetch::Fetcher::new()
                    .download_books(&books, |_, _| {})
                    .map_err(|error| ApiError::DownloadFailed {
                        problem: error.to_string(),
                    })?;
                std::fs::create_dir_all(&target).map_err(|error| ApiError::DownloadFailed {
                    problem: error.to_string(),
                })?;
                let mut paths = Vec::new();
                for (n, text) in texts.iter().enumerate() {
                    let path = target.join(format!("{:02}-{}.usfm", n + 1, books.books[n]));
                    std::fs::write(&path, text).map_err(|error| ApiError::DownloadFailed {
                        problem: error.to_string(),
                    })?;
                    paths.push(path.to_string_lossy().into_owned());
                }
                Ok(paths)
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the download task failed: {error}"),
            })?;
        let paths = match paths {
            Ok(paths) => paths,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&folder);
                return Err(error);
            }
        };
        let mut bible = opal_bible::Bible::default();
        opal_bible::fetch::apply(&found, &mut bible);
        let info = bible.info;
        let receipt = boxed(|| {
            self.dispatch(opal_api::ImportBible {
                paths,
                name: Some(info.name),
                abbreviation: Some(info.abbreviation),
                language: info.language,
                attribution: info.attribution,
                copyright: info.copyright,
            })
        })
        .await;
        let _ = std::fs::remove_dir_all(&folder);
        receipt
    }

    /// Deletes the usage log's entries for days before `before`.
    async fn delete_usage(&self, before: &str) -> Result<Receipt, ApiError> {
        if !crate::usage::is_date(before) {
            return Err(ApiError::InvalidArguments {
                command: "ccli.delete_usage".into(),
                problem: format!("`{before}` is not a day like 2026-01-31"),
            });
        }
        let (_, revision) = boxed(|| self.read(State::live_entry)).await?;
        if let Some(log) = self.usage_log.clone() {
            let before = before.to_owned();
            self.runtime
                .spawn_blocking(move || crate::usage::forget_before(&log, &before))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the usage log task failed: {error}"),
                })?
                .map_err(|error| ApiError::Internal {
                    problem: format!("could not rewrite the usage log: {error}"),
                })?;
        }
        Ok(Receipt {
            revision,
            events: Vec::new(),
        })
    }

    /// Shows the next (or previous) entry of the open service live: the
    /// one after the live entry, skipping headings, or the first when
    /// none is live. Changes nothing at either end.
    async fn step_item(&self, forward: bool) -> Result<Receipt, ApiError> {
        let service = boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)?;
        let ((live, revision), place) =
            boxed(|| self.read(|state| (state.live_entry(), state.live_place()))).await?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let items: Vec<&str> = content
            .entries
            .iter()
            .filter(|entry| !entry.is_heading())
            .map(|entry| entry.id.as_str())
            .collect();
        let at = live
            .as_deref()
            .and_then(|live| items.iter().position(|id| *id == live));
        let next = match (at, forward, place) {
            // The live entry was taken out of the service: on from where
            // it was.
            (None, _, Some(place)) => if forward { place.next } else { place.previous }
                .and_then(|id| items.iter().find(|i| **i == id).copied()),
            (None, _, None) => items.first().copied(),
            (Some(at), true, _) => items.get(at + 1).copied(),
            (Some(at), false, _) => at.checked_sub(1).and_then(|at| items.get(at)).copied(),
        };
        match next {
            Some(entry) => {
                boxed(|| {
                    self.dispatch(opal_api::GoToEntry {
                        entry: entry.to_owned(),
                    })
                })
                .await
            }
            None => Ok(Receipt {
                revision,
                events: Vec::new(),
            }),
        }
    }

    /// Moving on from the last slide (or back from the first) when the
    /// operator chose to move to the next service entry: the receipt, or
    /// `None` to carry on as usual.
    async fn past_the_end(&self, command: &Command) -> Result<Option<Receipt>, ApiError> {
        let forward = match command {
            Command::NextSlide(_) => true,
            Command::PreviousSlide(_) => false,
            _ => return Ok(None),
        };
        if boxed(|| self.read(move |state| state.leaves_item(forward))).await? {
            return boxed(|| self.leave_item(forward)).await;
        }
        Ok(None)
    }

    /// Sends `command` to the state, then puts the next service entry in
    /// Preview after one goes live, when the operator wants that.
    async fn send_and_follow(
        &self,
        command: Command,
        item: Option<Arc<ItemFile>>,
    ) -> Result<Receipt, ApiError> {
        let gone_live = match &command {
            Command::GoToEntry(opal_api::GoToEntry { entry }) => Some(entry.clone()),
            _ => None,
        };
        let mut receipt = self.send(command, item).await?;
        if let Some(entry) = gone_live {
            boxed(|| self.preview_next(&entry, &mut receipt)).await;
        }
        Ok(receipt)
    }

    /// Moves on from the live item's last slide to the next service entry,
    /// or back from its first to the last slide of the entry before.
    /// `None` when there is no entry that way, so the slide stays.
    async fn leave_item(&self, forward: bool) -> Result<Option<Receipt>, ApiError> {
        let mut receipt = boxed(|| self.step_item(forward)).await?;
        if !receipt.changed() {
            return Ok(None);
        }
        if !forward {
            let last = boxed(|| self.read(|state| state.live_state().slides.len()))
                .await?
                .checked_sub(1);
            if let Some(index) = last.filter(|index| *index > 0) {
                let moved = boxed(|| self.dispatch(opal_api::GoToSlide { index })).await?;
                receipt.revision = moved.revision;
                receipt.events.extend(moved.events);
            }
        }
        Ok(Some(receipt))
    }

    /// After service entry `entry` went live, puts the next entry in
    /// Preview when the operator wants that
    /// (`settings.set_live_behaviour`), adding what changed to `receipt`.
    /// The entry having gone live is what matters: a next entry that can't
    /// be shown leaves Preview as it was.
    async fn preview_next(&self, entry: &str, receipt: &mut Receipt) {
        let next = boxed(|| {
            self.read({
                let entry = entry.to_owned();
                move |state| {
                    if !state.settings().live.preview_next {
                        return None;
                    }
                    let service = state.open_service()?;
                    let content = service.body.service()?;
                    content
                        .entries
                        .iter()
                        .filter(|e| !e.is_heading())
                        .skip_while(|e| e.id.as_str() != entry)
                        .nth(1)
                        .map(|e| e.id.clone())
                }
            })
        })
        .await
        .ok()
        .flatten();
        let Some(next) = next else {
            return;
        };
        match boxed(|| self.dispatch(opal_api::PreviewEntry { entry: next })).await {
            Ok(previewed) => {
                receipt.revision = previewed.revision;
                receipt.events.extend(previewed.events);
            }
            Err(error) => eprintln!("[opal-core] could not preview the next entry: {error}"),
        }
    }

    /// Sends what is in Preview live, as the commands that show it: the
    /// entry (or item), then the chosen slide.
    ///
    /// Preview from a service entry that has since left the open service
    /// goes live as Preview shows it, not from the service.
    async fn go_live(&self) -> Result<Receipt, ApiError> {
        let (preview, detached) =
            boxed(|| self.read(|state| (state.preview_state(), state.preview_detached()))).await?;
        let Some(item) = preview.item else {
            return Err(ApiError::NoSlides);
        };
        // Preview shows a presentation run in its own app as pictures, so
        // that one is loaded again to start its app.
        let in_app = matches!(
            &self.preview_item.borrow().as_ref().map(|shown| &shown.item.body),
            Some(opal_model::Body::Presentation { content, .. })
                if content.shown() == opal_model::presentation::PresentationShow::Live
        );
        // A theme or background chosen for Preview (one dropped on it) goes
        // live with it.
        let (chosen, background) = self
            .preview_item
            .borrow()
            .as_ref()
            .map_or((None, None), |shown| {
                (shown.inputs.chosen, shown.inputs.background.clone())
            });
        let show: Command = match preview.entry {
            Some(entry) => opal_api::GoToEntry { entry }.into(),
            None if detached && !in_app => {
                let (reply, response) = oneshot::channel();
                self.requests
                    .send(Message::PreviewLive { reply })
                    .await
                    .map_err(|_| ApiError::CoreStopped)?;
                return response.await.map_err(|_| ApiError::CoreStopped)?;
            }
            None => LoadItem {
                path: item.path,
                variation: item.variation,
                languages: (!item.languages.is_empty()).then_some(item.languages),
            }
            .into(),
        };
        let carry = |theme, background| {
            if let Ok(mut carried) = self.carried_theme.lock() {
                *carried = theme;
            }
            if let Ok(mut carried) = self.carried_background.lock() {
                *carried = background;
            }
        };
        carry(chosen, background);
        let sent = boxed(|| self.dispatch(show)).await;
        // Taken by the item that went live; never left for another.
        carry(None, None);
        let mut receipt = sent?;
        let live = boxed(|| self.live_state()).await?;
        if let Some(index) = preview.index
            && live.index != Some(index)
            && index < live.slides.len()
        {
            receipt = boxed(|| self.dispatch(opal_api::GoToSlide { index })).await?;
        }
        Ok(receipt)
    }

    /// A snapshot of the live state, with how far its video, sound or
    /// track has got.
    pub async fn live_state(&self) -> Result<LiveState, ApiError> {
        let mut state = boxed(|| self.read(State::live_state)).await?;
        if state.track.is_some()
            || state
                .item
                .as_ref()
                .is_some_and(|item| item.plays || item.page_media)
        {
            state.media = self.ports.output.live_media();
        }
        Ok(state)
    }

    /// Which item the editor panel has open.
    pub async fn editor_state(&self) -> Result<EditorState, ApiError> {
        boxed(|| self.read(State::editor_state)).await
    }

    /// A snapshot of the panel layout.
    pub async fn layout_state(&self) -> Result<LayoutState, ApiError> {
        boxed(|| self.read(State::layout_state)).await
    }

    /// The outputs, where each is shown, and the connected monitors.
    pub async fn output_list(&self) -> Result<OutputList, ApiError> {
        let placements = boxed(|| self.read(|state| state.outputs().to_vec())).await?;
        let mut report = boxed(|| self.output_report()).await?;
        let ndi = boxed(|| self.read(|state| state.settings().ndi.on)).await?;
        let ndi_sources = if ndi {
            let port = Arc::clone(&self.ports.output);
            self.blocking(move || Ok(port.ndi_sources()))
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(OutputList {
            outputs: placements
                .into_iter()
                .map(|(id, monitor)| OutputInfo {
                    state: report.states.remove(&id).unwrap_or(OutputState::Closed),
                    id,
                    monitor,
                })
                .collect(),
            monitors: report.monitors,
            sound_outputs: report.sound_outputs,
            cameras: report.cameras,
            ndi_sources,
        })
    }

    /// Asks the output port for its report on the core's runtime, so callers
    /// on other executors (such as Slint's event loop) can use ports that
    /// need tokio.
    async fn output_report(&self) -> Result<OutputReport, ApiError> {
        let port = Arc::clone(&self.ports.output);
        self.runtime
            .spawn(async move { port.report().await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the output report task failed: {error}"),
            })
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&State) -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let (reply, response) = oneshot::channel();
        self.requests
            .send(Message::Read(Box::new(move |state| {
                let _ = reply.send(read(state));
            })))
            .await
            .map_err(|_| ApiError::CoreStopped)?;
        response.await.map_err(|_| ApiError::CoreStopped)
    }

    /// Adds up the CCLI usage log from `first_day` to `last_day` (today when
    /// not given).
    async fn ccli_usage(
        &self,
        first_day: Option<String>,
        last_day: Option<String>,
    ) -> Result<opal_api::CcliUsage, ApiError> {
        let first_day = first_day
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty());
        let last_day = last_day
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(crate::usage::today);
        for day in first_day.iter().chain(std::iter::once(&last_day)) {
            if !crate::usage::is_date(day) {
                return Err(ApiError::InvalidArguments {
                    command: "ccli.usage_report".into(),
                    problem: format!("`{day}` is not a day written YYYY-MM-DD"),
                });
            }
        }
        let licence = boxed(|| self.read(|state| state.settings().ccli_licence.clone())).await?;
        let log = self.usage_log.clone();
        let (first, last) = (first_day.clone(), last_day.clone());
        let songs = self
            .runtime
            .spawn_blocking(move || {
                let uses = log.as_deref().map_or_else(Vec::new, crate::usage::read);
                crate::usage::tally(&uses, first.as_deref(), Some(&last))
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the report task failed: {error}"),
            })?;
        Ok(opal_api::CcliUsage {
            first_day,
            last_day,
            licence,
            songs: songs
                .into_iter()
                .map(|song| opal_api::CcliSongUsage {
                    title: song.title,
                    ccli: song.ccli,
                    authors: song.authors,
                    copyright: song.copyright,
                    times: song.times,
                    last: song.last,
                })
                .collect(),
        })
    }

    /// Carries out the MCP access commands through the access port, and
    /// announces what changed. `None` for other commands.
    async fn access_command(&self, command: &Command) -> Option<Result<Receipt, ApiError>> {
        let port = Arc::clone(&self.ports.access);
        let (id, work): (&'static str, AccessWork) = match command.clone() {
            Command::CreateMcpToken(opal_api::CreateMcpToken { label, scope }) => (
                "mcp.create_token",
                Box::new(move || {
                    let label = label.trim();
                    if label.is_empty() {
                        return Err(ApiError::InvalidArguments {
                            command: "mcp.create_token".into(),
                            problem: "give the token a label".into(),
                        });
                    }
                    let token = port.create_token(label, scope)?;
                    Ok(opal_api::Event::McpTokenCreated {
                        id: token.id,
                        label: token.label,
                        scope: token.scope,
                    })
                }),
            ),
            Command::RevokeMcpToken(opal_api::RevokeMcpToken { token }) => (
                "mcp.revoke_token",
                Box::new(move || {
                    port.revoke_token(token.trim())?;
                    Ok(opal_api::Event::McpAccessChanged {})
                }),
            ),
            Command::SetMcpNetwork(opal_api::SetMcpNetwork { enabled }) => (
                "mcp.set_network",
                Box::new(move || {
                    port.set_network(enabled)?;
                    Ok(opal_api::Event::McpAccessChanged {})
                }),
            ),
            _ => return None,
        };
        let done = match self.runtime.spawn_blocking(work).await {
            Ok(done) => done,
            Err(error) => Err(ApiError::Internal {
                problem: format!("the MCP access task failed: {error}"),
            }),
        };
        Some(match done {
            Ok(event) => {
                let (reply, response) = oneshot::channel();
                let sent = self
                    .requests
                    .send(Message::Commit {
                        command: Some(id),
                        events: vec![event],
                        edits: None,
                        reply,
                    })
                    .await;
                match sent {
                    Ok(()) => response.await.map_err(|_| ApiError::CoreStopped),
                    Err(_) => Err(ApiError::CoreStopped),
                }
            }
            Err(error) => Err(error),
        })
    }

    /// Moves a presentation shown in its own app, and the live slide with
    /// it.
    ///
    /// An app that steps to a chosen slide through those between would
    /// show the audience each one, so the audience outputs cover it with a
    /// still of what it shows now until it arrives.
    async fn move_show(&self, step: crate::ports::ShowStep) -> Result<Receipt, ApiError> {
        let port = Arc::clone(&self.ports.shows);
        // Only a move that leaves the live slide needs covering.
        let mut cover = false;
        if let crate::ports::ShowStep::Slide(number) = step
            && port.steps_to_slides()
        {
            let live = boxed(|| self.ask(opal_api::GetLiveState {})).await?;
            cover = live.index != Some((number as usize).saturating_sub(1));
        }
        let outputs = Arc::clone(&self.ports.output);
        let requests = self.requests.clone();
        // Callers may be outside the runtime (the interface is), so the
        // waits happen on it, with the move.
        self.runtime
            .spawn(async move {
                // The still is on the screens before the app moves.
                let covered = cover && outputs.cover_show(true).await;
                let moved = port.step(step).await;
                let receipt = match moved {
                    Ok(place) => {
                        let (reply, response) = oneshot::channel();
                        match requests
                            .send(Message::ShowMoved {
                                place,
                                reply: Some(reply),
                            })
                            .await
                        {
                            Ok(()) => response.await.map_err(|_| ApiError::CoreStopped),
                            Err(_) => Err(ApiError::CoreStopped),
                        }
                    }
                    Err(error) => Err(error),
                };
                if covered {
                    // The app has arrived; its window is given a moment to
                    // draw the slide before the still comes off.
                    if receipt.is_ok() {
                        tokio::time::sleep(UNCOVER_AFTER_ARRIVING).await;
                    }
                    outputs.cover_show(false).await;
                }
                receipt
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the slide show task failed: {error}"),
            })?
    }

    /// For Preview: a presentation shows its pictures, even one shown live
    /// in its own app, which is not opened (the audience would see it).
    async fn pictures_for_preview(&self, mut file: ItemFile) -> Result<ItemFile, ApiError> {
        let opal_model::Body::Presentation { content, .. } = &file.item.body else {
            return Ok(file);
        };
        if content.shown() != opal_model::presentation::PresentationShow::Live {
            return boxed(|| self.open_show(file)).await;
        }
        let mut pictured = file.clone();
        if let opal_model::Body::Presentation { content, .. } = &mut pictured.item.body {
            content.show = Some(opal_model::presentation::PresentationShow::Images);
        }
        file.pictures = boxed(|| self.open_show(pictured)).await?.pictures;
        Ok(file)
    }

    /// The presentation file at `path` (the item called `title`), drawn by
    /// Opal: a picture of each slide. A slide with something Opal doesn't
    /// draw shows the picture an app made of it instead, where `content`
    /// (in the library at `root`) keeps pictures made from the file as it
    /// is now. `None` for a file Opal can't read after all, which then
    /// shows as pictures where an app here can make them.
    async fn drawn(
        &self,
        path: std::path::PathBuf,
        title: &str,
        root: &std::path::Path,
        content: &opal_model::presentation::PresentationContent,
    ) -> Option<crate::ports::SlidePictures> {
        let hash = self.file_hash(path.clone()).await?;
        let fonts = crate::ports::DrawFonts::of(root, content);
        let drawn = self
            .drawn_from(path, &hash, title, fonts, crate::ports::Progress::default())
            .await?;
        if content.images_from.as_ref() != Some(&hash) || !drawn.wants_pictures() {
            return Some(drawn);
        }
        let (root, images) = (root.to_owned(), content.images.clone());
        self.runtime
            .spawn_blocking(move || with_stand_ins(drawn, &root, &images))
            .await
            .ok()
    }

    /// The fonts the presentation `id` names (`library.presentation_fonts`):
    /// none for one Opal doesn't draw.
    async fn presentation_fonts(
        &self,
        id: String,
    ) -> Result<opal_api::PresentationFonts, ApiError> {
        use crate::ports::ThumbnailSource;
        use crate::thumbnails::ThumbnailPlan;
        let (reply, answer) = oneshot::channel();
        self.library
            .send(Job::ThumbnailPlan {
                id,
                index: 0,
                library: None,
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        let plan = answer.await.map_err(|_| ApiError::CoreStopped)??;
        let ThumbnailPlan::Draw(ThumbnailSource::DrawnSlide { path, fonts, .. }) = plan else {
            return Ok(opal_api::PresentationFonts::default());
        };
        let hashed = path.clone();
        let hash = self
            .runtime
            .spawn_blocking(move || opal_library::file_hash(&hashed).ok())
            .await
            .ok()
            .flatten();
        let drawn = match hash {
            Some(hash) => {
                self.drawn_from(path, &hash, "", fonts, crate::ports::Progress::default())
                    .await
            }
            None => None,
        };
        Ok(opal_api::PresentationFonts {
            fonts: drawn.map_or_default(|drawn| drawn.fonts),
        })
    }

    /// The presentations Opal draws among `ids`, with the fonts each
    /// names that nothing here has (`library.missing_fonts`): what the
    /// draw port knows without drawing.
    async fn missing_fonts(&self, ids: Vec<String>) -> Result<opal_api::MissingFonts, ApiError> {
        let (reply, answer) = oneshot::channel();
        self.library
            .send(Job::DrawnFiles { ids, reply })
            .map_err(|_| ApiError::CoreStopped)?;
        let files = answer.await.map_err(|_| ApiError::CoreStopped)?;
        if files.is_empty() {
            return Ok(opal_api::MissingFonts::default());
        }
        let drawings = Arc::clone(&self.ports.drawings);
        let presentations = self
            .runtime
            .spawn_blocking(move || {
                let asked: Vec<_> = files
                    .iter()
                    .map(|(_, hash, fonts)| (hash.clone(), fonts.clone()))
                    .collect();
                let missing = drawings.fonts_missing(&asked);
                files
                    .into_iter()
                    .zip(missing)
                    .map(|((id, ..), fonts)| (id, fonts))
                    .collect()
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the fonts task failed: {error}"),
            })?;
        Ok(opal_api::MissingFonts { presentations })
    }

    /// As [`Self::drawn`], for a file whose contents are known to hash to
    /// `hash`.
    pub(crate) async fn drawn_from(
        &self,
        path: std::path::PathBuf,
        hash: &opal_model::AssetRef,
        title: &str,
        fonts: crate::ports::DrawFonts,
        progress: crate::ports::Progress,
    ) -> Option<crate::ports::SlidePictures> {
        let hash = hash.hash()?.to_owned();
        let drawings = Arc::clone(&self.ports.drawings);
        let drawn = self
            .runtime
            .spawn(async move { drawings.draw(path, hash, fonts, progress).await })
            .await;
        match drawn {
            Ok(Ok(pictures)) => Some(pictures),
            Ok(Err(error)) => {
                eprintln!("[opal-core] “{title}” isn't drawn by Opal: {error}");
                None
            }
            Err(error) => {
                eprintln!("[opal-core] drawing “{title}” failed: {error}");
                None
            }
        }
    }

    /// The hash of the file at `path`, when it can be read.
    async fn file_hash(&self, path: std::path::PathBuf) -> Option<opal_model::AssetRef> {
        self.runtime
            .spawn_blocking(move || opal_library::file_hash(&path).ok())
            .await
            .ok()
            .flatten()
    }

    /// Opal's own pictures of the `PowerPoint` file at `path`, when
    /// `error` is an app's that couldn't make them. They aren't kept with
    /// the item, so an app's are made once one can.
    async fn drawn_for_want_of_an_app(
        &self,
        error: &ApiError,
        path: std::path::PathBuf,
        item: &opal_model::Item,
        root: &std::path::Path,
        content: &opal_model::presentation::PresentationContent,
    ) -> Option<crate::ports::SlidePictures> {
        let title = &item.title;
        let no_app = matches!(
            error,
            ApiError::NoPresentationApp { .. }
                | ApiError::PresentationAppNotAllowed { .. }
                | ApiError::PresentationAppFailed { .. }
        );
        if !no_app
            || content.presentation_type != opal_model::presentation::PresentationType::Powerpoint
        {
            return None;
        }
        let pictures = self.drawn(path, title, root, content).await?;
        eprintln!("[opal-core] drew “{title}” as pictures, as no app could: {error}");
        Some(pictures)
    }

    /// Gets a presentation ready to show, when `file` is one: its pictures,
    /// when it is shown as pictures, or its slide show started in its own
    /// app, so its slides can be counted.
    async fn open_show(&self, mut file: ItemFile) -> Result<ItemFile, ApiError> {
        let opal_model::Body::Presentation { content, .. } = &file.item.body else {
            return Ok(file);
        };
        let root = boxed(|| self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| std::path::PathBuf::from(library.root))
            .ok_or(ApiError::NoLibrary)?;
        let missing = || ApiError::ItemUnreadable {
            path: file.path.clone(),
            problem: "the presentation file is missing from the library".into(),
        };
        let found = opal_library::asset_path(&root, &content.asset);
        let port = Arc::clone(&self.ports.shows);
        let kind = content.presentation_type.clone();
        let facts = self.presentation_facts(found.clone()).await;
        let slide_pictures = |pages| facts.pictures(&root, pages);
        if content.shown() == opal_model::presentation::PresentationShow::Drawn
            && let Some(path) = found.clone()
            && let Some(pictures) = self.drawn(path, &file.item.title, &root, content).await
        {
            // Only a presentation Opal draws plays its builds itself.
            let mut pictures = slide_pictures(Vec::new()).drawn_as(pictures);
            pictures.builds.clone_from(&facts.builds);
            // Its marked slides are the ones Next plays builds on.
            pictures.animated = (0..facts.builds.len())
                .filter(|at| facts.builds[*at] > 0)
                .collect();
            file.pictures = Some(pictures);
            return Ok(file);
        }
        if content.shown() != opal_model::presentation::PresentationShow::Live {
            // Pictures kept with the item come from the library, while they
            // were made from the file as it is now; otherwise the file is
            // converted (once; the port keeps them), and the pictures are
            // kept with the item for next time and other computers.
            let stored = kept_pictures(&root, content);
            let Some(path) = found else {
                // Without the file, pictures kept with the item still show.
                file.pictures = Some(slide_pictures(stored.ok_or_else(missing)?));
                return Ok(file);
            };
            let file_path = path.clone();
            let hash = self.file_hash(path.clone()).await;
            let current = match (&content.images_from, &hash) {
                (Some(from), Some(hash)) => from == hash,
                _ => true,
            };
            if let Some(pages) = stored.clone().filter(|_| current) {
                file.pictures = Some(slide_pictures(pages));
                return Ok(file);
            }
            let keep = kind != opal_model::presentation::PresentationType::Pdf;
            let options = boxed(|| self.show_options(false)).await?;
            let converted = self
                .runtime
                .spawn(async move {
                    port.pictures(path, kind, options, crate::ports::Progress::default())
                        .await
                })
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the conversion task failed: {error}"),
                })?;
            match converted {
                Ok(pictures) => {
                    let pictures = slide_pictures(Vec::new()).drawn_as(pictures);
                    // PDFs draw anywhere, so their pages aren't kept.
                    if let (true, Some(from)) = (keep, hash) {
                        let _ = self.library.send(Job::KeepPictures {
                            id: file.item.id,
                            from,
                            pictures: pictures.clone(),
                            reply: None,
                        });
                    }
                    file.pictures = Some(pictures);
                }
                // Where no app can make them, Opal draws a PowerPoint file's
                // itself; failing that, out-of-date ones are better than none.
                Err(error) => {
                    let drawn = self
                        .drawn_for_want_of_an_app(&error, file_path, &file.item, &root, content)
                        .await;
                    file.pictures = Some(match drawn {
                        Some(pictures) => slide_pictures(Vec::new()).drawn_as(pictures),
                        None => slide_pictures(stored.ok_or(error)?),
                    });
                }
            }
            return Ok(file);
        }
        let path = found.ok_or_else(missing)?;
        // The pictures kept with the item, for Live and the stage display
        // to show beside the app's own slide show.
        let kept = kept_pictures(&root, content);
        let options = boxed(|| self.show_options(true)).await?;
        let mut opened = self
            .runtime
            .spawn(async move { port.open(path, kind, options).await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the slide show task failed: {error}"),
            })??;
        opened.animated.clone_from(&facts.animated);
        opened.notes.clone_from(&facts.notes);
        opened.notes_marks.clone_from(&facts.notes_marks);
        file.show = Some(opened);
        file.pictures = kept.map(slide_pictures);
        Ok(file)
    }

    /// What the presentation file at `path` says of its slides, when it is
    /// a `PowerPoint` file: those that play an animation on a click (from
    /// 0), each slide's speaker notes and where those are formatted, how
    /// each slide comes in and when it moves on by itself. All count only the slides its
    /// show shows (hidden ones are left out, as they are from its
    /// pictures), and all are empty without a file or for any other kind.
    async fn presentation_facts(&self, path: Option<std::path::PathBuf>) -> PresentationFacts {
        let Some(path) = path else {
            return PresentationFacts::default();
        };
        self.runtime
            .spawn_blocking(move || {
                opal_pptx::Presentation::open(&path).map_or_else(Default::default, |file| {
                    let marks = file
                        .notes_marks()
                        .into_iter()
                        .map(|marks| marks.into_iter().map(text_mark).collect())
                        .collect();
                    let timings = file.timings();
                    PresentationFacts {
                        builds: file.builds(),
                        animated: file.animated(),
                        notes: file.notes(),
                        notes_marks: marks,
                        transitions: if timings.iter().any(|timing| timing.transition.is_some()) {
                            timings
                                .iter()
                                .map(|timing| timing.transition.map(slide_transition))
                                .collect()
                        } else {
                            Vec::new()
                        },
                        advance_after: if timings
                            .iter()
                            .any(|timing| timing.advance_after.is_some())
                        {
                            timings.iter().map(|timing| timing.advance_after).collect()
                        } else {
                            Vec::new()
                        },
                    }
                })
            })
            .await
            .unwrap_or_default()
    }

    /// What the presentation apps are asked to do: the settings, and for a
    /// live show, the main audience output's screen (unless the app is to
    /// choose its own).
    async fn show_options(&self, live: bool) -> Result<crate::ports::ShowOptions, ApiError> {
        let settings = boxed(|| self.read(State::settings)).await?.presentations;
        if !live || settings.app_chooses_screen {
            return Ok(crate::ports::ShowOptions {
                settings,
                screen: None,
                area: None,
            });
        }
        let Ok(list) = boxed(|| self.output_list()).await else {
            return Ok(crate::ports::ShowOptions {
                settings,
                screen: None,
                area: None,
            });
        };
        let port = Arc::clone(&self.ports.output);
        let frame = self
            .runtime
            .spawn(async move { port.audience_frame().await })
            .await
            .ok()
            .flatten();
        let (screen, area) = show_place(&list, frame);
        Ok(crate::ports::ShowOptions {
            settings,
            screen,
            area,
        })
    }

    /// `settings.presentation_apps`.
    async fn presentation_apps(&self) -> Result<opal_api::PresentationApps, ApiError> {
        let settings = boxed(|| self.read(State::settings)).await?.presentations;
        let port = Arc::clone(&self.ports.shows);
        let installed = self
            .runtime
            .spawn(async move { port.installed_apps().await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the presentation apps task failed: {error}"),
            })?;
        Ok(opal_api::PresentationApps {
            apps: opal_api::PresentationApp::ALL
                .into_iter()
                .map(|app| opal_api::PresentationAppInfo {
                    app,
                    installed: installed.contains(&app),
                    used: settings.uses(app),
                })
                .collect(),
        })
    }

    /// A presentation item's file and type, and the name a PDF made from it
    /// takes, for `command`. Refuses anything but a presentation.
    async fn presentation_source(
        &self,
        id: &str,
        command: &str,
    ) -> Result<
        (
            std::path::PathBuf,
            opal_model::presentation::PresentationType,
            String,
        ),
        ApiError,
    > {
        let details = boxed(|| self.ask(GetItem { id: id.to_owned() })).await?;
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem,
        };
        if details.info.kind != "presentation" {
            return Err(invalid(format!(
                "“{}” isn’t a presentation",
                details.info.title
            )));
        }
        let content: opal_model::presentation::PresentationContent =
            serde_json::from_value(details.item["content"].clone())
                .map_err(|error| invalid(format!("the presentation can’t be read: {error}")))?;
        let root = boxed(|| self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| std::path::PathBuf::from(library.root))
            .ok_or(ApiError::NoLibrary)?;
        let path = opal_library::asset_path(&root, &content.asset).ok_or_else(|| {
            ApiError::ItemUnreadable {
                path: details.info.path.clone(),
                problem: "the presentation file is missing from the library; add it again".into(),
            }
        })?;
        let stem = content
            .file_name
            .as_deref()
            .and_then(|name| std::path::Path::new(name).file_stem())
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or_else(|| details.info.title.clone());
        // Only characters every file system takes.
        let name: String = stem
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let name = if name.trim().is_empty() {
            "presentation".to_owned()
        } else {
            name.trim().to_owned()
        };
        Ok((path, content.presentation_type, name))
    }

    /// `library.convert_to_pdf`: the app makes the PDF in a folder of its
    /// own, then the library adds it as a new presentation.
    async fn convert_to_pdf(&self, id: &str) -> Result<Receipt, ApiError> {
        const ID: &str = "library.convert_to_pdf";
        let (path, kind, name) = boxed(|| self.presentation_source(id, ID)).await?;
        if kind == opal_model::presentation::PresentationType::Pdf {
            return Err(ApiError::InvalidArguments {
                command: ID.into(),
                problem: "it is a PDF already".into(),
            });
        }
        let folder = std::env::temp_dir().join(format!(
            "opal-pdf-{}-{}",
            std::process::id(),
            opal_model::ItemId::generate()
        ));
        std::fs::create_dir_all(&folder).map_err(|error| ApiError::FileError {
            path: folder.to_string_lossy().into_owned(),
            problem: error.to_string(),
        })?;
        let out = folder.join(format!("{name}.pdf"));
        let options = boxed(|| self.show_options(false)).await?;
        let port = Arc::clone(&self.ports.shows);
        let target = out.clone();
        let converted = self
            .runtime
            .spawn(async move { port.to_pdf(path, kind, target, options).await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the conversion task failed: {error}"),
            })
            .and_then(|result| result)
            .and_then(|()| {
                // Some apps say they succeeded without writing a PDF.
                let start = std::fs::read(&out)
                    .ok()
                    .and_then(|b| b.get(..5).map(<[u8]>::to_vec));
                if start.as_deref() == Some(b"%PDF-") {
                    Ok(())
                } else {
                    Err(ApiError::PresentationAppFailed {
                        app: "Opal".into(),
                        problem: "the app didn’t make a PDF".into(),
                    })
                }
            });
        let receipt = match converted {
            Ok(()) => {
                boxed(|| {
                    self.dispatch(opal_api::AddPresentation {
                        paths: vec![out.to_string_lossy().into_owned()],
                    })
                })
                .await
            }
            Err(error) => Err(error),
        };
        let _ = std::fs::remove_dir_all(&folder);
        receipt
    }

    /// Checks what only a port can tell, and fetches what only a port can
    /// supply, before the actor handles a command. The actor never waits on
    /// ports, so this happens here.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm for each command that needs a port"
    )]
    async fn preflight(&self, command: &Command) -> Result<Option<Arc<ItemFile>>, ApiError> {
        match command {
            Command::SetOutputMonitor(SetOutputMonitor {
                monitor: Some(monitor),
                ..
            })
            | Command::SetScreenRole(opal_api::SetScreenRole { monitor, .. }) => {
                let report = boxed(|| self.output_report()).await?;
                if !report.monitors.iter().any(|m| m.index == *monitor) {
                    return Err(ApiError::MonitorNotFound { monitor: *monitor });
                }
                Ok(None)
            }
            // The file manager shows the file; nothing in the state changes.
            Command::ShowInFolder(opal_api::ShowInFolder { id, others }) => {
                boxed(|| self.show_in_folder(id, others)).await?;
                Ok(None)
            }
            Command::OpenNdiWebsite(opal_api::OpenNdiWebsite { page }) => {
                let page = *page;
                let port = Arc::clone(&self.ports.files);
                self.blocking(move || {
                    let address = ndi_website(page).unwrap_or_default();
                    port.open(std::path::Path::new(&address))
                        .map_err(|problem| ApiError::FileError {
                            path: address,
                            problem,
                        })
                })
                .await?;
                Ok(None)
            }
            Command::OpenPluginWebsite(opal_api::OpenPluginWebsite { id }) => {
                let page = self
                    .plugins
                    .website(id)
                    .ok_or_else(|| ApiError::PluginNotFound { id: id.clone() })?;
                if !page.starts_with("https://") {
                    return Err(ApiError::InvalidArguments {
                        command: "plugin.open_website".into(),
                        problem: format!("the plugin's website `{page}` isn't an https address"),
                    });
                }
                let port = Arc::clone(&self.ports.files);
                self.blocking(move || {
                    port.open(std::path::Path::new(&page))
                        .map_err(|problem| ApiError::FileError {
                            path: page,
                            problem,
                        })
                })
                .await?;
                Ok(None)
            }
            Command::ShowPluginFolder(opal_api::ShowPluginFolder { id }) => {
                let folder = self
                    .plugins
                    .folder(id)
                    .ok_or_else(|| ApiError::PluginNotFound { id: id.clone() })?;
                let port = Arc::clone(&self.ports.files);
                self.blocking(move || {
                    port.reveal(&folder).map_err(|problem| ApiError::FileError {
                        path: folder.to_string_lossy().into_owned(),
                        problem,
                    })
                })
                .await?;
                Ok(None)
            }
            Command::ShowLibraryFolder(opal_api::ShowLibraryFolder { path }) => {
                boxed(|| self.show_library_folder(path.as_deref())).await?;
                Ok(None)
            }
            Command::ShowLibraryFiles(opal_api::ShowLibraryFiles { paths }) => {
                boxed(|| self.show_library_files(paths)).await?;
                Ok(None)
            }
            // The file opens in its app; the library sees it when it is
            // saved.
            Command::EditPresentationFile(opal_api::EditPresentationFile { id }) => {
                let (path, _, _) =
                    boxed(|| self.presentation_source(id, "library.edit_presentation_file"))
                        .await?;
                let port = Arc::clone(&self.ports.files);
                self.runtime
                    .spawn_blocking(move || {
                        port.open(&path).map_err(|problem| ApiError::FileError {
                            path: path.to_string_lossy().into_owned(),
                            problem,
                        })
                    })
                    .await
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the task that opens the file failed: {error}"),
                    })??;
                Ok(None)
            }
            // The app opens its own settings; nothing in the state changes.
            Command::SetUpSlideShow(opal_api::SetUpSlideShow { id }) => {
                let (path, kind, _) =
                    boxed(|| self.presentation_source(id, "library.set_up_slide_show")).await?;
                let options = boxed(|| self.show_options(false)).await?;
                let port = Arc::clone(&self.ports.shows);
                self.runtime
                    .spawn(async move { port.set_up_show(path, kind, options).await })
                    .await
                    .map_err(|error| ApiError::Internal {
                        problem: format!("the slide show task failed: {error}"),
                    })??;
                Ok(None)
            }
            // The spell checker keeps the word; nothing in the state
            // changes. Neither waits on the checker.
            Command::IgnoreSpelling(opal_api::IgnoreSpelling { word }) => {
                self.ports
                    .spelling
                    .ignore(spelling_word(word, "spelling.ignore")?);
                Ok(None)
            }
            Command::LearnSpelling(opal_api::LearnSpelling { word }) => {
                self.ports
                    .spelling
                    .learn(spelling_word(word, "spelling.learn")?);
                Ok(None)
            }
            // The browser shows the guide; nothing in the state changes.
            Command::OpenUserGuide(opal_api::OpenUserGuide { topic, in_browser }) => {
                boxed(|| self.open_user_guide(topic.as_deref(), *in_browser)).await?;
                Ok(None)
            }
            Command::OpenDownloadPage(_) => {
                boxed(|| self.open_download_page()).await?;
                Ok(None)
            }
            // The file manager shows the report; nothing in the state
            // changes.
            Command::ShowCrashReport(opal_api::ShowCrashReport { id }) => {
                boxed(|| self.show_crash_report(id)).await?;
                Ok(None)
            }
            Command::DismissCrashReports(_) => {
                if let Some(dir) = &self.crash_dir {
                    let ids: Vec<String> = opal_crash::unread(dir)
                        .into_iter()
                        .map(|report| report.id)
                        .collect();
                    opal_crash::dismiss(dir, &ids);
                }
                Ok(None)
            }
            // Only items in the open library can be edited (or a loop only
            // in the service, named by its entry).
            Command::OpenEditor(OpenEditor { id, .. }) => {
                if !id.trim().is_empty() {
                    boxed(|| self.query(GetItem { id: id.clone() })).await?;
                }
                Ok(None)
            }
            Command::NewLoop(opal_api::NewLoop { entries, .. }) => {
                boxed(|| self.new_loop_file(entries)).await
            }
            Command::AddToLoop(opal_api::AddToLoop {
                loop_entry,
                entries,
            }) => boxed(|| self.add_to_loop_file(loop_entry, entries)).await,
            Command::SaveLoopToLibrary(opal_api::SaveLoopToLibrary { entry }) => {
                boxed(|| self.saved_loop_file(entry)).await
            }
            Command::AddLoopItems(_)
            | Command::RemoveLoopItems(_)
            | Command::MoveLoopItems(_)
            | Command::SetLoopTiming(_)
            | Command::SetLoopTransition(_)
            | Command::ResetLoopItems(_)
            | Command::SetLoopRepeat(_)
            | Command::SetLoopItem(_) => boxed(|| self.loop_edit_preflight(command)).await,
            Command::LoadItem(LoadItem { path, .. }) => {
                let file = boxed(|| self.load_file(path.clone())).await?;
                let file = boxed(|| self.expand_loop(file)).await?;
                let file = boxed(|| self.with_context(file, None)).await?;
                Ok(Some(Arc::new(boxed(|| self.open_show(file)).await?)))
            }
            // As for live, without opening a presentation's app: Preview
            // shows nothing to the audience.
            Command::PreviewItem(opal_api::PreviewItem { path, .. }) => {
                let file = boxed(|| self.load_file(path.clone())).await?;
                let file = boxed(|| self.expand_loop(file)).await?;
                let file = boxed(|| self.with_context(file, None)).await?;
                Ok(Some(Arc::new(
                    boxed(|| self.pictures_for_preview(file)).await?,
                )))
            }
            Command::PreviewEntry(opal_api::PreviewEntry { entry }) => {
                let (file, themes, _) =
                    boxed(|| self.entry_file(entry, "preview.load_entry")).await?;
                let file = boxed(|| self.with_context(file, Some(themes))).await?;
                Ok(Some(Arc::new(
                    boxed(|| self.pictures_for_preview(file)).await?,
                )))
            }
            Command::ShowPassage(opal_api::ShowPassage {
                bible,
                reference,
                verse_layout,
                second_bible,
            })
            | Command::PreviewPassage(opal_api::PreviewPassage {
                bible,
                reference,
                verse_layout,
                second_bible,
            }) => {
                let file = boxed(|| {
                    self.passage_file(
                        bible,
                        reference,
                        *verse_layout,
                        second_bible.as_deref(),
                        Vec::new(),
                    )
                })
                .await?;
                Ok(Some(Arc::new(
                    boxed(|| self.with_context(file, None)).await?,
                )))
            }
            // Checked now, and its title made.
            Command::AddPassageToService(opal_api::AddPassageToService {
                bible,
                reference,
                verse_layout,
                second_bible,
                ..
            }) => {
                let mut file = boxed(|| {
                    self.passage_file(
                        bible,
                        reference,
                        *verse_layout,
                        second_bible.as_deref(),
                        Vec::new(),
                    )
                })
                .await?;
                // The passage keeps the words it shows.
                let passage = opal_model::service::PassageRef {
                    bible: bible.clone(),
                    reference: reference.clone(),
                    second_bible: second_bible.clone(),
                    ..Default::default()
                };
                file.carried
                    .push((String::new(), boxed(|| self.carry(&passage)).await?));
                Ok(Some(Arc::new(file)))
            }
            Command::GoToEntry(_)
            | Command::OpenService(_)
            | Command::AddToService(_)
            | Command::SetServiceTheme(_)
            | Command::SetServiceEntry(_)
            | Command::SetEntryBackground(_)
            | Command::SaveService(_)
            | Command::RefreshPassage(_)
            | Command::SaveServiceAs(_) => boxed(|| self.service_preflight(command)).await,
            Command::SetOutputTheme(opal_api::SetOutputTheme {
                theme: Some(theme), ..
            }) => {
                // The theme itself, for the outputs; it must be a theme in
                // the open library.
                let details = boxed(|| self.ask(GetItem { id: theme.clone() })).await?;
                if details.info.kind != "theme" {
                    return Err(ApiError::InvalidArguments {
                        command: "output.set_theme".into(),
                        problem: format!("{theme} is not a theme"),
                    });
                }
                let bytes =
                    serde_json::to_vec(&details.item).map_err(|error| ApiError::Internal {
                        problem: format!("a theme did not serialise: {error}"),
                    })?;
                let item = opal_model::Item::from_slice(&bytes)
                    .map_err(|error| ApiError::Internal {
                        problem: format!("a theme did not read back: {error}"),
                    })?
                    .item;
                let root = boxed(|| self.ask(opal_api::GetLibraryState {}))
                    .await?
                    .library
                    .map(|library| std::path::PathBuf::from(library.root));
                Ok(Some(Arc::new(ItemFile {
                    path: String::new(),
                    item: item.clone(),
                    library: std::collections::BTreeMap::new(),
                    theme: Some(crate::items::LiveTheme {
                        item,
                        source: opal_model::theme::ThemeSource::Output,
                        root: root.clone(),
                    }),
                    root,
                    output_themes: std::collections::BTreeMap::new(),
                    show: None,
                    pictures: None,
                    members: Vec::new(),
                    transition: None,
                    item_transition: None,
                    inputs: crate::items::ThemeInputs::default(),
                    carried: Vec::new(),
                    looping: None,
                })))
            }
            _ => Ok(None),
        }
    }

    /// `service.open`: the service, with the words its older passages
    /// take from their Bibles.
    async fn opened_service(&self, path: &str) -> Result<ItemFile, ApiError> {
        let (reply, response) = oneshot::channel();
        self.library
            .send(Job::OpenServiceFile {
                path: std::path::PathBuf::from(path.trim()),
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        let (item, without_media) = response.await.map_err(|_| ApiError::CoreStopped)??;
        // Passages without their words take them from their Bibles now,
        // where the library has them.
        let mut file = ItemFile {
            path: if without_media {
                crate::state::WITHOUT_MEDIA.to_owned()
            } else {
                String::new()
            },
            ..bare_file(item)
        };
        if let Some(content) = file.item.body.service() {
            for entry in &content.entries {
                if let Some(passage) = entry.passage.as_ref().filter(|p| p.carried.is_empty())
                    && let Ok(carried) = boxed(|| self.carry(passage)).await
                {
                    file.carried.push((entry.id.clone(), carried));
                }
            }
        }
        Ok(file)
    }

    /// `service.refresh_passage`: the passage's words from its Bibles again.
    async fn refreshed_passage(&self, entry: &str) -> Result<ItemFile, ApiError> {
        let found = boxed(|| self.open_passage(entry, "service.refresh_passage")).await?;
        let mut file = boxed(|| {
            self.passage_file(
                &found.bible,
                &found.reference,
                found
                    .verse_layout
                    .as_deref()
                    .and_then(opal_api::VerseLayout::named),
                found.second_bible.as_deref(),
                Vec::new(),
            )
        })
        .await?;
        file.carried
            .push((entry.to_owned(), boxed(|| self.carry(&found)).await?));
        Ok(file)
    }

    /// The verses `passage` shows, from each of its Bibles in the library
    /// (whatever words it carries already).
    async fn carry(
        &self,
        passage: &opal_model::service::PassageRef,
    ) -> Result<Vec<opal_model::service::CarriedBible>, ApiError> {
        let defaults = boxed(|| self.read(|state| state.settings().defaults))
            .await
            .unwrap_or_default();
        let (reply, made) = oneshot::channel();
        self.library
            .send(Job::Carry {
                passage: Box::new(passage.clone()),
                style: crate::scripture::VerseStyle::of(&defaults),
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        made.await.map_err(|_| ApiError::CoreStopped)?
    }

    /// The Bible passage of the open service's entry `entry`.
    async fn open_passage(
        &self,
        entry: &str,
        command: &str,
    ) -> Result<opal_model::service::PassageRef, ApiError> {
        let service = boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(entry)
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: entry.to_owned(),
            })?;
        found
            .passage
            .clone()
            .ok_or_else(|| ApiError::InvalidArguments {
                command: command.into(),
                problem: format!("`{entry}` is not a Bible passage"),
            })
    }

    /// `service.set_entry` with another range or translation: the passage
    /// as it will be (its title in the item) and its words.
    async fn changed_passage(
        &self,
        change: &opal_api::SetServiceEntry,
    ) -> Result<ItemFile, ApiError> {
        let mut passage = boxed(|| self.open_passage(&change.entry, "service.set_entry")).await?;
        if let Some(reference) = change.passage_reference.as_deref().map(str::trim) {
            if reference.is_empty() {
                return Err(ApiError::InvalidArguments {
                    command: "service.set_entry".into(),
                    problem: "type a reference, such as John 3:16-21".into(),
                });
            }
            reference.clone_into(&mut passage.reference);
        }
        if let Some(bible) = change.passage_bible.as_deref().map(str::trim)
            && !bible.is_empty()
        {
            bible.clone_into(&mut passage.bible);
        }
        if let Some(second) = change.second_bible.as_deref().map(str::trim) {
            passage.second_bible =
                (!second.is_empty() && second != passage.bible).then(|| second.to_owned());
        }
        let mut file = boxed(|| {
            self.passage_file(
                &passage.bible,
                &passage.reference,
                passage
                    .verse_layout
                    .as_deref()
                    .and_then(opal_api::VerseLayout::named),
                passage.second_bible.as_deref(),
                Vec::new(),
            )
        })
        .await?;
        file.carried
            .push((change.entry.clone(), boxed(|| self.carry(&passage)).await?));
        Ok(file)
    }

    /// `service.passage_status`: whether the library's Bibles still have the
    /// words a passage keeps.
    async fn passage_status(&self, entry: &str) -> Result<opal_api::PassageStatus, ApiError> {
        let passage = boxed(|| self.open_passage(entry, "service.passage_status")).await?;
        if passage.carried.is_empty() {
            return Ok(opal_api::PassageStatus::default());
        }
        let bibles = boxed(|| self.ask(opal_api::ListBibles {})).await?.bibles;
        let missing = passage
            .carried
            .iter()
            .any(|carried| !bibles.iter().any(|b| b.id == carried.bible));
        if missing {
            return Ok(opal_api::PassageStatus {
                changed: false,
                bible_missing: true,
            });
        }
        let changed = match boxed(|| self.carry(&passage)).await {
            Ok(fresh) => !crate::scripture::same_words(&passage.carried, &fresh),
            Err(_) => false,
        };
        Ok(opal_api::PassageStatus {
            changed,
            bible_missing: false,
        })
    }

    /// `service.save` and `service.save_as`: writes the open service to
    /// `path` (its own file when `None`; a new file titles it after the
    /// file), and returns it as saved.
    async fn save_service_file(
        &self,
        path: Option<&str>,
        without_media: Option<bool>,
    ) -> Result<opal_model::Item, ApiError> {
        let mut service = boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)?;
        let (file, media) = match path.map(str::trim) {
            Some("") => {
                return Err(ApiError::InvalidArguments {
                    command: "service.save_as".into(),
                    problem: "say where to save the service".into(),
                });
            }
            Some(path) => {
                // Saved as a new file: named after it. (Save keeps the
                // title, which Service properties may have changed.)
                let path = std::path::PathBuf::from(path);
                if let Some(title) = crate::service_name::title_of(&path) {
                    service.title = title;
                }
                (path, without_media.unwrap_or(false))
            }
            None => {
                let kept = boxed(|| self.read(State::service_file)).await?;
                let Some((path, media)) = kept else {
                    return Err(ApiError::InvalidArguments {
                        command: "service.save".into(),
                        problem: "the service has no file yet: save it with service.save_as".into(),
                    });
                };
                (std::path::PathBuf::from(path), media)
            }
        };
        let settings = boxed(|| self.read(State::settings)).await?;
        let (reply, response) = oneshot::channel();
        self.library
            .send(Job::SaveServiceFile {
                service: Box::new(service.clone()),
                path: file,
                without_media: media,
                style: crate::scripture::VerseStyle::of(&settings.defaults),
                level: crate::library::model_level(settings.theme_level),
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        response.await.map_err(|_| ApiError::CoreStopped)??;
        Ok(service)
    }

    /// Fetches what the service commands need: the item going live from an
    /// entry, a service to open, an item to add, or the service as saved.
    #[allow(clippy::too_many_lines, reason = "one arm for each service command")]
    async fn service_preflight(
        &self,
        command: &Command,
    ) -> Result<Option<Arc<ItemFile>>, ApiError> {
        match command {
            Command::GoToEntry(opal_api::GoToEntry { entry }) => {
                let (file, themes, _) =
                    boxed(|| self.entry_file(entry, "live.go_to_entry")).await?;
                let mut file = boxed(|| self.with_context(file, Some(themes))).await?;
                // A loop that shows the next item after its rounds has it
                // ready.
                if file
                    .looping
                    .as_ref()
                    .is_some_and(|looping| looping.then == opal_model::loops::RepeatThen::Next)
                {
                    let next = boxed(|| self.next_after_loop(entry)).await;
                    if let Some(looping) = &mut file.looping {
                        looping.next = next;
                    }
                }
                Ok(Some(Arc::new(boxed(|| self.open_show(file)).await?)))
            }
            Command::OpenService(opal_api::OpenService { path }) => {
                Ok(Some(Arc::new(boxed(|| self.opened_service(path)).await?)))
            }
            // Several items reach the state as the members of the first.
            Command::AddToService(opal_api::AddToService { item, others, .. }) => {
                let mut files = Vec::with_capacity(others.len() + 1);
                for item in std::iter::once(item).chain(others.iter()) {
                    let found = boxed(|| self.library_item(item)).await?;
                    if matches!(
                        found.kind(),
                        opal_model::Kind::Service
                            | opal_model::Kind::Theme
                            | opal_model::Kind::Style
                    ) {
                        return Err(ApiError::InvalidArguments {
                            command: "service.add".into(),
                            problem: format!("a {} can't be added to a service", found.kind()),
                        });
                    }
                    files.push(bare_file(found));
                }
                let mut file = files[0].clone();
                if !others.is_empty() {
                    file.members = files;
                }
                Ok(Some(Arc::new(file)))
            }
            // A theme chosen must be one of the library's themes.
            Command::SetServiceTheme(opal_api::SetServiceTheme { theme, .. }) => {
                if let Some(theme) = theme.as_deref().filter(|d| !d.trim().is_empty()) {
                    boxed(|| self.check_theme(theme.trim(), "service.set_theme")).await?;
                }
                Ok(None)
            }
            Command::SetServiceEntry(change) => {
                if let Some(theme) = change.theme.as_deref().filter(|d| !d.trim().is_empty()) {
                    boxed(|| self.check_entry_themed(&change.entry)).await?;
                    boxed(|| self.check_theme(theme.trim(), "service.set_entry")).await?;
                }
                // Another range or translation: its words from the Bible.
                if change.passage_reference.is_some()
                    || change.passage_bible.is_some()
                    || change.second_bible.is_some()
                {
                    return Ok(Some(Arc::new(
                        boxed(|| self.changed_passage(change)).await?,
                    )));
                }
                Ok(None)
            }
            Command::RefreshPassage(opal_api::RefreshPassage { entry }) => Ok(Some(Arc::new(
                boxed(|| self.refreshed_passage(entry)).await?,
            ))),
            // The picture, video or live feed, for the state to read its
            // file or device from.
            Command::SetEntryBackground(opal_api::SetEntryBackground { entry, item }) => {
                boxed(|| self.check_entry_background(entry)).await?;
                let details = boxed(|| self.item_details(item.clone()))
                    .await
                    .ok_or_else(|| ApiError::ItemNotFound { id: item.clone() })?;
                let bytes =
                    serde_json::to_vec(&details.item).map_err(|error| ApiError::Internal {
                        problem: format!("an item did not serialise: {error}"),
                    })?;
                let read = opal_model::Item::from_slice(&bytes)
                    .map_err(|error| ApiError::Internal {
                        problem: format!("an item did not read back: {error}"),
                    })?
                    .item;
                Ok(Some(Arc::new(bare_file(read))))
            }
            Command::SaveServiceAs(opal_api::SaveServiceAs {
                path,
                without_media,
            }) => Ok(Some(Arc::new(bare_file(
                boxed(|| self.save_service_file(Some(path), Some(*without_media))).await?,
            )))),
            Command::SaveService(_) => Ok(Some(Arc::new(bare_file(
                boxed(|| self.save_service_file(None, None)).await?,
            )))),
            _ => Ok(None),
        }
    }

    /// A service entry's item (or passage) as it would go live, with the
    /// service's themes and the entry itself.
    async fn entry_file(
        &self,
        entry: &str,
        command: &str,
    ) -> Result<
        (
            ItemFile,
            opal_model::theme::LibraryThemes,
            opal_model::service::ServiceEntry,
        ),
        ApiError,
    > {
        let service = boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(entry)
            .cloned()
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: entry.to_owned(),
            })?;
        if found.is_heading() {
            return Err(ApiError::InvalidArguments {
                command: command.into(),
                problem: format!("`{entry}` is a heading, which shows nothing"),
            });
        }
        // A passage is read from its Bible; anything else from the library,
        // or else the service's own copy.
        let passage = found.passage.as_ref().filter(|_| found.is_passage());
        let mut file = if let Some(looped) = found.loop_content() {
            // A loop only in this service.
            let source = crate::loops::LoopSource {
                entry: Some(found.id.clone()),
                item: None,
                fingerprint: loop_fingerprint(&found, None),
            };
            let looped = looped.clone();
            let title = found.shown_title().to_owned();
            let file =
                boxed(|| self.loop_file(&looped, title, &content.themes, &found, source)).await?;
            return Ok((file, content.themes.clone(), found));
        } else if found.is_loop() {
            return Err(ApiError::ItemHasNoSlides {
                kind: "loop".into(),
            });
        } else if let Some(passage) = passage {
            boxed(|| {
                self.passage_file(
                    &passage.bible,
                    &passage.reference,
                    passage
                        .verse_layout
                        .as_deref()
                        .and_then(opal_api::VerseLayout::named),
                    passage.second_bible.as_deref(),
                    passage.carried.clone(),
                )
            })
            .await?
        } else if let Some(mut file) = boxed(|| self.library_file(found.item)).await {
            // Words of its own for this service, with the library item's
            // styles and theme around them.
            if found.use_snapshot
                && let Some(own) = found.snapshot_item()
            {
                file.item = own;
            }
            file
        } else {
            let item = found
                .snapshot_item()
                .ok_or_else(|| ApiError::ItemNotFound {
                    id: found.item.map_or_else(String::new, |id| id.to_string()),
                })?;
            bare_file(item)
        };
        // A library loop (or the service's own copy of one).
        if let opal_model::Body::Loop {
            content: looped, ..
        } = &file.item.body
        {
            let looped = looped.clone();
            let source = crate::loops::LoopSource {
                entry: Some(found.id.clone()),
                item: found.item,
                fingerprint: loop_fingerprint(&found, Some(&file.item)),
            };
            let title = found.shown_title().to_owned();
            let file =
                boxed(|| self.loop_file(&looped, title, &content.themes, &found, source)).await?;
            return Ok((file, content.themes.clone(), found));
        }
        apply_entry(&mut file, &found);
        Ok((file, content.themes.clone(), found))
    }

    /// Hands each loop showing in Live or Preview that has changed since it
    /// was shown (its library copy saved, or the service's copy edited) to
    /// the state, to show from its next round.
    async fn follow_loops(&self) -> Result<(), ApiError> {
        let sources = boxed(|| self.read(State::loop_sources)).await?;
        for (preview, source) in [false, true].into_iter().zip(sources) {
            let Some(source) = source else {
                continue;
            };
            if boxed(|| self.loop_fingerprint_now(&source)).await.as_ref()
                == Some(&source.fingerprint)
            {
                continue;
            }
            let file = match (&source.entry, source.item) {
                (Some(entry), _) => boxed(|| self.entry_file(entry, "live.go_to_entry"))
                    .await
                    .map(|(file, ..)| file),
                (None, Some(id)) => match boxed(|| self.library_file(Some(id))).await {
                    Some(file) => boxed(|| self.expand_loop(file)).await,
                    None => continue,
                },
                (None, None) => continue,
            };
            // A loop that can no longer show keeps playing as it was.
            let Ok(file) = file else {
                continue;
            };
            let (reply, done) = oneshot::channel();
            self.requests
                .send(Message::LoopChanged {
                    preview,
                    file: Box::new(file),
                    reply,
                })
                .await
                .map_err(|_| ApiError::CoreStopped)?;
            done.await.map_err(|_| ApiError::CoreStopped)?;
        }
        Ok(())
    }

    /// What the loop `source` names is now (see [`loop_fingerprint`]), or
    /// `None` when it is gone.
    async fn loop_fingerprint_now(&self, source: &crate::loops::LoopSource) -> Option<String> {
        if let Some(entry) = &source.entry {
            let service = boxed(|| self.read(State::open_service)).await.ok()??;
            let found = service.body.service()?.entry(entry)?.clone();
            if found.loop_content().is_some() {
                return Some(loop_fingerprint(&found, None));
            }
            let mut file = boxed(|| self.library_file(found.item)).await;
            if let (Some(file), true) = (&mut file, found.use_snapshot)
                && let Some(own) = found.snapshot_item()
            {
                file.item = own;
            }
            let item = file
                .map(|file| file.item)
                .or_else(|| found.snapshot_item())?;
            return Some(loop_fingerprint(&found, Some(&item)));
        }
        let file = boxed(|| self.library_file(source.item)).await?;
        Some(file.item.to_canonical_string())
    }

    /// For a loop going live from service entry `entry` that shows the
    /// next service item when its rounds are done: that item, ready to go
    /// live then. Headings are passed over.
    async fn next_after_loop(&self, entry: &str) -> Option<(String, Box<ItemFile>)> {
        let service = boxed(|| self.read(State::open_service)).await.ok()??;
        let content = service.body.service()?;
        let at = content.position(entry)?;
        let next = content.entries[at + 1..]
            .iter()
            .find(|e| !e.is_heading())?
            .id
            .clone();
        let (file, themes, _) = boxed(|| self.entry_file(&next, "live.go_to_entry"))
            .await
            .ok()?;
        let file = boxed(|| self.with_context(file, Some(themes))).await.ok()?;
        let file = boxed(|| self.open_show(file)).await.ok()?;
        Some((next, Box::new(file)))
    }

    /// A loop's items as one item that shows them one after another, each
    /// for its own time and with its own transition (the loop's Default
    /// where it has none). Items the library no longer has, and items that
    /// can't be in a loop, are left out. `entry` is the service entry
    /// showing it, if one is: its theme goes for the loop's custom slides.
    async fn loop_file(
        &self,
        looped: &opal_model::loops::LoopContent,
        title: String,
        themes: &opal_model::theme::LibraryThemes,
        entry: &opal_model::service::ServiceEntry,
        source: crate::loops::LoopSource,
    ) -> Result<ItemFile, ApiError> {
        let looks = opal_model::service::ServiceEntry {
            theme: entry.theme.clone(),
            ..opal_model::service::ServiceEntry::default()
        };
        let mut members = Vec::new();
        let mut slots = Vec::new();
        for shown in &looped.items {
            let Some(mut file) = boxed(|| self.library_file(Some(shown.item))).await else {
                eprintln!(
                    "[opal-core] a loop left out “{}”: the library no longer has it",
                    shown.title
                );
                continue;
            };
            // Custom slides changed for this service only.
            if let Some(own) = shown
                .own_item()
                .filter(|own| own.kind() == opal_model::Kind::Slides)
            {
                file.item = own;
            }
            if !opal_model::loops::can_be_in_loop(&file.item) {
                continue;
            }
            if shown.sound == Some(false)
                && let opal_model::Body::Media { content, .. } = &mut file.item.body
            {
                content.volume = Some(0.0);
            }
            apply_entry(&mut file, &looks);
            file.transition = looped.transition_of(shown).cloned();
            let mut file = boxed(|| self.with_context(file, Some(themes.clone()))).await?;
            // A presentation in a loop never shows in its own app, which
            // can't take turns with the others: as pictures instead, unless
            // Opal draws it. Only its chosen pages show.
            if let opal_model::Body::Presentation { content, .. } = &mut file.item.body {
                if content.shown() == opal_model::presentation::PresentationShow::Live {
                    content.show = Some(opal_model::presentation::PresentationShow::Images);
                }
                match boxed(|| self.open_show(file)).await {
                    Ok(pictured) => file = pictured,
                    Err(error) => {
                        eprintln!("[opal-core] a loop left out “{}”: {error}", shown.title);
                        continue;
                    }
                }
                if let Some(pictures) = &mut file.pictures {
                    keep_pages(pictures, shown.pages.as_deref());
                    if pictures.pages.is_empty() {
                        continue;
                    }
                }
            }
            slots.push(crate::loops::LoopSlot {
                id: shown.id.clone(),
                time: slot_time(&file.item, looped, shown),
                ends_loop: shown.ends_loop && file.item.kind() == opal_model::Kind::Countdown,
            });
            members.push(file);
        }
        if members.is_empty() {
            // A new loop, not filled in yet: Preview shows it as it is
            // (its title, no slides); it can't go live.
            if looped.items.is_empty() {
                return Ok(bare_file(opal_model::Item::new(
                    opal_model::ItemId::generate(),
                    title,
                    opal_model::Body::Loop {
                        core: opal_model::Extra::new(),
                        content: looped.clone(),
                    },
                )));
            }
            return Err(ApiError::ItemHasNoSlides {
                kind: "loop".into(),
            });
        }
        let item = opal_model::Item::new(
            opal_model::ItemId::generate(),
            title,
            opal_model::Body::Slides {
                core: opal_model::Extra::new(),
                content: opal_model::LyricContent::default(),
            },
        );
        Ok(ItemFile {
            path: "loop".into(),
            members,
            looping: Some(Box::new(crate::loops::LoopFile {
                slots,
                rounds: looped.repeat.rounds(),
                then: looped.repeat.then(),
                source,
                next: None,
            })),
            ..bare_file(item)
        })
    }

    /// `file` as it shows: a library loop becomes its items (see
    /// [`CoreHandle::loop_file`]); anything else is as it is.
    async fn expand_loop(&self, file: ItemFile) -> Result<ItemFile, ApiError> {
        let opal_model::Body::Loop { content, .. } = &file.item.body else {
            return Ok(file);
        };
        let source = crate::loops::LoopSource {
            entry: None,
            item: Some(file.item.id),
            fingerprint: file.item.to_canonical_string(),
        };
        let content = content.clone();
        let title = file.item.title.clone();
        let themes = opal_model::theme::LibraryThemes::default();
        let entry = opal_model::service::ServiceEntry::default();
        boxed(|| self.loop_file(&content, title, &themes, &entry, source)).await
    }

    /// `service.entry_item`: the song or custom slides an entry shows, its
    /// own words when it has them.
    async fn entry_item(&self, entry: &str) -> Result<opal_api::ItemDetails, ApiError> {
        let command = "service.entry_item";
        let service = boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(entry)
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: entry.to_owned(),
            })?;
        // A loop only in this service, as an item.
        if let Some(details) = Self::service_loop_details(found) {
            return Ok(details);
        }
        let id = found
            .item
            .filter(|_| !(found.is_heading() || found.is_passage()))
            .ok_or_else(|| ApiError::InvalidArguments {
                command: command.into(),
                problem: format!(
                    "`{entry}` is not a song, custom slides or a loop, which can be changed for \
                     this service"
                ),
            })?;
        let mut details = boxed(|| self.item_details(id.to_string()))
            .await
            .ok_or_else(|| ApiError::ItemNotFound { id: id.to_string() })?;
        if found.use_snapshot
            && let Some(own) = &found.snapshot
        {
            details.item = own.clone();
        }
        Ok(details)
    }

    /// `service.entry_slides`.
    async fn entry_slides(&self, entry: &str) -> Result<opal_api::EntrySlides, ApiError> {
        let (mut file, themes, found) =
            boxed(|| self.entry_file(entry, "service.entry_slides")).await?;
        // A presentation's slides are its pictures, made now if they
        // haven't been (a PDF's pages aren't kept with the item).
        if file.pictures.is_none() && file.item.kind() == opal_model::Kind::Presentation {
            file = boxed(|| self.pictures_for_preview(file)).await?;
        }
        // A passage's verses go together as its theme fits them.
        if crate::scripture::needs_fitting(&file.item) {
            file = boxed(|| self.with_context(file, Some(themes))).await?;
        }
        let languages = (!found.languages.is_empty())
            .then(|| found.languages.iter().map(ToString::to_string).collect());
        let variation = found.variation.as_ref().map(ToString::to_string);
        let slides = crate::items::ItemSlides::resolve(&file, variation, languages)?;
        // Words that don't fit flow onto more slides, as they will live.
        let slides = boxed(|| self.read(move |state| state.shown(slides))).await?;
        Ok(opal_api::EntrySlides {
            raised: slides.raised(),
            notes: slides.notes().to_vec(),
            notes_marks: slides.notes_marks().to_vec(),
            slides: slides.texts,
            sections: slides.info.sections,
        })
    }

    /// This computer's theme level.
    async fn theme_level(&self) -> Result<opal_model::theme::ThemeLevel, ApiError> {
        let settings = boxed(|| self.read(State::settings)).await?;
        Ok(crate::library::model_level(settings.theme_level))
    }

    /// The theme a service entry is shown with, and why
    /// (`service.entry_theme`).
    async fn entry_theme(&self, entry: &str) -> Result<opal_api::ItemTheme, ApiError> {
        use opal_model::theme::ThemeSource;
        let (file, themes, _) = boxed(|| self.entry_file(entry, "service.entry_theme")).await?;
        let level = boxed(|| self.theme_level()).await?;
        // A loop's items each have their own theme.
        if !file.members.is_empty() {
            return crate::library::theme_answer(None, ThemeSource::Builtin, level, &[]);
        }
        let mut inputs = file.inputs.clone();
        inputs.service = Some(themes);
        let (reply, context) = oneshot::channel();
        self.library
            .send(Job::LiveContext {
                item: Box::new(file.item),
                outputs: Vec::new(),
                inputs,
                level,
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        let context = context.await.map_err(|_| ApiError::CoreStopped)?;
        let source = context
            .theme
            .as_ref()
            .map_or(ThemeSource::Builtin, |theme| theme.source);
        crate::library::theme_answer(
            context.theme.as_ref().map(|theme| &theme.item),
            source,
            level,
            &context.missing,
        )
    }

    /// Before a song or custom slides in the open service is saved (or an
    /// earlier version made current): the item as it is now, which the
    /// service keeps when saving doesn't update it, or when an entry's
    /// arrangement changes. `None` when the service doesn't use it.
    async fn service_copy(
        &self,
        command: &Command,
    ) -> Option<(opal_model::ItemId, serde_json::Value)> {
        let id = match command {
            Command::SaveItem(opal_api::SaveItem { item }) => item.get("id")?.as_str()?,
            Command::MakeVersionCurrent(opal_api::MakeVersionCurrent { id, .. }) => id.as_str(),
            _ => return None,
        };
        let id = opal_model::ItemId::parse(id).ok()?;
        let service = boxed(|| self.read(State::open_service)).await.ok()??;
        let uses = service.body.service()?.entries.iter().any(|entry| {
            entry.item == Some(id) && !entry.own_copy && !(entry.is_heading() || entry.is_passage())
        });
        if !uses {
            return None;
        }
        let details = boxed(|| self.item_details(id.to_string())).await?;
        matches!(details.info.kind.as_str(), "song" | "slides" | "loop")
            .then_some((id, details.item))
    }

    /// After a library change: for each song or custom slides changed,
    /// the open service keeps its copy (`kept`) or takes the new words,
    /// and Preview and Live show the new words when the settings say the
    /// service follows edits.
    async fn after_edits(
        &self,
        receipt: &Receipt,
        kept: Option<(opal_model::ItemId, serde_json::Value)>,
    ) -> Result<(), ApiError> {
        let changed: Vec<opal_model::ItemId> = receipt
            .events
            .iter()
            .filter_map(|event| match event {
                opal_api::Event::LibraryItemChanged { id, kind, .. }
                    if kind == "song" || kind == "slides" || kind == "loop" =>
                {
                    opal_model::ItemId::parse(id).ok()
                }
                _ => None,
            })
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        let defaults = boxed(|| self.read(State::settings)).await?.defaults;
        for id in changed {
            let before = kept
                .as_ref()
                .filter(|(kept, _)| *kept == id)
                .map(|(_, item)| item.clone());
            let follow = defaults.update_service_on_edit;
            if before.is_some() || follow {
                let after = if follow && before.is_some() {
                    boxed(|| self.item_details(id.to_string()))
                        .await
                        .map(|details| details.item)
                } else {
                    None
                };
                let (reply, receipt) = oneshot::channel();
                self.requests
                    .send(Message::ItemEdited {
                        id,
                        before,
                        after,
                        follow,
                        reply,
                    })
                    .await
                    .map_err(|_| ApiError::CoreStopped)?;
                receipt.await.map_err(|_| ApiError::CoreStopped)?;
            }
            if defaults.update_service_on_edit {
                boxed(|| self.reword_decks(id, &defaults)).await?;
            }
        }
        Ok(())
    }

    /// Shows the new words of item `id` in Live and Preview, where they
    /// show it, staying on the same slides.
    async fn reword_decks(
        &self,
        id: opal_model::ItemId,
        defaults: &opal_api::ItemDefaults,
    ) -> Result<(), ApiError> {
        for preview in [false, true] {
            let shown = if preview {
                self.preview_item.borrow().clone()
            } else {
                self.live_item.borrow().clone()
            };
            let Some(before) = shown.filter(|shown| shown.item.id == id) else {
                continue;
            };
            let id = id.to_string();
            let Ok(mut item) = boxed(|| self.library_item(&id)).await else {
                continue;
            };
            // A service entry's own theme stays; otherwise the item's,
            // as saved, is chosen again.
            let entry_theme = before.inputs.entry.is_some() || before.inputs.chosen.is_some();
            if entry_theme {
                item.theme.clone_from(&before.item.theme);
            }
            let Some(mut after) = before.with_item(item, defaults) else {
                continue;
            };
            if !entry_theme && after.item.theme != before.item.theme {
                let level = boxed(|| self.theme_level()).await?;
                after = boxed(|| self.rethemeed(&after, level)).await;
            }
            let (reply, receipt) = oneshot::channel();
            self.requests
                .send(Message::Reword {
                    preview,
                    before,
                    after: Box::new(after),
                    reply,
                })
                .await
                .map_err(|_| ApiError::CoreStopped)?;
            receipt.await.map_err(|_| ApiError::CoreStopped)?;
        }
        Ok(())
    }

    /// `preview.set_theme` and `live.set_theme`: shows what Preview (or
    /// Live) holds with `theme` for now, on the same slide; `None` goes
    /// back to the theme the rule picks.
    async fn set_shown_theme(
        &self,
        preview: bool,
        theme: Option<&str>,
        command: &str,
    ) -> Result<Receipt, ApiError> {
        let theme = theme.map(str::trim).filter(|d| !d.is_empty());
        let chosen = match theme {
            Some(theme) => {
                boxed(|| self.check_theme(theme, command)).await?;
                Some(theme.parse::<opal_model::ItemId>().map_err(|_| {
                    ApiError::InvalidArguments {
                        command: command.into(),
                        problem: format!("{theme} is not an item id"),
                    }
                })?)
            }
            None => None,
        };
        let shown = if preview {
            self.preview_item.borrow().clone()
        } else {
            self.live_item.borrow().clone()
        };
        let before = shown.ok_or(ApiError::NoSlides)?;
        // Pictures, videos, web pages, feeds and presentations made in
        // other apps show as they are.
        if chosen.is_some() && !before.themed() {
            return Err(ApiError::ItemHasNoTheme {
                kind: before.item.kind().to_string(),
            });
        }
        let mut changed = (*before).clone();
        changed.inputs.chosen = chosen;
        let level = boxed(|| self.theme_level()).await?;
        let after = boxed(|| self.rethemeed(&changed, level)).await;
        let (reply, receipt) = oneshot::channel();
        self.requests
            .send(Message::Retheme {
                preview,
                before,
                after: Box::new(after),
                reply,
            })
            .await
            .map_err(|_| ApiError::CoreStopped)?;
        receipt.await.map_err(|_| ApiError::CoreStopped)
    }

    /// `preview.set_background` and `live.set_background`: shows what
    /// Preview (or Live) holds over the picture, video or live feed `item`
    /// for now, on the same slide. Neither the library's item nor a
    /// service entry changes.
    async fn set_shown_background(
        &self,
        preview: bool,
        item: &str,
        command: &str,
    ) -> Result<Receipt, ApiError> {
        let shown = if preview {
            self.preview_item.borrow().clone()
        } else {
            self.live_item.borrow().clone()
        };
        let before = shown.ok_or(ApiError::NoSlides)?;
        // Pictures, videos, web pages, feeds, presentations made in other
        // apps and loops show as they are.
        if !before.takes_background() {
            return Err(ApiError::ItemHasNoTheme {
                kind: before.item.kind().to_string(),
            });
        }
        let details = boxed(|| self.item_details(item.to_owned()))
            .await
            .ok_or_else(|| ApiError::ItemNotFound {
                id: item.to_owned(),
            })?;
        let bytes = serde_json::to_vec(&details.item).map_err(|error| ApiError::Internal {
            problem: format!("an item did not serialise: {error}"),
        })?;
        let media = opal_model::Item::from_slice(&bytes)
            .map_err(|error| ApiError::Internal {
                problem: format!("an item did not read back: {error}"),
            })?
            .item;
        let (change, _) = crate::state::dropped_background(command, &media)?;
        let mut after = crate::items::ItemSlides::clone(&before);
        crate::state::put_background(&mut after.item.theme, change);
        // Kept as chosen (with how the one before filled the screen), to go
        // live with it from Preview.
        after.inputs.background = after
            .item
            .theme
            .as_ref()
            .and_then(|theme| theme.overrides.background.clone())
            .map(Box::new);
        let (reply, receipt) = oneshot::channel();
        self.requests
            .send(Message::Retheme {
                preview,
                before,
                after: Box::new(after),
                reply,
            })
            .await
            .map_err(|_| ApiError::CoreStopped)?;
        receipt.await.map_err(|_| ApiError::CoreStopped)
    }

    /// The outputs opened, closed or changed shape: the words in Preview
    /// and Live flow again so their slides fit every output, staying on
    /// the same slide where it still exists. Nothing changes when they
    /// fit as they are.
    ///
    /// # Errors
    ///
    /// When the core has stopped.
    pub async fn outputs_changed(&self) -> Result<(), ApiError> {
        for preview in [false, true] {
            let shown = if preview {
                self.preview_item.borrow().clone()
            } else {
                self.live_item.borrow().clone()
            };
            let Some(before) = shown.filter(|item| item.item.body.lyrics().is_some()) else {
                continue;
            };
            let after = (*before).clone();
            let (reply, receipt) = oneshot::channel();
            self.requests
                .send(Message::Reword {
                    preview,
                    before,
                    after: Box::new(after),
                    reply,
                })
                .await
                .map_err(|_| ApiError::CoreStopped)?;
            receipt.await.map_err(|_| ApiError::CoreStopped)?;
        }
        Ok(())
    }

    /// Shows Live's and Preview's items with the themes the theme level
    /// now picks, staying on the same slides.
    async fn retheme_decks(&self) -> Result<(), ApiError> {
        let level = boxed(|| self.theme_level()).await?;
        for preview in [false, true] {
            let shown = if preview {
                self.preview_item.borrow().clone()
            } else {
                self.live_item.borrow().clone()
            };
            let Some(before) = shown else {
                continue;
            };
            let after = boxed(|| self.rethemeed(&before, level)).await;
            let (reply, receipt) = oneshot::channel();
            self.requests
                .send(Message::Retheme {
                    preview,
                    before,
                    after: Box::new(after),
                    reply,
                })
                .await
                .map_err(|_| ApiError::CoreStopped)?;
            receipt.await.map_err(|_| ApiError::CoreStopped)?;
        }
        Ok(())
    }

    /// Shows Preview's and Live's entries with the background the service
    /// now gives them (one dropped on them, or the item's own again once
    /// that is undone), on the same slide.
    async fn follow_entry_backgrounds(&self) -> Result<(), ApiError> {
        let (service, (preview_entry, live_entry)) =
            boxed(|| self.read(|state| (state.open_service(), state.shown_entries()))).await?;
        let Some(service) = service else {
            return Ok(());
        };
        let Some(content) = service.body.service() else {
            return Ok(());
        };
        for (preview, entry) in [(false, live_entry), (true, preview_entry)] {
            let Some(found) = entry.as_deref().and_then(|entry| content.entry(entry)) else {
                continue;
            };
            let shown = if preview {
                self.preview_item.borrow().clone()
            } else {
                self.live_item.borrow().clone()
            };
            let Some(before) = shown.filter(|shown| shown.members.is_empty()) else {
                continue;
            };
            let now = before
                .item
                .theme
                .as_ref()
                .and_then(|theme| theme.overrides.background.clone());
            let chosen = found
                .theme
                .as_ref()
                .and_then(|theme| theme.overrides.background.clone());
            let wanted = match chosen {
                Some(chosen) => Some(chosen),
                None if now.is_none() => continue,
                // The item's own background again.
                None if found.is_passage() => None,
                None => {
                    let own = if found.use_snapshot {
                        found.snapshot_item()
                    } else {
                        boxed(|| self.library_file(found.item))
                            .await
                            .map(|file| file.item)
                    };
                    own.and_then(|item| item.theme)
                        .and_then(|theme| theme.overrides.background)
                }
            };
            if wanted == now {
                continue;
            }
            let mut after = crate::items::ItemSlides::clone(&before);
            after
                .item
                .theme
                .get_or_insert_with(opal_model::ThemeRef::default)
                .overrides
                .background = wanted;
            let (reply, receipt) = oneshot::channel();
            self.requests
                .send(Message::Retheme {
                    preview,
                    before,
                    after: Box::new(after),
                    reply,
                })
                .await
                .map_err(|_| ApiError::CoreStopped)?;
            receipt.await.map_err(|_| ApiError::CoreStopped)?;
        }
        Ok(())
    }

    /// `slides` with the theme the rule picks at `level`: for a looping
    /// set, each of its items'. Pictures and presentations shown in their
    /// own app have no theme, and keep none.
    async fn rethemeed(
        &self,
        slides: &crate::items::ItemSlides,
        level: opal_model::theme::ThemeLevel,
    ) -> crate::items::ItemSlides {
        let mut after = slides.clone();
        if !slides.members.is_empty() {
            let mut members = Vec::new();
            for member in &slides.members {
                members.push(Arc::new(boxed(|| self.rethemeed(member, level)).await));
            }
            after.members = members;
            return after;
        }
        if slides.pictures.is_some() || slides.info.shown_in.is_some() {
            return after;
        }
        let (reply, context) = oneshot::channel();
        let sent = self.library.send(Job::LiveContext {
            item: Box::new(slides.item.clone()),
            outputs: Vec::new(),
            inputs: slides.inputs.clone(),
            level,
            reply,
        });
        let Some(context) = (match sent {
            Ok(()) => context.await.ok(),
            Err(_) => None,
        }) else {
            return after;
        };
        // No library open: the theme it was shown with stays.
        if context.theme.is_none() && context.styles.is_empty() {
            return after;
        }
        after.theme = context.theme;
        after.root = context.root;
        // A picture, video, page or feed names no theme.
        let named = !matches!(
            slides.item.body,
            opal_model::Body::Media { .. }
                | opal_model::Body::Web { .. }
                | opal_model::Body::Camera { .. }
        );
        if named {
            after.info.theme = after.theme.as_ref().map(|d| d.item.title.clone());
        }
        after
    }

    /// Asks the library lane directly (not through [`Self::query`], which
    /// some of these helpers are called from).
    async fn lane_query(&self, query: Query) -> Result<QueryResponse, ApiError> {
        let (reply, response) = oneshot::channel();
        self.library
            .send(Job::Query { query, reply })
            .map_err(|_| ApiError::CoreStopped)?;
        response.await.map_err(|_| ApiError::CoreStopped)?
    }

    /// A library item's details, if the library has it.
    async fn item_details(&self, id: String) -> Option<opal_api::ItemDetails> {
        match boxed(|| self.lane_query(GetItem { id }.into())).await {
            Ok(QueryResponse::GetItem(details)) => Some(details),
            _ => None,
        }
    }

    /// The open service, with each entry's item kind from the library, and
    /// what is wrong with any entry the library can't show as planned.
    async fn service_state(&self) -> Result<opal_api::ServiceState, ApiError> {
        let mut state = boxed(|| self.read(State::service_state)).await?;
        let Some(service) = &mut state.service else {
            return Ok(state);
        };
        // Without a library, nothing can be found, so nothing is said.
        let root = match boxed(|| self.lane_query(opal_api::GetLibraryState {}.into())).await {
            Ok(QueryResponse::GetLibraryState(library)) => {
                library.library.map(|l| std::path::PathBuf::from(l.root))
            }
            _ => None,
        };
        let bibles: Option<Vec<String>> =
            if root.is_some() && service.entries.iter().any(|e| e.passage.is_some()) {
                match boxed(|| self.lane_query(opal_api::ListBibles {}.into())).await {
                    Ok(QueryResponse::ListBibles(list)) => {
                        Some(list.bibles.into_iter().map(|b| b.id).collect())
                    }
                    _ => None,
                }
            } else {
                None
            };
        // The stored files of pictures, videos, sounds and presentations,
        // to look for together: (entry, file).
        let mut files = Vec::new();
        for (at, entry) in service.entries.iter_mut().enumerate() {
            if let Some(id) = entry.item.clone() {
                match boxed(|| self.lane_query(GetItem { id }.into())).await {
                    Ok(QueryResponse::GetItem(details)) => {
                        let media = details
                            .item
                            .pointer("/content/type")
                            .and_then(|t| t.as_str());
                        entry.plays = details.info.kind == "media"
                            && matches!(media, Some("video" | "audio"));
                        // An entry showing a title other than its item's
                        // (its own, or the item's from before it was
                        // renamed in the library) says what the item is
                        // called now.
                        if entry.kind == "item" {
                            entry.original_title = (entry.title != details.info.title)
                                .then(|| details.info.title.clone());
                        }
                        name_arrangement(entry, &details.item);
                        if details.info.problem.is_some() {
                            entry.problem = Some(entry_problem(EntryTrouble::Unreadable));
                        } else if matches!(details.info.kind.as_str(), "media" | "presentation")
                            && let Ok(asset) = serde_json::from_value::<opal_model::AssetRef>(
                                details.item["content"]["asset"].clone(),
                            )
                        {
                            files.push((at, asset));
                        }
                        (entry.item_type, entry.item_kind) = item_kinds(&details);
                    }
                    Err(ApiError::ItemNotFound { .. }) => {
                        entry.problem = Some(entry_problem(EntryTrouble::ItemMissing));
                    }
                    Err(ApiError::NoLibrary) => {}
                    _ => entry.problem = Some(entry_problem(EntryTrouble::Unreadable)),
                }
            }
            if entry.problem.is_none()
                && let (Some(passage), Some(bibles)) = (&entry.passage, &bibles)
                && !bibles.contains(&passage.bible)
            {
                entry.problem = Some(entry_problem(EntryTrouble::BibleMissing(
                    passage.bible.clone(),
                )));
            }
            if entry.problem.is_none()
                && root.is_some()
                && let Some(theme) = entry.theme.clone()
                && matches!(
                    boxed(|| self.lane_query(GetItem { id: theme }.into())).await,
                    Err(ApiError::ItemNotFound { .. })
                )
            {
                entry.problem = Some(entry_problem(EntryTrouble::ThemeMissing));
            }
        }
        if let Some(root) = root
            && !files.is_empty()
        {
            let missing = self
                .runtime
                .spawn_blocking(move || {
                    files
                        .into_iter()
                        .filter(|(_, asset)| {
                            opal_library::asset_path(&root, asset).is_none_or(|p| !p.is_file())
                        })
                        .map(|(at, _)| at)
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
            for at in missing {
                if let Some(entry) = service.entries.get_mut(at) {
                    entry.problem = Some(entry_problem(EntryTrouble::FileMissing));
                }
            }
        }
        boxed(|| self.fill_loops(&mut service.entries)).await;
        Ok(state)
    }

    /// `service.export_order`: the open service's running order as a PDF
    /// file at `path`, with each item's words if `words`.
    /// Writes the user guide's pages and has the files port show the one
    /// about `topic` (the contents when there is none).
    async fn open_user_guide(&self, topic: Option<&str>, in_browser: bool) -> Result<(), ApiError> {
        let topic = topic.map(str::trim).filter(|topic| !topic.is_empty());
        if let Some(topic) = topic
            && opal_guide::page(topic).is_none()
        {
            return Err(ApiError::InvalidArguments {
                command: "app.open_user_guide".into(),
                problem: format!(
                    "there is no page called `{topic}`; the pages are {}",
                    opal_guide::topics().join(", ")
                ),
            });
        }
        let dir = self
            .user_guide_dir
            .clone()
            .ok_or_else(|| ApiError::Internal {
                problem: "this computer has no cache folder to put the user guide in".into(),
            })?;
        let topic = topic.map(str::to_owned);
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                let page = opal_guide::write(&dir, topic.as_deref()).map_err(|error| {
                    ApiError::FileError {
                        path: dir.to_string_lossy().into_owned(),
                        problem: error.to_string(),
                    }
                })?;
                let shown = if in_browser {
                    port.open(&page)
                } else {
                    port.show_user_guide(&page)
                };
                shown.map_err(|problem| ApiError::FileError {
                    path: page.to_string_lossy().into_owned(),
                    problem,
                })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the user guide task failed: {error}"),
            })?
    }

    /// Asks GitHub for Opal's newest release (off the core's thread), and
    /// whether it is newer than this copy.
    async fn check_for_updates(&self) -> Result<opal_api::UpdateCheck, ApiError> {
        let repository = crate::updates::repository()?;
        let release = self
            .runtime
            .spawn_blocking(move || crate::updates::fetch_latest(&repository))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the update check failed: {error}"),
            })??;
        let current = crate::updates::current_version();
        Ok(opal_api::UpdateCheck {
            current: current.to_owned(),
            newer: crate::updates::is_newer(&release.version, current),
            latest: release.version,
            url: release.url,
        })
    }

    /// Opens the page the newest release can be downloaded from in the
    /// computer's browser.
    /// The crash reports nobody has seen (`app.crash_reports`).
    fn crash_reports(&self) -> opal_api::CrashReports {
        let reports = self.crash_dir.as_deref().map_or_default(opal_crash::unread);
        opal_api::CrashReports {
            reports: reports
                .into_iter()
                .map(|report| opal_api::CrashReport {
                    id: report.id,
                    when: report.when,
                    problem: report.problem,
                    place: report.place,
                    details: report.text,
                })
                .collect(),
        }
    }

    async fn show_crash_report(&self, id: &str) -> Result<(), ApiError> {
        let path = self
            .crash_dir
            .as_deref()
            .and_then(|dir| opal_crash::path_of(dir, id))
            .ok_or_else(|| ApiError::FileError {
                path: id.to_owned(),
                problem: "there is no crash report with that id; list them with app.crash_reports"
                    .into(),
            })?;
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                port.reveal(&path).map_err(|problem| ApiError::FileError {
                    path: path.to_string_lossy().into_owned(),
                    problem,
                })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the file manager task failed: {error}"),
            })?
    }

    async fn open_download_page(&self) -> Result<(), ApiError> {
        let page = crate::updates::repository()?.download_page();
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                port.open_link(&page)
                    .map_err(|problem| ApiError::FileError {
                        path: page,
                        problem,
                    })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the download page task failed: {error}"),
            })?
    }

    /// Shows an item's file in the file manager: the stored file of a
    /// picture, video, sound or presentation, else the item's own file.
    /// Shows library files, by library-relative path, in the file
    /// manager (`library.show_files`).
    async fn show_library_files(&self, paths: &[String]) -> Result<(), ApiError> {
        let root = boxed(|| self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| std::path::PathBuf::from(library.root))
            .ok_or(ApiError::NoLibrary)?;
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            // Only files inside the library.
            let inside = !path.is_empty()
                && std::path::Path::new(path)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)));
            if !inside {
                return Err(ApiError::InvalidArguments {
                    command: "library.show_files".into(),
                    problem: format!("{path:?} is not a file in the library"),
                });
            }
            files.push(root.join(path));
        }
        if files.is_empty() {
            return Err(ApiError::InvalidArguments {
                command: "library.show_files".into(),
                problem: "no files were given".into(),
            });
        }
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                if let Some(gone) = files.iter().find(|path| !path.exists()) {
                    return Err(ApiError::FileError {
                        path: gone.to_string_lossy().into_owned(),
                        problem: "the file isn't there any more; check the library folder".into(),
                    });
                }
                let shown = files[0].to_string_lossy().into_owned();
                port.reveal_all(&files)
                    .map_err(|problem| ApiError::FileError {
                        path: shown,
                        problem,
                    })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the file manager task failed: {error}"),
            })?
    }

    async fn show_in_folder(&self, id: &str, others: &[String]) -> Result<(), ApiError> {
        let root = boxed(|| self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| std::path::PathBuf::from(library.root))
            .ok_or(ApiError::NoLibrary)?;
        let mut files = Vec::with_capacity(others.len() + 1);
        for id in std::iter::once(id).chain(others.iter().map(String::as_str)) {
            let details = boxed(|| self.ask(GetItem { id: id.to_owned() })).await?;
            let asset = matches!(details.info.kind.as_str(), "media" | "presentation")
                .then(|| {
                    serde_json::from_value::<opal_model::AssetRef>(
                        details.item["content"]["asset"].clone(),
                    )
                    .ok()
                })
                .flatten();
            files.push((root.join(&details.info.path), asset));
        }
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                let mut paths: Vec<std::path::PathBuf> = Vec::with_capacity(files.len());
                for (item_file, asset) in files {
                    let path = match asset {
                        Some(asset) => {
                            opal_library::asset_path(&root, &asset).ok_or_else(|| {
                                ApiError::FileError {
                                    path: item_file.to_string_lossy().into_owned(),
                                    problem:
                                        "the library no longer has the item's file; add it again"
                                            .into(),
                                }
                            })?
                        }
                        None => item_file,
                    };
                    if !path.exists() {
                        return Err(ApiError::FileError {
                            path: path.to_string_lossy().into_owned(),
                            problem: "the file isn't there any more; check the library folder"
                                .into(),
                        });
                    }
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
                let shown = paths[0].to_string_lossy().into_owned();
                port.reveal_all(&paths)
                    .map_err(|problem| ApiError::FileError {
                        path: shown,
                        problem,
                    })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the file manager task failed: {error}"),
            })?
    }

    /// The open service as a presentation file: each entry (not headings)
    /// a section of its slides, as Preview would show them.
    async fn export_service_slides(&self, path: &str) -> Result<(), ApiError> {
        let command = "service.export_slides";
        let format = slides_format(command, path)?;
        let service = boxed(|| self.service_state())
            .await?
            .service
            .ok_or(ApiError::NoService)?;
        // Each section ends with the church logo, or with the theme alone
        // when there is none.
        let closing = self.logo.borrow().clone().map_or(
            crate::ports::SectionEnd::Blank,
            crate::ports::SectionEnd::Logo,
        );
        let mut sections = Vec::new();
        let mut first_problem = None;
        for entry in service.entries.iter().filter(|e| e.kind != "heading") {
            // An entry that can't be drawn here (a presentation without
            // its app, a missing item) is left out; the rest are written.
            let made: Result<_, ApiError> = async {
                let (file, themes, _) = boxed(|| self.entry_file(&entry.id, command)).await?;
                let file = boxed(|| self.with_context(file, Some(themes))).await?;
                let file = boxed(|| self.pictures_for_preview(file)).await?;
                let id = entry.id.clone();
                boxed(|| self.read(move |state| state.entry_slides_for_export(&id, &file))).await?
            }
            .await;
            match made {
                Ok(item) => sections.push(crate::ports::SlideSection {
                    name: entry.title.clone(),
                    item,
                    closing: Some(closing.clone()),
                }),
                Err(error) => {
                    first_problem.get_or_insert(error);
                }
            }
        }
        if sections.is_empty()
            && let Some(problem) = first_problem
        {
            return Err(problem);
        }
        self.write_slides(&service.title, sections, format, path)
            .await
    }

    /// Library items as a presentation file, each a section.
    async fn export_item_slides(&self, ids: &[String], path: &str) -> Result<(), ApiError> {
        let command = "library.export_slides";
        let format = slides_format(command, path)?;
        let root = boxed(|| self.query(opal_api::GetLibraryState {})).await?;
        let root = match root {
            opal_api::QueryResponse::GetLibraryState(state) => state
                .library
                .map(|info| std::path::PathBuf::from(info.root))
                .ok_or(ApiError::NoLibrary)?,
            _ => return Err(ApiError::NoLibrary),
        };
        let mut sections = Vec::new();
        for id in ids {
            let opal_api::QueryResponse::GetItem(details) =
                boxed(|| self.query(opal_api::GetItem { id: id.clone() })).await?
            else {
                continue;
            };
            let full = root.join(&details.info.path).to_string_lossy().into_owned();
            let file = boxed(|| self.load_file(full)).await?;
            let file = boxed(|| self.with_context(file, None)).await?;
            let file = boxed(|| self.pictures_for_preview(file)).await?;
            let item =
                boxed(|| self.read(move |state| state.item_slides_for_export(&file))).await??;
            sections.push(crate::ports::SlideSection {
                name: details.info.title.clone(),
                item,
                closing: None,
            });
        }
        let title = std::path::Path::new(path)
            .file_stem()
            .map_or_default(|stem| stem.to_string_lossy().into_owned());
        self.write_slides(&title, sections, format, path).await
    }

    /// Hands `sections` to the slides port, off the core's thread.
    async fn write_slides(
        &self,
        title: &str,
        sections: Vec<crate::ports::SlideSection>,
        format: crate::ports::SlidesFormat,
        path: &str,
    ) -> Result<(), ApiError> {
        let port = Arc::clone(&self.ports.slides);
        let title = title.to_owned();
        let target = std::path::PathBuf::from(path.trim());
        let shown = path.trim().to_owned();
        self.runtime
            .spawn_blocking(move || port.export(&title, &sections, format, &target))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the export task failed: {error}"),
            })?
            .map_err(|problem| ApiError::FileError {
                path: shown,
                problem,
            })
    }

    /// Writes the running order's PDF to the cache, as Print service
    /// would, and draws its pages.
    async fn preview_order(
        &self,
        options: opal_api::PrintOptions,
        longest: u32,
    ) -> Result<opal_api::OrderPreview, ApiError> {
        let Some(dir) = self.thumbnails.print_dir() else {
            return Ok(opal_api::OrderPreview { pages: Vec::new() });
        };
        std::fs::create_dir_all(&dir).map_err(|error| ApiError::FileError {
            path: dir.to_string_lossy().into_owned(),
            problem: error.to_string(),
        })?;
        let pdf = dir.join("order.pdf");
        let target = pdf.to_string_lossy().into_owned();
        boxed(|| self.export_order(&target, options)).await?;
        let thumbnails = Arc::clone(&self.thumbnails);
        let longest = longest.clamp(64, 2400);
        let pages = self
            .runtime
            .spawn_blocking(move || thumbnails.draw_pages(&pdf, &dir, longest))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the preview task failed: {error}"),
            })?;
        Ok(opal_api::OrderPreview { pages })
    }

    /// The running order as `options` print it: the PDF written to Opal's
    /// cache and handed to the computer to print.
    async fn print_order(&self, options: opal_api::PrintOptions) -> Result<(), ApiError> {
        let dir = self
            .thumbnails
            .print_dir()
            .ok_or_else(|| ApiError::Internal {
                problem: "this computer has no cache folder to put the printout in".into(),
            })?;
        std::fs::create_dir_all(&dir).map_err(|error| ApiError::FileError {
            path: dir.to_string_lossy().into_owned(),
            problem: error.to_string(),
        })?;
        let title = boxed(|| self.service_state())
            .await?
            .service
            .ok_or(ApiError::NoService)?
            .title;
        let pdf = dir.join(format!("{}.pdf", file_name_safe(&title)));
        let target = pdf.to_string_lossy().into_owned();
        boxed(|| self.export_order(&target, options)).await?;
        let port = Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || port.print(&pdf, &title))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the print task failed: {error}"),
            })?
            .map_err(|problem| ApiError::FileError {
                path: target,
                problem,
            })
    }

    async fn export_order(
        &self,
        path: &str,
        options: opal_api::PrintOptions,
    ) -> Result<(), ApiError> {
        let service = boxed(|| self.service_state())
            .await?
            .service
            .ok_or(ApiError::NoService)?;
        let mut rows = Vec::new();
        for entry in &service.entries {
            let heading = entry.kind == "heading";
            let shown = if options.words && !heading && entry.kind != "set" {
                boxed(|| self.entry_slides(&entry.id)).await.ok()
            } else {
                None
            };
            let (mut words, mut sections) = shown.map_or_else(Default::default, |shown| {
                let sections: Vec<crate::ports::OrderSection> = shown
                    .sections
                    .iter()
                    .filter(|section| section.count > 0)
                    .map(|section| crate::ports::OrderSection {
                        start: section.start,
                        kind: section.kind.clone(),
                        number: section_number(&section.id),
                        label: section.label.clone(),
                    })
                    .collect();
                (shown.slides, sections)
            });
            let kind = match entry.kind.as_str() {
                "item" => entry.item_kind.clone().unwrap_or_default(),
                "heading" => String::new(),
                other => other.to_owned(),
            };
            let picture = match (&entry.item, options.thumbnails) {
                (Some(item), true) if matches!(kind.as_str(), "media" | "presentation") => {
                    boxed(|| self.order_picture(item, 0)).await
                }
                _ => None,
            };
            let slides = if options.thumbnails {
                boxed(|| self.order_slides(entry, &kind, words.len())).await
            } else {
                Vec::new()
            };
            // A presentation's slides print as pictures, not as words.
            if kind == "presentation" && !slides.is_empty() {
                words.clear();
                sections.clear();
            }
            rows.push(crate::ports::OrderRow {
                heading,
                kind,
                title: entry.title.clone(),
                variation: entry.variation_name.clone(),
                start: entry.planned_start,
                length: entry.length,
                notes: entry.notes.clone(),
                words,
                sections,
                picture,
                slides,
            });
        }
        let section_colours = boxed(|| self.read(|state| state.settings().section_colours))
            .await
            .unwrap_or_default();
        let sheet = crate::ports::OrderSheet {
            title: service.title,
            date: service.date,
            time: service.time,
            planned_length: service.planned_length,
            rows,
            options,
            section_colours,
        };
        let port = Arc::clone(&self.ports.print);
        let target = std::path::PathBuf::from(path.trim());
        let written = self
            .runtime
            .spawn_blocking(move || {
                let bytes = port.order_pdf(&sheet)?;
                std::fs::write(&target, bytes).map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the export task failed: {error}"),
            })?;
        written.map_err(|problem| ApiError::FileError {
            path: path.to_owned(),
            problem,
        })
    }

    /// The pictures a printed entry shows under its title: each slide of
    /// a presentation (`counted` of them when its words were read, else
    /// read now), or the pictures, videos and presentations in a loop.
    async fn order_slides(
        &self,
        entry: &opal_api::EntryInfo,
        kind: &str,
        counted: usize,
    ) -> Vec<Vec<u8>> {
        // Enough for any running order; a longer one would fill pages.
        const MOST: usize = 200;
        let mut pictures = Vec::new();
        if let Some(looping) = &entry.looping {
            for item in looping.items.iter().take(MOST) {
                if matches!(item.kind.as_deref(), Some("media" | "presentation"))
                    && let Some(picture) = boxed(|| self.order_picture(&item.item, 0)).await
                {
                    pictures.push(picture);
                }
            }
        } else if let ("presentation", Some(item)) = (kind, &entry.item) {
            let count = if counted > 0 {
                counted
            } else {
                boxed(|| self.entry_slides(&entry.id))
                    .await
                    .map_or(0, |shown| shown.slides.len())
            };
            for index in 0..u32::try_from(count.min(MOST)).unwrap_or(0) {
                if let Some(picture) = boxed(|| self.order_picture(item, index)).await {
                    pictures.push(picture);
                }
            }
        }
        pictures
    }

    /// A library item's thumbnail (its slide `index`), as PNG, for a
    /// printed running order (as `library.thumbnail` draws it).
    async fn order_picture(&self, item: &str, index: u32) -> Option<Vec<u8>> {
        let (reply, answer) = oneshot::channel();
        self.library
            .send(Job::ThumbnailPlan {
                id: item.to_owned(),
                index,
                library: None,
                reply,
            })
            .ok()?;
        let plan = answer.await.ok()?.ok()?;
        let drawn = self.thumbnails.get(plan, &self.runtime).await;
        std::fs::read(drawn.path?).ok()
    }

    /// Checks that `id` is one of the open library's themes.
    /// Refuses a theme for a service entry whose item shows as it is: a
    /// presentation made in another app, a picture, video, sound, web
    /// page, live feed or loop. Headings and Bible passages pass; so does
    /// an entry the service or library doesn't have, which is reported
    /// where it is changed.
    async fn check_entry_themed(&self, entry: &str) -> Result<(), ApiError> {
        let service = boxed(|| self.read(State::open_service)).await?;
        let Some(found) = service
            .as_ref()
            .and_then(|service| service.body.service()?.entry(entry).cloned())
        else {
            return Ok(());
        };
        if found.is_heading() || found.is_passage() {
            return Ok(());
        }
        let Some(id) = found.item else {
            return Ok(());
        };
        let Some(details) = boxed(|| self.item_details(id.to_string())).await else {
            return Ok(());
        };
        if matches!(details.info.kind.as_str(), "song" | "slides" | "countdown") {
            Ok(())
        } else {
            Err(ApiError::ItemHasNoTheme {
                kind: details.info.kind,
            })
        }
    }

    /// Refuses a background for an entry that shows as it is: only songs,
    /// custom slides, countdowns and Bible passages have one.
    async fn check_entry_background(&self, entry: &str) -> Result<(), ApiError> {
        let service = boxed(|| self.read(State::open_service)).await?;
        let found = service
            .as_ref()
            .and_then(|service| service.body.service()?.entry(entry).cloned())
            .ok_or_else(|| ApiError::InvalidArguments {
                command: "service.set_entry_background".into(),
                problem: format!("the open service has no entry `{entry}`"),
            })?;
        if found.is_heading() {
            return Err(ApiError::ItemHasNoTheme {
                kind: "heading".into(),
            });
        }
        if found.is_passage() {
            return Ok(());
        }
        let kind = match found.item {
            Some(id) => boxed(|| self.item_details(id.to_string()))
                .await
                .map(|details| details.info.kind),
            // An entry with only its own copy: what that copy is.
            None => found.snapshot_item().map(|item| item.kind().to_string()),
        };
        match kind {
            Some(kind) if matches!(kind.as_str(), "song" | "slides" | "countdown") => Ok(()),
            Some(kind) => Err(ApiError::ItemHasNoTheme { kind }),
            None => Ok(()),
        }
    }

    async fn check_theme(&self, id: &str, command: &str) -> Result<(), ApiError> {
        let details = boxed(|| self.ask(GetItem { id: id.to_owned() })).await?;
        if details.info.kind != "theme" {
            return Err(ApiError::InvalidArguments {
                command: command.into(),
                problem: format!("{id} is not a theme"),
            });
        }
        Ok(())
    }

    /// A Bible passage as an item, made by the library lane.
    async fn passage_file(
        &self,
        bible: &str,
        reference: &str,
        layout: Option<opal_api::VerseLayout>,
        second: Option<&str>,
        carried: Vec<opal_model::service::CarriedBible>,
    ) -> Result<ItemFile, ApiError> {
        let defaults = boxed(|| self.read(|state| state.settings().defaults))
            .await
            .unwrap_or_default();
        let mut style = crate::scripture::VerseStyle::of(&defaults);
        if let Some(layout) = layout {
            style.layout = layout;
        }
        let (reply, made) = oneshot::channel();
        self.library
            .send(Job::Passage {
                bible: bible.to_owned(),
                reference: reference.to_owned(),
                style,
                second: second.map(str::to_owned),
                carried,
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        let item = made.await.map_err(|_| ApiError::CoreStopped)??;
        Ok(ItemFile {
            path: format!("bible:{bible}"),
            ..bare_file(item)
        })
    }

    /// Reads an item file through the item port, on the core's runtime (so
    /// callers on other executors, such as Slint's event loop, can use ports
    /// that need tokio).
    async fn load_file(&self, path: String) -> Result<ItemFile, ApiError> {
        let port = Arc::clone(&self.ports.items);
        self.runtime
            .spawn(async move { port.load(path).await })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the item loading task failed: {error}"),
            })?
    }

    /// Adds what the open library knows to an item going live: its styles,
    /// its theme (by the theme rule, with the service's themes) and the
    /// themes of outputs with their own.
    async fn with_context(
        &self,
        mut file: ItemFile,
        service: Option<opal_model::theme::LibraryThemes>,
    ) -> Result<ItemFile, ApiError> {
        let settings = boxed(|| self.read(State::settings)).await?;
        file.inputs.service = service;
        // Going live from Preview keeps a theme chosen there.
        if let Some(chosen) = self
            .carried_theme
            .lock()
            .ok()
            .and_then(|mut carried| carried.take())
        {
            file.inputs.chosen = Some(chosen);
        }
        // And a background chosen there.
        if let Some(background) = self
            .carried_background
            .lock()
            .ok()
            .and_then(|mut carried| carried.take())
        {
            crate::state::put_background(&mut file.item.theme, (*background).clone());
            file.inputs.background = Some(background);
        }
        let outputs = settings
            .outputs
            .iter()
            .filter_map(|(output, look)| {
                let id = opal_model::ItemId::parse(look.theme.as_deref()?).ok()?;
                Some((output.clone(), id))
            })
            .collect();
        let (reply, context) = oneshot::channel();
        if self
            .library
            .send(Job::LiveContext {
                item: Box::new(file.item.clone()),
                outputs,
                inputs: file.inputs.clone(),
                level: crate::library::model_level(settings.theme_level),
                reply,
            })
            .is_ok()
            && let Ok(context) = context.await
        {
            if file.library.is_empty() {
                file.library = context.styles;
            }
            file.theme = context.theme;
            file.output_themes = context.output_themes;
            file.root = context.root;
        }
        if crate::scripture::needs_fitting(&file.item) {
            file = boxed(|| self.fit_passage(file)).await?;
        }
        Ok(file)
    }

    /// A Bible query, answered by the lane with references written and read
    /// as this computer's defaults say.
    async fn bible_query(&self, query: Query) -> Result<QueryResponse, ApiError> {
        let defaults = boxed(|| self.read(|state| state.settings().defaults)).await?;
        let (reply, response) = oneshot::channel();
        self.library
            .send(Job::Bible {
                query,
                style: crate::scripture::VerseStyle::of(&defaults),
                reply,
            })
            .map_err(|_| ApiError::CoreStopped)?;
        response.await.map_err(|_| ApiError::CoreStopped)?
    }

    /// Puts a passage's verses together on slides as they fit its theme,
    /// measured by the text port, away from the core's runtime threads.
    async fn fit_passage(&self, file: ItemFile) -> Result<ItemFile, ApiError> {
        let port = Arc::clone(&self.ports.text);
        self.runtime
            .spawn_blocking(move || {
                let mut file = file;
                let mut item = file.item.clone();
                crate::scripture::fit_verses(&mut item, |probe| {
                    let tried = ItemFile {
                        item: probe.clone(),
                        ..file.clone()
                    };
                    let slides = crate::items::ItemSlides::resolve(&tried, None, None).ok()?;
                    port.fits(&slides)
                });
                file.item = item;
                file
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("fitting a passage's verses failed: {error}"),
            })
    }

    /// An item from the open library, by id.
    async fn library_item(&self, id: &str) -> Result<opal_model::Item, ApiError> {
        let details = boxed(|| self.ask(GetItem { id: id.to_owned() })).await?;
        let bytes = serde_json::to_vec(&details.item).map_err(|error| ApiError::Internal {
            problem: format!("an item did not serialise: {error}"),
        })?;
        Ok(opal_model::Item::from_slice(&bytes)
            .map_err(|error| ApiError::Internal {
                problem: format!("an item did not read back: {error}"),
            })?
            .item)
    }

    /// The library's file for item `id`, read through the item port, or
    /// `None` if the open library does not have it.
    async fn library_file(&self, id: Option<opal_model::ItemId>) -> Option<ItemFile> {
        let id = id?.to_string();
        let details = boxed(|| self.item_details(id)).await?;
        let QueryResponse::GetLibraryState(state) =
            boxed(|| self.lane_query(opal_api::GetLibraryState {}.into()))
                .await
                .ok()?
        else {
            return None;
        };
        let root = state.library?.root;
        let path = std::path::Path::new(&root).join(&details.info.path);
        boxed(|| self.load_file(path.to_string_lossy().into_owned()))
            .await
            .ok()
    }

    /// Asks the output port for a screenshot. Runs on the core's runtime but
    /// outside the actor, so dispatch carries on while the output captures.
    async fn screenshot(&self, output: Option<OutputId>) -> Result<Screenshot, ApiError> {
        let port = Arc::clone(&self.ports.output);
        let timeout = self.screenshot_timeout;
        let capture = self
            .runtime
            .spawn(async move { tokio::time::timeout(timeout, port.screenshot(output)).await });
        match capture.await {
            Ok(Ok(result)) => result,
            Ok(Err(_elapsed)) => Err(ApiError::OutputTimedOut),
            Err(error) => Err(ApiError::Internal {
                problem: format!("the screenshot task failed: {error}"),
            }),
        }
    }
}

/// What can be wrong with a service entry.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EntryTrouble {
    /// Its item isn't in the library.
    ItemMissing,
    /// Its item's file can't be read.
    Unreadable,
    /// The picture, video, sound or presentation file its item shows isn't
    /// in the library's store.
    FileMissing,
    /// A passage's Bible (by id) isn't in the library.
    BibleMissing(String),
    /// The theme chosen for it isn't in the library.
    ThemeMissing,
    /// The arrangement chosen for it isn't in its song or slides any more.
    VariationMissing,
}

/// Fills in the name of the arrangement `entry` shows of `item`, or says
/// it can't be shown when its arrangement is gone (unless it shows words of
/// its own for this service).
fn name_arrangement(entry: &mut opal_api::EntryInfo, item: &serde_json::Value) {
    match arrangement_name(item, entry.variation.as_deref()) {
        Ok(name) => entry.variation_name = name,
        Err(()) if entry.own_copy => {}
        Err(()) => entry.problem = Some(entry_problem(EntryTrouble::VariationMissing)),
    }
}

/// The name of the arrangement `chosen` of `item`, unless it is the item's
/// default (its first, so also when it is the only one): what shows
/// unless said otherwise isn't named. `Err` when `chosen` isn't one of the
/// item's arrangements.
fn arrangement_name(item: &serde_json::Value, chosen: Option<&str>) -> Result<Option<String>, ()> {
    let (Some(chosen), Some(variations)) = (
        chosen,
        item.pointer("/content/variations")
            .and_then(|v| v.as_array()),
    ) else {
        // Only songs and slides have arrangements.
        return Ok(None);
    };
    let at = variations
        .iter()
        .position(|v| v.get("id").and_then(serde_json::Value::as_str) == Some(chosen))
        .ok_or(())?;
    Ok((at > 0)
        .then(|| {
            variations[at]
                .get("name")
                .and_then(serde_json::Value::as_str)
        })
        .flatten()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned))
}

/// What sort of presentation or media an item is, as its content says
/// (`None` for other kinds), and its kind.
fn item_kinds(details: &opal_api::ItemDetails) -> (Option<String>, Option<String>) {
    let kind = details.info.kind.as_str();
    let sort = matches!(kind, "media" | "presentation")
        .then(|| details.item["content"]["type"].as_str().map(str::to_owned))
        .flatten();
    (sort, Some(kind.to_owned()))
}

/// The problem `EntryInfo.problem` reports for `trouble`: the first three
/// keep the entry from showing; a passage still shows the words it keeps,
/// and an entry the usual theme.
fn entry_problem(trouble: EntryTrouble) -> opal_api::EntryProblem {
    use opal_api::IssueSeverity::{Error, Warning};
    let (severity, fluent_id, args, message) = match trouble {
        EntryTrouble::ItemMissing => (
            Error,
            "service-entry-item-missing",
            Vec::new(),
            "This item isn't in the library any more, so it can't be shown. Add it from the \
             library again, or remove it from the service."
                .to_owned(),
        ),
        EntryTrouble::Unreadable => (
            Error,
            "service-entry-item-unreadable",
            Vec::new(),
            "This item's file can't be read, so it can't be shown. Fix the file, or put back a \
             copy from a backup."
                .to_owned(),
        ),
        EntryTrouble::FileMissing => (
            Error,
            "service-entry-file-missing",
            Vec::new(),
            "The file this item shows is missing from the library, so it can't be shown. Add \
             the file to the library again, and put it in the service in this item's place."
                .to_owned(),
        ),
        EntryTrouble::BibleMissing(bible) => {
            let message = format!(
                "The Bible \"{bible}\" isn't in the library, so this passage shows the words it \
                 keeps. Import that Bible, or choose another in the item's properties."
            );
            (
                Warning,
                "service-entry-bible-missing",
                vec![("bible".to_owned(), bible)],
                message,
            )
        }
        EntryTrouble::ThemeMissing => (
            Warning,
            "service-entry-theme-missing",
            Vec::new(),
            "The theme chosen for this item isn't in the library any more, so the usual theme \
             shows. Choose another in the item's properties."
                .to_owned(),
        ),
        EntryTrouble::VariationMissing => (
            Error,
            "service-entry-variation-missing",
            Vec::new(),
            "The arrangement chosen for this item isn't in it any more, so it can't be shown. \
             Remove the item from the service and add it again."
                .to_owned(),
        ),
    };
    opal_api::EntryProblem {
        severity,
        problem: opal_api::Problem {
            fluent_id: fluent_id.to_owned(),
            args: args.into_iter().collect(),
            message,
        },
    }
}

/// An item with nothing from the library added, for commands that only need
/// the item itself.
fn bare_file(item: opal_model::Item) -> ItemFile {
    ItemFile {
        path: String::new(),
        item,
        library: std::collections::BTreeMap::new(),
        theme: None,
        root: None,
        output_themes: std::collections::BTreeMap::new(),
        show: None,
        pictures: None,
        members: Vec::new(),
        transition: None,
        item_transition: None,
        inputs: crate::items::ThemeInputs::default(),
        carried: Vec::new(),
        looping: None,
    }
}

/// Applies a service entry's own choices to its item: its theme (which
/// the theme rule puts first, at every theme level), its transition, and
/// where media starts and ends.
fn apply_entry(file: &mut ItemFile, entry: &opal_model::service::ServiceEntry) {
    if let Some(theme) = &entry.theme {
        file.inputs.entry = theme.theme;
        let mut chosen = theme.clone();
        // Choosing only a theme keeps the item's own changes to it; a
        // background chosen for this service only goes over them.
        if let Some(own) = &file.item.theme {
            let only_background = opal_model::theme::ThemeOverrides {
                background: None,
                ..chosen.overrides.clone()
            }
            .is_empty();
            if only_background {
                let background = chosen.overrides.background.take();
                chosen.overrides = own.overrides.clone();
                if background.is_some() {
                    chosen.overrides.background = background;
                }
            }
        }
        // The item's own theme stays its own; the rule decides.
        chosen.theme = file.item.theme.as_ref().and_then(|d| d.theme);
        file.item.theme = Some(chosen);
    }
    if entry.transition.is_some() {
        file.transition.clone_from(&entry.transition);
    }
    if entry.item_transition.is_some() {
        file.item_transition.clone_from(&entry.item_transition);
    }
    if let opal_model::Body::Media { content, .. } = &mut file.item.body
        && content.plays()
    {
        if entry.start.is_some() {
            content.start = entry.start;
        }
        if entry.end.is_some() {
            content.end = entry.end;
        }
    }
}

/// How long each slide of `item` shows in `looped` as its item `shown`:
/// its own time, else a video or countdown until it ends, else the loop's
/// Default.
fn slot_time(
    item: &opal_model::Item,
    looped: &opal_model::loops::LoopContent,
    shown: &opal_model::loops::LoopItem,
) -> crate::loops::SlotTime {
    use crate::loops::SlotTime;
    use opal_model::countdown::Count;
    if let Some(seconds) = opal_model::loops::LoopContent::own_seconds(shown) {
        return SlotTime::Seconds(seconds);
    }
    match &item.body {
        opal_model::Body::Media { content, .. } if content.plays() => {
            SlotTime::UntilEnd(content.duration.map(|duration| {
                let end = content.end.unwrap_or(duration).min(duration);
                (end - content.start.unwrap_or(0.0)).max(1.0)
            }))
        }
        opal_model::Body::Countdown { content, .. } => match content.count() {
            // It ends when its time is up, so it shows as "Until it ends".
            Some(Count::For(seconds)) => SlotTime::UntilEnd(Some(seconds)),
            Some(Count::Until(at)) => SlotTime::UntilTime(at),
            Some(Count::Clock) | None => SlotTime::Seconds(looped.default_seconds()),
        },
        _ => SlotTime::Seconds(looped.default_seconds()),
    }
}

/// What a loop showing from `entry` is now, to tell later whether it
/// changed: the entry (the service's own loop, or its own copy), and the
/// library's loop it shows.
fn loop_fingerprint(
    entry: &opal_model::service::ServiceEntry,
    library: Option<&opal_model::Item>,
) -> String {
    let entry = serde_json::to_string(entry).unwrap_or_default();
    let library = library.map(opal_model::Item::to_canonical_string);
    format!("{entry}\n{}", library.unwrap_or_default())
}

/// A weak sender for the autosave task, so it never keeps the core running.
fn requests_for_autosave(requests: &mpsc::Sender<Message>) -> mpsc::WeakSender<Message> {
    requests.downgrade()
}

/// Whether `command` puts something chosen into Preview.
fn fills_preview(command: &Command) -> bool {
    matches!(
        command,
        Command::PreviewItem(_) | Command::PreviewEntry(_) | Command::PreviewPassage(_)
    )
}

/// Whether `command` may change how the logo looks: its own look, or
/// imported settings that may hold one.
fn restyles_logo(command: &Command) -> bool {
    matches!(
        command,
        Command::SetLogoLook(_) | Command::ImportSettings(_)
    )
}

/// The word a spelling command names, without spaces round it; refused
/// when there is no word.
fn spelling_word<'a>(word: &'a str, command: &str) -> Result<&'a str, ApiError> {
    let word = word.trim();
    if word.is_empty() || word.contains(char::is_whitespace) {
        return Err(ApiError::InvalidArguments {
            command: command.into(),
            problem: "word must be one word".into(),
        });
    }
    Ok(word)
}

/// The address of a page about NDI (`ndi.open_website`): NDI's site, or
/// the runtime's download for this system. The addresses are in
/// [`crate::links`]; this may wait a moment for GitHub.
fn ndi_website(page: opal_api::NdiPage) -> Option<String> {
    let key = match page {
        opal_api::NdiPage::About => crate::links::NDI_WEBSITE,
        opal_api::NdiPage::Runtime if cfg!(target_os = "macos") => crate::links::NDI_RUNTIME_MACOS,
        opal_api::NdiPage::Runtime if cfg!(windows) => crate::links::NDI_RUNTIME_WINDOWS,
        opal_api::NdiPage::Runtime => crate::links::NDI_RUNTIME_LINUX,
    };
    crate::links::link(key)
}

/// The presentation format `path`'s extension asks for.
fn slides_format(command: &str, path: &str) -> Result<crate::ports::SlidesFormat, ApiError> {
    let extension = std::path::Path::new(path.trim())
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("pptx") => Ok(crate::ports::SlidesFormat::PowerPoint),
        Some("odp") => Ok(crate::ports::SlidesFormat::OpenDocument),
        _ => Err(ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: "the file name ends in .pptx or .odp".into(),
        }),
    }
}

/// The number in a section's id (`2` for `v2`), if it has one.
fn section_number(id: &str) -> Option<String> {
    let digits: String = id
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (!digits.is_empty()).then_some(digits)
}

/// `title` as a file's name: without the characters file systems refuse,
/// and never empty.
fn file_name_safe(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let name = name.trim().trim_matches('.').trim();
    if name.is_empty() {
        "Running order".to_owned()
    } else {
        name.to_owned()
    }
}

/// Keeps only the `chosen` pages of `pictures` (all of them without a
/// choice), with what each is missing.
fn keep_pages(pictures: &mut crate::ports::SlidePictures, chosen: Option<&str>) {
    let chosen = opal_model::loops::chosen_pages(chosen, pictures.pages.len());
    if !pictures.missing.is_empty() {
        pictures.missing = chosen
            .iter()
            .map(|page| pictures.missing.get(*page).cloned().unwrap_or_default())
            .collect();
    }
    pictures.pages = chosen
        .into_iter()
        .filter_map(|page| pictures.pages.get(page).cloned())
        .collect();
}

/// `drawn` with the pictures an app made (`images`, kept in the library at
/// `root`) for the slides that have something Opal doesn't draw. The
/// pictures are copied in beside Opal's own.
fn with_stand_ins(
    mut drawn: crate::ports::SlidePictures,
    root: &std::path::Path,
    images: &[opal_model::AssetRef],
) -> crate::ports::SlidePictures {
    if images.len() != drawn.pages.len() {
        return drawn;
    }
    for (index, image) in images.iter().enumerate() {
        if !drawn.wants_picture(index) {
            continue;
        }
        let (Some(name), Some(from)) = (image.hash(), opal_library::asset_path(root, image)) else {
            continue;
        };
        let to = drawn.picture(name);
        if !to.is_file() {
            let made = to.parent().map(std::fs::create_dir_all);
            if !matches!(made, Some(Ok(()))) || std::fs::copy(&from, &to).is_err() {
                continue;
            }
        }
        name.clone_into(&mut drawn.pages[index]);
        drawn.stand_ins.push(index);
    }
    drawn
}

/// What a presentation's file says of the slides its show shows.
#[derive(Default)]
struct PresentationFacts {
    /// The slides that play an animation on a click, from 0.
    animated: Vec<usize>,
    /// How many clicks each slide's animations take; empty when none
    /// takes any.
    builds: Vec<usize>,
    /// Each slide's speaker notes; empty when none has any.
    notes: Vec<String>,
    /// Where each slide's notes are formatted; empty when none are.
    notes_marks: Vec<Vec<opal_api::TextMark>>,
    /// How each slide comes in; empty when none has a transition.
    transitions: Vec<Option<opal_model::theme::Transition>>,
    /// When each slide moves on by itself; empty when none does.
    advance_after: Vec<Option<f64>>,
}

impl PresentationFacts {
    /// These facts with the slides' pictures: `pages`, kept under `root`.
    fn pictures(&self, root: &std::path::Path, pages: Vec<String>) -> crate::ports::SlidePictures {
        crate::ports::SlidePictures {
            root: root.to_owned(),
            pages,
            animated: self.animated.clone(),
            notes: self.notes.clone(),
            notes_marks: self.notes_marks.clone(),
            transitions: self.transitions.clone(),
            advance_after: self.advance_after.clone(),
            ..crate::ports::SlidePictures::default()
        }
    }
}

/// A presentation slide's transition as one of Opal's: the nearest kind,
/// going the same way, taking as long (ten seconds at most). A kind with
/// no like in Opal fades.
fn slide_transition(from: opal_pptx::SlideTransition) -> opal_model::theme::Transition {
    use opal_model::theme::{Direction, Transition, TransitionType};
    use opal_pptx::{Towards, TransitionKind};
    let kind = match from.kind {
        TransitionKind::Cut => TransitionType::Cut,
        // Morph is drawn by the presentation's own drawing; shown any
        // other way, it fades.
        TransitionKind::Fade | TransitionKind::Morph | TransitionKind::Other => {
            TransitionType::Fade
        }
        TransitionKind::ThroughBlack => TransitionType::ThroughBlack,
        TransitionKind::Reveal => TransitionType::Reveal,
        TransitionKind::Push => TransitionType::Slide,
        TransitionKind::Cover => TransitionType::Cover,
        TransitionKind::Uncover => TransitionType::Uncover,
        TransitionKind::Wipe => TransitionType::Wipe,
        TransitionKind::Split => TransitionType::Split,
        TransitionKind::Zoom => TransitionType::Zoom,
        TransitionKind::Circle => TransitionType::Circle,
        TransitionKind::Diamond => TransitionType::Diamond,
        TransitionKind::Box => TransitionType::Box,
        TransitionKind::Plus => TransitionType::Plus,
        TransitionKind::Clock => TransitionType::Clock,
        TransitionKind::Wedge => TransitionType::Wedge,
        TransitionKind::Wheel => TransitionType::Wheel,
        TransitionKind::Blinds => TransitionType::Blinds,
        TransitionKind::Checkerboard => TransitionType::Checkerboard,
        TransitionKind::Bars => TransitionType::Bars,
        TransitionKind::Strips => TransitionType::Strips,
        TransitionKind::Comb => TransitionType::Comb,
        TransitionKind::Newsflash => TransitionType::Newsflash,
        TransitionKind::Dissolve => TransitionType::Dissolve,
        TransitionKind::Flash => TransitionType::Flash,
        TransitionKind::Ripple => TransitionType::Ripple,
        TransitionKind::Honeycomb => TransitionType::Honeycomb,
        TransitionKind::Glitter => TransitionType::Glitter,
        TransitionKind::Shred => TransitionType::Shred,
        TransitionKind::Window => TransitionType::Window,
        TransitionKind::Cube => TransitionType::Cube,
        TransitionKind::Flip => TransitionType::Flip,
        TransitionKind::Doors => TransitionType::Doors,
        TransitionKind::Pan => TransitionType::Pan,
        TransitionKind::FerrisWheel => TransitionType::FerrisWheel,
        TransitionKind::Conveyor => TransitionType::Conveyor,
        TransitionKind::Gallery => TransitionType::Gallery,
        TransitionKind::FlyThrough => TransitionType::FlyThrough,
    };
    let seconds = if from.seconds.is_finite() {
        (from.seconds.clamp(0.0, 10.0) * 10.0).round() / 10.0
    } else {
        0.5
    };
    let mut transition = Transition::new(kind, seconds);
    // A way that doesn't suit the kind is left out when it is shown.
    transition.direction = from.towards.map(|towards| match towards {
        Towards::Left => Direction::Left,
        Towards::Right => Direction::Right,
        Towards::Up => Direction::Up,
        Towards::Down => Direction::Down,
        Towards::In => Direction::In,
        Towards::Out => Direction::Out,
        Towards::Horizontal => Direction::Horizontal,
        Towards::Vertical => Direction::Vertical,
        Towards::UpLeft => Direction::UpLeft,
        Towards::UpRight => Direction::UpRight,
        Towards::DownLeft => Direction::DownLeft,
        Towards::DownRight => Direction::DownRight,
    });
    transition
}

/// A stretch of a presentation's notes, as the API gives it.
fn text_mark(mark: opal_pptx::NoteMark) -> opal_api::TextMark {
    opal_api::TextMark {
        start: mark.start,
        end: mark.end,
        bold: mark.bold,
        italic: mark.italic,
        underline: mark.underline,
        strike: mark.strike,
    }
}

#[cfg(test)]
mod presentation_tests {
    use opal_model::theme::{Direction, TransitionType};
    use opal_pptx::{SlideTransition, Towards, TransitionKind};

    fn mapped(
        kind: TransitionKind,
        towards: Option<Towards>,
        seconds: f64,
    ) -> (TransitionType, Option<Direction>, Option<f64>) {
        let transition = super::slide_transition(SlideTransition {
            kind,
            towards,
            seconds,
        });
        (
            transition.transition_type,
            transition.direction,
            transition.duration,
        )
    }

    #[test]
    fn a_presentations_transitions_become_opals() {
        assert_eq!(
            mapped(TransitionKind::Push, Some(Towards::Up), 0.74),
            (TransitionType::Slide, Some(Direction::Up), Some(0.7))
        );
        assert_eq!(
            mapped(TransitionKind::Split, Some(Towards::In), 1.0),
            (TransitionType::Split, Some(Direction::In), Some(1.0))
        );
        assert_eq!(
            mapped(TransitionKind::Uncover, None, 60.0),
            (TransitionType::Uncover, None, Some(10.0))
        );
        assert_eq!(
            mapped(TransitionKind::Blinds, Some(Towards::Vertical), 0.5),
            (TransitionType::Blinds, Some(Direction::Vertical), Some(0.5))
        );
        assert_eq!(
            mapped(TransitionKind::Strips, Some(Towards::UpLeft), 0.5),
            (TransitionType::Strips, Some(Direction::UpLeft), Some(0.5))
        );
        assert_eq!(
            mapped(TransitionKind::Cube, Some(Towards::Right), 1.2),
            (TransitionType::Cube, Some(Direction::Right), Some(1.2))
        );
        assert_eq!(
            mapped(TransitionKind::Doors, Some(Towards::Vertical), 1.4),
            (TransitionType::Doors, Some(Direction::Vertical), Some(1.4))
        );
        // The ones that go through space keep their kind and their way.
        assert_eq!(
            mapped(TransitionKind::Pan, Some(Towards::Up), 1.0),
            (TransitionType::Pan, Some(Direction::Up), Some(1.0))
        );
        assert_eq!(
            mapped(TransitionKind::FerrisWheel, Some(Towards::Right), 1.6),
            (
                TransitionType::FerrisWheel,
                Some(Direction::Right),
                Some(1.6)
            )
        );
        assert_eq!(
            mapped(TransitionKind::Conveyor, None, 1.6).0,
            TransitionType::Conveyor
        );
        assert_eq!(
            mapped(TransitionKind::Gallery, None, 1.6).0,
            TransitionType::Gallery
        );
        assert_eq!(
            mapped(TransitionKind::FlyThrough, Some(Towards::Out), 0.8),
            (TransitionType::FlyThrough, Some(Direction::Out), Some(0.8))
        );
        // One Opal has no like of fades.
        assert_eq!(
            mapped(TransitionKind::Other, None, f64::NAN),
            (TransitionType::Fade, None, Some(0.5))
        );
    }
}
