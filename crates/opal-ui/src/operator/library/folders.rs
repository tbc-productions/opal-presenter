//! Folders, tags and saved filters in the Media and Presentations tabs: the
//! sidebar, the chips over the table, the item menu's Move to folder and
//! Tags…, dropping rows on folders, and the small dialog that asks for a
//! name or tags. Every change is a command on the bus.

use opal_api::{
    Command, CreateFolder, DeleteFilter, DeleteFolder, FolderTab, LibraryTab, ListFolders,
    ListTags, MoveToFolder, RenameFolder, SaveFilter, SetTags, Undo,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{MEDIA_TOGGLES, TabView};
use crate::operator::{Operator, spawn};
use crate::{LibraryChip, LibraryFolder, LibraryModel, LibrarySaved, LibraryTag, PromptModel};

/// What the open name dialog is asking for.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::operator) enum Asking {
    /// A new folder's name, inside `parent` (`None` for the top).
    NewFolder {
        tab: FolderTab,
        parent: Option<String>,
    },
    /// A folder's new name.
    RenameFolder { tab: FolderTab, path: String },
    /// A name to save the tab's filter under.
    SaveFilter { tab: usize },
    /// An item's tags; with `others`, several items' tags, where the
    /// dialog starts with the tags they all have (`shared`).
    Tags {
        id: String,
        others: Vec<String>,
        shared: Vec<String>,
    },
    /// A library's new name (Settings › Advanced).
    RenameLibrary { path: String },
    /// A name to save the panels' arrangement under (View › Layout).
    SaveLayout,
    /// A new name for the operator's own panel preset.
    RenameLayout { preset: String },
    /// Your name, which library `library` requires; `retry` is the change
    /// it refused, run again once the name is set.
    ContributorName {
        library: String,
        retry: Box<Command>,
    },
}

/// The folder tab a library tab is, if it has folders.
pub(super) const fn folder_tab(tab: LibraryTab) -> Option<FolderTab> {
    match tab {
        LibraryTab::Media => Some(FolderTab::Media),
        LibraryTab::Presentations => Some(FolderTab::Presentations),
        LibraryTab::Songs | LibraryTab::Themes | LibraryTab::Loops => None,
    }
}

/// The types a saved filter keeps for the Media tab's switches: the types
/// shown, or none when every type is.
fn shown_types(view: &TabView) -> Vec<String> {
    MEDIA_TOGGLES
        .iter()
        .filter(|(kind, _)| view.types.contains(kind))
        .map(|(kind, _)| (*kind).to_owned())
        .collect()
}

/// Whether the tab shows just what a saved filter saved.
fn matches(view: &TabView, filter: &opal_api::SavedFilterInfo) -> bool {
    let same_tags = view.tags.len() == filter.tags.len()
        && view
            .tags
            .iter()
            .all(|tag| filter.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)));
    view.query.trim() == filter.query.trim()
        && view.folder == filter.folder
        && same_tags
        && view.favourites == filter.favourites
        && shown_types(view) == filter.types
}

/// The command for tags typed for item `id` and `others`: several keep
/// their own tags, gain those typed and lose those `shared` that were taken
/// out.
fn tags_command(id: String, others: Vec<String>, shared: Vec<String>, text: &str) -> Command {
    let tags = typed_tags(text);
    let merge = !others.is_empty();
    let remove = shared
        .into_iter()
        .filter(|tag| !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
        .collect();
    SetTags {
        id,
        tags,
        others,
        merge,
        remove,
    }
    .into()
}

/// Splits typed tags at commas.
fn typed_tags(text: &str) -> Vec<String> {
    opal_model::normalise_tags(text.split(','))
}

/// How many tags the sidebar shows until every tag is asked for; with
/// this many or fewer, every tag shows.
const FEW_TAGS: usize = 10;
/// The most used tags shown while not every tag is.
const TOP_TAGS: usize = 8;
/// With more tags than this, every tag shows with a field to narrow them.
const FILTER_TAGS: usize = 12;

/// How a folder shows in the sidebar's tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FolderRow {
    /// Holds other folders, so it can open and close.
    parent: bool,
    open: bool,
    /// Every folder it is in is open.
    shown: bool,
}

/// How each of `paths` ("Easter/2026") shows, with the folders `open`.
fn folder_rows(paths: &[&str], open: &[String]) -> Vec<FolderRow> {
    let is_open = |path: &str| open.iter().any(|o| o == path);
    paths
        .iter()
        .map(|path| {
            let inside = format!("{path}/");
            FolderRow {
                parent: paths.iter().any(|other| other.starts_with(&inside)),
                open: is_open(path),
                shown: path.match_indices('/').all(|(at, _)| is_open(&path[..at])),
            }
        })
        .collect()
}

/// The folders holding `path`, outermost first.
fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(move |(at, _)| &path[..at])
}

/// Which tags show: every tag when there are few or every tag is asked
/// for (narrowed by `filter`); otherwise those turned on and the most
/// used, up to `TOP_TAGS`.
fn shown_tags(counts: &[(&str, usize)], on: &[String], all: bool, filter: &str) -> Vec<bool> {
    let is_on = |tag: &str| on.iter().any(|t| t.eq_ignore_ascii_case(tag));
    if all || counts.len() <= FEW_TAGS {
        let filter = filter.trim().to_lowercase();
        return counts
            .iter()
            .map(|(tag, _)| {
                !all || filter.is_empty() || is_on(tag) || tag.to_lowercase().contains(&filter)
            })
            .collect();
    }
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by(|a, b| counts[*b].1.cmp(&counts[*a].1).then(a.cmp(b)));
    let mut shown: Vec<bool> = counts.iter().map(|(tag, _)| is_on(tag)).collect();
    let mut room = TOP_TAGS.saturating_sub(shown.iter().filter(|s| **s).count());
    for index in order {
        if room == 0 {
            break;
        }
        if !shown[index] {
            shown[index] = true;
            room -= 1;
        }
    }
    shown
}

/// The new fields of a tab's state for the sidebar and chips.
#[allow(
    clippy::struct_excessive_bools,
    reason = "one per switch the sidebar shows"
)]
pub(super) struct FolderState {
    pub folder_tab: bool,
    pub all_text: SharedString,
    pub all_selected: bool,
    pub folders: ModelRc<LibraryFolder>,
    pub tags: ModelRc<LibraryTag>,
    pub more_tags_text: SharedString,
    pub tag_filter: SharedString,
    pub tag_filter_shown: bool,
    pub saved: ModelRc<LibrarySaved>,
    pub chips: ModelRc<LibraryChip>,
    pub can_save: bool,
    pub top_text: SharedString,
}

impl Operator {
    pub(super) fn set_folder_texts(&self) {
        let text = &self.text;
        let model = self.window.global::<LibraryModel<'_>>();
        let set = |id: &str| SharedString::from(text.text(id));
        model.set_types_label(set("library-panel-types"));
        model.set_folders_width_label(set("library-panel-folders-width"));
        model.set_folders_label(set("library-panel-folders"));
        model.set_tags_label(set("library-panel-tags-heading"));
        model.set_saved_label(set("library-panel-saved"));
        model.set_new_folder_text(set("library-panel-new-folder"));
        model.set_rename_folder_text(set("library-panel-rename-folder"));
        model.set_delete_folder_text(set("library-panel-delete-folder"));
        model.set_move_to_folder_text(set("library-panel-move-to-folder"));
        model.set_tags_text(set("library-panel-tags"));
        model.set_save_filter_text(set("library-panel-save-filter"));
        model.set_delete_saved_text(set("library-panel-delete-saved"));
        model.set_remove_chip_label(set("library-panel-remove-chip"));
        model.set_open_folder_text(set("library-panel-open-folder"));
        model.set_close_folder_text(set("library-panel-close-folder"));
        model.set_tag_filter_text(set("library-panel-tag-filter"));
        let prompt = self.window.global::<PromptModel<'_>>();
        prompt.set_cancel_text(set("library-panel-cancel"));
        prompt.set_suggestions_label(set("library-panel-tags-in-use"));
    }

    /// The button under the tags: "Show all 37 tags", "Show fewer tags",
    /// or nothing with few tags.
    fn more_tags_text(&self, tags: usize, all: bool) -> SharedString {
        if tags <= FEW_TAGS {
            SharedString::new()
        } else if all {
            self.text.text("library-panel-fewer-tags").into()
        } else {
            self.text
                .text_with("library-panel-more-tags", &[("count", &tags.to_string())])
                .into()
        }
    }

    /// What the sidebar and the chips show for a tab.
    pub(super) fn folder_state(
        &self,
        view: &TabView,
        info: Option<&opal_api::LibraryInfo>,
    ) -> FolderState {
        let text = &self.text;
        let Some(tab) = folder_tab(view.tab) else {
            return FolderState {
                folder_tab: false,
                all_text: SharedString::new(),
                all_selected: true,
                folders: ModelRc::default(),
                tags: ModelRc::default(),
                more_tags_text: SharedString::new(),
                tag_filter: SharedString::new(),
                tag_filter_shown: false,
                saved: ModelRc::default(),
                chips: ModelRc::default(),
                can_save: false,
                top_text: SharedString::new(),
            };
        };
        let paths: Vec<&str> = view.folders.iter().map(|f| f.path.as_str()).collect();
        let folders: Vec<LibraryFolder> = view
            .folders
            .iter()
            .zip(folder_rows(&paths, &view.open_folders))
            .map(|(folder, row)| LibraryFolder {
                path: folder.path.as_str().into(),
                name: folder.name.as_str().into(),
                depth: i32::try_from(folder.path.matches('/').count()).unwrap_or(0),
                count: if folder.items == 0 {
                    SharedString::new()
                } else {
                    folder.items.to_string().into()
                },
                selected: view.folder.as_deref() == Some(folder.path.as_str()),
                parent: row.parent,
                open: row.open,
                shown: row.shown,
            })
            .collect();
        let counts: Vec<(&str, usize)> = view
            .tag_counts
            .iter()
            .map(|tag| (tag.tag.as_str(), tag.items))
            .collect();
        let shown = shown_tags(&counts, &view.tags, view.all_tags, &view.tag_filter);
        let tags: Vec<LibraryTag> = view
            .tag_counts
            .iter()
            .zip(&shown)
            .map(|(tag, shown)| LibraryTag {
                name: tag.tag.as_str().into(),
                count: tag.items.to_string().into(),
                on: view.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag.tag)),
                shown: *shown,
            })
            .collect();
        let more_tags_text = self.more_tags_text(counts.len(), view.all_tags);
        let saved: Vec<LibrarySaved> = info
            .map_or(&[][..], |info| info.saved_filters.as_slice())
            .iter()
            .filter(|filter| filter.tab == tab)
            .map(|filter| LibrarySaved {
                name: filter.name.as_str().into(),
                on: matches(view, filter),
            })
            .collect();
        let mut chips = Vec::new();
        if let Some(folder) = &view.folder {
            chips.push(LibraryChip {
                label: folder.rsplit('/').next().unwrap_or(folder).into(),
                kind: "folder".into(),
            });
        }
        chips.extend(view.tags.iter().map(|tag| LibraryChip {
            label: tag.as_str().into(),
            kind: "tag".into(),
        }));
        FolderState {
            folder_tab: true,
            all_text: text
                .text(match tab {
                    FolderTab::Media => "library-panel-all-media",
                    FolderTab::Presentations => "library-panel-all-presentations",
                })
                .into(),
            all_selected: view.folder.is_none(),
            folders: ModelRc::new(VecModel::from(folders)),
            tags: ModelRc::new(VecModel::from(tags)),
            more_tags_text,
            tag_filter: view.tag_filter.as_str().into(),
            tag_filter_shown: view.all_tags && counts.len() > FILTER_TAGS,
            saved: ModelRc::new(VecModel::from(saved)),
            chips: ModelRc::new(VecModel::from(chips)),
            can_save: !view.query.trim().is_empty()
                || view.folder.is_some()
                || !view.tags.is_empty()
                || view.favourites
                || !view.types.is_empty(),
            top_text: text.text("library-panel-no-folder").into(),
        }
    }

    /// Reads the folders and tags of the Media and Presentations tabs. A
    /// chosen folder or tag that has gone is let go.
    pub(super) async fn refresh_folders(&self) {
        for index in 0..LibraryTab::ALL.len() {
            let tab = LibraryTab::ALL[index];
            let Some(folder_tab) = folder_tab(tab) else {
                continue;
            };
            let folders = self.core.ask(ListFolders { tab: folder_tab }).await;
            let tags = self
                .core
                .ask(ListTags {
                    tab: Some(folder_tab),
                })
                .await;
            // The Media tab: how many items of each type, for the sidebar.
            let mut type_counts = [0; MEDIA_TOGGLES.len()];
            if tab == LibraryTab::Media {
                for (count, (kind, _)) in type_counts.iter_mut().zip(MEDIA_TOGGLES) {
                    let search = opal_api::Search {
                        kinds: tab.kinds().iter().map(|k| (*k).to_owned()).collect(),
                        types: vec![(*kind).to_owned()],
                        limit: Some(0),
                        ..opal_api::Search::default()
                    };
                    if let Ok(results) = self.core.ask(search).await {
                        *count = results.total;
                    }
                }
            }
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[index];
            tab_view.type_counts = type_counts;
            if let Ok(folders) = folders {
                tab_view.folders = folders.folders;
                if tab_view
                    .folder
                    .as_ref()
                    .is_some_and(|f| !tab_view.folders.iter().any(|known| &known.path == f))
                {
                    tab_view.folder = None;
                }
            }
            if let Ok(tags) = tags {
                tab_view.tag_counts = tags.tags;
                let known = &tab_view.tag_counts;
                tab_view
                    .tags
                    .retain(|t| known.iter().any(|k| k.tag.eq_ignore_ascii_case(t)));
            }
        }
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_folders(&self) {
        let model = self.window.global::<LibraryModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_folder_chosen(move |tab, folder| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let path = o.folder_path(tab, folder);
                        o.change_tab(tab, |view| {
                            if let Some(path) = &path {
                                for folder in ancestors(path) {
                                    if !view.open_folders.iter().any(|o| o == folder) {
                                        view.open_folders.push(folder.to_owned());
                                    }
                                }
                            }
                            view.folder.clone_from(&path);
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_new_folder(move |tab, parent| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let Some(folder_tab) = o.tab_folder_tab(tab) else {
                            return;
                        };
                        let parent = o.folder_path(tab, parent);
                        let heading = match &parent {
                            Some(parent) => o.text.text_with(
                                "library-panel-new-folder-in-heading",
                                &[("folder", parent.rsplit('/').next().unwrap_or(parent))],
                            ),
                            None => o.text.text("library-panel-new-folder-heading"),
                        };
                        o.open_prompt(
                            Asking::NewFolder {
                                tab: folder_tab,
                                parent,
                            },
                            &heading,
                            "",
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_rename_folder(move |tab, folder| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let (Some(folder_tab), Some(path)) =
                            (o.tab_folder_tab(tab), o.folder_path(tab, folder))
                        else {
                            return;
                        };
                        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                        let heading = o
                            .text
                            .text_with("library-panel-rename-folder-heading", &[("folder", &name)]);
                        o.open_prompt(
                            Asking::RenameFolder {
                                tab: folder_tab,
                                path,
                            },
                            &heading,
                            &name,
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_delete_folder(move |tab, folder| {
                opal_crash::guard(|| {
                    with(&|o| o.delete_folder(tab, folder));
                });
            });
        }
        {
            let with = with.clone();
            model.on_tag_toggled(move |tab, tag| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let Some(name) = o.library.borrow().tab(tab).and_then(|view| {
                            view.tag_counts
                                .get(usize::try_from(tag).ok()?)
                                .map(|t| t.tag.clone())
                        }) else {
                            return;
                        };
                        o.change_tab(tab, |view| {
                            if let Some(at) =
                                view.tags.iter().position(|t| t.eq_ignore_ascii_case(&name))
                            {
                                view.tags.remove(at);
                            } else {
                                view.tags.push(name.clone());
                            }
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_folder_opened(move |tab, folder, open| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let Some(path) = o.folder_path(tab, folder) else {
                            return;
                        };
                        o.change_sidebar(tab, |view| {
                            view.open_folders.retain(|p| *p != path);
                            if open {
                                view.open_folders.push(path.clone());
                            }
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_more_tags(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.change_sidebar(tab, |view| {
                            view.all_tags = !view.all_tags;
                            view.tag_filter.clear();
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_tag_filter_edited(move |tab, text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.change_sidebar(tab, |view| view.tag_filter = text.to_string());
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_saved_chosen(move |tab, saved| {
                opal_crash::guard(|| with(&|o| o.apply_saved(tab, saved)));
            });
        }
        {
            let with = with.clone();
            model.on_saved_deleted(move |tab, saved| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some((folder_tab, filter)) = o.saved_filter(tab, saved) {
                            o.dispatch(
                                DeleteFilter {
                                    tab: folder_tab,
                                    name: filter.name,
                                }
                                .into(),
                            );
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_save_filter(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let Ok(index) = usize::try_from(tab) else {
                            return;
                        };
                        // A name to start from: what was typed, a tag or the
                        // folder.
                        let suggested =
                            o.library
                                .borrow()
                                .tab(tab)
                                .map_or_else(String::new, |view| {
                                    if !view.query.trim().is_empty() {
                                        view.query.trim().to_owned()
                                    } else if let Some(tag) = view.tags.first() {
                                        tag.clone()
                                    } else {
                                        view.folder
                                            .as_deref()
                                            .and_then(|f| f.rsplit('/').next())
                                            .unwrap_or_default()
                                            .to_owned()
                                    }
                                });
                        let heading = o.text.text("library-panel-save-filter-heading");
                        o.open_prompt(Asking::SaveFilter { tab: index }, &heading, &suggested);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_chip_removed(move |tab, chip| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let Ok(chip) = usize::try_from(chip) else {
                            return;
                        };
                        o.change_tab(tab, |view| {
                            let chip = if view.folder.is_some() {
                                if chip == 0 {
                                    view.folder = None;
                                    return;
                                }
                                chip - 1
                            } else {
                                chip
                            };
                            if chip < view.tags.len() {
                                view.tags.remove(chip);
                            }
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_move_to_folder(move |tab, folder| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let ids = o.chosen_ids(tab);
                        if !ids.is_empty() {
                            o.move_to_folder(tab, ids, folder);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_edit_tags(move |tab| opal_crash::guard(|| with(&|o| o.edit_tags(tab))));
        }

        let prompt = self.window.global::<PromptModel<'_>>();
        {
            let with = with.clone();
            prompt.on_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.prompt_edited(text.as_str())));
            });
        }
        {
            let with = with.clone();
            prompt.on_suggestion_chosen(move |index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let prompt = o.window.global::<PromptModel<'_>>();
                        let Some(word) = usize::try_from(index)
                            .ok()
                            .and_then(|i| slint::Model::row_data(&prompt.get_suggestions(), i))
                        else {
                            return;
                        };
                        let mut tags = typed_tags(prompt.get_text().as_str());
                        tags.push(word.to_string());
                        let tags = opal_model::normalise_tags(&tags);
                        prompt.set_text(tags.join(", ").into());
                        o.show_suggestions();
                    });
                });
            });
        }
        {
            let with = with.clone();
            prompt.on_accepted(move |text| {
                opal_crash::guard(|| with(&|o| o.prompt_accepted(text.as_str())));
            });
        }
        prompt.on_cancelled(move || opal_crash::guard(|| with(&Operator::close_prompt)));
    }

    /// The folder tab of library tab number `tab`.
    fn tab_folder_tab(&self, tab: i32) -> Option<FolderTab> {
        self.library
            .borrow()
            .tab(tab)
            .and_then(|view| folder_tab(view.tab))
    }

    /// Folder number `folder` of tab `tab` (`None` for -1, or none).
    fn folder_path(&self, tab: i32, folder: i32) -> Option<String> {
        let index = usize::try_from(folder).ok()?;
        self.library
            .borrow()
            .tab(tab)?
            .folders
            .get(index)
            .map(|f| f.path.clone())
    }

    /// Saved filter number `saved` of tab `tab`, as the sidebar lists them.
    fn saved_filter(&self, tab: i32, saved: i32) -> Option<(FolderTab, opal_api::SavedFilterInfo)> {
        let folder_tab = self.tab_folder_tab(tab)?;
        let index = usize::try_from(saved).ok()?;
        let view = self.library.borrow();
        view.info
            .as_ref()?
            .saved_filters
            .iter()
            .filter(|filter| filter.tab == folder_tab)
            .nth(index)
            .cloned()
            .map(|filter| (folder_tab, filter))
    }

    /// Shows what a saved filter saved: its words (in the search box too),
    /// folder, tags, types and favourites.
    fn apply_saved(&self, tab: i32, saved: i32) {
        let Some((_, filter)) = self.saved_filter(tab, saved) else {
            return;
        };
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_query_tab(tab);
        model.set_query_text(filter.query.as_str().into());
        model.set_query_requests(model.get_query_requests().wrapping_add(1));
        self.change_tab(tab, |view| {
            view.query.clone_from(&filter.query);
            view.folder.clone_from(&filter.folder);
            view.tags.clone_from(&filter.tags);
            view.favourites = filter.favourites;
            view.types = MEDIA_TOGGLES
                .iter()
                .filter(|(kind, _)| filter.types.iter().any(|t| t == kind))
                .map(|(kind, _)| *kind)
                .collect();
        });
    }

    fn delete_folder(&self, tab: i32, folder: i32) {
        let (Some(folder_tab), Some(path)) =
            (self.tab_folder_tab(tab), self.folder_path(tab, folder))
        else {
            return;
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core
                .dispatch(DeleteFolder {
                    tab: folder_tab,
                    path: path.clone(),
                })
                .await
            {
                Ok(_) => {
                    let name = path.rsplit('/').next().unwrap_or(&path);
                    let message = operator
                        .text
                        .text_with("library-panel-folder-deleted", &[("folder", name)]);
                    let undo = operator.text.text("library-panel-undo");
                    operator.show_message_with_action(&message, &undo, Undo {}.into());
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Moves items `ids` into folder number `folder` of tab `tab` (-1 for
    /// no folder), saying where they went, with Undo.
    pub(in crate::operator) fn move_to_folder(&self, tab: i32, ids: Vec<String>, folder: i32) {
        let path = self.folder_path(tab, folder);
        let count = ids.len();
        let title = self
            .library
            .borrow()
            .tab(tab)
            .and_then(|view| {
                view.hits
                    .iter()
                    .find(|hit| Some(&hit.item.id) == ids.first())
            })
            .map_or_default(|hit| hit.item.title.clone());
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let receipt = core
                .dispatch(MoveToFolder {
                    items: ids,
                    folder: path.clone().unwrap_or_default(),
                })
                .await;
            match receipt {
                // Already there: nothing to say.
                Ok(receipt) if receipt.events.is_empty() => {}
                Ok(_) => {
                    let several = count > 1;
                    let count = count.to_string();
                    let message = match &path {
                        Some(path) => operator.text.text_with(
                            if several {
                                "library-panel-moved-several"
                            } else {
                                "library-panel-moved"
                            },
                            &[
                                ("title", &title),
                                ("count", &count),
                                ("folder", path.rsplit('/').next().unwrap_or(path)),
                            ],
                        ),
                        None if several => operator
                            .text
                            .text_with("library-panel-moved-out-several", &[("count", &count)]),
                        None => operator
                            .text
                            .text_with("library-panel-moved-out", &[("title", &title)]),
                    };
                    let undo = operator.text.text("library-panel-undo");
                    operator.show_message_with_action(&message, &undo, Undo {}.into());
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks for the chosen items' tags: for several, the tags they all
    /// have, to add to or take from them all.
    fn edit_tags(&self, tab: i32) {
        let chosen: Vec<(String, String, String)> =
            self.library.borrow().tab(tab).map_or_default(|view| {
                view.chosen_hits()
                    .into_iter()
                    .map(|hit| {
                        (
                            hit.item.id.clone(),
                            hit.item.title.clone(),
                            hit.columns.get("tags").cloned().unwrap_or_default(),
                        )
                    })
                    .collect()
            });
        let Some((id, title, tags)) = chosen.first().cloned() else {
            return;
        };
        if chosen.len() > 1 {
            let mut shared = typed_tags(&tags);
            for (_, _, tags) in &chosen[1..] {
                let theirs = typed_tags(tags);
                shared.retain(|tag| theirs.iter().any(|t| t.eq_ignore_ascii_case(tag)));
            }
            let heading = self.text.text_with(
                "library-panel-tags-for-several",
                &[("count", &chosen.len().to_string())],
            );
            let others = chosen[1..].iter().map(|(id, _, _)| id.clone()).collect();
            let text = shared.join(", ");
            self.open_prompt(Asking::Tags { id, others, shared }, &heading, &text);
        } else {
            let heading = self
                .text
                .text_with("library-panel-tags-for", &[("title", &title)]);
            self.open_prompt(
                Asking::Tags {
                    id,
                    others: Vec::new(),
                    shared: Vec::new(),
                },
                &heading,
                &tags,
            );
        }
        let index = usize::try_from(tab).unwrap_or(0);
        self.library.borrow_mut().suggest_from = index;
        self.show_suggestions();
    }

    /// Opens the name dialog.
    pub(in crate::operator) fn open_prompt(&self, asking: Asking, heading: &str, text: &str) {
        let t = &self.text;
        let prompt = self.window.global::<PromptModel<'_>>();
        let (label, hint, confirm) = match &asking {
            Asking::NewFolder { .. } => (
                "library-panel-folder-name",
                None,
                "library-panel-create-folder",
            ),
            Asking::RenameFolder { .. } => {
                ("library-panel-folder-name", None, "library-panel-rename")
            }
            Asking::SaveFilter { .. } => (
                "library-panel-filter-name",
                Some("library-panel-filter-saved-hint"),
                "library-panel-save",
            ),
            Asking::Tags { .. } => ("library-panel-tags-label", None, "library-panel-save"),
            Asking::RenameLibrary { .. } => ("settings-library-name", None, "library-panel-rename"),
            Asking::SaveLayout => ("menu-layout-name", None, "library-panel-save"),
            Asking::RenameLayout { .. } => ("menu-layout-name", None, "library-panel-rename"),
            Asking::ContributorName { .. } => ("settings-library-your-name", None, "settings-ok"),
        };
        prompt.set_heading(heading.into());
        prompt.set_label(t.text(label).into());
        // Names and tags are plain words: no example in the field.
        prompt.set_placeholder(SharedString::new());
        prompt.set_tags_mode(matches!(asking, Asking::Tags { .. }));
        prompt.set_hint(match &asking {
            Asking::ContributorName { library, .. } => t
                .text_with("name-prompt-hint", &[("library", library.as_str())])
                .into(),
            _ => hint.map_or_default(|id| t.text(id)).into(),
        });
        prompt.set_confirm_text(t.text(confirm).into());
        prompt.set_text(text.into());
        prompt.set_problem(SharedString::new());
        prompt.set_suggestions(ModelRc::default());
        self.library.borrow_mut().asking = Some(asking);
        prompt.set_open(true);
    }

    fn close_prompt(&self) {
        self.library.borrow_mut().asking = None;
        self.window.global::<PromptModel<'_>>().set_open(false);
    }

    /// The tags in use that the tags being typed don't have yet.
    fn show_suggestions(&self) {
        let prompt = self.window.global::<PromptModel<'_>>();
        let typed = typed_tags(prompt.get_text().as_str());
        let view = self.library.borrow();
        if !matches!(view.asking, Some(Asking::Tags { .. })) {
            return;
        }
        let words: Vec<String> = view.tabs[view.suggest_from.min(view.tabs.len() - 1)]
            .tag_counts
            .iter()
            .filter(|t| !typed.iter().any(|typed| typed.eq_ignore_ascii_case(&t.tag)))
            .map(|t| t.tag.clone())
            .take(12)
            .collect();
        prompt.set_suggestions(crate::operator::strings(words));
    }

    /// What is wrong with a folder name, if anything: not allowed, or
    /// taken by a folder beside it.
    fn folder_problem(
        &self,
        tab: FolderTab,
        parent: Option<&str>,
        current: Option<&str>,
        name: &str,
    ) -> Option<String> {
        if name.trim().is_empty() {
            return None;
        }
        let Some(name) = opal_model::slug::folder_name(name) else {
            return Some(self.text.text("library-panel-folder-name-problem"));
        };
        let path = match parent {
            Some(parent) => format!("{parent}/{name}"),
            None => name.clone(),
        };
        let view = self.library.borrow();
        let index = LibraryTab::ALL
            .iter()
            .position(|t| folder_tab(*t) == Some(tab))?;
        let taken = view.tabs[index].folders.iter().any(|folder| {
            folder.path.eq_ignore_ascii_case(&path) && Some(folder.path.as_str()) != current
        });
        taken.then(|| {
            self.text
                .text_with("library-panel-folder-exists", &[("name", &name)])
        })
    }

    fn prompt_edited(&self, text: &str) {
        let asking = self.library.borrow().asking.clone();
        let problem = match &asking {
            Some(Asking::NewFolder { tab, parent }) => {
                self.folder_problem(*tab, parent.as_deref(), None, text)
            }
            Some(Asking::RenameFolder { tab, path }) => {
                let parent = path.rsplit_once('/').map(|(parent, _)| parent);
                self.folder_problem(*tab, parent, Some(path), text)
            }
            Some(Asking::Tags { .. }) => {
                self.show_suggestions();
                None
            }
            _ => None,
        };
        self.window
            .global::<PromptModel<'_>>()
            .set_problem(problem.unwrap_or_default().into());
    }

    fn prompt_accepted(&self, text: &str) {
        let Some(asking) = self.library.borrow().asking.clone() else {
            return;
        };
        let name = text.trim().to_owned();
        // Only tags may be left empty, to clear them.
        if name.is_empty() && !matches!(asking, Asking::Tags { .. }) {
            return;
        }
        let mut retry = None;
        let command: Command = match asking {
            Asking::ContributorName { retry: refused, .. } => {
                retry = Some(*refused);
                opal_api::SetContributorName { name: Some(name) }.into()
            }
            Asking::NewFolder { tab, parent } => {
                if self
                    .folder_problem(tab, parent.as_deref(), None, &name)
                    .is_some()
                {
                    return;
                }
                let path = match parent {
                    Some(parent) => format!("{parent}/{name}"),
                    None => name,
                };
                CreateFolder { tab, path }.into()
            }
            Asking::RenameFolder { tab, path } => {
                let parent = path.rsplit_once('/').map(|(parent, _)| parent.to_owned());
                if self
                    .folder_problem(tab, parent.as_deref(), Some(&path), &name)
                    .is_some()
                {
                    return;
                }
                RenameFolder { tab, path, name }.into()
            }
            Asking::SaveFilter { tab } => {
                let view = self.library.borrow();
                let Some(tab_view) = view.tabs.get(tab) else {
                    return;
                };
                let Some(folder_tab) = folder_tab(tab_view.tab) else {
                    return;
                };
                SaveFilter {
                    tab: folder_tab,
                    name,
                    query: tab_view.query.trim().to_owned(),
                    folder: tab_view.folder.clone(),
                    tags: tab_view.tags.clone(),
                    types: shown_types(tab_view),
                    favourites: tab_view.favourites,
                }
                .into()
            }
            Asking::Tags { id, others, shared } => tags_command(id, others, shared, text),
            Asking::RenameLibrary { path } => opal_api::RenameLibrary { path, name }.into(),
            Asking::SaveLayout => opal_api::SaveLayoutPreset { name }.into(),
            Asking::RenameLayout { preset } => opal_api::RenameLayoutPreset {
                preset,
                new_name: name,
            }
            .into(),
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(command).await {
                Ok(_) => {
                    operator.close_prompt();
                    // Nothing typed is lost: the refused change runs again.
                    if let Some(retry) = retry {
                        operator.dispatch(retry);
                    }
                }
                Err(error) => {
                    // Shown in the dialog, which stays open to put it right.
                    let message = crate::text::error(&operator.text, &error);
                    operator
                        .window
                        .global::<PromptModel<'_>>()
                        .set_problem(message.into());
                }
            }
        });
    }

    /// Library rows dropped on folder `folder` of tab `tab` (-1 for no
    /// folder): they move there if they belong to that tab.
    pub(in crate::operator) fn drop_in_folder(
        &self,
        from_tab: i32,
        ids: Vec<String>,
        tab: i32,
        folder: i32,
    ) {
        if from_tab != tab || self.tab_folder_tab(tab).is_none() {
            return;
        }
        self.move_to_folder(tab, ids, folder);
    }

    /// Opens a name dialog for checking it by screenshot: "new-folder" or
    /// "tags" (for the Media tab's first item); or "media-filter" applies
    /// the Media tab's second saved filter.
    pub(in crate::operator) fn dev_prompt(&self, which: &str) {
        let media = i32::try_from(
            LibraryTab::ALL
                .iter()
                .position(|t| *t == LibraryTab::Media)
                .unwrap_or(2),
        )
        .unwrap_or(2);
        match which {
            "new-folder" => {
                self.window
                    .global::<LibraryModel<'_>>()
                    .invoke_new_folder(media, -1);
            }
            "tags" => {
                self.library_select(media, 0);
                self.edit_tags(media);
            }
            // The second saved filter applied.
            "media-filter" => {
                self.apply_saved(media, 1);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FolderRow, ancestors, folder_rows, shown_tags};

    #[test]
    fn folders_inside_closed_folders_are_hidden() {
        let paths = ["Easter", "Easter/2026", "Easter/2026/Kids", "Hymns"];
        let rows = folder_rows(&paths, &[]);
        let shown: Vec<bool> = rows.iter().map(|r| r.shown).collect();
        assert_eq!(shown, [true, false, false, true]);
        assert_eq!(
            rows[0],
            FolderRow {
                parent: true,
                open: false,
                shown: true
            }
        );
        assert!(!rows[3].parent);

        let open = vec!["Easter".to_owned()];
        let shown: Vec<bool> = folder_rows(&paths, &open).iter().map(|r| r.shown).collect();
        assert_eq!(shown, [true, true, false, true]);
    }

    #[test]
    fn a_chosen_folder_opens_the_folders_it_is_in() {
        assert_eq!(
            ancestors("Easter/2026/Kids").collect::<Vec<_>>(),
            ["Easter", "Easter/2026"]
        );
        assert_eq!(ancestors("Hymns").count(), 0);
    }

    #[test]
    fn many_tags_show_the_most_used_and_those_turned_on() {
        let names: Vec<String> = (0..20).map(|n| format!("tag{n}")).collect();
        // tag0 is used least, tag19 most.
        let counts: Vec<(&str, usize)> = names
            .iter()
            .enumerate()
            .map(|(n, t)| (t.as_str(), n))
            .collect();
        let on = vec!["TAG0".to_owned()];
        let shown = shown_tags(&counts, &on, false, "");
        assert_eq!(shown.iter().filter(|s| **s).count(), 8);
        assert!(shown[0], "a tag turned on always shows");
        assert!(shown[19] && shown[13] && !shown[12]);

        let all = shown_tags(&counts, &on, true, "");
        assert!(all.iter().all(|s| *s));
        let narrowed = shown_tags(&counts, &on, true, "1");
        assert!(narrowed[0] && narrowed[1] && narrowed[19] && !narrowed[2]);
    }

    #[test]
    fn a_few_tags_all_show() {
        let counts = [("a", 1), ("b", 2), ("c", 3)];
        assert_eq!(shown_tags(&counts, &[], false, "zzz"), [true, true, true]);
    }
}
