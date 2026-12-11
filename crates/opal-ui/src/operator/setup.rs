//! The first-run setup: a welcome, the library (a new one, one already in
//! use, or OpenLP's imported into a new one), what each screen is
//! for, the default theme and Bible, a few preferences, and a summary with
//! the offer of a tour. Each step runs the ordinary commands
//! (`library.create`, `library.open`, `library.import`,
//! `output.set_screen_role`, `library.set_default_theme`,
//! `settings.set_bible_choice`, `settings.set_appearance`…), and
//! `settings.finish_setup` records that it is done. Tools › Run First-Time
//! Setup… opens it again.

use std::path::{Path, PathBuf};

use opal_api::{
    AddBundledBibles, AddMedia, AddStarterThemes, Appearance, Command, CreateLibrary, Event,
    FinishSetup, GetLibraryState, GetSettings, ImportFiles, ListBibles, ListOutputs, OpenLibrary,
    SetAppearance, SetBibleChoice, SetCcliLicence, SetDefaultTheme, SetGeneral, SetLogo, SetReopen,
    StartTour, Tour,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Operator, spawn, strings};
use crate::{ScreensModel, SetupModel, SetupSummary, pickers};

/// The steps, in order.
const STEPS: [&str; 6] = [
    "setup-step-welcome",
    "setup-step-library",
    "setup-step-screens",
    "setup-step-theme",
    "setup-step-preferences",
    "setup-step-ready",
];
const LIBRARY: i32 = 1;
const SCREENS: i32 = 2;
const THEME: i32 = 3;
const PREFERENCES: i32 = 4;
const READY: i32 = 5;

/// The library choices.
const NEW: i32 = 0;
const OPEN: i32 = 1;
const OPENLP: i32 = 2;

/// What the setup holds while it is open, beyond what the dialog shows.
#[derive(Default)]
pub(super) struct SetupView {
    /// The library open when a step was last applied, by folder.
    library: Option<String>,
    /// The folders chosen.
    new_folder: Option<PathBuf>,
    open_folder: Option<PathBuf>,
    openlp_folder: Option<PathBuf>,
    /// The themes offered (id, title), in the order shown; those not yet in
    /// the library are Opal's starters, added on Next.
    themes: Vec<(String, String)>,
    /// The Bibles offered, by id.
    bibles: Vec<String>,
    /// The second Bible chosen before, kept as it is.
    second_bible: Option<String>,
    /// The logo picture chosen, and its name.
    logo: Option<(PathBuf, String)>,
    /// What an OpenLP import says once done (or while it runs).
    import_status: Option<String>,
}

impl Operator {
    pub(super) fn set_setup_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<SetupModel<'_>>();
        model.set_dialog_label(t("setup-dialog"));
        model.set_app_name(t("setup-app"));
        model.set_steps(strings(STEPS.iter().map(|id| self.text.text(id)).collect()));
        model.set_welcome_heading(t("setup-heading"));
        // The first slide of the sample song every preview shows.
        let first = crate::text::sample_slides(&self.text)
            .into_iter()
            .next()
            .unwrap_or_default();
        model.set_sample_lines(strings(first.lines().map(str::to_owned).collect()));
        model.set_sample_credit(t("setup-sample-credit"));
        model.set_library_heading(t("setup-library-heading"));
        model.set_library_intro(t("setup-library-intro"));
        model.set_library_titles(strings(vec![
            self.text.text("setup-library-new"),
            self.text.text("setup-library-open-choice"),
            self.text.text("setup-library-openlp"),
        ]));
        model.set_library_details(strings(vec![
            String::new(),
            String::new(),
            self.text.text("setup-library-openlp-detail"),
        ]));
        model.set_found_text(t("setup-openlp-found"));
        model.set_new_folder_label(t("setup-new-folder"));
        model.set_open_folder_label(t("setup-open-folder"));
        model.set_openlp_folder_label(t("setup-openlp-folder"));
        model.set_no_folder_text(t("setup-no-folder"));
        model.set_choose_text(t("setup-choose"));
        model.set_screens_heading(t("setup-screens-heading"));
        model.set_screens_hint(t("setup-screens-hint"));
        model.set_identify_text(t("live-identify"));
        model.set_theme_heading(t("setup-theme-heading"));
        model.set_theme_label(t("setup-theme-label"));
        model.set_starters_text(t("setup-starters"));
        model.set_bible_label(t("setup-bible-label"));
        model.set_no_bibles_text(t("setup-no-bibles"));
        model.set_get_bible_text(t("setup-get-bible"));
        model.set_preferences_heading(t("setup-preferences-heading"));
        model.set_appearance_label(t("setup-appearance"));
        model.set_appearances(strings(vec![
            self.text.text("settings-appearance-system"),
            self.text.text("settings-appearance-light"),
            self.text.text("settings-appearance-dark"),
        ]));
        model.set_licence_label(t("setup-licence"));
        model.set_optional_text(t("setup-optional"));
        model.set_logo_label(t("setup-logo"));
        model.set_logo_hint(t("setup-logo-hint"));
        model.set_no_logo_text(t("setup-no-logo"));
        model.set_updates_text(t("setup-updates"));
        model.set_reopen_text(t("setup-reopen"));
        model.set_remote_text(t("setup-remote"));
        model.set_remote_hint(t("setup-remote-hint"));
        model.set_ready_heading(t("setup-ready-heading"));
        model.set_change_text(t("setup-change"));
        model.set_tour_text(t("setup-tour"));
        model.set_later_text(t("setup-later"));
        model.set_back_text(t("setup-back"));
        model.set_next_text(t("setup-next"));
        model.set_start_text(t("setup-start"));
        model.set_finish_text(t("setup-finish"));
        model.set_start_tour_text(t("setup-start-tour"));
    }

    pub(super) fn connect_setup(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<SetupModel<'_>>();
        {
            let with = with.clone();
            model.on_choose_folder(move |which| {
                opal_crash::guard(|| with(&|o| o.setup_choose_folder(which)));
            });
        }
        {
            let with = with.clone();
            model.on_identify(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::IdentifyScreens {}.into())));
            });
        }
        {
            let with = with.clone();
            model.on_starters_toggled(move || {
                opal_crash::guard(|| with(&Operator::show_setup_themes_kept));
            });
        }
        {
            let with = with.clone();
            model.on_get_bible(move || opal_crash::guard(|| with(&Operator::open_get_bible)));
        }
        {
            let with = with.clone();
            model.on_choose_logo(move || opal_crash::guard(|| with(&Operator::setup_choose_logo)));
        }
        {
            let with = with.clone();
            model.on_next(move || opal_crash::guard(|| with(&Operator::setup_next)));
        }
        {
            let with = with.clone();
            model.on_finish(move || opal_crash::guard(|| with(&|o| o.end_setup(true))));
        }
        {
            let with = with.clone();
            model.on_skip(move || opal_crash::guard(|| with(&|o| o.end_setup(false))));
        }
    }

    /// Opens the setup when this computer hasn't been set up: no setup
    /// done, and no library remembered from before setup existed.
    pub fn offer_setup(&self) {
        let operator = self.rc();
        spawn(async move {
            let Ok(settings) = operator.core.ask(GetSettings {}).await else {
                return;
            };
            if !settings.setup_done && settings.last_library.is_none() {
                operator.open_setup();
            }
        });
    }

    /// Opens the setup at its first step, filled in from how things are.
    /// Whether first-time setup is showing. It is modal: menus, shortcuts
    /// and the palette wait until it closes.
    pub(super) fn setup_showing(&self) -> bool {
        self.window.global::<SetupModel<'_>>().get_open()
    }

    /// Closes what could sit over or beside setup: the palette, a tour and
    /// the dialogs that don't ask anything.
    fn close_for_setup(&self) {
        if self.touring() {
            self.close_tour(false);
        }
        self.window
            .global::<crate::PaletteModel<'_>>()
            .set_open(false);
        self.window
            .global::<crate::AlertsModel<'_>>()
            .set_open(false);
        self.window
            .global::<crate::AboutModel<'_>>()
            .set_open(false);
        self.window
            .global::<crate::ShortcutsModel<'_>>()
            .set_open(false);
        self.window
            .global::<crate::PrintModel<'_>>()
            .set_open(false);
        self.window
            .global::<crate::MediaPickerModel<'_>>()
            .set_open(false);
    }

    pub(super) fn open_setup(&self) {
        self.close_for_setup();
        let model = self.window.global::<SetupModel<'_>>();
        model.set_step(0);
        model.set_problem(SharedString::new());
        model.set_busy(false);
        model.set_add_starters(true);
        model.set_tour(true);
        model.set_logo_name(SharedString::new());
        let openlp = opal_dirs::openlp_data_dir();
        model.set_openlp_found(openlp.is_some());
        *self.setup.borrow_mut() = SetupView {
            new_folder: default_library_folder(&self.text.text("setup-library-name")),
            openlp_folder: openlp,
            ..SetupView::default()
        };
        model.set_open(true);
        // In front of the editor and every other window of Opal's.
        crate::wgpu_bridge::raise(self.window.window());
        let operator = self.rc();
        spawn(async move {
            let library = operator.core.ask(GetLibraryState {}).await.ok();
            let settings = operator.core.ask(GetSettings {}).await.ok();
            let model = operator.window.global::<SetupModel<'_>>();
            let open = library.and_then(|state| state.library);
            // A library already open is the one to keep; OpenLP's data
            // found, and none open, is the likely choice.
            let choice = if open.is_some() {
                OPEN
            } else if operator.setup.borrow().openlp_folder.is_some() {
                OPENLP
            } else {
                NEW
            };
            model.set_library_choice(choice);
            {
                let mut view = operator.setup.borrow_mut();
                view.library = open.as_ref().map(|library| library.root.clone());
                view.open_folder = open.as_ref().map(|library| PathBuf::from(&library.root));
            }
            if let Some(settings) = settings {
                model.set_licence(settings.ccli_licence.clone().unwrap_or_default().into());
                model.set_appearance_index(match settings.appearance {
                    Appearance::System => 0,
                    Appearance::Light => 1,
                    Appearance::Dark => 2,
                });
                model.set_check_updates(settings.general.check_for_updates);
                model.set_reopen(!settings.start_empty);
                model.set_remote(settings.remote_control);
                model.set_logo_name(
                    settings
                        .logo_name
                        .clone()
                        .or_else(|| {
                            settings
                                .logo
                                .as_deref()
                                .and_then(|logo| Path::new(logo).file_name())
                                .map(|name| name.to_string_lossy().into_owned())
                        })
                        .unwrap_or_default()
                        .into(),
                );
            }
            operator.show_setup_folders();
            if let Ok(outputs) = operator.core.ask(ListOutputs {}).await {
                operator.show_screens(&outputs);
            }
        });
    }

    /// Shows step `step`, with what the steps before it show, for
    /// screenshots. Nothing is applied.
    pub(super) fn dev_setup_step(&self, step: i32) {
        let operator = self.rc();
        // After `open_setup` has filled the dialog in.
        slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
            opal_crash::guard(|| {
                let operator = operator.clone();
                spawn(async move {
                    if step >= THEME {
                        operator.refresh_setup_choices().await;
                    }
                    if step >= READY {
                        operator.show_setup_summary();
                    }
                    operator.window.global::<SetupModel<'_>>().set_step(step);
                });
            });
        });
    }

    /// Shows the folders chosen.
    fn show_setup_folders(&self) {
        let model = self.window.global::<SetupModel<'_>>();
        let view = self.setup.borrow();
        let shown = |folder: &Option<PathBuf>| -> SharedString {
            folder
                .as_ref()
                .map_or_default(|path| shorten_home(path))
                .into()
        };
        model.set_new_folder(shown(&view.new_folder));
        model.set_open_folder(shown(&view.open_folder));
        model.set_openlp_folder(shown(&view.openlp_folder));
    }

    /// Asks for a folder: where the new library goes (0), the library to
    /// open (1) or OpenLP's data (2).
    fn setup_choose_folder(&self, which: i32) {
        let operator = self.rc();
        spawn(async move {
            let title = operator.text.text(match which {
                0 => "setup-choose-new",
                1 => "setup-choose-open",
                _ => "setup-import-title",
            });
            let Some(folder) = pickers::folder(&operator.window, &title).await else {
                return;
            };
            {
                let mut view = operator.setup.borrow_mut();
                match which {
                    0 => view.new_folder = Some(folder),
                    1 => view.open_folder = Some(folder),
                    _ => view.openlp_folder = Some(folder),
                }
            }
            operator
                .window
                .global::<SetupModel<'_>>()
                .set_problem(SharedString::new());
            operator.show_setup_folders();
        });
    }

    /// Asks for a picture for the logo; it is added to the library's media
    /// and set when the step is applied.
    fn setup_choose_logo(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let Some(file) = pickers::open_file(
                &operator.window,
                &text.text("setup-logo-title"),
                &text.text("setup-logo-kind"),
                &["png", "jpg", "jpeg"],
            )
            .await
            else {
                return;
            };
            let name = file
                .file_stem()
                .map_or_default(|name| name.to_string_lossy().into_owned());
            operator
                .window
                .global::<SetupModel<'_>>()
                .set_logo_name(name.as_str().into());
            operator.setup.borrow_mut().logo = Some((file, name));
        });
    }

    /// Applies the step shown, then moves on to the next.
    fn setup_next(&self) {
        let model = self.window.global::<SetupModel<'_>>();
        let step = model.get_step();
        model.set_problem(SharedString::new());
        let operator = self.rc();
        spawn(async move {
            let model = operator.window.global::<SetupModel<'_>>();
            model.set_busy(true);
            let applied = match step {
                LIBRARY => operator.apply_setup_library().await,
                THEME => operator.apply_setup_theme().await,
                PREFERENCES => operator.apply_setup_preferences().await,
                _ => Ok(()),
            };
            model.set_busy(false);
            match applied {
                Ok(()) => {
                    let next = step + 1;
                    if next == THEME {
                        operator.refresh_setup_choices().await;
                    }
                    if next == READY {
                        operator.show_setup_summary();
                    }
                    model.set_step(next);
                }
                Err(problem) => model.set_problem(problem.into()),
            }
        });
    }

    /// Makes, opens or imports the library chosen.
    async fn apply_setup_library(&self) -> Result<(), String> {
        let model = self.window.global::<SetupModel<'_>>();
        let choice = model.get_library_choice();
        let (open, new_folder, open_folder, openlp) = {
            let view = self.setup.borrow();
            (
                view.library.clone(),
                view.new_folder.clone(),
                view.open_folder.clone(),
                view.openlp_folder.clone(),
            )
        };
        let need = || self.text.text("setup-need-folder");
        let problem = |error: &opal_api::ApiError| crate::text::error(&self.text, error);
        if choice == OPEN {
            let folder = open_folder.ok_or_else(need)?;
            let path = folder.to_string_lossy().into_owned();
            if open.as_deref() != Some(path.as_str()) {
                self.core
                    .dispatch(OpenLibrary { path: path.clone() })
                    .await
                    .map_err(|error| problem(&error))?;
                self.setup.borrow_mut().library = Some(path);
            }
        } else {
            let folder = new_folder.ok_or_else(need)?;
            let openlp = if choice == OPENLP {
                Some(openlp.ok_or_else(need)?)
            } else {
                None
            };
            let path = folder.to_string_lossy().into_owned();
            // Going back and on again keeps the library just made.
            if open.as_deref() != Some(path.as_str()) {
                let name = folder
                    .file_name()
                    .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
                self.core
                    .dispatch(CreateLibrary {
                        path: path.clone(),
                        name,
                    })
                    .await
                    .map_err(|error| problem(&error))?;
                // A new library starts with the Bibles that come with
                // Opal.
                self.core
                    .dispatch(AddBundledBibles { bible: None })
                    .await
                    .map_err(|error| problem(&error))?;
                self.setup.borrow_mut().library = Some(path);
                if let Some(openlp) = openlp {
                    self.setup_import(&openlp);
                }
            }
        }
        Ok(())
    }

    /// Brings OpenLP's songs, slides, themes, Bibles, files and services
    /// into the library, while the setup goes on.
    fn setup_import(&self, folder: &Path) {
        let text = &self.text;
        self.setup.borrow_mut().import_status = Some(text.text("setup-importing"));
        let operator = self.rc();
        let path = folder.to_string_lossy().into_owned();
        spawn(async move {
            let text = &operator.text;
            let imported = operator
                .core
                .dispatch(ImportFiles { path, format: None })
                .await;
            let status = match imported {
                Ok(receipt) => receipt
                    .events
                    .iter()
                    .find_map(|event| match event {
                        Event::LibraryImported {
                            added,
                            skipped,
                            not_imported,
                            ..
                        } => Some(
                            crate::text::import_summary(text, added, skipped, not_imported, 0).0,
                        ),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        let added = receipt
                            .events
                            .iter()
                            .filter(|event| matches!(event, Event::LibraryItemAdded { .. }))
                            .count();
                        text.text_with("setup-imported", &[("count", &added.to_string())])
                    }),
                Err(error) => crate::text::error(text, &error),
            };
            operator.setup.borrow_mut().import_status = Some(status);
            let model = operator.window.global::<SetupModel<'_>>();
            if model.get_open() {
                // The themes and Bibles it brought can be chosen.
                if model.get_step() == THEME {
                    operator.refresh_setup_choices().await;
                }
                if model.get_step() == READY {
                    operator.show_setup_summary();
                }
            }
        });
    }

    /// Fills the theme and Bible choices from the library.
    async fn refresh_setup_choices(&self) {
        let mut themes = self.theme_items().await;
        let library = self.core.ask(GetLibraryState {}).await.ok();
        let default = library
            .and_then(|state| state.library)
            .and_then(|library| library.default_theme);
        let bibles = self
            .core
            .ask(ListBibles {})
            .await
            .map_or_default(|list| list.bibles);
        let choice = self
            .core
            .ask(GetSettings {})
            .await
            .map_or_default(|settings| *settings.bible_choice);
        let starters: Vec<(String, String)> = opal_model::theme::starters()
            .into_iter()
            .map(|theme| (theme.id.to_string(), theme.title))
            .filter(|(id, _)| !themes.iter().any(|(theme, _)| theme == id))
            .collect();
        let model = self.window.global::<SetupModel<'_>>();
        model.set_starters_missing(!starters.is_empty());
        // The theme chosen stays chosen, if it is still offered.
        let chosen = {
            let view = self.setup.borrow();
            usize::try_from(model.get_theme_index())
                .ok()
                .and_then(|i| view.themes.get(i))
                .map(|(id, _)| id.clone())
        };
        let starters_shown = model.get_add_starters();
        if starters_shown {
            themes.extend(starters.iter().cloned());
        }
        let wanted = chosen.or(default).or_else(|| {
            starters_shown.then(|| opal_model::theme::default_starter().id.to_string())
        });
        let index = wanted
            .and_then(|id| themes.iter().position(|(theme, _)| *theme == id))
            .unwrap_or(0);
        model.set_themes(strings(
            themes.iter().map(|(_, title)| title.clone()).collect(),
        ));
        model.set_theme_index(i32::try_from(index).unwrap_or(0));
        let bible_index = choice
            .bible
            .as_ref()
            .and_then(|id| bibles.iter().position(|bible| bible.id == *id))
            .unwrap_or(0);
        model.set_bibles(strings(
            bibles.iter().map(|bible| bible.name.clone()).collect(),
        ));
        model.set_bible_index(i32::try_from(bible_index).unwrap_or(0));
        let mut view = self.setup.borrow_mut();
        view.themes = themes;
        view.bibles = bibles.into_iter().map(|bible| bible.id).collect();
        view.second_bible = choice.second_bible;
    }

    /// The starter themes were offered or taken away: the list follows.
    fn show_setup_themes_kept(&self) {
        let operator = self.rc();
        spawn(async move { operator.refresh_setup_choices().await });
    }

    /// Adds the starter themes when asked, and sets the default theme and
    /// the Bible.
    async fn apply_setup_theme(&self) -> Result<(), String> {
        let model = self.window.global::<SetupModel<'_>>();
        let problem = |error: &opal_api::ApiError| crate::text::error(&self.text, error);
        let (theme, bible, second) = {
            let view = self.setup.borrow();
            (
                usize::try_from(model.get_theme_index())
                    .ok()
                    .and_then(|i| view.themes.get(i))
                    .map(|(id, _)| id.clone()),
                usize::try_from(model.get_bible_index())
                    .ok()
                    .and_then(|i| view.bibles.get(i))
                    .cloned(),
                view.second_bible.clone(),
            )
        };
        if model.get_starters_missing() && model.get_add_starters() {
            self.core
                .dispatch(AddStarterThemes {})
                .await
                .map_err(|error| problem(&error))?;
        }
        if model.get_add_starters() {
            self.core
                .dispatch(opal_api::AddStarterStyles {})
                .await
                .map_err(|error| problem(&error))?;
        }
        if let Some(theme) = theme {
            self.core
                .dispatch(SetDefaultTheme { theme: Some(theme) })
                .await
                .map_err(|error| problem(&error))?;
        }
        if bible.is_some() {
            self.core
                .dispatch(SetBibleChoice {
                    bible,
                    second_bible: second,
                })
                .await
                .map_err(|error| problem(&error))?;
        }
        Ok(())
    }

    /// Applies the preferences: appearance, CCLI licence, logo, update
    /// checks, what opens at start and remote control.
    async fn apply_setup_preferences(&self) -> Result<(), String> {
        let model = self.window.global::<SetupModel<'_>>();
        let problem = |error: &opal_api::ApiError| crate::text::error(&self.text, error);
        let settings = self
            .core
            .ask(GetSettings {})
            .await
            .map_err(|error| problem(&error))?;
        let appearance = match model.get_appearance_index() {
            1 => Appearance::Light,
            2 => Appearance::Dark,
            _ => Appearance::System,
        };
        let licence = model.get_licence().trim().to_owned();
        let licence = (!licence.is_empty()).then_some(licence);
        let mut commands: Vec<Command> = Vec::new();
        if appearance != settings.appearance {
            commands.push(SetAppearance { appearance }.into());
        }
        if licence != settings.ccli_licence {
            commands.push(SetCcliLicence { licence }.into());
        }
        let check = model.get_check_updates();
        if check != settings.general.check_for_updates {
            commands.push(
                SetGeneral {
                    recent_services: None,
                    search_as_you_type: None,
                    confirm_quit: None,
                    check_for_updates: Some(check),
                    check_plugin_updates: None,
                    developer_mode: None,
                    message_seconds: None,
                    window_backdrop: None,
                }
                .into(),
            );
        }
        let reopen = model.get_reopen();
        if reopen == settings.start_empty {
            commands.push(SetReopen { reopen }.into());
        }
        let remote = model.get_remote();
        if remote != settings.remote_control {
            commands.push(opal_api::SetRemoteControl { enabled: remote }.into());
        }
        for command in commands {
            self.core
                .dispatch(command)
                .await
                .map_err(|error| problem(&error))?;
        }
        // The logo joins the library's media, then is set from there.
        let logo = self.setup.borrow_mut().logo.take();
        if let Some((file, name)) = logo {
            let path = file.to_string_lossy().into_owned();
            self.core
                .dispatch(AddMedia {
                    paths: vec![path.clone()],
                })
                .await
                .map_err(|error| problem(&error))?;
            self.core
                .dispatch(SetLogo {
                    path: Some(path),
                    name: Some(name),
                })
                .await
                .map_err(|error| problem(&error))?;
        }
        Ok(())
    }

    /// The last step's summary of what was chosen.
    fn show_setup_summary(&self) {
        let text = &self.text;
        let model = self.window.global::<SetupModel<'_>>();
        let view = self.setup.borrow();
        let library = match &view.library {
            Some(folder) => {
                let name = Path::new(folder)
                    .file_name()
                    .map_or_else(|| folder.clone(), |n| n.to_string_lossy().into_owned());
                match &view.import_status {
                    Some(status) => format!("{name}. {status}"),
                    None => name,
                }
            }
            None => text.text("setup-library-none"),
        };
        let screens_model = self.window.global::<ScreensModel<'_>>();
        let roles = screens_model.get_roles();
        let screens: Vec<String> = screens_model
            .get_cards()
            .iter()
            .filter(|card| card.role > 0)
            .map(|card| {
                let role = usize::try_from(card.role)
                    .ok()
                    .and_then(|i| roles.row_data(i))
                    .unwrap_or_default();
                format!("{role}: {}", card.name)
            })
            .collect();
        let pick = |items: &ModelRc<SharedString>, index: i32| -> String {
            usize::try_from(index)
                .ok()
                .and_then(|i| items.row_data(i))
                .map_or_else(|| text.text("setup-summary-none"), |s| s.to_string())
        };
        let licence = model.get_licence().trim().to_owned();
        let rows = vec![
            SetupSummary {
                label: text.text("setup-summary-library").into(),
                value: library.into(),
                step: LIBRARY,
            },
            SetupSummary {
                label: text.text("setup-summary-screens").into(),
                value: if screens.is_empty() {
                    text.text("setup-screens-none")
                } else {
                    screens.join(", ")
                }
                .into(),
                step: SCREENS,
            },
            SetupSummary {
                label: text.text("setup-summary-theme").into(),
                value: pick(&model.get_themes(), model.get_theme_index()).into(),
                step: THEME,
            },
            SetupSummary {
                label: text.text("setup-summary-bible").into(),
                value: pick(&model.get_bibles(), model.get_bible_index()).into(),
                step: THEME,
            },
            SetupSummary {
                label: text.text("setup-summary-licence").into(),
                value: if licence.is_empty() {
                    text.text("setup-licence-none")
                } else {
                    licence
                }
                .into(),
                step: PREFERENCES,
            },
        ];
        model.set_summary(ModelRc::new(VecModel::from(rows)));
    }

    /// Follows events while the setup is open.
    pub(super) fn setup_event(&self, event: &Event) {
        let model = self.window.global::<SetupModel<'_>>();
        if !model.get_open() {
            return;
        }
        match event {
            Event::OutputSettingsChanged { .. }
            | Event::OutputMonitorChanged { .. }
            | Event::OutputRemoved { .. } => {
                let operator = self.rc();
                spawn(async move {
                    if let Ok(outputs) = operator.core.ask(ListOutputs {}).await {
                        operator.show_screens(&outputs);
                    }
                });
            }
            // A Bible fetched from the theme step can be chosen at once.
            Event::BibleAdded { .. } if model.get_step() == THEME => {
                let operator = self.rc();
                spawn(async move { operator.refresh_setup_choices().await });
            }
            _ => {}
        }
    }

    /// Closes the setup and remembers that it was done; finishing with the
    /// tour ticked starts it.
    fn end_setup(&self, finished: bool) {
        let model = self.window.global::<SetupModel<'_>>();
        let tour = finished && model.get_tour();
        model.set_open(false);
        let operator = self.rc();
        spawn(async move {
            if let Err(error) = operator.core.dispatch(FinishSetup {}).await {
                operator.show_error(&error);
            }
            if tour {
                operator.dispatch(
                    StartTour {
                        tour: Tour::MainWindow,
                    }
                    .into(),
                );
            }
        });
    }
}

/// `~/Documents/Opal Library`, or the first such folder (`Opal Library 2`…)
/// that doesn't exist yet.
fn default_library_folder(name: &str) -> Option<PathBuf> {
    let documents = opal_dirs::documents_dir()?;
    let mut folder = documents.join(name);
    let mut number = 2;
    while folder.exists() && number < 100 {
        folder = documents.join(format!("{name} {number}"));
        number += 1;
    }
    Some(folder)
}

/// A path as people read it: the home folder as `~` (not on Windows,
/// where `~` means nothing).
fn shorten_home(path: &Path) -> String {
    let home = directories_home().filter(|_| !cfg!(windows));
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.to_string_lossy()),
        None => path.to_string_lossy().into_owned(),
    }
}

fn directories_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
