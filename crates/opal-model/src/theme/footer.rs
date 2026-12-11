//! The copyright footer: what a `copyright` placeholder shows.
//!
//! The footer is filled in from the item (its title, and a song's authors,
//! copyright and CCLI song number) and the church's CCLI licence number.
//! The licence number is the church's, not the song's, so it is not kept in
//! items, packs or the library: it is a preference on each computer
//! (Opal's settings folder, with the other preferences in M4), passed to
//! layout through [`super::Target::with_ccli_licence`].
//!
//! A `copyright` placeholder shows a template filled in: its own `text`,
//! else the computer's footer template (Settings › Songs,
//! [`Footer::template`]), else Opal's default template in the interface
//! language (the Fluent message [`Footer::TEMPLATE_FLUENT`]), which is an
//! ordinary template written out.
//!
//! Fields go in braces: `{title}`, `{authors}`, `{words}`, `{music}`,
//! `{translation}`, `{copyright}`, `{ccli}` (the song number), `{songbook}`
//! (each songbook and entry, such as `Hymns 103`) and `{licence}` (the
//! church's licence number). A song shows the licence number whenever one
//! is set, whether or not the song has a CCLI number of its own; other
//! items (custom slides, Bible passages, media) never show it.
//! Lines are separated by `\n`, and parts of a line by a separator such as
//! ` · ` or ` | `. A field with nothing to show is left out with its part
//! of the line (its own label and separator), so `CCLI song {ccli} · CCLI
//! licence {licence}` reads `CCLI song 22025` without a licence number and
//! `CCLI licence 123456` without a song number; a line whose every field is
//! empty is left out. `{{` and `}}` are literal
//! braces. Unknown fields are left as written.
//!
//! Only songs and Bible passages fill in a template. Every other item,
//! custom slides above all, shows its own footer text and nothing else:
//! custom slides give theirs in `core.footer`, and show none when they
//! give none, whatever the theme or the computer's template says.

use crate::item::Item;
use crate::song::AuthorRole;

/// What a footer can show about an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Footer {
    /// The item's title.
    pub title: String,
    /// Every author's name, in order, each once.
    pub authors: Vec<String>,
    /// The authors of the words (including words-and-music).
    pub words: Vec<String>,
    /// The authors of the music (including words-and-music).
    pub music: Vec<String>,
    /// The translators.
    pub translation: Vec<String>,
    /// The copyright line, as written.
    pub copyright: Option<String>,
    /// The CCLI song number.
    pub ccli: Option<String>,
    /// The songbooks the song is in, each with its entry (`Hymns 103`).
    pub songbooks: Vec<String>,
    /// The church's CCLI licence number.
    pub licence: Option<String>,
    /// Whether the footer is a song's: only a song shows the licence.
    pub song: bool,
    /// A Bible passage's reference, such as `John 3:16–17`.
    pub passage: Option<String>,
    /// The Bible's name, such as `Berean Standard Bible`.
    pub bible: Option<String>,
    /// The Bible's short name, such as `BSB` (its name when it has none).
    pub abbreviation: Option<String>,
    /// The Bible's attribution line, as the Bible gives it.
    pub attribution: Option<String>,
    /// A Bible passage's reference line, as Settings › Bibles › Reference
    /// writes it (`John 3:16–17 (BSB)`), for a `reference` placeholder.
    pub reference: Option<String>,
    /// The computer's footer template, for `copyright` placeholders without
    /// their own `text`; `None` for Opal's standard footer.
    pub template: Option<String>,
    /// The item's own footer, shown in place of any template: custom
    /// slides' lines (none when they give none). `None` for songs and Bible
    /// passages, which fill in a template.
    pub own: Option<Vec<String>>,
}

/// What a `copyright` placeholder shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FooterText {
    /// Opal's default template ([`Footer::TEMPLATE_FLUENT`]), to be
    /// filled in (with [`Footer::fill`]) in the interface language.
    Default(Box<Footer>),
    /// A template, filled in.
    Template(Vec<String>),
}

/// The Fluent message for the slide-number placeholder ("3 / 7") and its
/// variables.
pub const SLIDE_NUMBER_FLUENT: (&str, &[&str]) = ("theme-slide-number", &["number", "count"]);

/// The Fluent message for a loop's place on a stage display ("3 of 8")
/// and its variables.
pub const LOOP_PLACE_FLUENT: (&str, &[&str]) = ("theme-loop-place", &["number", "count"]);

/// The Fluent messages for the clock placeholder (morning and afternoon)
/// and their variables.
pub const CLOCK_FLUENT: [(&str, &[&str]); 2] =
    [("theme-clock-am", &["time"]), ("theme-clock-pm", &["time"])];

impl Footer {
    /// Opal's default template, a Fluent message (no variables: the fields
    /// are written in braces, as any template's).
    pub const TEMPLATE_FLUENT: &'static str = "theme-footer-template";

    /// Every Fluent message the footer uses, with its variables.
    pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] =
        &[(Self::TEMPLATE_FLUENT, &[])];

    /// The standard footer for Bible passages (Settings › Bibles): the
    /// Bible's attribution line.
    pub const BIBLE_TEMPLATE: &'static str = "{attribution}";

    /// The standard reference line for Bible passages (Settings › Bibles):
    /// the reference, and the Bible's abbreviation.
    pub const BIBLE_REFERENCE_TEMPLATE: &'static str = "{passage} ({abbreviation})";

    /// The fields a Bible footer or reference template can use, in the
    /// order they are offered. A Bible's copyright terms are never one.
    pub const BIBLE_FIELDS: &'static [&'static str] =
        &["passage", "bible", "abbreviation", "attribution"];

    /// The passage marker's field holding the reference template a
    /// computer shows passages with (Settings › Bibles › Reference).
    pub const REFERENCE_TEMPLATE_KEY: &'static str = "referenceTemplate";

    /// What separates the parts of a line, each left out with its part.
    pub const SEPARATORS: &'static [&'static str] = &[" · ", " | ", " • ", " – ", " — ", " / "];

    /// The footer for `item`, with the church's licence number.
    #[must_use]
    pub fn of_item(item: &Item, licence: Option<&str>) -> Self {
        let mut footer = Self {
            title: item.title.trim().to_owned(),
            licence: nonempty(licence),
            ..Self::default()
        };
        if let Some(core) = item.body.song_core() {
            footer.song = true;
            for author in &core.authors {
                let name = author.name.trim();
                if name.is_empty() {
                    continue;
                }
                let add = |list: &mut Vec<String>| {
                    if !list.iter().any(|n| n == name) {
                        list.push(name.to_owned());
                    }
                };
                add(&mut footer.authors);
                match &author.role {
                    Some(AuthorRole::Words) => add(&mut footer.words),
                    Some(AuthorRole::Music) => add(&mut footer.music),
                    Some(AuthorRole::WordsAndMusic) => {
                        add(&mut footer.words);
                        add(&mut footer.music);
                    }
                    Some(AuthorRole::Translation) => add(&mut footer.translation),
                    _ => {}
                }
            }
            footer.copyright = nonempty(core.copyright.as_deref());
            footer.ccli = nonempty(core.ccli.as_deref());
            for book in &core.songbooks {
                let name = book.name.trim();
                if name.is_empty() {
                    continue;
                }
                let line = match book.entry.as_deref().map(str::trim) {
                    Some(entry) if !entry.is_empty() => format!("{name} {entry}"),
                    _ => name.to_owned(),
                };
                if !footer.songbooks.contains(&line) {
                    footer.songbooks.push(line);
                }
            }
        } else if let crate::item::Body::Slides { core, .. } = &item.body {
            // A Bible passage may give a copyright line.
            footer.copyright = nonempty(core.get("copyright").and_then(|c| c.as_str()));
            footer.attribution = nonempty(core.get("attribution").and_then(|c| c.as_str()));
        }
        if !footer.song && !Self::is_passage(item) {
            footer.own = Some(Self::own_lines(item));
        }
        // A Bible passage: its reference and its Bible's names.
        if let Some(marker) = item
            .metadata
            .get(&crate::MetadataKey::new(Self::PASSAGE_KEY))
        {
            let text = |key: &str| nonempty(marker.get(key).and_then(|v| v.as_str()));
            footer.passage = text("reference");
            footer.bible = text("bibleName");
            footer.abbreviation = text("abbreviation").or_else(|| footer.bible.clone());
            let template = text(Self::REFERENCE_TEMPLATE_KEY)
                .unwrap_or_else(|| Self::BIBLE_REFERENCE_TEMPLATE.to_owned());
            footer.reference = nonempty(Some(&footer.fill(&template).join("\n")));
        }
        footer
    }

    /// The metadata key that marks an item as a Bible passage (with its
    /// reference and Bible).
    pub const PASSAGE_KEY: &'static str = "opal:passage";

    /// Whether `item` is a Bible passage.
    #[must_use]
    pub fn is_passage(item: &Item) -> bool {
        item.metadata
            .contains_key(&crate::MetadataKey::new(Self::PASSAGE_KEY))
    }

    fn field(&self, name: &str) -> Field {
        let list = |names: &[String]| (!names.is_empty()).then(|| names.join(", "));
        let value = match name {
            "title" => (!self.title.is_empty()).then(|| self.title.clone()),
            "authors" => list(&self.authors),
            "words" => list(&self.words),
            "music" => list(&self.music),
            "translation" => list(&self.translation),
            "copyright" => self.copyright.clone(),
            "ccli" => self.ccli.clone(),
            "songbook" => list(&self.songbooks),
            // The church's licence goes on every song, with or without a
            // CCLI song number, and on nothing else.
            "licence" => self.licence.clone().filter(|_| self.song),
            "passage" => self.passage.clone(),
            "bible" => self.bible.clone(),
            "abbreviation" => self.abbreviation.clone(),
            "attribution" => self.attribution.clone(),
            _ => return Field::Unknown,
        };
        value.map_or(Field::Empty, Field::Value)
    }

    /// `template` filled in (see the module documentation).
    #[must_use]
    pub fn fill(&self, template: &str) -> Vec<String> {
        template
            .split('\n')
            .filter_map(|line| self.fill_line(line))
            .collect()
    }

    /// One line filled in: each part (between separators) with a field
    /// that has nothing to show left out with its separator, and the line
    /// left out when none of its fields shows.
    fn fill_line(&self, line: &str) -> Option<String> {
        let mut out = String::with_capacity(line.len());
        let mut fields = 0;
        let mut shown = 0;
        for (separator, part) in parts(line) {
            let (text, (had, empty)) = self.fill_part(part);
            fields += had;
            if empty > 0 {
                continue;
            }
            shown += had;
            if !out.is_empty() {
                out.push_str(separator);
            }
            out.push_str(&text);
        }
        (fields == 0 || shown > 0).then_some(out)
    }

    /// One part of a line filled in, with how many fields it has and how
    /// many of them have nothing to show.
    fn fill_part(&self, part: &str) -> (String, (usize, usize)) {
        let mut out = String::with_capacity(part.len());
        let (mut fields, mut empty) = (0, 0);
        let mut rest = part;
        while let Some(at) = rest.find(['{', '}']) {
            out.push_str(&rest[..at]);
            let tail = &rest[at..];
            if tail.starts_with("{{") || tail.starts_with("}}") {
                out.push_str(&tail[..1]);
                rest = &tail[2..];
            } else if let Some(close) = tail.strip_prefix('{').and_then(|t| t.find('}')) {
                let name = &tail[1..=close];
                match self.field(name) {
                    Field::Value(value) => {
                        fields += 1;
                        out.push_str(&value);
                    }
                    Field::Empty => {
                        fields += 1;
                        empty += 1;
                    }
                    Field::Unknown => out.push_str(&tail[..close + 2]),
                }
                rest = &tail[close + 2..];
            } else {
                out.push_str(&tail[..1]);
                rest = &tail[1..];
            }
        }
        out.push_str(rest);
        (out, (fields, empty))
    }

    /// The fields a template can use, in the order they are offered.
    pub const FIELDS: &'static [&'static str] = &[
        "title",
        "authors",
        "words",
        "music",
        "translation",
        "copyright",
        "ccli",
        "songbook",
        "licence",
    ];

    /// The same footer with the computer's footer template (empty or
    /// blank for Opal's standard footer).
    #[must_use]
    pub fn with_template(mut self, template: Option<&str>) -> Self {
        self.template = template.filter(|t| !t.trim().is_empty()).map(str::to_owned);
        self
    }

    /// The key of custom slides' own footer text in their `core`.
    pub const OWN_KEY: &'static str = "footer";

    /// Custom slides' own footer text, as written (lines separated by
    /// `\n`); empty when they give none.
    #[must_use]
    pub fn own_text(item: &Item) -> String {
        match &item.body {
            crate::item::Body::Slides { core, .. } => core
                .get(Self::OWN_KEY)
                .and_then(|text| text.as_str())
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        }
    }

    /// An item's own footer lines, blank lines left out.
    fn own_lines(item: &Item) -> Vec<String> {
        Self::own_text(item)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// What a `copyright` placeholder with `template` (its `text`, if any)
    /// shows: the item's own footer when it has one of its own (custom
    /// slides), else its template, else the computer's, else Opal's
    /// default.
    #[must_use]
    pub fn text(&self, template: Option<&str>) -> FooterText {
        if let Some(own) = &self.own {
            return FooterText::Template(own.clone());
        }
        match template.or(self.template.as_deref()) {
            Some(template) => FooterText::Template(self.fill(template)),
            // A passage's standard footer is its own.
            None if self.passage.is_some() => FooterText::Template(self.fill(Self::BIBLE_TEMPLATE)),
            None => FooterText::Default(Box::new(self.clone())),
        }
    }
}

/// A template field's value.
enum Field {
    /// Not a field name.
    Unknown,
    /// A field with nothing to show.
    Empty,
    /// A field's text.
    Value(String),
}

/// The parts of a template line, each with the separator before it (empty
/// for the first).
fn parts(line: &str) -> Vec<(&str, &str)> {
    let mut parts = Vec::new();
    let mut separator = "";
    let mut rest = line;
    while let Some((at, found)) = Footer::SEPARATORS
        .iter()
        .filter_map(|s| rest.find(s).map(|at| (at, *s)))
        .min_by_key(|(at, _)| *at)
    {
        parts.push((separator, &rest[..at]));
        separator = found;
        rest = &rest[at + found.len()..];
    }
    parts.push((separator, rest));
    parts
}

fn nonempty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn footer() -> Footer {
        Footer {
            title: "Amazing Grace".into(),
            authors: vec!["John Newton".into()],
            words: vec!["John Newton".into()],
            copyright: Some("Public domain".into()),
            ccli: Some("22025".into()),
            licence: Some("123456".into()),
            song: true,
            ..Footer::default()
        }
    }

    #[test]
    fn templates_leave_out_empty_lines() {
        let f = footer();
        assert_eq!(
            f.fill("“{title}” words by {words}\nmusic by {music}\nCCLI {ccli} · {licence} {{x}} {other}"),
            ["“Amazing Grace” words by John Newton", "CCLI 22025 · 123456 {x} {other}"]
        );
        assert_eq!(f.fill("{unclosed"), ["{unclosed"]);
    }

    #[test]
    fn songbooks_and_the_computers_template() {
        let f = Footer {
            songbooks: vec!["Hymns 103".into(), "Mission Praise".into()],
            ..footer()
        }
        .with_template(Some("{title} · {songbook}"));
        assert_eq!(
            f.text(None),
            FooterText::Template(vec!["Amazing Grace · Hymns 103, Mission Praise".into()])
        );
        // A theme's own template wins over the computer's.
        assert_eq!(
            f.text(Some("{ccli}")),
            FooterText::Template(vec!["22025".into()])
        );
        // A blank template is the standard footer.
        let standard = footer().with_template(Some("  "));
        assert!(matches!(standard.text(None), FooterText::Default(_)));
    }

    #[test]
    fn empty_fields_go_with_their_part_of_the_line() {
        let f = Footer {
            licence: None,
            ..footer()
        };
        assert_eq!(
            f.fill("CCLI song {ccli} · CCLI licence {licence}\n{music} | {words}"),
            ["CCLI song 22025", "John Newton"]
        );
        // A song without a CCLI number still shows the licence.
        let f = Footer {
            ccli: None,
            ..footer()
        };
        assert_eq!(
            f.fill("CCLI song {ccli} · CCLI licence {licence}"),
            ["CCLI licence 123456"]
        );
        // Anything but a song leaves the licence out.
        let slides = Footer {
            song: false,
            ..f.clone()
        };
        assert_eq!(
            slides.fill("CCLI song {ccli} · CCLI licence {licence}"),
            Vec::<String>::new()
        );
        // Words alone stay; a line whose fields are all empty goes.
        assert_eq!(
            f.fill("Thank you\nWith thanks · {ccli}\n{music}"),
            ["Thank you"]
        );
        // Without a template: Opal's default, filled in later.
        assert!(matches!(footer().text(None), FooterText::Default(_)));
    }

    #[test]
    fn custom_slides_show_only_their_own_footer() {
        let item = |core: serde_json::Value| {
            let file = serde_json::json!({
                "format": "opal-item", "version": 1,
                "id": "00000000-0000-7000-8000-00000000000e",
                "kind": "slides", "title": "Notices", "core": core,
                "content": {"sections": []}
            });
            crate::Item::from_slice(&serde_json::to_vec(&file).unwrap())
                .unwrap()
                .item
        };
        // None of their own: nothing, whatever the template says.
        let none = Footer::of_item(&item(serde_json::json!({})), Some("123456"))
            .with_template(Some("{title}"));
        assert_eq!(none.text(Some("{title}")), FooterText::Template(vec![]));
        // Their own lines, blank ones left out.
        let own = Footer::of_item(
            &item(serde_json::json!({"footer": "Photo: Jo\n\n  Used with thanks "})),
            None,
        );
        assert_eq!(
            own.text(None),
            FooterText::Template(vec!["Photo: Jo".into(), "Used with thanks".into()])
        );
    }
}
