//! Presentation files being added (`library.add_presentation`), shown as a
//! card over the bottom of the Presentations tab: each file's name, what is
//! happening to it and a bar, with a button that stops it. A file that
//! fails stays, saying why, until it is put away; one that is added goes
//! after a moment; one that is stopped goes at once.

use std::time::Duration;

use opal_api::{CancelImport, ImportStage, ImportStep, PresentationImport};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::operator::{Operator, spawn};
use crate::{ImportRow, LibraryModel};

/// How long an added file stays in the card.
const ADDED_FOR: Duration = Duration::from_millis(1500);

/// How long a failed import's event is waited for before its error is
/// said in a message instead of on the card.
const CARD_CATCHES_UP: Duration = Duration::from_millis(500);

/// An import from files or another app (`library.import`), shown on a
/// card over the Songs panel from the moment it is chosen until it
/// finishes.
#[derive(Debug, Clone)]
pub(in crate::operator) struct LibraryImport {
    /// Its job, once the first progress report has said it.
    job: Option<u64>,
    /// What was chosen, as given to the command.
    path: String,
    /// What to call it on the card.
    name: String,
    /// What it is doing, once it has said.
    step: Option<ImportStep>,
    done: u64,
    total: u64,
    /// Stopped before it said its job: off the card, and stopped as soon
    /// as it says it, or never started.
    stopped: bool,
}

impl Operator {
    /// Shows that an import of `path` (called `name`) has started, before
    /// the core has said anything about it.
    pub(in crate::operator) fn library_import_started(&self, path: &str, name: &str) {
        self.library
            .borrow_mut()
            .library_imports
            .push(LibraryImport {
                job: None,
                path: path.to_owned(),
                name: name.to_owned(),
                step: None,
                done: 0,
                total: 0,
                stopped: false,
            });
        self.show_library_imports();
    }

    /// Shows how far an import has got.
    pub(in crate::operator) fn library_import_progress(
        &self,
        job: u64,
        path: &str,
        step: ImportStep,
        done: u64,
        total: u64,
    ) {
        if step == ImportStep::Finished {
            let mut view = self.library.borrow_mut();
            view.stopped_imports.remove(&job);
            view.library_imports
                .retain(|import| import.job != Some(job));
            drop(view);
            self.show_library_imports();
            return;
        }
        if self.library.borrow().stopped_imports.contains(&job) {
            return;
        }
        let stopped = {
            let mut view = self.library.borrow_mut();
            let imports = &mut view.library_imports;
            let known = imports.iter().position(|i| i.job == Some(job)).or_else(|| {
                imports
                    .iter()
                    .position(|i| i.job.is_none() && i.path == path)
            });
            // An import nobody here started (from the remote or an
            // assistant) shows too.
            let index = known.unwrap_or_else(|| {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                imports.push(LibraryImport {
                    job: Some(job),
                    path: path.to_owned(),
                    name,
                    step: None,
                    done: 0,
                    total: 0,
                    stopped: false,
                });
                imports.len() - 1
            });
            let import = &mut imports[index];
            import.job = Some(job);
            import.step = Some(step);
            import.done = done;
            import.total = total;
            import.stopped
        };
        if stopped {
            self.cancel_import(Some(job));
        }
        self.show_library_imports();
    }

    /// Whether the import of `path` was stopped before it started.
    pub(in crate::operator) fn library_import_stopped(&self, path: &str) -> bool {
        self.library
            .borrow()
            .library_imports
            .iter()
            .any(|import| import.path == path && import.stopped)
    }

    /// Takes a finished import of `path` off the card.
    pub(in crate::operator) fn library_import_finished(&self, path: &str) {
        {
            let mut view = self.library.borrow_mut();
            let imports = &mut view.library_imports;
            if let Some(index) = imports.iter().position(|i| i.path == path) {
                imports.remove(index);
            }
        }
        self.show_library_imports();
    }

    fn show_library_imports(&self) {
        let text = &self.text;
        let rows: Vec<ImportRow> = self
            .library
            .borrow()
            .library_imports
            .iter()
            .enumerate()
            .filter(|(_, import)| !import.stopped)
            .map(|(index, import)| {
                let count = |n: u64| grouped(n);
                let (status, fraction) = match import.step {
                    None => (text.text("library-panel-import-starting"), -1.0),
                    Some(ImportStep::Reading) if import.total == 0 => {
                        (text.text("library-panel-import-reading"), -1.0)
                    }
                    Some(step) => {
                        let id = if step == ImportStep::Reading {
                            "library-panel-import-reading-count"
                        } else {
                            "library-panel-import-adding"
                        };
                        #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                        let fraction =
                            (import.done as f32 / import.total.max(1) as f32).clamp(0.0, 1.0);
                        (
                            text.text_with(
                                id,
                                &[
                                    ("done", &count(import.done)),
                                    ("total", &count(import.total)),
                                ],
                            ),
                            fraction,
                        )
                    }
                };
                ImportRow {
                    job: import
                        .job
                        .and_then(|job| i32::try_from(job).ok())
                        .unwrap_or_else(|| no_job(index)),
                    name: import.name.clone().into(),
                    status: status.into(),
                    progress: fraction,
                    waiting: false,
                    finished: false,
                    error: SharedString::new(),
                }
            })
            .collect();
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_library_imports_heading(SharedString::from(
            text.text("library-panel-library-imports"),
        ));
        model.set_library_imports(ModelRc::new(VecModel::from(rows)));
    }

    /// Shows that an import moved on.
    pub(in crate::operator) fn import_changed(&self, import: &PresentationImport) {
        {
            let mut view = self.library.borrow_mut();
            if view.stopped_imports.contains(&import.job) {
                if import.stage.finished() {
                    view.stopped_imports.remove(&import.job);
                }
                return;
            }
            let imports = &mut view.imports;
            match imports.iter_mut().find(|i| i.job == import.job) {
                // A late progress report never takes a file back a stage.
                Some(known) if known.stage.finished() => {}
                Some(known) => *known = import.clone(),
                None => imports.push(import.clone()),
            }
            if import.stage == ImportStage::Cancelled {
                imports.retain(|i| i.job != import.job);
            }
        }
        if import.stage == ImportStage::Added {
            let weak = self.this.clone();
            let job = import.job;
            slint::Timer::single_shot(ADDED_FOR, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.dismiss_import(job);
                    }
                });
            });
        }
        self.show_imports();
    }

    /// Says why adding presentations failed, unless the import card says
    /// it against a file. The card hears of a failure by an event, which
    /// can come a moment after the command's answer (a damaged file fails
    /// at once), so it is given that moment before the message shows.
    pub(in crate::operator) fn show_import_error(&self, error: opal_api::ApiError) {
        // Every file was stopped on the card: nothing went wrong.
        if matches!(error, opal_api::ApiError::InvalidArguments { .. })
            || self.import_card_shows(&error)
        {
            return;
        }
        let weak = self.this.clone();
        slint::Timer::single_shot(CARD_CATCHES_UP, move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && !operator.import_card_shows(&error)
                {
                    operator.show_error(&error);
                }
            });
        });
    }

    /// Whether the import card already shows `error` against a file, so
    /// it isn't said again in a message.
    fn import_card_shows(&self, error: &opal_api::ApiError) -> bool {
        on_card(&self.library.borrow().imports, error)
    }

    /// Puts a finished import away.
    pub(in crate::operator) fn dismiss_import(&self, job: u64) {
        self.library
            .borrow_mut()
            .imports
            .retain(|import| import.job != job || !import.stage.finished());
        self.show_imports();
    }

    /// Stops one import, or all of them. Its row goes at once, whatever
    /// the core has to say about it: a card can always be put away.
    pub(in crate::operator) fn cancel_import(&self, job: Option<u64>) {
        {
            let mut view = self.library.borrow_mut();
            let wanted = |each: u64| job.is_none_or(|job| job == each);
            let going: Vec<u64> = view
                .imports
                .iter()
                .filter(|import| !import.stage.finished())
                .map(|import| import.job)
                .chain(view.library_imports.iter().filter_map(|import| import.job))
                .filter(|each| wanted(*each))
                .collect();
            view.imports.retain(|import| !going.contains(&import.job));
            view.library_imports
                .retain(|import| import.job.is_none_or(|each| !going.contains(&each)));
            view.stopped_imports.extend(going);
        }
        self.show_imports();
        self.show_library_imports();
        let core = self.core.clone();
        let operator = self.rc();
        spawn(async move {
            if let Err(error) = core.dispatch(CancelImport { job }).await {
                operator.show_error(&error);
            }
        });
    }

    /// Stops the import at `index` of the card over Songs, which hasn't
    /// said its job yet.
    fn stop_unstarted_import(&self, index: usize) {
        if let Some(import) = self.library.borrow_mut().library_imports.get_mut(index) {
            import.stopped = true;
        }
        self.show_library_imports();
    }

    fn show_imports(&self) {
        let text = &self.text;
        let rows: Vec<ImportRow> = self
            .library
            .borrow()
            .imports
            .iter()
            .map(|import| {
                let fraction = match (import.done, import.total) {
                    (Some(done), Some(total)) if total > 0 => {
                        #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                        let fraction = done as f32 / total as f32;
                        fraction.clamp(0.0, 1.0)
                    }
                    _ if import.stage == ImportStage::Added => 1.0,
                    _ => -1.0,
                };
                ImportRow {
                    job: i32::try_from(import.job).unwrap_or(i32::MAX),
                    name: import.name.clone().into(),
                    status: status(text, import).into(),
                    progress: fraction,
                    waiting: import.stage == ImportStage::Queued,
                    finished: import.stage.finished(),
                    error: import
                        .error
                        .as_ref()
                        .map_or_default(|error| crate::text::error(text, error))
                        .into(),
                }
            })
            .collect();
        let running = rows.iter().filter(|row| !row.finished).count();
        let model = self.window.global::<LibraryModel<'_>>();
        model.set_imports_heading(SharedString::from(
            text.text_with("library-panel-imports", &[("count", &running.to_string())]),
        ));
        model.set_imports(ModelRc::new(VecModel::from(rows)));
    }

    /// Wires the card's buttons.
    pub(in crate::operator) fn connect_imports(&self) {
        let model = self.window.global::<LibraryModel<'_>>();
        let weak = self.this.clone();
        model.on_cancel_import(move |job| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                match u64::try_from(job) {
                    Ok(job) => operator.cancel_import(Some(job)),
                    Err(_) => operator.stop_unstarted_import(place_of(job)),
                }
            });
        });
        let weak = self.this.clone();
        model.on_cancel_all_imports(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.cancel_import(None);
                }
            });
        });
        let weak = self.this.clone();
        model.on_dismiss_import(move |job| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dismiss_import(u64::try_from(job).unwrap_or_default());
                }
            });
        });
        let set = |id: &str| SharedString::from(self.text.text(id));
        model.set_cancel_import_text(set("library-panel-import-cancel"));
        model.set_cancel_all_imports_text(set("library-panel-import-cancel-all"));
        model.set_dismiss_import_text(set("library-panel-import-dismiss"));
    }
}

/// What a row's button says in place of a job for the import at `index`,
/// which hasn't said its job yet: -1 for the first, -2 for the second.
fn no_job(index: usize) -> i32 {
    i32::try_from(index).map_or(i32::MIN, |index| -index - 1)
}

/// The index [`no_job`] was given.
fn place_of(job: i32) -> usize {
    usize::try_from(-(i64::from(job) + 1)).unwrap_or(usize::MAX)
}

/// A count with its thousands grouped: 1,450.
pub(in crate::operator) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What is happening to a file, in a few words.
fn status(text: &opal_i18n::Localiser, import: &PresentationImport) -> String {
    let count = |n: Option<u64>| n.unwrap_or(0).to_string();
    match import.stage {
        ImportStage::Queued => text.text("library-panel-import-queued"),
        ImportStage::Downloading => match (import.done, import.total) {
            (Some(done), Some(total)) if total > 0 => text.text_with(
                "library-panel-import-downloading-percent",
                &[("percent", &(done * 100 / total).to_string())],
            ),
            _ => text.text("library-panel-import-downloading"),
        },
        ImportStage::Converting => match import.total {
            Some(total) if import.done.is_some() => text.text_with(
                "library-panel-import-slide",
                &[
                    ("slide", &count(import.done)),
                    ("slides", &count(Some(total))),
                ],
            ),
            _ => text.text("library-panel-import-converting"),
        },
        ImportStage::Added => text.text("library-panel-import-added"),
        ImportStage::Failed => text.text("library-panel-import-failed"),
        ImportStage::Cancelled => String::new(),
    }
}

/// Whether one of `imports` failed with `error`.
fn on_card(imports: &[PresentationImport], error: &opal_api::ApiError) -> bool {
    imports
        .iter()
        .any(|import| import.error.as_ref() == Some(error))
}

#[cfg(test)]
mod tests {
    use opal_api::{ApiError, ImportStage, PresentationImport};

    use super::on_card;

    fn failed(error: Option<ApiError>) -> PresentationImport {
        PresentationImport {
            job: 1,
            path: "C:\\a.pptx".into(),
            name: "a.pptx".into(),
            stage: ImportStage::Failed,
            done: None,
            total: None,
            id: None,
            error,
        }
    }

    #[test]
    fn a_row_without_a_job_is_found_again() {
        for index in [0, 1, 7] {
            assert!(super::no_job(index) < 0);
            assert_eq!(super::place_of(super::no_job(index)), index);
        }
    }

    #[test]
    fn counts_are_grouped() {
        assert_eq!(super::grouped(7), "7");
        assert_eq!(super::grouped(1450), "1,450");
        assert_eq!(super::grouped(1_234_567), "1,234,567");
    }

    /// A failed import says why on its card; the same error isn't shown a
    /// second time as a message.
    #[test]
    fn an_error_on_the_card_is_said_once() {
        let error = ApiError::PresentationNotImported {
            file: "a.pptx".into(),
            reason: "missing".into(),
        };
        assert!(on_card(&[failed(Some(error.clone()))], &error));
        assert!(!on_card(&[failed(None)], &error));
        assert!(!on_card(&[], &error));
    }
}
