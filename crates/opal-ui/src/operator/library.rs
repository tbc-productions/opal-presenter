//! The library's tabs (Songs, Presentations, Media and Themes): search as
//! you type, a table with the columns chosen for each tab, filters, and the
//! item actions.
//!
//! What a tab shows comes from `library.state`, `settings.get` (its
//! columns) and `library.search`; each tab searches again whenever a library
//! event says something changed. Every action is a command on the bus.

use opal_api::columns::{CREATED, ITEMS, MODIFIED, TITLE, TYPE, is_metadata_column};
use opal_api::{
    ApiError, Command, CreateLibrary, DeleteItem, DuplicateItem, Event, ExportPack, FieldFilter,
    GetLibraryState, GetSettings, LibraryInfo, LibraryTab, LoadItem, OpenEditor, OpenLibrary,
    SaveItem, Search, SearchHit, SearchResults, SearchSort, SetLibraryColumns, Undo,
};
use opal_model::{FieldDefinition, FieldType};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
pub(super) use imports::grouped;

pub(super) mod folders;
mod imports;
mod loops;
mod rows;
use crate::{
    LibraryColumn, LibraryColumnChoice, LibraryFilter, LibraryModel, LibraryNew, LibraryRow,
    LibraryTabState, LibraryToggle, pickers,
};

/// Every kind of item, for naming them.
pub const KINDS: &[&str] = &[
    "song",
    "slides",
    "style",
    "media",
    "presentation",
    "theme",
    "service",
    "countdown",
    "web",
    "camera",
];

/// The types the Media tab can show or hide, each with its switch's words.
/// Media items of a type this version doesn't know always show.
const MEDIA_TOGGLES: &[(&str, &str)] = &[
    ("image", "library-panel-toggle-image"),
    ("video", "library-panel-toggle-video"),
    ("audio", "library-panel-toggle-audio"),
    ("live_feed", "library-panel-toggle-live-feed"),
];

/// The types the Presentations tab can show or hide, in the order of
/// their names.
const PRESENTATION_TOGGLES: &[(&str, &str)] = &[
    ("countdown", "library-type-countdown"),
    ("impress", "library-type-impress"),
    ("keynote", "library-type-keynote"),
    ("pdf", "library-type-pdf"),
    ("powerpoint", "library-type-powerpoint"),
    ("slides", "library-type-slides"),
    ("web", "library-type-web"),
];

/// The types tab `tab`'s sidebar can show or hide, each with its words;
/// none for a tab without them.
pub(super) fn toggles(tab: LibraryTab) -> &'static [(&'static str, &'static str)] {
    match tab {
        LibraryTab::Media => MEDIA_TOGGLES,
        LibraryTab::Presentations => PRESENTATION_TOGGLES,
        _ => &[],
    }
}

/// A type chosen in a tab's sidebar, of the `all` it has: alone with a
/// click (or back to every type when it was the only one), or added and
/// taken away with Command/Ctrl (`add`). Every type chosen is the same as
/// none.
fn choose_type(types: &mut Vec<&'static str>, kind: &'static str, add: bool, all: usize) {
    if add {
        if let Some(at) = types.iter().position(|k| *k == kind) {
            types.remove(at);
        } else {
            types.push(kind);
        }
    } else if types.as_slice() == [kind] {
        types.clear();
    } else {
        *types = vec![kind];
    }
    if types.len() == all {
        types.clear();
    }
}

/// Which file manager "Show in …" names.
pub(super) const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else {
    "other"
};

/// How long to wait after a library event before searching again, so a
/// burst of changes (a pack import, a sync) is one search.
const REFRESH_DELAY: std::time::Duration = std::time::Duration::from_millis(120);

/// What the library's tabs are showing and asking for.
#[derive(Debug)]
pub(super) struct LibraryView {
    info: Option<LibraryInfo>,
    fields: Vec<FieldDefinition>,
    /// How long a new countdown runs, in seconds (this computer's default).
    countdown_seconds: u32,
    /// Songs' footer template (Settings › Songs; empty for Opal's own),
    /// and the church's CCLI licence number, for showing a song's footer.
    song_footer: String,
    licence: Option<String>,
    tabs: [TabView; 5],
    /// The item waiting for its deletion to be confirmed: its id and title.
    pending_delete: Option<(Vec<String>, String)>,
    /// What the name dialog is asking for, while it is open.
    asking: Option<folders::Asking>,
    /// The tab whose tags the tags dialog suggests.
    suggest_from: usize,
    /// Presentation files being added, oldest first.
    imports: Vec<opal_api::PresentationImport>,
    /// Imports from files and other apps (`library.import`) running.
    library_imports: Vec<imports::LibraryImport>,
    /// Imports stopped with their button, whose rows are off the cards:
    /// anything more they announce before they end is ignored.
    stopped_imports: std::collections::BTreeSet<u64>,
    /// Each tab's rows, built as they scroll into view.
    rows: [std::rc::Rc<rows::LibraryRows>; 5],
    /// An item is being put in Preview, and the one chosen since, to put
    /// there next.
    previewing: bool,
    preview_next: Option<String>,
    /// The library's loops, for Add to loop ›: their ids and titles.
    loops: Vec<(String, String)>,
    /// The tab an item was last chosen in, which Edit › Edit item…,
    /// Duplicate item and Delete item… act on.
    menu_tab: usize,
}

/// One tab.
#[derive(Debug)]
struct TabView {
    tab: LibraryTab,
    query: String,
    /// Only favourites.
    favourites: bool,
    /// One per field: for choices, 0 (any) or the choice's number plus
    /// one; otherwise the typed value.
    filters: Vec<FilterValue>,
    /// The columns shown, the title first.
    columns: Vec<String>,
    /// Shown as a grid of thumbnails (Media and Presentations).
    grid: bool,
    /// The column sorted by, and whether reversed; by relevance (or by
    /// title, with nothing typed) when none.
    sort: Option<(String, bool)>,
    /// The types chosen in the sidebar (Media and Presentations); every
    /// type when none is.
    types: Vec<&'static str>,
    /// How many of the tab's items are of each of its [`toggles`].
    type_counts: Vec<usize>,
    /// Media and Presentations: the folder shown (with the folders in
    /// it), or `None` for every item; the tags turned on; and the tab's
    /// folders and tags in use.
    folder: Option<String>,
    tags: Vec<String>,
    folders: Vec<opal_api::FolderInfo>,
    tag_counts: Vec<opal_api::TagCount>,
    /// Every item the search found, in order: the tab shows them all in
    /// one list, building rows only as they scroll into view.
    hits: Vec<SearchHit>,
    /// Where each item is in `hits`, by id.
    places: std::collections::HashMap<String, usize>,
    /// For each row, how many rows before it have a search's line under
    /// them, and how many loop items show under the rows before it.
    before: Vec<(i32, i32)>,
    /// The rows marked chosen when last shown.
    marked: std::collections::HashSet<usize>,
    total: usize,
    /// The selected item's id.
    selected: Option<String>,
    /// The items chosen, by id: `selected`, and any others chosen with
    /// Shift or Command/Ctrl.
    chosen: Vec<String>,
    /// Where Shift starts choosing from: the item last chosen alone.
    anchor: Option<String>,
    /// Increases with every search, so a slow answer to an older one is
    /// ignored.
    searches: u64,
    /// The Loops tab: the loops showing their items, and the items of
    /// each, once read.
    expanded: Vec<String>,
    loop_items: std::collections::HashMap<String, opal_api::EntryLoop>,
    /// Media and Presentations: the folders open in the sidebar's tree,
    /// whether every tag shows (rather than the most used), and the text
    /// that narrows the tags.
    open_folders: Vec<String>,
    all_tags: bool,
    tag_filter: String,
}

impl TabView {
    fn new(tab: LibraryTab) -> Self {
        Self {
            tab,
            query: String::new(),
            favourites: false,
            filters: Vec::new(),
            columns: tab
                .default_columns()
                .iter()
                .map(|column| (*column).to_owned())
                .collect(),
            grid: false,
            sort: None,
            types: Vec::new(),
            type_counts: Vec::new(),
            folder: None,
            tags: Vec::new(),
            folders: Vec::new(),
            tag_counts: Vec::new(),
            hits: Vec::new(),
            places: std::collections::HashMap::new(),
            before: Vec::new(),
            marked: std::collections::HashSet::new(),
            total: 0,
            selected: None,
            chosen: Vec::new(),
            anchor: None,
            searches: 0,
            expanded: Vec::new(),
            loop_items: std::collections::HashMap::new(),
            open_folders: Vec::new(),
            all_tags: false,
            tag_filter: String::new(),
        }
    }

    /// Puts the tab back as it starts, keeping its columns.
    fn reset(&mut self) {
        let columns = std::mem::take(&mut self.columns);
        *self = Self {
            columns,
            ..Self::new(self.tab)
        };
    }

    /// The search the tab's settings stand for.
    fn search(&self, fields: &[FieldDefinition]) -> Search {
        let filters = fields
            .iter()
            .zip(&self.filters)
            .filter_map(|(field, value)| {
                let value = match value {
                    FilterValue::Choice(0) => return None,
                    FilterValue::Choice(n) => field.choices.get(n - 1)?.clone(),
                    FilterValue::Typed(typed) if typed.trim().is_empty() => return None,
                    FilterValue::Typed(typed) => typed.trim().to_owned(),
                };
                Some(FieldFilter {
                    key: field.key.as_str().to_owned(),
                    value,
                })
            })
            .collect();
        let types = if self.types.is_empty() {
            Vec::new()
        } else {
            // In the sidebar's order, then media of a type this version
            // doesn't know, which always shows.
            let mut types: Vec<String> = toggles(self.tab)
                .iter()
                .filter(|(kind, _)| self.types.contains(kind))
                .map(|(kind, _)| (*kind).to_owned())
                .collect();
            if self.tab == LibraryTab::Media {
                types.push("media".to_owned());
            }
            types
        };
        let (sort, sort_field, descending) = match &self.sort {
            None => (SearchSort::Relevance, None, false),
            Some((column, descending)) => (SearchSort::Column, Some(column.clone()), *descending),
        };
        Search {
            query: self.query.clone(),
            kinds: self
                .tab
                .kinds()
                .iter()
                .map(|kind| (*kind).to_owned())
                .collect(),
            types,
            fields: filters,
            favourites: self.favourites,
            tags: self.tags.clone(),
            folder: self.folder.clone(),
            subfolders: true,
            sort,
            sort_field,
            descending,
            limit: Some(usize::MAX),
            offset: 0,
        }
    }

    fn filters_on(&self, fields: &[FieldDefinition]) -> usize {
        self.search(fields).fields.len()
    }

    fn selected_hit(&self) -> Option<&SearchHit> {
        let id = self.selected.as_ref()?;
        self.hits.get(*self.places.get(id)?)
    }

    /// The items chosen, in the order the tab shows them: several chosen
    /// together, or the selected one.
    fn chosen_ids(&self) -> Vec<String> {
        if self.chosen.len() > 1 {
            let chosen = self.chosen_set();
            self.hits
                .iter()
                .filter(|hit| chosen.contains(hit.item.id.as_str()))
                .map(|hit| hit.item.id.clone())
                .collect()
        } else {
            self.selected.iter().cloned().collect()
        }
    }

    /// Chooses every item shown, keeping the selected one (or the first
    /// when none is), where Shift starts from.
    fn choose_all(&mut self) {
        self.chosen = self.hits.iter().map(|hit| hit.item.id.clone()).collect();
        if self.selected_hit().is_none() {
            self.selected = self.chosen.first().cloned();
        }
        self.anchor.clone_from(&self.selected);
    }

    /// The hits of the items chosen, in the tab's order.
    fn chosen_hits(&self) -> Vec<&SearchHit> {
        let ids = self.chosen_ids();
        ids.iter()
            .filter_map(|id| self.places.get(id).and_then(|at| self.hits.get(*at)))
            .collect()
    }

    /// The items the search found, with where each is.
    fn set_hits(&mut self, hits: Vec<SearchHit>) {
        self.places = hits
            .iter()
            .enumerate()
            .map(|(n, hit)| (hit.item.id.clone(), n))
            .collect();
        self.hits = hits;
    }

    /// The items chosen, for looking them up.
    fn chosen_set(&self) -> std::collections::HashSet<&str> {
        self.chosen.iter().map(String::as_str).collect()
    }

    /// The rows shown as chosen: those chosen, when several are.
    fn marked_rows(&self) -> std::collections::HashSet<usize> {
        if self.chosen.len() > 1 {
            self.chosen
                .iter()
                .filter_map(|id| self.places.get(id).copied())
                .collect()
        } else {
            std::collections::HashSet::new()
        }
    }

    fn selected_index(&self) -> i32 {
        self.selected
            .as_ref()
            .and_then(|id| self.places.get(id).copied())
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1)
    }

    /// The custom fields that apply to this tab's items.
    fn applies(&self, field: &FieldDefinition) -> bool {
        field.kinds.is_empty()
            || field
                .kinds
                .iter()
                .any(|kind| self.tab.kinds().contains(&kind.as_str()))
    }
}

impl Default for LibraryView {
    fn default() -> Self {
        Self {
            info: None,
            fields: Vec::new(),
            countdown_seconds: opal_api::ItemDefaults::default().countdown_seconds,
            song_footer: String::new(),
            licence: None,
            tabs: LibraryTab::ALL.map(TabView::new),
            pending_delete: None,
            asking: None,
            suggest_from: 0,
            imports: Vec::new(),
            library_imports: Vec::new(),
            stopped_imports: std::collections::BTreeSet::new(),
            rows: Default::default(),
            previewing: false,
            preview_next: None,
            loops: Vec::new(),
            menu_tab: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FilterValue {
    Choice(usize),
    Typed(String),
}

impl LibraryView {
    /// The open library, if any.
    pub(super) fn info(&self) -> Option<LibraryInfo> {
        self.info.clone()
    }

    /// Songs' footer template (empty for Opal's own) and the church's
    /// CCLI licence number.
    pub(super) fn footer_settings(&self) -> (String, Option<String>) {
        (self.song_footer.clone(), self.licence.clone())
    }

    fn tab(&self, tab: i32) -> Option<&TabView> {
        usize::try_from(tab).ok().and_then(|i| self.tabs.get(i))
    }

    /// The selected row of tab `tab`, or -1.
    pub(super) fn tab_selected_index(&self, tab: i32) -> i32 {
        self.tab(tab).map_or(-1, TabView::selected_index)
    }

    /// Row `row` of tab `tab`: its item's id and title.
    pub(super) fn row_title(&self, tab: i32, row: i32) -> Option<(String, String)> {
        let hit = self.tab(tab)?.hits.get(usize::try_from(row).ok()?)?;
        Some((hit.item.id.clone(), hit.item.title.clone()))
    }

    /// Tab `tab`'s rows' titles, in order, and the selected row, for
    /// finding a title by typing.
    pub(super) fn titles(&self, tab: i32) -> (Vec<String>, Option<usize>) {
        self.tab(tab).map_or_else(Default::default, |view| {
            let titles = view.hits.iter().map(|hit| hit.item.title.clone()).collect();
            (titles, usize::try_from(view.selected_index()).ok())
        })
    }
}

/// How wide a column is, as a share of the table.
fn stretch(column: &str) -> f32 {
    match column {
        TITLE => 2.2,
        "key" | "tempo" | "ccli" => 0.6,
        MODIFIED | CREATED | TYPE => 0.9,
        _ => 1.2,
    }
}

impl Operator {
    pub(super) fn set_library_texts(&self) {
        let text = &self.text;
        let model = self.window.global::<LibraryModel<'_>>();
        let set = |id: &str| SharedString::from(text.text(id));
        self.set_library_loop_texts();
        model.set_search_label(set("library-panel-search"));
        model.set_columns_text(set("library-panel-columns"));
        model.set_grid_text(set("library-panel-grid"));
        model.set_list_text(set("library-panel-list"));
        model.set_favourites_text(set("library-panel-favourites"));
        model.set_clear_filters_text(set("library-panel-filter-clear"));
        model.set_results_label(set("library-panel-results"));
        model.set_no_library_text(set("library-panel-no-library"));
        model.set_open_text(set("library-panel-open"));
        model.set_create_text(set("library-panel-create"));
        model.set_review_text(set("library-panel-review-conflicts"));
        model.set_show_unreadable_text(set("library-panel-show-unreadable"));
        model.set_new_text(set("library-panel-new"));
        model.set_edit_text(set("library-panel-edit"));
        model.set_duplicate_text(set("library-panel-duplicate"));
        model.set_history_text(set("library-panel-history"));
        model.set_copy_to_text(set("library-panel-copy-to"));
        model.set_favourite_text(set("library-panel-favourite"));
        model.set_delete_text(set("library-panel-delete"));
        model.set_go_live_text(set("library-panel-go-live"));
        model.set_add_to_service_text(set("library-panel-add-to-service"));
        model.set_import_pack_text(set("library-panel-import-pack"));
        model.set_export_pack_text(set("library-panel-export-pack"));
        model.set_export_openlyrics_text(set("library-panel-export-openlyrics"));
        model.set_export_slides_text(set("library-panel-export-slides"));
        model.set_export_text(set("library-panel-export"));
        model.set_export_one_text(set("library-panel-export-one"));
        model.set_preview_text(set("library-panel-preview"));
        model.set_delete_menu_text(set("library-panel-delete-menu"));
        model.set_show_in_folder_text(
            text.text_with("library-panel-show-in-folder", &[("system", SYSTEM)])
                .into(),
        );
        model.set_convert_pdf_text(set("library-panel-convert-pdf"));
        model.set_set_up_show_text(set("library-panel-set-up-show"));
        model.set_edit_in_powerpoint_text(set("library-panel-edit-in-powerpoint"));
        model.set_edit_file_text(set("library-panel-edit-file"));
        model.set_details_text(set("library-panel-details"));
        model.set_presentation_text(set("library-panel-presentation"));
        model.set_fonts_text(set("library-panel-fonts"));
        model.set_actions_label(set("library-panel-actions"));
        model.set_ascending_label(set("library-panel-sorted-up"));
        model.set_descending_label(set("library-panel-sorted-down"));
        self.set_folder_texts();
        model.set_selected(ModelRc::new(VecModel::from(vec![
            -1;
            LibraryTab::ALL.len()
        ])));
        model.set_chosen_counts(ModelRc::new(VecModel::from(vec![0; LibraryTab::ALL.len()])));
        let tabs: Vec<LibraryTabState> = (0..LibraryTab::ALL.len())
            .map(|tab| self.tab_state(tab))
            .collect();
        model.set_tabs(ModelRc::new(VecModel::from(tabs)));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_library(&self) {
        self.connect_imports();
        self.connect_library_loops();
        let model = self.window.global::<LibraryModel<'_>>();
        for (tab, rows) in self.library.borrow().rows.iter().enumerate() {
            let weak = self.this.clone();
            rows.set_build(move |index| weak.upgrade()?.library_row(tab, index));
        }
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_search_edited(move |tab, query| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.change_tab(tab, |view| {
                            view.query = query.to_string();
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_sort_by(move |tab, column| {
                opal_crash::guard(|| with(&|o| o.sort_by(tab, column)));
            });
        }
        {
            let with = with.clone();
            model.on_column_toggled(move |tab, choice| {
                opal_crash::guard(|| with(&|o| o.toggle_column(tab, choice)));
            });
        }
        {
            let with = with.clone();
            model.on_toggle_chosen(move |tab, toggle, add| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.change_tab(tab, |view| {
                            let all = toggles(view.tab);
                            if let Some(&(kind, _)) =
                                usize::try_from(toggle).ok().and_then(|i| all.get(i))
                            {
                                choose_type(&mut view.types, kind, add, all.len());
                            }
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_favourites_toggled(move |tab, on| {
                opal_crash::guard(|| {
                    with(&|o| o.change_tab(tab, |view| view.favourites = on));
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_favourite(move |tab, favourite| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.library_set_favourite(tab, favourite);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_filter_chosen(move |tab, filter, choice| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.set_filter(
                            tab,
                            filter,
                            FilterValue::Choice(usize::try_from(choice).unwrap_or(0)),
                        );
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_filter_edited(move |tab, filter, value| {
                opal_crash::guard(|| {
                    with(&|o| o.set_filter(tab, filter, FilterValue::Typed(value.to_string())));
                });
            });
        }
        {
            let with = with.clone();
            model.on_clear_filters(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let fields = o.library.borrow().fields.clone();
                        o.change_tab(tab, |view| view.filters = empty_filters(&fields));
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_select(move |tab, index| {
                opal_crash::guard(|| with(&|o| o.library_select(tab, index)));
            });
        }
        {
            let with = with.clone();
            model.on_choose(move |tab, index, extend, toggle| {
                opal_crash::guard(|| with(&|o| o.library_choose(tab, index, extend, toggle)));
            });
        }
        {
            let with = with.clone();
            model.on_thumbnail_wanted(move |tab, index| {
                opal_crash::guard(|| {
                    with(&|o| o.library_thumbnail_wanted(tab, index));
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_grid(move |tab, grid| {
                opal_crash::guard(|| {
                    let tab = usize::try_from(tab)
                        .ok()
                        .and_then(|i| LibraryTab::ALL.get(i).copied());
                    if let Some(tab) = tab {
                        let view = if grid {
                            opal_api::LibraryView::Grid
                        } else {
                            opal_api::LibraryView::List
                        };
                        with(&|o| o.dispatch(opal_api::SetLibraryView { tab, view }.into()));
                    }
                });
            });
        }
        {
            let with = with.clone();
            model.on_activate(move |tab, index| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.library_select(tab, index);
                        o.library_edit(tab);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_new_item(move |kind| {
                opal_crash::guard(|| with(&|o| o.library_new(kind.as_str())));
            });
        }
        {
            let with = with.clone();
            model.on_edit(move |tab| opal_crash::guard(|| with(&|o| o.library_edit(tab))));
        }
        {
            let with = with.clone();
            model
                .on_duplicate(move |tab| opal_crash::guard(|| with(&|o| o.library_duplicate(tab))));
        }
        {
            let with = with.clone();
            model.on_copy_to(move |tab, target| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let items = o.chosen_ids(tab);
                        if let (false, Some(to)) = (items.is_empty(), o.copy_target(target)) {
                            o.dispatch(
                                opal_api::CopyItems {
                                    items,
                                    to,
                                    from: None,
                                    add_anyway: false,
                                    version: None,
                                    arrangements: Vec::new(),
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
            model.on_show_history(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.selected_id(tab) {
                            o.dispatch(opal_api::ShowHistory { id }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_delete(move |tab| opal_crash::guard(|| with(&|o| o.library_delete(tab))));
        }
        {
            let with = with.clone();
            model.on_go_live(move |tab| opal_crash::guard(|| with(&|o| o.library_go_live(tab))));
        }
        {
            let with = with.clone();
            model.on_add_to_service(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let mut ids = o.chosen_ids(tab);
                        if ids.len() > 1 {
                            let first = ids.remove(0);
                            o.add_several_to_service(first, ids);
                        } else if let Some(id) = ids.pop() {
                            o.add_to_service(id);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_import_pack(move || opal_crash::guard(|| with(&Operator::choose_pack)));
        }
        {
            let with = with.clone();
            model
                .on_review_conflicts(move || opal_crash::guard(|| with(&Operator::open_conflicts)));
        }
        {
            let with = with.clone();
            model.on_open_library(move || opal_crash::guard(|| with(&|o| o.choose_library(false))));
        }
        {
            let with = with.clone();
            model
                .on_create_library(move || opal_crash::guard(|| with(&|o| o.choose_library(true))));
        }
        {
            let with = with.clone();
            model.on_export_pack(move |tab| opal_crash::guard(|| with(&|o| o.library_export(tab))));
        }
        {
            let with = with.clone();
            model.on_export_openlyrics(move |tab| {
                opal_crash::guard(|| with(&|o| o.library_export_openlyrics(tab)));
            });
        }
        {
            let with = with.clone();
            model.on_export_slides(move |tab| {
                opal_crash::guard(|| with(&|o| o.library_export_slides(tab)));
            });
        }
        {
            let with = with.clone();
            model.on_preview(move |tab| opal_crash::guard(|| with(&|o| o.library_preview(tab))));
        }
        {
            let with = with.clone();
            model.on_show_in_folder(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let mut ids = o.chosen_ids(tab);
                        if !ids.is_empty() {
                            let id = ids.remove(0);
                            o.dispatch(opal_api::ShowInFolder { id, others: ids }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_convert_to_pdf(move |tab| {
                opal_crash::guard(|| with(&|o| o.convert_to_pdf(tab)));
            });
        }
        {
            let with = with.clone();
            model.on_show_fonts(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.selected_id(tab) {
                            o.show_presentation_fonts(id);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_up_show(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.selected_id(tab) {
                            o.dispatch(opal_api::SetUpSlideShow { id }.into());
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_edit_file(move |tab| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(id) = o.selected_id(tab) {
                            o.dispatch(opal_api::EditPresentationFile { id }.into());
                        }
                    });
                });
            });
        }
        self.refresh_presentation_apps();
        self.connect_folders();
        let confirm = self.window.global::<crate::ConfirmModel<'_>>();
        confirm.set_cancel_text(SharedString::from(self.text.text("library-panel-cancel")));
        {
            let with = with.clone();
            // The dialog also asks before quitting and importing settings.
            confirm.on_accepted(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        if !o.app_question_accepted() {
                            o.library_delete_confirmed();
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            confirm
                .on_alternate(move || opal_crash::guard(|| with(&|o| o.app_question_alternate())));
        }
        confirm.on_cancelled(move || {
            opal_crash::guard(|| {
                with(&|o| {
                    if o.app_question_cancelled() {
                        return;
                    }
                    o.library.borrow_mut().pending_delete = None;
                    o.window.global::<crate::ConfirmModel<'_>>().set_open(false);
                });
            });
        });
    }

    /// Reads the library's state and the tabs' columns, and searches again.
    pub(super) async fn refresh_library(&self) {
        let Ok(state) = self.core.ask(GetLibraryState {}).await else {
            return;
        };
        if let Ok(settings) = self.core.ask(GetSettings {}).await {
            let mut view = self.library.borrow_mut();
            for tab in &mut view.tabs {
                tab.columns = settings.columns(tab.tab);
                tab.grid =
                    settings.library_views.get(&tab.tab) == Some(&opal_api::LibraryView::Grid);
            }
            view.countdown_seconds = settings.defaults.countdown_seconds;
            view.song_footer.clone_from(&settings.defaults.song_footer);
            view.licence.clone_from(&settings.ccli_licence);
            drop(view);
            self.show_bible_defaults(&settings.defaults);
        }
        self.show_library_state(state.library);
        self.refresh_shared_counts().await;
        if self.library.borrow().info.is_some() {
            self.refresh_folders().await;
        }
        for tab in 0..LibraryTab::ALL.len() {
            self.library_search(tab);
        }
        self.refresh_library_loops().await;
        self.refresh_services().await;
    }

    /// Follows a library event.
    #[allow(clippy::too_many_lines, reason = "one arm for each event")]
    pub(super) fn library_event(&self, event: &Event) {
        match event {
            Event::LibraryOpened { .. } => {
                let mut view = self.library.borrow_mut();
                view.info = None;
                view.fields.clear();
                for tab in &mut view.tabs {
                    tab.reset();
                }
                drop(view);
                self.close_unreadable();
                self.refresh_library_soon();
                self.refresh_libraries();
            }
            Event::PresentationSettingsChanged { .. } => self.refresh_presentation_apps(),
            Event::PresentationImportChanged { import } => self.import_changed(import),
            Event::LibraryImportProgress {
                job,
                path,
                step,
                done,
                total,
            } => self.library_import_progress(*job, path, *step, *done, *total),
            Event::LibraryThemesChanged { default, bible } => {
                if let Some(info) = self.library.borrow_mut().info.as_mut() {
                    info.default_theme.clone_from(default);
                    info.bible_theme.clone_from(bible);
                }
            }
            Event::CcliLicenceChanged { licence } => {
                self.library.borrow_mut().licence.clone_from(licence);
            }
            Event::LibraryLanguagesChanged { languages } => {
                if let Some(info) = self.library.borrow_mut().info.as_mut() {
                    info.languages.clone_from(languages);
                }
                self.languages_changed();
            }
            Event::DefaultsChanged { defaults } => {
                let mut view = self.library.borrow_mut();
                view.countdown_seconds = defaults.countdown_seconds;
                view.song_footer.clone_from(&defaults.song_footer);
                drop(view);
                self.show_bible_defaults(defaults);
                self.bible_names_changed();
            }
            Event::LibraryViewChanged { tab, view } => {
                let index = LibraryTab::ALL.iter().position(|t| t == tab);
                if let Some(index) = index {
                    self.library.borrow_mut().tabs[index].grid =
                        *view == opal_api::LibraryView::Grid;
                    self.show_tab(index);
                }
            }
            Event::LibraryColumnsChanged { tab, columns } => {
                let index = LibraryTab::ALL.iter().position(|t| t == tab);
                if let Some(index) = index {
                    self.library.borrow_mut().tabs[index]
                        .columns
                        .clone_from(columns);
                    self.show_tab(index);
                }
            }
            Event::LibraryItemAdded { .. }
            | Event::LibraryItemChanged { .. }
            | Event::LibraryItemRemoved { .. }
            | Event::LibraryConflictFound { .. }
            | Event::LibraryConflictResolved { .. }
            | Event::LibraryFileUnreadable { .. }
            | Event::LibraryReindexed { .. }
            | Event::LibraryPackImported { .. }
            | Event::LibraryFoldersChanged { .. }
            | Event::LibraryFiltersChanged { .. }
            | Event::LogoChanged { .. }
            | Event::ReopenChanged { .. }
            | Event::EntriesExpanded { .. }
            | Event::GeneralSettingsChanged { .. }
            | Event::SpellingChanged { .. }
            | Event::SpellingWordAccepted { .. }
            | Event::BibleChoiceChanged { .. }
            | Event::PanelsLockedChanged { .. }
            | Event::RemoteControlChanged { .. }
            | Event::KeepPointerOffChanged { .. }
            | Event::SectionNumberingChanged { .. }
            | Event::ServiceTimesChanged { .. }
            | Event::EditorSplitsChanged { .. }
            | Event::ThemeShapesChanged { .. }
            | Event::AlertsChanged { .. }
            | Event::AlertStyleChanged { .. }
            | Event::ShortcutsChanged { .. }
            | Event::SectionColoursChanged { .. }
            | Event::UsageTrackingChanged { .. }
            | Event::AppearanceChanged { .. }
            | Event::ThemeLevelChanged { .. }
            | Event::LiveBehaviourChanged { .. }
            | Event::PreviewChanged { .. }
            | Event::SetupFinished {}
            | Event::McpTokenCreated { .. }
            | Event::McpAccessChanged {}
            | Event::ObsSettingsChanged {}
            | Event::NdiSettingsChanged { .. }
            | Event::NdiStreamChanged { .. }
            | Event::ScreensIdentified { .. }
            | Event::TrackChanged { .. }
            | Event::MediaControlled { .. }
            | Event::SoundOutputChanged { .. }
            | Event::AdvanceChanged { .. }
            | Event::SlideNotesShown { .. }
            | Event::LoopChanged { .. }
            | Event::AlertChanged { .. }
            | Event::BibleAdded { .. }
            | Event::BibleChanged { .. }
            | Event::BibleRemoved { .. }
            | Event::OutputSettingsChanged { .. }
            | Event::ServiceChanged { .. }
            | Event::LiveEntryChanged { .. } => self.refresh_library_soon(),
            _ => {}
        }
    }

    fn refresh_library_soon(&self) {
        let weak = self.this.clone();
        self.library_timer
            .start(slint::TimerMode::SingleShot, REFRESH_DELAY, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        let refresh = operator.rc();
                        spawn(async move { refresh.refresh_library().await });
                    }
                });
            });
    }

    fn show_library_state(&self, info: Option<LibraryInfo>) {
        let text = &self.text;
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_open(info.is_some());
        {
            let mut status = self.status.borrow_mut();
            status.library = info.as_ref().map(|i| (i.name.clone(), i.conflicts));
            status.unreadable = info.as_ref().map_or(0, |i| i.unreadable.len());
        }
        self.show_status_bar();
        let Some(info) = info else {
            let mut view = self.library.borrow_mut();
            view.info = None;
            for tab in &mut view.tabs {
                tab.set_hits(Vec::new());
                tab.total = 0;
            }
            drop(view);
            self.show_library_tabs();
            return;
        };
        model.set_name(
            text.text_with("library-panel-library", &[("name", &info.name)])
                .into(),
        );
        let count = |id: &str, count: usize| {
            if count == 0 {
                SharedString::new()
            } else {
                text.text_with(id, &[("count", &count.to_string())]).into()
            }
        };
        model.set_conflicts_text(count("library-panel-conflicts", info.conflicts));
        model.set_unreadable_text(count("library-panel-unreadable", info.unreadable.len()));
        model.set_placeholders_text(count("library-panel-placeholders", info.placeholders));
        self.status.borrow_mut().unreadable = info.unreadable.len();
        self.show_status_bar();
        self.show_unreadable(&info.unreadable);

        // Field definitions the manifest declares; ones this version cannot
        // read are left out.
        let fields: Vec<FieldDefinition> = info
            .fields
            .iter()
            .filter_map(|field| serde_json::from_value(field.clone()).ok())
            .collect();
        let mut view = self.library.borrow_mut();
        if view.fields != fields {
            for tab in &mut view.tabs {
                tab.filters = empty_filters(&fields);
                // A sorted-by field that has gone sorts by relevance.
                if tab.sort.as_ref().is_some_and(|(column, _)| {
                    is_metadata_column(column) && !fields.iter().any(|f| f.key.as_str() == column)
                }) {
                    tab.sort = None;
                }
            }
            view.fields = fields;
        }
        view.info = Some(info);
    }

    /// Changes a tab's settings and searches again.
    fn change_tab(&self, tab: i32, change: impl FnOnce(&mut TabView)) {
        let Some(index) = usize::try_from(tab)
            .ok()
            .filter(|i| *i < LibraryTab::ALL.len())
        else {
            return;
        };
        change(&mut self.library.borrow_mut().tabs[index]);
        self.library_search(index);
    }

    /// Sorts by a column: by it, then reversed, then back to the best match.
    fn sort_by(&self, tab: i32, column: i32) {
        let Some(name) = self
            .library
            .borrow()
            .tab(tab)
            .and_then(|view| view.columns.get(usize::try_from(column).ok()?).cloned())
        else {
            return;
        };
        // Icons, with nothing to sort by.
        if name == opal_api::columns::USE_FOR {
            return;
        }
        self.change_tab(tab, |view| {
            view.sort = match view.sort.take() {
                Some((sorted, false)) if sorted == name => Some((name, true)),
                Some((sorted, true)) if sorted == name => None,
                _ => Some((name, false)),
            };
        });
    }

    /// The columns a tab can show: its built-in ones, then the custom
    /// fields that apply to its items. Each with its heading.
    fn column_choices(&self, view: &TabView, fields: &[FieldDefinition]) -> Vec<(String, String)> {
        let mut choices: Vec<(String, String)> = view
            .tab
            .columns()
            .into_iter()
            .map(|column| (column.to_owned(), self.column_title(column, fields)))
            .collect();
        choices.extend(
            fields
                .iter()
                .filter(|field| view.applies(field))
                .map(|field| (field.key.as_str().to_owned(), field_label(field))),
        );
        choices
    }

    fn column_title(&self, column: &str, fields: &[FieldDefinition]) -> String {
        if let Some(field) = fields.iter().find(|field| field.key.as_str() == column) {
            return field_label(field);
        }
        let id = format!("library-column-{}", column.replace('_', "-"));
        if self.text.has(&id) {
            self.text.text(&id)
        } else {
            column.to_owned()
        }
    }

    /// Shows or hides a column, as `library.set_columns`.
    fn toggle_column(&self, tab: i32, choice: i32) {
        let (tab, columns) = {
            let view = self.library.borrow();
            let Some(tab_view) = view.tab(tab) else {
                return;
            };
            let choices = self.column_choices(tab_view, &view.fields);
            let Some((column, _)) = usize::try_from(choice).ok().and_then(|i| choices.get(i))
            else {
                return;
            };
            if column == TITLE {
                return;
            }
            let mut columns = tab_view.columns.clone();
            if let Some(at) = columns.iter().position(|c| c == column) {
                columns.remove(at);
            } else {
                // In the order the menu offers them.
                columns.push(column.clone());
                columns.sort_by_key(|c| choices.iter().position(|(id, _)| id == c));
            }
            (tab_view.tab, columns)
        };
        self.dispatch(SetLibraryColumns { tab, columns }.into());
    }

    fn set_filter(&self, tab: i32, filter: i32, value: FilterValue) {
        let Ok(filter) = usize::try_from(filter) else {
            return;
        };
        self.change_tab(tab, |view| {
            if let Some(slot) = view.filters.get_mut(filter) {
                *slot = value;
            }
        });
    }

    /// Searches with a tab's settings and shows the results.
    pub(super) fn library_search(&self, tab: usize) {
        let (search, number) = {
            let mut view = self.library.borrow_mut();
            if view.info.is_none() {
                return;
            }
            let fields = view.fields.clone();
            let Some(tab_view) = view.tabs.get_mut(tab) else {
                return;
            };
            tab_view.searches += 1;
            (tab_view.search(&fields), tab_view.searches)
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let result = core.ask(search).await;
            operator.show_results(tab, number, result);
        });
    }

    fn show_results(&self, tab: usize, number: u64, result: Result<SearchResults, ApiError>) {
        if self.library.borrow().tabs[tab].searches != number {
            return;
        }
        let results = match result {
            Ok(results) => results,
            Err(ApiError::NoLibrary) => {
                self.show_library_state(None);
                return;
            }
            Err(error) => {
                self.show_error(&error);
                return;
            }
        };
        {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            tab_view.set_hits(results.hits);
            if !tab_view
                .selected
                .as_ref()
                .is_some_and(|id| tab_view.places.contains_key(id))
            {
                tab_view.selected = None;
            }
            // Items the tab no longer shows can't be chosen.
            let places = &tab_view.places;
            tab_view.chosen.retain(|id| places.contains_key(id));
            tab_view.total = results.total;
        }
        if super::themes::is_themes(tab) {
            let hits = self.library.borrow().tabs[tab].hits.clone();
            self.draw_thumbnails(&hits);
        }
        self.show_tab(tab);
        // Loops showing their items read them again: they may have
        // changed.
        self.refresh_loop_items(tab);
        // So are the fonts its presentations are missing.
        let presentations = self.library.borrow().tabs[tab]
            .hits
            .iter()
            .any(|hit| hit.item.kind == "presentation");
        if presentations {
            self.check_listed_fonts();
        }
    }

    /// The items tab `tab` shows.
    pub(super) fn tab_hits(&self, tab: usize) -> Vec<SearchHit> {
        self.library.borrow().tabs[tab].hits.clone()
    }

    /// Shows tab `tab` again, as it is.
    /// Changes how a tab's sidebar shows, without searching again.
    fn change_sidebar(&self, tab: i32, change: impl FnOnce(&mut TabView)) {
        let Some(index) = usize::try_from(tab)
            .ok()
            .filter(|i| *i < LibraryTab::ALL.len())
        else {
            return;
        };
        change(&mut self.library.borrow_mut().tabs[index]);
        self.show_tab(index);
    }

    pub(super) fn show_library_tab(&self, tab: usize) {
        self.show_tab(tab);
    }

    /// Selects item `id` in tab `tab` once it shows it.
    pub(super) fn select_in_tab(&self, tab: usize, id: String) {
        if let Some(view) = self.library.borrow_mut().tabs.get_mut(tab) {
            view.chosen = vec![id.clone()];
            view.anchor = Some(id.clone());
            view.selected = Some(id);
        }
    }

    /// The presentations the tabs list, by id.
    pub(super) fn listed_presentations(&self) -> Vec<String> {
        let view = self.library.borrow();
        view.tabs
            .iter()
            .flat_map(|tab| &tab.hits)
            .filter(|hit| hit.item.kind == "presentation")
            .map(|hit| hit.item.id.clone())
            .collect()
    }

    pub(super) fn show_library_tabs(&self) {
        for tab in 0..LibraryTab::ALL.len() {
            self.show_tab(tab);
        }
    }

    /// Shows a tab's rows, columns and controls.
    fn show_tab(&self, tab: usize) {
        let (rows, count) = {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            tab_view.before = self.rows_before(tab_view);
            tab_view.marked = tab_view.marked_rows();
            let count = tab_view.hits.len();
            (view.rows[tab].clone(), count)
        };
        rows.reset(count);
        let state = self.tab_state(tab);
        let selected = self.library.borrow().tabs[tab].selected_index();
        let model = self.window.global::<LibraryModel<'_>>();
        let tabs = model.get_tabs();
        if tab < tabs.row_count() {
            tabs.set_row_data(tab, state);
        }
        let selection = model.get_selected();
        if tab < selection.row_count() {
            selection.set_row_data(tab, selected);
        }
        self.show_chosen_count(tab);
    }

    /// Marks the rows of tab `tab` that are chosen, and says how many.
    fn show_chosen(&self, tab: usize) {
        let (rows, changed) = {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            let marked = tab_view.marked_rows();
            let changed: Vec<usize> = marked
                .symmetric_difference(&tab_view.marked)
                .copied()
                .collect();
            tab_view.marked = marked;
            (view.rows[tab].clone(), changed)
        };
        // Only rows that are shown are built again.
        for row in changed {
            rows.changed(row);
        }
        self.show_chosen_count(tab);
    }

    fn show_chosen_count(&self, tab: usize) {
        let count = {
            let view = self.library.borrow();
            let tab_view = &view.tabs[tab];
            tab_view
                .chosen
                .len()
                .max(usize::from(tab_view.selected.is_some()))
        };
        let counts = self.window.global::<LibraryModel<'_>>().get_chosen_counts();
        if tab < counts.row_count() {
            counts.set_row_data(tab, i32::try_from(count).unwrap_or(i32::MAX));
        }
    }

    #[allow(clippy::too_many_lines, reason = "one field of the tab each")]
    fn tab_state(&self, tab: usize) -> LibraryTabState {
        let text = &self.text;
        let view = self.library.borrow();
        let tab_view = &view.tabs[tab];
        let fields = &view.fields;
        let total: f32 = tab_view.columns.iter().map(|c| stretch(c)).sum();
        let mut through = 0.0;
        let columns: Vec<LibraryColumn> = tab_view
            .columns
            .iter()
            .enumerate()
            .map(|(n, column)| LibraryColumn {
                title: self.column_title(column, fields).into(),
                share: stretch(column) / total.max(f32::EPSILON),
                through: if n == 0 {
                    0.0
                } else {
                    through += stretch(column) / total.max(f32::EPSILON);
                    through
                },
                sort: match &tab_view.sort {
                    Some((sorted, false)) if sorted == column => 1,
                    Some((sorted, true)) if sorted == column => 2,
                    _ => 0,
                },
            })
            .collect();
        let rows = ModelRc::from(view.rows[tab].clone());
        let column_choices: Vec<LibraryColumnChoice> = self
            .column_choices(tab_view, fields)
            .into_iter()
            .map(|(id, title)| LibraryColumnChoice {
                title: title.into(),
                shown: tab_view.columns.contains(&id),
                fixed: id == TITLE,
            })
            .collect();
        // Media names its four types always; Presentations has more, and
        // names those the library has (or that are chosen).
        let every = tab_view.tab == LibraryTab::Media;
        let toggles: Vec<LibraryToggle> = toggles(tab_view.tab)
            .iter()
            .enumerate()
            .filter_map(|(index, (kind, id))| {
                let count = tab_view.type_counts.get(index).copied().unwrap_or(0);
                let on = tab_view.types.contains(kind);
                (every || on || count > 0).then(|| LibraryToggle {
                    title: text.text(id).into(),
                    kind: (*kind).into(),
                    index: i32::try_from(index).unwrap_or(0),
                    on,
                    count: if count == 0 {
                        SharedString::new()
                    } else {
                        count.to_string().into()
                    },
                })
            })
            .collect();
        let new_items: Vec<LibraryNew> = new_kinds(tab_view.tab)
            .iter()
            .map(|kind| LibraryNew {
                kind: (*kind).into(),
                title: text.text(&format!("library-panel-new-{kind}")).into(),
            })
            .collect();
        let filters: Vec<LibraryFilter> = fields
            .iter()
            .zip(&tab_view.filters)
            .filter(|(field, _)| tab_view.applies(field))
            .map(|(field, value)| {
                let label = field_label(field);
                let (choices, selected, typed) = match value {
                    FilterValue::Choice(n) => {
                        let mut choices = vec![text.text("library-panel-filter-any")];
                        choices.extend(field.choices.iter().cloned());
                        (choices, *n, String::new())
                    }
                    FilterValue::Typed(typed) => (Vec::new(), 0, typed.clone()),
                };
                LibraryFilter {
                    label: label.into(),
                    choices: super::strings(choices),
                    selected: i32::try_from(selected).unwrap_or(0),
                    value: typed.into(),
                }
            })
            .collect();
        let on = tab_view.filters_on(fields);
        let name = tab_view.tab.as_str();
        let empty = if view.info.as_ref().is_some_and(|info| info.items == 0) {
            text.text("library-panel-empty")
        } else if !tab_view.query.trim().is_empty() {
            text.text_with(
                "library-panel-no-matches",
                &[("query", tab_view.query.trim())],
            )
        } else if on > 0
            || tab_view.favourites
            || !tab_view.types.is_empty()
            || tab_view.folder.is_some()
            || !tab_view.tags.is_empty()
        {
            text.text("library-panel-no-matches-filtered")
        } else {
            text.text(&format!("library-panel-none-{name}"))
        };
        let count = text.text_with(
            &format!("library-panel-count-{name}"),
            &[("count", &tab_view.total.to_string())],
        );
        let folders = self.folder_state(tab_view, view.info.as_ref());
        LibraryTabState {
            folder_tab: folders.folder_tab,
            all_text: folders.all_text,
            all_count: SharedString::new(),
            all_selected: folders.all_selected,
            folders: folders.folders,
            tags: folders.tags,
            more_tags_text: folders.more_tags_text,
            tag_filter: folders.tag_filter,
            tag_filter_shown: folders.tag_filter_shown,
            saved: folders.saved,
            chips: folders.chips,
            can_save: folders.can_save,
            top_text: folders.top_text,
            has_grid: tab_view.tab.has_grid(),
            grid: tab_view.grid && tab_view.tab.has_grid(),
            rows,
            columns: ModelRc::new(VecModel::from(columns)),
            column_choices: ModelRc::new(VecModel::from(column_choices)),
            toggles: ModelRc::new(VecModel::from(toggles)),
            new_items: ModelRc::new(VecModel::from(new_items)),
            favourites: tab_view.favourites,
            filters: ModelRc::new(VecModel::from(filters)),
            filters_text: if on == 0 {
                text.text("library-panel-filters")
            } else {
                text.text_with("library-panel-filters-on", &[("count", &on.to_string())])
            }
            .into(),
            filters_on: on > 0,
            count_text: if view.info.is_some() {
                count.into()
            } else {
                SharedString::new()
            },
            empty_text: empty.into(),
            search_placeholder: text.text(&format!("library-panel-search-{name}")).into(),
        }
    }

    /// Row `index` of tab `tab`, built as the list asks for it.
    fn library_row(&self, tab: usize, index: usize) -> Option<LibraryRow> {
        let text = &self.text;
        let view = self.library.try_borrow().ok()?;
        let tab_view = view.tabs.get(tab)?;
        let hit = tab_view.hits.get(index)?;
        let mut row = row(text, hit, &tab_view.columns);
        // A presentation Opal draws: its fonts, and a mark while any are
        // missing.
        if hit.item.kind == "presentation"
            && let Some(missing) = self.listed_fonts(&hit.item.id)
        {
            row.fonts = true;
            row.problem = super::presentation_fonts::with_problem(&row.problem, &missing).into();
        }
        // A loop showing its items, under it.
        if tab_view.tab == LibraryTab::Loops {
            row.expandable = true;
            row.expanded = tab_view.expanded.contains(&hit.item.id);
            if row.expanded
                && let Some(looping) = tab_view.loop_items.get(&hit.item.id)
            {
                row.children = ModelRc::new(VecModel::from(loops::children(text, looping)));
            }
        }
        // Rows with lines under them before this one, for finding where it
        // is.
        if let Some((lines, children)) = tab_view.before.get(index) {
            row.lines_before = *lines;
            row.children_before = *children;
        }
        row.chosen = tab_view.marked.contains(&index);
        if hit.item.kind == "theme" {
            let (default, bible) = view.info.as_ref().map_or((None, None), |info| {
                (info.default_theme.as_deref(), info.bible_theme.as_deref())
            });
            let defaults = super::themes::Defaults::of(&hit.item.id, default, bible);
            row.badge = defaults.badge(text).into();
            row.for_songs = defaults.songs;
            row.for_bibles = defaults.bibles;
            if let Some(image) = self.thumbnail(&hit.item.id) {
                row.thumbnail = image;
            }
        }
        if pictured(hit) {
            row.pictured = true;
            if let Some(thumb) = self.thumb_held(&hit.item.id, 0) {
                row.thumbnail = thumb.image();
                row.no_picture = thumb.none();
                row.redrawing = thumb.redrawing();
            }
        }
        Some(row)
    }

    /// For each of a tab's rows, how many rows before it have a search's
    /// line under them, and how many loop items show under the rows
    /// before it.
    fn rows_before(&self, tab_view: &TabView) -> Vec<(i32, i32)> {
        let mut lines = 0;
        let mut children = 0;
        tab_view
            .hits
            .iter()
            .map(|hit| {
                let before = (lines, children);
                if snippet_shown(hit).is_some() {
                    lines += 1;
                }
                if tab_view.tab == LibraryTab::Loops
                    && tab_view.expanded.contains(&hit.item.id)
                    && let Some(looping) = tab_view.loop_items.get(&hit.item.id)
                {
                    children +=
                        i32::try_from(loops::children(&self.text, looping).len()).unwrap_or(0);
                }
                before
            })
            .collect()
    }

    fn library_select(&self, tab: i32, index: i32) {
        let Some(tab) = usize::try_from(tab)
            .ok()
            .filter(|i| *i < LibraryTab::ALL.len())
        else {
            return;
        };
        let selected = {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            let hit = usize::try_from(index)
                .ok()
                .and_then(|i| tab_view.hits.get(i));
            tab_view.selected = hit.map(|hit| hit.item.id.clone());
            tab_view.chosen = tab_view.selected.iter().cloned().collect();
            tab_view.anchor.clone_from(&tab_view.selected);
            tab_view.selected_index()
        };
        let selection = self.window.global::<LibraryModel<'_>>().get_selected();
        if tab < selection.row_count() {
            selection.set_row_data(tab, selected);
        }
        self.library.borrow_mut().menu_tab = tab;
        self.window
            .global::<crate::MainMenu<'_>>()
            .set_has_item(selected >= 0);
        self.show_chosen(tab);
        self.preview_chosen(tab);
    }

    /// Puts tab `tab`'s selected item (with several chosen, the one the
    /// keys are on) in Preview as soon as it is chosen, if it is one that
    /// can show (Settings › Live can turn this off). Videos and sound
    /// wait there, paused, until played or sent live.
    fn preview_chosen(&self, tab: usize) {
        if !self.view.borrow().behaviour.click_previews {
            return;
        }
        let path = {
            let view = self.library.borrow();
            let root = view.info.as_ref().map(|info| info.root.clone());
            view.tabs[tab]
                .selected_hit()
                .filter(|hit| previews_when_chosen(hit))
                .zip(root)
                .map(|(hit, root)| {
                    std::path::Path::new(&root)
                        .join(&hit.item.path)
                        .to_string_lossy()
                        .into_owned()
                })
        };
        if let Some(path) = path {
            self.preview_path(path);
        }
    }

    /// Puts the item at `path` in Preview (`preview.load_item`). While one
    /// is loading, only the last asked for meanwhile follows it, so
    /// holding an arrow key down never queues up every item passed.
    fn preview_path(&self, path: String) {
        {
            let mut view = self.library.borrow_mut();
            if view.previewing {
                view.preview_next = Some(path);
                return;
            }
            view.previewing = true;
        }
        let operator = self.rc();
        spawn(async move {
            let mut path = path;
            loop {
                operator.opening(false, true);
                let answer = operator
                    .core
                    .dispatch(Command::PreviewItem(opal_api::PreviewItem {
                        path,
                        variation: None,
                        languages: None,
                    }))
                    .await;
                operator.opening(false, false);
                if let Err(error) = answer {
                    operator.show_error(&error);
                }
                let next = {
                    let mut view = operator.library.borrow_mut();
                    let next = view.preview_next.take();
                    view.previewing = next.is_some();
                    next
                };
                match next {
                    Some(next) => path = next,
                    None => break,
                }
            }
        });
    }

    /// Chooses the item at row `index` of tab `tab` with Shift (`extend`:
    /// every item from the last one chosen alone) or Command/Ctrl
    /// (`toggle`: adds it, or takes it out). The item the keys are on is
    /// previewed.
    fn library_choose(&self, tab: i32, index: i32, extend: bool, toggle: bool) {
        let Some(tab) = usize::try_from(tab)
            .ok()
            .filter(|i| *i < LibraryTab::ALL.len())
        else {
            return;
        };
        let (selected, moved) = {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            let Some(id) = usize::try_from(index)
                .ok()
                .and_then(|i| tab_view.hits.get(i))
                .map(|hit| hit.item.id.clone())
            else {
                return;
            };
            let was = tab_view.selected.clone();
            if tab_view.chosen.is_empty() {
                tab_view.chosen = tab_view.selected.iter().cloned().collect();
            }
            if extend {
                let place = |id: &str| tab_view.places.get(id).copied();
                let to = place(&id).unwrap_or(0);
                let from = tab_view
                    .anchor
                    .as_deref()
                    .or(tab_view.selected.as_deref())
                    .and_then(place)
                    .unwrap_or(to);
                let (low, high) = (from.min(to), from.max(to));
                tab_view.chosen = tab_view.hits[low..=high]
                    .iter()
                    .map(|hit| hit.item.id.clone())
                    .collect();
                if tab_view.anchor.is_none() {
                    tab_view.anchor = tab_view.hits.get(from).map(|hit| hit.item.id.clone());
                }
                tab_view.selected = Some(id);
            } else if toggle {
                if let Some(at) = tab_view.chosen.iter().position(|c| *c == id) {
                    tab_view.chosen.remove(at);
                    if tab_view.selected.as_ref() == Some(&id) {
                        tab_view.selected = tab_view.chosen.last().cloned();
                    }
                } else {
                    tab_view.chosen.push(id.clone());
                    tab_view.selected = Some(id.clone());
                }
                tab_view.anchor = Some(id);
            }
            (tab_view.selected_index(), tab_view.selected != was)
        };
        let selection = self.window.global::<LibraryModel<'_>>().get_selected();
        if tab < selection.row_count() {
            selection.set_row_data(tab, selected);
        }
        self.show_chosen(tab);
        if moved {
            self.preview_chosen(tab);
        }
    }

    /// Chooses every item tab `tab` shows (after its search and filters),
    /// keeping the selected one. Nothing is previewed.
    pub(super) fn library_select_all(&self, tab: i32) {
        let Some(tab) = usize::try_from(tab)
            .ok()
            .filter(|i| *i < LibraryTab::ALL.len())
        else {
            return;
        };
        let selected = {
            let mut view = self.library.borrow_mut();
            let tab_view = &mut view.tabs[tab];
            tab_view.choose_all();
            tab_view.selected_index()
        };
        let selection = self.window.global::<LibraryModel<'_>>().get_selected();
        if tab < selection.row_count() {
            selection.set_row_data(tab, selected);
        }
        self.library.borrow_mut().menu_tab = tab;
        self.window
            .global::<crate::MainMenu<'_>>()
            .set_has_item(selected >= 0);
        self.show_chosen(tab);
    }

    /// The ids of the items chosen in tab `tab`, in the tab's order: several
    /// chosen together, or the selected one.
    pub(super) fn chosen_ids(&self, tab: i32) -> Vec<String> {
        self.library
            .borrow()
            .tab(tab)
            .map_or_default(TabView::chosen_ids)
    }

    /// Marks the items chosen in tab `tab` as favourites, or not. Several
    /// all become favourites unless they all are already.
    fn library_set_favourite(&self, tab: i32, favourite: bool) {
        let (mut ids, all) = {
            let view = self.library.borrow();
            let Some(tab_view) = view.tab(tab) else {
                return;
            };
            let hits = tab_view.chosen_hits();
            let all = hits.iter().all(|hit| hit.item.favourite);
            (tab_view.chosen_ids(), all)
        };
        if ids.is_empty() {
            return;
        }
        let favourite = if ids.len() > 1 { !all } else { favourite };
        let id = ids.remove(0);
        self.dispatch(
            opal_api::SetFavourite {
                id,
                favourite,
                others: ids,
            }
            .into(),
        );
    }

    /// The items chosen in tab `tab` that a loop can show (custom slides,
    /// countdowns, web pages, presentations, pictures and videos), in the
    /// tab's order: their ids and titles.
    pub(super) fn chosen_loopable(&self, tab: i32) -> Vec<(String, String)> {
        let view = self.library.borrow();
        let Some(tab) = view.tab(tab) else {
            return Vec::new();
        };
        tab.chosen_hits()
            .into_iter()
            .filter(|hit| loopable(&hit.item.kind, &hit.item_type))
            .map(|hit| (hit.item.id.clone(), hit.item.title.clone()))
            .collect()
    }

    /// The tab Edit › Edit item… and its neighbours act on.
    pub(super) fn menu_tab(&self) -> i32 {
        i32::try_from(self.library.borrow().menu_tab).unwrap_or(0)
    }

    pub(super) fn selected_id(&self, tab: i32) -> Option<String> {
        self.library.borrow().tab(tab)?.selected.clone()
    }

    /// Makes a PDF copy of tab `tab`'s selected presentation
    /// (`library.convert_to_pdf`), saying so while the app works, and
    /// selects the copy once it is in the library.
    fn convert_to_pdf(&self, tab: i32) {
        let Some(id) = self.selected_id(tab) else {
            return;
        };
        let title = self
            .library
            .borrow()
            .tab(tab)
            .and_then(|tab| tab.hits.iter().find(|hit| hit.item.id == id))
            .map_or_default(|hit| hit.item.title.clone());
        self.show_message(
            &self
                .text
                .text_with("library-panel-converting-pdf", &[("title", title.as_str())]),
            false,
        );
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(opal_api::ConvertToPdf { id }).await {
                Ok(receipt) => {
                    let added = receipt.events.iter().find_map(|event| match event {
                        Event::LibraryItemAdded { id, title, .. } => {
                            Some((id.clone(), title.clone()))
                        }
                        _ => None,
                    });
                    if let Some((id, title)) = added {
                        operator.select_id("presentation", id);
                        operator.refresh_library_soon();
                        operator.show_message(
                            &operator.text.text_with(
                                "library-panel-converted-pdf",
                                &[("title", title.as_str())],
                            ),
                            false,
                        );
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Learns whether PowerPoint is here and used, for its slide show
    /// settings in the item menu.
    pub(super) fn refresh_presentation_apps(&self) {
        let operator = self.rc();
        spawn(async move {
            let Ok(apps) = operator.core.ask(opal_api::ListPresentationApps {}).await else {
                return;
            };
            let here = apps.apps.iter().any(|app| {
                app.app == opal_api::PresentationApp::Powerpoint && app.installed && app.used
            });
            operator
                .window
                .global::<LibraryModel<'_>>()
                .set_powerpoint_here(here);
            operator
                .window
                .global::<crate::ServiceModel<'_>>()
                .set_powerpoint_here(here);
        });
    }

    /// Selects the item with `id` once its tab shows it.
    pub(super) fn select_id(&self, kind: &str, id: String) {
        if let Some(tab) = LibraryTab::for_kind(kind)
            && let Some(index) = LibraryTab::ALL.iter().position(|t| *t == tab)
        {
            self.library.borrow_mut().tabs[index].selected = Some(id);
        }
    }

    pub(super) fn library_new(&self, kind: &str) {
        if kind == "media" {
            self.add_media_files();
            return;
        }
        if kind == "presentation" {
            self.add_presentation_files();
            return;
        }
        if kind == "songselect" {
            self.open_songselect();
            return;
        }
        if kind == "theme" {
            self.new_theme(None);
            return;
        }
        if let Some(starter) = kind.strip_prefix("starter:") {
            self.new_theme(Some(starter));
            return;
        }
        if kind == "theme-file" {
            self.import_theme_files();
            return;
        }
        if kind == "feed" || kind == "web" {
            self.open_source(kind == "feed");
            return;
        }
        if kind == "loop" {
            self.new_library_loop();
            return;
        }
        let title = self.text.text(&format!("library-panel-untitled-{kind}"));
        let Some(mut item) = new_item(kind, &title) else {
            return;
        };
        if kind == "countdown" {
            item["content"]["seconds"] = json!(self.library.borrow().countdown_seconds);
        }
        let kind = kind.to_owned();
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(SaveItem { item }).await {
                Ok(receipt) => {
                    if let Some(id) = added(&receipt.events) {
                        operator.select_id(&kind, id.clone());
                        if let Err(error) = core.dispatch(OpenEditor { id, entry: None }).await {
                            operator.show_error(&error);
                        }
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Adds an empty loop to the library (`loops.new`) and opens it in
    /// the editor to fill in.
    fn new_library_loop(&self) {
        let title = self.text.text("library-panel-untitled-loop");
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(opal_api::NewLibraryLoop { title }).await {
                Ok(receipt) => {
                    if let Some(id) = added(&receipt.events) {
                        operator.select_id("loop", id.clone());
                        if let Err(error) = core.dispatch(OpenEditor { id, entry: None }).await {
                            operator.show_error(&error);
                        }
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks for presentation files, then adds them.
    fn add_presentation_files(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let chosen = pickers::open_files(
                &operator.window,
                &text.text("library-panel-add-presentation-title"),
                &text.text("library-panel-presentation-files"),
                opal_model::presentation::PresentationType::EXTENSIONS,
            )
            .await;
            if chosen.is_empty() {
                return;
            }
            let paths = chosen
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            match operator
                .core
                .dispatch(opal_api::AddPresentation { paths })
                .await
            {
                Ok(receipt) => operator.added_presentations(&receipt.events),
                Err(error) => operator.show_import_error(error),
            }
        });
    }

    /// Asks for pictures, videos and sound files, then adds them.
    fn add_media_files(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let extensions: Vec<&str> = [
                opal_model::media::IMAGE_EXTENSIONS,
                opal_model::media::VIDEO_EXTENSIONS,
                opal_model::media::AUDIO_EXTENSIONS,
            ]
            .concat();
            let chosen = pickers::open_files(
                &operator.window,
                &text.text("library-panel-add-media-title"),
                &text.text("library-panel-media-files"),
                &extensions,
            )
            .await;
            if chosen.is_empty() {
                return;
            }
            let paths = chosen
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            if let Err(error) = operator.core.dispatch(opal_api::AddMedia { paths }).await {
                operator.show_error(&error);
            }
        });
    }

    pub(super) fn library_edit(&self, tab: i32) {
        let Some(id) = self.selected_id(tab) else {
            return;
        };
        self.dispatch(OpenEditor { id, entry: None }.into());
    }

    pub(super) fn library_duplicate(&self, tab: i32) {
        let Some((id, kind, title)) = self
            .library
            .borrow()
            .tab(tab)
            .and_then(TabView::selected_hit)
            .map(|hit| {
                (
                    hit.item.id.clone(),
                    hit.item.kind.clone(),
                    hit.item.title.clone(),
                )
            })
        else {
            return;
        };
        let title = self
            .text
            .text_with("library-panel-copy-title", &[("title", title.as_str())]);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core
                .dispatch(DuplicateItem {
                    id,
                    title: Some(title),
                })
                .await
            {
                Ok(receipt) => {
                    if let Some(id) = added(&receipt.events) {
                        operator.select_id(&kind, id);
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks before deleting the selected item; for a theme, saying where
    /// it is used.
    pub(super) fn library_delete(&self, tab: i32) {
        // A default theme stays until another takes its place: asking first
        // would only end in the same answer.
        if let Some(error) = self.default_theme_in(tab) {
            self.show_error(&error);
            return;
        }
        let chosen = self.chosen_ids(tab);
        if chosen.len() > 1 {
            let cautions = self.delete_cautions(tab, &chosen);
            self.ask_to_delete_several(chosen, &cautions);
            return;
        }
        let Some((id, title, kind)) = self
            .library
            .borrow()
            .tab(tab)
            .and_then(TabView::selected_hit)
            .map(|hit| {
                (
                    hit.item.id.clone(),
                    hit.item.title.clone(),
                    hit.item.kind.clone(),
                )
            })
        else {
            return;
        };
        if kind == "theme" {
            self.delete_theme(id, title);
            return;
        }
        let cautions = self.delete_cautions(tab, std::slice::from_ref(&id));
        let body = self.text.text("library-panel-delete-body") + &cautions;
        self.ask_to_delete(id, title, body);
    }

    /// What deleting the items `ids` in tab `tab` leaves behind, as
    /// sentences to end the confirmation with: one of them is live, or
    /// some are in the service. Empty for neither.
    fn delete_cautions(&self, tab: i32, ids: &[String]) -> String {
        let several = if ids.len() > 1 { "-several" } else { "" };
        let live = self
            .view
            .borrow()
            .live
            .as_ref()
            .and_then(|live| live.item.as_ref())
            .map(|item| item.path.clone());
        let is_live = live.is_some_and(|live| {
            let view = self.library.borrow();
            let (Some(info), Some(tab)) = (&view.info, view.tab(tab)) else {
                return false;
            };
            let root = std::path::Path::new(&info.root);
            tab.hits.iter().any(|hit| {
                ids.contains(&hit.item.id)
                    && root.join(&hit.item.path) == std::path::Path::new(&live)
            })
        });
        let in_service = self.service.borrow().service.as_ref().map_or(0, |service| {
            ids.iter()
                .filter(|id| {
                    service
                        .entries
                        .iter()
                        .any(|entry| entry.item.as_ref() == Some(*id))
                })
                .count()
        });
        let mut cautions = String::new();
        if is_live {
            cautions.push(' ');
            cautions += &self
                .text
                .text(&format!("library-panel-delete{several}-live"));
        }
        if in_service > 0 {
            cautions.push(' ');
            cautions += &self.text.text_with(
                &format!("library-panel-delete{several}-in-service"),
                &[("count", &in_service.to_string())],
            );
        }
        cautions
    }

    /// The error deleting the items chosen in tab `tab` would end in when
    /// one is a default theme, naming it and what it is the default for.
    fn default_theme_in(&self, tab: i32) -> Option<opal_api::ApiError> {
        let (default, bible) = self.library_themes();
        let view = self.library.borrow();
        let tab_view = view.tab(tab)?;
        let ids = tab_view.chosen_ids();
        tab_view
            .hits
            .iter()
            .filter(|hit| ids.contains(&hit.item.id))
            .find_map(|hit| {
                let id = Some(&hit.item.id);
                let default_for = match (default.as_ref() == id, bible.as_ref() == id) {
                    (true, true) => "both",
                    (true, false) => "songs",
                    (false, true) => "bible",
                    (false, false) => return None,
                };
                Some(opal_api::ApiError::ThemeIsDefault {
                    title: hit.item.title.clone(),
                    default_for: default_for.into(),
                })
            })
    }

    /// Asks whether to delete item `id`, saying `body`.
    pub(super) fn ask_to_delete(&self, id: String, title: String, body: String) {
        let confirm = self.window.global::<crate::ConfirmModel<'_>>();
        confirm.set_heading(
            self.text
                .text_with("library-panel-delete-heading", &[("title", &title)])
                .into(),
        );
        confirm.set_body(body.into());
        confirm.set_confirm_text(self.text.text("library-panel-delete").into());
        confirm.set_alternate_text(SharedString::new());
        confirm.set_danger(true);
        self.library.borrow_mut().pending_delete = Some((vec![id], title));
        confirm.set_open(true);
    }

    /// Asks once whether to delete the items `ids`, naming how many.
    fn ask_to_delete_several(&self, ids: Vec<String>, cautions: &str) {
        let confirm = self.window.global::<crate::ConfirmModel<'_>>();
        let count = ids.len().to_string();
        confirm.set_heading(
            self.text
                .text_with("library-panel-delete-several-heading", &[("count", &count)])
                .into(),
        );
        let body = self.text.text("library-panel-delete-several-body") + cautions;
        confirm.set_body(body.into());
        confirm.set_confirm_text(self.text.text("library-panel-delete").into());
        confirm.set_alternate_text(SharedString::new());
        confirm.set_danger(true);
        self.library.borrow_mut().pending_delete = Some((ids, String::new()));
        confirm.set_open(true);
    }

    /// Deletes the item the confirmation was about, with Undo offered.
    fn library_delete_confirmed(&self) {
        self.window
            .global::<crate::ConfirmModel<'_>>()
            .set_open(false);
        let Some((mut ids, title)) = self.library.borrow_mut().pending_delete.take() else {
            return;
        };
        if ids.is_empty() {
            return;
        }
        let id = ids.remove(0);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let count = ids.len() + 1;
            match core.dispatch(DeleteItem { id, others: ids }).await {
                Ok(_) => {
                    let message = if count > 1 {
                        operator.text.text_with(
                            "library-panel-deleted-several",
                            &[("count", &count.to_string())],
                        )
                    } else {
                        operator
                            .text
                            .text_with("library-panel-deleted", &[("title", &title)])
                    };
                    let undo = operator.text.text("library-panel-undo");
                    operator.show_message_with_action(&message, &undo, Undo {}.into());
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks for a folder, then opens the library in it, or makes a new one
    /// there named after the folder. Either way it is the open library
    /// afterwards.
    pub(super) fn choose_library(&self, create: bool) {
        let operator = self.rc();
        spawn(async move {
            let title = operator.text.text(if create {
                "library-panel-choose-new"
            } else {
                "library-panel-choose-open"
            });
            let Some(folder) = pickers::folder(&operator.window, &title).await else {
                return;
            };
            operator.open_library_folder(folder, create).await;
        });
    }

    /// Opens the library in `folder`, or (`create`) makes a new one there
    /// named after the folder, with the Bibles that come with Opal, and
    /// opens it.
    pub(super) async fn open_library_folder(&self, folder: std::path::PathBuf, create: bool) {
        let core = &self.core;
        let path = folder.to_string_lossy().into_owned();
        let result = if create {
            let name = folder
                .file_name()
                .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
            // A new library starts with the Bibles that come with Opal.
            match core.dispatch(CreateLibrary { path, name }).await {
                Ok(receipt) => core
                    .dispatch(opal_api::AddBundledBibles { bible: None })
                    .await
                    .map(|_| receipt),
                Err(error) => Err(error),
            }
        } else {
            core.dispatch(OpenLibrary { path }).await
        };
        if let Err(error) = result {
            self.show_error(&error);
        }
    }

    /// Asks where to save, then writes the selected item (with the styles
    /// and files it uses) as a pack.
    fn library_export(&self, tab: i32) {
        let ids = self.chosen_ids(tab);
        if ids.len() > 1 {
            let name = self
                .library
                .borrow()
                .info
                .as_ref()
                .map(|info| info.name.clone());
            self.export_packed(ids, name);
        } else if let Some(id) = ids.into_iter().next() {
            self.export_pack(id);
        }
    }

    /// Asks where to save, then writes item `id` (with the styles and
    /// files it uses) as a pack.
    pub(super) fn export_pack(&self, id: String) {
        self.export_packed(vec![id], None);
    }

    /// Saves items `ids` as one pack (see [`Self::export_packed_now`]),
    /// asking first when they carry fonts that don't allow embedding.
    fn export_packed(&self, ids: Vec<String>, name: Option<String>) {
        let operator = self.rc();
        spawn(async move {
            let ask = opal_api::ListRestrictedFonts { items: ids.clone() };
            let fonts = operator
                .core
                .ask(ask)
                .await
                .map_or_default(|listed| listed.fonts);
            if fonts.is_empty() {
                operator.export_packed_now(ids, name);
                return;
            }
            let text = &operator.text;
            let count = fonts.len().to_string();
            let named = fonts.join(", ");
            operator.ask_question(
                super::app::Question::ExportWithFonts(ids, name),
                &text.text_with("library-panel-export-fonts-heading", &[("count", &count)]),
                &text.text_with(
                    "library-panel-export-fonts-body",
                    &[("count", &count), ("fonts", &named)],
                ),
                &text.text("library-panel-export-fonts-confirm"),
                &text.text("library-panel-cancel"),
            );
        });
    }

    /// Asks where to save, then writes items `ids` (with the styles and
    /// files they use) as one pack, suggesting a file named after `name`,
    /// or after the first item.
    pub(super) fn export_packed_now(&self, ids: Vec<String>, name: Option<String>) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let text = &operator.text;
            let title = match name {
                Some(name) => name,
                None => match core.ask(opal_api::GetItem { id: ids[0].clone() }).await {
                    Ok(details) => details.info.title,
                    Err(error) => {
                        operator.show_error(&error);
                        return;
                    }
                },
            };
            let file_name = export_name(&title, "opal-pack");
            let Some(path) = pickers::save_file(
                &operator.window,
                &text.text("library-panel-export-title"),
                &text.text("library-panel-pack-files"),
                &["opal-pack"],
                &file_name,
            )
            .await
            else {
                return;
            };
            let shown = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let export = ExportPack {
                items: ids,
                all: false,
                path: path.to_string_lossy().into_owned(),
            };
            match core.dispatch(export).await {
                Ok(_) => operator.show_message(
                    &text.text_with("library-panel-exported", &[("file", &shown)]),
                    false,
                ),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Asks where to save, then writes the selected song or custom slides
    /// as an OpenLyrics file (`library.export_openlyrics`).
    /// Export › Presentation…: the chosen item as a `PowerPoint` or
    /// `OpenDocument` file.
    fn library_export_slides(&self, tab: i32) {
        let Some((id, title)) = self
            .library
            .borrow()
            .tab(tab)
            .and_then(TabView::selected_hit)
            .map(|hit| (hit.item.id.clone(), hit.item.title.clone()))
        else {
            return;
        };
        let name = export_name(&title, "pptx");
        self.save_slides(name, move |path| {
            opal_api::ExportItemSlides {
                items: vec![id.clone()],
                path,
            }
            .into()
        });
    }

    /// Asks where to save a presentation file (`name` to start with), then
    /// runs `command` for it, saying when it is done.
    pub(super) fn save_slides(
        &self,
        name: String,
        command: impl Fn(String) -> opal_api::Command + 'static,
    ) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = pickers::save_file(
                &operator.window,
                &text.text("export-slides-title"),
                &text.text("export-slides-kind"),
                &["pptx", "odp"],
                &name,
            )
            .await
            else {
                return;
            };
            let mut path = path;
            if !matches!(
                path.extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("pptx" | "odp")
            ) {
                let wanted = std::path::Path::new(&name)
                    .extension()
                    .map_or_else(|| "pptx".into(), |e| e.to_string_lossy().into_owned());
                path.set_extension(wanted);
            }
            let file = path
                .file_name()
                .map_or_default(|n| n.to_string_lossy().into_owned());
            operator.show_message(
                &text.text_with("export-slides-saving", &[("file", &file)]),
                false,
            );
            match operator
                .core
                .dispatch(command(path.to_string_lossy().into_owned()))
                .await
            {
                Ok(_) => operator.show_message(
                    &text.text_with("export-slides-saved", &[("file", &file)]),
                    false,
                ),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    fn library_export_openlyrics(&self, tab: i32) {
        let Some(id) = self
            .library
            .borrow()
            .tab(tab)
            .and_then(TabView::selected_hit)
            .map(|hit| hit.item.id.clone())
        else {
            return;
        };
        self.export_openlyrics(id);
    }

    /// Asks where to save, then writes song or custom slides `id` as an
    /// OpenLyrics file (`library.export_openlyrics`).
    pub(super) fn export_openlyrics(&self, id: String) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let text = &operator.text;
            // Named for the song's title alone.
            let file_name = match core.ask(opal_api::GetItem { id: id.clone() }).await {
                Ok(details) => export_name(&details.info.title, "xml"),
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            let Some(path) = pickers::save_file(
                &operator.window,
                &text.text("library-panel-export-openlyrics-title"),
                &text.text("library-panel-openlyrics-files"),
                &["xml"],
                &file_name,
            )
            .await
            else {
                return;
            };
            let shown = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let export = opal_api::ExportOpenLyrics {
                items: vec![id],
                path: path.to_string_lossy().into_owned(),
            };
            match core.dispatch(export).await {
                Ok(_) => operator.show_message(
                    &text.text_with("library-panel-exported", &[("file", &shown)]),
                    false,
                ),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Chooses row `row` of the library tab named `panel` (Songs when it
    /// names none) and opens its item menu, for checking it by screenshot.
    /// On macOS and Windows, run with `SLINT_NO_MUDA=1` so the menu is drawn
    /// in the window, where the screenshot sees it.
    pub fn dev_menu(&self, panel: Option<&str>, row: i32, chosen: i32) {
        let tab = LibraryTab::ALL
            .iter()
            .position(|tab| Some(tab.as_str()) == panel)
            .unwrap_or(0);
        let tab = i32::try_from(tab).unwrap_or(0);
        self.library_select(tab, row);
        // `--choose 0`: renames the row in place instead.
        if chosen == 0 {
            self.library_rename(tab);
            return;
        }
        // `--choose`: the rows after it too, as Shift-click chooses them.
        if chosen > 1 {
            self.library_choose(tab, row + chosen - 1, true, false);
        }
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_menu_tab(tab);
        model.set_menu_requests(model.get_menu_requests().wrapping_add(1));
    }

    /// Asks about deleting the first song, for checking the question by
    /// screenshot (`--dialog delete`).
    pub(super) fn dev_delete(&self) {
        self.library_select(0, 0);
        self.library_delete(0);
    }

    /// Asks about deleting the Themes tab's row `row`, for checking the
    /// question about a theme in use (`--dialog delete-theme:N`).
    pub(super) fn dev_delete_theme(&self, row: i32) {
        let tab = i32::try_from(super::themes::THEMES).unwrap_or(3);
        self.library_select(tab, row);
        self.library_delete(tab);
    }

    /// Puts the selected item in Preview.
    fn library_preview(&self, tab: i32) {
        let Some(path) = self.selected_path(tab) else {
            return;
        };
        self.dispatch(Command::PreviewItem(opal_api::PreviewItem {
            path,
            variation: None,
            languages: None,
        }));
    }

    /// The selected item's file, on this computer.
    fn selected_path(&self, tab: i32) -> Option<String> {
        let view = self.library.borrow();
        let info = view.info.as_ref()?;
        let hit = view.tab(tab).and_then(TabView::selected_hit)?;
        Some(
            std::path::Path::new(&info.root)
                .join(&hit.item.path)
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn library_go_live(&self, tab: i32) {
        let path = {
            let view = self.library.borrow();
            let (Some(info), Some(hit)) =
                (&view.info, view.tab(tab).and_then(TabView::selected_hit))
            else {
                return;
            };
            std::path::Path::new(&info.root)
                .join(&hit.item.path)
                .to_string_lossy()
                .into_owned()
        };
        self.dispatch(Command::LoadItem(LoadItem {
            path,
            variation: None,
            languages: None,
        }));
    }
}

/// A library item being dragged: what it is and where its file is.
pub(super) struct DraggedItem {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub path: String,
    /// It can be shown (Preview and Live), as its Go live menu item can.
    pub live: bool,
    /// A loop can show it.
    pub loopable: bool,
    /// It is a picture, video or live feed, so it can be a background.
    pub background: bool,
}

impl Operator {
    /// The item `id` as tab `tab` lists it, for dragging.
    pub(super) fn dragged_item(&self, tab: i32, id: &str) -> Option<DraggedItem> {
        let view = self.library.try_borrow().ok()?;
        let root = &view.info.as_ref()?.root;
        let hit = view.tab(tab)?.hits.iter().find(|hit| hit.item.id == id)?;
        let kind = hit.item.kind.as_str();
        Some(DraggedItem {
            id: hit.item.id.clone(),
            title: hit.item.title.clone(),
            kind: kind.to_owned(),
            path: std::path::Path::new(root)
                .join(&hit.item.path)
                .to_string_lossy()
                .into_owned(),
            live: shows(kind, &hit.item_type) && hit.item.problem.is_none(),
            loopable: loopable(kind, &hit.item_type),
            background: hit.item.problem.is_none()
                && (kind == "camera"
                    || (kind == "media" && matches!(hit.item_type.as_str(), "image" | "video"))),
        })
    }
}

/// The kinds a tab's New menu makes.
const fn new_kinds(tab: LibraryTab) -> &'static [&'static str] {
    match tab {
        LibraryTab::Songs => &["song", "songselect"],
        LibraryTab::Presentations => &["slides", "countdown", "presentation", "web"],
        LibraryTab::Media => &["media", "feed"],
        LibraryTab::Themes => &["theme", "style", "theme-file"],
        LibraryTab::Loops => &["loop"],
    }
}

fn empty_filters(fields: &[FieldDefinition]) -> Vec<FilterValue> {
    fields
        .iter()
        .map(|field| match field.field_type {
            FieldType::Choice => FilterValue::Choice(0),
            _ => FilterValue::Typed(String::new()),
        })
        .collect()
}

/// A field's label, or its key when it has none.
fn field_label(field: &FieldDefinition) -> String {
    if field.label.trim().is_empty() {
        field.key.as_str().to_owned()
    } else {
        field.label.clone()
    }
}

/// The id in a `library_item_added` event.
pub(super) fn added(events: &[Event]) -> Option<String> {
    events.iter().find_map(|event| match event {
        Event::LibraryItemAdded { id, .. } => Some(id.clone()),
        _ => None,
    })
}

/// A new item of `kind` to save, in file format. Songs and slides start
/// with one empty slide to type into.
#[must_use]
pub fn new_item(kind: &str, title: &str) -> Option<Value> {
    let (section, section_type) = match kind {
        "song" => ("v1", "verse"),
        "slides" => ("s1", "other"),
        "style" => {
            return Some(json!({
                "kind": "style",
                "title": title,
                "content": {"marks": {}},
            }));
        }
        "countdown" => {
            return Some(json!({
                "kind": "countdown",
                "title": title,
                "content": {"seconds": 300},
            }));
        }
        _ => return None,
    };
    Some(json!({
        "kind": kind,
        "title": title,
        "content": {"sections": [{"id": section, "type": section_type, "slides": [[""]]}]},
    }))
}

/// How a kind is named on an item.
#[must_use]
pub fn kind_label(text: &opal_i18n::Localiser, kind: &str) -> String {
    let id = format!("library-panel-kind-{kind}");
    if KINDS.contains(&kind) && text.has(&id) {
        text.text(&id)
    } else {
        text.text_with("library-panel-kind-other", &[("kind", kind)])
    }
}

/// How an item's type (the `type` column) is named.
fn type_label(text: &opal_i18n::Localiser, item_type: &str) -> String {
    let id = format!("library-type-{}", item_type.replace('_', "-"));
    if text.has(&id) {
        text.text(&id)
    } else {
        kind_label(text, item_type)
    }
}

/// A length in seconds as `m:ss`, or `h:mm:ss` from an hour.
fn length_text(seconds: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "lengths are positive and far below u32::MAX seconds"
    )]
    let seconds = seconds.max(0.0).round() as u32;
    opal_model::countdown::remaining_text(seconds)
}

/// What is wrong with a library item, for the mark after its title: each
/// problem with what to do about it, a line each, and whether any is an
/// error (it can't be read or saved) rather than a warning. Empty when
/// nothing is.
fn item_problem(text: &opal_i18n::Localiser, item: &opal_api::ItemInfo) -> (String, bool) {
    let mut lines = Vec::new();
    let mut error = false;
    if let Some(problem) = &item.problem {
        let why = crate::text::problem(text, problem);
        lines.push(text.text_with("library-panel-problem-unreadable", &[("problem", &why)]));
        error = true;
    }
    if item.errors > 0 {
        lines.push(text.text_with(
            "library-panel-problem-errors",
            &[("count", &item.errors.to_string())],
        ));
        error = true;
    }
    if item.conflict {
        lines.push(text.text("library-panel-problem-conflict"));
    }
    if item.warnings > 0 {
        lines.push(text.text_with(
            "library-panel-problem-warnings",
            &[("count", &item.warnings.to_string())],
        ));
    }
    (lines.join("\n"), error)
}

/// What a theme's Use for cell holds: the table draws icons in its place.
const USE_FOR_CELL: &str = "@use-for";

/// A row: the title, then the value of each other column.
fn row(text: &opal_i18n::Localiser, hit: &SearchHit, columns: &[String]) -> LibraryRow {
    let item = &hit.item;
    let (problem, problem_error) = item_problem(text, item);
    let mut notes = Vec::new();
    if item.read_only {
        notes.push(text.text("library-panel-read-only"));
    }
    let date = |value: &Option<String>| {
        // The day is enough in a table: `2026-11-29`.
        value
            .as_deref()
            .map_or_else(String::new, |v| v.chars().take(10).collect())
    };
    let cells: Vec<SharedString> = columns
        .iter()
        .skip(1)
        .map(|column| {
            match column.as_str() {
                // A theme's type is its use: what may choose it.
                TYPE if hit.item.kind == "theme" => text.text(&format!(
                    "theme-use-{}",
                    hit.item.theme_for.as_deref().unwrap_or("all")
                )),
                TYPE => type_label(text, &hit.item_type),
                // Drawn as icons, from the row's own flags.
                opal_api::columns::USE_FOR => USE_FOR_CELL.to_owned(),
                // Seconds, as "3:25".
                "duration" => hit
                    .columns
                    .get("duration")
                    .and_then(|s| s.parse::<f64>().ok())
                    .map_or_else(String::new, length_text),
                // A loop's items, as "6 items".
                ITEMS => hit.columns.get(ITEMS).map_or_else(String::new, |count| {
                    text.text_with("service-loop-items", &[("count", count)])
                }),
                MODIFIED => date(&item.modified),
                CREATED => date(&item.created),
                other => hit.columns.get(other).cloned().unwrap_or_default(),
            }
            .into()
        })
        .collect();
    let (before, found, after) = snippet_shown(hit).unwrap_or_default();
    LibraryRow {
        id: item.id.as_str().into(),
        title: item.title.as_str().into(),
        cells: ModelRc::new(VecModel::from(cells)),
        snippet: format!("{before}{found}{after}").into(),
        snippet_before: before.into(),
        snippet_match: found.into(),
        snippet_after: after.into(),
        lines_before: 0,
        children_before: 0,
        children: ModelRc::default(),
        expandable: false,
        expanded: false,
        note: notes
            .join(&text.text("library-panel-note-separator"))
            .into(),
        problem: problem.into(),
        problem_error,
        fonts: false,
        live: shows(&item.kind, &hit.item_type) && item.problem.is_none(),
        file_type: if item.kind == "presentation" {
            hit.item_type.as_str().into()
        } else {
            SharedString::new()
        },
        favourite: item.favourite,
        thumbnail: slint::Image::default(),
        pictured: false,
        no_picture: false,
        redrawing: false,
        chosen: false,
        badge: SharedString::new(),
        for_songs: false,
        for_bibles: false,
        kind: match (item.kind.as_str(), hit.item_type.as_str()) {
            ("media", "image") => "picture",
            ("media", "video") => "video",
            ("media", "audio") => "audio",
            (kind, _) => kind,
        }
        .into(),
    }
}

/// The line under a row: where the search matched, as
/// [`snippet_parts`] splits it. `None` for none, and for a match that
/// only repeats the title (an alternate title the same as it), which
/// leaves the row one line.
fn snippet_shown(hit: &SearchHit) -> Option<(String, String, String)> {
    let snippet = hit.snippet.as_deref()?;
    snippet_parts(snippet).filter(|(before, found, after)| {
        let words = format!("{before}{found}{after}");
        let words = words.trim_matches(|c: char| c == '…' || c.is_whitespace());
        !hit.item
            .title
            .to_lowercase()
            .contains(&words.to_lowercase())
    })
}

/// Whether a loop can show an item of `kind` (and, for media, `item_type`).
pub(super) fn loopable(kind: &str, item_type: &str) -> bool {
    match kind {
        "slides" | "countdown" | "web" | "presentation" => true,
        "media" => matches!(item_type, "image" | "video"),
        _ => false,
    }
}

/// Where a search matched, for the line under its row: the words before
/// the first match, the match, and the words after (with any other
/// matches as plain words), on one line, lines of a song split by " / ",
/// and the search's "..." as "…". `None` for no snippet.
fn snippet_parts(snippet: &str) -> Option<(String, String, String)> {
    let line = snippet
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.replace("...", "…");
    if line.is_empty() {
        return None;
    }
    let Some(open) = line.find('[') else {
        return Some((line.replace(']', ""), String::new(), String::new()));
    };
    let rest = &line[open + 1..];
    let close = rest.find(']').unwrap_or(rest.len());
    Some((
        line[..open].replace(']', ""),
        rest[..close].to_owned(),
        rest[close..].replace(['[', ']'], ""),
    ))
}

/// Whether choosing a library item puts it in Preview: anything that can
/// show (songs, custom slides, countdowns, presentations, web pages, live
/// feeds, pictures, videos and sound) that can be read.
fn previews_when_chosen(hit: &SearchHit) -> bool {
    shows(&hit.item.kind, &hit.item_type) && hit.item.problem.is_none()
}

/// Whether an item of `kind` (and, for media, `item_type`) can show in
/// Preview and Live.
fn shows(kind: &str, item_type: &str) -> bool {
    matches!(
        kind,
        "song" | "slides" | "countdown" | "presentation" | "web" | "camera"
    ) || (kind == "media" && matches!(item_type, "image" | "video" | "audio"))
}

/// Whether a library item has a picture to show: a picture, a video or a
/// presentation file.
fn pictured(hit: &SearchHit) -> bool {
    match hit.item.kind.as_str() {
        "media" => matches!(hit.item_type.as_str(), "image" | "video"),
        "presentation" | "slides" => true,
        _ => false,
    }
}

impl Operator {
    /// A row (or tile) of a library tab that pictures its item has come
    /// into view: asks for its thumbnail, and fills it in when it arrives.
    fn library_thumbnail_wanted(&self, tab: i32, index: i32) {
        let (Ok(tab), Ok(index)) = (usize::try_from(tab), usize::try_from(index)) else {
            return;
        };
        let id = {
            let view = self.library.borrow();
            let Some(hit) = view.tabs.get(tab).and_then(|t| t.hits.get(index)) else {
                return;
            };
            if !pictured(hit) {
                return;
            }
            hit.item.id.clone()
        };
        let shown = id.clone();
        let thumb = self.thumb(&id, 0, move |operator| operator.show_thumb(tab, &shown));
        if !matches!(thumb, super::thumbs::Thumb::Pending) {
            // Held already: filled in once the list has finished making
            // the row that asked (building it again meanwhile would
            // change the list while it is being made).
            let weak = self.this.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.show_thumb(tab, &id);
                    }
                });
            });
        }
    }

    /// Fills in item `id`'s thumbnail in tab `tab`, if the tab still shows
    /// it: only its row (or tile) is built again.
    fn show_thumb(&self, tab: usize, id: &str) {
        let found = {
            let view = self.library.borrow();
            view.tabs
                .get(tab)
                .and_then(|t| t.places.get(id).copied())
                .map(|at| (view.rows[tab].clone(), at))
        };
        if let Some((rows, at)) = found {
            rows.changed(at);
        }
    }
}

/// A file's name for exporting the item titled `title`: the title alone,
/// without characters file systems refuse, then `extension`.
fn export_name(title: &str, extension: &str) -> String {
    let name = title;
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches(['.', ' ']);
    if clean.is_empty() {
        format!("Song.{extension}")
    } else {
        format!("{clean}.{extension}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(json: Value) -> FieldDefinition {
        serde_json::from_value(json).unwrap()
    }

    fn hit(id: &str) -> SearchHit {
        serde_json::from_value(json!({
            "id": id, "kind": "song", "title": id, "path": format!("{id}.opal"),
            "read_only": false, "errors": 0, "warnings": 0, "created": null,
            "modified": null, "problem": null, "conflict": false, "snippet": null,
        }))
        .unwrap()
    }

    #[test]
    fn select_all_chooses_every_row_shown_and_keeps_the_selected_one() {
        let mut view = TabView::new(LibraryTab::Songs);
        view.choose_all();
        assert_eq!(view.chosen, Vec::<String>::new());
        assert_eq!(view.selected, None);

        view.set_hits(vec![hit("a"), hit("b"), hit("c")]);
        view.choose_all();
        assert_eq!(view.chosen_ids(), ["a", "b", "c"]);
        assert_eq!(view.selected.as_deref(), Some("a"));

        // Only what the search shows; the selected row stays selected.
        view.set_hits(vec![hit("b"), hit("c")]);
        view.selected = Some("c".to_owned());
        view.choose_all();
        assert_eq!(view.chosen_ids(), ["b", "c"]);
        assert_eq!(view.selected.as_deref(), Some("c"));
        assert_eq!(view.anchor.as_deref(), Some("c"));
    }

    #[test]
    fn a_tabs_settings_become_a_search() {
        let fields = vec![
            field(
                json!({"key": "org.church:campus", "label": "Campus", "type": "choice", "choices": ["North", "South"]}),
            ),
            field(json!({"key": "org.church:season", "label": "Season", "type": "tags"})),
        ];
        let mut view = TabView::new(LibraryTab::Songs);
        view.filters = empty_filters(&fields);
        assert_eq!(
            view.search(&fields),
            Search {
                query: String::new(),
                kinds: vec!["song".to_owned()],
                types: Vec::new(),
                fields: Vec::new(),
                favourites: false,
                tags: Vec::new(),
                folder: None,
                subfolders: true,
                sort: SearchSort::Relevance,
                sort_field: None,
                descending: false,
                limit: Some(usize::MAX),
                offset: 0,
            }
        );

        view.query = "grace".into();
        view.sort = Some(("authors".into(), true));
        view.filters = vec![FilterValue::Choice(2), FilterValue::Typed("  Lent ".into())];
        let search = view.search(&fields);
        assert_eq!(search.sort, SearchSort::Column);
        assert_eq!(search.sort_field.as_deref(), Some("authors"));
        assert!(search.descending);
        assert_eq!(
            search.fields,
            vec![
                FieldFilter {
                    key: "org.church:campus".into(),
                    value: "South".into()
                },
                FieldFilter {
                    key: "org.church:season".into(),
                    value: "Lent".into()
                },
            ]
        );
        assert_eq!(view.filters_on(&fields), 2);
    }

    #[test]
    fn choosing_anything_that_shows_previews_it() {
        let of = |kind: &str, item_type: &str| {
            let mut hit = hit("a");
            hit.item.kind = kind.to_owned();
            hit.item_type = item_type.to_owned();
            hit
        };
        for (kind, item_type) in [
            ("song", "song"),
            ("slides", "slides"),
            ("countdown", "countdown"),
            ("presentation", "pdf"),
            ("web", "web"),
            ("camera", "live_feed"),
            ("media", "image"),
            ("media", "video"),
            ("media", "audio"),
        ] {
            assert!(super::previews_when_chosen(&of(kind, item_type)), "{kind}");
        }
        for (kind, item_type) in [
            ("theme", "theme"),
            ("style", "style"),
            ("media", "live_feed"),
        ] {
            assert!(!super::previews_when_chosen(&of(kind, item_type)), "{kind}");
        }
        // One that can't be read doesn't.
        let mut broken = of("song", "song");
        broken.item.problem = Some(opal_api::Problem {
            fluent_id: "library-load-not-json".into(),
            args: std::collections::BTreeMap::new(),
            message: "unreadable".into(),
        });
        assert!(!super::previews_when_chosen(&broken));
    }

    #[test]
    fn only_what_a_loop_can_show_goes_in_one() {
        assert!(loopable("slides", ""));
        assert!(loopable("media", "image"));
        assert!(loopable("media", "video"));
        assert!(!loopable("media", "audio"));
        assert!(!loopable("song", ""));
        assert!(!loopable("loop", ""));
    }

    #[test]
    fn chosen_types_limit_the_search() {
        let mut view = TabView::new(LibraryTab::Media);
        assert_eq!(view.search(&[]).kinds, ["media", "camera"]);
        assert_eq!(view.search(&[]).types, Vec::<String>::new());
        view.types = vec!["live_feed", "image"];
        // In the sidebar's order; media without a type yet still shows.
        assert_eq!(view.search(&[]).types, ["image", "live_feed", "media"]);

        let mut view = TabView::new(LibraryTab::Presentations);
        view.types = vec!["powerpoint", "countdown"];
        assert_eq!(view.search(&[]).types, ["countdown", "powerpoint"]);
    }

    #[test]
    fn a_click_chooses_one_type_and_command_click_adds() {
        let mut types = Vec::new();
        // A click chooses just that type; again, every type shows.
        super::choose_type(&mut types, "video", false, 4);
        assert_eq!(types, ["video"]);
        super::choose_type(&mut types, "image", false, 4);
        assert_eq!(types, ["image"]);
        super::choose_type(&mut types, "image", false, 4);
        assert_eq!(types.len(), 0);
        // Command or Ctrl adds or takes away one.
        super::choose_type(&mut types, "image", true, 4);
        super::choose_type(&mut types, "audio", true, 4);
        assert_eq!(types, ["image", "audio"]);
        super::choose_type(&mut types, "image", true, 4);
        assert_eq!(types, ["audio"]);
        // A click on one of several chosen chooses it alone.
        super::choose_type(&mut types, "video", true, 4);
        super::choose_type(&mut types, "video", false, 4);
        assert_eq!(types, ["video"]);
        // Every type chosen is the same as none.
        for kind in ["image", "audio", "live_feed"] {
            super::choose_type(&mut types, kind, true, 4);
        }
        assert_eq!(types.len(), 0);
    }

    #[test]
    fn new_items_are_valid() {
        for kind in ["song", "slides", "style"] {
            let mut item = new_item(kind, "New").unwrap();
            item["format"] = json!("opal-item");
            item["version"] = json!(1);
            item["id"] = json!("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10");
            let bytes = serde_json::to_vec(&item).unwrap();
            let loaded = opal_model::Item::from_slice(&bytes).unwrap();
            let errors: Vec<_> = opal_model::validate::validate_item(&loaded.item)
                .into_iter()
                .filter(|issue| issue.problem.severity() == opal_model::Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{kind}: {errors:?}");
        }
        assert!(new_item("media", "New").is_none());
    }

    #[test]
    fn snippets_are_one_line_with_the_first_match_apart() {
        // Lines of a song on one line; the search's ... as …; later
        // matches plain.
        assert_eq!(
            super::snippet_parts("...there is [grace]\n\n[Grace], a welcome...").unwrap(),
            (
                "…there is ".to_owned(),
                "grace".to_owned(),
                " / Grace, a welcome…".to_owned()
            )
        );
        assert_eq!(
            super::snippet_parts("no match marked").unwrap(),
            ("no match marked".to_owned(), String::new(), String::new())
        );
        assert!(super::snippet_parts(" \n ").is_none());
    }

    #[test]
    fn a_match_that_repeats_the_title_leaves_one_line() {
        let text = crate::text::localiser();
        let hit: SearchHit = serde_json::from_value(json!({
            "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10", "kind": "song",
            "title": "This Is Amazing Grace", "path": "songs/grace.opal",
            "read_only": false, "errors": 0, "warnings": 0, "created": null,
            "modified": null, "problem": null, "conflict": false,
            "snippet": "This Is Amazing [Grace]", "type": "song", "columns": {}
        }))
        .unwrap();
        let row = row(&text, &hit, &["title".to_owned()]);
        assert_eq!(row.snippet, "");
    }

    #[test]
    fn rows_show_columns_and_what_is_wrong() {
        let text = crate::text::localiser();
        let hit: SearchHit = serde_json::from_value(json!({
            "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10", "kind": "song", "title": "Grace",
            "path": "songs/grace.opal", "read_only": true, "errors": 1, "warnings": 2,
            "created": null, "modified": "2026-11-29T10:00:00+11:00", "problem": null,
            "conflict": false, "snippet": "Amazing [grace] how sweet", "type": "song",
            "columns": {"authors": "John Newton"}
        }))
        .unwrap();
        let columns: Vec<String> = ["title", "authors", "modified", "type", "key"]
            .map(str::to_owned)
            .to_vec();
        let row = row(&text, &hit, &columns);
        let cells: Vec<String> = row.cells.iter().map(|c| c.to_string()).collect();
        assert_eq!(cells, ["John Newton", "2026-11-29", "Song", ""]);
        assert_eq!(row.snippet, "Amazing grace how sweet");
        assert_eq!(
            (
                row.snippet_before.as_str(),
                row.snippet_match.as_str(),
                row.snippet_after.as_str()
            ),
            ("Amazing ", "grace", " how sweet")
        );
        // Read-only stays a quiet note; the error and warnings go in the
        // mark's tooltip, each with what to do.
        assert_eq!(row.note, "Read-only");
        assert_eq!(
            row.problem,
            "1 error. Open the item to fix it.\n\
             2 warnings. Open the item to see them."
        );
        assert!(row.problem_error);
        assert!(row.live);

        // A conflict alone is a warning.
        let mut hit = hit;
        hit.item.read_only = false;
        hit.item.errors = 0;
        hit.item.warnings = 0;
        hit.item.conflict = true;
        let row = super::row(&text, &hit, &columns);
        assert_eq!(row.note, "");
        assert!(row.problem.starts_with("Item is in more than one file."));
        assert!(!row.problem_error);
        assert_eq!(kind_label(&text, "hologram"), "hologram");
        assert_eq!(type_label(&text, "live_feed"), "Live feed");
    }
}
