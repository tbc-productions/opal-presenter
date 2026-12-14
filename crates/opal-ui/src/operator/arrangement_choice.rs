//! Copying a song whose arrangement differs (`arrangements_differ`): asks,
//! one arrangement at a time, whether to keep both, use the copied one or
//! keep the one already there, then copies again with the answers.

use opal_api::{
    ArrangementChoice, ArrangementDifference, ArrangementKeep, ArrangementOutline, CopyItems,
    DifferingArrangements,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{ArrangementChoiceModel, ArrangementOption, ArrangementSide};

/// The answers in the order the dialog offers them.
const ANSWERS: [ArrangementKeep; 3] = [
    ArrangementKeep::Both,
    ArrangementKeep::Copied,
    ArrangementKeep::Mine,
];

/// The copy waiting for answers.
#[derive(Default)]
pub(super) struct ArrangementChoiceView {
    /// The copy, with the answers so far.
    copy: Option<CopyItems>,
    /// The arrangements that differ.
    rows: Vec<ArrangementDifference>,
    /// The one being asked about.
    at: usize,
    /// The names of the library copied to, and from.
    to: String,
    from: String,
}

impl Operator {
    pub(super) fn connect_arrangement_choice(&self) {
        let model = self.window.global::<ArrangementChoiceModel<'_>>();
        model.set_ok_text(self.text.text("arrangement-differs-ok").into());
        model.set_cancel_text(self.text.text("library-panel-cancel").into());
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_ok(move || opal_crash::guard(|| with(&Operator::answer_arrangement)));
        }
        model.on_cancel(move || {
            opal_crash::guard(|| {
                with(&|o| {
                    *o.arrangement_choice.borrow_mut() = ArrangementChoiceView::default();
                    o.window
                        .global::<ArrangementChoiceModel<'_>>()
                        .set_open(false);
                });
            });
        });
    }

    /// Asks what to do with each arrangement `copy` found differing, then
    /// copies again.
    pub(super) fn ask_arrangements(&self, copy: CopyItems) {
        let operator = self.rc();
        spawn(async move {
            let found = match operator
                .core
                .ask(DifferingArrangements {
                    items: copy.items.clone(),
                    to: copy.to.clone(),
                    from: copy.from.clone(),
                    version: copy.version.clone(),
                })
                .await
            {
                Ok(found) => found,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            let rows: Vec<ArrangementDifference> = found
                .arrangements
                .into_iter()
                .filter(|row| {
                    !copy
                        .arrangements
                        .iter()
                        .any(|done| done.item == row.item && done.arrangement == row.arrangement)
                })
                .collect();
            if rows.is_empty() {
                // They no longer differ: copy as asked.
                operator.dispatch(copy.into());
                return;
            }
            *operator.arrangement_choice.borrow_mut() = ArrangementChoiceView {
                copy: Some(copy),
                rows,
                at: 0,
                to: found.to,
                from: found.from,
            };
            operator.show_arrangement_choice();
        });
    }

    /// Shows the arrangement being asked about.
    fn show_arrangement_choice(&self) {
        let t = &self.text;
        let view = self.arrangement_choice.borrow();
        let Some(row) = view.rows.get(view.at) else {
            return;
        };
        let model = self.window.global::<ArrangementChoiceModel<'_>>();
        let name = row.mine.name.as_str();
        model.set_heading(
            t.text_with(
                "arrangement-differs-heading",
                &[("name", name), ("library", &view.to)],
            )
            .into(),
        );
        model.set_body(
            t.text_with(
                "arrangement-differs-body",
                &[
                    ("title", row.title.as_str()),
                    ("library", &view.to),
                    ("name", name),
                ],
            )
            .into(),
        );
        let side = |library: &str, outline: &ArrangementOutline| ArrangementSide {
            library: library.into(),
            name: outline.name.as_str().into(),
            detail: outline
                .key
                .as_deref()
                .map_or_else(SharedString::new, |key| {
                    t.text_with("arrangement-differs-key", &[("key", key)])
                        .into()
                }),
            order: ModelRc::new(VecModel::from(
                outline
                    .order
                    .iter()
                    .map(SharedString::from)
                    .collect::<Vec<_>>(),
            )),
        };
        model.set_mine(side(&view.to, &row.mine));
        model.set_copied(side(&view.from, &row.copied));
        let option = |text: &str, note: String| ArrangementOption {
            text: t.text(text).into(),
            note: note.into(),
        };
        model.set_options(ModelRc::new(VecModel::from(vec![
            option(
                "arrangement-differs-keep-both",
                t.text_with(
                    "arrangement-differs-keep-both-note",
                    &[("name", row.copied.name.as_str()), ("library", &view.from)],
                ),
            ),
            option(
                "arrangement-differs-use-copied",
                t.text("arrangement-differs-use-copied-note"),
            ),
            option("arrangement-differs-keep-mine", String::new()),
        ])));
        model.set_choice(0);
        model.set_same(false);
        let left = view.rows.len() - view.at - 1;
        model.set_same_text(if left == 0 {
            SharedString::new()
        } else {
            t.text_with("arrangement-differs-same", &[("count", &left.to_string())])
                .into()
        });
        model.set_open(true);
    }

    /// OK: keeps the answer for this arrangement (and the rest, with "Do
    /// the same"), then asks about the next or copies.
    fn answer_arrangement(&self) {
        let model = self.window.global::<ArrangementChoiceModel<'_>>();
        let keep = usize::try_from(model.get_choice())
            .ok()
            .and_then(|n| ANSWERS.get(n).copied())
            .unwrap_or(ArrangementKeep::Both);
        let same = model.get_same();
        let done = {
            let mut view = self.arrangement_choice.borrow_mut();
            let until = if same { view.rows.len() } else { view.at + 1 };
            let answered: Vec<ArrangementChoice> = view.rows[view.at..until]
                .iter()
                .map(|row| ArrangementChoice {
                    item: row.item.clone(),
                    arrangement: row.arrangement.clone(),
                    keep,
                })
                .collect();
            if let Some(copy) = view.copy.as_mut() {
                copy.arrangements.extend(answered);
            }
            view.at = until;
            if view.at < view.rows.len() {
                None
            } else {
                Some(std::mem::take(&mut *view).copy)
            }
        };
        match done {
            None => self.show_arrangement_choice(),
            Some(copy) => {
                model.set_open(false);
                if let Some(copy) = copy {
                    self.dispatch(copy.into());
                }
            }
        }
    }
}
