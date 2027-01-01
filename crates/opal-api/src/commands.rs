//! Every command and query Opal understands.
//!
//! This is the one place a command is declared. Doc comments here become the
//! descriptions in the JSON Schemas that MCP clients see, so write them for an
//! assistant reading the schema. Titles and descriptions shown to people live
//! in `i18n/en-AU/commands.ftl`.
//!
//! Ids are `area.action` in `snake_case` and are never renamed once released.

use crate::macros::define_api;
use crate::{SlideGroup, SlideScope, ThemeGroup};
use std::collections::BTreeMap;

use crate::LibraryView;
use crate::{
    AlertList, AlertPosition, Appearance, ArrangementChoice, ArrangementDifferences, BibleBooks,
    BibleCatalogue, BibleFileInfo, BibleList, BibleSearchResults, BibleUsage, BlankMode, BookNames,
    CcliUsage, ChordNotation, CommandList, ConflictAction, ConflictList, CopyrightSeparator,
    CrashReports, DockTarget, Duplicates, EditorSplit, EditorState, EndOfItem, EntryLoop,
    EntrySlides, FieldFilter, FileDetails, FolderList, FolderTab, ItemDetails, ItemFromFile,
    ItemPreview, ItemTheme, ItemVersion, ItemVersions, Keying, LanguageModelStatus, LayoutState,
    LibraryComparison, LibraryList, LibraryState, LibraryStats, LibraryTab, LiveState, McpAccess,
    MediaAction, MissingFonts, NdiFrameRate, NdiPage, NdiResolution, NdiStatus, ObsMoment,
    ObsState, OrderPreview, OutputId, OutputList, OutputRegion, PackContents, PackItemChoice,
    PackStyleChoice, PanelId, PassageStatus, PassageText, PresentationApps, PresentationFonts,
    PreviewState, PrintOptions, ReferenceSeparators, RestrictedFonts, Scope, Screenshot,
    SearchResults, SearchSort, ServiceDay, ServiceState, Settings, SettingsImport, SharedChanges,
    SharedField, SharedValues, SlideFollow, SongDraft, SongMatches, SoundRole, SpellingLanguages,
    TagList, ThemeBackground, ThemeLevel, ThemeUsage, Thumbnail, Tour, UpdateCheck, VerseBrackets,
    VerseLayout, VersionComparison,
};
use crate::{
    DownloadedPlugin, PluginCheck, PluginList, PluginLog, PluginUpdates, PluginValidation,
};

define_api! {
    commands {
        /// Shows the next slide. Does nothing on the last slide.
        NextSlide {
            id: "live.next_slide",
            fluent: "command-live-next-slide",
            scope: Control,
            undoable: false,
            shortcuts: ["Down", "PageDown", "Right"],
            args: {},
        }

        /// Shows the previous slide. Does nothing on the first slide.
        PreviousSlide {
            id: "live.previous_slide",
            fluent: "command-live-previous-slide",
            scope: Control,
            undoable: false,
            shortcuts: ["Up", "PageUp", "Left"],
            args: {},
        }

        /// Shows the slide at a zero-based index.
        GoToSlide {
            id: "live.go_to_slide",
            fluent: "command-live-go-to-slide",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The zero-based index of the slide to show.
                index: usize,
            },
        }

        /// Shows the first slide of a section of the loaded item, by its
        /// jump key (`live.state` lists each section's): `V1` for verse 1,
        /// `C` for the chorus. A letter alone (`V`) is the next section of
        /// that type, and a number alone (`2`) the verse with that number.
        /// Letters are V verse, C chorus, P pre-chorus, R bridge, I intro,
        /// E ending, T tag, N instrumental and O other. From the live
        /// slide, the next match is chosen, going round to the start.
        GoToSection {
            id: "live.go_to_section",
            fluent: "command-live-go-to-section",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The jump key, such as `V1`, `C` or `2`; any case.
                key: String,
            },
        }

        /// Moves to the next live slide by itself every so many seconds,
        /// for announcement loops and the like; after the last slide it
        /// starts again or stops. It pauses while blanked and stops when
        /// other slides are loaded. Moving by hand restarts the count. Null
        /// seconds stops it.
        SetAdvance {
            id: "live.set_advance",
            fluent: "command-live-set-advance",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Seconds on each slide (0.5 to 3600), or null to stop.
                #[schemars(required, extend("type" = ["number", "null"]))]
                seconds: Option<f64>,
                /// Start again from the first slide after the last.
                #[serde(default)]
                looped: bool,
            },
        }

        /// Controls the live loop: `play`, `pause`, `restart` (the first
        /// slide of the first round), `stop` (it stays on the slide showing
        /// and moves on no more), or `repeat` with `on`: going round again
        /// after its last item, or stopping on it, for this showing only
        /// (the loop's own rounds are kept).
        ControlLoop {
            id: "live.control_loop",
            fluent: "command-live-control-loop",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to do.
                action: crate::LoopAction,
                /// With `repeat`: on or off.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Starts or stops the live presentation's slides moving on by
        /// themselves after the times its file sets, until another item
        /// goes live. Without `on`, it changes to the other. Turning it
        /// on gives the live slide its whole time again. Refused when what
        /// is live has no timed slides.
        SetLiveTimings {
            id: "live.set_timings",
            fluent: "command-live-set-timings",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// On or off; null for the other.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Shows or hides speaker notes beside the live item's slides in
        /// the interface, until another item goes live. Without `on`, it
        /// changes to the other. Stage displays are not changed.
        ShowLiveNotes {
            id: "live.show_notes",
            fluent: "command-live-show-notes",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Shown or hidden; null for the other.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Shows or hides speaker notes beside the slides in Preview,
        /// until another item comes to Preview. Without `on`, it changes
        /// to the other.
        ShowPreviewNotes {
            id: "preview.show_notes",
            fluent: "command-preview-show-notes",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Shown or hidden; null for the other.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Starts or stops the presentation in Preview moving through its
        /// slides after the times its file sets, to try them out. Without
        /// `on`, it changes to the other. It stops by itself when another
        /// item comes to Preview. Refused when what is in Preview has no
        /// timed slides.
        PlayPreviewTimings {
            id: "preview.play_timings",
            fluent: "command-preview-play-timings",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// On or off; null for the other.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Controls the loop in Preview, as `live.control_loop` does the
        /// live one. A loop in Preview waits until it is played.
        PreviewControlLoop {
            id: "preview.control_loop",
            fluent: "command-preview-control-loop",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to do.
                action: crate::LoopAction,
                /// With `repeat`: on or off.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Shows a short message over the slide on audience outputs, such
        /// as a call for a child's parents, even while blanked, in the
        /// alert style (`settings.set_alert_style`). Give the words, or the
        /// id of a saved alert (`alerts.list`); a `<>` in the words is
        /// filled with `value`. If an alert is already showing, this one
        /// waits its turn and shows when that one hides by itself.
        ShowAlert {
            id: "live.show_alert",
            fluent: "command-live-show-alert",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The message. Leave it out when giving `alert`.
                #[serde(default)]
                text: String,
                /// Hide it after this many seconds (1 to 3600) instead of
                /// as the alert style says. Ignored for scrolling alerts,
                /// which hide once they have crossed the screen.
                #[serde(default)]
                seconds: Option<f64>,
                /// The id of a saved alert to show instead of `text`.
                #[serde(default)]
                alert: Option<String>,
                /// What goes in place of each `<>` in the words, such as a
                /// child's number. Needed when the words have one.
                #[serde(default)]
                value: Option<String>,
            },
        }

        /// Hides the alert showing, and any waiting their turn.
        HideAlert {
            id: "live.hide_alert",
            fluent: "command-live-hide-alert",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Hides the slide on the live output. Moving between slides while
        /// blanked keeps the output blank. Asking again keeps it blanked;
        /// the `live.blank_to_*` commands switch their mode on and off.
        /// Blanking to the logo with none set shows Opal's. Blanking to
        /// the background is refused while what is live has no theme (see
        /// `live.blank_to_background`).
        Blank {
            id: "live.blank",
            fluent: "command-live-blank",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to show instead of the slide. Defaults to black.
                #[serde(default)]
                mode: BlankMode,
            },
        }

        /// Shows the live slide again after blanking.
        Unblank {
            id: "live.unblank",
            fluent: "command-live-unblank",
            scope: Control,
            undoable: false,
            shortcuts: ["Space"],
            args: {},
        }

        /// Blanks the live output to black, or shows the slide again when
        /// it is blanked to black already.
        BlankToBlack {
            id: "live.blank_to_black",
            fluent: "command-live-blank-to-black",
            scope: Control,
            undoable: false,
            shortcuts: ["Period"],
            args: {},
        }

        /// Blanks the live output to the theme's background, without the
        /// words (`live.blank` with mode `background`), or shows the slide
        /// again when it is blanked to the background already. Refused
        /// while what is live shows as it is, without a theme
        /// (presentations made in other apps, pictures, videos, sound, web
        /// pages and live feeds); when such an item goes live while blanked
        /// to the background, the blank moves to the logo.
        BlankToBackground {
            id: "live.blank_to_background",
            fluent: "command-live-blank-to-background",
            scope: Control,
            undoable: false,
            shortcuts: ["T"],
            args: {},
        }

        /// Blanks the live output to the church logo (`live.blank` with
        /// mode `logo`; Opal's when no logo is set), or shows the slide again
        /// when it is blanked that way already.
        BlankToLogo {
            id: "live.blank_to_logo",
            fluent: "command-live-blank-to-logo",
            scope: Control,
            undoable: false,
            shortcuts: ["L"],
            args: {},
        }

        /// Steps the audience outputs aside to show the computer's desktop
        /// (`live.blank` with mode `desktop`), or brings them back when they
        /// have stepped aside already.
        BlankToDesktop {
            id: "live.blank_to_desktop",
            fluent: "command-live-blank-to-desktop",
            scope: Control,
            undoable: false,
            shortcuts: ["D"],
            args: {},
        }

        /// Takes what is live off: Live is left with no item, as before
        /// anything went live, its video, sound or track stops, and a blank
        /// is lifted (outputs that have stepped aside for the desktop stay
        /// aside). The service and Preview keep theirs. Refused when nothing
        /// is live.
        ClearLive {
            id: "live.clear",
            fluent: "command-live-clear",
            scope: Control,
            undoable: true,
            shortcuts: ["C"],
            args: {},
        }

        /// Shows or hides the audience outputs (View › Display output).
        /// Hiding steps them aside to show the computer's desktop, as
        /// `live.blank_to_desktop` does; showing brings them back with the
        /// live slide. Without `shown`, switches between the two.
        /// `live.state` reports hidden outputs as `blank` `desktop`; other
        /// blanks (black, the background, the logo) count as shown and are
        /// left alone by `shown: true`.
        SetDisplayOutput {
            id: "live.set_display_output",
            fluent: "command-live-set-display-output",
            scope: Control,
            undoable: false,
            shortcuts: ["Ctrl+Space"],
            args: {
                /// Show the outputs; absent switches them.
                #[serde(default)]
                shown: Option<bool>,
            },
        }

        /// Replaces the loaded slides with plain text slides and shows the
        /// first. Temporary: services and library items replace this in M2.
        LoadSlides {
            id: "live.load_slides",
            fluent: "command-live-load-slides",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The text of each slide, in order. An empty list clears the
                /// slides.
                slides: Vec<String>,
            },
        }

        /// Replaces the loaded slides with a song or slides item's slides,
        /// with their formatting, and shows the first. Temporary: services
        /// replace this in M4.
        LoadItem {
            id: "live.load_item",
            fluent: "command-live-load-item",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The path of the item's `.opal` file on this computer.
                path: String,
                /// The id of the variation to show. Defaults to the item's
                /// first variation.
                #[serde(default)]
                variation: Option<String>,
                /// One language tag, or two to show together (such as
                /// `["en", "es"]`). Defaults to the variation's languages.
                #[serde(default)]
                languages: Option<Vec<String>>,
            },
        }

        /// Reverses the most recent change that can be undone. Moving
        /// between slides and blanking are not recorded.
        Undo {
            id: "edit.undo",
            fluent: "command-edit-undo",
            scope: Edit,
            undoable: false,
            shortcuts: ["Mod+Z"],
            args: {},
        }

        /// Repeats the most recently undone change.
        Redo {
            id: "edit.redo",
            fluent: "command-edit-redo",
            scope: Edit,
            undoable: false,
            shortcuts: ["Mod+Shift+Z"],
            args: {},
        }

        /// Shows a panel of the operator window: reopens it where it was if
        /// it is closed, and brings its tab to the front.
        ShowPanel {
            id: "layout.show_panel",
            fluent: "command-layout-show-panel",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The panel, such as `live`. `layout.state` lists them.
                panel: PanelId,
            },
        }

        /// Closes a panel of the operator window. `layout.show_panel` brings
        /// it back where it was.
        ClosePanel {
            id: "layout.close_panel",
            fluent: "command-layout-close-panel",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The panel to close.
                panel: PanelId,
            },
        }

        /// Moves a panel to another tab group, beside a group, or along an
        /// edge of the window, and shows it there.
        MovePanel {
            id: "layout.move_panel",
            fluent: "command-layout-move-panel",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The panel to move.
                panel: PanelId,
                /// Where it goes. Group ids come from `layout.state`.
                target: DockTarget,
            },
        }

        /// Moves the divider between two neighbouring parts of a split.
        ResizeSplit {
            id: "layout.resize_split",
            fluent: "command-layout-resize-split",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The split's id, from `layout.state`.
                split: u32,
                /// Which divider: 0 is between the first and second child.
                handle: usize,
                /// The first of the two children's share of their combined
                /// space, from 0 to 1.
                position: f32,
            },
        }

        /// Arranges the panels as a preset: one of Opal's (`workspace`,
        /// `prepare` or `live`) or one the operator saved, by its name. The arrangement in use is kept first for the
        /// preset it came from, so going back finds it as it was left.
        ApplyLayoutPreset {
            id: "layout.apply_preset",
            fluent: "command-layout-apply-preset",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The preset's name.
                preset: String,
            },
        }

        /// Saves the panels as they are as a preset of the operator's own,
        /// replacing one with the same name. It becomes the preset in use.
        SaveLayoutPreset {
            id: "layout.save_preset",
            fluent: "command-layout-save-preset",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its name.
                name: String,
            },
        }

        /// Renames one of the operator's own presets. Opal's can't be
        /// renamed.
        RenameLayoutPreset {
            id: "layout.rename_preset",
            fluent: "command-layout-rename-preset",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its name now.
                preset: String,
                /// Its new name.
                new_name: String,
            },
        }

        /// Deletes one of the operator's own presets. Opal's can't be
        /// deleted (`layout.reset` puts one back as Opal made it).
        DeleteLayoutPreset {
            id: "layout.delete_preset",
            fluent: "command-layout-delete-preset",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its name.
                preset: String,
            },
        }

        /// Puts Opal's presets back as Opal made them (forgetting how they
        /// were left) and arranges the panels as the preset in use was made
        /// (an operator's own preset as it was saved), staying on that
        /// preset; with none in use, as the first, `workspace`.
        ResetLayout {
            id: "layout.reset",
            fluent: "command-layout-reset",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Locks the operator window's panels where they are, or unlocks
        /// them; without `locked`, switches. While locked, panels can't be
        /// dragged, docked elsewhere, closed or reopened; the dividers
        /// between them still resize, their tabs still switch, and the
        /// presets and `layout.reset` still work. A setting on this
        /// computer.
        SetPanelsLocked {
            id: "layout.set_locked",
            fluent: "command-layout-set-locked",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Lock the panels; absent switches.
                #[serde(default)]
                locked: Option<bool>,
            },
        }

        /// Turns remote control on or off on this computer. Off stops the
        /// MCP server, so Opal listens on no port and no assistant or
        /// remote can reach it (this command included); on starts it
        /// again. It starts off. A setting on this computer.
        SetRemoteControl {
            id: "settings.set_remote_control",
            fluent: "command-settings-set-remote-control",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Whether assistants and remotes can reach Opal.
                enabled: bool,
            },
        }

        /// Keeps the mouse pointer off the screens showing live output
        /// while the output is full screen, so it can't stray onto what
        /// the audience sees; holding Cmd (macOS) or Ctrl lets it
        /// through. Without `on`, switches. It starts on. A setting on
        /// this computer; where the system can't do it (Wayland), it
        /// changes nothing there.
        SetKeepPointerOff {
            id: "output.set_keep_pointer_off",
            fluent: "command-output-set-keep-pointer-off",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Keep the pointer off; absent switches.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Moves a divider in the editor window, setting the width of the
        /// column beside the main one; null puts it back where it starts.
        /// The editor keeps each column at least as wide as it needs, and
        /// the main one too. A setting on this computer.
        SetEditorSplit {
            id: "layout.set_editor_split",
            fluent: "command-layout-set-editor-split",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Which divider: `theme_inspector`, `words`,
                /// `library_folders` or `loop_preview`.
                divider: EditorSplit,
                /// The column's width in logical pixels, from 100 to 4000;
                /// null for where it starts.
                #[serde(default)]
                width: Option<u32>,
            },
        }

        /// Sets the screen shapes the theme editor shows beside 16:9, such
        /// as `4:3` or `9:16`, in order. A setting on this computer.
        SetThemeShapes {
            id: "layout.set_theme_shapes",
            fluent: "command-layout-set-theme-shapes",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Each shape as width:height in whole numbers, such as
                /// `4:3`; at most 8, without 16:9 and without repeats.
                shapes: Vec<String>,
            },
        }

        /// Replaces the whole panel arrangement with a saved one, such as the
        /// `tree` from an earlier `layout.state`. Panels this version does not
        /// know are dropped, and new ones are added where they belong.
        RestoreLayout {
            id: "layout.restore",
            fluent: "command-layout-restore",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The layout tree, in Opal's saved-layout format.
                tree: serde_json::Value,
            },
        }

        /// Gives an output a theme of its own, used for everything it shows
        /// instead of the item's theme (for a stage display or a lobby
        /// screen). Null goes back to the item's theme. A setting on this
        /// computer.
        SetOutputTheme {
            id: "output.set_theme",
            fluent: "command-output-set-theme",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// The theme item's id, or null for the item's theme.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
            },
        }

        /// Makes an output a stage display (the live slide with its chords,
        /// the next slide and the time, for the people on stage), or an
        /// audience screen again. A setting on this computer.
        SetOutputStage {
            id: "output.set_stage",
            fluent: "command-output-set-stage",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// True for a stage display, false for an audience screen.
                stage: bool,
            },
        }

        /// Sets how much of each edge of an output to keep clear, for
        /// projectors that crop the picture (overscan) or the edges of an LED
        /// wall. Themes place text inside the safe area. Each inset is a
        /// fraction of the output's width or height, from 0 to 0.45. A
        /// setting on this computer.
        SetOutputSafeArea {
            id: "output.set_safe_area",
            fluent: "command-output-set-safe-area",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// From the top edge, as a fraction of the height.
                top: f64,
                /// From the right edge, as a fraction of the width.
                right: f64,
                /// From the bottom edge, as a fraction of the height.
                bottom: f64,
                /// From the left edge, as a fraction of the width.
                left: f64,
            },
        }

        /// Makes an output half of a fill and key pair for a vision mixer's
        /// keyer (`fill`: the words and shapes without the background;
        /// `key`: white where they are), or an ordinary output again. A
        /// setting on this computer.
        SetOutputKeying {
            id: "output.set_keying",
            fluent: "command-output-set-keying",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// `fill` or `key`; absent for an ordinary output.
                #[serde(default)]
                keying: Option<Keying>,
            },
        }

        /// Makes an output cover only part of its monitor, for an LED wall
        /// driven by part of a screen: the part's left, top, width and
        /// height as fractions of the monitor. No region covers the whole
        /// monitor again. A setting on this computer.
        SetOutputRegion {
            id: "output.set_region",
            fluent: "command-output-set-region",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// The part to cover; absent for the whole monitor.
                #[serde(default)]
                region: Option<OutputRegion>,
            },
        }

        /// Says what a connected screen is for: the audience (the main
        /// output covers it), the stage (a stage display covers it, made
        /// when first needed), or nothing (whatever covered it goes: the
        /// main output to an ordinary window, a stage display away). A
        /// screen that becomes the audience's stops being the stage's, and
        /// the other way round.
        SetScreenRole {
            id: "output.set_screen_role",
            fluent: "command-output-set-screen-role",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The monitor's number from `output.list`.
                monitor: usize,
                /// `audience`, `stage` or `none`.
                role: crate::ScreenRole,
            },
        }

        /// Chooses which monitor an output covers, or makes it an ordinary
        /// window (for rehearsing on a computer with one screen).
        SetOutputMonitor {
            id: "output.set_monitor",
            fluent: "command-output-set-monitor",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output. Defaults to the main audience output.
                #[serde(default)]
                output: Option<OutputId>,
                /// The monitor's number from `output.list`, or null for an
                /// ordinary window.
                #[schemars(required, extend("type" = ["integer", "null"]))]
                monitor: Option<usize>,
            },
        }

        /// Adds Opal's starter themes (Evening, Daylight, High Contrast,
        /// Lower Third and Scripture) to the open library, skipping any it
        /// already has. If the library has no default theme, Evening
        /// becomes the default.
        AddStarterThemes {
            id: "library.add_starter_themes",
            fluent: "command-library-add-starter-themes",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Adds Opal's starter text styles (Heading, Subheading, Speaker,
        /// Emphasis, Quote and Small print) that the library doesn't
        /// already have. New libraries get them.
        AddStarterStyles {
            id: "library.add_starter_styles",
            fluent: "command-library-add-starter-styles",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Imports songs and more from a file or folder into the open
        /// library: OpenLyrics, ChordPro, SongSelect, OpenSong, SongShow
        /// Plus and EasyWorship service files, an
        /// EasyWorship 6 or 7 song database, an OpenLP service file
        /// (`.osz`), or a whole OpenLP data folder (songs, custom slides,
        /// themes, Bibles, images, media, presentations and
        /// services). Each thing becomes a new item (Bibles go to the
        /// library's Bibles); songs the library already has (the same
        /// title and words) are left out. The events name what was added,
        /// and a last `library_imported` event says what was imported and
        /// what didn't. While it runs, `library_import_progress` events say
        /// how far it has got (the last one's step is `finished`), and
        /// `library.cancel_import` stops it, keeping what was already
        /// added.
        ImportFiles {
            id: "library.import",
            fluent: "command-library-import",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The file or folder, as an absolute path.
                path: String,
                /// What it is, when known: `easyworship` (an EasyWorship 6
                /// or 7 library: its folder, the folder above it or below
                /// it, or a `.db` file in it) or `openlp` (an OpenLP data
                /// folder). A folder that isn't one is refused with what
                /// to choose instead, rather than searched for any files
                /// Opal can import. Left out, the format is found from the
                /// file or folder.
                #[serde(default)]
                format: Option<String>,
            },
        }

        /// Renames an author, topic or songbook in every song that has it.
        /// Renaming one to another that songs already use merges them: a
        /// song with both keeps one. Undo puts every song back.
        RenameSharedValue {
            id: "library.rename_shared_value",
            fluent: "command-library-rename-shared-value",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// Which: `authors`, `topics` or `songbooks`.
                field: SharedField,
                /// The name as songs have it now.
                name: String,
                /// Its new name, or the name to merge it into.
                new_name: String,
            },
        }

        /// Adds the public-domain Bibles that ship with Opal (the World
        /// English Bible, King James Version and Berean Standard Bible) to
        /// the open library, skipping any it already has. No download is
        /// needed.
        AddBundledBibles {
            id: "bible.add_bundled",
            fluent: "command-bible-add-bundled",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Only this one, by its short name (`bsb`, `kjv` or
                /// `web`); all of them when left out.
                #[serde(default)]
                bible: Option<String>,
            },
        }

        /// Imports a Bible translation into the open library's `bibles`
        /// folder from an OSIS, Zefania, OpenSong, JSON, SWORD (a module's .conf
        /// or zip) or `WordProject` file, or from USX, USFM or CSV files (one per
        /// book). Check that its licence lets you use it.
        ImportBible {
            id: "bible.import",
            fluent: "command-bible-import",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The file, or each USX, USFM or CSV file (a CSV Bible is a books file and a verses file), as absolute paths.
                paths: Vec<String>,
                /// The translation's name, when the files don't give it.
                #[serde(default)]
                name: Option<String>,
                /// Its short name, such as "WEB".
                #[serde(default)]
                abbreviation: Option<String>,
                /// Its language, as a tag such as `en`.
                #[serde(default)]
                language: Option<String>,
                /// The words slides show with its passages, as some
                /// translations require.
                #[serde(default)]
                attribution: Option<String>,
                /// Its copyright and the terms it may be used under, for
                /// the church's records (never shown).
                #[serde(default)]
                copyright: Option<String>,
            },
        }

        /// Downloads a freely licensed Bible from fetch.bible
        /// (`bible.catalogue` lists them) into the open library, with its
        /// licence and credit. It can then be used offline.
        DownloadBible {
            id: "bible.download",
            fluent: "command-bible-download",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The translation's id from `bible.catalogue`, such as
                /// `eng_bsb`.
                translation: String,
            },
        }

        /// Removes a Bible from the open library, moving its file to the
        /// library's trash (kept 30 days). Passages from it keep the words
        /// they show, but their verses can't change until it is added
        /// again; `bible.usage` says which services have them.
        RemoveBible {
            id: "bible.remove",
            fluent: "command-bible-remove",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
            },
        }

        /// Changes the details of one of the open library's Bibles: its
        /// name, abbreviation, attribution and copyright. Only what is
        /// given changes; empty text clears the attribution or copyright.
        SetBibleDetails {
            id: "bible.set_details",
            fluent: "command-bible-set-details",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
                /// Its name, such as "World English Bible".
                #[serde(default)]
                name: Option<String>,
                /// Its abbreviation, such as "WEB", shown in references.
                #[serde(default)]
                abbreviation: Option<String>,
                /// The words slides show with its passages, as some
                /// translations require.
                #[serde(default)]
                attribution: Option<String>,
                /// Its copyright and the terms it may be used under, for
                /// the church's records (never shown).
                #[serde(default)]
                copyright: Option<String>,
                /// Its language, as a tag such as "en" or "fr".
                #[serde(default)]
                language: Option<String>,
            },
        }

        /// Shows a Bible passage live: the verses as slides, with the
        /// reference as the title, in the library's Bible theme. A
        /// reference such as `John 3:16-18` or `Ps 23; Rom 8:28`.
        ShowPassage {
            id: "live.show_passage",
            fluent: "command-live-show-passage",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
                /// The reference.
                reference: String,
                /// Another Bible, by id, whose words for the same verses go
                /// under the first's on each slide; absent for one Bible.
                #[serde(default)]
                second_bible: Option<String>,
                /// How the verses go on the slides: `verse_per_slide`,
                /// `verse_per_line`, `continuous` or
                /// `continuous_whole_verses`. Defaults to the setting
                /// (`settings.set_defaults`).
                #[serde(default)]
                verse_layout: Option<VerseLayout>,
            },
        }

        /// Puts a Bible passage in Preview, as `live.show_passage` would
        /// show it live. The audience sees nothing until `preview.go_live`.
        PreviewPassage {
            id: "preview.show_passage",
            fluent: "command-preview-show-passage",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
                /// The reference.
                reference: String,
                /// Another Bible, by id, whose words for the same verses go
                /// under the first's on each slide; absent for one Bible.
                #[serde(default)]
                second_bible: Option<String>,
                /// How the verses go on the slides. Defaults to the setting
                /// (`settings.set_defaults`).
                #[serde(default)]
                verse_layout: Option<VerseLayout>,
            },
        }

        /// Adds a song to the open library from pasted text: plain lyrics
        /// (an empty line between slides, a line such as "Verse 1" or
        /// "Chorus" starting a section, chords inline as `[G]`), ChordPro,
        /// a SongSelect text export or OpenLyrics. The event names the new
        /// song. Match first (`library.match_songs`) to avoid adding a song
        /// the library already has.
        AddSongFromText {
            id: "library.add_song_from_text",
            fluent: "command-library-add-song-from-text",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The words.
                text: String,
                /// The song's title; the first line when absent.
                #[serde(default)]
                title: Option<String>,
            },
        }

        /// Adds a song to the open library from a draft that
        /// `library.prepare_song` read from copied text or a document, as a
        /// person checked it. Changes whose segments are marked `removed`
        /// are left out. The event names the new song.
        AddSong {
            id: "library.add_song",
            fluent: "command-library-add-song",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The song, as `library.prepare_song` gave it, perhaps
                /// with changes undone.
                song: SongDraft,
            },
        }

        /// Sets up the optional language model that tidies songs read from
        /// copied text (`library.prepare_song`): whether to use it, which
        /// model, its instructions and the copyright separator. It runs on
        /// this computer, and only when turned on.
        SetLanguageModel {
            id: "settings.set_language_model",
            fluent: "command-settings-set-language-model",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Use the language model.
                on: bool,
                /// A GGUF model file on this computer to use instead of the
                /// built-in model; null for the built-in one.
                #[schemars(required, extend("type" = ["string", "null"]))]
                custom_file: Option<String>,
                /// The model's instructions, with `{language}` where the
                /// language goes; null for Opal's own.
                #[schemars(required, extend("type" = ["string", "null"]))]
                instructions: Option<String>,
                /// What goes between copyright holders.
                #[serde(default)]
                copyright_separator: CopyrightSeparator,
            },
        }

        /// Downloads what the language model needs that this computer
        /// doesn't have yet: the engine that runs models and, unless a
        /// custom file is chosen, the built-in model. Progress is announced
        /// as `language_model_status_changed`.
        DownloadLanguageModel {
            id: "language_model.download",
            fluent: "command-language-model-download",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Stops a language model download, or the model tidying a song.
        CancelLanguageModel {
            id: "language_model.cancel",
            fluent: "command-language-model-cancel",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Adds a plugin from an Opal plugin file (`.opalplugin`), or
        /// updates the installed one. `plugin.inspect` shows what it may do
        /// first.
        InstallPlugin {
            id: "plugin.install",
            fluent: "command-plugin-install",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin file, as a full path.
                path: String,
            },
        }

        /// Makes a new plugin in a folder, which must be empty or not
        /// exist: a manifest with one command and its English strings.
        /// With `code`, also a Rust project for its code. For developers
        /// (Settings › General › Developer mode).
        NewPlugin {
            id: "plugin.new",
            fluent: "command-plugin-new",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The folder, as a full path.
                folder: String,
                /// The plugin's id, reverse-DNS, such as `org.example.tools`.
                plugin: String,
                /// The plugin's name.
                name: String,
                /// Make a Rust project for its code too.
                #[serde(default)]
                code: bool,
            },
        }

        /// Adds the plugin being made in a folder, or adds it again after
        /// a change: its code restarts. It is packed as `plugin.pack`
        /// would, unsigned, and added as `plugin.install` would. For
        /// developers.
        LoadPluginFolder {
            id: "plugin.load_folder",
            fluent: "command-plugin-load-folder",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's folder, as a full path.
                folder: String,
            },
        }

        /// Packs the plugin being made in a folder into an Opal plugin
        /// file, unsigned (`cargo opal-plugin sign` signs it). Refuses a
        /// plugin `plugin.validate` finds problems with. For developers.
        PackPlugin {
            id: "plugin.pack",
            fluent: "command-plugin-pack",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's folder, as a full path.
                folder: String,
                /// The plugin file to write, as a full path ending in
                /// `.opalplugin`.
                file: String,
            },
        }

        /// Removes a plugin from this computer, with its settings. Items
        /// it made stay in the library.
        RemovePlugin {
            id: "plugin.remove",
            fluent: "command-plugin-remove",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id, from `plugin.list`.
                id: String,
            },
        }

        /// Shows a plugin's folder in Finder, File Explorer or the file
        /// manager.
        ShowPluginFolder {
            id: "plugin.show_folder",
            fluent: "command-plugin-show-folder",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id.
                id: String,
            },
        }

        /// Shows a message from a plugin in Opal's window. Plugin code sends
        /// it through its host; it changes nothing.
        NotifyFromPlugin {
            id: "plugin.notify",
            fluent: "command-plugin-notify",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id.
                id: String,
                /// The message.
                text: String,
                /// Show it as a problem.
                #[serde(default)]
                problem: bool,
                /// The plugin's code broke and Opal turned it off; `text`
                /// says what happened, in English, for its log.
                #[serde(default)]
                stopped: bool,
            },
        }

        /// Opens a plugin's web page in the browser.
        OpenPluginWebsite {
            id: "plugin.open_website",
            fluent: "command-plugin-open-website",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id.
                id: String,
            },
        }

        /// Turns a plugin on or off. Off, its commands, menu entries,
        /// layouts and settings page are hidden; it stays installed.
        SetPluginEnabled {
            id: "plugin.set_enabled",
            fluent: "command-plugin-set-enabled",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id.
                id: String,
                /// Whether it is on.
                enabled: bool,
            },
        }

        /// Sets one of a plugin's settings, as its settings schema
        /// describes it (`plugin.list` gives the schema). Null goes back to
        /// the default.
        SetPluginSetting {
            id: "plugin.set_setting",
            fluent: "command-plugin-set-setting",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin's id.
                id: String,
                /// The setting's key in the schema's `properties`.
                key: String,
                /// Its value: a boolean, string or number, as the schema
                /// says.
                #[schemars(extend("type" = ["boolean", "string", "number", "integer", "null"]))]
                value: serde_json::Value,
            },
        }

        /// Runs a command a plugin adds (`plugin.list` lists them, with
        /// their arguments). Over MCP they also run through the
        /// `plugin_command` tool.
        RunPlugin {
            id: "plugin.run",
            fluent: "command-plugin-run",
            scope: Read,
            undoable: false,
            shortcuts: [],
            args: {
                /// The plugin command's id, such as
                /// `org.example.stream.blank`.
                command: String,
                /// Its arguments, as its schema describes them.
                #[serde(default)]
                args: serde_json::Value,
            },
        }

        /// Deletes the downloaded language model and its engine from this
        /// computer. A custom model file is not touched.
        RemoveLanguageModel {
            id: "language_model.remove",
            fluent: "command-language-model-remove",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Starts a new, unsaved service and makes it the open one.
        NewService {
            id: "service.new",
            fluent: "command-service-new",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its title; when absent, the name from this computer's
                /// pattern (`settings.set_defaults`), such as "Sunday 6
                /// December, morning".
                #[serde(default)]
                title: Option<String>,
                /// Its date, `YYYY-MM-DD`; when absent, the next day
                /// services are usually on, with their usual time.
                #[serde(default)]
                date: Option<String>,
            },
        }

        /// Lets the open service's unsaved changes go: the copy kept in
        /// case Opal stops unexpectedly is removed, so the service isn't
        /// opened again at the next start. The service stays open as it
        /// is. For quitting without saving.
        DiscardServiceChanges {
            id: "service.discard_changes",
            fluent: "command-service-discard-changes",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Opens a service file (`.opal-service`), replacing the open
        /// service. Songs, slides, themes, media and presentations in the
        /// file that the open library doesn't have are added to it; those
        /// it has already stay as they are.
        OpenService {
            id: "service.open",
            fluent: "command-service-open",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The file, as an absolute path.
                path: String,
            },
        }

        /// Adds a library item to the open service.
        AddToService {
            id: "service.add",
            fluent: "command-service-add",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                item: String,
                /// The variation to show; the item's default when absent.
                #[serde(default)]
                variation: Option<String>,
                /// Where to add it (0 is first); the end when absent.
                #[serde(default)]
                at: Option<usize>,
                /// Other items to add after it, in order, as one change to
                /// undo. Each shows its default variation.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Adds a heading (such as "Sermon") to the open service.
        AddServiceHeading {
            id: "service.add_heading",
            fluent: "command-service-add-heading",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The heading's words.
                title: String,
                /// Where to add it (0 is first); the end when absent.
                #[serde(default)]
                at: Option<usize>,
            },
        }

        /// Adds a Bible passage to the open service, from one of the
        /// library's Bibles (`bible.list`). The passage is checked now and
        /// read again from the Bible when it is shown.
        AddPassageToService {
            id: "service.add_passage",
            fluent: "command-service-add-passage",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The Bible's id.
                bible: String,
                /// The reference, such as `John 3:16-18`.
                reference: String,
                /// Another Bible, by id, whose words for the same verses go
                /// under the first's on each slide; absent for one Bible.
                #[serde(default)]
                second_bible: Option<String>,
                /// How the verses go on the slides: `verse_per_slide`,
                /// `verse_per_line`, `continuous` or
                /// `continuous_whole_verses`. Defaults to the setting
                /// (`settings.set_defaults`).
                #[serde(default)]
                verse_layout: Option<VerseLayout>,
                /// Where to add it (0 is first); the end when absent.
                #[serde(default)]
                at: Option<usize>,
            },
        }

        /// Removes an entry from the open service, or several as one
        /// change to undo.
        RemoveFromService {
            id: "service.remove",
            fluent: "command-service-remove",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
                /// Other entries to remove with it, by id.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Moves an entry to another place in the open service, or several
        /// together as one change to undo.
        MoveInService {
            id: "service.move",
            fluent: "command-service-move",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
                /// Its new place (0 is first), counted without the entries
                /// that move. Several go together, in running order, the
                /// first of them at this place.
                to: usize,
                /// Other entries to move with it, by id.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Gives an entry its own copy for this service only: a song's or
        /// custom slides' words, or a loop's items and times. The library's
        /// item stays as it is. For a loop that is only in this service,
        /// the loop itself changes (its `content`, and its title).
        EditHere {
            id: "service.edit_here",
            fluent: "command-service-edit-here",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
                /// The item as changed: what `service.entry_item` gives,
                /// edited.
                item: serde_json::Value,
            },
        }

        /// Takes away the copy an entry has of its own for this service
        /// (a song's or custom slides' words, a library loop's changes), so
        /// it shows its library item again.
        UseLibraryCopy {
            id: "service.use_library_copy",
            fluent: "command-service-use-library-copy",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// Makes a loop of entries of the open service: one loop entry, only
        /// in this service, in the first one's place, holding their items in
        /// order. Only custom slides, pictures, videos, presentations and
        /// PDFs, countdowns and web pages can be in a loop; anything else is
        /// refused. With no entries, adds an empty loop (at `at`, or the
        /// end), to fill in the editor.
        NewLoop {
            id: "service.new_loop",
            fluent: "command-service-new-loop",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entries, by id from `service.state`, in the order
                /// their items show.
                #[serde(default)]
                entries: Vec<String>,
                /// The loop's title; when absent, "Loop".
                #[serde(default)]
                title: Option<String>,
                /// Where an empty loop goes (0 is first); the end when
                /// absent. Ignored when entries are given.
                #[serde(default)]
                at: Option<usize>,
            },
        }

        /// Moves entries of the open service into a loop entry, at the end
        /// of its items. A library loop takes them in its own copy for this
        /// service (Own changes); the library's loop stays as it is.
        AddToLoop {
            id: "service.add_to_loop",
            fluent: "command-service-add-to-loop",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The loop's entry id, from `service.state`.
                loop_entry: String,
                /// The entries to move into it, by id.
                entries: Vec<String>,
            },
        }

        /// Keeps a loop that is only in the open service in the library
        /// (its Loops tab), and makes the entry show the library's loop,
        /// to use it in other services.
        SaveLoopToLibrary {
            id: "service.save_loop_to_library",
            fluent: "command-service-save-loop-to-library",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The loop's entry id, from `service.state`.
                entry: String,
            },
        }

        /// Changes the open service's title, date or starting time. Giving
        /// a title stops it following the date; until then a new date or
        /// time names it again from this computer's pattern
        /// (`settings.set_defaults`). Slides showing the service's date
        /// change at once, even while live.
        SetServiceDetails {
            id: "service.set_details",
            fluent: "command-service-set-details",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// Its title.
                #[serde(default)]
                title: Option<String>,
                /// Its date, `YYYY-MM-DD`.
                #[serde(default)]
                date: Option<String>,
                /// Its starting time, `HH:MM` (24-hour); empty takes it
                /// away.
                #[serde(default)]
                time: Option<String>,
            },
        }

        /// Shows entries' slides under them in the Service panel; every
        /// entry's when none are given.
        ExpandEntries {
            id: "service.expand",
            fluent: "command-service-expand",
            scope: Control,
            undoable: false,
            shortcuts: ["Plus"],
            args: {
                /// The entries' ids, from `service.state`; empty for all.
                #[serde(default)]
                entries: Vec<String>,
            },
        }

        /// Hides entries' slides in the Service panel; every entry's when
        /// none are given.
        CollapseEntries {
            id: "service.collapse",
            fluent: "command-service-collapse",
            scope: Control,
            undoable: false,
            shortcuts: ["Minus"],
            args: {
                /// The entries' ids, from `service.state`; empty for all.
                #[serde(default)]
                entries: Vec<String>,
            },
        }

        /// Shows or hides each entry's planned start time in the Service
        /// panel, on this computer. They show at first.
        ToggleServiceTimes {
            id: "service.toggle_times",
            fluent: "command-service-toggle-times",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Chooses the open service's theme, used for its items that do
        /// not choose their own, ahead of the library's default; or its
        /// theme for Bible passages. Null goes back to the library's.
        SetServiceTheme {
            id: "service.set_theme",
            fluent: "command-service-set-theme",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The theme item's id, or null for the library's.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
                /// Set the theme for Bible passages instead.
                #[serde(default)]
                bible: bool,
            },
        }

        /// Writes the open service's running order to a PDF file: each
        /// entry with what `options` choose (its start and length, notes,
        /// words…). The options are kept for next time.
        ExportServiceOrder {
            id: "service.export_order",
            fluent: "command-service-export-order",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write the file, as an absolute path.
                path: String,
                /// What to print; the defaults when left out.
                #[serde(default)]
                options: PrintOptions,
            },
        }

        /// Prints the open service's running order: shows the computer's
        /// print dialog for the pages `service.export_order` would write
        /// (on Linux, opens them in the PDF viewer to print from there).
        /// The options are kept for next time.
        PrintServiceOrder {
            id: "service.print_order",
            fluent: "command-service-print-order",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to print; the defaults when left out.
                #[serde(default)]
                options: PrintOptions,
            },
        }

        /// Writes the open service as a presentation file that `PowerPoint`,
        /// Keynote or `LibreOffice` opens: `.pptx`, or `.odp`
        /// (`OpenDocument`), by the path's extension. Each slide keeps its theme's look (its
        /// background and artwork as a picture, its words as text that can
        /// be changed, in the theme's font, size and colour); each entry is
        /// a section named after it; the file's title is the service's.
        ExportServiceSlides {
            id: "service.export_slides",
            fluent: "command-service-export-slides",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write the file, as an absolute path ending in
                /// `.pptx` or `.odp`.
                path: String,
            },
        }

        /// Writes library items (songs, custom slides, countdowns and the
        /// like) as a presentation file, as `service.export_slides` does a
        /// service: each item a section, in the order given.
        ExportItemSlides {
            id: "library.export_slides",
            fluent: "command-library-export-slides",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The items' ids.
                items: Vec<String>,
                /// Where to write the file, as an absolute path ending in
                /// `.pptx` or `.odp`.
                path: String,
            },
        }

        /// Changes an entry of the open service. Only the details given
        /// change; empty text clears notes, the variation, the theme or the
        /// transition, and a length, start or end of 0 clears it.
        SetServiceEntry {
            id: "service.set_entry",
            fluent: "command-service-set-entry",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
                /// The operator's notes.
                #[serde(default)]
                notes: Option<String>,
                /// The planned length, in seconds.
                #[serde(default)]
                length: Option<f64>,
                /// The variation to show.
                #[serde(default)]
                variation: Option<String>,
                /// A heading's words; for anything else, a title for this
                /// service only, shown instead of the title it was added
                /// with (empty takes it away).
                #[serde(default)]
                title: Option<String>,
                /// Seconds on each slide when shown live, so it moves on by
                /// itself; 0 turns that off.
                #[serde(default)]
                advance: Option<f64>,
                /// With `advance`: start again after the last slide.
                #[serde(default)]
                looped: Option<bool>,
                /// A theme for this entry only, by id, ahead of the item's
                /// own and the service's. Only for songs, custom slides,
                /// countdowns and Bible passages: other items show as they
                /// are.
                #[serde(default)]
                theme: Option<String>,
                /// The transition between this entry's slides, in place of its
                /// theme's: `cut`, `fade`, `through-black`, `blur-in`,
                /// `drop-in`, `fade-and-scale`, `rise`, `reveal`, `film-dissolve`,
                /// `slide`, `wipe`, `cover`, `uncover`, `split`, `zoom`,
                /// `circle`, `diamond`, `box`, `plus`, `clock`, `wedge`,
                /// `wheel`, `blinds`, `checkerboard`, `bars`, `strips`, `comb`,
                /// `newsflash`, `dissolve`, `flash`, `ripple`, `honeycomb`,
                /// `glitter`, `shred`, `window`, `cube`, `flip`, `doors`, `pan`,
                /// `ferris-wheel`, `conveyor`, `gallery` or `fly-through`; empty
                /// for the theme's own.
                #[serde(default)]
                transition: Option<String>,
                /// With `transition`: how long it takes, in seconds (0 to
                /// 10).
                #[serde(default)]
                transition_seconds: Option<f64>,
                /// With `transition`: the way it goes, for a kind that goes one:
                /// `left`, `right`, `up` or `down`; `in` or `out`; `horizontal`
                /// or `vertical`; or a corner such as `down-right`.
                #[serde(default)]
                transition_direction: Option<String>,
                /// The transition into this entry when it replaces the item
                /// before it live, as for `transition`; empty for the
                /// computer's default (`settings.set_defaults`).
                #[serde(default)]
                item_transition: Option<String>,
                /// With `item_transition`: how long it takes, in seconds (0
                /// to 10).
                #[serde(default)]
                item_transition_seconds: Option<f64>,
                /// With `item_transition`: `left`, `right`, `up` or `down`
                /// (slide).
                #[serde(default)]
                item_transition_direction: Option<String>,
                /// Video or sound: where to start playing, in seconds.
                #[serde(default)]
                start: Option<f64>,
                /// Video or sound: where to stop playing, in seconds.
                #[serde(default)]
                end: Option<f64>,
                /// A Bible passage: how its verses go on its slides,
                /// `verse_per_slide`, `verse_per_line`, `continuous` or
                /// `continuous_whole_verses`; empty for the default.
                #[serde(default)]
                verse_layout: Option<String>,
                /// A Bible passage: another reference, such as `John
                /// 3:16-21`. Its words are taken from the Bible again.
                #[serde(default)]
                passage_reference: Option<String>,
                /// A Bible passage: another Bible, by id (`bible.list`).
                #[serde(default)]
                passage_bible: Option<String>,
                /// A Bible passage: a second Bible whose words go under the
                /// first's, by id; empty for none.
                #[serde(default)]
                second_bible: Option<String>,
            },
        }

        /// Changes an entry's background for this service only: a picture,
        /// video or live feed from the library becomes the background of
        /// all its slides. The library's item stays as it is. Only for
        /// songs, custom slides, countdowns and Bible passages; anything else shows as
        /// it is. Dropping media on an entry, or on Preview or Live while
        /// they show an entry, does this.
        SetEntryBackground {
            id: "service.set_entry_background",
            fluent: "command-service-set-entry-background",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
                /// The picture, video or live feed: its library item's id.
                item: String,
            },
        }

        /// Takes a Bible passage's words from its Bible again, when the
        /// Bible's text for those verses has changed since the passage was
        /// added (`service.passage_status`). Until then the passage keeps
        /// showing the words it was added with.
        RefreshPassage {
            id: "service.refresh_passage",
            fluent: "command-service-refresh-passage",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The passage's entry id, from `service.state`.
                entry: String,
            },
        }

        /// Saves the open service to its file. A service without a file
        /// yet is saved with `service.save_as`.
        SaveService {
            id: "service.save",
            fluent: "command-service-save",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Saves the open service as a file (`.opal-service`) and makes
        /// that its file. The file holds the service and what it needs to
        /// show on another computer: the words of its songs and slides, the
        /// verses of its Bible passages, its themes and styles, and its
        /// pictures, videos and presentations unless `without_media`. The
        /// service takes the file's name as its title.
        SaveServiceAs {
            id: "service.save_as",
            fluent: "command-service-save-as",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write it, as an absolute path (usually ending
                /// in `.opal-service`).
                path: String,
                /// Leave out the pictures, videos and presentation files,
                /// and video backgrounds (the other computer must have them
                /// already).
                #[serde(default)]
                without_media: bool,
            },
        }

        /// Shows what Preview holds with another theme, for now: until
        /// something else is put in Preview. It goes live with that theme
        /// (`preview.go_live`). The theme wins whatever the
        /// theme level, as an entry's own theme does. Null goes back to
        /// the theme the rule picks. To keep the choice, set the service
        /// entry's theme (`service.set_entry`). Refused for what shows as
        /// it is: presentations made in other apps, pictures, videos,
        /// sound, web pages and live feeds.
        SetPreviewTheme {
            id: "preview.set_theme",
            fluent: "command-preview-set-theme",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The theme item's id, or null for the usual theme.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
            },
        }

        /// Shows what is live with another theme, on the same slide, until
        /// something else goes live. The theme wins whatever the theme
        /// level. Null goes back to the theme the rule picks. Refused for
        /// what shows as it is: presentations made in other apps,
        /// pictures, videos, sound, web pages and live feeds.
        SetLiveTheme {
            id: "live.set_theme",
            fluent: "command-live-set-theme",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The theme item's id, or null for the usual theme.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
            },
        }

        /// Shows what Preview holds over a picture, video or live feed from
        /// the library, for now: until something else is put in Preview. It
        /// goes live with that background (`preview.go_live`). The library's
        /// item stays as it is; to keep the choice for a service entry, set
        /// its background (`service.set_entry_background`). Only for songs,
        /// custom slides, countdowns and Bible passages; refused for what
        /// shows as it is (presentations made in other apps, pictures,
        /// videos, sound, web pages and live feeds) and for loops.
        SetPreviewBackground {
            id: "preview.set_background",
            fluent: "command-preview-set-background",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The picture, video or live feed: its library item's id.
                item: String,
            },
        }

        /// Shows what is live over a picture, video or live feed from the
        /// library, on the same slide, until something else goes live.
        /// The library's item stays as it is. Only for songs, custom
        /// slides, countdowns and Bible passages; refused for what shows
        /// as it is (presentations made in other apps, pictures, videos,
        /// sound, web pages and live feeds) and for loops.
        SetLiveBackground {
            id: "live.set_background",
            fluent: "command-live-set-background",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The picture, video or live feed: its library item's id.
                item: String,
            },
        }

        /// Puts an entry of the open service in Preview, to check its slides
        /// and choose where to start before it goes live. The audience sees
        /// nothing until `preview.go_live`.
        PreviewEntry {
            id: "preview.load_entry",
            fluent: "command-preview-load-entry",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// Puts a song or slides item in Preview, from its `.opal` file. The
        /// audience sees nothing until `preview.go_live`.
        PreviewItem {
            id: "preview.load_item",
            fluent: "command-preview-load-item",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The path of the item's `.opal` file on this computer.
                path: String,
                /// The id of the variation to show. Defaults to the item's
                /// first variation.
                #[serde(default)]
                variation: Option<String>,
                /// One language tag, or two to show together. Defaults to the
                /// variation's languages.
                #[serde(default)]
                languages: Option<Vec<String>>,
            },
        }

        /// Chooses the slide in Preview that going live starts at.
        PreviewGoToSlide {
            id: "preview.go_to_slide",
            fluent: "command-preview-go-to-slide",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The zero-based index of the slide.
                index: usize,
            },
        }

        /// Moves Preview on as `live.next_slide` moves Live: the next click
        /// of the chosen slide's animations when it has one left (a
        /// presentation Opal draws), otherwise the next slide. It stays at
        /// the last slide.
        PreviewNextSlide {
            id: "preview.next_slide",
            fluent: "command-preview-next-slide",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Moves Preview back as `live.previous_slide` moves Live: undoes
        /// the chosen slide's last click, otherwise goes to the slide
        /// before, shown whole. It stays at the first slide.
        PreviewPreviousSlide {
            id: "preview.previous_slide",
            fluent: "command-preview-previous-slide",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Sends what is in Preview live, starting at the slide chosen there:
        /// the same as `live.go_to_entry` (or `live.load_item`) and then
        /// `live.go_to_slide`. Preview keeps its item.
        GoLive {
            id: "preview.go_live",
            fluent: "command-preview-go-live",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Changes a command's keyboard shortcuts on this computer, or puts
        /// back its defaults.
        SetShortcuts {
            id: "settings.set_shortcuts",
            fluent: "command-settings-set-shortcuts",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The command's id, such as `live.next_slide`.
                command: String,
                /// Its keys in Opal's notation, such as `Mod+Shift+Z` or
                /// `PageDown`; null puts back its defaults, and an empty
                /// list leaves it without keys.
                #[schemars(required, extend("type" = ["array", "null"]))]
                keys: Option<Vec<String>>,
            },
        }

        /// Changes the colour a type of section is shown in on this
        /// computer (in the editor, Preview, Live and the service), or puts
        /// back Opal's own.
        SetSectionColours {
            id: "settings.set_section_colours",
            fluent: "command-settings-set-section-colours",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The section type: `verse`, `chorus`, `pre-chorus`,
                /// `bridge`, `intro`, `ending`, `tag`, `instrumental` or
                /// `other`; null for every type.
                #[schemars(required, extend("type" = ["string", "null"]))]
                section_type: Option<String>,
                /// The colour as `#rrggbb`, such as `#3f7fc8`; null puts back
                /// Opal's own.
                #[schemars(required, extend("type" = ["string", "null"]))]
                colour: Option<String>,
            },
        }

        /// Shows the next item of the open service live (skipping
        /// headings), or the first when none is live. Does nothing on the
        /// last.
        NextItem {
            id: "live.next_item",
            fluent: "command-live-next-item",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Shows the previous item of the open service live (skipping
        /// headings). Does nothing on the first.
        PreviousItem {
            id: "live.previous_item",
            fluent: "command-live-previous-item",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Shows an entry of the open service live: its item's slides, with
        /// its variation and languages and the service's themes.
        GoToEntry {
            id: "live.go_to_entry",
            fluent: "command-live-go-to-entry",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// Sets the theme the library uses for items that do not choose
        /// their own (and, until services arrive, for everything else). Null
        /// clears it, so Opal's built-in theme is used. Saved in the
        /// library, so everyone sharing it gets the same default.
        SetDefaultTheme {
            id: "library.set_default_theme",
            fluent: "command-library-set-default-theme",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The theme item's id, or null for none.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
            },
        }

        /// Sets the theme the library uses for Bible passages that do not
        /// choose their own. Null clears it, so passages use the default
        /// theme. Saved in the library.
        SetBibleTheme {
            id: "library.set_bible_theme",
            fluent: "command-library-set-bible-theme",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The theme item's id, or null for none.
                #[schemars(required, extend("type" = ["string", "null"]))]
                theme: Option<String>,
            },
        }

        /// Changes a saved theme's own settings: `for` (what may choose
        /// it: `bible`, `countdown`, `songs`, `songsAndPresentations` or
        /// `presentations`; null for everything), `background` (the canvas colour), `format` and
        /// `fitting` (for all its text) and `transition`. Written as in
        /// the theme format: groups such as `format` and `format.shadow`
        /// merge member by member, other values replace whole, and null
        /// removes a setting so Opal's default applies. Saved at once;
        /// undo puts it back.
        ChangeTheme {
            id: "theme.change",
            fluent: "command-theme-change",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The theme item's id.
                id: String,
                /// The changes, such as `{"format": {"caps": "all"}}`.
                changes: serde_json::Value,
            },
        }

        /// Changes one layer of a saved theme, by the layer's id (`lyrics`
        /// and `copyright` in most themes): its `format` (font, size,
        /// colour, outline, shadow, alignment…), `fitting`, `frame` (where
        /// it sits), or any other layer property but `id`, `type` and
        /// `layers`. Groups (`frame`, `frame.x`, `format`, `format.outline`,
        /// `fitting`…) merge member by member, other values replace whole,
        /// and null removes a property so the layer follows the theme
        /// again. With `aspect`, the change is for screens of that shape
        /// only. Saved at once; undo puts it back.
        ChangeThemeLayer {
            id: "theme.change_layer",
            fluent: "command-theme-change-layer",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The theme item's id.
                id: String,
                /// The layer's id.
                layer: String,
                /// The changes, such as `{"format": {"size": 0.06}}`.
                changes: serde_json::Value,
            },
        }

        /// Sets a saved theme's background: a colour, a gradient, a
        /// picture or video from the library's files, a live feed (a
        /// camera by name, a stream's address or an NDI source), or transparent (for
        /// keying). What is left out is kept where it makes sense (another
        /// picture keeps the fit and focal point). Saved at once; undo puts
        /// it back.
        SetThemeBackground {
            id: "theme.set_background",
            fluent: "command-theme-set-background",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The theme item's id.
                id: String,
                /// What the background is.
                kind: ThemeBackground,
                /// The colour (`#RRGGBB`): the whole background, or what
                /// shows under a picture or video.
                #[serde(default)]
                colour: Option<String>,
                /// A gradient, as in the theme format: `{"type": "linear",
                /// "angle": 180, "stops": [{"at": 0, "color": "#24426B"},
                /// {"at": 1, "color": "#000000"}]}`.
                #[serde(default)]
                gradient: Option<serde_json::Value>,
                /// A picture or video: its asset (`blake3:…`, from
                /// `library.add_asset`).
                #[serde(default)]
                asset: Option<String>,
                /// How a picture or video fills the screen: `cover`,
                /// `contain` or `stretch`.
                #[serde(default)]
                fit: Option<String>,
                /// The point of a picture or video to keep in view when it
                /// is cropped, across from the left (0 to 1).
                #[serde(default)]
                focus_x: Option<f64>,
                /// With `focus_x`: down from the top (0 to 1).
                #[serde(default)]
                focus_y: Option<f64>,
                /// A video: where the part that plays begins, in seconds
                /// (left out: the clip's start). It goes round between
                /// `start` and `end`.
                #[serde(default)]
                start: Option<f64>,
                /// A video: where the part that plays ends, in seconds
                /// (left out: the clip's end). After `start`.
                #[serde(default)]
                end: Option<f64>,
                /// A live feed: the camera or capture device's name, as
                /// `output.list` lists it.
                #[serde(default)]
                device: Option<String>,
                /// A live feed: a network stream's address (`srt://`,
                /// `rtmp://`, `rtsp://`, or an `https://` playlist).
                #[serde(default)]
                url: Option<String>,
                /// A live feed: an NDI source's name, as `output.list`
                /// lists it (`ndi_sources`).
                #[serde(default)]
                ndi: Option<String>,
            },
        }

        /// Sets this computer's church CCLI licence number, shown in the
        /// copyright footer of songs with a CCLI song number. It is a
        /// setting on this computer only: it is never saved in items,
        /// packs or the library. Null or empty clears it.
        SetCcliLicence {
            id: "settings.set_ccli_licence",
            fluent: "command-settings-set-ccli-licence",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The licence number, or null to clear it.
                #[schemars(required, extend("type" = ["string", "null"]))]
                licence: Option<String>,
            },
        }

        /// Sets the name recorded with each item this computer adds or
        /// changes, in every library (Your name). Libraries that require a
        /// name refuse changes without one (`name_required`). A name is a
        /// label, not a password. Null or empty clears it.
        SetContributorName {
            id: "settings.set_contributor_name",
            fluent: "command-settings-set-contributor-name",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The name, or null to clear it.
                #[schemars(required, extend("type" = ["string", "null"]))]
                name: Option<String>,
            },
        }

        /// How the church logo shows when outputs blank to it: covering
        /// the screen, whole with a colour around it, or stretched.
        SetLogoLook {
            id: "settings.set_logo_look",
            fluent: "command-settings-set-logo-look",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// How it fills the screen.
                fit: crate::types::LogoFit,
                /// The colour around it, as `#RRGGBB`; null for white.
                #[schemars(required, extend("type" = ["string", "null"]))]
                background: Option<String>,
            },
        }

        /// Sets how Preview and Live behave on this computer. Only the
        /// settings given change; `settings.get` shows them all under
        /// `live`.
        SetLiveBehaviour {
            id: "settings.set_live_behaviour",
            fluent: "command-settings-set-live-behaviour",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// What moving on from an item's last slide (or back from
                /// its first) does: `stay`, `wrap` (go round) or
                /// `next_item` (show the next service item).
                #[serde(default)]
                at_end: Option<EndOfItem>,
                /// Sending something live clears a blank.
                #[serde(default)]
                unblank_on_go_live: Option<bool>,
                /// Clicking a live slide clears a blank.
                #[serde(default)]
                unblank_on_click: Option<bool>,
                /// Put the next service item in Preview when one goes live.
                #[serde(default)]
                preview_next: Option<bool>,
                /// Double-clicking a Preview slide sends it live (otherwise
                /// it adds the item to the service).
                #[serde(default)]
                double_click_live: Option<bool>,
                /// Clicking a service item or library song puts it in
                /// Preview.
                #[serde(default)]
                click_previews: Option<bool>,
                /// How the Preview and Live slide lists scroll as slides
                /// change: `off`, `current` (keep the current slide in
                /// view), `next` (and the one after it), `top` or `middle`
                /// (put the current slide there).
                #[serde(default)]
                follow: Option<SlideFollow>,
            },
        }

        /// Changes how presentations are shown on this computer: which
        /// apps Opal uses (`settings.presentation_apps` lists them), and how
        /// PowerPoint runs a slide show it shows live. Settings left out
        /// stay as they are. They apply from the next presentation opened.
        SetPresentations {
            id: "settings.set_presentations",
            fluent: "command-settings-set-presentations",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Use PowerPoint, where it is installed.
                #[serde(default)]
                powerpoint: Option<bool>,
                /// Use Keynote, where it is installed (macOS).
                #[serde(default)]
                keynote: Option<bool>,
                /// Use LibreOffice, where it is installed, to convert
                /// presentations to pictures and PDFs.
                #[serde(default)]
                libreoffice: Option<bool>,
                /// PowerPoint moves on by itself as each slide's own
                /// timings say.
                #[serde(default)]
                slide_timings: Option<bool>,
                /// The slides of presentations Opal draws wait for the
                /// operator, rather than moving on after the times their
                /// files set.
                #[serde(default)]
                timings_off: Option<bool>,
                /// Speaker notes stay hidden beside the slides in Preview
                /// and Live.
                #[serde(default)]
                notes_off: Option<bool>,
                /// PowerPoint shows its Presenter View on the operator's
                /// screen.
                #[serde(default)]
                presenter_view: Option<bool>,
                /// Choosing the slide already showing plays its next
                /// animation (PowerPoint on Windows).
                #[serde(default)]
                click_plays_builds: Option<bool>,
                /// PowerPoint chooses the screen for its slide show, rather
                /// than Opal putting it on the main audience output's
                /// screen (PowerPoint on Windows).
                #[serde(default)]
                app_chooses_screen: Option<bool>,
            },
        }

        /// Saves an alert message on this computer to show again: a new
        /// one, or changes to one already saved (by `alert`). Put `<>`
        /// where a name or number goes, filled in when it is shown.
        SaveAlert {
            id: "alerts.save",
            fluent: "command-alerts-save",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The saved alert to change (`alerts.list`), or null to
                /// save a new one.
                #[schemars(required, extend("type" = ["string", "null"]))]
                alert: Option<String>,
                /// The words.
                text: String,
            },
        }

        /// Deletes a saved alert.
        DeleteAlert {
            id: "alerts.delete",
            fluent: "command-alerts-delete",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The saved alert's id (`alerts.list`).
                alert: String,
            },
        }

        /// Changes how alerts look and how long they stay, on this
        /// computer. Only the values given change. Alerts already showing
        /// keep their look.
        SetAlertStyle {
            id: "settings.set_alert_style",
            fluent: "command-settings-set-alert-style",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// `top`, `middle` or `bottom`.
                #[serde(default)]
                position: Option<AlertPosition>,
                /// The words' colour, `#RRGGBB`.
                #[serde(default)]
                text_colour: Option<String>,
                /// The band's colour, `#RRGGBB`.
                #[serde(default)]
                background: Option<String>,
                /// How opaque the band is, as a percentage (0 to 100).
                #[serde(default)]
                background_opacity: Option<f64>,
                /// The font family; an empty string for Opal's own.
                #[serde(default)]
                font: Option<String>,
                /// The words' height as a percentage of the screen's (2 to
                /// 20).
                #[serde(default)]
                size: Option<f64>,
                /// Whether the words cross the screen.
                #[serde(default)]
                scroll: Option<bool>,
                /// How many times scrolling words cross (1 to 10).
                #[serde(default)]
                repeat: Option<u32>,
                /// Seconds words that stand still stay (0 to 3600; 0 until
                /// hidden).
                #[serde(default)]
                seconds: Option<u32>,
            },
        }

        /// Remembers the Bibles chosen in the Bible panel on this computer,
        /// so they are chosen again at start. Both are given each time; a
        /// Bible that is no longer in the library is ignored then.
        SetBibleChoice {
            id: "settings.set_bible_choice",
            fluent: "command-settings-set-bible-choice",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The Bible's id, from `bible.list`; null for none.
                #[schemars(required, extend("type" = ["string", "null"]))]
                bible: Option<String>,
                /// The second Bible's id; null for none.
                #[schemars(required, extend("type" = ["string", "null"]))]
                second_bible: Option<String>,
            },
        }

        /// Makes Opal's windows light or dark, or follow the computer.
        SetAppearance {
            id: "settings.set_appearance",
            fluent: "command-settings-set-appearance",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// `system`, `light` or `dark`.
                appearance: Appearance,
            },
        }

        /// Chooses whose theme wins on this computer: each item's own
        /// (`item`), the service's (`service`) or the library's default
        /// for everything (`global`). Bible passages keep the Bible theme,
        /// and a service entry's own theme wins, at every level. Preview
        /// and Live show the change at once.
        SetThemeLevel {
            id: "settings.set_theme_level",
            fluent: "command-settings-set-theme-level",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// `item`, `service` or `global`.
                level: ThemeLevel,
            },
        }

        /// Sets how chords are shown on this computer: the notation chord
        /// names are written in (in the song editor and on stage displays,
        /// and when reading chords typed in the editor), and whether the
        /// song editor shows chords in the words. Files always hold
        /// English chord names. Leave out what isn't changing.
        SetChords {
            id: "settings.set_chords",
            fluent: "command-settings-set-chords",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// `english` (B and Bb), `german` (H and B) or `neo_latin`
                /// (Si and Sib).
                #[serde(default)]
                notation: Option<ChordNotation>,
                /// Show chords in the song editor's words (they are kept
                /// either way).
                #[serde(default)]
                show_in_editor: Option<bool>,
            },
        }

        /// Turns the CCLI usage log on or off on this computer; without
        /// `on`, switches it to the other.
        SetUsageTracking {
            id: "ccli.set_tracking",
            fluent: "command-ccli-set-tracking",
            scope: Edit,
            undoable: false,
            shortcuts: ["F4"],
            args: {
                /// Keep the log; absent switches it.
                #[serde(default)]
                on: Option<bool>,
            },
        }

        /// Deletes the CCLI usage log's entries for days before `before`.
        DeleteUsage {
            id: "ccli.delete_usage",
            fluent: "command-ccli-delete-usage",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The first day to keep, `YYYY-MM-DD`.
                before: String,
            },
        }

        /// Writes a list of the library's songs to a CSV file: title, other
        /// titles, authors, CCLI song number, copyright, songbooks and
        /// topics, one song a row, by title.
        ExportSongList {
            id: "library.song_list_report",
            fluent: "command-library-song-list-report",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write the file, as an absolute path.
                path: String,
            },
        }

        /// Writes the CCLI usage report for a range of days to a CSV file
        /// (title, CCLI song number, authors, copyright, times used and
        /// last used), for the church's licence report.
        ExportCcliUsage {
            id: "ccli.export_usage",
            fluent: "command-ccli-export-usage",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write the file, as an absolute path.
                path: String,
                /// The first day, `YYYY-MM-DD`; null for the start of the log.
                #[serde(default)]
                first_day: Option<String>,
                /// The last day, `YYYY-MM-DD`; null for today.
                #[serde(default)]
                last_day: Option<String>,
                /// Counts to report in place of the log's, by CCLI number,
                /// as corrected by the operator; a song given 0 is left out.
                #[serde(default)]
                times: Vec<crate::CcliTimes>,
            },
        }

        /// Sets this computer's church logo, shown when the live output is
        /// blanked to the logo. Opal keeps its own copy of the picture, so
        /// moving or deleting the file afterwards changes nothing. A PNG or
        /// JPEG file. Null clears it.
        SetLogo {
            id: "settings.set_logo",
            fluent: "command-settings-set-logo",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The picture, as an absolute path, or null to clear it.
                #[schemars(required, extend("type" = ["string", "null"]))]
                path: Option<String>,
                /// The picture's name as Settings shows it, such as the
                /// title of the media item it came from; the file's name
                /// when absent.
                #[serde(default)]
                name: Option<String>,
            },
        }

        /// Chooses whether Opal reopens the last library and service when it
        /// starts (the default), or starts with nothing open. A setting on
        /// this computer.
        SetReopen {
            id: "settings.set_reopen",
            fluent: "command-settings-set-reopen",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Reopen the last library and service at start.
                reopen: bool,
            },
        }

        /// Sets how Opal's own windows behave on this computer. Only the
        /// settings given change; `settings.get` shows them all under
        /// `general`.
        SetGeneral {
            id: "settings.set_general",
            fluent: "command-settings-set-general",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// How many services Opal Presenter › Recent services lists, 0 to 20.
                #[serde(default)]
                recent_services: Option<u8>,
                /// Search the library as each letter is typed; otherwise
                /// it searches when Return is pressed.
                #[serde(default)]
                search_as_you_type: Option<bool>,
                /// Ask before quitting while something is live on the
                /// audience outputs.
                #[serde(default)]
                confirm_quit: Option<bool>,
                /// Check for a newer version when Opal starts.
                #[serde(default)]
                check_for_updates: Option<bool>,
                /// Check for newer versions of plugins once a day.
                #[serde(default)]
                check_plugin_updates: Option<bool>,
                /// Show the commands for making plugins.
                #[serde(default)]
                developer_mode: Option<bool>,
                /// How many seconds a message that isn't an error stays,
                /// 2 to 60.
                #[serde(default)]
                message_seconds: Option<u8>,
                /// Draw Windows 11's Mica backdrop behind the windows'
                /// chrome; off if it shows black on this computer.
                #[serde(default)]
                window_backdrop: Option<bool>,
            },
        }

        /// Turns spell checking in text fields on or off on this computer,
        /// and chooses the language words are checked in. Both are given
        /// each time; `settings.get` shows them under `spelling`.
        SetSpelling {
            id: "settings.set_spelling",
            fluent: "command-settings-set-spelling",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Underline misspelt words.
                on: bool,
                /// A language tag from `spelling.languages`, such as
                /// `en-AU`; null for the computer's own language.
                #[schemars(required, extend("type" = ["string", "null"]))]
                language: Option<String>,
            },
        }

        /// Stops marking `word` as misspelt until Opal quits.
        IgnoreSpelling {
            id: "spelling.ignore",
            fluent: "command-spelling-ignore",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The word, as written.
                word: String,
            },
        }

        /// Adds `word` to the computer's own dictionary, so it is never
        /// marked as misspelt again (in other apps that use the same
        /// dictionary too).
        LearnSpelling {
            id: "spelling.learn",
            fluent: "command-spelling-learn",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The word, as written.
                word: String,
            },
        }

        /// Writes this computer's settings (`settings.get`) to a file, to
        /// keep or to bring to another computer with `settings.import`.
        /// Leaves out what belongs to this computer alone: the library and
        /// service open last, the logo picture and whether setup was done.
        /// The OBS password and MCP tokens are kept apart from the settings
        /// and are never written. Shortcuts are included.
        ExportSettings {
            id: "settings.export",
            fluent: "command-settings-export",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where to write the file, as an absolute path. Opal's
                /// own extension is `.opal-settings`.
                path: String,
            },
        }

        /// Replaces this computer's settings with those in a file made by
        /// `settings.export`. What the file leaves out stays as it is here.
        /// `settings.check_import` says what would change first.
        ImportSettings {
            id: "settings.import",
            fluent: "command-settings-import",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The file, as an absolute path.
                path: String,
            },
        }

        /// Chooses the columns a library tab shows, in order: built-in
        /// columns (`title`, `type`, `modified`, `created`, and for songs
        /// `authors`, `ccli`, `key`, `tempo`, `copyright`, `topics`,
        /// `songbooks` and `alternate_titles`) and custom metadata keys.
        /// The title always comes first. An empty list goes back to the
        /// tab's defaults. A setting on this computer.
        SetLibraryColumns {
            id: "library.set_columns",
            fluent: "command-library-set-columns",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `songs`, `presentations`, `media` or `themes`.
                tab: LibraryTab,
                /// Its columns, in order.
                columns: Vec<String>,
            },
        }

        /// Shows a library tab's items as a list (a table with its
        /// columns) or as a grid of thumbnails with their titles beneath.
        /// Only Presentations and Media have a grid. A setting on this
        /// computer.
        SetLibraryView {
            id: "library.set_view",
            fluent: "command-library-set-view",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `presentations` or `media`.
                tab: LibraryTab,
                /// `list` or `grid`.
                view: LibraryView,
            },
        }

        /// Shows each connected monitor's number on it, large, for a few
        /// seconds, so people can tell the screens apart. The numbers are
        /// those `output.list` and "Show on" use.
        IdentifyScreens {
            id: "output.identify",
            fluent: "command-output-identify",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Plays one of the live song's tracks (a backing or guide track,
        /// by its place in `tracks` in `live.state`), or stops the one
        /// playing. `live.control_media` then pauses and restarts it.
        PlayTrack {
            id: "live.play_track",
            fluent: "command-live-play-track",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The track, from 0; absent stops the one playing.
                #[serde(default)]
                track: Option<usize>,
            },
        }

        /// Pauses the live video or sound, plays it on from where it was,
        /// starts it again, moves it to a point (`seek`, with `seconds`) or
        /// sets how loud it is (`volume`, with `volume`). For a live item
        /// that plays (`plays` in `live.state`), or a song's track while one
        /// plays. `media` in `live.state` says how far it has got.
        ControlMedia {
            id: "live.control_media",
            fluent: "command-live-control-media",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// `play`, `pause`, `restart`, `seek`, `volume`, `stop`
                /// (back to the start, held), `loop` or `once`.
                action: MediaAction,
                /// For `seek`: where to go, in seconds from its start point.
                #[serde(default)]
                seconds: Option<f64>,
                /// For `volume`: how loud, from 0 (silent) to 1 (as loud as
                /// the file).
                #[serde(default)]
                volume: Option<f64>,
            },
        }

        /// Controls the video or sound in Preview, which plays for the
        /// operator through the preview sound output (never on the
        /// audience's screens or speakers): pause, play on, start again,
        /// `seek` (with `seconds`) or `volume` (with `volume`). It starts
        /// playing when it is put in Preview, and stops when it goes live.
        /// `media` in `preview.state` says how far it has got.
        PreviewControlMedia {
            id: "preview.control_media",
            fluent: "command-preview-control-media",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// `play`, `pause`, `restart`, `seek`, `volume`, `stop`
                /// (back to the start, held), `loop` or `once`.
                action: MediaAction,
                /// For `seek`: where to go, in seconds from its start point.
                #[serde(default)]
                seconds: Option<f64>,
                /// For `volume`: how loud, from 0 (silent) to 1 (as loud as
                /// the file).
                #[serde(default)]
                volume: Option<f64>,
            },
        }

        /// Chooses the sound output videos and sound play through, by its
        /// name in `output.list` (`sound_outputs`), or none for the
        /// computer's default. `role` says which: `live` (the default) for
        /// what the audience hears, or `preview` for media playing in
        /// Preview, such as headphones at the desk. A setting on this
        /// computer. Anything playing there starts again through the new
        /// output.
        SetSoundOutput {
            id: "settings.set_sound_output",
            fluent: "command-settings-set-sound-output",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The output's name; empty or absent for the default.
                #[serde(default)]
                device: Option<String>,
                /// `live` (the default) or `preview`.
                #[serde(default)]
                role: SoundRole,
            },
        }

        /// Makes a token for an MCP client, such as an assistant or a
        /// remote on another computer. Its secret never goes through the
        /// API: Opal's Remote access dialog shows it once, as text and a QR
        /// code.
        CreateMcpToken {
            id: "mcp.create_token",
            fluent: "command-mcp-create-token",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Who or what it is for, such as "Worship leader's iPad".
                label: String,
                /// What it allows: `read`, `control` (run the live output)
                /// or `edit` (change the library and services as well).
                scope: Scope,
            },
        }

        /// Stops a token working. This computer's own token can't be
        /// revoked.
        RevokeMcpToken {
            id: "mcp.revoke_token",
            fluent: "command-mcp-revoke-token",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The token's id, from `mcp.access`.
                token: String,
            },
        }

        /// Lets other computers on the network connect to Opal's MCP server
        /// with their tokens, or stops them. This computer's own token
        /// works only on this computer either way.
        SetMcpNetwork {
            id: "mcp.set_network",
            fluent: "command-mcp-set-network",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Whether other computers can connect.
                enabled: bool,
            },
        }

        /// Connects Opal to OBS through obs-websocket (OBS: Tools › WebSocket
        /// Server Settings), on this computer. An empty or null address
        /// stops using OBS.
        SetObs {
            id: "settings.set_obs",
            fluent: "command-settings-set-obs",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Where obs-websocket listens, as `host:port`, such as
                /// `127.0.0.1:4455`.
                #[schemars(required, extend("type" = ["string", "null"]))]
                address: Option<String>,
                /// The server's password. Absent keeps the one set; empty
                /// clears it.
                #[serde(default)]
                password: Option<String>,
            },
        }

        /// Turns OBS on or off on this computer. Off, Opal doesn't connect
        /// to OBS, but keeps its address, text source and scenes for when
        /// it is turned on again. It starts on.
        SetObsEnabled {
            id: "settings.set_obs_enabled",
            fluent: "command-settings-set-obs-enabled",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Whether Opal works with OBS.
                enabled: bool,
            },
        }

        /// Turns NDI on or off on this computer. On, Opal can show NDI
        /// sources as live feeds and send NDI streams; it needs the NDI
        /// runtime (`ndi.status`). It starts off.
        SetNdi {
            id: "settings.set_ndi",
            fluent: "command-settings-set-ndi",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Whether Opal works with NDI.
                on: bool,
            },
        }

        /// Sets an NDI stream: `ndi-audience` sends what the audience sees,
        /// `ndi-stage` what the stage display shows, each with no window
        /// while NDI is on. Only the settings given change; `on: false`
        /// stops sending.
        SetNdiStream {
            id: "output.set_ndi",
            fluent: "command-output-set-ndi",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// `ndi-audience` or `ndi-stage`. Defaults to `ndi-audience`.
                #[serde(default)]
                output: Option<OutputId>,
                /// Whether it is sent.
                #[serde(default)]
                on: Option<bool>,
                /// What other apps list it as, after the computer's name.
                #[serde(default)]
                name: Option<String>,
                /// Its size.
                #[serde(default)]
                resolution: Option<NdiResolution>,
                /// Frames each second.
                #[serde(default)]
                frame_rate: Option<NdiFrameRate>,
                /// Sends the words without the background, for keying.
                #[serde(default)]
                transparent: Option<bool>,
                /// Sends the live media's sound with it.
                #[serde(default)]
                sound: Option<bool>,
            },
        }

        /// Opens a web page about NDI in the browser: NDI's own site, or
        /// where to download the NDI runtime for this computer.
        OpenNdiWebsite {
            id: "ndi.open_website",
            fluent: "command-ndi-open-website",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// Which page.
                page: NdiPage,
            },
        }

        /// Chooses a text source in OBS to show the live slide's words, such
        /// as a lower third on the stream. Null or empty stops.
        SetObsTextSource {
            id: "settings.set_obs_text_source",
            fluent: "command-settings-set-obs-text-source",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The source's name in OBS.
                #[schemars(required, extend("type" = ["string", "null"]))]
                source: Option<String>,
            },
        }

        /// Chooses the OBS scene to switch to when a kind of thing goes
        /// live, or when the output is blanked. Null or empty leaves the
        /// scene alone for that kind.
        SetObsScene {
            id: "settings.set_obs_scene",
            fluent: "command-settings-set-obs-scene",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// When: `song`, `scripture`, `slides`, `media`,
                /// `presentation` or `blank`.
                moment: ObsMoment,
                /// The scene's name in OBS.
                #[schemars(required, extend("type" = ["string", "null"]))]
                scene: Option<String>,
            },
        }

        /// Switches OBS to a scene now.
        SwitchObsScene {
            id: "obs.switch_scene",
            fluent: "command-obs-switch-scene",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The scene's name in OBS.
                scene: String,
            },
        }

        /// Marks the first-run setup as finished (or skipped), so it isn't
        /// offered at the next start. Tools › Run Setup Again… opens it again.
        FinishSetup {
            id: "settings.finish_setup",
            fluent: "command-settings-finish-setup",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Shows a tour of the interface on the operator's screen: a few
        /// stops, each pointing at part of the window. Stops for panels
        /// that are closed are left out. The main window's tour puts a
        /// sample service in the Service panel, held in memory only: it
        /// can be shown live but not changed or saved, and the service
        /// open before comes back with `app.end_tour`.
        StartTour {
            id: "app.start_tour",
            fluent: "command-app-start-tour",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// `main_window` or `bibles`.
                tour: Tour,
            },
        }

        /// Ends a tour: the service open before it comes back, as it was,
        /// and Live is cleared if the sample went live.
        /// A tour taken to the end is recorded on this computer, so Help
        /// shows it as done.
        EndTour {
            id: "app.end_tour",
            fluent: "command-app-end-tour",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// `main_window` or `bibles`.
                tour: Tour,
                /// Whether it was taken to the end, rather than closed
                /// part way.
                finished: bool,
            },
        }

        /// Changes the defaults for each kind of item, on this computer.
        /// Only what is given changes.
        SetDefaults {
            id: "settings.set_defaults",
            fluent: "command-settings-set-defaults",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Bible passages: a raised number before each verse.
                #[serde(default)]
                verse_numbers: Option<bool>,
                /// Bible passages: how their verses go on their slides,
                /// `verse_per_slide`, `verse_per_line`, `continuous` or
                /// `continuous_whole_verses`.
                #[serde(default)]
                verse_layout: Option<VerseLayout>,
                /// Bible passages: brackets around verse numbers: `none`,
                /// `round`, `square` or `curly`.
                #[serde(default)]
                verse_brackets: Option<VerseBrackets>,
                /// Bible passages that cross chapters: the chapter number
                /// only where it changes, rather than with every verse.
                #[serde(default)]
                new_chapters_only: Option<bool>,
                /// Bible references: the marks between their numbers, each
                /// a list of alternatives separated by `|` (the first
                /// written); empty for the default.
                #[serde(default)]
                reference_separators: Option<ReferenceSeparators>,
                /// Bible references: which names books go by: `bible` (the
                /// Bible's own), `application` (the interface's language)
                /// or `english`.
                #[serde(default)]
                book_names: Option<BookNames>,
                /// Custom slides added to a service move on by themselves
                /// after this many seconds, and go round again; 0 waits for
                /// the operator.
                #[serde(default)]
                slides_advance: Option<f64>,
                /// How long a new countdown runs, in seconds.
                #[serde(default)]
                countdown_seconds: Option<u32>,
                /// Songs: show the words in capitals on every screen,
                /// leaving the songs unchanged.
                #[serde(default)]
                song_capitals: Option<bool>,
                /// Songs: a cover slide (the title, authors and copyright)
                /// before the words, for songs that don't choose for
                /// themselves.
                #[serde(default)]
                song_cover: Option<bool>,
                /// The copyright footer, as a template: fields in braces
                /// (`{title}`, `{authors}`, `{words}`, `{music}`,
                /// `{translation}`, `{copyright}`, `{ccli}`, `{songbook}`,
                /// `{licence}`), lines separated by a line break; a line
                /// whose field has nothing to show is left out. Empty for
                /// Opal's standard footer. A theme's own template wins.
                #[serde(default)]
                song_footer: Option<String>,
                /// Bible passages' footer, as a template: `{passage}`,
                /// `{bible}`, `{abbreviation}`, `{attribution}`. Empty for
                /// Opal's standard one (the Bible's attribution line).
                #[serde(default)]
                bible_footer: Option<String>,
                /// Bible passages' reference line, as a template with the
                /// same fields as `bible_footer`. Empty for Opal's standard
                /// one (the reference and the Bible's abbreviation).
                #[serde(default)]
                bible_reference: Option<String>,
                /// Songs: saving a song changes it in the open service, and
                /// in Preview and Live when they show it; when off, the
                /// open service keeps the words its entries had.
                #[serde(default)]
                update_service_on_edit: Option<bool>,
                /// What new services are called, with placeholders for
                /// their date and time: `{weekday}`, `{date}`, `{day}`,
                /// `{month}`, `{year}`, `{time}` and `{time of day}`
                /// (morning, afternoon or evening). Empty for the standard
                /// name.
                #[serde(default)]
                service_name: Option<String>,
                /// The day services are usually on, which a new service is
                /// dated: `monday` to `sunday`, or `today`.
                #[serde(default)]
                service_day: Option<ServiceDay>,
                /// The time services usually start, `HH:MM` (24-hour).
                #[serde(default)]
                service_time: Option<String>,
                /// The folder services are saved in and opened from to
                /// begin with, as an absolute path; empty for the Documents
                /// folder.
                #[serde(default)]
                service_folder: Option<String>,
                /// The transition when one item replaces another live, unless a
                /// service entry chooses its own: `cut`, `fade`,
                /// `through-black`, `blur-in`, `drop-in`, `fade-and-scale`,
                /// `rise`, `reveal`, `film-dissolve`, `slide`, `wipe`, `cover`,
                /// `uncover`, `split`, `zoom`, `circle`, `diamond`, `box`,
                /// `plus`, `clock`, `wedge`, `wheel`, `blinds`, `checkerboard`,
                /// `bars`, `strips`, `comb`, `newsflash`, `dissolve`, `flash`,
                /// `ripple`, `honeycomb`, `glitter`, `shred`, `window`, `cube`,
                /// `flip`, `doors`, `pan`, `ferris-wheel`, `conveyor`, `gallery`
                /// or `fly-through`; empty
                /// for the new item's theme's own.
                #[serde(default)]
                item_transition: Option<String>,
                /// With `item_transition`: how long it takes, in seconds
                /// (0 to 10).
                #[serde(default)]
                item_transition_seconds: Option<f64>,
                /// With `item_transition`: `left`, `right`, `up` or `down`
                /// (slide).
                #[serde(default)]
                item_transition_direction: Option<String>,
            },
        }

        /// Writes songs or custom slides as OpenLyrics XML files, which
        /// other worship programs read: titles, authors, copyright, CCLI
        /// number, songbooks, topics, the verse order, sections,
        /// translations, chords and formatting.
        ExportOpenLyrics {
            id: "library.export_openlyrics",
            fluent: "command-library-export-openlyrics",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The ids of the songs or custom slides; empty for every
                /// song in the library.
                #[serde(default)]
                items: Vec<String>,
                /// Where to write, as an absolute path: an existing folder,
                /// where each goes in a file named after its title and
                /// authors; or, for one item, the file itself (usually
                /// ending in `.xml`).
                path: String,
            },
        }

        /// Opens the library in a folder (one with a `library.opal-library`
        /// file). Only files that changed since it was last opened on this
        /// computer are read. Undo history for the previous library is
        /// dropped.
        OpenLibrary {
            id: "library.open",
            fluent: "command-library-open",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library folder, as an absolute path.
                path: String,
            },
        }

        /// Makes a new, empty library in a folder (created if needed) and
        /// opens it.
        CreateLibrary {
            id: "library.create",
            fluent: "command-library-create",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The folder, as an absolute path.
                path: String,
                /// The library's name.
                name: String,
            },
        }

        /// Saves a whole item, creating it or replacing the saved one with
        /// the same id. A new item gets a file named after its title; an
        /// item without an `id` gets a new one (the `library_item_added`
        /// event says which). Style snapshots and `modified` are brought up
        /// to date. Items with validation errors, and items made by a newer
        /// version of Opal, are refused. Saving an unchanged item changes
        /// nothing.
        SaveItem {
            id: "library.save_item",
            fluent: "command-library-save-item",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item in Opal's file format (`opal-item` version 1),
                /// such as the `item` from `library.get_item`.
                item: serde_json::Value,
            },
        }

        /// Marks an item as a favourite, or not, to find it quickly.
        SetFavourite {
            id: "library.set_favourite",
            fluent: "command-library-set-favourite",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// Whether it is a favourite.
                favourite: bool,
                /// Other items to mark the same way, by id, as one change to
                /// undo.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Moves an item's file (every file, if it is in conflict) to the
        /// library's trash, where it stays for 30 days.
        DeleteItem {
            id: "library.delete_item",
            fluent: "command-library-delete-item",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// Other items to delete with it, by id, as one change to
                /// undo.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Copies an item as a new item with a new id. The
        /// `library_item_added` event gives the copy's id.
        DuplicateItem {
            id: "library.duplicate_item",
            fluent: "command-library-duplicate-item",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item to copy.
                id: String,
                /// The copy's title. Defaults to the original's.
                #[serde(default)]
                title: Option<String>,
            },
        }

        /// Gives an item a new title. Its file keeps its name and its id
        /// stays the same, so services and items that use it are
        /// unchanged.
        RenameItem {
            id: "library.rename_item",
            fluent: "command-library-rename-item",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// Its new title.
                title: String,
            },
        }

        /// Chooses how a presentation file is shown: `drawn` (Opal reads
        /// the file and draws its slides itself; `PowerPoint` `.pptx` and
        /// `.ppsx` files only), `live` (in its own app, which Opal moves
        /// through) or `images` (as pictures an app makes of its slides).
        /// Without one it goes back to the usual way for its kind of
        /// file.
        SetPresentationShow {
            id: "library.set_presentation_show",
            fluent: "command-library-set-presentation-show",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The presentation's id.
                id: String,
                /// `drawn`, `live` or `images`; null for the usual way.
                #[serde(default)]
                show: Option<String>,
            },
        }

        /// Says whether a presentation's slides move on by themselves
        /// after the times its file sets, when Opal draws it: on or off
        /// for this presentation, or, without `timings`, as the
        /// computer's setting says (`settings.set_presentations`).
        SetPresentationTimings {
            id: "library.set_presentation_timings",
            fluent: "command-library-set-presentation-timings",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The presentation's id.
                id: String,
                /// On or off; null to follow the computer's setting.
                #[serde(default)]
                timings: Option<bool>,
            },
        }

        /// Says whether a presentation's speaker notes show beside its
        /// slides in Preview and Live: shown or hidden for this
        /// presentation, or, without `notes`, as the computer's setting
        /// says (`settings.set_presentations`).
        SetPresentationNotes {
            id: "library.set_presentation_notes",
            fluent: "command-library-set-presentation-notes",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The presentation's id.
                id: String,
                /// Shown or hidden; null to follow the computer's setting.
                #[serde(default)]
                notes: Option<bool>,
            },
        }

        /// Deals with a font a presentation Opal draws names. With
        /// `file`, that font file is copied into the library and used
        /// for the font; with `replacement`, that font is used in its
        /// place; with neither, the font goes back to being looked for
        /// on each computer. The choice is kept in the item, so it goes
        /// wherever the item goes.
        SetPresentationFont {
            id: "library.set_presentation_font",
            fluent: "command-library-set-presentation-font",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The presentation's id.
                id: String,
                /// The font's name, as the file has it.
                font: String,
                /// The font to use in its place.
                #[serde(default)]
                replacement: Option<String>,
                /// A font file (`.ttf`, `.otf` or `.ttc`) to use for it.
                #[serde(default)]
                file: Option<String>,
            },
        }

        /// Makes a new theme: a copy of one of Opal's starter themes
        /// (`Evening`, `Daylight`, `High Contrast`, `Lower Third` or
        /// `Scripture`, by title or id), or without one a plain theme with
        /// white words on black. The `library_item_added` event gives its
        /// id.
        NewTheme {
            id: "library.new_theme",
            fluent: "command-library-new-theme",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The new theme's title.
                title: String,
                /// The starter theme to start from, by title or id; none
                /// for a plain theme.
                #[serde(default)]
                starter: Option<String>,
            },
        }

        /// Adds presentation files to the library: PDFs, PowerPoint, Keynote
        /// and Impress files. Each file is imported in turn: a file still
        /// in cloud storage is downloaded first, then its slides are made
        /// into pictures, and only then is it copied into the library,
        /// beside a new item named after it (and its pictures). A file that
        /// fails is not added. Each file's progress is announced with
        /// `presentation_import_changed`; `library.cancel_import` stops
        /// one or all of them. Answers once every file has finished; fails
        /// when none were added.
        AddPresentation {
            id: "library.add_presentation",
            fluent: "command-library-add-presentation",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The files, as absolute paths.
                paths: Vec<String>,
            },
        }

        /// Stops importing presentation files (`library.add_presentation`):
        /// one file, by the `job` its `presentation_import_changed` events
        /// carry, or every file waiting or being imported. Nothing of a
        /// stopped file is kept. Also stops a `library.import`, by the
        /// `job` its `library_import_progress` events carry (or with no
        /// job): what it had already added stays.
        CancelImport {
            id: "library.cancel_import",
            fluent: "command-library-cancel-import",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The import to stop; none stops them all.
                #[serde(default)]
                job: Option<u64>,
            },
        }

        /// Adds a web page to the library, to show over an output.
        AddWebPage {
            id: "library.add_web_page",
            fluent: "command-library-add-web-page",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its title, such as "Notices".
                title: String,
                /// Its address (https, or http on a local network).
                url: String,
            },
        }

        /// Adds a live feed to the library: a camera or capture device on
        /// this computer, by its name in `output.list` (`cameras`), or a
        /// network stream by its address (`srt://`, `rtmp://`, `rtsp://`,
        /// or an `https://` playlist). Give one or the other.
        AddLiveFeed {
            id: "library.add_live_feed",
            fluent: "command-library-add-live-feed",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its title, such as "Stage camera".
                title: String,
                /// The camera's name.
                #[serde(default)]
                camera: Option<String>,
                /// Or the stream's address.
                #[serde(default)]
                url: Option<String>,
                /// Or an NDI source's name, as `output.list` lists it
                /// (`ndi_sources`). NDI must be on to show it.
                #[serde(default)]
                ndi: Option<String>,
            },
        }

        /// Adds a sound file to a song as one of its tracks (a backing,
        /// guide or rehearsal track): copies it into the song's `.files`
        /// folder and saves the song.
        AddTrack {
            id: "library.add_track",
            fluent: "command-library-add-track",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The song's id.
                item: String,
                /// The sound file, as an absolute path.
                path: String,
                /// What it is, such as "Backing track".
                #[serde(default)]
                name: Option<String>,
            },
        }

        /// Copies a file (an image, video, audio or font) into the
        /// library. Each file is stored once, however many items use it.
        /// The `library_asset_added` event gives the `blake3:` reference
        /// to use in an item; saving an item that uses it puts it in its
        /// place under its own name. A file no item uses goes to the trash
        /// after a day.
        AddAsset {
            id: "library.add_asset",
            fluent: "command-library-add-asset",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The file to add, as an absolute path.
                path: String,
            },
        }

        /// Adds pictures, videos and sound files to the library: each file
        /// gets a media item named after it, in the folder for the month,
        /// and is copied beside it. The events name the new items. Files Opal doesn't know by
        /// their extension are left out; if none were added, that is
        /// `not_media`.
        AddMedia {
            id: "library.add_media",
            fluent: "command-library-add-media",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The files, as absolute paths.
                paths: Vec<String>,
            },
        }

        /// Resolves a conflict (several files with one item id, from
        /// `library.list_conflicts`): keep one file and move the others to
        /// the trash, make one file a separate item with a new id, or add
        /// one file's song or slides to another as a new variation.
        ResolveConflict {
            id: "library.resolve_conflict",
            fluent: "command-library-resolve-conflict",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item id the files share.
                id: String,
                /// What to do.
                action: ConflictAction,
                /// The file to keep, to make separate, or to add as a
                /// variation, relative to the library folder.
                file: String,
                /// For `add_as_variation`: the file that gains the
                /// variation. Defaults to the primary file (or, if `file` is
                /// the primary, the other file).
                #[serde(default)]
                into: Option<String>,
                /// For `add_as_variation`: the variation's name. Defaults to
                /// the title in `file`.
                #[serde(default)]
                name: Option<String>,
            },
        }

        /// Rebuilds the open library's search index from its files. The
        /// index is kept up to date by itself; this is for when it seems
        /// wrong. Every file is read, so cloud-only files are downloaded.
        Reindex {
            id: "library.reindex",
            fluent: "command-library-reindex",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Writes an `.opal-pack` file of items with everything they use
        /// (styles, themes and assets), to send to someone else.
        ExportPack {
            id: "library.export_pack",
            fluent: "command-library-export-pack",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The ids of the items to put in the pack.
                #[serde(default)]
                items: Vec<String>,
                /// Every item in the library instead (`items` is then
                /// ignored).
                #[serde(default)]
                all: bool,
                /// Where to write it, as an absolute path (usually ending
                /// in `.opal-pack`).
                path: String,
            },
        }

        /// Brings the items in an `.opal-pack` file into the open library.
        /// Assets the library already has are not copied again. Use
        /// `library.inspect_pack` first to see clashes; anything not
        /// chosen gets its default.
        ImportPack {
            id: "library.import_pack",
            fluent: "command-library-import-pack",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The pack, as an absolute path.
                path: String,
                /// For items whose id the library already has, by the
                /// pack's item id.
                #[serde(default)]
                items: BTreeMap<String, PackItemChoice>,
                /// For styles whose name the library already uses, by the
                /// pack's style id.
                #[serde(default)]
                styles: BTreeMap<String, PackStyleChoice>,
            },
        }

        /// Takes a library off this computer's list (`library.list`). Its
        /// folder and files stay as they are. The open library, and the
        /// only one, can't be taken off: open another first.
        ForgetLibrary {
            id: "library.forget",
            fluent: "command-library-forget",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library's folder, as `library.list` gives it.
                path: String,
            },
        }

        /// Renames a library this computer knows (open or not). Its folder
        /// keeps its name.
        RenameLibrary {
            id: "library.rename",
            fluent: "command-library-rename",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library's folder, as `library.list` gives it.
                path: String,
                /// Its new name.
                name: String,
            },
        }

        /// Sets a library's history settings (open or not): whether several
        /// people use it from a shared folder, how many earlier versions of
        /// each item it keeps, and whether changes need the person's name.
        SetLibraryHistory {
            id: "library.set_history",
            fluent: "command-library-set-history",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library's folder, as `library.list` gives it.
                path: String,
                /// Several people use it from a shared folder.
                shared: bool,
                /// How many earlier versions of each item to keep, 0 to 50.
                versions_to_keep: u32,
                /// Adding, changing or removing items needs a name.
                require_contributor_name: bool,
            },
        }

        /// Makes a kept version of an item the current one, through an
        /// ordinary save, so it can be undone. Arrangements added since
        /// that version are kept.
        MakeVersionCurrent {
            id: "item.make_version_current",
            fluent: "command-item-make-version-current",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// The version, as `item.list_versions` names it.
                version: String,
            },
        }

        /// Saves a kept version of an item as a new item with a new id. The
        /// `library_item_added` event gives its id.
        CopyVersionAsNew {
            id: "item.copy_version_as_new",
            fluent: "command-item-copy-version-as-new",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// The version, as `item.list_versions` names it.
                version: String,
                /// The copy's title, such as “Amazing Grace (copy)”.
                /// Defaults to the version's title.
                #[serde(default)]
                title: Option<String>,
            },
        }

        /// Moves a library's folder into another folder, keeping its name,
        /// and opens it there if it was open. On the same disk this is one
        /// step; otherwise everything is copied first (announced with
        /// `library_move_progress`), and the old folder is removed only once
        /// the copy is whole, so a library is never left half moved.
        MoveLibrary {
            id: "library.move",
            fluent: "command-library-move",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library's folder, as `library.list` gives it.
                path: String,
                /// The folder to move it into, as an absolute path.
                into: String,
            },
        }

        /// Looks at every file in the library again and picks up changes
        /// made outside Opal.
        Rescan {
            id: "library.rescan",
            fluent: "command-library-rescan",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Shows an item's file in the computer's file manager (Finder,
        /// File Explorer and so on), with the file selected: for a picture,
        /// video, sound or presentation, the file it shows; for anything
        /// else, its `.opal` file. Changes nothing.
        ShowInFolder {
            id: "library.show_in_folder",
            fluent: "command-library-show-in-folder",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// Other items to show, by id. Each folder opens once, with
                /// its items selected.
                #[serde(default)]
                others: Vec<String>,
            },
        }

        /// Shows files of the library in the computer's file manager
        /// (Finder, File Explorer and so on), selected: such as files that
        /// can't be read (`library.state`'s `unreadable`), which have no
        /// item. Changes nothing.
        ShowLibraryFiles {
            id: "library.show_files",
            fluent: "command-library-show-files",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The files, relative to the library folder, as
                /// `library.state` lists them.
                paths: Vec<String>,
            },
        }

        /// Opens a library's folder in the computer's file manager
        /// (Finder, File Explorer and so on). Changes nothing.
        ShowLibraryFolder {
            id: "library.show_folder",
            fluent: "command-library-show-folder",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// A library this computer knows, by its folder as
                /// `library.list` gives it; the open library when null.
                path: Option<String>,
            },
        }

        /// Moves files that can't be read (`library.state`'s
        /// `unreadable`) to the library's trash, where they stay for 30
        /// days, so the library stops listing them. Any other file is
        /// refused.
        TrashUnreadableFiles {
            id: "library.trash_unreadable",
            fluent: "command-library-trash-unreadable",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The files, relative to the library folder, as
                /// `library.state` lists them.
                paths: Vec<String>,
            },
        }

        /// Makes a PDF copy of a PowerPoint, Keynote or Impress
        /// presentation in the library, as a new presentation item named
        /// like it (the `library_item_added` event gives its id). The app
        /// that converts it is the one that would show it: PowerPoint or
        /// Keynote, else LibreOffice, where installed and used
        /// (`settings.presentation_apps`). It may take a minute for a large
        /// presentation. A PDF shows on any computer, without the app.
        ConvertToPdf {
            id: "library.convert_to_pdf",
            fluent: "command-library-convert-to-pdf",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The presentation item's id.
                id: String,
            },
        }

        /// Opens a presentation's file, the library's own copy, in the app
        /// the computer uses for it, to be edited there. When the file is
        /// saved, Opal reads it again: the item follows its file, and its
        /// slides are drawn afresh. The file the presentation was added
        /// from is not changed.
        EditPresentationFile {
            id: "library.edit_presentation_file",
            fluent: "command-library-edit-presentation-file",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The presentation item's id.
                id: String,
            },
        }

        /// Opens a PowerPoint presentation from the library in PowerPoint,
        /// with its Set Up Show window, for choosing how its slide show runs
        /// there (the screen, Presenter View, timings and so on). Changes
        /// nothing in Opal. On
        /// macOS, Opal needs to be allowed to control the computer
        /// (Privacy & Security, then Accessibility).
        SetUpSlideShow {
            id: "library.set_up_slide_show",
            fluent: "command-library-set-up-slide-show",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The presentation item's id.
                id: String,
            },
        }

        /// Makes a folder in the Media or Presentations tab: a real folder
        /// inside the library's `media/` or `presentations/` folder, so it
        /// shows in the computer's file manager too. Folders inside folders
        /// are written with `/` (`Backgrounds/Christmas`); missing folders
        /// above it are made as well.
        CreateFolder {
            id: "library.create_folder",
            fluent: "command-library-create-folder",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
                /// The folder's path in the tab, such as `Backgrounds` or
                /// `Backgrounds/Christmas`.
                path: String,
            },
        }

        /// Renames a folder of the Media or Presentations tab. Everything in
        /// it stays in it, and items keep their ids.
        RenameFolder {
            id: "library.rename_folder",
            fluent: "command-library-rename-folder",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
                /// The folder's path in the tab, as `library.folders` gives
                /// it.
                path: String,
                /// Its new name (just the name, without the folders above).
                name: String,
            },
        }

        /// Deletes a folder of the Media or Presentations tab. Nothing in it
        /// is deleted: its items and folders move up into the folder above
        /// (undo puts them back).
        DeleteFolder {
            id: "library.delete_folder",
            fluent: "command-library-delete-folder",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
                /// The folder's path in the tab.
                path: String,
            },
        }

        /// Moves items of the Media or Presentations tab into one of the
        /// tab's folders, or back to the top. Their files move; their ids
        /// stay the same, so services and sets that use them are unchanged.
        MoveToFolder {
            id: "library.move_to_folder",
            fluent: "command-library-move-to-folder",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The items' ids.
                items: Vec<String>,
                /// The folder's path in their tab (`library.folders`), or
                /// empty for the top of the tab.
                folder: String,
            },
        }

        /// Sets an item's tags: words to group and find it by, such as
        /// "Christmas". The Media and Presentations tabs filter by them,
        /// and searching finds them. Spaces at the ends are removed, and a
        /// tag given twice (ignoring case) is kept once.
        SetTags {
            id: "library.set_tags",
            fluent: "command-library-set-tags",
            scope: Edit,
            undoable: true,
            shortcuts: [],
            args: {
                /// The item's id.
                id: String,
                /// Its tags, replacing any it had. Empty removes them all.
                tags: Vec<String>,
                /// Other items to change the same way, by id, as one change
                /// to undo.
                #[serde(default)]
                others: Vec<String>,
                /// Adds `tags` to each item's own and takes `remove` away,
                /// instead of replacing them: for items with different tags.
                #[serde(default)]
                merge: bool,
                /// With `merge`, the tags to take away.
                #[serde(default)]
                remove: Vec<String>,
            },
        }

        /// Saves a search of the Media or Presentations tab under a name,
        /// in the library (so everyone using it sees it): the words, folder,
        /// tags and types. Saving under a name the tab already uses
        /// (ignoring case) replaces that search.
        SaveFilter {
            id: "library.save_filter",
            fluent: "command-library-save-filter",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
                /// Its name, such as "Christmas loops".
                name: String,
                /// The words to search for.
                #[serde(default)]
                query: String,
                /// Only items in this folder of the tab and the folders in
                /// it.
                #[serde(default)]
                folder: Option<String>,
                /// Only items with all of these tags.
                #[serde(default)]
                tags: Vec<String>,
                /// Only these types, such as `video`; every type when empty.
                #[serde(default)]
                types: Vec<String>,
                /// Only favourites.
                #[serde(default)]
                favourites: bool,
            },
        }

        /// Deletes a saved search of the Media or Presentations tab.
        DeleteFilter {
            id: "library.delete_filter",
            fluent: "command-library-delete-filter",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
                /// Its name.
                name: String,
            },
        }

        /// Adds a language of the library's own, such as a local creole, so
        /// songs can be translated into it, or renames one. Everyone using
        /// the library sees its name.
        AddLanguage {
            id: "library.add_language",
            fluent: "command-library-add-language",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its tag, with a private-use part: `en-x-kriol` is spell
                /// checked as English, `und-x-kriol` not at all.
                tag: String,
                /// Its name, such as "Kriol".
                name: String,
            },
        }

        /// Opens a library item in the editor window (opening the window, or
        /// bringing it to the front), for someone to change it there.
        /// Pictures, videos, sounds, presentations, web pages and live feeds
        /// open in a small details dialog in the main window instead: their
        /// title, tags and a picture's, video's or sound's own details. The
        /// item must be in the open library. Changes are only saved when the
        /// person saves them (`library.save_item`).
        OpenEditor {
            id: "editor.open",
            fluent: "command-editor-open",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The item's id.
                #[serde(default)]
                id: String,
                /// A service entry showing the item: the editor changes
                /// the entry's own copy for this service only
                /// (`service.edit_here`), not the library's item. For a
                /// loop only in this service, give the entry and leave `id`
                /// empty.
                #[serde(default)]
                entry: Option<String>,
            },
        }

        /// Closes the item in the editor, and the editor window. Changes
        /// that were not saved are lost.
        CloseEditor {
            id: "editor.close",
            fluent: "command-editor-close",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Transposes the song open in the editor up a semitone. Without
        /// `arrangement`, every chord moves (in the words, the
        /// arrangements' own words and the translations), spelled with the
        /// sharps or flats of the new key, and the song's key moves with
        /// them. With an arrangement's id, only that arrangement's key
        /// moves: its chords are shown transposed from the song's key.
        /// The change is made in the editor; it is kept when the song is
        /// saved (`library.save_item`).
        TransposeUp {
            id: "editor.transpose_up",
            fluent: "command-editor-transpose-up",
            scope: Edit,
            undoable: false,
            shortcuts: ["Mod+Alt+Up"],
            args: {
                /// The id of the arrangement whose key moves; leave it out
                /// for the whole song.
                #[serde(default)]
                arrangement: Option<String>,
            },
        }

        /// Transposes the song open in the editor down a semitone, as
        /// `editor.transpose_up` does up.
        TransposeDown {
            id: "editor.transpose_down",
            fluent: "command-editor-transpose-down",
            scope: Edit,
            undoable: false,
            shortcuts: ["Mod+Alt+Down"],
            args: {
                /// The id of the arrangement whose key moves; leave it out
                /// for the whole song.
                #[serde(default)]
                arrangement: Option<String>,
            },
        }

        /// Shows or hides chords in the song editor's words, on this
        /// computer (`settings.set_chords` with `show_in_editor`). Hidden
        /// chords are kept, and move with their words as the words are
        /// changed.
        ToggleEditorChords {
            id: "editor.toggle_chords",
            fluent: "command-editor-toggle-chords",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Turns Automatic numbering on or off in the song editor's section
        /// menu, on this computer. While it is on, a new section takes the
        /// number that keeps each type in ascending order from the top, and
        /// the sections below it are renumbered (with every verse order and
        /// arrangement that names them); while it is off, a new section has
        /// no number.
        ToggleSectionNumbering {
            id: "editor.toggle_section_numbering",
            fluent: "command-editor-toggle-section-numbering",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Puts the copyright symbol © at the start of the copyright of the
        /// song open in the editor, followed by a space, unless it starts
        /// with one already, and puts the cursor after it to carry on
        /// typing. Saved with the song.
        InsertCopyright {
            id: "editor.insert_copyright",
            fluent: "command-editor-insert-copyright",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Changes how the song or slides open in the editor look, for one
        /// slide, a section or every slide, over the item's theme.
        /// `changes` is written as one level of an item's changes to its
        /// theme (`docs/format/theme.md`): `master` (the layout),
        /// `background` (`kind`, `color`, `gradient`, `asset`, `fit`,
        /// `focus`, `filters`), `footer` (shown or not), `transition` and
        /// `layers` (changes to layers by id), plus `words`, changes to the
        /// text layer that shows the slide's words (`{"format": {"size":
        /// 0.06}}`). Groups merge member by member; null removes a
        /// property here and in every section and slide under it, so it
        /// follows the theme again. Without `section`, the slide the
        /// cursor is in. Made in the editor, where Undo takes it back; kept
        /// when the item is saved (`library.save_item`).
        ChangeSlide {
            id: "editor.change_slide",
            fluent: "command-editor-change-slide",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// What the change is for: `slide`, `section` or `item`.
                apply_to: SlideScope,
                /// The changes, such as `{"words": {"opacity": 0.8}}`.
                changes: serde_json::Value,
                /// The section's id; leave it out for the cursor's.
                #[serde(default)]
                section: Option<String>,
                /// The slide's index within the section, from 0; leave it
                /// out for the cursor's (or the first).
                #[serde(default)]
                slide: Option<usize>,
            },
        }

        /// Takes away every change to the theme made for one slide, a
        /// section (with its slides) or the whole item (every slide), in
        /// the song or slides open in the editor, so they look as the
        /// theme does again. The item keeps the theme it chose. Without
        /// `section`, the slide the cursor is in. Undo takes it back.
        ResetSlide {
            id: "editor.reset_slide",
            fluent: "command-editor-reset-slide",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to reset: `slide`, `section` or `item`.
                apply_to: SlideScope,
                /// The section's id; leave it out for the cursor's.
                #[serde(default)]
                section: Option<String>,
                /// The slide's index within the section, from 0; leave it
                /// out for the cursor's.
                #[serde(default)]
                slide: Option<usize>,
            },
        }

        /// Takes away the changes to the theme in one group of the song
        /// and slides editor's slide look (`text_box`, `typography`,
        /// `outline`, `shadow`, `background`, `effects`, `footer` or
        /// `slide`) made for one slide, a section or the whole item, in the
        /// song or slides open in the editor, as the group's reset does. Changes made for a wider scope are kept; a section's or
        /// the item's reset also takes the group's changes away from the
        /// sections and slides under it. Without `section`, the slide the
        /// cursor is in. Undo takes it back.
        ResetGroup {
            id: "editor.reset_group",
            fluent: "command-editor-reset-group",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// What to reset: `slide`, `section` or `item`.
                apply_to: SlideScope,
                /// The group.
                group: SlideGroup,
                /// The section's id; leave it out for the cursor's.
                #[serde(default)]
                section: Option<String>,
                /// The slide's index within the section, from 0; leave it
                /// out for the cursor's.
                #[serde(default)]
                slide: Option<usize>,
            },
        }

        /// Puts one group of settings of the theme open in the editor back
        /// as a new plain theme (`library.new_theme` without a starter)
        /// has them: `background`, `transition`, or a text layer's `font`,
        /// `paragraph`, `outline`, `shadow`, `fitting` or `position`. A
        /// text layer's group is for `layer`, or the layer the theme
        /// editor's Text page shows. Made in the editor, where Undo takes
        /// it back; kept when the theme is saved.
        ResetThemeGroup {
            id: "theme.reset_group",
            fluent: "command-theme-reset-group",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The group.
                group: ThemeGroup,
                /// The text layer's id (such as `lyrics`); leave it out for
                /// the one the Text page shows.
                #[serde(default)]
                layer: Option<String>,
            },
        }

        /// Adds an empty loop to the library (its Loops tab), to fill in
        /// the editor. The `library_item_added` event gives its id.
        NewLibraryLoop {
            id: "loops.new",
            fluent: "command-loops-new",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// Its title, such as "Before the service".
                title: String,
            },
        }

        /// Adds library items to the loop open in the editor: custom
        /// slides, pictures, videos, presentations and PDFs, countdowns and
        /// web pages (anything else is refused). Made in the editor, where
        /// Undo takes it back; kept when the loop is saved
        /// (`library.save_item`, or `service.edit_here` for a service's
        /// loop).
        AddLoopItems {
            id: "loop.add_items",
            fluent: "command-loop-add-items",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library items, by id, in order.
                items: Vec<String>,
                /// Where they go (0 is first); the end when absent.
                #[serde(default)]
                at: Option<usize>,
            },
        }

        /// Takes items out of the loop open in the editor. The library's
        /// items stay as they are.
        RemoveLoopItems {
            id: "loop.remove_items",
            fluent: "command-loop-remove-items",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's items, by id (`service.state` lists them,
                /// such as `i2`).
                items: Vec<String>,
            },
        }

        /// Moves items of the loop open in the editor to another place,
        /// together, in the order they are in.
        MoveLoopItems {
            id: "loop.move_items",
            fluent: "command-loop-move-items",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's items, by id.
                items: Vec<String>,
                /// Their new place (0 is first), counted without them.
                to: usize,
            },
        }

        /// Sets how long items of the loop open in the editor show: give
        /// `seconds` (0.5 to 3600), `until_end` (videos and countdowns
        /// only), or `default` (the loop's Default; for videos and
        /// countdowns that is until they end). With `all`, sets the loop's
        /// Default instead (seconds, or `default` for 8 sec) and clears
        /// every item's own time.
        SetLoopTiming {
            id: "loop.set_timing",
            fluent: "command-loop-set-timing",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's items, by id; leave it out with `all`.
                #[serde(default)]
                items: Vec<String>,
                /// Set the loop's Default, for every item.
                #[serde(default)]
                all: bool,
                /// Seconds on screen (for a presentation, each page).
                #[serde(default)]
                seconds: Option<f64>,
                /// Until it ends: videos and countdowns.
                #[serde(default)]
                until_end: bool,
                /// The loop's Default.
                #[serde(default)]
                default: bool,
            },
        }

        /// Sets the transition into items of the loop open in the editor,
        /// as `loop.set_timing` does their time: a `transition`, or
        /// `default` for the loop's Default. With `all`, sets the loop's
        /// Default (`default`: each slide's own) and clears every item's
        /// own transition.
        SetLoopTransition {
            id: "loop.set_transition",
            fluent: "command-loop-set-transition",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's items, by id; leave it out with `all`.
                #[serde(default)]
                items: Vec<String>,
                /// Set the loop's Default, for every item.
                #[serde(default)]
                all: bool,
                /// `cut`, `fade`, `through-black`, `blur-in`, `drop-in`,
                /// `fade-and-scale`, `rise`, `reveal`, `film-dissolve`, `slide`, `wipe`,
                /// `cover`, `uncover`, `split`, `zoom`, `circle`, `diamond`,
                /// `box`, `plus`, `clock`, `wedge`, `wheel`, `blinds`,
                /// `checkerboard`, `bars`, `strips`, `comb`, `newsflash`,
                /// `dissolve`, `flash`, `ripple`, `honeycomb`, `glitter`,
                /// `shred`, `window`, `cube`, `flip`, `doors`, `pan`,
                /// `ferris-wheel`, `conveyor`, `gallery` or `fly-through`.
                #[serde(default)]
                transition: Option<String>,
                /// With `transition`: how long it takes, in seconds (0 to
                /// 10).
                #[serde(default)]
                transition_seconds: Option<f64>,
                /// With `transition`: the way it goes, for a kind that goes one:
                /// `left`, `right`, `up` or `down`; `in` or `out`; `horizontal`
                /// or `vertical`; or a corner such as `down-right`.
                #[serde(default)]
                transition_direction: Option<String>,
                /// The loop's Default.
                #[serde(default)]
                default: bool,
            },
        }

        /// Puts items of the loop open in the editor back to the loop's
        /// Default time and transition (Reset timing/transition).
        ResetLoopItems {
            id: "loop.reset_items",
            fluent: "command-loop-reset-items",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's items, by id.
                items: Vec<String>,
            },
        }

        /// Sets how many rounds the loop open in the editor goes, and what
        /// shows after the last: `last` (stay on the last item), `black`,
        /// `theme` (the theme's background) or `next` (the next service
        /// item).
        SetLoopRepeat {
            id: "loop.set_repeat",
            fluent: "command-loop-set-repeat",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The number of rounds (1 to 999); leave it out for ever.
                #[serde(default)]
                times: Option<u32>,
                /// What shows after the last round.
                #[serde(default)]
                then: crate::LoopEnd,
            },
        }

        /// Changes one item of the loop open in the editor: a
        /// presentation's pages, a video's sound, or whether a countdown
        /// ends the loop. Only the details given change.
        SetLoopItem {
            id: "loop.set_item",
            fluent: "command-loop-set-item",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The loop's item, by id.
                item: String,
                /// A presentation's pages, such as `1-3,5`; empty for every
                /// page.
                #[serde(default)]
                pages: Option<String>,
                /// A video's sound.
                #[serde(default)]
                sound: Option<bool>,
                /// A countdown ends the loop when it reaches zero.
                #[serde(default)]
                ends_loop: Option<bool>,
            },
        }

        /// Copies items from the open library into another library on this
        /// computer, or from another into the open one, with what they use (themes, styles and files). An item
        /// the other library has becomes its newest version there, keeping
        /// who made it and when; arrangements there that the copy hasn't
        /// stay. Items that look like ones there (the same CCLI number, or
        /// the same title) stop the copy with `lookalike_found` unless
        /// `add_anyway`. An arrangement both have that differs stops it with
        /// `arrangements_differ` until `arrangements` chooses for it
        /// (`library.differing_arrangements` lists them).
        CopyItems {
            id: "library.copy_items",
            fluent: "command-library-copy-items",
            scope: Edit,
            undoable: false,
            shortcuts: [],
            args: {
                /// The items, by id.
                items: Vec<String>,
                /// The library to copy to, by folder as `library.list` gives
                /// it.
                to: String,
                /// Copy from this library (by folder) into the open one,
                /// which `to` then names; leave it out to copy from the
                /// open library.
                #[serde(default)]
                from: Option<String>,
                /// Add items that look like ones there as well.
                #[serde(default)]
                add_anyway: bool,
                /// Copy this kept version of the one item, as
                /// `item.list_versions` names it, instead of its current
                /// one. The copy carries that version alone.
                #[serde(default)]
                version: Option<String>,
                /// What to do with each arrangement that differs.
                #[serde(default, skip_serializing_if = "Vec::is_empty")]
                arrangements: Vec<ArrangementChoice>,
            },
        }

        /// Opens an item's history: the earlier versions its library keeps.
        ShowHistory {
            id: "item.show_history",
            fluent: "command-item-show-history",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The item, by id.
                id: String,
            },
        }

        /// Opens What's new: what others changed in this computer's shared
        /// libraries.
        ShowSharedChanges {
            id: "library.show_changes",
            fluent: "command-library-show-changes",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// One library, by folder as `library.list` gives it; leave
                /// it out for the first with changes.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// Marks a shared library's changes as seen: from now on only later
        /// ones count.
        MarkSharedSeen {
            id: "library.mark_seen",
            fluent: "command-library-mark-seen",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The library, by folder as `library.list` gives it.
                library: String,
            },
        }

        /// Opens the search (Cmd/Ctrl+K) in the operator window, limited to
        /// one kind of library item when `scope` is given: `song`, `bible`
        /// (passages), `slides`, `media`, `presentation`, `countdown`, `web`,
        /// `camera`, `loop` or `theme`.
        OpenPalette {
            id: "palette.open",
            fluent: "command-palette-open",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The kind of item to search for; leave it out for
                /// everything.
                #[serde(default)]
                scope: Option<String>,
            },
        }

        /// Opens Opal's user guide in a window of its own on the computer
        /// Opal runs on (in the web browser where there is no web view):
        /// the contents, or the page about one topic. The guide
        /// comes with Opal and needs no internet connection. Changes
        /// nothing.
        OpenUserGuide {
            id: "app.open_user_guide",
            fluent: "command-app-open-user-guide",
            scope: Control,
            undoable: false,
            shortcuts: ["F1"],
            args: {
                /// The page to open, by name: `getting-started`,
                /// `main-window`, `library`, `song-editor`,
                /// `media-and-presentations`, `services`, `preview-and-live`,
                /// `bibles`, `themes`, `settings-and-shortcuts`,
                /// `integrations`, `importing` or `troubleshooting`. Leave it
                /// out for the contents.
                #[serde(default)]
                topic: Option<String>,
                /// Opens it in the computer's web browser rather than
                /// Opal's guide window.
                #[serde(default)]
                in_browser: bool,
            },
        }

        /// Opens the page where the newest release of Opal can be
        /// downloaded, in the web browser of the computer Opal runs on.
        /// `app.check_for_updates` says whether it is newer. Changes
        /// nothing.
        OpenDownloadPage {
            id: "app.open_download_page",
            fluent: "command-app-open-download-page",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }

        /// Shows a crash report's file in the file manager of the computer
        /// Opal runs on (Finder, File Explorer and so on), selected, so it
        /// can be attached to a bug report. `app.crash_reports` lists the
        /// reports not yet seen. Changes nothing.
        ShowCrashReport {
            id: "app.show_crash_report",
            fluent: "command-app-show-crash-report",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {
                /// The report's id, from `app.crash_reports`.
                id: String,
            },
        }

        /// Marks every crash report `app.crash_reports` lists as seen, so
        /// Opal stops showing them when it starts. Their files are kept
        /// (with the latest few reports) for `app.show_crash_report`.
        DismissCrashReports {
            id: "app.dismiss_crash_reports",
            fluent: "command-app-dismiss-crash-reports",
            scope: Control,
            undoable: false,
            shortcuts: [],
            args: {},
        }
    }

    queries {
        /// Returns what is in Preview: its slides, the slide chosen, the
        /// item, and the service entry it came from.
        GetPreviewState {
            id: "preview.state",
            fluent: "command-preview-state",
            scope: Read,
            shortcuts: [],
            output: PreviewState,
            args: {},
        }

        /// Returns the loaded slides, the live slide, whether the output is
        /// blanked, and the item the slides came from.
        GetLiveState {
            id: "live.state",
            fluent: "command-live-state",
            scope: Read,
            shortcuts: [],
            output: LiveState,
            args: {},
        }

        /// Returns the open service: its title, date, whether it is saved,
        /// its entries with planned start times, and the entry that is live.
        GetServiceState {
            id: "service.state",
            fluent: "command-service-state",
            scope: Read,
            shortcuts: [],
            output: ServiceState,
            args: {},
        }

        /// Lists the alert messages saved on this computer.
        ListAlerts {
            id: "alerts.list",
            fluent: "command-alerts-list",
            scope: Read,
            shortcuts: [],
            output: AlertList,
            args: {},
        }

        /// Returns this computer's settings, such as the CCLI licence number.
        GetSettings {
            id: "settings.get",
            fluent: "command-settings-get",
            scope: Read,
            shortcuts: [],
            output: Settings,
            args: {},
        }

        /// Reads a settings file made by `settings.export` and says which of
        /// this computer's settings importing it would change. Changes
        /// nothing.
        CheckSettingsImport {
            id: "settings.check_import",
            fluent: "command-settings-check-import",
            scope: Read,
            shortcuts: [],
            output: SettingsImport,
            args: {
                /// The file, as an absolute path.
                path: String,
            },
        }

        /// Lists every command and query with its scope, shortcuts and JSON
        /// Schemas.
        ListCommands {
            id: "commands.list",
            fluent: "command-commands-list",
            scope: Read,
            shortcuts: [],
            output: CommandList,
            args: {},
        }

        /// Captures what an output is showing, as a PNG.
        TakeScreenshot {
            id: "output.screenshot",
            fluent: "command-output-screenshot",
            scope: Read,
            shortcuts: [],
            output: Screenshot,
            args: {
                /// The output to capture. Defaults to the main audience
                /// output.
                #[serde(default)]
                output: Option<OutputId>,
            },
        }

        /// Returns how the operator window's panels are arranged: tab groups,
        /// splits, closed panels and the full tree.
        GetLayout {
            id: "layout.state",
            fluent: "command-layout-state",
            scope: Read,
            shortcuts: [],
            output: LayoutState,
            args: {},
        }

        /// Lists the outputs, where each is shown, and the connected
        /// monitors.
        ListOutputs {
            id: "output.list",
            fluent: "command-output-list",
            scope: Read,
            shortcuts: [],
            output: OutputList,
            args: {},
        }

        /// Lists the apps Opal knows for presentations (PowerPoint, Keynote
        /// and LibreOffice): whether each is installed on this computer and
        /// whether Opal uses it (`settings.set_presentations`).
        ListPresentationApps {
            id: "settings.presentation_apps",
            fluent: "command-settings-presentation-apps",
            scope: Read,
            shortcuts: [],
            output: PresentationApps,
            args: {},
        }

        /// Reads a song from copied text (a web page, an email, a document)
        /// or from a TXT, RTF, DOCX or PDF file, for a person to check before
        /// `library.add_song`. Opal's rules find the title, authors,
        /// copyright, CCLI number, key and sections, and leave out the rest.
        /// When the language model is on and ready, it also adds missing
        /// punctuation and corrects spelling; its changes are checked
        /// against the source and every change is listed. Give `text` or
        /// `path`.
        PrepareSong {
            id: "library.prepare_song",
            fluent: "command-library-prepare-song",
            scope: Read,
            shortcuts: [],
            output: SongDraft,
            args: {
                /// The copied text.
                #[serde(default)]
                text: Option<String>,
                /// A TXT, RTF, DOCX or PDF file to read the song from.
                #[serde(default)]
                path: Option<String>,
            },
        }

        /// The language model's state on this computer: the model in use,
        /// whether it is ready, and any download under way.
        GetLanguageModelStatus {
            id: "language_model.status",
            fluent: "command-language-model-status",
            scope: Read,
            shortcuts: [],
            output: LanguageModelStatus,
            args: {
                /// The model to check before choosing it: `built-in`, or a
                /// GGUF file's full path. Leave it out for the model chosen
                /// in settings.
                #[serde(default)]
                model: Option<String>,
            },
        }

        /// Says whether this computer has a spell checker Opal can use, and
        /// lists the languages it has dictionaries for, for
        /// `settings.set_spelling`.
        ListSpellingLanguages {
            id: "spelling.languages",
            fluent: "command-spelling-languages",
            scope: Read,
            shortcuts: [],
            output: SpellingLanguages,
            args: {},
        }
        /// Lists the plugins installed on this computer: what each adds,
        /// what it may do, its settings, and whether it is on.
        ListPlugins {
            id: "plugin.list",
            fluent: "command-plugin-list",
            scope: Read,
            shortcuts: [],
            output: PluginList,
            args: {},
        }

        /// Reads each installed plugin's updates file, and lists the newer
        /// versions that work with this Opal. Needs the internet; installs
        /// nothing (`plugin.download_update` downloads one). `plugin.list`
        /// shows what was found, under `update`.
        CheckPluginUpdates {
            id: "plugin.check_updates",
            fluent: "command-plugin-check-updates",
            scope: Read,
            shortcuts: [],
            output: PluginUpdates,
            args: {},
        }

        /// Downloads the newer version of a plugin that
        /// `plugin.check_updates` found, and checks it is the file its
        /// updates file lists. Returns where it is: `plugin.inspect` and
        /// `plugin.install` take it from there.
        DownloadPluginUpdate {
            id: "plugin.download_update",
            fluent: "command-plugin-download-update",
            scope: Read,
            shortcuts: [],
            output: DownloadedPlugin,
            args: {
                /// The plugin's id.
                id: String,
            },
        }

        /// Checks the plugin being made in a folder, and lists what is
        /// wrong with it. For developers.
        ValidatePlugin {
            id: "plugin.validate",
            fluent: "command-plugin-validate",
            scope: Read,
            shortcuts: [],
            output: PluginValidation,
            args: {
                /// The plugin's folder, as a full path.
                folder: String,
            },
        }

        /// The log a plugin's code writes (`log` in its interface), and
        /// what stopped it. For developers.
        GetPluginLog {
            id: "plugin.log",
            fluent: "command-plugin-log",
            scope: Read,
            shortcuts: [],
            output: PluginLog,
            args: {
                /// The plugin's id.
                id: String,
            },
        }

        /// Reads a plugin file without adding it: the plugin, what it may
        /// do, and what is new if it updates an installed plugin.
        InspectPlugin {
            id: "plugin.inspect",
            fluent: "command-plugin-inspect",
            scope: Read,
            shortcuts: [],
            output: PluginCheck,
            args: {
                /// The plugin file, as a full path.
                path: String,
            },
        }

        /// Lists the libraries this computer knows (each one opened or made
        /// here), with each one's name and whether it is the open one.
        ListLibraries {
            id: "library.list",
            fluent: "command-library-list",
            scope: Read,
            shortcuts: [],
            output: LibraryList,
            args: {},
        }

        /// How many items a library this computer knows holds, and how
        /// much room its folder takes, read without opening it.
        GetLibraryStats {
            id: "library.stats",
            fluent: "command-library-stats",
            scope: Read,
            shortcuts: [],
            output: LibraryStats,
            args: {
                /// The library's folder, as `library.list` gives it.
                path: String,
            },
        }

        /// Returns the open library: its name, folder, how many items it
        /// has, and files that cannot be read.
        GetLibraryState {
            id: "library.state",
            fluent: "command-library-state",
            scope: Read,
            shortcuts: [],
            output: LibraryState,
            args: {},
        }

        /// Finds items in the open library. Matches titles, alternate
        /// titles, lyrics in every language, authors, CCLI numbers,
        /// songbooks, topics and custom metadata, by the start of each
        /// word, ignoring case and accents. With no query, lists every
        /// item.
        Search {
            id: "library.search",
            fluent: "command-library-search",
            scope: Read,
            shortcuts: [],
            output: SearchResults,
            args: {
                /// What to look for. Empty lists everything.
                #[serde(default)]
                query: String,
                /// Only these kinds, such as `song`. Empty means all.
                #[serde(default)]
                kinds: Vec<String>,
                /// Only these types (the hits' `type`), such as `live_feed`.
                /// Empty means all.
                #[serde(default)]
                types: Vec<String>,
                /// Only items whose custom metadata matches all of these.
                #[serde(default)]
                fields: Vec<FieldFilter>,
                /// Only favourites.
                #[serde(default)]
                favourites: bool,
                /// Only items with every one of these tags (ignoring case).
                #[serde(default)]
                tags: Vec<String>,
                /// Only items in this folder of the Media or Presentations
                /// tab (`library.folders`), or empty for the top of the tab.
                /// Null for every folder.
                #[serde(default)]
                folder: Option<String>,
                /// With `folder`, the folders in it too.
                #[serde(default)]
                subfolders: bool,
                /// The order.
                #[serde(default)]
                sort: SearchSort,
                /// The metadata key to sort by when `sort` is `field`, or the
                /// column when it is `column`.
                #[serde(default)]
                sort_field: Option<String>,
                /// Reverses the order.
                #[serde(default)]
                descending: bool,
                /// At most this many results. Defaults to 50; the library's
                /// tabs ask for every one.
                #[serde(default)]
                limit: Option<usize>,
                /// Skips this many results first.
                #[serde(default)]
                offset: usize,
            },
        }

        /// Finds the songs the library already has that are most like some
        /// words, a title or a CCLI number, best first, with their
        /// variations. Use it before `library.add_song_from_text`, so a
        /// service put together from an email or an order of service uses
        /// the library's songs instead of adding them again.
        MatchSongs {
            id: "library.match_songs",
            fluent: "command-library-match-songs",
            scope: Read,
            shortcuts: [],
            output: SongMatches,
            args: {
                /// Words from the song: a line, a verse or all of it.
                #[serde(default)]
                text: Option<String>,
                /// Its title.
                #[serde(default)]
                title: Option<String>,
                /// Its CCLI song number.
                #[serde(default)]
                ccli: Option<String>,
                /// At most this many songs. Defaults to 5.
                #[serde(default)]
                limit: Option<usize>,
            },
        }

        /// Finds songs that are probably the same song: the same CCLI
        /// number, mostly the same words, or the same title with many of
        /// the same words. Keep one of each group and delete the others
        /// with `library.delete_item`.
        FindDuplicates {
            id: "library.find_duplicates",
            fluent: "command-library-find-duplicates",
            scope: Read,
            shortcuts: [],
            output: Duplicates,
            args: {},
        }

        /// Lists the authors, topics or songbooks the library's songs use,
        /// with how many songs use each, so spellings of the same name can
        /// be found and merged with `library.rename_shared_value`.
        ListSharedValues {
            id: "library.list_shared_values",
            fluent: "command-library-list-shared-values",
            scope: Read,
            shortcuts: [],
            output: SharedValues,
            args: {
                /// Which: `authors`, `topics` or `songbooks`.
                field: SharedField,
            },
        }

        /// Lists the songs with CCLI numbers shown on this computer from one
        /// day to another, each with how many days it was shown, for the
        /// church's CCLI licence report. A song shown more than once in a
        /// day counts once.
        CcliUsageReport {
            id: "ccli.usage_report",
            fluent: "command-ccli-usage-report",
            scope: Read,
            shortcuts: [],
            output: CcliUsage,
            args: {
                /// The first day, `YYYY-MM-DD`; null for the start of the log.
                #[serde(default)]
                first_day: Option<String>,
                /// The last day, `YYYY-MM-DD`; null for today.
                #[serde(default)]
                last_day: Option<String>,
            },
        }

        /// Lists the MCP tokens (never their secrets) and whether other
        /// computers can connect.
        GetMcpAccess {
            id: "mcp.access",
            fluent: "command-mcp-access",
            scope: Read,
            shortcuts: [],
            output: McpAccess,
            args: {},
        }

        /// Says whether Opal is connected to OBS, with OBS's scenes and the
        /// one on air.
        GetObsState {
            id: "obs.state",
            fluent: "command-obs-state",
            scope: Read,
            shortcuts: [],
            output: ObsState,
            args: {},
        }

        /// Says whether the NDI runtime is installed, and its version, and
        /// whether this copy of Opal can send and receive NDI.
        GetNdiStatus {
            id: "ndi.status",
            fluent: "command-ndi-status",
            scope: Read,
            shortcuts: [],
            output: NdiStatus,
            args: {},
        }

        /// An item's kept versions, newest first, with who wrote each and
        /// when, and which is current.
        ListVersions {
            id: "item.list_versions",
            fluent: "command-item-list-versions",
            scope: Read,
            shortcuts: [],
            output: ItemVersions,
            args: {
                /// The item's id.
                id: String,
                /// Another library on this computer, by folder as
                /// `library.list` gives it; leave it out for the open one.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// The arrangements copying items (`library.copy_items`, with the
        /// same items, libraries and version) would find differing: songs
        /// both libraries have whose arrangement of the same id differs.
        /// Each needs a choice in the copy's `arrangements`.
        DifferingArrangements {
            id: "library.differing_arrangements",
            fluent: "command-library-differing-arrangements",
            scope: Read,
            shortcuts: [],
            output: ArrangementDifferences,
            args: {
                /// The items, by id.
                items: Vec<String>,
                /// The library to copy to, by folder.
                to: String,
                /// The library to copy from, by folder; leave it out for
                /// the open one.
                #[serde(default)]
                from: Option<String>,
                /// A kept version of the one item.
                #[serde(default)]
                version: Option<String>,
            },
        }

        /// What an item shows, for a preview: its slides' words (a song's
        /// in an arrangement's order), or its picture or video file. Reads
        /// the open library or another on this computer.
        GetItemPreview {
            id: "library.item_preview",
            fluent: "command-library-item-preview",
            scope: Read,
            shortcuts: [],
            output: ItemPreview,
            args: {
                /// The item's id.
                id: String,
                /// Another library on this computer, by folder; leave it
                /// out for the open one.
                #[serde(default)]
                library: Option<String>,
                /// A song's arrangement, by name; leave it out for its
                /// first.
                #[serde(default)]
                arrangement: Option<String>,
            },
        }

        /// Compares the open library with another on this computer: what
        /// each has that the other hasn't. Items match by id, or by kind
        /// and title; where both have a song, its arrangements the other
        /// hasn't are listed too.
        CompareLibraries {
            id: "library.compare",
            fluent: "command-library-compare",
            scope: Read,
            shortcuts: [],
            output: LibraryComparison,
            args: {
                /// The other library's folder, as `library.list` gives it.
                with: String,
            },
        }

        /// What others added or saved in this computer's shared libraries
        /// since it last looked (`library.mark_seen`). The open library
        /// isn't listed. A shared library looked at for the first time
        /// lists nothing.
        ListSharedChanges {
            id: "library.list_changes",
            fluent: "command-library-list-changes",
            scope: Read,
            shortcuts: [],
            output: SharedChanges,
            args: {
                /// One library, by folder as `library.list` gives it; leave
                /// it out for all of them.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// Compares a kept version of an item with another, or with the
        /// item as it is now: the details that differ and the sections
        /// lined up by name.
        CompareVersions {
            id: "item.compare_versions",
            fluent: "command-item-compare-versions",
            scope: Read,
            shortcuts: [],
            output: VersionComparison,
            args: {
                /// The item's id.
                id: String,
                /// The version, as `item.list_versions` names it.
                version: String,
                /// The version to compare with; leave it out for the item
                /// as it is now.
                #[serde(default)]
                other: Option<String>,
                /// Another library on this computer, by folder; leave it
                /// out for the open one.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// One kept version of an item, whole, in Opal's file format.
        GetVersion {
            id: "item.get_version",
            fluent: "command-item-get-version",
            scope: Read,
            shortcuts: [],
            output: ItemVersion,
            args: {
                /// The item's id.
                id: String,
                /// The version, as `item.list_versions` names it.
                version: String,
                /// Another library on this computer, by folder; leave it
                /// out for the open one.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// Returns a whole item in Opal's file format, with what validation
        /// found.
        GetItem {
            id: "library.get_item",
            fluent: "command-library-get-item",
            scope: Read,
            shortcuts: [],
            output: ItemDetails,
            args: {
                /// The item's id.
                id: String,
            },
        }

        /// The items of a library loop, in the order they show, each with
        /// its kind and time on screen, and the loop's defaults.
        GetLoopItems {
            id: "library.loop_items",
            fluent: "command-library-loop-items",
            scope: Read,
            shortcuts: [],
            output: EntryLoop,
            args: {
                /// The loop's id.
                id: String,
            },
        }

        /// The open service's running order as `service.export_order` would
        /// write it, as a picture of each page: the PDF is written to
        /// Opal's cache and its pages drawn from it, so the pictures show
        /// exactly what will be saved. No pages when the PDF can't be drawn
        /// on this computer.
        PreviewServiceOrder {
            id: "service.preview_order",
            fluent: "command-service-preview-order",
            scope: Read,
            shortcuts: [],
            output: OrderPreview,
            args: {
                /// What to print; the defaults when left out.
                #[serde(default)]
                options: PrintOptions,
                /// Each picture's longest side, in pixels (at most 2400).
                longest: u32,
            },
        }

        /// A small picture of a library item, drawn once and kept in Opal's
        /// cache: a picture scaled down, a frame from a little way into a
        /// video, or a presentation's slide (its first, unless `index`
        /// says another). Sound, live feeds and other items have none, and
        /// `missing` says why. The picture is redrawn when the file
        /// changes.
        GetThumbnail {
            id: "library.thumbnail",
            fluent: "command-library-thumbnail",
            scope: Read,
            shortcuts: [],
            output: Thumbnail,
            args: {
                /// The item's id.
                id: String,
                /// For a presentation, the slide (0 is the first).
                #[serde(default)]
                index: Option<u32>,
                /// Another library on this computer, by folder; leave it
                /// out for the open one.
                #[serde(default)]
                library: Option<String>,
            },
        }

        /// Reads a song, custom slides or a theme from a file without adding
        /// it to the library: an Opal item file (`.opal`) or any file
        /// `library.import` reads (OpenLyrics, ChordPro, an OpenLP theme…).
        /// Returns the first item of `kind` in it, with a new id, for
        /// replacing an item being edited. Pictures it uses are stored in
        /// the library's files.
        ReadItemFile {
            id: "library.read_item_file",
            fluent: "command-library-read-item-file",
            scope: Read,
            shortcuts: [],
            output: ItemFromFile,
            args: {
                /// The file, as an absolute path.
                path: String,
                /// `song`, `slides` or `theme`.
                item_kind: String,
            },
        }

        /// Reads what the file of a picture, video, sound or presentation
        /// says about itself: its size and type, a video's codec, and a
        /// presentation's slides, their shape and when it was last
        /// changed. An item without a file has none of them.
        GetFileDetails {
            id: "library.file_details",
            fluent: "command-library-file-details",
            scope: Read,
            shortcuts: [],
            output: FileDetails,
            args: {
                /// The item's id.
                id: String,
            },
        }

        /// Lists the fonts a presentation Opal draws names, each with how
        /// many slides use it and where it comes from on this computer:
        /// installed, carried in the file, added or replaced by the item,
        /// or missing. Empty for a presentation Opal doesn't draw.
        GetPresentationFonts {
            id: "library.presentation_fonts",
            fluent: "command-library-presentation-fonts",
            scope: Read,
            shortcuts: [],
            output: PresentationFonts,
            args: {
                /// The presentation's id.
                id: String,
            },
        }

        /// Says which of some presentations Opal draws, and the fonts each
        /// names that this computer doesn't have: the ones its item
        /// neither added nor replaced. It reads what was found the last
        /// time each was drawn here, and draws nothing itself, so it is
        /// quick enough to ask for a whole list.
        GetMissingFonts {
            id: "library.missing_fonts",
            fluent: "command-library-missing-fonts",
            scope: Read,
            shortcuts: [],
            output: MissingFonts,
            args: {
                /// The items' ids. Anything but a presentation Opal draws
                /// is left out of the answer.
                items: Vec<String>,
            },
        }

        /// Says where a theme is used: whether it is the library's default
        /// or Bible theme, and which items and services choose it (an
        /// item's own theme, a service's themes, or a service entry's).
        /// Ask before deleting a theme.
        GetThemeUsage {
            id: "library.theme_usage",
            fluent: "command-library-theme-usage",
            scope: Read,
            shortcuts: [],
            output: ThemeUsage,
            args: {
                /// The theme item's id.
                id: String,
            },
        }

        /// Says which theme an item is shown with, by the theme rule (the
        /// item's own theme, then the library's Bible theme for
        /// scripture, then the library's default), and returns the theme
        /// item itself. Themes that were skipped because the library does
        /// not have them are listed.
        GetItemTheme {
            id: "library.theme_for",
            fluent: "command-library-theme-for",
            scope: Read,
            shortcuts: [],
            output: ItemTheme,
            args: {
                /// The item's id.
                id: String,
                /// When true, the item is taken to choose `theme` instead
                /// of the theme it has saved: an editor showing a choice
                /// not saved yet.
                #[serde(default)]
                unsaved: bool,
                /// The theme item's id the item chooses when `unsaved`, or
                /// null for none of its own.
                #[serde(default)]
                theme: Option<String>,
            },
        }

        /// Whether a Bible passage in the open service still matches its
        /// Bible. A passage keeps the words it was added with; when the
        /// library's Bible now has other words for those verses (or another
        /// name), `changed` is true and `service.refresh_passage` takes
        /// them again. A Bible the library no longer has changes nothing.
        GetPassageStatus {
            id: "service.passage_status",
            fluent: "command-service-passage-status",
            scope: Read,
            shortcuts: [],
            output: PassageStatus,
            args: {
                /// The passage's entry id, from `service.state`.
                entry: String,
            },
        }

        /// The slides a service entry shows, without showing it: its item
        /// (or passage) with the entry's variation and languages.
        GetEntrySlides {
            id: "service.entry_slides",
            fluent: "command-service-entry-slides",
            scope: Read,
            shortcuts: [],
            output: EntrySlides,
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// The song, custom slides or loop a service entry shows: its own
        /// copy for this service when it has one (`own_copy` in
        /// `service.state`), otherwise its library item; for a loop only in
        /// this service, the loop as an item. For changing with
        /// `service.edit_here`.
        GetEntryItem {
            id: "service.entry_item",
            fluent: "command-service-entry-item",
            scope: Read,
            shortcuts: [],
            output: ItemDetails,
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// Says which theme a service entry is shown with, by the theme
        /// rule at this computer's theme level (the entry's own theme,
        /// its item's, the service's, the library's Bible theme for
        /// passages, the library's default), and returns the theme item
        /// itself. A loop's items each have their own, so a set
        /// answers with none.
        GetEntryTheme {
            id: "service.entry_theme",
            fluent: "command-service-entry-theme",
            scope: Read,
            shortcuts: [],
            output: ItemTheme,
            args: {
                /// The entry's id, from `service.state`.
                entry: String,
            },
        }

        /// Lists the freely licensed Bibles that can be downloaded with
        /// `bible.download`, from fetch.bible, with each one's licence.
        GetBibleCatalogue {
            id: "bible.catalogue",
            fluent: "command-bible-catalogue",
            scope: Read,
            shortcuts: [],
            output: BibleCatalogue,
            args: {},
        }

        /// Asks Opal's releases for the newest version, and says whether it
        /// is newer than this copy. Needs the internet; downloads nothing
        /// (`app.open_download_page` opens the page it can be downloaded
        /// from).
        CheckForUpdates {
            id: "app.check_for_updates",
            fluent: "command-app-check-for-updates",
            scope: Read,
            shortcuts: [],
            output: UpdateCheck,
            args: {},
        }

        /// Lists the crash reports nobody has seen, newest first: bugs that
        /// stopped Opal (or a background task) before it could say so.
        /// Reports of bugs Opal caught and showed as they happened aren't
        /// listed. `app.dismiss_crash_reports` marks them as seen.
        ListCrashReports {
            id: "app.crash_reports",
            fluent: "command-app-crash-reports",
            scope: Read,
            shortcuts: [],
            output: CrashReports,
            args: {},
        }

        /// Says what uses one of the library's Bibles, before it is
        /// removed: whether it is the Bible chosen first on this computer,
        /// and the open and recent services with passages from it.
        GetBibleUsage {
            id: "bible.usage",
            fluent: "command-bible-usage",
            scope: Read,
            shortcuts: [],
            output: BibleUsage,
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
            },
        }

        /// Lists the open library's Bibles.
        ListBibles {
            id: "bible.list",
            fluent: "command-bible-list",
            scope: Read,
            shortcuts: [],
            output: BibleList,
            args: {},
        }

        /// Lists a Bible's books and their chapters, for choosing a passage.
        GetBibleBooks {
            id: "bible.books",
            fluent: "command-bible-books",
            scope: Read,
            shortcuts: [],
            output: BibleBooks,
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
            },
        }

        /// Finds a passage's verses in one of the library's Bibles, from a
        /// reference such as `John 3:16-18, 20` or `1 Cor 13`.
        GetPassage {
            id: "bible.passage",
            fluent: "command-bible-passage",
            scope: Read,
            shortcuts: [],
            output: PassageText,
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
                /// The reference.
                reference: String,
            },
        }

        /// Reads Bible files without importing them, and says what they
        /// hold: the translation's name and short name as the files give
        /// them, how many books, and any books Opal could not place among
        /// the 66. Reads OSIS, Zefania, OpenSong, USX, USFM, JSON, CSV (a
        /// books file and a verses file), SWORD (a module's .conf or zip),
        /// `WordProject` zips and OpenLP databases. Used to confirm the name
        /// before `bible.import`.
        InspectBibleFiles {
            id: "bible.inspect",
            fluent: "command-bible-inspect",
            scope: Read,
            shortcuts: [],
            output: BibleFileInfo,
            args: {
                /// The file, or each USX, USFM or CSV file (a CSV Bible is a books file and a verses file), as absolute paths.
                paths: Vec<String>,
            },
        }

        /// Finds verses in one of the library's Bibles whose text has every
        /// word typed (each matching the start of a word, ignoring case),
        /// in the Bible's order.
        SearchBible {
            id: "bible.search",
            fluent: "command-bible-search",
            scope: Read,
            shortcuts: [],
            output: BibleSearchResults,
            args: {
                /// The Bible's id, from `bible.list`.
                bible: String,
                /// The words to find, such as `love neighbour`.
                text: String,
                /// The most verses to return. Defaults to 100.
                #[serde(default)]
                limit: Option<u32>,
            },
        }

        /// Lists the fonts items carry whose files say they may not be
        /// embedded, to warn before the items are sent to someone else
        /// (`library.export_pack`): the fonts added for a presentation,
        /// and a theme's.
        ListRestrictedFonts {
            id: "library.list_restricted_fonts",
            fluent: "command-library-list-restricted-fonts",
            scope: Read,
            shortcuts: [],
            output: RestrictedFonts,
            args: {
                /// The ids of the items to look in.
                #[serde(default)]
                items: Vec<String>,
            },
        }

        /// Lists every conflict: groups of files with the same item id,
        /// such as a sync client's conflicted copy or a copied file. Each
        /// file comes with its whole item, so they can be compared side by
        /// side, and each conflict with a suggested resolution for
        /// `library.resolve_conflict`.
        ListConflicts {
            id: "library.list_conflicts",
            fluent: "command-library-list-conflicts",
            scope: Read,
            shortcuts: [],
            output: ConflictList,
            args: {},
        }

        /// Lists what an `.opal-pack` file holds and how each item meets
        /// the open library: an item it already has, or a different style
        /// with the same name, with what importing does by default.
        InspectPack {
            id: "library.inspect_pack",
            fluent: "command-library-inspect-pack",
            scope: Read,
            shortcuts: [],
            output: PackContents,
            args: {
                /// The pack, as an absolute path.
                path: String,
            },
        }

        /// Lists the folders of the Media or Presentations tab, with how
        /// many items each holds. Folders are real folders inside the
        /// library's `media/` and `presentations/` folders.
        ListFolders {
            id: "library.folders",
            fluent: "command-library-folders",
            scope: Read,
            shortcuts: [],
            output: FolderList,
            args: {
                /// The tab: `media` or `presentations`.
                tab: FolderTab,
            },
        }

        /// Lists the tags items have, with how many items have each, for
        /// filtering by them (`library.search` with `tags`).
        ListTags {
            id: "library.tags",
            fluent: "command-library-tags",
            scope: Read,
            shortcuts: [],
            output: TagList,
            args: {
                /// Only the tags of this tab's items: `media` or
                /// `presentations`. Null for every item's.
                #[serde(default)]
                tab: Option<FolderTab>,
            },
        }

        /// Returns which library item the editor panel has open, if any.
        GetEditorState {
            id: "editor.state",
            fluent: "command-editor-state",
            scope: Read,
            shortcuts: [],
            output: EditorState,
            args: {},
        }
    }
}
