//! The Themes tab's themes: live thumbnails drawn by the renderer, which
//! default each theme is (`library.set_default_theme`,
//! `library.set_bible_theme`), new themes from a starter or plain
//! (`library.new_theme`), renaming (`library.rename_item`), deleting with
//! where a theme is used (`library.theme_usage`), and importing theme
//! files (`library.import`).

use std::collections::{HashMap, HashSet};

use opal_api::{
    Command, GetItem, GetThemeUsage, ImportFiles, LibraryTab, NewTheme, RenameItem, SearchHit,
    SetBibleTheme, SetDefaultTheme,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, preview, spawn};
use crate::{LibraryModel, LibraryNew, pickers};

/// The Themes tab's place in the library's tabs.
pub(super) const THEMES: usize = 3;

/// A thumbnail's size in pixels: 16:9, twice the size it is shown at.
const THUMBNAIL: (u32, u32) = (160, 90);

/// What the Themes tab keeps beside the library's tabs.
#[derive(Default)]
pub(super) struct ThemesView {
    /// Draws the thumbnails.
    previewer: preview::Previewer,
    /// Each theme's thumbnail, with the `modified` time it was drawn for.
    thumbnails: HashMap<String, (Option<String>, slint::Image)>,
    /// Themes being drawn now.
    drawing: HashSet<String>,
    /// Themes changed since their thumbnail was drawn. A save within the
    /// same second keeps the same `modified` time, so a change is noted
    /// here too.
    stale: HashSet<String>,
}

/// Which default a theme is: songs and slides, Bible passages, both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Defaults {
    pub songs: bool,
    pub bibles: bool,
    /// Passages have no theme of their own, so they use the default too.
    pub everything: bool,
}

impl Defaults {
    /// Which default theme `id` is, from the library's themes.
    pub(super) fn of(id: &str, default: Option<&str>, bible: Option<&str>) -> Self {
        let songs = default == Some(id);
        let bibles = bible == Some(id);
        Self {
            songs,
            bibles,
            everything: songs && (bible.is_none() || bibles),
        }
    }

    /// The pill a theme's row shows, if any.
    pub(super) fn badge(self, text: &opal_i18n::Localiser) -> String {
        if self.everything {
            text.text("library-panel-use-everything")
        } else if self.songs {
            text.text("library-panel-use-songs")
        } else if self.bibles {
            text.text("library-panel-use-bibles")
        } else {
            String::new()
        }
    }
}

impl Operator {
    /// The Themes tab's words: its menu items and the starter themes the
    /// New menu offers.
    pub(super) fn set_themes_texts(&self) {
        let text = &self.text;
        let model = self.window.global::<LibraryModel<'_>>();
        let set = |id: &str| SharedString::from(text.text(id));
        model.set_rename_text(set("library-panel-rename-item"));
        model.set_rename_label(set("library-panel-rename-label"));
        model.set_use_for_text(set("library-panel-use-for"));
        model.set_use_songs_text(set("library-panel-use-songs"));
        model.set_use_bibles_text(set("library-panel-use-bibles"));
        model.set_use_everything_text(set("library-panel-use-everything"));
        model.set_starters_text(set("library-panel-new-from-starter"));
        let starters: Vec<LibraryNew> = opal_model::theme::starters()
            .into_iter()
            .map(|starter| LibraryNew {
                kind: format!("starter:{}", starter.title).into(),
                title: starter.title.into(),
            })
            .collect();
        model.set_starters(ModelRc::new(VecModel::from(starters)));
        let weak = self.this.clone();
        model.on_rename(move |tab| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.library_rename(tab);
                }
            });
        });
        let weak = self.this.clone();
        model.on_renamed(move |tab, row, title| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.library_renamed(tab, row, &title);
                }
            });
        });
        let weak = self.this.clone();
        model.on_use_theme(move |tab, which| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.use_theme(tab, which);
                }
            });
        });
    }

    /// The thumbnail drawn for theme `id`, if there is one yet.
    pub(super) fn thumbnail(&self, id: &str) -> Option<slint::Image> {
        self.themes
            .borrow()
            .thumbnails
            .get(id)
            .map(|(_, image)| image.clone())
    }

    /// Draws the thumbnails the Themes tab's themes lack (or that were
    /// drawn before a theme last changed), one at a time between frames,
    /// then shows the tab again.
    pub(super) fn draw_thumbnails(&self, hits: &[SearchHit]) {
        let wanted: Vec<(String, Option<String>)> = {
            let mut view = self.themes.borrow_mut();
            let wanted: Vec<(String, Option<String>)> = hits
                .iter()
                .filter(|hit| hit.item.kind == "theme" && hit.item.problem.is_none())
                .filter(|hit| {
                    view.stale.contains(&hit.item.id)
                        || view
                            .thumbnails
                            .get(&hit.item.id)
                            .is_none_or(|(modified, _)| *modified != hit.item.modified)
                })
                .filter(|hit| !view.drawing.contains(&hit.item.id))
                .map(|hit| (hit.item.id.clone(), hit.item.modified.clone()))
                .collect();
            for (id, _) in &wanted {
                view.stale.remove(id);
                view.drawing.insert(id.clone());
            }
            wanted
        };
        if wanted.is_empty() {
            return;
        }
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let operator = self.rc();
        spawn(async move {
            for (id, modified) in wanted {
                let read = operator.core.ask(GetItem { id: id.clone() }).await;
                let theme = read.ok().and_then(|details| {
                    let bytes = serde_json::to_vec(&details.item).ok()?;
                    opal_model::Item::from_slice(&bytes).ok().map(|l| l.item)
                });
                // A background video shows its frame at its start, read
                // away from the interface.
                let still = match theme
                    .as_ref()
                    .and_then(crate::editing::theme::content)
                    .and_then(|c| {
                        super::video_controls::wanted(c, root.as_deref())
                            .ok()
                            .flatten()
                    }) {
                    Some(video) => super::video_controls::still_frame(&video).await,
                    None => None,
                };
                let mut view = operator.themes.borrow_mut();
                view.drawing.remove(&id);
                let Some(theme) = theme else { continue };
                let Some(sample) = preview::sample_for(&operator.text, &theme, true) else {
                    continue;
                };
                let image = view.previewer.thumbnail(
                    &theme,
                    &sample,
                    root.as_deref(),
                    still.as_ref(),
                    THUMBNAIL,
                );
                if let Some(image) = image {
                    view.thumbnails.insert(id, (modified, image));
                }
            }
            operator.show_library_tab(THEMES);
            operator.show_theme_items();
            // A theme that changed while it was being drawn is drawn again
            // (one that can't be drawn isn't tried again and again).
            let hits = operator.tab_hits(THEMES);
            let changed = {
                let view = operator.themes.borrow();
                hits.iter().any(|hit| view.stale.contains(&hit.item.id))
            };
            if changed {
                operator.draw_thumbnails(&hits);
            }
        });
    }

    /// Notes that theme `id` changed, so its thumbnail is drawn again.
    pub(super) fn theme_changed(&self, id: &str) {
        let mut view = self.themes.borrow_mut();
        if view.thumbnails.contains_key(id) || view.drawing.contains(id) {
            view.stale.insert(id.to_owned());
        }
    }

    /// Songs and slides (0), Bible passages (1) or everything (2) use the
    /// selected theme. Choosing what it already is the default for again
    /// stops it being that default.
    fn use_theme(&self, tab: i32, which: i32) {
        let Some(id) = self.selected_id(tab) else {
            return;
        };
        let (default, bible) = self.library_themes();
        let is = Defaults::of(&id, default.as_deref(), bible.as_deref());
        // A theme only becomes a default its use covers (taking one away
        // is always allowed).
        let theme_for = self
            .tab_hits(THEMES)
            .into_iter()
            .find(|hit| hit.item.id == id)
            .and_then(|hit| hit.item.theme_for);
        let theme_for = theme_for.as_deref();
        let songs = theme_fits(theme_for, "song", false) || theme_fits(theme_for, "slides", false);
        let bibles = theme_fits(theme_for, "slides", true);
        let allowed = match which {
            0 => is.songs || songs,
            1 => is.bibles || bibles,
            _ => songs && bibles,
        };
        if !allowed {
            self.show_message(&self.text.text("library-panel-theme-wrong-use"), true);
            return;
        }
        let commands: Vec<Command> = match which {
            0 => vec![
                SetDefaultTheme {
                    theme: (!is.songs).then(|| id.clone()),
                }
                .into(),
            ],
            1 => vec![
                SetBibleTheme {
                    theme: (!is.bibles).then(|| id.clone()),
                }
                .into(),
            ],
            // Everything: the default theme, and passages use it too.
            _ if is.everything => return,
            _ => {
                let mut commands: Vec<Command> = vec![
                    SetDefaultTheme {
                        theme: Some(id.clone()),
                    }
                    .into(),
                ];
                if bible.is_some() {
                    commands.push(SetBibleTheme { theme: None }.into());
                }
                commands
            }
        };
        let operator = self.rc();
        spawn(async move {
            for command in commands {
                if let Err(error) = operator.core.dispatch(command).await {
                    operator.show_error(&error);
                    return;
                }
            }
        });
    }

    /// The library's default and Bible themes, by id.
    pub(super) fn library_themes(&self) -> (Option<String>, Option<String>) {
        self.library
            .borrow()
            .info()
            .map_or((None, None), |info| (info.default_theme, info.bible_theme))
    }

    /// Starts renaming the selected item where it is: its title cell
    /// becomes a text box.
    pub(super) fn library_rename(&self, tab: i32) {
        let row = self.library.borrow().tab_selected_index(tab);
        if row < 0 {
            return;
        }
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_renaming_tab(tab);
        model.set_renaming(row);
    }

    /// Renaming row `row` of tab `tab` finished with `title`: renames its
    /// item, unless the title is empty or the same.
    pub(super) fn library_renamed(&self, tab: i32, row: i32, title: &str) {
        let model = self.window.global::<LibraryModel<'_>>();
        if model.get_renaming_tab() == tab && model.get_renaming() == row {
            model.set_renaming(-1);
            model.set_renaming_tab(-1);
        }
        let Some((id, old)) = self.library.borrow().row_title(tab, row) else {
            return;
        };
        let title = title.trim();
        if title.is_empty() || title == old {
            return;
        }
        self.dispatch(
            RenameItem {
                id,
                title: title.to_owned(),
            }
            .into(),
        );
    }

    /// A new theme (plain, or from the starter `starter`), opened in the
    /// editor.
    pub(super) fn new_theme(&self, starter: Option<&str>) {
        let title = starter.map_or_else(
            || self.text.text("library-panel-untitled-theme"),
            |name| {
                self.text
                    .text_with("library-panel-starter-copy", &[("title", name)])
            },
        );
        let starter = starter.map(str::to_owned);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(NewTheme { title, starter }).await {
                Ok(receipt) => {
                    if let Some(id) = super::library::added(&receipt.events) {
                        operator.select_in_tab(THEMES, id.clone());
                        if let Err(error) = core
                            .dispatch(opal_api::OpenEditor { id, entry: None })
                            .await
                        {
                            operator.show_error(&error);
                        }
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks for theme files from another program, then imports them as
    /// themes.
    pub(super) fn import_theme_files(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let chosen = pickers::open_files(
                &operator.window,
                &text.text("library-panel-import-theme-title"),
                &text.text("library-panel-theme-files"),
                &["otz"],
            )
            .await;
            let mut count = 0;
            for path in chosen {
                match operator
                    .core
                    .dispatch(ImportFiles {
                        path: path.to_string_lossy().into_owned(),
                        format: None,
                    })
                    .await
                {
                    Ok(receipt) => {
                        count += receipt
                            .events
                            .iter()
                            .filter(|e| matches!(e, opal_api::Event::LibraryItemAdded { .. }))
                            .count();
                    }
                    Err(error) => {
                        operator.show_error(&error);
                        return;
                    }
                }
            }
            if count > 0 {
                operator.show_message(
                    &text.text_with(
                        "library-panel-themes-imported",
                        &[("count", &count.to_string())],
                    ),
                    false,
                );
            }
        });
    }

    /// Asks before deleting theme `id`, saying where it is used.
    pub(super) fn delete_theme(&self, id: String, title: String) {
        let operator = self.rc();
        spawn(async move {
            let usage = operator
                .core
                .ask(GetThemeUsage { id: id.clone() })
                .await
                .unwrap_or_default();
            let body = usage_body(&operator.text, &usage);
            operator.ask_to_delete(id, title, body);
        });
    }
}

/// What the delete question says about a theme: where it is used, and
/// what those use instead.
pub(super) fn usage_body(text: &opal_i18n::Localiser, usage: &opal_api::ThemeUsage) -> String {
    let mut parts = Vec::new();
    if usage.default || usage.bible {
        parts.push(text.text(match (usage.default, usage.bible) {
            (true, true) => "library-panel-theme-default-both",
            (true, false) => "library-panel-theme-default",
            _ => "library-panel-theme-bible",
        }));
    }
    if !usage.users.is_empty() {
        const SHOWN: usize = 4;
        let names: Vec<String> = usage
            .users
            .iter()
            .take(SHOWN)
            .map(|user| format!("“{}”", user.title))
            .collect();
        let more = usage.users.len().saturating_sub(SHOWN);
        parts.push(text.text_with(
            "library-panel-theme-users",
            &[
                ("count", &usage.users.len().to_string()),
                ("names", &names.join(", ")),
                ("more", &more.to_string()),
            ],
        ));
    }
    if parts.is_empty() {
        return text.text("library-panel-delete-theme-body");
    }
    parts.push(text.text("library-panel-theme-in-use"));
    parts.join(" ")
}

/// Whether tab number `tab` is the Themes tab.
pub(super) fn is_themes(tab: usize) -> bool {
    LibraryTab::ALL.get(tab) == Some(&LibraryTab::Themes)
}

/// Whether an item of `kind` (a passage when `passage`) may choose a theme
/// whose use is `theme_for` (as search results give it; none counts as for
/// everything).
pub(super) fn theme_fits(theme_for: Option<&str>, kind: &str, passage: bool) -> bool {
    let use_for = theme_for
        .and_then(opal_model::theme::ThemeUse::named)
        .unwrap_or_default();
    use_for.fits(&opal_model::Kind::from(kind), passage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_themes_defaults() {
        let both = Defaults::of("a", Some("a"), Some("a"));
        assert!(both.songs && both.bibles && both.everything);
        // Passages without a theme of their own use the default too.
        assert!(Defaults::of("a", Some("a"), None).everything);
        let songs = Defaults::of("a", Some("a"), Some("b"));
        assert!(songs.songs && !songs.everything);
        assert_eq!(Defaults::of("a", None, Some("b")), Defaults::default());
    }

    #[test]
    fn the_delete_question_says_where_a_theme_is_used() {
        let text = crate::text::localiser();
        let usage = opal_api::ThemeUsage {
            default: true,
            bible: false,
            users: (1..=6)
                .map(|n| opal_api::ThemeUser {
                    id: n.to_string(),
                    title: format!("Song {n}"),
                    kind: "song".into(),
                })
                .collect(),
        };
        let body = usage_body(&text, &usage);
        assert!(body.contains("“Song 4”"), "{body}");
        assert!(!body.contains("“Song 5”"), "{body}");
        assert!(body.contains('2'), "{body}");
        let unused = usage_body(&text, &opal_api::ThemeUsage::default());
        assert_eq!(unused, text.text("library-panel-delete-theme-body"));
    }
}
