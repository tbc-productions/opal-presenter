//! The application's own menus and settings: View › Display output and
//! Lock panels, the Window menu, Settings › Export Settings… and Import
//! Settings…, the general settings (recent services, searching as you
//! type) and the question before quitting while something is live.
//!
//! Display output, Lock panels and the settings go through the command bus
//! (`live.set_display_output`, `layout.set_locked`, `settings.*`). The
//! Window menu's Minimise, Zoom, Full screen and Bring all to front only
//! move Opal's own windows, as their title bars do, so they act on the
//! windows directly.

use std::collections::BTreeMap;

use opal_api::{
    BlankMode, CheckSettingsImport, EditorSplit, GeneralSettings, SetEditorSplit, Settings,
};
use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn};
use crate::{
    ConfirmModel, DockModel, EditorSplits, LibraryModel, MainMenu, ServiceModel, wgpu_bridge,
};

/// A question in the confirmation dialog that isn't the library's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// Quit while something is live?
    Quit,
    /// Save these items as an Opal file (suggesting this name), though
    /// some of their fonts don't allow embedding?
    ExportWithFonts(Vec<String>, Option<String>),
    /// Import the settings file at this path?
    Import(String),
    /// Start a new service, leaving the open one's unsaved changes?
    NewService,
    /// Save the service's changes before quitting?
    QuitService,
    /// Put every shortcut back to Opal's own?
    RestoreShortcuts,
    /// Put back what a Settings reset button names?
    ResetSettings(super::settings::SettingsReset),
    /// Remove these entries, a loop among them? (Removing a loop always
    /// asks.)
    RemoveEntries { entry: String, others: Vec<String> },
    /// Move this file that can't be read to the library's trash?
    TrashUnreadable(String),
    /// Remove this Bible (in Manage Bibles, at OK)?
    RemoveBible(String),
    /// Remove this plugin, by id?
    RemovePlugin(String),
    /// Save the service's changes before opening this service file?
    OpenService(String),
    /// Copy these items to the library at `to`, though some look like
    /// ones there?
    CopyAnyway {
        items: Vec<String>,
        to: String,
        from: Option<String>,
        version: Option<String>,
        arrangements: Vec<opal_api::ArrangementChoice>,
    },
    /// Revoke this remote access token?
    RevokeToken(String),
    /// Turn sharing or names off for everyone using a library?
    TurnOffForEveryone {
        path: String,
        shared: bool,
        versions_to_keep: u32,
        require_contributor_name: bool,
    },
}

impl Question {
    /// Whether saying yes destroys something, so the confirm button is red.
    const fn destroys(&self) -> bool {
        matches!(
            self,
            Self::NewService
                | Self::RemoveEntries { .. }
                | Self::TrashUnreadable(_)
                | Self::RemoveBible(_)
                | Self::RemovePlugin(_)
                | Self::RevokeToken(_)
                | Self::TurnOffForEveryone { .. }
        )
    }
}

/// What the window knows of the application's own settings.
#[derive(Debug, Default)]
pub(super) struct AppView {
    pub general: GeneralSettings,
    /// The question the confirmation dialog is asking, if it is one of
    /// these.
    asking: Option<Question>,
}

impl Operator {
    /// The Window menu's words that depend on the computer.
    pub(super) fn set_app_texts(&self) {
        let menu = self.window.global::<MainMenu<'_>>();
        let mac = cfg!(target_os = "macos");
        menu.set_zoom(
            self.text
                .text(if mac { "menu-zoom" } else { "menu-maximise" })
                .into(),
        );
        if let Some(keys) = crate::shortcuts::menu_keys("Mod+Z") {
            menu.set_undo_keys(keys);
        }
        if let Some(keys) = crate::shortcuts::menu_keys("Mod+Shift+Z") {
            menu.set_redo_keys(keys);
        }
        // macOS's own keys for full screen; F11 is Preview elsewhere.
        if mac && let Some(keys) = crate::shortcuts::menu_keys("Mod+Ctrl+F") {
            menu.set_full_screen_keys(keys);
        }
    }

    /// Shows the settings this module looks after, as `settings.get` has
    /// them.
    pub(super) fn show_app_settings(&self, settings: &Settings) {
        self.show_general(settings.general);
        self.show_locked(!settings.panels_unlocked);
        self.show_keep_pointer_off(!settings.pointer_free);
        self.editor_model()
            .set_section_numbering(!settings.sections_unnumbered);
        self.show_editor_splits(&settings.editor_splits);
        self.window
            .global::<ServiceModel<'_>>()
            .set_times_on(!settings.service_times_hidden);
        self.theme_editor_shapes(&settings.theme_shapes);
        let keys = self.keymap.borrow().menu_keys("live.set_display_output");
        self.window
            .global::<MainMenu<'_>>()
            .set_display_output_keys(keys);
    }

    /// Puts the editor window's dividers where this computer keeps them.
    pub(super) fn show_editor_splits(&self, splits: &BTreeMap<EditorSplit, u32>) {
        let model = self.editor_window.global::<EditorSplits<'_>>();
        // 0 is the divider's own starting place.
        #[allow(clippy::cast_precision_loss, reason = "widths are at most 4000")]
        let width = |split| splits.get(&split).map_or(0.0, |width| *width as f32);
        model.set_theme_inspector(width(EditorSplit::ThemeInspector));
        model.set_words(width(EditorSplit::Words));
        model.set_loop_preview(width(EditorSplit::LoopPreview));
        self.window
            .global::<EditorSplits<'_>>()
            .set_library_folders(width(EditorSplit::LibraryFolders));
    }

    /// Remembers where a divider in the editor window was moved to
    /// (`layout.set_editor_split`); a width of 0 puts it back.
    pub(super) fn connect_editor_splits(&self) {
        let splits = [
            self.editor_window.global::<EditorSplits<'_>>(),
            self.window.global::<EditorSplits<'_>>(),
        ];
        for model in splits {
            let weak = self.this.clone();
            model.on_resized(move |split, width| {
                opal_crash::guard(|| {
                    let Some(operator) = weak.upgrade() else {
                        return;
                    };
                    let divider = match split.as_str() {
                        "theme-inspector" => EditorSplit::ThemeInspector,
                        "words" => EditorSplit::Words,
                        "library-folders" => EditorSplit::LibraryFolders,
                        "loop-preview" => EditorSplit::LoopPreview,
                        _ => return,
                    };
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_precision_loss,
                        clippy::cast_sign_loss,
                        reason = "rounded and clamped to the command's range first"
                    )]
                    let width = (width > 0.0).then(|| {
                        width
                            .round()
                            .clamp(EditorSplit::MIN_SIZE as f32, EditorSplit::MAX_SIZE as f32)
                            as u32
                    });
                    operator.dispatch(SetEditorSplit { divider, width }.into());
                });
            });
        }
    }

    /// Shows the general settings: how the library searches, and whether
    /// Windows 11's Mica shows behind the windows' chrome. Opal Presenter ›
    /// Recent Services is cut to length when the services are listed.
    pub(super) fn show_general(&self, general: GeneralSettings) {
        self.app.borrow_mut().general = general;
        self.window
            .global::<LibraryModel<'_>>()
            .set_search_as_you_type(general.search_as_you_type);
        let backdrop = general.window_backdrop && wgpu_bridge::system_backdrop();
        wgpu_bridge::set_system_backdrop(self.window.window(), general.window_backdrop);
        wgpu_bridge::set_system_backdrop(self.editor_window.window(), general.window_backdrop);
        self.window
            .global::<crate::FluentTheme<'_>>()
            .set_backdrop(backdrop);
        self.editor_window
            .global::<crate::FluentTheme<'_>>()
            .set_backdrop(backdrop);
    }

    /// Shows whether the panels are locked, in the View menu and the panels.
    pub(super) fn show_locked(&self, locked: bool) {
        self.window
            .global::<MainMenu<'_>>()
            .set_panels_locked(locked);
        self.window.global::<DockModel<'_>>().set_locked(locked);
    }

    /// Ticks View › Display output unless the outputs have stepped aside
    /// for the desktop.
    pub(super) fn show_output_shown(&self, blank: Option<BlankMode>) {
        self.window
            .global::<MainMenu<'_>>()
            .set_output_shown(blank != Some(BlankMode::Desktop));
    }

    /// Lists the editor window in the Window menu while it is open.
    pub(super) fn sync_window_menu(&self) {
        let menu = self.window.global::<MainMenu<'_>>();
        menu.set_is_full_screen(self.window.window().is_fullscreen());
    }

    /// Runs Window menu entry `id`.
    pub(super) fn window_menu(&self, id: &str) {
        let window = self.window.window();
        if matches!(id, "window.minimise" | "window.zoom" | "window.full-screen") {
            wgpu_bridge::before_surface_change();
        }
        match id {
            "window.minimise" => window.set_minimized(true),
            "window.zoom" => window.set_maximized(!window.is_maximized()),
            "window.full-screen" => {
                window.set_fullscreen(!window.is_fullscreen());
                self.sync_window_menu();
            }
            "window.front" => {
                if self.editor.borrow().window_shown {
                    wgpu_bridge::raise(self.editor_window.window());
                }
                wgpu_bridge::raise(window);
            }
            _ => {}
        }
    }

    /// Settings › Export Settings…: asks where, then writes the file.
    pub(super) fn export_settings(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = crate::pickers::save_file(
                &operator.window,
                &text.text("settings-export-title"),
                &text.text("settings-file-kind"),
                &["opal-settings"],
                &text.text("settings-file-name"),
            )
            .await
            else {
                return;
            };
            match operator
                .core
                .dispatch(opal_api::ExportSettings {
                    path: path.to_string_lossy().into_owned(),
                })
                .await
            {
                Ok(_) => operator.show_message(
                    &text.text_with("settings-exported", &[("file", &file_name(&path))]),
                    false,
                ),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Settings › Import Settings…: asks for the file, then asks whether
    /// to replace the settings it would change.
    pub(super) fn import_settings(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = crate::pickers::open_file(
                &operator.window,
                &text.text("settings-import-title"),
                &text.text("settings-file-kind"),
                &["opal-settings"],
            )
            .await
            else {
                return;
            };
            operator.import_settings_from(path);
        });
    }

    /// Asks whether to import the settings file at `path`, listing the
    /// settings it would change.
    pub(super) fn import_settings_from(&self, path: std::path::PathBuf) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            // Its name without `.opal-settings`, which only makes it longer.
            let file = path.file_stem().map_or_else(
                || file_name(&path),
                |stem| stem.to_string_lossy().into_owned(),
            );
            let path = path.to_string_lossy().into_owned();
            let check = match operator
                .core
                .ask(CheckSettingsImport { path: path.clone() })
                .await
            {
                Ok(check) => check,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            if check.changed.is_empty() {
                operator.show_message(
                    &text.text_with("settings-import-same", &[("file", &file)]),
                    false,
                );
                return;
            }
            let mut areas: Vec<String> = check
                .changed
                .iter()
                .map(|name| {
                    let id = format!("settings-area-{name}");
                    if text.has(&id) {
                        text.text(&id)
                    } else {
                        name.replace('_', " ")
                    }
                })
                .collect();
            areas.sort_by_key(|area| area.to_lowercase());
            areas.dedup();
            let lines: Vec<String> = areas
                .iter()
                .map(|area| text.text_with("settings-import-line", &[("setting", area)]))
                .collect();
            operator.ask_question(
                Question::Import(path),
                &text.text_with("settings-import-heading", &[("file", &file)]),
                &text.text_with("settings-import-body", &[("changes", &lines.join("\n"))]),
                &text.text("settings-import-confirm"),
                &text.text("settings-cancel"),
            );
        });
    }

    /// Opal Presenter › Quit, the window's close button and ⌘Q: asks first when
    /// something is live and the general settings say to, then quits once
    /// the editor's changes are saved or discarded.
    pub(super) fn quit(&self) {
        // The operator's own service comes back first, so quitting asks
        // about its changes rather than the tour's sample.
        if self.touring() {
            self.close_tour_then(false, Self::quit);
            return;
        }
        let live = self.view.borrow().live.clone();
        let showing = live
            .as_ref()
            .filter(|live| !live.slides.is_empty() && live.blank != Some(BlankMode::Desktop));
        if self.app.borrow().general.confirm_quit
            && let Some(live) = showing
        {
            let body = live.item.as_ref().map_or_else(
                || self.text.text("quit-body"),
                |item| {
                    self.text
                        .text_with("quit-body-item", &[("title", &item.title)])
                },
            );
            self.ask_question(
                Question::Quit,
                &self.text.text("quit-heading"),
                &body,
                &self.text.text("quit-confirm"),
                &self.text.text("quit-cancel"),
            );
            return;
        }
        self.quit_now();
    }

    /// Starts a new service, asking first when the open one has changes
    /// that aren't saved in its file.
    pub(super) fn new_service(&self) {
        let unsaved = self
            .service
            .borrow()
            .service
            .as_ref()
            .filter(|service| !service.saved)
            .map(|service| service.title.clone());
        match unsaved {
            Some(title) => self.ask_question(
                Question::NewService,
                &self.text.text("service-new-heading"),
                &self
                    .text
                    .text_with("service-new-body", &[("title", &title)]),
                &self.text.text("service-new-confirm"),
                &self.text.text("library-panel-cancel"),
            ),
            None => self.dispatch(
                opal_api::NewService {
                    title: None,
                    date: None,
                }
                .into(),
            ),
        }
    }

    /// Quits once the editor's and the service's changes are saved or
    /// discarded.
    fn quit_now(&self) {
        if self.editor_lets_quit() {
            self.service_lets_quit();
        }
    }

    /// Quits, asking first whether to save the service when it has
    /// changes that aren't saved in its file.
    pub(super) fn service_lets_quit(&self) {
        let unsaved = self
            .service
            .borrow()
            .service
            .as_ref()
            .filter(|service| !service.saved)
            .map(|service| service.title.clone());
        let Some(title) = unsaved else {
            let _ = slint::quit_event_loop();
            return;
        };
        self.ask_question(
            Question::QuitService,
            &self.text.text("quit-service-heading"),
            &self
                .text
                .text_with("service-new-body", &[("title", &title)]),
            &self.text.text("quit-service-save"),
            &self.text.text("library-panel-cancel"),
        );
        self.window
            .global::<ConfirmModel<'_>>()
            .set_alternate_text(self.text.text("quit-service-discard").into());
    }

    /// Opens the confirmation dialog with `question`.
    pub(super) fn ask_question(
        &self,
        question: Question,
        heading: &str,
        body: &str,
        confirm: &str,
        cancel: &str,
    ) {
        let model = self.window.global::<ConfirmModel<'_>>();
        model.set_heading(heading.into());
        model.set_body(body.into());
        model.set_confirm_text(confirm.into());
        model.set_cancel_text(cancel.into());
        model.set_alternate_text(SharedString::new());
        model.set_danger(question.destroys());
        self.app.borrow_mut().asking = Some(question);
        // The dialog is in the operator window, so bring it forward.
        wgpu_bridge::raise(self.window.window());
        model.set_open(true);
    }

    /// The confirmation dialog's main button. Returns whether the question
    /// was one of this module's.
    pub(super) fn app_question_accepted(&self) -> bool {
        let Some(question) = self.app.borrow_mut().asking.take() else {
            return false;
        };
        self.close_question();
        match question {
            Question::Quit => self.quit_now(),
            Question::ExportWithFonts(ids, name) => self.export_packed_now(ids, name),
            Question::QuitService => {
                let operator = self.rc();
                spawn(async move {
                    if operator.save_service_now().await {
                        let _ = slint::quit_event_loop();
                    }
                });
            }
            Question::RestoreShortcuts => self.restore_all_shortcuts(),
            Question::ResetSettings(reset) => self.reset_settings_part(reset),
            Question::RemoveEntries { entry, others } => self.service_remove_now(entry, others),
            Question::TrashUnreadable(path) => self.trash_unreadable_now(path),
            Question::RemoveBible(id) => self.remove_bible_confirmed(id),
            Question::RemovePlugin(id) => self.dispatch(opal_api::RemovePlugin { id }.into()),
            Question::RevokeToken(id) => self.revoke_access_now(id),
            Question::TurnOffForEveryone {
                path,
                shared,
                versions_to_keep,
                require_contributor_name,
            } => self.dispatch(
                opal_api::SetLibraryHistory {
                    path,
                    shared,
                    versions_to_keep,
                    require_contributor_name,
                }
                .into(),
            ),
            Question::OpenService(path) => self.save_then_open_service(path),
            Question::CopyAnyway {
                items,
                to,
                from,
                version,
                arrangements,
            } => self.dispatch(
                opal_api::CopyItems {
                    items,
                    to,
                    from,
                    add_anyway: true,
                    version,
                    arrangements,
                }
                .into(),
            ),
            Question::NewService => self.dispatch(
                opal_api::NewService {
                    title: None,
                    date: None,
                }
                .into(),
            ),
            Question::Import(path) => {
                let operator = self.rc();
                spawn(async move {
                    match operator
                        .core
                        .dispatch(opal_api::ImportSettings { path })
                        .await
                    {
                        Ok(_) => {
                            operator.show_message(&operator.text.text("settings-imported"), false);
                        }
                        Err(error) => operator.show_error(&error),
                    }
                });
            }
        }
        true
    }

    /// The confirmation dialog's Cancel. Returns whether the question was
    /// one of this module's.
    pub(super) fn app_question_cancelled(&self) -> bool {
        if self.app.borrow_mut().asking.take().is_none() {
            return false;
        }
        self.close_question();
        true
    }

    /// Closes the dialog, leaving Cancel as the library's question words it.
    fn close_question(&self) {
        let model = self.window.global::<ConfirmModel<'_>>();
        model.set_open(false);
        model.set_cancel_text(self.text.text("library-panel-cancel").into());
        model.set_alternate_text(SharedString::new());
    }

    /// The confirmation dialog's third button (Don't Save, when quitting
    /// with an unsaved service): lets the service's changes go, then quits.
    pub(super) fn app_question_alternate(&self) {
        let asking = self.app.borrow_mut().asking.take();
        if let Some(Question::OpenService(path)) = asking {
            // Don't save: the open service's changes go.
            self.close_question();
            self.dispatch(opal_api::OpenService { path }.into());
            return;
        }
        if asking != Some(Question::QuitService) {
            return;
        }
        self.close_question();
        let operator = self.rc();
        spawn(async move {
            match operator
                .core
                .dispatch(opal_api::DiscardServiceChanges {})
                .await
            {
                Ok(_) => {
                    let _ = slint::quit_event_loop();
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// The file's name, without its folder.
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
