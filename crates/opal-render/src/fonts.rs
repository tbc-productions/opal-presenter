//! Fonts for slides: the bundled safe fallbacks, fonts embedded in themes,
//! and which fonts a layout actually used.
//!
//! - **Bundled fonts** ([`BUNDLED`]) are always available, after the
//!   families a slide asks for and before the system's generic sans-serif,
//!   so every theme has a known-good fallback on every machine. They are
//!   open-licence fonts (see `crates/opal-render/fonts/NOTICE`).
//! - **Embedded fonts** travel with a theme (from library assets in M3).
//!   They are loaded at run time into a [`FontScope`], so two themes that
//!   each embed a different font called, say, "Gotham" never see each
//!   other's: a scope's fonts are registered under a private family name,
//!   and a slide in that scope asks for the private name first.
//! - **Other apps' fonts**: Microsoft Office keeps fonts such as Aptos in
//!   its own folders, where the system doesn't offer them. A family nothing
//!   else has is looked for there ([`app_font_files`]) and used where it
//!   is: such a font counts as installed on this computer only, and is
//!   never copied.
//! - **Used fonts**: [`FontReport`] lists the font each run of text was
//!   drawn with and where it came from, so the theme editor can warn when a
//!   theme relies on a font that is not embedded.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride};
use parley::{FontContext, FontData, FontFamilyName, GenericFamily};

/// A font that ships with Opal.
#[derive(Clone, Copy, Debug)]
pub struct BundledFont {
    /// Its family name.
    pub family: &'static str,
    /// The file it came from, in `crates/opal-render/fonts/`.
    pub file: &'static str,
    /// The font file.
    pub data: &'static [u8],
}

/// The fonts bundled with Opal. The first three are the fallbacks, and
/// their italics are slanted from the upright faces, which keeps the
/// bundle small. The rest stand in for fonts presentations often name
/// (Calibri, Cambria, Arial, Times New Roman, Courier New): each has the
/// same letter widths as the font it replaces, in all four faces, so
/// lines break where they did.
pub const BUNDLED: &[BundledFont] = &[
    BundledFont {
        family: "Inter",
        file: "Inter-Variable.ttf",
        data: include_bytes!("../fonts/Inter-Variable.ttf"),
    },
    BundledFont {
        family: "Noto Sans",
        file: "NotoSans-Regular.ttf",
        data: include_bytes!("../fonts/NotoSans-Regular.ttf"),
    },
    BundledFont {
        family: "Noto Sans",
        file: "NotoSans-Bold.ttf",
        data: include_bytes!("../fonts/NotoSans-Bold.ttf"),
    },
    BundledFont {
        family: "Source Serif 4",
        file: "SourceSerif4-Regular.ttf",
        data: include_bytes!("../fonts/SourceSerif4-Regular.ttf"),
    },
    BundledFont {
        family: "Source Serif 4",
        file: "SourceSerif4-Bold.ttf",
        data: include_bytes!("../fonts/SourceSerif4-Bold.ttf"),
    },
    BundledFont {
        family: "Carlito",
        file: "Carlito-Regular.ttf",
        data: include_bytes!("../fonts/Carlito-Regular.ttf"),
    },
    BundledFont {
        family: "Carlito",
        file: "Carlito-Bold.ttf",
        data: include_bytes!("../fonts/Carlito-Bold.ttf"),
    },
    BundledFont {
        family: "Carlito",
        file: "Carlito-Italic.ttf",
        data: include_bytes!("../fonts/Carlito-Italic.ttf"),
    },
    BundledFont {
        family: "Carlito",
        file: "Carlito-BoldItalic.ttf",
        data: include_bytes!("../fonts/Carlito-BoldItalic.ttf"),
    },
    BundledFont {
        family: "Caladea",
        file: "Caladea-Regular.ttf",
        data: include_bytes!("../fonts/Caladea-Regular.ttf"),
    },
    BundledFont {
        family: "Caladea",
        file: "Caladea-Bold.ttf",
        data: include_bytes!("../fonts/Caladea-Bold.ttf"),
    },
    BundledFont {
        family: "Caladea",
        file: "Caladea-Italic.ttf",
        data: include_bytes!("../fonts/Caladea-Italic.ttf"),
    },
    BundledFont {
        family: "Caladea",
        file: "Caladea-BoldItalic.ttf",
        data: include_bytes!("../fonts/Caladea-BoldItalic.ttf"),
    },
    BundledFont {
        family: "Liberation Sans",
        file: "LiberationSans-Regular.ttf",
        data: include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    },
    BundledFont {
        family: "Liberation Sans",
        file: "LiberationSans-Bold.ttf",
        data: include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    },
    BundledFont {
        family: "Liberation Sans",
        file: "LiberationSans-Italic.ttf",
        data: include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    },
    BundledFont {
        family: "Liberation Sans",
        file: "LiberationSans-BoldItalic.ttf",
        data: include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
    },
    BundledFont {
        family: "Liberation Serif",
        file: "LiberationSerif-Regular.ttf",
        data: include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
    },
    BundledFont {
        family: "Liberation Serif",
        file: "LiberationSerif-Bold.ttf",
        data: include_bytes!("../fonts/LiberationSerif-Bold.ttf"),
    },
    BundledFont {
        family: "Liberation Serif",
        file: "LiberationSerif-Italic.ttf",
        data: include_bytes!("../fonts/LiberationSerif-Italic.ttf"),
    },
    BundledFont {
        family: "Liberation Serif",
        file: "LiberationSerif-BoldItalic.ttf",
        data: include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf"),
    },
    BundledFont {
        family: "Liberation Mono",
        file: "LiberationMono-Regular.ttf",
        data: include_bytes!("../fonts/LiberationMono-Regular.ttf"),
    },
    BundledFont {
        family: "Liberation Mono",
        file: "LiberationMono-Bold.ttf",
        data: include_bytes!("../fonts/LiberationMono-Bold.ttf"),
    },
    BundledFont {
        family: "Liberation Mono",
        file: "LiberationMono-Italic.ttf",
        data: include_bytes!("../fonts/LiberationMono-Italic.ttf"),
    },
    BundledFont {
        family: "Liberation Mono",
        file: "LiberationMono-BoldItalic.ttf",
        data: include_bytes!("../fonts/LiberationMono-BoldItalic.ttf"),
    },
];

/// The bundled sans-serif families, tried after a slide's own families.
pub const FALLBACK_FAMILIES: [&str; 2] = ["Inter", "Noto Sans"];

/// A set of embedded fonts that belong together, usually one theme's.
/// The number is chosen by the caller (phase 2 will derive it from the
/// theme), and only has to differ between themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontScope(pub u64);

/// Why an embedded font could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontError {
    /// The data is not a font file that can be read.
    Unreadable,
    /// A font collection holding more than one family. Embed each family's
    /// own file instead.
    SeveralFamilies(Vec<String>),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable => f.write_str("not a readable font file"),
            Self::SeveralFamilies(names) => write!(
                f,
                "a font collection with several families ({}); embed one file per family",
                names.join(", ")
            ),
        }
    }
}

impl std::error::Error for FontError {}

/// Where a font that drew some text came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FontOrigin {
    /// Embedded in the theme: travels with it.
    Embedded,
    /// Bundled with Opal: available on every machine.
    Bundled,
    /// Registered with [`crate::text::TextLayout::register_font`] (test
    /// fonts, or files given on the command line).
    Registered,
    /// Installed on this machine only.
    System,
}

/// One font that drew text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UsedFont {
    /// Its family name, as the font names itself.
    pub family: String,
    /// Where it came from.
    pub origin: FontOrigin,
}

/// Which fonts a layout used, and which requested families it could not
/// find.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontReport {
    /// Every font that drew text, without repeats.
    pub used: BTreeSet<UsedFont>,
    /// Families a slide or run asked for that no font provided (neither
    /// embedded, bundled nor installed). Their text fell back to the next
    /// family in the list.
    pub missing: BTreeSet<String>,
}

impl FontReport {
    /// True if every font used travels with the theme or ships with Opal,
    /// so the slide looks the same on any machine.
    #[must_use]
    pub fn is_portable(&self) -> bool {
        self.used
            .iter()
            .all(|font| matches!(font.origin, FontOrigin::Embedded | FontOrigin::Bundled))
    }
}

/// The folders where Microsoft Office keeps the fonts it doesn't install
/// for other apps: inside each app on a Mac, and the fonts it downloads as
/// they are needed on either system.
fn app_font_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if cfg!(target_os = "macos") {
        for app in ["PowerPoint", "Word", "Excel", "Outlook"] {
            folders.push(PathBuf::from(format!(
                "/Applications/Microsoft {app}.app/Contents/Resources/DFonts"
            )));
        }
        if let Some(home) = std::env::var_os("HOME") {
            folders.push(
                Path::new(&home)
                    .join("Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts"),
            );
        }
    } else if cfg!(target_os = "windows")
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        folders.push(Path::new(&local).join("Microsoft/FontCache/4/CloudFonts"));
    }
    folders
}

/// A name with only its letters and digits, in lower case, to compare a
/// family with a file's name by.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The font files in `folders` and the folders in them, each with its
/// [`plain`] name, once each by that name.
fn font_files_in(folders: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let look = |folder: &Path, files: &mut Vec<(String, PathBuf)>| -> Vec<PathBuf> {
        let mut inside = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                inside.push(path);
                continue;
            }
            let is_font = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_ascii_lowercase().as_str()));
            let stem = path.file_stem().and_then(|s| s.to_str()).map(plain);
            if let (true, Some(stem)) = (is_font, stem)
                && !files.iter().any(|(name, _)| *name == stem)
            {
                files.push((stem, path));
            }
        }
        inside
    };
    for folder in folders {
        for inside in look(folder, &mut files) {
            look(&inside, &mut files);
        }
    }
    files.sort();
    files
}

/// Whether other apps' fonts are looked for.
static APP_FONTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Turns the search of other apps' fonts on or off, for everything drawn
/// from now on: off where what is drawn must not depend on the apps a
/// computer has, as for pictures compared in tests.
pub fn use_app_fonts(on: bool) {
    APP_FONTS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The files among `files` that may hold `family`, going by their names:
/// those that start as the family does (`Aptos-Bold` and `aptosdisplay`
/// for Aptos), at most [`APP_FILES_TRIED`].
fn files_for<'a>(family: &str, files: &'a [(String, PathBuf)]) -> Vec<&'a Path> {
    let family = plain(family);
    if family.len() < 3 {
        return Vec::new();
    }
    // Files shorten long names (`timesbd` for Times New Roman Bold).
    let start: String = family.chars().take(5).collect();
    files
        .iter()
        .filter(|(name, _)| name.starts_with(&start))
        .map(|(_, path)| path.as_path())
        .take(APP_FILES_TRIED)
        .collect()
}

/// How many files are read at most to find one family.
const APP_FILES_TRIED: usize = 48;

/// The font files other apps on this computer keep to themselves, listed
/// once.
fn app_font_files() -> &'static [(String, PathBuf)] {
    static FILES: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
    FILES.get_or_init(|| font_files_in(&app_font_folders()))
}

/// The private family name a scope's font is registered under.
/// Every font family installed on this computer and bundled with Opal,
/// sorted ignoring case, each once. Families whose names start with a dot
/// (the system's private fonts on macOS) are left out. Reading the
/// system's fonts takes a moment, so ask once and keep the answer.
#[must_use]
pub fn installed_families() -> Vec<String> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let mut names: Vec<String> = collection
        .family_names()
        .filter(|name| !name.starts_with('.') && !name.is_empty())
        .map(str::to_owned)
        .collect();
    names.extend(BUNDLED.iter().map(|font| font.family.to_owned()));
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

/// The weights `family` has, on this computer or bundled with Opal, from
/// 100 to 900 in hundreds: each static face's weight, and every hundred
/// a variable font's weight axis covers. A family with only one weight,
/// or one not found, offers Regular and Bold, Bold drawn by thickening
/// the letters. The system's fonts are read once, the first time.
#[must_use]
pub fn family_weights(family: &str) -> Vec<f64> {
    thread_local! {
        static COLLECTION: std::cell::RefCell<Option<Collection>> =
            const { std::cell::RefCell::new(None) };
    }
    let mut weights: Vec<f64> = COLLECTION.with_borrow_mut(|collection| {
        let collection = collection.get_or_insert_with(|| {
            let mut collection = Collection::new(CollectionOptions {
                shared: false,
                system_fonts: true,
            });
            for font in BUNDLED {
                collection.register_fonts(Blob::new(std::sync::Arc::new(font.data)), None);
            }
            collection
        });
        let Some(found) = collection.family_by_name(family) else {
            return Vec::new();
        };
        let mut weights = Vec::new();
        for font in found.fonts() {
            if let Some(axis) = font.axes().iter().find(|a| a.tag.to_be_bytes() == *b"wght") {
                let (low, high) = (f64::from(axis.min), f64::from(axis.max));
                weights.extend(
                    (1..=9)
                        .map(|h| f64::from(h) * 100.0)
                        .filter(|w| *w >= low - 0.5 && *w <= high + 0.5),
                );
            } else {
                weights.push((f64::from(font.weight().value()) / 100.0).round() * 100.0);
            }
        }
        weights
    });
    weights.retain(|w| (100.0..=900.0).contains(w));
    weights.sort_by(f64::total_cmp);
    weights.dedup();
    if weights.len() < 2 {
        return vec![400.0, 700.0];
    }
    weights
}

fn scoped_name(scope: FontScope, family: &str) -> String {
    format!("opal-scope-{:016x}/{family}", scope.0)
}

/// The family name with any scope prefix taken off.
fn public_name(name: &str) -> &str {
    name.strip_prefix("opal-scope-")
        .and_then(|rest| rest.split_once('/'))
        .map_or(name, |(_, family)| family)
}

/// The fonts known to a [`crate::text::TextLayout`] beyond the system's.
pub struct Fonts {
    /// Family names (lower case) each scope has, mapped to the private name.
    scopes: HashMap<FontScope, HashMap<String, String>>,
    /// Files already loaded into a scope, by (scope, content hash).
    loaded: BTreeSet<(FontScope, u64)>,
    /// Where each registered blob came from, by blob id.
    origins: HashMap<u64, FontOrigin>,
    /// Family names of fonts seen in layouts, by (blob id, index).
    names: HashMap<(u64, u32), String>,
    /// Whether a font has an OpenType feature, by (blob id, index, tag).
    features: HashMap<(u64, u32, [u8; 4]), bool>,
    /// The families (lower case) already looked for among other apps'
    /// fonts.
    sought: BTreeSet<String>,
}

impl Fonts {
    /// Registers the bundled fonts in `font_cx`.
    pub(crate) fn new(font_cx: &mut FontContext) -> Self {
        let mut fonts = Self {
            scopes: HashMap::new(),
            loaded: BTreeSet::new(),
            origins: HashMap::new(),
            names: HashMap::new(),
            features: HashMap::new(),
            sought: BTreeSet::new(),
        };
        for font in BUNDLED {
            let blob = Blob::new(std::sync::Arc::new(font.data));
            fonts.origins.insert(blob.id(), FontOrigin::Bundled);
            font_cx.collection.register_fonts(blob, None);
        }
        fonts
    }

    /// Registers a font file under its own family names.
    pub(crate) fn register(&mut self, font_cx: &mut FontContext, data: Vec<u8>) -> Vec<String> {
        let blob = Blob::from(data);
        self.origins.insert(blob.id(), FontOrigin::Registered);
        let families = font_cx.collection.register_fonts(blob, None);
        let mut names: Vec<String> = families
            .iter()
            .filter_map(|(id, _)| font_cx.collection.family_name(*id).map(str::to_owned))
            .collect();
        names.dedup();
        names
    }

    /// Makes `family` available when only another app on this computer
    /// has it (see [`app_font_files`]): its files are read where they are.
    /// Does nothing for a family already to hand, or looked for before.
    pub(crate) fn want(&mut self, font_cx: &mut FontContext, family: &str) {
        if !APP_FONTS.load(std::sync::atomic::Ordering::Relaxed)
            || font_cx.collection.family_id(family).is_some()
            || !self.sought.insert(family.to_lowercase())
        {
            return;
        }
        for path in files_for(family, app_font_files()) {
            let Ok(data) = std::fs::read(path) else {
                continue;
            };
            let blob = Blob::from(data);
            if family_names_in(&blob)
                .iter()
                .any(|name| name.eq_ignore_ascii_case(family))
            {
                // No origin is kept: it is this computer's, as a system
                // font is.
                font_cx.collection.register_fonts(blob, None);
            }
        }
    }

    /// Loads an embedded font into `scope` and returns its family name.
    /// Loading the same file into the same scope again does nothing.
    pub(crate) fn embed(
        &mut self,
        font_cx: &mut FontContext,
        scope: FontScope,
        data: Vec<u8>,
    ) -> Result<String, FontError> {
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            data.hash(&mut hasher);
            hasher.finish()
        };
        let blob = Blob::from(data);
        let names = family_names_in(&blob);
        let family = match names.as_slice() {
            [] => return Err(FontError::Unreadable),
            [one] => one.clone(),
            _ => return Err(FontError::SeveralFamilies(names)),
        };
        let private = scoped_name(scope, &family);
        if self.loaded.insert((scope, hash)) {
            self.origins.insert(blob.id(), FontOrigin::Embedded);
            font_cx.collection.register_fonts(
                blob,
                Some(FontInfoOverride {
                    family_name: Some(&private),
                    ..FontInfoOverride::default()
                }),
            );
        }
        self.scopes
            .entry(scope)
            .or_default()
            .insert(family.to_lowercase(), private);
        Ok(family)
    }

    /// Loads an embedded font into `scope` under `name` as well as (or
    /// instead of) the family name inside it, for a file that calls its
    /// font something else. Loading the same file under the same name
    /// again does nothing.
    pub(crate) fn embed_as(
        &mut self,
        font_cx: &mut FontContext,
        scope: FontScope,
        data: Vec<u8>,
        name: &str,
    ) -> Result<(), FontError> {
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            data.hash(&mut hasher);
            name.to_lowercase().hash(&mut hasher);
            hasher.finish()
        };
        let blob = Blob::from(data);
        let inside = family_names_in(&blob);
        if inside.is_empty() {
            return Err(FontError::Unreadable);
        }
        // Under its own name it is found already.
        if inside
            .iter()
            .any(|family| family.eq_ignore_ascii_case(name))
        {
            return Ok(());
        }
        let private = scoped_name(scope, name);
        if self.loaded.insert((scope, hash)) {
            self.origins.insert(blob.id(), FontOrigin::Embedded);
            font_cx.collection.register_fonts(
                blob,
                Some(FontInfoOverride {
                    family_name: Some(&private),
                    ..FontInfoOverride::default()
                }),
            );
        }
        self.scopes
            .entry(scope)
            .or_default()
            .insert(name.to_lowercase(), private);
        Ok(())
    }

    /// The family list for `list` (CSS-style, such as `"Gotham, Arial"`)
    /// in `scope`: each family the scope embeds is tried as the embedded
    /// font first, then as an installed one; the bundled fallbacks and a
    /// generic sans-serif come last, so something is always found.
    pub fn families(&self, list: &str, scope: Option<FontScope>) -> Vec<FontFamilyName<'static>> {
        let mut out: Vec<FontFamilyName<'static>> = Vec::new();
        let mut push = |name: FontFamilyName<'static>| {
            if !out.contains(&name) {
                out.push(name);
            }
        };
        for name in FontFamilyName::parse_css_list(list).filter_map(Result::ok) {
            if let FontFamilyName::Named(family) = &name
                && let Some(private) = self.scoped(scope, family)
            {
                push(FontFamilyName::named(private).into_owned());
            }
            push(name.into_owned());
        }
        for family in FALLBACK_FAMILIES {
            push(FontFamilyName::named(family).into_owned());
        }
        push(FontFamilyName::Generic(GenericFamily::SansSerif));
        out
    }

    /// One run's own font first (embedded, then installed), then `base`.
    pub(crate) fn with_first(
        &self,
        font: &str,
        scope: Option<FontScope>,
        base: &[FontFamilyName<'static>],
    ) -> Vec<FontFamilyName<'static>> {
        let mut list = Vec::with_capacity(base.len() + 2);
        if let Some(private) = self.scoped(scope, font) {
            list.push(FontFamilyName::named(private).into_owned());
        }
        list.push(FontFamilyName::named(font).into_owned());
        for name in base {
            if !list.contains(name) {
                list.push(name.clone());
            }
        }
        list
    }

    pub(crate) fn scoped(&self, scope: Option<FontScope>, family: &str) -> Option<&str> {
        self.scopes
            .get(&scope?)?
            .get(&family.to_lowercase())
            .map(String::as_str)
    }

    /// True if `family` (as a slide or run asked for it) is provided by
    /// some font: embedded in `scope`, bundled, registered or installed.
    pub(crate) fn has_family(
        &mut self,
        font_cx: &mut FontContext,
        family: &str,
        scope: Option<FontScope>,
    ) -> bool {
        if self.scoped(scope, family).is_some() {
            return true;
        }
        self.want(font_cx, family);
        font_cx.collection.family_id(family).is_some()
    }

    /// True if `font` has the OpenType substitution feature `tag`.
    pub(crate) fn has_feature(&mut self, font: &FontData, tag: [u8; 4]) -> bool {
        *self
            .features
            .entry((font.data.id(), font.index, tag))
            .or_insert_with(|| crate::caps::has_feature(font.data.data(), font.index, tag))
    }

    /// Describes the font behind a run.
    pub(crate) fn describe(&mut self, font: &FontData) -> UsedFont {
        let id = font.data.id();
        let origin = self.origins.get(&id).copied().unwrap_or(FontOrigin::System);
        let family = self
            .names
            .entry((id, font.index))
            .or_insert_with(|| {
                family_names_by_index(&font.data)
                    .into_iter()
                    .find(|(index, _)| *index == font.index)
                    .map_or_else(|| "(unnamed font)".to_owned(), |(_, name)| name)
            })
            .clone();
        UsedFont {
            family: public_name(&family).to_owned(),
            origin,
        }
    }
}

/// The family names in the font file `data`, without repeats; none when
/// it isn't a font.
#[must_use]
pub fn family_names(data: &[u8]) -> Vec<String> {
    family_names_in(&Blob::from(data.to_vec()))
}

/// The family names in a font file, without repeats, read with a
/// throwaway collection so nothing is registered.
fn family_names_in(blob: &Blob<u8>) -> Vec<String> {
    let mut names: Vec<String> = family_names_by_index(blob)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    names.dedup();
    names
}

/// Each face's family name, with the face's index in the file.
fn family_names_by_index(blob: &Blob<u8>) -> Vec<(u32, String)> {
    let mut scratch = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let families = scratch.register_fonts(blob.clone(), None);
    let mut out = Vec::new();
    for (id, fonts) in families {
        let Some(name) = scratch.family_name(id).map(str::to_owned) else {
            continue;
        };
        for font in fonts {
            out.push((font.index(), name.clone()));
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_is_looked_for_in_files_named_like_it() {
        let files: Vec<(String, PathBuf)> = [
            "Aptos-Bold.ttf",
            "Aptos.ttf",
            "Aptos-Display.ttf",
            "calibri.ttf",
            "timesbd.ttf",
        ]
        .iter()
        .map(|name| (plain(name.trim_end_matches(".ttf")), PathBuf::from(name)))
        .collect();
        let names = |family: &str| -> Vec<String> {
            files_for(family, &files)
                .iter()
                .map(|path| path.display().to_string())
                .collect()
        };
        assert_eq!(
            names("Aptos"),
            ["Aptos-Bold.ttf", "Aptos.ttf", "Aptos-Display.ttf"]
        );
        assert_eq!(names("Times New Roman"), ["timesbd.ttf"]);
        assert_eq!(names("Georgia"), Vec::<String>::new());
        // Too short to tell files by.
        assert_eq!(names("Ap"), Vec::<String>::new());
    }

    #[test]
    fn font_files_are_found_in_a_folder_and_the_folders_in_it() {
        let folder = std::env::temp_dir().join(format!("opal-app-fonts-{}", std::process::id()));
        let inside = folder.join("Family");
        std::fs::create_dir_all(&inside).unwrap();
        for file in ["One.ttf", "notes.txt", "Family/Two-Bold.OTF"] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        let found: Vec<String> = font_files_in(std::slice::from_ref(&folder))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, ["one", "twobold"]);
    }

    #[test]
    fn a_variable_font_offers_every_weight_it_covers() {
        // Inter is bundled as a variable font from 100 to 900.
        let weights = family_weights("Inter");
        assert_eq!(weights.first(), Some(&100.0));
        assert_eq!(weights.last(), Some(&900.0));
        assert_eq!(weights.len(), 9);
    }

    #[test]
    fn a_font_with_one_weight_offers_regular_and_bold() {
        assert_eq!(family_weights("No such family, surely"), [400.0, 700.0]);
    }

    #[test]
    fn bundled_fonts_are_what_they_say() {
        for font in BUNDLED {
            let blob = Blob::new(std::sync::Arc::new(font.data));
            assert_eq!(family_names_in(&blob), [font.family], "{}", font.file);
        }
    }

    #[test]
    fn scope_names_round_trip() {
        let private = scoped_name(FontScope(7), "Gotham Rounded");
        assert_eq!(public_name(&private), "Gotham Rounded");
        assert_eq!(public_name("Inter"), "Inter");
    }
}
