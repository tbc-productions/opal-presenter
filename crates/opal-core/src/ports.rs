//! Ports: what the core asks of parts of Opal it does not own.
//!
//! The core never depends on rendering, media or window crates. Instead it
//! defines a trait here for each thing it needs, and the app plugs in an
//! implementation when it starts the core. `opal-output` implements
//! [`OutputPort`]; [`FileItems`] is the [`ItemPort`] until the library
//! provides items; tests use fakes.
//!
//! Port calls run outside the core actor, so a slow screen capture never
//! holds up the next slide.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use std::collections::HashMap;

use opal_api::{ApiError, Monitor, OutputId, OutputState, Screenshot};
use opal_model::Item;

use crate::items::ItemFile;

/// A boxed future that can move between threads.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The outputs (audience screens, the stage display, NDI streams).
///
/// Implementations usually forward each call to the output's render thread
/// and await its reply. The core applies its own timeout, so an
/// implementation need not.
pub trait OutputPort: Send + Sync {
    /// Captures what an output is showing. `None` means the main audience
    /// output. Returns [`ApiError::OutputNotFound`] for an unknown id and
    /// [`ApiError::OutputUnavailable`] when no outputs are running.
    fn screenshot(&self, output: Option<OutputId>) -> BoxFuture<'_, Result<Screenshot, ApiError>>;

    /// The connected monitors and how each output is doing. The default
    /// reports no monitors and no outputs, which suits fakes.
    fn report(&self) -> BoxFuture<'_, OutputReport> {
        Box::pin(async { OutputReport::default() })
    }

    /// How far the live video, sound or song track has got, while one
    /// plays. Answers at once (it is asked for each `live.state`). The
    /// default says none plays.
    fn live_media(&self) -> Option<opal_api::MediaProgress> {
        None
    }

    /// Covers a presentation shown in its own app, on each audience output
    /// that has stepped aside for it, with a still of what that screen
    /// shows now (`true`), answering once the still is on the screens; or
    /// takes the stills off again (`false`). Says whether any screen is
    /// covered. The default covers nothing.
    fn cover_show(&self, _covered: bool) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    /// How far the video or sound in Preview has got, while it plays (or
    /// is paused). Answers at once. The default says none plays.
    fn preview_media(&self) -> Option<opal_api::MediaProgress> {
        None
    }

    /// Where the main audience output's picture is on the desktop, in
    /// physical pixels, for an app's slide show to go in the same place.
    /// `None` when it has no window. The default says it has none.
    fn audience_frame(&self) -> BoxFuture<'_, Option<opal_api::ScreenArea>> {
        Box::pin(async { None })
    }

    /// Whether the NDI runtime is installed, and whether NDI can be sent
    /// and received. It may load a library or start GStreamer, so the core
    /// asks off its own thread. The default has no NDI.
    fn ndi_status(&self) -> opal_api::NdiStatus {
        opal_api::NdiStatus::default()
    }

    /// The NDI sources on the network, by name, as last found. Looking
    /// for them goes on in the background; the core asks only while NDI is
    /// on. The default finds none.
    fn ndi_sources(&self) -> Vec<String> {
        Vec::new()
    }
}

/// What the outputs report about themselves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputReport {
    /// Every connected monitor.
    pub monitors: Vec<Monitor>,
    /// How each output is doing. Outputs not listed are reported as closed.
    pub states: HashMap<OutputId, OutputState>,
    /// The computer's sound outputs, by name.
    pub sound_outputs: Vec<String>,
    /// The computer's cameras and capture devices, by name.
    pub cameras: Vec<String>,
}

/// The output port used until a real one is plugged in: there are no outputs.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoOutputs;

impl OutputPort for NoOutputs {
    fn screenshot(&self, _output: Option<OutputId>) -> BoxFuture<'_, Result<Screenshot, ApiError>> {
        Box::pin(async { Err(ApiError::OutputUnavailable) })
    }
}

/// Where items come from, for `live.load_item`.
///
/// Temporary: until services (M4) take items from the library, items are
/// named by file path.
pub trait ItemPort: Send + Sync {
    /// Reads the item at `path`, with the library's styles for it. Returns
    /// [`ApiError::ItemUnreadable`] when it cannot.
    fn load(&self, path: String) -> BoxFuture<'_, Result<ItemFile, ApiError>>;
}

/// Reads items straight from files, with no library styles (each item's
/// own fallback copies are used). The default [`ItemPort`].
#[derive(Debug, Default, Clone, Copy)]
pub struct FileItems;

impl ItemPort for FileItems {
    fn load(&self, path: String) -> BoxFuture<'_, Result<ItemFile, ApiError>> {
        Box::pin(async move {
            let read_path = path.clone();
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(read_path))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the file reading task failed: {error}"),
                })?;
            let unreadable = |problem: String| ApiError::ItemUnreadable {
                path: path.clone(),
                problem,
            };
            let bytes = bytes.map_err(|error| unreadable(error.to_string()))?;
            let loaded = Item::from_slice(&bytes).map_err(|error| unreadable(error.to_string()))?;
            Ok(ItemFile {
                item: loaded.item,
                path,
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
            })
        })
    }
}

/// What reading a media file found: its picture's size and its length.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MediaFacts {
    /// The picture's width in pixels.
    pub width: Option<u32>,
    /// The picture's height in pixels.
    pub height: Option<u32>,
    /// The length in seconds.
    pub duration: Option<f64>,
}

/// Reads video and sound files' sizes and lengths, when media files are
/// added to the library. `opal-media` implements it (with GStreamer); the
/// default reads nothing, and pictures' sizes come from their headers
/// anyway.
pub trait MediaProbe: Send + Sync {
    /// What the file at `path` is like. Returns what it could read; slow
    /// files should give up after a few seconds.
    fn probe(&self, path: &std::path::Path) -> MediaFacts;
}

/// The media probe used until a real one is plugged in: it reads nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoProbe;

impl MediaProbe for NoProbe {
    fn probe(&self, _path: &std::path::Path) -> MediaFacts {
        MediaFacts::default()
    }
}

/// Where a presentation shown in its own app has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowPlace {
    /// The slide showing, from 1.
    pub slide: u32,
    /// How many slides the presentation has.
    pub count: u32,
}

/// A presentation that has started in its own app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedShow {
    /// The app showing it, such as `Keynote`.
    pub app: String,
    /// Where it starts.
    pub place: ShowPlace,
    /// The slides that play an animation on a click, from 0.
    pub animated: Vec<usize>,
    /// Each slide's speaker notes, in order; empty when none has any or
    /// they aren't known.
    pub notes: Vec<String>,
    /// Where each slide's notes are formatted, in order; empty when none
    /// are.
    pub notes_marks: Vec<Vec<opal_api::TextMark>>,
}

/// A move in a presentation shown in its own app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowStep {
    /// The next build or slide, as the app's own clicker would.
    Next,
    /// The previous slide.
    Previous,
    /// The slide with this number, from 1.
    Slide(u32),
}

/// A presentation converted to pictures: the folder holding them (each at
/// `assets/<first two hex digits>/<hash>.png`) and each slide's picture by
/// its BLAKE3 hash, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlidePictures {
    /// The folder holding the pictures.
    pub root: std::path::PathBuf,
    /// Each slide's picture, by its BLAKE3 hash.
    pub pages: Vec<String>,
    /// The slides that play an animation on a click, from 0.
    pub animated: Vec<usize>,
    /// Each slide's speaker notes, in order; empty when none has any or
    /// they aren't known.
    pub notes: Vec<String>,
    /// Where each slide's notes are formatted, in order; empty when none
    /// are.
    pub notes_marks: Vec<Vec<opal_api::TextMark>>,
    /// How each slide comes in, as its file says, in order (`None` for a
    /// slide with no transition of its own); empty when none has one.
    pub transitions: Vec<Option<opal_model::theme::Transition>>,
    /// The seconds after which each slide moves on by itself, as its file
    /// says, in order (`None` for one that waits); empty when none does.
    pub advance_after: Vec<Option<f64>>,
    /// For a presentation Opal draws itself: how many clicks each slide's
    /// animations take, in order; empty when none takes any.
    pub builds: Vec<usize>,
    /// For a presentation Opal draws itself: what each slide has that
    /// isn't drawn (such as `chart`), in order; empty for a slide drawn in
    /// full, and altogether when every slide is.
    pub missing: Vec<Vec<String>>,
    /// For a presentation Opal draws itself: the slides (from 0) that show
    /// as a picture an app made instead, because they have something Opal
    /// doesn't draw.
    pub stand_ins: Vec<usize>,
    /// For a presentation Opal draws itself: each font it names, and
    /// where that comes from on this computer.
    pub fonts: Vec<opal_api::PresentationFont>,
}

/// What an item says about the fonts of a presentation Opal draws.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawFonts {
    /// The font to use in place of another, by that one's name.
    pub replacements: std::collections::BTreeMap<String, String>,
    /// The font files the item added, each with the name of the font it
    /// is for.
    pub files: Vec<(String, std::path::PathBuf)>,
    /// The videos and sounds the presentation links to that the item
    /// keeps: each link as the presentation writes it, with its file.
    pub linked: Vec<(String, std::path::PathBuf)>,
}

impl DrawFonts {
    /// What the presentation `content`, in the library at `root`, says
    /// about its fonts and the files it links to. A file that is gone is
    /// left out.
    #[must_use]
    pub fn of(
        root: &std::path::Path,
        content: &opal_model::presentation::PresentationContent,
    ) -> Self {
        Self {
            replacements: content.font_replacements.clone(),
            files: content
                .fonts
                .iter()
                .flat_map(|family| family.faces.iter().map(move |face| (family, face)))
                .filter_map(|(family, face)| {
                    let path = opal_library::asset_path(root, &face.asset)?;
                    path.is_file().then(|| (family.family.clone(), path))
                })
                .collect(),
            linked: content
                .linked
                .iter()
                .filter_map(|linked| {
                    let path = opal_library::asset_path(root, &linked.asset)?;
                    path.is_file().then(|| (linked.link.clone(), path))
                })
                .collect(),
        }
    }
}

/// What a slide is said to be missing when its video or sound is only
/// linked to and the file isn't with the item. A picture of the slide
/// would not bring it back.
pub const LINKED_MEDIA: &str = "linked media";

/// What a slide is said to be missing when a video or sound of its own
/// doesn't play: [`LINKED_MEDIA`], one on a web page, and a MIDI sound.
/// A picture of the slide would bring none of them back.
pub const NOT_PLAYED: [&str; 3] = [LINKED_MEDIA, "online video", "MIDI sound"];

impl SlidePictures {
    /// Whether slide `index` has something Opal doesn't draw that a
    /// picture of the slide would show.
    #[must_use]
    pub fn wants_picture(&self, index: usize) -> bool {
        self.missing.get(index).is_some_and(|missing| {
            missing
                .iter()
                .any(|thing| !NOT_PLAYED.contains(&thing.as_str()))
        })
    }

    /// Whether any slide does (see [`Self::wants_picture`]).
    #[must_use]
    pub fn wants_pictures(&self) -> bool {
        (0..self.missing.len()).any(|index| self.wants_picture(index))
    }

    /// These facts about the presentation's slides (which play animations,
    /// and their notes) with the pictures `drawn` of them.
    #[must_use]
    pub fn drawn_as(self, drawn: Self) -> Self {
        Self {
            animated: self.animated,
            notes: self.notes,
            notes_marks: self.notes_marks,
            transitions: self.transitions,
            advance_after: self.advance_after,
            ..drawn
        }
    }

    /// Where the picture with hash `page` is.
    #[must_use]
    pub fn picture(&self, page: &str) -> std::path::PathBuf {
        self.root
            .join("assets")
            .join(page.get(..2).unwrap_or_default())
            .join(format!("{page}.png"))
    }
}

/// Told how far work has got: done, of how many when known.
type Report = dyn Fn(u64, Option<u64>) + Send + Sync;

/// How a conversion reports its progress, and how it is told to stop. Cheap
/// to clone; the clones share one stop switch.
#[derive(Clone, Default)]
pub struct Progress {
    stopped: Arc<std::sync::atomic::AtomicBool>,
    report: Option<Arc<Report>>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("stopped", &self.stopped())
            .finish_non_exhaustive()
    }
}

impl Progress {
    /// Progress told to `report(done, total)` as it goes.
    pub fn new(report: impl Fn(u64, Option<u64>) + Send + Sync + 'static) -> Self {
        Self {
            stopped: Arc::default(),
            report: Some(Arc::new(report)),
        }
    }

    /// This progress, stopped whenever `other` is.
    #[must_use]
    pub fn with_stop_of(mut self, other: &Self) -> Self {
        self.stopped = Arc::clone(&other.stopped);
        self
    }

    /// Says how far the work has got: `done` of `total` (when known).
    pub fn report(&self, done: u64, total: Option<u64>) {
        if let Some(report) = &self.report {
            report(done, total);
        }
    }

    /// Asks the work to stop as soon as it can.
    pub fn stop(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the work has been asked to stop.
    #[must_use]
    pub fn stopped(&self) -> bool {
        self.stopped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// What the apps are asked to do with a presentation: the settings
/// (`settings.set_presentations`), and where the main audience output is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShowOptions {
    /// How presentations are shown on this computer.
    pub settings: opal_api::PresentationSettings,
    /// The screen the main audience output covers, for an app's slide show
    /// to go on (unless the app chooses its own screen), or `None` when the
    /// output is closed.
    pub screen: Option<opal_api::Monitor>,
    /// Where the main audience output's picture is on that screen, in
    /// physical pixels, when it doesn't cover all of it (it is in an
    /// ordinary window): the slide show goes there instead.
    pub area: Option<opal_api::ScreenArea>,
}

/// Presentations shown live in their own app (PowerPoint, Keynote), or
/// converted by an app to pictures or a PDF. `opal-present` implements it.
/// One presentation shows at a time: opening another stops the one before.
pub trait ShowPort: Send + Sync {
    /// Opens the presentation file at `path` and starts its slide show.
    /// Returns [`ApiError::NoPresentationApp`] when no app here can show
    /// it, [`ApiError::PresentationAppNotAllowed`] when the computer does
    /// not let Opal control the app, and
    /// [`ApiError::PresentationAppFailed`] for anything else.
    fn open(
        &self,
        path: std::path::PathBuf,
        kind: opal_model::presentation::PresentationType,
        options: ShowOptions,
    ) -> BoxFuture<'_, Result<OpenedShow, ApiError>>;

    /// Moves the show on or back, and says where it got to.
    fn step(&self, step: ShowStep) -> BoxFuture<'_, Result<ShowPlace, ApiError>>;

    /// Whether the app showing now reaches a chosen slide by stepping
    /// through those between, which the audience would see: the outputs
    /// cover it with a still meanwhile.
    fn steps_to_slides(&self) -> bool {
        false
    }

    /// Where the show is now, or `None` once it has ended (for example,
    /// closed in the app).
    fn place(&self) -> BoxFuture<'_, Option<ShowPlace>>;

    /// Stops the show, if one is running.
    fn stop(&self) -> BoxFuture<'_, ()>;

    /// Converts the presentation file at `path` to a picture for each of
    /// its slides, for Opal to show itself, reporting slides made to
    /// `progress` and stopping when it is stopped (then nothing it made is
    /// kept, and the answer does not matter). Returns
    /// [`ApiError::NoPresentationApp`] when nothing here can convert it.
    fn pictures(
        &self,
        _path: std::path::PathBuf,
        kind: opal_model::presentation::PresentationType,
        _options: ShowOptions,
        _progress: Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        Box::pin(async move {
            Err(ApiError::NoPresentationApp {
                kind: kind.to_string(),
            })
        })
    }

    /// Converts the presentation file at `path` to a PDF written to `out`.
    /// Returns [`ApiError::NoPresentationApp`] when nothing here can
    /// convert it.
    fn to_pdf(
        &self,
        _path: std::path::PathBuf,
        kind: opal_model::presentation::PresentationType,
        _out: std::path::PathBuf,
        _options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            Err(ApiError::NoPresentationApp {
                kind: kind.to_string(),
            })
        })
    }

    /// Opens the presentation file at `path` in the app that shows it, with
    /// the app's own slide show settings window. Returns
    /// [`ApiError::NoPresentationApp`] when no app here has one.
    fn set_up_show(
        &self,
        _path: std::path::PathBuf,
        kind: opal_model::presentation::PresentationType,
        _options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            Err(ApiError::NoPresentationApp {
                kind: kind.to_string(),
            })
        })
    }

    /// The apps for presentations installed on this computer.
    fn installed_apps(&self) -> BoxFuture<'_, Vec<opal_api::PresentationApp>> {
        Box::pin(async { Vec::new() })
    }
}

/// Draws presentations Opal reads itself (`PowerPoint` `.pptx` files),
/// with no other app. `opal-output` implements it with Opal's renderer.
pub trait DrawPort: Send + Sync {
    /// Reads the presentation file at `path`, whose contents hash to
    /// `hash`, and draws a picture of each slide its show shows (once; they
    /// are kept in the cache by that hash and what `fonts` says), in the
    /// fonts its item chose. Returns
    /// [`ApiError::PresentationNotImported`] for a file that can't be read.
    /// It says how many slides it has drawn through `progress`, and gives
    /// up between slides once that is stopped.
    fn draw(
        &self,
        path: std::path::PathBuf,
        hash: String,
        fonts: DrawFonts,
        progress: Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>>;

    /// The fonts nothing here has, for each of `files` (a presentation's
    /// hash, and what its item says about its fonts), as far as that is
    /// known without drawing anything: none for one not drawn here yet.
    fn fonts_missing(&self, files: &[(String, DrawFonts)]) -> Vec<Vec<String>> {
        files.iter().map(|_| Vec::new()).collect()
    }
}

/// The draw port used until a real one is plugged in: nothing is drawn.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoDrawings;

impl DrawPort for NoDrawings {
    fn draw(
        &self,
        _path: std::path::PathBuf,
        _hash: String,
        _fonts: DrawFonts,
        _progress: Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        Box::pin(async {
            Err(ApiError::NoPresentationApp {
                kind: opal_model::presentation::PresentationType::Powerpoint.to_string(),
            })
        })
    }
}

/// The show port used until a real one is plugged in: nothing can show
/// presentations live.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoShows;

impl ShowPort for NoShows {
    fn open(
        &self,
        _path: std::path::PathBuf,
        kind: opal_model::presentation::PresentationType,
        _options: ShowOptions,
    ) -> BoxFuture<'_, Result<OpenedShow, ApiError>> {
        Box::pin(async move {
            Err(ApiError::NoPresentationApp {
                kind: kind.to_string(),
            })
        })
    }

    fn step(&self, _step: ShowStep) -> BoxFuture<'_, Result<ShowPlace, ApiError>> {
        Box::pin(async { Err(ApiError::NoSlides) })
    }

    fn place(&self) -> BoxFuture<'_, Option<ShowPlace>> {
        Box::pin(async { None })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// Who may use the MCP server: its tokens and whether other computers can
/// connect. `opal-mcp` implements it. Calls may write small files, so the
/// core makes them off its own thread.
pub trait AccessPort: Send + Sync {
    /// The tokens (never their secrets) and the network listener.
    fn access(&self) -> opal_api::McpAccess;

    /// Makes a token. Its secret is kept for [`AccessPort::pairing`] for a
    /// few minutes.
    fn create_token(
        &self,
        label: &str,
        scope: opal_api::Scope,
    ) -> Result<opal_api::McpToken, ApiError>;

    /// Stops a token working.
    fn revoke_token(&self, id: &str) -> Result<(), ApiError>;

    /// What a client needs to connect with a token just made.
    fn pairing(&self, id: &str) -> Result<opal_api::McpPairing, ApiError>;

    /// Lets other computers on the network connect, or stops them.
    fn set_network(&self, enabled: bool) -> Result<(), ApiError>;
}

/// The access port used when no MCP server runs: there are no tokens.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAccess;

impl NoAccess {
    fn off() -> ApiError {
        ApiError::InvalidArguments {
            command: "mcp".into(),
            problem: "the MCP server isn't running".into(),
        }
    }
}

impl AccessPort for NoAccess {
    fn access(&self) -> opal_api::McpAccess {
        opal_api::McpAccess::default()
    }

    fn create_token(
        &self,
        _label: &str,
        _scope: opal_api::Scope,
    ) -> Result<opal_api::McpToken, ApiError> {
        Err(Self::off())
    }

    fn revoke_token(&self, _id: &str) -> Result<(), ApiError> {
        Err(Self::off())
    }

    fn pairing(&self, _id: &str) -> Result<opal_api::McpPairing, ApiError> {
        Err(Self::off())
    }

    fn set_network(&self, _enabled: bool) -> Result<(), ApiError> {
        Err(Self::off())
    }
}

/// Where OBS is, with the password to use.
#[derive(Clone, PartialEq, Eq)]
pub struct ObsConnection {
    /// `host:port` of obs-websocket.
    pub address: String,
    /// The server's password, if it has one.
    pub password: Option<String>,
}

impl std::fmt::Debug for ObsConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the password, even in logs.
        f.debug_struct("ObsConnection")
            .field("address", &self.address)
            .field("password", &self.password.as_ref().map(|_| "…"))
            .finish()
    }
}

/// OBS, through obs-websocket. `opal-integrations` implements it.
pub trait ObsPort: Send + Sync {
    /// Switches OBS to `scene`. Returns [`ApiError::ObsUnavailable`] when
    /// OBS can't be reached or refuses.
    fn switch_scene(
        &self,
        connection: ObsConnection,
        scene: String,
    ) -> BoxFuture<'_, Result<(), ApiError>>;

    /// How the connection is doing, with OBS's scenes. `None` when Opal
    /// doesn't use OBS.
    fn state(&self, connection: Option<ObsConnection>) -> BoxFuture<'_, opal_api::ObsState>;
}

/// The OBS port used until a real one is plugged in: OBS is never there.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoObs;

impl ObsPort for NoObs {
    fn switch_scene(
        &self,
        _connection: ObsConnection,
        _scene: String,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async {
            Err(ApiError::ObsUnavailable {
                problem: "this copy of Opal can't talk to OBS".into(),
            })
        })
    }

    fn state(&self, _connection: Option<ObsConnection>) -> BoxFuture<'_, opal_api::ObsState> {
        Box::pin(async { opal_api::ObsState::default() })
    }
}

/// A service's running order, ready to print (`service.export_order`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderSheet {
    /// The service's title.
    pub title: String,
    /// Its date, `YYYY-MM-DD`, if it has one.
    pub date: Option<String>,
    /// Its starting time, `HH:MM`, if it has one.
    pub time: Option<String>,
    /// The planned length of the whole service, in seconds.
    pub planned_length: f64,
    /// The entries, in running order.
    pub rows: Vec<OrderRow>,
    /// What to print.
    pub options: opal_api::PrintOptions,
    /// Section colours changed from Opal's own, by section type, as
    /// `#rrggbb`.
    pub section_colours: std::collections::BTreeMap<String, String>,
}

/// Where a section starts in a printed entry's words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderSection {
    /// The index of its first slide in the entry's words.
    pub start: usize,
    /// Its type, such as `verse` or `chorus`.
    pub kind: String,
    /// The number in its id (`2` for `v2`), if any.
    pub number: Option<String>,
    /// Its own label, which is printed instead of its type and number.
    pub label: Option<String>,
}

/// One entry of a printed running order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderRow {
    /// A heading divides the order.
    pub heading: bool,
    /// What it is: `song`, `slides`, `media`, `presentation`, `countdown`,
    /// `passage`, `set` and so on; empty for a heading or an item the
    /// library no longer has.
    pub kind: String,
    /// The title shown.
    pub title: String,
    /// The name of the arrangement shown, when it isn't the item's default.
    pub variation: Option<String>,
    /// When it is planned to start, in seconds from the start of the
    /// service.
    pub start: f64,
    /// Its planned length in seconds, if it has one.
    pub length: Option<f64>,
    /// The operator's notes.
    pub notes: Option<String>,
    /// Each slide's words, when they are printed.
    pub words: Vec<String>,
    /// The sections the words come from, when they are printed.
    pub sections: Vec<OrderSection>,
    /// A small picture of it (PNG), when thumbnails are printed and it has
    /// one.
    pub picture: Option<Vec<u8>>,
    /// Small pictures (PNG) of what it shows, when thumbnails are printed:
    /// a presentation's slides, or the pictures, videos and presentations
    /// in a loop.
    pub slides: Vec<Vec<u8>>,
}

/// What turns a running order into a PDF file.
pub trait PrintPort: Send + Sync {
    /// The PDF file's bytes for `sheet`, or why it couldn't be made.
    fn order_pdf(&self, sheet: &OrderSheet) -> Result<Vec<u8>, String>;
}

/// The print port used until a real one is plugged in: nothing prints.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPrint;

impl PrintPort for NoPrint {
    fn order_pdf(&self, _sheet: &OrderSheet) -> Result<Vec<u8>, String> {
        Err("this copy of Opal can't make PDF files".into())
    }
}

/// Measures slides' text the way the outputs draw it, so a Bible passage
/// can put as many whole verses on a slide as fit
/// ([`crate::scripture::fit_verses`]). `opal-output` implements it with
/// the renderer's text layout.
pub trait TextFit: Send + Sync {
    /// Whether each of `slides`' slides fits its theme's text box at the
    /// theme's size, without shrinking, on the main output; `None` when
    /// it can't tell (the theme has no box for words, say).
    fn fits(&self, slides: &crate::items::ItemSlides) -> Option<Vec<bool>>;

    /// Where each of `slides`' slides is cut so its words flow onto more
    /// slides: for each slide, the indices of the lines that start a new
    /// part (empty when it fits as it is). The parts fit the theme's text
    /// box on every audience output at once, split at optional breaks
    /// first and then between lines, never inside a line. `None` when it
    /// can't tell; then each slide stays whole (and shrinks to fit).
    fn flow(&self, slides: &crate::items::ItemSlides) -> Option<Vec<Vec<usize>>> {
        let _ = slides;
        None
    }
}

/// The text measure used until a real one is plugged in: it can't tell, so
/// passages fall back to a few verses on a slide.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoTextFit;

impl TextFit for NoTextFit {
    fn fits(&self, _slides: &crate::items::ItemSlides) -> Option<Vec<bool>> {
        None
    }
}

/// Why a plugin command's code didn't run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginCodeError {
    /// The plugin said what went wrong, in words for the person using
    /// Opal.
    Failed(String),
    /// The code broke (trapped, or ran out of time or memory), and the
    /// plugin was turned off. Says what happened, in English.
    Stopped(String),
    /// The code can't run here. Says why, in English.
    Unavailable(String),
}

/// Runs plugin code. `opal-plugin-host` implements it,
/// each plugin on its own thread, outside the core.
pub trait PluginCodePort: Send + Sync {
    /// Runs `command` of plugin `plugin` with its `args`.
    fn run(
        &self,
        plugin: String,
        command: String,
        args: serde_json::Value,
    ) -> BoxFuture<'_, Result<(), PluginCodeError>>;
}

/// The plugin code port used until a real one is plugged in: code never
/// runs.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPluginCode;

impl PluginCodePort for NoPluginCode {
    fn run(
        &self,
        _plugin: String,
        _command: String,
        _args: serde_json::Value,
    ) -> BoxFuture<'_, Result<(), PluginCodeError>> {
        Box::pin(async {
            Err(PluginCodeError::Unavailable(
                "this Opal can't run plugin code".into(),
            ))
        })
    }
}

/// What shows files in the computer's file manager (Finder, File Explorer
/// and so on).
pub trait FilesPort: Send + Sync {
    /// Shows the file at `path` in its folder, selected, or says why it
    /// couldn't.
    fn reveal(&self, path: &std::path::Path) -> Result<(), String>;

    /// Shows the files at `paths` (at least one), each folder once with
    /// its files selected, or says why it couldn't. The default shows the
    /// first file of each folder.
    fn reveal_all(&self, paths: &[std::path::PathBuf]) -> Result<(), String> {
        for group in folder_groups(paths) {
            self.reveal(group[0])?;
        }
        Ok(())
    }

    /// Opens the file at `path` with the app the computer uses for it,
    /// such as an HTML page in the web browser, or says why it couldn't.
    fn open(&self, path: &std::path::Path) -> Result<(), String> {
        let _ = path;
        Err("this copy of Opal can't open files in other apps".into())
    }

    /// Shows the user guide's page at `path` (a page `opal-guide` wrote,
    /// beside the guide's other pages), or says why it couldn't. The app
    /// shows it in a window of its own where it can, brought to the front
    /// if it is open already; the default opens it in the web browser.
    fn show_user_guide(&self, path: &std::path::Path) -> Result<(), String> {
        self.open(path)
    }

    /// Prints the PDF file at `path` (a running order called `title`):
    /// shows the computer's print dialog for it, or says why it couldn't.
    /// The default opens the file with the app the computer uses for PDF
    /// files, to print from there.
    fn print(&self, path: &std::path::Path, title: &str) -> Result<(), String> {
        let _ = title;
        self.open(path)
    }

    /// Opens the web page at `url` (always `https://`) in the computer's
    /// browser, or says why it couldn't.
    fn open_link(&self, url: &str) -> Result<(), String> {
        if !url.starts_with("https://") {
            return Err(format!("`{url}` isn't a web page"));
        }
        self.open(std::path::Path::new(url))
    }
}

/// `paths` grouped by the folder each is in, folders in the order they
/// first appear.
#[must_use]
pub fn folder_groups(paths: &[std::path::PathBuf]) -> Vec<Vec<&std::path::Path>> {
    let mut groups: Vec<Vec<&std::path::Path>> = Vec::new();
    for path in paths {
        let parent = path.parent();
        match groups.iter_mut().find(|group| group[0].parent() == parent) {
            Some(group) => group.push(path),
            None => groups.push(vec![path]),
        }
    }
    groups
}

/// The files port used until a real one is plugged in: nothing is shown.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoFiles;

impl FilesPort for NoFiles {
    fn reveal(&self, _path: &std::path::Path) -> Result<(), String> {
        Err("this copy of Opal can't show files in a folder".into())
    }
}

/// The computer's spell checker. `opal-ui` implements it with `opal-spell`,
/// sharing the checker its text fields use, so a word ignored or learnt here
/// stops being underlined there.
pub trait SpellPort: Send + Sync {
    /// Whether there is a checker, and its languages. May take a moment.
    fn languages(&self) -> opal_api::SpellingLanguages;
    /// Lets `word` be until Opal quits. Returns at once.
    fn ignore(&self, word: &str);
    /// Adds `word` to the computer's dictionary. Returns at once.
    fn learn(&self, word: &str);
}

/// The spell checker used until a real one is plugged in: there is none.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSpelling;

impl SpellPort for NoSpelling {
    fn languages(&self) -> opal_api::SpellingLanguages {
        opal_api::SpellingLanguages::default()
    }

    fn ignore(&self, _word: &str) {}

    fn learn(&self, _word: &str) {}
}

/// What a thumbnail pictures (see [`crate::thumbnails`]).
#[derive(Debug, Clone, PartialEq)]
pub enum ThumbnailSource {
    /// A picture file, scaled down (also a presentation's slide kept as a
    /// picture).
    Picture(std::path::PathBuf),
    /// A video's frame `at` seconds in (or its last, for a shorter one).
    Video {
        /// The video file.
        path: std::path::PathBuf,
        /// Seconds from the start.
        at: f64,
    },
    /// A page of a PDF (0 is the first).
    PdfPage {
        /// The PDF file.
        path: std::path::PathBuf,
        /// The page.
        page: u32,
    },
    /// A slide of a presentation Opal draws itself (0 is the first shown).
    DrawnSlide {
        /// The presentation file.
        path: std::path::PathBuf,
        /// The slide.
        slide: u32,
        /// What its item says about its fonts.
        fonts: DrawFonts,
    },
    /// A custom slide drawn as the outputs draw it: its words, in its
    /// theme, over its background.
    Slide(Box<SlideThumbnail>),
}

/// A custom slide to draw as a thumbnail ([`ThumbnailSource::Slide`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SlideThumbnail {
    /// The custom slides item.
    pub item: opal_model::Item,
    /// The theme it shows in, or `None` for Opal's built-in one.
    pub theme: Option<opal_model::Item>,
    /// The library's folder, where its pictures are.
    pub root: std::path::PathBuf,
    /// Which slide, counting every section's slides in order (0 first).
    pub index: u32,
    /// The background video it plays over, if it has one, and the moment
    /// to show.
    pub video: Option<(std::path::PathBuf, f64)>,
}

/// A thumbnail as drawn: its size and a PNG of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnThumbnail {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The picture, as a PNG file.
    pub png: Vec<u8>,
}

/// Draws thumbnails of media files and presentation pages: what reads
/// pictures, decodes videos and draws PDFs lives outside the core. Calls
/// may take a while (a video is opened and sought); they run on blocking
/// threads, a couple at a time.
pub trait ThumbnailPort: Send + Sync {
    /// Draws `source` with its longest side at most `longest` pixels,
    /// keeping its shape. Returns why not when it can't.
    ///
    /// # Errors
    ///
    /// When the file can't be read or drawn, in English.
    fn draw(&self, source: &ThumbnailSource, longest: u32) -> Result<DrawnThumbnail, String>;

    /// The text of every page of the PDF at `path`, a line per line, for
    /// reading a song from it (`library.prepare_song`).
    ///
    /// # Errors
    ///
    /// When the file can't be read, in English.
    fn pdf_text(&self, path: &std::path::Path) -> Result<String, String> {
        let _ = path;
        Err("this copy of Opal can't read PDF files".into())
    }
}

/// Draws no thumbnails. The default [`ThumbnailPort`].
#[derive(Debug, Default, Clone, Copy)]
pub struct NoThumbnails;

impl ThumbnailPort for NoThumbnails {
    fn draw(&self, _source: &ThumbnailSource, _longest: u32) -> Result<DrawnThumbnail, String> {
        Err("this copy of Opal can't draw thumbnails".into())
    }
}

/// One section of an exported presentation: a service entry or library
/// item, with its slides as they would show.
#[derive(Clone)]
pub struct SlideSection {
    /// Its name: the entry's or item's title.
    pub name: String,
    /// Its slides, with their theme.
    pub item: Arc<crate::items::ItemSlides>,
    /// The slide that closes the section, after the item's own; `None`
    /// for none (library items exported on their own).
    pub closing: Option<SectionEnd>,
}

/// The slide that closes a section of an exported service.
#[derive(Debug, Clone)]
pub enum SectionEnd {
    /// The church logo, drawn as Blank to logo draws it.
    Logo(Arc<crate::items::Logo>),
    /// No text: the section's theme background alone.
    Blank,
}

/// A presentation file's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlidesFormat {
    /// `PowerPoint` (`.pptx`).
    PowerPoint,
    /// `OpenDocument` (`.odp`).
    OpenDocument,
}

/// What writes slides as a presentation file (`service.export_slides`).
pub trait SlidesPort: Send + Sync {
    /// Writes `sections` to `path` as a `format` file titled `title`, or
    /// says why it couldn't, in English.
    ///
    /// # Errors
    ///
    /// When the slides can't be drawn or the file can't be written.
    fn export(
        &self,
        title: &str,
        sections: &[SlideSection],
        format: SlidesFormat,
        path: &std::path::Path,
    ) -> Result<(), String>;
}

/// The slides port used until a real one is plugged in: nothing exports.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSlides;

impl SlidesPort for NoSlides {
    fn export(
        &self,
        _title: &str,
        _sections: &[SlideSection],
        _format: SlidesFormat,
        _path: &std::path::Path,
    ) -> Result<(), String> {
        Err("this copy of Opal can't write presentation files".into())
    }
}

/// Every port the core uses.
#[derive(Clone)]
pub struct Ports {
    /// The outputs.
    pub output: Arc<dyn OutputPort>,
    /// Where items come from.
    pub items: Arc<dyn ItemPort>,
    /// What reads media files.
    pub media: Arc<dyn MediaProbe>,
    /// What shows presentations in their own apps.
    pub shows: Arc<dyn ShowPort>,
    /// What draws presentations Opal reads itself.
    pub drawings: Arc<dyn DrawPort>,
    /// Who may use the MCP server.
    pub access: Arc<dyn AccessPort>,
    /// OBS.
    pub obs: Arc<dyn ObsPort>,
    /// What makes printable running orders.
    pub print: Arc<dyn PrintPort>,
    /// What measures slides' text.
    pub text: Arc<dyn TextFit>,
    /// What shows files in the file manager.
    pub files: Arc<dyn FilesPort>,
    /// The spell checker.
    pub spelling: Arc<dyn SpellPort>,
    /// What draws thumbnails.
    pub thumbnails: Arc<dyn ThumbnailPort>,
    /// What writes presentation files.
    pub slides: Arc<dyn SlidesPort>,
    /// What runs plugin code.
    pub plugin_code: Arc<dyn PluginCodePort>,
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            output: Arc::new(NoOutputs),
            items: Arc::new(FileItems),
            media: Arc::new(NoProbe),
            shows: Arc::new(NoShows),
            drawings: Arc::new(NoDrawings),
            access: Arc::new(NoAccess),
            obs: Arc::new(NoObs),
            print: Arc::new(NoPrint),
            text: Arc::new(NoTextFit),
            files: Arc::new(NoFiles),
            spelling: Arc::new(NoSpelling),
            thumbnails: Arc::new(NoThumbnails),
            slides: Arc::new(NoSlides),
            plugin_code: Arc::new(NoPluginCode),
        }
    }
}

impl std::fmt::Debug for Ports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ports").finish_non_exhaustive()
    }
}
