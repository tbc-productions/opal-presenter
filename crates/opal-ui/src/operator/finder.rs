//! The search the rail opens (Cmd/Ctrl+K): library content first, grouped
//! under Songs, Bible, Media and Presentations, then the commands that
//! match, each group in alphabetical order. Return adds the chosen item to
//! the service, Shift+Return previews it and Cmd/Ctrl+Return shows it
//! live; buttons beside the chosen or pointed-at row do the same. A Bible
//! reference typed here finds the passage in every Bible: the Bible
//! panel's first, then the rest by name.
//! Every action is a command on the bus.

use std::fmt::Write as _;
use std::path::Path;

use opal_api::{Command, SearchHit};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Operator, spawn};
use crate::{PaletteAction, PaletteItem, PaletteModel};

/// The most items each group of library results shows.
const PER_GROUP: usize = 5;

/// What a row of the search is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    /// A group's heading, which can't be chosen.
    Group,
    /// Command `index` of the palette's entries.
    Command(usize),
    /// A library item.
    Item {
        id: String,
        path: String,
        /// It shows by itself (not a theme or style).
        live: bool,
    },
    /// A Bible passage in one Bible, with the reference as typed.
    Passage { bible: String, reference: String },
}

/// What the library had for what was typed.
#[derive(Debug, Clone, Default)]
pub(super) struct LibraryFound {
    pub songs: Vec<SearchHit>,
    pub media: Vec<SearchHit>,
    pub presentations: Vec<SearchHit>,
    /// The passage typed, in each Bible that has it.
    pub passages: Vec<FoundPassage>,
    /// What a search limited to one kind found, in one list.
    pub scoped: Vec<SearchHit>,
}

/// The most items a search limited to one kind shows.
const SCOPED: usize = 50;

/// The kinds of item a limited search (`palette.open`'s scope) finds.
fn scope_kinds(scope: &str) -> &'static [&'static str] {
    match scope {
        "song" => &["song"],
        "slides" => &["slides"],
        "media" => &["media"],
        "presentation" => &["presentation"],
        "countdown" => &["countdown"],
        "web" => &["web"],
        "camera" => &["camera"],
        "loop" => &["loop"],
        "theme" => &["theme"],
        _ => &[],
    }
}

/// A passage found in one Bible.
#[derive(Debug, Clone)]
pub(super) struct FoundPassage {
    pub bible: String,
    /// The reference to show it by, as typed.
    pub reference: String,
    /// The reference as the Bible writes it.
    pub heading: String,
    /// The Bible's name.
    pub title: String,
    /// The passage's words, joined.
    pub first: String,
}

/// Notes how many group headings and tall rows come before each row,
/// which the list needs to place rows, as they differ in height.
fn count_headings(items: &mut [PaletteItem]) {
    let mut headings = 0;
    let mut talls = 0;
    for item in items {
        item.groups_before = headings;
        item.talls_before = talls;
        if item.group {
            headings += 1;
        }
        if item.tall {
            talls += 1;
        }
    }
}

/// The colour of the words typed, picked out in a result, for light and
/// dark appearances: Fluent's accent text.
const MATCH_LIGHT: &str = "#005FB8";
const MATCH_DARK: &str = "#60CDFF";

/// The words of `query` worth picking out: two letters or more.
fn query_words(query: &str) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .filter(|word| word.chars().count() >= 2)
        .map(|word| word.chars().flat_map(char::to_lowercase).collect())
        .collect()
}

/// `text` as markdown, with every place one of `words` appears (ignoring
/// case) in `colour`. `None` when nothing matches, or when a letter's
/// lower case is longer than itself, so places can't be matched up.
fn highlight(text: &str, words: &[Vec<char>], colour: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => Some(l),
                _ => None,
            }
        })
        .collect::<Option<_>>()?;
    let mut marked = vec![false; chars.len()];
    for word in words {
        if word.len() > lower.len() {
            continue;
        }
        for start in 0..=lower.len() - word.len() {
            if lower[start..start + word.len()] == word[..] {
                marked[start..start + word.len()].fill(true);
            }
        }
    }
    if !marked.contains(&true) {
        return None;
    }
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let on = marked[at];
        let end = (at..chars.len())
            .find(|i| marked[*i] != on)
            .unwrap_or(chars.len());
        let run: String = chars[at..end].iter().collect();
        let run = super::bible::escape(&run);
        if on {
            let _ = write!(out, "<font color=\"{colour}\">{run}</font>");
        } else {
            out.push_str(&run);
        }
        at = end;
    }
    Some(out)
}

/// Picks out `words` in `item`'s title and description, when they appear.
fn pick_out(item: &mut PaletteItem, words: &[Vec<char>]) {
    if words.is_empty() {
        return;
    }
    let styled = |text: &str, colour: &str| {
        highlight(text, words, colour)
            .and_then(|markdown| slint::StyledText::from_markdown(&markdown).ok())
    };
    let title = item.title.to_string();
    let description = item.description.to_string();
    let found = [
        styled(&title, MATCH_LIGHT),
        styled(&title, MATCH_DARK),
        styled(&description, MATCH_LIGHT),
        styled(&description, MATCH_DARK),
    ];
    if found.iter().all(Option::is_none) {
        return;
    }
    let [title_light, title_dark, description_light, description_dark] = found;
    let plain = |text: &str| slint::StyledText::from_plain_text(text);
    item.styled_title = title_light.unwrap_or_else(|| plain(&title));
    item.styled_title_dark = title_dark.unwrap_or_else(|| plain(&title));
    item.styled_description = description_light.unwrap_or_else(|| plain(&description));
    item.styled_description_dark = description_dark.unwrap_or_else(|| plain(&description));
    item.styled = true;
}

/// The kind (as in `KindColours`) a limited search's chip shows.
pub(super) fn scope_kind(scope: &str) -> i32 {
    if scope == "bible" {
        3
    } else {
        kind_colour(scope)
    }
}

/// The colour index (see `KindColours`) for a library kind.
fn kind_colour(kind: &str) -> i32 {
    match kind {
        "song" => 0,
        "slides" => 1,
        "countdown" => 2,
        "media" => 4,
        "presentation" => 5,
        "loop" => 7,
        _ => 6,
    }
}

impl Operator {
    /// The actions a library item or passage offers, as buttons whose
    /// tooltips give the keys that do the same.
    fn finder_actions(&self, preview: bool) -> ModelRc<PaletteAction> {
        let action = |id: &str, icon: &str, label: &str, keys: &str| {
            let label = self.text.text(label);
            let keys = crate::shortcuts::display_notation(&self.text, keys);
            PaletteAction {
                id: id.into(),
                icon: icon.into(),
                label: label.as_str().into(),
                tooltip: self
                    .text
                    .text_with(
                        "palette-action-with-keys",
                        &[("action", &label), ("keys", &keys)],
                    )
                    .into(),
            }
        };
        let mut actions = vec![action(
            "add",
            "add-to-service",
            "palette-action-add",
            "Enter",
        )];
        if preview {
            actions.push(action(
                "preview",
                "preview",
                "palette-action-preview",
                "Shift+Enter",
            ));
        }
        actions.push(action("live", "live", "palette-action-live", "Mod+Enter"));
        ModelRc::new(VecModel::from(actions))
    }

    /// Fills the list: the library's groups (when `found`), then the
    /// commands matching `query`.
    #[allow(clippy::too_many_lines, reason = "one group after another")]
    pub(super) fn show_found(&self, query: &str, found: Option<&LibraryFound>) {
        let model = self.window.global::<PaletteModel<'_>>();
        let root = self.library.borrow().info().map(|info| info.root);
        let mut items: Vec<PaletteItem> = Vec::new();
        let mut rows: Vec<Found> = Vec::new();
        let group = |items: &mut Vec<PaletteItem>, rows: &mut Vec<Found>, title: &str| {
            items.push(PaletteItem {
                title: self.text.text(title).into(),
                group: true,
                kind: -1,
                ..PaletteItem::default()
            });
            rows.push(Found::Group);
        };
        if let Some(found) = found {
            let hits = |items: &mut Vec<PaletteItem>,
                        rows: &mut Vec<Found>,
                        title: &str,
                        hits: &[SearchHit]| {
                if hits.is_empty() {
                    return;
                }
                group(items, rows, title);
                // The best few, in alphabetical order.
                let mut hits: Vec<&SearchHit> = hits.iter().take(PER_GROUP).collect();
                hits.sort_by_cached_key(|hit| hit.item.title.to_lowercase());
                for hit in hits {
                    let kind = hit.item.kind.as_str();
                    let path = root.as_ref().map_or_else(
                        || hit.item.path.clone(),
                        |root| {
                            Path::new(root)
                                .join(&hit.item.path)
                                .to_string_lossy()
                                .into_owned()
                        },
                    );
                    // The words that matched, unless they only repeat the
                    // title; otherwise the authors.
                    let description = hit
                        .snippet
                        .as_ref()
                        .map(|s| s.replace(['[', ']'], "").replace('\n', " / "))
                        .filter(|s| !s.trim().eq_ignore_ascii_case(hit.item.title.trim()))
                        .or_else(|| hit.columns.get("authors").cloned())
                        .unwrap_or_default();
                    items.push(PaletteItem {
                        title: hit.item.title.as_str().into(),
                        description: description.into(),
                        kind: kind_colour(kind),
                        actions: self.finder_actions(true),
                        ..PaletteItem::default()
                    });
                    rows.push(Found::Item {
                        id: hit.item.id.clone(),
                        path,
                        live: hit.item.problem.is_none(),
                    });
                }
            };
            // Limited to one kind: its items, as found, with no heading.
            for hit in found.scoped.iter().take(SCOPED) {
                let path = root.as_ref().map_or_else(
                    || hit.item.path.clone(),
                    |root| {
                        Path::new(root)
                            .join(&hit.item.path)
                            .to_string_lossy()
                            .into_owned()
                    },
                );
                let shows = !matches!(hit.item.kind.as_str(), "theme" | "style");
                items.push(PaletteItem {
                    title: hit.item.title.as_str().into(),
                    description: hit
                        .columns
                        .get("authors")
                        .cloned()
                        .unwrap_or_default()
                        .into(),
                    kind: kind_colour(&hit.item.kind),
                    actions: self.finder_actions(shows),
                    ..PaletteItem::default()
                });
                rows.push(Found::Item {
                    id: hit.item.id.clone(),
                    path,
                    live: shows && hit.item.problem.is_none(),
                });
            }
            hits(&mut items, &mut rows, "palette-group-songs", &found.songs);
            // A passage's heading is the reference, as the first Bible
            // writes it; each row is a Bible, with the passage's words.
            if let Some(first) = found.passages.first() {
                items.push(PaletteItem {
                    title: first.heading.as_str().into(),
                    group: true,
                    kind: -1,
                    ..PaletteItem::default()
                });
                rows.push(Found::Group);
            }
            for passage in &found.passages {
                items.push(PaletteItem {
                    title: passage.title.as_str().into(),
                    description: passage.first.as_str().into(),
                    tall: true,
                    kind: 3,
                    actions: self.finder_actions(false),
                    ..PaletteItem::default()
                });
                rows.push(Found::Passage {
                    bible: passage.bible.clone(),
                    reference: passage.reference.clone(),
                });
            }
            hits(&mut items, &mut rows, "palette-group-media", &found.media);
            hits(
                &mut items,
                &mut rows,
                "palette-group-presentations",
                &found.presentations,
            );
        }
        // A search limited to one kind leaves the commands out.
        let commands = if self.palette.borrow().scope.is_some() {
            Vec::new()
        } else {
            self.matching_commands(query)
        };
        if !commands.is_empty() {
            group(&mut items, &mut rows, "palette-group-commands");
        }
        for (index, item) in commands {
            items.push(item);
            rows.push(Found::Command(index));
        }
        let words = query_words(query);
        for item in &mut items {
            if !item.group {
                pick_out(item, &words);
            }
        }
        count_headings(&mut items);
        let first = rows
            .iter()
            .position(|row| *row != Found::Group)
            .unwrap_or(0);
        self.palette.borrow_mut().rows = rows;
        model.set_items(ModelRc::new(VecModel::from(items)));
        model.set_selected(i32::try_from(first).unwrap_or(0));
    }

    /// Looks for `query` in the library and the Bible panel's Bible, then
    /// shows what was found with the matching commands, if the same words
    /// are still typed. `false` when `query` is too short to look for, so
    /// nothing will be shown.
    #[allow(clippy::too_many_lines, reason = "a search for each kind of result")]
    pub(super) fn find_in_library_for(&self, query: String) -> bool {
        let generation = {
            let mut palette = self.palette.borrow_mut();
            palette.searches += 1;
            // Typing on after Return takes it back.
            palette.waiting = None;
            palette.searches
        };
        let scope = self.palette.borrow().scope.clone();
        // Limited to one kind, its items show before anything is typed
        // (a Bible passage still needs its reference).
        let browsing = scope.as_deref().is_some_and(|scope| scope != "bible");
        if !browsing && query.trim().chars().count() < 2 {
            // Shown at once by the caller.
            let mut palette = self.palette.borrow_mut();
            palette.shown = palette.searches;
            return false;
        }
        let bibles = self.bibles_chosen_first();
        // Each Bible's name, for its row.
        let names: Vec<(String, String)> = self
            .bible
            .borrow()
            .bibles
            .iter()
            .map(|bible| (bible.id.clone(), bible.name.clone()))
            .collect();
        let operator = self.rc();
        spawn(async move {
            let search = |kinds: &[&str]| opal_api::Search {
                query: query.clone(),
                kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
                types: Vec::new(),
                fields: Vec::new(),
                favourites: false,
                tags: Vec::new(),
                folder: None,
                subfolders: false,
                sort: opal_api::SearchSort::Relevance,
                sort_field: None,
                descending: false,
                limit: Some(PER_GROUP),
                offset: 0,
            };
            let ask = |kinds: &'static [&'static str]| {
                let core = operator.core.clone();
                let search = search(kinds);
                async move {
                    core.ask(search)
                        .await
                        .map_or_else(|_| Vec::new(), |results| results.hits)
                }
            };
            let mut found = LibraryFound::default();
            match scope.as_deref() {
                None => {
                    found.songs = ask(&["song"]).await;
                    found.media = ask(&["media"]).await;
                    found.presentations = ask(&["presentation", "slides"]).await;
                }
                Some("bible") => {}
                Some(scope) => {
                    let mut limited = search(scope_kinds(scope));
                    limited.limit = Some(SCOPED);
                    if query.trim().is_empty() {
                        limited.sort = opal_api::SearchSort::Title;
                    }
                    found.scoped = operator
                        .core
                        .ask(limited)
                        .await
                        .map_or_else(|_| Vec::new(), |results| results.hits);
                }
            }
            let bibles = if scope.as_deref().is_none_or(|scope| scope == "bible") {
                bibles
            } else {
                Vec::new()
            };
            let mut passages = Vec::new();
            for bible in bibles {
                let Ok(passage) = operator
                    .core
                    .ask(opal_api::GetPassage {
                        bible: bible.clone(),
                        reference: query.clone(),
                    })
                    .await
                else {
                    continue;
                };
                if passage.verses.is_empty() {
                    continue;
                }
                let name = names
                    .iter()
                    .find(|(id, _)| *id == bible)
                    .map(|(_, name)| name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| passage.abbreviation.clone());
                let words: Vec<&str> = passage.verses.iter().map(|v| v.text.as_str()).collect();
                passages.push(FoundPassage {
                    bible,
                    // As typed: that Bible read it, and its book names may
                    // differ from another's.
                    reference: query.trim().to_owned(),
                    heading: passage.reference.clone(),
                    title: name,
                    first: words.join(" "),
                });
            }
            let still = {
                let palette = operator.palette.borrow();
                palette.searches == generation && matches!(palette.stage, super::Stage::Commands)
            };
            let typed = operator.window.global::<PaletteModel<'_>>().get_text();
            if !still || typed.as_str() != query {
                return;
            }
            found.passages = passages;
            operator.palette.borrow_mut().shown = generation;
            operator.show_found(&query, Some(&found));
            operator.palette_waited();
        });
        true
    }

    /// Runs `action` ("add", "preview" or "live") on search row
    /// `row`; `false` when the row is a command or heading.
    pub(super) fn finder_act(&self, row: usize, action: &str) -> bool {
        let found = self.palette.borrow().rows.get(row).cloned();
        match found {
            Some(Found::Item { id, path, live }) => {
                match action {
                    "add" => self.add_to_service(id),
                    "preview" if live => {
                        self.dispatch(Command::PreviewItem(opal_api::PreviewItem {
                            path,
                            variation: None,
                            languages: None,
                        }));
                    }
                    "live" if live => self.dispatch(Command::LoadItem(opal_api::LoadItem {
                        path,
                        variation: None,
                        languages: None,
                    })),
                    _ => return true,
                }
                self.close_palette();
                true
            }
            Some(Found::Passage { bible, reference }) => {
                match action {
                    "add" => self.add_passage_from_finder(bible, reference),
                    "live" => self.dispatch(Command::ShowPassage(opal_api::ShowPassage {
                        bible,
                        reference,
                        verse_layout: None,
                        second_bible: None,
                    })),
                    _ => return true,
                }
                self.close_palette();
                true
            }
            Some(Found::Group) => true,
            Some(Found::Command(_)) | None => false,
        }
    }

    /// Adds `reference` from `bible` to the service, starting one if none
    /// is open.
    fn add_passage_from_finder(&self, bible: String, reference: String) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let add = || opal_api::AddPassageToService {
                bible: bible.clone(),
                reference: reference.clone(),
                verse_layout: None,
                second_bible: None,
                at: None,
            };
            let mut result = core.dispatch(add()).await;
            if matches!(result, Err(opal_api::ApiError::NoService)) {
                result = match core
                    .dispatch(opal_api::NewService {
                        title: None,
                        date: None,
                    })
                    .await
                {
                    Ok(_) => core.dispatch(add()).await,
                    Err(error) => Err(error),
                };
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }
}
