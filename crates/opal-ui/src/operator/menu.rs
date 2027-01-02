//! The menu bar: Opal Presenter, File, Edit, View, Tools, Window and
//! Help, laid out in
//! `ui/operator.slint`. Each entry has an id; this runs it, through a
//! command where it changes anything, or by opening the dialog or picker
//! that leads to one. Nothing here bypasses the command bus.

use opal_api::{Event, ImportFiles, Scope, registry};
use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::menu_lines::{line, lines};
use crate::{MainMenu, MenuChoice};

/// Entries that run a command, with their arguments as JSON. Opening and
/// saving a service ask for the file first (`servicefiles.rs`).
const COMMANDS: &[(&str, &str, &str)] = &[
    ("service.new", "service.new", ""),
    ("edit.undo", "edit.undo", ""),
    ("edit.redo", "edit.redo", ""),
    ("layout.reset", "layout.reset", ""),
    ("app.user-guide", "app.open_user_guide", ""),
];

/// Every entry's Fluent message, by the `MainMenu` property it fills.
/// What File › Library calls opening the library's folder.
#[cfg(target_os = "macos")]
const SHOW_FOLDER: &str = "menu-show-in-finder";
#[cfg(not(target_os = "macos"))]
const SHOW_FOLDER: &str = "menu-show-in-explorer";

const TEXTS: &[(&str, &str)] = &[
    ("file", "menu-file"),
    ("new-service", "menu-new-service"),
    ("open-service", "menu-open-service"),
    ("recent-services", "menu-recent-services"),
    ("save-service", "menu-save-service"),
    ("save-service-as", "menu-save-service-as"),
    ("print-service", "menu-print-service"),
    ("export", "menu-export"),
    ("service-properties", "menu-service-properties"),
    ("import", "menu-import"),
    ("import-song", "menu-import-song"),
    ("import-pack", "menu-import-pack"),
    ("import-bible", "menu-import-bible"),
    ("get-bible", "menu-get-bible"),
    ("library-group", "menu-library"),
    ("library-open", "menu-library-open"),
    ("library-new", "menu-library-new"),
    ("recent-libraries", "menu-recent-libraries"),
    ("show-library-folder", SHOW_FOLDER),
    ("bible-group", "menu-group-bible"),
    ("service-group", "menu-group-service"),
    ("songs-group", "menu-group-songs"),
    ("format-chordpro", "menu-format-chordpro"),
    ("format-easyworship", "menu-format-easyworship"),
    ("format-opal", "menu-format-opal"),
    ("format-openlp", "menu-format-openlp"),
    ("format-opendocument", "menu-format-opendocument"),
    ("format-openlyrics", "menu-format-openlyrics"),
    ("format-opensong", "menu-format-opensong"),
    ("format-powerpoint", "menu-format-powerpoint"),
    ("format-songselect", "menu-format-songselect"),
    ("format-songshowplus", "menu-format-songshowplus"),
    ("starter-styles", "menu-starter-styles"),
    ("starter-themes", "menu-starter-themes"),
    ("cut", "menu-cut"),
    ("copy", "menu-copy"),
    ("paste", "menu-paste"),
    ("select-all", "menu-select-all"),
    ("edit-item", "menu-edit-item"),
    ("duplicate-item", "menu-duplicate-item"),
    ("delete-item", "menu-delete-item"),
    ("panels", "menu-panels"),
    ("show-times", "menu-show-times"),
    ("identify", "menu-identify"),
    ("manage-bibles", "menu-manage-bibles"),
    ("shared-values", "menu-shared-values"),
    ("crash-reports", "menu-crash-reports"),
    ("quit", "menu-quit"),
    ("edit", "menu-edit"),
    ("undo", "menu-undo"),
    ("redo", "menu-redo"),
    ("search", "menu-search"),
    ("view", "menu-view"),
    ("layout", "menu-layout"),
    ("layout-save-as", "menu-layout-save-as"),
    ("layout-rename", "menu-layout-rename"),
    ("layout-delete", "menu-layout-delete"),
    ("layout-reset", "menu-layout-reset"),
    ("display-output", "menu-display-output"),
    ("lock-panels", "menu-lock-panels"),
    ("keep-pointer-off", "menu-keep-pointer-off"),
    ("window", "menu-window"),
    ("minimise", "menu-minimise"),
    ("full-screen", "menu-full-screen"),
    ("bring-to-front", "menu-bring-to-front"),
    ("tools", "menu-tools"),
    ("alerts", "menu-alerts"),
    ("tidy", "menu-tidy"),
    ("ccli-report", "menu-ccli-report"),
    ("rescan", "menu-rescan"),
    ("compare-libraries", "menu-compare-libraries"),
    ("song-list", "menu-song-list"),
    ("setup", "menu-setup"),
    ("shortcuts", "menu-shortcuts"),
    ("configure", "menu-configure"),
    ("help", "menu-help"),
    ("user-guide", "menu-user-guide"),
    ("check-updates", "menu-check-updates"),
    ("about", "menu-about"),
];

impl Operator {
    /// Fills the menu bar's words and connects its entries.
    pub(super) fn set_menus(&self) {
        let menu = self.window.global::<MainMenu<'_>>();
        for (property, id) in TEXTS {
            set_text(&menu, property, self.text.text(id).into());
        }
        let weak = self.this.clone();
        menu.on_chosen(move |id| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.menu_chosen(&id);
                }
            });
        });
        let weak = self.this.clone();
        menu.on_preset_chosen(move |name| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(
                        opal_api::ApplyLayoutPreset {
                            preset: name.to_string(),
                        }
                        .into(),
                    );
                }
            });
        });
        self.refresh_presets();
        menu.on_layout_choices(|entries, ticked, level| {
            opal_crash::guard(|| {
                lines(&entries, |_, entry| MenuChoice {
                    checkable: ticked,
                    checked: ticked && entry.current,
                    ..line("layout:", &entry.name, entry.title, level)
                })
            })
        });
        menu.on_window_choices(|entries, level| {
            opal_crash::guard(|| {
                lines(&entries, |at, entry| MenuChoice {
                    checkable: true,
                    checked: entry.front,
                    ..line("window:", at, entry.title, level)
                })
            })
        });
        menu.on_tour_choices(|entries, level| {
            opal_crash::guard(|| lines(&entries, |at, entry| line("tour:", at, entry.title, level)))
        });
        let weak = self.this.clone();
        menu.on_library_chosen(move |index| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade()
                    && let Some(path) = operator.library_at(index)
                {
                    operator.dispatch(opal_api::OpenLibrary { path }.into());
                }
            });
        });
        let weak = self.this.clone();
        menu.on_recent_chosen(move |index| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.open_recent_service(index);
                }
            });
        });
        #[cfg(target_os = "macos")]
        self.install_app_menu();
    }

    /// macOS: adds Shortcuts… to the application menu
    /// under Settings…; Slint only gives it About, Settings… and Quit.
    #[cfg(target_os = "macos")]
    fn install_app_menu(&self) {
        use super::app_menu::{self, Entry};
        let menu = self.window.global::<MainMenu<'_>>();
        menu.set_native_app_menu(true);
        let t = |id: &str| self.text.text(id);
        let entries = vec![
            Entry {
                id: "app.check-updates",
                title: t("menu-check-updates"),
                after_about: true,
            },
            Entry {
                id: "app.shortcuts",
                title: t("menu-shortcuts"),
                after_about: false,
            },
        ];
        let weak = self.this.clone();
        app_menu::install(entries, t("menu-configure"), move |id| {
            if let Some(operator) = weak.upgrade() {
                operator.menu_chosen(id);
            }
        });
    }

    /// The saved services, most recent first, for Recent services.
    pub(super) fn set_recent_services(&self, titles: Vec<SharedString>) {
        self.window
            .global::<MainMenu<'_>>()
            .set_recent(ModelRc::new(VecModel::from(titles)));
    }

    /// Runs menu entry `id`.
    #[allow(clippy::too_many_lines, reason = "one arm for each menu entry")]
    pub(super) fn menu_chosen(&self, id: &str) {
        // First-time setup is modal: only quitting goes past it.
        if self.setup_showing() && id != "app.quit" {
            return;
        }
        // The Edit menu acts on the web page that has the keyboard
        // (SongSelect, the user guide).
        if page_edit(id).is_some_and(opal_web::edit_page) {
            return;
        }
        // Undo and Redo while typing act on the text field's own typing.
        if matches!(id, "edit.undo" | "edit.redo") && self.undo_in_text_field(id == "edit.redo") {
            return;
        }
        // In the theme editor, Undo and Redo step through its unsaved
        // changes.
        if matches!(id, "edit.undo" | "edit.redo")
            && self.editor_window.window().is_visible()
            && crate::wgpu_bridge::has_focus(self.editor_window.window())
            && self.theme_editor_open()
        {
            self.theme_editor_history(id == "edit.redo");
            return;
        }
        // In the song and slides editor, they step through every change
        // to the item: the words, their formatting and how slides look.
        if matches!(id, "edit.undo" | "edit.redo")
            && self.editor_window.window().is_visible()
            && crate::wgpu_bridge::has_focus(self.editor_window.window())
        {
            self.editor_undo_redo(id == "edit.redo");
            return;
        }
        if let Some((_, command, args)) = COMMANDS.iter().find(|(entry, ..)| *entry == id) {
            let Some(descriptor) = registry().get(command) else {
                return;
            };
            let args = if args.is_empty() {
                json!({})
            } else {
                serde_json::from_str::<Value>(args).unwrap_or_else(|_| json!({}))
            };
            // Menus act for the operator, who holds every scope.
            debug_assert!(descriptor.meta().scope <= Scope::Edit);
            self.run(descriptor, args, false);
            return;
        }
        if self.plugin_menu_chosen(id) {
            return;
        }
        match id {
            "layout.save-as" => self.save_layout_as(),
            "layout.rename" => self.rename_layout(),
            "layout.delete" => self.delete_layout(),
            "import.files" => self.import_files(),
            id if id.starts_with("import.") && import_format(id).is_some() => {
                if let Some(format) = import_format(id) {
                    self.import_format(format);
                }
            }
            "import.song" => self.open_import_song(None),
            "import.pack" => self.choose_pack(),
            "import.bible" => self.bible_import(),
            "import.get-bible" => self.open_get_bible(),
            "bible.manage" => self.open_bibles(),
            "view.search" => self.toggle_palette(),
            "library.rescan" => self.rescan_library(),
            "library.compare" => self.open_compare_libraries(None),
            "library.tidy" => self.open_tidy(),
            "library.ccli" => self.open_ccli(),
            "library.song-list" => self.save_song_list(),
            "live.alerts" => self.open_alerts(),
            "app.setup" => self.open_setup(),
            "service.print" => self.open_print(),
            "service.properties" => self.open_service_details(),
            "export.service-pptx" => self.export_service_slides("pptx"),
            "export.service-odp" => self.export_service_slides("odp"),
            "export.library" => self.export_library(),
            "export.openlyrics" => self.export_all_openlyrics(),
            "library.open" => self.choose_library(false),
            "library.new" => self.choose_library(true),
            "library.show-folder" => {
                self.dispatch(opal_api::ShowLibraryFolder { path: None }.into());
            }
            "import.starter-styles" => self.dispatch(opal_api::AddStarterStyles {}.into()),
            "import.starter-themes" => self.dispatch(opal_api::AddStarterThemes {}.into()),
            "edit.cut" => self.send_edit_key("x", false),
            "edit.copy" => self.send_edit_key("c", false),
            "edit.paste" => self.send_edit_key("v", false),
            "edit.select-all" => self.select_all(),
            "item.edit" => self.library_edit(self.menu_tab()),
            "item.duplicate" => self.library_duplicate(self.menu_tab()),
            "item.delete" => self.library_delete(self.menu_tab()),
            "service.toggle-times" => self.dispatch(opal_api::ToggleServiceTimes {}.into()),
            "output.identify" => self.dispatch(opal_api::IdentifyScreens {}.into()),
            "library.shared-values" => self.open_tidy_on(1),
            "app.crash-reports" => self.show_unread_crash_reports(),
            "service.open" => self.open_service_file(),
            "service.save" => self.save_service(),
            "service.save-as" => self.save_service_as(),
            "app.shortcuts" => self.open_shortcuts(),
            "app.settings" => self.open_settings(),
            "app.about" => self.open_about(),
            "app.check-updates" => self.open_update_check(),
            "app.quit" => self.quit(),
            "live.display-output" => {
                self.dispatch(opal_api::SetDisplayOutput { shown: None }.into());
            }
            "layout.lock" => self.dispatch(opal_api::SetPanelsLocked { locked: None }.into()),
            "output.keep-pointer-off" => {
                self.dispatch(opal_api::SetKeepPointerOff { on: None }.into());
            }
            "settings.export" => self.export_settings(),
            "settings.import" => self.import_settings(),
            // The Window menu: Minimise, Zoom and the rest.
            _ => {
                self.window_menu(id);
            }
        }
    }

    /// Imports songs and slides from files another program made, chosen
    /// in a file picker.
    fn import_files(&self) {
        let operator = self.rc();
        spawn(async move {
            let chosen = crate::pickers::open_any_files(
                &operator.window,
                &operator.text.text("menu-import-title"),
            )
            .await;
            operator.import_paths(chosen, None).await;
        });
    }

    /// File › Import › one format: its own file picker (a folder for a
    /// program's whole library), then the one importer, which reads the
    /// format from the files.
    fn import_format(&self, format: ImportFormat) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let name = text.text(format.name);
            let chosen = if let Some(folder) = format.folder {
                crate::pickers::folder_from(
                    &operator.window,
                    &text.text(folder.title),
                    (folder.start)().as_deref(),
                )
                .await
                .into_iter()
                .collect()
            } else if format.extensions.is_some_and(<[_]>::is_empty) {
                crate::pickers::open_any_files(
                    &operator.window,
                    &text.text_with("menu-import-format-title", &[("format", &name)]),
                )
                .await
            } else {
                crate::pickers::open_files(
                    &operator.window,
                    &text.text_with("menu-import-format-title", &[("format", &name)]),
                    &text.text_with("menu-import-format-kind", &[("format", &name)]),
                    format.extensions.unwrap_or_default(),
                )
                .await
            };
            operator
                .import_paths(chosen, format.folder.map(|folder| folder.format))
                .await;
        });
    }

    /// Puts each of `chosen` on the import card, returning their paths as
    /// `library.import` takes them.
    fn show_chosen_imports(
        &self,
        chosen: &[std::path::PathBuf],
        format: Option<&'static str>,
    ) -> Vec<String> {
        let text = &self.text;
        let shown: Vec<String> = chosen
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        for (path, file) in shown.iter().zip(chosen) {
            let name = match format {
                Some("easyworship") => text.text("menu-import-easyworship-name"),
                Some("openlp") => text.text("menu-import-openlp-name"),
                _ => file
                    .file_name()
                    .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
            };
            self.library_import_started(path, &name);
        }
        shown
    }

    /// Imports each of `chosen` (as `format`, another app's data folder,
    /// when given), showing it on a card over the Songs panel while it
    /// runs, then says what came in, what was already there and what
    /// couldn't be, with a button that shows the songs.
    pub(super) async fn import_paths(
        &self,
        chosen: Vec<std::path::PathBuf>,
        format: Option<&'static str>,
    ) {
        let operator = self;
        let text = &operator.text;
        if chosen.is_empty() {
            return;
        }
        // The card shows from the moment the folder is chosen, over the
        // Songs panel, brought to the front.
        let shown = operator.show_chosen_imports(&chosen, format);
        let songs = opal_api::PanelId::new("songs");
        let _ = operator
            .core
            .dispatch(opal_api::ShowPanel {
                panel: songs.clone(),
            })
            .await;
        let mut added = std::collections::BTreeMap::<String, usize>::new();
        let mut skipped = Vec::new();
        let mut not_imported = std::collections::BTreeMap::<String, u64>::new();
        let mut duplicates = 0;
        let mut stopped = false;
        let mut left_out = false;
        let mut failed = None;
        for path in &shown {
            // Stopped on the card before its turn came.
            if operator.library_import_stopped(path) {
                operator.library_import_finished(path);
                left_out = true;
                continue;
            }
            let result = operator
                .core
                .dispatch(ImportFiles {
                    path: path.clone(),
                    format: format.map(str::to_owned),
                })
                .await;
            operator.library_import_finished(path);
            match result {
                Ok(receipt) => {
                    for event in receipt.events {
                        if let Event::LibraryImported {
                            added: more,
                            skipped: left,
                            not_imported: kept,
                            duplicates: same,
                            stopped: halted,
                            ..
                        } = event
                        {
                            for (kind, count) in more {
                                *added.entry(kind).or_default() += count;
                            }
                            skipped.extend(left);
                            for (what, count) in kept {
                                *not_imported.entry(what).or_default() += count;
                            }
                            duplicates += same;
                            stopped |= halted;
                        }
                    }
                }
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
            if stopped {
                break;
            }
        }
        // Anything still on the card (after a failure) goes.
        for path in &shown {
            operator.library_import_finished(path);
        }
        if let Some(error) = failed
            && added.is_empty()
        {
            operator.show_error(&error);
            return;
        }
        let message = import_result(
            text,
            &added,
            &skipped,
            &not_imported,
            duplicates,
            stopped || left_out,
        );
        let songs_added = added.get("song").copied().unwrap_or_default() > 0;
        // What couldn't be imported stays until it is read.
        let stays = !skipped.is_empty();
        if songs_added {
            operator.show_message_with_action(
                &message,
                &text.text("menu-import-show-songs"),
                opal_api::ShowPanel { panel: songs }.into(),
            );
        } else {
            operator.show_message(&message, false);
        }
        if stays {
            operator.keep_message();
        }
    }

    /// File › Export › Songs › OpenLyrics: every song, each in its own
    /// file in a folder chosen.
    fn export_all_openlyrics(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(folder) = crate::pickers::folder(
                &operator.window,
                &text.text("menu-export-openlyrics-title"),
            )
            .await
            else {
                return;
            };
            match operator
                .core
                .dispatch(opal_api::ExportOpenLyrics {
                    items: Vec::new(),
                    path: folder.to_string_lossy().into_owned(),
                })
                .await
            {
                Ok(_) => operator.show_message(&text.text("menu-export-openlyrics-done"), false),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Edit › Cut, Copy, Paste and Select all: the keys go to whatever has
    /// the keyboard in the window in front, which does what they do there.
    /// Edit › Select all: every row of the list that has the keyboard (the
    /// service, a library table or the Bible verses), or else all the text
    /// of the text box that has it. The menu's Command/Ctrl+A reaches this
    /// before the list does.
    pub(super) fn select_all(&self) {
        let editor = self.editor_window.window();
        if !(editor.is_visible() && crate::wgpu_bridge::has_focus(editor)) {
            let library = self.window.global::<crate::LibraryModel<'_>>();
            let service = self.window.global::<crate::ServiceModel<'_>>();
            let bible = self.window.global::<crate::BibleModel<'_>>();
            if service.get_has_keys() {
                self.service_select_all();
                return;
            }
            if library.get_keys_tab() >= 0 {
                self.library_select_all(library.get_keys_tab());
                return;
            }
            if bible.get_table_has_keys() {
                bible.invoke_select_all();
                return;
            }
        }
        self.send_edit_key("a", false);
    }

    pub(super) fn send_edit_key(&self, key: &str, shift: bool) {
        let editor = self.editor_window.window();
        let window = if editor.is_visible() && crate::wgpu_bridge::has_focus(editor) {
            editor
        } else {
            self.window.window()
        };
        send_keys(window, key, shift);
    }
}

/// What the Edit menu's entry `id` does in a web page.
fn page_edit(id: &str) -> Option<opal_web::Edit> {
    use opal_web::Edit;
    Some(match id {
        "edit.undo" => Edit::Undo,
        "edit.redo" => Edit::Redo,
        "edit.cut" => Edit::Cut,
        "edit.copy" => Edit::Copy,
        "edit.paste" => Edit::Paste,
        "edit.select-all" => Edit::SelectAll,
        _ => return None,
    })
}

/// One format in File › Import: its name's Fluent id and the extensions
/// its picker offers (`None` for a folder, empty for any file).
#[derive(Clone, Copy)]
struct ImportFormat {
    name: &'static str,
    extensions: Option<&'static [&'static str]>,
    /// For another app's data folder: what to ask for.
    folder: Option<DataFolder>,
}

/// Another app's data folder, chosen in File › Import.
#[derive(Clone, Copy)]
struct DataFolder {
    /// The format's name for `library.import`.
    format: &'static str,
    /// The picker's title, which says what to choose.
    title: &'static str,
    /// Where the picker starts, when the app's usual folder is here.
    start: fn() -> Option<std::path::PathBuf>,
}

/// EasyWorship's usual folder on Windows: Public Documents › Softouch ›
/// EasyWorship, which holds each library (`Default`).
fn easyworship_folder() -> Option<std::path::PathBuf> {
    let public = std::env::var_os("PUBLIC")?;
    let folder = std::path::Path::new(&public)
        .join("Documents")
        .join("Softouch")
        .join("Easyworship");
    folder.is_dir().then_some(folder)
}

/// OpenLP's data folder: in `AppData` on Windows, Application Support on a
/// Mac and `~/.local/share` on Linux.
fn openlp_folder() -> Option<std::path::PathBuf> {
    let folder = if cfg!(windows) {
        std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("openlp")
    } else if cfg!(target_os = "macos") {
        std::path::PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/openlp")
    } else {
        std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share/openlp")
    };
    folder.is_dir().then_some(folder)
}

/// What an import brought in, for the message after it: what was imported,
/// what the library already had, and what couldn't come.
fn import_result(
    text: &opal_i18n::Localiser,
    added: &std::collections::BTreeMap<String, usize>,
    skipped: &[opal_api::ImportSkip],
    not_imported: &std::collections::BTreeMap<String, u64>,
    duplicates: usize,
    stopped: bool,
) -> String {
    let (summary, mut details) = crate::text::import_summary(text, added, skipped, not_imported, 3);
    let mut lines = Vec::new();
    if stopped {
        lines.push(text.text("menu-import-stopped"));
    }
    let total: usize = added.values().sum();
    if total > 0 || (!stopped && duplicates == 0) {
        lines.push(summary);
    }
    if duplicates > 0 {
        lines.push(text.text_with(
            "menu-import-duplicates",
            &[("count", &duplicates.to_string())],
        ));
    }
    lines.append(&mut details);
    lines.join("\n")
}

/// The format a File › Import entry reads.
fn import_format(id: &str) -> Option<ImportFormat> {
    let folder = match id {
        "import.easyworship-library" => Some(DataFolder {
            format: "easyworship",
            title: "menu-import-easyworship-title",
            start: easyworship_folder,
        }),
        "import.openlp-library" => Some(DataFolder {
            format: "openlp",
            title: "menu-import-openlp-title",
            start: openlp_folder,
        }),
        _ => None,
    };
    let (name, extensions): (&str, Option<&'static [&'static str]>) = match id {
        "import.easyworship-library" => ("menu-format-easyworship", None),
        "import.openlp-library" => ("menu-format-openlp", None),
        "import.easyworship-service" => ("menu-format-easyworship", Some(&["ewsx"])),
        "import.openlp-service" => ("menu-format-openlp", Some(&["osz", "oszl"])),
        "import.chordpro" => (
            "menu-format-chordpro",
            Some(&["cho", "crd", "chopro", "chord", "pro", "chordpro", "txt"]),
        ),
        "import.openlyrics" => ("menu-format-openlyrics", Some(&["xml"])),
        // OpenSong's songs are files without an extension.
        "import.opensong" => ("menu-format-opensong", Some(&[])),
        "import.songselect" => ("menu-format-songselect", Some(&["usr", "txt"])),
        "import.songshowplus" => ("menu-format-songshowplus", Some(&["sbsong"])),
        _ => return None,
    };
    Some(ImportFormat {
        name,
        extensions,
        folder,
    })
}

impl Operator {
    /// Undoes (or redoes) the typing in the text field that has the
    /// keyboard, in whichever of Opal's windows is in front. False when no
    /// text field has it, so the menu undoes the last change instead.
    ///
    /// The field is sent its own undo keys: Slint's text fields keep their
    /// own history and have no other way in. While a field has the
    /// keyboard the menu's Undo has no keys (`operator.slint`), so the
    /// keys sent reach the field rather than the menu.
    fn undo_in_text_field(&self, redo: bool) -> bool {
        let editor = self.editor_window.window();
        let window = if editor.is_visible()
            && crate::wgpu_bridge::has_focus(editor)
            && self.editor_window.get_text_focused()
        {
            editor
        } else if self.window.get_text_focused() {
            self.window.window()
        } else {
            return false;
        };
        send_undo_keys(window, redo);
        true
    }

    /// Tools › Song list…: asks where, then writes the list.
    fn save_song_list(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(path) = crate::pickers::save_file(
                &operator.window,
                &text.text("menu-song-list-title"),
                &text.text("menu-song-list-kind"),
                &["csv"],
                &text.text("menu-song-list-file"),
            )
            .await
            else {
                return;
            };
            match operator
                .core
                .dispatch(opal_api::ExportSongList {
                    path: path.to_string_lossy().into_owned(),
                })
                .await
            {
                Ok(_) => operator.show_message(&text.text("menu-song-list-saved"), false),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Tools › Rescan library: looks at every file again, then says what
    /// came, went and changed.
    fn rescan_library(&self) {
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(opal_api::Rescan {}).await {
                Ok(receipt) => {
                    let count = |test: fn(&Event) -> bool| {
                        receipt
                            .events
                            .iter()
                            .filter(|e| test(e))
                            .count()
                            .to_string()
                    };
                    let added = count(|e| matches!(e, Event::LibraryItemAdded { .. }));
                    let removed = count(|e| matches!(e, Event::LibraryItemRemoved { .. }));
                    let updated = count(|e| matches!(e, Event::LibraryItemChanged { .. }));
                    let text = if [&added, &removed, &updated].iter().all(|n| *n == "0") {
                        operator.text.text("menu-rescan-unchanged")
                    } else {
                        operator.text.text_with(
                            "menu-rescan-done",
                            &[
                                ("added", &added),
                                ("removed", &removed),
                                ("updated", &updated),
                            ],
                        )
                    };
                    operator.show_message(&text, false);
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// Presses Ctrl+Z (Command+Z on a Mac), with Shift for redo, in `window`.
pub(super) fn send_undo_keys(window: &slint::Window, redo: bool) {
    send_keys(window, "z", redo);
}

/// Presses Control (Command on a Mac) with `key`, and Shift with it when
/// asked, in `window`.
fn send_keys(window: &slint::Window, key: &str, shift: bool) {
    use slint::platform::{Key, WindowEvent};
    let control: SharedString = Key::Control.into();
    let mut press = vec![control];
    if shift {
        press.push(Key::Shift.into());
    }
    let key = SharedString::from(key);
    for held in &press {
        window.dispatch_event(WindowEvent::KeyPressed { text: held.clone() });
    }
    window.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text: key });
    for held in press.iter().rev() {
        window.dispatch_event(WindowEvent::KeyReleased { text: held.clone() });
    }
}

fn set_text(menu: &MainMenu<'_>, property: &str, value: SharedString) {
    match property {
        "file" => menu.set_file(value),
        "new-service" => menu.set_new_service(value),
        "open-service" => menu.set_open_service(value),
        "recent-services" => menu.set_recent_services(value),
        "save-service" => menu.set_save_service(value),
        "save-service-as" => menu.set_save_service_as(value),
        "print-service" => menu.set_print_service(value),
        "export" => menu.set_export(value),
        "service-properties" => menu.set_service_properties(value),
        "import" => menu.set_import(value),
        "import-song" => menu.set_import_song(value),
        "import-pack" => menu.set_import_pack(value),
        "import-bible" => menu.set_import_bible(value),
        "get-bible" => menu.set_get_bible(value),
        "library-group" => menu.set_library_group(value),
        "library-open" => menu.set_library_open(value),
        "library-new" => menu.set_library_new(value),
        "recent-libraries" => menu.set_recent_libraries(value),
        "show-library-folder" => menu.set_show_library_folder(value),
        "bible-group" => menu.set_bible_group(value),
        "service-group" => menu.set_service_group(value),
        "songs-group" => menu.set_songs_group(value),
        "format-chordpro" => menu.set_format_chordpro(value),
        "format-easyworship" => menu.set_format_easyworship(value),
        "format-opal" => menu.set_format_opal(value),
        "format-openlp" => menu.set_format_openlp(value),
        "format-opendocument" => menu.set_format_opendocument(value),
        "format-openlyrics" => menu.set_format_openlyrics(value),
        "format-opensong" => menu.set_format_opensong(value),
        "format-powerpoint" => menu.set_format_powerpoint(value),
        "format-songselect" => menu.set_format_songselect(value),
        "format-songshowplus" => menu.set_format_songshowplus(value),
        "starter-styles" => menu.set_starter_styles(value),
        "starter-themes" => menu.set_starter_themes(value),
        "cut" => menu.set_cut(value),
        "copy" => menu.set_copy(value),
        "paste" => menu.set_paste(value),
        "select-all" => menu.set_select_all(value),
        "edit-item" => menu.set_edit_item(value),
        "duplicate-item" => menu.set_duplicate_item(value),
        "delete-item" => menu.set_delete_item(value),
        "panels" => menu.set_panels(value),
        "show-times" => menu.set_show_times(value),
        "identify" => menu.set_identify(value),
        "manage-bibles" => menu.set_manage_bibles(value),
        "shared-values" => menu.set_shared_values(value),
        "crash-reports" => menu.set_crash_reports(value),
        "quit" => menu.set_quit(value),
        "edit" => menu.set_edit(value),
        "undo" => menu.set_undo(value),
        "redo" => menu.set_redo(value),
        "search" => menu.set_search(value),
        "view" => menu.set_view(value),
        "layout" => menu.set_layout(value),
        "layout-save-as" => menu.set_layout_save_as(value),
        "layout-rename" => menu.set_layout_rename(value),
        "layout-delete" => menu.set_layout_delete(value),
        "layout-reset" => menu.set_layout_reset(value),
        "display-output" => menu.set_display_output(value),
        "lock-panels" => menu.set_lock_panels(value),
        "keep-pointer-off" => menu.set_keep_pointer_off(value),
        "window" => menu.set_window(value),
        "minimise" => menu.set_minimise(value),
        "full-screen" => menu.set_full_screen(value),
        "bring-to-front" => menu.set_bring_to_front(value),
        "tools" => menu.set_tools(value),
        "alerts" => menu.set_alerts(value),
        "tidy" => menu.set_tidy(value),
        "ccli-report" => menu.set_ccli_report(value),
        "rescan" => menu.set_rescan(value),
        "compare-libraries" => menu.set_compare_libraries(value),
        "song-list" => menu.set_song_list(value),
        "setup" => menu.set_setup(value),
        "shortcuts" => menu.set_shortcuts(value),
        "configure" => menu.set_configure(value),
        "help" => menu.set_help(value),
        "user-guide" => menu.set_user_guide(value),
        "check-updates" => menu.set_check_updates(value),
        "about" => menu.set_about(value),
        _ => debug_assert!(false, "no MainMenu property {property}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_word_exists() {
        let text = crate::text::localiser();
        for (_, id) in TEXTS {
            assert!(text.has(id), "{id} has no message");
        }
    }

    #[test]
    fn every_command_entry_names_a_command_with_valid_arguments() {
        for (_, id, args) in COMMANDS {
            assert!(registry().get(id).is_some(), "no command {id}");
            if !args.is_empty() {
                serde_json::from_str::<Value>(args).unwrap();
            }
        }
    }
}
