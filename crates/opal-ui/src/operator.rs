//! The operator window: docked panels, the Live and Preview panels, the
//! command palette and keyboard shortcuts, all on the command bus.
//!
//! Nothing here changes application state. Buttons, shortcuts, the palette
//! and dock operations become commands for `opal-core`; what the window
//! shows comes from the core's queries and events.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use opal_api::{
    ApiError, ClosePanel, Command, Descriptor, DockEdge, DockTarget, Event, LayoutState, LiveState,
    MovePanel, OutputList, OutputState, PanelId, QueryResponse, Request, ResetLayout, ResizeSplit,
    RestoreLayout, Scope, SetOutputMonitor, ShowPanel, registry,
};
use opal_core::CoreHandle;
use opal_docking::store::LayoutStore;
use opal_docking::{DropTarget, Edge, Layout, LayoutOp, panels};
use opal_i18n::Localiser;
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio::sync::broadcast::error::RecvError;

use crate::docking::{DockTexts, DockView, screen_arrangement};
use crate::layouts::SavedLayouts;
use crate::palette::{self, Ask, Choices, Entry};
use crate::shortcuts::{self, KeyPress, Keymap};
mod access;
mod alerts;
mod app;
#[cfg(target_os = "macos")]
mod app_menu;
mod arrangement_choice;
mod arrangements;
mod bible;
mod bible_manager;
mod boxes;
mod ccli;
mod chords;
mod compare_libraries;
mod crash;
mod dates;
mod details;
mod dialogs;
mod documents;
mod drag;
mod editor;
mod editor_video;
mod finder;
mod getbible;
mod guide;
mod history;
mod hooks;
mod integrations;
mod presentation_fonts;
mod whats_new;
pub use documents::Document;
pub use hooks::{KeepPointerOff, RemoteControl};
pub use source::FeedPreviewer;
mod import_song;
mod item_details;
mod jump;
mod keys;
mod language_model;
mod libraries;
mod library;
mod loop_bar;
mod loop_editor;
mod media;
mod media_details;
mod media_picker;
mod menu;
mod ndi;
mod passage;
mod plugins;
mod presets;
mod preview;
mod ribbon;
mod screens;
mod sections;
mod service;
mod service_list;
mod service_loops;
mod servicefiles;
mod settings;
mod settings_search;
mod setup;
mod slide_props;
mod songselect;
mod source;
mod spelling;
mod stage;
mod status;
mod theme_editor;
mod themes;
mod thumbs;
mod tidy;
mod tour;
mod translations;
mod unreadable;
mod updates;
mod video_controls;
mod windows;
mod words_box;

pub(crate) use guide::show_user_guide;
pub use windows::{OutputWindow, OutputWindows};

use crate::{
    EditorModel, EditorWindow, LiveModel, MonitorBox, OperatorModel, OperatorWindow, PaletteItem,
    PaletteModel, SlideRow, text, wgpu_bridge,
};

/// The least time a message with an action, such as Undo, stays, however
/// short the setting, so there is time to use it. Others stay as long as
/// Settings › General says; errors stay until dismissed. The time starts
/// again when the pointer leaves the message.
const ACTION_MESSAGE_TIME: Duration = Duration::from_secs(10);
/// How long to keep redrawing after the live picture changes, so the
/// preview shows the whole fade (fades take half a second).
const ANIMATION_TIME: Duration = Duration::from_millis(900);
/// How often to look at the screens and outputs.
const SCREEN_CHECK: Duration = Duration::from_secs(2);
/// How often (in 16 ms ticks, about five seconds) the live picture is shown
/// afresh even though no changed frame was counted, as a safeguard. Every
/// change, transition and video picture is counted, so this is rare: each
/// refresh redraws the whole window.
const SAFEGUARD_TICKS: u32 = 300;

/// The operator window, connected to the core.
pub struct Operator {
    window: OperatorWindow,
    /// The editor's own window. Slint gives each window its own globals,
    /// so the editor's model is reached through [`Self::editor_model`].
    editor_window: EditorWindow,
    /// Whether Opal quits once the editor window has closed (the operator
    /// window was closed while the editor had changes).
    quit_after_editor: std::cell::Cell<bool>,
    /// The audience NDI stream is being sent (`ndi.status`), which the
    /// Live picture's label says.
    ndi_sending: std::cell::Cell<bool>,
    /// The changes made, as steps to undo, since the service entry's
    /// properties flyout opened; its Cancel undoes them.
    properties_steps: std::cell::Cell<u32>,
    /// Whether songs shown were being logged when the CCLI report opened.
    ccli_tracking: std::cell::Cell<bool>,
    /// How many pixels long the print preview's pages were last drawn.
    print_drawn: std::cell::Cell<u32>,
    core: CoreHandle,
    text: Rc<Localiser>,
    dock: DockView,
    saved: Rc<RefCell<SavedLayouts>>,
    keymap: RefCell<Keymap>,
    /// What plugins add.
    plugins: RefCell<plugins::PluginsView>,
    view: RefCell<View>,
    palette: RefCell<PaletteState>,
    redraw: slint::Timer,
    /// Draws the editors' pictures again while their background video
    /// plays.
    video_timer: slint::Timer,
    redraw_until: RefCell<Instant>,
    message_timer: slint::Timer,
    /// The rows of Live's and Preview's slide lists and the service,
    /// kept and updated in place (see `docking::sync`).
    live_slides: Rc<VecModel<crate::SlideRow>>,
    preview_slides: Rc<VecModel<crate::SlideRow>>,
    service_rows: Rc<VecModel<crate::ServiceRow>>,
    /// The service shown last and its entries' ids, to find one just
    /// added; and the timer that lets its highlight go.
    service_known: RefCell<(String, Vec<String>)>,
    added_timer: slint::Timer,
    /// The command the message line's button runs, such as undo.
    message_action: RefCell<Option<Command>>,
    /// The daily check for plugin updates.
    plugin_update_timer: RefCell<Option<slint::Timer>>,
    /// The message showing stays until it is dismissed, like an error.
    message_stays: std::cell::Cell<bool>,
    library: RefCell<library::LibraryView>,
    library_timer: slint::Timer,
    editor: RefCell<editor::EditorView>,
    service: RefCell<service::ServiceView>,
    /// Where Live's loop is, while one shows (`loop_changed`).
    live_loop: RefCell<Option<opal_api::LoopStatus>>,
    bible: RefCell<bible::BibleView>,
    status: RefCell<status::StatusView>,
    hooks: RefCell<hooks::Hooks>,
    bibles_view: RefCell<bible_manager::BiblesView>,
    service_timer: slint::Timer,
    /// Section jump keys typed so far, and the pause that sends them.
    jump: RefCell<String>,
    jump_timer: slint::Timer,
    conflicts: RefCell<dialogs::ConflictView>,
    packs: RefCell<dialogs::PackView>,
    /// The monitors the setup lists, by their place in its list.
    tidy: RefCell<tidy::TidyView>,
    get_bible: RefCell<getbible::GetBibleView>,
    themes: RefCell<themes::ThemesView>,
    /// View › Display output and Lock panels, the general settings and the
    /// questions they ask.
    app: RefCell<app::AppView>,
    /// The open item history.
    history: RefCell<history::HistoryViews>,
    /// The open Compare libraries.
    compare: RefCell<compare_libraries::CompareView>,
    /// The open What's new.
    whats_new: RefCell<whats_new::WhatsNewView>,
    arrangement_choice: RefCell<arrangement_choice::ArrangementChoiceView>,
    presentation_fonts: RefCell<presentation_fonts::PresentationFontsView>,
    /// The settings dialog's draft.
    settings: RefCell<settings::SettingsView>,
    /// The media picker's filters and items.
    media_picker: RefCell<media_picker::PickerView>,
    /// Thumbnails of media and presentations, shared by every list.
    thumbs: RefCell<thumbs::ThumbView>,
    /// The tour being shown, if any.
    tour: RefCell<Option<tour::TourRun>>,
    /// What the first-run setup holds while it is open.
    setup: RefCell<setup::SetupView>,
    /// The Alerts dialog's saved alerts and the alert style's draft.
    alerts: RefCell<alerts::AlertsView>,
    /// The Import song window, while open.
    import_song: RefCell<Option<import_song::ImportSongView>>,
    /// Whether the language model is on and ready.
    language: RefCell<language_model::LanguageView>,
    /// The shortcuts dialog's changes.
    shortcuts_view: RefCell<keys::ShortcutsView>,
    /// The Bible files waiting to be named and imported.
    bible_naming: RefCell<Vec<String>>,
    /// The language tags offered for it, in the dialog's order.
    bible_naming_languages: RefCell<Vec<String>>,
    /// The MCP tokens the remote access dialog shows.
    access_tokens: RefCell<Vec<opal_api::McpToken>>,
    screen_timer: slint::Timer,
    idle_redraw: slint::Timer,
    /// How many changed frames the main output has drawn into the live
    /// picture, and the count last shown.
    live_frames: RefCell<Option<LiveFrames>>,
    live_frames_shown: std::cell::Cell<u64>,
    /// The texture behind the live picture, to show afresh as it changes.
    live_texture: RefCell<Option<wgpu::Texture>>,
    /// Ticks of `idle_redraw`, for redrawing a moving video now and then.
    idle_ticks: std::cell::Cell<u32>,
    /// The media bars under Live and Preview, and the Preview panel's
    /// moving picture.
    media: RefCell<media::MediaView>,
    preview_view: RefCell<stage::PreviewView>,
    media_timer: slint::Timer,
    /// The camera or stream shown while a live feed is set up, and what
    /// keeps its picture moving.
    feed_setup: RefCell<source::FeedSetup>,
    feed_timer: slint::Timer,
    /// The loop bars in Live and Preview, and what keeps them counting.
    loop_bar: RefCell<loop_bar::LoopBarView>,
    loop_timer: slint::Timer,
    /// Builds an item's slides as the main output draws them, for the
    /// Preview picture. Set by the app, which links the outputs.
    deck_builder: RefCell<Option<DeckBuilder>>,
    /// Plays Preview's slide as the outputs play the live one. Set by the
    /// app, which links the outputs.
    preview_player: RefCell<Option<Box<dyn PreviewPlayer>>>,
    preview_playing: RefCell<PreviewPlaying>,
    preview_play_timer: slint::Timer,
    /// The Window menu's list of open windows.
    windows: RefCell<windows::WindowList>,
    /// Spell checking in the text fields.
    spelling: RefCell<spelling::SpellView>,
    /// The words box of the editor window.
    words: RefCell<words_box::WordsView>,
    /// The Import song window's words box.
    import_words: RefCell<words_box::WordsView>,
    /// The SongSelect window, while it is open.
    songselect: RefCell<Option<songselect::SongSelectView>>,
    /// The crash report showing.
    crash: RefCell<crash::CrashView>,
    /// The user guide's window, while it is open.
    guide: RefCell<Option<guide::GuideWindowView>>,
    /// How many items are on their way to Preview, and to Live, whose
    /// slides aren't ready yet.
    opening: [std::cell::Cell<u32>; 2],
    this: Weak<Operator>,
}

/// How many frames that changed the live picture the main output has drawn
/// (its `PreviewFrames` count): the window redraws whenever it moves.
pub type LiveFrames = Rc<dyn Fn() -> u64>;

/// Builds an item's slides as the main output draws them.
pub type DeckBuilder =
    Rc<dyn Fn(&opal_core::items::ItemSlides) -> Vec<std::sync::Arc<opal_render::Slide>>>;

/// Works out how Preview's slide looks while it plays, as the outputs
/// play the live one: the clicks of a presentation's animations, and the
/// transition or Morph a slide comes in by.
pub trait PreviewPlayer {
    /// Takes in Preview's chosen slide of `item` and how many clicks of
    /// its animations have played. Nothing plays unless it `moves`.
    fn changed(
        &mut self,
        item: Option<&opal_core::items::ItemSlides>,
        index: Option<usize>,
        build: usize,
        moves: bool,
    );
    /// Whether anything is still moving at `now`.
    fn moving(&self, now: Instant) -> bool;
    /// Slide `index` of `item` as it looks now, from `whole`, the slide
    /// with everything on it.
    fn slide(
        &self,
        item: &opal_core::items::ItemSlides,
        index: usize,
        whole: std::sync::Arc<opal_render::Slide>,
    ) -> std::sync::Arc<opal_render::Slide>;
    /// The transition the slide is coming in by at `now`, and how far
    /// through it is, from 0 to 1.
    fn coming(&self, now: Instant) -> Option<(opal_render::Transition, f32)>;
}

/// What Preview's picture is playing.
#[derive(Default)]
struct PreviewPlaying {
    /// The item (by when it was loaded), slide and clicks last taken in.
    key: Option<(Instant, Option<usize>, usize)>,
    item: Option<std::sync::Arc<opal_core::items::ItemSlides>>,
    index: Option<usize>,
    /// The chosen slide with everything on it.
    whole: Option<std::sync::Arc<opal_render::Slide>>,
    /// What showed before the slide changed, for its transition.
    from: Option<std::sync::Arc<opal_render::Slide>>,
    /// What was drawn last.
    shown: Option<std::sync::Arc<opal_render::Slide>>,
    size: (u32, u32),
    aspect: f32,
}

/// What the window last heard from the core.
#[derive(Default)]
struct View {
    layout: Layout,
    live: Option<LiveState>,
    outputs: Option<OutputList>,
    /// Monitor numbers behind the screen choices, after "In a window".
    screen_choices: Vec<usize>,
    /// The monitor shown on each screen card, in the cards' order.
    screen_cards: Vec<usize>,
    /// The panel preset in use, by `layout.apply_preset`'s name.
    layout_preset: Option<String>,
    /// The sound outputs offered after the computer's default.
    sound_choices: Vec<String>,
    /// The mode the Blank button uses: the last one chosen or shown.
    blank_mode: opal_api::BlankMode,
    /// How Preview and Live behave (`settings.set_live_behaviour`).
    behaviour: opal_api::LiveBehaviour,
}

impl Operator {
    /// Creates the window. `layout` is the layout the core started with;
    /// `store` is where layouts are saved (none: not saved).
    #[allow(
        clippy::too_many_lines,
        reason = "one line for each of the window's fields"
    )]
    pub fn new(
        core: CoreHandle,
        layout: Layout,
        store: Option<LayoutStore>,
    ) -> Result<Rc<Self>, slint::PlatformError> {
        let window = OperatorWindow::new()?;
        let editor_window = EditorWindow::new()?;
        window
            .global::<crate::TypeScale<'_>>()
            .set_family(crate::interface_font().into());
        editor_window
            .global::<crate::TypeScale<'_>>()
            .set_family(crate::interface_font().into());
        // Windows 11 draws Mica behind the windows' chrome, until the
        // settings say otherwise (`show_general`).
        let backdrop = crate::wgpu_bridge::system_backdrop();
        window
            .global::<crate::FluentTheme<'_>>()
            .set_backdrop(backdrop);
        editor_window
            .global::<crate::FluentTheme<'_>>()
            .set_backdrop(backdrop);
        let text = Rc::new(text::localiser());
        window.set_window_title(text.text("app-name").into());

        let panel_ids = panels::operator_panels();
        let dock = DockView::new(&window, DockTexts::new(text.clone(), &panel_ids), panel_ids);
        let status = dock.clone();
        let failed_text = text.clone();
        let saved = SavedLayouts::new(store, layout.clone(), move |failure| {
            let message = failure.map_or_else(String::new, |reason| {
                failed_text.text_with("docking-save-failed", &[("reason", &reason)])
            });
            status.set_status(&message);
        });

        let operator = Rc::new_cyclic(|this| Self {
            window,
            editor_window,
            quit_after_editor: std::cell::Cell::new(false),
            ndi_sending: std::cell::Cell::new(false),
            properties_steps: std::cell::Cell::new(0),
            print_drawn: std::cell::Cell::new(0),
            ccli_tracking: std::cell::Cell::new(true),
            core,
            text,
            dock,
            saved,
            keymap: RefCell::new(Keymap::new()),
            plugins: RefCell::default(),
            view: RefCell::new(View {
                layout: layout.clone(),
                ..View::default()
            }),
            palette: RefCell::new(PaletteState::default()),
            redraw: slint::Timer::default(),
            video_timer: slint::Timer::default(),
            redraw_until: RefCell::new(Instant::now()),
            message_timer: slint::Timer::default(),
            live_slides: Rc::new(VecModel::default()),
            preview_slides: Rc::new(VecModel::default()),
            service_rows: Rc::new(VecModel::default()),
            service_known: RefCell::new((String::new(), Vec::new())),
            added_timer: slint::Timer::default(),
            message_action: RefCell::new(None),
            plugin_update_timer: RefCell::new(None),
            message_stays: std::cell::Cell::new(false),
            library: RefCell::new(library::LibraryView::default()),
            library_timer: slint::Timer::default(),
            editor: RefCell::new(editor::EditorView::default()),
            service: RefCell::new(service::ServiceView::default()),
            live_loop: RefCell::new(None),
            bible: RefCell::new(bible::BibleView::default()),
            status: RefCell::new(status::StatusView::default()),
            hooks: RefCell::default(),
            bibles_view: RefCell::default(),
            service_timer: slint::Timer::default(),
            jump: RefCell::default(),
            jump_timer: slint::Timer::default(),
            conflicts: RefCell::new(dialogs::ConflictView::default()),
            packs: RefCell::new(dialogs::PackView::default()),
            tidy: RefCell::new(tidy::TidyView::default()),
            get_bible: RefCell::new(getbible::GetBibleView::default()),
            themes: RefCell::default(),
            bible_naming: RefCell::new(Vec::new()),
            bible_naming_languages: RefCell::new(Vec::new()),
            settings: RefCell::new(settings::SettingsView::default()),
            media_picker: RefCell::default(),
            thumbs: RefCell::default(),
            tour: RefCell::default(),
            setup: RefCell::default(),
            app: RefCell::default(),
            history: RefCell::default(),
            compare: RefCell::default(),
            whats_new: RefCell::default(),
            arrangement_choice: RefCell::default(),
            presentation_fonts: RefCell::default(),
            alerts: RefCell::new(alerts::AlertsView::default()),
            import_song: RefCell::new(None),
            language: RefCell::new(language_model::LanguageView::default()),
            shortcuts_view: RefCell::new(keys::ShortcutsView::default()),
            access_tokens: RefCell::new(Vec::new()),
            screen_timer: slint::Timer::default(),
            idle_redraw: slint::Timer::default(),
            live_frames: RefCell::new(None),
            live_frames_shown: std::cell::Cell::new(0),
            live_texture: RefCell::new(None),
            idle_ticks: std::cell::Cell::new(0),
            media: RefCell::default(),
            preview_view: RefCell::default(),
            media_timer: slint::Timer::default(),
            feed_setup: RefCell::default(),
            feed_timer: slint::Timer::default(),
            loop_bar: RefCell::default(),
            loop_timer: slint::Timer::default(),
            deck_builder: RefCell::new(None),
            preview_player: RefCell::new(None),
            preview_playing: RefCell::default(),
            preview_play_timer: slint::Timer::default(),
            windows: RefCell::default(),
            spelling: RefCell::default(),
            words: RefCell::default(),
            import_words: RefCell::default(),
            songselect: RefCell::new(None),
            crash: RefCell::default(),
            guide: RefCell::new(None),
            opening: Default::default(),
            this: this.clone(),
        });
        operator.host_user_guide();
        operator.set_texts();
        operator.watch_clock();
        operator.connect_settings_search();
        operator.set_app_texts();
        operator.connect();
        operator.connect_windows();
        operator.connect_window_list();
        operator.connect_crash();
        operator.dock.show_layout(layout);
        Ok(operator)
    }

    /// Closing either window: the editor's asks first when it has changes;
    /// the operator window's quits as Opal Presenter › Quit does, asking first while
    /// something is live, then once the editor's changes are saved or
    /// discarded.
    fn connect_windows(&self) {
        let weak = self.this.clone();
        self.editor_window.window().on_close_requested(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.editor_cancel();
                }
                slint::CloseRequestResponse::KeepWindowShown
            })
        });
        let weak = self.this.clone();
        self.window.window().on_close_requested(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    // Quitting, if it happens, ends the event loop.
                    operator.quit();
                    slint::CloseRequestResponse::KeepWindowShown
                } else {
                    let _ = slint::quit_event_loop();
                    slint::CloseRequestResponse::HideWindow
                }
            })
        });
    }

    /// How wide the Preview and Live pictures are drawn, in pixels: enough
    /// for their panels on this window's screen, so they aren't stretched
    /// on one that packs two pixels into a point.
    #[must_use]
    pub fn monitor_width(&self) -> u32 {
        monitor_width(self.window.window().scale_factor())
    }

    /// The Slint window.
    #[must_use]
    pub fn window(&self) -> &OperatorWindow {
        &self.window
    }

    /// The editor window, while it is showing.
    #[must_use]
    pub fn editor_window(&self) -> Option<&EditorWindow> {
        self.editor_window
            .window()
            .is_visible()
            .then_some(&self.editor_window)
    }

    /// The Import song window, while it is open.
    #[must_use]
    pub fn import_song_window(&self) -> Option<crate::ImportSongWindow> {
        self.import_song
            .borrow()
            .as_ref()
            .map(import_song::ImportSongView::window)
    }

    /// Sets the editor window's size (for checking it by screenshot).
    pub fn set_editor_size(&self, size: slint::LogicalSize) {
        crate::wgpu_bridge::before_surface_change();
        self.editor_window.window().set_size(size);
    }

    /// The editor's model, in the editor window.
    pub(super) fn editor_model(&self) -> EditorModel<'_> {
        self.editor_window.global::<EditorModel<'_>>()
    }

    /// Brings the operator window to the front and gives it the keyboard,
    /// for when an output window has just appeared over it.
    pub fn bring_to_front(&self) {
        wgpu_bridge::raise(self.window.window());
    }

    /// Shows the window and starts following the core.
    pub fn show(&self) -> Result<(), slint::PlatformError> {
        crate::wgpu_bridge::before_surface_change();
        self.window.show()?;
        colour_taskbar_icon(&self.window);
        self.follow_core();
        self.watch_screens();
        self.check_for_updates_at_start();
        self.check_plugin_updates_daily();
        // The computer's sound outputs are listed in the background, so ask
        // for the outputs again once that has had time to finish.
        let weak = self.this.clone();
        slint::Timer::single_shot(Duration::from_secs(5), move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let refresh = operator.rc();
                    spawn(async move { refresh.refresh_outputs().await });
                }
            });
        });
        // Render threads cannot wake the interface, so watch the count of
        // frames that changed the live picture and redraw whenever it
        // moves: every frame of a transition, then the finished one, which
        // is what stays on show. A playing video changes the picture without
        // being counted, so redraw a few times a second as well.
        let weak = self.this.clone();
        self.idle_redraw.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.follow_live_frames();
                    }
                });
            },
        );
        Ok(())
    }

    /// Sets how the Preview picture's slides are built: as the main output
    /// builds them.
    pub fn set_deck_builder(&self, builder: DeckBuilder) {
        *self.deck_builder.borrow_mut() = Some(builder);
    }

    /// Sets what plays Preview's slide: its animations and transitions,
    /// as the outputs play them.
    pub fn set_preview_player(&self, player: Box<dyn PreviewPlayer>) {
        *self.preview_player.borrow_mut() = Some(player);
    }

    /// Shows `texture` as the live picture: the main output's render thread
    /// draws into it every frame, and `frames` counts the frames that
    /// changed it. `None` while the output is not running.
    pub fn set_live_picture(&self, picture: Option<(wgpu::Texture, LiveFrames)>) {
        let model = self.window.global::<LiveModel<'_>>();
        let Some((texture, frames)) = picture else {
            model.set_has_picture(false);
            self.live_frames.borrow_mut().take();
            self.live_texture.borrow_mut().take();
            return;
        };
        *self.live_frames.borrow_mut() = Some(frames);
        *self.live_texture.borrow_mut() = Some(texture.clone());
        let aspect = aspect_ratio(texture.width(), texture.height());
        match wgpu_bridge::image_from_texture(texture) {
            Ok(image) => {
                model.set_picture(image);
                model.set_picture_aspect(aspect);
                model.set_has_picture(true);
                self.animate();
            }
            Err(error) => {
                eprintln!("[opal-ui] the live picture cannot be shown: {error}");
                model.set_has_picture(false);
            }
        }
    }

    /// Shows the live picture afresh when the main output has drawn a
    /// changed frame into it since the last look, and now and then while
    /// a picture shows, as a safeguard.
    fn follow_live_frames(&self) {
        let count = self.live_frames.borrow().as_ref().map(|frames| frames());
        let ticks = self.idle_ticks.get().wrapping_add(1);
        self.idle_ticks.set(ticks);
        if let Some(count) = count
            && count != self.live_frames_shown.get()
        {
            self.live_frames_shown.set(count);
            self.refresh_live_picture();
        } else if ticks.is_multiple_of(SAFEGUARD_TICKS) {
            self.refresh_live_picture();
        }
    }

    /// Makes the window draw the live picture's texture as it is now.
    ///
    /// Asking the window to redraw is not enough: Slint keeps what it drew
    /// for a picture until the picture itself changes, so a redraw alone
    /// showed the texture as it was at the last change of slide in the
    /// interface, one change behind the audience. Giving the picture
    /// again (through an empty one, so it counts as a change) makes Slint
    /// take the texture anew.
    fn refresh_live_picture(&self) {
        let Some(texture) = self.live_texture.borrow().clone() else {
            return;
        };
        let model = self.window.global::<LiveModel<'_>>();
        if !model.get_has_picture() {
            return;
        }
        if let Ok(image) = wgpu_bridge::image_from_texture(texture) {
            model.set_picture(slint::Image::default());
            model.set_picture(image);
        }
        self.window.window().request_redraw();
    }

    /// The outputs opened, closed or changed shape: once they settle, the
    /// words in Preview and Live flow again so their slides fit them all.
    pub fn outputs_changed(&self) {
        thread_local! {
            static SETTLE: slint::Timer = slint::Timer::default();
        }
        let core = self.core.clone();
        SETTLE.with(|timer| {
            timer.start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(400),
                move || {
                    opal_crash::guard(|| {
                        let core = core.clone();
                        spawn(async move {
                            let _ = core.outputs_changed().await;
                        });
                    });
                },
            );
        });
    }

    /// Hides the audience outputs, as View › Display output does: Escape
    /// in an output's ordinary window, which has no title bar to close.
    pub fn hide_outputs(&self) {
        self.dispatch(opal_api::SetDisplayOutput { shown: Some(false) }.into());
    }

    /// Runs the command a shortcut in the registry's notation stands for,
    /// such as `Right` from an output window. Returns whether it was one.
    pub fn run_shortcut(&self, notation: &str) -> bool {
        // First-time setup is modal: nothing else runs under it.
        if self.setup_showing() {
            return false;
        }
        if notation == shortcuts::PALETTE.as_str() {
            self.toggle_palette();
            return true;
        }
        let found = self.keymap.borrow().lookup(notation);
        match found {
            Some(descriptor) => {
                self.run(descriptor, Value::Null, false);
                true
            }
            None => self.plugin_key(notation),
        }
    }

    /// Opens the palette and types `keys` into it, as from the keyboard, for
    /// checking the palette by screenshot. Each `>` presses Return, and each
    /// `|` opens the palette again for another command.
    pub fn dev_palette(&self, keys: &str) {
        for command in keys.split('|') {
            self.dev_palette_once(command);
        }
    }

    fn dev_palette_once(&self, keys: &str) {
        // `@media ` first: the search limited to one kind.
        let (scope, keys) = match keys.strip_prefix('@').and_then(|rest| rest.split_once(' ')) {
            Some((scope, rest)) => (Some(scope), rest),
            None => (None, keys),
        };
        self.open_palette_scoped(scope);
        let model = self.window.global::<PaletteModel<'_>>();
        for (index, part) in keys.split('>').enumerate() {
            if index > 0 {
                self.palette_accepted();
            }
            if !part.is_empty() {
                let typed = format!("{}{part}", model.get_text());
                model.set_text(typed.as_str().into());
                self.palette_edited(&typed);
            }
        }
    }

    /// Puts the item in file `path` live, for checking it by screenshot.
    pub fn dev_live(&self, path: &str) {
        self.dispatch(
            opal_api::LoadItem {
                path: path.to_owned(),
                variation: None,
                languages: None,
            }
            .into(),
        );
    }

    /// Adds the presentation files in `paths` (separated by `;`) with the
    /// Presentations tab showing, for checking their progress by
    /// screenshot.
    pub fn dev_import(&self, paths: &str) {
        self.dev_panel("presentations");
        let paths = paths.split(';').map(str::to_owned).collect();
        let operator = self.rc();
        spawn(async move {
            let added = operator
                .core
                .dispatch(opal_api::AddPresentation { paths })
                .await;
            if let Ok(receipt) = added {
                operator.added_presentations(&receipt.events);
            }
        });
    }

    /// Puts the item in file `path` in Preview, at its second slide when it
    /// has one, for checking it by screenshot.
    pub fn dev_preview(&self, path: &str) {
        let core = self.core.clone();
        let operator = self.rc();
        let path = path.to_owned();
        spawn(async move {
            let loaded = core
                .dispatch(opal_api::PreviewItem {
                    path,
                    variation: None,
                    languages: None,
                })
                .await;
            let result = match loaded {
                // A one-slide item stays on its slide.
                Ok(_) => match core.dispatch(opal_api::PreviewGoToSlide { index: 1 }).await {
                    Err(ApiError::SlideOutOfRange { .. }) | Ok(_) => Ok(()),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    /// Brings panel `panel` (such as `themes`) to the front of its tabs, for
    /// checking it by screenshot.
    pub fn dev_panel(&self, panel: &str) {
        self.dispatch(
            opal_api::ShowPanel {
                panel: opal_api::PanelId::new(panel),
            }
            .into(),
        );
    }

    /// Types `reference` in the Bible panel, for checking it by screenshot.
    /// A reference ending in `!` goes live with as many whole verses on
    /// each slide as fit; one ending in `=` is followed by Return.
    pub fn dev_bible(&self, reference: &str) {
        let (reference, live) = reference
            .strip_suffix('!')
            .map_or((reference, false), |typed| (typed, true));
        let (reference, returned) = reference
            .strip_suffix('=')
            .map_or((reference, false), |typed| (typed, true));
        let model = self.window.global::<crate::BibleModel<'_>>();
        model.set_reference(reference.into());
        model.invoke_reference_edited(reference.into());
        if returned {
            model.invoke_attempt();
        }
        if live {
            model.set_layout_index(3);
            self.bible_show();
        }
    }

    /// Drags the mouse through `points` (window coordinates, in logical
    /// pixels) with the left button down, letting go at the last when
    /// `drop`, for checking drag and drop by screenshot; or, when `right`,
    /// right-clicks at the first point.
    pub fn dev_drag(&self, points: &[(f32, f32)], drop: bool, right: bool) {
        use slint::platform::{PointerEventButton, WindowEvent};
        // The editor window when an item is open in it (its screenshot is
        // the one taken).
        let window = if self.editor.borrow().window_shown {
            self.editor_window.window()
        } else {
            self.window.window()
        };
        let at = |(x, y): (f32, f32)| slint::LogicalPosition::new(x, y);
        let Some(&first) = points.first() else { return };
        window.dispatch_event(WindowEvent::PointerMoved {
            position: at(first),
        });
        if right {
            // The shot is of the row chosen, before its menu opens.
            self.window
                .global::<crate::Motion<'_>>()
                .set_menu_delay(30_000);
            // Opal's menus hear of the button first, as from the system.
            let address = std::ptr::from_ref(window) as usize;
            if crate::OWN_MENUS {
                opal_fluent::menus::button(address, true, true);
            }
            window.dispatch_event(WindowEvent::PointerPressed {
                position: at(first),
                button: PointerEventButton::Right,
            });
            if crate::OWN_MENUS {
                opal_fluent::menus::button(address, true, false);
            }
            window.dispatch_event(WindowEvent::PointerReleased {
                position: at(first),
                button: PointerEventButton::Right,
            });
            return;
        }
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at(first),
            button: PointerEventButton::Left,
        });
        // Small steps, as a hand would move, so the drag starts and every
        // target on the way hears it.
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            for step in 1..=12u8 {
                let t = f32::from(step) / 12.0;
                window.dispatch_event(WindowEvent::PointerMoved {
                    position: at((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)),
                });
            }
        }
        if drop && let Some(&last) = points.last() {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: at(last),
                button: PointerEventButton::Left,
            });
        }
    }

    /// Moves the pointer to `(x, y)` (window coordinates, logical pixels)
    /// without pressing, for checking a tooltip by screenshot.
    pub fn dev_hover(&self, (x, y): (f32, f32)) {
        use slint::platform::WindowEvent;
        let position = slint::LogicalPosition::new(x, y);
        // The user guide's window, when it is open (its screenshot is the
        // one taken).
        if let Some(guide) = self.guide_window() {
            guide
                .window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            return;
        }
        let window = if self.editor.borrow().window_shown {
            self.editor_window.window()
        } else {
            self.window.window()
        };
        window.dispatch_event(WindowEvent::PointerMoved { position });
    }

    /// Undoes (or redoes) the editor's last change to the item open in it
    /// (or to the theme, in the theme editor), as Undo in the Edit menu
    /// does while the editor window has the keyboard. Returns whether
    /// there was one.
    pub fn editor_undo(&self, redo: bool) -> bool {
        if self.theme_editor_open() {
            let (undo, again) = self.editor.borrow().theme_editor.history.can();
            if !(if redo { again } else { undo }) {
                return false;
            }
            self.theme_editor_history(redo);
            return true;
        }
        self.editor_undo_redo(redo)
    }

    /// Types `text` into whatever has the keyboard in the window the
    /// screenshot is of, a line at a time with Return between, for checking
    /// fields by screenshot.
    pub fn dev_type(&self, text: &str) {
        // In Import song, the words are typed in.
        if let Some(import) = self.import_song_window() {
            let model = import.global::<crate::ImportSongModel<'_>>();
            model.set_words_focus(model.get_words_focus() + 1);
            dev_type_in(import.window(), text);
            return;
        }
        let window = if self.editor.borrow().window_shown {
            self.editor_window.window()
        } else {
            self.window.window()
        };
        dev_type_in(window, text);
    }

    /// Whether movement is kept to a minimum: from the system's setting,
    /// and always for screenshots.
    pub fn set_reduce_motion(&self, reduce: bool) {
        self.window.global::<crate::Motion<'_>>().set_reduce(reduce);
        self.editor_window
            .global::<crate::Motion<'_>>()
            .set_reduce(reduce);
    }

    /// Shows the slides of the Service panel's row `row`, for checking it
    /// by screenshot.
    pub fn dev_expand(&self, row: i32) {
        self.service_toggle(row);
    }

    /// Chooses the Service panel's row `row`, for checking it by
    /// screenshot (`--dialog service-properties:N` opens row N's
    /// properties).
    pub fn dev_select(&self, row: i32) {
        self.service_select_row(row);
    }

    /// Shows the editor's tab `tab`, for checking it by screenshot.
    pub fn dev_editor_tab(&self, tab: i32) {
        self.editor_tab(tab);
    }

    /// Shows the theme editor's ribbon tab `page` (0 Home, 1 Insert, 2
    /// Design, 3 Transitions, 4 Layout, 5 Bible, 6 Song) with `shapes` beside 16:9, the
    /// last shown large, for checking it by screenshot. Transitions holds
    /// the transition half way.
    pub fn dev_theme_editor(&self, page: i32, shapes: &[String]) {
        let model = self.editor_window.global::<crate::ThemeEditorModel<'_>>();
        self.theme_editor_shapes(shapes);
        let tabs = [
            "home",
            "insert",
            "design",
            "transitions",
            "layout",
            "bible",
            "song",
        ];
        let tab = usize::try_from(page % 10).unwrap_or(0).min(tabs.len() - 1);
        self.editor_model().set_ribbon_tab(tabs[tab].into());
        model.invoke_aspect_chosen(i32::try_from(shapes.len()).unwrap_or(0));
        // A flyout asked for with `--dialog ribbon:…` opened on the tab
        // before this one: ask again once this tab is laid out.
        let flyouts = self.editor_window.global::<crate::RibbonFlyouts<'_>>();
        let requested = flyouts.get_requested();
        if !requested.is_empty() {
            flyouts.set_requested(slint::SharedString::new());
            let window = self.editor_window.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                opal_crash::guard(|| {
                    if let Some(window) = window.upgrade() {
                        window
                            .global::<crate::RibbonFlyouts<'_>>()
                            .set_requested(requested);
                    }
                });
            });
        }
        if tab == 3 {
            model.invoke_play();
            model.set_frame_time(600_000);
            model.set_frame(11);
        }
    }

    /// Puts the editor's cursor at byte `offset` of the words, for checking
    /// what follows the cursor by screenshot.
    pub fn dev_editor_cursor(&self, offset: i32) {
        let model = self.editor_model();
        model.set_jump_offset(offset);
        model.set_jump_request(model.get_jump_request().wrapping_add(1));
        self.editor_cursor(0, offset, offset);
    }

    /// Makes the slide properties change the slide (0), its section (1)
    /// or every slide (2), for checking by screenshot.
    pub fn dev_slide_scope(&self, scope: i32) {
        self.editor_window
            .global::<crate::SlideModel<'_>>()
            .invoke_scope_chosen(scope);
    }

    /// Moments for checking by screenshot that aren't dialogs: a toast,
    /// a new service entry's highlight, Live blanked, keyboard focus.
    /// Returns whether `name` was one.
    fn dev_moment(&self, name: &str) -> bool {
        match name {
            // Adds `<id>` to the service just before the screenshot (taken
            // 1.5 s after this), to show the new entry's highlight.
            other if other.starts_with("added:") => {
                // `added:<id>@<place>` adds it at that place instead of the end.
                let added = &other["added:".len()..];
                let (id, at) = added
                    .split_once('@')
                    .map_or((added, None), |(id, at)| (id, at.parse::<usize>().ok()));
                let id = id.to_owned();
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(1420), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.add_to_service_at(id, at);
                        }
                    });
                });
            }
            // Presses Tab N times, to show the keyboard focus ring.
            other if other.starts_with("tab:") => {
                let count: usize = other["tab:".len()..].parse().unwrap_or(1);
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(700), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            let window = operator.window.window();
                            for _ in 0..count {
                                let tab = SharedString::from(slint::platform::Key::Tab);
                                window.dispatch_event(slint::platform::WindowEvent::KeyPressed {
                                    text: tab.clone(),
                                });
                                window.dispatch_event(slint::platform::WindowEvent::KeyReleased {
                                    text: tab,
                                });
                            }
                        }
                    });
                });
            }
            // File › Import › Library › EasyWorship with the folder
            // `import-easyworship:<folder>` names, as if it were chosen a
            // second later (after any --panel has been shown).
            other if other.starts_with("import-easyworship:") => {
                let path = std::path::PathBuf::from(&other["import-easyworship:".len()..]);
                let operator = self.rc();
                slint::Timer::single_shot(std::time::Duration::from_secs(1), move || {
                    spawn(async move {
                        operator.import_paths(vec![path], Some("easyworship")).await;
                    });
                });
            }
            // `select-all:N` gives library tab N's table the keyboard, once
            // the table is there, and presses Command/Ctrl+A, as Edit ›
            // Select all does; `select-all:keys` only presses the keys, a
            // few seconds in (after a --drag click, say).
            other if other.starts_with("select-all:") => {
                let tab = other["select-all:".len()..].parse::<i32>().ok();
                dev_select_all(self.this.clone(), tab, 0);
            }
            // Blanks Live once what --live put there has arrived.
            "blank" => {
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(700), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.toggle_blank();
                        }
                    });
                });
            }
            // The toast: a message with Undo, or an error that stays.
            "toast" => {
                let message = self.text.text("conflicts-resolved");
                let undo = self.text.text("library-panel-undo");
                self.show_message_with_action(&message, &undo, opal_api::Undo {}.into());
            }
            "toast-error" => self.show_error(&ApiError::Internal {
                problem: String::new(),
            }),
            _ => return self.dev_service_moment(name),
        }
        true
    }

    /// Opens the "conflicts" or "pack" dialog (or "choose-pack": the pack
    /// picker, "songselect": the SongSelect window, "tidy" and
    /// "tidy-authors": the tidy dialog, "ccli": the CCLI report,
    /// "settings-songs": the settings at Songs, or "editor-guard": the
    /// question asked before closing the editor with changes), for
    /// checking it by screenshot.
    #[allow(clippy::too_many_lines, reason = "one arm for each dialog")]
    pub fn dev_dialog(&self, dialog: &str) {
        if self.dev_moment(dialog) {
            return;
        }
        match dialog {
            "songselect" => self.open_songselect(),
            // The Import song window, empty or reading FILE:
            // `import-song:FILE`.
            "import-song" => self.open_import_song(None),
            file if file.starts_with("import-song:") => {
                self.open_import_song(None);
                self.dev_import_song(&file["import-song:".len()..]);
            }
            // A new library item, as the library's New menu makes it:
            // `new:countdown`, `new:song` and so on.
            kind if kind.starts_with("new:") => self.library_new(&kind["new:".len()..]),
            // A layout preset: `preset-workspace`, `preset-prepare` or
            // `preset-live`.
            preset if preset.starts_with("preset-") => {
                self.dispatch(
                    opal_api::ApplyLayoutPreset {
                        preset: preset["preset-".len()..].to_owned(),
                    }
                    .into(),
                );
            }
            // The search: `palette`, `palette:WORDS` with words typed, or
            // `palette@SCOPE:WORDS` limited to one kind.
            search if search.starts_with("palette") => {
                let rest = &search["palette".len()..];
                let (scope, typed) = match rest.strip_prefix('@') {
                    Some(scoped) => {
                        let (scope, typed) = scoped.split_once(':').unwrap_or((scoped, ""));
                        (Some(scope), typed)
                    }
                    None => (None, rest.strip_prefix(':').unwrap_or("")),
                };
                self.open_palette_scoped(scope);
                if !typed.is_empty() {
                    // Once the library's search index is open.
                    let typed = typed.to_owned();
                    let weak = self.this.clone();
                    slint::Timer::single_shot(Duration::from_millis(800), move || {
                        if let Some(operator) = weak.upgrade() {
                            operator
                                .window
                                .global::<PaletteModel<'_>>()
                                .set_text(typed.as_str().into());
                            operator.palette_edited(&typed);
                        }
                    });
                }
            }
            "setup" => self.open_setup(),
            "print" => self.open_print(),
            // As on a computer that can't draw the pages: no preview.
            "print-narrow" => {
                self.window
                    .global::<crate::PrintModel<'_>>()
                    .set_unavailable(true);
                self.open_print();
            }
            // Zoomed in to 200%, once the pages are drawn.
            "print-zoom" => {
                self.open_print();
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(1500), move || {
                    if let Some(operator) = weak.upgrade() {
                        let print = operator.window.global::<crate::PrintModel<'_>>();
                        print.set_zoom(2.0);
                        operator.sharpen_print_pages();
                    }
                });
            }
            // The media picker: for a theme's picture or video (with
            // --edit on a theme), or for the logo.
            "media-picker" | "media-picker-logo" | "media-picker-video" => {
                self.dev_media_picker(dialog);
            }
            // The Songs tab's Columns menu.
            "library-columns" => {
                let model = self.window.global::<crate::LibraryModel<'_>>();
                model.set_menu_tab(0);
                model.set_columns_requests(model.get_columns_requests().wrapping_add(1));
            }
            // Service row N's properties: `service-properties:N`.
            other if other.starts_with("service-properties:") => {
                let row = other["service-properties:".len()..].parse().unwrap_or(0);
                self.open_properties(row);
            }
            // A step of the setup: `setup:N`.
            other if other.starts_with("setup:") => {
                self.open_setup();
                let step = other["setup:".len()..].parse().unwrap_or(0);
                self.dev_setup_step(step);
            }
            // A stop of a tour: `tour:main_window:N`.
            other if other.starts_with("tour:") => {
                let mut parts = other["tour:".len()..].split(':');
                let tour = parts.next().and_then(|name| {
                    opal_api::Tour::ALL
                        .into_iter()
                        .find(|tour| tour.as_str() == name)
                });
                let stop = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                if let Some(tour) = tour {
                    self.dev_tour(tour, stop);
                }
            }
            "access" => self.open_access(),
            "access-new" => {
                self.open_access();
                self.window
                    .global::<crate::AccessModel<'_>>()
                    .set_new_label("Stage iPad".into());
                self.create_access_now();
            }
            // Revoke…'s confirmation, over the second token.
            "access-revoke" => {
                self.open_access();
                let operator = self.rc();
                slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
                    operator.ask_revoke_access(1);
                });
            }
            "tidy" => self.open_tidy(),
            "getbible" => self.open_get_bible(),
            "bibles" => self.open_bibles(),
            "bibles-remove" => {
                self.open_bibles();
                let operator = self.rc();
                slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
                    operator.ask_remove_bible(0);
                });
            }
            "tidy-authors" => self.open_tidy_on(1),
            "ccli" => self.open_ccli(),
            "conflicts" => self.open_conflicts(),
            "pack" => self.open_pack(),
            "choose-pack" => self.choose_pack(),
            "settings" => self.open_settings(),
            // What's new, a moment on so the shared libraries are read;
            // `whats-new-copy` also copies the first row.
            "whats-new" | "whats-new-copy" => {
                let copy = dialog == "whats-new-copy";
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(1500), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.open_whats_new(None);
                        }
                    });
                });
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_millis(2500), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.choose_whats_new(0);
                            if copy {
                                operator.copy_whats_new();
                            }
                        }
                    });
                });
            }
            // The editors' background video, paused on its frame.
            "pause-video" => self.toggle_editor_video(),
            // The Arrangements page with arrangement N chosen; `+tag` adds
            // new words (a tag) to it.
            choice if choice.starts_with("arrangement:") => {
                self.dev_arrangement(choice.trim_start_matches("arrangement:"));
            }
            // The Translations page with translation N chosen; `+add`
            // opens the language picker, `+custom` its custom language.
            choice if choice.starts_with("translation:") => {
                self.dev_translation(choice.trim_start_matches("translation:"));
            }
            // Service properties: the service's title, date and time.
            "service-details" => self.open_service_details(),
            // The service's themes.
            "service-themes" => self
                .window
                .global::<crate::ServiceModel<'_>>()
                .set_themes_open(true),
            // The Service panel's + › Loop: an empty loop after the entry
            // chosen, opened in the editor.
            "new-loop" => self.new_service_loop(Vec::new()),
            // Service item properties for service row N.
            row if row.starts_with("properties:") => {
                if let Some(row) = row
                    .strip_prefix("properties:")
                    .and_then(|n| n.parse::<i32>().ok())
                {
                    // A moment on, so rows added by `--drag` are there.
                    let weak = self.this.clone();
                    slint::Timer::single_shot(Duration::from_millis(1500), move || {
                        opal_crash::guard(|| {
                            if let Some(operator) = weak.upgrade() {
                                operator.open_properties(row);
                            }
                        });
                    });
                }
            }
            // Settings on page N (2 is Service).
            page if page.starts_with("settings:") => {
                self.open_settings();
                if let Some(page) = page
                    .strip_prefix("settings:")
                    .and_then(|n| n.parse::<i32>().ok())
                {
                    self.window
                        .global::<crate::SettingsModel<'_>>()
                        .set_page(page);
                }
            }
            "quit" => {
                // After `--live` has put something live.
                let weak = self.this.clone();
                slint::Timer::single_shot(Duration::from_secs(1), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.quit();
                        }
                    });
                });
            }
            "lock-panels" => {
                self.dispatch(opal_api::SetPanelsLocked { locked: Some(true) }.into());
            }
            import if import.starts_with("import-settings:") => {
                self.import_settings_from(import.trim_start_matches("import-settings:").into());
            }
            "editor-guard" => self.dev_editor_guard(),
            // Tidy words for the song open with `--edit`, once it shows.
            "tidy-words" => {
                let weak = self.this.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
                    if let Some(operator) = weak.upgrade() {
                        operator.tidy_words();
                    }
                });
            }
            // Words selected in the words page: `select:10-40`.
            select if select.starts_with("select:") => {
                let (from, to) = select["select:".len()..]
                    .split_once('-')
                    .unwrap_or(("0", "0"));
                let model = self.editor_model();
                model.set_sheet_from(from.parse().unwrap_or(0));
                model.set_sheet_to(to.parse().unwrap_or(0));
                model.set_sheet_action("select".into());
                model.set_sheet_request(model.get_sheet_request().wrapping_add(1));
            }
            // The theme editor with areas added: `theme-insert:clock+custom`.
            insert if insert.starts_with("theme-insert:") => {
                let model = self.editor_window.global::<crate::ThemeEditorModel<'_>>();
                for key in insert["theme-insert:".len()..].split('+') {
                    model.invoke_insert_area(key.into());
                }
            }
            // The ribbon on a tab, with one of its flyouts opened by its
            // own button once the tab is laid out:
            // `ribbon:design/background`.
            ribbon if ribbon.starts_with("ribbon:") => {
                let rest = &ribbon["ribbon:".len()..];
                let (tab, flyout) = rest.split_once('/').unwrap_or((rest, ""));
                self.editor_model().set_ribbon_tab(tab.into());
                if !flyout.is_empty() {
                    let flyouts = self.editor_window.as_weak();
                    let name = slint::SharedString::from(flyout);
                    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                        opal_crash::guard(|| {
                            if let Some(window) = flyouts.upgrade() {
                                window
                                    .global::<crate::RibbonFlyouts<'_>>()
                                    .set_requested(name);
                            }
                        });
                    });
                }
            }
            "editor-multiple" => {
                self.editor_model().set_tab(0);
                self.dev_editor_list("Anne Example; New Person, Another New Name");
            }
            "editor-duplicate" => {
                self.editor_model().set_tab(0);
                self.dev_editor_list("anne example");
            }
            "editor-suggest" => {
                self.editor_model().set_tab(0);
                self.dev_editor_suggest("he");
            }
            // Settings searched: `settings-search:ccli`.
            search if search.starts_with("settings-search:") => {
                self.open_settings();
                let query = search["settings-search:".len()..].to_owned();
                let weak = self.this.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.search_settings(&query);
                        }
                    });
                });
            }
            "settings-songs" => {
                self.window.global::<crate::SettingsModel<'_>>().set_page(3);
                self.open_settings();
            }
            // Songs › Footer, asking before its reset.
            "settings-reset-footer" => {
                self.window.global::<crate::SettingsModel<'_>>().set_page(3);
                self.open_settings();
                self.ask_reset_settings("footer");
            }
            // Songs › Footer, with a template typed.
            "settings-footer" => {
                let model = self.window.global::<crate::SettingsModel<'_>>();
                model.set_page(3);
                self.open_settings();
                let weak = self.this.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            let model = operator.window.global::<crate::SettingsModel<'_>>();
                            model.set_footer("{title} · {authors}\n{copyright} · {songbook}\nCCLI {ccli} · Licence {licence}".into());
                            model.set_licence("123456".into());
                            model.set_scroll_y(-380.0);
                        }
                    });
                });
            }
            "settings-bibles" => {
                self.open_settings();
                self.window.global::<crate::SettingsModel<'_>>().set_page(4);
            }
            "bible-details" => self.open_bible_details(),
            "settings-media" => {
                self.open_settings();
                self.window.global::<crate::SettingsModel<'_>>().set_page(5);
            }
            "settings-service" => {
                self.open_settings();
                self.window.global::<crate::SettingsModel<'_>>().set_page(2);
            }
            "settings-alerts" => {
                self.window
                    .global::<crate::SettingsModel<'_>>()
                    .set_page(alerts::ALERTS_PAGE);
                self.open_settings();
            }
            "alerts" => self.open_alerts(),
            // An alert on air and one waiting, and a saved alert chosen
            // with its number typed.
            "alerts-on-air" => {
                let operator = self.rc();
                spawn(async move {
                    for (alert, value, seconds) in [("2", "ABC 123", Some(30.0)), ("4", "", None)] {
                        let _ = operator
                            .core
                            .dispatch(opal_api::ShowAlert {
                                text: String::new(),
                                seconds,
                                alert: Some(alert.into()),
                                value: Some(value.into()),
                            })
                            .await;
                    }
                    operator.open_alerts_choosing(Some(0), "42".into());
                });
            }
            "shortcuts" => self.open_shortcuts(),
            "shortcuts-conflict" => self.dev_shortcut_conflict(),
            "about" => self.open_about(),
            "delete" => self.dev_delete(),
            // A new library in a folder, made as New library… makes it
            // (`new-library:<folder>`), then the library menu open.
            other if other.starts_with("new-library:") => {
                let folder = std::path::PathBuf::from(&other["new-library:".len()..]);
                let operator = self.rc();
                spawn(async move {
                    operator.open_library_folder(folder, true).await;
                    operator.status_menu_requested("library");
                });
            }
            // A status bar part's menu, open: `status-menu:library`.
            other if other.starts_with("status-menu:") => {
                self.status_menu_requested(&other["status-menu:".len()..]);
            }
            other if other.starts_with("delete-theme:") => {
                let row = other["delete-theme:".len()..].parse().unwrap_or(0);
                self.dev_delete_theme(row);
            }
            "new-folder" | "tags" | "media-filter" => self.dev_prompt(dialog),
            // A pack, inspected (`pack:<file>`) or imported
            // (`pack-import:<file>`).
            other if other.starts_with("pack:") => self.dev_pack(&other["pack:".len()..], false),
            // The install dialog for a plugin file: `plugin:<file>`.
            other if other.starts_with("plugin:") => {
                self.inspect_plugin(other["plugin:".len()..].to_owned());
            }
            other if other.starts_with("pack-import:") => {
                self.dev_pack(&other["pack-import:".len()..], true);
            }
            // Naming a Bible before importing it: `bible-name:<file>`.
            other if other.starts_with("bible-name:") => {
                let paths = vec![other["bible-name:".len()..].to_owned()];
                let operator = self.rc();
                spawn(async move {
                    match operator
                        .core
                        .ask(opal_api::InspectBibleFiles {
                            paths: paths.clone(),
                        })
                        .await
                    {
                        Ok(info) => operator.ask_bible_name(paths, &info),
                        Err(error) => operator.show_error(&error),
                    }
                });
            }
            _ => {}
        }
    }

    /// Saves the layout now. Call when quitting.
    pub fn save_layouts(&self) {
        self.saved.borrow_mut().save_now();
    }

    /// Notes that an item has set off for Preview (or Live, when `live`),
    /// or has arrived there (`on` false). One that takes a while, as a
    /// presentation whose slides are still being drawn does, shows the
    /// panel's slides as loading until it arrives.
    pub(crate) fn opening(&self, live: bool, on: bool) {
        /// How long an item may take before the panel says so.
        const PATIENCE: std::time::Duration = std::time::Duration::from_millis(400);
        let count = &self.opening[usize::from(live)];
        let show = move |operator: &Self, loading: bool| {
            if live {
                operator
                    .window
                    .global::<LiveModel<'_>>()
                    .set_loading(loading);
            } else {
                operator
                    .window
                    .global::<opal_ui_slint::PreviewModel<'_>>()
                    .set_loading(loading);
            }
        };
        if on {
            count.set(count.get() + 1);
            let this = self.this.clone();
            slint::Timer::single_shot(PATIENCE, move || {
                if let Some(operator) = this.upgrade()
                    && operator.opening[usize::from(live)].get() > 0
                {
                    show(&operator, true);
                }
            });
        } else {
            count.set(count.get().saturating_sub(1));
            if count.get() == 0 {
                show(self, false);
            }
        }
    }

    fn rc(&self) -> Rc<Self> {
        self.this
            .upgrade()
            .expect("the operator is alive while its window is")
    }

    /// The words the shared Fluent controls show, in this language.
    pub(crate) fn fluent_texts(&self) -> opal_fluent::Texts {
        let text = |key: &str| self.text.text(key);
        opal_fluent::Texts {
            help_tip_button: text("help-tip-button"),
            help_tip_close: text("help-tip-close"),
            dialog_close: text("dialog-close"),
            info_informational: text("info-bar-informational"),
            info_success: text("info-bar-success"),
            info_warning: text("info-bar-warning"),
            info_error: text("info-bar-error"),
            tags_add: text("tags-add"),
            tags_remove: text("tags-remove"),
            colour_choose: text("colour-choose"),
            colour_shade: text("colour-shade"),
            colour_hue: text("colour-hue"),
            colour_hex: text("colour-hex"),
            colour_red: text("colour-red"),
            colour_green: text("colour-green"),
            colour_blue: text("colour-blue"),
            colour_select: text("colour-select"),
            colour_cancel: text("colour-cancel"),
            colour_none: text("colour-none"),
            colour_swatches: text("colour-theme-colours"),
            time_hours: text("time-field-hours"),
            time_minutes: text("time-field-minutes"),
            time_seconds: text("time-field-seconds"),
            time_period: text("time-field-period"),
            time_hours_empty: text("time-field-hours-empty"),
            time_minutes_empty: text("time-field-minutes-empty"),
            time_seconds_empty: text("time-field-seconds-empty"),
            time_am: text("time-field-am"),
            time_pm: text("time-field-pm"),
            time_open_picker: text("time-field-open-picker"),
            time_clear: text("time-field-clear"),
            time_accept: text("time-field-accept"),
            time_cancel: text("time-field-cancel"),
            toggle_on: text("toggle-on"),
            toggle_off: text("toggle-off"),
        }
    }

    /// Keeps time fields on the clock the system uses: a check every half
    /// minute, off the interface's thread, as reading it can take a moment.
    fn watch_clock(&self) {
        let window = self.window.as_weak();
        let editor = self.editor_window.as_weak();
        let mut shown = opal_fluent::clock::twelve_hour();
        let _ = std::thread::Builder::new()
            .name("clock".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(30));
                    let now = opal_fluent::clock::twelve_hour();
                    if now == shown {
                        continue;
                    }
                    shown = now;
                    let (window, editor) = (window.clone(), editor.clone());
                    let sent = slint::invoke_from_event_loop(move || {
                        if let Some(window) = window.upgrade() {
                            window
                                .global::<crate::TimeFields<'_>>()
                                .set_twelve_hour(now);
                        }
                        if let Some(editor) = editor.upgrade() {
                            editor
                                .global::<crate::TimeFields<'_>>()
                                .set_twelve_hour(now);
                        }
                    });
                    if sent.is_err() {
                        return;
                    }
                }
            });
    }

    /// The shared controls' words and helpers, and the menu lines, in both
    /// windows.
    fn install_fluent(&self) {
        use crate::{
            ColourTools, ComboTools, FieldEdit, FieldRun, FieldTextTools, GalleryItem,
            GalleryTools, HelpTips, InfoBarText, MenuChoice, Menus, ParsedColour, TagTools,
            TemplateToken, TimeFields, ToggleText,
        };
        let fluent = self.fluent_texts();
        opal_fluent::install!(self.window, fluent, opal_crash::guard);
        opal_fluent::install!(self.editor_window, fluent, opal_crash::guard);
        self.install_dates();
        {
            use crate::{TemplateEdit, TemplateLine, TemplateTools, TokenPart};
            opal_fluent::install_templates!(self.window, opal_crash::guard);
            opal_fluent::install_templates!(self.editor_window, opal_crash::guard);
        }
        self.window.global::<Menus<'_>>().set_own(crate::OWN_MENUS);
        self.editor_window
            .global::<Menus<'_>>()
            .set_own(crate::OWN_MENUS);
        crate::menu_lines::install!(self.window);
        crate::menu_lines::install!(self.editor_window);
    }

    fn set_texts(&self) {
        let text = &self.text;
        self.install_fluent();
        let live = self.window.global::<LiveModel<'_>>();
        live.set_previous_text(text.text("live-previous").into());
        live.set_next_text(text.text("live-next").into());
        live.set_hide_desktop_text(text.text("live-hide-desktop").into());
        live.set_blank_text(text.text("live-blank").into());
        live.set_unblank_text(text.text("live-unblank").into());
        self.show_blank_tips();
        live.set_blank_modes_label(text.text("live-blank-modes").into());
        live.set_animated_label(text.text("live-slide-animated").into());
        live.set_no_theme_tip(text.text("live-blank-no-theme").into());
        live.set_stop_advance_text(text.text("live-advance-stop").into());
        live.set_pause_text(text.text("live-media-pause").into());
        live.set_play_text(text.text("live-media-play").into());
        live.set_restart_text(text.text("live-media-restart").into());
        live.set_stop_media_text(text.text("live-media-stop").into());
        live.set_loop_text(text.text("live-media-loop").into());
        live.set_tracks_label(text.text("live-tracks-label").into());
        live.set_stop_track_text(text.text("live-track-stop").into());
        live.set_alert_placeholder(text.text("live-alert-placeholder").into());
        live.set_alert_label(text.text("live-alert-label").into());
        live.set_hide_alert_text(text.text("live-alert-hide").into());
        live.set_screen_label(text.text("live-screen-label").into());
        live.set_sound_label(text.text("live-sound-label").into());
        live.set_identify_text(text.text("live-identify").into());
        live.set_monitors_label(text.text("live-monitors-label").into());
        live.set_slides_label(text.text("preview-slides").into());
        live.set_empty_label(text.text("live-panel-empty").into());
        live.set_loading_label(text.text("slides-loading").into());
        live.set_screens(strings(vec![text.text("live-screen-window")]));

        let model = self.window.global::<OperatorModel<'_>>();
        model.set_commands_text(text.text("palette-open").into());
        model.set_dismiss_text(text.text("message-dismiss").into());
        model.set_presets(strings(
            opal_api::LayoutPreset::ALL
                .iter()
                .map(|preset| text.text(presets::preset_title_id(*preset)))
                .collect(),
        ));
        model.set_presets_label(text.text("layout-presets").into());
        model.set_commands_shortcut(shortcuts::display(text, shortcuts::PALETTE).into());

        let palette = self.window.global::<PaletteModel<'_>>();
        palette.set_dialog_label(text.text("palette-dialog").into());
        palette.set_empty_text(text.text("palette-no-matches").into());
        palette.set_remove_scope_label(text.text("palette-scope-remove").into());
        palette.set_placeholder(text.text("palette-placeholder").into());
        palette.set_move_label(text.text("palette-key-move").into());
        palette.set_run_label(text.text("palette-key-run").into());
        palette.set_close_label(text.text("palette-key-close").into());
        palette.set_add_label(text.text("palette-action-add").into());
        palette.set_preview_label(text.text("palette-action-preview").into());
        palette.set_live_label(text.text("palette-action-live").into());
        palette.set_escape_key(text.text("key-escape").into());
        let mac = if cfg!(target_os = "macos") {
            "-mac"
        } else {
            ""
        };
        palette.set_mod_key(text.text(&format!("key-mod{mac}")).into());
        palette.set_shift_key(text.text(&format!("key-shift{mac}")).into());
        self.palette.borrow_mut().entries = palette::entries(text);
        self.set_library_texts();
        self.set_service_texts();
        self.set_service_loop_texts();
        self.set_preview_texts();
        self.set_media_texts();
        self.set_loop_bar_texts();
        self.set_bible_texts();
        self.show_status_bar();
        self.set_menus();
        self.set_editor_texts();
        self.set_loop_editor_texts();
        self.set_media_details_texts();
        self.set_item_details_texts();
        self.set_chord_texts();
        self.set_dialog_texts();
        self.set_setup_texts();
        self.set_access_texts();
        self.set_tidy_texts();
        self.set_source_texts();
        self.set_get_bible_texts();
        self.set_bible_name_texts();
        self.set_bible_details_texts();
        self.set_bibles_texts();
        self.set_settings_texts();
        self.set_alerts_texts();
        self.set_shortcuts_texts();
        self.set_ccli_texts();
        self.set_unreadable_texts();
    }

    #[allow(clippy::too_many_lines)]
    fn connect(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };

        let model = self.window.global::<OperatorModel<'_>>();
        {
            let weak = self.this.clone();
            model.on_key_pressed(move |text, control, alt, shift, meta| {
                opal_crash::guard(|| {
                    let press = KeyPress {
                        text: text.to_string(),
                        control,
                        alt,
                        shift,
                        meta,
                    };
                    weak.upgrade()
                        .is_some_and(|operator| operator.key_pressed(&press))
                })
            });
        }
        {
            let with = with.clone();
            model.on_open_palette(move || opal_crash::guard(|| with(&Operator::open_palette)));
        }
        {
            let with = with.clone();
            model.on_status_chosen(move |part| {
                opal_crash::guard(|| with(&|o| o.status_chosen(&part)));
            });
        }
        {
            let with = with.clone();
            model.on_status_menu_requested(move |part| {
                opal_crash::guard(|| with(&|o| o.status_menu_requested(&part)));
            });
        }
        {
            let with = with.clone();
            model.on_status_menu_chosen(move |index| {
                opal_crash::guard(|| with(&|o| o.status_menu_chosen(index)));
            });
        }
        {
            let with = with.clone();
            model.on_preset_chosen(move |index| {
                opal_crash::guard(|| {
                    if let Some(preset) = usize::try_from(index)
                        .ok()
                        .and_then(|i| opal_api::LayoutPreset::ALL.get(i))
                    {
                        let preset = preset.name().to_owned();
                        with(&|o| {
                            o.dispatch(
                                opal_api::ApplyLayoutPreset {
                                    preset: preset.clone(),
                                }
                                .into(),
                            );
                        });
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_dismiss_message(move || {
                opal_crash::guard(|| {
                    with(&|operator| operator.show_message("", false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_message_hovered(move |over| {
                opal_crash::guard(|| {
                    with(&|operator| {
                        if over {
                            operator.message_timer.stop();
                        } else {
                            operator.time_message();
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_message_action_clicked(move || {
                opal_crash::guard(|| {
                    with(&|operator| {
                        let command = operator.message_action.borrow_mut().take();
                        operator.show_message("", false);
                        if let Some(command) = command {
                            operator.dispatch(command);
                        }
                    });
                });
            });
        }

        let live = self.window.global::<LiveModel<'_>>();
        {
            let with = with.clone();
            live.on_previous(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::PreviousSlide {}.into()));
                });
            });
        }
        {
            let with = with.clone();
            let with_notes = with.clone();
            live.on_toggle_notes(move || {
                opal_crash::guard(|| {
                    with_notes(&|o| o.dispatch(opal_api::ShowLiveNotes { on: None }.into()));
                });
            });
            live.on_toggle_timings(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::SetLiveTimings { on: None }.into()));
                });
            });
        }
        {
            let with = with.clone();
            live.on_next(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::NextSlide {}.into())));
            });
        }
        {
            let with = with.clone();
            live.on_toggle_blank(move || opal_crash::guard(|| with(&Operator::toggle_blank)));
        }
        {
            let with = with.clone();
            live.on_clear(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::ClearLive {}.into())));
            });
        }
        {
            let with = with.clone();
            live.on_show_alert(move |text| {
                opal_crash::guard(|| {
                    let text = text.to_string();
                    with(&|o| {
                        o.dispatch(
                            opal_api::ShowAlert {
                                text: text.clone(),
                                seconds: None,
                                alert: None,
                                value: None,
                            }
                            .into(),
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            live.on_hide_alert(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::HideAlert {}.into())));
            });
        }
        {
            let with = with.clone();
            live.on_play_track(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let track = usize::try_from(index).ok();
                        o.dispatch(opal_api::PlayTrack { track }.into());
                    });
                });
            });
        }
        {
            let with = with.clone();
            live.on_stop_advance(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.dispatch(
                            opal_api::SetAdvance {
                                seconds: None,
                                looped: false,
                            }
                            .into(),
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            live.on_blank_to(move |mode| {
                opal_crash::guard(|| {
                    if let Some(mode) = usize::try_from(mode)
                        .ok()
                        .and_then(|i| opal_api::BlankMode::ALL.get(i))
                    {
                        with(&|o| o.blank_to(*mode));
                    }
                });
            });
        }
        {
            let with = with.clone();
            live.on_go_to(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| o.live_slide_clicked(index));
                    }
                });
            });
        }
        {
            let with = with.clone();
            live.on_thumbnail_wanted(move |index| {
                opal_crash::guard(|| {
                    if let Ok(index) = usize::try_from(index) {
                        with(&|o| o.slide_thumbnail_wanted(thumbs::SlideList::Live, index));
                    }
                });
            });
        }
        {
            let with = with.clone();
            live.on_choose_screen(move |choice| {
                opal_crash::guard(|| with(&|o| o.choose_screen(choice)));
            });
        }
        {
            let with = with.clone();
            live.on_choose_sound(move |choice| {
                opal_crash::guard(|| with(&|o| o.choose_sound(choice)));
            });
        }
        {
            let with = with.clone();
            live.on_identify(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::IdentifyScreens {}.into()));
                });
            });
        }

        let palette = self.window.global::<PaletteModel<'_>>();
        {
            let with = with.clone();
            palette
                .on_edited(move |typed| opal_crash::guard(|| with(&|o| o.palette_edited(&typed))));
        }
        {
            let with = with.clone();
            palette.on_scope_removed(move || {
                opal_crash::guard(|| with(&Operator::palette_scope_removed));
            });
        }
        {
            let with = with.clone();
            palette.on_accepted(move || opal_crash::guard(|| with(&Operator::palette_accepted)));
        }
        {
            let with = with.clone();
            palette.on_cancelled(move || opal_crash::guard(|| with(&Operator::palette_cancelled)));
        }
        {
            let with = with.clone();
            palette.on_act(move |action| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if matches!(o.palette.borrow().stage, Stage::Commands)
                            && !o.palette_wait(&action)
                        {
                            let row = usize::try_from(
                                o.window.global::<PaletteModel<'_>>().get_selected(),
                            )
                            .unwrap_or(0);
                            o.finder_act(row, &action);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            palette.on_clicked(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window.global::<PaletteModel<'_>>().set_selected(index);
                        o.palette_accepted();
                    });
                });
            });
        }

        self.connect_library();
        self.set_themes_texts();
        self.connect_editor();
        self.connect_loop_editor();
        self.connect_words(&self.editor_window.global::<crate::WordsBox<'_>>(), false);
        self.connect_theme_editor();
        self.connect_slide_props();
        self.connect_ribbon();
        self.connect_arrangements();
        self.connect_translations();
        self.connect_details();
        self.connect_media_picker();
        self.connect_editor_splits();
        self.connect_media_details();
        self.connect_item_details();
        self.connect_chords();
        self.connect_service();
        self.connect_service_loops();
        self.connect_drag();
        self.connect_preview();
        self.connect_media();
        self.connect_loop_bar();
        self.connect_bible();
        self.connect_dialogs();
        self.connect_setup();
        self.connect_tours();
        self.connect_screens();
        self.connect_libraries();
        self.connect_integrations();
        self.connect_ndi();
        self.connect_history();
        self.connect_compare_libraries();
        self.connect_whats_new();
        self.connect_arrangement_choice();
        self.connect_presentation_fonts();
        self.connect_access();
        self.connect_tidy();
        self.connect_source();
        self.connect_get_bible();
        self.connect_bible_name();
        self.connect_bible_details();
        self.connect_bibles();
        self.connect_settings();
        self.connect_updates();
        self.connect_alerts();
        self.connect_shortcuts();
        self.connect_ccli();
        self.connect_unreadable();
        self.connect_spelling();

        let weak = self.this.clone();
        self.dock.on_layout_op(move |op| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.layout_op(op);
                }
            });
        });
    }

    // Running commands ------------------------------------------------------

    fn key_pressed(&self, press: &KeyPress) -> bool {
        let Some(notation) = press.notation() else {
            return false;
        };
        if self.setup_showing() {
            return false;
        }
        if notation == shortcuts::PALETTE.as_str() {
            self.toggle_palette();
            return true;
        }
        if self.palette.borrow().is_open() {
            return false;
        }
        if self.jump_typed(&notation) {
            return true;
        }
        if self.extra_key(&notation) {
            return true;
        }
        // The slide keys move whichever of Preview and Live was used last.
        let found = self.keymap.borrow().lookup(&notation);
        if let Some(descriptor) = found {
            let id = descriptor.meta().id;
            if matches!(id, "live.next_slide" | "live.previous_slide")
                && self.window.global::<LiveModel<'_>>().get_preview_active()
            {
                self.step_preview(id == "live.next_slide");
                return true;
            }
        }
        self.run_shortcut(&notation)
    }

    /// Moves Preview on (or back): a click of its slide's animations
    /// first, then a slide.
    fn step_preview(&self, forward: bool) {
        if forward {
            self.dispatch(opal_api::PreviewNextSlide {}.into());
        } else {
            self.dispatch(opal_api::PreviewPreviousSlide {}.into());
        }
    }

    /// Makes the windows light or dark, or follow the computer. Opal calls
    /// it at start, before the first window shows, with the appearance
    /// chosen in Settings.
    pub fn show_appearance(&self, appearance: opal_api::Appearance) {
        let scheme = match appearance {
            opal_api::Appearance::System => slint::language::ColorScheme::Unknown,
            opal_api::Appearance::Light => slint::language::ColorScheme::Light,
            opal_api::Appearance::Dark => slint::language::ColorScheme::Dark,
        };
        let dark = match appearance {
            opal_api::Appearance::System => None,
            opal_api::Appearance::Light => Some(false),
            opal_api::Appearance::Dark => Some(true),
        };
        self.window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        // The editor window too, which may be open.
        self.editor_window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        // The windows' own parts too: their title bars, and the menus
        // Windows draws.
        crate::wgpu_bridge::follow_appearance(self.window.window(), dark);
        crate::wgpu_bridge::follow_appearance(self.editor_window.window(), dark);
        self.guide_appearance(scheme);
    }

    /// Reads this computer's shortcut changes into the keymap, and its
    /// appearance when it isn't the computer's own (so `--theme` still
    /// wins at start).
    pub(super) async fn refresh_shortcuts(&self) {
        if let Ok(settings) = self.core.ask(opal_api::GetSettings {}).await {
            if !settings.appearance.is_system() {
                self.show_appearance(settings.appearance);
            }
            *self.keymap.borrow_mut() = Keymap::with_changes(&settings.shortcuts);
            self.show_blank_tips();
            self.show_behaviour(settings.live);
            self.editor_chords(settings.chords);
            self.set_chord_texts();
            let recent = self.app.borrow().general.recent_services;
            self.show_app_settings(&settings);
            self.show_spelling(settings.spelling.clone());
            // Whether NDI is on, for Preview's notices and the live feed
            // dialog, before Settings is ever opened.
            self.show_ndi(&settings.ndi);
            if settings.general.recent_services != recent {
                self.refresh_services().await;
            }
        }
    }

    /// Keys that need more than a command's defaults: the chosen service
    /// entry (Return shows it live, even when the list doesn't have the
    /// keyboard) and the alert (F7).
    fn extra_key(&self, notation: &str) -> bool {
        if notation == "F7" {
            self.open_alerts();
            return true;
        }
        // The list key that shows the chosen service entry live works from
        // anywhere a command doesn't take it.
        let key = self.keymap.borrow().lookup_list(notation).map(|key| key.id);
        let service = self.window.global::<crate::ServiceModel<'_>>();
        let selected = service.get_selected();
        if key != Some("list.show")
            || !service.get_open()
            || selected < 0
            || self.keymap.borrow().lookup(notation).is_some()
        {
            return false;
        }
        service.invoke_activate(selected);
        true
    }

    /// Runs a command or query by descriptor with JSON arguments. A command
    /// whose arguments are missing opens the palette to ask for them.
    fn run(&self, descriptor: &'static Descriptor, args: Value, from_palette: bool) {
        // The interface is trusted, so it holds every scope.
        match registry().parse(descriptor.meta().id, args, Scope::Edit) {
            Ok(Request::Command(command)) => self.dispatch(command),
            Ok(Request::Query(query)) => {
                let operator = self.rc();
                let core = self.core.clone();
                let title = text::title(&self.text, descriptor.meta());
                spawn(async move {
                    let result = core.query(query).await;
                    operator.show_result(&title, result);
                });
            }
            Err(ApiError::InvalidArguments { .. }) if !from_palette => {
                self.open_palette();
                self.palette_begin_descriptor(descriptor);
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn dispatch(&self, command: Command) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let moving = matches!(
                command,
                Command::NextSlide(_)
                    | Command::PreviousSlide(_)
                    | Command::GoToSlide(_)
                    | Command::PreviewGoToSlide(_)
                    | Command::PreviewNextSlide(_)
                    | Command::PreviewPreviousSlide(_)
                    | Command::GoToSection(_)
            );
            // How the command moves the undo history: +1 a change, -1 an
            // undo (for the properties flyout's Cancel).
            let step: i8 = match &command {
                Command::Undo(_) => -1,
                Command::Redo(_) => 1,
                command if command.meta().undoable => 1,
                _ => 0,
            };
            let retry = Box::new(command.clone());
            let opening = match &command {
                Command::PreviewItem(_) => Some(false),
                Command::LoadItem(_) | Command::GoLive(_) => Some(true),
                _ => None,
            };
            if let Some(live) = opening {
                operator.opening(live, true);
            }
            let answer = core.dispatch(command).await;
            if let Some(live) = opening {
                operator.opening(live, false);
            }
            if let Command::CopyItems(copy) = &*retry {
                operator.whats_new_copy_ended(copy, answer.is_ok());
            }
            match answer {
                // Reaching either end, or there being nothing to move
                // through, is not a problem for the operator.
                Err(ApiError::SlideOutOfRange { .. } | ApiError::NoSlides) if moving => {}
                Err(ApiError::NameRequired { library }) => {
                    operator.ask_contributor_name(library, retry);
                }
                Err(ApiError::ArrangementsDiffer { .. })
                    if matches!(*retry, Command::CopyItems(_)) =>
                {
                    if let Command::CopyItems(copy) = *retry {
                        operator.ask_arrangements(copy);
                    }
                }
                Err(error @ ApiError::LookalikeFound { .. }) => {
                    if let Command::CopyItems(opal_api::CopyItems {
                        items,
                        to,
                        from,
                        version,
                        arrangements,
                        ..
                    }) = *retry
                    {
                        operator.ask_question(
                            app::Question::CopyAnyway {
                                items,
                                to,
                                from,
                                version,
                                arrangements,
                            },
                            &operator.text.text("copy-lookalike-heading"),
                            &text::error(&operator.text, &error),
                            &operator.text.text("copy-add-anyway"),
                            &operator.text.text("library-panel-cancel"),
                        );
                    } else {
                        operator.show_error(&error);
                    }
                }
                Err(error) => operator.show_error(&error),
                Ok(receipt) => {
                    if step != 0 && receipt.changed() && operator.properties_open() {
                        let steps = operator.properties_steps.get();
                        operator.properties_steps.set(if step > 0 {
                            steps.saturating_add(1)
                        } else {
                            steps.saturating_sub(1)
                        });
                    }
                    if matches!(*retry, Command::OpenService(_)) {
                        operator.show_open_service();
                    }
                }
            }
        });
    }

    /// Brings the Service panel's tab to the front once a service file has
    /// been opened. A workspace with the panel closed is left as it is.
    fn show_open_service(&self) {
        let service = opal_docking::PanelId::new(opal_docking::panels::SERVICE);
        let open = self.view.borrow().layout.is_open(&service);
        if open {
            self.dispatch(
                ShowPanel {
                    panel: PanelId::new(service.as_str()),
                }
                .into(),
            );
        }
    }

    /// A live slide was clicked: shows it, and clears a blank when the
    /// operator wants that.
    fn live_slide_clicked(&self, index: usize) {
        let unblank = self.view.borrow().behaviour.unblank_on_click
            && self
                .view
                .borrow()
                .live
                .as_ref()
                .is_some_and(|live| live.blank.is_some());
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let mut result = core
                .dispatch(opal_api::GoToSlide { index })
                .await
                .map(|_| ());
            if unblank && result.is_ok() {
                result = core.dispatch(opal_api::Unblank {}).await.map(|_| ());
            }
            match result {
                Err(ApiError::SlideOutOfRange { .. } | ApiError::NoSlides) | Ok(()) => {}
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Follows how Preview and Live behave.
    fn show_behaviour(&self, behaviour: opal_api::LiveBehaviour) {
        self.view.borrow_mut().behaviour = behaviour;
        self.window
            .global::<LiveModel<'_>>()
            .set_follow(settings::follow_index(behaviour.follow));
        self.window
            .global::<crate::PreviewModel<'_>>()
            .set_double_click_live(behaviour.double_click_live);
    }

    fn toggle_blank(&self) {
        let blanked = self
            .view
            .borrow()
            .live
            .as_ref()
            .is_some_and(|live| live.blank.is_some());
        if blanked {
            self.dispatch(opal_api::Unblank {}.into());
        } else {
            let mode = self.view.borrow().blank_mode;
            // Without a theme live, the theme's blank is the logo's, as the
            // outputs switch to when it goes live.
            let mode = if mode == opal_api::BlankMode::Background && self.live_without_theme() {
                opal_api::BlankMode::Logo
            } else {
                mode
            };
            self.dispatch(opal_api::Blank { mode }.into());
        }
    }

    /// Blanks to `mode` (or switches to it), and makes it the mode the
    /// Blank button uses.
    fn blank_to(&self, mode: opal_api::BlankMode) {
        self.view.borrow_mut().blank_mode = mode;
        self.show_blank();
        self.dispatch(opal_api::Blank { mode }.into());
    }

    /// Whether what is live shows as it is, without a theme to blank to.
    fn live_without_theme(&self) -> bool {
        self.view
            .borrow()
            .live
            .as_ref()
            .and_then(|live| live.item.as_ref())
            .is_some_and(|item| item.without_theme)
    }

    /// The Blank button and the status on the live picture.
    fn show_blank(&self) {
        let model = self.window.global::<LiveModel<'_>>();
        model.set_no_theme(self.live_without_theme());
        let view = self.view.borrow();
        let blank = view.live.as_ref().and_then(|live| live.blank);
        let loaded = view
            .live
            .as_ref()
            .is_some_and(|live| !live.slides.is_empty());
        let status = match blank {
            Some(opal_api::BlankMode::Background) => "live-showing-background",
            Some(opal_api::BlankMode::Logo) => "live-showing-logo",
            Some(opal_api::BlankMode::Desktop) => "live-showing-desktop",
            Some(opal_api::BlankMode::Black) => "live-showing-black",
            None if loaded => "live-on-air",
            None => "",
        };
        model.set_blank_index(blank.map_or(-1, |mode| {
            opal_api::BlankMode::ALL
                .iter()
                .position(|m| *m == mode)
                .and_then(|i| i32::try_from(i).ok())
                .unwrap_or(-1)
        }));
        model.set_status(if status.is_empty() {
            slint::SharedString::new()
        } else if self.ndi_sending.get() {
            // What the audience sees goes out over NDI too.
            self.text
                .text_with("live-status-ndi", &[("status", &self.text.text(status))])
                .into()
        } else {
            self.text.text(status).into()
        });
        let no_theme = self.live_without_theme();
        model.set_blank_text(
            self.text
                .text(match view.blank_mode {
                    opal_api::BlankMode::Black => "live-blank",
                    opal_api::BlankMode::Background if no_theme => "live-blank-logo",
                    opal_api::BlankMode::Background => "live-blank-background",
                    opal_api::BlankMode::Logo => "live-blank-logo",
                    opal_api::BlankMode::Desktop => "live-blank-desktop",
                })
                .into(),
        );
    }

    /// The Live panel's blank and Clear live buttons' tooltips: what each
    /// does, with its keys as this computer has them.
    fn show_blank_tips(&self) {
        let tip = |id: &str| {
            let action = registry()
                .get(id)
                .map_or_else(String::new, |found| text::title(&self.text, found.meta()));
            let keys = self.keymap.borrow().keys_for(id).first().cloned();
            match keys {
                Some(keys) => self.text.text_with(
                    "live-with-keys",
                    &[
                        ("action", &action),
                        ("keys", &shortcuts::display_notation(&self.text, &keys)),
                    ],
                ),
                None => action,
            }
        };
        let tips = opal_api::BlankMode::ALL
            .iter()
            .map(|mode| {
                tip(match mode {
                    opal_api::BlankMode::Black => "live.blank_to_black",
                    opal_api::BlankMode::Background => "live.blank_to_background",
                    opal_api::BlankMode::Logo => "live.blank_to_logo",
                    opal_api::BlankMode::Desktop => "live.blank_to_desktop",
                })
            })
            .collect();
        let model = self.window.global::<LiveModel<'_>>();
        model.set_blank_modes(strings(tips));
        model.set_clear_text(tip("live.clear").into());
    }

    /// Plays video and sound through choice `choice` in the Live panel's
    /// list: 0 for the computer's default, then each sound output.
    fn choose_sound(&self, choice: i32) {
        let Ok(choice) = usize::try_from(choice) else {
            return;
        };
        let device = match choice {
            0 => None,
            n => match self.view.borrow().sound_choices.get(n - 1) {
                Some(name) => Some(name.clone()),
                None => return,
            },
        };
        self.dispatch(
            opal_api::SetSoundOutput {
                device,
                role: opal_api::SoundRole::Live,
            }
            .into(),
        );
    }

    fn choose_screen(&self, choice: i32) {
        let Ok(choice) = usize::try_from(choice) else {
            return;
        };
        let monitor = match choice {
            0 => None,
            n => match self.view.borrow().screen_choices.get(n - 1) {
                Some(index) => Some(*index),
                None => return,
            },
        };
        self.dispatch(
            SetOutputMonitor {
                output: None,
                monitor,
            }
            .into(),
        );
    }

    fn layout_op(&self, op: LayoutOp) {
        let command = layout_command(op);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let result = core.dispatch(command).await;
            let unchanged = result.as_ref().map_or(true, |receipt| !receipt.changed());
            if unchanged {
                // Clear any preview the view is showing, such as a splitter
                // drag that came to nothing.
                let layout = operator.view.borrow().layout.clone();
                operator.dock.show_layout(layout);
            }
            // A stale id from a drag that raced another change is not worth
            // an error message; the layout is simply shown again.
            if let Err(error) = result
                && !matches!(error, ApiError::InvalidLayout { .. })
            {
                operator.show_error(&error);
            }
        });
    }

    /// Asks for Your name, which library `library` requires, then runs
    /// `retry` again.
    fn ask_contributor_name(&self, library: String, retry: Box<Command>) {
        let heading = self.text.text("name-prompt-heading");
        self.open_prompt(
            library::folders::Asking::ContributorName { library, retry },
            &heading,
            "",
        );
    }

    fn show_error(&self, error: &ApiError) {
        self.show_message(&text::error(&self.text, error), true);
    }

    /// Shows a message with a button that runs `command`, such as
    /// "Deleted. Undo".
    fn show_message_with_action(&self, message: &str, action: &str, command: Command) {
        self.show_message(message, false);
        *self.message_action.borrow_mut() = Some(command);
        self.window
            .global::<OperatorModel<'_>>()
            .set_message_action(action.into());
        self.time_message();
    }

    /// Keeps the message showing until it is dismissed, like an error.
    fn keep_message(&self) {
        self.message_stays.set(true);
        self.message_timer.stop();
    }

    fn show_message(&self, message: &str, is_error: bool) {
        let model = self.window.global::<OperatorModel<'_>>();
        model.set_message(message.into());
        model.set_message_is_error(is_error);
        model.set_message_action(SharedString::new());
        self.message_action.borrow_mut().take();
        self.message_stays.set(false);
        self.time_message();
    }

    /// How long a message that isn't an error stays, from the settings.
    pub(super) fn message_time(&self) -> Duration {
        Duration::from_secs(u64::from(self.app.borrow().general.message_seconds))
    }

    /// Starts the showing message's time to go: none for an error (it
    /// stays until dismissed), longer for one with an action.
    fn time_message(&self) {
        let model = self.window.global::<OperatorModel<'_>>();
        if model.get_message().is_empty()
            || model.get_message_is_error()
            || self.message_stays.get()
        {
            self.message_timer.stop();
            return;
        }
        let time = if model.get_message_action().is_empty() {
            self.message_time()
        } else {
            self.message_time().max(ACTION_MESSAGE_TIME)
        };
        let weak = self.this.clone();
        self.message_timer
            .start(slint::TimerMode::SingleShot, time, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        let model = operator.window.global::<OperatorModel<'_>>();
                        model.set_message(SharedString::new());
                        model.set_message_action(SharedString::new());
                        operator.message_action.borrow_mut().take();
                    }
                });
            });
    }

    /// Keeps redrawing for a moment, so the live picture shows a fade.
    fn animate(&self) {
        *self.redraw_until.borrow_mut() = Instant::now() + ANIMATION_TIME;
        if self.redraw.running() {
            return;
        }
        let weak = self.this.clone();
        self.redraw.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                opal_crash::guard(|| {
                    let Some(operator) = weak.upgrade() else {
                        return;
                    };
                    operator.window.window().request_redraw();
                    if Instant::now() > *operator.redraw_until.borrow() {
                        operator.redraw.stop();
                    }
                });
            },
        );
    }

    // Following the core ----------------------------------------------------

    fn follow_core(&self) {
        let weak = self.this.clone();
        let core = self.core.clone();
        spawn(async move {
            // Subscribe before reading, so nothing is missed in between.
            let mut events = core.subscribe();
            let mut seen = None;
            loop {
                if seen.is_none() {
                    let Some(operator) = weak.upgrade() else {
                        return;
                    };
                    seen = operator.refresh_everything().await;
                    // Everything is read: the windows held back while
                    // Opal started can show, drawn with it.
                    operator.window.window().request_redraw();
                    crate::wgpu_bridge::windows_ready();
                }
                match events.recv().await {
                    Ok(record) => {
                        let Some(operator) = weak.upgrade() else {
                            return;
                        };
                        // Announcements (an import's progress) change
                        // nothing, so they carry the revision already read.
                        if seen.is_some_and(|seen| {
                            record.revision > seen || record.event.is_announcement()
                        }) {
                            operator.apply(record.event, record.revision).await;
                        }
                    }
                    Err(RecvError::Lagged(_)) => seen = None,
                    Err(RecvError::Closed) => return,
                }
            }
        });
    }

    /// Reads everything again. Returns the revision read, or `None` if the
    /// core has stopped.
    async fn refresh_everything(&self) -> Option<u64> {
        let live = self.core.live_state().await.ok()?;
        let revision = live.revision;
        self.show_live(live);
        self.refresh_preview().await;
        if let Ok(layout) = self.core.layout_state().await {
            self.show_layout_state(&layout);
        }
        self.refresh_outputs().await;
        self.refresh_library().await;
        // The libraries this computer knows, for File › Library and the
        // status bar: the library opened at start came before this window
        // was listening.
        self.refresh_libraries();
        self.refresh_editor().await;
        self.refresh_service().await;
        self.refresh_bibles().await;
        self.refresh_shortcuts().await;
        self.refresh_plugins();
        self.refresh_section_colours().await;
        self.refresh_language_ready();
        Some(revision)
    }

    #[allow(clippy::too_many_lines, reason = "one short arm per kind of event")]
    async fn apply(&self, event: Event, revision: u64) {
        match event {
            // The search, limited to one kind of item or not.
            Event::PaletteOpened { scope } => self.open_palette_scoped(scope.as_deref()),
            Event::HistoryShown { id } => self.open_history(id),
            Event::SharedChangesShown { library } => self.open_whats_new(library),
            Event::SharedChangesCounted { libraries } => {
                self.status.borrow_mut().shared = libraries;
                self.show_status_bar();
            }
            Event::ItemsCopied {
                library,
                added,
                updated,
                unchanged,
                kept_both,
            } => {
                let mut parts = vec![
                    self.text
                        .text_with("copy-done", &[("library", library.as_str())]),
                ];
                for (key, count) in [
                    ("copy-added", added),
                    ("copy-updated", updated),
                    ("copy-unchanged", unchanged),
                    ("copy-kept-both", kept_both),
                ] {
                    if count > 0 {
                        parts.push(self.text.text_with(key, &[("count", &count.to_string())]));
                    }
                }
                let message = parts.join(" ");
                self.compare_libraries_event();
                self.show_message(&message, false);
            }
            // The Service panel marks the item a live loop shows.
            Event::LoopChanged {
                preview: false,
                state,
            } => {
                let moved = {
                    let mut live = self.live_loop.borrow_mut();
                    let moved = live.map(|s| s.item) != state.map(|s| s.item);
                    *live = state;
                    moved
                };
                if moved {
                    self.show_service();
                }
                if let Ok(live) = self.core.live_state().await {
                    self.show_live(live);
                }
            }
            // The loop in Preview: its bar.
            Event::LoopChanged { preview: true, .. } => {
                if let Ok(preview) = self.core.preview_state().await {
                    self.show_loop_bar(
                        true,
                        preview.looping,
                        preview.item.as_ref(),
                        preview.media.is_some(),
                    );
                }
            }
            Event::SlidesReplaced { .. }
            | Event::LiveSlideChanged { .. }
            | Event::BlankChanged { .. }
            | Event::MediaControlled {
                action:
                    opal_api::MediaAction::Play
                    | opal_api::MediaAction::Pause
                    | opal_api::MediaAction::Restart
                    | opal_api::MediaAction::Stop,
                ..
            }
            | Event::TrackChanged { .. }
            | Event::AdvanceChanged { .. }
            | Event::SlideNotesShown { preview: false, .. }
            | Event::AlertChanged { .. } => {
                if let Ok(live) = self.core.live_state().await {
                    self.show_live(live);
                }
            }
            // The setting for speaker notes reaches both lists.
            Event::PresentationSettingsChanged { .. } => {
                if let Ok(live) = self.core.live_state().await {
                    self.show_live(live);
                }
                self.refresh_preview().await;
            }
            Event::LayoutChanged { tree } => {
                if let Ok(layout) = serde_json::from_value::<Layout>(tree) {
                    self.show_layout(layout);
                }
            }
            Event::OutputMonitorChanged { .. }
            | Event::OutputRemoved { .. }
            | Event::SoundOutputChanged { .. } => {
                self.refresh_outputs().await;
            }
            Event::LibraryOpened { .. }
            | Event::LibraryItemAdded { .. }
            | Event::LibraryItemChanged { .. }
            | Event::LibraryItemRemoved { .. }
            | Event::LibraryConflictFound { .. }
            | Event::LibraryConflictResolved { .. }
            | Event::LibraryFileUnreadable { .. }
            | Event::LibraryAssetAdded { .. }
            | Event::LibraryReindexed { .. }
            | Event::LibraryPackExported { .. }
            | Event::LibraryPackImported { .. }
            | Event::LibraryImported { .. }
            | Event::LibraryThemesChanged { .. }
            | Event::CcliLicenceChanged { .. }
            | Event::OutputSettingsChanged { .. } => {
                if let Event::LibraryOpened { name, .. } = &event {
                    // The status bar names the new library at once: what
                    // follows may wait for work it starts with (a new
                    // library's Bibles).
                    {
                        let mut status = self.status.borrow_mut();
                        status.library = Some((name.clone(), 0));
                        status.unreadable = 0;
                    }
                    self.show_status_bar();
                    self.refresh_bibles().await;
                    self.refresh_shared_counts().await;
                }
                if matches!(
                    event,
                    Event::LibraryOpened { .. }
                        | Event::LibraryThemesChanged { .. }
                        | Event::LibraryItemChanged { .. }
                        | Event::LibraryItemRemoved { .. }
                ) {
                    self.refresh_default_theme().await;
                }
                // A changed item may have a new file: its thumbnails are
                // asked for again.
                if let Event::LibraryItemChanged { id, .. } | Event::LibraryItemRemoved { id, .. } =
                    &event
                {
                    // Its old pictures show while the new ones are drawn.
                    let keep = matches!(event, Event::LibraryItemChanged { .. });
                    self.forget_thumbs(&std::iter::once(id.clone()).collect(), keep);
                    self.theme_changed(id);
                }
                // A presentation in Preview whose file was saved again in
                // its app shows the file as it is now. What is live stays
                // until it is put live again.
                if let Event::LibraryItemChanged {
                    id,
                    kind,
                    path,
                    external: true,
                    ..
                } = &event
                    && kind == "presentation"
                {
                    self.preview_saved_again(id, path);
                }
                self.library_event(&event);
                self.history_event(&event);
                self.dialog_event(&event);
                self.setup_event(&event);
                self.editor_event(&event, revision).await;
                // An item, file, Bible or theme the service's entries use
                // may have come or gone: their warning marks follow.
                let affects_service = match &event {
                    Event::LibraryItemAdded { id, .. }
                    | Event::LibraryItemChanged { id, .. }
                    | Event::LibraryItemRemoved { id, .. } => self.service_uses(id),
                    Event::CcliLicenceChanged { .. } | Event::OutputSettingsChanged { .. } => false,
                    _ => true,
                };
                if affects_service {
                    self.refresh_service().await;
                }
            }
            Event::EditorChanged { .. }
            | Event::EditorRequested { .. }
            | Event::ChordsChanged { .. } => self.editor_event(&event, revision).await,
            Event::SectionNumberingChanged { on } => {
                self.editor_model().set_section_numbering(on);
            }
            Event::ServiceTimesChanged { shown } => {
                self.window
                    .global::<crate::ServiceModel<'_>>()
                    .set_times_on(shown);
                self.show_service();
            }
            Event::HistoryChanged { undo, redo } => {
                let model = self.window.global::<crate::ServiceModel<'_>>();
                model.set_can_undo(undo.is_some());
                model.set_can_redo(redo.is_some());
            }
            Event::LayoutPresetsChanged { current, saved } => {
                self.show_presets(current.as_deref(), &saved);
            }
            Event::LibrariesChanged {}
            | Event::LibraryMoveProgress { .. }
            | Event::ContributorNameChanged { .. } => {
                self.libraries_event(&event);
            }
            Event::LibraryColumnsChanged { .. }
            | Event::LibraryViewChanged { .. }
            | Event::PresentationImportChanged { .. }
            | Event::LibraryImportProgress { .. }
            | Event::DefaultsChanged { .. }
            | Event::LibraryFoldersChanged { .. }
            | Event::LibraryFiltersChanged { .. }
            | Event::LibraryLanguagesChanged { .. } => self.library_event(&event),
            Event::ServiceChanged { .. }
            | Event::LiveEntryChanged { .. }
            | Event::EntriesExpanded { .. } => {
                self.refresh_service().await;
            }
            Event::TourStarted { tour } => self.start_tour(tour),
            Event::TourEnded { .. } => self.tour_ended(),
            Event::BibleAdded { .. } | Event::BibleChanged { .. } | Event::BibleRemoved { .. } => {
                self.refresh_bibles().await;
                self.refresh_bibles_table().await;
                self.setup_event(&event);
            }
            Event::PreviewChanged { .. } | Event::SlideNotesShown { preview: true, .. } => {
                self.refresh_preview().await;
            }
            // Moving through media, or changing its volume, shows only
            // where it is.
            Event::MediaControlled { .. } | Event::PreviewMediaControlled { .. } => {
                self.ask_media();
            }
            Event::ShortcutsChanged { .. } => {
                self.refresh_shortcuts().await;
                self.refresh_plugins();
            }
            Event::PluginsChanged {} => self.refresh_plugins(),
            Event::PluginNotice {
                name,
                text,
                problem,
                stopped,
                ..
            } => {
                let message = if stopped {
                    self.text.text_with("plugin-stopped", &[("name", &name)])
                } else {
                    format!("{name}: {text}")
                };
                self.show_message(&message, problem);
            }
            Event::SectionColoursChanged { colours } => self.show_section_colours(&colours),
            Event::AppearanceChanged { appearance } => self.show_appearance(appearance),
            Event::ThemeLevelChanged { .. } => {
                self.editor_event(&event, revision).await;
                self.refresh_entry_theme().await;
            }
            Event::LiveBehaviourChanged { behaviour } => self.show_behaviour(behaviour),
            Event::GeneralSettingsChanged { general } => {
                let recent = self.app.borrow().general.recent_services;
                self.show_general(general);
                if general.recent_services != recent {
                    self.refresh_services().await;
                }
            }
            Event::SpellingChanged { spelling } => self.show_spelling(spelling),
            Event::SpellingWordAccepted { .. } => self.spell_check_all(),
            Event::PanelsLockedChanged { locked } => self.show_locked(locked),
            Event::RemoteControlChanged { enabled } => self.remote_control_changed(enabled),
            Event::KeepPointerOffChanged { on } => self.show_keep_pointer_off(on),
            Event::EditorSplitsChanged { splits } => self.show_editor_splits(&splits),
            Event::ThemeShapesChanged { shapes } => self.theme_editor_shapes(&shapes),
            Event::AlertsChanged { .. } => self.alerts_event(&event),
            Event::NdiSettingsChanged { .. } | Event::NdiStreamChanged { .. } => {
                self.ndi_settings_changed();
            }
            Event::LanguageModelChanged { .. } | Event::LanguageModelStatusChanged { .. } => {
                self.language_model_event(&event);
            }
            Event::AlertStyleChanged { .. }
            | Event::ReopenChanged { .. }
            | Event::UsageTrackingChanged { .. }
            | Event::SetupFinished {}
            | Event::McpTokenCreated { .. }
            | Event::McpAccessChanged {}
            | Event::ObsSettingsChanged {}
            | Event::BibleChoiceChanged { .. }
            | Event::ScreensIdentified { .. }
            | Event::LogoChanged { .. } => {}
        }
        self.animate();
    }

    /// The Live panel's playing row and the live song's tracks: what
    /// plays (a song's track, or the item itself) and whether it is paused.
    fn show_playing(&self, live: &LiveState) {
        let model = self.window.global::<LiveModel<'_>>();
        // What plays: a song's track, or the item itself.
        let track_names: Vec<String> = live.item.as_ref().map_or_else(Vec::new, |item| {
            item.tracks
                .iter()
                .enumerate()
                .map(|(n, name)| {
                    if name.trim().is_empty() {
                        self.text
                            .text_with("live-track-unnamed", &[("number", &(n + 1).to_string())])
                    } else {
                        name.clone()
                    }
                })
                .collect()
        });
        let playing = match live.track {
            Some(track) => track_names.get(track).cloned(),
            None => live
                .item
                .as_ref()
                .filter(|item| item.plays || item.page_media)
                .map(|item| item.title.clone()),
        };
        model.set_media_text(
            playing
                .clone()
                .map_or_else(String::new, |title| {
                    self.text.text_with(
                        if live.media_paused {
                            "live-media-paused"
                        } else {
                            "live-media-playing"
                        },
                        &[("title", &title)],
                    )
                })
                .into(),
        );
        model.set_media_title(playing.clone().unwrap_or_default().into());
        // A web page plays through the system's own sound output.
        let on_page = live.track.is_none()
            && live
                .item
                .as_ref()
                .is_some_and(|item| item.page_media && !item.plays);
        model.set_media_output_fixed(on_page);
        if on_page {
            model.set_media_output(self.text.text("live-sound-default").into());
        }
        model.set_media_paused(live.media_paused);
        model.set_track_playing(live.track.is_some());
        model.set_tracks(strings(track_names));
        self.show_live_media(live);
    }

    /// The rows of a slide list: each slide with its number, the section
    /// it starts (with its colour and jump key), and whether it is the
    /// current one.
    pub(super) fn deck_rows(
        &self,
        slides: &[String],
        raised: &[Vec<[usize; 2]>],
        notes: &[String],
        marks: &[Vec<opal_api::TextMark>],
        current: Option<usize>,
        item: Option<&opal_api::LiveItem>,
    ) -> Vec<SlideRow> {
        let names = self.editor.borrow().names.clone();
        let sections = item.map(|item| item.sections.as_slice());
        // Only a song's own sections are coloured: an item with none
        // (a Bible passage, custom slides, pictures, a countdown) has
        // plain row headers, as does a song's title slide.
        let song = sections.is_some_and(|sections| sections.iter().any(|s| s.kind != "other"));
        let times = item.map_or(&[][..], |item| item.loop_slides.as_slice());
        // A live feed's one slide shows as a screen with the device's name.
        let feed = item
            .and_then(|item| item.feed.as_deref())
            .filter(|_| slides.len() == 1);
        slides
            .iter()
            .enumerate()
            .map(|(index, slide)| {
                let section = sections.and_then(|sections| {
                    sections
                        .iter()
                        .find(|s| (s.start..s.start + s.count).contains(&index))
                });
                let first = section.filter(|s| s.start == index);
                let number = (index + 1).to_string();
                // Raised or lowered words (verse numbers, footnote
                // letters) in a quieter shade: a list can't raise them.
                let parts = raised.get(index).map_or(&[][..], Vec::as_slice);
                let styled = |colour: &str| {
                    slint::StyledText::from_markdown(&raised_markdown(slide, parts, colour))
                        .unwrap_or_else(|_| slint::StyledText::from_plain_text(slide))
                };
                SlideRow {
                    marked: !parts.is_empty(),
                    styled: if parts.is_empty() {
                        slint::StyledText::default()
                    } else {
                        styled(RAISED_LIGHT)
                    },
                    styled_dark: if parts.is_empty() {
                        slint::StyledText::default()
                    } else {
                        styled(RAISED_DARK)
                    },
                    // A slide whose only words are its own number (a
                    // presentation's page, a picture in a loop) shows
                    // none: the number is already its row's header.
                    text: if *slide == number {
                        SharedString::new()
                    } else {
                        slide.as_str().into()
                    },
                    number: number.as_str().into(),
                    live: current == Some(index),
                    section: first
                        .map_or_else(String::new, |s| section_heading(&self.text, &names, s))
                        .into(),
                    key: first.map_or("", |s| s.key.as_str()).into(),
                    tag: slide_tag(section, index).into(),
                    colour: section
                        .filter(|s| song && s.key != "T")
                        .map_or(-1, |s| editor::colour_of(&s.kind)),
                    shade: section.map_or(0, |s| section_shade(&s.key)),
                    pictured: false,
                    thumbnail: slint::Image::default(),
                    no_picture: false,
                    redrawing: false,
                    animated: item.is_some_and(|item| item.animated.contains(&index)),
                    clicks: item
                        .and_then(|item| item.builds.get(index))
                        .map_or(0, |clicks| i32::try_from(*clicks).unwrap_or(i32::MAX)),
                    timing: SharedString::new(),
                    timing_tip: SharedString::new(),
                    time: times.get(index).map_or_else(SharedString::new, |time| {
                        service_loops::slide_time(&self.text, time).into()
                    }),
                    feed: feed.is_some(),
                    feed_name: feed.unwrap_or_default().into(),
                    // A presentation's speaker notes go where a slide's
                    // words would: its slides have only their numbers.
                    notes: notes
                        .get(index)
                        .filter(|_| *slide == number)
                        .map_or_else(SharedString::new, |notes| notes.as_str().into()),
                    noted: !notes.is_empty(),
                    notes_hidden: false,
                    hidden_notes: SharedString::new(),
                    hidden_formatted: false,
                    notes_styled: styled_notes(notes, marks, index).unwrap_or_default(),
                    notes_formatted: *slide == number
                        && styled_notes(notes, marks, index).is_some(),
                    mark: item.map_or(0, |item| slide_mark(item, index)),
                    mark_tip: item
                        .map_or_else(String::new, |item| slide_mark_tip(&self.text, item, index))
                        .into(),
                }
            })
            .collect()
    }

    /// Marks Live's timed slides, and says whether their timings run and
    /// how long the live slide has left.
    fn show_live_timings(&self, live: &LiveState, rows: &mut [SlideRow]) {
        let model = self.window.global::<LiveModel<'_>>();
        if live.timings_on {
            slide_timings(&self.text, rows, &live.timings);
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "seconds left on a slide: far below what fits"
        )]
        model.set_timing_left(
            live.timing_left
                .map_or(0, |left| left.ceil().min(1e6) as i32),
        );
        let timed = live.timings.iter().any(Option::is_some);
        model.set_timed(timed);
        model.set_timings_on(timed && live.timings_on);
        model.set_timings_text(
            self.text
                .text(if live.timings_on {
                    "live-timings-on"
                } else {
                    "live-timings-off"
                })
                .into(),
        );
    }

    fn show_live(&self, live: LiveState) {
        let model = self.window.global::<LiveModel<'_>>();
        let mut rows = self.deck_rows(
            &live.slides,
            &live.raised,
            &live.notes,
            &live.notes_marks,
            live.index,
            live.item.as_ref(),
        );
        hide_notes(&mut rows, live.notes_on);
        model.set_has_notes(live.notes.iter().any(|notes| !notes.is_empty()));
        model.set_notes_on(live.notes_on);
        model.set_notes_text(notes_text(&self.text, live.notes_on).into());
        // The live slide counts down the clicks it has left.
        if let Some(row) = live.index.and_then(|index| rows.get_mut(index)) {
            let left = live.builds.saturating_sub(live.build);
            row.clicks = i32::try_from(left).unwrap_or(i32::MAX);
        }
        self.show_live_timings(&live, &mut rows);
        self.picture_rows(
            thumbs::SlideList::Live,
            &mut rows,
            live.item.as_ref().and_then(|item| item.pictured.as_deref()),
        );
        crate::docking::sync(&self.live_slides, rows);
        model.set_slides(ModelRc::from(self.live_slides.clone()));
        model.set_current(row_of(live.index));
        model.set_title(
            live.item
                .as_ref()
                .map_or_else(SharedString::new, |item| item.title.as_str().into()),
        );
        model.set_position(slide_position(&self.text, live.index, live.slides.len()).into());
        model.set_warning(fonts_warning(&self.text, live.item.as_ref()).into());
        model.set_blanked(live.blank.is_some());
        self.show_output_shown(live.blank);
        model.set_alert(live.alert.clone().unwrap_or_default().into());
        self.show_alert_on_air(&live);
        self.show_playing(&live);
        self.show_loop_bar(
            false,
            live.looping,
            live.item.as_ref(),
            live.media.is_some(),
        );
        model.set_advance_text(
            live.advance
                .map_or_else(String::new, |advance| {
                    let seconds = format!("{}", (advance.seconds * 10.0).round() / 10.0);
                    self.text.text_with(
                        if advance.looped {
                            "live-advance-looping"
                        } else {
                            "live-advance-on"
                        },
                        &[("seconds", &seconds)],
                    )
                })
                .into(),
        );
        {
            let mut view = self.view.borrow_mut();
            // Blanking from elsewhere (a shortcut, MCP) sets the mode too.
            if let Some(mode) = live.blank {
                view.blank_mode = mode;
            }
        }
        model.set_can_clear(live.item.is_some() || !live.slides.is_empty());
        // A slide's builds are stepped through like slides.
        model.set_can_previous(live.index.is_some_and(|index| index > 0) || live.build > 0);
        model.set_can_next(
            live.index
                .is_some_and(|index| index + 1 < live.slides.len())
                || live.build < live.builds,
        );
        // What shows as it is has no theme to name (but a show in its own
        // app is named).
        let theme = live
            .item
            .as_ref()
            .filter(|item| !item.without_theme || item.shown_in.is_some())
            .map(|item| match &item.shown_in {
                // The app's own show is on the screens, not Opal's theme.
                Some(app) => self.text.text_with("status-shown-in", &[("app", app)]),
                None => self.theme_status(item.theme.as_deref()),
            });
        self.status.borrow_mut().theme = theme;
        self.view.borrow_mut().live = Some(live);
        self.show_blank();
        self.show_status_bar();
    }

    fn show_layout_state(&self, state: &LayoutState) {
        self.show_locked(state.locked);
        if let Ok(layout) = serde_json::from_value::<Layout>(state.tree.clone()) {
            self.show_layout(layout);
        }
    }

    fn show_layout(&self, layout: Layout) {
        self.view.borrow_mut().layout = layout.clone();
        self.saved.borrow_mut().changed(layout.clone());
        self.dock.show_layout(layout);
    }

    async fn refresh_outputs(&self) {
        let Ok(outputs) = self.core.output_list().await else {
            return;
        };
        self.show_output_list(outputs).await;
    }

    /// Like [`Self::refresh_outputs`], but leaves the window alone when the
    /// outputs and screens are as last shown: for the regular look at the
    /// screens, so a still window is not redrawn every time.
    async fn refresh_outputs_if_changed(&self) {
        let Ok(outputs) = self.core.output_list().await else {
            return;
        };
        if self.view.borrow().outputs.as_ref() == Some(&outputs) {
            return;
        }
        self.show_output_list(outputs).await;
    }

    async fn show_output_list(&self, outputs: OutputList) {
        let text = &self.text;
        let mut screens = vec![text.text("live-screen-window")];
        let mut choices = Vec::new();
        for monitor in &outputs.monitors {
            screens.push(screen_name(text, monitor));
            choices.push(monitor.index);
        }
        let main = outputs.outputs.first();
        let selected = main
            .and_then(|main| main.monitor)
            .and_then(|monitor| choices.iter().position(|index| *index == monitor))
            .map_or(0, |position| position + 1);
        let status = match main.map(|main| &main.state) {
            Some(OutputState::MonitorLost) => text.text("live-output-lost"),
            Some(OutputState::Failed { problem }) => {
                text.text_with("live-output-failed", &[("problem", problem)])
            }
            _ => String::new(),
        };
        let model = self.window.global::<LiveModel<'_>>();
        // Replacing the model resets the combo box, so only do it when the
        // list itself changed.
        let current: Vec<String> = slint::Model::iter(&model.get_screens())
            .map(|s| s.to_string())
            .collect();
        if current != screens {
            model.set_screens(strings(screens));
        }
        model.set_screen_index(i32::try_from(selected).unwrap_or(0));
        model.set_output_status(status.into());
        self.show_screens(&outputs);
        let (boxes, aspect) = monitor_map(&outputs.monitors, main.and_then(|m| m.monitor));
        model.set_monitor_map(ModelRc::new(VecModel::from(boxes)));
        model.set_monitor_aspect(aspect);
        // Where video and sound play.
        let settings = self.core.ask(opal_api::GetSettings {}).await.ok();
        let chosen = settings
            .as_ref()
            .and_then(|settings| settings.sound_output.clone());
        let preview = settings.and_then(|settings| settings.preview_sound_output);
        self.media.borrow_mut().preview_sound.clone_from(&preview);
        let mut sounds = vec![text.text("live-sound-default")];
        sounds.extend(outputs.sound_outputs.iter().cloned());
        let sound_index = chosen
            .as_ref()
            .and_then(|name| outputs.sound_outputs.iter().position(|o| o == name))
            .map_or(0, |position| position + 1);
        let current: Vec<String> = slint::Model::iter(&model.get_sounds())
            .map(|s| s.to_string())
            .collect();
        if current != sounds {
            model.set_sounds(strings(sounds));
        }
        model.set_sound_index(i32::try_from(sound_index).unwrap_or(0));
        self.show_sound_status(
            chosen.as_deref(),
            preview.as_deref(),
            &outputs.sound_outputs,
        );
        self.view
            .borrow_mut()
            .sound_choices
            .clone_from(&outputs.sound_outputs);
        let where_shown = match main.map(|main| (&main.state, main.monitor)) {
            Some((OutputState::MonitorLost, _)) => Some((text.text("status-output-lost"), true)),
            Some((OutputState::Failed { .. }, _)) => {
                Some((text.text("status-output-failed"), true))
            }
            Some((_, Some(monitor))) => {
                outputs
                    .monitors
                    .iter()
                    .find(|m| m.index == monitor)
                    .map(|m| {
                        (
                            text.text_with(
                                "status-output-screen",
                                &[("screen", &screen_name(text, m))],
                            ),
                            false,
                        )
                    })
            }
            Some((_, None)) => Some((text.text("status-output-window"), false)),
            None => None,
        };
        self.status.borrow_mut().output = where_shown;
        self.show_status_bar();
        let mut view = self.view.borrow_mut();
        view.screen_choices = choices;
        view.outputs = Some(outputs);
    }

    /// Watches for the screens becoming known or changing: picks the layout
    /// saved for them and refreshes the list of monitors.
    fn watch_screens(&self) {
        let weak = self.this.clone();
        self.screen_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                opal_crash::guard(|| {
                    let Some(operator) = weak.upgrade() else {
                        return;
                    };
                    // Outputs never cover this window. Its moves are passed
                    // on as they happen; this catches the screen it opened
                    // on and any change that came without a move.
                    wgpu_bridge::follow_main_window(operator.window.window());
                    let screens = screen_arrangement(operator.window.window());
                    let known_before = operator.saved.borrow().screens_known();
                    let restore = operator.saved.borrow_mut().set_screens(screens);
                    if let Some(layout) = restore
                        && let Ok(tree) = serde_json::to_value(&layout)
                    {
                        operator.dispatch(RestoreLayout { tree }.into());
                    }
                    if !known_before && operator.saved.borrow().screens_known() {
                        operator.screen_timer.set_interval(SCREEN_CHECK);
                    }
                    if operator.saved.borrow().screens_known() {
                        let refresh = operator.rc();
                        spawn(async move { refresh.refresh_outputs_if_changed().await });
                    }
                });
            },
        );
    }

    // The palette -----------------------------------------------------------

    fn toggle_palette(&self) {
        if self.palette.borrow().is_open() {
            self.close_palette();
        } else {
            self.open_palette();
        }
    }

    fn open_palette(&self) {
        self.open_palette_scoped(None);
    }

    /// Opens the search, limited to one kind of item (`scope`, as
    /// `palette.open` takes it) or not. A limited search shows the kind as
    /// a chip before the field, lists that kind's items at once, and
    /// leaves out commands.
    fn open_palette_scoped(&self, scope: Option<&str>) {
        if self.setup_showing() {
            return;
        }
        {
            let mut palette = self.palette.borrow_mut();
            palette.stage = Stage::Commands;
            palette.scope = scope.map(str::to_owned);
        }
        let model = self.window.global::<PaletteModel<'_>>();
        model.set_text(SharedString::new());
        model.set_scope_label(scope.map_or_else(SharedString::new, |scope| {
            self.text.text(&format!("palette-scope-{scope}")).into()
        }));
        model.set_scope_kind(scope.map_or(-1, finder::scope_kind));
        model.set_open(true);
        self.show_commands("");
    }

    /// Backspace in the empty field, or the chip's ×: the search covers
    /// everything again.
    fn palette_scope_removed(&self) {
        if self.palette.borrow_mut().scope.take().is_none() {
            return;
        }
        let model = self.window.global::<PaletteModel<'_>>();
        model.set_scope_label(SharedString::new());
        model.set_scope_kind(-1);
        let typed = model.get_text().to_string();
        self.show_commands(&typed);
    }

    fn close_palette(&self) {
        {
            let mut palette = self.palette.borrow_mut();
            palette.stage = Stage::Closed;
            palette.waiting = None;
            palette.scope = None;
        }
        let model = self.window.global::<PaletteModel<'_>>();
        model.set_open(false);
        model.set_showing_result(false);
    }

    fn show_commands(&self, query: &str) {
        let model = self.window.global::<PaletteModel<'_>>();
        let scope = self.palette.borrow().scope.clone();
        model.set_placeholder(
            match scope {
                Some(scope) => self.text.text(&format!("palette-placeholder-{scope}")),
                None => self.text.text("palette-placeholder"),
            }
            .into(),
        );
        model.set_heading(SharedString::new());
        // No hint while choosing: the list says it all.
        model.set_hint(SharedString::new());
        model.set_hint_is_error(false);
        model.set_showing_result(false);
        // The list changes once, when the library has answered, so it
        // doesn't jump between commands alone and everything found.
        if !self.find_in_library_for(query.to_owned()) {
            self.show_found(query, None);
        }
    }

    /// The listed commands matching `query`, by title then alphabetically:
    /// their places in the palette's entries, and their rows.
    fn matching_commands(&self, query: &str) -> Vec<(usize, PaletteItem)> {
        let state = self.palette.borrow();
        // The commands for making plugins only in developer mode.
        let developer = self.app.borrow().general.developer_mode;
        let listed: Vec<usize> = (0..state.entries.len())
            .filter(|index| {
                let entry = &state.entries[*index];
                entry.listed
                    && (developer
                        || !opal_api::DEVELOPER_COMMANDS.contains(&entry.descriptor.meta().id))
            })
            .collect();
        let search: Vec<(&str, String)> = listed
            .iter()
            .map(|index| {
                let entry = &state.entries[*index];
                (
                    entry.title.as_str(),
                    palette::search_text(entry.descriptor.meta(), &entry.description),
                )
            })
            .collect();
        palette::find(query, search.iter().map(|(t, o)| (*t, o.as_str())))
            .into_iter()
            .map(|position| {
                let index = listed[position];
                let entry = &state.entries[index];
                (
                    index,
                    PaletteItem {
                        title: entry.title.as_str().into(),
                        icon: crate::icons::for_command(entry.descriptor.meta().id).into(),
                        description: entry.description.as_str().into(),
                        shortcut: entry.shortcut.as_str().into(),
                        kind: -1,
                        ..PaletteItem::default()
                    },
                )
            })
            .collect()
    }

    fn palette_edited(&self, typed: &str) {
        let asking = match &self.palette.borrow().stage {
            Stage::Commands => None,
            Stage::Asking(asking) => Some(asking.choices.is_some()),
            Stage::Closed | Stage::Result => return,
        };
        match asking {
            None => self.show_commands(typed),
            Some(true) => self.show_choices(typed),
            Some(false) => {
                // Clear an earlier "that isn't a number".
                let hint = self.current_hint();
                let model = self.window.global::<PaletteModel<'_>>();
                model.set_hint(hint.into());
                model.set_hint_is_error(false);
            }
        }
    }

    fn palette_accepted(&self) {
        let model = self.window.global::<PaletteModel<'_>>();
        let selected = usize::try_from(model.get_selected()).unwrap_or(0);
        let stage = std::mem::replace(&mut self.palette.borrow_mut().stage, Stage::Closed);
        match stage {
            Stage::Closed => {}
            Stage::Result => self.close_palette(),
            Stage::Commands => {
                self.palette.borrow_mut().stage = Stage::Commands;
                // The list doesn't show what was typed yet: wait for it.
                if self.palette_wait("add") {
                    return;
                }
                // A library item or passage goes in the service.
                if self.finder_act(selected, "add") {
                    return;
                }
                let chosen = {
                    let palette = self.palette.borrow();
                    match palette.rows.get(selected) {
                        Some(finder::Found::Command(index)) => {
                            Some(palette.entries[*index].clone())
                        }
                        _ => None,
                    }
                };
                if let Some(entry) = chosen {
                    self.palette.borrow_mut().stage = Stage::Closed;
                    if let Some(command) = &entry.plugin {
                        self.close_palette();
                        self.run_plugin_command(command);
                        return;
                    }
                    match entry.opens {
                        // A file picker or dialog, as from the menu.
                        Some(menu) => {
                            self.close_palette();
                            self.menu_chosen(menu);
                        }
                        None => self.palette_begin(entry),
                    }
                }
            }
            Stage::Asking(mut asking) => {
                let prompt = asking.entry.prompts[asking.step].clone();
                let answer = match &asking.choices {
                    Some(choices) => asking
                        .shown
                        .get(selected)
                        .and_then(|index| choices.get(*index))
                        .map(|(_, value)| value.clone())
                        .ok_or("palette-no-choices"),
                    None => palette::parse_typed(&prompt.ask, &model.get_text()),
                };
                match answer {
                    Ok(value) => {
                        asking.answers.push((prompt.field.clone(), value));
                        asking.step += 1;
                        self.palette_continue(asking);
                    }
                    Err(problem) => {
                        self.palette.borrow_mut().stage = Stage::Asking(asking);
                        model.set_hint(self.text.text(problem).into());
                        model.set_hint_is_error(true);
                    }
                }
            }
        }
    }

    /// Keeps `action` for when the list shows what was typed, if the
    /// library is still answering; `false` when it already does.
    fn palette_wait(&self, action: &str) -> bool {
        let mut palette = self.palette.borrow_mut();
        if palette.shown == palette.searches {
            return false;
        }
        palette.waiting = Some(action.to_owned());
        true
    }

    /// Does what Return asked for while the library was answering, now the
    /// list shows what was typed.
    pub(super) fn palette_waited(&self) {
        let Some(action) = self.palette.borrow_mut().waiting.take() else {
            return;
        };
        if action == "add" {
            self.palette_accepted();
        } else {
            let row = usize::try_from(self.window.global::<PaletteModel<'_>>().get_selected())
                .unwrap_or(0);
            self.finder_act(row, &action);
        }
    }

    fn palette_cancelled(&self) {
        let back = matches!(self.palette.borrow().stage, Stage::Asking(_));
        if back {
            self.open_palette();
        } else {
            self.close_palette();
        }
    }

    fn palette_begin_descriptor(&self, descriptor: &'static Descriptor) {
        let entry = self
            .palette
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.descriptor.meta().id == descriptor.meta().id)
            .cloned();
        if let Some(entry) = entry {
            self.palette_begin(entry);
        }
    }

    fn palette_begin(&self, entry: Entry) {
        self.palette_continue(Box::new(Asking {
            entry,
            step: 0,
            answers: Vec::new(),
            choices: None,
            shown: Vec::new(),
        }));
    }

    /// Asks for the next detail, or runs the command once it has them all.
    fn palette_continue(&self, mut asking: Box<Asking>) {
        let model = self.window.global::<PaletteModel<'_>>();
        model.set_text(SharedString::new());
        if asking.step >= asking.entry.prompts.len() {
            let descriptor = asking.entry.descriptor;
            let args = palette::arguments(std::mem::take(&mut asking.answers));
            if palette::shows_result(&asking.entry) {
                self.palette.borrow_mut().stage = Stage::Result;
                model.set_placeholder(SharedString::new());
                model.set_heading(
                    self.text
                        .text_with("palette-result", &[("command", &asking.entry.title)])
                        .into(),
                );
                model.set_items(ModelRc::default());
                model.set_hint(SharedString::new());
                model.set_hint_is_error(false);
            } else {
                self.close_palette();
            }
            self.run(descriptor, args, true);
            return;
        }

        let prompt = asking.entry.prompts[asking.step].clone();
        let detail = self.text.text(&prompt.label_id());
        model.set_heading(
            self.text
                .text_with(
                    "palette-asking",
                    &[("command", &asking.entry.title), ("detail", &detail)],
                )
                .into(),
        );
        model.set_placeholder(detail.as_str().into());
        let hint = palette::hint_id(&prompt.ask).map_or_else(String::new, |id| self.text.text(id));
        model.set_hint(hint.into());
        model.set_hint_is_error(false);
        model.set_items(ModelRc::default());
        if let Ask::Choose(choices, listed) = &prompt.ask {
            let source = *choices;
            let listed = listed.clone();
            // Lists known now are shown at once, so typing straight away
            // narrows them; others (slides, screens) are fetched first.
            if let Some(known) = self.known_choices(source, &listed) {
                asking.choices = Some(known);
                self.palette.borrow_mut().stage = Stage::Asking(asking);
                self.show_choices("");
                return;
            }
            asking.choices = Some(Vec::new());
            self.palette.borrow_mut().stage = Stage::Asking(asking);
            let operator = self.rc();
            spawn(async move {
                let choices = operator.load_choices(source, &listed).await;
                if let Stage::Asking(asking) = &mut operator.palette.borrow_mut().stage {
                    asking.choices = Some(choices);
                }
                // Keep what was typed while they loaded.
                let typed = operator.window.global::<PaletteModel<'_>>().get_text();
                operator.show_choices(&typed);
            });
        } else {
            asking.choices = None;
            self.palette.borrow_mut().stage = Stage::Asking(asking);
        }
    }

    fn show_choices(&self, query: &str) {
        let items = {
            let mut state = self.palette.borrow_mut();
            let Stage::Asking(asking) = &mut state.stage else {
                return;
            };
            let Some(choices) = &asking.choices else {
                return;
            };
            asking.shown =
                palette::filter(query, choices.iter().map(|(label, _)| (label.as_str(), "")));
            asking
                .shown
                .iter()
                .map(|index| PaletteItem {
                    title: choices[*index].0.as_str().into(),
                    icon: SharedString::new(),
                    description: SharedString::new(),
                    shortcut: SharedString::new(),
                    kind: -1,
                    ..PaletteItem::default()
                })
                .collect::<Vec<_>>()
        };
        let model = self.window.global::<PaletteModel<'_>>();
        model.set_items(ModelRc::new(VecModel::from(items)));
        model.set_selected(0);
    }

    fn current_hint(&self) -> String {
        match &self.palette.borrow().stage {
            Stage::Asking(asking) => palette::hint_id(&asking.entry.prompts[asking.step].ask)
                .map_or_else(String::new, |id| self.text.text(id)),
            _ => String::new(),
        }
    }

    /// Choices that need nothing from the core.
    fn known_choices(&self, source: Choices, listed: &[String]) -> Option<Vec<(String, Value)>> {
        let text = &self.text;
        Some(match source {
            Choices::Listed => listed
                .iter()
                .map(|value| (value.clone(), Value::from(value.as_str())))
                .collect(),
            Choices::YesNo => vec![
                (text.text("palette-choice-yes"), Value::Bool(true)),
                (text.text("palette-choice-no"), Value::Bool(false)),
            ],
            Choices::WindowEdges => palette::window_edges()
                .into_iter()
                .map(|(id, value)| (text.text(id), value))
                .collect(),
            Choices::Panels => panels::operator_panels()
                .into_iter()
                .map(|panel| {
                    (
                        text.text(&format!("docking-panel-{panel}")),
                        Value::from(panel.as_str()),
                    )
                })
                .collect(),
            _ => return None,
        })
    }

    async fn load_choices(&self, source: Choices, listed: &[String]) -> Vec<(String, Value)> {
        let text = &self.text;
        match source {
            Choices::Listed => listed
                .iter()
                .map(|value| (value.clone(), Value::from(value.as_str())))
                .collect(),
            Choices::YesNo => vec![
                (text.text("palette-choice-yes"), Value::Bool(true)),
                (text.text("palette-choice-no"), Value::Bool(false)),
            ],
            Choices::WindowEdges => palette::window_edges()
                .into_iter()
                .map(|(id, value)| (text.text(id), value))
                .collect(),
            Choices::Panels => panels::operator_panels()
                .into_iter()
                .map(|panel| {
                    (
                        text.text(&format!("docking-panel-{panel}")),
                        Value::from(panel.as_str()),
                    )
                })
                .collect(),
            Choices::Slides => self.core.live_state().await.map_or_else(
                |_| Vec::new(),
                |live| {
                    live.slides
                        .iter()
                        .enumerate()
                        .map(|(index, slide)| {
                            let first = slide.lines().next().unwrap_or_default();
                            let label = text.text_with(
                                "palette-choice-slide",
                                &[("number", &(index + 1).to_string()), ("text", first)],
                            );
                            (label, Value::from(index))
                        })
                        .collect()
                },
            ),
            Choices::SavedAlerts | Choices::NewOrSavedAlert => {
                let mut choices = Vec::new();
                if source == Choices::NewOrSavedAlert {
                    choices.push((text.text("palette-choice-new-alert"), Value::Null));
                }
                if let Ok(list) = self.core.ask(opal_api::ListAlerts {}).await {
                    choices.extend(
                        list.alerts
                            .into_iter()
                            .map(|alert| (alert.text, Value::from(alert.id))),
                    );
                }
                choices
            }
            Choices::LayoutPresets | Choices::OwnLayoutPresets => {
                let mut choices = Vec::new();
                if source == Choices::LayoutPresets {
                    choices.extend(opal_api::LayoutPreset::ALL.iter().map(|preset| {
                        (
                            text.text(presets::preset_title_id(*preset)),
                            Value::from(preset.name()),
                        )
                    }));
                }
                if let Ok(settings) = self.core.ask(opal_api::GetSettings {}).await {
                    choices.extend(
                        settings
                            .layout_presets
                            .saved
                            .into_iter()
                            .map(|saved| (saved.name.clone(), Value::from(saved.name))),
                    );
                }
                choices
            }
            Choices::Screens => {
                let mut choices = vec![(text.text("live-screen-window"), Value::Null)];
                if let Ok(outputs) = self.core.output_list().await {
                    choices.extend(
                        outputs.monitors.iter().map(|monitor| {
                            (screen_name(text, monitor), Value::from(monitor.index))
                        }),
                    );
                }
                choices
            }
        }
    }

    fn show_result(&self, title: &str, result: Result<QueryResponse, ApiError>) {
        let model = self.window.global::<PaletteModel<'_>>();
        if !matches!(self.palette.borrow().stage, Stage::Result) {
            // The palette was closed meanwhile; errors still matter.
            if let Err(error) = result {
                self.show_error(&error);
            }
            return;
        }
        match result {
            Ok(QueryResponse::TakeScreenshot(shot)) => {
                match decode_png(&shot.png) {
                    Some(image) => {
                        model.set_result_image(image);
                        model.set_has_result_image(true);
                        model.set_result_image_aspect(aspect_ratio(shot.width, shot.height));
                    }
                    None => model.set_has_result_image(false),
                }
                model.set_result_text(format!("{} × {}", shot.width, shot.height).into());
            }
            Ok(other) => {
                model.set_has_result_image(false);
                let pretty = serde_json::to_string_pretty(&other).unwrap_or_default();
                model.set_result_text(pretty.into());
            }
            Err(error) => {
                model.set_has_result_image(false);
                model.set_result_text(SharedString::new());
                model.set_hint(text::error(&self.text, &error).into());
                model.set_hint_is_error(true);
            }
        }
        let _ = title;
        model.set_showing_result(true);
    }
}

#[derive(Default)]
struct PaletteState {
    entries: Vec<Entry>,
    stage: Stage,
    /// What each row of the search is: a group's heading, a library item,
    /// a passage or a command.
    rows: Vec<finder::Found>,
    /// Goes up with each search of the library, so a slow answer to an
    /// older one is dropped.
    searches: u64,
    /// The search the list shows. Behind `searches` while the library is
    /// still answering.
    shown: u64,
    /// Return pressed while the library was answering: what to do to the
    /// chosen row once the list shows what was typed ("add", "preview" or
    /// "live").
    waiting: Option<String>,
    /// The kind of item the search is limited to (`palette.open`'s
    /// scope), shown as a chip; `None` for everything.
    scope: Option<String>,
}

impl PaletteState {
    fn is_open(&self) -> bool {
        !matches!(self.stage, Stage::Closed)
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Closed,
    Commands,
    Asking(Box<Asking>),
    Result,
}

struct Asking {
    entry: Entry,
    step: usize,
    answers: Vec<(String, Value)>,
    /// The choices for this step, once loaded: `None` when typing.
    choices: Option<Vec<(String, Value)>>,
    /// The choices showing, as positions in `choices`.
    shown: Vec<usize>,
}

/// Runs `future` on the event loop. A panic in it stops it there and
/// shows what went wrong, rather than stopping Opal.
fn spawn(future: impl std::future::Future<Output = ()> + 'static) {
    if let Err(error) = slint::spawn_local(opal_crash::guard_future(future)) {
        eprintln!("[opal-ui] could not run a task on the event loop: {error}");
    }
}

/// `text` broken into lines of `width` characters at most (a longer word
/// has a line to itself), keeping its own line breaks: for a tooltip,
/// which doesn't wrap.
pub(super) fn wrapped(text: &str, width: usize) -> String {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// Notes on one line, for a row with room for no more: each run of
/// line breaks and spaces becomes one space.
/// The width of the Preview and Live pictures on a screen of `scale`
/// pixels a point.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to a picture's width"
)]
fn monitor_width(scale: f32) -> u32 {
    let scale = if scale.is_finite() { scale } else { 1.0 };
    (960.0 * scale).round().clamp(960.0, 1920.0) as u32
}

/// Slide `index`'s notes with their formatting, when they have any.
fn styled_notes(
    notes: &[String],
    marks: &[Vec<opal_api::TextMark>],
    index: usize,
) -> Option<slint::StyledText> {
    let marks = marks.get(index).filter(|marks| !marks.is_empty())?;
    slint::StyledText::from_markdown(&notes_markdown(notes.get(index)?, marks)).ok()
}

/// `notes` as markdown, with `marks` (counted in characters) as bold,
/// italic, underlined and struck through words. Everything else shows as
/// written: a line's indent is kept, and "1." or "-" starts no list.
fn notes_markdown(notes: &str, marks: &[opal_api::TextMark]) -> String {
    let chars: Vec<char> = notes.chars().collect();
    let piece = |from: usize, to: usize| -> String {
        let raw: String = chars[from.min(chars.len())..to.min(chars.len())]
            .iter()
            .collect();
        let mut out = String::new();
        for (n, line) in raw.split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            // Markdown drops spaces that start a line; these stay.
            let words = line.trim_start_matches(' ');
            let indent = line.len() - words.len();
            let starts_line = n > 0 || from == 0 || chars.get(from - 1) == Some(&'\n');
            if starts_line {
                out.push_str(&"\u{a0}".repeat(indent));
                out.push_str(&bible::escape(words));
            } else {
                out.push_str(&bible::escape(line));
            }
        }
        out
    };
    let mut out = String::new();
    let mut at = 0;
    for mark in marks {
        // The marks go round words, not the spaces beside them.
        let (mut start, mut end) = (mark.start.max(at), mark.end.min(chars.len()));
        while start < end && chars[start].is_whitespace() {
            start += 1;
        }
        while end > start && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        if start >= end {
            continue;
        }
        out.push_str(&piece(at, start));
        // Marks that meet stay apart, so "**a***b*" can't be misread.
        if start == at && at > 0 && !out.ends_with(char::is_whitespace) {
            out.push('\u{200b}');
        }
        let (mut open, mut close) = (String::new(), String::new());
        for (on, before, after) in [
            (mark.underline, "<u>", "</u>"),
            (mark.strike, "~~", "~~"),
            (mark.bold, "**", "**"),
            (mark.italic, "*", "*"),
        ] {
            if on {
                open.push_str(before);
                close.insert_str(0, after);
            }
        }
        // A mark over several lines closes and opens again on each.
        let lines: Vec<String> = piece(start, end)
            .split('\n')
            .map(|line| {
                if line.trim().is_empty() {
                    line.to_owned()
                } else {
                    format!("{open}{line}{close}")
                }
            })
            .collect();
        out.push_str(&lines.join("\n"));
        at = end;
    }
    out.push_str(&piece(at, chars.len()));
    out
}

pub(super) fn one_line(notes: &str) -> String {
    notes.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a slide list names the section a slide starts: its label, a song's
/// cover slide, or its type and number ("Verse 2").
/// A slide's label at the left of a slide list: its own (where a
/// passage's slide starts, `3:16`), its section's key on each of the
/// section's slides (`V1`, `C1`), or its number. `section` is the section
/// the slide at `index` is in.
/// A slide's row for the slide lists: its index, or -1 for none.
fn row_of(index: Option<usize>) -> i32 {
    index
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or(-1)
}

/// Raised or lowered words in the slide lists, light and dark: a little
/// quieter than the words around them.
pub(super) const RAISED_LIGHT: &str = "#6E6E6E";
pub(super) const RAISED_DARK: &str = "#ADADAD";

/// `text` as markdown with its raised `parts` (characters, end exclusive)
/// in `colour`, its lines on lines of their own.
fn raised_markdown(text: &str, parts: &[[usize; 2]], colour: &str) -> String {
    raised_markdown_joined(text, parts, colour, "\n")
}

/// [`raised_markdown`] with its lines joined by `joiner` (" / " for one
/// line).
pub(super) fn raised_markdown_joined(
    text: &str,
    parts: &[[usize; 2]],
    colour: &str,
    joiner: &str,
) -> String {
    use std::fmt::Write as _;
    let chars: Vec<char> = text.chars().collect();
    let piece = |from: usize, to: usize| -> String {
        let raw: String = chars[from.min(chars.len())..to.min(chars.len())]
            .iter()
            .collect();
        bible::escape(&raw).replace('\n', joiner)
    };
    let mut out = String::new();
    let mut at = 0;
    for &[start, end] in parts {
        if start < at || end <= start {
            continue;
        }
        out.push_str(&piece(at, start));
        let _ = write!(out, "<font color=\"{colour}\">{}</font>", piece(start, end));
        at = end;
    }
    out.push_str(&piece(at, chars.len()));
    out
}

/// Which shade of its colour a section's row header has, from the number
/// in its key ("V3" is the third): 0 for the first (and for a section with
/// no number), then four more in turn, so sections of one type next to
/// each other can be told apart.
fn section_shade(key: &str) -> i32 {
    let digits: String = key.chars().filter(char::is_ascii_digit).collect();
    digits
        .parse::<i32>()
        .map_or(0, |number| (number - 1).rem_euclid(5))
}

fn slide_tag(section: Option<&opal_api::LiveSection>, index: usize) -> String {
    let Some(section) = section else {
        return (index + 1).to_string();
    };
    section
        .tags
        .get(index - section.start)
        .filter(|tag| !tag.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if section.key.is_empty() {
                (index + 1).to_string()
            } else {
                section.key.clone()
            }
        })
}

fn section_heading(
    text: &opal_i18n::Localiser,
    names: &crate::editing::sheet::Names,
    section: &opal_api::LiveSection,
) -> String {
    if section.id == opal_model::cover::SECTION {
        return text.text("live-section-cover");
    }
    section.label.clone().unwrap_or_else(|| {
        crate::editing::sheet::default_heading(names, &section.kind, &section.id)
    })
}

fn strings(items: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

/// The monitors as they are arranged, as fractions of the box around them
/// all, with the one the main output is on chosen; and that box's width
/// over its height.
fn monitor_map(monitors: &[opal_api::Monitor], main: Option<usize>) -> (Vec<MonitorBox>, f32) {
    // As the system arranges them (points on macOS), so a Retina screen's
    // pixels don't reach into its neighbour.
    let areas: Vec<opal_api::ScreenArea> = monitors.iter().map(opal_api::Monitor::area).collect();
    if areas.is_empty() {
        return (Vec::new(), 1.0);
    }
    let left = areas.iter().map(|a| a.x).fold(f64::INFINITY, f64::min);
    let top = areas.iter().map(|a| a.y).fold(f64::INFINITY, f64::min);
    let right = areas
        .iter()
        .map(|a| a.x + a.width)
        .fold(f64::NEG_INFINITY, f64::max);
    let bottom = areas
        .iter()
        .map(|a| a.y + a.height)
        .fold(f64::NEG_INFINITY, f64::max);
    let (width, height) = ((right - left).max(1.0), (bottom - top).max(1.0));
    #[allow(clippy::cast_possible_truncation, reason = "fractions for drawing")]
    let boxes = monitors
        .iter()
        .zip(&areas)
        .map(|(m, a)| MonitorBox {
            x: ((a.x - left) / width) as f32,
            y: ((a.y - top) / height) as f32,
            width: (a.width / width) as f32,
            height: (a.height / height) as f32,
            number: (m.index + 1).to_string().into(),
            chosen: main == Some(m.index),
        })
        .collect();
    #[allow(clippy::cast_possible_truncation, reason = "a shape to draw")]
    (boxes, (width / height) as f32)
}

fn screen_name(text: &Localiser, monitor: &opal_api::Monitor) -> String {
    let number = (monitor.index + 1).to_string();
    let (width, height) = (monitor.width.to_string(), monitor.height.to_string());
    let name = match &monitor.name {
        Some(name) => text.text_with(
            "live-screen-monitor",
            &[
                ("index", &number),
                ("name", name),
                ("width", &width),
                ("height", &height),
            ],
        ),
        None => text.text_with(
            "live-screen-monitor-unnamed",
            &[("index", &number), ("width", &width), ("height", &height)],
        ),
    };
    if monitor.primary {
        text.text_with("live-screen-primary", &[("screen", &name)])
    } else {
        name
    }
}

/// The command a dock operation stands for.
#[must_use]
pub fn layout_command(op: LayoutOp) -> Command {
    let panel = |panel: &opal_docking::PanelId| PanelId::new(panel.as_str());
    let edge = |edge: Edge| match edge {
        Edge::Left => DockEdge::Left,
        Edge::Right => DockEdge::Right,
        Edge::Top => DockEdge::Top,
        Edge::Bottom => DockEdge::Bottom,
    };
    match op {
        LayoutOp::MovePanel { panel: id, target } => MovePanel {
            panel: panel(&id),
            target: match target {
                DropTarget::Tabs { group, index } => DockTarget::Tabs {
                    group: group.raw(),
                    index,
                },
                DropTarget::Split { group, edge: e } => DockTarget::Split {
                    group: group.raw(),
                    edge: edge(e),
                },
                DropTarget::Window { edge: e } => DockTarget::Window { edge: edge(e) },
            },
        }
        .into(),
        LayoutOp::ClosePanel { panel: id } => ClosePanel { panel: panel(&id) }.into(),
        LayoutOp::ReopenPanel { panel: id } | LayoutOp::ActivatePanel { panel: id } => {
            ShowPanel { panel: panel(&id) }.into()
        }
        LayoutOp::ResizeSplitter {
            split,
            handle,
            position,
        } => ResizeSplit {
            split: split.raw(),
            handle,
            position,
        }
        .into(),
        LayoutOp::Reset => ResetLayout {}.into(),
    }
}

/// Width over height, for keeping pictures in shape.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a ratio of screen sizes fits in f32"
)]
fn aspect_ratio(width: u32, height: u32) -> f32 {
    (f64::from(width) / f64::from(height.max(1))) as f32
}

fn decode_png(bytes: &[u8]) -> Option<slint::Image> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &pixels[..info.buffer_size()],
        info.width,
        info.height,
    );
    Some(slint::Image::from_rgba8(buffer))
}

/// Types `text` into `window`, a line at a time with Return between.
fn dev_type_in(window: &slint::Window, text: &str) {
    use slint::platform::WindowEvent;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            let enter = slint::SharedString::from(slint::platform::Key::Return);
            window.dispatch_event(WindowEvent::KeyPressed {
                text: enter.clone(),
            });
            window.dispatch_event(WindowEvent::KeyReleased { text: enter });
        }
        for c in line.chars() {
            let text = slint::SharedString::from(c.to_string());
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        }
    }
}

/// Puts the app icon in colour in `window`'s taskbar button (Windows). Its
/// title bar has the plain one-colour icon, which reads better that small
/// but would vanish on a taskbar of the other shade. The system makes the
/// window just after it is shown, so this tries again until it is there.
pub(crate) fn colour_taskbar_icon<C: slint::ComponentHandle + 'static>(window: &C) {
    /// How often, and how many times, to look for the system's window.
    const WAIT: Duration = Duration::from_millis(16);
    const TRIES: u32 = 120;
    thread_local! {
        static ICON: Option<(Vec<u8>, u32, u32)> = opal_render::theme::decode_image(
            include_bytes!("../../../packaging/icons/opal-presenter-256.png"),
        )
        .map(|image| (image.data.data().to_vec(), image.width, image.height));
    }
    fn set(window: &slint::Window) -> bool {
        ICON.with(|icon| {
            icon.as_ref().is_none_or(|(pixels, width, height)| {
                wgpu_bridge::set_taskbar_icon(window, pixels, *width, *height)
            })
        })
    }
    fn retry<C: slint::ComponentHandle + 'static>(weak: slint::Weak<C>, tries: u32) {
        slint::Timer::single_shot(WAIT, move || {
            if let Some(window) = weak.upgrade()
                && !set(window.window())
                && tries < TRIES
            {
                retry(weak, tries + 1);
            }
        });
    }
    if !set(window.window()) {
        retry(window.as_weak(), 1);
    }
}

/// The `select-all:` screenshot moment: asks library tab `tab`'s table for
/// the keyboard until it has it (the panel is made a little after the
/// window opens), then presses Command/Ctrl+A. With no tab, only the keys
/// are pressed, after six seconds.
fn dev_select_all(weak: Weak<Operator>, tab: Option<i32>, tries: u32) {
    let delay = if tab.is_none() { 6000 } else { 250 };
    slint::Timer::single_shot(Duration::from_millis(delay), move || {
        opal_crash::guard(|| {
            let Some(operator) = weak.upgrade() else {
                return;
            };
            let model = operator.window.global::<crate::LibraryModel<'_>>();
            if let Some(tab) = tab
                && model.get_keys_tab() != tab
            {
                if tries < 40 {
                    model.set_focus_tab(tab);
                    model.set_focus_requests(model.get_focus_requests().wrapping_add(1));
                    dev_select_all(weak.clone(), Some(tab), tries + 1);
                }
                return;
            }
            operator.send_edit_key("a", false);
        });
    });
}

/// Which slide an item is on of how many, for beside its title: "4 of
/// 166", or "166 slides" before one is chosen. Nothing for an item of one
/// slide, where it says nothing its list doesn't.
/// Marks the rows of slides that move on by themselves with how long each
/// stays: "8s" under a minute (a part of a second as "4.5s"), "1:05" from
/// one.
/// Takes the speaker notes off `rows` unless they are `shown`, leaving a
/// mark on each slide that has some: without notes a presentation's
/// slides sit in a grid.
pub(crate) fn hide_notes(rows: &mut [SlideRow], shown: bool) {
    if shown {
        return;
    }
    for row in rows {
        row.notes_hidden = !row.notes.is_empty();
        // Kept for the mark's tooltip.
        row.hidden_notes = std::mem::take(&mut row.notes);
        row.hidden_formatted = row.notes_formatted;
        row.noted = false;
        row.notes_formatted = false;
    }
}

/// What the button that shows and hides speaker notes is called.
pub(crate) fn notes_text(text: &Localiser, on: bool) -> String {
    text.text(if on {
        "slides-notes-on"
    } else {
        "slides-notes-off"
    })
}

pub(crate) fn slide_timings(
    text: &opal_i18n::Localiser,
    rows: &mut [SlideRow],
    timings: &[Option<f64>],
) {
    for (row, seconds) in rows.iter_mut().zip(timings) {
        let Some(seconds) = seconds.filter(|seconds| seconds.is_finite() && *seconds >= 0.0) else {
            continue;
        };
        let stays = slide_timing(seconds);
        row.timing_tip = text
            .text_with("slide-timing-tip", &[("time", &stays)])
            .into();
        row.timing = stays.into();
    }
}

/// How long a timed slide stays, as its mark says it.
fn slide_timing(seconds: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a slide's time: not negative, and far below what fits"
    )]
    let tenths = (seconds * 10.0).round().min(1e9) as u64;
    if tenths >= 600 {
        let whole = (tenths + 5) / 10;
        format!("{}:{:02}", whole / 60, whole % 60)
    } else if tenths.is_multiple_of(10) {
        format!("{}s", tenths / 10)
    } else {
        format!("{}.{}s", tenths / 10, tenths % 10)
    }
}

fn slide_position(text: &opal_i18n::Localiser, index: Option<usize>, slides: usize) -> String {
    if slides < 2 {
        return String::new();
    }
    let count = slides.to_string();
    match index.filter(|index| *index < slides) {
        Some(index) => text.text_with(
            "slides-position",
            &[("slide", &(index + 1).to_string()), ("slides", &count)],
        ),
        None => text.text_with("slides-count", &[("count", &count)]),
    }
}

/// What to say of an item with fonts nothing here has; nothing for any
/// other.
fn fonts_warning(text: &opal_i18n::Localiser, item: Option<&opal_api::LiveItem>) -> String {
    match item.map(|item| item.fonts_missing.as_slice()) {
        Some(fonts) if !fonts.is_empty() => {
            text.text_with("live-fonts-missing", &[("fonts", &fonts.join(", "))])
        }
        _ => String::new(),
    }
}

/// How slide `index` of a presentation Opal draws is marked: 1 when an
/// app's picture of it shows instead, 2 when it shows without something
/// Opal doesn't draw, 0 when it is drawn in full.
fn slide_mark(item: &opal_api::LiveItem, index: usize) -> i32 {
    if item.stand_ins.contains(&index) {
        1
    } else if item
        .undrawn
        .get(index)
        .is_some_and(|things| !things.is_empty())
    {
        2
    } else {
        0
    }
}

/// What to say of a marked slide (see [`slide_mark`]): what it has that
/// Opal doesn't draw, and whether a picture stands in for it.
fn slide_mark_tip(text: &opal_i18n::Localiser, item: &opal_api::LiveItem, index: usize) -> String {
    let mark = slide_mark(item, index);
    if mark == 0 {
        return String::new();
    }
    let mut things: Vec<String> = Vec::new();
    for thing in item.undrawn.get(index).into_iter().flatten() {
        let name = text.text(match thing.as_str() {
            "chart" => "presentation-undrawn-chart",
            "diagram" => "presentation-undrawn-diagram",
            "object" => "presentation-undrawn-object",
            "picture" => "presentation-undrawn-picture",
            "linked media" => "presentation-undrawn-linked",
            "online video" => "presentation-undrawn-online",
            "MIDI sound" => "presentation-undrawn-midi",
            "pattern fill" => "presentation-undrawn-pattern",
            "effects" => "presentation-undrawn-effects",
            "3D" => "presentation-undrawn-3d",
            "table style" => "presentation-undrawn-table-style",
            _ => "presentation-undrawn-shape",
        });
        if !things.contains(&name) {
            things.push(name);
        }
    }
    let key = if mark == 1 {
        "live-slide-stand-in"
    } else {
        "live-slide-undrawn"
    };
    text.text_with(key, &[("things", &things.join(", "))])
}

#[cfg(test)]
mod tests {
    use super::{monitor_map, notes_markdown, styled_notes};

    #[test]
    fn monitor_pictures_are_sharp_on_dense_screens() {
        assert_eq!(super::monitor_width(1.0), 960);
        assert_eq!(super::monitor_width(1.5), 1440);
        assert_eq!(super::monitor_width(2.0), 1920);
        assert_eq!(super::monitor_width(3.0), 1920);
        assert_eq!(super::monitor_width(f32::NAN), 960);
    }

    #[test]
    fn notes_keep_their_formatting_as_markdown() {
        let mark = |start, end| opal_api::TextMark {
            start,
            end,
            ..opal_api::TextMark::default()
        };
        let notes = "Read slowly now\n  1. One *star*";
        let marks = [
            opal_api::TextMark {
                bold: true,
                ..mark(5, 9)
            },
            opal_api::TextMark {
                italic: true,
                ..mark(9, 12)
            },
            opal_api::TextMark {
                underline: true,
                strike: true,
                ..mark(21, 24)
            },
        ];
        let markdown = notes_markdown(notes, &marks);
        assert_eq!(
            markdown,
            "Read **slow**\u{200b}*ly* now\n\u{a0}\u{a0}1\\. <u>~~One~~</u> \\*star\\*"
        );
        assert!(slint::StyledText::from_markdown(&markdown).is_ok());
        // Notes without formatting stay plain text.
        assert!(styled_notes(&[notes.to_owned()], &[Vec::new()], 0).is_none());
        assert!(styled_notes(&[notes.to_owned()], &[marks.to_vec()], 0).is_some());
    }

    #[test]
    fn notes_wrap_for_a_tooltip_and_join_for_a_row() {
        assert_eq!(
            super::wrapped("Welcome everyone, and mention the picnic\n\nPray", 20),
            "Welcome everyone,\nand mention the\npicnic\n\nPray"
        );
        assert_eq!(
            super::wrapped("Supercalifragilistic word", 5),
            "Supercalifragilistic\nword"
        );
        assert_eq!(super::wrapped("", 20), "");
        assert_eq!(
            super::one_line(" Welcome\n\n everyone  \n"),
            "Welcome everyone"
        );
    }

    #[test]
    fn raised_words_are_coloured_and_the_rest_kept_as_written() {
        let text = "15 Fifteen.\n16 Sixteen!";
        assert_eq!(
            super::raised_markdown_joined(text, &[[0, 2], [12, 14]], "#777777", " / "),
            "<font color=\"#777777\">15</font> Fifteen\\. / <font color=\"#777777\">16</font> Sixteen\\!"
        );
        // Parts out of order or past the end are left as plain words.
        assert_eq!(
            super::raised_markdown_joined("ab", &[[1, 9], [0, 1]], "#000000", "\n"),
            "a<font color=\"#000000\">b</font>"
        );
    }

    fn monitor(index: usize, x: i32, width: u32) -> opal_api::Monitor {
        opal_api::Monitor {
            index,
            name: None,
            width,
            height: 1080,
            x,
            y: 0,
            refresh_hz: None,
            primary: index == 0,
            arranged: None,
        }
    }

    #[test]
    fn monitors_are_mapped_as_they_are_arranged() {
        // A laptop screen with a projector to its right.
        let (boxes, aspect) = monitor_map(&[monitor(0, 0, 1920), monitor(1, 1920, 1920)], Some(1));
        assert!((aspect - 3840.0 / 1080.0).abs() < 1e-4);
        assert!((boxes[1].x - 0.5).abs() < 1e-6);
        assert!((boxes[1].width - 0.5).abs() < 1e-6);
        assert_eq!(boxes[1].number, "2");
        assert!(boxes[1].chosen && !boxes[0].chosen);
        // One to the left, at negative coordinates, still starts at 0.
        let (boxes, _) = monitor_map(&[monitor(0, 0, 1920), monitor(1, -1280, 1280)], None);
        assert!(boxes[1].x.abs() < 1e-6);
        assert!(boxes.iter().all(|b| !b.chosen));
    }
}
