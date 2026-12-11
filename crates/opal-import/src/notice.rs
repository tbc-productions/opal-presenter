//! What importers report: warnings about an item or a field, reasons an item
//! was skipped, and errors that stop a whole import. Each has a Fluent
//! message in `i18n/en-AU/import.ftl`; `Display` gives English for logs.

use opal_model::Problem;

macro_rules! notices {
    ($(#[$enum_meta:meta])* $name:ident {
        $(
            $(#[$doc:meta])*
            $variant:ident { $($field:ident : $ty:ty),* } = $id:literal, $message:literal;
        )+
    }) => {
        $(#[$enum_meta])*
        #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
        #[allow(missing_docs)] // Fields are described by the variant.
        pub enum $name {
            $( $(#[$doc])* #[error($message)] $variant { $($field: $ty),* }, )+
        }

        impl $name {
            /// Every Fluent message these use, with their variables.
            pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] =
                &[$( ($id, &[$(stringify!($field)),*]) ),+];

            /// The Fluent message shown to users.
            #[must_use]
            pub const fn fluent_id(&self) -> &'static str {
                match self { $( Self::$variant { .. } => $id, )+ }
            }

            /// The variables for the Fluent message, named as the fields are.
            #[must_use]
            pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
                match self {
                    $( Self::$variant { $($field),* } => vec![$( (stringify!($field), $field.to_string()) ),*], )+
                }
            }
        }
    };
}

notices! {
    /// Something an importer changed, guessed or left out. The item (if
    /// any) was still imported.
    Notice {
        /// The file was not UTF-8 or UTF-16, so its encoding was guessed.
        EncodingGuessed { encoding: String } = "import-warning-encoding-guessed",
            "the file is not UTF-8, so it was read as {encoding}";
        /// A key could not be read; it is kept in metadata.
        InvalidKey { value: String } = "import-warning-invalid-key",
            "`{value}` is not a key Opal understands; it was kept as metadata";
        /// A CCLI number had characters other than digits.
        InvalidCcli { value: String } = "import-warning-invalid-ccli",
            "`{value}` is not a CCLI song number; it was kept as metadata";
        /// A tempo was not a number of beats per minute.
        InvalidTempo { value: String } = "import-warning-invalid-tempo",
            "`{value}` is not a tempo in beats per minute; it was kept as metadata";
        /// A language tag was malformed and was left out.
        InvalidLanguage { value: String } = "import-warning-invalid-language",
            "`{value}` is not a language tag, so it was left out";
        /// The verse order names a section the song does not have.
        UnknownSectionInOrder { section: String } = "import-warning-unknown-section-in-order",
            "the verse order names `{section}`, which the song does not have, so it was left out";
        /// The source's section type is not one Opal knows.
        UnknownSectionType { value: String } = "import-warning-unknown-section-type",
            "`{value}` is not a section type Opal knows, so it was imported as Other";
        /// Two sections had the same name; the second was renamed.
        DuplicateSection { section: String, renamed: String } = "import-warning-duplicate-section",
            "there is more than one section called `{section}`; one was renamed `{renamed}`";
        /// A formatting tag Opal cannot map; its text was kept unformatted.
        UnknownFormattingTag { tag: String } = "import-warning-unknown-formatting-tag",
            "the formatting tag `{tag}` was not recognised, so its text was kept without formatting";
        /// A ChordPro directive Opal does not use.
        UnknownDirective { directive: String } = "import-warning-unknown-directive",
            "the directive `{directive}` was not recognised and was left out";
        /// A block (tablature, grid, notation) that has no place on slides.
        SkippedBlock { block: String } = "import-warning-skipped-block",
            "a `{block}` block was left out because it cannot be shown on slides";
        /// A chord recall with no chorus before it.
        ChorusRecallWithoutChorus {} = "import-warning-chorus-recall-without-chorus",
            "the song asks for the chorus before it has one, so that repeat was left out";
        /// An OpenLyrics chord structure Opal does not know.
        UnknownChordStructure { structure: String } = "import-warning-unknown-chord-structure",
            "the chord structure `{structure}` was not recognised and was written as it is";
        /// Transliterated lyrics were left out.
        TransliterationSkipped { language: String, script: String } = "import-warning-transliteration-skipped",
            "the transliteration of the {language} lyrics into {script} was left out";
        /// A translated section with no section in the original language.
        TranslationWithoutOriginal { section: String, language: String } = "import-warning-translation-without-original",
            "section `{section}` exists only in {language}, so it was added as its own section";
        /// A media file a song refers to could not be found.
        MediaMissing { path: String } = "import-warning-media-missing",
            "the media file `{path}` could not be found, so it was left out";
        /// A slide theme (positions and fonts in pixels) was left out.
        SlideThemeNotImported {} = "import-warning-slide-theme-not-imported",
            "the song's own slide theme was left out; themes come in a later version";
        /// Lines starting with a character the format's documentation does
        /// not describe; their text was kept as lyrics.
        UnknownLineMarker { marker: String } = "import-warning-unknown-line-marker",
            "some lines start with `{marker}`, which Opal doesn't know; their text was kept as lyrics";
        /// Part of a binary file could not be read; what came before it was
        /// imported.
        PartUnreadable {} = "import-warning-part-unreadable",
            "part of the file could not be read, so it was left out";
        /// Parts of a data folder that the importer does not import.
        NotImported { what: String, count: u64 } = "import-warning-not-imported",
            "{count} {what} were not imported";
        /// A theme's font is named, but its file does not come with it.
        ThemeFontNotIncluded { font: String } = "import-warning-theme-font-not-included",
            "the theme uses the font `{font}`, whose file does not come with it";
        /// Part of an OpenLP theme has no equivalent in an Opal theme. `part` is
        /// `stream-background`, `transition`, `positions`, `video-background`
        /// or `image-background`.
        ThemePartNotImported { part: String } = "import-warning-theme-part-not-imported",
            "part of the theme ({part}) could not be imported exactly";
        /// A service entry's song, slides or file was not in the library,
        /// so it was made from the service file's own copy.
        AddedFromService { title: String } = "import-warning-added-from-service",
            "`{title}` was not in the library, so it was added from the service file";
        /// A service entry with several pictures became one entry per
        /// picture.
        ServiceItemSplit { title: String, count: u64 } = "import-warning-service-item-split",
            "`{title}` has {count} pictures, so it became {count} entries";
        /// The theme a service or entry used was not found among the
        /// themes.
        ServiceThemeMissing { theme: String } = "import-warning-service-theme-missing",
            "the theme `{theme}` was not found among the themes, so the library's theme is used";
        /// A Bible passage was shown as slides, because its Bible is not in
        /// the library.
        PassageAsSlides { title: String } = "import-warning-passage-as-slides",
            "the Bible passage `{title}` became slides, because its Bible is not in the library";
    }
}

notices! {
    /// Why an item was not imported at all.
    SkipReason {
        /// The file or record could not be read.
        Unreadable { problem: String } = "import-skip-unreadable",
            "it could not be read: {problem}";
        /// The XML is malformed.
        InvalidXml { problem: String } = "import-skip-invalid-xml",
            "its XML is malformed: {problem}";
        /// The file is not in the format it seemed to be.
        WrongFormat { expected: String } = "import-skip-wrong-format",
            "it is not a {expected} file";
        /// The item has no lyrics or slides.
        NoContent {} = "import-skip-no-content",
            "it has no lyrics or slides";
        /// The imported item broke a rule of the item format.
        InvalidItem { problem: String } = "import-skip-invalid-item",
            "the imported item was not valid: {problem}";
        /// The file is not in any format Opal can import.
        UnknownFormat {} = "import-skip-unknown-format",
            "it is not in a format Opal can import";
        /// The file an image, media or presentation item names is not
        /// there any more.
        FileMissing { path: String } = "import-skip-file-missing",
            "its file `{path}` could not be found";
        /// It plays from a disc, device or network stream, not a file.
        NotAFile { path: String } = "import-skip-not-a-file",
            "it plays from `{path}`, which is not a file";
        /// A kind of service entry Opal does not import.
        UnsupportedEntry { kind: String } = "import-skip-unsupported-entry",
            "Opal cannot import `{kind}` service entries";
        /// A service entry whose song or slides the library does not have,
        /// and the service file has no copy of.
        NotInLibrary {} = "import-skip-not-in-library",
            "it is not in the library, and the service file has no copy of it";
    }
}

/// A warning's message: from the importer, or from validating the item it
/// produced (those use `library.ftl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Something the importer changed or left out.
    Import(Notice),
    /// A warning from validating the imported item.
    Item(Problem),
}

impl Message {
    /// The Fluent message shown to users.
    #[must_use]
    pub const fn fluent_id(&self) -> &'static str {
        match self {
            Self::Import(notice) => notice.fluent_id(),
            Self::Item(problem) => problem.fluent_id(),
        }
    }

    /// The variables for the Fluent message.
    #[must_use]
    pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Import(notice) => notice.fluent_args(),
            Self::Item(problem) => problem.fluent_args(),
        }
    }
}

impl std::fmt::Display for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Import(notice) => notice.fmt(f),
            Self::Item(problem) => problem.fmt(f),
        }
    }
}

impl From<Notice> for Message {
    fn from(notice: Notice) -> Self {
        Self::Import(notice)
    }
}

/// A warning about one item (or the whole source), and the field it is
/// about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportWarning {
    /// Where it came from: a file, or a record in a database such as
    /// `songs.sqlite#12`.
    pub source: String,
    /// The title of the item it is about, if it is about one.
    pub item: Option<String>,
    /// A JSON Pointer to the field in the imported item, such as
    /// `/core/key`, when the warning is about one.
    pub field: Option<String>,
    /// What happened.
    pub message: Message,
}

impl std::fmt::Display for ImportWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.source)?;
        if let Some(item) = &self.item {
            write!(f, " ({item})")?;
        }
        if let Some(field) = &self.field {
            write!(f, " {field}")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// Something that was not imported, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// Where it came from.
    pub source: String,
    /// Its title, if it got far enough to have one.
    pub item: Option<String>,
    /// Why it was skipped.
    pub reason: SkipReason,
}

impl std::fmt::Display for Skipped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.source)?;
        if let Some(item) = &self.item {
            write!(f, " ({item})")?;
        }
        write!(f, ": {}", self.reason)
    }
}

/// An import that could not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// The source could not be read.
    #[error("{path}: {problem}")]
    Unreadable {
        /// The path.
        path: String,
        /// What went wrong.
        problem: String,
    },
    /// The source is not in a format Opal can import.
    #[error("{path} is not in a format Opal can import")]
    UnknownFormat {
        /// The path.
        path: String,
    },
    /// A database in a data folder could not be opened.
    #[error("the database {path} could not be read: {problem}")]
    Database {
        /// The database file.
        path: String,
        /// What went wrong.
        problem: String,
    },
    /// The folder chosen as another app's data folder isn't one.
    #[error("{path} is not a {format} data folder")]
    WrongFolder {
        /// The folder.
        path: String,
        /// What it was chosen as: `easyworship` or `openlp`, or
        /// `easyworship-2009` when it holds only EasyWorship 2009's songs,
        /// which Opal can't read.
        format: &'static str,
    },
    /// The import was asked to stop.
    #[error("the import was stopped")]
    Stopped,
}

impl ImportError {
    /// Every Fluent message import errors use, with their variables.
    pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] = &[
        ("import-error-unreadable", &["path", "problem"]),
        ("import-error-unknown-format", &["path"]),
        ("import-error-database", &["path", "problem"]),
        ("import-error-wrong-folder", &["path", "format"]),
        ("import-error-stopped", &[]),
    ];

    /// The Fluent message shown to users.
    #[must_use]
    pub const fn fluent_id(&self) -> &'static str {
        match self {
            Self::Unreadable { .. } => "import-error-unreadable",
            Self::UnknownFormat { .. } => "import-error-unknown-format",
            Self::Database { .. } => "import-error-database",
            Self::WrongFolder { .. } => "import-error-wrong-folder",
            Self::Stopped => "import-error-stopped",
        }
    }

    /// The variables for the Fluent message.
    #[must_use]
    pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Unreadable { path, problem } | Self::Database { path, problem } => {
                vec![("path", path.clone()), ("problem", problem.clone())]
            }
            Self::UnknownFormat { path } => vec![("path", path.clone())],
            Self::WrongFolder { path, format } => {
                vec![("path", path.clone()), ("format", (*format).to_owned())]
            }
            Self::Stopped => Vec::new(),
        }
    }
}
