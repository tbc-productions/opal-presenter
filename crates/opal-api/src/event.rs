//! Announcements of state changes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{BlankMode, NdiStream, OutputId, Problem};

/// Something that changed in the core. Subscribers (the interface, outputs,
/// the MCP `/events` stream and autosave) receive these in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The loaded slides were replaced. A `live_slide_changed` event follows.
    SlidesReplaced {
        /// How many slides are now loaded.
        count: usize,
    },
    /// A different slide is live, or the live slide's content changed.
    LiveSlideChanged {
        /// The zero-based index of the live slide, or null when none is.
        index: Option<usize>,
        /// The live slide's text, or null when none is live.
        text: Option<String>,
        /// How many clicks of the slide's builds have played: 0 for a
        /// slide as it comes up, and for one with no builds.
        #[serde(default, skip_serializing_if = "is_zero")]
        build: usize,
    },
    /// The output was blanked or unblanked.
    BlankChanged {
        /// How the output is blanked, or null when the slide is showing.
        blank: Option<BlankMode>,
    },
    /// What undo and redo would do next changed.
    HistoryChanged {
        /// The id of the command undo would reverse, or null.
        undo: Option<String>,
        /// The id of the command redo would repeat, or null.
        redo: Option<String>,
    },
    /// A different item (or none) is open in the editor panel.
    EditorChanged {
        /// The id of the item now open, or null when none is.
        id: Option<String>,
        /// The service entry whose own words it changes, or null when it
        /// changes the library's item.
        #[serde(default)]
        entry: Option<String>,
    },
    /// The editor was asked to change the item open in it, such as
    /// transposing it (`editor.transpose_up`). The editor makes the change
    /// to its unsaved copy.
    EditorRequested {
        /// The item open in the editor.
        id: String,
        /// What to do.
        request: crate::EditorRequest,
    },
    /// How chords are shown changed (`settings.set_chords`,
    /// `editor.toggle_chords`).
    ChordsChanged {
        /// The settings now.
        chords: crate::ChordSettings,
    },
    /// Automatic numbering of new sections in the song editor was turned
    /// on or off (`editor.toggle_section_numbering`).
    SectionNumberingChanged {
        /// Whether it is on now.
        on: bool,
    },
    /// The Service panel's planned start times were shown or hidden
    /// (`service.toggle_times`).
    ServiceTimesChanged {
        /// Whether they show now.
        shown: bool,
    },
    /// The panel presets changed: one was applied, saved, renamed, deleted
    /// or reset.
    LayoutPresetsChanged {
        /// The preset in use, if any (`layout.apply_preset`'s names).
        current: Option<String>,
        /// The operator's own presets, by name.
        saved: Vec<String>,
    },
    /// The operator window's panels were rearranged.
    LayoutChanged {
        /// The new layout tree, in Opal's saved-layout format (the same as
        /// `tree` in `layout.state`).
        tree: serde_json::Value,
    },
    /// An output was closed for good, such as the stage display when its
    /// screen was given another role.
    OutputRemoved {
        /// The output.
        output: OutputId,
    },
    /// An output was moved to another monitor, or made a window.
    OutputMonitorChanged {
        /// The output.
        output: OutputId,
        /// The monitor it now covers, or null for an ordinary window.
        monitor: Option<usize>,
    },
    /// The library's default or Bible theme changed.
    LibraryThemesChanged {
        /// The default theme's id, or null for Opal's built-in theme.
        default: Option<String>,
        /// The Bible theme's id, or null when passages use the default.
        bible: Option<String>,
    },
    /// Folders of the Media or Presentations tab were made, renamed or
    /// deleted (`library.folders` lists them now).
    LibraryFoldersChanged {
        /// The tab.
        tab: crate::FolderTab,
        /// Whether it happened outside Opal (in a file manager, or a sync
        /// client).
        external: bool,
    },
    /// The library's saved searches changed.
    LibraryFiltersChanged {
        /// Every saved search, as `library.state` gives them.
        filters: Vec<crate::SavedFilterInfo>,
    },
    /// The library's own languages changed (`library.add_language`).
    LibraryLanguagesChanged {
        /// Every one, as `library.state` gives them.
        languages: Vec<crate::LanguageInfo>,
    },
    /// The open service changed: opened, edited, saved or closed. Read
    /// `service.state` for the details.
    ServiceChanged {
        /// The service's id, or null when none is open.
        id: Option<String>,
        /// Whether it is saved as it is now.
        saved: bool,
    },
    /// Different entries of the open service show their slides in the
    /// Service panel (`service.expand`, `service.collapse`).
    EntriesExpanded {
        /// The entries that show their slides now.
        expanded: Vec<String>,
    },
    /// Something else is in Preview, or a different slide is chosen there.
    PreviewChanged {
        /// How many slides are in Preview.
        count: usize,
        /// The chosen slide, or null when Preview is empty.
        index: Option<usize>,
        /// How many clicks of that slide's animations have played.
        #[serde(default)]
        build: usize,
    },
    /// A different service entry is live, or none.
    LiveEntryChanged {
        /// The live entry's id, or null.
        entry: Option<String>,
    },
    /// An output's own theme or safe area changed.
    OutputSettingsChanged {
        /// The output.
        output: OutputId,
        /// Its settings now.
        settings: crate::OutputSettings,
    },
    /// This computer's CCLI licence number changed.
    CcliLicenceChanged {
        /// The licence number, or null when none is set.
        licence: Option<String>,
    },
    /// The name this computer records with changes (Your name) changed.
    ContributorNameChanged {
        /// The name, or null when none is set.
        name: Option<String>,
    },
    /// A Bible was added to the library.
    BibleAdded {
        /// Its id.
        id: String,
        /// Its name.
        name: String,
    },
    /// A Bible was removed from the library.
    BibleRemoved {
        /// Its id.
        id: String,
    },
    /// A Bible's details (its name, short name, copyright or permissions)
    /// changed.
    BibleChanged {
        /// Its id.
        id: String,
        /// Its name now.
        name: String,
    },
    /// An alert was shown, replaced or hidden, or one started or stopped
    /// waiting its turn.
    AlertChanged {
        /// The alert's words, or null when none is showing.
        alert: Option<String>,
        /// How it looks and moves, or null when none is showing.
        #[serde(default)]
        shown: Option<crate::ShownAlert>,
        /// Alerts waiting to show when this one hides, in order.
        #[serde(default)]
        waiting: Vec<String>,
    },
    /// The alerts saved on this computer changed (`alerts.save`,
    /// `alerts.delete`).
    AlertsChanged {
        /// Every saved alert.
        alerts: Vec<crate::SavedAlert>,
    },
    /// How alerts look changed (`settings.set_alert_style`).
    AlertStyleChanged {
        /// The new style.
        style: crate::AlertStyle,
    },
    /// A loop in Live or Preview moved on, started a round, was paused or
    /// played, or stopped (`state` null: no loop shows there now).
    LoopChanged {
        /// Whether it is Preview's loop; otherwise Live's.
        preview: bool,
        /// Where the loop is, or null when none shows.
        state: Option<crate::LoopStatus>,
    },
    /// Items were copied into another library (`library.copy_items`).
    ItemsCopied {
        /// The other library's name.
        library: String,
        /// How many it hadn't.
        added: u32,
        /// How many became a new version there.
        updated: u32,
        /// How many it already had as they are.
        unchanged: u32,
        /// How many arrangements were kept twice because they differed.
        kept_both: u32,
    },
    /// The shared libraries' changes were counted again: after a look, a
    /// change of library, and every few minutes.
    SharedChangesCounted {
        /// Each shared library that isn't open.
        libraries: Vec<crate::SharedCount>,
    },
    /// What's new was asked to open (`library.show_changes`).
    SharedChangesShown {
        /// The library to show first, by folder.
        library: Option<String>,
    },
    /// An item's history was asked to open (`item.show_history`).
    HistoryShown {
        /// The item.
        id: String,
    },
    /// The search was asked to open (`palette.open`), limited to one kind
    /// of item or not.
    PaletteOpened {
        /// The kind of item it is limited to, such as `media`, or null for
        /// everything.
        scope: Option<String>,
    },
    /// Moving on by itself started, changed or stopped. Also sent, with
    /// `advance` as it was, when a presentation's own slide timings are
    /// started or stopped (`live.set_timings`, or the setting).
    AdvanceChanged {
        /// How it moves on now, or null when it has stopped.
        advance: Option<crate::AutoAdvance>,
    },
    /// Speaker notes were shown or hidden beside the slides in Live or
    /// Preview (`live.show_notes`, `preview.show_notes`).
    SlideNotesShown {
        /// Preview's slides; otherwise Live's.
        preview: bool,
        /// Whether they show now.
        on: bool,
    },
    /// Whether Opal reopens the last library and service at start
    /// changed.
    ReopenChanged {
        /// Reopen them.
        reopen: bool,
    },
    /// How Preview and Live behave changed
    /// (`settings.set_live_behaviour`).
    LiveBehaviourChanged {
        /// The settings now.
        behaviour: crate::LiveBehaviour,
    },
    /// The Bibles chosen in the Bible panel changed
    /// (`settings.set_bible_choice`).
    BibleChoiceChanged {
        /// The choice now.
        choice: crate::BibleChoice,
    },
    /// How Opal's own windows behave changed (`settings.set_general`).
    GeneralSettingsChanged {
        /// The settings now.
        general: crate::GeneralSettings,
    },
    /// The language model's settings changed
    /// (`settings.set_language_model`).
    LanguageModelChanged {
        /// The settings now.
        settings: crate::LanguageModelSettings,
    },
    /// The language model's state on this computer changed: a download
    /// moved on or finished, or a model was chosen or removed.
    LanguageModelStatusChanged {
        /// The state now.
        status: crate::LanguageModelStatus,
    },
    /// Spell checking was turned on or off, or its language changed
    /// (`settings.set_spelling`).
    SpellingChanged {
        /// The settings now.
        spelling: crate::SpellingSettings,
    },
    /// A word is no longer marked as misspelt (`spelling.ignore`,
    /// `spelling.learn`).
    SpellingWordAccepted {
        /// The word.
        word: String,
    },
    /// The operator window's panels were locked or unlocked
    /// (`layout.set_locked`).
    PanelsLockedChanged {
        /// Whether they are locked now.
        locked: bool,
    },
    /// Remote control was turned on or off
    /// (`settings.set_remote_control`).
    RemoteControlChanged {
        /// Whether the MCP server runs now.
        enabled: bool,
    },
    /// Keep pointer off output screens was turned on or off
    /// (`output.set_keep_pointer_off`).
    KeepPointerOffChanged {
        /// Whether the pointer is kept off them now.
        on: bool,
    },
    /// The theme editor's screen shapes changed
    /// (`layout.set_theme_shapes`).
    ThemeShapesChanged {
        /// The shapes shown beside 16:9, such as `4:3`.
        shapes: Vec<String>,
    },
    /// A divider in the editor window moved (`layout.set_editor_split`).
    EditorSplitsChanged {
        /// Each moved divider's column width, in logical pixels; dividers
        /// not listed are where they start.
        splits: std::collections::BTreeMap<crate::EditorSplit, u32>,
    },
    /// How presentations are shown changed (`settings.set_presentations`).
    PresentationSettingsChanged {
        /// The settings now.
        presentations: crate::PresentationSettings,
    },
    /// Opal's windows became light or dark, or follow the computer.
    AppearanceChanged {
        /// The appearance now.
        appearance: crate::Appearance,
    },
    /// Whose theme wins changed (`settings.set_theme_level`). Preview and
    /// Live show their items with the themes the new level picks.
    ThemeLevelChanged {
        /// The level now.
        level: crate::ThemeLevel,
    },
    /// The CCLI usage log was turned on or off.
    UsageTrackingChanged {
        /// Whether it keeps a log now.
        on: bool,
    },
    /// A command's keyboard shortcuts changed (`settings.set_shortcuts`).
    ShortcutsChanged {
        /// The command's id.
        command: String,
    },
    /// The colours sections are shown in changed
    /// (`settings.set_section_colours`).
    SectionColoursChanged {
        /// The colours changed from Opal's own, by section type.
        colours: std::collections::BTreeMap<String, String>,
    },
    /// The columns a library tab shows changed.
    LibraryColumnsChanged {
        /// The tab.
        tab: crate::LibraryTab,
        /// Its columns now, in order.
        columns: Vec<String>,
    },
    /// How a library tab shows its items (a list or a grid) changed.
    LibraryViewChanged {
        /// The tab.
        tab: crate::LibraryTab,
        /// How it shows them now.
        view: crate::LibraryView,
    },
    /// The defaults for each kind of item changed.
    DefaultsChanged {
        /// The defaults now.
        defaults: crate::ItemDefaults,
    },
    /// Each screen should show its number for a few seconds
    /// (`output.identify`).
    ScreensIdentified {},
    /// One of the live song's tracks started, or the track stopped.
    TrackChanged {
        /// The track playing (its place in the song's `tracks`), or null.
        track: Option<usize>,
    },
    /// The live video or sound was paused, played again, restarted, moved
    /// or made louder or quieter.
    MediaControlled {
        /// What was done.
        action: crate::MediaAction,
        /// Where it moved to, for `seek`.
        #[serde(default)]
        seconds: Option<f64>,
        /// How loud it is now, for `volume`.
        #[serde(default)]
        volume: Option<f64>,
    },
    /// The video or sound in Preview was paused, played again, restarted,
    /// moved or made louder or quieter.
    PreviewMediaControlled {
        /// What was done.
        action: crate::MediaAction,
        /// Where it moved to, for `seek`.
        #[serde(default)]
        seconds: Option<f64>,
        /// How loud it is now, for `volume`.
        #[serde(default)]
        volume: Option<f64>,
    },
    /// The sound output videos and sound play through changed.
    SoundOutputChanged {
        /// Its name, or null for the computer's default.
        device: Option<String>,
        /// Which output: `live` or `preview`.
        #[serde(default)]
        role: crate::SoundRole,
    },
    /// An MCP token was made. Its secret is never in an event: only
    /// Opal's own interface can show it, once.
    McpTokenCreated {
        /// The token's id.
        id: String,
        /// Who or what it is for.
        label: String,
        /// What it allows.
        scope: crate::Scope,
    },
    /// MCP tokens were revoked, or the network listener turned on or off.
    McpAccessChanged {},
    /// This computer's OBS settings changed (`settings.get` has them).
    ObsSettingsChanged {},
    /// This computer's NDI settings changed (`settings.get` has them).
    NdiSettingsChanged {
        /// Whether NDI is on now.
        on: bool,
    },
    /// An NDI stream's settings changed (`output.set_ndi`).
    NdiStreamChanged {
        /// `ndi-audience` or `ndi-stage`.
        output: OutputId,
        /// Its settings now.
        stream: NdiStream,
    },
    /// The first-run setup was finished or skipped.
    SetupFinished {},
    /// A tour of the interface was asked for (`app.start_tour`); the
    /// interface shows it.
    TourStarted {
        /// Which tour.
        tour: crate::Tour,
    },
    /// A tour ended (`app.end_tour`).
    TourEnded {
        /// Which tour.
        tour: crate::Tour,
        /// Whether it was taken to the end.
        finished: bool,
    },
    /// This computer's church logo changed.
    LogoChanged {
        /// The file it was taken from, or null when none is set.
        logo: Option<String>,
    },
    /// A library was opened (replacing any other).
    LibraryOpened {
        /// The library's id.
        id: String,
        /// Its name.
        name: String,
        /// Its folder.
        root: String,
        /// How many items it has.
        items: usize,
    },
    /// An item appeared in the library: saved, duplicated, restored by
    /// undo, or added outside Opal.
    LibraryItemAdded {
        /// The item's id.
        id: String,
        /// Its kind, such as `song`.
        kind: String,
        /// Its title.
        title: String,
        /// Its file, relative to the library folder.
        path: String,
        /// Whether it came from outside Opal (a sync client, another app).
        external: bool,
    },
    /// An item's content or file changed.
    LibraryItemChanged {
        /// The item's id.
        id: String,
        /// Its kind.
        kind: String,
        /// Its title now.
        title: String,
        /// Its file now, relative to the library folder.
        path: String,
        /// Whether the change came from outside Opal.
        external: bool,
    },
    /// An item went away (deleted, or removed outside Opal).
    LibraryItemRemoved {
        /// The item's id.
        id: String,
        /// Whether it was removed outside Opal.
        external: bool,
    },
    /// More than one file has the same item id, usually a sync client's
    /// conflicted copy or a copied file. `library.list_conflicts` shows
    /// them side by side.
    LibraryConflictFound {
        /// The item's id.
        id: String,
        /// The files, relative to the library folder.
        files: Vec<String>,
    },
    /// Only one file has this item's id again.
    LibraryConflictResolved {
        /// The item's id.
        id: String,
    },
    /// A file in the library cannot be read (its item, if Opal read it
    /// before, stays as it was).
    LibraryFileUnreadable {
        /// The file, relative to the library folder.
        path: String,
        /// Why.
        problem: Problem,
    },
    /// The search index was rebuilt from the library's files.
    LibraryReindexed {
        /// How many items are in it.
        items: usize,
    },
    /// An `.opal-pack` file was written.
    LibraryPackExported {
        /// Where.
        path: String,
        /// How many items it holds.
        items: usize,
        /// How many assets it holds.
        assets: usize,
    },
    /// An `.opal-pack` file was imported. The items' own events come with
    /// it.
    LibraryPackImported {
        /// Items added (including copies with new ids).
        added: usize,
        /// Library items (or styles) replaced by the pack's.
        updated: usize,
        /// Items left out.
        skipped: usize,
        /// Assets the library did not have before.
        new_assets: usize,
    },
    /// An import (`library.import`) finished: what was imported and what
    /// didn't. The events for the items it added come before it.
    LibraryImported {
        /// How many were imported of each kind: `song`, `slides`, `theme`,
        /// `media`, `presentation`, `service`, and `bible` for Bibles
        /// (counting ones the library already had).
        added: std::collections::BTreeMap<String, usize>,
        /// What could not be imported, and why.
        skipped: Vec<crate::ImportSkip>,
        /// What a data folder held that Opal does not import at all,
        /// by what it is (`alerts`, `song-usage`, `temporary-songs`), with
        /// how many.
        not_imported: std::collections::BTreeMap<String, u64>,
        /// How many warnings there were: things changed, guessed or left
        /// out of items that were imported.
        warnings: usize,
        /// How many songs were left out because the library already had
        /// them (the same title and words).
        #[serde(default)]
        duplicates: usize,
        /// Whether it was stopped (`library.cancel_import`) before the
        /// end: what is counted was added before then.
        #[serde(default)]
        stopped: bool,
    },
    /// An import (`library.import`) moved on: reading what was chosen, or
    /// adding what it read to the library. Announces progress only.
    LibraryImportProgress {
        /// Which import this is, for `library.cancel_import`.
        job: u64,
        /// The file or folder, as given.
        path: String,
        /// What it is doing.
        step: crate::ImportStep,
        /// How many things it has read or added.
        done: u64,
        /// Of how many, or 0 when not known yet.
        total: u64,
    },
    /// A presentation file being imported (`library.add_presentation`)
    /// moved on: queued, downloading, converting (slide by slide), then
    /// added, failed or cancelled. Announces progress only; the item's own
    /// `library_item_added` comes with `added`.
    PresentationImportChanged {
        /// The file and where it has got to.
        import: crate::PresentationImport,
    },
    /// This computer's list of libraries changed (`library.list`): one was
    /// opened for the first time, taken off, renamed or moved.
    LibrariesChanged {},
    /// A plugin was added, updated, removed, turned on or off, or had a
    /// setting changed (`plugin.list`).
    PluginsChanged {},
    /// A plugin has a message for the person using Opal
    /// (`plugin.notify`).
    PluginNotice {
        /// The plugin's id.
        plugin: String,
        /// The plugin's name.
        name: String,
        /// The message.
        text: String,
        /// It is a problem.
        problem: bool,
        /// The plugin's code broke and Opal turned it off; `text` says what
        /// happened, in English.
        stopped: bool,
    },
    /// A library's folder is being copied to its new place
    /// (`library.move`): bytes copied so far, of how many.
    LibraryMoveProgress {
        /// The library's folder before the move.
        path: String,
        /// Bytes copied.
        done: u64,
        /// Bytes in all.
        total: u64,
    },
    /// A file was added to the library (or was already there).
    LibraryAssetAdded {
        /// The reference to put in an item's `assets`: `blake3:` and the
        /// hash.
        asset: String,
        /// Where it is now, relative to the library folder (in the hidden
        /// `.incoming` folder until an item that uses it is saved).
        path: String,
        /// Whether the library already had it.
        existing: bool,
    },
}

impl Event {
    /// Whether this says how something running is getting on (an import,
    /// a download, a library being moved) rather than changing what the
    /// core holds. Announcements don't produce a revision of their own:
    /// they carry the revision current when they were made, so they are
    /// never in a `live.state` snapshot and are always worth applying.
    #[must_use]
    pub const fn is_announcement(&self) -> bool {
        matches!(
            self,
            Self::PresentationImportChanged { .. }
                | Self::LanguageModelStatusChanged { .. }
                | Self::LibraryMoveProgress { .. }
                | Self::LibraryImportProgress { .. }
        )
    }
}

/// An event with the state revision it produced, as broadcast to subscribers.
///
/// All events from one command share a revision. A subscriber that falls
/// behind should query `live.state` and ignore events at or below that
/// snapshot's revision, except progress announcements
/// (`presentation_import_changed`, `language_model_status_changed` and
/// `library_move_progress`), which change nothing and so are never in the
/// snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EventRecord {
    /// The revision this event produced.
    pub revision: u64,
    /// What changed.
    #[serde(flatten)]
    pub event: Event,
}

/// Whether a count is nothing, and so left out when written.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(crate) fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[cfg(test)]
mod tests {
    use super::{Event, EventRecord};
    use crate::BlankMode;

    #[test]
    fn records_flatten_the_event() {
        let record = EventRecord {
            revision: 3,
            event: Event::BlankChanged {
                blank: Some(BlankMode::Black),
            },
        };
        let json = serde_json::to_value(&record).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "revision": 3, "type": "blank_changed", "blank": "black" })
        );
        assert_eq!(serde_json::from_value::<EventRecord>(json).unwrap(), record);
    }

    /// Progress is an announcement; a change to what is shown isn't.
    #[test]
    fn progress_is_announced_and_changes_are_not() {
        let progress: Event = serde_json::from_value(serde_json::json!({
            "type": "library_move_progress", "path": "Opal", "done": 1, "total": 2
        }))
        .unwrap();
        assert!(progress.is_announcement());
        assert!(!Event::BlankChanged { blank: None }.is_announcement());
    }
}
