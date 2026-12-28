//! The ribbon on the editor's words page: its words, the styles, themes
//! and transitions galleries (with the search in their expanders),
//! pointing at a theme to see the slide with it, a bigger or smaller size
//! for the selected words, find and replace, the next misspelt word, and
//! the slide's transition.

use std::collections::BTreeMap;

use opal_api::{GetItem, SlideScope};
use opal_model::theme::{ThemeOverrides, Transition, TransitionType};
use opal_model::{Item, ItemId, SectionId};
use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::editor::Shown;
use super::{Operator, spawn, strings};
use crate::editing::theme;
use crate::{GalleryItem, RibbonLabels, SlideModel};

/// The ribbon's own state, beside the draft.
#[derive(Default)]
pub(super) struct RibbonView {
    /// Themes read for pointing at in the gallery, by id.
    peeked: BTreeMap<ItemId, Item>,
    /// The theme pointed at, by its place in the editor's themes.
    peek: Option<usize>,
    /// What is typed in each expander's search: styles, themes and
    /// transitions.
    searches: [String; 3],
}

/// The sizes Larger and Smaller step through, in points.
const SIZES: [f64; 24] = [
    8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 40.0, 44.0, 48.0,
    54.0, 60.0, 66.0, 72.0, 80.0, 88.0, 96.0, 120.0,
];

/// The size after `points`, a step up (or down) the ladder of sizes.
fn next_size(points: f64, up: bool) -> f64 {
    if up {
        SIZES
            .iter()
            .copied()
            .find(|&s| s > points + 0.01)
            .unwrap_or_else(|| (points * 1.2).round().min(400.0))
    } else {
        SIZES
            .iter()
            .rev()
            .copied()
            .find(|&s| s < points - 0.01)
            .unwrap_or_else(|| (points / 1.2).round().max(4.0))
    }
}

/// A small drawing for each transition (and the Theme's), in a 24 × 24
/// box, for its tile in the gallery.
pub(super) fn transition_drawing(kind: Option<&TransitionType>) -> &'static str {
    match kind {
        None => "M3 6h18v12H3z M7 10h10 M7 14h6",
        Some(TransitionType::Cut) => "M2 7h9v10H2z M13 7h9v10h-9z",
        Some(TransitionType::Fade) => "M3 6h18v12H3z M3 18L21 6",
        Some(TransitionType::ThroughBlack) => "M3 6h18v12H3z M12 6v12 M5 8h5v8H5z",
        Some(TransitionType::BlurIn) => "M12 7a5 5 0 1 0 0.01 0z M12 3a9 9 0 1 0 0.01 0z",
        Some(TransitionType::DropIn) => "M4 11h16v10H4z M12 2v6 M9 5l3 3l3-3",
        Some(TransitionType::FadeAndScale) => "M3 5h18v14H3z M8 9h8v6H8z",
        Some(TransitionType::Rise) => "M4 11h16v10H4z M12 9V2 M9 5l3-3l3 3",
        Some(TransitionType::Reveal) => "M3 7h12v10H3z M9 9h12v8H9z M17 4l3 2l-3 2",
        Some(TransitionType::FilmDissolve) => "M3 6h18v12H3z M7 6v12 M17 6v12",
        Some(TransitionType::Slide) => "M2 6h12v12H2z M14 6h8 M14 18h8 M18 9l3 3l-3 3",
        Some(TransitionType::Wipe) => "M3 6h18v12H3z M14 6v12 M16 9l3 3l-3 3",
        Some(TransitionType::Cover) => "M2 6h14v12H2z M9 6h13v12H9z M12 12h7 M16 9l3 3l-3 3",
        Some(TransitionType::Uncover) => "M2 6h20v12H2z M12 6v12 M14 12h6 M17 9l3 3l-3 3",
        Some(TransitionType::Split) => "M3 6h18v12H3z M9 6v12 M15 6v12 M8 12H5 M16 12h3",
        Some(TransitionType::Zoom) => {
            "M4 10a6 6 0 1 0 12 0a6 6 0 1 0 -12 0 M14.5 14.5L21 21 M7 10h6 M10 7v6"
        }
        Some(TransitionType::Circle) => "M3 6h18v12H3z M12 8.5a3.5 3.5 0 1 0 0.01 0z",
        Some(TransitionType::Diamond) => "M3 6h18v12H3z M12 8l4 4l-4 4l-4-4z",
        Some(TransitionType::Box) => "M3 6h18v12H3z M8.5 9.5h7v5h-7z",
        Some(TransitionType::Plus) => "M3 6h18v12H3z M10 6v4H3 M14 6v4h7 M10 18v-4H3 M14 18v-4h7",
        Some(TransitionType::Clock) => "M3 6h18v12H3z M12 12V6 M12 12l5 4",
        Some(TransitionType::Wedge) => "M3 6h18v12H3z M12 12L7 6 M12 12l5-6",
        Some(TransitionType::Wheel) => "M12 4a8 8 0 1 0 0.01 0z M12 4v16 M4 12h16",
        Some(TransitionType::Blinds) => "M3 6h18v12H3z M3 9h18 M3 12h18 M3 15h18",
        Some(TransitionType::Checkerboard) => "M3 6h18v12H3z M9 6v12 M15 6v12 M3 12h18",
        Some(TransitionType::Bars) => "M3 6h18v12H3z M6 6v12 M8 6v12 M13 6v12 M17 6v12 M18.5 6v12",
        Some(TransitionType::Strips) => "M3 6h18v12H3z M6 18v-3h4v-3h4V9h4V6",
        Some(TransitionType::Comb) => "M3 6h18v12H3z M3 9h10 M11 12h10 M3 15h10",
        Some(TransitionType::Newsflash) => "M3 6h18v12H3z M12 8.5l4 2.5l-2.5 4l-4-2.5z",
        Some(TransitionType::Dissolve) => {
            "M3 6h18v12H3z M7 9h1v1H7z M11 10h1v1h-1z M15 8h1v1h-1z M9 13h1v1H9z M13 14h1v1h-1z M17 12h1v1h-1z M6 15h1v1H6z"
        }
        Some(TransitionType::Flash) => "M3 6h18v12H3z M13 8l-3 4.5h3.5L11 16",
        Some(TransitionType::Ripple) => {
            "M12 10a2 2 0 1 0 0.01 0z M12 7a5 5 0 1 0 0.01 0z M12 4a8 8 0 1 0 0.01 0z"
        }
        Some(TransitionType::Honeycomb) => "M3 6h18v12H3z M12 8.5l3 1.7v3.6l-3 1.7l-3-1.7v-3.6z",
        Some(TransitionType::Glitter) => {
            "M3 6h18v12H3z M8 9l1.5 1.5L8 12l-1.5-1.5z M14 11l1.5 1.5L14 14l-1.5-1.5z M17 8l1 1l-1 1l-1-1z"
        }
        Some(TransitionType::Shred) => "M3 6h18v12H3z M7 6v8 M11 10v8 M15 6v9 M18 9v9",
        Some(TransitionType::Window) => "M3 6h7v12H3z M14 6h7v12h-7z M9 12H6 M15 12h3",
        Some(TransitionType::Cube) => "M4 8l8-4l8 4v8l-8 4l-8-4z M4 8l8 4l8-4 M12 12v8",
        Some(TransitionType::Flip) => "M12 4v16 M9 7L4 9v6l5 2z M15 7l5 2v6l-5 2z",
        Some(TransitionType::Doors) => "M3 6h18v12H3z M3 6l6 3v6l-6 3 M21 6l-6 3v6l6 3",
        Some(TransitionType::Pan) => {
            "M2 6h20v12H2z M12 6v2 M12 11v2 M12 16v2 M15 12h4 M17 10l2 2l-2 2"
        }
        Some(TransitionType::FerrisWheel) => {
            "M12 4a8 8 0 1 0 0.01 0z M12 12v-8 M12 12l6.9 4 M12 12l-6.9 4 M9 20h6"
        }
        Some(TransitionType::Conveyor) => {
            "M3 7h7v6H3z M14 7h7v6h-7z M4 17h16 M4 17a1.5 1.5 0 1 0 0.01 0z M20 17a1.5 1.5 0 1 0 0.01 0z"
        }
        Some(TransitionType::Gallery) => "M3 5l8 2v10l-8 2z M13 7.5l8 1.5v6l-8 1.5z M2 21h20",
        Some(TransitionType::FlyThrough) => {
            "M3 5h18v14H3z M9 9.5h6v5H9z M3 5l6 4.5 M21 5l-6 4.5 M3 19l6-4.5 M21 19l-6-4.5"
        }
        Some(_) => "M3 6h18v12H3z",
    }
}

/// Where `needle` is in `text`, matching letters whatever their case: each
/// match's start and end, in bytes.
fn matches(text: &str, needle: &str) -> Vec<(usize, usize)> {
    let wanted: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let mut want = wanted.iter();
        let mut end = None;
        let mut next = want.next();
        for (i, c) in text[from..].char_indices() {
            let mut ok = true;
            for lower in c.to_lowercase() {
                match next {
                    Some(&w) if w == lower => next = want.next(),
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            if next.is_none() {
                end = Some(from + i + c.len_utf8());
                break;
            }
        }
        match end {
            Some(end) => {
                found.push((from, end));
                from = end;
            }
            None => {
                from += text[from..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    found
}

/// `text` with bytes `start` to `end` put in place of by `with`.
fn replaced(text: &str, (start, end): (usize, usize), with: &str) -> String {
    let mut out = String::with_capacity(text.len() + with.len());
    out.push_str(&text[..start]);
    out.push_str(with);
    out.push_str(&text[end..]);
    out
}

/// Whether `name` is shown for a search `typed`: every word typed is in
/// it, whatever the case.
fn found_by(name: &str, typed: &str) -> bool {
    let name = name.to_lowercase();
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|word| name.contains(word))
}

/// `items` with the search `typed` applied: which show, and where.
pub(super) fn searched(mut items: Vec<GalleryItem>, typed: &str) -> (Vec<GalleryItem>, i32) {
    let mut slot = 0;
    for item in &mut items {
        item.shown = found_by(&item.name, typed);
        item.slot = slot;
        if item.shown {
            slot += 1;
        }
    }
    (items, slot)
}

/// As [`searched`], for choices under headings: each one's place is
/// counted among those shown in its own group, in alphabetical order,
/// after the first choice of all (the plainest, such as Cut).
pub(super) fn searched_in_groups(
    mut items: Vec<GalleryItem>,
    typed: &str,
) -> (Vec<GalleryItem>, i32) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_cached_key(|&i| (i != 0, items[i].name.to_lowercase()));
    let mut slots = std::collections::BTreeMap::new();
    let mut shown = 0;
    for i in order {
        let item = &mut items[i];
        item.shown = found_by(&item.name, typed);
        let slot = slots.entry(item.group).or_insert(0);
        item.slot = *slot;
        if item.shown {
            *slot += 1;
            shown += 1;
        }
    }
    (items, shown)
}

/// The headings of the transitions' groups.
pub(super) fn transition_groups(text: &opal_i18n::Localiser) -> Vec<SharedString> {
    theme::TRANSITION_GROUPS
        .iter()
        .map(|group| text.text(&format!("ribbon-transitions-{group}")).into())
        .collect()
}

impl Operator {
    /// Puts the ribbon's words in place, from Fluent.
    pub(super) fn set_ribbon_texts(&self) {
        self.editor_model()
            .set_transition_groups(ModelRc::new(VecModel::from(transition_groups(&self.text))));
        let t = |id: &str| -> SharedString { self.text.text(&format!("ribbon-{id}")).into() };
        self.editor_model().set_ribbon(RibbonLabels {
            ribbon: t("label"),
            tab_home: t("tab-home"),
            tab_insert: t("tab-insert"),
            tab_design: t("tab-design"),
            tab_transitions: t("tab-transitions"),
            tab_layout: t("tab-layout"),
            tab_chords: t("tab-chords"),
            tab_review: t("tab-review"),
            group_undo: t("group-undo"),
            group_clipboard: t("group-clipboard"),
            group_font: t("group-font"),
            group_styles: t("group-styles"),
            group_editing: t("group-editing"),
            group_language_model: t("group-language-model"),
            group_slides: t("group-slides"),
            group_symbols: t("group-symbols"),
            group_apply_to: t("group-apply-to"),
            group_themes: t("group-themes"),
            group_slide_text: t("group-slide-text"),
            group_slide_look: t("group-slide-look"),
            group_transition: t("group-transition"),
            group_timing: t("group-timing"),
            group_words: t("group-words"),
            group_size: t("group-size"),
            group_arrange: t("group-arrange"),
            group_layout: t("group-layout"),
            group_chords: t("group-chords"),
            group_transpose: t("group-transpose"),
            group_proofing: t("group-proofing"),
            paste: t("paste"),
            cut: t("cut"),
            copy: t("copy"),
            grow: t("grow"),
            shrink: t("shrink"),
            change_case: t("change-case"),
            find: t("find"),
            tidy_words: t("tidy-words"),
            find_label: t("find-label"),
            replace_label: t("replace-label"),
            find_previous: t("find-previous"),
            find_next: t("find-next"),
            replace_one: t("replace-one"),
            replace_all: t("replace-all"),
            section: t("section"),
            new_slide: t("new-slide"),
            optional_break: t("optional-break"),
            date: t("date"),
            chord_name: t("chord-name"),
            insert_chord: t("insert-chord"),
            symbol: t("symbol"),
            background: t("background"),
            effects: t("effects"),
            footer: t("footer"),
            footer_options: t("footer-options"),
            typography: t("typography"),
            paragraph: t("paragraph"),
            outline: t("outline"),
            outline_options: t("outline-options"),
            shadow: t("shadow"),
            shadow_options: t("shadow-options"),
            slide_font: t("slide-font"),
            slide_size: t("slide-size"),
            preview: t("preview"),
            direction: t("direction"),
            duration: t("duration"),
            seconds: t("seconds"),
            position: t("position"),
            line_spacing: t("line-spacing"),
            width: t("width"),
            height: t("height"),
            margins: t("margins"),
            rotate: t("rotate"),
            opacity: t("opacity"),
            slide_layout: t("slide-layout"),
            show_chords: t("show-chords"),
            transpose_down: t("transpose-down"),
            transpose_up: t("transpose-up"),
            spelling: t("spelling"),
            all_themes: t("all-themes"),
            all_styles: t("all-styles"),
            all_transitions: t("all-transitions"),
            search_themes: t("search-themes"),
            search_styles: t("search-styles"),
            search_transitions: t("search-transitions"),
            edit_in_theme: t("edit-in-theme"),
            song_details: t("song-details"),
            font: t("font"),
            size: t("size"),
        });
    }

    pub(super) fn connect_ribbon(&self) {
        let model = self.editor_model();
        let slide = self.editor_window.global::<SlideModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        macro_rules! on {
            ($model:ident, $setter:ident, |$($arg:ident),*| $o:ident => $body:expr) => {{
                let with = with.clone();
                $model.$setter(move |$($arg),*| {
                    opal_crash::guard(|| {
                        with(&|$o: &Operator| {
                            $body;
                        });
                    });
                });
            }};
        }
        on!(model, on_edit_theme, | | o => o.ribbon_edit_theme());
        on!(model, on_theme_peek, |index| o => o.theme_peek(usize::try_from(index).ok()));
        on!(model, on_show_details, | | o => o.editor_tab(0));
        on!(model, on_find, |forwards| o => o.ribbon_find(forwards));
        on!(model, on_replace_one, | | o => o.ribbon_replace_one());
        on!(model, on_replace_all, | | o => o.ribbon_replace_all());
        on!(model, on_next_misspelling, | | o => o.ribbon_next_misspelling());
        on!(model, on_gallery_searched, |gallery, typed| o => o.gallery_searched(&gallery, &typed));
        on!(slide, on_transition_chosen, |index| o => o.slide_transition_chosen(index));
        on!(slide, on_transition_seconds_changed, |seconds, last| o => {
            if last {
                o.slide_transition(|t| t["duration"] = json!(theme::round(f64::from(seconds.max(0.0)), 2)));
            }
        });
        on!(slide, on_direction_chosen, |index| o => o.slide_direction_chosen(index));
        on!(slide, on_preview_transition, | | o => o.slide_preview_transition());
        on!(slide, on_transition_peek, |index| o => o.slide_transition_peek(index));
    }

    /// A step bigger or smaller for the selected words (`editor.format`
    /// with "grow" or "shrink").
    pub(super) fn ribbon_grow(&self, place: i32, up: bool) {
        let model = self.editor_model();
        let points = model
            .get_run_size()
            .parse::<f64>()
            .ok()
            .filter(|p| *p > 0.0)
            .unwrap_or_else(|| f64::from(model.get_words_points()));
        let next = next_size(points, up);
        model.invoke_format_value(place, "size".into(), next.to_string().into());
    }

    // Galleries -----------------------------------------------------------------

    /// The styles gallery: each style's name drawn as the style draws it.
    pub(super) fn show_style_items(&self) {
        let items: Vec<GalleryItem> = self
            .editor
            .borrow()
            .styles
            .values()
            .map(|style| {
                let marks = &style.marks.marks;
                let colour = marks
                    .color
                    .as_deref()
                    .map(super::theme_editor::colour)
                    .filter(|c| c.alpha() > 0);
                GalleryItem {
                    name: style.name.as_str().into(),
                    colour: colour.unwrap_or_else(|| {
                        self.window
                            .global::<crate::FluentTheme<'_>>()
                            .get_text()
                            .color()
                    }),
                    bold: marks.b == Some(true),
                    italic: marks.i == Some(true),
                    ..GalleryItem::default()
                }
            })
            .collect();
        let typed = self.editor.borrow().ribbon.searches[0].clone();
        let (items, shown) = searched(items, &typed);
        let model = self.editor_model();
        model.set_style_items(ModelRc::new(VecModel::from(items)));
        model.set_style_shown(shown);
    }

    /// The themes gallery: first the library's default, then each theme
    /// the item may choose, drawn as thumbnails once they are ready, the
    /// chosen one marked.
    pub(super) fn show_theme_items(&self) {
        let (themes, chosen) = {
            let view = self.editor.borrow();
            let chosen = view
                .draft
                .as_ref()
                .and_then(|d| d.item().theme.as_ref()?.theme);
            (view.themes.clone(), chosen)
        };
        let model = self.editor_model();
        let default_name = slint::Model::row_data(&model.get_themes(), 0).unwrap_or_default();
        let default_id = self.default_theme_id();
        let tile = |name: SharedString, id: Option<ItemId>, selected: bool| {
            let picture = id.and_then(|id| self.thumbnail(&id.to_string()));
            GalleryItem {
                name,
                has_picture: picture.is_some(),
                picture: picture.unwrap_or_default(),
                colour: slint::Color::from_rgb_u8(255, 255, 255),
                selected,
                ..GalleryItem::default()
            }
        };
        let items: Vec<GalleryItem> =
            std::iter::once(tile(default_name, default_id, chosen.is_none()))
                .chain(
                    themes.iter().map(|(id, title)| {
                        tile(title.as_str().into(), Some(*id), chosen == Some(*id))
                    }),
                )
                .collect();
        let typed = self.editor.borrow().ribbon.searches[1].clone();
        let (items, shown) = searched(items, &typed);
        model.set_theme_items(ModelRc::new(VecModel::from(items)));
        model.set_theme_shown(shown);
    }

    /// The library's default theme, when it has one.
    fn default_theme_id(&self) -> Option<ItemId> {
        self.library_themes()
            .0
            .and_then(|id| ItemId::parse(&id).ok())
    }

    /// Something was typed in a gallery's search.
    fn gallery_searched(&self, gallery: &str, typed: &str) {
        let which = match gallery {
            "styles" => 0,
            "themes" => 1,
            _ => 2,
        };
        typed.clone_into(&mut self.editor.borrow_mut().ribbon.searches[which]);
        match which {
            0 => self.show_style_items(),
            1 => self.show_theme_items(),
            _ => self.show_slide_transition(),
        }
    }

    /// Draws the slide beside the words with theme `index` of the gallery
    /// while the pointer is on it, and with the item's own again when it
    /// leaves. A theme not read yet is read first.
    fn theme_peek(&self, index: Option<usize>) {
        // 0 is the library's default; then the item's themes.
        let id = index.and_then(|i| match i {
            0 => self.default_theme_id(),
            i => self.editor.borrow().themes.get(i - 1).map(|(id, _)| *id),
        });
        self.editor.borrow_mut().ribbon.peek = index;
        let Some(id) = id else {
            self.forget_slide_picture();
            self.show_current_section();
            return;
        };
        let known = self.editor.borrow().ribbon.peeked.get(&id).cloned();
        if let Some(theme) = known {
            self.draw_peek(&theme);
        } else {
            let operator = self.rc();
            spawn(async move {
                let read = operator.core.ask(GetItem { id: id.to_string() }).await;
                let theme = read.ok().and_then(|details| {
                    let bytes = serde_json::to_vec(&details.item).ok()?;
                    Item::from_slice(&bytes).ok().map(|loaded| loaded.item)
                });
                let Some(theme) = theme else { return };
                operator
                    .editor
                    .borrow_mut()
                    .ribbon
                    .peeked
                    .insert(id, theme.clone());
                // Still pointed at.
                let still = operator.editor.borrow().ribbon.peek == index;
                if still {
                    operator.draw_peek(&theme);
                }
            });
        }
    }

    /// Draws the slide beside the words with `theme`, until the pointer
    /// leaves its tile.
    fn draw_peek(&self, theme: &Item) {
        let Some(current) = self.editor.borrow().slide_place() else {
            return;
        };
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let size = self.slide_picture_size();
        let picture = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &view.draft else { return };
            view.theme_editor.previewer.item_slide(
                draft.item(),
                Some((theme, opal_model::theme::ThemeSource::Item)),
                root.as_deref(),
                current,
                size,
            )
        };
        if let Some((picture, _)) = picture {
            self.editor_model().set_slide_picture(picture);
            self.editor_model().set_has_slide_picture(true);
        }
        // Drawn again with the item's own theme when the pointer leaves.
        self.forget_slide_picture();
    }

    /// Opens the item's theme in the theme editor.
    fn ribbon_edit_theme(&self) {
        let theme = self
            .editor
            .borrow()
            .theme
            .as_ref()
            .map(|(item, _)| item.id.to_string());
        if let Some(id) = theme {
            self.dispatch(opal_api::OpenEditor { id, entry: None }.into());
        }
    }

    // Find and replace ----------------------------------------------------------

    /// Selects the next (or previous) place the words have what Find has,
    /// going round from the end to the start.
    fn ribbon_find(&self, forwards: bool) {
        let model = self.editor_model();
        let text = self.sheet_text(0);
        let found = matches(&text, &model.get_find_text());
        if found.is_empty() {
            model.set_find_message(self.text.text("ribbon-find-none").into());
            return;
        }
        let (anchor, cursor) = self.editor.borrow().cursor_of(0);
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        let at = if forwards {
            found
                .iter()
                .position(|&(s, _)| s >= end && (s, s) != (start, end) || s > start && end == start)
                .or_else(|| found.iter().position(|&(s, _)| s >= end))
                .unwrap_or(0)
        } else {
            found
                .iter()
                .rposition(|&(_, e)| e <= start)
                .unwrap_or(found.len() - 1)
        };
        self.ribbon_select(found[at], at, found.len());
    }

    /// Selects `place` in the words, the `at`th of `count` matches.
    fn ribbon_select(&self, (start, end): (usize, usize), at: usize, count: usize) {
        let model = self.editor_model();
        let (at, count) = ((at + 1).to_string(), count.to_string());
        model.set_find_message(
            self.text
                .text_with("ribbon-find-count", &[("at", &at), ("count", &count)])
                .into(),
        );
        model.set_sheet_from(i32::try_from(start).unwrap_or(0));
        model.set_sheet_to(i32::try_from(end).unwrap_or(0));
        model.set_sheet_action("select".into());
        model.set_sheet_request(model.get_sheet_request().wrapping_add(1));
    }

    /// Puts Replace's words in place of the match that is selected, then
    /// selects the next one. With no match selected, selects the next.
    fn ribbon_replace_one(&self) {
        let model = self.editor_model();
        let text = self.sheet_text(0);
        let needle = model.get_find_text().to_string();
        let with = model.get_replace_text().to_string();
        let (anchor, cursor) = self.editor.borrow().cursor_of(0);
        let selected = (anchor.min(cursor), anchor.max(cursor));
        if !matches(&text, &needle).contains(&selected) {
            self.ribbon_find(true);
            return;
        }
        let new = replaced(&text, selected, &with);
        self.set_words_from_ribbon(&new);
        let after = selected.0 + with.len();
        let found = matches(&new, &needle);
        match found.iter().position(|&(s, _)| s >= after) {
            Some(at) => self.ribbon_select(found[at], at, found.len()),
            None if !found.is_empty() => self.ribbon_select(found[0], 0, found.len()),
            None => model.set_find_message(self.text.text("ribbon-find-done").into()),
        }
    }

    /// Puts Replace's words in place of every match, as one change.
    fn ribbon_replace_all(&self) {
        let model = self.editor_model();
        let text = self.sheet_text(0);
        let with = model.get_replace_text().to_string();
        let found = matches(&text, &model.get_find_text());
        if found.is_empty() {
            model.set_find_message(self.text.text("ribbon-find-none").into());
            return;
        }
        // From the end, so each place found is still where it was.
        let mut steps = Vec::with_capacity(found.len());
        let mut now = text;
        for &place in found.iter().rev() {
            now = replaced(&now, place, &with);
            steps.push(now.clone());
        }
        let Some(of) = self.sheet_of(0) else { return };
        let names = self.editor.borrow().names.clone();
        self.editor.borrow_mut().history.end_run();
        self.edit(Shown::Status, |draft| {
            for step in &steps {
                draft.set_sheet(&of, step, &names);
            }
        });
        self.words_set(&now);
        let count = found.len().to_string();
        model.set_find_message(
            self.text
                .text_with("ribbon-replaced", &[("count", &count)])
                .into(),
        );
    }

    /// The words, changed by Replace, as one step for Undo.
    fn set_words_from_ribbon(&self, text: &str) {
        let Some(of) = self.sheet_of(0) else { return };
        let names = self.editor.borrow().names.clone();
        self.editor.borrow_mut().history.end_run();
        self.edit(Shown::Status, |draft| draft.set_sheet(&of, text, &names));
        self.words_set(text);
    }

    // Spelling ------------------------------------------------------------------

    /// Selects the next misspelt word after the cursor, going round to the
    /// start; says so when there are none.
    fn ribbon_next_misspelling(&self) {
        let text = self.sheet_text(0);
        let marks = self.spelling_marks(0, &text);
        if marks.is_empty() {
            self.show_message(&self.text.text("ribbon-spelling-none"), false);
            return;
        }
        let (anchor, cursor) = self.editor.borrow().cursor_of(0);
        let after = anchor.max(cursor);
        let next = marks
            .iter()
            .find(|range| range.start >= after)
            .unwrap_or(&marks[0]);
        let model = self.editor_model();
        model.set_sheet_from(i32::try_from(next.start).unwrap_or(0));
        model.set_sheet_to(i32::try_from(next.end).unwrap_or(0));
        model.set_sheet_action("select".into());
        model.set_sheet_request(model.get_sheet_request().wrapping_add(1));
    }

    // Transitions ---------------------------------------------------------------

    /// The transition into the slide the cursor is in, as the chosen scope
    /// and those wider set it (the Theme's when none do), with the gallery
    /// and its direction and length.
    pub(super) fn show_slide_transition(&self) {
        let slide = self.editor_window.global::<SlideModel<'_>>();
        let (overrides, current, scope) = {
            let view = self.editor.borrow();
            let overrides = view
                .draft
                .as_ref()
                .and_then(|d| d.item().theme.as_ref())
                .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
            (
                overrides,
                view.slide.current.clone(),
                view.slide.api_scope(),
            )
        };
        let own = current
            .as_ref()
            .and_then(|(section, index)| transition_at(&overrides, section, *index, scope));
        let kind = own.map(|t| t.transition_type.clone());
        let typed = self.editor.borrow().ribbon.searches[2].clone();
        let items: Vec<GalleryItem> = std::iter::once(None)
            .chain(theme::TRANSITIONS.iter().map(Some))
            .map(|k| GalleryItem {
                name: match k {
                    None => self.text.text("ribbon-transition-theme"),
                    Some(k) => self.text.text(&format!("transition-{}", k.as_str())),
                }
                .into(),
                drawing: transition_drawing(k).into(),
                selected: k == kind.as_ref(),
                // The theme's own goes with the first group.
                group: k.map_or(0, |k| {
                    i32::try_from(theme::transition_group(k)).unwrap_or(0)
                }),
                ..GalleryItem::default()
            })
            .collect();
        let (items, shown) = searched_in_groups(items, &typed);
        slide.set_transition_items(ModelRc::new(VecModel::from(items)));
        slide.set_transition_shown(shown);
        slide.set_transition(
            kind.as_ref()
                .and_then(|k| theme::TRANSITIONS.iter().position(|t| t == k))
                .map_or(0, |i| i32::try_from(i + 1).unwrap_or(0)),
        );
        #[allow(clippy::cast_possible_truncation, reason = "a few seconds")]
        slide.set_transition_seconds(own.and_then(|t| t.duration).unwrap_or(0.5) as f32);
        let directions = kind.as_ref().map_or(&[][..], theme::directions);
        slide.set_directions(strings(
            directions
                .iter()
                .map(|d| self.text.text(&format!("theme-editor-direction-{d}")))
                .collect(),
        ));
        let direction = own
            .and_then(|t| t.direction.as_ref())
            .and_then(|d| directions.iter().position(|x| *x == d.as_str()))
            .unwrap_or(0);
        slide.set_direction(i32::try_from(direction).unwrap_or(0));
    }

    /// Transition `index` of the gallery: 0 the Theme's, then each kind.
    fn slide_transition_chosen(&self, index: i32) {
        let Some(kind) = usize::try_from(index - 1)
            .ok()
            .and_then(|i| theme::TRANSITIONS.get(i))
            .cloned()
        else {
            self.slide_change(json!({"transition": null}), true);
            return;
        };
        let seconds = if kind == TransitionType::Cut {
            0.0
        } else {
            let s = f64::from(
                self.editor_window
                    .global::<SlideModel<'_>>()
                    .get_transition_seconds(),
            );
            if s > 0.0 { s } else { 0.5 }
        };
        let transition = Transition::new(kind, theme::round(seconds, 2));
        let value = serde_json::to_value(&transition).unwrap_or(Value::Null);
        self.slide_change(json!({ "transition": value }), true);
    }

    fn slide_direction_chosen(&self, index: i32) {
        self.slide_transition(|t| {
            let kind = TransitionType::from(t["type"].as_str().unwrap_or("fade"));
            if let Some(direction) = usize::try_from(index)
                .ok()
                .and_then(|i| theme::directions(&kind).get(i))
            {
                t["direction"] = json!(direction);
            }
        });
    }

    /// Changes the transition shown (one of the scope's), keeping the rest
    /// of it. Without one of its own the scope starts from a fade.
    fn slide_transition(&self, f: impl FnOnce(&mut Value)) {
        let (overrides, current, scope) = {
            let view = self.editor.borrow();
            let overrides = view
                .draft
                .as_ref()
                .and_then(|d| d.item().theme.as_ref())
                .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
            (
                overrides,
                view.slide.current.clone(),
                view.slide.api_scope(),
            )
        };
        let Some((section, index)) = current else {
            return;
        };
        let mut transition = transition_at(&overrides, &section, index, scope).map_or_else(
            || json!({"type": "fade", "duration": 0.5}),
            |t| serde_json::to_value(t).unwrap_or_default(),
        );
        f(&mut transition);
        self.slide_change(json!({ "transition": transition }), true);
    }

    /// Plays the transition into the slide beside the words.
    fn slide_preview_transition(&self) {
        self.play_transition(None);
    }

    /// The pointer has rested on a transition in a gallery (`index`: 0 the
    /// theme's, then each of [`theme::TRANSITIONS`]): it plays once into
    /// the slide beside the words, changing nothing. -1 stops it at once.
    fn slide_transition_peek(&self, index: i32) {
        let slide = self.editor_window.global::<SlideModel<'_>>();
        if index < 0 {
            slide.set_frame(-1);
            return;
        }
        let kind = usize::try_from(index - 1)
            .ok()
            .and_then(|i| theme::TRANSITIONS.get(i))
            .cloned();
        let seconds = if let Some(TransitionType::Cut) = &kind {
            0.0
        } else {
            let s = f64::from(slide.get_transition_seconds());
            if s > 0.0 { s } else { 0.5 }
        };
        let Some(mut item) = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.item().clone())
        else {
            return;
        };
        let overrides = &mut item.theme.get_or_insert_with(Default::default).overrides;
        overrides.transition = kind.map(|k| Transition::new(k, theme::round(seconds, 2)));
        for section in overrides.sections.values_mut() {
            section.transition = None;
            for slide in section.slides.values_mut() {
                slide.transition = None;
            }
        }
        self.play_transition(Some(&item));
    }

    /// Plays the transition into the slide beside the words: the draft's,
    /// or `item`'s (the draft with another transition).
    fn play_transition(&self, item: Option<&Item>) {
        const FRAMES: usize = 24;
        let Some(current) = self.editor.borrow().slide_place() else {
            return;
        };
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let size = super::theme_editor::size_for(16, 9, 260_000.0);
        let (frames, duration) = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &view.draft else { return };
            let theme = view.theme.as_ref().map(|(item, source)| (item, *source));
            view.theme_editor.previewer.item_transition(
                item.unwrap_or_else(|| draft.item()),
                theme,
                root.as_deref(),
                current,
                size,
                FRAMES,
            )
        };
        if frames.is_empty() {
            return;
        }
        let slide = self.editor_window.global::<SlideModel<'_>>();
        let each = duration.as_millis().max(1) / FRAMES as u128;
        slide.set_frame_time(i64::try_from(each.max(16)).unwrap_or(40));
        slide.set_frames(ModelRc::new(VecModel::from(frames)));
        slide.set_frame(0);
    }
}

/// The transition `overrides` sets into slide `index` of `section`, at
/// `scope` and the scopes wider than it.
fn transition_at<'a>(
    overrides: &'a ThemeOverrides,
    section: &SectionId,
    index: usize,
    scope: SlideScope,
) -> Option<&'a Transition> {
    let slide = || {
        overrides
            .slide(section, index)
            .and_then(|s| s.transition.as_ref())
    };
    let section_level = || {
        overrides
            .sections
            .get(section)
            .and_then(|s| s.transition.as_ref())
    };
    let item = || overrides.transition.as_ref();
    match scope {
        SlideScope::Slide => slide().or_else(section_level).or_else(item),
        SlideScope::Section => section_level().or_else(item),
        SlideScope::Item => item(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_choices_run_alphabetically_after_the_first() {
        let item = |name: &str, group: i32| crate::GalleryItem {
            name: name.into(),
            group,
            ..Default::default()
        };
        let items = vec![
            item("Cut", 0),
            item("Fade", 0),
            item("Blur", 0),
            item("Wipe", 1),
            item("Cover", 1),
        ];
        let (items, shown) = super::searched_in_groups(items, "");
        let slots: Vec<i32> = items.iter().map(|item| item.slot).collect();
        assert_eq!(slots, [0, 2, 1, 1, 0]);
        assert_eq!(shown, 5);
        // The search closes the gaps.
        let (items, shown) = super::searched_in_groups(items, "e");
        assert_eq!(shown, 3);
        assert_eq!((items[1].slot, items[3].slot, items[4].slot), (0, 1, 0));
    }

    #[test]
    fn finds_every_match_whatever_the_case() {
        assert_eq!(matches("Grace, amazing grace", "grace"), [(0, 5), (15, 20)]);
        assert_eq!(matches("aaa", "aa"), [(0, 2)]);
        assert_eq!(matches("words", ""), Vec::<(usize, usize)>::new());
        // Letters of more than one byte.
        assert_eq!(matches("Ça ira, ça", "ÇA"), [(0, 3), (9, 12)]);
    }

    #[test]
    fn sizes_step_up_and_down_the_ladder() {
        assert!((next_size(44.0, true) - 48.0).abs() < 1e-9);
        assert!((next_size(45.0, false) - 44.0).abs() < 1e-9);
        assert!((next_size(8.0, false) - 7.0).abs() < 1e-9);
        assert!((next_size(120.0, true) - 144.0).abs() < 1e-9);
    }

    #[test]
    fn a_search_shows_names_with_every_word() {
        let item = |name: &str| GalleryItem {
            name: name.into(),
            ..GalleryItem::default()
        };
        let (items, shown) = searched(
            vec![item("Evening blue"), item("Morning"), item("Blue sky")],
            "blue",
        );
        assert_eq!(shown, 2);
        assert!(items[0].shown && !items[1].shown && items[2].shown);
        assert_eq!(items[2].slot, 1);
    }
}
