//! Manage Bibles: the library's Bibles in one dialog, opened from the Bible
//! panel's toolbar, Settings › Bibles and Search.
//!
//! Adding (`bible.download` through Get a Bible…, `bible.import` through a
//! file picker, `bible.add_bundled`) and Details… (`bible.set_details`) act
//! at once, as they do from the panel. Which Bible is the default and which
//! are removed wait for OK (`settings.set_bible_choice` through the panel's
//! choice, then `bible.remove`); Cancel drops them. Remove… asks first,
//! naming the services with passages from it (`bible.usage`).

use opal_api::{BibleSummary, GetBibleUsage, ListBibles, RemoveBible};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::app::Question;
use super::ccli::column;
use super::{Operator, spawn};
use crate::{BibleModel, BiblesModel, MenuFlyoutItem, TableRow};

/// What the Add menu offers, in order.
const ADD_MENU: [&str; 3] = [
    "bibles-add-download",
    "bibles-add-import",
    "bibles-add-free",
];

/// The dialog's own state.
#[derive(Debug, Default)]
pub(super) struct BiblesView {
    /// The Bibles shown, in the table's order (those removed left out).
    bibles: Vec<BibleSummary>,
    /// The default when the dialog opened, and as it is now.
    opened_default: Option<String>,
    default: Option<String>,
    /// Bibles to remove at OK.
    removing: Vec<String>,
}

impl BiblesView {
    /// The Bibles still shown.
    fn shown(&self) -> impl Iterator<Item = &BibleSummary> {
        self.bibles
            .iter()
            .filter(|bible| !self.removing.contains(&bible.id))
    }
}

/// Whether `bible` is one of Opal's own, by name (as the core tells
/// them apart when it installs them).
fn is_bundled(bible: &BibleSummary) -> bool {
    opal_bible::bundled::LISTED
        .iter()
        .any(|(_, _, name)| *name == bible.name)
}

/// Whether Install Bibles has anything to add: one of Opal's own Bibles
/// isn't among `shown`.
fn can_install(shown: &[&BibleSummary]) -> bool {
    opal_bible::bundled::LISTED
        .iter()
        .any(|(_, _, name)| !shown.iter().any(|bible| bible.name == *name))
}

/// The table's rows: abbreviation, name, language, books, paragraphs, the
/// words of Jesus, headings, footnotes and whether it's the default
/// (marked, with a badge).
pub(super) fn rows(
    bibles: &[&BibleSummary],
    default: Option<&str>,
    language: &dyn Fn(&str) -> String,
    words: [&str; 3],
) -> Vec<TableRow> {
    let [yes, no, badge] = words;
    bibles
        .iter()
        .map(|bible| {
            let is_default = default == Some(bible.id.as_str());
            let cells: Vec<SharedString> = vec![
                bible.abbreviation.as_str().into(),
                bible.name.as_str().into(),
                bible.language.as_deref().map_or_default(language).into(),
                bible.books.to_string().into(),
                if bible.paragraphs { yes } else { no }.into(),
                if bible.words_of_jesus { yes } else { no }.into(),
                if bible.headings { yes } else { no }.into(),
                if bible.notes { yes } else { no }.into(),
                if is_default { badge } else { "" }.into(),
            ];
            TableRow {
                cells: ModelRc::new(VecModel::from(cells)),
                marked: is_default,
                tip: bible.attribution.as_deref().unwrap_or_default().into(),
                ..TableRow::default()
            }
        })
        .collect()
}

impl Operator {
    pub(super) fn set_bibles_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let model = self.window.global::<BiblesModel<'_>>();
        model.set_heading(t("bibles-heading"));
        model.set_table_label(t("bibles-heading"));
        model.set_empty_text(t("bibles-empty"));
        model.set_add_text(t("bibles-add"));
        model.set_default_text(t("bibles-set-default"));
        model.set_details_text(t("bibles-details"));
        model.set_remove_text(t("bibles-remove"));
        model.set_more_text(t("bibles-more"));
        model.set_cancel_text(t("bibles-cancel"));
        model.set_ok_text(t("bibles-ok"));
        model.set_columns(ModelRc::new(VecModel::from(vec![
            column(t("bibles-column-short"), 104.0, false, 3),
            column(t("bibles-column-name"), 0.0, false, 0),
            column(t("bibles-column-language"), 100.0, false, 0),
            column(t("bibles-column-books"), 64.0, true, 0),
            column(t("bibles-column-paragraphs"), 92.0, false, 1),
            column(t("bibles-column-words-of-jesus"), 100.0, false, 1),
            column(t("bibles-column-headings"), 84.0, false, 1),
            column(t("bibles-column-notes"), 84.0, false, 1),
            column(t("bibles-column-default"), 72.0, false, 1),
        ])));
        self.show_add_menu(true);
        self.window
            .global::<BibleModel<'_>>()
            .set_manage_text(t("bibles-manage"));
        self.window
            .global::<crate::SettingsModel<'_>>()
            .on_manage_bibles({
                let weak = self.this.clone();
                move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.open_bibles();
                        }
                    });
                }
            });
    }

    pub(super) fn connect_bibles(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<BiblesModel<'_>>();
        {
            let with = with.clone();
            model.on_add_chosen(move |index| {
                opal_crash::guard(|| with(&|o| o.bibles_add(index)));
            });
        }
        {
            let with = with.clone();
            model.on_selection_changed(move |_| {
                opal_crash::guard(|| with(&Operator::show_bibles_choice));
            });
        }
        {
            let with = with.clone();
            model.on_set_default(move |row| {
                opal_crash::guard(|| with(&|o| o.bibles_set_default(row)));
            });
        }
        {
            let with = with.clone();
            model.on_details(move |row| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.bibles_at(row) {
                            o.open_details_of(&id);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_remove(move |row| opal_crash::guard(|| with(&|o| o.ask_remove_bible(row))));
        }
        {
            let with = with.clone();
            model.on_cancelled(move || opal_crash::guard(|| with(&Operator::close_bibles)));
        }
        model.on_accepted(move || opal_crash::guard(|| with(&Operator::apply_bibles)));
        let panel = self.window.global::<BibleModel<'_>>();
        let weak = self.this.clone();
        panel.on_manage(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.open_bibles();
                }
            });
        });
    }

    /// Opens Manage Bibles on the library's Bibles, the default chosen.
    pub(super) fn open_bibles(&self) {
        let default = self.bible.borrow().chosen_bible();
        {
            let mut view = self.bibles_view.borrow_mut();
            *view = BiblesView {
                opened_default: default.clone(),
                default,
                ..BiblesView::default()
            };
        }
        let model = self.window.global::<BiblesModel<'_>>();
        model.set_selected(-1);
        model.set_open(true);
        let operator = self.rc();
        spawn(async move { operator.refresh_bibles_table().await });
    }

    /// Reads the Bibles again (one was added or changed) and shows them,
    /// keeping the one chosen.
    pub(super) async fn refresh_bibles_table(&self) {
        if !self.window.global::<BiblesModel<'_>>().get_open() {
            return;
        }
        let bibles = self
            .core
            .ask(ListBibles {})
            .await
            .map_or_default(|list| list.bibles);
        let chosen = self.bibles_at(self.window.global::<BiblesModel<'_>>().get_selected());
        {
            let mut view = self.bibles_view.borrow_mut();
            view.bibles = bibles;
            // One removed from elsewhere is gone already.
            let have: Vec<String> = view.bibles.iter().map(|b| b.id.clone()).collect();
            view.removing.retain(|id| have.contains(id));
            if view.default.as_ref().is_some_and(|id| !have.contains(id)) {
                view.default = None;
            }
        }
        self.show_bibles(chosen.as_deref());
    }

    /// Shows the table, choosing `chosen` (else the first).
    fn show_bibles(&self, chosen: Option<&str>) {
        let model = self.window.global::<BiblesModel<'_>>();
        let view = self.bibles_view.borrow();
        let shown: Vec<&BibleSummary> = view.shown().collect();
        let yes = self.text.text("bibles-yes");
        let no = self.text.text("bibles-no");
        let badge = self.text.text("bibles-default");
        let language = |tag: &str| {
            super::translations::language_name(&opal_model::LanguageTag::from(tag), &[])
        };
        let table = rows(
            &shown,
            view.default.as_deref(),
            &language,
            [&yes, &no, &badge],
        );
        let at = chosen
            .and_then(|id| shown.iter().position(|b| b.id == id))
            .or((!shown.is_empty()).then_some(0));
        let install = can_install(&shown);
        drop(view);
        self.show_add_menu(install);
        model.set_rows(ModelRc::new(VecModel::from(table)));
        model.set_selected(at.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        self.show_bibles_choice();
    }

    /// The Add menu; Install Bibles is off when the table has all of
    /// Opal's own Bibles.
    fn show_add_menu(&self, install: bool) {
        let menu: Vec<MenuFlyoutItem> = ADD_MENU
            .iter()
            .map(|id| MenuFlyoutItem {
                text: self.text.text(id).into(),
                enabled: *id != "bibles-add-free" || install,
                ..MenuFlyoutItem::default()
            })
            .collect();
        self.window
            .global::<BiblesModel<'_>>()
            .set_add_menu(ModelRc::new(VecModel::from(menu)));
    }

    /// Whether the chosen row is the default already (Set as default is
    /// off then).
    fn show_bibles_choice(&self) {
        let model = self.window.global::<BiblesModel<'_>>();
        let chosen = self.bibles_at(model.get_selected());
        let default = self.bibles_view.borrow().default.clone();
        model.set_chosen_is_default(chosen.is_some() && chosen == default);
    }

    /// The id of the Bible in table row `row`.
    fn bibles_at(&self, row: i32) -> Option<String> {
        let view = self.bibles_view.borrow();
        let row = usize::try_from(row).ok()?;
        view.shown().nth(row).map(|bible| bible.id.clone())
    }

    fn bibles_add(&self, index: i32) {
        match index {
            0 => self.open_get_bible(),
            1 => self.bible_import(),
            2 => self.install_bundled_here(),
            _ => {}
        }
    }

    /// Install Bibles: Opal's own Bibles come back. One removed in this
    /// dialog is still in the library until OK, so it stays instead (the
    /// core would skip it); the rest are added at once.
    fn install_bundled_here(&self) {
        let restored = {
            let mut view = self.bibles_view.borrow_mut();
            let before = view.removing.len();
            let bundled: Vec<String> = view
                .bibles
                .iter()
                .filter(|bible| is_bundled(bible))
                .map(|bible| bible.id.clone())
                .collect();
            view.removing.retain(|id| !bundled.contains(id));
            view.removing.len() != before
        };
        if restored {
            let chosen = self.bibles_at(self.window.global::<BiblesModel<'_>>().get_selected());
            self.show_bibles(chosen.as_deref());
        }
        self.dispatch(opal_api::AddBundledBibles { bible: None }.into());
    }

    fn bibles_set_default(&self, row: i32) {
        let Some(id) = self.bibles_at(row) else {
            return;
        };
        self.bibles_view.borrow_mut().default = Some(id.clone());
        self.show_bibles(Some(&id));
    }

    /// Remove…: asks first, naming the services with passages from it.
    pub(super) fn ask_remove_bible(&self, row: i32) {
        let Some(id) = self.bibles_at(row) else {
            return;
        };
        let name = self
            .bibles_view
            .borrow()
            .bibles
            .iter()
            .find(|b| b.id == id)
            .map_or_default(|b| b.name.clone());
        let operator = self.rc();
        spawn(async move {
            let usage = operator
                .core
                .ask(GetBibleUsage { bible: id.clone() })
                .await
                .unwrap_or_default();
            let text = &operator.text;
            let titles: Vec<String> = usage
                .services
                .iter()
                .map(|service| format!("“{}”", service.title))
                .collect();
            let body = if titles.is_empty() {
                text.text("bibles-remove-body")
            } else {
                format!(
                    "{}\n{}",
                    text.text_with(
                        "bibles-remove-used",
                        &[("count", &titles.len().to_string())],
                    ),
                    titles.join("\n")
                )
            };
            operator.ask_question(
                Question::RemoveBible(id),
                &text.text_with("bibles-remove-heading", &[("name", &name)]),
                &body,
                &text.text("bibles-remove-confirm"),
                &text.text("bibles-cancel"),
            );
        });
    }

    /// Remove… was confirmed: the Bible leaves the table, and goes at OK.
    pub(super) fn remove_bible_confirmed(&self, id: String) {
        let row = self.window.global::<BiblesModel<'_>>().get_selected();
        {
            let mut view = self.bibles_view.borrow_mut();
            if view.default.as_ref() == Some(&id) {
                view.default = None;
            }
            view.removing.push(id);
        }
        let next = self
            .bibles_at(row)
            .or_else(|| self.bibles_at(row.saturating_sub(1)));
        self.show_bibles(next.as_deref());
    }

    fn close_bibles(&self) {
        self.window.global::<BiblesModel<'_>>().set_open(false);
        *self.bibles_view.borrow_mut() = BiblesView::default();
    }

    /// OK: the default, then the removals.
    fn apply_bibles(&self) {
        let view = std::mem::take(&mut *self.bibles_view.borrow_mut());
        self.window.global::<BiblesModel<'_>>().set_open(false);
        if view.default != view.opened_default
            && let Some(id) = &view.default
        {
            self.choose_bible(id);
        }
        let operator = self.rc();
        spawn(async move {
            for bible in view.removing {
                if let Err(error) = operator.core.dispatch(RemoveBible { bible }).await {
                    operator.show_error(&error);
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    fn bible(id: &str, name: &str, paragraphs: bool) -> BibleSummary {
        BibleSummary {
            id: id.into(),
            name: name.into(),
            abbreviation: id.to_uppercase(),
            language: Some("en".into()),
            attribution: None,
            copyright: None,
            paragraphs,
            words_of_jesus: false,
            headings: false,
            notes: false,
            books: 66,
        }
    }

    #[test]
    fn install_bibles_has_something_to_add_until_all_of_opals_own_are_there() {
        let own: Vec<BibleSummary> = opal_bible::bundled::LISTED
            .iter()
            .map(|(file, _, name)| bible(file, name, true))
            .collect();
        let all: Vec<&BibleSummary> = own.iter().collect();
        assert!(own.iter().all(is_bundled));
        assert!(!can_install(&all));
        assert!(can_install(&all[1..]));
        assert!(can_install(&[]));
        assert!(!is_bundled(&bible("mine", "My Bible", false)));
    }

    #[test]
    fn the_default_bible_is_marked_with_a_badge() {
        let mut web = bible("web", "World English Bible", true);
        web.words_of_jesus = true;
        web.notes = true;
        let kjv = bible("kjv", "King James Version", false);
        let language = |_: &str| "English".to_owned();
        let table = rows(
            &[&web, &kjv],
            Some("kjv"),
            &language,
            ["Yes", "No", "Default"],
        );
        let cells = |row: &TableRow| -> Vec<String> {
            row.cells.iter().map(|cell| cell.to_string()).collect()
        };
        assert_eq!(
            cells(&table[0]),
            [
                "WEB",
                "World English Bible",
                "English",
                "66",
                "Yes",
                "Yes",
                "No",
                "Yes",
                ""
            ]
        );
        assert!(!table[0].marked);
        assert_eq!(cells(&table[1])[4..], ["No", "No", "No", "No", "Default"]);
        assert!(table[1].marked);
    }
}
