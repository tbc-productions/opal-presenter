//! The service as a file (`.opal-service`): Opal Presenter › Open
//! Service…, Recent services, Save service and Save service as…, each
//! through the system's file dialogs, starting in the folder chosen in
//! Settings › Service (the Documents folder unless another is chosen).
//! Save service as… has an “Include media” checkbox, ticked unless it was
//! unticked last time. What happens to the file is a command on the bus
//! (`service.open`, `service.save`, `service.save_as`).
//!

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use opal_api::{ApiError, GetSettings, OpenService, SaveService, SaveServiceAs};
use slint::SharedString;

use super::{Operator, spawn};
use crate::pickers;
use crate::save_dialog::{SaveWithCheckbox, save_file_with_checkbox};

/// The extension of a service file.
const EXTENSION: &str = "opal-service";

/// The “Include media” checkbox as it was last left, while Opal runs.
static INCLUDE_MEDIA: AtomicBool = AtomicBool::new(true);

impl Operator {
    /// Where the file dialogs start: the open service's folder, else the
    /// folder chosen in Settings › Service, else Documents.
    async fn service_folder(&self) -> PathBuf {
        let own = self
            .service
            .borrow()
            .service
            .as_ref()
            .and_then(|service| service.file.clone())
            .and_then(|file| Path::new(&file).parent().map(Path::to_path_buf));
        if let Some(own) = own.filter(|folder| folder.is_dir()) {
            return own;
        }
        let chosen = self.core.ask(GetSettings {}).await.map_or_else(
            |_| String::new(),
            |settings| settings.defaults.service_folder,
        );
        opal_core::service_name::default_folder(&chosen)
    }

    /// Opal Presenter › Open service…: chooses a service file and opens it.
    pub(super) fn open_service_file(&self) {
        let operator = self.rc();
        spawn(async move {
            let folder = operator.service_folder().await;
            let text = &operator.text;
            let Some(path) = pickers::open_file_in(
                &operator.window,
                &text.text("open-service-title"),
                &text.text("service-file-kind"),
                &[EXTENSION],
                Some(&folder),
            )
            .await
            else {
                return;
            };
            operator.open_service_path(path.to_string_lossy().into_owned());
        });
    }

    /// Opens the service file at `path` (`service.open`).
    pub(super) fn open_service_path(&self, path: String) {
        self.dispatch(OpenService { path }.into());
    }

    /// Recent services: opens the service file `index`, newest first.
    pub(super) fn open_recent_service(&self, index: i32) {
        let path = usize::try_from(index)
            .ok()
            .and_then(|i| self.service.borrow().recent.get(i).cloned());
        if let Some(path) = path {
            self.open_service_path(path);
        }
    }

    /// File › Export › Service: the open service as a `PowerPoint`
    /// (`pptx`) or `OpenDocument` (`odp`) presentation, named after it.
    pub(super) fn export_service_slides(&self, extension: &str) {
        let Some(title) = self
            .service
            .borrow()
            .service
            .as_ref()
            .map(|service| service.title.clone())
        else {
            self.show_error(&ApiError::NoService);
            return;
        };
        let name = format!("{}.{extension}", opal_core::service_name::file_name(&title));
        self.save_slides(name, |path| opal_api::ExportServiceSlides { path }.into());
    }

    /// Opal Presenter › Save service: to its file, or, the first time, to
    /// one chosen as Save As does.
    pub(super) fn save_service(&self) {
        let file = {
            let view = self.service.borrow();
            let Some(service) = view.service.as_ref() else {
                drop(view);
                self.show_error(&ApiError::NoService);
                return;
            };
            service.file.clone()
        };
        if file.is_some() {
            self.dispatch(SaveService {}.into());
        } else {
            self.save_service_as();
        }
    }

    /// Opal Presenter › Save service as…: asks where, starting from the
    /// service's name, and whether to include media, then saves it there.
    pub(super) fn save_service_as(&self) {
        let operator = self.rc();
        spawn(async move {
            operator.save_service_as_now().await;
        });
    }

    /// Saves the service to its file, or, the first time, to one chosen as
    /// Save As does. Returns whether it was saved.
    pub(super) async fn save_service_now(&self) -> bool {
        let file = self
            .service
            .borrow()
            .service
            .as_ref()
            .and_then(|service| service.file.clone());
        if file.is_none() {
            return self.save_service_as_now().await;
        }
        match self.core.dispatch(SaveService {}).await {
            Ok(_) => true,
            Err(error) => {
                self.show_error(&error);
                false
            }
        }
    }

    /// Asks where, starting from the service's name, and whether to include
    /// media, then saves it there. Returns whether it was saved.
    async fn save_service_as_now(&self) -> bool {
        let Some(title) = self
            .service
            .borrow()
            .service
            .as_ref()
            .map(|service| service.title.clone())
        else {
            self.show_error(&ApiError::NoService);
            return false;
        };
        let folder = self.service_folder().await;
        let text = &self.text;
        let name = format!("{}.{EXTENSION}", opal_core::service_name::file_name(&title));
        let title = text.text("save-service-as-title");
        let kind = text.text("service-file-kind");
        let checkbox = text.text("save-include-media");
        let Some((path, include_media)) = save_file_with_checkbox(
            &self.window,
            SaveWithCheckbox {
                title: &title,
                kind: &kind,
                extension: EXTENSION,
                name: &name,
                folder: Some(&folder),
                checkbox: &checkbox,
                checked: INCLUDE_MEDIA.load(Ordering::Relaxed),
            },
        )
        .await
        else {
            return false;
        };
        INCLUDE_MEDIA.store(include_media, Ordering::Relaxed);
        let without_media = !include_media;
        let path = with_extension(path);
        match self
            .core
            .dispatch(SaveServiceAs {
                path: path.to_string_lossy().into_owned(),
                without_media,
            })
            .await
        {
            Ok(_) if without_media => {
                self.show_message(
                    &text.text_with(
                        "save-without-media-done",
                        &[(
                            "file",
                            &path
                                .file_name()
                                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                        )],
                    ),
                    false,
                );
                true
            }
            Ok(_) => true,
            Err(error) => {
                self.show_error(&error);
                false
            }
        }
    }

    /// Recent services, from this computer's settings: the files' names,
    /// as many as Settings › General keeps.
    pub(super) async fn refresh_services(&self) {
        let recent = self
            .core
            .ask(GetSettings {})
            .await
            .map_or_else(|_| Vec::new(), |settings| settings.recent_services);
        let shown = usize::from(self.app.borrow().general.recent_services);
        let recent: Vec<String> = recent.into_iter().take(shown).collect();
        let titles: Vec<SharedString> = recent
            .iter()
            .map(|path| {
                opal_core::service_name::title_of(Path::new(path))
                    .unwrap_or_else(|| path.clone())
                    .into()
            })
            .collect();
        self.service.borrow_mut().recent = recent;
        self.set_recent_services(titles);
    }
}

/// `path` ending in `.opal-service`, as some dialogs leave it off.
fn with_extension(path: PathBuf) -> PathBuf {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
    {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(format!(".{EXTENSION}"));
        PathBuf::from(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_file_ends_in_its_extension() {
        assert_eq!(
            with_extension(PathBuf::from("/a/Sunday")),
            PathBuf::from("/a/Sunday.opal-service")
        );
        assert_eq!(
            with_extension(PathBuf::from("/a/Sunday.opal-service")),
            PathBuf::from("/a/Sunday.opal-service")
        );
        assert_eq!(
            with_extension(PathBuf::from("/a/6.12 morning")),
            PathBuf::from("/a/6.12 morning.opal-service")
        );
    }
}
