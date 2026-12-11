//! A Bible passage's source in the service details: its reference, typed
//! (read with this computer's separators), and its Bible and second Bible.
//! Each change goes through `service.set_entry`, which takes the verses'
//! words from the Bible again.

use opal_api::{EntryInfo, ListBibles, SetServiceEntry};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::ServiceModel;

impl Operator {
    /// Fills the Reference field and the Bible pickers for the chosen
    /// passage (`entry`), or clears them.
    pub(super) fn show_passage_source(&self, entry: Option<&EntryInfo>) {
        // Called while the service view is read; the view changes after.
        let chosen = entry.and_then(|e| Some((e.id.clone(), e.passage.clone()?)));
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let model = operator.window.global::<ServiceModel<'_>>();
            let Some((entry, passage)) = chosen else {
                operator.service.borrow_mut().shown_reference = None;
                model.set_reference_problem(SharedString::new());
                return;
            };
            let shown = (entry.clone(), passage.reference.clone());
            let before = operator.service.borrow().shown_reference.clone();
            if before.as_ref() != Some(&shown) {
                if before.is_none_or(|(id, _)| id != entry) {
                    model.set_reference_problem(SharedString::new());
                }
                model.set_passage_reference(passage.reference.as_str().into());
                operator.service.borrow_mut().shown_reference = Some(shown);
            }
            let Ok(list) = core.ask(ListBibles {}).await else {
                return;
            };
            let first = passage.bible;
            let second = passage.second_bible;
            let mut ids: Vec<String> = list.bibles.iter().map(|b| b.id.clone()).collect();
            let mut names: Vec<SharedString> =
                list.bibles.iter().map(|b| b.name.as_str().into()).collect();
            // A Bible the library no longer has still shows, by its id.
            for id in std::iter::once(&first).chain(second.as_ref()) {
                if !ids.contains(id) {
                    ids.push(id.clone());
                    names.push(id.as_str().into());
                }
            }
            let place = |id: &str| ids.iter().position(|b| b == id);
            let none = SharedString::from(operator.text.text("service-panel-passage-no-second"));
            model.set_bible_names(ModelRc::new(VecModel::from(names.clone())));
            model.set_second_bible_names(ModelRc::new(VecModel::from(
                std::iter::once(none).chain(names).collect::<Vec<_>>(),
            )));
            model.set_passage_bible(
                place(&first)
                    .and_then(|at| i32::try_from(at).ok())
                    .unwrap_or(0),
            );
            model.set_second_bible(
                second
                    .as_deref()
                    .and_then(place)
                    .and_then(|at| i32::try_from(at + 1).ok())
                    .unwrap_or(0),
            );
            operator.service.borrow_mut().bibles = ids;
        });
    }

    /// The Reference field was left or Return pressed: reads it, or says
    /// why not and puts the old reference back.
    pub(super) fn passage_reference_edited(&self, text: &str) {
        let Some((entry, current)) = self.service.borrow().shown_reference.clone() else {
            return;
        };
        let typed = text.trim().to_owned();
        if typed == current.trim() {
            return;
        }
        self.passage_change(
            SetServiceEntry {
                entry,
                passage_reference: Some(typed),
                ..SetServiceEntry::default()
            },
            current,
        );
    }

    /// Bible choice `index` (for the second Bible, 0 is none).
    pub(super) fn passage_bible_chosen(&self, index: i32, second: bool) {
        let Some((entry, current)) = self.service.borrow().shown_reference.clone() else {
            return;
        };
        let at = if second { index - 1 } else { index };
        let id = usize::try_from(at)
            .ok()
            .and_then(|at| self.service.borrow().bibles.get(at).cloned());
        let change = if second {
            SetServiceEntry {
                entry,
                second_bible: Some(id.unwrap_or_default()),
                ..SetServiceEntry::default()
            }
        } else {
            let Some(id) = id else { return };
            SetServiceEntry {
                entry,
                passage_bible: Some(id),
                ..SetServiceEntry::default()
            }
        };
        self.passage_change(change, current);
    }

    /// Changes the passage; a problem shows under the Reference field, and
    /// the form goes back to the passage as it is.
    fn passage_change(&self, change: SetServiceEntry, reference: String) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let model = operator.window.global::<ServiceModel<'_>>();
            match core.dispatch(change).await {
                Ok(_) => model.set_reference_problem(SharedString::new()),
                Err(error) => {
                    model.set_reference_problem(crate::text::error(&operator.text, &error).into());
                    model.set_passage_reference(reference.into());
                    operator.show_service();
                }
            }
        });
    }
}
