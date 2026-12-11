//! The Get a Bible dialog: freely licensed translations from fetch.bible
//! (`bible.catalogue`), each downloaded into the library with
//! `bible.download`.

use opal_api::{CatalogueBible, DownloadBible, GetBibleCatalogue, ListBibles};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Operator, spawn};
use crate::{CatalogueRow, GetBibleModel};

/// The dialog's own state.
#[derive(Default)]
pub(super) struct GetBibleView {
    /// Every translation, as the catalogue lists them.
    pub all: Vec<CatalogueBible>,
    /// What the search box holds.
    pub search: String,
    /// The translations shown, by their place in `all`.
    pub shown: Vec<usize>,
    /// The names of the Bibles already in the library.
    pub installed: Vec<String>,
}

impl Operator {
    pub(super) fn set_get_bible_texts(&self) {
        let model = self.window.global::<GetBibleModel<'_>>();
        let t = |id: &str| -> slint::SharedString { self.text.text(id).into() };
        model.set_dialog_label(t("get-bible-heading"));
        model.set_heading(t("get-bible-heading"));
        model.set_close_text(t("get-bible-close"));
        model.set_intro(t("get-bible-intro"));
        model.set_search_placeholder(t("get-bible-search"));
        model.set_download_text(t("get-bible-download"));
        model.set_installed_text(t("get-bible-installed"));
        model.set_empty_text(t("get-bible-empty"));
        model.set_loading_text(t("get-bible-loading"));
    }

    pub(super) fn connect_get_bible(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<GetBibleModel<'_>>();
        {
            let with = with.clone();
            model.on_close(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<GetBibleModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_search(move |text| {
                opal_crash::guard(|| {
                    let text = text.to_string();
                    with(&|o| {
                        o.get_bible.borrow_mut().search.clone_from(&text);
                        o.show_catalogue();
                    });
                });
            });
        }
        model.on_download(move |row| opal_crash::guard(|| with(&|o| o.download_bible(row))));
    }

    /// Opens the dialog and reads the catalogue.
    pub(super) fn open_get_bible(&self) {
        let model = self.window.global::<GetBibleModel<'_>>();
        model.set_open(true);
        model.set_status(slint::SharedString::new());
        model.set_downloading(-1);
        if !self.get_bible.borrow().all.is_empty() {
            self.show_catalogue();
            return;
        }
        model.set_loading(true);
        let operator = self.rc();
        spawn(async move {
            let catalogue = operator.core.ask(GetBibleCatalogue {}).await;
            let installed = operator.installed_bibles().await;
            let model = operator.window.global::<GetBibleModel<'_>>();
            model.set_loading(false);
            match catalogue {
                Ok(catalogue) => {
                    {
                        let mut view = operator.get_bible.borrow_mut();
                        view.all = catalogue.translations;
                        view.installed = installed;
                    }
                    operator.show_catalogue();
                }
                Err(error) => {
                    model.set_status_severity(crate::InfoSeverity::Error);
                    model.set_status(crate::text::error(&operator.text, &error).into());
                }
            }
        });
    }

    async fn installed_bibles(&self) -> Vec<String> {
        self.core
            .ask(ListBibles {})
            .await
            .map_or_default(|list| list.bibles.into_iter().map(|b| b.name).collect())
    }

    /// Shows the translations matching the search.
    fn show_catalogue(&self) {
        let rows: Vec<CatalogueRow> = {
            let mut view = self.get_bible.borrow_mut();
            let words: Vec<String> = view
                .search
                .split_whitespace()
                .map(str::to_lowercase)
                .collect();
            let shown: Vec<usize> = view
                .all
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    let haystack = format!(
                        "{} {} {} {} {}",
                        t.name,
                        t.local_name.as_deref().unwrap_or_default(),
                        t.abbreviation,
                        t.language_name,
                        t.language
                    )
                    .to_lowercase();
                    words.iter().all(|w| haystack.contains(w.as_str()))
                })
                .map(|(at, _)| at)
                .collect();
            view.shown = shown;
            view.shown
                .iter()
                .map(|&at| {
                    let t = &view.all[at];
                    CatalogueRow {
                        name: format!("{} ({})", t.name, t.abbreviation).into(),
                        detail: self.catalogue_detail(t).into(),
                        licence: if t.attribution.is_empty()
                            || t.attribution.eq_ignore_ascii_case("public domain")
                        {
                            t.licence.clone()
                        } else {
                            format!("{} · {}", t.licence, t.attribution)
                        }
                        .into(),
                        installed: view.installed.contains(&t.name),
                    }
                })
                .collect()
        };
        self.window
            .global::<GetBibleModel<'_>>()
            .set_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// "English · 2020 · All 66 books", in the interface's words.
    fn catalogue_detail(&self, t: &CatalogueBible) -> String {
        let mut parts = vec![match &t.local_name {
            Some(local) => format!("{} · {local}", t.language_name),
            None => t.language_name.clone(),
        }];
        if let Some(year) = t.year {
            parts.push(year.to_string());
        }
        parts.push(if t.whole {
            self.text.text("get-bible-whole")
        } else {
            self.text
                .text_with("get-bible-some", &[("count", &t.books.to_string())])
        });
        parts.join(" · ")
    }

    /// Downloads the translation in row `row`.
    fn download_bible(&self, row: i32) {
        let Some(found) = usize::try_from(row).ok().and_then(|row| {
            let view = self.get_bible.borrow();
            view.shown.get(row).map(|&at| view.all[at].clone())
        }) else {
            return;
        };
        let model = self.window.global::<GetBibleModel<'_>>();
        model.set_downloading(row);
        model.set_status_severity(crate::InfoSeverity::Informational);
        model.set_status(
            self.text
                .text_with("get-bible-downloading", &[("name", &found.name)])
                .into(),
        );
        let operator = self.rc();
        spawn(async move {
            let result = operator
                .core
                .dispatch(DownloadBible {
                    translation: found.id.clone(),
                })
                .await;
            let model = operator.window.global::<GetBibleModel<'_>>();
            model.set_downloading(-1);
            match result {
                Ok(_) => {
                    model.set_status_severity(crate::InfoSeverity::Success);
                    model.set_status(
                        operator
                            .text
                            .text_with("get-bible-added", &[("name", &found.name)])
                            .into(),
                    );
                    let installed = operator.installed_bibles().await;
                    operator.get_bible.borrow_mut().installed = installed;
                    operator.show_catalogue();
                    operator.refresh_bibles().await;
                }
                Err(error) => {
                    model.set_status_severity(crate::InfoSeverity::Error);
                    model.set_status(crate::text::error(&operator.text, &error).into());
                }
            }
        });
    }
}
