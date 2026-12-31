//! The item being edited, and every change the editor can make to it.
//!
//! A draft holds an [`Item`] from `library.get_item`. Changes are made to
//! it here, checked with the same validation the library uses, and the
//! whole item goes back with `library.save_item`. Nothing here touches
//! files or the core.

use std::collections::BTreeMap;

use opal_model::validate::{Issue, Severity, validate_item_in};
use opal_model::{
    Author, AuthorRole, Body, Item, ItemId, Key, LanguageTag, LibraryManifest, Line, MetadataKey,
    Section, SectionId, SectionText, SectionType, Slide, Songbook, TransposeProblem, Variation,
    VariationId,
};
use serde_json::Value;

use super::lines::{self, FormatChange};
use super::lists::{self, SongList};
use super::sheet::{self, Block, Names};

/// Whose slides: a section's own, a variation's replacement for a section,
/// or a section's translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlidesOf {
    /// The section at this position.
    Section(usize),
    /// The variation at this position's replacement for a section.
    Override {
        /// The variation's position.
        variation: usize,
        /// The section it replaces.
        section: SectionId,
    },
    /// A section's translation.
    Translation {
        /// The language.
        language: LanguageTag,
        /// The section.
        section: SectionId,
    },
}

/// What is wrong with a typed verse order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderProblems {
    /// Tags that name no section, as typed. The order can't be used
    /// until they are put right.
    pub unknown: Vec<String>,
    /// The sections the order leaves out, by their tags.
    pub unused: Vec<String>,
    /// Nothing is typed (and the song has sections).
    pub empty: bool,
    /// Every section's tag, for saying what can be typed.
    pub valid: Vec<String>,
}

/// Why a name could not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// It is empty.
    Empty,
    /// It uses characters other than letters, digits, `-` and `_`.
    Characters,
    /// Another section, variation or translation already has it.
    Taken,
}

impl NameProblem {
    /// The Fluent message describing it.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Empty => "editor-name-empty",
            Self::Characters => "editor-name-characters",
            Self::Taken => "editor-name-taken",
        }
    }
}

/// An item being edited.
#[derive(Debug, Clone)]
pub struct Draft {
    item: Item,
    /// The canonical text of the item as last loaded or saved, to tell
    /// whether there are changes.
    saved: String,
    read_only: bool,
    manifest: LibraryManifest,
    issues: Vec<Issue>,
    /// Sections whose heading was typed away from the words sheet in this
    /// editing session, so typing the heading again brings back the same
    /// section id (and with it, the arrangements and translations that
    /// mention it).
    retired: Vec<(String, Section)>,
    /// How sheets show chords: their notation, or not at all.
    chord_view: lines::ChordView,
    /// Changes whenever the item or how sheets show it changes; no two
    /// drafts share one.
    revision: u64,
}

/// A revision no draft has had.
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Draft {
    /// A draft of `item` (in file format). `read_only` for items from a
    /// newer version of Opal. `manifest` supplies the custom fields to
    /// check metadata against.
    pub fn load(
        item: &Value,
        read_only: bool,
        manifest: LibraryManifest,
    ) -> Result<Self, opal_model::LoadError> {
        let bytes = serde_json::to_vec(item).unwrap_or_default();
        let loaded = Item::from_slice(&bytes)?;
        let read_only = read_only || loaded.is_read_only();
        let mut draft = Self {
            saved: loaded.item.to_canonical_string(),
            item: loaded.item,
            read_only,
            manifest,
            issues: Vec::new(),
            retired: Vec::new(),
            chord_view: lines::ChordView::default(),
            revision: next_revision(),
        };
        draft.check();
        Ok(draft)
    }

    /// The item as it is now.
    #[must_use]
    pub const fn item(&self) -> &Item {
        &self.item
    }

    /// Replaces the whole item, as from the file view.
    pub fn replace(&mut self, item: Item) {
        self.item = item;
        self.check();
    }

    /// The item in file format, for `library.save_item`.
    #[must_use]
    pub fn to_value(&self) -> Value {
        serde_json::from_str(&self.item.to_canonical_string()).unwrap_or(Value::Null)
    }

    /// The item in file format, as text.
    #[must_use]
    pub fn to_text(&self) -> String {
        self.item.to_canonical_string()
    }

    /// Whether it was made by a newer version of Opal and cannot be saved.
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Marks the draft read-only (the library refused to save it).
    pub const fn set_read_only(&mut self) {
        self.read_only = true;
    }

    /// The item as loaded or last saved.
    #[must_use]
    pub fn saved_item(&self) -> Option<Item> {
        Item::from_slice(self.saved.as_bytes())
            .ok()
            .map(|read| read.item)
    }

    /// Whether it differs from the item as loaded or last saved.
    #[must_use]
    pub fn has_changes(&self) -> bool {
        self.item.to_canonical_string() != self.saved
    }

    /// What validation found, in the order it found it.
    #[must_use]
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Whether validation found errors, which stop the item being saved.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.issues
            .iter()
            .any(|issue| issue.problem.severity() == Severity::Error)
    }

    /// Whether it can be saved now.
    #[must_use]
    pub fn can_save(&self) -> bool {
        !self.read_only && !self.has_errors() && self.has_changes()
    }

    /// Changes whenever the item or how sheets show it changes.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    fn check(&mut self) {
        self.revision = next_revision();
        self.issues = validate_item_in(&self.item, &self.manifest);
    }

    /// Changes the item and checks it again.
    fn change(&mut self, f: impl FnOnce(&mut Item)) {
        if self.read_only {
            return;
        }
        f(&mut self.item);
        self.check();
    }

    /// Changes how slides look, for one slide, a section or the whole
    /// item (`editor.change_slide`), as an item's changes to its theme.
    ///
    /// # Errors
    ///
    /// When the changes don't have the shape the format gives, or the
    /// item can't be changed.
    pub fn change_look(
        &mut self,
        scope: &opal_model::theme::item_edit::Scope,
        changes: &Value,
    ) -> Result<(), opal_model::theme::edit::EditError> {
        if self.read_only {
            return Err(opal_model::theme::edit::EditError::Property(
                "read-only".into(),
            ));
        }
        let mut item = self.item.clone();
        opal_model::theme::item_edit::change_overrides(&mut item, scope, changes)?;
        self.item = item;
        self.check();
        Ok(())
    }

    /// Takes away every change to how slides look at `scope` and under it
    /// (`editor.reset_slide`).
    pub fn reset_look(&mut self, scope: &opal_model::theme::item_edit::Scope) {
        self.change(|item| opal_model::theme::item_edit::clear_overrides(item, scope));
    }

    /// How the item looks: its theme and changes, and its assets, to put
    /// back later with [`Self::restore_look`].
    #[must_use]
    pub fn look(&self) -> (Option<opal_model::ThemeRef>, Vec<opal_model::AssetEntry>) {
        (self.item.theme.clone(), self.item.assets.clone())
    }

    /// Puts back how the item looked (undo and redo of slide changes).
    pub fn restore_look(
        &mut self,
        (theme, assets): (Option<opal_model::ThemeRef>, Vec<opal_model::AssetEntry>),
    ) {
        self.change(|item| {
            item.theme = theme;
            item.assets = assets;
        });
    }

    fn lyrics(&self) -> Option<&opal_model::LyricContent> {
        self.item.body.lyrics()
    }

    fn change_lyrics(&mut self, f: impl FnOnce(&mut opal_model::LyricContent)) {
        self.change(|item| {
            if let Some(lyrics) = item.body.lyrics_mut() {
                f(lyrics);
            }
        });
    }

    /// Makes room for a new numbered section of `section_type` before
    /// section `at`: the number it takes, keeping each type in ascending
    /// order from the top, and the sections below renumbered to follow
    /// (their ids, and everything that names them: verse orders,
    /// arrangements, translations and the item's changes to its theme).
    /// Returns the new section's number and each id that changed.
    pub fn renumber_for_new(
        &mut self,
        section_type: &SectionType,
        at: usize,
    ) -> (u32, BTreeMap<SectionId, SectionId>) {
        let Some(number) = self
            .lyrics()
            .map(|lyrics| lyrics.number_for_new(section_type, at))
        else {
            return (1, BTreeMap::new());
        };
        let mut renames = BTreeMap::new();
        self.change(|item| {
            if let Some(lyrics) = item.body.lyrics_mut() {
                renames = lyrics.renumber_from(section_type, at, number);
            }
            if let Some(theme) = &mut item.theme {
                theme.overrides.rename_sections(&renames);
            }
        });
        (number, renames)
    }

    /// A section's id with `number`, as Opal numbers them: `v3`, or `c`
    /// for the first chorus.
    #[must_use]
    pub fn numbered_id(section_type: &SectionType, number: u32) -> SectionId {
        let empty = opal_model::LyricContent::default();
        let stem = free_section_id(&empty, section_type);
        let stem = stem.as_str().trim_end_matches(|c: char| c.is_ascii_digit());
        if number == 1 && stem != "v" && stem != "s" {
            SectionId::new(stem)
        } else {
            SectionId::new(format!("{stem}{number}"))
        }
    }

    // The envelope and details ---------------------------------------------

    /// Changes the title.
    pub fn set_title(&mut self, title: &str) {
        self.change(|item| title.clone_into(&mut item.title));
    }

    /// Chooses how a presentation is shown: `drawn`, `live` or `images`.
    /// Does nothing for other kinds, or a way the file can't be shown.
    pub fn set_presentation_show(&mut self, show: &str) {
        self.change(|item| {
            if let Body::Presentation { content, .. } = &mut item.body {
                let _ = content.choose_show(Some(show));
                // The usual way for the file isn't written down.
                let chosen = content.show.take();
                if chosen.as_ref() != Some(&content.shown()) {
                    content.show = chosen;
                }
            }
        });
    }

    /// Says whether a presentation's slides move on after the times its
    /// file sets: on, off, or as the computer's setting says. Does nothing
    /// for other kinds.
    pub fn set_presentation_timings(&mut self, timings: Option<bool>) {
        self.change(|item| {
            if let Body::Presentation { content, .. } = &mut item.body {
                content.timings = timings;
            }
        });
    }

    /// Says whether a presentation's speaker notes show beside its
    /// slides: shown, hidden, or as the computer's setting says. Does
    /// nothing for other kinds.
    pub fn set_presentation_notes(&mut self, notes: Option<bool>) {
        self.change(|item| {
            if let Body::Presentation { content, .. } = &mut item.body {
                content.notes = notes;
            }
        });
    }

    /// Marks the item as a favourite, or not.
    pub fn set_favourite(&mut self, favourite: bool) {
        self.change(|item| item.favourite = favourite);
    }

    /// Sets what a theme is for. Does nothing for other kinds.
    pub fn set_theme_use(&mut self, use_for: opal_model::theme::ThemeUse) {
        self.change(|item| {
            if let Body::Theme { content, .. } = &mut item.body {
                content.use_for = use_for;
            }
        });
    }

    /// Sets the notes, or removes them with `None`.
    pub fn set_notes(&mut self, notes: Option<String>) {
        self.change(|item| item.notes = notes);
    }

    /// Sets a custom field, or removes it with `None`.
    pub fn set_metadata(&mut self, key: &str, value: Option<Value>) {
        self.change(|item| {
            let key = MetadataKey::new(key);
            match value {
                Some(value) => {
                    item.metadata.insert(key, value);
                }
                None => {
                    item.metadata.remove(&key);
                }
            }
        });
    }

    /// Changes a countdown with `f`. Does nothing for other kinds.
    pub fn change_countdown(
        &mut self,
        f: impl FnOnce(&mut opal_model::countdown::CountdownContent),
    ) {
        self.change(|item| {
            if let Body::Countdown { content, .. } = &mut item.body {
                f(content);
            }
        });
    }

    /// Changes a picture's, video's or sound's content with `f`. Does
    /// nothing for other kinds.
    pub fn change_media(&mut self, f: impl FnOnce(&mut opal_model::media::MediaContent)) {
        self.change(|item| {
            if let Body::Media { content, .. } = &mut item.body {
                f(content);
            }
        });
    }

    /// Sets the item's tags (trimmed, each once).
    pub fn set_tags(&mut self, tags: &[String]) {
        let tags = opal_model::normalise_tags(tags);
        self.change(|item| item.tags = tags);
    }

    /// Changes a song's details with `f`. Does nothing for other kinds.
    pub fn change_song(&mut self, f: impl FnOnce(&mut opal_model::SongCore)) {
        self.change(|item| {
            if let Body::Song { core, .. } = &mut item.body {
                f(core);
            }
        });
    }

    /// Whether a song has a title slide before its words: `None` follows
    /// the computer's setting. Does nothing for other kinds.
    pub fn set_song_cover(&mut self, cover: Option<bool>) {
        self.change(|item| {
            if let Body::Song { content, .. } = &mut item.body {
                content.cover = cover;
            }
        });
    }

    /// Changes a style's marks with `f`. Does nothing for other kinds.
    pub fn change_style(&mut self, f: impl FnOnce(&mut opal_model::Marks)) {
        self.change(|item| {
            if let Body::Style { content, .. } = &mut item.body {
                f(&mut content.marks.marks);
            }
        });
    }

    /// The names on one of a song's lists, as shown: authors, topics,
    /// songbook names or alternative titles.
    #[must_use]
    pub fn list_names(&self, list: SongList) -> Vec<String> {
        if list == SongList::Tags {
            return self.item.tags.clone();
        }
        let Some(core) = self.item.body.song_core() else {
            return Vec::new();
        };
        match list {
            SongList::Authors => core.authors.iter().map(|a| a.name.clone()).collect(),
            SongList::Topics => core.topics.clone(),
            SongList::Songbooks => core.songbooks.iter().map(|b| b.name.clone()).collect(),
            SongList::AlternativeTitles => core.alternate_titles.clone(),
            SongList::Tags => Vec::new(),
        }
    }

    /// Adds `name` to one of a song's lists, unless it is already there
    /// (ignoring case). An author gets `role`; a songbook `entry`. Returns
    /// whether it was added.
    pub fn add_to_list(
        &mut self,
        list: SongList,
        name: &str,
        role: Option<AuthorRole>,
        entry: &str,
    ) -> bool {
        let name = name.trim();
        if name.is_empty()
            || self.read_only
            || self
                .list_names(list)
                .iter()
                .any(|n| lists::same_name(n, name))
        {
            return false;
        }
        if list == SongList::Tags {
            let mut tags = self.item.tags.clone();
            tags.push(name.to_owned());
            self.set_tags(&tags);
            return true;
        }
        self.change_song(|core| match list {
            SongList::Authors => core.authors.push(Author {
                name: name.to_owned(),
                role,
                extra: opal_model::Extra::new(),
            }),
            SongList::Topics => core.topics.push(name.to_owned()),
            SongList::Songbooks => core.songbooks.push(Songbook {
                name: name.to_owned(),
                entry: non_empty(entry),
                extra: opal_model::Extra::new(),
            }),
            SongList::AlternativeTitles => core.alternate_titles.push(name.to_owned()),
            SongList::Tags => {}
        });
        true
    }

    /// Removes the name at `index` from one of a song's lists.
    pub fn remove_from_list(&mut self, list: SongList, index: usize) {
        fn remove<T>(items: &mut Vec<T>, index: usize) {
            if index < items.len() {
                items.remove(index);
            }
        }
        if list == SongList::Tags {
            let mut tags = self.item.tags.clone();
            remove(&mut tags, index);
            self.set_tags(&tags);
            return;
        }
        self.change_song(|core| match list {
            SongList::Authors => remove(&mut core.authors, index),
            SongList::Topics => remove(&mut core.topics, index),
            SongList::Songbooks => remove(&mut core.songbooks, index),
            SongList::AlternativeTitles => remove(&mut core.alternate_titles, index),
            SongList::Tags => {}
        });
    }

    /// Changes what author `index` wrote.
    pub fn set_author_role(&mut self, index: usize, role: Option<AuthorRole>) {
        self.change_song(|core| {
            if let Some(author) = core.authors.get_mut(index) {
                author.role = role;
            }
        });
    }

    /// Changes the song's number in songbook `index`.
    pub fn set_songbook_entry(&mut self, index: usize, entry: &str) {
        self.change_song(|core| {
            if let Some(book) = core.songbooks.get_mut(index) {
                book.entry = non_empty(entry);
            }
        });
    }

    /// Chooses the theme the item is shown with (`None`: the library's
    /// default), keeping its changes to the theme.
    pub fn set_theme(&mut self, theme: Option<ItemId>) {
        self.change(|item| match (&mut item.theme, theme) {
            (Some(own), theme) => {
                own.theme = theme;
                if own.theme.is_none() && own.overrides.is_empty() && own.extra.is_empty() {
                    item.theme = None;
                }
            }
            (None, Some(theme)) => {
                item.theme = Some(opal_model::ThemeRef {
                    theme: Some(theme),
                    ..Default::default()
                });
            }
            (None, None) => {}
        });
    }

    /// Custom slides' own footer text (lines separated by `\n`); empty
    /// for none. Other kinds have none of their own.
    pub fn set_footer_text(&mut self, text: &str) {
        self.change(|item| {
            if let opal_model::item::Body::Slides { core, .. } = &mut item.body {
                let key = opal_model::theme::Footer::OWN_KEY;
                if text.trim().is_empty() {
                    core.remove(key);
                } else {
                    core.insert(key.to_owned(), text.into());
                }
            }
        });
    }

    // Sections and slides ---------------------------------------------------

    /// The language the sections are written in.
    pub fn set_language(&mut self, language: &str) {
        self.change_lyrics(|lyrics| lyrics.language = non_empty(language).map(LanguageTag::new));
    }

    /// Adds a section of `section_type` after `after` (or at the end) with
    /// one empty slide. Returns its position.
    pub fn add_section(
        &mut self,
        section_type: SectionType,
        after: Option<usize>,
    ) -> Option<usize> {
        let lyrics = self.lyrics()?;
        let id = free_section_id(lyrics, &section_type);
        let at = after.map_or(lyrics.sections.len(), |after| {
            (after + 1).min(lyrics.sections.len())
        });
        self.change_lyrics(|lyrics| {
            lyrics.sections.insert(
                at,
                Section {
                    id,
                    section_type,
                    label: None,
                    slides: vec![vec![Line::Text(String::new())]],
                    extra: opal_model::Extra::new(),
                },
            );
        });
        Some(at)
    }

    /// Removes section `index`, and every mention of it in variations and
    /// translations.
    pub fn remove_section(&mut self, index: usize) {
        self.change_lyrics(|lyrics| {
            if index >= lyrics.sections.len() {
                return;
            }
            let id = lyrics.sections.remove(index).id;
            for variation in &mut lyrics.variations {
                if let Some(order) = &mut variation.order {
                    order.retain(|section| section != &id);
                }
                variation.overrides.remove(&id);
            }
            for sections in lyrics.translations.values_mut() {
                sections.remove(&id);
            }
        });
    }

    /// Moves section `index` up (`-1`) or down (`1`). Variations with an
    /// order are unchanged; variations without one show sections in their
    /// new order.
    pub fn move_section(&mut self, index: usize, by: isize) {
        self.change_lyrics(|lyrics| move_in(&mut lyrics.sections, index, by));
    }

    /// Changes section `index`'s type.
    pub fn set_section_type(&mut self, index: usize, section_type: SectionType) {
        self.change_lyrics(|lyrics| {
            if let Some(section) = lyrics.sections.get_mut(index) {
                section.section_type = section_type;
            }
        });
    }

    /// Changes section `index`'s label.
    pub fn set_section_label(&mut self, index: usize, label: &str) {
        self.change_lyrics(|lyrics| {
            if let Some(section) = lyrics.sections.get_mut(index) {
                section.label = non_empty(label);
            }
        });
    }

    /// Renames section `index`, and every mention of it in variations and
    /// translations.
    pub fn rename_section(&mut self, index: usize, name: &str) -> Result<(), NameProblem> {
        let Some(lyrics) = self.lyrics() else {
            return Ok(());
        };
        let Some(old) = lyrics.sections.get(index).map(|s| s.id.clone()) else {
            return Ok(());
        };
        let name = name.trim();
        if old.as_str() == name {
            return Ok(());
        }
        check_name(name)?;
        if lyrics.sections.iter().any(|s| s.id.as_str() == name) {
            return Err(NameProblem::Taken);
        }
        let new = SectionId::new(name);
        self.change_lyrics(|lyrics| {
            lyrics.sections[index].id = new.clone();
            for variation in &mut lyrics.variations {
                if let Some(order) = &mut variation.order {
                    for section in order.iter_mut().filter(|s| **s == old) {
                        *section = new.clone();
                    }
                }
                if let Some(text) = variation.overrides.remove(&old) {
                    variation.overrides.insert(new.clone(), text);
                }
            }
            for sections in lyrics.translations.values_mut() {
                if let Some(text) = sections.remove(&old) {
                    sections.insert(new.clone(), text);
                }
            }
        });
        Ok(())
    }

    /// The slides of `of`, if it has any.
    #[must_use]
    pub fn slides(&self, of: &SlidesOf) -> Option<&Vec<Slide>> {
        let lyrics = self.lyrics()?;
        match of {
            SlidesOf::Section(index) => lyrics.sections.get(*index).map(|s| &s.slides),
            SlidesOf::Override { variation, section } => lyrics
                .variations
                .get(*variation)?
                .overrides
                .get(section)
                .map(|text| &text.slides),
            SlidesOf::Translation { language, section } => lyrics
                .translations
                .get(language)?
                .get(section)
                .map(|text| &text.slides),
        }
    }

    fn change_slides(&mut self, of: &SlidesOf, f: impl FnOnce(&mut Vec<Slide>)) {
        self.change_lyrics(|lyrics| {
            let slides = match of {
                SlidesOf::Section(index) => lyrics.sections.get_mut(*index).map(|s| &mut s.slides),
                SlidesOf::Override { variation, section } => lyrics
                    .variations
                    .get_mut(*variation)
                    .and_then(|v| v.overrides.get_mut(section))
                    .map(|text| &mut text.slides),
                SlidesOf::Translation { language, section } => lyrics
                    .translations
                    .get_mut(language)
                    .and_then(|sections| sections.get_mut(section))
                    .map(|text| &mut text.slides),
            };
            if let Some(slides) = slides {
                f(slides);
            }
        });
    }

    /// Changes slide `slide`'s text (lines, chords inline).
    pub fn set_slide_text(&mut self, of: &SlidesOf, slide: usize, text: &str) {
        let view = self.chord_view;
        self.change_slides(of, |slides| {
            if let Some(lines) = slides.get_mut(slide) {
                *lines = lines::apply_text_in(lines, text, view);
            }
        });
    }

    /// Formats part of slide `slide` (byte offsets in its text).
    pub fn format_slide(
        &mut self,
        of: &SlidesOf,
        slide: usize,
        anchor: usize,
        cursor: usize,
        change: &FormatChange,
    ) {
        let view = self.chord_view;
        self.change_slides(of, |slides| {
            if let Some(lines) = slides.get_mut(slide) {
                *lines = lines::format_slide_in(lines, anchor, cursor, change, view);
            }
        });
    }

    /// Adds an empty slide after `after` (or at the end).
    pub fn add_slide(&mut self, of: &SlidesOf, after: Option<usize>) {
        self.change_slides(of, |slides| {
            let at = after.map_or(slides.len(), |after| (after + 1).min(slides.len()));
            slides.insert(at, vec![Line::Text(String::new())]);
        });
    }

    /// Removes slide `slide`.
    pub fn remove_slide(&mut self, of: &SlidesOf, slide: usize) {
        self.change_slides(of, |slides| {
            if slide < slides.len() {
                slides.remove(slide);
            }
        });
    }

    /// Moves slide `slide` earlier (`-1`) or later (`1`).
    pub fn move_slide(&mut self, of: &SlidesOf, slide: usize, by: isize) {
        self.change_slides(of, |slides| move_in(slides, slide, by));
    }

    // Variations -------------------------------------------------------------

    /// Adds a variation named `name` showing every section in order.
    /// Returns its position.
    pub fn add_variation(&mut self, name: &str) -> Option<usize> {
        let lyrics = self.lyrics()?;
        let taken: Vec<&str> = lyrics.variations.iter().map(|v| v.id.as_str()).collect();
        let id = free_id("arrangement", &taken);
        let order = lyrics.sections.iter().map(|s| s.id.clone()).collect();
        let at = lyrics.variations.len();
        self.change_lyrics(|lyrics| {
            lyrics.variations.push(Variation {
                id: VariationId::new(id),
                name: name.to_owned(),
                order: Some(order),
                overrides: std::collections::BTreeMap::new(),
                key: None,
                languages: Vec::new(),
                extra: opal_model::Extra::new(),
            });
        });
        Some(at)
    }

    /// Copies variation `index` as a new one named `name`, after it.
    pub fn duplicate_variation(&mut self, index: usize, name: &str) -> Option<usize> {
        let lyrics = self.lyrics()?;
        let mut copy = lyrics.variations.get(index)?.clone();
        let taken: Vec<&str> = lyrics.variations.iter().map(|v| v.id.as_str()).collect();
        copy.id = VariationId::new(free_id(copy.id.as_str(), &taken));
        name.clone_into(&mut copy.name);
        self.change_lyrics(|lyrics| lyrics.variations.insert(index + 1, copy));
        Some(index + 1)
    }

    /// Removes variation `index`.
    pub fn remove_variation(&mut self, index: usize) {
        self.change_lyrics(|lyrics| {
            if index < lyrics.variations.len() {
                lyrics.variations.remove(index);
            }
        });
    }

    /// Moves variation `index` earlier or later. The first is the default.
    pub fn move_variation(&mut self, index: usize, by: isize) {
        self.change_lyrics(|lyrics| move_in(&mut lyrics.variations, index, by));
    }

    /// Changes variation `index`'s name.
    pub fn set_variation_name(&mut self, index: usize, name: &str) {
        self.change_variation(index, |variation| name.clone_into(&mut variation.name));
    }

    /// Changes variation `index`'s id.
    pub fn rename_variation(&mut self, index: usize, id: &str) -> Result<(), NameProblem> {
        let Some(lyrics) = self.lyrics() else {
            return Ok(());
        };
        let id = id.trim();
        if lyrics
            .variations
            .get(index)
            .is_none_or(|v| v.id.as_str() == id)
        {
            return Ok(());
        }
        check_name(id)?;
        if lyrics.variations.iter().any(|v| v.id.as_str() == id) {
            return Err(NameProblem::Taken);
        }
        self.change_variation(index, |variation| variation.id = VariationId::new(id));
        Ok(())
    }

    fn change_variation(&mut self, index: usize, f: impl FnOnce(&mut Variation)) {
        self.change_lyrics(|lyrics| {
            if let Some(variation) = lyrics.variations.get_mut(index) {
                f(variation);
            }
        });
    }

    /// Shows every section once in order (`None`), or an explicit order.
    pub fn set_order(&mut self, index: usize, order: Option<Vec<SectionId>>) {
        self.change_variation(index, |variation| variation.order = order);
    }

    /// The order variation `index` shows sections in, explicit or not.
    #[must_use]
    pub fn order(&self, index: usize) -> Vec<SectionId> {
        let Some(lyrics) = self.lyrics() else {
            return Vec::new();
        };
        match lyrics.variations.get(index).and_then(|v| v.order.clone()) {
            Some(order) => order,
            None => lyrics.sections.iter().map(|s| s.id.clone()).collect(),
        }
    }

    /// Adds `section` to the end of variation `index`'s order.
    pub fn push_to_order(&mut self, index: usize, section: SectionId) {
        let mut order = self.order(index);
        order.push(section);
        self.set_order(index, Some(order));
    }

    /// Puts `section` at position `at` of variation `index`'s order (past
    /// the end: at the end).
    pub fn insert_in_order(&mut self, index: usize, at: usize, section: SectionId) {
        let mut order = self.order(index);
        order.insert(at.min(order.len()), section);
        self.set_order(index, Some(order));
    }

    /// Removes position `at` from variation `index`'s order.
    pub fn remove_from_order(&mut self, index: usize, at: usize) {
        let mut order = self.order(index);
        if at < order.len() {
            order.remove(at);
            self.set_order(index, Some(order));
        }
    }

    /// Moves position `at` of variation `index`'s order.
    pub fn move_in_order(&mut self, index: usize, at: usize, by: isize) {
        let mut order = self.order(index);
        move_in(&mut order, at, by);
        self.set_order(index, Some(order));
    }

    /// Sets the key variation `index` is shown in, or `None` for the
    /// song's own.
    pub fn set_variation_key(&mut self, index: usize, key: Option<String>) {
        self.change_variation(index, |variation| variation.key = key);
    }

    // Chords ----------------------------------------------------------------

    /// How sheets show chords. Sheet text given to the draft afterwards is
    /// read the same way.
    pub fn set_chord_view(&mut self, view: lines::ChordView) {
        self.revision = next_revision();
        self.chord_view = view;
    }

    /// How sheets show chords.
    #[must_use]
    pub const fn chord_view(&self) -> lines::ChordView {
        self.chord_view
    }

    /// Whether any slide has a chord: in the sections, the arrangements'
    /// own words or the translations.
    #[must_use]
    pub fn has_chords(&self) -> bool {
        self.lyrics()
            .is_some_and(|lyrics| lyrics.lines().any(|line| !line.chords().is_empty()))
    }

    /// Moves the whole song `semitones` up (down when negative): every
    /// chord, and the song's key. Returns the new key.
    pub fn transpose(&mut self, semitones: i32) -> Result<Key, TransposeProblem> {
        if self.read_only {
            return Err(TransposeProblem::NoChords);
        }
        let mut item = self.item.clone();
        let mut key = match &item.body {
            Body::Song { core, .. } => core.key.clone(),
            _ => None,
        };
        let lyrics = item.body.lyrics_mut().ok_or(TransposeProblem::NoChords)?;
        let to = opal_model::transpose_song(lyrics, &mut key, semitones)?;
        if let Body::Song { core, .. } = &mut item.body {
            core.key = key;
        }
        self.change(|draft| *draft = item);
        Ok(to)
    }

    /// Moves arrangement `index`'s key `semitones` up (down when
    /// negative). Returns the key it is now played in.
    pub fn transpose_variation(
        &mut self,
        index: usize,
        semitones: i32,
    ) -> Result<Key, TransposeProblem> {
        let song_key = match &self.item.body {
            Body::Song { core, .. } => core.key.clone(),
            _ => None,
        };
        let mut variation = self
            .lyrics()
            .and_then(|lyrics| lyrics.variations.get(index))
            .cloned()
            .ok_or(TransposeProblem::NoSongKey)?;
        let to = opal_model::transpose_variation(song_key.as_deref(), &mut variation, semitones)?;
        self.set_variation_key(index, variation.key);
        Ok(to)
    }

    /// Sets the languages variation `index` shows: none (the original), one,
    /// or two together.
    pub fn set_variation_languages(&mut self, index: usize, languages: Vec<LanguageTag>) {
        self.change_variation(index, |variation| variation.languages = languages);
    }

    /// Gives variation `index` its own words for `section` (a copy of the
    /// section's to start from), or takes them away.
    pub fn set_override(&mut self, index: usize, section: &SectionId, on: bool) {
        let slides = self
            .lyrics()
            .and_then(|lyrics| lyrics.section(section))
            .map_or_default(|s| s.slides.clone());
        self.change_variation(index, |variation| {
            if on {
                variation
                    .overrides
                    .entry(section.clone())
                    .or_insert_with(|| SectionText {
                        slides,
                        extra: opal_model::Extra::new(),
                    });
            } else {
                variation.overrides.remove(section);
            }
        });
    }

    /// Adds a section of `section_type` with no words yet to the end of
    /// the song's sections and of arrangement `index`'s order, and to no
    /// other arrangement: those that showed every section get an order
    /// of their own first. Returns the new section's id.
    pub fn add_words_for(&mut self, index: usize, section_type: SectionType) -> Option<SectionId> {
        self.add_words_at(index, usize::MAX, section_type)
    }

    /// As [`Self::add_words_for`], but at position `at` of arrangement
    /// `index`'s order (past the end: at the end).
    pub fn add_words_at(
        &mut self,
        index: usize,
        at: usize,
        section_type: SectionType,
    ) -> Option<SectionId> {
        let lyrics = self.lyrics()?;
        if index >= lyrics.variations.len() {
            return None;
        }
        let id = free_section_id(lyrics, &section_type);
        let every: Vec<SectionId> = lyrics.sections.iter().map(|s| s.id.clone()).collect();
        let new_id = id.clone();
        self.change_lyrics(|lyrics| {
            for variation in &mut lyrics.variations {
                variation.order.get_or_insert_with(|| every.clone());
            }
            lyrics.sections.push(Section {
                id: new_id.clone(),
                section_type,
                label: None,
                slides: vec![vec![Line::Text(String::new())]],
                extra: opal_model::Extra::new(),
            });
            if let Some(order) = lyrics.variations[index].order.as_mut() {
                order.insert(at.min(order.len()), new_id);
            }
        });
        Some(id)
    }

    /// The words of `of` as typed: each slide's lines, with an empty line
    /// between slides. Chords are inline, as sheets show them.
    #[must_use]
    pub fn slides_text(&self, of: &SlidesOf) -> String {
        self.slides(of).map_or_else(String::new, |slides| {
            slides
                .iter()
                .map(|slide| lines::slide_text_in(slide, self.chord_view))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
    }

    /// Changes the words of `of` to `text`, typed as [`Self::slides_text`]
    /// shows them. Slides whose words are the same keep their formatting.
    pub fn set_slides_text(&mut self, of: &SlidesOf, text: &str) {
        if self.read_only {
            return;
        }
        let Some(before) = self.slides(of).cloned() else {
            return;
        };
        let mut texts: Vec<String> = sheet::parse(text, &|_| false)
            .into_iter()
            .flat_map(|block| block.slides)
            .collect();
        if texts.is_empty() {
            texts.push(String::new());
        }
        let slides = retype_slides(&before, &texts, self.chord_view);
        if slides != before {
            self.change_slides(of, |old| *old = slides);
        }
    }

    // Translations -----------------------------------------------------------

    /// Adds a translation into `language`, with no sections yet.
    pub fn add_translation(&mut self, language: &str) -> Result<(), NameProblem> {
        let language = language.trim();
        if language.is_empty() {
            return Err(NameProblem::Empty);
        }
        let Some(lyrics) = self.lyrics() else {
            return Ok(());
        };
        if lyrics
            .translations
            .keys()
            .any(|tag| tag.as_str().eq_ignore_ascii_case(language))
        {
            return Err(NameProblem::Taken);
        }
        self.change_lyrics(|lyrics| {
            lyrics.translations.insert(
                LanguageTag::new(language),
                std::collections::BTreeMap::new(),
            );
        });
        Ok(())
    }

    /// Removes the translation into `language`, and the language from
    /// variations that showed it.
    pub fn remove_translation(&mut self, language: &LanguageTag) {
        self.change_lyrics(|lyrics| {
            lyrics.translations.remove(language);
            for variation in &mut lyrics.variations {
                variation.languages.retain(|tag| tag != language);
            }
        });
    }

    /// Gives `section` a translation into `language` (its slides, to type
    /// over), or removes it.
    pub fn set_translated(&mut self, language: &LanguageTag, section: &SectionId, on: bool) {
        let slides = self
            .lyrics()
            .and_then(|lyrics| lyrics.section(section))
            .map_or_default(|s| vec![vec![Line::Text(String::new())]; s.slides.len().max(1)]);
        self.change_lyrics(|lyrics| {
            let Some(sections) = lyrics.translations.get_mut(language) else {
                return;
            };
            if on {
                sections
                    .entry(section.clone())
                    .or_insert_with(|| SectionText {
                        slides,
                        extra: opal_model::Extra::new(),
                    });
            } else {
                sections.remove(section);
            }
        });
    }

    /// Types slide `slide` of `section`'s translation into `language`.
    /// The translation gets as many slides as the section, empty until
    /// typed; once none has words, the section has no translation.
    pub fn set_translated_slide(
        &mut self,
        language: &LanguageTag,
        section: &SectionId,
        slide: usize,
        text: &str,
    ) {
        let Some(count) = self
            .lyrics()
            .and_then(|lyrics| lyrics.section(section))
            .map(|s| s.slides.len().max(slide + 1))
        else {
            return;
        };
        let view = self.chord_view;
        self.change_lyrics(|lyrics| {
            let Some(sections) = lyrics.translations.get_mut(language) else {
                return;
            };
            let entry = sections
                .entry(section.clone())
                .or_insert_with(|| SectionText {
                    slides: Vec::new(),
                    extra: opal_model::Extra::new(),
                });
            while entry.slides.len() < count {
                entry.slides.push(vec![Line::Text(String::new())]);
            }
            entry.slides[slide] = lines::apply_text_in(&entry.slides[slide], text, view);
            if entry
                .slides
                .iter()
                .all(|slide| lines::slide_text(slide).trim().is_empty())
            {
                sections.remove(section);
            }
        });
    }

    /// Moves the translation into `from` to `to`, and every arrangement
    /// that shows it with it.
    pub fn change_translation_language(
        &mut self,
        from: &LanguageTag,
        to: &LanguageTag,
    ) -> Result<(), NameProblem> {
        let Some(lyrics) = self.lyrics() else {
            return Ok(());
        };
        if from.matches(to) {
            return Ok(());
        }
        if lyrics.translations.keys().any(|tag| tag.matches(to))
            || lyrics.language.as_ref().is_some_and(|l| l.matches(to))
        {
            return Err(NameProblem::Taken);
        }
        self.change_lyrics(|lyrics| {
            if let Some(sections) = lyrics.translations.remove(from) {
                lyrics.translations.insert(to.clone(), sections);
            }
            for variation in &mut lyrics.variations {
                for tag in &mut variation.languages {
                    if tag == from {
                        *tag = to.clone();
                    }
                }
            }
        });
        Ok(())
    }
}

/// Which sheet: the words, an arrangement's own words, or a translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetOf {
    /// The sections themselves.
    Words,
    /// The arrangement at this position: the sections it shows, with its
    /// own words where it has them.
    Arrangement(usize),
    /// Every section in this language.
    Translation(LanguageTag),
}

impl Draft {
    /// The heading a section has in sheets.
    #[must_use]
    pub fn heading(section: &Section, names: &Names) -> String {
        section
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map_or_else(
                || {
                    sheet::default_heading(
                        names,
                        section.section_type.as_str(),
                        section.id.as_str(),
                    )
                },
                str::to_owned,
            )
    }

    /// The sections a sheet shows, in order.
    fn sheet_sections(&self, of: &SheetOf) -> Vec<Section> {
        let Some(lyrics) = self.lyrics() else {
            return Vec::new();
        };
        match of {
            SheetOf::Words | SheetOf::Translation(_) => lyrics.sections.clone(),
            SheetOf::Arrangement(index) => {
                let mut seen = Vec::new();
                for id in self.order(*index) {
                    if !seen.contains(&id) {
                        seen.push(id);
                    }
                }
                seen.iter()
                    .filter_map(|id| lyrics.section(id).cloned())
                    .collect()
            }
        }
    }

    /// The slides `of` shows for `section`, if any.
    fn sheet_slides(&self, of: &SheetOf, section: &Section) -> Option<Vec<Slide>> {
        let lyrics = self.lyrics()?;
        match of {
            SheetOf::Words => Some(section.slides.clone()),
            SheetOf::Arrangement(index) => Some(
                lyrics
                    .variations
                    .get(*index)
                    .and_then(|v| v.overrides.get(&section.id))
                    .map_or_else(|| section.slides.clone(), |text| text.slides.clone()),
            ),
            SheetOf::Translation(language) => lyrics
                .translations
                .get(language)
                .and_then(|sections| sections.get(&section.id))
                .map(|text| text.slides.clone()),
        }
    }

    /// The sheet's text.
    #[must_use]
    pub fn sheet(&self, of: &SheetOf, names: &Names) -> String {
        let sections: Vec<(String, Vec<String>)> = self
            .sheet_sections(of)
            .iter()
            .map(|section| {
                let slides = self
                    .sheet_slides(of, section)
                    .unwrap_or_default()
                    .iter()
                    .map(|slide| lines::slide_text_in(slide, self.chord_view))
                    .filter(|text| !text.trim().is_empty())
                    .collect();
                (Self::heading(section, names), slides)
            })
            .collect();
        if self.plain(of) {
            // Slides only, an empty line between them.
            return sections
                .into_iter()
                .flat_map(|(_, slides)| slides)
                .collect::<Vec<_>>()
                .join("\n\n");
        }
        sheet::render(&sections)
    }

    /// Whether the sheet has no headings: custom slides (anything but a
    /// song) with no more than one section are just slides, so no line of
    /// theirs is a heading, and the section they are in isn't shown.
    fn plain(&self, of: &SheetOf) -> bool {
        matches!(of, SheetOf::Words)
            && !matches!(self.item().body, Body::Song { .. })
            && self
                .lyrics()
                .is_some_and(|lyrics| lyrics.sections.len() <= 1)
    }

    /// Whether `line` is a heading in sheet `of`.
    fn is_heading(&self, of: &SheetOf, names: &Names, line: &str) -> bool {
        if self.plain(of) {
            return false;
        }
        let line = sheet::clean(line);
        let known = self
            .sheet_sections(of)
            .iter()
            .any(|section| Self::heading(section, names).eq_ignore_ascii_case(line));
        match of {
            SheetOf::Words => {
                known
                    || names.type_of(line).is_some()
                    || self
                        .retired
                        .iter()
                        .any(|(h, _)| h.eq_ignore_ascii_case(line))
            }
            SheetOf::Arrangement(_) | SheetOf::Translation(_) => known,
        }
    }

    fn blocks(&self, of: &SheetOf, names: &Names, text: &str) -> Vec<Block> {
        sheet::parse(text, &|line| self.is_heading(of, names, line))
    }

    /// Which section a section put in at byte `offset` of the words
    /// (`text`) goes before: one more than the sections whose headings (or
    /// untitled words at the top) come before it.
    #[must_use]
    pub fn section_place(&self, names: &Names, text: &str, offset: usize) -> usize {
        let mut place = 0;
        let mut untitled = false;
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            if at >= offset {
                break;
            }
            at += line.len();
            let words = line.trim();
            if words.is_empty() {
                continue;
            }
            if self.is_heading(&SheetOf::Words, names, words) {
                place += 1;
            } else if place == 0 && !untitled {
                untitled = true;
                place += 1;
            }
        }
        place
    }

    /// Sheet `of`'s text split into sections and slides.
    #[must_use]
    pub fn sheet_blocks(&self, of: &SheetOf, names: &Names, text: &str) -> Vec<Block> {
        self.blocks(of, names, text)
    }

    /// Each line of sheet `of`'s `text` marked with its block, for colouring
    /// it. Once the text is in the draft, block `n` is section `n`.
    #[must_use]
    pub fn sheet_line_marks(
        &self,
        of: &SheetOf,
        names: &Names,
        text: &str,
    ) -> Vec<sheet::LineMark> {
        sheet::line_marks(text, &|line| self.is_heading(of, names, line))
    }

    /// Arrangement `index`'s order as typed tags (`V1 C V2 C`), or
    /// nothing when it shows every section once, in order.
    #[must_use]
    pub fn typed_order(&self, index: usize) -> String {
        let Some(lyrics) = self.lyrics() else {
            return String::new();
        };
        lyrics
            .variations
            .get(index)
            .and_then(|v| v.order.as_ref())
            .map_or_else(String::new, |order| {
                opal_model::format_order(&lyrics.sections, order)
            })
    }

    /// Sets arrangement `index`'s order from typed tags such as
    /// `V1 C1 V2 C1`, making the default arrangement (called `name`) if
    /// the song has none. Nothing typed shows every section once, in
    /// order. While a tag names no section the order is left as it was,
    /// as the order can't be saved until it is put right.
    pub fn set_typed_order(&mut self, index: usize, text: &str, name: &str) {
        let Some(lyrics) = self.lyrics() else { return };
        let typed = opal_model::parse_order(&lyrics.sections, text);
        if text.trim().is_empty() {
            if index < lyrics.variations.len() {
                self.set_order(index, None);
            }
            return;
        }
        if !typed.unknown.is_empty() || typed.order.is_empty() {
            return;
        }
        if lyrics.variations.is_empty() && (index > 0 || self.add_variation(name).is_none()) {
            return;
        }
        self.set_order(index, Some(typed.order));
    }

    /// What is wrong with a typed order.
    #[must_use]
    pub fn typed_order_problems(&self, text: &str) -> OrderProblems {
        let Some(lyrics) = self.lyrics() else {
            return OrderProblems::default();
        };
        let tag = |section: &Section| opal_model::order_tag(&lyrics.sections, section);
        let valid = lyrics.sections.iter().map(tag).collect();
        if text.trim().is_empty() {
            return OrderProblems {
                empty: !lyrics.sections.is_empty(),
                valid,
                ..OrderProblems::default()
            };
        }
        let typed = opal_model::parse_order(&lyrics.sections, text);
        let unused = lyrics
            .sections
            .iter()
            .filter(|section| !typed.order.contains(&section.id))
            .map(tag)
            .collect();
        OrderProblems {
            unknown: typed.unknown,
            unused,
            empty: false,
            valid,
        }
    }

    /// Changes the words of sheet `of` to `text`.
    pub fn set_sheet(&mut self, of: &SheetOf, text: &str, names: &Names) {
        if self.read_only || self.lyrics().is_none() {
            return;
        }
        let blocks = self.blocks(of, names, text);
        let view = self.chord_view;
        match of {
            SheetOf::Words => self.set_words(&blocks, names),
            SheetOf::Arrangement(index) => {
                let index = *index;
                let sections = self.sheet_sections(of);
                for (section, block) in Self::match_blocks(&sections, &blocks, names) {
                    let Some(block) = block else { continue };
                    let original: Vec<String> = section
                        .slides
                        .iter()
                        .map(|s| lines::slide_text_in(s, self.chord_view))
                        .collect();
                    if block.slides == original {
                        self.set_override(index, &section.id, false);
                    } else {
                        let before = self.sheet_slides(of, &section).unwrap_or_default();
                        let slides = retype_slides(&before, &block.slides, view);
                        self.change_variation(index, |variation| {
                            variation
                                .overrides
                                .entry(section.id.clone())
                                .or_default()
                                .slides = slides;
                        });
                    }
                }
            }
            SheetOf::Translation(language) => {
                let sections = self.sheet_sections(of);
                for (section, block) in Self::match_blocks(&sections, &blocks, names) {
                    let Some(block) = block else { continue };
                    let before = self.sheet_slides(of, &section).unwrap_or_default();
                    let slides = retype_slides(&before, &block.slides, view);
                    let language = language.clone();
                    self.change_lyrics(|lyrics| {
                        let Some(texts) = lyrics.translations.get_mut(&language) else {
                            return;
                        };
                        if slides.is_empty() {
                            texts.remove(&section.id);
                        } else {
                            texts.entry(section.id.clone()).or_default().slides = slides;
                        }
                    });
                }
            }
        }
    }

    /// Pairs each section with the block whose heading names it.
    fn match_blocks<'a>(
        sections: &[Section],
        blocks: &'a [Block],
        names: &Names,
    ) -> Vec<(Section, Option<&'a Block>)> {
        sections
            .iter()
            .map(|section| {
                let heading = Self::heading(section, names);
                let block = blocks.iter().find(|block| {
                    block
                        .heading
                        .as_deref()
                        .is_some_and(|h| h.eq_ignore_ascii_case(&heading))
                });
                (section.clone(), block)
            })
            .collect()
    }

    /// The words sheet: one section per block, keeping each section's id
    /// where its heading (or, failing that, its place) says it is the same
    /// section.
    #[allow(
        clippy::too_many_lines,
        clippy::single_match_else,
        reason = "matching old sections to blocks, then building each, reads best in one place"
    )]
    fn set_words(&mut self, blocks: &[Block], names: &Names) {
        let view = self.chord_view;
        let Some(lyrics) = self.lyrics() else { return };
        let old = lyrics.sections.clone();
        let old_headings: Vec<String> = old
            .iter()
            .map(|section| Self::heading(section, names).to_lowercase())
            .collect();
        let block_headings: Vec<Option<String>> = blocks
            .iter()
            .map(|block| block.heading.as_ref().map(|h| h.to_lowercase()))
            .collect();
        let mut used = vec![false; old.len()];
        let mut chosen: Vec<Option<usize>> = Vec::with_capacity(blocks.len());
        for (k, heading) in block_headings.iter().enumerate() {
            let by_heading = heading.as_ref().and_then(|heading| {
                let matching = |i: &usize| !used[*i] && &old_headings[*i] == heading;
                (k < old.len() && matching(&k))
                    .then_some(k)
                    .or_else(|| (0..old.len()).find(matching))
            });
            // A heading typed over another: the same section, renamed,
            // unless its old heading is still in the sheet further on.
            let by_place = || {
                (k < old.len()
                    && !used[k]
                    && !block_headings[k..]
                        .iter()
                        .any(|h| h.as_ref() == Some(&old_headings[k])))
                .then_some(k)
            };
            let pick = by_heading.or_else(by_place);
            if let Some(i) = pick {
                used[i] = true;
            }
            chosen.push(pick);
        }

        let mut taken: Vec<SectionId> = chosen
            .iter()
            .flatten()
            .map(|i| old[*i].id.clone())
            .collect();
        let mut sections = Vec::with_capacity(blocks.len());
        for (block, pick) in blocks.iter().zip(&chosen) {
            let section = if let Some(i) = pick {
                let mut section = old[*i].clone();
                if let Some(heading) = &block.heading
                    && !heading.eq_ignore_ascii_case(&Self::heading(&section, names))
                {
                    if let Some(section_type) = names.type_of(heading) {
                        section.section_type = SectionType::from(section_type);
                    }
                    section.label = label_for(heading, &section, names);
                }
                section.slides = retype_slides(&section.slides, &block.slides, view);
                section
            } else {
                let lower = block.heading.as_ref().map(|h| h.to_lowercase());
                let retired = self
                    .retired
                    .iter()
                    .find(|(h, section)| Some(h) == lower.as_ref() && !taken.contains(&section.id))
                    .map(|(_, section)| section.clone());
                if let Some(mut section) = retired {
                    // The section that was here before, back again.
                    taken.push(section.id.clone());
                    section.slides = retype_slides(&section.slides, &block.slides, view);
                    section
                } else {
                    let section_type = SectionType::from(
                        block
                            .heading
                            .as_deref()
                            .and_then(|h| names.type_of(h))
                            .unwrap_or("verse"),
                    );
                    let id = free_section_id_among(&taken, &section_type);
                    taken.push(id.clone());
                    let mut section = Section {
                        id,
                        section_type,
                        label: None,
                        slides: retype_slides(&[], &block.slides, view),
                        extra: opal_model::Extra::new(),
                    };
                    if let Some(heading) = &block.heading {
                        section.label = label_for(heading, &section, names);
                    }
                    section
                }
            };
            sections.push(section);
        }
        for (i, section) in old.iter().enumerate() {
            if !used[i] {
                self.retired.retain(|(_, retired)| retired.id != section.id);
                self.retired
                    .push((old_headings[i].clone(), section.clone()));
            }
        }
        if sections != old {
            self.change_lyrics(|lyrics| lyrics.sections = sections);
        }
    }

    /// Formats the selection between byte offsets `anchor` and `cursor` of
    /// sheet `of`, whose text is `text`.
    pub fn format_sheet(
        &mut self,
        of: &SheetOf,
        text: &str,
        anchor: usize,
        cursor: usize,
        change: &FormatChange,
        names: &Names,
    ) {
        let blocks = self.blocks(of, names, text);
        let sections = self.sheet_sections(of);
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        let mut targets = Vec::new();
        for (b, block) in blocks.iter().enumerate() {
            for (s, (from, to)) in block.spans.iter().enumerate() {
                let range = if start == end {
                    (*from..=*to)
                        .contains(&start)
                        .then(|| (start - from, start - from))
                } else if end > *from && start < *to {
                    Some((start.max(*from) - from, end.min(*to) - from))
                } else {
                    None
                };
                if let Some(range) = range {
                    targets.push((b, s, range));
                }
            }
        }
        for (b, s, (a, z)) in targets {
            let slides_of = match of {
                SheetOf::Words => SlidesOf::Section(b),
                SheetOf::Arrangement(variation) => {
                    let Some(section) = Self::block_section(&sections, &blocks[b], names) else {
                        continue;
                    };
                    self.set_override(*variation, &section, true);
                    SlidesOf::Override {
                        variation: *variation,
                        section,
                    }
                }
                SheetOf::Translation(language) => {
                    let Some(section) = Self::block_section(&sections, &blocks[b], names) else {
                        continue;
                    };
                    SlidesOf::Translation {
                        language: language.clone(),
                        section,
                    }
                }
            };
            self.format_slide(&slides_of, s, a, z, change);
        }
    }

    fn block_section(sections: &[Section], block: &Block, names: &Names) -> Option<SectionId> {
        let heading = block.heading.as_deref()?;
        sections
            .iter()
            .find(|section| Self::heading(section, names).eq_ignore_ascii_case(heading))
            .map(|section| section.id.clone())
    }

    /// The position of the section the words sheet's byte `offset` is in.
    #[must_use]
    pub fn section_at(&self, text: &str, offset: usize, names: &Names) -> Option<usize> {
        let of = SheetOf::Words;
        let blocks = self.blocks(&of, names, text);
        sheet::block_at(text, &blocks, offset, &|line| {
            self.is_heading(&of, names, line)
        })
    }

    /// Where sheet `of`'s `text` has formatting, in bytes of `text`: each
    /// slide's formatted stretches ([`lines::formatted_in`]), for slides
    /// whose text is the draft's. A slide typed but not yet in the draft
    /// shows none.
    #[must_use]
    pub fn sheet_formatting(
        &self,
        of: &SheetOf,
        names: &Names,
        text: &str,
    ) -> Vec<lines::Formatted> {
        let blocks = self.blocks(of, names, text);
        let sections = self.sheet_sections(of);
        let mut out = Vec::new();
        for (b, block) in blocks.iter().enumerate() {
            let section = match of {
                SheetOf::Words => sections.get(b).cloned(),
                SheetOf::Arrangement(_) | SheetOf::Translation(_) => {
                    Self::block_section(&sections, block, names)
                        .and_then(|id| sections.iter().find(|s| s.id == id).cloned())
                }
            };
            let Some(section) = section else { continue };
            let slides = self.sheet_slides(of, &section).unwrap_or_default();
            let shown = slides.iter().filter_map(|slide| {
                let written = lines::slide_text_in(slide, self.chord_view);
                (!written.trim().is_empty()).then_some((slide, written))
            });
            for ((slide, written), (typed, span)) in
                shown.zip(block.slides.iter().zip(&block.spans))
            {
                if &written != typed {
                    continue;
                }
                out.extend(
                    lines::formatted_in(slide, self.chord_view)
                        .into_iter()
                        .map(|f| lines::Formatted {
                            range: f.range.start + span.0..f.range.end + span.0,
                            ..f
                        }),
                );
            }
        }
        out
    }

    /// Whether slide text has formatting anywhere in sheet `of`.
    #[must_use]
    pub fn sheet_is_formatted(&self, of: &SheetOf) -> bool {
        self.sheet_sections(of).iter().any(|section| {
            self.sheet_slides(of, section)
                .unwrap_or_default()
                .iter()
                .any(|slide| lines::is_formatted(slide))
        })
    }
}

/// A heading as a label: none when it is what the section would be called
/// anyway.
fn label_for(heading: &str, section: &Section, names: &Names) -> Option<String> {
    let default = sheet::default_heading(names, section.section_type.as_str(), section.id.as_str());
    (heading != default).then(|| heading.to_owned())
}

/// Slides for `texts`, keeping the lines (and their formatting) of `before`:
/// a slide with the same text as one before is kept whole, and others take
/// the formatting of the slide that was in their place.
fn retype_slides(before: &[Slide], texts: &[String], view: lines::ChordView) -> Vec<Slide> {
    let before_texts: Vec<String> = before
        .iter()
        .map(|s| lines::slide_text_in(s, view))
        .collect();
    let mut used = vec![false; before.len()];
    texts
        .iter()
        .enumerate()
        .map(|(j, text)| {
            let same = (j < before.len() && !used[j] && &before_texts[j] == text)
                .then_some(j)
                .or_else(|| (0..before.len()).find(|i| !used[*i] && &before_texts[*i] == text));
            if let Some(i) = same {
                used[i] = true;
                return before[i].clone();
            }
            match before.get(j) {
                Some(old) if !used[j] => lines::apply_text_in(old, text, view),
                _ if view == lines::ChordView::default() => text
                    .split('\n')
                    .map(|line| Line::Text(line.to_owned()))
                    .collect(),
                // Typed chords are read in the view's notation.
                _ => lines::apply_text_in(&[], text, view),
            }
        })
        .collect()
}

/// A free id for a new section of `section_type`, given the ids taken.
fn free_section_id_among(taken: &[SectionId], section_type: &SectionType) -> SectionId {
    let lyrics = opal_model::LyricContent {
        sections: taken
            .iter()
            .map(|id| Section {
                id: id.clone(),
                section_type: SectionType::Other,
                label: None,
                slides: Vec::new(),
                extra: opal_model::Extra::new(),
            })
            .collect(),
        ..opal_model::LyricContent::default()
    };
    free_section_id(&lyrics, section_type)
}

/// A new item's id, for tests and new drafts.
#[must_use]
pub fn new_id() -> ItemId {
    ItemId::generate()
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn check_name(name: &str) -> Result<(), NameProblem> {
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(NameProblem::Characters);
    }
    Ok(())
}

fn move_in<T>(items: &mut [T], index: usize, by: isize) {
    let Some(target) = index.checked_add_signed(by) else {
        return;
    };
    if index < items.len() && target < items.len() {
        items.swap(index, target);
    }
}

/// `stem`, or `stem-2`, `stem-3`… whichever is not in `taken`.
fn free_id(stem: &str, taken: &[&str]) -> String {
    (1..=taken.len() + 1)
        .map(|n| {
            if n == 1 {
                stem.to_owned()
            } else {
                format!("{stem}-{n}")
            }
        })
        .find(|id| !taken.contains(&id.as_str()))
        .unwrap_or_else(|| stem.to_owned())
}

/// The next free id for a section of `section_type`: `v1`, `v2`… for
/// verses, `c`, `c2`… for choruses, and so on.
fn free_section_id(lyrics: &opal_model::LyricContent, section_type: &SectionType) -> SectionId {
    let stem = match section_type.as_str() {
        "verse" => "v",
        "chorus" => "c",
        "pre-chorus" => "p",
        "bridge" => "b",
        "intro" => "i",
        "ending" => "e",
        "tag" => "t",
        "instrumental" => "inst",
        _ => "s",
    };
    let taken = |id: &str| lyrics.sections.iter().any(|s| s.id.as_str() == id);
    // Verses are numbered from 1 (v1, v2…); the rest start bare (c, c2…).
    let numbered = stem == "v" || stem == "s";
    // One more than there are sections is always free.
    (1..=lyrics.sections.len() + 1)
        .map(|n| match n {
            1 if !numbered => stem.to_owned(),
            n => format!("{stem}{n}"),
        })
        .find(|id| !taken(id))
        .map_or_else(|| SectionId::new(stem), SectionId::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> LibraryManifest {
        serde_json::from_value(json!({
            "format": "opal-library", "version": 1,
            "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a00", "name": "Test",
            "fields": [{"key": "org.church:campus", "label": "Campus", "type": "choice", "choices": ["North"]}]
        }))
        .unwrap()
    }

    fn amazing_grace() -> Draft {
        let file: Value = serde_json::from_str(include_str!(
            "../../../../schemas/examples/amazing-grace.opal"
        ))
        .unwrap();
        Draft::load(&file, false, manifest()).unwrap()
    }

    #[test]
    fn a_loaded_draft_has_no_changes() {
        let draft = amazing_grace();
        assert!(!draft.has_changes());
        assert!(!draft.can_save());
        assert!(!draft.has_errors(), "{:?}", draft.issues());
    }

    #[test]
    fn renaming_a_section_follows_it_everywhere() {
        let mut draft = amazing_grace();
        let lyrics = draft.item().body.lyrics().unwrap();
        let index = lyrics
            .sections
            .iter()
            .position(|s| s.id.as_str() == "v1")
            .unwrap();
        assert_eq!(draft.rename_section(index, "v2"), Err(NameProblem::Taken));
        assert_eq!(
            draft.rename_section(index, "v 1"),
            Err(NameProblem::Characters)
        );
        assert_eq!(draft.rename_section(index, " "), Err(NameProblem::Empty));
        draft.rename_section(index, "verse-1").unwrap();
        let lyrics = draft.item().body.lyrics().unwrap();
        assert!(
            lyrics.variations[0]
                .order
                .as_ref()
                .unwrap()
                .iter()
                .any(|s| s.as_str() == "verse-1")
        );
        assert!(
            lyrics
                .translations
                .values()
                .all(|t| !t.contains_key(&SectionId::new("v1")))
        );
        assert!(!draft.has_errors(), "{:?}", draft.issues());
        assert!(draft.can_save());
    }

    #[test]
    fn removing_a_section_removes_its_mentions() {
        let mut draft = amazing_grace();
        let lyrics = draft.item().body.lyrics().unwrap();
        let index = lyrics
            .sections
            .iter()
            .position(|s| s.id.as_str() == "v1")
            .unwrap();
        draft.remove_section(index);
        assert!(!draft.has_errors(), "{:?}", draft.issues());
    }

    #[test]
    fn new_sections_get_free_ids() {
        let mut draft = amazing_grace();
        let at = draft.add_section(SectionType::Chorus, None).unwrap();
        let id = draft.item().body.lyrics().unwrap().sections[at].id.clone();
        assert_eq!(id.as_str(), "c");
        let at = draft.add_section(SectionType::Chorus, None).unwrap();
        let id = draft.item().body.lyrics().unwrap().sections[at].id.clone();
        assert_eq!(id.as_str(), "c2");
        let at = draft.add_section(SectionType::Verse, None).unwrap();
        let id = draft.item().body.lyrics().unwrap().sections[at].id.clone();
        assert_eq!(id.as_str(), "v3");
        let at = draft.add_section(SectionType::Bridge, Some(0)).unwrap();
        assert_eq!(at, 1);
        assert_eq!(
            draft.item().body.lyrics().unwrap().sections[1].id.as_str(),
            "b"
        );
    }

    #[test]
    fn slides_overrides_and_translations() {
        let mut draft = amazing_grace();
        draft.set_slide_text(&SlidesOf::Section(0), 0, "New [G]words\nSecond line");
        assert_eq!(
            draft.slides(&SlidesOf::Section(0)).unwrap()[0],
            vec![
                Line::Text("New [G]words".into()),
                Line::Text("Second line".into())
            ]
        );
        draft.add_slide(&SlidesOf::Section(0), Some(0));
        assert_eq!(
            draft.slides(&SlidesOf::Section(0)).unwrap()[1],
            vec![Line::Text(String::new())]
        );
        draft.remove_slide(&SlidesOf::Section(0), 1);

        let v1 = SectionId::new("v1");
        draft.set_override(0, &v1, true);
        let of = SlidesOf::Override {
            variation: 0,
            section: v1.clone(),
        };
        assert!(draft.slides(&of).is_some());
        draft.set_override(0, &v1, false);
        assert!(draft.slides(&of).is_none());

        assert_eq!(draft.add_translation("ES"), Err(NameProblem::Taken));
        draft.add_translation("fr").unwrap();
        let fr = LanguageTag::new("fr");
        draft.set_translated(&fr, &v1, true);
        let of = SlidesOf::Translation {
            language: fr.clone(),
            section: v1,
        };
        draft.set_slide_text(&of, 0, "Grâce infinie");
        assert!(draft.slides(&of).is_some());
        draft.set_variation_languages(0, vec![fr.clone()]);
        draft.remove_translation(&fr);
        assert_eq!(
            draft.item().body.lyrics().unwrap().variations[0].languages,
            [] as [opal_model::LanguageTag; 0]
        );
        assert!(!draft.has_errors(), "{:?}", draft.issues());
    }

    #[test]
    fn sections_go_in_at_a_place() {
        let mut draft = amazing_grace();
        let at = draft.add_variation("Short").unwrap();
        let before = draft.order(at);
        assert!(before.len() >= 2, "{before:?}");
        draft.insert_in_order(at, 1, before[0].clone());
        let order = draft.order(at);
        assert_eq!(order[1], before[0]);
        assert_eq!(order.len(), before.len() + 1);
        // Past the end goes at the end.
        draft.insert_in_order(at, 99, before[1].clone());
        assert_eq!(draft.order(at).last(), Some(&before[1]));
        let id = draft.add_words_at(at, 0, SectionType::Tag).unwrap();
        assert_eq!(draft.order(at)[0], id);
        // No other arrangement gets the new words.
        assert!(!draft.order(0).contains(&id));
    }

    #[test]
    fn variations() {
        let mut draft = amazing_grace();
        let count = draft.item().body.lyrics().unwrap().variations.len();
        let at = draft.add_variation("Communion").unwrap();
        assert_eq!(at, count);
        let copy = draft.duplicate_variation(at, "Communion (short)").unwrap();
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_ne!(lyrics.variations[at].id, lyrics.variations[copy].id);
        draft.remove_from_order(copy, 0);
        draft.push_to_order(copy, SectionId::new("v2"));
        draft.move_variation(copy, -1);
        draft.set_variation_key(0, Some("H".into()));
        assert!(draft.has_errors());
        assert!(!draft.can_save());
        draft.set_variation_key(0, Some("A".into()));
        assert!(!draft.has_errors(), "{:?}", draft.issues());
        assert_eq!(draft.rename_variation(0, "short"), Err(NameProblem::Taken));
    }

    #[test]
    fn new_words_join_one_arrangement_only() {
        let mut draft = amazing_grace();
        let at = draft.add_variation("Evening").unwrap();
        draft.set_order(0, None);
        let id = draft.add_words_for(at, SectionType::Tag).unwrap();
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_eq!(lyrics.sections.last().unwrap().id, id);
        assert_eq!(draft.order(at).last(), Some(&id));
        // The default showed every section; it keeps the ones it had.
        assert!(!draft.order(0).contains(&id));
        assert!(!draft.has_errors(), "{:?}", draft.issues());

        let tag = SlidesOf::Section(lyrics.sections.len() - 1);
        draft.set_slides_text(&tag, "Amazing grace\nfor me\n\n\nAmazing grace");
        assert_eq!(draft.slides(&tag).unwrap().len(), 2);
        assert_eq!(
            draft.slides_text(&tag),
            "Amazing grace\nfor me\n\nAmazing grace"
        );
        draft.set_slides_text(&tag, "");
        assert_eq!(draft.slides(&tag).unwrap().len(), 1);
    }

    #[test]
    fn translations_are_typed_slide_by_slide() {
        let mut draft = amazing_grace();
        let mi = LanguageTag::new("mi");
        draft.add_translation("mi").unwrap();
        let section = draft.item().body.lyrics().unwrap().sections[0].id.clone();
        let of = SlidesOf::Translation {
            language: mi.clone(),
            section: section.clone(),
        };
        // The second slide first: the first waits, empty.
        draft.set_translated_slide(&mi, &section, 1, "fui ciego, hoy veo yo");
        let slides = draft.slides(&of).unwrap();
        assert_eq!(slides.len(), 2);
        assert_eq!(lines::slide_text(&slides[0]), "");
        assert_eq!(lines::slide_text(&slides[1]), "fui ciego, hoy veo yo");
        assert!(!draft.has_errors(), "{:?}", draft.issues());
        // Emptied, the section has no translation again.
        draft.set_translated_slide(&mi, &section, 1, "  ");
        assert!(draft.slides(&of).is_none());

        // Moving it to another language takes the arrangements with it.
        draft.set_variation_languages(0, vec![mi.clone()]);
        let sm = LanguageTag::new("sm");
        draft.change_translation_language(&mi, &sm).unwrap();
        let lyrics = draft.item().body.lyrics().unwrap();
        assert!(lyrics.translations.contains_key(&sm));
        assert_eq!(lyrics.variations[0].languages, vec![sm.clone()]);
        draft.add_translation("to").unwrap();
        assert_eq!(
            draft.change_translation_language(&sm, &LanguageTag::new("TO")),
            Err(NameProblem::Taken)
        );
    }

    #[test]
    fn read_only_drafts_do_not_change() {
        let file: Value = serde_json::from_str(include_str!(
            "../../../../schemas/examples/amazing-grace.opal"
        ))
        .unwrap();
        let mut draft = Draft::load(&file, true, manifest()).unwrap();
        draft.set_title("Changed");
        assert!(!draft.has_changes());
        assert!(!draft.can_save());
    }

    #[test]
    fn metadata_is_checked_against_the_library_fields() {
        let mut draft = amazing_grace();
        draft.set_metadata("org.church:campus", Some(json!(3)));
        assert!(draft.has_errors());
        draft.set_metadata("org.church:campus", Some(json!("North")));
        assert!(!draft.has_errors(), "{:?}", draft.issues());
        draft.set_metadata("org.church:campus", None);
        assert!(
            !draft
                .item()
                .metadata
                .contains_key(&MetadataKey::new("org.church:campus"))
        );
    }

    fn names() -> Names {
        Names {
            types: vec![
                ("verse".into(), "Verse".into()),
                ("chorus".into(), "Chorus".into()),
                ("bridge".into(), "Bridge".into()),
            ],
        }
    }

    const SHEET: &str = "Verse 1\nAmazing [G]grace, how [C]sweet the [G]sound\nThat saved a wretch like [D]me\n\nI once was lost, but now am found\nWas blind, but [D]now I see\n\nVerse 2\n'Twas [G]grace that taught my [C]heart to [G]fear\nAnd grace my fears re[D]lieved";

    #[test]
    fn chords_hidden_in_the_sheet_are_kept() {
        let mut draft = amazing_grace();
        draft.set_chord_view(lines::ChordView {
            hidden: true,
            notation: opal_model::Notation::English,
        });
        let sheet = draft.sheet(&SheetOf::Words, &names());
        assert!(!sheet.contains('['), "{sheet}");
        assert!(sheet.contains("Amazing grace, how sweet the sound"));
        // A line changed, a line added, a section added.
        let typed = sheet
            .replace("Amazing grace, how sweet", "Amazing grace! How sweet")
            .replace(
                "Was blind, but now I see",
                "Was blind, but now I see\nRejoice",
            )
            + "\n\nChorus\nNew words";
        draft.set_sheet(&SheetOf::Words, &typed, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_eq!(
            lyrics.sections[0].slides[0][0],
            Line::Text("Amazing [G]grace! How [C]sweet the [G]sound".into())
        );
        let chords: Vec<&str> = lyrics.sections[..2]
            .iter()
            .flat_map(|s| s.slides.iter().flatten())
            .flat_map(Line::chords)
            .collect();
        assert_eq!(chords, ["G", "C", "G", "D", "D", "G", "C", "G", "D"]);
        assert_eq!(lyrics.sections.len(), 3);
        // Shown again, the chords are where they were.
        draft.set_chord_view(lines::ChordView::default());
        assert!(
            draft
                .sheet(&SheetOf::Words, &names())
                .contains("Was blind, but [D]now I see\nRejoice")
        );
    }

    #[test]
    fn transposing_the_song_or_an_arrangement() {
        let mut draft = amazing_grace();
        assert!(draft.has_chords());
        assert_eq!(draft.transpose(1).unwrap().to_string(), "Ab");
        let Body::Song { core, .. } = &draft.item().body else {
            panic!("a song")
        };
        assert_eq!(core.key.as_deref(), Some("Ab"));
        let sheet = draft.sheet(&SheetOf::Words, &names());
        assert!(sheet.contains("Amazing [Ab]grace, how [Db]sweet the [Ab]sound"));
        assert!(sheet.contains("like [Eb]me"));
        // The short arrangement's own words move too; the youth band's key
        // stays A.
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_eq!(
            lyrics.variations[2].overrides[&SectionId::new("v1")].slides[0][1],
            Line::Text("That saved a [Eb]soul like me".into())
        );
        assert_eq!(lyrics.variations[1].key.as_deref(), Some("A"));
        assert_eq!(draft.transpose_variation(1, -1).unwrap().to_string(), "Ab");
        // Back to the song's own key: the arrangement sets none.
        assert_eq!(draft.item().body.lyrics().unwrap().variations[1].key, None);
        assert_eq!(draft.transpose_variation(0, 2).unwrap().to_string(), "Bb");
        assert!(!draft.has_errors(), "{:?}", draft.issues());
        // German names in the sheet.
        draft.set_chord_view(lines::ChordView {
            hidden: false,
            notation: opal_model::Notation::German,
        });
        draft.transpose(3).unwrap();
        assert!(
            draft
                .sheet(&SheetOf::Words, &names())
                .contains("Amazing [H]grace, how [E]sweet the [H]sound")
        );
    }

    #[test]
    fn a_typed_order_sets_the_default_arrangement() {
        let mut draft = amazing_grace();
        assert_eq!(draft.typed_order(0), "V1 V2");
        draft.set_typed_order(0, "v2 V1 v2", "Default");
        assert_eq!(draft.typed_order(0), "V2 V1 V2");
        // A tag that names no section leaves the order as it was.
        draft.set_typed_order(0, "v1 X7", "Default");
        assert_eq!(draft.typed_order(0), "V2 V1 V2");
        let problems = draft.typed_order_problems("v2 x7");
        assert_eq!(problems.unknown, vec!["x7".to_owned()]);
        assert_eq!(problems.unused, vec!["V1".to_owned()]);
        assert_eq!(problems.valid, vec!["V1".to_owned(), "V2".to_owned()]);
        assert!(!problems.empty);
        let fine = draft.typed_order_problems("V1 V2");
        assert!(fine.unknown.is_empty() && fine.unused.is_empty() && !fine.empty);
        // Nothing typed: every section once, in order, which is said.
        assert!(draft.typed_order_problems(" ").empty);
        draft.set_typed_order(0, " ", "Default");
        assert_eq!(draft.typed_order(0), "");
        assert!(!draft.has_errors(), "{:?}", draft.issues());

        // A song without arrangements gets a default one.
        draft.change_lyrics(|lyrics| lyrics.variations.clear());
        draft.set_typed_order(0, "V2 V1", "Default");
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_eq!(lyrics.variations.len(), 1);
        assert_eq!(lyrics.variations[0].name, "Default");
        assert_eq!(draft.typed_order(0), "V2 V1");

        // Any arrangement's order can be typed.
        let second = draft.add_variation("Short").unwrap();
        draft.set_typed_order(second, "V1", "Default");
        assert_eq!(draft.typed_order(second), "V1");
        assert_eq!(draft.typed_order(0), "V2 V1");
    }

    #[test]
    fn names_are_added_to_lists_once() {
        let mut draft = amazing_grace();
        let before = draft.list_names(SongList::Authors).len();
        assert!(draft.add_to_list(
            SongList::Authors,
            " Anne Example ",
            Some(AuthorRole::Music),
            ""
        ));
        assert!(!draft.add_to_list(SongList::Authors, "anne example", None, ""));
        let core = draft.item().body.song_core().unwrap();
        assert_eq!(core.authors.len(), before + 1);
        assert_eq!(core.authors[before].name, "Anne Example");
        assert_eq!(core.authors[before].role, Some(AuthorRole::Music));
        draft.set_author_role(before, Some(AuthorRole::Words));
        assert_eq!(
            draft.item().body.song_core().unwrap().authors[before].role,
            Some(AuthorRole::Words)
        );

        assert!(draft.add_to_list(SongList::Songbooks, "Test Hymnal", None, "12"));
        draft.set_songbook_entry(0, " ");
        assert!(draft.add_to_list(SongList::Topics, "Testing topic", None, ""));
        assert!(draft.add_to_list(SongList::AlternativeTitles, "Other Name", None, ""));
        assert!(!draft.add_to_list(SongList::AlternativeTitles, "OTHER NAME", None, ""));
        assert!(!draft.add_to_list(SongList::Topics, "  ", None, ""));
        let titles = draft.list_names(SongList::AlternativeTitles);
        assert_eq!(titles.last().map(String::as_str), Some("Other Name"));
        draft.remove_from_list(SongList::AlternativeTitles, titles.len() - 1);
        assert!(
            !draft
                .list_names(SongList::AlternativeTitles)
                .contains(&"Other Name".to_owned())
        );
        assert!(!draft.has_errors(), "{:?}", draft.issues());
    }

    #[test]
    fn choosing_a_theme_keeps_the_items_changes() {
        let mut draft = amazing_grace();
        let theme = ItemId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7d01").unwrap();
        draft.set_theme(Some(theme));
        assert_eq!(
            draft.item().theme.as_ref().and_then(|t| t.theme),
            Some(theme)
        );
        draft.change(|item| {
            if let Some(own) = &mut item.theme {
                own.overrides.footer = Some(false);
            }
        });
        draft.set_theme(None);
        let own = draft.item().theme.as_ref().expect("changes kept");
        assert_eq!(own.theme, None);
        assert_eq!(own.overrides.footer, Some(false));
        draft.change(|item| item.theme.as_mut().unwrap().overrides.footer = None);
        draft.set_theme(None);
        assert!(draft.item().theme.is_none(), "nothing left to keep");
    }

    #[test]
    fn slide_looks_change_and_go_back() {
        use opal_model::theme::item_edit::Scope;
        let mut draft = amazing_grace();
        let before = draft.look();
        let section = draft.item().body.lyrics().unwrap().sections[0].id.clone();
        let slide = Scope::Slide { section, index: 0 };
        draft
            .change_look(&slide, &serde_json::json!({"footer": false}))
            .unwrap();
        assert!(draft.has_changes());
        let after = draft.look();
        assert_ne!(after, before);
        // Undo puts the look back, and redo makes it again.
        draft.restore_look(before.clone());
        assert!(!draft.has_changes());
        draft.restore_look(after.clone());
        assert_eq!(draft.look(), after);
        draft.reset_look(&Scope::Item);
        assert_eq!(draft.look(), before);
        assert!(
            draft
                .change_look(&slide, &serde_json::json!({"sections": {}}))
                .is_err()
        );
    }

    #[test]
    fn the_words_sheet_round_trips() {
        let mut draft = amazing_grace();
        let text = draft.sheet(&SheetOf::Words, &names());
        assert_eq!(text, SHEET);
        draft.set_sheet(&SheetOf::Words, &text, &names());
        assert!(!draft.has_changes(), "{}", draft.to_text());
    }

    #[test]
    fn the_sheet_says_where_its_formatting_is() {
        let mut draft = amazing_grace();
        let text = draft.sheet(&SheetOf::Words, &names());
        let found = draft.sheet_formatting(&SheetOf::Words, &names(), &text);
        let shown: Vec<&str> = found.iter().map(|f| &text[f.range.clone()]).collect();
        assert_eq!(shown, ["now", " I see"]);
        assert!(found[0].style.is_some());
        assert_eq!(found[1].marks.i, Some(true));
        // A line typed above moves it along; a slide being retyped shows
        // none until the draft has it.
        let typed = text.replacen("Verse 1\n", "Verse 1\nA new first line\n", 1);
        draft.set_sheet(&SheetOf::Words, &typed, &names());
        let found = draft.sheet_formatting(&SheetOf::Words, &names(), &typed);
        assert_eq!(&typed[found[0].range.clone()], "now");
        let unsaved = typed.replace("I once", "We once");
        assert_eq!(
            draft.sheet_formatting(&SheetOf::Words, &names(), &unsaved),
            []
        );
    }

    #[test]
    fn typing_a_new_section_keeps_the_others() {
        let mut draft = amazing_grace();
        let text = SHEET.replace(
            "\n\nVerse 2",
            "\n\nChorus\nHow precious did that grace appear\n\nVerse 2",
        );
        draft.set_sheet(&SheetOf::Words, &text, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        let ids: Vec<&str> = lyrics.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["v1", "c", "v2"]);
        assert_eq!(
            lyrics.sections[1].label, None,
            "the heading is the chorus's own name"
        );
        assert_eq!(lyrics.sections[1].section_type.as_str(), "chorus");
        // The formatted line in verse 1 is untouched.
        assert!(matches!(lyrics.sections[0].slides[1][1], Line::Runs(_)));
        assert!(!draft.has_errors(), "{:?}", draft.issues());
    }

    #[test]
    fn renaming_a_heading_keeps_the_section() {
        let mut draft = amazing_grace();
        let text = SHEET.replace("Verse 2", "Chorus");
        draft.set_sheet(&SheetOf::Words, &text, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        assert_eq!(lyrics.sections[1].id.as_str(), "v2");
        assert_eq!(lyrics.sections[1].section_type.as_str(), "chorus");
        assert_eq!(lyrics.sections[1].label.as_deref(), Some("Chorus"));
        // A line that isn't a heading is just words.
        let text = SHEET.replace("Verse 2", "Last verse");
        let mut draft = amazing_grace();
        draft.set_sheet(&SheetOf::Words, &text, &names());
        assert_eq!(draft.item().body.lyrics().unwrap().sections.len(), 1);
    }

    #[test]
    fn a_heading_typed_away_and_back_is_the_same_section() {
        let mut draft = amazing_grace();
        let merged = SHEET.replace("\n\nVerse 2\n", "\n\n");
        draft.set_sheet(&SheetOf::Words, &merged, &names());
        assert_eq!(draft.item().body.lyrics().unwrap().sections.len(), 1);
        assert!(draft.has_errors(), "arrangements still name v2");
        draft.set_sheet(&SheetOf::Words, SHEET, &names());
        assert!(!draft.has_changes(), "{}", draft.to_text());
    }

    #[test]
    fn typing_keeps_formatting() {
        let mut draft = amazing_grace();
        let text = SHEET.replace(
            "Was blind, but [D]now I see",
            "Was blind, but [D]now I truly see",
        );
        draft.set_sheet(&SheetOf::Words, &text, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        let Line::Runs(runs) = &lyrics.sections[0].slides[1][1] else {
            panic!("still formatted");
        };
        assert_eq!(
            runs.last().unwrap().body,
            opal_model::RunBody::Text(" I truly see".into())
        );
        assert_eq!(runs.last().unwrap().marks.i, Some(true));
    }

    #[test]
    fn arrangement_words_become_overrides() {
        let mut draft = amazing_grace();
        let of = SheetOf::Arrangement(0);
        let text = draft.sheet(&of, &names());
        let changed = text.replace("'Twas [G]grace", "It was [G]grace");
        draft.set_sheet(&of, &changed, &names());
        let v2 = SectionId::new("v2");
        let overridden = |d: &Draft| {
            d.item().body.lyrics().unwrap().variations[0]
                .overrides
                .contains_key(&v2)
        };
        assert!(overridden(&draft));
        assert_eq!(draft.sheet(&of, &names()), changed);
        draft.set_sheet(&of, &text, &names());
        assert!(!overridden(&draft));
    }

    #[test]
    fn translation_sheets() {
        let mut draft = amazing_grace();
        let es = SheetOf::Translation(LanguageTag::new("es"));
        let text = draft.sheet(&es, &names());
        assert!(text.ends_with("Verse 2"), "{text}");
        let more = format!("{text}\nFue la gracia");
        draft.set_sheet(&es, &more, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        assert!(lyrics.translations[&LanguageTag::new("es")].contains_key(&SectionId::new("v2")));
        draft.set_sheet(&es, &text, &names());
        let lyrics = draft.item().body.lyrics().unwrap();
        assert!(!lyrics.translations[&LanguageTag::new("es")].contains_key(&SectionId::new("v2")));
    }

    #[test]
    fn formatting_in_the_sheet() {
        let mut draft = amazing_grace();
        let text = draft.sheet(&SheetOf::Words, &names());
        let start = text.find("Twas").unwrap();
        draft.format_sheet(
            &SheetOf::Words,
            &text,
            start,
            start + 4,
            &FormatChange::Toggle(opal_model::MarkProperty::Bold),
            &names(),
        );
        let lyrics = draft.item().body.lyrics().unwrap();
        let Line::Runs(runs) = &lyrics.sections[1].slides[0][0] else {
            panic!("formatted");
        };
        assert!(
            runs.iter()
                .any(|r| r.body == opal_model::RunBody::Text("Twas".into())
                    && r.marks.b == Some(true))
        );
        // The text is the same, so the sheet is too.
        assert_eq!(draft.sheet(&SheetOf::Words, &names()), text);
        assert_eq!(draft.section_at(&text, start, &names()), Some(1));
    }
}
