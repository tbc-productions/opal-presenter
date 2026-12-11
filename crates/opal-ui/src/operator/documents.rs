//! Opal's own files opened from outside: a double-click in the file
//! manager, a file dropped on the app's icon, or a path given when Opal
//! starts (the app passes each to [`Operator::open_document`]).
//!
//! A service file opens as the service (`service.open`), asking first
//! whether to save the open one when it has unsaved changes. A pack opens
//! in the pack dialog, to choose what to import. An item file is added to
//! the library (`library.import`).

use std::path::Path;

use opal_api::{Event, ImportFiles, OpenService};
use slint::ComponentHandle;

use super::app::Question;
use super::{Operator, spawn};

/// What an Opal file is, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Document {
    /// A service (`.opal-service`).
    Service,
    /// A pack of items (`.opal-pack`).
    Pack,
    /// One library item (`.opal`).
    Item,
}

impl Document {
    /// What the file at `path` is, if it's one of Opal's.
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "opal-service" => Some(Self::Service),
            "opal-pack" => Some(Self::Pack),
            "opal" => Some(Self::Item),
            _ => None,
        }
    }
}

impl Operator {
    /// Opens an Opal file from outside the app.
    pub fn open_document(&self, path: &Path) {
        let Some(document) = Document::of(path) else {
            return;
        };
        let path = path.to_string_lossy().into_owned();
        crate::wgpu_bridge::raise(self.window.window());
        match document {
            Document::Service => self.open_service_document(path),
            Document::Pack => self.dev_pack(&path, false),
            Document::Item => {
                let operator = self.rc();
                spawn(async move {
                    match operator
                        .core
                        .dispatch(ImportFiles { path, format: None })
                        .await
                    {
                        Ok(receipt) => {
                            let titles: Vec<String> = receipt
                                .events
                                .iter()
                                .filter_map(|event| match event {
                                    Event::LibraryItemAdded { title, .. } => Some(title.clone()),
                                    _ => None,
                                })
                                .collect();
                            if let [title] = titles.as_slice() {
                                let message = operator
                                    .text
                                    .text_with("document-item-added", &[("title", title)]);
                                operator.show_message(&message, false);
                            }
                        }
                        Err(error) => operator.show_error(&error),
                    }
                });
            }
        }
    }

    /// Opens a service file, asking first whether to save the open
    /// service's changes.
    fn open_service_document(&self, path: String) {
        let unsaved = self
            .service
            .borrow()
            .service
            .as_ref()
            .filter(|service| !service.saved)
            .map(|service| service.title.clone());
        let Some(title) = unsaved else {
            self.dispatch(OpenService { path }.into());
            return;
        };
        self.ask_question(
            Question::OpenService(path),
            &self.text.text("document-service-heading"),
            &self
                .text
                .text_with("service-new-body", &[("title", &title)]),
            &self.text.text("quit-service-save"),
            &self.text.text("library-panel-cancel"),
        );
        self.window
            .global::<crate::ConfirmModel<'_>>()
            .set_alternate_text(self.text.text("quit-service-discard").into());
    }

    /// Save, before opening the service file at `path`.
    pub(super) fn save_then_open_service(&self, path: String) {
        let operator = self.rc();
        spawn(async move {
            if operator.save_service_now().await {
                operator.dispatch(OpenService { path }.into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opal_files_are_known_by_their_extension() {
        assert_eq!(
            Document::of(Path::new("/a/Sunday 7 December.opal-service")),
            Some(Document::Service)
        );
        assert_eq!(
            Document::of(Path::new("C:\\Songs\\Hymns.OPAL-PACK")),
            Some(Document::Pack)
        );
        assert_eq!(
            Document::of(Path::new("Amazing Grace.opal")),
            Some(Document::Item)
        );
        assert_eq!(Document::of(Path::new("notes.txt")), None);
        assert_eq!(Document::of(Path::new("opal")), None);
    }
}
