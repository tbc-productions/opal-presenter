//! Application state and the rules for changing it.
//!
//! This is plain synchronous code with no IO, so every rule can be tested
//! without a runtime. The actor in `actor.rs` owns one `State` and is the
//! only caller of [`State::dispatch`].
//!
//! Every command either succeeds or leaves the state untouched: checks come
//! before changes.

use std::sync::Arc;

use opal_api::{
    ApiError, BlankMode, ClosePanel, Command, EditorState, Event, GoToSlide, LayoutState,
    LiveState, LoadItem, LoadSlides, MovePanel, OpenEditor, OutputId, Receipt, ResizeSplit,
    RestoreLayout, SetCcliLicence, SetOutputMonitor, Settings, ShowPanel,
};
use opal_docking::Layout;
use opal_library::Edits;
use opal_model::ItemId;
use tokio::sync::watch;

use crate::history::{Change, Deck, Entry, History};
use crate::items::{DeckItem, ItemFile, ItemSlides};
use crate::layout::Panels;

/// How many service files Recent services keeps.
const RECENT_SERVICES: usize = 20;

/// The `path` an opened service's [`crate::items::ItemFile`] has when its
/// file was saved without its media.
pub(crate) const WITHOUT_MEDIA: &str = "service-without-media";

/// Everything the core owns.
#[derive(Debug)]
pub(crate) struct State {
    revision: u64,
    deck: Deck,
    blank: Option<BlankMode>,
    /// Moving on by itself, and when the live slide was last shown (or
    /// unblanked), which the next move counts from.
    advance: Option<opal_api::AutoAdvance>,
    /// What `live.set_timings` last said for the item that is live:
    /// whether its slides keep their file's times. `None` until it is
    /// used, and again when another item goes live.
    live_timings: Option<bool>,
    /// What `live.show_notes` and `preview.show_notes` last said, for
    /// the item live and the one in Preview.
    live_notes: Option<bool>,
    preview_notes: Option<bool>,
    /// While Preview plays its presentation's timings
    /// (`preview.play_timings`): when its slide came up.
    preview_timed: Option<std::time::Instant>,
    shown_at: std::time::Instant,
    /// How many clicks of a slide's builds have played, with the slide
    /// and the item (by when it was loaded) they count for. See
    /// [`Self::build`].
    build: Option<(usize, std::time::Instant, usize)>,
    /// How many clicks of Preview's slide's builds have played, with the
    /// slide they count for. See [`Self::preview_build`].
    preview_build: Option<(usize, usize)>,
    /// The loop showing live, and the one in Preview: where each is in its
    /// rounds.
    live_loop: Option<crate::loops::LoopPlayer>,
    preview_loop: Option<crate::loops::LoopPlayer>,
    /// The alert over the slide, those waiting, and when it hides by
    /// itself.
    alerts: crate::alerts::AlertDesk,
    /// Whether the live video or sound is paused.
    media_paused: bool,
    /// Whether stopping the live video or sound blanked the output, so
    /// playing it again shows it.
    media_stop_blanked: bool,
    /// The live song's track playing, if one is.
    track: Option<usize>,
    history: History,
    panels: Panels,
    /// Each output and the monitor it covers (`None`: an ordinary window).
    /// The first is the main audience output.
    outputs: Vec<(OutputId, Option<usize>)>,
    /// The deck's item, for the outputs. Updated before the events that
    /// announce a new deck are sent.
    live_item: watch::Sender<DeckItem>,
    /// The id of the library item open in the editor panel.
    editing: Option<String>,
    /// The service entry whose own words the editor changes, if any.
    editing_entry: Option<String>,
    /// This computer's settings.
    settings: Settings,
    /// The open service, and its file as last saved ("" when never saved).
    service: Option<(opal_model::Item, String)>,
    /// The open service's file, once it has one, and whether it was saved
    /// without its media.
    service_file: Option<(String, bool)>,
    /// The service entry shown live.
    live_entry: Option<String>,
    /// Where the live entry was in the service after it was taken out
    /// while live, so the next and previous items follow on from there.
    live_place: Option<LivePlace>,
    /// What is in Preview, and the slide chosen there.
    preview: Deck,
    /// Where Preview's item came from.
    preview_from: PreviewFrom,
    /// The preview's item, for the interface's preview picture.
    preview_item: watch::Sender<DeckItem>,
    /// The open service was recovered after Opal stopped unexpectedly.
    service_recovered: bool,
    /// Where the open service is kept while it has unsaved changes.
    autosave_dir: Option<std::path::PathBuf>,
    /// The open service's entries that show their slides in the
    /// Service panel. Not saved: each service opens with them hidden.
    expanded: std::collections::BTreeSet<String>,
    /// Where settings are saved, or `None` to keep them in memory (tests).
    settings_file: Option<std::path::PathBuf>,
    /// The OBS password, kept apart from the settings (`obs-password`
    /// beside the settings file, readable only by the user).
    obs_password: Option<String>,
    /// What measures slides' words, so words that don't fit flow onto more
    /// slides.
    text: TextPort,
    /// The installed plugins, for checking their ids and settings.
    plugins: Arc<crate::plugins::Plugins>,
    /// The service and Preview kept aside while a tour shows its sample
    /// service.
    tour_stash: Option<Box<TourStash>>,
}

/// What a tour's sample service takes the place of, put back as it was
/// when the tour ends.
#[derive(Debug)]
struct TourStash {
    service: Option<(opal_model::Item, String)>,
    service_file: Option<(String, bool)>,
    recovered: bool,
    expanded: std::collections::BTreeSet<String>,
    preview: Deck,
    preview_from: PreviewFrom,
    /// The service entry that was live, and where it was.
    live_entry: Option<String>,
    live_place: Option<LivePlace>,
    /// Something went live during the tour: Live is cleared when it ends.
    went_live: bool,
}

/// The text port, which says nothing about itself when debugged.
struct TextPort(Arc<dyn crate::ports::TextFit>);

impl std::fmt::Debug for TextPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextPort")
    }
}

impl State {
    pub fn new(history_limit: usize) -> Self {
        Self {
            revision: 0,
            deck: Deck {
                slides: Vec::new(),
                index: None,
                item: None,
            },
            blank: None,
            advance: None,
            live_timings: None,
            live_notes: None,
            preview_notes: None,
            preview_timed: None,
            preview_build: None,
            shown_at: std::time::Instant::now(),
            build: None,
            live_loop: None,
            preview_loop: None,
            alerts: crate::alerts::AlertDesk::default(),
            media_paused: false,
            media_stop_blanked: false,
            track: None,
            history: History::new(history_limit),
            panels: Panels::default(),
            outputs: vec![(OutputId::main(), None)],
            live_item: watch::Sender::new(None),
            editing: None,
            editing_entry: None,
            settings: Settings::default(),
            settings_file: None,
            service: None,
            service_file: None,
            live_entry: None,
            live_place: None,
            preview: Deck {
                slides: Vec::new(),
                index: None,
                item: None,
            },
            preview_from: PreviewFrom::Item,
            preview_item: watch::Sender::new(None),
            service_recovered: false,
            autosave_dir: None,
            expanded: std::collections::BTreeSet::new(),
            obs_password: None,
            text: TextPort(Arc::new(crate::ports::NoTextFit)),
            plugins: Arc::default(),
            tour_stash: None,
        }
    }

    /// Whether a tour's sample service is open in place of the operator's.
    pub fn touring(&self) -> bool {
        self.tour_stash.is_some()
    }

    /// Takes a library off this computer's list: never the open one, nor
    /// the only one.
    fn forget_library(
        &mut self,
        command: &str,
        path: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let refuse = |problem: &str| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: problem.to_owned(),
        };
        let path = &*opal_model::real_path::plain(path);
        if !self
            .settings
            .libraries
            .iter()
            .any(|known| same_path(known, path))
        {
            return Err(refuse("this computer doesn't know that library"));
        }
        if self.settings.libraries.len() < 2 {
            return Err(refuse("there must always be one library"));
        }
        if self
            .settings
            .last_library
            .as_deref()
            .is_some_and(|last| same_path(last, path))
        {
            return Err(refuse("open another library first"));
        }
        self.remember(|settings| settings.libraries.retain(|known| !same_path(known, path)));
        events.push(Event::LibrariesChanged {});
        Ok(())
    }

    /// The state's revision now.
    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    /// Reads and keeps settings in `file` (created when first changed).
    pub fn with_settings_file(mut self, file: std::path::PathBuf) -> Self {
        if let Ok(bytes) = std::fs::read(&file)
            && let Ok(settings) = serde_json::from_slice::<Settings>(&bytes)
        {
            self.settings = settings;
            plain_paths(&mut self.settings);
        }
        // The NDI streams turned on here are outputs from the start.
        let _ = self.sync_ndi_outputs(&mut Vec::new());
        self.obs_password = std::fs::read_to_string(obs_password_file(&file))
            .ok()
            .filter(|password| !password.is_empty());
        self.settings_file = Some(file);
        self
    }

    /// Where OBS is and its password, when Opal uses OBS (it has an
    /// address and isn't turned off).
    pub fn obs_connection(&self) -> Option<crate::ports::ObsConnection> {
        if self.settings.obs.off {
            return None;
        }
        let address = self.settings.obs.address.clone()?;
        Some(crate::ports::ObsConnection {
            address,
            password: self.obs_password.clone(),
        })
    }

    /// Opens a service recovered from the autosave folder, with its changes
    /// still unsaved, and the file it came from, if it had one.
    pub fn with_recovered_service(
        mut self,
        service: opal_model::Item,
        file: Option<(String, bool)>,
    ) -> Self {
        self.service = Some((service, String::new()));
        self.service_file = file;
        self.service_recovered = true;
        self
    }

    /// Keeps the open service in `dir` while it has unsaved changes.
    #[must_use]
    pub fn with_autosave_dir(mut self, dir: std::path::PathBuf) -> Self {
        self.autosave_dir = Some(dir);
        self
    }

    /// The open service, if it has unsaved changes (for autosave), with
    /// its file.
    pub fn unsaved_service(&self) -> Option<(opal_model::Item, Option<(String, bool)>)> {
        // During a tour, the operator's own service, kept aside.
        let (service, file) = match &self.tour_stash {
            Some(stash) => (&stash.service, &stash.service_file),
            None => (&self.service, &self.service_file),
        };
        service
            .as_ref()
            .filter(|(item, saved)| item.to_canonical_string() != *saved)
            .map(|(item, _)| (item.clone(), file.clone()))
    }

    /// The open service's file and whether it was saved without media,
    /// once it has a file.
    pub fn service_file(&self) -> Option<(String, bool)> {
        self.service_file.clone()
    }

    /// Keeps `path` as the service file open last, first among the recent
    /// ones.
    fn remember_service_file(&mut self, path: &str) {
        let path = path.to_owned();
        self.remember(|settings| {
            settings.last_service = Some(path.clone());
            settings.recent_services.retain(|p| *p != path);
            settings.recent_services.insert(0, path);
            settings.recent_services.truncate(RECENT_SERVICES);
        });
    }

    /// This computer's settings.
    pub fn settings(&self) -> Settings {
        self.settings.clone()
    }

    /// Follows the deck's item.
    pub fn watch_live_item(&self) -> watch::Receiver<DeckItem> {
        self.live_item.subscribe()
    }

    /// Follows the preview's item.
    pub fn watch_preview_item(&self) -> watch::Receiver<DeckItem> {
        self.preview_item.subscribe()
    }

    /// Starts from a saved panel layout.
    pub fn with_layout(mut self, layout: &Layout) -> Self {
        self.panels = Panels::starting_with(layout);
        self
    }

    /// Sets the outputs and where each is shown.
    pub fn with_outputs(mut self, outputs: Vec<(OutputId, Option<usize>)>) -> Self {
        if !outputs.is_empty() {
            self.outputs = outputs;
        }
        self
    }

    /// Measures slides' words with `text`, so words that don't fit flow
    /// onto more slides.
    pub fn with_text_fit(mut self, text: Arc<dyn crate::ports::TextFit>) -> Self {
        self.text = TextPort(text);
        self
    }

    /// Uses the core's installed plugins.
    pub fn with_plugins(mut self, plugins: Arc<crate::plugins::Plugins>) -> Self {
        self.plugins = plugins;
        self
    }

    /// `item` as the outputs show it here: with each output's look and
    /// the church's licence, its words flowed onto as many slides as they
    /// need.
    pub fn shown(&self, mut item: ItemSlides) -> ItemSlides {
        let outputs = self
            .settings
            .outputs
            .iter()
            .map(|(output, settings)| {
                let look = crate::items::OutputLook {
                    theme: item.outputs.get(output).and_then(|look| look.theme.clone()),
                    safe_area: settings.safe_area,
                    stage: settings.stage,
                    keying: settings.keying,
                };
                (output.clone(), look)
            })
            .collect();
        item.set_outputs(self.settings.ccli_licence.as_ref(), &outputs);
        item.flow(&*self.text.0);
        item
    }

    /// Carries out a command. Returns the events it caused, all stamped with
    /// the new revision; a command that changed nothing returns no events and
    /// leaves the revision alone.
    #[cfg(test)]
    pub fn dispatch(&mut self, command: Command) -> Result<Receipt, ApiError> {
        self.dispatch_with(command, None)
    }

    /// Carries out a command with what the handle fetched for it through a
    /// port first: the item file for `live.load_item`.
    #[allow(
        clippy::too_many_lines,
        reason = "one short arm per command reads best"
    )]
    pub fn dispatch_with(
        &mut self,
        command: Command,
        item: Option<Arc<ItemFile>>,
    ) -> Result<Receipt, ApiError> {
        let meta = command.meta();
        let mut events = Vec::new();
        if self.touring() && refused_while_touring(&command) {
            return Err(ApiError::TourShowing);
        }
        let linked = self.linked_entries();
        let change = match command {
            Command::NextSlide(_) => {
                self.step(Direction::Forward, &mut events);
                None
            }
            Command::PreviousSlide(_) => {
                self.step(Direction::Back, &mut events);
                None
            }
            Command::GoToSlide(GoToSlide { index }) => {
                self.go_to(index, &mut events)?;
                None
            }
            Command::GoToSection(opal_api::GoToSection { key }) => {
                let item = self.deck.item.as_ref().map(|item| &item.info);
                let problem = |problem: String| ApiError::InvalidArguments {
                    command: meta.id.to_owned(),
                    problem,
                };
                let Some(item) = item.filter(|item| !item.sections.is_empty()) else {
                    return Err(problem("the loaded slides have no sections".into()));
                };
                let Some(index) = item.find_section(self.deck.index, &key) else {
                    return Err(problem(format!("no section has the jump key `{key}`")));
                };
                self.go_to(index, &mut events)?;
                None
            }
            Command::SetAdvance(opal_api::SetAdvance { seconds, looped }) => {
                if seconds.is_some() && self.in_app() {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem:
                            "a presentation shown in its own app moves on by itself in the app"
                                .into(),
                    });
                }
                let advance = match seconds {
                    Some(seconds) => Some(checked_advance(meta.id, seconds, looped)?),
                    None => None,
                };
                self.set_advance(advance, &mut events);
                None
            }
            Command::ShowAlert(opal_api::ShowAlert {
                text,
                seconds,
                alert,
                value,
            }) => {
                let problem = |problem: String| ApiError::InvalidArguments {
                    command: meta.id.to_owned(),
                    problem,
                };
                let text = match &alert {
                    Some(id) => self
                        .settings
                        .alerts
                        .iter()
                        .find(|saved| saved.id == *id)
                        .map(|saved| saved.text.clone())
                        .ok_or_else(|| problem(format!("no saved alert has the id `{id}`")))?,
                    None => text,
                };
                let prepared = crate::alerts::Prepared::new(
                    &text,
                    value.as_deref(),
                    &self.settings.alert_style,
                    seconds,
                )
                .map_err(problem)?;
                if self.alerts.show(prepared, std::time::Instant::now()) {
                    events.push(self.alerts.event());
                }
                None
            }
            Command::SaveAlert(opal_api::SaveAlert { alert, text }) => {
                let text = crate::alerts::saved_text(&text).map_err(|problem| {
                    ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem,
                    }
                })?;
                let mut alerts = self.settings.alerts.clone();
                if let Some(id) = &alert {
                    let saved =
                        alerts
                            .iter_mut()
                            .find(|saved| saved.id == *id)
                            .ok_or_else(|| ApiError::InvalidArguments {
                                command: meta.id.to_owned(),
                                problem: format!("no saved alert has the id `{id}`"),
                            })?;
                    saved.text = text;
                } else {
                    let id = crate::alerts::new_id(&alerts);
                    alerts.push(opal_api::SavedAlert { id, text });
                }
                self.set_saved_alerts(alerts, &mut events)?;
                None
            }
            Command::DeleteAlert(opal_api::DeleteAlert { alert }) => {
                let mut alerts = self.settings.alerts.clone();
                let before = alerts.len();
                alerts.retain(|saved| saved.id != alert);
                if alerts.len() == before {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: format!("no saved alert has the id `{alert}`"),
                    });
                }
                self.set_saved_alerts(alerts, &mut events)?;
                None
            }
            Command::SetAlertStyle(change) => {
                let style = alert_style(meta.id, &self.settings.alert_style, change)?;
                if style != self.settings.alert_style {
                    let mut settings = self.settings.clone();
                    settings.alert_style = style.clone();
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::AlertStyleChanged { style });
                }
                None
            }
            Command::IdentifyScreens(_) => {
                events.push(Event::ScreensIdentified {});
                None
            }
            Command::PlayTrack(opal_api::PlayTrack { track }) => {
                let count = self
                    .deck
                    .item
                    .as_ref()
                    .map_or(0, |item| item.info.tracks.len());
                if let Some(track) = track
                    && track >= count
                {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.into(),
                        problem: format!("the live item has {count} tracks"),
                    });
                }
                self.media_paused = false;
                self.track = track;
                events.push(Event::TrackChanged { track });
                None
            }
            Command::ControlMedia(opal_api::ControlMedia {
                action,
                seconds,
                volume,
            }) => {
                // A YouTube page's video is controlled in the page.
                let plays = self.track.is_some()
                    || self
                        .deck
                        .item
                        .as_ref()
                        .is_some_and(|item| item.info.plays || item.info.page_media);
                if !plays {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.into(),
                        problem: "the live item is not a video or sound".into(),
                    });
                }
                let (seconds, volume) = media_values(meta.id, action, seconds, volume)?;
                events.push(Event::MediaControlled {
                    action,
                    seconds,
                    volume,
                });
                self.media_controlled(action, &mut events);
                None
            }
            Command::PreviewControlMedia(opal_api::PreviewControlMedia {
                action,
                seconds,
                volume,
            }) => {
                // A slide of a presentation Opal draws may have a video
                // or sound of its own.
                let index = self.preview.index.unwrap_or(0);
                if !self.preview.item.as_ref().is_some_and(|item| {
                    item.info.plays || item.own_slide(index).0.pictures.is_some()
                }) {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.into(),
                        problem: "the item in Preview is not a video or sound".into(),
                    });
                }
                let (seconds, volume) = media_values(meta.id, action, seconds, volume)?;
                events.push(Event::PreviewMediaControlled {
                    action,
                    seconds,
                    volume,
                });
                None
            }
            Command::HideAlert(_) => {
                if self.alerts.hide() {
                    events.push(self.alerts.event());
                }
                None
            }
            Command::Blank(blank) => {
                if blank.mode == BlankMode::Background {
                    self.check_live_themed()?;
                }
                self.set_blank(Some(blank.mode), &mut events);
                None
            }
            Command::BlankToBlack(_) => {
                self.switch_blank(BlankMode::Black, &mut events);
                None
            }
            Command::BlankToBackground(_) => {
                // Showing the slide again is always allowed.
                if self.blank != Some(BlankMode::Background) {
                    self.check_live_themed()?;
                }
                self.switch_blank(BlankMode::Background, &mut events);
                None
            }
            Command::BlankToLogo(_) => {
                self.switch_blank(BlankMode::Logo, &mut events);
                None
            }
            Command::BlankToDesktop(_) => {
                self.switch_blank(BlankMode::Desktop, &mut events);
                None
            }
            Command::SetDisplayOutput(opal_api::SetDisplayOutput { shown }) => {
                let hidden = self.blank == Some(BlankMode::Desktop);
                if shown.unwrap_or(hidden) {
                    if hidden {
                        self.set_blank(None, &mut events);
                    }
                } else {
                    self.set_blank(Some(BlankMode::Desktop), &mut events);
                }
                None
            }
            Command::Unblank(_) => {
                self.set_blank(None, &mut events);
                None
            }
            Command::ClearLive(_) => Some(self.clear_live(&mut events)?),
            Command::LoadSlides(LoadSlides { slides }) => {
                let after = Deck {
                    index: (!slides.is_empty()).then_some(0),
                    slides,
                    item: None,
                };
                let before = self.replace_deck(after.clone(), &mut events);
                self.set_live_entry(None, &mut events);
                self.went_live(&mut events);
                Some(Change::ReplaceSlides { before, after })
            }
            Command::LoadItem(LoadItem {
                path: _,
                variation,
                languages,
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`live.load_item` reached the core without its item".into(),
                })?;
                let (before, after) = self.load_item(&file, variation, languages, &mut events)?;
                self.set_live_entry(None, &mut events);
                self.went_live(&mut events);
                Some(Change::ReplaceSlides { before, after })
            }
            Command::ShowPassage(_) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`live.show_passage` reached the core without its passage".into(),
                })?;
                let (before, after) = self.load_item(&file, None, None, &mut events)?;
                self.set_live_entry(None, &mut events);
                self.went_live(&mut events);
                Some(Change::ReplaceSlides { before, after })
            }
            Command::PreviewEntry(opal_api::PreviewEntry { entry }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`preview.load_entry` reached the core without its item".into(),
                })?;
                let found = self
                    .service_content()?
                    .entry(&entry)
                    .cloned()
                    .ok_or_else(|| no_entry(meta.id, &entry))?;
                let languages = (!found.languages.is_empty())
                    .then(|| found.languages.iter().map(ToString::to_string).collect());
                let variation = found.variation.as_ref().map(ToString::to_string);
                let deck = self.preview_deck(&file, variation, languages)?;
                self.set_preview(deck, Some(entry), &mut events);
                None
            }
            Command::PreviewItem(opal_api::PreviewItem {
                path: _,
                variation,
                languages,
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`preview.load_item` reached the core without its item".into(),
                })?;
                let deck = self.preview_deck(&file, variation, languages)?;
                self.set_preview(deck, None, &mut events);
                None
            }
            Command::PreviewPassage(_) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`preview.show_passage` reached the core without its passage".into(),
                })?;
                let deck = self.preview_deck(&file, None, None)?;
                self.set_preview(deck, None, &mut events);
                // It goes live as Preview shows it: there is no file to load.
                self.preview_from = PreviewFrom::Passage;
                None
            }
            Command::PreviewGoToSlide(opal_api::PreviewGoToSlide { index }) => {
                let count = self.preview.slides.len();
                if count == 0 {
                    return Err(ApiError::NoSlides);
                }
                if index >= count {
                    return Err(ApiError::SlideOutOfRange { index, count });
                }
                if self.preview.index != Some(index) {
                    self.preview_build = None;
                    self.choose_preview_slide(index, &mut events);
                }
                None
            }
            Command::PreviewNextSlide(_) => {
                self.step_preview(Direction::Forward, &mut events)?;
                None
            }
            Command::PreviewPreviousSlide(_) => {
                self.step_preview(Direction::Back, &mut events)?;
                None
            }
            // `CoreHandle::dispatch` sends what is in Preview live as other
            // commands; this one only arrives when Preview is empty.
            // The handle turns these into the commands that show them.
            Command::GoLive(_) | Command::NextItem(_) | Command::PreviousItem(_) => {
                return Err(ApiError::NoSlides);
            }
            Command::GoToEntry(opal_api::GoToEntry { entry }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`live.go_to_entry` reached the core without its item".into(),
                })?;
                let found = self
                    .service_content()?
                    .entry(&entry)
                    .cloned()
                    .ok_or_else(|| no_entry(meta.id, &entry))?;
                self.go_to_entry(&found, &file, &mut events)?;
                None
            }
            Command::NewService(opal_api::NewService { title, date }) => {
                // Named and dated from this computer's usual service day
                // and time, unless told otherwise.
                let (usual, usual_date, usual_time) = crate::service_name::new_service(
                    &self.settings.defaults,
                    crate::service_name::now(),
                );
                let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
                // A title of its own stays; the usual one follows the date.
                let title_auto = title.is_none();
                let title = title.unwrap_or(usual);
                let date = date.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
                let time = date.is_none().then_some(usual_time);
                let date = date.or(Some(usual_date));
                let item = opal_model::Item::new(
                    ItemId::generate(),
                    title,
                    opal_model::Body::Service {
                        core: opal_model::service::ServiceCore {
                            date,
                            time,
                            title_auto,
                            ..Default::default()
                        },
                        content: opal_model::service::ServiceContent::default(),
                    },
                );
                // Nothing in it yet, so nothing to save.
                let saved = item.to_canonical_string();
                self.service = Some((item, saved));
                self.service_file = None;
                self.set_live_entry(None, &mut events);
                self.detach_preview(&mut events);
                self.service_recovered = false;
                self.expanded.clear();
                events.push(self.service_event());
                self.refresh_fields(&mut events);
                None
            }
            Command::DiscardServiceChanges(_) => {
                // Its changes count as saved, so the autosave task keeps
                // nothing more, and the copy kept so far goes now: the
                // window may close before that task runs again.
                if let Some((item, saved)) = &mut self.service {
                    *saved = item.to_canonical_string();
                }
                self.service_recovered = false;
                if let Some(dir) = &self.autosave_dir {
                    crate::autosave::forget(dir);
                }
                events.push(self.service_event());
                None
            }
            Command::OpenService(opal_api::OpenService { path }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.open` reached the core without its service".into(),
                })?;
                let saved = file.item.to_canonical_string();
                let path = path.trim().to_owned();
                self.remember_service_file(&path);
                self.service_file = Some((path, file.path == WITHOUT_MEDIA));
                // Passages saved before they kept their words take them now:
                // a change, saved like any other.
                let mut service = file.item.clone();
                if let opal_model::Body::Service { content, .. } = &mut service.body {
                    for (entry, carried) in &file.carried {
                        if let Some(passage) = content
                            .entries
                            .iter_mut()
                            .find(|e| e.id == *entry)
                            .and_then(|e| e.passage.as_mut())
                        {
                            passage.carried.clone_from(carried);
                        }
                    }
                }
                self.service = Some((service, saved));
                self.set_live_entry(None, &mut events);
                self.detach_preview(&mut events);
                self.service_recovered = false;
                self.expanded.clear();
                events.push(self.service_event());
                self.refresh_fields(&mut events);
                None
            }
            Command::AddToService(opal_api::AddToService {
                variation,
                at,
                others,
                ..
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.add` reached the core without its item".into(),
                })?;
                // Several come as the members of the first.
                let files: Vec<&ItemFile> = if others.is_empty() {
                    vec![&file]
                } else {
                    file.members.iter().collect()
                };
                let slides_advance = self.settings.defaults.slides_advance;
                Some(self.change_service(meta.id, &mut events, |content| {
                    let first = at
                        .unwrap_or(content.entries.len())
                        .min(content.entries.len());
                    for (n, file) in files.iter().enumerate() {
                        let mut entry = opal_model::service::ServiceEntry::of_item(
                            content.new_entry_id(),
                            &file.item,
                        );
                        // The variation chosen is the first item's.
                        if n == 0 {
                            entry.variation = variation
                                .clone()
                                .filter(|v| !v.trim().is_empty())
                                .map(opal_model::VariationId::from);
                        }
                        // A video or sound that plays once plans its own length.
                        if let opal_model::Body::Media { content, .. } = &file.item.body
                            && content.plays()
                            && !content.looped.unwrap_or(false)
                        {
                            entry.length = content.duration.map(|d| {
                                let end = content.end.unwrap_or(d).min(d);
                                (end - content.start.unwrap_or(0.0)).max(0.0).round()
                            });
                        }
                        // Custom slides go round by themselves, if that is the
                        // default here.
                        if file.item.kind() == opal_model::Kind::Slides
                            && let Some(seconds) = slides_advance
                        {
                            entry.advance = Some(opal_model::service::Advance {
                                seconds,
                                looped: Some(true),
                                extra: opal_model::Extra::new(),
                            });
                        }
                        content.entries.insert(first + n, entry);
                    }
                    Ok(())
                })?)
            }
            Command::AddPassageToService(opal_api::AddPassageToService {
                bible,
                reference,
                verse_layout,
                second_bible,
                at,
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.add_passage` reached the core without its passage".into(),
                })?;
                let carried = carried_words(&file, "");
                Some(self.change_service(meta.id, &mut events, |content| {
                    let entry = opal_model::service::ServiceEntry::of_passage(
                        content.new_entry_id(),
                        opal_model::service::PassageRef {
                            bible,
                            reference,
                            verse_layout: verse_layout.map(|layout| layout.name().to_owned()),
                            second_bible: second_bible.filter(|id| !id.trim().is_empty()),
                            carried,
                            extra: opal_model::Extra::default(),
                        },
                        file.item.title.clone(),
                    );
                    let at = at
                        .unwrap_or(content.entries.len())
                        .min(content.entries.len());
                    content.entries.insert(at, entry);
                    Ok(())
                })?)
            }
            Command::AddServiceHeading(opal_api::AddServiceHeading { title, at }) => {
                Some(self.change_service(meta.id, &mut events, |content| {
                    let entry = opal_model::service::ServiceEntry::heading(
                        content.new_entry_id(),
                        title.trim(),
                    );
                    let at = at
                        .unwrap_or(content.entries.len())
                        .min(content.entries.len());
                    content.entries.insert(at, entry);
                    Ok(())
                })?)
            }
            Command::RemoveFromService(opal_api::RemoveFromService { entry, others }) => {
                Some(self.change_service(meta.id, &mut events, |content| {
                    take_entries(meta.id, content, &entry, &others)?;
                    Ok(())
                })?)
            }
            Command::MoveInService(opal_api::MoveInService { entry, to, others }) => {
                Some(self.change_service(meta.id, &mut events, |content| {
                    let moved = take_entries(meta.id, content, &entry, &others)?;
                    let to = to.min(content.entries.len());
                    content.entries.splice(to..to, moved);
                    Ok(())
                })?)
            }
            Command::EditHere(opal_api::EditHere { entry, item }) => {
                let own = own_words_item(meta.id, &item)?;
                if self.service_loop(&entry).is_some() {
                    // A loop only in this service: the loop itself changes.
                    let opal_model::Body::Loop {
                        content: looped, ..
                    } = own.body
                    else {
                        return Err(ApiError::InvalidArguments {
                            command: meta.id.to_owned(),
                            problem: format!("`{entry}` is a loop; give it a loop"),
                        });
                    };
                    let title = own.title.trim().to_owned();
                    Some(self.change_service(meta.id, &mut events, |content| {
                        let at = content
                            .position(&entry)
                            .ok_or_else(|| no_entry(meta.id, &entry))?;
                        let found = &mut content.entries[at];
                        if let Some(content) = found.loop_content_mut() {
                            *content = looped;
                        }
                        if !title.is_empty() {
                            found.title = Some(title);
                        }
                        Ok(())
                    })?)
                } else {
                    self.words_entry(meta.id, &entry, &own.id.to_string())?;
                    let snapshot =
                        serde_json::from_str(&own.to_canonical_string()).map_err(|error| {
                            ApiError::Internal {
                                problem: format!("the item's own copy could not be kept: {error}"),
                            }
                        })?;
                    Some(self.change_service(meta.id, &mut events, |content| {
                        let at = content
                            .position(&entry)
                            .ok_or_else(|| no_entry(meta.id, &entry))?;
                        let found = &mut content.entries[at];
                        found.snapshot = Some(snapshot);
                        found.use_snapshot = true;
                        found.own_copy = true;
                        Ok(())
                    })?)
                }
            }
            Command::UseLibraryCopy(opal_api::UseLibraryCopy { entry }) => {
                if self.service_loop(&entry).is_some() {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: format!(
                            "`{entry}` is a loop only in this service; keep it in the library \
                             first (`service.save_loop_to_library`)"
                        ),
                    });
                }
                Some(self.change_service(meta.id, &mut events, |content| {
                    let at = content
                        .position(&entry)
                        .ok_or_else(|| no_entry(meta.id, &entry))?;
                    let found = &mut content.entries[at];
                    found.snapshot = None;
                    found.use_snapshot = false;
                    found.own_copy = false;
                    Ok(())
                })?)
            }
            Command::NewLoop(opal_api::NewLoop { entries, title, at }) => {
                let looped = match item.as_deref() {
                    Some(file) => {
                        file.item
                            .body
                            .looped()
                            .cloned()
                            .ok_or_else(|| ApiError::Internal {
                                problem: "`service.new_loop` reached the core without its loop"
                                    .into(),
                            })?
                    }
                    None if entries.is_empty() => opal_model::loops::LoopContent::default(),
                    None => {
                        return Err(ApiError::Internal {
                            problem: "`service.new_loop` reached the core without its loop".into(),
                        });
                    }
                };
                let title = title
                    .map(|title| title.trim().to_owned())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(crate::service_name::loop_title);
                Some(self.change_service(meta.id, &mut events, |content| {
                    let id = content.new_entry_id();
                    let place = match entries.split_first() {
                        None => at.unwrap_or(content.entries.len()),
                        Some((first, others)) => {
                            // In the place of the first of them in the
                            // running order.
                            let first_at = entries
                                .iter()
                                .filter_map(|entry| content.position(entry))
                                .min()
                                .ok_or_else(|| no_entry(meta.id, first))?;
                            take_entries(meta.id, content, first, others)?;
                            first_at
                        }
                    };
                    let place = place.min(content.entries.len());
                    content.entries.insert(
                        place,
                        opal_model::service::ServiceEntry::of_loop(id, title, looped),
                    );
                    Ok(())
                })?)
            }
            Command::AddToLoop(opal_api::AddToLoop {
                loop_entry,
                entries,
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.add_to_loop` reached the core without its loop".into(),
                })?;
                if entries.contains(&loop_entry) {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: "a loop can't go inside itself".into(),
                    });
                }
                let own_copy = self.service_loop(&loop_entry).is_none();
                let snapshot =
                    serde_json::from_str::<serde_json::Value>(&file.item.to_canonical_string())
                        .map_err(|error| ApiError::Internal {
                            problem: format!("the loop's own copy could not be kept: {error}"),
                        })?;
                let looped =
                    file.item
                        .body
                        .looped()
                        .cloned()
                        .ok_or_else(|| ApiError::Internal {
                            problem: "`service.add_to_loop` reached the core without its loop"
                                .into(),
                        })?;
                Some(self.change_service(meta.id, &mut events, |content| {
                    if let Some((first, others)) = entries.split_first() {
                        take_entries(meta.id, content, first, others)?;
                    }
                    let at = content
                        .position(&loop_entry)
                        .ok_or_else(|| no_entry(meta.id, &loop_entry))?;
                    let found = &mut content.entries[at];
                    if own_copy {
                        // A library loop takes them in its own copy for
                        // this service.
                        found.snapshot = Some(snapshot);
                        found.use_snapshot = true;
                        found.own_copy = true;
                    } else if let Some(content) = found.loop_content_mut() {
                        *content = looped;
                    }
                    Ok(())
                })?)
            }
            Command::SaveLoopToLibrary(opal_api::SaveLoopToLibrary { entry }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.save_loop_to_library` reached the core without the \
                              library's loop"
                        .into(),
                })?;
                if self.service_loop(&entry).is_none() {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: format!("`{entry}` isn't a loop only in this service"),
                    });
                }
                let saved = file.item.id;
                let title = file.item.title.clone();
                Some(self.change_service(meta.id, &mut events, |content| {
                    let at = content
                        .position(&entry)
                        .ok_or_else(|| no_entry(meta.id, &entry))?;
                    let found = &mut content.entries[at];
                    // Now an ordinary entry showing the library's loop.
                    found.entry_type = None;
                    found.looped = None;
                    found.item = Some(saved);
                    found.title = Some(title);
                    found.snapshot = None;
                    found.use_snapshot = false;
                    found.own_copy = false;
                    Ok(())
                })?)
            }
            Command::SetServiceDetails(opal_api::SetServiceDetails { title, date, time }) => {
                Some(self.set_service_details(meta.id, title, date, time, &mut events)?)
            }
            Command::ExpandEntries(opal_api::ExpandEntries { entries }) => {
                self.expand_entries(meta.id, &entries, true, &mut events)?;
                None
            }
            Command::CollapseEntries(opal_api::CollapseEntries { entries }) => {
                self.expand_entries(meta.id, &entries, false, &mut events)?;
                None
            }
            Command::SetServiceEntry(change) => {
                if let Some(seconds) = change.advance.filter(|s| *s != 0.0) {
                    checked_advance(meta.id, seconds, false)?;
                }
                let seconds = [change.length, change.start, change.end];
                if seconds
                    .iter()
                    .flatten()
                    .any(|l| !(l.is_finite() && *l >= 0.0))
                {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: "lengths and times must be numbers of seconds, 0 or more".into(),
                    });
                }
                let transition = entry_transition(meta.id, &change)?;
                let item_transition = parse_transition(
                    meta.id,
                    change.item_transition.as_deref(),
                    change.item_transition_seconds,
                    change.item_transition_direction.as_deref(),
                )?;
                // Another range or translation: the handle has its words and
                // title.
                let passage = item
                    .as_deref()
                    .map(|file| (file.item.title.clone(), carried_words(file, &change.entry)));
                Some(self.change_service(meta.id, &mut events, |content| {
                    let at = content
                        .position(&change.entry)
                        .ok_or_else(|| no_entry(meta.id, &change.entry))?;
                    let entry = &mut content.entries[at];
                    if let Some((title, carried)) = passage {
                        change_passage_source(meta.id, entry, &change, title, carried)?;
                    }
                    change_entry(meta.id, entry, change, (transition, item_transition))?;
                    Ok(())
                })?)
            }
            Command::SetEntryBackground(opal_api::SetEntryBackground { entry, .. }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.set_entry_background` reached the core without its item"
                        .into(),
                })?;
                let (change, asset) = dropped_background(meta.id, &file.item)?;
                let mut change = self.change_service(meta.id, &mut events, |content| {
                    let at = content
                        .position(&entry)
                        .ok_or_else(|| no_entry(meta.id, &entry))?;
                    set_entry_background(&mut content.entries[at], change);
                    Ok(())
                })?;
                // The file travels with the service.
                if let (Some(asset), Some((service, _)), Change::Service { after, .. }) =
                    (asset, self.service.as_mut(), &mut change)
                {
                    service.add_asset(&asset);
                    after.add_asset(&asset);
                }
                Some(change)
            }
            Command::RefreshPassage(opal_api::RefreshPassage { entry }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.refresh_passage` reached the core without its words".into(),
                })?;
                let carried = carried_words(&file, &entry);
                Some(self.change_service(meta.id, &mut events, |content| {
                    let at = content
                        .position(&entry)
                        .ok_or_else(|| no_entry(meta.id, &entry))?;
                    let passage = content.entries[at].passage.as_mut().ok_or_else(|| {
                        ApiError::InvalidArguments {
                            command: meta.id.to_owned(),
                            problem: format!("`{entry}` is not a Bible passage"),
                        }
                    })?;
                    passage.carried = carried;
                    Ok(())
                })?)
            }
            Command::SetServiceTheme(opal_api::SetServiceTheme { theme, bible }) => {
                let theme = match theme.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                    Some(id) => Some(
                        ItemId::parse(id)
                            .map_err(|_| ApiError::ItemNotFound { id: id.to_owned() })?,
                    ),
                    None => None,
                };
                Some(self.change_service(meta.id, &mut events, |content| {
                    if bible {
                        content.themes.bible = theme;
                    } else {
                        content.themes.default = theme;
                    }
                    Ok(())
                })?)
            }
            Command::SaveServiceAs(opal_api::SaveServiceAs {
                path,
                without_media,
            }) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.save_as` reached the core without the saved service".into(),
                })?;
                let path = path.trim().to_owned();
                self.remember_service_file(&path);
                self.service_file = Some((path, without_media));
                self.saved_as(&file.item, &mut events);
                None
            }
            Command::SaveService(_) => {
                let file = item.ok_or_else(|| ApiError::Internal {
                    problem: "`service.save` reached the core without the saved service".into(),
                })?;
                if let Some((path, _)) = self.service_file.clone() {
                    self.remember_service_file(&path);
                }
                self.saved_as(&file.item, &mut events);
                None
            }
            Command::Undo(_) => {
                if self
                    .history
                    .next_undo()
                    .is_some_and(|e| e.change.library().is_some())
                {
                    return Err(library_lane_only(meta.id));
                }
                let entry = self.history.take_undo().ok_or(ApiError::NothingToUndo)?;
                self.revert(&entry.change, &mut events);
                self.history.push_redo(entry);
                events.push(self.history.event());
                None
            }
            Command::Redo(_) => {
                if self
                    .history
                    .next_redo()
                    .is_some_and(|e| e.change.library().is_some())
                {
                    return Err(library_lane_only(meta.id));
                }
                let entry = self.history.take_redo().ok_or(ApiError::NothingToRedo)?;
                self.reapply(&entry.change, &mut events);
                self.history.push_undo(entry);
                events.push(self.history.event());
                None
            }
            Command::ShowPanel(ShowPanel { panel }) => {
                // Locked panels still bring their tabs forward, but a closed
                // one stays closed.
                if !self.settings.panels_unlocked && !self.panels.is_open(&panel)? {
                    return Err(ApiError::PanelsLocked);
                }
                let next = self.panels.show(&panel)?;
                self.set_layout(next, &mut events);
                None
            }
            Command::ClosePanel(ClosePanel { panel }) => {
                self.check_unlocked()?;
                let next = self.panels.close(&panel)?;
                self.set_layout(next, &mut events);
                None
            }
            Command::MovePanel(MovePanel { panel, target }) => {
                self.check_unlocked()?;
                let next = self.panels.move_to(&panel, target)?;
                self.set_layout(next, &mut events);
                None
            }
            Command::SetRemoteControl(opal_api::SetRemoteControl { enabled }) => {
                if enabled != self.settings.remote_control {
                    let mut settings = self.settings.clone();
                    settings.remote_control = enabled;
                    self.store_settings(settings)?;
                    events.push(Event::RemoteControlChanged { enabled });
                }
                None
            }
            Command::SetKeepPointerOff(opal_api::SetKeepPointerOff { on }) => {
                let was = !self.settings.pointer_free;
                let on = on.unwrap_or(!was);
                if on != was {
                    let mut settings = self.settings.clone();
                    settings.pointer_free = !on;
                    self.store_settings(settings)?;
                    events.push(Event::KeepPointerOffChanged { on });
                }
                None
            }
            Command::SetPanelsLocked(opal_api::SetPanelsLocked { locked }) => {
                let was = !self.settings.panels_unlocked;
                let locked = locked.unwrap_or(!was);
                if locked != was {
                    let mut settings = self.settings.clone();
                    settings.panels_unlocked = !locked;
                    self.store_settings(settings)?;
                    events.push(Event::PanelsLockedChanged { locked });
                }
                None
            }
            Command::SetThemeShapes(change) => {
                self.set_theme_shapes(&change.shapes, &mut events)?;
                None
            }
            Command::SetEditorSplit(change) => {
                self.set_editor_split(&change, &mut events)?;
                None
            }
            Command::ResizeSplit(ResizeSplit {
                split,
                handle,
                position,
            }) => {
                // Locking keeps panels in their places, not their sizes.
                let next = self.panels.resize(split, handle, position)?;
                self.set_layout(next, &mut events);
                None
            }
            Command::ApplyLayoutPreset(opal_api::ApplyLayoutPreset { preset }) => {
                self.apply_preset(meta.id, preset.trim(), &mut events)?;
                None
            }
            Command::SaveLayoutPreset(opal_api::SaveLayoutPreset { name }) => {
                self.save_preset(meta.id, name.trim(), &mut events)?;
                None
            }
            Command::RenameLayoutPreset(opal_api::RenameLayoutPreset { preset, new_name }) => {
                self.rename_preset(meta.id, &preset, new_name.trim(), &mut events)?;
                None
            }
            Command::DeleteLayoutPreset(opal_api::DeleteLayoutPreset { preset }) => {
                let mut presets = self.settings.layout_presets.clone();
                let before = presets.saved.len();
                presets.saved.retain(|saved| saved.name != preset);
                if presets.saved.len() == before {
                    return Err(not_own_preset(meta.id, &preset));
                }
                if presets.current.as_deref() == Some(preset.as_str()) {
                    presets.current = None;
                }
                self.set_presets(presets, &mut events);
                None
            }
            Command::ResetLayout(_) => {
                // Opal's presets go back to how Opal made them, and the
                // panels to the preset in use as it was made (an
                // operator's own preset as they saved it). The operator's
                // own presets stay, and so does the choice of preset.
                let mut presets = self.settings.layout_presets.clone();
                presets.changed.clear();
                let current = presets.current.clone();
                let next = match current.as_deref() {
                    Some(name) => match opal_api::LayoutPreset::named(name) {
                        Some(builtin) => Some(self.panels.named_preset(builtin)),
                        None => presets
                            .saved
                            .iter()
                            .find(|saved| saved.name == name)
                            .and_then(|saved| self.panels.restore(saved.tree.clone()).ok()),
                    },
                    None => None,
                };
                let next = next.unwrap_or_else(|| {
                    presets.current = Some(opal_api::LayoutPreset::Workspace.name().to_owned());
                    self.panels.default.clone()
                });
                self.set_presets(presets, &mut events);
                self.set_layout(next, &mut events);
                None
            }
            Command::RestoreLayout(RestoreLayout { tree }) => {
                let next = self.panels.restore(tree)?;
                self.set_layout(next, &mut events);
                None
            }
            Command::SetOutputMonitor(SetOutputMonitor { output, monitor }) => {
                self.set_monitor(output.unwrap_or_else(OutputId::main), monitor, &mut events)?;
                None
            }
            Command::SetScreenRole(opal_api::SetScreenRole { monitor, role }) => {
                self.set_screen_role(monitor, role, &mut events)?;
                None
            }
            Command::OpenEditor(OpenEditor { id, entry }) => {
                // The interface opens (or raises) its editor window.
                let entry = entry.filter(|entry| !entry.trim().is_empty());
                let id = Some(id).filter(|id| !id.trim().is_empty());
                match (&id, &entry) {
                    (Some(id), Some(entry)) => {
                        self.words_entry(meta.id, entry, id)?;
                    }
                    // A loop only in this service has no library item.
                    (None, Some(entry)) => {
                        if self.service_loop(entry).is_none() {
                            return Err(ApiError::InvalidArguments {
                                command: meta.id.to_owned(),
                                problem: format!(
                                    "`{entry}` isn't a loop only in this service; give the \
                                     item's id too"
                                ),
                            });
                        }
                    }
                    (Some(_), None) => {}
                    (None, None) => {
                        return Err(ApiError::InvalidArguments {
                            command: meta.id.to_owned(),
                            problem: "give the item's id, or a service's loop entry".into(),
                        });
                    }
                }
                self.set_editing(id, entry, &mut events);
                None
            }
            Command::SetLiveTimings(opal_api::SetLiveTimings { on }) => {
                let timed = self
                    .deck
                    .item
                    .as_ref()
                    .is_some_and(|item| item.advance_after.iter().any(Option::is_some));
                if !timed {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.into(),
                        problem: "what is live has no timed slides".into(),
                    });
                }
                let was = self.live_timings_on();
                let on = on.unwrap_or(!was);
                if on != was {
                    self.live_timings = Some(on);
                    // The live slide has its whole time again.
                    self.shown_at = std::time::Instant::now();
                    events.push(Event::AdvanceChanged {
                        advance: self.advance,
                    });
                }
                None
            }
            Command::ShowLiveNotes(opal_api::ShowLiveNotes { on }) => {
                let was = self.notes_on(self.live_notes, self.deck.item.as_deref());
                let on = on.unwrap_or(!was);
                if on != was {
                    self.live_notes = Some(on);
                    events.push(Event::SlideNotesShown { preview: false, on });
                }
                None
            }
            Command::ShowPreviewNotes(opal_api::ShowPreviewNotes { on }) => {
                let was = self.notes_on(self.preview_notes, self.preview.item.as_deref());
                let on = on.unwrap_or(!was);
                if on != was {
                    self.preview_notes = Some(on);
                    events.push(Event::SlideNotesShown { preview: true, on });
                }
                None
            }
            Command::PlayPreviewTimings(opal_api::PlayPreviewTimings { on }) => {
                let timed = self
                    .preview
                    .item
                    .as_ref()
                    .is_some_and(|item| item.advance_after.iter().any(Option::is_some));
                if !timed {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.into(),
                        problem: "what is in Preview has no timed slides".into(),
                    });
                }
                let was = self.preview_timed.is_some();
                if on.unwrap_or(!was) != was {
                    self.preview_timed = (!was).then(std::time::Instant::now);
                    events.push(self.preview_event());
                }
                None
            }
            Command::ControlLoop(opal_api::ControlLoop { action, on }) => {
                let control = loop_control(meta.id, action, on)?;
                self.control_loop(meta.id, false, control, &mut events)?;
                None
            }
            Command::PreviewControlLoop(opal_api::PreviewControlLoop { action, on }) => {
                let control = loop_control(meta.id, action, on)?;
                self.control_loop(meta.id, true, control, &mut events)?;
                None
            }
            Command::OpenPalette(opal_api::OpenPalette { scope }) => {
                let scope = scope
                    .map(|scope| scope.trim().to_owned())
                    .filter(|scope| !scope.is_empty());
                if let Some(scope) = &scope
                    && !PALETTE_SCOPES.contains(&scope.as_str())
                {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: format!(
                            "`{scope}` isn't a kind of item to search for ({})",
                            PALETTE_SCOPES.join(", ")
                        ),
                    });
                }
                events.push(Event::PaletteOpened { scope });
                None
            }
            Command::ShowSharedChanges(opal_api::ShowSharedChanges { library }) => {
                events.push(Event::SharedChangesShown { library });
                None
            }
            Command::ShowHistory(opal_api::ShowHistory { id }) => {
                crate::library::query_id(&id)?;
                events.push(Event::HistoryShown { id });
                None
            }
            // The editor holds the unsaved loop, so it makes these changes;
            // the handle has checked them against the loop as saved.
            command @ (Command::AddLoopItems(_)
            | Command::RemoveLoopItems(_)
            | Command::MoveLoopItems(_)
            | Command::SetLoopTiming(_)
            | Command::SetLoopTransition(_)
            | Command::ResetLoopItems(_)
            | Command::SetLoopRepeat(_)
            | Command::SetLoopItem(_)) => {
                let added = item
                    .as_deref()
                    .map_or(&[][..], |file| file.members.as_slice());
                if let Some(request) = loop_request(&command, added)? {
                    self.ask_editor(request, &mut events)?;
                }
                None
            }
            Command::CloseEditor(_) => {
                self.set_editing(None, None, &mut events);
                None
            }
            // The editor holds the unsaved copy, so it makes these changes.
            Command::TransposeUp(opal_api::TransposeUp { arrangement }) => {
                self.ask_editor(
                    opal_api::EditorRequest::Transpose {
                        semitones: 1,
                        arrangement,
                    },
                    &mut events,
                )?;
                None
            }
            Command::TransposeDown(opal_api::TransposeDown { arrangement }) => {
                self.ask_editor(
                    opal_api::EditorRequest::Transpose {
                        semitones: -1,
                        arrangement,
                    },
                    &mut events,
                )?;
                None
            }
            Command::InsertCopyright(_) => {
                self.ask_editor(opal_api::EditorRequest::InsertCopyright, &mut events)?;
                None
            }
            Command::ChangeSlide(opal_api::ChangeSlide {
                apply_to: scope,
                changes,
                section,
                slide,
            }) => {
                if !changes.is_object() {
                    return Err(ApiError::InvalidArguments {
                        command: "editor.change_slide".into(),
                        problem: "changes are a JSON object, such as {\"footer\": false}".into(),
                    });
                }
                self.ask_editor(
                    opal_api::EditorRequest::ChangeSlide {
                        scope,
                        changes,
                        section,
                        slide,
                    },
                    &mut events,
                )?;
                None
            }
            Command::ResetSlide(opal_api::ResetSlide {
                apply_to: scope,
                section,
                slide,
            }) => {
                self.ask_editor(
                    opal_api::EditorRequest::ResetSlide {
                        scope,
                        section,
                        slide,
                    },
                    &mut events,
                )?;
                None
            }
            Command::ResetGroup(opal_api::ResetGroup {
                apply_to: scope,
                group,
                section,
                slide,
            }) => {
                self.ask_editor(
                    opal_api::EditorRequest::ResetGroup {
                        scope,
                        group,
                        section,
                        slide,
                    },
                    &mut events,
                )?;
                None
            }
            Command::ResetThemeGroup(opal_api::ResetThemeGroup { group, layer }) => {
                if layer.as_deref().is_some_and(|l| l.trim().is_empty()) {
                    return Err(ApiError::InvalidArguments {
                        command: "theme.reset_group".into(),
                        problem: "a layer is named by its id, such as `lyrics`; leave it out for the one the Text page shows".into(),
                    });
                }
                self.ask_editor(
                    opal_api::EditorRequest::ResetThemeGroup { group, layer },
                    &mut events,
                )?;
                None
            }
            Command::ToggleServiceTimes(_) => {
                let mut settings = self.settings.clone();
                settings.service_times_hidden = !settings.service_times_hidden;
                self.store_settings(settings)?;
                events.push(Event::ServiceTimesChanged {
                    shown: !self.settings.service_times_hidden,
                });
                None
            }
            Command::ToggleSectionNumbering(_) => {
                let mut settings = self.settings.clone();
                settings.sections_unnumbered = !settings.sections_unnumbered;
                self.store_settings(settings)?;
                events.push(Event::SectionNumberingChanged {
                    on: !self.settings.sections_unnumbered,
                });
                None
            }
            Command::ToggleEditorChords(_) => {
                let mut chords = self.settings.chords;
                chords.hidden_in_editor = !chords.hidden_in_editor;
                self.set_chords(chords, &mut events)?;
                None
            }
            Command::SetChords(opal_api::SetChords {
                notation,
                show_in_editor,
            }) => {
                let mut chords = self.settings.chords;
                if let Some(notation) = notation {
                    chords.notation = notation;
                }
                if let Some(show) = show_in_editor {
                    chords.hidden_in_editor = !show;
                }
                self.set_chords(chords, &mut events)?;
                None
            }
            Command::SetCcliLicence(SetCcliLicence { licence }) => {
                self.set_licence(licence, &mut events)?;
                None
            }
            Command::SetContributorName(opal_api::SetContributorName { name }) => {
                self.set_contributor_name(name, &mut events)?;
                None
            }
            Command::SetReopen(opal_api::SetReopen { reopen }) => {
                if self.settings.start_empty == reopen {
                    let mut settings = self.settings.clone();
                    settings.start_empty = !reopen;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::ReopenChanged { reopen });
                }
                None
            }
            Command::SetLiveBehaviour(change) => {
                self.set_live_behaviour(&change, &mut events)?;
                None
            }
            Command::SetBibleChoice(change) => {
                let choice = opal_api::BibleChoice {
                    bible: change.bible.clone(),
                    second_bible: change.second_bible.clone(),
                };
                if choice != *self.settings.bible_choice {
                    let mut settings = self.settings.clone();
                    settings.bible_choice = Box::new(choice.clone());
                    self.store_settings(settings)?;
                    events.push(Event::BibleChoiceChanged { choice });
                }
                None
            }
            Command::SetGeneral(change) => {
                self.set_general(&change, &mut events)?;
                None
            }
            Command::SetSpelling(opal_api::SetSpelling { on, language }) => {
                let language = language.map(|tag| tag.trim().to_owned());
                if language.as_deref() == Some("") {
                    return Err(ApiError::InvalidArguments {
                        command: "settings.set_spelling".into(),
                        problem: "language must be a tag such as en-AU, or null for the \
                                  computer's own language"
                            .into(),
                    });
                }
                let spelling = opal_api::SpellingSettings { on, language };
                if spelling != self.settings.spelling {
                    let mut settings = self.settings.clone();
                    settings.spelling = spelling.clone();
                    self.store_settings(settings)?;
                    events.push(Event::SpellingChanged { spelling });
                }
                None
            }
            // The handle has told the spell checker.
            Command::IgnoreSpelling(opal_api::IgnoreSpelling { word })
            | Command::LearnSpelling(opal_api::LearnSpelling { word }) => {
                events.push(Event::SpellingWordAccepted {
                    word: word.trim().to_owned(),
                });
                None
            }
            Command::ExportSettings(opal_api::ExportSettings { path }) => {
                crate::settings_file::export(&self.settings, std::path::Path::new(path.trim()))?;
                None
            }
            Command::ImportSettings(opal_api::ImportSettings { path }) => {
                let imported = crate::settings_file::read(std::path::Path::new(path.trim()))?;
                let next = crate::settings_file::merged(&self.settings, imported);
                if next != self.settings {
                    let changes = crate::settings_file::events(&self.settings, &next);
                    self.store_settings(next)?;
                    events.extend(changes);
                }
                None
            }
            Command::SetPresentations(change) => {
                self.set_presentations(&change, &mut events)?;
                None
            }
            Command::SetAppearance(opal_api::SetAppearance { appearance }) => {
                if self.settings.appearance != appearance {
                    let mut settings = self.settings.clone();
                    settings.appearance = appearance;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::AppearanceChanged { appearance });
                }
                None
            }
            Command::SetThemeLevel(opal_api::SetThemeLevel { level }) => {
                if self.settings.theme_level != level {
                    let mut settings = self.settings.clone();
                    settings.theme_level = level;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::ThemeLevelChanged { level });
                }
                None
            }
            Command::SetUsageTracking(opal_api::SetUsageTracking { on }) => {
                let on = on.unwrap_or(self.settings.usage_off);
                if self.settings.usage_off == on {
                    let mut settings = self.settings.clone();
                    settings.usage_off = !on;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::UsageTrackingChanged { on });
                }
                None
            }
            Command::SetShortcuts(opal_api::SetShortcuts { command, keys }) => {
                self.set_shortcuts(command, keys, &mut events)?;
                None
            }
            Command::SetSectionColours(opal_api::SetSectionColours {
                section_type,
                colour,
            }) => {
                self.set_section_colours(section_type, colour, &mut events)?;
                None
            }
            Command::SetLibraryColumns(opal_api::SetLibraryColumns { tab, columns }) => {
                self.set_columns(tab, columns, &mut events)?;
                None
            }
            Command::SetLibraryView(opal_api::SetLibraryView { tab, view }) => {
                self.set_library_view(tab, view, &mut events)?;
                None
            }
            Command::SetSoundOutput(opal_api::SetSoundOutput { device, role }) => {
                let device = device
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty());
                let current = match role {
                    opal_api::SoundRole::Live => &self.settings.sound_output,
                    opal_api::SoundRole::Preview => &self.settings.preview_sound_output,
                };
                if device != *current {
                    let mut settings = self.settings.clone();
                    match role {
                        opal_api::SoundRole::Live => settings.sound_output.clone_from(&device),
                        opal_api::SoundRole::Preview => {
                            settings.preview_sound_output.clone_from(&device);
                        }
                    }
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::SoundOutputChanged { device, role });
                }
                None
            }
            Command::SetDefaults(defaults) => {
                self.set_defaults(&defaults, &mut events)?;
                None
            }
            Command::StartTour(opal_api::StartTour { tour }) => {
                if tour == opal_api::Tour::MainWindow && !self.touring() {
                    self.show_sample_service(&mut events);
                }
                // The interface shows it.
                events.push(Event::TourStarted { tour });
                None
            }
            Command::EndTour(opal_api::EndTour { tour, finished }) => {
                self.put_back_service(&mut events);
                if finished && !self.settings.tours_done.contains(&tour) {
                    let mut settings = self.settings.clone();
                    settings.tours_done.push(tour);
                    settings.tours_done.sort();
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                }
                events.push(Event::TourEnded { tour, finished });
                None
            }
            Command::FinishSetup(_) => {
                if !self.settings.setup_done {
                    let mut settings = self.settings.clone();
                    settings.setup_done = true;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    self.settings = settings;
                    events.push(Event::SetupFinished {});
                }
                None
            }
            Command::SetObs(opal_api::SetObs { address, password }) => {
                self.set_obs(address, password, &mut events)?;
                None
            }
            Command::SetObsEnabled(opal_api::SetObsEnabled { enabled }) => {
                self.change_obs(&mut events, |obs| obs.off = !enabled)?;
                None
            }
            Command::SetNdi(opal_api::SetNdi { on }) => {
                self.change_ndi(&mut events, |ndi| ndi.on = on)?;
                self.sync_ndi_outputs(&mut events)?;
                None
            }
            Command::SetNdiStream(change) => {
                self.set_ndi_stream(change, &mut events)?;
                None
            }
            Command::SetObsTextSource(opal_api::SetObsTextSource { source }) => {
                let source = trimmed(source);
                self.change_obs(&mut events, |obs| obs.text_source = source)?;
                None
            }
            Command::SetObsScene(opal_api::SetObsScene { moment, scene }) => {
                let scene = trimmed(scene);
                self.change_obs(&mut events, |obs| match scene {
                    Some(scene) => {
                        obs.scenes.insert(moment, scene);
                    }
                    None => {
                        obs.scenes.remove(&moment);
                    }
                })?;
                None
            }

            // The running order was printed or saved: its choices are kept
            // for next time.
            Command::ExportServiceOrder(opal_api::ExportServiceOrder { options, .. })
            | Command::PrintServiceOrder(opal_api::PrintServiceOrder { options }) => {
                self.remember(|settings| settings.print = options);
                None
            }

            // The handle has written the file, or asked OBS; nothing in the
            // state changes.
            Command::ExportCcliUsage(_)
            | Command::ExportServiceSlides(_)
            | Command::ExportItemSlides(_)
            | Command::ShowInFolder(_)
            | Command::ShowLibraryFiles(_)
            | Command::ShowLibraryFolder(_)
            | Command::SetUpSlideShow(_)
            | Command::EditPresentationFile(_)
            | Command::OpenUserGuide(_)
            | Command::OpenDownloadPage(_)
            | Command::ShowCrashReport(_)
            | Command::DismissCrashReports(_)
            | Command::SwitchObsScene(_)
            | Command::DownloadBible(_)
            | Command::DownloadLanguageModel(_)
            | Command::CancelLanguageModel(_)
            | Command::MarkSharedSeen(_)
            | Command::RemoveLanguageModel(_)
            | Command::RunPlugin(_)
            | Command::ShowPluginFolder(_)
            | Command::OpenPluginWebsite(_)
            | Command::OpenNdiWebsite(_)
            | Command::CancelImport(_)
            | Command::NewPlugin(_)
            | Command::PackPlugin(_) => None,
            Command::InstallPlugin(_) | Command::LoadPluginFolder(_) => {
                events.push(Event::PluginsChanged {});
                None
            }
            Command::RemovePlugin(opal_api::RemovePlugin { id }) => {
                self.change_plugin(&id, &mut events, |choice| {
                    *choice = opal_api::PluginChoice::default();
                })?;
                events.push(Event::PluginsChanged {});
                None
            }
            Command::NotifyFromPlugin(opal_api::NotifyFromPlugin {
                id,
                text,
                problem,
                stopped,
            }) => {
                let name = self
                    .plugins
                    .name(&id)
                    .ok_or_else(|| ApiError::PluginNotFound { id: id.clone() })?;
                events.push(Event::PluginNotice {
                    plugin: id,
                    name,
                    text,
                    problem: problem || stopped,
                    stopped,
                });
                None
            }
            Command::SetPluginEnabled(opal_api::SetPluginEnabled { id, enabled }) => {
                if !self.plugins.has(&id) {
                    return Err(ApiError::PluginNotFound { id });
                }
                self.change_plugin(&id, &mut events, |choice| choice.off = !enabled)?;
                None
            }
            Command::SetPluginSetting(opal_api::SetPluginSetting { id, key, value }) => {
                let schema = self.plugins.settings_schema(&id)?;
                crate::plugins::check_setting(schema.as_ref(), &key, &value)?;
                self.change_plugin(&id, &mut events, |choice| {
                    if value.is_null() {
                        choice.settings.remove(&key);
                    } else {
                        choice.settings.insert(key, value);
                    }
                })?;
                None
            }
            Command::SetLanguageModel(change) => {
                self.set_language_model(change, &mut events)?;
                None
            }
            Command::ForgetLibrary(opal_api::ForgetLibrary { path }) => {
                self.forget_library(meta.id, &path, &mut events)?;
                None
            }
            // The handle has moved the folder (and opened it there, if it
            // was open); the list follows it.
            Command::MoveLibrary(opal_api::MoveLibrary { path, into }) => {
                let name = std::path::Path::new(&path)
                    .file_name()
                    .map_or_default(std::ffi::OsStr::to_os_string);
                let moved = opal_model::real_path::plain(
                    &std::path::Path::new(&into).join(name).to_string_lossy(),
                );
                self.remember(|settings| {
                    for known in &mut settings.libraries {
                        if same_path(known, &path) {
                            known.clone_from(&moved);
                        }
                    }
                    // Opening it there may have listed it already.
                    let mut seen = std::collections::HashSet::new();
                    settings
                        .libraries
                        .retain(|known| seen.insert(known.clone()));
                    if settings
                        .last_library
                        .as_deref()
                        .is_some_and(|last| same_path(last, &path))
                    {
                        settings.last_library = Some(moved.clone());
                    }
                });
                events.push(Event::LibrariesChanged {});
                None
            }
            // The handle has already checked the picture and kept a copy.
            // The handle asks the access port and announces the change; it
            // converts a presentation and adds the PDF through the library.
            Command::CreateMcpToken(_)
            | Command::RevokeMcpToken(_)
            | Command::SetMcpNetwork(_)
            | Command::ConvertToPdf(_)
            | Command::AddPresentation(_)
            | Command::SetPreviewTheme(_)
            | Command::SetLiveTheme(_)
            | Command::SetPreviewBackground(_)
            | Command::SetLiveBackground(_) => {
                return Err(ApiError::Internal {
                    problem: format!("`{}` is handled by the core handle", meta.id),
                });
            }
            Command::SetLogo(opal_api::SetLogo { path, name }) => {
                self.set_logo(path, name, &mut events)?;
                None
            }
            Command::SetLogoLook(opal_api::SetLogoLook { fit, background }) => {
                let background = background
                    .map(|b| b.trim().to_owned())
                    .filter(|b| !b.is_empty());
                if let Some(colour) = &background
                    && !(colour.len() == 7
                        && colour.starts_with('#')
                        && colour[1..].chars().all(|c| c.is_ascii_hexdigit()))
                {
                    return Err(ApiError::InvalidArguments {
                        command: "settings.set_logo_look".into(),
                        problem: format!("`{colour}` is not a colour like #1A2B3C"),
                    });
                }
                if self.settings.logo_fit != fit || self.settings.logo_background != background {
                    let mut settings = self.settings.clone();
                    settings.logo_fit = fit;
                    settings.logo_background = background;
                    if let Some(file) = &self.settings_file {
                        save_settings(file, &settings).map_err(|error| ApiError::Internal {
                            problem: format!(
                                "could not save settings to {}: {error}",
                                file.display()
                            ),
                        })?;
                    }
                    events.push(Event::LogoChanged {
                        logo: settings.logo.clone(),
                    });
                    self.settings = settings;
                }
                None
            }
            Command::SetOutputTheme(opal_api::SetOutputTheme { output, theme }) => {
                let output = output.unwrap_or_else(OutputId::main);
                let fetched = item.and_then(|file| file.theme.clone());
                if theme.is_some() && fetched.is_none() {
                    return Err(ApiError::Internal {
                        problem: "`output.set_theme` reached the core without its theme".into(),
                    });
                }
                self.change_output(&output, &mut events, |settings, look| {
                    settings.theme.clone_from(&theme);
                    look.theme.clone_from(&fetched);
                })?;
                None
            }
            Command::SetOutputStage(opal_api::SetOutputStage { output, stage }) => {
                let output = output.unwrap_or_else(OutputId::main);
                self.change_output(&output, &mut events, |settings, look| {
                    settings.stage = stage;
                    look.stage = stage;
                })?;
                None
            }
            Command::SetOutputSafeArea(opal_api::SetOutputSafeArea {
                output,
                top,
                right,
                bottom,
                left,
            }) => {
                let insets = [top, right, bottom, left];
                if insets.iter().any(|inset| !(0.0..=0.45).contains(inset)) {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: "each inset must be between 0 and 0.45".into(),
                    });
                }
                let output = output.unwrap_or_else(OutputId::main);
                let safe = opal_api::SafeAreaInsets {
                    top,
                    right,
                    bottom,
                    left,
                };
                self.change_output(&output, &mut events, |settings, look| {
                    settings.safe_area = safe;
                    look.safe_area = safe;
                })?;
                None
            }
            Command::SetOutputKeying(opal_api::SetOutputKeying { output, keying }) => {
                let output = output.unwrap_or_else(OutputId::main);
                self.change_output(&output, &mut events, |settings, look| {
                    settings.keying = keying;
                    look.keying = keying;
                })?;
                None
            }
            Command::SetOutputRegion(opal_api::SetOutputRegion { output, region }) => {
                if region.is_some_and(|region| !region.is_valid()) {
                    return Err(ApiError::InvalidArguments {
                        command: meta.id.to_owned(),
                        problem: "a region lies inside its monitor (fractions from 0 to 1) and \
                                  is at least 0.05 of it each way"
                            .into(),
                    });
                }
                let output = output.unwrap_or_else(OutputId::main);
                self.change_output(&output, &mut events, |settings, _| {
                    settings.region = region;
                })?;
                None
            }
            // The library lane handles these (they do IO); the handle never
            // sends them here.
            Command::OpenLibrary(_)
            | Command::CreateLibrary(_)
            | Command::SaveItem(_)
            | Command::SetLibraryHistory(_)
            | Command::MakeVersionCurrent(_)
            | Command::CopyItems(_)
            | Command::CopyVersionAsNew(_)
            | Command::DeleteItem(_)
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
            | Command::ImportBible(_)
            | Command::SetBibleDetails(_)
            | Command::RemoveBible(_)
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
            | Command::DeleteUsage(_)
            | Command::ExportSongList(_)
            | Command::ExportOpenLyrics(_)
            | Command::SetDefaultTheme(_)
            | Command::SetBibleTheme(_)
            | Command::AddStarterThemes(_)
            | Command::AddStarterStyles(_)
            | Command::AddBundledBibles(_)
            | Command::ImportFiles(_)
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
            | Command::TrashUnreadableFiles(_)
            | Command::AddLanguage(_) => return Err(library_lane_only(meta.id)),
            // No wildcard: a new command fails to compile here until handled.
        };
        self.forget_gone_entries(linked.as_deref(), &mut events);

        debug_assert_eq!(
            change.is_some(),
            meta.undoable,
            "`{}` must record a change exactly when its metadata says undoable",
            meta.id
        );
        if let Some(change) = change {
            self.history.record(Entry {
                command: meta.id,
                change,
            });
            events.push(self.history.event());
        }
        if !events.is_empty() {
            self.revision += 1;
        }
        Ok(Receipt {
            revision: self.revision,
            events,
        })
    }

    /// Records what the library lane did: its events, and its file edits
    /// for undo when `command` is undoable. Returns the receipt.
    pub fn commit(
        &mut self,
        command: Option<&'static str>,
        mut events: Vec<Event>,
        edits: Option<Edits>,
    ) -> Receipt {
        if let (Some(command), Some(edits)) = (command, edits)
            && !edits.is_empty()
        {
            self.history.record(Entry {
                command,
                change: Change::Library(edits),
            });
            events.push(self.history.event());
        }
        self.finish(events)
    }

    /// A library was opened: undo can no longer reach other libraries.
    pub fn library_opened(&mut self, library: ItemId, mut events: Vec<Event>) -> Receipt {
        if self.history.retain_library(Some(library)) {
            events.push(self.history.event());
        }
        // Reopened at the next start; a service from another library is not.
        let root = events.iter().find_map(|event| match event {
            Event::LibraryOpened { root, .. } => Some(root.clone()),
            _ => None,
        });
        if let Some(root) = root {
            let new = !self.settings.libraries.contains(&root);
            self.remember(|settings| {
                if settings.last_library.as_deref() != Some(root.as_str()) {
                    settings.last_service = None;
                }
                if new {
                    settings.libraries.push(root.clone());
                }
                settings.last_library = Some(root);
            });
            if new {
                events.push(Event::LibrariesChanged {});
            }
        }
        // The editor's item belonged to the library before.
        self.set_editing(None, None, &mut events);
        self.finish(events)
    }

    /// Starts an undo (or redo). A live change is undone at once; a library
    /// change is taken off the history and handed back for the library lane
    /// to reverse, which then calls [`State::finish_undo`] or
    /// [`State::abort_undo`].
    pub fn begin_undo(&mut self, redo: bool) -> Result<UndoStep, ApiError> {
        let next = if redo {
            self.history.next_redo()
        } else {
            self.history.next_undo()
        };
        if next.is_some_and(|entry| entry.change.library().is_some()) {
            let entry = if redo {
                self.history.take_redo()
            } else {
                self.history.take_undo()
            };
            Ok(UndoStep::Library(entry.expect("checked above")))
        } else {
            let command = if redo {
                Command::Redo(opal_api::Redo {})
            } else {
                Command::Undo(opal_api::Undo {})
            };
            self.dispatch_with(command, None).map(UndoStep::Done)
        }
    }

    /// Finishes a library undo or redo the lane carried out.
    pub fn finish_undo(&mut self, redo: bool, entry: Entry, mut events: Vec<Event>) -> Receipt {
        if redo {
            self.history.push_undo(entry);
        } else {
            self.history.push_redo(entry);
        }
        events.push(self.history.event());
        self.finish(events)
    }

    /// Puts back a library change the lane could not undo or redo.
    pub fn abort_undo(&mut self, redo: bool, entry: Entry) {
        if redo {
            self.history.push_redo(entry);
        } else {
            self.history.push_undo(entry);
        }
    }

    fn finish(&mut self, events: Vec<Event>) -> Receipt {
        if !events.is_empty() {
            self.revision += 1;
        }
        Receipt {
            revision: self.revision,
            events,
        }
    }

    /// Loads `file`'s slides live with `variation` and `languages`. Returns
    /// the deck before and after.
    fn load_item(
        &mut self,
        file: &ItemFile,
        variation: Option<String>,
        languages: Option<Vec<String>>,
        events: &mut Vec<Event>,
    ) -> Result<(Deck, Deck), ApiError> {
        let after = self.item_deck(file, variation, languages)?;
        let before = self.replace_deck(after.clone(), events);
        Ok((before, after))
    }

    /// `file`'s slides with `variation` and `languages`, as a deck at its
    /// first slide, for live or Preview.
    /// What Preview shows of `file`: its slides, or for a loop with no
    /// items yet, its title and no slides (an empty loop is being filled
    /// in, which is not a problem).
    fn preview_deck(
        &self,
        file: &ItemFile,
        variation: Option<String>,
        languages: Option<Vec<String>>,
    ) -> Result<Deck, ApiError> {
        match self.item_deck(file, variation, languages) {
            Err(ApiError::ItemHasNoSlides { .. }) if ItemSlides::empty_loop(file).is_some() => {
                Ok(Deck {
                    index: None,
                    slides: Vec::new(),
                    item: ItemSlides::empty_loop(file).map(Arc::new),
                })
            }
            deck => deck,
        }
    }

    fn item_deck(
        &self,
        file: &ItemFile,
        variation: Option<String>,
        languages: Option<Vec<String>>,
    ) -> Result<Deck, ApiError> {
        let mut item = ItemSlides::resolve(file, variation, languages)?;
        item.apply_song_settings(&self.settings.defaults);
        let outputs = self
            .settings
            .outputs
            .iter()
            .map(|(output, settings)| {
                let look = crate::items::OutputLook {
                    theme: file.output_themes.get(output).cloned(),
                    safe_area: settings.safe_area,
                    stage: settings.stage,
                    keying: settings.keying,
                };
                (output.clone(), look)
            })
            .collect();
        item.set_outputs(self.settings.ccli_licence.as_ref(), &outputs);
        item.set_fields(&self.field_values());
        item.flow(&*self.text.0);
        // A presentation in its own app starts where the app's show is.
        let first = file.show.as_ref().map_or(0, |show| {
            (show.place.slide.saturating_sub(1) as usize).min(item.texts.len().saturating_sub(1))
        });
        Ok(Deck {
            index: (!item.texts.is_empty()).then_some(first),
            slides: item.texts.clone(),
            item: Some(Arc::new(item)),
        })
    }

    /// Entry `entry`'s slides from `file`, as Preview would show them, for
    /// a presentation file.
    pub(crate) fn entry_slides_for_export(
        &self,
        entry: &str,
        file: &ItemFile,
    ) -> Result<Arc<ItemSlides>, ApiError> {
        let found = self
            .service_content()?
            .entry(entry)
            .cloned()
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: entry.to_owned(),
            })?;
        let languages = (!found.languages.is_empty())
            .then(|| found.languages.iter().map(ToString::to_string).collect());
        let variation = found.variation.as_ref().map(ToString::to_string);
        self.item_deck(file, variation, languages)?
            .item
            .ok_or(ApiError::ItemHasNoSlides {
                kind: file.item.kind().to_string(),
            })
    }

    /// A library item's slides from `file`, as Preview would show them,
    /// for a presentation file.
    pub(crate) fn item_slides_for_export(
        &self,
        file: &ItemFile,
    ) -> Result<Arc<ItemSlides>, ApiError> {
        self.item_deck(file, None, None)?
            .item
            .ok_or(ApiError::ItemHasNoSlides {
                kind: file.item.kind().to_string(),
            })
    }

    /// Puts `deck` in Preview, from `entry` if it came from the service.
    fn set_preview(&mut self, deck: Deck, entry: Option<String>, events: &mut Vec<Event>) {
        self.preview = deck;
        self.preview_timed = None;
        self.preview_build = None;
        self.preview_notes = None;
        self.preview_from = entry.map_or(PreviewFrom::Item, PreviewFrom::Entry);
        self.preview_item.send_replace(self.preview.item.clone());
        events.push(self.preview_event());
        self.start_loop(true, events);
    }

    fn preview_event(&self) -> Event {
        Event::PreviewChanged {
            count: self.preview.slides.len(),
            index: self.preview.index,
            build: self.preview_build(),
        }
    }

    /// Chooses slide `index` in Preview.
    fn choose_preview_slide(&mut self, index: usize, events: &mut Vec<Event>) {
        self.preview.index = Some(index);
        // Played by its timings, the slide has its whole time.
        if self.preview_timed.is_some() {
            self.preview_timed = Some(std::time::Instant::now());
        }
        events.push(self.preview_event());
        self.loop_shown(true, std::time::Instant::now(), events);
    }

    /// How many clicks Preview's slide's builds take.
    fn preview_builds(&self) -> usize {
        match (self.preview.index, &self.preview.item) {
            (Some(index), Some(item)) => item.builds(index),
            _ => 0,
        }
    }

    /// How many clicks of Preview's slide's builds have played: none for
    /// a slide nobody has stepped through.
    pub fn preview_build(&self) -> usize {
        match (self.preview_build, self.preview.index) {
            (Some((at, played)), Some(index)) if at == index => played.min(self.preview_builds()),
            _ => 0,
        }
    }

    /// Moves Preview on or back: a click of its slide's builds first, then
    /// a slide. It stays at either end.
    fn step_preview(
        &mut self,
        direction: Direction,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        if self.preview.slides.is_empty() {
            return Err(ApiError::NoSlides);
        }
        // With no slide chosen yet, either way chooses the first.
        let Some(index) = self.preview.index else {
            self.choose_preview_slide(0, events);
            return Ok(());
        };
        let count = self.preview.slides.len();
        let played = (self.preview_build(), self.preview_builds());
        match stepped(direction, (index, count), played, false) {
            Stepped::Click(played) => {
                self.preview_build = Some((index, played));
                if self.preview_timed.is_some() {
                    self.preview_timed = Some(std::time::Instant::now());
                }
                events.push(self.preview_event());
            }
            Stepped::Slide(next) => {
                let built = built_coming(direction, self.preview.item.as_deref(), next);
                self.preview_build = Some((next, built));
                self.choose_preview_slide(next, events);
            }
            Stepped::Stay => {}
        }
        Ok(())
    }

    /// What is in Preview, for `preview.state`.
    pub fn preview_state(&self) -> opal_api::PreviewState {
        opal_api::PreviewState {
            revision: self.revision,
            slides: self.preview.slides.clone(),
            raised: self
                .preview
                .item
                .as_ref()
                .filter(|item| item.texts == self.preview.slides)
                .map_or_else(Vec::new, |item| item.raised()),
            notes: self
                .preview
                .item
                .as_ref()
                .filter(|item| item.texts == self.preview.slides)
                .map_or_else(Vec::new, |item| item.notes().to_vec()),
            notes_marks: self
                .preview
                .item
                .as_ref()
                .filter(|item| item.texts == self.preview.slides)
                .map_or_else(Vec::new, |item| item.notes_marks().to_vec()),
            index: self.preview.index,
            build: self.preview_build(),
            builds: self.preview_builds(),
            item: self.preview.item.as_ref().map(|item| item.info.clone()),
            entry: self.preview_entry().map(str::to_owned),
            library_item: self
                .preview
                .item
                .as_ref()
                .filter(|item| {
                    let path = &item.info.path;
                    !path.is_empty() && !path.starts_with("bible:") && item.members.is_empty()
                })
                .map(|item| item.item.id.to_string()),
            media: None,
            timings: self
                .preview
                .item
                .as_ref()
                .map_or_default(|item| item.advance_after.clone()),
            timings_on: self
                .preview
                .item
                .as_ref()
                .is_some_and(|item| self.timings_on(item)),
            notes_on: self.notes_on(self.preview_notes, self.preview.item.as_deref()),
            timings_playing: self.preview_timed.is_some(),
            timing_left: self.preview_timing_due().map(|due| {
                due.saturating_duration_since(std::time::Instant::now())
                    .as_secs_f64()
            }),
            looping: self.loop_status(true, std::time::Instant::now()),
        }
    }

    /// The open service's content.
    fn service_content(&self) -> Result<&opal_model::service::ServiceContent, ApiError> {
        self.service
            .as_ref()
            .and_then(|(item, _)| item.body.service())
            .ok_or(ApiError::NoService)
    }

    /// The service entries Preview and Live show, if they show one.
    pub fn shown_entries(&self) -> (Option<String>, Option<String>) {
        (
            self.preview_entry().map(str::to_owned),
            self.live_entry.clone(),
        )
    }

    /// The service entry live now, and the revision, for moving to the
    /// next or previous entry.
    pub fn live_entry(&self) -> (Option<String>, u64) {
        (self.live_entry.clone(), self.revision)
    }

    /// Where the next and previous items follow on from when the live
    /// entry was taken out of the service while live.
    pub fn live_place(&self) -> Option<LivePlace> {
        self.live_place.clone()
    }

    /// Whether Preview came from a service entry that has since left the
    /// open service.
    pub fn preview_detached(&self) -> bool {
        matches!(
            self.preview_from,
            PreviewFrom::GoneEntry | PreviewFrom::Passage
        )
    }

    /// The service entry in Preview.
    fn preview_entry(&self) -> Option<&str> {
        match &self.preview_from {
            PreviewFrom::Entry(entry) => Some(entry),
            PreviewFrom::Item | PreviewFrom::GoneEntry | PreviewFrom::Passage => None,
        }
    }

    /// The open service's entries that show something (not headings), in
    /// order, when Preview or Live is linked to one of them: what
    /// [`State::forget_gone_entries`] checks after a command.
    fn linked_entries(&self) -> Option<Vec<String>> {
        if self.preview_entry().is_none() && self.live_entry.is_none() {
            return None;
        }
        Some(self.service_content().map_or_else(
            |_| Vec::new(),
            |content| {
                content
                    .entries
                    .iter()
                    .filter(|entry| !entry.is_heading())
                    .map(|entry| entry.id.clone())
                    .collect()
            },
        ))
    }

    /// Drops Preview's and Live's links to service entries that are no
    /// longer in the open service, so a later entry given the same id is
    /// never taken for them. Preview keeps showing its item; Live
    /// remembers where its entry was (`before`: the entries before the
    /// command), for the next and previous items.
    fn forget_gone_entries(&mut self, before: Option<&[String]>, events: &mut Vec<Event>) {
        let Some(before) = before else {
            return;
        };
        let content = self.service_content().ok();
        let exists = |id: &str| content.is_some_and(|content| content.entry(id).is_some());
        let preview_gone = self.preview_entry().is_some_and(|id| !exists(id));
        let live_gone = self
            .live_entry
            .clone()
            .filter(|id| !exists(id))
            .map(|live| {
                before
                    .iter()
                    .position(|id| *id == live)
                    .map(|at| LivePlace {
                        previous: before[..at].iter().rev().find(|id| exists(id)).cloned(),
                        next: before[at + 1..].iter().find(|id| exists(id)).cloned(),
                    })
            });
        if preview_gone {
            self.detach_preview(events);
        }
        if let Some(place) = live_gone {
            self.set_live_entry(None, events);
            self.live_place = place;
        }
    }

    /// Sends Preview's item live as Preview shows it, at the slide chosen
    /// there: for Preview from a service entry that has since left the
    /// open service. Undone like `live.load_item`.
    pub fn preview_live(&mut self) -> Result<Receipt, ApiError> {
        let item = self.preview.item.as_ref().ok_or(ApiError::NoSlides)?;
        let mut item = crate::items::ItemSlides::clone(item);
        item.started = std::time::Instant::now();
        let after = Deck {
            slides: self.preview.slides.clone(),
            index: self.preview.index,
            item: Some(Arc::new(item)),
        };
        let mut events = Vec::new();
        let before = self.replace_deck(after.clone(), &mut events);
        self.set_live_entry(None, &mut events);
        self.went_live(&mut events);
        self.history.record(Entry {
            command: "live.load_item",
            change: Change::ReplaceSlides { before, after },
        });
        events.push(self.history.event());
        Ok(self.finish(events))
    }

    /// Unlinks Preview from its service entry, keeping what it shows.
    fn detach_preview(&mut self, events: &mut Vec<Event>) {
        if self.preview_entry().is_some() {
            self.preview_from = PreviewFrom::GoneEntry;
            events.push(self.preview_event());
        }
    }

    /// Changes `command`'s keys (`None` puts back its defaults) and saves
    /// the settings.
    fn set_shortcuts(
        &mut self,
        command: String,
        keys: Option<Vec<String>>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        if opal_api::registry().get(&command).is_none()
            && opal_api::list_key(&command).is_none()
            && self.plugins.command(&command).is_none()
        {
            return Err(ApiError::InvalidArguments {
                command: "settings.set_shortcuts".into(),
                problem: format!("there is no command `{command}`"),
            });
        }
        let keys = keys.map(|keys| {
            keys.into_iter()
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty())
                .collect::<Vec<_>>()
        });
        let mut settings = self.settings.clone();
        match keys {
            Some(keys) => settings.shortcuts.insert(command.clone(), keys),
            None => settings.shortcuts.remove(&command),
        };
        if settings == self.settings {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::ShortcutsChanged { command });
        Ok(())
    }

    /// Changes the colour `section_type` (every type for `None`) is shown
    /// in, or puts back Opal's own for `None`, and saves the settings.
    fn set_section_colours(
        &mut self,
        section_type: Option<String>,
        colour: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: "settings.set_section_colours".into(),
            problem,
        };
        let types: Vec<String> = match section_type {
            Some(section_type) => {
                let section_type = section_type.trim().to_lowercase();
                if !opal_model::SectionType::from(section_type.as_str()).is_known() {
                    return Err(invalid(format!(
                        "there is no section type `{section_type}`"
                    )));
                }
                vec![section_type]
            }
            None => opal_model::SectionType::KNOWN
                .iter()
                .map(|t| t.as_str().to_owned())
                .collect(),
        };
        let colour = match colour {
            Some(colour) => Some(
                normalise_colour(&colour)
                    .ok_or_else(|| invalid(format!("`{colour}` is not a colour like #3f7fc8")))?,
            ),
            None => None,
        };
        let mut settings = self.settings.clone();
        for section_type in types {
            match &colour {
                Some(colour) => settings
                    .section_colours
                    .insert(section_type, colour.clone()),
                None => settings.section_colours.remove(&section_type),
            };
        }
        if settings == self.settings {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        let colours = settings.section_colours.clone();
        self.settings = settings;
        events.push(Event::SectionColoursChanged { colours });
        Ok(())
    }

    /// The open service, for the handle (going live, saving).
    pub fn open_service(&self) -> Option<opal_model::Item> {
        self.service.as_ref().map(|(item, _)| item.clone())
    }

    /// Changes the open service's content with `f`, returning the change to
    /// undo.
    fn change_service(
        &mut self,
        _command: &str,
        events: &mut Vec<Event>,
        f: impl FnOnce(&mut opal_model::service::ServiceContent) -> Result<(), ApiError>,
    ) -> Result<Change, ApiError> {
        // The sample service stays as it is, so nothing about it reaches
        // the undo history.
        if self.touring() {
            return Err(ApiError::TourShowing);
        }
        let (item, _) = self.service.as_mut().ok_or(ApiError::NoService)?;
        let before = item.clone();
        let mut after = item.clone();
        if let opal_model::Body::Service { content, .. } = &mut after.body {
            f(content)?;
        }
        *item = after.clone();
        events.push(self.service_event());
        Ok(Change::Service {
            before: Box::new(before),
            after: Box::new(after),
        })
    }

    /// Shows (or hides) `entries`' slides in the Service panel; every
    /// entry's (except headings, which have none) when `entries` is empty.
    fn expand_entries(
        &mut self,
        command: &str,
        entries: &[String],
        expand: bool,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let (item, _) = self.service.as_ref().ok_or(ApiError::NoService)?;
        let content = item.body.service().ok_or(ApiError::NoService)?;
        let chosen: Vec<String> = if entries.is_empty() {
            content
                .entries
                .iter()
                .filter(|e| !e.is_heading())
                .map(|e| e.id.clone())
                .collect()
        } else {
            if let Some(missing) = entries.iter().find(|id| content.position(id).is_none()) {
                return Err(no_entry(command, missing));
            }
            entries.to_vec()
        };
        let mut expanded: std::collections::BTreeSet<String> = self
            .expanded
            .iter()
            .filter(|id| content.position(id).is_some())
            .cloned()
            .collect();
        for id in chosen {
            if expand {
                expanded.insert(id);
            } else {
                expanded.remove(&id);
            }
        }
        if expanded != self.expanded {
            self.expanded = expanded;
            events.push(Event::EntriesExpanded {
                expanded: self.expanded.iter().cloned().collect(),
            });
        }
        Ok(())
    }

    /// The open service was written to its file as `written` (titled after
    /// the file). Changes made while it was written stay unsaved.
    fn saved_as(&mut self, written: &opal_model::Item, events: &mut Vec<Event>) {
        if let Some((current, saved)) = &mut self.service
            && current.id == written.id
        {
            let unchanged = current.body == written.body;
            current.title.clone_from(&written.title);
            *saved = if unchanged {
                current.to_canonical_string()
            } else {
                written.to_canonical_string()
            };
            self.service_recovered = false;
        }
        events.push(self.service_event());
    }

    fn restore_service(&mut self, item: &opal_model::Item, events: &mut Vec<Event>) {
        if let Some((current, _)) = &mut self.service
            && current.id == item.id
        {
            *current = item.clone();
            events.push(self.service_event());
            self.refresh_fields(events);
        }
    }

    /// Keeps the open service and Preview aside, and opens the tour's
    /// sample service with Preview empty.
    fn show_sample_service(&mut self, events: &mut Vec<Event>) {
        let (title, date, _) =
            crate::service_name::new_service(&self.settings.defaults, crate::service_name::now());
        let bible = self
            .settings
            .bible_choice
            .bible
            .clone()
            .unwrap_or_else(|| "bsb".to_owned());
        let sample = crate::tour::sample_service(title, Some(date), bible);
        let saved = sample.to_canonical_string();
        let empty = Deck {
            slides: Vec::new(),
            index: None,
            item: None,
        };
        self.tour_stash = Some(Box::new(TourStash {
            service: self.service.replace((sample, saved)),
            service_file: self.service_file.take(),
            recovered: std::mem::take(&mut self.service_recovered),
            expanded: std::mem::take(&mut self.expanded),
            preview: std::mem::replace(&mut self.preview, empty),
            preview_from: std::mem::replace(&mut self.preview_from, PreviewFrom::Item),
            live_entry: self.live_entry.clone(),
            live_place: self.live_place.take(),
            went_live: false,
        }));
        // What is live stays, but isn't an entry of the sample.
        self.set_live_entry(None, events);
        self.preview_item.send_replace(None);
        events.push(self.preview_event());
        self.start_loop(true, events);
        events.push(self.service_event());
        self.refresh_fields(events);
    }

    /// Puts back the service and Preview a tour's sample service took the
    /// place of.
    fn put_back_service(&mut self, events: &mut Vec<Event>) {
        let Some(stash) = self.tour_stash.take() else {
            return;
        };
        let stash = *stash;
        self.service = stash.service;
        self.service_file = stash.service_file;
        self.service_recovered = stash.recovered;
        self.expanded = stash.expanded;
        self.preview = stash.preview;
        self.preview_from = stash.preview_from;
        self.preview_item.send_replace(self.preview.item.clone());
        events.push(self.preview_event());
        self.start_loop(true, events);
        events.push(self.service_event());
        self.refresh_fields(events);
        if stash.went_live {
            // Nothing of the sample stays on the screens.
            self.replace_deck(
                Deck {
                    slides: Vec::new(),
                    index: None,
                    item: None,
                },
                events,
            );
        } else {
            // The entry live before the tour still is.
            self.set_live_entry(stash.live_entry, events);
            self.live_place = stash.live_place;
        }
    }

    fn service_event(&self) -> Event {
        Event::ServiceChanged {
            id: self.service.as_ref().map(|(item, _)| item.id.to_string()),
            saved: self
                .service
                .as_ref()
                .is_some_and(|(item, saved)| item.to_canonical_string() == *saved),
        }
    }

    fn set_live_entry(&mut self, entry: Option<String>, events: &mut Vec<Event>) {
        self.live_place = None;
        if self.live_entry != entry {
            self.live_entry.clone_from(&entry);
            events.push(Event::LiveEntryChanged { entry });
        }
    }

    /// `service.state`.
    pub fn service_state(&self) -> opal_api::ServiceState {
        let service = self.service.as_ref().and_then(|(item, saved)| {
            let content = item.body.service()?;
            let starts = content.planned_starts();
            let (date, time) = match &item.body {
                opal_model::Body::Service { core, .. } => (core.date.clone(), core.time.clone()),
                _ => (None, None),
            };
            Some(opal_api::ServiceInfo {
                file: self.service_file.as_ref().map(|(path, _)| path.clone()),
                id: item.id.to_string(),
                title: item.title.clone(),
                date,
                time,
                theme: content.themes.default.map(|id| id.to_string()),
                bible_theme: content.themes.bible.map(|id| id.to_string()),
                saved: item.to_canonical_string() == *saved,
                planned_length: content.planned_length(),
                entries: content
                    .entries
                    .iter()
                    .zip(starts)
                    .map(|(entry, start)| opal_api::EntryInfo {
                        id: entry.id.clone(),
                        kind: if entry.is_heading() {
                            "heading"
                        } else if entry.is_passage() {
                            "passage"
                        } else if entry.is_loop() {
                            "loop"
                        } else {
                            "item"
                        }
                        .to_owned(),
                        theme: entry
                            .theme
                            .as_ref()
                            .and_then(|d| d.theme)
                            .map(|id| id.to_string()),
                        transition: entry.transition.as_ref().map(api_transition),
                        item_transition: entry.item_transition.as_ref().map(api_transition),
                        plays: false,
                        start: entry.start,
                        end: entry.end,
                        // Filled in from the library (see the actor's
                        // `service_state`), or from the words an entry
                        // carries with no library item (a tour's sample).
                        item_kind: entry
                            .item
                            .is_none()
                            .then(|| entry.snapshot_item())
                            .flatten()
                            .map(|item| item.kind().as_str().to_owned()),
                        item_type: None,
                        passage: entry.passage.as_ref().map(|p| opal_api::EntryPassage {
                            bible: p.bible.clone(),
                            reference: p.reference.clone(),
                            verse_layout: p
                                .verse_layout
                                .as_deref()
                                .and_then(opal_api::VerseLayout::named),
                            second_bible: p.second_bible.clone(),
                        }),
                        item: entry.item.map(|id| id.to_string()),
                        title: entry.shown_title().to_owned(),
                        original_title: entry
                            .own_title
                            .as_ref()
                            .filter(|_| !entry.is_heading())
                            .map(|_| entry.title.clone().unwrap_or_default()),
                        expanded: self.expanded.contains(&entry.id),
                        own_copy: entry.use_snapshot && entry.snapshot.is_some(),
                        // A library loop's is filled in from the library
                        // (see the actor's `service_state`).
                        looping: entry.loop_content().map(entry_loop),
                        variation: entry.variation.as_ref().map(ToString::to_string),
                        // Filled in from the library (see the actor's
                        // `service_state`).
                        variation_name: None,
                        notes: entry.notes.clone(),
                        length: entry.length,
                        advance: entry.advance.as_ref().map(|a| opal_api::AutoAdvance {
                            seconds: a.seconds,
                            looped: a.looped.unwrap_or(false),
                        }),
                        planned_start: start,
                        // Filled in from the library (see the actor's
                        // `service_state`).
                        problem: None,
                    })
                    .collect(),
                live_entry: self.live_entry.clone(),
                recovered: self.service_recovered,
            })
        });
        opal_api::ServiceState {
            revision: self.revision,
            service,
        }
    }

    /// Changes one output's settings, saves them, and updates the live
    /// item's view of that output.
    fn change_output(
        &mut self,
        output: &OutputId,
        events: &mut Vec<Event>,
        change: impl Fn(&mut opal_api::OutputSettings, &mut crate::items::OutputLook),
    ) -> Result<(), ApiError> {
        let mut settings = self.settings.clone();
        let entry = settings.outputs.entry(output.clone()).or_default();
        let mut look = self
            .deck
            .item
            .as_ref()
            .and_then(|item| item.outputs.get(output).cloned())
            .unwrap_or_default();
        change(entry, &mut look);
        let shown = entry.clone();
        if shown == opal_api::OutputSettings::default() {
            settings.outputs.remove(output);
        }
        if settings == self.settings {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        if let Some(item) = &self.deck.item {
            let mut item = (**item).clone();
            let mut outputs = item.outputs.clone();
            outputs.insert(output.clone(), look);
            let licence = item.licence.clone();
            item.set_outputs(licence.as_ref(), &outputs);
            let item = Arc::new(item);
            self.deck.item = Some(item.clone());
            self.live_item.send_replace(Some(item));
        }
        events.push(Event::OutputSettingsChanged {
            output: output.clone(),
            settings: shown,
        });
        Ok(())
    }

    /// Sets the CCLI licence number, saves it, and shows it on the live
    /// item's footer.
    /// Changes the OBS settings with `change`, saving them.
    /// Changes what this computer keeps for plugin `id` and saves the
    /// settings. An entry left empty is dropped.
    fn change_plugin(
        &mut self,
        id: &str,
        events: &mut Vec<Event>,
        change: impl FnOnce(&mut opal_api::PluginChoice),
    ) -> Result<(), ApiError> {
        let mut settings = self.settings.clone();
        let mut choice = settings.plugins.remove(id).unwrap_or_default();
        change(&mut choice);
        if choice != opal_api::PluginChoice::default() {
            settings.plugins.insert(id.to_owned(), choice);
        }
        if settings.plugins == self.settings.plugins {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::PluginsChanged {});
        Ok(())
    }

    fn change_ndi(
        &mut self,
        events: &mut Vec<Event>,
        change: impl FnOnce(&mut opal_api::NdiSettings),
    ) -> Result<(), ApiError> {
        let mut settings = self.settings.clone();
        change(&mut settings.ndi);
        if settings.ndi == self.settings.ndi {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::NdiSettingsChanged {
            on: self.settings.ndi.on,
        });
        Ok(())
    }

    /// Changes an NDI stream's settings (`output.set_ndi`), then starts or
    /// stops it.
    fn set_ndi_stream(
        &mut self,
        change: opal_api::SetNdiStream,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let opal_api::SetNdiStream {
            output,
            on,
            name,
            resolution,
            frame_rate,
            transparent,
            sound,
        } = change;
        let output = output.unwrap_or_else(OutputId::ndi_audience);
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: "output.set_ndi".to_owned(),
            problem,
        };
        if !output.is_ndi() {
            return Err(invalid(format!(
                "`{output}` isn't an NDI stream: give `ndi-audience` or `ndi-stage`"
            )));
        }
        let name = match name {
            Some(name) if name.trim().is_empty() => {
                return Err(invalid("give the stream a name".to_owned()));
            }
            name => name.map(|name| name.trim().to_owned()),
        };
        // A transparent stream shows what a fill output does: no
        // backgrounds, so only the words and shapes are left to key.
        let current = if output == OutputId::ndi_stage() {
            &self.settings.ndi.stage
        } else {
            &self.settings.ndi.audience
        };
        if let Some(transparent) = transparent.filter(|t| *t != current.transparent) {
            let keying = transparent.then_some(opal_api::Keying::Fill);
            self.change_output(&output, events, |settings, look| {
                settings.keying = keying;
                look.keying = keying;
            })?;
        }
        let mut settings = self.settings.clone();
        let stream = if output == OutputId::ndi_stage() {
            &mut settings.ndi.stage
        } else {
            &mut settings.ndi.audience
        };
        let before = stream.clone();
        if let Some(on) = on {
            stream.on = on;
        }
        if let Some(name) = name {
            stream.name = name;
        }
        if let Some(resolution) = resolution {
            stream.resolution = resolution;
        }
        if let Some(frame_rate) = frame_rate {
            stream.frame_rate = frame_rate;
        }
        if let Some(transparent) = transparent {
            stream.transparent = transparent;
        }
        if let Some(sound) = sound {
            stream.sound = sound;
        }
        if *stream == before {
            return Ok(());
        }
        let stream = stream.clone();
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::NdiStreamChanged { output, stream });
        self.sync_ndi_outputs(events)
    }

    /// Makes each NDI stream an output while NDI and the stream are on, and
    /// takes it away otherwise. A stream has no monitor: it has no window.
    fn sync_ndi_outputs(&mut self, events: &mut Vec<Event>) -> Result<(), ApiError> {
        let ndi = &self.settings.ndi;
        let wanted = [
            (OutputId::ndi_audience(), ndi.on && ndi.audience.on),
            (OutputId::ndi_stage(), ndi.on && ndi.stage.on),
        ];
        for (output, wanted) in wanted {
            let present = self.outputs.iter().any(|(id, _)| *id == output);
            if wanted && !present {
                self.outputs.push((output.clone(), None));
                // The stage stream shows what a stage display does.
                if output == OutputId::ndi_stage() {
                    self.change_output(&output, events, |settings, look| {
                        settings.stage = true;
                        look.stage = true;
                    })?;
                }
                events.push(Event::OutputMonitorChanged {
                    output,
                    monitor: None,
                });
            } else if !wanted && present {
                self.outputs.retain(|(id, _)| *id != output);
                events.push(Event::OutputRemoved { output });
            }
        }
        Ok(())
    }

    fn change_obs(
        &mut self,
        events: &mut Vec<Event>,
        change: impl FnOnce(&mut opal_api::ObsSettings),
    ) -> Result<(), ApiError> {
        let mut settings = self.settings.clone();
        change(&mut settings.obs);
        if settings.obs == self.settings.obs {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::ObsSettingsChanged {});
        Ok(())
    }

    /// Where OBS is, and its password: absent keeps the one set, empty
    /// clears it.
    fn set_obs(
        &mut self,
        address: Option<String>,
        password: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let address = trimmed(address);
        let password = password.map(|p| (!p.is_empty()).then_some(p));
        if let Some(new) = &password
            && *new != self.obs_password
        {
            if let Some(file) = &self.settings_file {
                write_private(&obs_password_file(file), new.as_deref()).map_err(|error| {
                    ApiError::Internal {
                        problem: format!("could not save the OBS password: {error}"),
                    }
                })?;
            }
            self.obs_password.clone_from(new);
            events.push(Event::ObsSettingsChanged {});
        }
        let set = self.obs_password.is_some();
        self.change_obs(events, |obs| {
            obs.address = address;
            obs.password_set = set;
        })?;
        // One announcement is enough.
        let mut seen = false;
        events.retain(|event| {
            let first = !matches!(event, Event::ObsSettingsChanged {}) || !seen;
            seen |= matches!(event, Event::ObsSettingsChanged {});
            first
        });
        Ok(())
    }

    fn set_contributor_name(
        &mut self,
        name: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let name = name
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty());
        if name == self.settings.contributor_name {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.contributor_name.clone_from(&name);
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::ContributorNameChanged { name });
        Ok(())
    }

    fn set_licence(
        &mut self,
        licence: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let licence = licence
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        if licence == self.settings.ccli_licence {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.ccli_licence.clone_from(&licence);
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        if let Some(item) = &self.deck.item {
            let mut item = (**item).clone();
            let outputs = item.outputs.clone();
            item.set_outputs(licence.as_ref(), &outputs);
            let item = Arc::new(item);
            self.deck.item = Some(item.clone());
            self.live_item.send_replace(Some(item));
        }
        events.push(Event::CcliLicenceChanged { licence });
        Ok(())
    }

    /// Changes the defaults for each kind of item, saving them.
    fn set_defaults(
        &mut self,
        change: &opal_api::SetDefaults,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let invalid = |problem: &str| ApiError::InvalidArguments {
            command: "settings.set_defaults".into(),
            problem: problem.into(),
        };
        let mut defaults = self.settings.defaults.clone();
        if let Some(numbers) = change.verse_numbers {
            defaults.verse_numbers = numbers;
        }
        if let Some(layout) = change.verse_layout {
            defaults.verse_layout = layout;
        }
        if let Some(brackets) = change.verse_brackets {
            defaults.verse_brackets = brackets;
        }
        if let Some(new_only) = change.new_chapters_only {
            defaults.new_chapters_only = new_only;
        }
        if let Some(separators) = &change.reference_separators {
            let tidy = |text: &str| {
                text.split('|')
                    .map(str::trim)
                    .filter(|alt| !alt.is_empty())
                    .collect::<Vec<_>>()
                    .join("|")
            };
            let tidied = opal_api::ReferenceSeparators {
                verse: tidy(&separators.verse),
                range: tidy(&separators.range),
                list: tidy(&separators.list),
                end: tidy(&separators.end),
            };
            if [&tidied.verse, &tidied.range, &tidied.list, &tidied.end]
                .iter()
                .any(|text| text.chars().any(|c| c.is_ascii_digit() || c == ';'))
            {
                return Err(invalid(
                    "a separator can't hold a digit or a semicolon (which separates books)",
                ));
            }
            defaults.reference_separators = tidied;
        }
        if let Some(names) = change.book_names {
            defaults.book_names = names;
        }
        if let Some(seconds) = change.slides_advance {
            if !seconds.is_finite() || !(0.0..=3600.0).contains(&seconds) {
                return Err(invalid(
                    "seconds on each slide must be 0 (off) to 3600 (an hour)",
                ));
            }
            defaults.slides_advance = (seconds > 0.0).then_some(seconds.max(1.0));
        }
        if let Some(seconds) = change.countdown_seconds {
            if !(1..=86_400).contains(&seconds) {
                return Err(invalid("a countdown runs 1 second to 24 hours"));
            }
            defaults.countdown_seconds = seconds;
        }
        new_service_defaults(change, &mut defaults)?;
        if defaults == self.settings.defaults {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.defaults = defaults.clone();
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        let before = &self.settings.defaults;
        let reshow = defaults.song_capitals != before.song_capitals
            || defaults.song_cover != before.song_cover
            || defaults.song_footer != before.song_footer
            || defaults.bible_footer != before.bible_footer
            || defaults.bible_reference != before.bible_reference;
        self.settings = settings;
        events.push(Event::DefaultsChanged {
            defaults: defaults.clone(),
        });
        // Songs in Preview and Live show in capitals or not, with a cover
        // slide or not, and with the new footer, at once.
        if reshow {
            for preview in [true, false] {
                let deck = if preview { &self.preview } else { &self.deck };
                let after = deck
                    .item
                    .as_ref()
                    .filter(|item| matches!(item.item.body, opal_model::Body::Song { .. }))
                    .and_then(|item| item.with_item(item.item.clone(), &defaults));
                if let Some(after) = after {
                    self.reword_deck(preview, None, after, events);
                }
            }
        }
        Ok(())
    }

    /// Chooses the columns a library tab shows (the title first, each once)
    /// and saves them; no columns goes back to the tab's defaults.
    fn set_columns(
        &mut self,
        tab: opal_api::LibraryTab,
        columns: Vec<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        use opal_api::columns::{TITLE, is_metadata_column};
        let offered = tab.columns();
        let mut chosen = vec![TITLE.to_owned()];
        for column in columns {
            let column = column.trim().to_owned();
            if !offered.contains(&column.as_str()) && !is_metadata_column(&column) {
                return Err(ApiError::InvalidArguments {
                    command: "library.set_columns".into(),
                    problem: format!(
                        "the {} tab has no `{column}` column; it offers {} and custom fields \
                         (`namespace:name`)",
                        tab.as_str(),
                        offered.join(", ")
                    ),
                });
            }
            if !chosen.contains(&column) {
                chosen.push(column);
            }
        }
        let mut settings = self.settings.clone();
        let defaults: Vec<String> = tab
            .default_columns()
            .iter()
            .map(|column| (*column).to_owned())
            .collect();
        if chosen.len() == 1 || chosen == defaults {
            settings.library_columns.remove(&tab);
        } else {
            settings.library_columns.insert(tab, chosen);
        }
        if settings == self.settings {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::LibraryColumnsChanged {
            tab,
            columns: self.settings.columns(tab),
        });
        Ok(())
    }

    /// Shows a library tab as a list or a grid, and saves it.
    fn set_library_view(
        &mut self,
        tab: opal_api::LibraryTab,
        view: opal_api::LibraryView,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        if view == opal_api::LibraryView::Grid && !tab.has_grid() {
            return Err(ApiError::InvalidArguments {
                command: "library.set_view".into(),
                problem: format!(
                    "the {} tab is always a list; presentations and media have a grid",
                    tab.as_str()
                ),
            });
        }
        let mut settings = self.settings.clone();
        if view == opal_api::LibraryView::default() {
            settings.library_views.remove(&tab);
        } else {
            settings.library_views.insert(tab, view);
        }
        if settings == self.settings {
            return Ok(());
        }
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::LibraryViewChanged { tab, view });
        Ok(())
    }

    /// Changes a setting Opal keeps for itself (what to reopen), saving it
    /// if it changed. Failing to save is reported, not an error: the
    /// command that caused it has already happened.
    fn remember(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.clone();
        change(&mut settings);
        if settings == self.settings {
            return;
        }
        if let Some(file) = &self.settings_file
            && let Err(error) = save_settings(file, &settings)
        {
            eprintln!(
                "[opal-core] could not save settings to {}: {error}",
                file.display()
            );
        }
        self.settings = settings;
    }

    fn set_logo(
        &mut self,
        path: Option<String>,
        name: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let logo = path
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let name = logo
            .as_ref()
            .and(name)
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        if logo == self.settings.logo && name == self.settings.logo_name {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.logo.clone_from(&logo);
        settings.logo_name = name;
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        // Without a logo of the church's own, outputs blanked to it show
        // Opal's.
        events.push(Event::LogoChanged { logo });
        Ok(())
    }

    /// A snapshot of the live state.
    pub fn live_state(&self) -> LiveState {
        LiveState {
            revision: self.revision,
            slides: self.deck.slides.clone(),
            raised: self
                .deck
                .item
                .as_ref()
                .filter(|item| item.texts == self.deck.slides)
                .map_or_else(Vec::new, |item| item.raised()),
            notes: self
                .deck
                .item
                .as_ref()
                .filter(|item| item.texts == self.deck.slides)
                .map_or_else(Vec::new, |item| item.notes().to_vec()),
            notes_marks: self
                .deck
                .item
                .as_ref()
                .filter(|item| item.texts == self.deck.slides)
                .map_or_else(Vec::new, |item| item.notes_marks().to_vec()),
            index: self.deck.index,
            build: self.build(),
            builds: self.builds(),
            blank: self.blank,
            item: self.deck.item.as_ref().map(|item| item.info.clone()),
            advance: self.advance,
            timings: self
                .deck
                .item
                .as_ref()
                .map_or_default(|item| item.advance_after.clone()),
            timings_on: self.live_timings_on(),
            notes_on: self.notes_on(self.live_notes, self.deck.item.as_deref()),
            timing_left: (self.advance.is_none() && self.live_loop.is_none())
                .then(|| self.advance_due())
                .flatten()
                .map(|due| {
                    due.saturating_duration_since(std::time::Instant::now())
                        .as_secs_f64()
                }),
            alert: self.alerts.shown().map(|shown| shown.text.clone()),
            alert_shown: self.alerts.shown().cloned(),
            alerts_waiting: self.alerts.waiting(),
            media_paused: self.media_paused,
            track: self.track,
            media: None,
            looping: self.loop_status(false, std::time::Instant::now()),
        }
    }

    /// When the core next has something to do by itself: move the live
    /// slide on, or hide the alert.
    pub fn next_due(&self) -> Option<std::time::Instant> {
        [
            self.advance_due(),
            self.preview_loop_due(),
            self.preview_timing_due(),
            self.alerts.due(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Does what is due at `now` (see [`State::next_due`]).
    pub fn on_due(&mut self, now: std::time::Instant) -> Receipt {
        let mut events = Vec::new();
        if self.alerts.on_due(now) {
            events.push(self.alerts.event());
        }
        if self.advance_due().is_some_and(|due| due <= now) {
            if self.live_loop.is_some() {
                self.loop_step(false, now, &mut events);
            } else {
                self.advance_step(&mut events);
            }
        }
        if self.preview_loop_due().is_some_and(|due| due <= now) {
            self.loop_step(true, now, &mut events);
        }
        if self.preview_timing_due().is_some_and(|due| due <= now)
            && let Some(index) = self.preview.index
        {
            self.preview.index = Some(index + 1);
            self.preview_timed = Some(now);
            events.push(self.preview_event());
        }
        self.finish(events)
    }

    /// Keeps `alerts` as this computer's saved alerts.
    fn set_saved_alerts(
        &mut self,
        alerts: Vec<opal_api::SavedAlert>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let mut settings = self.settings.clone();
        settings.alerts.clone_from(&alerts);
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::AlertsChanged { alerts });
        Ok(())
    }

    /// The alerts saved on this computer.
    pub fn saved_alerts(&self) -> opal_api::AlertList {
        opal_api::AlertList {
            alerts: self.settings.alerts.clone(),
        }
    }

    /// Shows service entry `found` live from `file` (`live.go_to_entry`):
    /// its slides, then moving on by itself if the entry says so. A loop
    /// moves on as it says instead, and keeps the entry after it ready
    /// for when its rounds are done.
    fn go_to_entry(
        &mut self,
        found: &opal_model::service::ServiceEntry,
        file: &ItemFile,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let languages = (!found.languages.is_empty())
            .then(|| found.languages.iter().map(ToString::to_string).collect());
        let variation = found.variation.as_ref().map(ToString::to_string);
        self.load_item(file, variation, languages, events)?;
        self.set_live_entry(Some(found.id.clone()), events);
        self.went_live(events);
        if let Some(player) = &mut self.live_loop {
            player.next = file
                .looping
                .as_ref()
                .and_then(|looping| looping.next.clone());
            return Ok(());
        }
        let advance = found.advance.as_ref().map(|a| opal_api::AutoAdvance {
            seconds: a.seconds.clamp(
                opal_api::AutoAdvance::MIN_SECONDS,
                opal_api::AutoAdvance::MAX_SECONDS,
            ),
            looped: a.looped.unwrap_or(false),
        });
        self.set_advance(advance, events);
        Ok(())
    }

    /// The deck of Preview (`preview`) or Live.
    const fn loop_deck(&self, preview: bool) -> &Deck {
        if preview { &self.preview } else { &self.deck }
    }

    /// The loop plan of the deck in Preview or Live, if a loop shows there.
    fn loop_plan(&self, preview: bool) -> Option<Arc<crate::loops::LoopPlan>> {
        self.loop_deck(preview).item.as_ref()?.looping.clone()
    }

    /// The player of the loop in Preview or Live.
    fn loop_player(&mut self, preview: bool) -> Option<&mut crate::loops::LoopPlayer> {
        if preview {
            self.preview_loop.as_mut()
        } else {
            self.live_loop.as_mut()
        }
    }

    /// Where the loop in Preview or Live is, if one shows there.
    pub fn loop_status(
        &self,
        preview: bool,
        now: std::time::Instant,
    ) -> Option<opal_api::LoopStatus> {
        let player = if preview {
            self.preview_loop.as_ref()
        } else {
            self.live_loop.as_ref()
        }?;
        let plan = self.loop_plan(preview)?;
        let index = self.loop_deck(preview).index?;
        Some(player.status(&plan, index, now))
    }

    /// Announces where the loop in Preview or Live is (`loop_changed`).
    fn loop_event(&self, preview: bool, now: std::time::Instant) -> Event {
        Event::LoopChanged {
            preview,
            state: self.loop_status(preview, now),
        }
    }

    /// A new deck went into Preview or Live: a loop starts its first
    /// round (playing live, waiting in Preview until it is played), and
    /// anything else has no player.
    fn start_loop(&mut self, preview: bool, events: &mut Vec<Event>) {
        let now = std::time::Instant::now();
        let had = if preview {
            self.preview_loop.is_some()
        } else {
            self.live_loop.is_some()
        };
        let player = self.loop_plan(preview).map(|plan| {
            let index = self.loop_deck(preview).index.unwrap_or(0);
            crate::loops::LoopPlayer::new(&plan, index, now, preview)
        });
        let has = player.is_some();
        if preview {
            self.preview_loop = player;
        } else {
            self.live_loop = player;
        }
        if had || has {
            events.push(self.loop_event(preview, now));
        }
        if has && let Some(index) = self.loop_deck(preview).index {
            self.restart_member(preview, index);
        }
    }

    /// Slide `index` of the loop in Preview or Live is showing again: a
    /// countdown on it counts from the start, and a video on it plays from
    /// the start, each time (the outputs start a video again for a new
    /// member, and count a countdown from its `started`).
    fn restart_member(&mut self, preview: bool, index: usize) {
        let deck = if preview {
            &mut self.preview
        } else {
            &mut self.deck
        };
        let Some(item) = deck.item.as_mut() else {
            return;
        };
        let mut start = 0;
        let Some(at) = item.members.iter().position(|member| {
            let found = (start..start + member.texts.len()).contains(&index);
            start += member.texts.len();
            found
        }) else {
            return;
        };
        let member = &item.members[at];
        if member.countdown.is_none() && !member.info.plays {
            return;
        }
        let mut fresh = crate::items::ItemSlides::clone(member);
        fresh.started = std::time::Instant::now();
        Arc::make_mut(item).members[at] = Arc::new(fresh);
        if preview {
            self.preview_item.send_replace(self.preview.item.clone());
        } else {
            self.live_item.send_replace(self.deck.item.clone());
        }
    }

    /// The outputs say the video showing at `slide` in Preview or Live
    /// reached its end: a loop waiting for it moves on.
    pub fn media_ended(&mut self, preview: bool, slide: usize) -> Receipt {
        let mut events = Vec::new();
        if self.loop_deck(preview).index == Some(slide) {
            self.loop_media_ended(preview, &mut events);
        }
        self.finish(events)
    }

    /// The slide showing in Preview or Live changed (moved on by itself
    /// or chosen): a loop gives it its time from now.
    fn loop_shown(&mut self, preview: bool, now: std::time::Instant, events: &mut Vec<Event>) {
        let (Some(plan), Some(index)) = (self.loop_plan(preview), self.loop_deck(preview).index)
        else {
            return;
        };
        if let Some(player) = self.loop_player(preview) {
            player.shown(&plan, index, now);
            events.push(self.loop_event(preview, now));
            self.restart_member(preview, index);
        }
    }

    /// When Preview's slide should move on by itself: while its
    /// presentation's timings play there, for a slide its file times,
    /// once its builds have played, and no further than the last.
    fn preview_timing_due(&self) -> Option<std::time::Instant> {
        let since = self.preview_timed?;
        let index = self.preview.index?;
        let seconds = self.preview.item.as_ref()?.advance_after(index)?;
        // As in Live, it counts from the slide's last build.
        (index + 1 < self.preview.slides.len() && self.preview_build() >= self.preview_builds())
            .then(|| since + std::time::Duration::from_secs_f64(seconds))
    }

    /// When the loop in Preview should move on by itself.
    fn preview_loop_due(&self) -> Option<std::time::Instant> {
        self.preview_loop.as_ref()?.due()
    }

    /// The loop in Preview or Live moves on: its slide's time is up (or
    /// its video ended).
    fn loop_step(&mut self, preview: bool, now: std::time::Instant, events: &mut Vec<Event>) {
        let (Some(plan), Some(index)) = (self.loop_plan(preview), self.loop_deck(preview).index)
        else {
            return;
        };
        let Some(player) = self.loop_player(preview) else {
            return;
        };
        match player.step(&plan, index) {
            crate::loops::Step::To(next) => self.loop_show(preview, next, now, events),
            crate::loops::Step::NewRound => {
                // A loop changed while it played takes the change now.
                if let Some(changed) = player.pending.take() {
                    self.swap_loop_deck(preview, changed, events);
                }
                self.loop_show(preview, 0, now, events);
            }
            crate::loops::Step::Stay => events.push(self.loop_event(preview, now)),
            crate::loops::Step::End(then) => self.loop_end(preview, &then, now, events),
        }
    }

    /// Shows slide `index` of the loop in Preview or Live.
    fn loop_show(
        &mut self,
        preview: bool,
        index: usize,
        now: std::time::Instant,
        events: &mut Vec<Event>,
    ) {
        if preview {
            self.preview.index = Some(index);
            events.push(self.preview_event());
        } else {
            self.deck.index = Some(index);
            self.shown_at = now;
            events.push(self.live_slide_event());
        }
        self.loop_shown(preview, now, events);
    }

    /// Puts the loop as it is now (`changed`) in place of the one playing,
    /// keeping where it is in its rounds.
    fn swap_loop_deck(&mut self, preview: bool, changed: Deck, events: &mut Vec<Event>) {
        if preview {
            self.preview.slides = changed.slides;
            self.preview.item = changed.item;
            self.preview_item.send_replace(self.preview.item.clone());
        } else {
            self.deck.slides = changed.slides;
            self.deck.item = changed.item;
            self.live_item.send_replace(self.deck.item.clone());
            events.push(Event::SlidesReplaced {
                count: self.deck.slides.len(),
            });
        }
    }

    /// The loop in Preview or Live has done its rounds: what it says next.
    /// Preview stays on its last slide.
    fn loop_end(
        &mut self,
        preview: bool,
        then: &opal_model::loops::RepeatThen,
        now: std::time::Instant,
        events: &mut Vec<Event>,
    ) {
        use opal_model::loops::RepeatThen;
        events.push(self.loop_event(preview, now));
        if preview {
            return;
        }
        match then {
            RepeatThen::Black => self.set_blank(Some(BlankMode::Black), events),
            RepeatThen::Theme => self.set_blank(Some(BlankMode::Background), events),
            RepeatThen::Next => {
                let next = self
                    .live_loop
                    .as_mut()
                    .and_then(|player| player.next.take());
                let Some((entry, file)) = next else {
                    return;
                };
                let found = self
                    .service_content()
                    .ok()
                    .and_then(|content| content.entry(&entry))
                    .cloned();
                if let Some(found) = found
                    && let Err(error) = self.go_to_entry(&found, &file, events)
                {
                    eprintln!("[opal-core] a loop's next item couldn't go live: {error}");
                }
            }
            RepeatThen::Last | RepeatThen::Unknown(_) => {}
        }
    }

    /// The operator's control of the loop in Preview or Live
    /// (`live.control_loop`, `preview.control_loop`).
    pub(crate) fn control_loop(
        &mut self,
        command: &str,
        preview: bool,
        control: crate::loops::LoopControl,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let now = std::time::Instant::now();
        let none = || ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: format!(
                "no loop shows in {}",
                if preview { "Preview" } else { "Live" }
            ),
        };
        let plan = self.loop_plan(preview).ok_or_else(none)?;
        let index = self.loop_deck(preview).index.unwrap_or(0);
        let player = self.loop_player(preview).ok_or_else(none)?;
        if let Some(first) = player.control(&plan, index, control, now) {
            if let Some(changed) = player.pending.take() {
                self.swap_loop_deck(preview, changed, events);
            }
            self.loop_show(preview, first, now, events);
        } else {
            events.push(self.loop_event(preview, now));
        }
        Ok(())
    }

    /// The video showing in the loop in Preview or Live reached its end:
    /// the loop moves on, when the video's slide is one that runs until
    /// it ends.
    pub(crate) fn loop_media_ended(&mut self, preview: bool, events: &mut Vec<Event>) {
        let (Some(plan), Some(index)) = (self.loop_plan(preview), self.loop_deck(preview).index)
        else {
            return;
        };
        let until_end = plan
            .slides
            .get(index)
            .is_some_and(|slide| matches!(slide.time, crate::loops::SlotTime::UntilEnd(_)));
        let playing = self
            .loop_player(preview)
            .is_some_and(|player| player.due().is_some() || !player.finished());
        if until_end && playing {
            self.loop_step(preview, std::time::Instant::now(), events);
        }
    }

    /// The loop showing in Preview or Live changed (its library copy was
    /// saved, or the service's copy was edited): `file` is the loop as it
    /// is now. It takes the change at the start of its next round.
    pub(crate) fn loop_changed(&mut self, preview: bool, file: &ItemFile) {
        let Some(plan) = self.loop_plan(preview) else {
            return;
        };
        let same = file.looping.as_ref().is_some_and(|looping| {
            looping.source.entry == plan.source.entry && looping.source.item == plan.source.item
        });
        if !same || self.loop_player(preview).is_none() {
            return;
        }
        match self.item_deck(file, None, None) {
            Ok(deck) => {
                if let Some(player) = self.loop_player(preview) {
                    player.pending = Some(deck);
                }
            }
            Err(error) => eprintln!("[opal-core] a changed loop can't show: {error}"),
        }
    }

    /// Where each loop showing came from, and what it was then, for the
    /// handle to tell whether it has changed: Live's, then Preview's.
    pub fn loop_sources(&self) -> [Option<crate::loops::LoopSource>; 2] {
        [false, true].map(|preview| self.loop_plan(preview).map(|plan| plan.source.clone()))
    }

    /// What date fields show now: the open service's date and time, or
    /// with no service (or one without a date), the next service day from
    /// this computer's defaults (Settings › Service). Never the computer's
    /// own date.
    pub fn field_values(&self) -> opal_model::text::FieldValues {
        let core = self
            .service
            .as_ref()
            .and_then(|(item, _)| match &item.body {
                opal_model::Body::Service { core, .. } => Some(core),
                _ => None,
            });
        crate::service_name::fields_for(core, &self.settings.defaults)
    }

    /// Shows the service's date as it is now in Preview's and Live's date
    /// fields, at once, even while live.
    fn refresh_fields(&mut self, events: &mut Vec<Event>) {
        let values = self.field_values();
        let mut pending = Vec::new();
        for preview in [false, true] {
            let deck = if preview {
                &mut self.preview
            } else {
                &mut self.deck
            };
            let Some(item) = deck.item.as_mut().filter(|item| item.fields != values) else {
                continue;
            };
            Arc::make_mut(item).set_fields(&values);
            deck.slides.clone_from(&item.texts);
            pending.push(preview);
        }
        for player in [&mut self.live_loop, &mut self.preview_loop]
            .into_iter()
            .flatten()
        {
            if let Some(Some(item)) = player.pending.as_mut().map(|deck| deck.item.as_mut()) {
                Arc::make_mut(item).set_fields(&values);
            }
        }
        for preview in pending {
            if preview {
                self.preview_item.send_replace(self.preview.item.clone());
                events.push(self.preview_event());
            } else {
                self.live_item.send_replace(self.deck.item.clone());
                events.push(self.live_slide_event());
            }
        }
    }

    /// Changes the open service's title, date or starting time
    /// (`service.set_details`). Giving a title stops it following the date;
    /// while it still follows (`titleAuto`), a new date or time names it
    /// again from this computer's pattern. Date fields in Preview and Live
    /// show the new date at once.
    pub(crate) fn set_service_details(
        &mut self,
        command: &str,
        title: Option<String>,
        date: Option<String>,
        time: Option<String>,
        events: &mut Vec<Event>,
    ) -> Result<Change, ApiError> {
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem,
        };
        let title = title.map(|t| t.trim().to_owned());
        if title.as_deref() == Some("") {
            return Err(invalid("a service needs a title".into()));
        }
        let date = date.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
        if let Some(date) = &date
            && date.parse::<jiff::civil::Date>().is_err()
        {
            return Err(invalid(format!("`{date}` isn't a date (YYYY-MM-DD)")));
        }
        // An empty time takes it away.
        let time = time.map(|t| t.trim().to_owned());
        if let Some(time) = time.as_deref().filter(|t| !t.is_empty())
            && crate::service_name::parse_time(time).is_none()
        {
            return Err(invalid(format!("`{time}` isn't a time (HH:MM)")));
        }
        if self.touring() {
            return Err(ApiError::TourShowing);
        }
        let pattern = self.settings.defaults.service_name.clone();
        let (item, _) = self.service.as_mut().ok_or(ApiError::NoService)?;
        let before = item.clone();
        let opal_model::Body::Service { core, .. } = &mut item.body else {
            return Err(ApiError::NoService);
        };
        if date.is_some() {
            core.date = date;
        }
        if let Some(time) = time {
            core.time = Some(time).filter(|t| !t.is_empty());
        }
        if let Some(title) = title {
            item.title = title;
            core.title_auto = false;
        } else if core.title_auto
            && let Some((date, time)) = crate::service_name::service_when(core)
        {
            let at = date.to_datetime(time.unwrap_or(jiff::civil::Time::midnight()));
            item.title = crate::service_name::name(&pattern, at);
        }
        let after = item.clone();
        events.push(self.service_event());
        self.refresh_fields(events);
        Ok(Change::Service {
            before: Box::new(before),
            after: Box::new(after),
        })
    }

    /// Whether speaker notes show beside an item's slides: as `said` for
    /// it while it is there, else as it says for itself, else as the
    /// computer's setting does.
    fn notes_on(&self, said: Option<bool>, item: Option<&ItemSlides>) -> bool {
        said.or_else(|| item.and_then(|item| item.notes_shown))
            .unwrap_or(!self.settings.presentations.notes_off)
    }

    /// Whether `item`'s slides keep the times its file sets: as it says
    /// for itself, else as the computer's setting does.
    fn timings_on(&self, item: &ItemSlides) -> bool {
        item.timings
            .unwrap_or(!self.settings.presentations.timings_off)
    }

    /// Whether the live item's slides keep the times its file sets: as
    /// `live.set_timings` last said for it, else as [`Self::timings_on`].
    fn live_timings_on(&self) -> bool {
        self.live_timings.unwrap_or_else(|| {
            self.deck
                .item
                .as_ref()
                .is_some_and(|item| self.timings_on(item))
        })
    }

    /// When the live slide should move on by itself, if it should: as a
    /// loop says, or as the entry's `advance` does. Never while blanked.
    pub fn advance_due(&self) -> Option<std::time::Instant> {
        if self.blank.is_some() {
            return None;
        }
        if let Some(player) = &self.live_loop {
            return player.due();
        }
        let index = self.deck.index?;
        let Some(advance) = self.advance else {
            // A presentation's slide that its file times: on to the next,
            // and no further than the last.
            // It counts from the slide's last build.
            let seconds = self.deck.item.as_ref()?.advance_after(index)?;
            return (self.live_timings_on()
                && index + 1 < self.deck.slides.len()
                && self.build() >= self.builds())
            .then(|| self.shown_at + std::time::Duration::from_secs_f64(seconds));
        };
        // A video in a loop plays to its end first.
        let seconds = self
            .deck
            .item
            .as_ref()
            .and_then(|item| item.durations.get(index).copied().flatten())
            .unwrap_or(advance.seconds);
        Some(self.shown_at + std::time::Duration::from_secs_f64(seconds))
    }

    /// Moves on by itself: the next slide, or the first after the last
    /// when looping. Otherwise it stops on the last slide.
    fn advance_step(&mut self, events: &mut Vec<Event>) {
        if self.advance.is_none()
            && let Some(index) = self.deck.index
        {
            // A slide its presentation's file times (see `advance_due`).
            if index + 1 < self.deck.slides.len() {
                self.set_index(Some(index + 1), events);
            }
            return;
        }
        if let (Some(advance), Some(index)) = (self.advance, self.deck.index) {
            if index + 1 < self.deck.slides.len() {
                self.set_index(Some(index + 1), events);
            } else if advance.looped && index > 0 {
                self.set_index(Some(0), events);
            } else if advance.looped {
                // One slide: nothing to move to.
                self.shown_at = std::time::Instant::now();
            } else {
                self.set_advance(None, events);
            }
        }
    }

    /// A snapshot of the panel layout.
    pub fn layout_state(&self) -> LayoutState {
        LayoutState {
            locked: !self.settings.panels_unlocked,
            ..self.panels.state(self.revision)
        }
    }

    /// Refuses a change to the panels while they are locked.
    fn check_unlocked(&self) -> Result<(), ApiError> {
        if self.settings.panels_unlocked {
            Ok(())
        } else {
            Err(ApiError::PanelsLocked)
        }
    }

    /// Saves `settings` to the settings file, if there is one, and keeps
    /// them.
    fn store_settings(&mut self, settings: Settings) -> Result<(), ApiError> {
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        Ok(())
    }

    /// Which item the editor panel has open.
    pub fn editor_state(&self) -> EditorState {
        EditorState {
            revision: self.revision,
            id: self.editing.clone(),
            entry: self.editing_entry.clone(),
        }
    }

    /// Passes `request` to the editor, for the item open in it.
    fn ask_editor(
        &self,
        request: opal_api::EditorRequest,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        // A loop only in this service is named by its entry.
        let id = self
            .editing
            .clone()
            .or_else(|| self.editing_entry.clone())
            .ok_or(ApiError::NothingInEditor)?;
        events.push(Event::EditorRequested { id, request });
        Ok(())
    }

    /// Changes how chords are shown, saving the settings.
    fn set_chords(
        &mut self,
        chords: opal_api::ChordSettings,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        if self.settings.chords == chords {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.chords = chords;
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::ChordsChanged { chords });
        Ok(())
    }

    fn set_editing(&mut self, id: Option<String>, entry: Option<String>, events: &mut Vec<Event>) {
        if id != self.editing || entry != self.editing_entry {
            self.editing.clone_from(&id);
            self.editing_entry.clone_from(&entry);
            events.push(Event::EditorChanged { id, entry });
        }
    }

    /// The loop of the open service's entry `entry`, when it is a loop
    /// only in this service.
    pub(crate) fn service_loop(&self, entry: &str) -> Option<&opal_model::loops::LoopContent> {
        let (service, _) = self.service.as_ref()?;
        service.body.service()?.entry(entry)?.loop_content()
    }

    /// The open service's entry `entry`, checked to be a song or custom
    /// slides entry that can have words of its own, showing item `item`.
    fn words_entry(
        &self,
        command: &str,
        entry: &str,
        item: &str,
    ) -> Result<&opal_model::service::ServiceEntry, ApiError> {
        let (service, _) = self.service.as_ref().ok_or(ApiError::NoService)?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(entry)
            .ok_or_else(|| no_entry(command, entry))?;
        if found.is_heading() || found.is_passage() || found.item.is_none() {
            return Err(ApiError::InvalidArguments {
                command: command.to_owned(),
                problem: format!(
                    "`{entry}` is not a song, custom slides or a library loop, which can be \
                     changed for one service"
                ),
            });
        }
        if found.item.is_some_and(|id| id.to_string() != item) {
            return Err(ApiError::InvalidArguments {
                command: command.to_owned(),
                problem: format!("`{entry}` does not show the item `{item}`"),
            });
        }
        Ok(found)
    }

    /// Each output and the monitor it covers.
    pub fn outputs(&self) -> &[(OutputId, Option<usize>)] {
        &self.outputs
    }

    /// Arranges the panels as preset `name`, keeping the arrangement in use
    /// for the built-in preset it came from.
    fn apply_preset(
        &mut self,
        command: &str,
        name: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let mut presets = self.settings.layout_presets.clone();
        let next = if let Some(builtin) = opal_api::LayoutPreset::named(name) {
            match presets.changed.get(name) {
                Some(tree) => self
                    .panels
                    .restore(tree.clone())
                    .unwrap_or_else(|_| self.panels.named_preset(builtin)),
                None => self.panels.named_preset(builtin),
            }
        } else {
            let saved = presets
                .saved
                .iter()
                .find(|saved| saved.name == name)
                .ok_or_else(|| ApiError::InvalidArguments {
                    command: command.to_owned(),
                    problem: format!("there is no preset called `{name}`"),
                })?;
            self.panels.restore(saved.tree.clone())?
        };
        if let Some(current) = presets.current.clone()
            && current != name
            && opal_api::LayoutPreset::named(&current).is_some()
        {
            presets.changed.insert(current, self.panels.tree());
        }
        presets.current = Some(name.to_owned());
        self.set_presets(presets, events);
        self.set_layout(next, events);
        Ok(())
    }

    /// Saves the panels as they are as the operator's own preset `name`.
    fn save_preset(
        &mut self,
        command: &str,
        name: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        check_preset_name(command, name)?;
        let mut presets = self.settings.layout_presets.clone();
        let tree = self.panels.tree();
        match presets.saved.iter_mut().find(|saved| saved.name == name) {
            Some(saved) => saved.tree = tree,
            None => presets.saved.push(opal_api::SavedLayout {
                name: name.to_owned(),
                tree,
            }),
        }
        presets.current = Some(name.to_owned());
        self.set_presets(presets, events);
        Ok(())
    }

    fn rename_preset(
        &mut self,
        command: &str,
        preset: &str,
        new_name: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        check_preset_name(command, new_name)?;
        let mut presets = self.settings.layout_presets.clone();
        if new_name != preset && presets.saved.iter().any(|saved| saved.name == new_name) {
            return Err(ApiError::InvalidArguments {
                command: command.to_owned(),
                problem: format!("a preset is called `{new_name}` already"),
            });
        }
        let saved = presets
            .saved
            .iter_mut()
            .find(|saved| saved.name == preset)
            .ok_or_else(|| not_own_preset(command, preset))?;
        new_name.clone_into(&mut saved.name);
        if presets.current.as_deref() == Some(preset) {
            presets.current = Some(new_name.to_owned());
        }
        self.set_presets(presets, events);
        Ok(())
    }

    /// Keeps the presets in the settings and announces them.
    fn set_presets(&mut self, presets: opal_api::LayoutPresets, events: &mut Vec<Event>) {
        if presets == self.settings.layout_presets {
            return;
        }
        let event = Event::LayoutPresetsChanged {
            current: presets.current.clone(),
            saved: presets
                .saved
                .iter()
                .map(|saved| saved.name.clone())
                .collect(),
        };
        self.remember(|settings| settings.layout_presets = presets);
        events.push(event);
    }

    fn set_layout(&mut self, layout: Layout, events: &mut Vec<Event>) {
        if layout != self.panels.layout {
            self.panels.layout = layout;
            events.push(Event::LayoutChanged {
                tree: self.panels.tree(),
            });
        }
    }

    fn set_monitor(
        &mut self,
        output: OutputId,
        monitor: Option<usize>,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let entry = self
            .outputs
            .iter_mut()
            .find(|(id, _)| *id == output)
            .ok_or_else(|| ApiError::OutputNotFound {
                output: output.clone(),
            })?;
        if entry.1 != monitor {
            entry.1 = monitor;
            events.push(Event::OutputMonitorChanged { output, monitor });
        }
        Ok(())
    }

    /// Gives `monitor` a role: the main output covers it, a stage display
    /// does (made the first time), or neither. Whatever covered it before
    /// and no longer may goes: the main output to an ordinary window, the
    /// stage display away.
    fn set_screen_role(
        &mut self,
        monitor: usize,
        role: opal_api::ScreenRole,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        use opal_api::ScreenRole;
        let main = OutputId::main();
        let stage = OutputId::stage();
        let covers = |state: &Self, output: &OutputId| {
            state
                .outputs
                .iter()
                .any(|(id, on)| id == output && *on == Some(monitor))
        };
        // What leaves the screen first.
        if role != ScreenRole::Audience && covers(self, &main) {
            self.set_monitor(main.clone(), None, events)?;
        }
        if role != ScreenRole::Stage && covers(self, &stage) {
            self.outputs.retain(|(id, _)| *id != stage);
            events.push(Event::OutputRemoved {
                output: stage.clone(),
            });
        }
        match role {
            ScreenRole::Audience => self.set_monitor(main, Some(monitor), events)?,
            ScreenRole::Stage => {
                if !self.outputs.iter().any(|(id, _)| *id == stage) {
                    self.outputs.push((stage.clone(), None));
                }
                self.change_output(&stage, events, |settings, look| {
                    settings.stage = true;
                    look.stage = true;
                })?;
                self.set_monitor(stage, Some(monitor), events)?;
            }
            ScreenRole::None => {}
        }
        Ok(())
    }

    /// Moves to the next (or previous) slide. At either end it stays, or
    /// goes round when the operator chose that
    /// (`settings.set_live_behaviour`); moving on to the next service item
    /// is the handle's.
    fn step(&mut self, direction: Direction, events: &mut Vec<Event>) {
        let Some(index) = self.deck.index else {
            return;
        };
        let count = self.deck.slides.len();
        let wrap = self.settings.live.at_end == opal_api::EndOfItem::Wrap;
        let played = (self.build(), self.builds());
        match stepped(direction, (index, count), played, wrap) {
            Stepped::Click(played) => {
                self.set_build(index, played);
                self.shown_at = std::time::Instant::now();
                events.push(self.live_slide_event());
            }
            Stepped::Slide(next) => {
                let built = built_coming(direction, self.deck.item.as_deref(), next);
                self.set_build(next, built);
                self.set_index(Some(next), events);
            }
            Stepped::Stay => {}
        }
    }

    /// How many clicks the live slide's builds take.
    fn builds(&self) -> usize {
        match (self.deck.index, &self.deck.item) {
            (Some(index), Some(item)) => item.builds(index),
            _ => 0,
        }
    }

    /// How many clicks of the live slide's builds have played. A slide
    /// nobody has stepped through starts with none, or with all of them
    /// while slides move on by themselves, so nothing is left unseen.
    pub fn build(&self) -> usize {
        let (Some(index), Some(item)) = (self.deck.index, &self.deck.item) else {
            return 0;
        };
        let most = item.builds(index);
        match self.build {
            Some((at, loaded, played)) if at == index && loaded == item.started => played.min(most),
            _ if self.advance.is_some() || self.live_loop.is_some() => most,
            _ => 0,
        }
    }

    /// Notes that `played` clicks of slide `index`'s builds have played.
    fn set_build(&mut self, index: usize, played: usize) {
        self.build = self
            .deck
            .item
            .as_ref()
            .map(|item| (index, item.started, played));
    }

    /// Whether moving on (or back) from the live slide would leave the
    /// live service entry for the next (or previous) one, as the operator
    /// chose (`settings.set_live_behaviour`).
    pub fn leaves_item(&self, forward: bool) -> bool {
        if self.settings.live.at_end != opal_api::EndOfItem::NextItem
            || (self.live_entry.is_none() && self.live_place.is_none())
            || self.in_app()
        {
            return false;
        }
        let count = self.deck.slides.len();
        match self.deck.index {
            // The last slide's builds play before the item is left.
            Some(index) if forward => index + 1 >= count && self.build() >= self.builds(),
            Some(index) => index == 0 && self.build() == 0,
            None => false,
        }
    }

    /// Something new went live: clear a blank, when the operator wants
    /// that, unless the outputs are showing the desktop.
    fn went_live(&mut self, events: &mut Vec<Event>) {
        if self.settings.live.unblank_on_go_live
            && self.blank.is_some_and(|mode| mode != BlankMode::Desktop)
        {
            self.set_blank(None, events);
        }
        self.media_stop_blanked = false;
        if let Some(stash) = &mut self.tour_stash {
            stash.went_live = true;
        }
    }

    /// Follows the live video or sound being controlled: paused or not,
    /// and stopping blanks to black until it plays again.
    fn media_controlled(&mut self, action: opal_api::MediaAction, events: &mut Vec<Event>) {
        use opal_api::MediaAction;
        match action {
            MediaAction::Pause => self.media_paused = true,
            MediaAction::Play | MediaAction::Restart => {
                self.media_paused = false;
                if std::mem::take(&mut self.media_stop_blanked)
                    && self.blank == Some(BlankMode::Black)
                {
                    self.set_blank(None, events);
                }
            }
            MediaAction::Stop => {
                self.media_paused = true;
                // A song's track stops under the words; the item's own
                // video or sound leaves black behind.
                if self.track.is_none() && self.blank.is_none() {
                    self.set_blank(Some(BlankMode::Black), events);
                    self.media_stop_blanked = true;
                }
            }
            MediaAction::Seek | MediaAction::Volume | MediaAction::Loop | MediaAction::Once => {}
        }
    }

    fn set_live_behaviour(
        &mut self,
        change: &opal_api::SetLiveBehaviour,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let mut behaviour = self.settings.live;
        if let Some(at_end) = change.at_end {
            behaviour.at_end = at_end;
        }
        if let Some(follow) = change.follow {
            behaviour.follow = follow;
        }
        let flags = [
            (change.unblank_on_go_live, &mut behaviour.unblank_on_go_live),
            (change.unblank_on_click, &mut behaviour.unblank_on_click),
            (change.preview_next, &mut behaviour.preview_next),
            (change.double_click_live, &mut behaviour.double_click_live),
            (change.click_previews, &mut behaviour.click_previews),
        ];
        for (given, flag) in flags {
            if let Some(on) = given {
                *flag = on;
            }
        }
        if behaviour == self.settings.live {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.live = behaviour;
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::LiveBehaviourChanged { behaviour });
        Ok(())
    }

    fn set_general(
        &mut self,
        change: &opal_api::SetGeneral,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let mut general = self.settings.general;
        if let Some(count) = change.recent_services {
            if count > opal_api::GeneralSettings::MAX_RECENT_SERVICES {
                return Err(ApiError::InvalidArguments {
                    command: "settings.set_general".into(),
                    problem: format!(
                        "recent_services must be from 0 to {}, not {count}",
                        opal_api::GeneralSettings::MAX_RECENT_SERVICES
                    ),
                });
            }
            general.recent_services = count;
        }
        if let Some(on) = change.search_as_you_type {
            general.search_as_you_type = on;
        }
        if let Some(on) = change.confirm_quit {
            general.confirm_quit = on;
        }
        if let Some(on) = change.check_for_updates {
            general.check_for_updates = on;
        }
        if let Some(on) = change.check_plugin_updates {
            general.check_plugin_updates = on;
        }
        if let Some(on) = change.developer_mode {
            general.developer_mode = on;
        }
        if let Some(on) = change.window_backdrop {
            general.window_backdrop = on;
        }
        if let Some(seconds) = change.message_seconds {
            let range = opal_api::GeneralSettings::MESSAGE_SECONDS;
            if !range.contains(&seconds) {
                return Err(ApiError::InvalidArguments {
                    command: "settings.set_general".into(),
                    problem: format!(
                        "message_seconds must be from {} to {}, not {seconds}",
                        range.start(),
                        range.end()
                    ),
                });
            }
            general.message_seconds = seconds;
        }
        if general == self.settings.general {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.general = general;
        self.store_settings(settings)?;
        events.push(Event::GeneralSettingsChanged { general });
        Ok(())
    }

    /// Moves a divider in the editor window, or puts it back
    /// (`layout.set_editor_split`).
    fn set_editor_split(
        &mut self,
        change: &opal_api::SetEditorSplit,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        use opal_api::EditorSplit;
        let &opal_api::SetEditorSplit {
            divider: split,
            width: size,
        } = change;
        if let Some(size) = size
            && !(EditorSplit::MIN_SIZE..=EditorSplit::MAX_SIZE).contains(&size)
        {
            return Err(ApiError::InvalidArguments {
                command: "layout.set_editor_split".into(),
                problem: format!(
                    "width must be from {} to {}, not {size}",
                    EditorSplit::MIN_SIZE,
                    EditorSplit::MAX_SIZE
                ),
            });
        }
        if self.settings.editor_splits.get(&split).copied() == size {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        match size {
            Some(size) => settings.editor_splits.insert(split, size),
            None => settings.editor_splits.remove(&split),
        };
        let splits = settings.editor_splits.clone();
        self.store_settings(settings)?;
        events.push(Event::EditorSplitsChanged { splits });
        Ok(())
    }

    /// Sets the theme editor's screen shapes (`layout.set_theme_shapes`).
    fn set_theme_shapes(
        &mut self,
        shapes: &[String],
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let problem = |problem: String| ApiError::InvalidArguments {
            command: "layout.set_theme_shapes".into(),
            problem,
        };
        let mut wanted: Vec<String> = Vec::new();
        for shape in shapes {
            let (w, h) = opal_api::parse_shape(shape)
                .ok_or_else(|| problem(format!("{shape:?} is not width:height, such as 4:3")))?;
            let shape = format!("{w}:{h}");
            if (w, h) != (16, 9) && !wanted.contains(&shape) {
                wanted.push(shape);
            }
        }
        if wanted.len() > opal_api::MAX_THEME_SHAPES {
            return Err(problem(format!(
                "at most {} shapes, not {}",
                opal_api::MAX_THEME_SHAPES,
                wanted.len()
            )));
        }
        if self.settings.theme_shapes == wanted {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.theme_shapes.clone_from(&wanted);
        self.store_settings(settings)?;
        events.push(Event::ThemeShapesChanged { shapes: wanted });
        Ok(())
    }

    /// Changes how presentations are shown (`settings.set_presentations`).
    fn set_presentations(
        &mut self,
        change: &opal_api::SetPresentations,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        use opal_api::PresentationApp;
        let mut presentations = self.settings.presentations.clone();
        let apps = [
            (change.powerpoint, PresentationApp::Powerpoint),
            (change.keynote, PresentationApp::Keynote),
            (change.libreoffice, PresentationApp::Libreoffice),
        ];
        for (given, app) in apps {
            match given {
                Some(true) => presentations.apps_off.retain(|off| *off != app),
                Some(false) if presentations.uses(app) => presentations.apps_off.push(app),
                _ => {}
            }
        }
        presentations.apps_off.sort();
        let flags = [
            (change.slide_timings, &mut presentations.slide_timings),
            (change.timings_off, &mut presentations.timings_off),
            (change.notes_off, &mut presentations.notes_off),
            (change.presenter_view, &mut presentations.presenter_view),
            (
                change.click_plays_builds,
                &mut presentations.click_plays_builds,
            ),
            (
                change.app_chooses_screen,
                &mut presentations.app_chooses_screen,
            ),
        ];
        for (given, flag) in flags {
            if let Some(on) = given {
                *flag = on;
            }
        }
        if presentations == self.settings.presentations {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.presentations = presentations.clone();
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        let timings = settings.presentations.timings_off != self.settings.presentations.timings_off;
        self.settings = settings;
        events.push(Event::PresentationSettingsChanged { presentations });
        if timings {
            // What is live starts or stops keeping its slides' times.
            self.shown_at = std::time::Instant::now();
            events.push(Event::AdvanceChanged {
                advance: self.advance,
            });
        }
        Ok(())
    }

    /// `settings.set_language_model`.
    fn set_language_model(
        &mut self,
        change: opal_api::SetLanguageModel,
        events: &mut Vec<Event>,
    ) -> Result<(), ApiError> {
        let opal_api::SetLanguageModel {
            on,
            custom_file,
            instructions,
            copyright_separator,
        } = change;
        let custom_file = custom_file
            .map(|file| file.trim().to_owned())
            .filter(|file| !file.is_empty());
        if let Some(file) = &custom_file
            && !std::path::Path::new(file).is_absolute()
        {
            return Err(ApiError::InvalidArguments {
                command: "settings.set_language_model".into(),
                problem: "custom_file must be a full path to a GGUF file, or null for the \
                          built-in model"
                    .into(),
            });
        }
        // The default instructions are kept as none, so they follow Opal.
        let instructions = instructions.filter(|text| {
            !text.trim().is_empty()
                && text.trim() != crate::actor::default_language_instructions().trim()
        });
        let language_model = opal_api::LanguageModelSettings {
            on,
            custom_file,
            instructions,
            copyright_separator,
        };
        if language_model == self.settings.language_model {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        settings.language_model = language_model.clone();
        if let Some(file) = &self.settings_file {
            save_settings(file, &settings).map_err(|error| ApiError::Internal {
                problem: format!("could not save settings to {}: {error}", file.display()),
            })?;
        }
        self.settings = settings;
        events.push(Event::LanguageModelChanged {
            settings: language_model,
        });
        Ok(())
    }

    fn go_to(&mut self, index: usize, events: &mut Vec<Event>) -> Result<(), ApiError> {
        let count = self.deck.slides.len();
        if count == 0 {
            return Err(ApiError::NoSlides);
        }
        if index >= count {
            return Err(ApiError::SlideOutOfRange { index, count });
        }
        if self.deck.index != Some(index) {
            self.set_build(index, 0);
            self.set_index(Some(index), events);
        } else if self.build() > 0 && self.advance.is_none() && self.live_loop.is_none() {
            // The slide again, from its start.
            self.set_build(index, 0);
            self.shown_at = std::time::Instant::now();
            events.push(self.live_slide_event());
        }
        Ok(())
    }

    fn set_index(&mut self, index: Option<usize>, events: &mut Vec<Event>) {
        self.deck.index = index;
        self.shown_at = std::time::Instant::now();
        events.push(self.live_slide_event());
        self.loop_shown(false, self.shown_at, events);
    }

    /// Refuses blanking to the theme while what is live shows as it is,
    /// without a theme (a presentation made in another app, a picture,
    /// video, sound, web page or live feed). With nothing live, the
    /// outputs blank to the theme as usual.
    fn check_live_themed(&self) -> Result<(), ApiError> {
        match &self.deck.item {
            Some(item) if !item.themed() => Err(ApiError::NoThemeToBlankTo {
                kind: item.item.kind().to_string(),
            }),
            _ => Ok(()),
        }
    }

    /// A blank key: blanks to `mode`, or shows the slide again when the
    /// output is blanked that way already.
    fn switch_blank(&mut self, mode: BlankMode, events: &mut Vec<Event>) {
        if self.blank == Some(mode) {
            self.set_blank(None, events);
        } else {
            self.set_blank(Some(mode), events);
        }
    }

    fn set_blank(&mut self, blank: Option<BlankMode>, events: &mut Vec<Event>) {
        self.media_stop_blanked = false;
        if self.blank != blank {
            self.blank = blank;
            // Unblanking gives the slide its full time again.
            self.shown_at = std::time::Instant::now();
            events.push(Event::BlankChanged { blank });
            if blank.is_none() {
                self.loop_shown(false, self.shown_at, events);
            }
        }
    }

    fn set_advance(&mut self, advance: Option<opal_api::AutoAdvance>, events: &mut Vec<Event>) {
        // The app moves its own show on.
        let advance = advance.filter(|_| !self.in_app());
        self.shown_at = std::time::Instant::now();
        if self.advance != advance {
            self.advance = advance;
            events.push(Event::AdvanceChanged { advance });
        }
    }

    /// Swaps in a new deck, returning the old one. Moving on by itself
    /// stops: it belonged to the slides before.
    fn replace_deck(&mut self, deck: Deck, events: &mut Vec<Event>) -> Deck {
        self.set_advance(None, events);
        self.live_timings = None;
        self.live_notes = None;
        // A new item plays from its start, and a song's track stops.
        self.media_paused = false;
        if self.track.take().is_some() {
            events.push(Event::TrackChanged { track: None });
        }
        let mut deck = deck;
        // The transition in from the item before: the entry's own, else
        // this computer's default.
        if let Some(item) = &mut deck.item
            && item.item_transition.is_none()
            && let Some(default) = self
                .settings
                .defaults
                .item_transition
                .as_ref()
                .and_then(model_transition)
        {
            Arc::make_mut(item).item_transition = Some(default);
        }
        let before = std::mem::replace(&mut self.deck, deck);
        // Blanked to the theme when something without one goes live: the
        // logo instead. It stays when a themed item
        // follows.
        if self.blank == Some(BlankMode::Background) && self.check_live_themed().is_err() {
            self.set_blank(Some(BlankMode::Logo), events);
        }
        self.live_item.send_replace(self.deck.item.clone());
        events.push(Event::SlidesReplaced {
            count: self.deck.slides.len(),
        });
        events.push(self.live_slide_event());
        self.start_loop(false, events);
        before
    }

    /// `live.clear`: leaves nothing live, and says what was, for Undo.
    fn clear_live(&mut self, events: &mut Vec<Event>) -> Result<Change, ApiError> {
        if self.deck.slides.is_empty() && self.deck.item.is_none() {
            return Err(ApiError::NoSlides);
        }
        let after = Deck {
            index: None,
            slides: Vec::new(),
            item: None,
        };
        let before = self.replace_deck(after.clone(), events);
        self.set_live_entry(None, events);
        // Nothing is left to hide; outputs that stepped aside stay.
        if self.blank.is_some_and(|mode| mode != BlankMode::Desktop) {
            self.set_blank(None, events);
        }
        self.media_stop_blanked = false;
        Ok(Change::ReplaceSlides { before, after })
    }

    fn revert(&mut self, change: &Change, events: &mut Vec<Event>) {
        match change {
            Change::ReplaceSlides { before, .. } => {
                self.replace_deck(before.clone(), events);
            }
            // Checked in `dispatch`: the lane undoes these.
            Change::Library(_) => {}
            Change::Service { before, .. } => self.restore_service(before, events),
        }
    }

    fn reapply(&mut self, change: &Change, events: &mut Vec<Event>) {
        match change {
            Change::ReplaceSlides { after, .. } => {
                self.replace_deck(after.clone(), events);
            }
            Change::Library(_) => {}
            Change::Service { after, .. } => self.restore_service(after, events),
        }
    }

    /// Whether the live item is a presentation shown in its own app.
    fn in_app(&self) -> bool {
        self.deck
            .item
            .as_ref()
            .is_some_and(|item| item.info.shown_in.is_some())
    }

    /// A presentation shown in its own app reached `place`, moved from Opal
    /// or in the app itself: the live slide follows.
    pub fn show_moved(&mut self, place: crate::ports::ShowPlace) -> Receipt {
        let mut events = Vec::new();
        // Slide 0 is no place: PowerPoint says it while a transition plays.
        if self.in_app() && !self.deck.slides.is_empty() && place.slide > 0 {
            let last = self.deck.slides.len() - 1;
            let index = (place.slide as usize - 1).min(last);
            if self.deck.index != Some(index) {
                self.set_index(Some(index), &mut events);
            }
        }
        self.finish(events)
    }

    /// Shows Live's item (or Preview's, when `preview`) with the themes
    /// the theme level now picks: `after` is `before` with new themes.
    /// Nothing changes when the deck has moved on to something else since
    /// `before` was read. The slide stays where it is.
    pub fn retheme(
        &mut self,
        preview: bool,
        before: &Arc<crate::items::ItemSlides>,
        after: crate::items::ItemSlides,
    ) -> Receipt {
        // Another theme may fit the words onto more slides or fewer.
        let mut events = Vec::new();
        self.reword_deck(preview, Some(before), after, &mut events);
        self.finish(events)
    }

    /// Shows Live's item (or Preview's, when `preview`) with new words:
    /// `after` is `before` as saved since. Nothing changes when the deck
    /// has moved on to something else since `before` was read. The slide
    /// stays where it is, or the last one when there are fewer now.
    pub fn reword(
        &mut self,
        preview: bool,
        before: &Arc<crate::items::ItemSlides>,
        after: crate::items::ItemSlides,
    ) -> Receipt {
        let mut events = Vec::new();
        self.reword_deck(preview, Some(before), after, &mut events);
        self.finish(events)
    }

    fn reword_deck(
        &mut self,
        preview: bool,
        before: Option<&Arc<crate::items::ItemSlides>>,
        after: crate::items::ItemSlides,
        events: &mut Vec<Event>,
    ) {
        let mut after = after;
        after.flow(&*self.text.0);
        let deck = if preview {
            &mut self.preview
        } else {
            &mut self.deck
        };
        let current = deck.item.as_ref().is_some_and(|item| {
            before.is_none_or(|before| Arc::ptr_eq(item, before)) && **item != after
        });
        if !current {
            return;
        }
        let count = after.texts.len();
        let replaced = deck.slides != after.texts;
        // A cover slide coming or going moves the words along by one; stay
        // on the same words.
        let cover = |item: &crate::items::ItemSlides| {
            item.slides
                .first()
                .is_some_and(|slide| opal_model::cover::is_cover(&slide.section))
        };
        let before_cover = deck.item.as_deref().is_some_and(cover);
        let after_cover = cover(&after);
        deck.slides.clone_from(&after.texts);
        deck.index = deck
            .index
            .filter(|_| count > 0)
            .map(|index| match (before_cover, after_cover) {
                (false, true) => index + 1,
                (true, false) => index.saturating_sub(1),
                _ => index,
            })
            .map(|index| index.min(count - 1));
        let item = Some(Arc::new(after));
        deck.item.clone_from(&item);
        if preview {
            self.preview_item.send_replace(item);
            events.push(self.preview_event());
        } else {
            self.live_item.send_replace(item);
            if replaced {
                events.push(Event::SlidesReplaced { count });
            }
            events.push(self.live_slide_event());
        }
    }

    /// A song or custom slides in the library changed (`id`); `before` is
    /// the item as it was and `after` as it is now.
    ///
    /// When saving doesn't update the service (`follow` off), each entry
    /// for the item keeps `before` from now on. When it does, entries
    /// follow the library, except that a service stays as planned: an
    /// entry whose arrangement changed or no longer exists keeps
    /// `before`, and an entry that kept a copy goes back to the library's
    /// item only when its arrangement there matches. Words changed for
    /// this service only (`own_copy`) stay either way.
    pub fn item_edited(
        &mut self,
        id: opal_model::ItemId,
        before: Option<&serde_json::Value>,
        after: Option<&serde_json::Value>,
        follow: bool,
    ) -> Receipt {
        let mut events = Vec::new();
        // What each entry does: Some(true) keep `before`, Some(false) go
        // back to the library, None stay as it is.
        let action = |entry: &opal_model::service::ServiceEntry| -> Option<bool> {
            if entry.item != Some(id) || entry.is_heading() || entry.is_passage() || entry.own_copy
            {
                return None;
            }
            let variation = entry.variation.as_ref();
            match (follow, entry.use_snapshot) {
                (false, false) => before.map(|_| true),
                (false, true) => None,
                (true, false) => {
                    let (before, after) = (before?, after?);
                    (!crate::versions::same_arrangement(before, after, variation)).then_some(true)
                }
                (true, true) => match (entry.snapshot.as_ref(), after) {
                    (Some(kept), Some(after)) => {
                        crate::versions::same_arrangement(kept, after, variation).then_some(false)
                    }
                    _ => Some(false),
                },
            }
        };
        let touches = |entry: &opal_model::service::ServiceEntry| action(entry).is_some();
        let any = self
            .service
            .as_ref()
            .and_then(|(item, _)| item.body.service())
            .is_some_and(|content| content.entries.iter().any(touches));
        if any {
            let _ = self.change_service("library.save_item", &mut events, |content| {
                for entry in &mut content.entries {
                    match (action(entry), before) {
                        (Some(true), Some(before)) => {
                            entry.snapshot = Some(before.clone());
                            entry.use_snapshot = true;
                        }
                        (Some(false), _) => {
                            entry.use_snapshot = false;
                            entry.snapshot = None;
                        }
                        _ => {}
                    }
                }
                Ok(())
            });
        }
        self.finish(events)
    }

    fn live_slide_event(&self) -> Event {
        Event::LiveSlideChanged {
            index: self.deck.index,
            text: self
                .deck
                .index
                .and_then(|index| self.deck.slides.get(index).cloned()),
            build: self.build(),
        }
    }

    #[cfg(test)]
    pub fn history(&self) -> &History {
        &self.history
    }
}

/// How an undo or redo goes on: done already, or a library change for the
/// library lane to reverse.
#[derive(Debug)]
pub(crate) enum UndoStep {
    /// A live change, undone; this is its receipt.
    Done(Receipt),
    /// A library change, taken off the history.
    Library(Entry),
}

/// An advance of `seconds`, or why it can't be.
fn checked_advance(
    command: &str,
    seconds: f64,
    looped: bool,
) -> Result<opal_api::AutoAdvance, ApiError> {
    let range = opal_api::AutoAdvance::MIN_SECONDS..=opal_api::AutoAdvance::MAX_SECONDS;
    if !range.contains(&seconds) {
        return Err(ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: format!(
                "seconds must be between {} and {}",
                range.start(),
                range.end()
            ),
        });
    }
    Ok(opal_api::AutoAdvance { seconds, looped })
}

/// Writes settings to a temporary file beside `file`, then renames it over.
/// The file the OBS password is kept in, beside the settings file.
fn obs_password_file(settings: &std::path::Path) -> std::path::PathBuf {
    settings.with_file_name("obs-password")
}

/// Writes `text` to `path`, readable only by the user on Unix, or removes
/// the file when there is no text.
fn write_private(path: &std::path::Path, text: Option<&str>) -> std::io::Result<()> {
    let Some(text) = text else {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
    }
    std::fs::rename(&temporary, path)
}

/// Text with spaces trimmed, or `None` when there is none.
fn trimmed(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// `current` with the values `change` gives, checked.
fn alert_style(
    command: &str,
    current: &opal_api::AlertStyle,
    change: opal_api::SetAlertStyle,
) -> Result<opal_api::AlertStyle, ApiError> {
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem,
    };
    let colour = |colour: Option<String>| -> Result<Option<String>, ApiError> {
        let Some(colour) = colour.map(|c| c.trim().to_ascii_uppercase()) else {
            return Ok(None);
        };
        if crate::alerts::is_colour(&colour, false) {
            Ok(Some(colour))
        } else {
            Err(invalid(format!("`{colour}` is not a colour like #1A2B3C")))
        }
    };
    let mut style = current.clone();
    if let Some(position) = change.position {
        style.position = position;
    }
    if let Some(text_colour) = colour(change.text_colour)? {
        style.text_colour = text_colour;
    }
    if let Some(background) = colour(change.background)? {
        style.background = background;
    }
    if let Some(opacity) = change.background_opacity {
        if !(0.0..=100.0).contains(&opacity) {
            return Err(invalid(
                "background_opacity must be between 0 and 100".into(),
            ));
        }
        style.background_opacity = opacity;
    }
    if let Some(font) = change.font {
        let font = font.trim();
        style.font = (!font.is_empty()).then(|| font.to_owned());
    }
    if let Some(size) = change.size {
        if !(2.0..=20.0).contains(&size) {
            return Err(invalid("size must be between 2 and 20".into()));
        }
        style.size = size;
    }
    if let Some(scroll) = change.scroll {
        style.scroll = scroll;
    }
    if let Some(repeat) = change.repeat {
        if !(1..=10).contains(&repeat) {
            return Err(invalid("repeat must be between 1 and 10".into()));
        }
        style.repeat = repeat;
    }
    if let Some(seconds) = change.seconds {
        if seconds > 3600 {
            return Err(invalid("seconds must be 3600 or less".into()));
        }
        style.seconds = seconds;
    }
    Ok(style)
}

/// A colour typed as `#rrggbb` (or `rrggbb`, in any case), as `#rrggbb`
/// in small letters; `None` for anything else.
fn normalise_colour(text: &str) -> Option<String> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex.to_ascii_lowercase()))
}

/// `settings.set_defaults`' choices for songs in the service and for new
/// services (their name pattern, usual day and starting time), checked.
fn new_service_defaults(
    change: &opal_api::SetDefaults,
    defaults: &mut opal_api::ItemDefaults,
) -> Result<(), ApiError> {
    if let Some(capitals) = change.song_capitals {
        defaults.song_capitals = capitals;
    }
    if let Some(cover) = change.song_cover {
        defaults.song_cover = cover;
    }
    if let Some(footer) = &change.song_footer {
        // Line ends as typed on any computer; blank is the standard footer.
        let footer = footer.replace("\r\n", "\n").replace('\r', "\n");
        defaults.song_footer = if footer.trim().is_empty() {
            String::new()
        } else {
            footer.trim_matches('\n').to_owned()
        };
    }
    if let Some(footer) = &change.bible_footer {
        let footer = footer.replace("\r\n", "\n").replace('\r', "\n");
        defaults.bible_footer = if footer.trim().is_empty() {
            String::new()
        } else {
            footer.trim_matches('\n').to_owned()
        };
    }
    if let Some(reference) = &change.bible_reference {
        let reference = reference.replace("\r\n", "\n").replace('\r', "\n");
        defaults.bible_reference = if reference.trim().is_empty() {
            String::new()
        } else {
            reference.trim_matches('\n').to_owned()
        };
    }
    if let Some(update) = change.update_service_on_edit {
        defaults.update_service_on_edit = update;
    }
    if let Some(pattern) = &change.service_name {
        let pattern = pattern.trim();
        defaults.service_name = if pattern.is_empty() {
            opal_api::DEFAULT_SERVICE_NAME.to_owned()
        } else {
            pattern.to_owned()
        };
    }
    if let Some(day) = change.service_day {
        defaults.service_day = day;
    }
    if let Some(time) = &change.service_time {
        let parsed =
            crate::service_name::parse_time(time).ok_or_else(|| ApiError::InvalidArguments {
                command: "settings.set_defaults".into(),
                problem: "a service's starting time is written HH:MM, such as 10:00".into(),
            })?;
        defaults.service_time = format!("{:02}:{:02}", parsed.hour(), parsed.minute());
    }
    if let Some(folder) = &change.service_folder {
        let folder = folder.trim();
        if !folder.is_empty() && !std::path::Path::new(folder).is_absolute() {
            return Err(ApiError::InvalidArguments {
                command: "settings.set_defaults".into(),
                problem: "the folder for services must be a full path".into(),
            });
        }
        folder.clone_into(&mut defaults.service_folder);
    }
    if let Some(transition) = parse_transition(
        "settings.set_defaults",
        change.item_transition.as_deref(),
        change.item_transition_seconds,
        change.item_transition_direction.as_deref(),
    )? {
        defaults.item_transition = transition.as_ref().map(api_transition);
    }
    Ok(())
}

/// A transition as `service.state` and the settings report it.
pub(crate) fn api_transition(t: &opal_model::theme::Transition) -> opal_api::EntryTransition {
    opal_api::EntryTransition {
        kind: t.transition_type.to_string(),
        seconds: t.duration,
        direction: t.direction.as_ref().map(ToString::to_string),
    }
}

/// A transition the settings or `service.state` report, as a theme holds
/// it; `None` for a kind this version does not know.
pub(crate) fn model_transition(
    t: &opal_api::EntryTransition,
) -> Option<opal_model::theme::Transition> {
    parse_transition(
        "",
        Some(&t.kind),
        t.seconds.filter(|s| (0.0..=10.0).contains(s)),
        t.direction.as_deref(),
    )
    .ok()
    .flatten()
    .flatten()
}

fn save_settings(file: &std::path::Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, file)
}

/// Checks a media command's values: `seek` needs `seconds` (0 or more) and
/// `volume` needs `volume` (from 0 to 1). Returns the ones that apply to
/// `action`.
fn media_values(
    command: &str,
    action: opal_api::MediaAction,
    seconds: Option<f64>,
    volume: Option<f64>,
) -> Result<(Option<f64>, Option<f64>), ApiError> {
    let invalid = |problem: &str| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem: problem.to_owned(),
    };
    match action {
        opal_api::MediaAction::Seek => match seconds {
            Some(seconds) if seconds.is_finite() && seconds >= 0.0 => Ok((Some(seconds), None)),
            Some(_) => Err(invalid("`seconds` must be 0 or more")),
            None => Err(invalid("`seek` needs `seconds`")),
        },
        opal_api::MediaAction::Volume => match volume {
            Some(volume) if (0.0..=1.0).contains(&volume) => Ok((None, Some(volume))),
            Some(_) => Err(invalid("`volume` must be from 0 to 1")),
            None => Err(invalid("`volume` needs `volume`")),
        },
        opal_api::MediaAction::Play
        | opal_api::MediaAction::Pause
        | opal_api::MediaAction::Restart
        | opal_api::MediaAction::Stop
        | opal_api::MediaAction::Loop
        | opal_api::MediaAction::Once => Ok((None, None)),
    }
}

/// Where a live service entry was, after it was taken out of the service:
/// the entries either side of it that are still there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePlace {
    pub previous: Option<String>,
    pub next: Option<String>,
}

/// Commands a tour's sample service can't take: they would save it or put
/// another service in its place. (Changes are refused in
/// `change_service`.)
pub(crate) fn refused_while_touring(command: &Command) -> bool {
    matches!(
        command,
        Command::NewService(_)
            | Command::OpenService(_)
            | Command::SaveService(_)
            | Command::SaveServiceAs(_)
            | Command::DiscardServiceChanges(_)
    )
}

/// Where Preview's item came from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreviewFrom {
    /// The library, or nowhere in particular.
    Item,
    /// This entry of the open service.
    Entry(String),
    /// A service entry that is no longer in the open service: it goes
    /// live as Preview shows it rather than from the service.
    GoneEntry,
    /// A Bible passage from the Bible panel: it goes live as Preview shows
    /// it.
    Passage,
}

fn no_entry(_command: &str, entry: &str) -> ApiError {
    ApiError::EntryNotFound {
        entry: entry.to_owned(),
    }
}

/// A loop as `service.state` reports it, before the handle adds what the
/// library says about its items.
pub(crate) fn entry_loop(looped: &opal_model::loops::LoopContent) -> opal_api::EntryLoop {
    let repeat = &looped.repeat;
    opal_api::EntryLoop {
        default_seconds: looped.default_seconds(),
        default_transition: looped.defaults.transition.as_ref().map(api_transition),
        times: repeat.rounds(),
        then: opal_api::LoopEnd::named(repeat.then().as_str()).unwrap_or_default(),
        items: looped
            .items
            .iter()
            .map(|item| opal_api::LoopItemInfo {
                id: item.id.clone(),
                item: item.item.to_string(),
                title: item.title.clone(),
                kind: None,
                seconds: opal_model::loops::LoopContent::own_seconds(item),
                until_end: false,
                transition: item.transition.as_ref().map(api_transition),
                pages: item.pages.clone(),
                sound: item.sound != Some(false),
                ends_loop: item.ends_loop,
                own_copy: item.own_copy && item.snapshot.is_some(),
                missing: false,
            })
            .collect(),
    }
}

/// The kinds of item `palette.open` can limit the search to.
const PALETTE_SCOPES: [&str; 10] = [
    "song",
    "bible",
    "slides",
    "media",
    "presentation",
    "countdown",
    "web",
    "camera",
    "loop",
    "theme",
];

/// What `live.control_loop` or `preview.control_loop` asks of the loop.
fn loop_control(
    command: &str,
    action: opal_api::LoopAction,
    on: Option<bool>,
) -> Result<crate::loops::LoopControl, ApiError> {
    use crate::loops::LoopControl;
    use opal_api::LoopAction;
    if on.is_some() && action != LoopAction::Repeat {
        return Err(ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: "`on` goes with `repeat`".into(),
        });
    }
    Ok(match action {
        LoopAction::Play => LoopControl::Play,
        LoopAction::Pause => LoopControl::Pause,
        LoopAction::Restart => LoopControl::Restart,
        LoopAction::Stop => LoopControl::Stop,
        LoopAction::Repeat => {
            LoopControl::Repeat(on.ok_or_else(|| ApiError::InvalidArguments {
                command: command.to_owned(),
                problem: "`repeat` needs `on`: true or false".into(),
            })?)
        }
    })
}

/// The editor's request for a `loop.*` command (`None` for any other
/// command). `added` holds the library items `loop.add_items` adds, as the
/// handle found them.
#[allow(
    clippy::too_many_lines,
    reason = "one short arm per command reads best"
)]
pub(crate) fn loop_request(
    command: &Command,
    added: &[ItemFile],
) -> Result<Option<opal_api::EditorRequest>, ApiError> {
    use opal_api::EditorRequest;
    let id = command.id();
    let invalid = |problem: &str| ApiError::InvalidArguments {
        command: id.to_owned(),
        problem: problem.to_owned(),
    };
    let needs_items = |items: &[String]| {
        if items.is_empty() {
            Err(invalid("give the loop's items, by id"))
        } else {
            Ok(())
        }
    };
    let chosen = |items: &[String], all: bool| match (items.is_empty(), all) {
        (true, false) => Err(invalid("give the loop's items, by id, or `all`")),
        (false, true) => Err(invalid("give either items or `all`, not both")),
        _ => Ok(()),
    };
    Ok(Some(match command {
        Command::AddLoopItems(opal_api::AddLoopItems { items, at }) => {
            if items.is_empty() || added.is_empty() {
                return Err(invalid("give the library items to add"));
            }
            EditorRequest::LoopAddItems {
                items: added
                    .iter()
                    .map(|member| opal_api::LoopItemChoice {
                        item: member.item.id.to_string(),
                        title: member.item.title.clone(),
                        kind: opal_model::loops::LoopKind::of(&member.item)
                            .map_or("", opal_model::loops::LoopKind::name)
                            .to_owned(),
                    })
                    .collect(),
                at: *at,
            }
        }
        Command::RemoveLoopItems(opal_api::RemoveLoopItems { items }) => {
            needs_items(items)?;
            EditorRequest::LoopRemoveItems {
                items: items.clone(),
            }
        }
        Command::MoveLoopItems(opal_api::MoveLoopItems { items, to }) => {
            needs_items(items)?;
            EditorRequest::LoopMoveItems {
                items: items.clone(),
                to: *to,
            }
        }
        Command::SetLoopTiming(change) => {
            chosen(&change.items, change.all)?;
            let time = match (change.seconds, change.until_end, change.default) {
                (Some(seconds), false, false) => {
                    if !crate::loops::LOOP_SECONDS.contains(&seconds) {
                        return Err(invalid("an item shows for 0.5 to 3600 sec"));
                    }
                    opal_api::LoopTime::Seconds(seconds)
                }
                (None, true, false) => {
                    if change.all {
                        return Err(invalid(
                            "the loop's Default is a number of seconds; only videos and \
                             countdowns show until they end",
                        ));
                    }
                    opal_api::LoopTime::UntilEnd
                }
                (None, false, true) => opal_api::LoopTime::Default,
                _ => return Err(invalid("give one of `seconds`, `until_end` or `default`")),
            };
            EditorRequest::LoopSetTiming {
                items: change.items.clone(),
                all: change.all,
                time,
            }
        }
        Command::SetLoopTransition(change) => {
            chosen(&change.items, change.all)?;
            let given = change
                .transition
                .as_deref()
                .is_some_and(|kind| !kind.trim().is_empty());
            if given == change.default {
                return Err(invalid("give either `transition` or `default`"));
            }
            let transition = if change.default {
                None
            } else {
                parse_transition(
                    id,
                    change.transition.as_deref(),
                    change.transition_seconds,
                    change.transition_direction.as_deref(),
                )?
                .flatten()
                .as_ref()
                .map(api_transition)
            };
            EditorRequest::LoopSetTransition {
                items: change.items.clone(),
                all: change.all,
                transition,
            }
        }
        Command::ResetLoopItems(opal_api::ResetLoopItems { items }) => {
            needs_items(items)?;
            EditorRequest::LoopResetItems {
                items: items.clone(),
            }
        }
        Command::SetLoopRepeat(opal_api::SetLoopRepeat { times, then }) => {
            if times.is_some_and(|times| !(1..=999).contains(&times)) {
                return Err(invalid("a loop goes round 1 to 999 times, or for ever"));
            }
            EditorRequest::LoopSetRepeat {
                times: *times,
                then: *then,
            }
        }
        Command::SetLoopItem(opal_api::SetLoopItem {
            item,
            pages,
            sound,
            ends_loop,
        }) => {
            if pages.is_none() && sound.is_none() && ends_loop.is_none() {
                return Err(invalid("give `pages`, `sound` or `ends_loop`"));
            }
            EditorRequest::LoopSetItem {
                item: item.clone(),
                pages: pages.clone(),
                sound: *sound,
                ends_loop: *ends_loop,
            }
        }
        _ => return Ok(None),
    }))
}

/// What `service.set_entry` asks the entry's transition to become: `None`
/// to leave it, `Some(None)` to clear it.
#[allow(
    clippy::option_option,
    reason = "leaving the transition alone and clearing it are different"
)]
fn entry_transition(
    command: &str,
    change: &opal_api::SetServiceEntry,
) -> Result<Option<Option<opal_model::theme::Transition>>, ApiError> {
    parse_transition(
        command,
        change.transition.as_deref(),
        change.transition_seconds,
        change.transition_direction.as_deref(),
    )
}

/// A transition as a command gives it: a kind (empty clears it), with a
/// length and direction. `None` to leave it, `Some(None)` to clear it.
#[allow(
    clippy::option_option,
    reason = "leaving the transition alone and clearing it are different"
)]
pub(crate) fn parse_transition(
    command: &str,
    kind: Option<&str>,
    seconds: Option<f64>,
    direction: Option<&str>,
) -> Result<Option<Option<opal_model::theme::Transition>>, ApiError> {
    use opal_model::theme::{Direction, Transition, TransitionType};
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem,
    };
    let Some(kind) = kind.map(str::trim) else {
        if seconds.is_some() || direction.is_some() {
            return Err(invalid(
                "a transition's length or direction needs `transition` too".into(),
            ));
        }
        return Ok(None);
    };
    if kind.is_empty() {
        return Ok(Some(None));
    }
    let transition_type = TransitionType::from(kind);
    if !transition_type.is_known() {
        return Err(invalid(format!(
            "`{kind}` is not a transition (cut, fade, through-black, blur-in, drop-in, \
             fade-and-scale, rise, reveal, film-dissolve, slide, wipe, cover, uncover, split, zoom, \
             circle, diamond, box, plus, clock, wedge, wheel, blinds, checkerboard, bars, strips, \
             comb, newsflash, dissolve, flash, ripple, honeycomb, glitter, shred, window, cube, flip, doors, \
             pan, ferris-wheel, conveyor, gallery or fly-through)"
        )));
    }
    let duration = match seconds {
        Some(seconds) if !(0.0..=10.0).contains(&seconds) => {
            return Err(invalid("a transition takes from 0 to 10 seconds".into()));
        }
        seconds => seconds,
    };
    let direction = match direction.map(str::trim) {
        None | Some("") => None,
        Some(text) => {
            let direction = Direction::from(text);
            if !direction.is_known() {
                return Err(invalid(format!(
                    "`{text}` is not a direction (left, right, up, down, in, out, horizontal, \
                     vertical, down-right, down-left, up-right or up-left)"
                )));
            }
            Some(direction)
        }
    };
    Ok(Some(Some(Transition {
        transition_type,
        duration,
        direction,
        animate_footer: false,
        extra: opal_model::Extra::new(),
    })))
}

/// The item `service.edit_here` was given, read as a song, custom slides
/// or a loop: the service's own copy of it.
fn own_words_item(command: &str, item: &serde_json::Value) -> Result<opal_model::Item, ApiError> {
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem,
    };
    let bytes = serde_json::to_vec(item).map_err(|error| invalid(error.to_string()))?;
    let loaded = opal_model::Item::from_slice(&bytes)
        .map_err(|error| invalid(format!("the item can't be read: {error}")))?;
    if !matches!(
        loaded.item.kind(),
        opal_model::Kind::Song | opal_model::Kind::Slides | opal_model::Kind::Loop
    ) {
        return Err(invalid(format!(
            "a {} can't be changed for one service; only songs, custom slides and loops can",
            loaded.item.kind()
        )));
    }
    Ok(loaded.item)
}

/// Takes `entry` and `others` out of the service, in running order, for
/// `service.remove` and `service.move`. Each must be there; one named twice
/// counts once.
fn take_entries(
    command: &str,
    content: &mut opal_model::service::ServiceContent,
    entry: &str,
    others: &[String],
) -> Result<Vec<opal_model::service::ServiceEntry>, ApiError> {
    let wanted: std::collections::BTreeSet<&str> = std::iter::once(entry)
        .chain(others.iter().map(String::as_str))
        .collect();
    if let Some(missing) = wanted.iter().find(|id| content.position(id).is_none()) {
        return Err(no_entry(command, missing));
    }
    let (taken, kept) = std::mem::take(&mut content.entries)
        .into_iter()
        .partition(|e| wanted.contains(e.id.as_str()));
    content.entries = kept;
    Ok(taken)
}

/// The passage words the handle took for `entry` ("" for a new passage).
fn carried_words(
    file: &crate::items::ItemFile,
    entry: &str,
) -> Vec<opal_model::service::CarriedBible> {
    file.carried
        .iter()
        .find(|(id, _)| id == entry)
        .map_or_else(Vec::new, |(_, carried)| carried.clone())
}

/// `service.set_entry`'s other range or translation for a Bible passage,
/// with its words and its title as the Bible names its books.
fn change_passage_source(
    command: &str,
    entry: &mut opal_model::service::ServiceEntry,
    change: &opal_api::SetServiceEntry,
    title: String,
    carried: Vec<opal_model::service::CarriedBible>,
) -> Result<(), ApiError> {
    let passage = entry
        .passage
        .as_mut()
        .ok_or_else(|| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: "only a Bible passage has a reference and Bibles".into(),
        })?;
    if let Some(reference) = change.passage_reference.as_deref().map(str::trim) {
        reference.clone_into(&mut passage.reference);
    }
    if let Some(bible) = change
        .passage_bible
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    {
        bible.clone_into(&mut passage.bible);
    }
    if let Some(second) = change.second_bible.as_deref().map(str::trim) {
        passage.second_bible =
            (!second.is_empty() && second != passage.bible).then(|| second.to_owned());
    }
    passage.carried = carried;
    entry.title = Some(title);
    Ok(())
}

/// The background a dropped picture, video or live feed makes, and the
/// file it uses (none for a live feed).
pub(crate) fn dropped_background(
    command: &str,
    item: &opal_model::Item,
) -> Result<
    (
        opal_model::theme::BackgroundChange,
        Option<opal_model::AssetRef>,
    ),
    ApiError,
> {
    use opal_model::media::MediaType;
    use opal_model::theme::edit::BackgroundKind;
    let mut change = opal_model::theme::BackgroundChange::default();
    match &item.body {
        opal_model::Body::Media { content, .. }
            if matches!(content.media_type, MediaType::Image | MediaType::Video) =>
        {
            change.kind = Some(if content.media_type == MediaType::Video {
                BackgroundKind::Video
            } else {
                BackgroundKind::Picture
            });
            change.asset = Some(content.asset.clone());
            change.asset_name = Some(item.title.clone()).filter(|t| !t.trim().is_empty());
            let asset = content.asset.clone();
            Ok((change, Some(asset)))
        }
        opal_model::Body::Camera { content, .. } => {
            let clean = |text: &Option<String>| text.clone().filter(|t| !t.trim().is_empty());
            match (
                clean(&content.device),
                clean(&content.url),
                clean(&content.ndi),
            ) {
                (Some(device), _, _) => change.device = Some(device),
                (None, Some(url), _) => change.url = Some(url),
                (None, None, Some(ndi)) => change.ndi = Some(ndi),
                (None, None, None) => {
                    return Err(ApiError::InvalidArguments {
                        command: command.to_owned(),
                        problem: "this live feed has no source; choose one in its details first"
                            .into(),
                    });
                }
            }
            change.kind = Some(BackgroundKind::Feed);
            Ok((change, None))
        }
        _ => Err(ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: format!(
                "“{}” is not a picture, video or live feed; only those can be a background",
                item.title
            ),
        }),
    }
}

/// Makes `change` the background of all of `entry`'s slides, for this
/// service only, keeping how the one before filled the screen and its
/// effects.
fn set_entry_background(
    entry: &mut opal_model::service::ServiceEntry,
    change: opal_model::theme::BackgroundChange,
) {
    put_background(&mut entry.theme, change);
}

/// Makes `change` the background `theme` chooses for all its slides,
/// keeping how the one before filled the screen and its effects.
pub(crate) fn put_background(
    theme: &mut Option<opal_model::ThemeRef>,
    mut change: opal_model::theme::BackgroundChange,
) {
    let theme = theme.get_or_insert_with(opal_model::ThemeRef::default);
    if let Some(before) = &theme.overrides.background {
        if change.fit.is_none() {
            change.fit.clone_from(&before.fit);
        }
        if change.focus.is_none() {
            change.focus.clone_from(&before.focus);
        }
        change.filters.clone_from(&before.filters);
    }
    theme.overrides.background = Some(change);
}

/// Applies `service.set_entry`'s changes to `entry`.
#[allow(
    clippy::needless_pass_by_value,
    clippy::option_option,
    reason = "the change is used up; leaving the transition alone and clearing it differ"
)]
fn change_entry(
    command: &str,
    entry: &mut opal_model::service::ServiceEntry,
    change: opal_api::SetServiceEntry,
    (transition, item_transition): (
        Option<Option<opal_model::theme::Transition>>,
        Option<Option<opal_model::theme::Transition>>,
    ),
) -> Result<(), ApiError> {
    let text = |t: String| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    if let Some(notes) = change.notes {
        entry.notes = text(notes);
    }
    if let Some(length) = change.length {
        entry.length = (length > 0.0).then_some(length);
    }
    if let Some(variation) = change.variation {
        entry.variation = text(variation).map(opal_model::VariationId::from);
    }
    if let Some(title) = change.title {
        if entry.is_heading() {
            // A heading always has words.
            if let Some(words) = text(title) {
                entry.title = Some(words);
            }
        } else {
            // Its own title; the item's again when it is the same.
            entry.own_title = text(title).filter(|own| Some(own) != entry.title.as_ref());
        }
    }
    if let Some(seconds) = change.advance {
        entry.advance = (seconds > 0.0).then(|| opal_model::service::Advance {
            seconds,
            looped: None,
            extra: opal_model::Extra::default(),
        });
    }
    if let (Some(looped), Some(advance)) = (change.looped, entry.advance.as_mut()) {
        advance.looped = looped.then_some(true);
    }
    if let Some(theme) = change.theme {
        let theme = match text(theme) {
            Some(id) => Some(ItemId::parse(&id).map_err(|_| ApiError::ItemNotFound { id })?),
            None => None,
        };
        // Changes made for this service stay with whichever theme.
        let (overrides, extra) = entry
            .theme
            .take()
            .map_or_else(Default::default, |d| (d.overrides, d.extra));
        entry.theme = (theme.is_some() || !overrides.is_empty() || !extra.is_empty()).then_some(
            opal_model::ThemeRef {
                theme,
                overrides,
                extra,
            },
        );
    }
    if let Some(transition) = transition {
        entry.transition = transition;
    }
    if let Some(transition) = item_transition {
        entry.item_transition = transition;
    }
    if let Some(start) = change.start {
        entry.start = (start > 0.0).then_some(start);
    }
    if let Some(end) = change.end {
        entry.end = (end > 0.0).then_some(end);
    }
    if let (Some(start), Some(end)) = (entry.start, entry.end)
        && end <= start
    {
        return Err(ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: "the end must come after the start".into(),
        });
    }
    change_passage(command, entry, change.verse_layout.as_deref())
}

/// Applies `service.set_entry`'s change to how a Bible passage's verses
/// go on its slides.
fn change_passage(
    command: &str,
    entry: &mut opal_model::service::ServiceEntry,
    layout: Option<&str>,
) -> Result<(), ApiError> {
    if layout.is_none() {
        return Ok(());
    }
    let invalid = |problem: String| ApiError::InvalidArguments {
        command: command.to_owned(),
        problem,
    };
    let Some(passage) = entry.passage.as_mut() else {
        return Err(invalid("only a Bible passage has a verse layout".into()));
    };
    if let Some(layout) = layout.map(str::trim) {
        passage.verse_layout = match layout {
            "" => None,
            name if opal_api::VerseLayout::named(name).is_some() => Some(name.to_owned()),
            other => {
                return Err(invalid(format!(
                    "`{other}` is not a verse layout (`verse_per_slide`, `verse_per_line`, \
                     `continuous` or `continuous_whole_verses`)"
                )));
            }
        };
    }
    Ok(())
}

fn library_lane_only(id: &str) -> ApiError {
    ApiError::Internal {
        problem: format!("`{id}` is handled by the library lane"),
    }
}

#[derive(Debug, Clone, Copy)]
enum Direction {
    Forward,
    Back,
}

/// Where Next or Previous takes Live or Preview.
enum Stepped {
    /// The slide stays, with this many clicks of its builds played.
    Click(usize),
    /// Another slide.
    Slide(usize),
    Stay,
}

/// Where a step in `direction` goes from slide `index` of `count`, with
/// `played` of its builds' clicks played out of `most`. A slide's builds
/// play first, a click at a time, and going back undoes them one by one;
/// past either end it stays, or goes round when it `wrap`s.
fn stepped(
    direction: Direction,
    (index, count): (usize, usize),
    (played, most): (usize, usize),
    wrap: bool,
) -> Stepped {
    let next = match direction {
        Direction::Forward if played < most => return Stepped::Click(played + 1),
        Direction::Back if played > 0 => return Stepped::Click(played - 1),
        Direction::Forward if index + 1 < count => index + 1,
        Direction::Forward if wrap => 0,
        Direction::Back if index > 0 => index - 1,
        Direction::Back if wrap => count.saturating_sub(1),
        Direction::Forward | Direction::Back => return Stepped::Stay,
    };
    if next != index && next < count {
        Stepped::Slide(next)
    } else {
        Stepped::Stay
    }
}

/// How many clicks of slide `next`'s builds have played as a step brings
/// it up: going back, it shows as it was left, all of it.
fn built_coming(direction: Direction, item: Option<&ItemSlides>, next: usize) -> usize {
    match direction {
        Direction::Back => item.map_or(0, |item| item.builds(next)),
        Direction::Forward => 0,
    }
}

/// A preset needs a name, and Opal's names are taken.
fn check_preset_name(command: &str, name: &str) -> Result<(), ApiError> {
    let problem = if name.is_empty() {
        "a preset needs a name"
    } else if opal_api::LayoutPreset::named(name).is_some() {
        "that name is one of Opal's presets"
    } else {
        return Ok(());
    };
    Err(ApiError::InvalidArguments {
        command: command.to_owned(),
        problem: problem.to_owned(),
    })
}

/// Opal's presets, and names that aren't presets, can't be renamed or
/// deleted.
fn not_own_preset(command: &str, preset: &str) -> ApiError {
    ApiError::InvalidArguments {
        command: command.to_owned(),
        problem: format!("`{preset}` isn't one of your own presets"),
    }
}

/// Whether two library folders, as written, are the same: Windows may
/// write one with the `\\?\` prefix.
fn same_path(a: &str, b: &str) -> bool {
    a == b || opal_model::real_path::plain(a) == opal_model::real_path::plain(b)
}

/// Writes the libraries and services in `settings` the ordinary way.
/// Earlier builds saved Windows folders with the `\\?\` prefix, so one
/// library could be listed twice (once each way); the second goes.
fn plain_paths(settings: &mut Settings) {
    use opal_model::real_path::plain;
    let plain_list = |paths: &mut Vec<String>| {
        let mut seen = std::collections::HashSet::new();
        paths.retain_mut(|path| {
            *path = plain(path);
            seen.insert(path.clone())
        });
    };
    plain_list(&mut settings.libraries);
    plain_list(&mut settings.recent_services);
    for path in [&mut settings.last_library, &mut settings.last_service]
        .into_iter()
        .flatten()
    {
        *path = plain(path);
    }
}

#[cfg(test)]
mod tests {
    use opal_api::{
        ApiError, Blank, BlankMode, Command, Event, GoToSlide, LoadSlides, NextSlide,
        PreviousSlide, Redo, Unblank, Undo,
    };

    use super::State;

    fn run(state: &mut State, command: impl Into<Command>) -> Vec<Event> {
        state.dispatch(command.into()).unwrap().events
    }

    fn loaded(texts: &[&str]) -> State {
        let mut state = State::new(100);
        run(&mut state, load(texts));
        state
    }

    fn load(texts: &[&str]) -> LoadSlides {
        LoadSlides {
            slides: texts.iter().map(ToString::to_string).collect(),
        }
    }

    fn slide(index: usize, text: &str) -> Event {
        Event::LiveSlideChanged {
            index: Some(index),
            text: Some(text.into()),
            build: 0,
        }
    }

    #[test]
    fn starts_empty() {
        let state = State::new(100);
        let live = state.live_state();
        assert_eq!(live.revision, 0);
        assert_eq!(live.slides, Vec::<String>::new());
        assert_eq!(live.index, None);
        assert_eq!(live.blank, None);
    }

    #[test]
    fn loading_shows_the_first_slide() {
        let mut state = State::new(100);
        let events = run(&mut state, load(&["one", "two"]));
        assert_eq!(
            events,
            [
                Event::SlidesReplaced { count: 2 },
                slide(0, "one"),
                Event::HistoryChanged {
                    undo: Some("live.load_slides".into()),
                    redo: None
                },
            ]
        );
        assert_eq!(state.live_state().index, Some(0));
        assert_eq!(state.live_state().revision, 1);
    }

    #[test]
    fn loading_nothing_clears_the_slides() {
        let mut state = loaded(&["one"]);
        let events = run(&mut state, load(&[]));
        assert_eq!(events[0], Event::SlidesReplaced { count: 0 });
        assert_eq!(
            events[1],
            Event::LiveSlideChanged {
                index: None,
                text: None,
                build: 0,
            }
        );
        assert_eq!(state.live_state().index, None);
    }

    #[test]
    fn steps_forward_and_back_within_bounds() {
        let mut state = loaded(&["one", "two", "three"]);
        assert_eq!(run(&mut state, NextSlide {}), [slide(1, "two")]);
        assert_eq!(run(&mut state, NextSlide {}), [slide(2, "three")]);
        // On the last slide, next does nothing.
        assert_eq!(run(&mut state, NextSlide {}), []);
        assert_eq!(state.live_state().index, Some(2));

        assert_eq!(run(&mut state, PreviousSlide {}), [slide(1, "two")]);
        assert_eq!(run(&mut state, PreviousSlide {}), [slide(0, "one")]);
        // On the first slide, previous does nothing.
        assert_eq!(run(&mut state, PreviousSlide {}), []);
        assert_eq!(state.live_state().index, Some(0));
    }

    #[test]
    fn stepping_without_slides_does_nothing() {
        let mut state = State::new(100);
        assert_eq!(run(&mut state, NextSlide {}), []);
        assert_eq!(run(&mut state, PreviousSlide {}), []);
        assert_eq!(state.live_state().revision, 0);
    }

    #[test]
    fn revision_moves_only_when_something_changes() {
        let mut state = loaded(&["one", "two"]);
        assert_eq!(state.dispatch(NextSlide {}.into()).unwrap().revision, 2);
        let unchanged = state.dispatch(NextSlide {}.into()).unwrap();
        assert_eq!(unchanged.revision, 2);
        assert!(!unchanged.changed());
        assert_eq!(state.dispatch(PreviousSlide {}.into()).unwrap().revision, 3);
    }

    #[test]
    fn goes_to_a_slide() {
        let mut state = loaded(&["one", "two", "three"]);
        assert_eq!(run(&mut state, GoToSlide { index: 2 }), [slide(2, "three")]);
        // Going to the live slide changes nothing.
        assert_eq!(run(&mut state, GoToSlide { index: 2 }), []);
    }

    #[test]
    fn rejects_slides_that_do_not_exist_without_changing_anything() {
        let mut state = loaded(&["one", "two"]);
        run(&mut state, NextSlide {});
        let before = state.live_state();
        assert_eq!(
            state.dispatch(GoToSlide { index: 2 }.into()),
            Err(ApiError::SlideOutOfRange { index: 2, count: 2 })
        );
        assert_eq!(state.live_state(), before);

        let mut empty = State::new(100);
        assert_eq!(
            empty.dispatch(GoToSlide { index: 0 }.into()),
            Err(ApiError::NoSlides)
        );
    }

    #[test]
    fn blanking_is_idempotent_and_survives_navigation() {
        let mut state = loaded(&["one", "two"]);
        let black = Blank {
            mode: BlankMode::Black,
        };
        assert_eq!(
            run(&mut state, black.clone()),
            [Event::BlankChanged {
                blank: Some(BlankMode::Black)
            }]
        );
        assert_eq!(run(&mut state, black), []);

        run(&mut state, NextSlide {});
        assert_eq!(state.live_state().blank, Some(BlankMode::Black));
        assert_eq!(state.live_state().index, Some(1));

        assert_eq!(
            run(&mut state, Unblank {}),
            [Event::BlankChanged { blank: None }]
        );
        assert_eq!(run(&mut state, Unblank {}), []);
    }

    #[test]
    fn clearing_live_leaves_nothing_live_and_can_be_undone() {
        let mut state = loaded(&["one", "two"]);
        run(&mut state, NextSlide {});
        run(&mut state, Blank::default());

        let events = run(&mut state, opal_api::ClearLive {});
        assert!(events.contains(&Event::SlidesReplaced { count: 0 }));
        assert!(events.contains(&Event::BlankChanged { blank: None }));
        let live = state.live_state();
        assert_eq!((live.index, live.blank), (None, None));
        assert_eq!(live.slides.len(), 0);
        // Nothing is live now: there is nothing more to clear.
        assert_eq!(
            state.dispatch(opal_api::ClearLive {}.into()),
            Err(ApiError::NoSlides)
        );

        run(&mut state, Undo {});
        let live = state.live_state();
        assert_eq!((live.slides.len(), live.index), (2, Some(1)));
    }

    #[test]
    fn clearing_live_leaves_outputs_showing_the_desktop_aside() {
        let mut state = loaded(&["one"]);
        run(
            &mut state,
            Blank {
                mode: BlankMode::Desktop,
            },
        );
        run(&mut state, opal_api::ClearLive {});
        assert_eq!(state.live_state().blank, Some(BlankMode::Desktop));
    }

    #[test]
    fn blanking_works_without_slides() {
        let mut state = State::new(100);
        run(&mut state, Blank::default());
        assert_eq!(state.live_state().blank, Some(BlankMode::Black));
    }

    /// The blank keys (and their commands) switch their mode on and off,
    /// as the Live panel's buttons do; switching to another mode moves
    /// straight to it.
    #[test]
    fn each_blank_key_switches_its_mode_on_and_off() {
        let mut state = loaded(&["one", "two"]);
        run(
            &mut state,
            opal_api::SetLogo {
                path: Some("/logo.png".into()),
                name: None,
            },
        );
        let modes: [(Command, BlankMode); 4] = [
            (opal_api::BlankToBlack {}.into(), BlankMode::Black),
            (opal_api::BlankToBackground {}.into(), BlankMode::Background),
            (opal_api::BlankToLogo {}.into(), BlankMode::Logo),
            (opal_api::BlankToDesktop {}.into(), BlankMode::Desktop),
        ];
        for (command, mode) in &modes {
            run(&mut state, command.clone());
            assert_eq!(state.live_state().blank, Some(*mode), "{mode:?} on");
            run(&mut state, command.clone());
            assert_eq!(state.live_state().blank, None, "{mode:?} off");
        }
        // From one mode to another, then the same key clears it.
        run(&mut state, modes[0].0.clone());
        run(&mut state, modes[1].0.clone());
        assert_eq!(state.live_state().blank, Some(BlankMode::Background));
        run(&mut state, modes[1].0.clone());
        assert_eq!(state.live_state().blank, None);
        // `live.blank` itself never clears: asking twice keeps the blank.
        run(&mut state, Blank::default());
        run(&mut state, Blank::default());
        assert_eq!(state.live_state().blank, Some(BlankMode::Black));
    }

    /// Without a logo of the church's own, the outputs show Opal's, so
    /// blanking to the logo works all the same, and stays when a logo is
    /// taken away.
    #[test]
    fn blanking_to_the_logo_works_without_one() {
        let mut state = loaded(&["one"]);
        run(
            &mut state,
            Blank {
                mode: BlankMode::Logo,
            },
        );
        assert_eq!(state.live_state().blank, Some(BlankMode::Logo));
        run(&mut state, Unblank {});
        run(&mut state, opal_api::BlankToLogo {});
        assert_eq!(state.live_state().blank, Some(BlankMode::Logo));
        // The same key clears it.
        run(&mut state, opal_api::BlankToLogo {});
        assert_eq!(state.live_state().blank, None);

        // Taking the logo away while it shows keeps the blank.
        run(
            &mut state,
            opal_api::SetLogo {
                path: Some("/logo.png".into()),
                name: None,
            },
        );
        run(&mut state, opal_api::BlankToLogo {});
        assert_eq!(state.live_state().blank, Some(BlankMode::Logo));
        assert_eq!(
            run(
                &mut state,
                opal_api::SetLogo {
                    path: None,
                    name: None,
                }
            ),
            [Event::LogoChanged { logo: None }]
        );
        assert_eq!(state.live_state().blank, Some(BlankMode::Logo));
    }

    #[test]
    fn navigation_and_blanking_are_not_undoable() {
        let mut state = State::new(100);
        assert_eq!(state.dispatch(Undo {}.into()), Err(ApiError::NothingToUndo));

        run(&mut state, load(&["one", "two", "three"]));
        run(&mut state, NextSlide {});
        run(&mut state, Blank::default());
        assert_eq!(state.history().undo_len(), 1);

        // Undo reverses the load, not the page turn or the blank.
        run(&mut state, Undo {});
        let live = state.live_state();
        assert_eq!(live.slides, Vec::<String>::new());
        assert_eq!(live.blank, Some(BlankMode::Black));
    }

    #[test]
    fn undo_and_redo_restore_the_slides_and_live_position() {
        let mut state = loaded(&["a1", "a2", "a3"]);
        run(&mut state, GoToSlide { index: 2 });
        run(&mut state, load(&["b1", "b2"]));
        run(&mut state, NextSlide {});

        let events = run(&mut state, Undo {});
        assert_eq!(
            events,
            [
                Event::SlidesReplaced { count: 3 },
                // Back where the operator was when the new slides came in.
                slide(2, "a3"),
                Event::HistoryChanged {
                    undo: Some("live.load_slides".into()),
                    redo: Some("live.load_slides".into()),
                },
            ]
        );

        let events = run(&mut state, Redo {});
        assert_eq!(events[0], Event::SlidesReplaced { count: 2 });
        assert_eq!(events[1], slide(0, "b1"));
        assert_eq!(state.live_state().slides, ["b1", "b2"]);

        assert_eq!(state.dispatch(Redo {}.into()), Err(ApiError::NothingToRedo));
    }

    #[test]
    fn undoing_everything_then_redoing_everything_round_trips() {
        let mut state = State::new(100);
        for n in 1..=5 {
            let texts: Vec<String> = (0..n).map(|i| format!("{n}.{i}")).collect();
            run(&mut state, LoadSlides { slides: texts });
        }
        let end = state.live_state().slides;
        for _ in 0..5 {
            run(&mut state, Undo {});
        }
        assert_eq!(state.live_state().slides, Vec::<String>::new());
        assert_eq!(state.dispatch(Undo {}.into()), Err(ApiError::NothingToUndo));
        for _ in 0..5 {
            run(&mut state, Redo {});
        }
        assert_eq!(state.live_state().slides, end);
    }

    #[test]
    fn a_new_change_clears_redo() {
        let mut state = loaded(&["one"]);
        run(&mut state, Undo {});
        run(&mut state, load(&["two"]));
        assert_eq!(state.dispatch(Redo {}.into()), Err(ApiError::NothingToRedo));
    }

    #[test]
    fn history_is_capped() {
        let mut state = State::new(3);
        for n in 0..10 {
            run(&mut state, load(&[&n.to_string()]));
        }
        assert_eq!(state.history().undo_len(), 3);
        for _ in 0..3 {
            run(&mut state, Undo {});
        }
        assert_eq!(state.live_state().slides, ["6"]);
        assert_eq!(state.dispatch(Undo {}.into()), Err(ApiError::NothingToUndo));
    }

    #[test]
    fn a_zero_limit_disables_undo() {
        let mut state = State::new(0);
        run(&mut state, load(&["one"]));
        assert_eq!(state.dispatch(Undo {}.into()), Err(ApiError::NothingToUndo));
    }

    #[test]
    fn errors_do_not_move_the_revision() {
        let mut state = loaded(&["one"]);
        let _ = state.dispatch(GoToSlide { index: 5 }.into());
        let _ = state.dispatch(Redo {}.into());
        assert_eq!(state.live_state().revision, 1);
    }

    mod items {
        use std::collections::BTreeMap;
        use std::sync::Arc;

        use opal_api::{ApiError, Command, LoadItem, LoadSlides, Redo, Undo};
        use opal_model::Item;

        use super::super::State;
        use crate::items::ItemFile;

        fn amazing_grace() -> Arc<ItemFile> {
            let path = format!(
                "{}/../../schemas/examples/amazing-grace.opal",
                env!("CARGO_MANIFEST_DIR")
            );
            Arc::new(ItemFile {
                item: Item::from_slice(&std::fs::read(&path).unwrap())
                    .unwrap()
                    .item,
                path,
                library: BTreeMap::new(),
                theme: None,
                root: None,
                output_themes: BTreeMap::new(),
                show: None,
                pictures: None,
                members: Vec::new(),
                transition: None,
                item_transition: None,
                inputs: crate::items::ThemeInputs::default(),
                carried: Vec::new(),
                looping: None,
            })
        }

        fn load_item(variation: Option<&str>) -> Command {
            LoadItem {
                path: "amazing-grace.opal".into(),
                variation: variation.map(Into::into),
                languages: None,
            }
            .into()
        }

        #[test]
        fn loading_an_item_shows_its_slides_and_tells_the_outputs() {
            let mut state = State::new(100);
            let watch = state.watch_live_item();
            state
                .dispatch_with(load_item(Some("youth")), Some(amazing_grace()))
                .unwrap();
            let live = state.live_state();
            assert_eq!(live.slides.len(), 5, "v1, v2 and v1 again");
            assert_eq!(live.index, Some(0));
            let info = live.item.unwrap();
            assert_eq!(info.title, "Amazing Grace");
            assert_eq!(info.variation.as_deref(), Some("youth"));
            assert_eq!(info.languages, ["en", "es"]);
            let shown = watch.borrow().clone().unwrap();
            assert!(shown.slide(0, &live.slides[0]).unwrap().secondary.is_some());

            // Text slides replace it, and undo brings it back.
            state
                .dispatch(
                    LoadSlides {
                        slides: vec!["Amen".into()],
                    }
                    .into(),
                )
                .unwrap();
            assert!(watch.borrow().is_none());
            assert!(state.live_state().item.is_none());
            state.dispatch(Undo {}.into()).unwrap();
            assert_eq!(watch.borrow().as_ref(), Some(&shown));
            state.dispatch(Redo {}.into()).unwrap();
            assert!(watch.borrow().is_none());
        }

        #[test]
        fn a_bad_variation_changes_nothing() {
            let mut state = State::new(100);
            assert_eq!(
                state.dispatch_with(load_item(Some("acoustic")), Some(amazing_grace())),
                Err(ApiError::VariationNotFound {
                    variation: "acoustic".into()
                })
            );
            assert_eq!(state.live_state().revision, 0);
            assert!(matches!(
                state.dispatch(load_item(None)),
                Err(ApiError::Internal { .. })
            ));
        }
    }

    /// Loops in Live and Preview: their slides one after another, each for
    /// its own time, going round, and what the operator does with them.
    mod loops {
        use std::collections::BTreeMap;
        use std::sync::Arc;

        use opal_api::{BlankMode, Command, LoadItem, PreviewItem};
        use opal_model::Item;
        use opal_model::loops::RepeatThen;

        use super::super::State;
        use crate::items::ItemFile;
        use crate::loops::{LoopControl, LoopFile, LoopSlot, LoopSource, SlotTime};

        fn file(item: Item) -> ItemFile {
            ItemFile {
                path: "loop".into(),
                item,
                library: BTreeMap::new(),
                theme: None,
                root: None,
                output_themes: BTreeMap::new(),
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

        /// Custom slides called `title`, one slide for each line of `slides`.
        fn slides(title: &str, slides: &[serde_json::Value]) -> ItemFile {
            let json = serde_json::json!({
                "format": "opal-item",
                "version": 1,
                "id": opal_model::ItemId::generate().to_string(),
                "kind": "slides",
                "title": title,
                "created": "2026-12-05T09:00:00+11:00",
                "modified": "2026-12-05T09:00:00+11:00",
                "core": {},
                "metadata": {},
                "content": {"sections": [{"id": "s1", "type": "other", "slides": slides}]},
            });
            file(Item::from_slice(json.to_string().as_bytes()).unwrap().item)
        }

        /// A loop of `members`, each showing for its slot's time.
        fn looped(
            members: Vec<(ItemFile, SlotTime)>,
            rounds: Option<u32>,
            then: RepeatThen,
        ) -> Arc<ItemFile> {
            let mut shell = slides("Notices", &[]);
            let (members, slots): (Vec<_>, Vec<_>) = members
                .into_iter()
                .enumerate()
                .map(|(at, (member, time))| {
                    let slot = LoopSlot {
                        id: format!("i{}", at + 1),
                        time,
                        ends_loop: false,
                    };
                    (member, slot)
                })
                .unzip();
            shell.members = members;
            shell.looping = Some(Box::new(LoopFile {
                slots,
                rounds,
                then,
                source: LoopSource {
                    entry: None,
                    item: Some(shell.item.id),
                    fingerprint: String::new(),
                },
                next: None,
            }));
            Arc::new(shell)
        }

        fn go_live(state: &mut State, file: Arc<ItemFile>) {
            let load: Command = LoadItem {
                path: "loop".into(),
                variation: None,
                languages: None,
            }
            .into();
            state.dispatch_with(load, Some(file)).unwrap();
        }

        /// Lets the live slide's time run out.
        fn time_up(state: &mut State) {
            let due = state.next_due().expect("the loop moves on by itself");
            state.on_due(due);
        }

        fn notices() -> Arc<ItemFile> {
            looped(
                vec![
                    (
                        slides("Welcome", &[serde_json::json!(["Welcome"])]),
                        SlotTime::Seconds(5.0),
                    ),
                    (
                        slides(
                            "Notices",
                            &[
                                serde_json::json!(["Morning tea"]),
                                serde_json::json!(["Working bee"]),
                            ],
                        ),
                        SlotTime::Seconds(3.0),
                    ),
                ],
                Some(2),
                RepeatThen::Black,
            )
        }

        #[test]
        fn a_loop_shows_its_items_for_their_times_and_goes_round() {
            let mut state = State::new(100);
            go_live(&mut state, notices());
            let live = state.live_state();
            assert_eq!(live.slides, ["Welcome", "Morning tea", "Working bee"]);
            assert_eq!(live.index, Some(0));
            // The loop moves on by itself, not as an entry's advance does.
            assert_eq!(live.advance, None);
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert_eq!((status.item, status.items, status.round), (0, 2, 1));
            assert_eq!(status.rounds, Some(2));
            assert!(!status.paused && status.repeat && !status.finished);
            let remaining = status.remaining.unwrap();
            assert!(remaining > 4.9 && remaining <= 5.0, "{remaining}");
            let round = status.round_remaining.unwrap();
            assert!(round > 10.9 && round <= 11.0, "{round}");

            let mut shown = Vec::new();
            for _ in 0..5 {
                time_up(&mut state);
                let status = state.loop_status(false, std::time::Instant::now()).unwrap();
                shown.push((state.live_state().index.unwrap(), status.round));
            }
            assert_eq!(shown, [(1, 1), (2, 1), (0, 2), (1, 2), (2, 2)]);
            // Its rounds done, it goes to black, as it says.
            time_up(&mut state);
            assert_eq!(state.live_state().blank, Some(BlankMode::Black));
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert!(status.finished);
            assert_eq!(state.next_due(), None);
        }

        #[test]
        fn each_then_happens_after_the_last_round() {
            for (then, blank) in [
                (RepeatThen::Last, None),
                (RepeatThen::Theme, Some(BlankMode::Background)),
                (RepeatThen::Black, Some(BlankMode::Black)),
            ] {
                let mut state = State::new(100);
                let one = looped(
                    vec![(
                        slides("Welcome", &[serde_json::json!(["Welcome"])]),
                        SlotTime::Seconds(2.0),
                    )],
                    Some(1),
                    then.clone(),
                );
                go_live(&mut state, one);
                time_up(&mut state);
                assert_eq!(state.live_state().blank, blank, "{then:?}");
                assert_eq!(state.live_state().index, Some(0), "it stays on the last");
            }
        }

        #[test]
        fn pausing_holds_the_slide_and_repeat_overrides_the_rounds() {
            let mut state = State::new(100);
            go_live(&mut state, notices());
            let mut events = Vec::new();
            state
                .control_loop("live.control_loop", false, LoopControl::Pause, &mut events)
                .unwrap();
            assert_eq!(state.next_due(), None);
            assert!(matches!(
                events.last(),
                Some(opal_api::Event::LoopChanged { preview: false, state: Some(s) }) if s.paused
            ));
            state
                .control_loop("live.control_loop", false, LoopControl::Play, &mut events)
                .unwrap();
            assert!(state.next_due().is_some());

            // Repeat on: round and round past its two rounds.
            state
                .control_loop(
                    "live.control_loop",
                    false,
                    LoopControl::Repeat(true),
                    &mut events,
                )
                .unwrap();
            for _ in 0..9 {
                time_up(&mut state);
            }
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert_eq!((status.round, status.slide), (4, 0));
            assert_eq!(state.live_state().blank, None);
            // Repeat off: on to the last item, and it stays there.
            state
                .control_loop(
                    "live.control_loop",
                    false,
                    LoopControl::Repeat(false),
                    &mut events,
                )
                .unwrap();
            time_up(&mut state);
            time_up(&mut state);
            assert_eq!(state.live_state().index, Some(2));
            // The last item shows for its time, then stays.
            time_up(&mut state);
            assert_eq!(state.live_state().index, Some(2));
            assert_eq!(state.next_due(), None);
            assert_eq!(state.live_state().blank, None);
            // Restart: the first slide of the first round.
            state
                .control_loop(
                    "live.control_loop",
                    false,
                    LoopControl::Restart,
                    &mut events,
                )
                .unwrap();
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert_eq!((status.round, status.slide, status.finished), (1, 0, false));
            assert_eq!(state.live_state().index, Some(0));
            // Stop: it stays where it is.
            state
                .control_loop("live.control_loop", false, LoopControl::Stop, &mut events)
                .unwrap();
            assert_eq!(state.next_due(), None);
            assert_eq!(state.live_state().index, Some(0));
            // Nothing to control in Preview.
            assert!(
                state
                    .control_loop("preview.control_loop", true, LoopControl::Play, &mut events)
                    .is_err()
            );
        }

        #[test]
        fn a_loop_in_preview_waits_to_be_played() {
            let mut state = State::new(100);
            let preview: Command = PreviewItem {
                path: "loop".into(),
                variation: None,
                languages: None,
            }
            .into();
            state.dispatch_with(preview, Some(notices())).unwrap();
            let status = state.loop_status(true, std::time::Instant::now()).unwrap();
            assert!(status.paused);
            assert_eq!(state.next_due(), None);
            let mut events = Vec::new();
            state
                .control_loop("preview.control_loop", true, LoopControl::Play, &mut events)
                .unwrap();
            time_up(&mut state);
            assert_eq!(state.preview_state().index, Some(1));
            assert_eq!(state.live_state().index, None, "Live is untouched");
        }

        #[test]
        fn a_video_moves_on_when_it_ends() {
            let mut state = State::new(100);
            let video = looped(
                vec![
                    (
                        slides("Welcome", &[serde_json::json!(["Welcome"])]),
                        SlotTime::Seconds(2.0),
                    ),
                    (
                        slides("Video", &[serde_json::json!(["Video"])]),
                        SlotTime::UntilEnd(None),
                    ),
                ],
                None,
                RepeatThen::Last,
            );
            go_live(&mut state, video);
            let mut events = Vec::new();
            // Not a video: its end means nothing.
            state.loop_media_ended(false, &mut events);
            assert_eq!(state.live_state().index, Some(0));
            time_up(&mut state);
            assert_eq!(state.live_state().index, Some(1));
            // A video of unknown length waits for its end.
            assert_eq!(state.next_due(), None);
            state.loop_media_ended(false, &mut events);
            assert_eq!(state.live_state().index, Some(0));
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert_eq!(status.round, 2);
        }

        /// A library item of `kind` called `title`, with `content`.
        fn item_of(kind: &str, title: &str, content: &serde_json::Value) -> ItemFile {
            let json = serde_json::json!({
                "format": "opal-item",
                "version": 1,
                "id": opal_model::ItemId::generate().to_string(),
                "kind": kind,
                "title": title,
                "created": "2026-12-05T09:00:00+11:00",
                "modified": "2026-12-05T09:00:00+11:00",
                "core": {},
                "metadata": {},
                "content": content,
            });
            file(Item::from_slice(json.to_string().as_bytes()).unwrap().item)
        }

        /// The live loop's item that slide `index` belongs to.
        fn member(state: &State, index: usize) -> Arc<crate::items::ItemSlides> {
            state
                .deck
                .item
                .as_ref()
                .and_then(|item| item.member_at(index))
                .cloned()
                .expect("a loop is live")
        }

        #[test]
        fn a_countdown_in_a_loop_starts_again_each_time_it_shows() {
            let mut state = State::new(100);
            let looped = looped(
                vec![
                    (
                        slides("Welcome", &[serde_json::json!(["Welcome"])]),
                        SlotTime::Seconds(2.0),
                    ),
                    (
                        item_of(
                            "countdown",
                            "Starting soon",
                            &serde_json::json!({"seconds": 3}),
                        ),
                        SlotTime::Seconds(3.0),
                    ),
                ],
                None,
                RepeatThen::Last,
            );
            go_live(&mut state, looped);
            assert!(member(&state, 1).countdown.is_some());
            time_up(&mut state);
            assert_eq!(state.live_state().index, Some(1));
            let first = member(&state, 1);
            // The outputs see the new start.
            let shown = state.live_item.borrow().clone().unwrap();
            assert!(Arc::ptr_eq(shown.member_at(1).unwrap(), &first));
            time_up(&mut state);
            time_up(&mut state);
            assert_eq!(state.live_state().index, Some(1));
            let again = member(&state, 1);
            assert!(!Arc::ptr_eq(&first, &again));
            assert!(again.started >= first.started);
            // Other items are left as they are.
            assert!(Arc::ptr_eq(&member(&state, 0), &member(&state, 0)));
        }

        #[test]
        fn a_loop_of_one_video_plays_it_again_each_round() {
            let mut state = State::new(100);
            let video = item_of(
                "media",
                "Sunrise",
                &serde_json::json!({
                    "type": "video",
                    "asset": "blake3:3fa9c1d2e3f405162738495a6b7c8d9e0f1a2b3c4d5e6f708192a3b4c5d6e7f8",
                    "fileName": "sunrise.mp4",
                    "duration": 4.0,
                }),
            );
            go_live(
                &mut state,
                looped(
                    vec![(video, SlotTime::UntilEnd(Some(4.0)))],
                    None,
                    RepeatThen::Last,
                ),
            );
            assert!(member(&state, 0).info.plays);
            let first = member(&state, 0);
            let mut events = Vec::new();
            state.loop_media_ended(false, &mut events);
            assert_eq!(state.live_state().index, Some(0));
            assert_eq!(
                state
                    .loop_status(false, std::time::Instant::now())
                    .unwrap()
                    .round,
                2
            );
            // A new showing of the video, which the outputs play from the
            // start.
            let second = member(&state, 0);
            assert!(!Arc::ptr_eq(&first, &second));
            // An end the outputs report for another slide is ignored.
            let receipt = state.media_ended(false, 3);
            assert_eq!(receipt.events, Vec::<opal_api::Event>::new());
            let receipt = state.media_ended(false, 0);
            assert_ne!(receipt.events, Vec::<opal_api::Event>::new());
            assert_eq!(
                state
                    .loop_status(false, std::time::Instant::now())
                    .unwrap()
                    .round,
                3
            );
        }

        #[test]
        fn a_changed_loop_shows_from_its_next_round() {
            let mut state = State::new(100);
            let first = notices();
            go_live(&mut state, first.clone());
            let mut changed = (*first).clone();
            changed
                .members
                .push(slides("Prayer", &[serde_json::json!(["Prayer"])]));
            if let Some(looping) = &mut changed.looping {
                looping.slots.push(LoopSlot {
                    id: "i3".into(),
                    time: SlotTime::Seconds(4.0),
                    ends_loop: false,
                });
            }
            state.loop_changed(false, &changed);
            time_up(&mut state);
            assert_eq!(state.live_state().slides.len(), 3, "not yet");
            time_up(&mut state);
            time_up(&mut state);
            let live = state.live_state();
            assert_eq!(
                live.slides,
                ["Welcome", "Morning tea", "Working bee", "Prayer"]
            );
            assert_eq!(live.index, Some(0));
            let status = state.loop_status(false, std::time::Instant::now()).unwrap();
            assert_eq!((status.items, status.round), (3, 2));

            // Another loop changing changes nothing here.
            let mut other = (*notices()).clone();
            other.members.truncate(1);
            state.loop_changed(false, &other);
            for _ in 0..4 {
                time_up(&mut state);
            }
            assert_eq!(state.live_state().slides.len(), 4);
        }

        #[test]
        fn date_fields_show_the_service_date_and_follow_it() {
            let mut state = State::new(100);
            state
                .dispatch(
                    opal_api::NewService {
                        title: None,
                        date: Some("2026-12-06".into()),
                    }
                    .into(),
                )
                .unwrap();
            let values = state.field_values();
            assert_eq!(values.text("date", Some("short")), "6/12/2026");
            assert_eq!(
                values.text("date", Some("weekday_day_month_year")),
                "Sunday 6 December 2026"
            );
            let dated = slides(
                "Welcome",
                &[
                    serde_json::json!([[{"text": "Welcome, "}, {"field": "date", "format": "weekday"}]]),
                ],
            );
            go_live(&mut state, Arc::new(dated));
            assert_eq!(state.live_state().slides, ["Welcome, Sunday"]);
            let titled = state.service_state().service.unwrap().title;

            // A new date shows at once, live, and renames a service that
            // follows its date.
            let mut events = Vec::new();
            state
                .set_service_details(
                    "service.set_details",
                    None,
                    Some("2026-12-13".into()),
                    None,
                    &mut events,
                )
                .unwrap();
            assert_eq!(state.live_state().slides, ["Welcome, Sunday"]);
            assert_eq!(
                state.field_values().text("date", Some("short")),
                "13/12/2026"
            );
            let renamed = state.service_state().service.unwrap().title;
            assert_ne!(renamed, titled);
            assert!(renamed.contains("13 December"), "{renamed}");
            state
                .set_service_details(
                    "service.set_details",
                    None,
                    Some("2026-12-17".into()),
                    None,
                    &mut events,
                )
                .unwrap();
            assert_eq!(state.live_state().slides, ["Welcome, Thursday"]);

            // A title of its own stays when the date changes.
            state
                .set_service_details(
                    "service.set_details",
                    Some("Carols".into()),
                    None,
                    None,
                    &mut events,
                )
                .unwrap();
            state
                .set_service_details(
                    "service.set_details",
                    None,
                    Some("2026-12-24".into()),
                    None,
                    &mut events,
                )
                .unwrap();
            assert_eq!(state.service_state().service.unwrap().title, "Carols");
            assert!(
                state
                    .set_service_details(
                        "service.set_details",
                        None,
                        Some("Christmas".into()),
                        None,
                        &mut events
                    )
                    .is_err()
            );
        }

        #[test]
        fn without_a_service_date_fields_show_the_next_service_day() {
            let state = State::new(100);
            let values = state.field_values();
            // Settings › Service's usual day is Sunday.
            assert_eq!(values.text("date", Some("weekday")), "Sunday");
        }
    }

    #[test]
    fn jump_keys_find_the_next_matching_section() {
        let section = |key: &str, start: usize, count: usize| opal_api::LiveSection {
            id: key.to_lowercase(),
            kind: String::new(),
            label: None,
            key: key.into(),
            start,
            count,
            tags: Vec::new(),
        };
        // V1 C V2 C R C
        let item = opal_api::LiveItem {
            path: String::new(),
            without_theme: false,
            loop_slides: Vec::new(),
            title: String::new(),
            variation: None,
            languages: Vec::new(),
            theme: None,
            plays: false,
            page_media: false,
            feed_kind: None,
            feed: None,
            tracks: Vec::new(),
            shown_in: None,
            pictured: None,
            animated: Vec::new(),
            builds: Vec::new(),
            undrawn: Vec::new(),
            stand_ins: Vec::new(),
            fonts_missing: Vec::new(),
            sections: vec![
                section("V1", 0, 2),
                section("C", 2, 2),
                section("V2", 4, 2),
                section("C", 6, 2),
                section("R", 8, 1),
                section("C", 9, 2),
            ],
        };
        assert_eq!(item.find_section(Some(0), "v2"), Some(4));
        assert_eq!(item.find_section(Some(0), "2"), Some(4));
        // The next chorus after the live slide, going round.
        assert_eq!(item.find_section(Some(1), "C"), Some(2));
        assert_eq!(item.find_section(Some(3), "c"), Some(6));
        assert_eq!(item.find_section(Some(10), "C"), Some(2));
        // A letter alone is the next of its type.
        assert_eq!(item.find_section(Some(1), "V"), Some(4));
        assert_eq!(item.find_section(Some(5), "V"), Some(0));
        assert_eq!(item.find_section(None, "R"), Some(8));
        assert_eq!(item.find_section(Some(0), "V3"), None);
        assert_eq!(item.find_section(Some(0), ""), None);
    }
}
