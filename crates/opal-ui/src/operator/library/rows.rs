//! A library tab's rows as a model that builds each row only when the list
//! asks for it, so a tab of thousands of items costs nothing up front: the
//! list (and the grid) draw only the rows that can be seen.

use std::cell::{Cell, RefCell};

use slint::{Model, ModelNotify, ModelTracker};

use crate::LibraryRow;

/// Builds row `index`, or `None` past the end.
type Build = Box<dyn Fn(usize) -> Option<LibraryRow>>;

/// One tab's rows.
#[derive(Default)]
pub(in crate::operator) struct LibraryRows {
    count: Cell<usize>,
    build: RefCell<Option<Build>>,
    notify: ModelNotify,
}

impl std::fmt::Debug for LibraryRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryRows")
            .field("count", &self.count.get())
            .finish_non_exhaustive()
    }
}

impl LibraryRows {
    /// Says how rows are built.
    pub(in crate::operator) fn set_build(
        &self,
        build: impl Fn(usize) -> Option<LibraryRow> + 'static,
    ) {
        *self.build.borrow_mut() = Some(Box::new(build));
    }

    /// The tab now has `count` rows, any of which may have changed. Rows
    /// already shown are built again (when the list next draws).
    pub(in crate::operator) fn reset(&self, count: usize) {
        self.count.set(count);
        self.notify.reset();
    }

    /// Row `index` has changed: if it is shown, it is built again now.
    pub(in crate::operator) fn changed(&self, index: usize) {
        if index < self.count.get() {
            self.notify.row_changed(index);
        }
    }
}

impl Model for LibraryRows {
    type Data = LibraryRow;

    fn row_count(&self) -> usize {
        self.count.get()
    }

    fn row_data(&self, row: usize) -> Option<LibraryRow> {
        if row >= self.count.get() {
            return None;
        }
        self.build.borrow().as_ref().and_then(|build| build(row))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn rows_are_built_only_when_asked_for() {
        let built = Rc::new(Cell::new(0));
        let rows = LibraryRows::default();
        let counting = built.clone();
        rows.set_build(move |index| {
            counting.set(counting.get() + 1);
            Some(LibraryRow {
                title: index.to_string().into(),
                ..LibraryRow::default()
            })
        });
        rows.reset(10_000);
        assert_eq!(rows.row_count(), 10_000);
        assert_eq!(built.get(), 0);
        assert_eq!(
            rows.row_data(9_999).map(|row| row.title),
            Some("9999".into())
        );
        assert_eq!(built.get(), 1);
        assert!(rows.row_data(10_000).is_none());
        assert_eq!(built.get(), 1);
        rows.reset(0);
        assert!(rows.row_data(0).is_none());
    }
}
