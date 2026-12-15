//! Errors and the result envelope.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{OutputId, PanelId, Scope};

/// Why a command or query failed.
///
/// On the wire an error is `{ "code": "...", "details": { ... } }`, plus a
/// `message` when wrapped in an [`ErrorBody`]. The English message from
/// `Display` is for logs and assistants; the interface shows the Fluent
/// message named by [`ApiError::fluent_id`], whose variables are the fields
/// in `details`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "code", content = "details", rename_all = "snake_case")]
pub enum ApiError {
    /// No command or query has this id.
    #[error("there is no command or query called `{command}`")]
    UnknownCommand {
        /// The id that was asked for.
        command: String,
    },
    /// The arguments did not match the command's schema.
    #[error("the arguments for `{command}` are not valid: {problem}")]
    InvalidArguments {
        /// The command or query id.
        command: String,
        /// What was wrong, in English.
        problem: String,
    },
    /// The caller's scope does not allow this.
    #[error("`{command}` needs the `{required}` scope")]
    PermissionDenied {
        /// The command or query id.
        command: String,
        /// The scope it needs.
        required: Scope,
    },
    /// The command needs slides and none are loaded.
    #[error("no slides are loaded")]
    NoSlides,
    /// The slide index is past the end.
    #[error("there is no slide at index {index}; {count} slides are loaded and indexes start at 0")]
    SlideOutOfRange {
        /// The zero-based index that was asked for.
        index: usize,
        /// How many slides are loaded.
        count: usize,
    },
    /// Undo was asked for with nothing to undo.
    #[error("there is nothing to undo")]
    NothingToUndo,
    /// Redo was asked for with nothing to redo.
    #[error("there is nothing to redo")]
    NothingToRedo,
    /// No output has this id.
    #[error("there is no output called `{output}`")]
    OutputNotFound {
        /// The id that was asked for.
        output: OutputId,
    },
    /// No outputs are running.
    #[error("no outputs are running")]
    OutputUnavailable,
    /// The output did not answer in time.
    #[error("the output did not respond in time")]
    OutputTimedOut,
    /// No monitor has this number.
    #[error("there is no monitor {monitor}; `output.list` shows the monitors connected now")]
    MonitorNotFound {
        /// The monitor number that was asked for.
        monitor: usize,
    },
    /// No panel has this id.
    #[error("there is no panel called `{panel}`; `layout.state` lists them")]
    UnknownPanel {
        /// The id that was asked for.
        panel: PanelId,
    },
    /// The layout change does not fit the current layout, for example a
    /// group id from an older `layout.state`.
    #[error("the layout cannot be changed that way: {problem}")]
    InvalidLayout {
        /// What was wrong, in English.
        problem: String,
    },
    /// The panels are locked (`layout.set_locked`), so they stay where
    /// they are.
    #[error("the panels are locked; unlock them with `layout.set_locked`")]
    PanelsLocked,
    /// The file is not a settings file Opal can import.
    #[error("{path} is not an Opal settings file: {problem}")]
    InvalidSettingsFile {
        /// The file.
        path: String,
        /// Why, in English.
        problem: String,
    },
    /// No library is open.
    #[error("no library is open; open one with `library.open`")]
    NoLibrary,
    /// No service is open.
    #[error("no service is open; start one with `service.new` or open one with `service.open`")]
    NoService,
    /// A tour's sample service is open, which can't be changed or saved,
    /// and stays until the tour ends.
    #[error("a tour's sample service is open; end the tour with `app.end_tour` first")]
    TourShowing,
    /// The open service has no entry with this id, for example one taken
    /// out of it or from a service that is no longer open.
    #[error("the open service has no entry `{entry}`; `service.state` lists its entries")]
    EntryNotFound {
        /// The entry's id.
        entry: String,
    },
    /// Nothing is open in the editor.
    #[error("nothing is open in the editor; open an item with `editor.open`")]
    NothingInEditor,
    /// The folder is not a library.
    #[error("{path} is not an Opal library (it has no library.opal-library file)")]
    NotALibrary {
        /// The folder.
        path: String,
    },
    /// There is already a library in the folder.
    #[error("{path} is already an Opal library; open it with `library.open`")]
    AlreadyALibrary {
        /// The folder.
        path: String,
    },
    /// The library's manifest cannot be read.
    #[error("the library in {path} cannot be opened: {problem}")]
    LibraryUnreadable {
        /// The folder.
        path: String,
        /// Why, in English.
        problem: String,
    },
    /// No item has this id.
    #[error("there is no item `{id}` in the library")]
    ItemNotFound {
        /// The id that was asked for.
        id: String,
    },
    /// The item was made by a newer version of Opal.
    #[error("item `{id}` was made by a newer version of Opal, so it cannot be changed")]
    ItemReadOnly {
        /// The item's id.
        id: String,
    },
    /// The item breaks rules of the format, so it was not saved.
    #[error("the item was not saved: it has {count} error(s), the first at {path}: {problem}")]
    InvalidItem {
        /// How many errors there are.
        count: usize,
        /// Where the first is, as a JSON Pointer.
        path: String,
        /// The first, in English.
        problem: String,
        /// The Fluent message that says the first in the operator's
        /// language; empty when it has none.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        problem_id: String,
        /// The variables for `problem_id`.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        problem_args: BTreeMap<String, String>,
    },
    /// An item's file cannot be read: it is missing, unreadable, or not an
    /// Opal item.
    #[error("{path} cannot be read: {problem}")]
    ItemUnreadable {
        /// The file: relative to the library folder for library items, or
        /// the path that was given.
        path: String,
        /// Why, in English.
        problem: String,
    },
    /// Undo or redo found that a file was changed outside Opal since, so it
    /// changed nothing.
    #[error("{path} was changed outside Opal since, so it was left as it is")]
    ChangedOutside {
        /// The file, relative to the library folder.
        path: String,
    },
    /// Reading or writing a file failed.
    #[error("{path}: {problem}")]
    FileError {
        /// The file or folder.
        path: String,
        /// What the system said, in English.
        problem: String,
    },
    /// The pack cannot be read: damaged, unsafe, too big, or from a newer
    /// version of Opal.
    #[error("the pack cannot be used: {problem}")]
    InvalidPack {
        /// Why, in English.
        problem: String,
    },
    /// The item has no variation with this id.
    #[error("the item has no variation called `{variation}`")]
    VariationNotFound {
        /// The id that was asked for.
        variation: String,
    },
    /// The item is not a song or slides, so it has no slides to show.
    #[error("a {kind} item has no slides to show")]
    ItemHasNoSlides {
        /// The item's kind, such as `media`.
        kind: String,
    },
    /// The item shows as it is (a presentation made in another app, a
    /// picture, video, sound, web page or live feed), so it has no theme
    /// to choose.
    #[error(
        "a {kind} item shows as it is, without a theme; themes are for songs, custom slides and Bible passages"
    )]
    ItemHasNoTheme {
        /// The item's kind, such as `presentation`.
        kind: String,
    },
    /// The theme is the library's default (for songs and presentations,
    /// or for Bible passages), so it can't be deleted until another is.
    #[error(
        "“{title}” is the default theme for {default_for}; make another theme the default before deleting it"
    )]
    ThemeIsDefault {
        /// The theme's title.
        title: String,
        /// What it is the default for: `songs` (songs and custom slides),
        /// `bible` (Bible passages) or `both`.
        default_for: String,
    },
    /// The theme is the library's only Bible theme, so it can't be deleted
    /// or given another use until there is another.
    #[error("“{title}” is the only Bible theme; make another one before deleting this one")]
    LastBibleTheme {
        /// The theme's title.
        title: String,
    },
    /// The library needs the person's name before anything in it is
    /// added, changed or removed.
    #[error(
        "{library} needs your name before you change it; set your name in Settings › Libraries (`settings.set_contributor_name`), then try again"
    )]
    NameRequired {
        /// The library's name.
        library: String,
    },
    /// Another library's folder can't be reached.
    #[error(
        "{library} can’t be reached at {path}; connect the drive or let the sync service finish, then try again"
    )]
    LibraryUnavailable {
        /// The library's name, or its folder's when it can't be read.
        library: String,
        /// Its folder.
        path: String,
    },
    /// Items being copied look like ones the other library has (the
    /// same CCLI number, or the same kind and title); nothing was copied.
    #[error(
        "{library} already has “{theirs}”, which looks like “{title}” ({count} in all); copy again with `add_anyway` to add them as well"
    )]
    LookalikeFound {
        /// The other library's name.
        library: String,
        /// The first item being copied that looks like one there.
        title: String,
        /// The other library's item it looks like.
        theirs: String,
        /// How many items being copied look like ones there.
        count: u32,
    },
    /// Songs being copied have arrangements the other library has too,
    /// differently; nothing was copied. `library.differing_arrangements`
    /// lists them; copy again choosing for each in `arrangements`.
    #[error(
        "{library} has its own “{arrangement}” of “{title}” ({count} in all); copy again with a choice for each in `arrangements`"
    )]
    ArrangementsDiffer {
        /// The other library's name.
        library: String,
        /// The first song with an arrangement that differs.
        title: String,
        /// That arrangement's name.
        arrangement: String,
        /// How many arrangements differ.
        count: u32,
    },
    /// The item has no kept version with that name.
    #[error("item `{id}` has no version `{version}`; `item.list_versions` lists them")]
    VersionNotFound {
        /// The item's id.
        id: String,
        /// The version asked for.
        version: String,
    },
    /// What is live shows as it is, without a theme, so there is no theme
    /// to blank to.
    #[error("the live {kind} item has no theme to blank to; blank to black or to the logo instead")]
    NoThemeToBlankTo {
        /// The live item's kind, such as `presentation`.
        kind: String,
    },
    /// No app on this computer can show this presentation live.
    #[error("no app on this computer can show a {kind} presentation live")]
    NoPresentationApp {
        /// The presentation's type, such as `keynote`.
        kind: String,
    },
    /// The computer does not let Opal control the presentation app.
    #[error("Opal is not allowed to control {app}")]
    PresentationAppNotAllowed {
        /// The app, such as `Keynote`.
        app: String,
    },
    /// The presentation app could not do what was asked.
    #[error("{app} could not show the presentation: {problem}")]
    PresentationAppFailed {
        /// The app, such as `PowerPoint`.
        app: String,
        /// What went wrong, as the app said it.
        problem: String,
    },
    /// A presentation file could not be imported, for a reason Opal found
    /// itself (an app's own complaints are `presentation_app_failed`).
    #[error("{file} was not imported: {reason}")]
    PresentationNotImported {
        /// The file's name.
        file: String,
        /// Why: `empty` (nothing in it), `unreadable` (damaged, or not
        /// what its name says), `no_slides`, `missing` (moved or deleted
        /// while importing), `changed` (changed while importing) or
        /// `offline` (in cloud storage and could not be downloaded).
        reason: String,
    },
    /// None of the files given to `library.add_media` is a picture, video
    /// or sound file Opal knows by its extension.
    #[error(
        "{file} is not a picture, video or sound file Opal can add ({others} other file(s) were left out too)"
    )]
    NotMedia {
        /// The first file's name.
        file: String,
        /// How many other files were left out.
        others: usize,
    },
    /// A file or folder could not be imported (`library.import_files`).
    #[error("{path} could not be imported: {problem}")]
    NotImported {
        /// The file or folder, as given.
        path: String,
        /// Why: `unknown_format` (not something Opal can import),
        /// `database` (another app's database couldn't be read) or
        /// `unreadable` (missing, damaged or not what its name says).
        reason: String,
        /// What went wrong, in English.
        problem: String,
    },
    /// Opal could not reach OBS.
    #[error("OBS could not be reached: {problem}")]
    ObsUnavailable {
        /// What went wrong, in English.
        problem: String,
    },
    /// Something could not be downloaded, such as a Bible from fetch.bible.
    #[error("the download failed: {problem}")]
    DownloadFailed {
        /// What went wrong, in English.
        problem: String,
    },
    /// The plugin was not added: its file is damaged or not a plugin, or
    /// this Opal can't run plugins yet.
    #[error("the plugin was not added: {problem}")]
    PluginNotAdded {
        /// The plugin's name from its manifest; empty if it can't be read.
        name: String,
        /// `damaged` or `unsupported`.
        reason: String,
        /// Why, in English.
        problem: String,
    },
    /// No plugin, or plugin command, has this id.
    #[error("there is no plugin or plugin command `{id}`; `plugin.list` lists them")]
    PluginNotFound {
        /// The id that was asked for.
        id: String,
    },
    /// The plugin command can't run now: its plugin is off, or it needs
    /// code, which runs from a later version of Opal.
    #[error("{name} can't run `{command}`: {problem}")]
    PluginUnavailable {
        /// The plugin's name.
        name: String,
        /// The command's id.
        command: String,
        /// `off` or `code`.
        reason: String,
        /// Why, in English.
        problem: String,
    },
    /// A plugin's code said its command didn't work, in words for the
    /// person using Opal.
    #[error("{name}: {message}")]
    PluginCommandFailed {
        /// The plugin's name.
        name: String,
        /// What the plugin said went wrong.
        message: String,
    },
    /// A plugin's code broke (it trapped, ran out of time or memory), and
    /// Opal turned the plugin off.
    #[error("{name} stopped working and was turned off: {problem}")]
    PluginStopped {
        /// The plugin's name.
        name: String,
        /// What happened, in English.
        problem: String,
    },
    /// The plugin being made has problems (`plugin.validate` lists them).
    #[error("the plugin has problems: {problems}")]
    PluginInvalid {
        /// What is wrong, in English, separated by semicolons.
        problems: String,
    },
    /// A plugin's update couldn't be found or downloaded.
    #[error("{name} could not be updated: {problem}")]
    PluginUpdateFailed {
        /// The plugin's name.
        name: String,
        /// What went wrong, in English.
        problem: String,
    },
    /// This copy of Opal has no address to check for updates at.
    #[error("this copy of Opal has no address to check for updates at")]
    NoUpdateSource,
    /// The newest release could not be found out.
    #[error("Opal could not check for updates: {problem}")]
    UpdateCheckFailed {
        /// What went wrong, in English.
        problem: String,
    },
    /// The core has stopped, so nothing can be dispatched.
    #[error("Opal's core has stopped")]
    CoreStopped,
    /// A bug in Opal.
    #[error("internal error: {problem}")]
    Internal {
        /// What went wrong, in English.
        problem: String,
    },
}

/// The kind of an [`ApiError`], without its details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // Each mirrors the `ApiError` variant of the same name.
pub enum ErrorCode {
    UnknownCommand,
    InvalidArguments,
    PermissionDenied,
    NoSlides,
    SlideOutOfRange,
    NothingToUndo,
    NothingToRedo,
    OutputNotFound,
    OutputUnavailable,
    OutputTimedOut,
    MonitorNotFound,
    UnknownPanel,
    InvalidLayout,
    PanelsLocked,
    InvalidSettingsFile,
    NoLibrary,
    NoService,
    TourShowing,
    EntryNotFound,
    NothingInEditor,
    NotALibrary,
    AlreadyALibrary,
    LibraryUnreadable,
    ItemNotFound,
    ItemReadOnly,
    InvalidItem,
    ItemUnreadable,
    ChangedOutside,
    FileError,
    InvalidPack,
    VariationNotFound,
    ItemHasNoSlides,
    ItemHasNoTheme,
    ThemeIsDefault,
    LastBibleTheme,
    NameRequired,
    LibraryUnavailable,
    LookalikeFound,
    ArrangementsDiffer,
    VersionNotFound,
    NoThemeToBlankTo,
    NoPresentationApp,
    PresentationAppNotAllowed,
    PresentationAppFailed,
    PresentationNotImported,
    NotMedia,
    NotImported,
    ObsUnavailable,
    DownloadFailed,
    PluginNotAdded,
    PluginNotFound,
    PluginUnavailable,
    PluginCommandFailed,
    PluginStopped,
    PluginInvalid,
    PluginUpdateFailed,
    NoUpdateSource,
    UpdateCheckFailed,
    CoreStopped,
    Internal,
}

impl ErrorCode {
    /// Every error code. Keep in step with the enum: the Fluent test only
    /// checks codes listed here.
    pub const ALL: [Self; 60] = [
        Self::UnknownCommand,
        Self::InvalidArguments,
        Self::PermissionDenied,
        Self::NoSlides,
        Self::SlideOutOfRange,
        Self::NothingToUndo,
        Self::NothingToRedo,
        Self::OutputNotFound,
        Self::OutputUnavailable,
        Self::OutputTimedOut,
        Self::MonitorNotFound,
        Self::UnknownPanel,
        Self::InvalidLayout,
        Self::PanelsLocked,
        Self::InvalidSettingsFile,
        Self::NoLibrary,
        Self::NoService,
        Self::TourShowing,
        Self::EntryNotFound,
        Self::NothingInEditor,
        Self::NotALibrary,
        Self::AlreadyALibrary,
        Self::LibraryUnreadable,
        Self::ItemNotFound,
        Self::ItemReadOnly,
        Self::InvalidItem,
        Self::ItemUnreadable,
        Self::ChangedOutside,
        Self::FileError,
        Self::InvalidPack,
        Self::VariationNotFound,
        Self::ItemHasNoSlides,
        Self::ItemHasNoTheme,
        Self::ThemeIsDefault,
        Self::LastBibleTheme,
        Self::NameRequired,
        Self::LibraryUnavailable,
        Self::LookalikeFound,
        Self::ArrangementsDiffer,
        Self::VersionNotFound,
        Self::NoThemeToBlankTo,
        Self::NoPresentationApp,
        Self::PresentationAppNotAllowed,
        Self::PresentationAppFailed,
        Self::PresentationNotImported,
        Self::NotMedia,
        Self::NotImported,
        Self::ObsUnavailable,
        Self::DownloadFailed,
        Self::PluginNotAdded,
        Self::PluginNotFound,
        Self::PluginUnavailable,
        Self::PluginCommandFailed,
        Self::PluginStopped,
        Self::PluginInvalid,
        Self::PluginUpdateFailed,
        Self::NoUpdateSource,
        Self::UpdateCheckFailed,
        Self::CoreStopped,
        Self::Internal,
    ];

    /// The Fluent message shown to users for this error, such as
    /// `error-no-slides`.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::UnknownCommand => "error-unknown-command",
            Self::InvalidArguments => "error-invalid-arguments",
            Self::PermissionDenied => "error-permission-denied",
            Self::NoSlides => "error-no-slides",
            Self::SlideOutOfRange => "error-slide-out-of-range",
            Self::NothingToUndo => "error-nothing-to-undo",
            Self::NothingToRedo => "error-nothing-to-redo",
            Self::OutputNotFound => "error-output-not-found",
            Self::OutputUnavailable => "error-output-unavailable",
            Self::OutputTimedOut => "error-output-timed-out",
            Self::MonitorNotFound => "error-monitor-not-found",
            Self::UnknownPanel => "error-unknown-panel",
            Self::InvalidLayout => "error-invalid-layout",
            Self::PanelsLocked => "error-panels-locked",
            Self::InvalidSettingsFile => "error-invalid-settings-file",
            Self::NoLibrary => "error-no-library",
            Self::NoService => "error-no-service",
            Self::TourShowing => "error-tour-showing",
            Self::EntryNotFound => "error-entry-not-found",
            Self::NothingInEditor => "error-nothing-in-editor",
            Self::NotALibrary => "error-not-a-library",
            Self::AlreadyALibrary => "error-already-a-library",
            Self::LibraryUnreadable => "error-library-unreadable",
            Self::ItemNotFound => "error-item-not-found",
            Self::ItemReadOnly => "error-item-read-only",
            Self::InvalidItem => "error-invalid-item",
            Self::ItemUnreadable => "error-item-unreadable",
            Self::ChangedOutside => "error-changed-outside",
            Self::FileError => "error-file-error",
            Self::InvalidPack => "error-invalid-pack",
            Self::VariationNotFound => "error-variation-not-found",
            Self::ItemHasNoSlides => "error-item-has-no-slides",
            Self::ItemHasNoTheme => "error-item-has-no-theme",
            Self::ThemeIsDefault => "error-theme-is-default",
            Self::LastBibleTheme => "error-last-bible-theme",
            Self::NameRequired => "error-name-required",
            Self::LibraryUnavailable => "error-library-unavailable",
            Self::LookalikeFound => "error-lookalike-found",
            Self::ArrangementsDiffer => "error-arrangements-differ",
            Self::VersionNotFound => "error-version-not-found",
            Self::NoThemeToBlankTo => "error-no-theme-to-blank-to",
            Self::NoPresentationApp => "error-no-presentation-app",
            Self::PresentationAppNotAllowed => "error-presentation-app-not-allowed",
            Self::PresentationAppFailed => "error-presentation-app-failed",
            Self::PresentationNotImported => "error-presentation-not-imported",
            Self::NotMedia => "error-not-media",
            Self::NotImported => "error-not-imported",
            Self::ObsUnavailable => "error-obs-unavailable",
            Self::DownloadFailed => "error-download-failed",
            Self::PluginNotAdded => "error-plugin-not-added",
            Self::PluginNotFound => "error-plugin-not-found",
            Self::PluginUnavailable => "error-plugin-unavailable",
            Self::PluginCommandFailed => "error-plugin-command-failed",
            Self::PluginStopped => "error-plugin-stopped",
            Self::PluginInvalid => "error-plugin-invalid",
            Self::PluginUpdateFailed => "error-plugin-update-failed",
            Self::NoUpdateSource => "error-no-update-source",
            Self::UpdateCheckFailed => "error-update-check-failed",
            Self::CoreStopped => "error-core-stopped",
            Self::Internal => "error-internal",
        }
    }

    /// A representative error with this code, for documentation and tests.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "one arm for each code")]
    pub fn example(self) -> ApiError {
        match self {
            Self::UnknownCommand => ApiError::UnknownCommand {
                command: "live.next_song".into(),
            },
            Self::InvalidArguments => ApiError::InvalidArguments {
                command: "live.go_to_slide".into(),
                problem: "missing field `index`".into(),
            },
            Self::PermissionDenied => ApiError::PermissionDenied {
                command: "live.next_slide".into(),
                required: Scope::Control,
            },
            Self::NoSlides => ApiError::NoSlides,
            Self::SlideOutOfRange => ApiError::SlideOutOfRange { index: 7, count: 3 },
            Self::NothingToUndo => ApiError::NothingToUndo,
            Self::NothingToRedo => ApiError::NothingToRedo,
            Self::OutputNotFound => ApiError::OutputNotFound {
                output: OutputId::new("stage"),
            },
            Self::OutputUnavailable => ApiError::OutputUnavailable,
            Self::OutputTimedOut => ApiError::OutputTimedOut,
            Self::MonitorNotFound => ApiError::MonitorNotFound { monitor: 3 },
            Self::UnknownPanel => ApiError::UnknownPanel {
                panel: PanelId::new("lyrics"),
            },
            Self::InvalidLayout => ApiError::InvalidLayout {
                problem: "no tab group has id 9".into(),
            },
            Self::PanelsLocked => ApiError::PanelsLocked,
            Self::InvalidSettingsFile => ApiError::InvalidSettingsFile {
                path: "/Users/me/Desktop/Song list.csv".into(),
                problem: "the file is not valid JSON".into(),
            },
            Self::NoLibrary => ApiError::NoLibrary,
            Self::NoService => ApiError::NoService,
            Self::TourShowing => ApiError::TourShowing,
            Self::EntryNotFound => ApiError::EntryNotFound { entry: "e7".into() },
            Self::NothingInEditor => ApiError::NothingInEditor,
            Self::NotALibrary => ApiError::NotALibrary {
                path: "/Users/me/Documents".into(),
            },
            Self::AlreadyALibrary => ApiError::AlreadyALibrary {
                path: "/Users/me/Church Library".into(),
            },
            Self::LibraryUnreadable => ApiError::LibraryUnreadable {
                path: "/Users/me/Church Library".into(),
                problem: "the file is not valid JSON".into(),
            },
            Self::ItemNotFound => ApiError::ItemNotFound {
                id: "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10".into(),
            },
            Self::ItemReadOnly => ApiError::ItemReadOnly {
                id: "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10".into(),
            },
            Self::InvalidItem => ApiError::InvalidItem {
                count: 1,
                path: "/title".into(),
                problem: "the title is empty".into(),
                problem_id: "library-problem-empty-title".into(),
                problem_args: BTreeMap::new(),
            },
            Self::ItemUnreadable => ApiError::ItemUnreadable {
                path: "songs/amazing-grace.opal".into(),
                problem: "the file is not valid JSON".into(),
            },
            Self::ChangedOutside => ApiError::ChangedOutside {
                path: "songs/amazing-grace.opal".into(),
            },
            Self::FileError => ApiError::FileError {
                path: "songs/amazing-grace.opal".into(),
                problem: "permission denied".into(),
            },
            Self::InvalidPack => ApiError::InvalidPack {
                problem: "the pack has an entry with an unsafe name: ../evil.opal".into(),
            },
            Self::VariationNotFound => ApiError::VariationNotFound {
                variation: "acoustic".into(),
            },
            Self::ItemHasNoSlides => ApiError::ItemHasNoSlides {
                kind: "media".into(),
            },
            Self::ItemHasNoTheme => ApiError::ItemHasNoTheme {
                kind: "presentation".into(),
            },
            Self::ThemeIsDefault => ApiError::ThemeIsDefault {
                title: "Evening".into(),
                default_for: "songs".into(),
            },
            Self::LastBibleTheme => ApiError::LastBibleTheme {
                title: "Plain Bible".into(),
            },
            Self::NameRequired => ApiError::NameRequired {
                library: "St Peter’s shared".into(),
            },
            Self::LibraryUnavailable => ApiError::LibraryUnavailable {
                library: "St Peter’s shared".into(),
                path: "/Volumes/Shared/St Peter’s shared".into(),
            },
            Self::LookalikeFound => ApiError::LookalikeFound {
                library: "St Peter’s shared".into(),
                title: "Amazing grace".into(),
                theirs: "Amazing Grace (My chains are gone)".into(),
                count: 1,
            },
            Self::ArrangementsDiffer => ApiError::ArrangementsDiffer {
                library: "My library".into(),
                title: "Amazing Grace".into(),
                arrangement: "Youth band".into(),
                count: 1,
            },
            Self::VersionNotFound => ApiError::VersionNotFound {
                id: "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f10".into(),
                version: "2026-12-08T09-14-03.120Z--3f9a1c2e.opal".into(),
            },
            Self::NoThemeToBlankTo => ApiError::NoThemeToBlankTo {
                kind: "presentation".into(),
            },
            Self::NoPresentationApp => ApiError::NoPresentationApp {
                kind: "keynote".into(),
            },
            Self::PresentationAppNotAllowed => ApiError::PresentationAppNotAllowed {
                app: "Keynote".into(),
            },
            Self::PresentationAppFailed => ApiError::PresentationAppFailed {
                app: "PowerPoint".into(),
                problem: "the file could not be opened".into(),
            },
            Self::PresentationNotImported => ApiError::PresentationNotImported {
                file: "Notices.pptx".into(),
                reason: "empty".into(),
            },
            Self::NotMedia => ApiError::NotMedia {
                file: "Notices.pptx".into(),
                others: 0,
            },
            Self::NotImported => ApiError::NotImported {
                path: "/Users/me/Desktop/Amazing Grace.xml".into(),
                reason: "unreadable".into(),
                problem: "the XML ends early".into(),
            },
            Self::ObsUnavailable => ApiError::ObsUnavailable {
                problem: "connection refused".into(),
            },
            Self::DownloadFailed => ApiError::DownloadFailed {
                problem: "the server did not answer".into(),
            },
            Self::PluginNotAdded => ApiError::PluginNotAdded {
                name: "Planning Centre".into(),
                reason: "unsupported".into(),
                problem: "this version of Opal can't run plugins".into(),
            },
            Self::PluginNotFound => ApiError::PluginNotFound {
                id: "org.example.stream".into(),
            },
            Self::PluginUnavailable => ApiError::PluginUnavailable {
                name: "Stream tools".into(),
                command: "org.example.stream.blank".into(),
                reason: "off".into(),
                problem: "the plugin is turned off".into(),
            },
            Self::PluginCommandFailed => ApiError::PluginCommandFailed {
                name: "Stream tools".into(),
                message: "The stream isn’t running.".into(),
            },
            Self::PluginStopped => ApiError::PluginStopped {
                name: "Stream tools".into(),
                problem: "it ran for more than 5 seconds".into(),
            },
            Self::PluginInvalid => ApiError::PluginInvalid {
                problems: "`version` `one` is not a version".into(),
            },
            Self::PluginUpdateFailed => ApiError::PluginUpdateFailed {
                name: "Stream tools".into(),
                problem: "the download didn’t match its checksum".into(),
            },
            Self::NoUpdateSource => ApiError::NoUpdateSource,
            Self::UpdateCheckFailed => ApiError::UpdateCheckFailed {
                problem: "the server did not answer".into(),
            },
            Self::CoreStopped => ApiError::CoreStopped,
            Self::Internal => ApiError::Internal {
                problem: "example".into(),
            },
        }
    }
}

impl ApiError {
    /// This error's code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::UnknownCommand { .. } => ErrorCode::UnknownCommand,
            Self::InvalidArguments { .. } => ErrorCode::InvalidArguments,
            Self::PermissionDenied { .. } => ErrorCode::PermissionDenied,
            Self::NoSlides => ErrorCode::NoSlides,
            Self::SlideOutOfRange { .. } => ErrorCode::SlideOutOfRange,
            Self::NothingToUndo => ErrorCode::NothingToUndo,
            Self::NothingToRedo => ErrorCode::NothingToRedo,
            Self::OutputNotFound { .. } => ErrorCode::OutputNotFound,
            Self::OutputUnavailable => ErrorCode::OutputUnavailable,
            Self::OutputTimedOut => ErrorCode::OutputTimedOut,
            Self::MonitorNotFound { .. } => ErrorCode::MonitorNotFound,
            Self::UnknownPanel { .. } => ErrorCode::UnknownPanel,
            Self::InvalidLayout { .. } => ErrorCode::InvalidLayout,
            Self::PanelsLocked => ErrorCode::PanelsLocked,
            Self::InvalidSettingsFile { .. } => ErrorCode::InvalidSettingsFile,
            Self::NoLibrary => ErrorCode::NoLibrary,
            Self::NoService => ErrorCode::NoService,
            Self::TourShowing => ErrorCode::TourShowing,
            Self::EntryNotFound { .. } => ErrorCode::EntryNotFound,
            Self::NothingInEditor => ErrorCode::NothingInEditor,
            Self::NotALibrary { .. } => ErrorCode::NotALibrary,
            Self::AlreadyALibrary { .. } => ErrorCode::AlreadyALibrary,
            Self::LibraryUnreadable { .. } => ErrorCode::LibraryUnreadable,
            Self::ItemNotFound { .. } => ErrorCode::ItemNotFound,
            Self::ItemReadOnly { .. } => ErrorCode::ItemReadOnly,
            Self::InvalidItem { .. } => ErrorCode::InvalidItem,
            Self::ItemUnreadable { .. } => ErrorCode::ItemUnreadable,
            Self::ChangedOutside { .. } => ErrorCode::ChangedOutside,
            Self::FileError { .. } => ErrorCode::FileError,
            Self::InvalidPack { .. } => ErrorCode::InvalidPack,
            Self::VariationNotFound { .. } => ErrorCode::VariationNotFound,
            Self::ItemHasNoSlides { .. } => ErrorCode::ItemHasNoSlides,
            Self::ItemHasNoTheme { .. } => ErrorCode::ItemHasNoTheme,
            Self::ThemeIsDefault { .. } => ErrorCode::ThemeIsDefault,
            Self::LastBibleTheme { .. } => ErrorCode::LastBibleTheme,
            Self::NameRequired { .. } => ErrorCode::NameRequired,
            Self::LibraryUnavailable { .. } => ErrorCode::LibraryUnavailable,
            Self::LookalikeFound { .. } => ErrorCode::LookalikeFound,
            Self::ArrangementsDiffer { .. } => ErrorCode::ArrangementsDiffer,
            Self::VersionNotFound { .. } => ErrorCode::VersionNotFound,
            Self::NoThemeToBlankTo { .. } => ErrorCode::NoThemeToBlankTo,
            Self::NoPresentationApp { .. } => ErrorCode::NoPresentationApp,
            Self::PresentationAppNotAllowed { .. } => ErrorCode::PresentationAppNotAllowed,
            Self::PresentationAppFailed { .. } => ErrorCode::PresentationAppFailed,
            Self::PresentationNotImported { .. } => ErrorCode::PresentationNotImported,
            Self::NotMedia { .. } => ErrorCode::NotMedia,
            Self::NotImported { .. } => ErrorCode::NotImported,
            Self::ObsUnavailable { .. } => ErrorCode::ObsUnavailable,
            Self::DownloadFailed { .. } => ErrorCode::DownloadFailed,
            Self::PluginNotAdded { .. } => ErrorCode::PluginNotAdded,
            Self::PluginNotFound { .. } => ErrorCode::PluginNotFound,
            Self::PluginUnavailable { .. } => ErrorCode::PluginUnavailable,
            Self::PluginCommandFailed { .. } => ErrorCode::PluginCommandFailed,
            Self::PluginStopped { .. } => ErrorCode::PluginStopped,
            Self::PluginInvalid { .. } => ErrorCode::PluginInvalid,
            Self::PluginUpdateFailed { .. } => ErrorCode::PluginUpdateFailed,
            Self::NoUpdateSource => ErrorCode::NoUpdateSource,
            Self::UpdateCheckFailed { .. } => ErrorCode::UpdateCheckFailed,
            Self::CoreStopped => ErrorCode::CoreStopped,
            Self::Internal { .. } => ErrorCode::Internal,
        }
    }

    /// The Fluent message shown to users. Its variables are this error's
    /// detail fields.
    #[must_use]
    pub const fn fluent_id(&self) -> &'static str {
        self.code().fluent_id()
    }
}

/// An error as sent over MCP: the code and details, plus an English message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ErrorBody {
    /// The error.
    #[serde(flatten)]
    pub error: ApiError,
    /// The error in English, for logs and assistants.
    pub message: String,
}

impl From<ApiError> for ErrorBody {
    fn from(error: ApiError) -> Self {
        Self {
            message: error.to_string(),
            error,
        }
    }
}

/// The result of a command or query as sent over MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Envelope<T> {
    /// It worked.
    Ok {
        /// The command's receipt or the query's output.
        result: T,
    },
    /// It failed.
    Error {
        /// Why.
        error: ErrorBody,
    },
}

impl<T> From<Result<T, ApiError>> for Envelope<T> {
    fn from(result: Result<T, ApiError>) -> Self {
        match result {
            Ok(result) => Self::Ok { result },
            Err(error) => Self::Error {
                error: error.into(),
            },
        }
    }
}

impl<T> Envelope<T> {
    /// Turns the envelope back into a `Result`.
    pub fn into_result(self) -> Result<T, ApiError> {
        match self {
            Self::Ok { result } => Ok(result),
            Self::Error { error } => Err(error.error),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ApiError, Envelope, ErrorCode};

    #[test]
    fn examples_have_their_own_code() {
        for code in ErrorCode::ALL {
            assert_eq!(code.example().code(), code);
            let wire = serde_json::to_value(code).unwrap();
            let error = serde_json::to_value(code.example()).unwrap();
            assert_eq!(error["code"], wire);
        }
    }

    #[test]
    fn envelopes_round_trip() {
        let ok: Envelope<u32> = Ok(5).into();
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            json!({ "status": "ok", "result": 5 })
        );

        let failed: Envelope<u32> = Err(ApiError::SlideOutOfRange { index: 7, count: 3 }).into();
        let wire = serde_json::to_value(&failed).unwrap();
        assert_eq!(
            wire,
            json!({
                "status": "error",
                "error": {
                    "code": "slide_out_of_range",
                    "details": { "index": 7, "count": 3 },
                    "message": "there is no slide at index 7; 3 slides are loaded and indexes start at 0",
                },
            })
        );
        let back: Envelope<u32> = serde_json::from_value(wire).unwrap();
        assert_eq!(
            back.into_result(),
            Err(ApiError::SlideOutOfRange { index: 7, count: 3 })
        );
    }

    #[test]
    fn errors_without_details_have_only_a_code() {
        let failed: Envelope<()> = Err(ApiError::NoSlides).into();
        let wire = serde_json::to_value(&failed).unwrap();
        assert_eq!(
            wire["error"],
            json!({ "code": "no_slides", "message": "no slides are loaded" })
        );
        let back: Envelope<()> = serde_json::from_value(wire).unwrap();
        assert_eq!(back.into_result(), Err(ApiError::NoSlides));
    }
}
