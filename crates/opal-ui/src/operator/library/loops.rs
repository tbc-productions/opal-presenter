//! Loops from the Media and Presentations tabs: the item menu's New loop
//! from this item and Add to loop ›. Both open the loop in the editor with
//! the item added (`loops.new` or `editor.open`, then `loop.add_items`),
//! where it is saved or taken back like any other change.

use opal_api::{
    AddLoopItems, EntryLoop, GetLoopItems, LibraryTab, NewLibraryLoop, OpenEditor, Search,
    SearchSort,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::operator::{Operator, spawn};
use crate::{LibraryChild, LibraryModel};

/// The Loops tab's place in `LibraryTab::ALL`.
const LOOPS: usize = 4;

/// The rows under an expanded loop: each item's title, kind and time on
/// screen.
pub(super) fn children(text: &opal_i18n::Localiser, looping: &EntryLoop) -> Vec<LibraryChild> {
    looping
        .items
        .iter()
        .map(|item| {
            let kind = item.kind.as_deref().unwrap_or_default();
            LibraryChild {
                title: item.title.as_str().into(),
                kind: crate::operator::service_loops::item_colour(item.kind.as_deref()),
                kind_text: if item.missing {
                    text.text("service-loop-item-missing")
                } else {
                    super::type_label(text, if kind == "picture" { "image" } else { kind })
                }
                .into(),
                time: crate::operator::service_loops::item_time(text, looping, item).into(),
                missing: item.missing,
            }
        })
        .collect()
}

/// The most loops Add to loop › lists.
const MOST: usize = 200;

impl Operator {
    pub(super) fn set_library_loop_texts(&self) {
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_new_loop_from_text(self.text.text("library-panel-new-loop-dots").into());
        model.set_add_to_loop_text(self.text.text("service-panel-add-to-loop").into());
        model.set_expand_label(self.text.text("library-panel-loop-items").into());
    }

    pub(super) fn connect_library_loops(&self) {
        let model = self.window.global::<LibraryModel<'_>>();
        {
            let weak = self.this.clone();
            model.on_new_loop_from(move |tab| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.new_loop_from_library(tab);
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_toggle_loop(move |_, index| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.toggle_loop_row(index);
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_open_loop_child(move |_, index, child| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.open_loop_child(index, child);
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_add_to_library_loop(move |tab, index| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.add_to_library_loop(tab, index);
                    }
                });
            });
        }
    }

    /// Shows or hides the items of the Loops tab's row `index`.
    pub(super) fn toggle_loop_row(&self, index: i32) {
        let Some(id) = self
            .library
            .borrow()
            .row_title(i32::try_from(LOOPS).unwrap_or(4), index)
            .map(|(id, _)| id)
        else {
            return;
        };
        let opening = {
            let mut view = self.library.borrow_mut();
            let tab = &mut view.tabs[LOOPS];
            if let Some(at) = tab.expanded.iter().position(|e| e == &id) {
                tab.expanded.remove(at);
                false
            } else {
                tab.expanded.push(id.clone());
                true
            }
        };
        self.show_library_tab(LOOPS);
        if opening {
            self.read_loop_items(vec![id]);
        }
    }

    /// Reads the items of the loops tab `tab` shows expanded again.
    pub(super) fn refresh_loop_items(&self, tab: usize) {
        if tab != LOOPS {
            return;
        }
        let ids = self.library.borrow().tabs[LOOPS].expanded.clone();
        if !ids.is_empty() {
            self.read_loop_items(ids);
        }
    }

    fn read_loop_items(&self, ids: Vec<String>) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            for id in ids {
                let found = core.ask(GetLoopItems { id: id.clone() }).await;
                let mut view = operator.library.borrow_mut();
                let tab = &mut view.tabs[LOOPS];
                if let Ok(looping) = found {
                    tab.loop_items.insert(id, looping);
                } else {
                    // Gone, or not a loop any more: nothing to show.
                    tab.loop_items.remove(&id);
                    tab.expanded.retain(|e| e != &id);
                }
            }
            operator.show_library_tab(LOOPS);
        });
    }

    /// Opens item `child` of the Loops tab's row `index` in its own
    /// editor (not the loop's).
    pub(super) fn open_loop_child(&self, index: i32, child: i32) {
        let found = {
            let view = self.library.borrow();
            let tab = &view.tabs[LOOPS];
            usize::try_from(index)
                .ok()
                .and_then(|i| tab.hits.get(i))
                .and_then(|hit| tab.loop_items.get(&hit.item.id))
                .and_then(|looping| looping.items.get(usize::try_from(child).ok()?))
                .filter(|item| !item.missing)
                .map(|item| item.item.clone())
        };
        if let Some(id) = found {
            self.dispatch(OpenEditor { id, entry: None }.into());
        }
    }

    /// Finds the library's loops again, for Add to loop ›.
    pub(super) async fn refresh_library_loops(&self) {
        let found = self
            .core
            .ask(Search {
                query: String::new(),
                kinds: LibraryTab::Loops
                    .kinds()
                    .iter()
                    .map(|kind| (*kind).to_owned())
                    .collect(),
                types: Vec::new(),
                fields: Vec::new(),
                favourites: false,
                tags: Vec::new(),
                folder: None,
                subfolders: false,
                sort: SearchSort::Title,
                sort_field: None,
                descending: false,
                limit: Some(MOST),
                offset: 0,
            })
            .await;
        let loops: Vec<(String, String)> = found.map_or_else(
            |_| Vec::new(),
            |found| {
                found
                    .hits
                    .into_iter()
                    .map(|hit| (hit.item.id, hit.item.title))
                    .collect()
            },
        );
        let titles: Vec<SharedString> = loops
            .iter()
            .map(|(_, title)| SharedString::from(title.as_str()))
            .collect();
        self.library.borrow_mut().loops = loops;
        self.window
            .global::<LibraryModel<'_>>()
            .set_loops(ModelRc::new(VecModel::from(titles)));
    }

    /// Add to loop › New loop…: a new library loop holding the items
    /// chosen in tab `tab` that a loop can show, named after the first,
    /// open in the editor.
    fn new_loop_from_library(&self, tab: i32) {
        let chosen = self.chosen_loopable(tab);
        let Some((_, title)) = chosen.first().cloned() else {
            return;
        };
        let items: Vec<String> = chosen.into_iter().map(|(id, _)| id).collect();
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let made = core.dispatch(NewLibraryLoop { title }).await;
            let added = match made {
                Ok(receipt) => super::added(&receipt.events),
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            if let Some(loop_id) = added {
                operator.select_id("loop", loop_id.clone());
                operator.open_loop_with(loop_id, items).await;
            }
        });
    }

    /// Opens loop `index` of Add to loop › in the editor, with the items
    /// chosen in tab `tab` that a loop can show added at the end.
    fn add_to_library_loop(&self, tab: i32, index: i32) {
        let items: Vec<String> = self
            .chosen_loopable(tab)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        if items.is_empty() {
            return;
        }
        let loop_id = usize::try_from(index)
            .ok()
            .and_then(|n| self.library.borrow().loops.get(n).map(|(id, _)| id.clone()));
        let Some(loop_id) = loop_id else {
            return;
        };
        let operator = self.rc();
        spawn(async move { operator.open_loop_with(loop_id, items).await });
    }

    pub(in crate::operator) async fn open_loop_with(&self, loop_id: String, items: Vec<String>) {
        let opened = self
            .core
            .dispatch(OpenEditor {
                id: loop_id,
                entry: None,
            })
            .await;
        let added = match opened {
            Ok(_) => self.core.dispatch(AddLoopItems { items, at: None }).await,
            Err(error) => Err(error),
        };
        if let Err(error) = added {
            self.show_error(&error);
        }
    }
}
