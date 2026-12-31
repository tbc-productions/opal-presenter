//! Library items shown live (`live.load_item`).
//!
//! Temporary until services (M4): an item is loaded straight from a file
//! path through the [`ItemPort`](crate::ports::ItemPort), resolved for a
//! variation and languages here, and its slides replace the deck. The plain
//! text of each slide goes in `live.state` and events as usual; the
//! formatted content goes to the outputs through
//! [`CoreHandle::live_item`](crate::CoreHandle::live_item), since events
//! stay small and renderer-neutral.

use std::collections::BTreeMap;
use std::sync::Arc;

use opal_api::{ApiError, LiveItem};
use opal_model::resolve::ResolveError;
use opal_model::style::{StyleDefinition, StyleFallback};
use opal_model::{
    Body, Item, LanguageChoice, LanguageTag, Line, ResolvedSlide, ResolvedText, StyleId,
    VariationId,
};

/// This computer's church logo, as the outputs draw it when blanked to the
/// logo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logo {
    /// The BLAKE3 hash of the picture, as 64 lowercase hex digits.
    pub hash: String,
    /// The PNG or JPEG file.
    pub bytes: Arc<Vec<u8>>,
    /// How it fills the screen.
    pub fit: opal_api::LogoFit,
    /// The colour around it, `#RRGGBB`.
    pub background: String,
}

impl Logo {
    /// The largest logo file accepted.
    pub const MAX_BYTES: usize = 32 * 1024 * 1024;

    /// Whether a file starting with `head` is a picture the outputs can
    /// draw as the logo: a PNG or JPEG.
    #[must_use]
    pub fn drawable(head: &[u8]) -> bool {
        head.starts_with(b"\x89PNG") || head.starts_with(&[0xFF, 0xD8])
    }

    /// A logo from a file's bytes, or why they can't be one.
    ///
    /// # Errors
    ///
    /// When the file is not a PNG or JPEG picture, or is over
    /// [`Logo::MAX_BYTES`].
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, &'static str> {
        if bytes.len() > Self::MAX_BYTES {
            return Err("the picture is larger than 32 MB");
        }
        if !Self::drawable(&bytes) {
            return Err("the picture must be a PNG or JPEG file");
        }
        Ok(Self {
            hash: opal_library::fsio::hash(&bytes),
            bytes: Arc::new(bytes),
            fit: opal_api::LogoFit::Cover,
            background: "#ffffff".into(),
        })
    }

    /// Opal's own logo, which the outputs show when blanked to the logo
    /// until the church chooses one: the app's mark on its opal colours,
    /// filling the screen.
    #[must_use]
    pub fn opal() -> &'static Self {
        static OPAL: std::sync::LazyLock<Logo> = std::sync::LazyLock::new(|| {
            let bytes = include_bytes!("../assets/opal-logo.jpg");
            Logo {
                hash: opal_library::fsio::hash(bytes),
                bytes: Arc::new(bytes.to_vec()),
                fit: opal_api::LogoFit::Cover,
                background: "#0d0c36".into(),
            }
        });
        &OPAL
    }

    /// The same picture, shown as `settings` say.
    #[must_use]
    pub fn styled(mut self, settings: &opal_api::Settings) -> Self {
        self.fit = settings.logo_fit;
        self.background = settings
            .logo_background
            .clone()
            .unwrap_or_else(|| "#ffffff".into());
        self
    }
}

/// The church's own logo the outputs show, if one is set; without one
/// they show [`Logo::opal`].
pub type LiveLogo = Option<Arc<Logo>>;

/// The theme an item is shown with, from the open library.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTheme {
    /// The theme item.
    pub item: Item,
    /// Which rule chose it.
    pub source: opal_model::theme::ThemeSource,
    /// The library folder its images and fonts are in.
    pub root: Option<std::path::PathBuf>,
}

/// How one output shows items: its own theme (instead of the item's) and
/// its safe area.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputLook {
    /// The output's own theme, if it has one.
    pub theme: Option<LiveTheme>,
    /// The output's safe area.
    pub safe_area: opal_api::SafeAreaInsets,
    /// Whether it is a stage display.
    pub stage: bool,
    /// Half of a fill and key pair, if it is one.
    pub keying: Option<opal_api::Keying>,
}

/// An item read from a file, with the library's styles to format it.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemFile {
    /// The path it was read from, as given.
    pub path: String,
    /// The item.
    pub item: Item,
    /// The library's styles. Empty until items come from the library, so
    /// the item's own fallback snapshots are used.
    pub library: BTreeMap<StyleId, StyleDefinition>,
    /// The theme to show it with, or `None` for Opal's built-in theme.
    pub theme: Option<LiveTheme>,
    /// The library folder the item is in, where the pictures and fonts it
    /// sets itself are (a slide's own picture background), whatever theme
    /// it is shown with.
    pub root: Option<std::path::PathBuf>,
    /// The themes of outputs with themes of their own.
    pub output_themes: BTreeMap<opal_api::OutputId, LiveTheme>,
    /// For a presentation shown in its own app: the show, which has
    /// started.
    pub show: Option<crate::ports::OpenedShow>,
    /// For a presentation shown as pictures: its slides' pictures.
    pub pictures: Option<crate::ports::SlidePictures>,
    /// For a loop: its items, each ready to show, in order.
    pub members: Vec<ItemFile>,
    /// The transition into each slide, in place of the theme's (a service
    /// entry's own choice).
    pub transition: Option<opal_model::theme::Transition>,
    /// The transition into the item when it replaces another live (a
    /// service entry's own choice); `None` for the computer's default.
    pub item_transition: Option<opal_model::theme::Transition>,
    /// What the theme rule needs besides the item, to choose its theme
    /// again when the theme level changes.
    pub inputs: ThemeInputs,
    /// For the service commands: Bible passages' words, taken from their
    /// Bibles, by service entry id (empty for a passage being added).
    pub carried: Vec<(String, Vec<opal_model::service::CarriedBible>)>,
    /// For a loop: how each of its items shows, its rounds and where it
    /// came from.
    pub looping: Option<Box<crate::loops::LoopFile>>,
}

/// What the theme rule needs besides an item: the service entry's own
/// theme and the service's themes, when it is shown from a service.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeInputs {
    /// The service entry's own theme.
    pub entry: Option<opal_model::ItemId>,
    /// The service's themes.
    pub service: Option<opal_model::theme::LibraryThemes>,
    /// A theme chosen for Preview or Live for now (`preview.set_theme`,
    /// `live.set_theme`), ahead of everything else.
    pub chosen: Option<opal_model::ItemId>,
    /// A picture, video or live feed chosen to go behind the words in
    /// Preview or Live for now (`preview.set_background`,
    /// `live.set_background`), already in the item's theme.
    pub background: Option<Box<opal_model::theme::BackgroundChange>>,
}

/// A loaded item's slides, as the outputs draw them.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSlides {
    /// What `live.state` reports about the item.
    pub info: LiveItem,
    /// The slides, in order, as resolved for the variation and languages.
    pub slides: Vec<ResolvedSlide>,
    /// Each slide's plain text, as `live.state` and events carry it.
    pub texts: Vec<String>,
    /// The item's fallback copies of its styles.
    pub fallbacks: BTreeMap<StyleId, StyleFallback>,
    /// The library's styles.
    pub library: BTreeMap<StyleId, StyleDefinition>,
    /// The theme to show it with, or `None` for Opal's built-in theme.
    pub theme: Option<LiveTheme>,
    /// The library folder the item is in, where the pictures and fonts it
    /// sets itself are (a slide's own picture background), whatever theme
    /// it is shown with.
    pub root: Option<std::path::PathBuf>,
    /// The item itself, for its title, footer and theme changes.
    pub item: Item,
    /// The church's CCLI licence number, for the copyright footer.
    pub licence: Option<String>,
    /// The computer's footer template (Settings › Songs), for copyright
    /// footers without their own; `None` for Opal's standard footer.
    pub footer: Option<String>,
    /// Each output's own theme and safe area, for outputs that have them.
    pub outputs: BTreeMap<opal_api::OutputId, OutputLook>,
    /// A countdown or clock: what it counts. Its one slide's time is filled
    /// in by the outputs as it changes.
    pub countdown: Option<opal_model::countdown::CountdownContent>,
    /// When it went live, which a countdown for a length counts from.
    pub started: std::time::Instant,
    /// A presentation shown as pictures: each slide's picture.
    pub pictures: Option<crate::ports::SlidePictures>,
    /// Each slide's speaker notes (a presentation's), in order; empty
    /// when no slide has any. See [`Self::notes`].
    pub notes: Vec<String>,
    /// Where each slide's notes are formatted, in order; empty when none
    /// are. See [`Self::notes_marks`].
    pub notes_marks: Vec<Vec<opal_api::TextMark>>,
    /// How each slide comes in, as a presentation's file says; empty when
    /// none has a transition. See [`Self::slide_transition`].
    pub slide_transitions: Vec<Option<opal_model::theme::Transition>>,
    /// When each slide moves on by itself, as a presentation's file says;
    /// empty when none does. See [`Self::advance_after`].
    pub advance_after: Vec<Option<f64>>,
    /// Whether those times are kept, where the presentation says for
    /// itself; `None` leaves it to the computer's setting.
    pub timings: Option<bool>,
    /// Whether its speaker notes show beside its slides, where the
    /// presentation says for itself; `None` leaves it to the computer's
    /// setting.
    pub notes_shown: Option<bool>,
    /// How many clicks each slide's animations take, for a presentation
    /// Opal draws; empty when none takes any. See [`Self::builds`].
    pub builds: Vec<usize>,
    /// A loop: each of its items' slides, which follow one another
    /// (`slides` and `texts` hold them all, in order).
    pub members: Vec<Arc<ItemSlides>>,
    /// The transition into each slide, in place of the theme's.
    pub transition: Option<opal_model::theme::Transition>,
    /// The transition into the item when it replaces another live: the
    /// service entry's own, else the computer's default (Settings ›
    /// Service), else `None` for the slides' own.
    pub item_transition: Option<opal_model::theme::Transition>,
    /// How long each slide stays when moving on by itself, where it is not
    /// the usual time: a video in a loop plays to its end.
    pub durations: Vec<Option<f64>>,
    /// What chose its theme, to choose again when the theme level
    /// changes.
    pub inputs: ThemeInputs,
    /// The slides as written, before words that don't fit flowed onto
    /// more slides ([`ItemSlides::flow`]); empty when none did.
    pub whole: Vec<ResolvedSlide>,
    /// A loop: each slide's time and loop item, and its rounds.
    pub looping: Option<Arc<crate::loops::LoopPlan>>,
    /// What fields on its slides show: the service's date and time.
    pub fields: opal_model::text::FieldValues,
}

impl ItemSlides {
    /// Lets words drawn with a theme (songs, custom slides and Bible
    /// passages) flow onto more slides where they don't fit, as `fit`
    /// measures them: each slide is cut where the port says, between
    /// lines, and the parts take its place, so Preview, Live, the outputs
    /// and the remote all list and step through the same slides. Worked
    /// out again from the slides as written each time, so a new theme or
    /// new words flow afresh. The item itself never changes.
    pub(crate) fn flow(&mut self, fit: &dyn crate::ports::TextFit) {
        if !self.members.is_empty()
            || self.pictures.is_some()
            || self.countdown.is_some()
            || self.item.body.lyrics().is_none()
        {
            return;
        }
        if !self.whole.is_empty() {
            self.slides = std::mem::take(&mut self.whole);
        }
        let cuts = fit
            .flow(self)
            .filter(|cuts| cuts.len() == self.slides.len() && cuts.iter().any(|c| !c.is_empty()));
        if let Some(cuts) = cuts {
            let whole = std::mem::take(&mut self.slides);
            for (slide, cuts) in whole.iter().zip(&cuts) {
                let end = slide.primary.lines.len();
                let mut from = 0;
                for &to in cuts.iter().filter(|&&c| c > 0 && c < end).chain([&end]) {
                    if to > from {
                        self.slides.push(slide.piece(from, to));
                        from = to;
                    }
                }
                if end == 0 {
                    self.slides.push(slide.clone());
                }
            }
            self.whole = whole;
        }
        self.texts = self
            .slides
            .iter()
            .map(|slide| slide_text_with(slide, &self.fields))
            .collect();
        self.info.sections = live_sections(&self.slides, &self.item);
    }

    /// Whether the item is drawn with an Opal theme: songs, custom slides,
    /// Bible passages, countdowns and slides loaded as text. Pictures,
    /// videos, sound, web pages, cameras and presentations made in other
    /// apps show as they are. A loop is when any of its items is.
    #[must_use]
    pub fn themed(&self) -> bool {
        if !self.members.is_empty() {
            return self.members.iter().any(|member| member.themed());
        }
        themed_kind(&self.item.body)
    }

    /// Whether a picture, video or live feed can go behind its words
    /// (`preview.set_background`, `live.set_background`): a song, custom
    /// slides, a countdown or a Bible passage, but not a loop.
    #[must_use]
    pub fn takes_background(&self) -> bool {
        self.members.is_empty() && themed_kind(&self.item.body)
    }
}

/// Whether an item with this body is drawn with an Opal theme (see
/// [`ItemSlides::themed`]).
#[must_use]
pub fn themed_kind(body: &Body) -> bool {
    matches!(
        body,
        Body::Song { .. } | Body::Slides { .. } | Body::Countdown { .. }
    )
}

impl ItemSlides {
    /// Resolves `file` for `variation` and `languages`.
    pub(crate) fn resolve(
        file: &ItemFile,
        variation: Option<String>,
        languages: Option<Vec<String>>,
    ) -> Result<Self, ApiError> {
        let mut slides = Self::resolve_kind(file, variation, languages)?;
        slides.info.without_theme = !slides.themed();
        Ok(slides)
    }

    /// [`ItemSlides::resolve`] for each kind of item.
    #[allow(clippy::too_many_lines, reason = "one branch for each kind of item")]
    fn resolve_kind(
        file: &ItemFile,
        variation: Option<String>,
        languages: Option<Vec<String>>,
    ) -> Result<Self, ApiError> {
        let invalid = |problem: String| ApiError::InvalidArguments {
            command: "live.load_item".into(),
            problem,
        };
        let choice = match languages {
            None => None,
            Some(tags) => {
                if tags.is_empty() || tags.len() > 2 {
                    return Err(invalid(format!(
                        "`languages` needs one or two language tags, not {}",
                        tags.len()
                    )));
                }
                let mut tags = tags.into_iter().map(LanguageTag::from);
                let primary = tags.next().unwrap_or_else(|| LanguageTag::from(""));
                let secondary = tags.next();
                if let Some(bad) = std::iter::once(&primary)
                    .chain(secondary.as_ref())
                    .find(|tag| !tag.is_valid())
                {
                    return Err(invalid(format!("`{bad}` is not a language tag")));
                }
                Some(LanguageChoice { primary, secondary })
            }
        };
        let variation = variation.map(VariationId::from);
        let item = &file.item;
        if !file.members.is_empty() {
            return Self::set(file);
        }
        if let Body::Countdown { content, .. } = &item.body {
            return Ok(Self::countdown(file, content));
        }
        if let Body::Media { content, .. } = &item.body {
            if !content.is_image() && !content.plays() {
                return Err(ApiError::ItemHasNoSlides {
                    kind: content.media_type.to_string(),
                });
            }
            return Ok(Self::single(file, content.slide()));
        }
        if let Body::Presentation { content, .. } = &item.body {
            // Shown in its own app, or converted to pictures that Opal shows.
            if let Some(show) = &file.show {
                return Ok(Self::in_app(file, show));
            }
            let Some(pictures) = &file.pictures else {
                return Err(ApiError::ItemHasNoSlides {
                    kind: content.presentation_type.to_string(),
                });
            };
            return Ok(Self::pictured(file, pictures));
        }
        if let Body::Web { content, .. } = &item.body {
            // The outputs lay the page over this one empty slide.
            let mut deck = Self::single(file, opal_model::media::empty_slide("web"));
            deck.info.page_media = opal_model::presentation::is_youtube_video(&content.url);
            return Ok(deck);
        }
        if let Body::Camera { .. } = &item.body {
            return Ok(Self::single(file, opal_model::media::empty_slide("feed")));
        }
        let resolved = item
            .resolve(variation.as_ref(), choice.as_ref())
            .map_err(|error| match error {
                ResolveError::UnknownVariation { variation } => ApiError::VariationNotFound {
                    variation: variation.to_string(),
                },
                ResolveError::NotLyrics { kind } => ApiError::ItemHasNoSlides {
                    kind: kind.to_string(),
                },
            })?;
        let languages = match &choice {
            Some(choice) => std::iter::once(&choice.primary)
                .chain(choice.secondary.as_ref())
                .map(ToString::to_string)
                .collect(),
            None => shown_languages(item, resolved.variation.as_ref()),
        };
        Ok(Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides: Vec::new(),
                title: item.title.clone(),
                variation: resolved.variation.as_ref().map(ToString::to_string),
                languages,
                sections: live_sections(&resolved.slides, item),
                theme: file.theme.as_ref().map(|d| d.item.title.clone()),
                plays: false,
                page_media: false,
                feed_kind: None,
                feed: None,
                tracks: track_names(item),
                shown_in: None,
                pictured: None,
                animated: Vec::new(),
                builds: Vec::new(),
                undrawn: Vec::new(),
                stand_ins: Vec::new(),
                fonts_missing: Vec::new(),
            },
            texts: resolved.slides.iter().map(slide_text).collect(),
            slides: resolved.slides,
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: file.theme.clone(),
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: None,
            started: std::time::Instant::now(),
            pictures: None,
            notes: Vec::new(),
            notes_marks: Vec::new(),
            slide_transitions: Vec::new(),
            advance_after: Vec::new(),
            timings: None,
            notes_shown: None,
            builds: Vec::new(),
            members: Vec::new(),
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations: Vec::new(),
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping: None,
            fields: opal_model::text::FieldValues::default(),
        })
    }

    /// A loop: each item's slides one after another, as one item.
    /// Each item keeps its own theme, pictures and playing; the set's
    /// sections are its items, named by their titles. An item that can't
    /// be shown is left out.
    fn set(file: &ItemFile) -> Result<Self, ApiError> {
        let mut members = Vec::new();
        let mut slides = Vec::new();
        let mut texts = Vec::new();
        let mut sections = Vec::new();
        let mut durations = Vec::new();
        let mut timed = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut marks: Vec<Vec<opal_api::TextMark>> = Vec::new();
        for (at, member) in file.members.iter().enumerate() {
            let Ok(mut resolved) = Self::resolve(member, None, None) else {
                continue;
            };
            // The set's transition, when it has one, goes for its items too.
            if file.transition.is_some() {
                resolved.transition.clone_from(&file.transition);
            }
            let slot = file
                .looping
                .as_ref()
                .and_then(|looping| looping.slots.get(at));
            let start = texts.len();
            let count = resolved.texts.len();
            let title = &member.item.title;
            let length = video_length(&member.item);
            for text in &resolved.texts {
                texts.push(member_text(title, text, resolved.pictures.is_some()));
                if let Some(slot) = slot {
                    let slide = crate::loops::LoopSlide::of(slot, members.len());
                    durations.push(slide.fixed_seconds());
                    timed.push(slide);
                } else {
                    durations.push(length);
                }
            }
            // Notes stay beside their slides: a blank for each slide before
            // the first item that has any, and for each of an item without.
            if !resolved.notes().is_empty() {
                notes.resize(start, String::new());
                notes.extend(resolved.notes().iter().cloned());
            } else if !notes.is_empty() {
                notes.resize(start + count, String::new());
            }
            if !resolved.notes_marks().is_empty() {
                marks.resize(start, Vec::new());
                marks.extend(resolved.notes_marks().iter().cloned());
            } else if !marks.is_empty() {
                marks.resize(start + count, Vec::new());
            }
            slides.extend(resolved.slides.iter().cloned());
            sections.push(opal_api::LiveSection {
                id: format!("m{}", members.len() + 1),
                kind: "other".to_owned(),
                label: Some(title.clone()),
                key: String::new(),
                start,
                count,
                tags: Vec::new(),
            });
            members.push(Arc::new(resolved));
        }
        if members.is_empty() {
            let kind = if file.looping.is_some() {
                "loop"
            } else {
                "set"
            };
            return Err(ApiError::ItemHasNoSlides { kind: kind.into() });
        }
        let mut set = Self::assembled(file, members, (slides, texts, sections, durations), timed);
        set.notes = notes;
        set.notes_marks = marks;
        Ok(set)
    }

    /// A loop with no items yet, as Preview shows it: its title and no
    /// slides. Going live still needs slides.
    pub(crate) fn empty_loop(file: &ItemFile) -> Option<Self> {
        let empty = file
            .item
            .body
            .looped()
            .is_some_and(|looped| looped.items.is_empty());
        (empty && file.members.is_empty()).then(|| {
            let mut made = Self::assembled(
                file,
                Vec::new(),
                (Vec::new(), Vec::new(), Vec::new(), Vec::new()),
                Vec::new(),
            );
            // Nothing to move through.
            made.looping = None;
            made
        })
    }

    /// A set (or loop) of `members`, with their slides, texts, sections and
    /// durations one after another, and each slide's time in a loop.
    #[allow(
        clippy::type_complexity,
        reason = "the four lists set() gathers, handed on together"
    )]
    fn assembled(
        file: &ItemFile,
        members: Vec<Arc<Self>>,
        (slides, texts, sections, durations): (
            Vec<ResolvedSlide>,
            Vec<String>,
            Vec<opal_api::LiveSection>,
            Vec<Option<f64>>,
        ),
        timed: Vec<crate::loops::LoopSlide>,
    ) -> Self {
        let loop_slides = timed.iter().map(crate::loops::LoopSlide::info).collect();
        let looping = file.looping.as_ref().map(|looping| {
            Arc::new(crate::loops::LoopPlan {
                slides: timed,
                items: members.len(),
                rounds: looping.rounds,
                then: looping.then.clone(),
                source: looping.source.clone(),
            })
        });
        let item = &file.item;
        Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides,
                title: item.title.clone(),
                variation: None,
                languages: Vec::new(),
                sections,
                theme: None,
                plays: members.iter().any(|m| m.info.plays),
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
            },
            slides,
            texts,
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: None,
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: None,
            started: std::time::Instant::now(),
            pictures: None,
            notes: Vec::new(),
            notes_marks: Vec::new(),
            slide_transitions: Vec::new(),
            advance_after: Vec::new(),
            timings: None,
            notes_shown: None,
            builds: Vec::new(),
            members,
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations,
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping,
            fields: opal_model::text::FieldValues::default(),
        }
    }

    /// Shows a song as this computer's song settings say: its words in
    /// capitals, a cover slide first, and the footer template.
    pub(crate) fn apply_song_settings(&mut self, defaults: &opal_api::ItemDefaults) {
        if defaults.song_capitals {
            self.capitalise();
        }
        if opal_model::cover::wanted(&self.item, defaults.song_cover) {
            self.add_cover();
        }
        // A Bible passage has a footer and a reference line of its own
        // (Settings › Bibles).
        let footer = if opal_model::theme::Footer::is_passage(&self.item) {
            let reference = Some(defaults.bible_reference.trim())
                .filter(|t| !t.is_empty())
                .unwrap_or(opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE);
            if let Some(marker) = self.item.metadata.get_mut(&opal_model::MetadataKey::new(
                opal_model::theme::Footer::PASSAGE_KEY,
            )) && marker.is_object()
            {
                marker[opal_model::theme::Footer::REFERENCE_TEMPLATE_KEY] = reference.into();
            }
            Some(
                Some(defaults.bible_footer.trim())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(opal_model::theme::Footer::BIBLE_TEMPLATE)
                    .to_owned(),
            )
        } else {
            Some(defaults.song_footer.trim())
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        };
        self.set_footer(footer.as_ref());
    }

    /// Puts a cover slide (the song's title, authors and copyright) before
    /// its words. Only songs have one, and only one.
    pub(crate) fn add_cover(&mut self) {
        if !matches!(self.item.body, Body::Song { .. })
            || !self.members.is_empty()
            || self
                .slides
                .first()
                .is_some_and(|s| opal_model::cover::is_cover(&s.section))
        {
            return;
        }
        let Some(cover) = opal_model::cover::slide(&self.item) else {
            return;
        };
        self.texts.insert(0, slide_text(&cover));
        self.slides.insert(0, cover);
        if !self.notes.is_empty() {
            self.notes.insert(0, String::new());
        }
        if !self.notes_marks.is_empty() {
            self.notes_marks.insert(0, Vec::new());
        }
        if !self.slide_transitions.is_empty() {
            self.slide_transitions.insert(0, None);
        }
        if !self.advance_after.is_empty() {
            self.advance_after.insert(0, None);
        }
        if !self.builds.is_empty() {
            self.builds.insert(0, 0);
        }
        if !self.durations.is_empty() {
            self.durations.insert(0, None);
        }
        self.info.sections = live_sections(&self.slides, &self.item);
    }

    /// Gives this item and, in a loop, each of its items, the
    /// computer's footer template.
    pub(crate) fn set_footer(&mut self, footer: Option<&String>) {
        self.footer = footer.cloned();
        for member in &mut self.members {
            let mut inner = (**member).clone();
            inner.set_footer(footer);
            *member = Arc::new(inner);
        }
    }

    /// Shows a song's words in capitals (Settings › Songs): each run of
    /// words that doesn't choose its own capitals gets all capitals. Only
    /// what is shown changes; the song does not.
    pub(crate) fn capitalise(&mut self) {
        if !matches!(self.item.body, Body::Song { .. }) {
            return;
        }
        let capital = |line: &mut Line| {
            if line.is_break() {
                return;
            }
            let mut runs = line.to_runs();
            for run in &mut runs {
                if matches!(run.body, opal_model::text::RunBody::Text(_))
                    && run.marks.caps.is_none()
                {
                    run.marks.caps = Some(opal_model::text::Caps::All);
                }
            }
            *line = Line::Runs(runs);
        };
        for slide in &mut self.slides {
            let texts = std::iter::once(&mut slide.primary).chain(slide.secondary.as_mut());
            for text in texts {
                text.lines.iter_mut().for_each(capital);
            }
        }
    }

    /// The same song or custom slides shown with `item`'s words (saved
    /// since, or the same item again): the same theme, styles, outputs and
    /// transition, the same variation and languages while the item still
    /// has them, with this computer's song settings (`defaults`). `None`
    /// for other kinds, and for loops.
    pub(crate) fn with_item(&self, item: Item, defaults: &opal_api::ItemDefaults) -> Option<Self> {
        if item.body.lyrics().is_none() || !self.members.is_empty() {
            return None;
        }
        let file = ItemFile {
            path: self.info.path.clone(),
            item,
            library: self.library.clone(),
            theme: self.theme.clone(),
            root: self.root.clone(),
            output_themes: BTreeMap::new(),
            show: None,
            pictures: None,
            members: Vec::new(),
            transition: self.transition.clone(),
            item_transition: self.item_transition.clone(),
            inputs: self.inputs.clone(),
            carried: Vec::new(),
            looping: None,
        };
        let variation = self.info.variation.clone();
        let languages = (!self.info.languages.is_empty()).then(|| self.info.languages.clone());
        // The languages shown are the variation's own unless they differ.
        let mut after = Self::resolve(&file, variation.clone(), None)
            .ok()
            .filter(|after| after.info.languages == self.info.languages)
            .or_else(|| Self::resolve(&file, variation, languages).ok())
            .or_else(|| Self::resolve(&file, None, None).ok())?;
        after.licence.clone_from(&self.licence);
        after.outputs.clone_from(&self.outputs);
        after.started = self.started;
        after.info.theme.clone_from(&self.info.theme);
        after.apply_song_settings(defaults);
        Some(after)
    }

    /// Each slide's speaker notes (see `opal_api::LiveState::notes`): one
    /// for each slide, or empty when no slide has any (or the notes no
    /// longer go with the slides one for one).
    #[must_use]
    pub fn notes(&self) -> &[String] {
        if self.notes.len() == self.texts.len() {
            &self.notes
        } else {
            &[]
        }
    }

    /// Where each slide's notes are bold, italic, underlined or struck
    /// through: one list for each slide, or empty when no notes are
    /// formatted (or they no longer go with the slides one for one).
    #[must_use]
    pub fn notes_marks(&self) -> &[Vec<opal_api::TextMark>] {
        if self.notes_marks.len() == self.texts.len() && !self.notes().is_empty() {
            &self.notes_marks
        } else {
            &[]
        }
    }

    /// Where each slide's text has raised or lowered text (see
    /// `opal_api::LiveState::raised`); empty when none has any, or when a
    /// slide's text isn't its words alone (a loop's rows).
    pub(crate) fn raised(&self) -> Vec<Vec<[usize; 2]>> {
        if self.slides.len() != self.texts.len() {
            return Vec::new();
        }
        let raised: Vec<Vec<[usize; 2]>> = self
            .slides
            .iter()
            .zip(&self.texts)
            .map(|(slide, text)| {
                if *text == slide_text_with(slide, &self.fields) {
                    slide_raised(slide, &self.fields)
                } else {
                    Vec::new()
                }
            })
            .collect();
        if raised.iter().all(Vec::is_empty) {
            Vec::new()
        } else {
            raised
        }
    }

    /// Shows the service's date and time (`fields`) in the date fields of
    /// its slides, and its members' in a loop: what the outputs draw and
    /// the slides' text.
    pub(crate) fn set_fields(&mut self, fields: &opal_model::text::FieldValues) {
        self.fields = fields.clone();
        for member in &mut self.members {
            Arc::make_mut(member).set_fields(fields);
        }
        for (slide, text) in self.slides.iter().zip(&mut self.texts) {
            if has_fields(slide) {
                *text = slide_text_with(slide, fields);
            }
        }
    }

    /// This item, or in a set the item slide `index` belongs to, with the
    /// slide's place in it.
    #[must_use]
    pub fn own_slide(&self, index: usize) -> (&Self, usize) {
        let mut start = 0;
        for member in &self.members {
            if (start..start + member.texts.len()).contains(&index) {
                return (member, index - start);
            }
            start += member.texts.len();
        }
        (self, index)
    }

    /// How slide `index` comes in, when its presentation's file says: a
    /// transition of the slide's own, under the entry's and over the
    /// theme's.
    #[must_use]
    pub fn slide_transition(&self, index: usize) -> Option<&opal_model::theme::Transition> {
        let (item, index) = self.own_slide(index);
        item.slide_transitions.get(index)?.as_ref()
    }

    /// The seconds after which slide `index` moves on by itself, when its
    /// presentation's file says so.
    #[must_use]
    pub fn advance_after(&self, index: usize) -> Option<f64> {
        let (item, index) = self.own_slide(index);
        item.advance_after.get(index).copied().flatten()
    }

    /// How many clicks slide `index` takes before it is all shown: the
    /// builds of a presentation's slide that Opal draws. None for a slide
    /// that shows as a picture.
    #[must_use]
    pub fn builds(&self, index: usize) -> usize {
        let (item, index) = self.own_slide(index);
        let pictured = item
            .pictures
            .as_ref()
            .is_some_and(|pictures| pictures.stand_ins.contains(&index));
        if pictured {
            return 0;
        }
        item.builds.get(index).copied().unwrap_or(0)
    }

    /// The loop's item that slide `index` belongs to, if this is a
    /// set.
    #[must_use]
    pub fn member_at(&self, index: usize) -> Option<&Arc<ItemSlides>> {
        let mut start = 0;
        self.members.iter().find(|member| {
            let found = (start..start + member.texts.len()).contains(&index);
            start += member.texts.len();
            found
        })
    }

    /// Gives this item and, in a loop, each of its items, the
    /// church's licence and the outputs' looks.
    pub(crate) fn set_outputs(
        &mut self,
        licence: Option<&String>,
        outputs: &BTreeMap<opal_api::OutputId, OutputLook>,
    ) {
        self.licence = licence.cloned();
        self.outputs.clone_from(outputs);
        for member in &mut self.members {
            let mut inner = (**member).clone();
            inner.set_outputs(licence, outputs);
            *member = Arc::new(inner);
        }
    }

    /// A countdown's one slide. `live.state` shows the heading over what it
    /// counts to (`10:00`), its length (`5:00`) or the clock's title; the
    /// outputs show the time as it changes.
    /// An item that is one slide with no sections: a picture, video or
    /// sound.
    fn single(file: &ItemFile, slide: ResolvedSlide) -> Self {
        let item = &file.item;
        Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides: Vec::new(),
                title: item.title.clone(),
                variation: None,
                languages: Vec::new(),
                sections: Vec::new(),
                // A media file is its own theme: there is no theme to name.
                theme: None,
                plays: matches!(&item.body, Body::Media { content, .. } if content.plays()),
                page_media: false,
                feed: match &item.body {
                    Body::Camera { content, .. } => content
                        .device
                        .clone()
                        .or_else(|| content.url.clone())
                        .or_else(|| content.ndi.clone())
                        .or_else(|| Some(String::new())),
                    _ => None,
                },
                feed_kind: match &item.body {
                    Body::Camera { content, .. } => {
                        match (&content.device, &content.url, &content.ndi) {
                            (Some(_), _, _) => Some(opal_api::FeedKind::Camera),
                            (None, Some(_), _) => Some(opal_api::FeedKind::Stream),
                            (None, None, Some(_)) => Some(opal_api::FeedKind::Ndi),
                            (None, None, None) => None,
                        }
                    }
                    _ => None,
                },
                tracks: Vec::new(),
                shown_in: None,
                animated: Vec::new(),
                builds: Vec::new(),
                undrawn: Vec::new(),
                stand_ins: Vec::new(),
                fonts_missing: Vec::new(),
                // Pictures and videos have a thumbnail; sound doesn't.
                pictured: matches!(
                    &item.body,
                    Body::Media { content, .. }
                        if content.media_type != opal_model::media::MediaType::Audio
                )
                .then(|| item.id.to_string()),
            },
            // A web page's row reads as its address; nothing is drawn
            // from it (the page covers the slide).
            texts: vec![match &item.body {
                Body::Web { content, .. } => content.url.clone(),
                _ => slide_text(&slide),
            }],
            slides: vec![slide],
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: file.theme.clone(),
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: None,
            started: std::time::Instant::now(),
            pictures: None,
            notes: Vec::new(),
            notes_marks: Vec::new(),
            slide_transitions: Vec::new(),
            advance_after: Vec::new(),
            timings: None,
            notes_shown: None,
            builds: Vec::new(),
            members: Vec::new(),
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations: Vec::new(),
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping: None,
            fields: opal_model::text::FieldValues::default(),
        }
    }

    /// A presentation shown as pictures: a slide for each picture, numbered
    /// from 1 for the operator; the outputs draw each picture full frame.
    fn pictured(file: &ItemFile, pictures: &crate::ports::SlidePictures) -> Self {
        let count = pictures.pages.len();
        let slides: Vec<ResolvedSlide> = (0..count)
            .map(|at| {
                let mut slide = opal_model::media::empty_slide("page");
                slide.position = at;
                slide.slide_index = at;
                slide.slide_count = count;
                slide.primary.lines = vec![Line::Text((at + 1).to_string())];
                slide
            })
            .collect();
        let item = &file.item;
        Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides: Vec::new(),
                title: item.title.clone(),
                variation: None,
                languages: Vec::new(),
                sections: Vec::new(),
                theme: None,
                plays: false,
                page_media: false,
                feed_kind: None,
                feed: None,
                tracks: Vec::new(),
                shown_in: None,
                pictured: Some(item.id.to_string()),
                animated: pictures.animated.clone(),
                builds: pictures.builds.clone(),
                undrawn: pictures.missing.clone(),
                stand_ins: pictures.stand_ins.clone(),
                fonts_missing: pictures
                    .fonts
                    .iter()
                    .filter(|font| font.source == "missing")
                    .map(|font| font.name.clone())
                    .collect(),
            },
            texts: slides.iter().map(slide_text).collect(),
            slides,
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: None,
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: None,
            started: std::time::Instant::now(),
            pictures: Some(pictures.clone()),
            notes: notes_for(&pictures.notes, count),
            notes_marks: notes_for(&pictures.notes_marks, count),
            slide_transitions: notes_for(&pictures.transitions, count),
            advance_after: notes_for(&pictures.advance_after, count),
            timings: match &item.body {
                opal_model::Body::Presentation { content, .. } => content.timings,
                _ => None,
            },
            notes_shown: match &item.body {
                opal_model::Body::Presentation { content, .. } => content.notes,
                _ => None,
            },
            builds: notes_for(&pictures.builds, count),
            members: Vec::new(),
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations: Vec::new(),
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping: None,
            fields: opal_model::text::FieldValues::default(),
        }
    }

    /// A presentation shown in its own app: a slide for each of its
    /// slides, numbered from 1, which the app's show follows. The audience
    /// outputs step aside while it is live. With the pictures kept with the
    /// item (one for each slide), Live and the stage display show the
    /// slide's picture, and the audience outputs can cover the app with it;
    /// without them, they show its number.
    fn in_app(file: &ItemFile, show: &crate::ports::OpenedShow) -> Self {
        let count = show.place.count.max(1);
        let pictures = file
            .pictures
            .clone()
            .filter(|pictures| pictures.pages.len() == count as usize);
        let slides: Vec<ResolvedSlide> = (1..=count)
            .map(|number| {
                let mut slide = opal_model::media::empty_slide("show");
                slide.position = (number - 1) as usize;
                slide.slide_index = (number - 1) as usize;
                slide.slide_count = count as usize;
                slide.primary.lines = vec![Line::Text(number.to_string())];
                slide
            })
            .collect();
        let item = &file.item;
        Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides: Vec::new(),
                title: item.title.clone(),
                variation: None,
                languages: Vec::new(),
                sections: Vec::new(),
                theme: None,
                plays: false,
                page_media: false,
                feed_kind: None,
                feed: None,
                tracks: Vec::new(),
                shown_in: Some(show.app.clone()),
                pictured: Some(file.item.id.to_string()),
                animated: show.animated.clone(),
                builds: Vec::new(),
                undrawn: Vec::new(),
                stand_ins: Vec::new(),
                fonts_missing: Vec::new(),
            },
            texts: slides.iter().map(slide_text).collect(),
            slides,
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: None,
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: None,
            started: std::time::Instant::now(),
            pictures,
            notes: notes_for(&show.notes, count as usize),
            notes_marks: notes_for(&show.notes_marks, count as usize),
            slide_transitions: Vec::new(),
            advance_after: Vec::new(),
            timings: None,
            notes_shown: None,
            builds: Vec::new(),
            members: Vec::new(),
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations: Vec::new(),
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping: None,
            fields: opal_model::text::FieldValues::default(),
        }
    }

    fn countdown(file: &ItemFile, content: &opal_model::countdown::CountdownContent) -> Self {
        use opal_model::countdown::{Count, remaining_text};
        let item = &file.item;
        let shown = match content.count() {
            Some(Count::Until(_)) => content.until.clone().unwrap_or_default(),
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a countdown's length is checked to be under a day"
            )]
            Some(Count::For(seconds)) => remaining_text(seconds.ceil() as u32),
            Some(Count::Clock) | None => item.title.clone(),
        };
        let slide = content.slide(&shown);
        Self {
            info: LiveItem {
                path: file.path.clone(),
                without_theme: false,
                loop_slides: Vec::new(),
                title: item.title.clone(),
                variation: None,
                languages: Vec::new(),
                sections: Vec::new(),
                theme: file.theme.as_ref().map(|d| d.item.title.clone()),
                plays: false,
                page_media: false,
                feed_kind: None,
                feed: None,
                tracks: track_names(item),
                shown_in: None,
                pictured: None,
                animated: Vec::new(),
                builds: Vec::new(),
                undrawn: Vec::new(),
                stand_ins: Vec::new(),
                fonts_missing: Vec::new(),
            },
            texts: vec![slide_text(&slide)],
            slides: vec![slide],
            fallbacks: item.style_fallbacks.clone(),
            library: file.library.clone(),
            theme: file.theme.clone(),
            root: file.root.clone(),
            item: item.clone(),
            licence: None,
            footer: None,
            outputs: BTreeMap::new(),
            countdown: Some(content.clone()),
            started: std::time::Instant::now(),
            pictures: None,
            notes: Vec::new(),
            notes_marks: Vec::new(),
            slide_transitions: Vec::new(),
            advance_after: Vec::new(),
            timings: None,
            notes_shown: None,
            builds: Vec::new(),
            members: Vec::new(),
            transition: file.transition.clone(),
            item_transition: file.item_transition.clone(),
            durations: Vec::new(),
            inputs: file.inputs.clone(),
            whole: Vec::new(),
            looping: None,
            fields: opal_model::text::FieldValues::default(),
        }
    }

    /// The formatted slide at `index`, if its plain text is `text`. The
    /// check guards against pairing an event with a newer deck.
    #[must_use]
    pub fn slide(&self, index: usize, text: &str) -> Option<&ResolvedSlide> {
        (self.texts.get(index).map(String::as_str) == Some(text))
            .then(|| self.slides.get(index))
            .flatten()
    }
}

/// The languages a variation shows when none are asked for: its own, or
/// the item's original language.
fn shown_languages(item: &Item, variation: Option<&VariationId>) -> Vec<String> {
    let (Body::Song { content, .. } | Body::Slides { content, .. }) = &item.body else {
        return Vec::new();
    };
    let own: Vec<String> =
        variation
            .and_then(|id| content.variation(id))
            .map_or_else(Vec::new, |v| {
                v.languages
                    .iter()
                    .take(2)
                    .map(ToString::to_string)
                    .collect()
            });
    match &content.language {
        Some(original) if own.is_empty() => vec![original.to_string()],
        _ => own,
    }
}

/// A slide's plain text: its lines, then a blank line and the second
/// language's lines.
fn slide_text(slide: &ResolvedSlide) -> String {
    slide_text_with(slide, &opal_model::text::FieldValues::default())
}

/// A slide's plain text, with its fields showing `fields`.
fn slide_text_with(slide: &ResolvedSlide, fields: &opal_model::text::FieldValues) -> String {
    let lines = |text: &ResolvedText| {
        text.lines
            .iter()
            .map(|line| line.shown_text(fields))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut out = lines(&slide.primary);
    if let Some(second) = slide.secondary.as_ref().map(lines)
        && !second.trim().is_empty()
    {
        out.push_str("\n\n");
        out.push_str(&second);
    }
    out
}

/// A presentation's `notes` for its `count` slides: as they are when there
/// is one for each slide, else none (the file's slides and the slides
/// shown don't match, so the notes can't be put beside them).
fn notes_for<T: Clone>(notes: &[T], count: usize) -> Vec<T> {
    if notes.len() == count {
        notes.to_vec()
    } else {
        Vec::new()
    }
}

/// Where a slide's text ([`slide_text_with`]) has raised or lowered
/// text, in characters.
fn slide_raised(slide: &ResolvedSlide, fields: &opal_model::text::FieldValues) -> Vec<[usize; 2]> {
    let mut parts = Vec::new();
    let mut at = 0;
    let mut lines = |text: &ResolvedText, at: &mut usize| {
        for (n, line) in text.lines.iter().enumerate() {
            if n > 0 {
                *at += 1;
            }
            parts.extend(
                line.raised_parts(fields)
                    .into_iter()
                    .map(|(start, end)| [*at + start, *at + end]),
            );
            *at += line.shown_text(fields).chars().count();
        }
    };
    lines(&slide.primary, &mut at);
    if let Some(second) = &slide.secondary
        && second
            .lines
            .iter()
            .any(|line| !line.shown_text(fields).trim().is_empty())
    {
        at += 2;
        lines(second, &mut at);
    }
    parts
}

/// Whether a slide has a field (the service's date) on it.
fn has_fields(slide: &ResolvedSlide) -> bool {
    std::iter::once(&slide.primary)
        .chain(slide.secondary.as_ref())
        .any(|text| text.lines.iter().any(Line::has_fields))
}

/// What the deck holds about its item.
pub(crate) type DeckItem = Option<Arc<ItemSlides>>;

/// Each appearance of a section among `slides`, in order.
fn live_sections(slides: &[ResolvedSlide], item: &Item) -> Vec<opal_api::LiveSection> {
    let mut sections: Vec<opal_api::LiveSection> = Vec::new();
    for (index, slide) in slides.iter().enumerate() {
        // A new appearance starts at each section's first slide (but not
        // at the second part of a first slide whose words flowed on).
        let part = index
            .checked_sub(1)
            .and_then(|i| slides.get(i))
            .is_some_and(|before| {
                (&before.section, before.position, before.slide_index)
                    == (&slide.section, slide.position, slide.slide_index)
            });
        if (slide.slide_index == 0 && !part) || sections.is_empty() {
            sections.push(opal_api::LiveSection {
                id: slide.section.to_string(),
                kind: slide.section_type.as_str().to_owned(),
                label: slide.label.clone(),
                // A song's cover slide goes by T, for its title.
                key: if opal_model::cover::is_cover(&slide.section) {
                    "T".to_owned()
                } else {
                    opal_model::jump_key(&slide.section_type, slide.section.as_str())
                },
                start: index,
                count: 0,
                tags: Vec::new(),
            });
        }
        if let Some(last) = sections.last_mut() {
            last.count += 1;
        }
    }
    // A Bible passage's slides go by where each starts.
    for section in &mut sections {
        let tags = crate::scripture::slide_starts(item, &section.id);
        // Each slide written: the parts of one take its tag.
        let written: Vec<usize> = slides[section.start..section.start + section.count]
            .iter()
            .map(|slide| slide.slide_index)
            .collect();
        let whole = written.last().map_or(0, |last| last + 1);
        if !tags.is_empty() && tags.len() == whole {
            section.tags = written.iter().map(|&at| tags[at].clone()).collect();
        } else if section.key.starts_with('O') {
            // Custom slides, pictures, presentations and media have no
            // verse or chorus to name: their slides go by number.
            section.tags = (section.start..section.start + section.count)
                .map(|number| (number + 1).to_string())
                .collect();
        }
    }
    sections
}

/// A song's tracks' names (empty for tracks without one).
fn track_names(item: &Item) -> Vec<String> {
    item.body.song_core().map_or_else(Vec::new, |core| {
        core.tracks
            .iter()
            .map(|track| track.name.clone().unwrap_or_default())
            .collect()
    })
}

/// A set's slide text for slide `text` of item `title`: a picture or video
/// has no words, so its title stands in, and a presentation's pages
/// (`pictured`) are numbered under its title.
fn member_text(title: &str, text: &str, pictured: bool) -> String {
    if text.is_empty() {
        title.to_owned()
    } else if pictured {
        format!("{title} · {text}")
    } else {
        text.to_owned()
    }
}

/// How long a video in a set plays before the set moves on: to its end
/// (or the end chosen for it). `None` for anything else, and for a video
/// that goes round by itself or whose length isn't known.
fn video_length(item: &opal_model::Item) -> Option<f64> {
    match &item.body {
        Body::Media { content, .. } if content.plays() && !content.looped.unwrap_or(false) => {
            content.duration.map(|duration| {
                let end = content.end.unwrap_or(duration).min(duration);
                (end - content.start.unwrap_or(0.0)).max(1.0)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opal's own logo is a picture the outputs can draw, at 4K, and the
    /// same one each time.
    #[test]
    fn opal_logo_is_a_drawable_picture() {
        let logo = Logo::opal();
        assert!(Logo::drawable(&logo.bytes));
        assert_eq!(
            Logo::from_bytes(logo.bytes.to_vec()).unwrap().hash,
            logo.hash
        );
        assert_eq!(logo.fit, opal_api::LogoFit::Cover);
        assert!(std::ptr::eq(logo, Logo::opal()));
    }

    fn file(name: &str) -> ItemFile {
        let path = format!(
            "{}/../../schemas/examples/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        ItemFile {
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
        }
    }

    #[test]
    fn custom_slides_go_by_number_and_songs_by_section() {
        let custom = ItemSlides::resolve(&file("welcome.opal"), None, None).unwrap();
        let tags: Vec<&str> = custom
            .info
            .sections
            .iter()
            .flat_map(|s| s.tags.iter().map(String::as_str))
            .collect();
        assert_eq!(tags.len(), custom.texts.len());
        assert_eq!(tags[0], "1");
        assert_eq!(tags[1], "2");
        let song = ItemSlides::resolve(&file("amazing-grace.opal"), None, None).unwrap();
        assert!(song.info.sections.iter().all(|s| s.tags.is_empty()));
    }

    #[test]
    fn resolves_variations_and_languages() {
        let song = file("amazing-grace.opal");
        let default = ItemSlides::resolve(&song, None, None).unwrap();
        assert_eq!(default.info.title, "Amazing Grace");
        assert_eq!(default.info.variation.as_deref(), Some("default"));
        assert_eq!(default.info.languages, ["en"]);
        assert_eq!(default.texts.len(), 3);
        assert_eq!(
            default.texts[0],
            "Amazing grace, how sweet the sound\nThat saved a wretch like me"
        );

        let youth = ItemSlides::resolve(&song, Some("youth".into()), None).unwrap();
        assert_eq!(youth.info.languages, ["en", "es"]);
        assert_eq!(
            youth.texts[0],
            "Amazing grace, how sweet the sound\nThat saved a wretch like me\n\n\
             Sublime gracia del Señor\nQue a mí, pecador, salvó"
        );
        assert!(youth.slide(0, &youth.texts[0]).is_some());
        assert!(youth.slide(0, "something else").is_none());
        assert!(youth.slide(99, "").is_none());

        let spanish = ItemSlides::resolve(&song, None, Some(vec!["es".into()])).unwrap();
        assert_eq!(spanish.info.languages, ["es"]);
        assert!(spanish.texts[0].starts_with("Sublime gracia"));
    }

    #[test]
    fn explains_what_cannot_be_shown() {
        let song = file("amazing-grace.opal");
        assert_eq!(
            ItemSlides::resolve(&song, Some("acoustic".into()), None),
            Err(ApiError::VariationNotFound {
                variation: "acoustic".into()
            })
        );
        assert!(matches!(
            ItemSlides::resolve(&song, None, Some(vec![])),
            Err(ApiError::InvalidArguments { .. })
        ));
        assert!(matches!(
            ItemSlides::resolve(&song, None, Some(vec!["en".into(), "not a tag".into()])),
            Err(ApiError::InvalidArguments { .. })
        ));
        assert_eq!(
            ItemSlides::resolve(&file("emphasis.opal"), None, None),
            Err(ApiError::ItemHasNoSlides {
                kind: "style".into()
            })
        );
    }

    #[test]
    fn a_countdown_is_one_slide() {
        let slides = ItemSlides::resolve(&file("service-countdown.opal"), None, None).unwrap();
        assert_eq!(slides.texts, ["We begin in\n10:00"]);
        assert_eq!(slides.slides.len(), 1);
        assert!(slides.countdown.is_some());
    }
}
