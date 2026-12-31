//! The command, query and event contract shared by the UI, MCP server and CLI.
//!
//! Every user-visible action in Opal is a [`Command`] (it changes something)
//! or a [`Query`] (it reads something). The core in `opal-core` is the only
//! thing that carries them out, and it announces what changed as [`Event`]s.
//!
//! # Adding a command
//!
//! Commands and queries are declared once, in `src/commands.rs`. That single
//! entry produces the payload struct with its JSON Schema, the variant on
//! [`Command`] or [`Query`], the static [`Meta`] and the [`Registry`] entry.
//! After adding one:
//!
//! 1. add its title and `.description` to `i18n/en-AU/commands.ftl` (a test
//!    fails until you do);
//! 2. handle it in `opal-core` (the compiler points at the `match`);
//! 3. bless the schema snapshot with `OPAL_BLESS=1 cargo test -p opal-api`.
//!
//! # Wire format
//!
//! Commands and queries are addressed by a stable id such as
//! `live.next_slide` and take a JSON object of arguments. Results travel in an
//! [`Envelope`]:
//!
//! ```json
//! { "status": "ok", "result": { "revision": 4, "events": [] } }
//! { "status": "error", "error": { "code": "no_slides", "message": "no slides are loaded" } }
//! ```
//!
//! Slide indexes are zero-based everywhere.

mod alerts;
pub mod columns;
mod commands;
mod error;
mod event;
mod layout;
mod library;
mod list_keys;
mod macros;
mod meta;
mod plugins;
mod registry;
mod scope;
mod shortcut;
mod song_import;
mod types;

pub use alerts::{
    ALERT_MAX_CHARS, ALERT_PLACEHOLDER, AlertList, AlertPosition, AlertStyle, SavedAlert,
    ShownAlert, fill_placeholder, scroll_pass_seconds,
};
pub use columns::{LibraryTab, LibraryView};
pub use commands::{
    AddAsset, AddBundledBibles, AddLanguage, AddLiveFeed, AddLoopItems, AddMedia,
    AddPassageToService, AddPresentation, AddServiceHeading, AddSong, AddSongFromText,
    AddStarterStyles, AddStarterThemes, AddToLoop, AddToService, AddTrack, AddWebPage,
    ApplyLayoutPreset, Blank, BlankToBackground, BlankToBlack, BlankToDesktop, BlankToLogo,
    CancelImport, CancelLanguageModel, CcliUsageReport, ChangeSlide, ChangeTheme, ChangeThemeLayer,
    CheckForUpdates, CheckPluginUpdates, CheckSettingsImport, ClearLive, CloseEditor, ClosePanel,
    CollapseEntries, Command, CompareLibraries, CompareVersions, ControlLoop, ControlMedia,
    ConvertToPdf, CopyItems, CopyVersionAsNew, CreateFolder, CreateLibrary, CreateMcpToken,
    DeleteAlert, DeleteFilter, DeleteFolder, DeleteItem, DeleteLayoutPreset, DeleteUsage,
    DifferingArrangements, DiscardServiceChanges, DismissCrashReports, DownloadBible,
    DownloadLanguageModel, DownloadPluginUpdate, DuplicateItem, EditHere, EditPresentationFile,
    EndTour, ExpandEntries, ExportCcliUsage, ExportItemSlides, ExportOpenLyrics, ExportPack,
    ExportServiceOrder, ExportServiceSlides, ExportSettings, ExportSongList, FindDuplicates,
    FinishSetup, ForgetLibrary, GetBibleBooks, GetBibleCatalogue, GetBibleUsage, GetEditorState,
    GetEntryItem, GetEntrySlides, GetEntryTheme, GetFileDetails, GetItem, GetItemPreview,
    GetItemTheme, GetLanguageModelStatus, GetLayout, GetLibraryState, GetLibraryStats,
    GetLiveState, GetLoopItems, GetMcpAccess, GetMissingFonts, GetNdiStatus, GetObsState,
    GetPassage, GetPassageStatus, GetPluginLog, GetPresentationFonts, GetPreviewState,
    GetServiceState, GetSettings, GetThemeUsage, GetThumbnail, GetVersion, GoLive, GoToEntry,
    GoToSection, GoToSlide, HideAlert, IdentifyScreens, IgnoreSpelling, ImportBible, ImportFiles,
    ImportPack, ImportSettings, InsertCopyright, InspectBibleFiles, InspectPack, InspectPlugin,
    InstallPlugin, LearnSpelling, ListAlerts, ListBibles, ListCommands, ListConflicts,
    ListCrashReports, ListFolders, ListLibraries, ListOutputs, ListPlugins, ListPresentationApps,
    ListRestrictedFonts, ListSharedChanges, ListSharedValues, ListSpellingLanguages, ListTags,
    ListVersions, LoadItem, LoadPluginFolder, LoadSlides, MakeVersionCurrent, MarkSharedSeen,
    MatchSongs, MoveInService, MoveLibrary, MoveLoopItems, MovePanel, MoveToFolder, NewLibraryLoop,
    NewLoop, NewPlugin, NewService, NewTheme, NextItem, NextSlide, NotifyFromPlugin,
    OpenDownloadPage, OpenEditor, OpenLibrary, OpenNdiWebsite, OpenPalette, OpenPluginWebsite,
    OpenService, OpenUserGuide, PackPlugin, PlayPreviewTimings, PlayTrack, PrepareSong,
    PreviewControlLoop, PreviewControlMedia, PreviewEntry, PreviewGoToSlide, PreviewItem,
    PreviewNextSlide, PreviewPassage, PreviewPreviousSlide, PreviewServiceOrder, PreviousItem,
    PreviousSlide, PrintServiceOrder, Query, QueryResponse, ReadItemFile, Redo, RefreshPassage,
    Reindex, RemoveBible, RemoveFromService, RemoveLanguageModel, RemoveLoopItems, RemovePlugin,
    RenameFolder, RenameItem, RenameLayoutPreset, RenameLibrary, RenameSharedValue, Rescan,
    ResetGroup, ResetLayout, ResetLoopItems, ResetSlide, ResetThemeGroup, ResizeSplit,
    ResolveConflict, RestoreLayout, RevokeMcpToken, RunPlugin, SaveAlert, SaveFilter, SaveItem,
    SaveLayoutPreset, SaveLoopToLibrary, SaveService, SaveServiceAs, Search, SearchBible,
    SetAdvance, SetAlertStyle, SetAppearance, SetBibleChoice, SetBibleDetails, SetBibleTheme,
    SetCcliLicence, SetChords, SetContributorName, SetDefaultTheme, SetDefaults, SetDisplayOutput,
    SetEditorSplit, SetEntryBackground, SetFavourite, SetGeneral, SetKeepPointerOff,
    SetLanguageModel, SetLibraryColumns, SetLibraryHistory, SetLibraryView, SetLiveBackground,
    SetLiveBehaviour, SetLiveTheme, SetLiveTimings, SetLogo, SetLogoLook, SetLoopItem,
    SetLoopRepeat, SetLoopTiming, SetLoopTransition, SetMcpNetwork, SetNdi, SetNdiStream, SetObs,
    SetObsEnabled, SetObsScene, SetObsTextSource, SetOutputKeying, SetOutputMonitor,
    SetOutputRegion, SetOutputSafeArea, SetOutputStage, SetOutputTheme, SetPanelsLocked,
    SetPluginEnabled, SetPluginSetting, SetPresentationFont, SetPresentationNotes,
    SetPresentationShow, SetPresentationTimings, SetPresentations, SetPreviewBackground,
    SetPreviewTheme, SetRemoteControl, SetReopen, SetScreenRole, SetSectionColours,
    SetServiceDetails, SetServiceEntry, SetServiceTheme, SetShortcuts, SetSoundOutput, SetSpelling,
    SetTags, SetThemeBackground, SetThemeLevel, SetThemeShapes, SetUpSlideShow, SetUsageTracking,
    ShowAlert, ShowCrashReport, ShowHistory, ShowInFolder, ShowLibraryFiles, ShowLibraryFolder,
    ShowLiveNotes, ShowPanel, ShowPassage, ShowPluginFolder, ShowPreviewNotes, ShowSharedChanges,
    StartTour, SwitchObsScene, TakeScreenshot, ToggleEditorChords, ToggleSectionNumbering,
    ToggleServiceTimes, TransposeDown, TransposeUp, TrashUnreadableFiles, Unblank, Undo,
    UseLibraryCopy, ValidatePlugin,
};
pub use error::{ApiError, Envelope, ErrorBody, ErrorCode};
pub use event::{Event, EventRecord};
pub use layout::{
    DockEdge, DockTarget, EditorSplit, LayoutGroup, LayoutPreset, LayoutPresets, LayoutSplit,
    LayoutState, MAX_THEME_SHAPES, PanelId, SavedLayout, SplitAxis, parse_shape,
};
pub use library::{
    ArrangementChoice, ArrangementDifference, ArrangementDifferences, ArrangementKeep,
    ArrangementOutline, BibleBook, BibleBooks, BibleCatalogue, BibleFileInfo, BibleList,
    BibleSearchResults, BibleServiceUse, BibleSummary, BibleUsage, CatalogueBible, ComparedDetail,
    ComparedSection, ConflictAction, ConflictFileInfo, ConflictInfo, ConflictKind, ConflictList,
    ConflictSuggestion, DuplicateSongs, Duplicates, FieldFilter, FileDetails, FileIssue,
    FolderInfo, FolderList, FolderTab, FoundVerseText, ImportSkip, IssueSeverity, ItemDetails,
    ItemFromFile, ItemInfo, ItemIssue, ItemPreview, ItemTheme, ItemVersion, ItemVersionInfo,
    ItemVersions, KnownLibrary, LanguageInfo, LibraryComparison, LibraryDifference, LibraryInfo,
    LibraryList, LibraryState, LibraryStats, MatchedOn, MissingFonts, MissingTheme, PackClash,
    PackContents, PackItemChoice, PackItemInfo, PackStyleChoice, PassageText, PassageVerseText,
    PresentationFont, PresentationFonts, Problem, RestrictedFonts, SavedFilterInfo, SearchHit,
    SearchResults, SearchSort, SharedChange, SharedChanges, SharedCount, SharedField,
    SharedLibraryChanges, SharedValue, SharedValues, SongMatch, SongMatches, TagCount, TagList,
    ThemeUsage, ThemeUser, VariationSummary, VersionComparison,
};
pub use list_keys::{LIST_KEYS, ListKey, list_key};
pub use meta::{CommandSpec, FluentKey, Kind, Meta, QuerySpec};
pub use plugins::{
    DEVELOPER_COMMANDS, DownloadedPlugin, PluginCheck, PluginChoice, PluginCommand, PluginInfo,
    PluginList, PluginLog, PluginMenu, PluginPreset, PluginUpdate, PluginUpdates, PluginValidation,
};
pub use registry::{Descriptor, Registry, Request, registry};
pub use scope::Scope;
pub use shortcut::Shortcut;
pub use song_import::{
    CopyrightSeparator, DraftChange, DraftChangeKind, DraftLine, DraftSection, DraftSegment,
    LanguageModelSettings, LanguageModelStatus, SongDraft, SourceLine,
};
pub use types::{
    Appearance, AutoAdvance, BibleChoice, BlankMode, BookNames, CcliSongUsage, CcliTimes,
    CcliUsage, ChordNotation, ChordSettings, CommandInfo, CommandList, CrashReport, CrashReports,
    DEFAULT_SERVICE_NAME, EditorRequest, EditorState, EndOfItem, EntryInfo, EntryLoop,
    EntryPassage, EntryProblem, EntrySlides, EntryTransition, FeedKind, GeneralSettings,
    ImportStage, ImportStep, ItemDefaults, Keying, LiveBehaviour, LiveItem, LiveSection, LiveState,
    LogoFit, LoopAction, LoopEnd, LoopItemChoice, LoopItemInfo, LoopSlideTime, LoopStatus,
    LoopTime, McpAccess, McpPairing, McpToken, MediaAction, MediaProgress, Monitor, NdiFrameRate,
    NdiPage, NdiResolution, NdiSettings, NdiStatus, NdiStream, ObsMoment, ObsSettings, ObsState,
    OrderPreview, OutputId, OutputInfo, OutputList, OutputRegion, OutputSettings, OutputState,
    PaperSize, PassageStatus, PresentationApp, PresentationAppInfo, PresentationApps,
    PresentationImport, PresentationSettings, PreviewState, PrintOptions, Receipt,
    ReferenceSeparators, SafeAreaInsets, ScreenArea, ScreenRole, Screenshot, ServiceDay,
    ServiceInfo, ServiceState, Settings, SettingsImport, SlideFollow, SlideGroup, SlideScope,
    SoundRole, SpellingLanguage, SpellingLanguages, SpellingSettings, TextMark, ThemeBackground,
    ThemeGroup, ThemeLevel, Thumbnail, ThumbnailMissing, Tour, UpdateCheck, VerseBrackets,
    VerseLayout,
};

/// The result type used throughout the command bus.
pub type ApiResult<T> = Result<T, ApiError>;
