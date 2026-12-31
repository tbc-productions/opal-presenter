//! The fonts of a presentation Opal draws (`library.presentation_fonts`):
//! which it names, which this computer doesn't have, and what its item
//! does about each: a font file added for it, or another font in its
//! place (`library.set_presentation_font`). The dialog opens by itself
//! when a presentation with missing fonts is added, and from an item's
//! details or its menu in the library and the service, where a
//! presentation with fonts still missing has a warning mark after its
//! title (`library.missing_fonts`).

use std::collections::BTreeMap;

use opal_api::{
    Event, GetItem, GetMissingFonts, GetPresentationFonts, PresentationFont, SetPresentationFont,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{PresentationFontRow, PresentationFontsModel, pickers};

/// Font files that can be chosen for a font.
const FONT_FILES: &[&str] = &["ttf", "otf", "ttc", "otc"];

/// The presentation whose fonts show.
#[derive(Default)]
pub(super) struct PresentationFontsView {
    /// The presentation's id and title.
    id: String,
    title: String,
    /// Its fonts as the dialog lists them.
    fonts: Vec<PresentationFont>,
    /// Only fonts with something to decide show (as when one was just
    /// added), not all of them.
    missing_only: bool,
    /// Presentations just added that are still to be looked at.
    waiting: Vec<String>,
    /// What the library and the service show of their presentations:
    /// each one Opal draws, by id, with the fonts nothing here has.
    listed: BTreeMap<String, Vec<String>>,
}

/// A row's problems with `more` said after them, on a line of its own.
pub(super) fn with_problem(problems: &str, more: &str) -> String {
    match (problems.is_empty(), more.is_empty()) {
        (_, true) => problems.to_owned(),
        (true, false) => more.to_owned(),
        (false, false) => format!("{problems}\n{more}"),
    }
}

/// How many missing fonts a mark names before it counts the rest.
const NAMED: usize = 3;

/// What the mark after a presentation's title says when nothing here has
/// `fonts`: the first few by name, how many more, and where to deal with
/// them. Nothing for none.
pub(super) fn fonts_problem(text: &opal_i18n::Localiser, fonts: &[String]) -> String {
    if fonts.is_empty() {
        return String::new();
    }
    let named = fonts
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    match fonts.len().checked_sub(NAMED) {
        Some(more) if more > 0 => text.text_with(
            "library-panel-problem-fonts-more",
            &[("fonts", &named), ("more", &more.to_string())],
        ),
        _ => text.text_with(
            "library-panel-problem-fonts",
            &[("count", &fonts.len().to_string()), ("fonts", &named)],
        ),
    }
}

impl Operator {
    pub(super) fn connect_presentation_fonts(&self) {
        let model = self.window.global::<PresentationFontsModel<'_>>();
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_replace_label(t("presentation-fonts-replace"));
        model.set_replace_placeholder(t("presentation-fonts-replace"));
        model.set_locate_text(t("presentation-fonts-locate"));
        model.set_reset_text(t("presentation-fonts-reset"));
        model.set_close_text(t("presentation-fonts-close"));
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_replaced(move |row, font| {
                opal_crash::guard(|| {
                    with(&|o| o.change_presentation_font(row, Some(font.to_string()), None));
                });
            });
        }
        {
            let with = with.clone();
            model.on_reset(move |row| {
                opal_crash::guard(|| with(&|o| o.change_presentation_font(row, None, None)));
            });
        }
        {
            let with = with.clone();
            model.on_locate(move |row| {
                opal_crash::guard(|| with(&|o| o.locate_presentation_font(row)));
            });
        }
        model.on_closed(move || {
            opal_crash::guard(|| {
                with(&|o| {
                    o.window
                        .global::<PresentationFontsModel<'_>>()
                        .set_open(false);
                    // The next presentation just added, if it has any.
                    let waiting = std::mem::take(&mut o.presentation_fonts.borrow_mut().waiting);
                    o.check_presentation_fonts(waiting);
                    o.check_listed_fonts();
                });
            });
        });
    }

    /// Looks at the presentations a command just added (from its events),
    /// and asks about the first with fonts this computer doesn't have;
    /// the rest follow as each is closed.
    pub(super) fn added_presentations(&self, events: &[Event]) {
        let added = events
            .iter()
            .filter_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        self.check_presentation_fonts(added);
    }

    fn check_presentation_fonts(&self, mut ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let operator = self.rc();
        spawn(async move {
            while !ids.is_empty() {
                let id = ids.remove(0);
                let ask = GetPresentationFonts { id: id.clone() };
                let fonts = operator.core.ask(ask).await.unwrap_or_default().fonts;
                if fonts.iter().any(|font| font.source == "missing") {
                    operator.presentation_fonts.borrow_mut().waiting = ids;
                    operator.open_presentation_fonts(id, fonts, true).await;
                    return;
                }
            }
        });
    }

    /// Whether the item `id` is a presentation Opal draws, and what its
    /// mark says of fonts nothing here has (nothing when it has them
    /// all), as far as the lists have found out.
    pub(super) fn listed_fonts(&self, id: &str) -> Option<String> {
        let view = self.presentation_fonts.try_borrow().ok()?;
        let missing = view.listed.get(id)?;
        Some(fonts_problem(&self.text, missing))
    }

    /// Finds out which presentations in the library tabs and the service
    /// have fonts missing, and shows both again when that has changed.
    pub(super) fn check_listed_fonts(&self) {
        let mut ids: Vec<String> = {
            let listed = self.listed_presentations().into_iter();
            let service = self.service.borrow();
            let planned = service
                .service
                .iter()
                .flat_map(|service| &service.entries)
                .filter(|entry| entry.item_kind.as_deref() == Some("presentation"))
                .filter_map(|entry| entry.item.clone());
            listed.chain(planned).collect()
        };
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() && self.presentation_fonts.borrow().listed.is_empty() {
            return;
        }
        let operator = self.rc();
        spawn(async move {
            let Ok(found) = operator.core.ask(GetMissingFonts { items: ids }).await else {
                return;
            };
            if operator.presentation_fonts.borrow().listed == found.presentations {
                return;
            }
            operator.presentation_fonts.borrow_mut().listed = found.presentations;
            operator.show_library_tabs();
            operator.show_service();
        });
    }

    /// Opens the dialog with every font of presentation `id`.
    pub(super) fn show_presentation_fonts(&self, id: String) {
        let operator = self.rc();
        spawn(async move {
            let ask = GetPresentationFonts { id: id.clone() };
            match operator.core.ask(ask).await {
                Ok(found) => {
                    operator
                        .open_presentation_fonts(id, found.fonts, false)
                        .await;
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    async fn open_presentation_fonts(
        &self,
        id: String,
        fonts: Vec<PresentationFont>,
        missing_only: bool,
    ) {
        let title = self
            .core
            .ask(GetItem { id: id.clone() })
            .await
            .ok()
            .and_then(|found| found.item["title"].as_str().map(str::to_owned))
            .unwrap_or_default();
        {
            let mut view = self.presentation_fonts.borrow_mut();
            view.id = id;
            view.title = title;
            view.fonts = fonts;
            view.missing_only = missing_only;
        }
        self.fill_presentation_fonts();
        let model = self.window.global::<PresentationFontsModel<'_>>();
        model.set_busy(false);
        model.set_open(true);
    }

    /// Shows the fonts as they are now.
    fn fill_presentation_fonts(&self) {
        if self.editor.borrow().theme_editor.installed.is_none() {
            let installed = opal_render::fonts::installed_families();
            self.editor.borrow_mut().theme_editor.installed = Some(installed);
        }
        let installed = self
            .editor
            .borrow()
            .theme_editor
            .installed
            .clone()
            .unwrap_or_default();
        let text = &self.text;
        let view = self.presentation_fonts.borrow();
        let rows: Vec<PresentationFontRow> = view
            .fonts
            .iter()
            .filter(|font| !view.missing_only || choosable(font))
            .map(|font| {
                let slides = font.slides.to_string();
                let other = font.other.clone().unwrap_or_default();
                let status = text.text_with(
                    &format!("presentation-fonts-{}", font.source.replace('_', "-")),
                    &[("font", &other)],
                );
                let mut fonts = installed.clone();
                // The closest font first.
                let closest = closest(&font.name, &installed);
                fonts.retain(|name| *name != closest);
                fonts.insert(0, closest);
                PresentationFontRow {
                    name: font.name.as_str().into(),
                    slides: text
                        .text_with("presentation-fonts-slides", &[("count", &slides)])
                        .into(),
                    status: status.into(),
                    missing: font.source == "missing",
                    choosable: choosable(font),
                    chosen: matches!(font.source.as_str(), "replaced" | "added"),
                    replacement: if font.source == "replaced" {
                        other.into()
                    } else {
                        SharedString::new()
                    },
                    fonts: super::strings(fonts),
                }
            })
            .collect();
        let model = self.window.global::<PresentationFontsModel<'_>>();
        let (heading, body) = if view.missing_only {
            (
                "presentation-fonts-missing-heading",
                "presentation-fonts-missing-body",
            )
        } else {
            ("presentation-fonts-heading", "presentation-fonts-body")
        };
        model.set_heading(text.text(heading).into());
        model.set_body(text.text_with(body, &[("title", &view.title)]).into());
        model.set_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// The font in row `row` of the dialog.
    fn presentation_font_at(&self, row: i32) -> Option<String> {
        let view = self.presentation_fonts.borrow();
        let mut shown = view
            .fonts
            .iter()
            .filter(|font| !view.missing_only || choosable(font));
        shown
            .nth(usize::try_from(row).ok()?)
            .map(|font| font.name.clone())
    }

    /// Uses `replacement` or the font file `file` for the font in `row`,
    /// or neither, then shows the fonts again.
    fn change_presentation_font(
        &self,
        row: i32,
        replacement: Option<String>,
        file: Option<String>,
    ) {
        let Some(font) = self.presentation_font_at(row) else {
            return;
        };
        let id = self.presentation_fonts.borrow().id.clone();
        let model = self.window.global::<PresentationFontsModel<'_>>();
        model.set_busy(true);
        let operator = self.rc();
        spawn(async move {
            let change = SetPresentationFont {
                id: id.clone(),
                font,
                replacement,
                file,
            };
            if let Err(error) = operator.core.dispatch(change).await {
                operator.show_error(&error);
            }
            let ask = GetPresentationFonts { id: id.clone() };
            let fonts = operator.core.ask(ask).await.unwrap_or_default().fonts;
            // Still this presentation's dialog.
            if operator.presentation_fonts.borrow().id == id {
                operator.presentation_fonts.borrow_mut().fonts = fonts;
                operator.fill_presentation_fonts();
            }
            operator.check_listed_fonts();
            operator
                .window
                .global::<PresentationFontsModel<'_>>()
                .set_busy(false);
        });
    }

    /// Asks for the font's file, then uses it.
    fn locate_presentation_font(&self, row: i32) {
        let Some(font) = self.presentation_font_at(row) else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let chosen = pickers::open_file(
                &operator.window,
                &text.text_with("presentation-fonts-locate-title", &[("font", &font)]),
                &text.text("presentation-fonts-files"),
                FONT_FILES,
            )
            .await;
            if let Some(file) = chosen {
                let file = file.to_string_lossy().into_owned();
                operator.change_presentation_font(row, None, Some(file));
            }
        });
    }
}

/// Whether something can be chosen for `font`: it is missing, or its item
/// already chose.
fn choosable(font: &PresentationFont) -> bool {
    matches!(font.source.as_str(), "missing" | "replaced" | "added")
}

/// The installed font closest to `font`, going by its name: a serif for a
/// serif, a fixed-width font for one, else Opal's own.
fn closest(font: &str, installed: &[String]) -> String {
    let lower = font.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let first = |names: &[&str]| {
        names
            .iter()
            .find(|name| {
                installed
                    .iter()
                    .any(|found| found.eq_ignore_ascii_case(name))
            })
            .map(|name| (*name).to_owned())
    };
    let serif = [
        "serif",
        "times",
        "georgia",
        "garamond",
        "cambria",
        "palatino",
        "baskerville",
        "book",
        "minion",
        "caslon",
        "bodoni",
        "didot",
        "roman",
    ];
    let fixed = ["mono", "courier", "consolas", "menlo", "code", "typewriter"];
    let found = if has(&["sans"]) {
        None
    } else if has(&fixed) {
        first(&[
            "Menlo",
            "Consolas",
            "Liberation Mono",
            "Courier New",
            "DejaVu Sans Mono",
        ])
    } else if has(&serif) {
        first(&["Source Serif 4"])
    } else {
        None
    };
    found.unwrap_or_else(|| "Inter".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_font_goes_by_the_name() {
        let installed = ["Inter", "Menlo", "Source Serif 4"].map(str::to_owned);
        assert_eq!(closest("Gotham", &installed), "Inter");
        assert_eq!(closest("Times New Roman", &installed), "Source Serif 4");
        assert_eq!(closest("PT Serif", &installed), "Source Serif 4");
        assert_eq!(closest("Fira Sans", &installed), "Inter");
        assert_eq!(closest("Courier Prime", &installed), "Menlo");
        // Nothing fixed-width here: Opal's own.
        assert_eq!(closest("Consolas", &["Inter".to_owned()]), "Inter");
    }

    #[test]
    fn the_mark_names_a_few_missing_fonts_and_counts_the_rest() {
        let text = crate::text::localiser();
        let fonts = |names: &[&str]| {
            names
                .iter()
                .map(|&name| name.to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(fonts_problem(&text, &[]), "");
        assert_eq!(
            fonts_problem(&text, &fonts(&["Aptos"])),
            "Missing font: Aptos. Locate or replace it in Fonts."
        );
        assert_eq!(
            fonts_problem(&text, &fonts(&["Gotham Rounded", "Bebas Neue", "Aptos"])),
            "Missing fonts: Gotham Rounded, Bebas Neue, Aptos. Locate or replace them in Fonts."
        );
        assert_eq!(
            fonts_problem(&text, &fonts(&["A", "B", "C", "D", "E"])),
            "Missing fonts: A, B, C and 2 more. Locate or replace them in Fonts."
        );
        // It follows a row's other problems, on a line of its own.
        assert_eq!(with_problem("", ""), "");
        assert_eq!(with_problem("Unreadable.", ""), "Unreadable.");
        assert_eq!(with_problem("", "Missing."), "Missing.");
        assert_eq!(
            with_problem("Unreadable.", "Missing."),
            "Unreadable.\nMissing."
        );
    }
}
