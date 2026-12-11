//! The editor's Details page, beyond the item's own fields: a song's other
//! keys and tempos and the footer its details make, custom slides' folder
//! in the Presentations tab, and what a theme is the library's default
//! for.

use opal_api::{FolderTab, ListFolders, MoveToFolder, SetBibleTheme, SetDefaultTheme};
use opal_model::KeyTempo;
use opal_model::theme::Footer;
use slint::{ModelRc, SharedString, VecModel};

use super::editor::{Shown, key_name, to_i32};
use super::{Operator, spawn, strings};
use crate::KeyRow;

/// The page's own state.
#[derive(Default)]
pub struct DetailsView {
    /// The item's folder in its library tab (empty for the top), and the
    /// Presentations tab's folders.
    pub(super) folder: String,
    folders: Vec<String>,
}

/// A tempo as typed, if it is one: a number of beats a minute above 0.
fn tempo_of(typed: &str) -> Option<f64> {
    typed
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|t| *t > 0.0 && t.is_finite())
        .map(f64::round)
}

impl Operator {
    pub(super) fn set_detail_texts(&self) {
        let model = self.editor_model();
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_titles_topics_label(t("editor-titles-topics"));
        model.set_keys_tempos_label(t("editor-keys-tempos"));
        model.set_footer_label(t("editor-footer"));
        model.set_no_authors_text(t("editor-no-authors"));
        model.set_add_author_text(t("editor-add-author"));
        model.set_add_title_text(t("editor-add-title"));
        model.set_add_topic_text(t("editor-add-topic"));
        model.set_add_tag_text(t("editor-add-tag"));
        model.set_song_key_chip(t("editor-song-key-chip"));
        model.set_note_placeholder(t("editor-key-note"));
        model.set_add_key_text(t("editor-add-key"));
        model.set_remove_key_text(t("editor-remove-key"));
        model.set_organise_label(t("editor-organise"));
        model.set_folder_label(t("editor-folder"));
        model.set_tags_label(t("media-details-tags"));
        model.set_default_for_label(t("editor-default-for"));
        model.set_default_for_choices(strings(vec![
            self.text.text("editor-default-for-songs"),
            self.text.text("editor-default-for-bible"),
        ]));
    }

    pub(super) fn connect_details(&self) {
        let model = self.editor_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        macro_rules! on {
            ($setter:ident, |$($arg:ident),*| $o:ident => $body:expr) => {{
                let with = with.clone();
                model.$setter(move |$($arg),*| {
                    opal_crash::guard(|| {
                        with(&|$o: &Operator| {
                            $body;
                        });
                    });
                });
            }};
        }
        on!(on_other_key_added, |key, tempo, note| o => o.other_key_added(key, &tempo, &note));
        on!(on_other_key_removed, |index| o => o.other_key_removed(index));
        on!(on_folder_chosen, |index| o => o.folder_chosen(index));
        on!(on_default_for_toggled, |index, on| o => o.default_for_toggled(index, on));
    }

    /// The Presentations tab's folders, for custom slides' folder list.
    pub(super) async fn load_folders(&self) {
        if let Ok(list) = self
            .core
            .ask(ListFolders {
                tab: FolderTab::Presentations,
            })
            .await
        {
            self.editor.borrow_mut().details.folders =
                list.folders.into_iter().map(|f| f.path).collect();
            self.show_detail_cards();
        }
    }

    /// The cards' lines that come from more than one field.
    pub(super) fn show_detail_cards(&self) {
        let model = self.editor_model();
        let info = self.library.borrow().info();
        let (template, licence) = self.library.borrow().footer_settings();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let item = draft.item();
        model.set_tags(strings(item.tags.clone()));
        // The folder: the top of the tab, then each folder by its path.
        let mut folders = vec![self.text.text("editor-folder-none")];
        folders.extend(view.details.folders.iter().cloned());
        let folder_index = if view.details.folder.is_empty() {
            0
        } else if let Some(i) = view
            .details
            .folders
            .iter()
            .position(|f| *f == view.details.folder)
        {
            to_i32(i + 1)
        } else {
            folders.push(view.details.folder.clone());
            to_i32(folders.len() - 1)
        };
        model.set_folders(strings(folders));
        model.set_folder_index(folder_index);
        let id = item.id.to_string();
        let default_for = [
            info.as_ref().and_then(|i| i.default_theme.as_deref()) == Some(id.as_str()),
            info.as_ref().and_then(|i| i.bible_theme.as_deref()) == Some(id.as_str()),
        ];
        model.set_default_for(ModelRc::new(VecModel::from(default_for.to_vec())));
        let Some(core) = item.body.song_core() else {
            model.set_other_keys(ModelRc::default());
            model.set_footer_preview(SharedString::new());
            return;
        };
        let notation = super::chords::notation(view.chords.notation);
        model.set_has_main_key(core.key.is_some() || core.tempo.is_some());
        let rows: Vec<KeyRow> = core
            .other_keys
            .iter()
            .map(|other| {
                let key = other
                    .key
                    .as_deref()
                    .map_or_else(String::new, |k| key_name(k, notation));
                let tempo = other.tempo.map_or_else(String::new, |t| {
                    self.text
                        .text_with("editor-tempo-bpm", &[("tempo", &t.to_string())])
                });
                let what = [key.as_str(), tempo.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                KeyRow {
                    key: key.as_str().into(),
                    tempo: tempo.as_str().into(),
                    note: other.note.clone().unwrap_or_default().into(),
                    remove_label: self
                        .text
                        .text_with("editor-remove-key-named", &[("key", &what)])
                        .into(),
                }
            })
            .collect();
        model.set_other_keys(ModelRc::new(VecModel::from(rows)));
        let footer = Footer::of_item(item, licence.as_deref()).with_template(Some(&template));
        let text = opal_render::theme::footer_text(&footer.text(None));
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        model.set_footer_preview(lines.join("\n").into());
    }

    /// A key and tempo added: the song's own when it has neither yet,
    /// else another, first in the list.
    fn other_key_added(&self, key: i32, tempo: &str, note: &str) {
        let key = super::editor::key_at(key);
        let tempo = tempo_of(tempo);
        if key.is_none() && tempo.is_none() {
            return;
        }
        let note = Some(note.trim().to_owned()).filter(|n| !n.is_empty());
        self.edit(Shown::Details, |draft| {
            draft.change_song(|core| {
                if core.key.is_none() && core.tempo.is_none() && note.is_none() {
                    core.key = key;
                    core.tempo = tempo;
                } else {
                    core.other_keys.insert(
                        0,
                        KeyTempo {
                            key,
                            tempo,
                            note,
                            extra: opal_model::Extra::new(),
                        },
                    );
                }
            });
        });
    }

    /// Takes off another key and tempo, or (`index` -1) the song's own.
    fn other_key_removed(&self, index: i32) {
        self.edit(Shown::Details, |draft| {
            draft.change_song(|core| match usize::try_from(index) {
                Ok(index) if index < core.other_keys.len() => {
                    core.other_keys.remove(index);
                }
                Ok(_) => {}
                Err(_) => {
                    core.key = None;
                    core.tempo = None;
                }
            });
        });
    }

    /// Moves custom slides to another folder of the Presentations tab
    /// straight away, as dragging them there in the library does.
    fn folder_chosen(&self, index: i32) {
        let (id, folder) = {
            let view = self.editor.borrow();
            let Some(id) = view.id.clone() else { return };
            let folder = match usize::try_from(index - 1) {
                Ok(i) => view.details.folders.get(i).cloned().unwrap_or_default(),
                Err(_) => String::new(),
            };
            (id, folder)
        };
        self.editor.borrow_mut().details.folder.clone_from(&folder);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let command = MoveToFolder {
                items: vec![id],
                folder,
            };
            if let Err(error) = core.dispatch(command).await {
                operator.show_error(&error);
            }
        });
    }

    /// Makes the theme the library's default for songs and slides (0) or
    /// for Bible passages (1), or stops it being so.
    fn default_for_toggled(&self, index: i32, on: bool) {
        let Some(id) = self.editor.borrow().id.clone() else {
            return;
        };
        let theme = on.then_some(id);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let result = if index == 0 {
                core.dispatch(SetDefaultTheme { theme }).await
            } else {
                core.dispatch(SetBibleTheme { theme }).await
            };
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::tempo_of;

    #[test]
    fn tempos_are_beats_a_minute() {
        assert_eq!(tempo_of(" 72 "), Some(72.0));
        assert_eq!(tempo_of("66.4"), Some(66.0));
        assert_eq!(tempo_of("0"), None);
        assert_eq!(tempo_of("fast"), None);
    }
}
