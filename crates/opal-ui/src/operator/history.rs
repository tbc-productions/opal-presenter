//! An item's history (`item.show_history`): the versions its library
//! keeps, the chosen one's details and words, comparing it with the
//! current one, bringing it back, copying it to another library or saving
//! it as a copy. The editor shows it as its History page; items with no
//! editor show it in a dialog in the operator window. Each has its own
//! `HistoryModel` and its own `HistoryView`.

use std::collections::HashMap;
use std::rc::Rc;

use opal_api::{
    ApiError, CompareVersions, CopyItems, CopyVersionAsNew, Event, GetItemTheme, GetVersion,
    ItemVersionInfo, ListVersions, MakeVersionCurrent, VersionComparison,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{
    HistoryCompared, HistoryComparedSection, HistoryDetail, HistoryModel, HistorySection,
    HistoryVersion,
};

/// Where a history shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The dialog, in the operator window.
    Dialog,
    /// The editor's History page.
    Editor,
}

impl Place {
    pub(super) const BOTH: [Self; 2] = [Self::Dialog, Self::Editor];
}

/// An open history: which item, and its versions as listed.
#[derive(Default)]
pub(super) struct HistoryView {
    id: Option<String>,
    /// Another library the item is in (What's new), by folder; `None` for
    /// the open one. Its history is only looked at.
    library: Option<String>,
    title: String,
    versions: Vec<ItemVersionInfo>,
    /// Kept versions' custom slides as drawn, by version.
    pictures: HashMap<String, Rc<Pictures>>,
}

/// A version's slides drawn with its theme, by section id and slide.
type Pictures = HashMap<(String, usize), slint::Image>;

/// The size slides are drawn at for History: twice the widest card.
const PICTURE_SIZE: (u32, u32) = (400, 225);

/// The dialog's history and the editor page's.
#[derive(Default)]
pub(super) struct HistoryViews {
    dialog: HistoryView,
    editor: HistoryView,
}

impl HistoryViews {
    const fn at(&self, place: Place) -> &HistoryView {
        match place {
            Place::Dialog => &self.dialog,
            Place::Editor => &self.editor,
        }
    }

    const fn at_mut(&mut self, place: Place) -> &mut HistoryView {
        match place {
            Place::Dialog => &mut self.dialog,
            Place::Editor => &mut self.editor,
        }
    }
}

impl Operator {
    /// The `HistoryModel` of the window at `place`.
    fn history_model(&self, place: Place) -> HistoryModel<'_> {
        match place {
            Place::Dialog => self.window.global::<HistoryModel<'_>>(),
            Place::Editor => self.editor_window.global::<HistoryModel<'_>>(),
        }
    }

    pub(super) fn connect_history(&self) {
        for place in Place::BOTH {
            self.connect_history_at(place);
        }
    }

    fn connect_history_at(&self, place: Place) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.history_model(place);
        model.set_dialog_label(t("history-label"));
        model.set_empty_text(t("history-empty"));
        model.set_current_text(t("history-current"));
        model.set_compare_text(t("history-compare"));
        model.set_make_current_text(t("history-make-current"));
        model.set_copy_to_text(t("history-copy-to"));
        model.set_save_copy_text(t("history-save-copy"));
        model.set_more_text(t("history-more"));
        model.set_close_text(t("history-close"));
        model.set_same_text(t("history-same"));
        model.set_missing_text(t("history-missing"));
        model.set_different_text(t("history-different"));
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_choose(move |row| {
                opal_crash::guard(|| with(&|o| o.choose_version(place, row)));
            });
        }
        {
            let with = with.clone();
            model.on_compare(move |on| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.history_model(place).set_comparing(on);
                        if on {
                            o.load_comparison(place);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_make_current(move || {
                opal_crash::guard(|| with(&|o| o.make_version_current(place)));
            });
        }
        {
            let with = with.clone();
            model.on_copy_to(move |target| {
                opal_crash::guard(|| with(&|o| o.copy_version_to(place, target)));
            });
        }
        {
            let with = with.clone();
            model.on_save_copy(move || {
                opal_crash::guard(|| with(&|o| o.save_version_copy(place)));
            });
        }
        model.on_close(move || {
            opal_crash::guard(|| with(&|o| o.close_history(place)));
        });
    }

    /// Stops following the history at `place`, and closes the dialog.
    pub(super) fn close_history(&self, place: Place) {
        *self.history.borrow_mut().at_mut(place) = HistoryView::default();
        let model = self.history_model(place);
        model.set_comparing(false);
        model.set_open(false);
    }

    /// Compares the chosen version with the item as it is now.
    fn load_comparison(&self, place: Place) {
        let Some((id, version, _)) = self.chosen_version(place) else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let compared = match operator
                .core
                .ask(CompareVersions {
                    id,
                    version: version.clone(),
                    other: None,
                    library: operator.history_library(place),
                })
                .await
            {
                Ok(compared) => compared,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            if operator.chosen_version(place).map(|(_, v, _)| v) != Some(version.clone()) {
                return;
            }
            operator.show_comparison(place, &compared, None);
            // Custom slides then show drawn with their themes.
            let Some(chosen) = operator.draw_version(place, Some(&version)).await else {
                return;
            };
            let Some(current) = operator.draw_version(place, None).await else {
                return;
            };
            if operator.chosen_version(place).map(|(_, v, _)| v) != Some(version.clone()) {
                return;
            }
            operator.show_comparison(place, &compared, Some((&chosen, &current)));
        });
    }

    fn show_comparison(
        &self,
        place: Place,
        compared: &VersionComparison,
        drawn: Option<(&Drawn, &Drawn)>,
    ) {
        let t = &self.text;
        let model = self.history_model(place);
        let details: Vec<HistoryCompared> = compared
            .details
            .iter()
            .map(|detail| HistoryCompared {
                key: match &detail.arrangement {
                    Some(name) => t.text_with("history-detail-order", &[("name", name.as_str())]),
                    None => t.text(&format!("history-detail-{}", detail.field)),
                }
                .into(),
                version: detail.version.clone().unwrap_or_default().into(),
                other: detail.other.clone().unwrap_or_default().into(),
            })
            .collect();
        let slides = |side: &Option<Vec<String>>| {
            ModelRc::new(VecModel::from(
                side.iter()
                    .flatten()
                    .map(SharedString::from)
                    .collect::<Vec<_>>(),
            ))
        };
        let pictures = |side: Option<&Drawn>, name: &str| {
            side.map_or_else(ModelRc::default, |drawn| drawn.section(name))
        };
        let sections: Vec<HistoryComparedSection> = compared
            .sections
            .iter()
            .map(|section| HistoryComparedSection {
                name: section.name.clone().into(),
                version: slides(&section.version),
                other: slides(&section.other),
                version_pictures: pictures(drawn.map(|d| d.0), &section.name),
                other_pictures: pictures(drawn.map(|d| d.1), &section.name),
                version_missing: section.version.is_none(),
                other_missing: section.other.is_none(),
                changed: section.changed,
                restyled: section.restyled,
            })
            .collect();
        model.set_compared_details(ModelRc::new(VecModel::from(details)));
        model.set_compared_sections(ModelRc::new(VecModel::from(sections)));
        model.set_compared_same(compared.same);
    }

    /// Opens item `id`'s history: on the editor's History page for an
    /// item the editor changes, else in the dialog.
    pub(super) fn open_history(&self, id: String) {
        let operator = self.rc();
        spawn(async move {
            let kind = match operator
                .core
                .ask(opal_api::GetItem { id: id.clone() })
                .await
            {
                Ok(details) => details.info.kind,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            if super::item_details::in_dialog(&kind) {
                operator.show_history(Place::Dialog, id);
            } else {
                operator.open_history_page(id);
            }
        });
    }

    /// Shows item `id`'s history at `place`, newest version chosen.
    pub(super) fn show_history(&self, place: Place, id: String) {
        self.show_history_in(place, id, None);
    }

    /// Shows the history of item `id` of the library at folder `library`
    /// (the open one when `None`) at `place`, newest version chosen. Another
    /// library's history is only looked at: nothing is made current, copied
    /// or saved from it.
    pub(super) fn show_history_in(&self, place: Place, id: String, library: Option<String>) {
        let looking_only = library.is_some();
        let same = {
            let views = self.history.borrow();
            let view = views.at(place);
            view.id.as_ref() == Some(&id) && view.library == library
        };
        if !same {
            {
                let mut views = self.history.borrow_mut();
                let view = views.at_mut(place);
                view.id = Some(id);
                view.library = library;
                view.pictures.clear();
            }
            self.history_model(place).set_comparing(false);
        }
        self.history_model(place).set_looking_only(looking_only);
        self.load_versions(place, 0);
    }

    /// The other library the history at `place` is of, if any.
    fn history_library(&self, place: Place) -> Option<String> {
        self.history.borrow().at(place).library.clone()
    }

    /// Follows the item at either place changing (a version made current,
    /// or a save elsewhere) or going.
    pub(super) fn history_event(&self, event: &Event) {
        for place in Place::BOTH {
            let open = self.history.borrow().at(place).id.clone();
            let Some(open) = open else {
                continue;
            };
            // A theme may have changed: slides are drawn again.
            if matches!(event, Event::LibraryItemChanged { .. }) {
                self.history.borrow_mut().at_mut(place).pictures.clear();
            }
            // Another library's history doesn't follow the open one.
            if self.history.borrow().at(place).library.is_some() {
                continue;
            }
            match event {
                Event::LibraryItemChanged { id, .. } if *id == open => {
                    self.load_versions(place, 0);
                }
                Event::LibraryItemRemoved { id, .. } if *id == open => {
                    self.close_history(place);
                }
                Event::LibraryOpened { .. } => self.close_history(place),
                _ => {}
            }
        }
    }

    /// The libraries Copy to library offers, as the library's menu does.
    pub(super) fn show_copy_targets(&self, place: Place) {
        let names = self
            .window
            .global::<crate::LibraryModel<'_>>()
            .get_copy_targets();
        self.history_model(place).set_copy_targets(names);
    }

    /// Lists the versions of the item at `place` and chooses row `chosen`.
    fn load_versions(&self, place: Place, chosen: usize) {
        let Some(id) = self.history.borrow().at(place).id.clone() else {
            return;
        };
        self.show_copy_targets(place);
        let library = self.history_library(place);
        let operator = self.rc();
        spawn(async move {
            let (title, listed) = match operator.read_history(&id, library).await {
                Ok(read) => read,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            // Another item may have been opened meanwhile.
            if operator.history.borrow().at(place).id.as_ref() != Some(&id) {
                return;
            }
            let t = &operator.text;
            let model = operator.history_model(place);
            model.set_heading(
                t.text_with("history-heading", &[("title", title.as_str())])
                    .into(),
            );
            model.set_keeps_text(
                t.text_with(
                    "history-keeps",
                    &[("count", &listed.versions_to_keep.to_string())],
                )
                .into(),
            );
            let now = jiff::ZonedDateTime::now();
            // While fewer are kept than the library keeps, none has gone:
            // the oldest is the one that added the item.
            let all_kept = listed.versions.len()
                < usize::try_from(listed.versions_to_keep).unwrap_or(usize::MAX);
            let oldest = listed.versions.len().saturating_sub(1);
            let rows: Vec<HistoryVersion> = listed
                .versions
                .iter()
                .enumerate()
                .map(|(row, version)| {
                    let who = version
                        .by
                        .clone()
                        .unwrap_or_else(|| t.text("history-unknown"));
                    // The oldest kept version, when it is the first one,
                    // says who added the item.
                    let who = if all_kept && row == oldest && version.copied_from.is_none() {
                        t.text_with("history-added-by", &[("who", who.as_str())])
                    } else {
                        who
                    };
                    let when =
                        when_text(t, version.at.as_deref().unwrap_or(&version.arrived), &now);
                    let from = version.copied_from.as_deref().map_or_default(|library| {
                        t.text_with("history-copied-from", &[("library", library)])
                    });
                    let label = if version.current {
                        t.text_with(
                            "history-version-current-label",
                            &[("who", who.as_str()), ("when", when.as_str())],
                        )
                    } else {
                        t.text_with(
                            "history-version-label",
                            &[("who", who.as_str()), ("when", when.as_str())],
                        )
                    };
                    HistoryVersion {
                        who: who.into(),
                        when: when.into(),
                        from: from.into(),
                        current: version.current,
                        label: label.into(),
                    }
                })
                .collect();
            let count = rows.len();
            model.set_versions(ModelRc::new(VecModel::from(rows)));
            {
                let mut views = operator.history.borrow_mut();
                let view = views.at_mut(place);
                view.title = title;
                view.versions = listed.versions;
            }
            model.set_open(true);
            if count == 0 {
                model.set_selected(-1);
                model.set_chosen_heading(SharedString::new());
                model.set_details(ModelRc::default());
                model.set_sections(ModelRc::default());
            } else {
                operator.choose_version(place, i32::try_from(chosen.min(count - 1)).unwrap_or(0));
            }
        });
    }

    /// Item `id`'s title and kept versions, in the library at folder
    /// `library` (the open one when `None`).
    async fn read_history(
        &self,
        id: &str,
        library: Option<String>,
    ) -> Result<(String, opal_api::ItemVersions), ApiError> {
        let item = self
            .core
            .ask(opal_api::GetItemPreview {
                id: id.to_owned(),
                library: library.clone(),
                arrangement: None,
            })
            .await?;
        let listed = self
            .core
            .ask(ListVersions {
                id: id.to_owned(),
                library,
            })
            .await?;
        Ok((item.title, listed))
    }

    /// Shows version `row` of the item at `place`.
    fn choose_version(&self, place: Place, row: i32) {
        let (id, version, current) = {
            let views = self.history.borrow();
            let view = views.at(place);
            let Some(id) = view.id.clone() else {
                return;
            };
            let Some(version) = usize::try_from(row)
                .ok()
                .and_then(|row| view.versions.get(row))
            else {
                return;
            };
            (id, version.version.clone(), version.current)
        };
        let model = self.history_model(place);
        model.set_selected(row);
        let heading = if current {
            self.text.text("history-current-version")
        } else {
            slint::Model::row_data(&model.get_versions(), usize::try_from(row).unwrap_or(0))
                .map_or_default(|v| format!("{} · {}", v.who, v.when))
        };
        model.set_chosen_heading(heading.into());
        let operator = self.rc();
        spawn(async move {
            let shown = match operator
                .core
                .ask(GetVersion {
                    id,
                    version: version.clone(),
                    library: operator.history_library(place),
                })
                .await
            {
                Ok(shown) => shown,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            let model = operator.history_model(place);
            // Another row may have been chosen while this one was read.
            let still = usize::try_from(model.get_selected()).ok().and_then(|row| {
                operator
                    .history
                    .borrow()
                    .at(place)
                    .versions
                    .get(row)
                    .map(|v| v.version.clone())
            }) == Some(version.clone());
            if !still {
                return;
            }
            if model.get_comparing() && !current {
                operator.load_comparison(place);
            }
            let (details, sections) = describe(&operator.text, &shown.item, None);
            model.set_details(ModelRc::new(VecModel::from(details)));
            model.set_sections(ModelRc::new(VecModel::from(sections)));
            // Custom slides then show drawn with their theme.
            let Some(drawn) = operator.draw_version(place, Some(&version)).await else {
                return;
            };
            if operator.chosen_version(place).map(|(_, v, _)| v) != Some(version.clone()) {
                return;
            }
            let (_, sections) = describe(&operator.text, &shown.item, Some(&drawn));
            model.set_sections(ModelRc::new(VecModel::from(sections)));
        });
    }

    /// Version `version` of the item at `place` (the item as it is now
    /// when `None`), drawn slide by slide with the theme it chooses, when
    /// it is custom slides on the editor's History page: songs show their
    /// words. Drawn once for each version.
    async fn draw_version(&self, place: Place, version: Option<&String>) -> Option<Drawn> {
        if place != Place::Editor {
            return None;
        }
        let (id, key) = {
            let views = self.history.borrow();
            let view = views.at(place);
            let key = match version {
                Some(version) => Some(version.clone()),
                None => view
                    .versions
                    .iter()
                    .find(|v| v.current)
                    .map(|v| v.version.clone()),
            };
            (view.id.clone()?, key)
        };
        let json = match version {
            Some(version) => {
                self.core
                    .ask(GetVersion {
                        id: id.clone(),
                        version: version.clone(),
                        library: None,
                    })
                    .await
                    .ok()?
                    .item
            }
            None => {
                self.core
                    .ask(opal_api::GetItem { id: id.clone() })
                    .await
                    .ok()?
                    .item
            }
        };
        let item = opal_model::Item::from_slice(&serde_json::to_vec(&json).ok()?)
            .ok()?
            .item;
        if item.kind() != opal_model::Kind::Slides {
            return None;
        }
        let held = key
            .as_ref()
            .and_then(|key| self.history.borrow().at(place).pictures.get(key).cloned());
        let pictures = if let Some(held) = held {
            held
        } else {
            let theme = self
                .core
                .ask(GetItemTheme {
                    id: id.clone(),
                    unsaved: true,
                    theme: item
                        .theme
                        .as_ref()
                        .and_then(|theme| theme.theme.as_ref())
                        .map(ToString::to_string),
                })
                .await
                .ok()
                .and_then(|theme| {
                    let source = opal_model::theme::ThemeSource::from_name(&theme.source)?;
                    let bytes = serde_json::to_vec(&theme.item?).ok()?;
                    Some((opal_model::Item::from_slice(&bytes).ok()?.item, source))
                });
            let root = self
                .library
                .borrow()
                .info()
                .map(|info| std::path::PathBuf::from(info.root));
            // Opal's built-in theme when the library gives none.
            let basic = opal_model::theme::ThemeContent::basic();
            let content = theme
                .as_ref()
                .and_then(|(theme, _)| crate::editing::theme::content(theme))
                .unwrap_or(&basic);
            let videos = slide_videos(&item, content, root.as_deref()).await;
            let drawn = self.editor.borrow_mut().theme_editor.previewer.every_slide(
                &item,
                theme.as_ref().map(|(item, source)| (item, *source)),
                root.as_deref(),
                &videos,
                PICTURE_SIZE,
            );
            let drawn = Rc::new(drawn);
            let mut views = self.history.borrow_mut();
            let view = views.at_mut(place);
            // Another item may have been opened meanwhile.
            if view.id.as_ref() == Some(&id)
                && let Some(key) = key
            {
                view.pictures.insert(key, drawn.clone());
            }
            drawn
        };
        Some(Drawn { item, pictures })
    }

    fn chosen_version(&self, place: Place) -> Option<(String, String, String)> {
        let row = self.history_model(place).get_selected();
        let views = self.history.borrow();
        let view = views.at(place);
        let version = usize::try_from(row)
            .ok()
            .and_then(|row| view.versions.get(row))?;
        Some((
            view.id.clone()?,
            version.version.clone(),
            view.title.clone(),
        ))
    }

    fn make_version_current(&self, place: Place) {
        let Some((id, version, _)) = self.chosen_version(place) else {
            return;
        };
        let by = {
            let row = self.history_model(place).get_selected();
            let views = self.history.borrow();
            usize::try_from(row)
                .ok()
                .and_then(|row| views.at(place).versions.get(row))
                .and_then(|version| version.by.clone())
        };
        let command = MakeVersionCurrent { id, version };
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(command.clone()).await {
                Ok(_) => {
                    let message = by.as_deref().map_or_else(
                        || operator.text.text("history-made-current-unnamed"),
                        |who| {
                            operator
                                .text
                                .text_with("history-made-current", &[("who", who)])
                        },
                    );
                    operator.show_message(&message, false);
                }
                Err(ApiError::NameRequired { library }) => {
                    operator.ask_contributor_name(library, Box::new(command.into()));
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Copies the chosen version to the `target`th library Copy to library
    /// offers.
    fn copy_version_to(&self, place: Place, target: i32) {
        let Some((id, version, _)) = self.chosen_version(place) else {
            return;
        };
        let Some(to) = self.copy_target(target) else {
            return;
        };
        self.dispatch(
            CopyItems {
                items: vec![id],
                to,
                from: None,
                add_anyway: false,
                version: Some(version),
                arrangements: Vec::new(),
            }
            .into(),
        );
    }

    fn save_version_copy(&self, place: Place) {
        let Some((id, version, title)) = self.chosen_version(place) else {
            return;
        };
        let title = self
            .text
            .text_with("history-copy-title", &[("title", title.as_str())]);
        let command = CopyVersionAsNew {
            id,
            version,
            title: Some(title.clone()),
        };
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(command.clone()).await {
                Err(ApiError::NameRequired { library }) => {
                    operator.ask_contributor_name(library, Box::new(command.into()));
                }
                Ok(_) => {
                    let message = operator
                        .text
                        .text_with("history-saved-copy", &[("title", title.as_str())]);
                    operator.show_message(&message, false);
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// When a version was made, as people say it: "Today 8:02 pm",
/// "Yesterday 4:15 pm", "Tue 1 Dec 4:15 pm" this year, else "1 Dec 2025".
pub(super) fn when_text(
    text: &opal_i18n::Localiser,
    at: &str,
    now: &jiff::ZonedDateTime,
) -> String {
    let Ok(stamp) = at.parse::<jiff::Timestamp>() else {
        return at.to_owned();
    };
    let local = stamp.to_zoned_datetime(now.time_zone().clone());
    let time = local.strftime("%-I:%M %P").to_string();
    let date = local.date();
    if date == now.date() {
        text.text_with("history-today", &[("time", time.as_str())])
    } else if now
        .date()
        .yesterday()
        .is_ok_and(|yesterday| yesterday == date)
    {
        text.text_with("history-yesterday", &[("time", time.as_str())])
    } else if date.year() == now.date().year() {
        format!("{} {time}", local.strftime("%a %-d %b"))
    } else {
        local.strftime("%-d %b %Y").to_string()
    }
}

/// A version's details (title, authors, copyright, CCLI number, song
/// books, order) and its words, section by section.
/// The background video behind each slide of `item` that has one, by
/// section id and slide: its theme's (`content`), or one the item chooses
/// for itself, a section or the slide. Each video's frame at its start is
/// read away from the interface, once.
async fn slide_videos(
    item: &opal_model::Item,
    content: &opal_model::theme::ThemeContent,
    root: Option<&std::path::Path>,
) -> HashMap<(String, usize), super::preview::VideoStill> {
    let mut videos = HashMap::new();
    let Some(lyrics) = item.body.lyrics() else {
        return videos;
    };
    let overrides = item.theme.as_ref().map(|theme| &theme.overrides);
    let mut wanted = Vec::new();
    for section in &lyrics.sections {
        let changes = overrides.and_then(|o| o.sections.get(&section.id));
        for at in 0..section.slides.len() {
            let mut content = content.clone();
            let slide = changes.and_then(|c| c.slides.get(&at.to_string()));
            for change in [
                overrides.and_then(|o| o.background.as_ref()),
                changes.and_then(|c| c.background.as_ref()),
                slide.and_then(|s| s.background.as_ref()),
            ]
            .into_iter()
            .flatten()
            {
                opal_model::theme::edit::apply_background_change(&mut content, change);
            }
            let Some(video) = opal_render::background_video(&content) else {
                continue;
            };
            let Some(path) =
                root.and_then(|root| super::preview::item_file(root, &item.assets, &video.asset))
            else {
                continue;
            };
            wanted.push((
                (section.id.as_str().to_owned(), at),
                super::preview::Wanted {
                    source: super::editor_video::Source::File(path),
                    start: video.start,
                    end: video.end,
                    placement: opal_render::background_video_placement(&content),
                },
            ));
        }
    }
    // Slides with the same video share its frame.
    let mut stills: HashMap<String, Option<Rc<opal_render::RgbaImage>>> = HashMap::new();
    for (key, video) in wanted {
        let same = format!("{:?}|{:?}|{:?}", video.source, video.start, video.end);
        let still = if let Some(still) = stills.get(&same) {
            still.clone()
        } else {
            let still = super::video_controls::still_frame(&video)
                .await
                .map(Rc::new);
            stills.insert(same, still.clone());
            still
        };
        if let Some(still) = still {
            videos.insert(key, (video.placement, still));
        }
    }
    videos
}

/// A version of custom slides drawn slide by slide.
struct Drawn {
    item: opal_model::Item,
    pictures: Rc<Pictures>,
}

impl Drawn {
    /// The section named `name`'s slides as drawn, lined up with its
    /// words as History lists them.
    fn section(&self, name: &str) -> ModelRc<slint::Image> {
        let section = self.item.body.lyrics().and_then(|lyrics| {
            lyrics
                .sections
                .iter()
                .find(|s| crate::editing::places::section_name(s) == name)
        });
        section.map_or_else(ModelRc::default, |section| {
            pictures_of(section, true, &self.pictures)
        })
    }
}

/// `section`'s slides as History lists them, each with where it is among
/// the section's slides, as one string of words a slide. Songs leave out
/// blank slides; custom slides keep them (`keep_blank`), since a slide
/// with no words can still have a picture or boxes.
fn listed_slides(
    section: &opal_model::Section,
    keep_blank: bool,
) -> impl Iterator<Item = (usize, SharedString)> + '_ {
    section
        .slides
        .iter()
        .map(|slide| {
            slide
                .iter()
                .map(opal_model::Line::plain_text)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .enumerate()
        .filter(move |(_, slide)| keep_blank || !slide.trim().is_empty())
        .map(|(at, slide)| (at, slide.into()))
}

/// The pictures of `section`'s slides as History lists them.
fn pictures_of(
    section: &opal_model::Section,
    keep_blank: bool,
    pictures: &Pictures,
) -> ModelRc<slint::Image> {
    let id = section.id.as_str().to_owned();
    ModelRc::new(VecModel::from(
        listed_slides(section, keep_blank)
            .map(|(at, _)| pictures.get(&(id.clone(), at)).cloned().unwrap_or_default())
            .collect::<Vec<_>>(),
    ))
}

fn describe(
    text: &opal_i18n::Localiser,
    item: &serde_json::Value,
    drawn: Option<&Drawn>,
) -> (Vec<HistoryDetail>, Vec<HistorySection>) {
    let mut details = Vec::new();
    let mut add = |key: &str, value: String| {
        if !value.trim().is_empty() {
            details.push(HistoryDetail {
                key: text.text(key).into(),
                value: value.into(),
            });
        }
    };
    let core = &item["core"];
    add("history-detail-title", string(&item["title"]));
    add(
        "history-detail-authors",
        list(&core["authors"], |author| string(&author["name"])),
    );
    add("history-detail-copyright", string(&core["copyright"]));
    add("history-detail-ccli", string(&core["ccli"]));
    add(
        "history-detail-songbooks",
        list(&core["songbooks"], |book| {
            format!("{} {}", string(&book["name"]), string(&book["entry"]))
                .trim()
                .to_owned()
        }),
    );
    let Ok(bytes) = serde_json::to_vec(item) else {
        return (details, Vec::new());
    };
    let Ok(loaded) = opal_model::Item::from_slice(&bytes) else {
        return (details, Vec::new());
    };
    let Some(lyrics) = loaded.item.body.lyrics() else {
        return (details, Vec::new());
    };
    let name_of = |id: &opal_model::SectionId| {
        lyrics
            .sections
            .iter()
            .find(|section| section.id == *id)
            .map_or_else(
                || id.as_str().to_owned(),
                crate::editing::places::section_name,
            )
    };
    for variation in &lyrics.variations {
        if let Some(order) = &variation.order {
            let order = order.iter().map(&name_of).collect::<Vec<_>>().join(", ");
            details.push(HistoryDetail {
                key: text
                    .text_with("history-detail-order", &[("name", variation.name.as_str())])
                    .into(),
                value: order.into(),
            });
        }
    }
    let keep_blank = loaded.item.kind() == opal_model::Kind::Slides;
    let sections = lyrics
        .sections
        .iter()
        .map(|section| HistorySection {
            name: crate::editing::places::section_name(section).into(),
            slides: ModelRc::new(VecModel::from(
                listed_slides(section, keep_blank)
                    .map(|(_, slide)| slide)
                    .collect::<Vec<_>>(),
            )),
            pictures: drawn.map_or_else(ModelRc::default, |drawn| {
                pictures_of(section, keep_blank, &drawn.pictures)
            }),
        })
        .collect();
    (details, sections)
}

fn string(value: &serde_json::Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn list(value: &serde_json::Value, each: impl Fn(&serde_json::Value) -> String) -> String {
    value.as_array().map_or_default(|values| {
        values
            .iter()
            .map(each)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    })
}
