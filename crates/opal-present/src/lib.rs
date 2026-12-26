//! PDF rendering, conversion and live control of PowerPoint, Keynote and
//! Impress presentations.
//!
//! [`AppShows`] is the core's [`ShowPort`]. It opens a presentation in
//! PowerPoint or Keynote, starts its slide show and moves through it; it
//! converts presentations to pictures and to PDFs ([`pictures`]); and it
//! opens PowerPoint's own slide show settings. On macOS it speaks to the
//! apps with `AppleScript` (`osascript`); on Windows it drives PowerPoint
//! through PowerShell scripts that use PowerPoint's COM automation.
//! LibreOffice, where installed, converts Impress files (and PowerPoint
//! files when no other app may) on every system ([`libreoffice`]).
//!
//! Each app is driven from a blocking thread, one command at a time, and
//! every call gives up after a few seconds, so a busy app never holds up
//! the core.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use opal_api::{ApiError, PresentationApp, PresentationSettings};
use opal_core::ports::{BoxFuture, OpenedShow, ShowOptions, ShowPlace, ShowPort, ShowStep};
use opal_model::presentation::PresentationType;

pub mod apple;
pub mod libreoffice;
pub mod pictures;
pub mod powershell;

/// What a conversion that was stopped says, as its problem.
pub(crate) const STOPPED: &str = "stopped";

/// How long opening a presentation may take (the app may have to start).
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a move or a look at the show may take.
const STEP_TIMEOUT: Duration = Duration::from_secs(5);

/// An app that shows presentations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum App {
    /// Apple's Keynote (macOS).
    Keynote,
    /// Microsoft `PowerPoint` (macOS and Windows).
    PowerPoint,
}

impl App {
    /// The app's name, as people know it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keynote => "Keynote",
            Self::PowerPoint => "PowerPoint",
        }
    }

    /// The apps that could show a presentation of `kind`, best first,
    /// whether or not they are installed. Keynote opens `PowerPoint` files
    /// too, so it is the second choice for them on macOS.
    #[must_use]
    pub fn candidates(kind: &PresentationType) -> &'static [Self] {
        match kind {
            PresentationType::Keynote if cfg!(target_os = "macos") => &[Self::Keynote],
            PresentationType::Powerpoint if cfg!(target_os = "macos") => {
                &[Self::PowerPoint, Self::Keynote]
            }
            PresentationType::Powerpoint if cfg!(windows) => &[Self::PowerPoint],
            _ => &[],
        }
    }

    /// The app as settings name it.
    #[must_use]
    pub const fn api(self) -> PresentationApp {
        match self {
            Self::Keynote => PresentationApp::Keynote,
            Self::PowerPoint => PresentationApp::Powerpoint,
        }
    }

    /// The installed app, of those `settings` let Opal use, that would
    /// show a presentation of `kind`.
    #[must_use]
    pub fn for_type(kind: &PresentationType, settings: &PresentationSettings) -> Option<Self> {
        Self::candidates(kind)
            .iter()
            .copied()
            .find(|app| settings.uses(app.api()) && app.installed())
    }

    /// Whether the app is installed on this computer.
    #[must_use]
    pub fn installed(self) -> bool {
        #[cfg(target_os = "macos")]
        {
            apple::installed(self)
        }
        #[cfg(windows)]
        {
            self == Self::PowerPoint && powershell::installed()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }
}

/// Why an app could not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowError {
    /// The computer does not let Opal control the app (macOS asks the user
    /// once, under Privacy & Security, then Automation).
    NotAllowed,
    /// The show is no longer running: it was ended or closed in the app.
    Ended,
    /// Anything else, as the app or the system said it.
    Failed(String),
}

impl ShowError {
    fn into_api(self, app: App) -> ApiError {
        match self {
            Self::NotAllowed => ApiError::PresentationAppNotAllowed {
                app: app.name().into(),
            },
            Self::Ended => ApiError::PresentationAppFailed {
                app: app.name().into(),
                problem: "the slide show has ended".into(),
            },
            Self::Failed(problem) => ApiError::PresentationAppFailed {
                app: app.name().into(),
                problem,
            },
        }
    }
}

/// Drives one app's slide show. Every call blocks until the app answers.
pub trait Driver: Send {
    /// Whether the app reaches a chosen slide by stepping through those
    /// between, where the audience can see.
    fn steps_to_slides(&self) -> bool {
        false
    }

    /// Opens the file and starts its slide show from the first slide, as
    /// `options` say.
    fn open(&mut self, path: &Path, options: &ShowOptions) -> Result<ShowPlace, ShowError>;
    /// Moves the show.
    fn step(&mut self, step: ShowStep) -> Result<ShowPlace, ShowError>;
    /// Where the show is now.
    fn place(&mut self) -> Result<ShowPlace, ShowError>;
    /// Ends the slide show.
    fn stop(&mut self);
}

/// Makes the driver for an app on this computer.
#[cfg_attr(
    target_os = "macos",
    allow(clippy::unnecessary_wraps, reason = "other systems can fail")
)]
fn driver(app: App) -> Result<Box<dyn Driver>, ShowError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(apple::AppleDriver::new(app)))
    }
    #[cfg(windows)]
    {
        match app {
            App::PowerPoint => Ok(Box::new(powershell::PowerShellDriver::new())),
            App::Keynote => Err(ShowError::Failed("Keynote is only on macOS".into())),
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err(ShowError::Failed(format!(
            "{} cannot be controlled on this system",
            app.name()
        )))
    }
}

/// Picks the app for a presentation and makes its driver.
type MakeDriver = dyn Fn(&PresentationType, &PresentationSettings) -> Result<(App, Box<dyn Driver>), ApiError>
    + Send
    + Sync;

/// The show that is running.
struct Running {
    app: App,
    driver: Box<dyn Driver>,
}

/// Shows presentations in PowerPoint or Keynote, one at a time. Plug it
/// into the core with `CoreBuilder::show_port`.
#[derive(Clone)]
pub struct AppShows {
    running: Arc<Mutex<Option<Running>>>,
    /// Picks the app and makes its driver; replaced in tests.
    make: Arc<MakeDriver>,
    /// Whether the app showing now steps to a chosen slide.
    steps: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for AppShows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppShows").finish_non_exhaustive()
    }
}

impl Default for AppShows {
    fn default() -> Self {
        Self::new()
    }
}

impl AppShows {
    /// Uses the apps installed on this computer.
    #[must_use]
    pub fn new() -> Self {
        Self::with_drivers(|kind, settings| {
            let app = App::for_type(kind, settings).ok_or_else(|| ApiError::NoPresentationApp {
                kind: kind.to_string(),
            })?;
            let driver = driver(app).map_err(|error| error.into_api(app))?;
            Ok((app, driver))
        })
    }

    /// Uses `make` to pick the app for each presentation and make its
    /// driver. For tests.
    pub fn with_drivers(
        make: impl Fn(
            &PresentationType,
            &PresentationSettings,
        ) -> Result<(App, Box<dyn Driver>), ApiError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            running: Arc::new(Mutex::new(None)),
            make: Arc::new(make),
            steps: Arc::default(),
        }
    }

    /// Runs `work` on the running show, on a blocking thread, giving up
    /// after `timeout`.
    async fn with_running<T: Send + 'static>(
        &self,
        timeout: Duration,
        work: impl FnOnce(&mut Option<Running>) -> T + Send + 'static,
        timed_out: impl FnOnce() -> T,
    ) -> T {
        let running = Arc::clone(&self.running);
        let task = tokio::task::spawn_blocking(move || {
            let mut running = running.lock().unwrap_or_else(PoisonError::into_inner);
            work(&mut running)
        });
        match tokio::time::timeout(timeout, task).await {
            Ok(Ok(result)) => result,
            _ => timed_out(),
        }
    }
}

fn slow(app: Option<App>) -> ApiError {
    ApiError::PresentationAppFailed {
        app: app.map_or("the presentation app", App::name).into(),
        problem: "it did not answer in time".into(),
    }
}

impl ShowPort for AppShows {
    fn open(
        &self,
        path: PathBuf,
        kind: PresentationType,
        options: ShowOptions,
    ) -> BoxFuture<'_, Result<OpenedShow, ApiError>> {
        let make = Arc::clone(&self.make);
        let steps = Arc::clone(&self.steps);
        Box::pin(self.with_running(
            OPEN_TIMEOUT,
            move |running| {
                if let Some(mut before) = running.take() {
                    before.driver.stop();
                }
                let (app, mut driver) = make(&kind, &options.settings)?;
                let place = driver
                    .open(&path, &options)
                    .map_err(|error| error.into_api(app))?;
                steps.store(
                    driver.steps_to_slides(),
                    std::sync::atomic::Ordering::Relaxed,
                );
                *running = Some(Running { app, driver });
                Ok(OpenedShow {
                    app: app.name().into(),
                    place,
                    animated: Vec::new(),
                    notes: Vec::new(),
                    notes_marks: Vec::new(),
                })
            },
            || Err(slow(None)),
        ))
    }

    fn steps_to_slides(&self) -> bool {
        self.steps.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn step(&self, step: ShowStep) -> BoxFuture<'_, Result<ShowPlace, ApiError>> {
        Box::pin(self.with_running(
            STEP_TIMEOUT,
            move |running| {
                let Some(show) = running.as_mut() else {
                    return Err(ApiError::NoSlides);
                };
                show.driver
                    .step(step)
                    .map_err(|error| error.into_api(show.app))
            },
            || Err(slow(None)),
        ))
    }

    fn place(&self) -> BoxFuture<'_, Option<ShowPlace>> {
        Box::pin(self.with_running(
            STEP_TIMEOUT,
            |running| {
                let show = running.as_mut()?;
                let place = show.driver.place();
                // A show closed in the app is over; anything else may pass.
                if place == Err(ShowError::Ended) {
                    *running = None;
                }
                place.ok()
            },
            || None,
        ))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.with_running(
            STEP_TIMEOUT,
            |running| {
                if let Some(mut show) = running.take() {
                    show.driver.stop();
                }
            },
            || (),
        ))
    }

    fn pictures(
        &self,
        path: PathBuf,
        kind: PresentationType,
        options: ShowOptions,
        progress: opal_core::ports::Progress,
    ) -> BoxFuture<'_, Result<opal_core::ports::SlidePictures, ApiError>> {
        Box::pin(async move {
            let cache = opal_dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
            blocking(move || pictures::convert(&path, &kind, &cache, &options.settings, &progress))
                .await?
                .map(|converted| opal_core::ports::SlidePictures {
                    root: converted.root,
                    pages: converted.pages,
                    ..opal_core::ports::SlidePictures::default()
                })
        })
    }

    fn to_pdf(
        &self,
        path: PathBuf,
        kind: PresentationType,
        out: PathBuf,
        options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            blocking(move || pictures::to_pdf(&path, &kind, &out, &options.settings)).await?
        })
    }

    fn set_up_show(
        &self,
        path: PathBuf,
        kind: PresentationType,
        options: ShowOptions,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(
            async move { blocking(move || set_up_show(&path, &kind, &options.settings)).await? },
        )
    }

    fn installed_apps(&self) -> BoxFuture<'_, Vec<PresentationApp>> {
        Box::pin(async move { blocking(installed_apps).await.unwrap_or_default() })
    }
}

/// Runs `work` on a blocking thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| ApiError::Internal {
            problem: format!("the presentation task failed: {error}"),
        })
}

/// The apps for presentations installed on this computer.
#[must_use]
pub fn installed_apps() -> Vec<PresentationApp> {
    let mut apps: Vec<PresentationApp> = [App::PowerPoint, App::Keynote]
        .into_iter()
        .filter(|app| app.installed())
        .map(App::api)
        .collect();
    if libreoffice::find().is_some() {
        apps.push(PresentationApp::Libreoffice);
    }
    apps
}

/// Opens `PowerPoint`'s Set Up Show window for the file at `path`.
///
/// # Errors
///
/// [`ApiError::NoPresentationApp`] when `PowerPoint` is not installed here
/// (or not used), and [`ApiError::PresentationAppFailed`] when it can't be
/// opened.
pub fn set_up_show(
    path: &Path,
    kind: &PresentationType,
    settings: &PresentationSettings,
) -> Result<(), ApiError> {
    let usable = *kind == PresentationType::Powerpoint
        && settings.uses(PresentationApp::Powerpoint)
        && App::PowerPoint.installed();
    if !usable {
        return Err(ApiError::NoPresentationApp {
            kind: kind.to_string(),
        });
    }
    let app = App::PowerPoint;
    #[cfg(target_os = "macos")]
    {
        let scripts = apple::scripts_for(app).ok_or_else(|| ApiError::NoPresentationApp {
            kind: kind.to_string(),
        })?;
        apple::run(
            &scripts.set_up_show(&path.to_string_lossy()),
            Duration::from_secs(60),
        )
        .map(drop)
        .map_err(|error| match error {
            // System Events may not press PowerPoint's menus.
            ShowError::Ended => ShowError::Failed(NO_ACCESSIBILITY.into()),
            ShowError::Failed(text) if text.contains("assistive") => {
                ShowError::Failed(NO_ACCESSIBILITY.into())
            }
            other => other,
        })
        .map_err(|error| error.into_api(app))
    }
    #[cfg(windows)]
    {
        powershell::run(
            &powershell::set_up_show(&path.to_string_lossy()),
            Duration::from_secs(20),
            true,
        )
        .map_err(|error| error.into_api(app))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (path, app);
        Err(ApiError::NoPresentationApp {
            kind: kind.to_string(),
        })
    }
}

/// Why Set Up Show could not be opened on macOS, most often.
#[cfg(target_os = "macos")]
const NO_ACCESSIBILITY: &str = "Opal isn’t allowed to use PowerPoint’s menus. Allow it in System Settings, Privacy & Security, Accessibility, then try again";

/// Reads an app's answer, the slide showing and then the number of
/// slides, into a place.
pub(crate) fn parse_place<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<ShowPlace> {
    let slide = lines.next()?.trim().parse().ok()?;
    let count = lines.next()?.trim().parse().ok()?;
    Some(ShowPlace { slide, count })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend app: a show of `count` slides, recording what it was asked.
    struct Fake {
        place: ShowPlace,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Driver for Fake {
        fn open(&mut self, path: &Path, _options: &ShowOptions) -> Result<ShowPlace, ShowError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("open {}", path.display()));
            Ok(self.place)
        }

        fn step(&mut self, step: ShowStep) -> Result<ShowPlace, ShowError> {
            self.log.lock().unwrap().push(format!("{step:?}"));
            self.place.slide = match step {
                ShowStep::Next => (self.place.slide + 1).min(self.place.count),
                ShowStep::Previous => self.place.slide.saturating_sub(1).max(1),
                ShowStep::Slide(slide) => slide,
            };
            Ok(self.place)
        }

        fn place(&mut self) -> Result<ShowPlace, ShowError> {
            if self.place.slide == 0 {
                Err(ShowError::Ended)
            } else {
                Ok(self.place)
            }
        }

        fn stop(&mut self) {
            self.log.lock().unwrap().push("stop".into());
        }
    }

    fn shows(log: &Arc<Mutex<Vec<String>>>) -> AppShows {
        let log = Arc::clone(log);
        AppShows::with_drivers(move |kind, _| match kind {
            PresentationType::Keynote => Ok((
                App::Keynote,
                Box::new(Fake {
                    place: ShowPlace { slide: 1, count: 3 },
                    log: Arc::clone(&log),
                }),
            )),
            other => Err(ApiError::NoPresentationApp {
                kind: other.to_string(),
            }),
        })
    }

    #[tokio::test]
    async fn opens_moves_and_stops_one_show_at_a_time() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let shows = shows(&log);
        assert_eq!(shows.place().await, None);
        assert_eq!(shows.step(ShowStep::Next).await, Err(ApiError::NoSlides));

        let opened = shows
            .open(
                "/talks/one.key".into(),
                PresentationType::Keynote,
                ShowOptions::default(),
            )
            .await
            .unwrap();
        assert_eq!(opened.app, "Keynote");
        assert_eq!(opened.place, ShowPlace { slide: 1, count: 3 });
        assert_eq!(
            shows.step(ShowStep::Next).await.unwrap(),
            ShowPlace { slide: 2, count: 3 }
        );
        assert_eq!(shows.step(ShowStep::Slide(3)).await.unwrap().slide, 3);
        assert_eq!(shows.place().await.map(|place| place.slide), Some(3));

        // A second presentation stops the first.
        shows
            .open(
                "/talks/two.key".into(),
                PresentationType::Keynote,
                ShowOptions::default(),
            )
            .await
            .unwrap();
        shows.stop().await;
        assert_eq!(shows.place().await, None);
        assert_eq!(
            *log.lock().unwrap(),
            [
                "open /talks/one.key",
                "Next",
                "Slide(3)",
                "stop",
                "open /talks/two.key",
                "stop"
            ]
        );
    }

    #[tokio::test]
    async fn says_when_nothing_can_show_it() {
        let shows = shows(&Arc::new(Mutex::new(Vec::new())));
        assert_eq!(
            shows
                .open(
                    "/talks/a.odp".into(),
                    PresentationType::Impress,
                    ShowOptions::default()
                )
                .await,
            Err(ApiError::NoPresentationApp {
                kind: "impress".into()
            })
        );
    }

    #[test]
    fn app_errors_name_the_app() {
        assert_eq!(
            ShowError::NotAllowed.into_api(App::Keynote),
            ApiError::PresentationAppNotAllowed {
                app: "Keynote".into()
            }
        );
        assert_eq!(
            ShowError::Failed("no such file".into()).into_api(App::PowerPoint),
            ApiError::PresentationAppFailed {
                app: "PowerPoint".into(),
                problem: "no such file".into()
            }
        );
    }

    #[test]
    fn reads_places() {
        assert_eq!(
            parse_place("4\n12\n".lines()),
            Some(ShowPlace {
                slide: 4,
                count: 12
            })
        );
        assert_eq!(parse_place("four\n12".lines()), None);
        assert_eq!(parse_place("4".lines()), None);
    }

    #[test]
    fn picks_apps_by_platform() {
        let keynote = App::candidates(&PresentationType::Keynote);
        let powerpoint = App::candidates(&PresentationType::Powerpoint);
        if cfg!(target_os = "macos") {
            assert_eq!(keynote, [App::Keynote]);
            assert_eq!(powerpoint, [App::PowerPoint, App::Keynote]);
        } else if cfg!(windows) {
            assert_eq!(keynote, []);
            assert_eq!(powerpoint, [App::PowerPoint]);
        } else {
            assert_eq!(powerpoint, []);
        }
        assert_eq!(App::candidates(&PresentationType::Pdf), []);
    }

    #[test]
    fn apps_turned_off_are_not_used() {
        let off = PresentationSettings {
            apps_off: vec![PresentationApp::Powerpoint, PresentationApp::Keynote],
            ..PresentationSettings::default()
        };
        assert_eq!(App::for_type(&PresentationType::Powerpoint, &off), None);
        assert_eq!(App::for_type(&PresentationType::Keynote, &off), None);
        assert_eq!(App::PowerPoint.api(), PresentationApp::Powerpoint);
    }
}
