//! Opal Presenter › Settings…: the settings Opal has, in one
//! dialog. It shows a draft; OK runs a command for each setting that
//! changed (`settings.*`, `output.set_safe_area`, `library.set_*_theme`),
//! and Cancel forgets the draft. Opal Presenter › About is here too.
//!
//! The Songs page has the theme level: whose theme wins
//! (`settings.set_theme_level`); whether song words show in capitals and
//! whether saving a song updates the open service (`settings.set_defaults`);
//! and the section colours: a colour for each type of section
//! (`settings.set_section_colours`).

use opal_api::{
    Command, EndOfItem, GetLibraryState, GetSettings, ItemDefaults, LiveBehaviour, PresentationApp,
    ServiceDay, SetBibleTheme, SetCcliLicence, SetDefaultTheme, SetDefaults, SetLogo, SetObs,
    SetObsTextSource, SetOutputSafeArea, SetReopen, SetSectionColours,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::editor::SECTION_TYPES;
use super::sections;
use super::{Operator, spawn, strings};
use crate::{AboutModel, LiveModel, SettingsModel};

/// What a Settings reset button puts back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsReset {
    /// Every setting in the dialog.
    All,
    /// The song footer template.
    Footer,
    /// The Bible footer template.
    BibleFooter,
    /// The Bible reference template.
    BibleReference,
    /// The section type colours.
    SectionColours,
    /// The language model's instructions.
    Instructions,
}

impl SettingsReset {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "all" => Self::All,
            "footer" => Self::Footer,
            "bible-footer" => Self::BibleFooter,
            "bible-reference" => Self::BibleReference,
            "section-colours" => Self::SectionColours,
            "lm-instructions" => Self::Instructions,
            _ => return None,
        })
    }
}

/// The settings as the dialog opened with them, to tell what changed.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a check box in the dialog"
)]
pub(super) struct Draft {
    reopen: bool,
    /// 0 follows the computer, 1 light, 2 dark.
    appearance: i32,
    logo: String,
    logo_name: String,
    /// 0 stretch, 1 cover, 2 contain.
    logo_fit: i32,
    logo_background: String,
    licence: String,
    safe: [i32; 4],
    advance: String,
    countdown_minutes: i32,
    /// What new services are called: the pattern, the usual day (Monday
    /// first, then today) and the usual time.
    service_name: String,
    service_day: i32,
    service_time: String,
    /// The folder services are saved in to begin with; empty for
    /// Documents.
    service_folder: String,
    /// The transition between items: its place in the picker (0 for the
    /// theme's own) and its length in seconds (empty for the default).
    item_transition: i32,
    item_transition_seconds: String,
    song_theme: i32,
    /// 0 item, 1 service, 2 global.
    theme_level: i32,
    /// 0 English, 1 German, 2 neo-Latin.
    chord_notation: i32,
    editor_chords: bool,
    /// Song words in capitals on screen.
    song_capitals: bool,
    /// Saving a song updates the open service.
    update_service: bool,
    /// A title slide before each song's words.
    song_cover: bool,
    /// The footer template as the field shows it: Opal's standard one
    /// written out when nothing else is chosen.
    footer: String,
    bible_footer: String,
    bible_reference: String,
    bible_theme: i32,
    verse_numbers: bool,
    /// The layout style, in `VerseLayout::ALL`'s order.
    verse_layout: i32,
    /// 0 none, 1 round, 2 square, 3 curly.
    verse_brackets: i32,
    new_chapters_only: bool,
    /// 0 the Bible's own, 1 the application's language, 2 English.
    book_names: i32,
    /// Verse, range, list and end separators, as typed.
    separators: [String; 4],
    sound: i32,
    preview_sound: i32,
    obs_address: String,
    obs_source: String,
    /// OBS's scene for each moment, in `OBS_MOMENTS`' order.
    obs_scenes: [String; 6],
    /// How Preview and Live behave.
    live: LiveBehaviour,
    /// How Opal’s own windows behave.
    general: opal_api::GeneralSettings,
    /// Spell checking is on, and its language: 0 for the computer's own,
    /// else the language's place in the dialog's list, after that.
    spelling: bool,
    spelling_language: i32,
    /// How presentations are shown.
    presentations: opal_api::PresentationSettings,
    /// The optional language model, with its instructions as shown.
    language_model: opal_api::LanguageModelSettings,
}

/// The dialog's own state.
#[derive(Default)]
pub(super) struct SettingsView {
    /// What the dialog opened with.
    opened: Draft,
    /// The theme items offered, by their place in the lists after "none".
    themes: Vec<String>,
    /// Each section type's colour as `#rrggbb`: as the dialog opened, and
    /// in the draft.
    opened_colours: Vec<String>,
    colours: Vec<String>,
    /// The spelling languages offered after the computer's own, by tag.
    spelling_languages: Vec<String>,
}

/// A percentage of an edge, from a fraction.
fn percent(fraction: f64) -> i32 {
    // Insets are fractions from 0 to 0.4.
    #[allow(clippy::cast_possible_truncation)]
    let percent = (fraction * 100.0).round() as i32;
    percent.clamp(0, 40)
}

/// Seconds as typed ("8", "2.5"), or `None` for empty (waiting for the
/// operator), or an error for anything else.
fn seconds(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<f64>() {
        Ok(value) if (0.5..=3600.0).contains(&value) => Ok(Some(value)),
        _ => Err(()),
    }
}

/// The moments OBS can switch scenes for, in the order Settings lists them.
const OBS_MOMENTS: [opal_api::ObsMoment; 6] = [
    opal_api::ObsMoment::Song,
    opal_api::ObsMoment::Scripture,
    opal_api::ObsMoment::Slides,
    opal_api::ObsMoment::Media,
    opal_api::ObsMoment::Presentation,
    opal_api::ObsMoment::Blank,
];

/// The Libraries page of Settings, the last.
pub(super) const LIBRARIES_PAGE: i32 = 9;

impl Operator {
    /// The dialog's words, and its page list.
    pub(super) fn set_settings_texts(&self) {
        self.set_settings_words();
    }

    /// The page list: Opal's pages, then each added plugin's, indented
    /// under Integrations with OBS and Remote access.
    pub(super) fn show_settings_nav(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let mut names: Vec<String> = super::settings_search::PAGES
            .iter()
            .map(|key| self.text.text(key))
            .collect();
        names.extend(
            self.plugin_list()
                .plugins
                .into_iter()
                .map(|plugin| plugin.name),
        );
        model.set_pages(ModelRc::new(VecModel::from(
            names
                .iter()
                .map(|name| SharedString::from(name.as_str()))
                .collect::<Vec<_>>(),
        )));
        let order = super::settings_search::nav_order(&names);
        let mut position = vec![0; names.len()];
        for (at, (page, _)) in order.iter().enumerate() {
            position[*page] = i32::try_from(at).unwrap_or(0);
        }
        model.set_nav(ModelRc::new(VecModel::from(
            order
                .iter()
                .map(|(page, indent)| crate::SettingsNav {
                    page: i32::try_from(*page).unwrap_or(0),
                    indent: *indent,
                })
                .collect::<Vec<_>>(),
        )));
        model.set_nav_position(ModelRc::new(VecModel::from(position)));
        // A plugin removed while its page showed leaves the page.
        if usize::try_from(model.get_page()).is_ok_and(|page| page >= names.len()) {
            model.set_page(i32::try_from(super::settings_search::INTEGRATIONS_PAGE).unwrap_or(0));
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one line for each of the dialog's words"
    )]
    fn set_settings_words(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let list = |ids: &[&str]| -> ModelRc<SharedString> {
            ModelRc::new(VecModel::from(
                ids.iter().map(|id| t(id)).collect::<Vec<_>>(),
            ))
        };
        model.set_heading(t("settings-heading"));
        self.show_settings_nav();
        model.set_reset_text(t("settings-reset"));
        model.set_cancel_text(t("settings-cancel"));
        model.set_ok_text(t("settings-ok"));
        model.set_startup_heading(t("settings-startup"));
        model.set_reopen_text(t("settings-reopen"));
        model.set_working_heading(t("settings-working"));
        model.set_recent_services_label(t("settings-recent-services"));
        model.set_message_seconds_label(t("settings-message-seconds"));
        model.set_message_seconds_hint(t("settings-message-seconds-hint"));
        model.set_search_as_you_type_text(t("settings-search-as-you-type"));
        model.set_confirm_quit_text(t("settings-confirm-quit"));
        model.set_check_updates_text(t("settings-check-updates"));
        model.set_check_updates_hint(t("settings-check-updates-hint"));
        model.set_check_plugin_updates_text(t("settings-check-plugin-updates"));
        model.set_check_plugin_updates_hint(t("settings-check-plugin-updates-hint"));
        model.set_developer_mode_text(t("settings-developer-mode"));
        model.set_developer_mode_hint(t("settings-developer-mode-hint"));
        model.set_spelling_text(t("settings-spelling"));
        model.set_spelling_language_label(t("settings-spelling-language"));
        model.set_appearance_label(t("settings-appearance"));
        model.set_window_backdrop_text(t("settings-window-backdrop"));
        model.set_window_backdrop_hint(t("settings-window-backdrop-hint"));
        model.set_window_backdrop_available(crate::wgpu_bridge::system_backdrop());
        model.set_appearances(list(&[
            "settings-appearance-system",
            "settings-appearance-light",
            "settings-appearance-dark",
        ]));
        model.set_logo_heading(t("settings-logo"));
        model.set_logo_hint(t("settings-logo-hint"));
        model.set_logo_fit_label(t("settings-logo-fit"));
        model.set_logo_fits(list(&[
            "settings-logo-fit-stretch",
            "settings-logo-fit-cover",
            "settings-logo-fit-contain",
        ]));
        model.set_export_text(t("settings-export"));
        model.set_import_text(t("settings-import"));
        model.on_file_name(|path| {
            opal_crash::guard(|| {
                std::path::Path::new(path.as_str())
                    .file_name()
                    .map_or_else(
                        || path.to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    )
                    .into()
            })
        });
        model.set_logo_background_label(t("settings-logo-background"));
        model.set_choose_text(t("settings-choose"));
        model.set_remove_text(t("settings-remove"));
        model.set_no_logo_text(t("settings-no-logo"));
        model.set_ccli_heading(t("settings-ccli"));
        model.set_licence_label(t("settings-licence"));
        model.set_licence_hint(t("settings-licence-hint"));
        model.set_screen_heading(t("settings-screen"));
        model.set_identify_text(t("live-identify"));
        model.set_safe_heading(t("settings-safe"));
        model.set_safe_hint(t("settings-safe-hint"));
        model.set_edges(list(&[
            "settings-safe-top",
            "settings-safe-right",
            "settings-safe-bottom",
            "settings-safe-left",
        ]));
        model.set_slides_heading(t("settings-slides"));
        model.set_advance_label(t("settings-advance"));
        model.set_seconds_unit(t("settings-seconds-unit"));
        model.set_minutes_unit(t("settings-minutes-unit"));
        model.set_countdown_label(t("settings-countdown"));
        model.set_service_name_heading(t("settings-service-name-heading"));
        model.set_service_day_label(t("settings-service-day"));
        model.set_service_days(list(&[
            "settings-service-day-monday",
            "settings-service-day-tuesday",
            "settings-service-day-wednesday",
            "settings-service-day-thursday",
            "settings-service-day-friday",
            "settings-service-day-saturday",
            "settings-service-day-sunday",
            "settings-service-day-today",
        ]));
        model.set_service_at_text(t("settings-service-at"));
        model.set_service_folder_label(t("settings-service-folder"));
        model.set_choose_folder_text(t("settings-service-folder-choose"));
        model.set_item_transitions(super::service::transition_choices(
            &self.text,
            "service-panel-transition-own",
        ));
        model.set_item_transition_label(t("settings-item-transition"));
        model.set_transitions_heading(t("settings-transitions-heading"));
        model.set_service_name_label(t("settings-service-name"));
        model.set_service_name_hint(
            self.text
                .text_with(
                    "settings-service-name-hint",
                    &[(
                        "placeholders",
                        &opal_core::service_name::PLACEHOLDERS
                            .iter()
                            .map(|p| format!("{{{p}}}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    )],
                )
                .into(),
        );
        model.set_theme_heading(t("settings-theme"));
        model.set_song_theme_label(t("settings-song-theme"));
        model.set_theme_level_label(t("settings-theme-level"));
        model.set_theme_levels(list(&[
            "settings-theme-level-item",
            "settings-theme-level-service",
            "settings-theme-level-global",
        ]));
        model.set_theme_level_hints(list(&[
            "settings-theme-level-item-hint",
            "settings-theme-level-service-hint",
            "settings-theme-level-global-hint",
        ]));
        model.set_chords_heading(t("settings-chords"));
        model.set_chord_notation_label(t("settings-chord-notation"));
        model.set_chord_notations(list(&[
            "settings-chord-notation-english",
            "settings-chord-notation-german",
            "settings-chord-notation-neo-latin",
        ]));
        model.set_chord_notation_hint(t("settings-chord-notation-hint"));
        model.set_editor_chords_text(t("settings-editor-chords"));
        model.set_words_heading(t("settings-words"));
        model.set_song_capitals_text(t("settings-song-capitals"));
        model.set_update_service_text(t("settings-update-service"));
        model.set_song_cover_text(t("settings-song-cover"));
        model.set_song_cover_hint(t("settings-song-cover-hint"));
        model.set_footer_heading(t("settings-footer"));
        model.set_footer_hint(t("settings-footer-hint"));
        model.set_footer_label(t("settings-footer-label"));
        model.set_footer_standard(t(opal_model::theme::Footer::TEMPLATE_FLUENT));
        model.set_footer_example_label(t("settings-footer-example"));
        model.set_footer_reset_text(t("settings-footer-reset"));
        model.set_footer_fields(list(
            &opal_model::theme::Footer::FIELDS
                .iter()
                .map(|field| format!("settings-footer-field-{field}"))
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        ));
        model.set_footer_tokens(strings(
            opal_model::theme::Footer::FIELDS
                .iter()
                .map(|field| format!("{{{field}}}"))
                .collect(),
        ));
        model.set_bible_footer_standard(opal_model::theme::Footer::BIBLE_TEMPLATE.into());
        model.set_bible_reference_standard(
            opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE.into(),
        );
        model.set_reference_heading(t("settings-reference"));
        model.set_reference_label(t("settings-reference-label"));
        model.set_bible_footer_fields(strings(
            opal_model::theme::Footer::BIBLE_FIELDS
                .iter()
                .map(|field| self.text.text(&format!("settings-footer-field-{field}")))
                .collect(),
        ));
        model.set_bible_footer_tokens(strings(
            opal_model::theme::Footer::BIBLE_FIELDS
                .iter()
                .map(|field| format!("{{{field}}}"))
                .collect(),
        ));
        model.set_section_colours_heading(t("settings-section-colours"));
        model.set_restore_defaults_text(t("settings-restore-defaults"));
        model.set_colour_label(t("settings-colour"));
        model.set_colour_hint(t("settings-colour-hint"));
        model.set_bible_theme_label(t("settings-bible-theme"));
        model.set_verses_heading(t("settings-verses-heading"));
        model.set_manage_bibles_label(t("settings-manage-bibles-label"));
        model.set_manage_bibles_text(t("settings-manage-bibles"));
        model.set_new_chapters_text(t("settings-new-chapters"));
        model.set_references_heading(t("settings-references-heading"));
        model.set_book_names_label(t("settings-book-names"));
        model.set_book_name_choices(list(&[
            "settings-book-names-bible",
            "settings-book-names-application",
            "settings-book-names-english",
        ]));
        model.set_separators_hint(t("settings-separators-hint"));
        model.set_verse_separator_label(t("settings-verse-separator"));
        model.set_range_separator_label(t("settings-range-separator"));
        model.set_list_separator_label(t("settings-list-separator"));
        model.set_end_separator_label(t("settings-end-separator"));
        // The usual marks, spaced out to read as a list.
        let usual = |role: usize| -> SharedString {
            opal_core::scripture::DEFAULT_SEPARATORS[role]
                .replace('|', "  |  ")
                .into()
        };
        model.set_verse_separator_default(usual(0));
        model.set_range_separator_default(usual(1));
        model.set_list_separator_default(usual(2));
        model.set_end_separator_default(usual(3));
        model.set_verse_numbers_text(t("settings-verse-numbers"));
        model.set_verse_layout_label(t("bible-layout"));
        model.set_verse_layouts(list(&super::bible::LAYOUT_NAMES));
        model.set_verse_brackets_label(t("settings-verse-brackets"));
        model.set_bracket_styles(ModelRc::new(VecModel::from(
            ["16", "(16)", "[16]", "{16}"]
                .map(SharedString::from)
                .to_vec(),
        )));
        model.set_sound_heading(t("settings-sound"));
        model.set_sound_label(t("settings-sound-label"));
        model.set_preview_sound_label(t("settings-preview-sound-label"));
        model.set_presentations_heading(t("settings-presentations"));
        model.set_apps_label(t("settings-presentation-apps"));
        model.set_apps_hint(t("settings-presentation-apps-hint"));
        model.set_powerpoint_label(t("settings-powerpoint"));
        model.set_timings_text(t("settings-powerpoint-timings"));
        model.set_presenter_text(t("settings-powerpoint-presenter"));
        model.set_builds_text(t("settings-powerpoint-builds"));
        model.set_audience_screen_text(t("settings-powerpoint-screen"));
        model.set_keynote_offered(cfg!(target_os = "macos"));
        model.set_windows(cfg!(windows));
        model.set_obs_heading(t("settings-obs"));
        model.set_obs_address_label(t("settings-obs-address"));
        model.set_obs_address_hint(t("settings-obs-address-hint"));
        model.set_obs_password_label(t("settings-obs-password"));
        model.set_obs_password_hint(t("settings-obs-password-hint"));
        model.set_obs_source_label(t("settings-obs-source"));
        model.set_remote_heading(t("settings-remote"));
        model.set_remote_hint(t("settings-remote-hint"));
        model.set_live_heading(t("settings-live"));
        model.set_at_end_label(t("settings-at-end"));
        model.set_at_end_choices(list(&[
            "settings-at-end-stay",
            "settings-at-end-wrap",
            "settings-at-end-next",
        ]));
        model.set_unblank_go_live_text(t("settings-unblank-go-live"));
        model.set_unblank_click_text(t("settings-unblank-click"));
        model.set_preview_next_text(t("settings-preview-next"));
        model.set_follow_label(t("settings-follow"));
        model.set_follow_choices(list(&[
            "settings-follow-off",
            "settings-follow-current",
            "settings-follow-next",
            "settings-follow-top",
            "settings-follow-middle",
        ]));
        model.set_clicking_heading(t("settings-clicking"));
        model.set_click_previews_text(t("settings-click-previews"));
        model.set_double_click_live_text(t("settings-double-click-live"));
        model.set_double_click_hint(t("settings-double-click-hint"));
        model.set_library_heading(t("settings-library"));

        let about = self.window.global::<AboutModel<'_>>();
        about.set_heading(t("menu-about"));
        about.set_name(t("app-name"));
        about.set_version(
            self.text
                .text_with("about-version", &[("version", env!("CARGO_PKG_VERSION"))])
                .into(),
        );
        about.set_summary(t("about-summary"));
        about.set_licence(t("about-licence"));
        about.set_close_text(t("about-close"));
        about.set_check_text(t("about-check"));
        self.set_language_model_texts();
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_settings(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        model.on_service_name_example(|pattern, day, time| {
            opal_crash::guard(|| service_name_example(&pattern, day, &time).into())
        });
        let standard = self.text.text(opal_model::theme::Footer::TEMPLATE_FLUENT);
        let same = standard.clone();
        model.on_footer_example(move |template, licence| {
            opal_crash::guard(|| footer_example(&stored_footer(&template, &same), &licence).into())
        });
        model.on_footer_is_standard(move |template| {
            opal_crash::guard(|| stored_footer(&template, &standard).is_empty())
        });
        model.on_bible_footer_example(|template| {
            opal_crash::guard(|| {
                bible_example(&template, opal_model::theme::Footer::BIBLE_TEMPLATE).into()
            })
        });
        model.on_bible_reference_example(|template| {
            opal_crash::guard(|| {
                bible_example(
                    &template,
                    opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE,
                )
                .into()
            })
        });
        self.connect_footer_fields(&model);
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_cancel(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<SettingsModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_accept(move || opal_crash::guard(|| with(&Operator::apply_settings)));
        }
        {
            let with = with.clone();
            model.on_ask_reset(move |what| {
                opal_crash::guard(|| with(&|o| o.ask_reset_settings(&what)));
            });
        }
        {
            let with = with.clone();
            model.on_choose_logo(move || opal_crash::guard(|| with(&Operator::choose_logo)));
        }
        {
            let with = with.clone();
            model.on_choose_service_folder(move || {
                opal_crash::guard(|| with(&Operator::choose_service_folder));
            });
        }
        {
            let with = with.clone();
            model
                .on_export_settings(move || opal_crash::guard(|| with(&Operator::export_settings)));
        }
        {
            let with = with.clone();
            model
                .on_import_settings(move || opal_crash::guard(|| with(&Operator::import_settings)));
        }
        {
            let with = with.clone();
            model.on_footer_changed(move |text| {
                opal_crash::guard(|| with(&|o| o.show_footer_fields(&text)));
            });
        }
        {
            let with = with.clone();
            model.on_identify(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::IdentifyScreens {}.into()));
                });
            });
        }
        model.on_section_colour_chosen(move |index, colour, typed| {
            opal_crash::guard(|| {
                with(&|o| o.section_colour_chosen(index, &colour, typed));
            });
        });
        self.connect_language_model();
    }

    /// A section type's colour was chosen (`typed` in its field, which is
    /// left as typed).
    fn section_colour_chosen(&self, index: i32, colour: &str, typed: bool) {
        let Some(parsed) = sections::parse(colour) else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let mut colours = self.settings.borrow().colours.clone();
        let Some(slot) = colours.get_mut(index) else {
            return;
        };
        *slot = sections::hex(parsed);
        if typed {
            self.settings.borrow_mut().colours = colours;
            self.window
                .global::<SettingsModel<'_>>()
                .get_section_colours()
                .set_row_data(index, parsed);
        } else {
            self.show_settings_colours(colours);
        }
    }

    /// Puts `colours` in the draft and shows them, the rows afresh.
    fn show_settings_colours(&self, colours: Vec<String>) {
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_section_colours(sections::model(&colours));
        model.set_section_hexes(ModelRc::new(VecModel::from(
            colours
                .iter()
                .map(|c| SharedString::from(c.as_str()))
                .collect::<Vec<_>>(),
        )));
        // New rows, so fields typed in show the colours again.
        model.set_section_names(ModelRc::new(VecModel::from(
            SECTION_TYPES
                .iter()
                .map(|t| SharedString::from(self.text.text(&format!("editor-type-{t}"))))
                .collect::<Vec<_>>(),
        )));
        self.settings.borrow_mut().colours = colours;
    }

    /// Opal Presenter › About Opal Presenter. A check's result from
    /// earlier stays until the next check.
    pub(super) fn open_about(&self) {
        self.window.global::<AboutModel<'_>>().set_open(true);
    }

    /// Names each presentation app, saying when it is not installed.
    fn show_presentation_apps(&self, apps: &[opal_api::PresentationAppInfo]) {
        let model = self.window.global::<SettingsModel<'_>>();
        let name = |app: PresentationApp, title: &str| -> SharedString {
            let installed = apps.iter().any(|info| info.app == app && info.installed);
            self.text
                .text_with(
                    "settings-presentation-app",
                    &[
                        ("app", title),
                        ("installed", if installed { "yes" } else { "no" }),
                    ],
                )
                .into()
        };
        model.set_powerpoint_text(name(PresentationApp::Powerpoint, "PowerPoint"));
        model.set_keynote_text(name(PresentationApp::Keynote, "Keynote"));
        model.set_libreoffice_text(name(PresentationApp::Libreoffice, "LibreOffice"));
    }

    /// Opens the dialog with the settings as they are now.
    #[allow(clippy::too_many_lines, reason = "reads each setting into the draft")]
    pub(super) fn open_settings(&self) {
        let operator = self.rc();
        spawn(async move {
            let settings = match operator.core.ask(GetSettings {}).await {
                Ok(settings) => settings,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            let library = operator
                .core
                .ask(GetLibraryState {})
                .await
                .ok()
                .and_then(|state| state.library);
            let themes = operator.theme_items().await;
            let apps = operator
                .core
                .ask(opal_api::ListPresentationApps {})
                .await
                .map_or_default(|apps| apps.apps);
            operator.show_presentation_apps(&apps);
            let spelling = operator
                .core
                .ask(opal_api::ListSpellingLanguages {})
                .await
                .unwrap_or_default();
            let spelling_tags: Vec<String> =
                spelling.languages.iter().map(|l| l.tag.clone()).collect();
            operator.show_spelling_languages(&spelling);
            // Plugin settings edited and cancelled last time go back.
            operator.show_plugin_pages();
            let live = operator.window.global::<LiveModel<'_>>();
            let place = |id: Option<&String>| -> i32 {
                id.and_then(|id| themes.iter().position(|(theme, _)| theme == id))
                    .and_then(|i| i32::try_from(i + 1).ok())
                    .unwrap_or(0)
            };
            let main = settings.outputs.get(&opal_api::OutputId::main());
            let safe = main.map(|output| &output.safe_area);
            let defaults = &settings.defaults;
            let draft = Draft {
                reopen: !settings.start_empty,
                appearance: match settings.appearance {
                    opal_api::Appearance::System => 0,
                    opal_api::Appearance::Light => 1,
                    opal_api::Appearance::Dark => 2,
                },
                logo: settings.logo.clone().unwrap_or_default(),
                logo_name: settings.logo_name.clone().unwrap_or_default(),
                logo_fit: match settings.logo_fit {
                    opal_api::LogoFit::Stretch => 0,
                    opal_api::LogoFit::Cover => 1,
                    opal_api::LogoFit::Contain => 2,
                },
                logo_background: settings.logo_background.clone().unwrap_or_default(),
                licence: settings.ccli_licence.clone().unwrap_or_default(),
                safe: safe.map_or([0; 4], |s| {
                    [
                        percent(s.top),
                        percent(s.right),
                        percent(s.bottom),
                        percent(s.left),
                    ]
                }),
                advance: defaults
                    .slides_advance
                    .map_or_else(String::new, |s| s.to_string()),
                countdown_minutes: i32::try_from(defaults.countdown_seconds / 60)
                    .unwrap_or(5)
                    .max(1),
                service_name: defaults.service_name.clone(),
                service_day: service_day_index(defaults.service_day),
                service_time: defaults.service_time.clone(),
                service_folder: defaults.service_folder.clone(),
                item_transition: super::service::transition_index(
                    defaults.item_transition.as_ref(),
                ),
                item_transition_seconds: defaults
                    .item_transition
                    .as_ref()
                    .and_then(|t| t.seconds)
                    .map_or_else(String::new, |s| format!("{s:.1}")),
                song_theme: place(library.as_ref().and_then(|l| l.default_theme.as_ref())),
                theme_level: match settings.theme_level {
                    opal_api::ThemeLevel::Item => 0,
                    opal_api::ThemeLevel::Service => 1,
                    opal_api::ThemeLevel::Global => 2,
                },
                chord_notation: match settings.chords.notation {
                    opal_api::ChordNotation::English => 0,
                    opal_api::ChordNotation::German => 1,
                    opal_api::ChordNotation::NeoLatin => 2,
                },
                editor_chords: !settings.chords.hidden_in_editor,
                song_capitals: defaults.song_capitals,
                update_service: defaults.update_service_on_edit,
                song_cover: defaults.song_cover,
                footer: shown_footer(
                    &defaults.song_footer,
                    &operator
                        .text
                        .text(opal_model::theme::Footer::TEMPLATE_FLUENT),
                ),
                bible_footer: shown_footer(
                    &defaults.bible_footer,
                    opal_model::theme::Footer::BIBLE_TEMPLATE,
                ),
                bible_reference: shown_footer(
                    &defaults.bible_reference,
                    opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE,
                ),
                bible_theme: place(library.as_ref().and_then(|l| l.bible_theme.as_ref())),
                verse_numbers: defaults.verse_numbers,
                verse_layout: super::bible::layout_index(defaults.verse_layout),
                verse_brackets: match defaults.verse_brackets {
                    opal_api::VerseBrackets::None => 0,
                    opal_api::VerseBrackets::Round => 1,
                    opal_api::VerseBrackets::Square => 2,
                    opal_api::VerseBrackets::Curly => 3,
                },
                new_chapters_only: defaults.new_chapters_only,
                book_names: match defaults.book_names {
                    opal_api::BookNames::Bible => 0,
                    opal_api::BookNames::Application => 1,
                    opal_api::BookNames::English => 2,
                },
                separators: [
                    defaults.reference_separators.verse.clone(),
                    defaults.reference_separators.range.clone(),
                    defaults.reference_separators.list.clone(),
                    defaults.reference_separators.end.clone(),
                ],
                sound: live.get_sound_index(),
                preview_sound: operator.preview_sound_choice(),
                obs_address: settings.obs.address.clone().unwrap_or_default(),
                obs_source: settings.obs.text_source.clone().unwrap_or_default(),
                obs_scenes: OBS_MOMENTS.map(|moment| {
                    settings
                        .obs
                        .scenes
                        .get(&moment)
                        .cloned()
                        .unwrap_or_default()
                }),
                live: settings.live,
                general: settings.general,
                spelling: settings.spelling.on,
                spelling_language: settings
                    .spelling
                    .language
                    .as_ref()
                    .and_then(|tag| spelling_tags.iter().position(|t| t == tag))
                    .and_then(|i| i32::try_from(i + 1).ok())
                    .unwrap_or(0),
                presentations: settings.presentations.clone(),
                language_model: operator.opened_language_settings(&settings.language_model),
            };
            let text = &operator.text;
            let model = operator.window.global::<SettingsModel<'_>>();
            let mut theme_names = vec![SharedString::from(text.text("settings-theme-own"))];
            theme_names.extend(
                themes
                    .iter()
                    .map(|(_, title)| SharedString::from(title.as_str())),
            );
            model.set_themes(ModelRc::new(VecModel::from(theme_names)));
            let sounds: Vec<SharedString> = live.get_sounds().iter().collect();
            model.set_sounds(ModelRc::new(VecModel::from(if sounds.is_empty() {
                vec![SharedString::from(text.text("live-sound-default"))]
            } else {
                sounds
            })));
            operator.refresh_libraries();
            model.set_obs_password(SharedString::new());
            model.set_obs_on(!settings.obs.off);
            operator
                .window
                .global::<crate::AccessModel<'_>>()
                .set_enabled(settings.remote_control);
            operator.show_integrations();
            operator.load_access();
            show_draft(&model, &draft);
            operator.show_language_settings(&settings.language_model);
            operator.show_alert_style(&settings.alert_style);
            let colours = sections::colours(&settings.section_colours);
            operator.show_settings_colours(colours.clone());
            {
                let mut view = operator.settings.borrow_mut();
                view.opened = draft;
                view.themes = themes.into_iter().map(|(id, _)| id).collect();
                view.opened_colours = colours;
                view.spelling_languages = spelling_tags;
            }
            // Each time, it opens with nothing searched for.
            operator.search_settings("");
            model.set_open(true);
        });
    }

    /// The library's themes: id and title, by title.
    pub(super) async fn theme_items(&self) -> Vec<(String, String)> {
        let search = opal_api::Search {
            query: String::new(),
            kinds: vec!["theme".to_owned()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: None,
            offset: 0,
        };
        self.core.ask(search).await.map_or_else(
            |_| Vec::new(),
            |results| {
                results
                    .hits
                    .into_iter()
                    .map(|hit| (hit.item.id, hit.item.title))
                    .collect()
            },
        )
    }

    /// Puts the defaults in the draft. Library and connection details
    /// (the logo, the CCLI number, OBS) are left as they are.
    /// Asks before a Settings reset button puts something back.
    fn ask_reset_settings(&self, what: &str) {
        let Some(reset) = SettingsReset::from_name(what) else {
            return;
        };
        let t = |key: &str| self.text.text(key);
        let (heading, confirm) = match reset {
            SettingsReset::All => ("settings-reset-all-heading", "settings-reset-all-confirm"),
            SettingsReset::Footer => ("settings-reset-footer-heading", "settings-reset-confirm"),
            SettingsReset::BibleFooter => (
                "settings-reset-bible-footer-heading",
                "settings-reset-confirm",
            ),
            SettingsReset::BibleReference => (
                "settings-reset-bible-reference-heading",
                "settings-reset-confirm",
            ),
            SettingsReset::SectionColours => (
                "settings-reset-colours-heading",
                "settings-reset-colours-confirm",
            ),
            SettingsReset::Instructions => {
                ("language-model-reset-heading", "settings-reset-confirm")
            }
        };
        let body = if reset == SettingsReset::All {
            t("settings-reset-all-body")
        } else {
            String::new()
        };
        self.ask_question(
            super::app::Question::ResetSettings(reset),
            &t(heading),
            &body,
            &t(confirm),
            &t("library-panel-cancel"),
        );
    }

    /// Puts back what a confirmed Settings reset names. Like every other
    /// change in the dialog, nothing is kept until OK.
    pub(super) fn reset_settings_part(&self, reset: SettingsReset) {
        let model = self.window.global::<SettingsModel<'_>>();
        match reset {
            SettingsReset::All => self.reset_settings(),
            SettingsReset::Footer => {
                model.set_footer_reset_request(model.get_footer_reset_request().wrapping_add(1));
            }
            SettingsReset::BibleFooter => model.set_bible_footer_reset_request(
                model.get_bible_footer_reset_request().wrapping_add(1),
            ),
            SettingsReset::BibleReference => model.set_bible_reference_reset_request(
                model.get_bible_reference_reset_request().wrapping_add(1),
            ),
            SettingsReset::SectionColours => {
                self.show_settings_colours(sections::DEFAULTS.map(str::to_owned).to_vec());
            }
            SettingsReset::Instructions => {
                model.set_lm_instructions(model.get_lm_default_instructions());
            }
        }
    }

    fn reset_settings(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let mut draft = read_draft(&model);
        let defaults = ItemDefaults::default();
        draft.reopen = true;
        draft.appearance = 0;
        draft.safe = [0; 4];
        draft.advance = String::new();
        draft.countdown_minutes = i32::try_from(defaults.countdown_seconds / 60).unwrap_or(5);
        draft.service_name.clone_from(&defaults.service_name);
        draft.service_day = service_day_index(defaults.service_day);
        draft.service_time.clone_from(&defaults.service_time);
        draft.service_folder.clone_from(&defaults.service_folder);
        draft.item_transition = 0;
        draft.item_transition_seconds = String::new();
        draft.theme_level = 0;
        draft.chord_notation = 0;
        draft.editor_chords = true;
        draft.song_capitals = defaults.song_capitals;
        draft.update_service = defaults.update_service_on_edit;
        draft.song_cover = defaults.song_cover;
        draft.footer = shown_footer(
            &defaults.song_footer,
            &self.text.text(opal_model::theme::Footer::TEMPLATE_FLUENT),
        );
        draft.bible_footer = shown_footer(
            &defaults.bible_footer,
            opal_model::theme::Footer::BIBLE_TEMPLATE,
        );
        draft.bible_reference = shown_footer(
            &defaults.bible_reference,
            opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE,
        );
        draft.verse_numbers = defaults.verse_numbers;
        draft.verse_layout = super::bible::layout_index(opal_api::VerseLayout::default());
        draft.verse_brackets = 0;
        draft.new_chapters_only = defaults.new_chapters_only;
        draft.book_names = 0;
        draft.separators = Default::default();
        draft.sound = 0;
        draft.preview_sound = 0;
        draft.live = LiveBehaviour::default();
        draft.general = opal_api::GeneralSettings::default();
        draft.spelling = true;
        draft.spelling_language = 0;
        draft.presentations = opal_api::PresentationSettings::default();
        show_draft(&model, &draft);
        self.show_language_settings(&opal_api::LanguageModelSettings::default());
        self.reset_alert_style();
        self.show_settings_colours(sections::DEFAULTS.map(str::to_owned).to_vec());
    }

    /// Shows the footer's field pills that `template` doesn't use yet.
    fn show_footer_fields(&self, template: &str) {
        let left: Vec<&str> = opal_model::theme::Footer::FIELDS
            .iter()
            .copied()
            // Songbooks aren't offered (a template that names one still
            // works).
            .filter(|field| *field != "songbook")
            .filter(|field| !template.contains(&format!("{{{field}}}")))
            .collect();
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_footer_fields(ModelRc::new(VecModel::from(
            left.iter()
                .map(|field| {
                    SharedString::from(self.text.text(&format!("settings-footer-field-{field}")))
                })
                .collect::<Vec<_>>(),
        )));
        model.set_footer_tokens(ModelRc::new(VecModel::from(
            left.iter()
                .map(|field| SharedString::from(format!("{{{field}}}")))
                .collect::<Vec<_>>(),
        )));
    }

    /// The footer's field pills: what a drag carries, typed in where they
    /// are clicked or dropped.
    fn connect_footer_fields(&self, model: &SettingsModel<'_>) {
        let weak_model = self.window.as_weak();
        model.on_footer_field_data(move |index| {
            opal_crash::guard(|| {
                let token = weak_model.upgrade().and_then(|window| {
                    window
                        .global::<SettingsModel<'_>>()
                        .get_footer_tokens()
                        .row_data(usize::try_from(index).ok()?)
                });
                let label = weak_model.upgrade().and_then(|window| {
                    window
                        .global::<SettingsModel<'_>>()
                        .get_footer_fields()
                        .row_data(usize::try_from(index).ok()?)
                });
                let mut data = slint::DataTransfer::default();
                data.set_user_data(std::rc::Rc::new(FooterField(
                    token.map_or_else(String::new, |t| t.to_string()),
                    label.map_or_else(String::new, |l| l.to_string()),
                )));
                data
            })
        });
        model.on_footer_field_of(|data| {
            opal_crash::guard(|| {
                data.user_data()
                    .and_then(|any| any.downcast_ref::<FooterField>().map(|f| f.0.clone()))
                    .unwrap_or_default()
                    .into()
            })
        });
        let weak = self.window.as_weak();
        model.on_footer_type(move |text, at_end| {
            opal_crash::guard(|| {
                if let Some(window) = weak.upgrade() {
                    let now = window.global::<SettingsModel<'_>>().get_footer();
                    let spaced = at_end && !now.is_empty() && !now.ends_with(char::is_whitespace);
                    let text = if spaced {
                        format!(" {text}")
                    } else {
                        text.to_string()
                    };
                    type_text(window.window(), &text);
                }
            });
        });
        let weak = self.window.as_weak();
        model.on_footer_dropped(move |text, x, y| {
            opal_crash::guard(|| {
                let weak = weak.clone();
                // Once the drop is over: a click where it landed puts the
                // cursor there, then the field is typed.
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    opal_crash::guard(|| {
                        if let Some(window) = weak.upgrade() {
                            use slint::platform::{PointerEventButton, WindowEvent};
                            let position = slint::LogicalPosition::new(x, y);
                            let window = window.window();
                            window.dispatch_event(WindowEvent::PointerPressed {
                                position,
                                button: PointerEventButton::Left,
                            });
                            window.dispatch_event(WindowEvent::PointerReleased {
                                position,
                                button: PointerEventButton::Left,
                            });
                            type_text(window, &text);
                        }
                    });
                });
            });
        });
    }

    /// Chooses the folder services are saved in to begin with; it is set
    /// when OK is pressed.
    fn choose_service_folder(&self) {
        let operator = self.rc();
        spawn(async move {
            let Some(folder) = crate::pickers::folder(
                &operator.window,
                &operator.text.text("settings-service-folder-title"),
            )
            .await
            else {
                return;
            };
            let model = operator.window.global::<SettingsModel<'_>>();
            let folder = folder.to_string_lossy().into_owned();
            model.set_service_folder(folder.as_str().into());
            model.set_service_folder_shown(folder.into());
        });
    }

    /// Chooses a picture for the logo from the library's media; it is set
    /// when OK is pressed.
    fn choose_logo(&self) {
        self.open_media_picker(super::media_picker::Purpose::Logo);
    }

    /// The picture chosen for the logo, in the library's files.
    pub(super) fn settings_logo_chosen(&self, path: &std::path::Path, name: &str) {
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_logo(path.to_string_lossy().into_owned().into());
        model.set_logo_name(name.into());
    }

    /// Runs a command for each setting that changed, then closes.
    #[allow(clippy::too_many_lines)]
    fn apply_settings(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        let draft = read_draft(&model);
        let (opened, themes, opened_colours, colours, spelling_languages) = {
            let view = self.settings.borrow();
            (
                view.opened.clone(),
                view.themes.clone(),
                view.opened_colours.clone(),
                view.colours.clone(),
                view.spelling_languages.clone(),
            )
        };
        let Ok(advance) = seconds(&draft.advance) else {
            self.show_message(&self.text.text("settings-advance-problem"), true);
            model.set_page(2);
            return;
        };
        if opal_core::service_name::parse_time(&draft.service_time).is_none() {
            self.show_message(&self.text.text("settings-service-time-problem"), true);
            model.set_page(2);
            return;
        }
        let Ok(alert_style) = self.alert_style_change() else {
            self.show_message(&self.text.text("alerts-colour-problem"), true);
            model.set_page(super::alerts::ALERTS_PAGE);
            return;
        };
        model.set_open(false);
        let given = |text: &str| -> Option<String> {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let theme = |index: i32| -> Option<String> {
            usize::try_from(index - 1)
                .ok()
                .and_then(|i| themes.get(i).cloned())
        };
        let mut commands: Vec<Command> = Vec::new();
        if draft.reopen != opened.reopen {
            commands.push(
                SetReopen {
                    reopen: draft.reopen,
                }
                .into(),
            );
        }
        if draft.logo != opened.logo || draft.logo_name != opened.logo_name {
            commands.push(
                SetLogo {
                    path: given(&draft.logo),
                    name: given(&draft.logo_name),
                }
                .into(),
            );
        }
        if draft.appearance != opened.appearance {
            let appearance = match draft.appearance {
                1 => opal_api::Appearance::Light,
                2 => opal_api::Appearance::Dark,
                _ => opal_api::Appearance::System,
            };
            commands.push(opal_api::SetAppearance { appearance }.into());
        }
        if draft.logo_fit != opened.logo_fit
            || draft.logo_background.trim() != opened.logo_background.trim()
        {
            commands.push(
                opal_api::SetLogoLook {
                    fit: match draft.logo_fit {
                        0 => opal_api::LogoFit::Stretch,
                        2 => opal_api::LogoFit::Contain,
                        _ => opal_api::LogoFit::Cover,
                    },
                    background: given(&draft.logo_background),
                }
                .into(),
            );
        }
        if draft.licence.trim() != opened.licence.trim() {
            commands.push(
                SetCcliLicence {
                    licence: given(&draft.licence),
                }
                .into(),
            );
        }
        if draft.safe != opened.safe {
            let fraction = |p: i32| f64::from(p) / 100.0;
            commands.push(
                SetOutputSafeArea {
                    output: None,
                    top: fraction(draft.safe[0]),
                    right: fraction(draft.safe[1]),
                    bottom: fraction(draft.safe[2]),
                    left: fraction(draft.safe[3]),
                }
                .into(),
            );
        }
        let defaults_changed = draft.advance.trim() != opened.advance.trim()
            || draft.countdown_minutes != opened.countdown_minutes
            || draft.verse_numbers != opened.verse_numbers
            || draft.verse_layout != opened.verse_layout
            || draft.verse_brackets != opened.verse_brackets
            || draft.new_chapters_only != opened.new_chapters_only
            || draft.book_names != opened.book_names
            || draft.separators != opened.separators
            || draft.song_capitals != opened.song_capitals
            || draft.update_service != opened.update_service
            || draft.song_cover != opened.song_cover
            || draft.footer.trim() != opened.footer.trim()
            || draft.bible_footer.trim() != opened.bible_footer.trim()
            || draft.bible_reference.trim() != opened.bible_reference.trim()
            || draft.service_name.trim() != opened.service_name.trim()
            || draft.service_day != opened.service_day
            || draft.service_time.trim() != opened.service_time.trim()
            || draft.service_folder != opened.service_folder
            || draft.item_transition != opened.item_transition
            || draft.item_transition_seconds.trim() != opened.item_transition_seconds.trim();
        if defaults_changed {
            let (kind, direction) = super::service::transition_choice(draft.item_transition);
            let seconds = draft.item_transition_seconds.trim().parse::<f64>().ok();
            commands.push(
                SetDefaults {
                    verse_numbers: Some(draft.verse_numbers),
                    verse_layout: super::bible::layout_at(draft.verse_layout),
                    verse_brackets: Some(match draft.verse_brackets {
                        1 => opal_api::VerseBrackets::Round,
                        2 => opal_api::VerseBrackets::Square,
                        3 => opal_api::VerseBrackets::Curly,
                        _ => opal_api::VerseBrackets::None,
                    }),
                    new_chapters_only: Some(draft.new_chapters_only),
                    reference_separators: Some(opal_api::ReferenceSeparators {
                        verse: draft.separators[0].trim().to_owned(),
                        range: draft.separators[1].trim().to_owned(),
                        list: draft.separators[2].trim().to_owned(),
                        end: draft.separators[3].trim().to_owned(),
                    }),
                    book_names: Some(match draft.book_names {
                        1 => opal_api::BookNames::Application,
                        2 => opal_api::BookNames::English,
                        _ => opal_api::BookNames::Bible,
                    }),
                    slides_advance: Some(advance.unwrap_or(0.0)),
                    countdown_seconds: u32::try_from(draft.countdown_minutes).ok().map(|m| m * 60),
                    song_capitals: Some(draft.song_capitals),
                    update_service_on_edit: Some(draft.update_service),
                    song_cover: Some(draft.song_cover),
                    song_footer: Some(stored_footer(
                        &draft.footer,
                        &self.text.text(opal_model::theme::Footer::TEMPLATE_FLUENT),
                    )),
                    bible_footer: Some(stored_footer(
                        &draft.bible_footer,
                        opal_model::theme::Footer::BIBLE_TEMPLATE,
                    )),
                    bible_reference: Some(stored_footer(
                        &draft.bible_reference,
                        opal_model::theme::Footer::BIBLE_REFERENCE_TEMPLATE,
                    )),
                    service_name: Some(draft.service_name.trim().to_owned()),
                    service_day: usize::try_from(draft.service_day)
                        .ok()
                        .and_then(|i| ServiceDay::ALL.get(i).copied()),
                    service_time: Some(draft.service_time.trim().to_owned()),
                    service_folder: Some(draft.service_folder.clone()),
                    item_transition: Some(kind.to_owned()),
                    item_transition_seconds: seconds.filter(|_| !kind.is_empty()),
                    item_transition_direction: direction
                        .filter(|_| !kind.is_empty())
                        .map(str::to_owned),
                }
                .into(),
            );
        }
        if draft.song_theme != opened.song_theme {
            commands.push(
                SetDefaultTheme {
                    theme: theme(draft.song_theme),
                }
                .into(),
            );
        }
        if draft.theme_level != opened.theme_level {
            let level = match draft.theme_level {
                1 => opal_api::ThemeLevel::Service,
                2 => opal_api::ThemeLevel::Global,
                _ => opal_api::ThemeLevel::Item,
            };
            commands.push(opal_api::SetThemeLevel { level }.into());
        }
        if draft.chord_notation != opened.chord_notation
            || draft.editor_chords != opened.editor_chords
        {
            commands.push(
                opal_api::SetChords {
                    notation: (draft.chord_notation != opened.chord_notation).then_some(
                        match draft.chord_notation {
                            1 => opal_api::ChordNotation::German,
                            2 => opal_api::ChordNotation::NeoLatin,
                            _ => opal_api::ChordNotation::English,
                        },
                    ),
                    show_in_editor: (draft.editor_chords != opened.editor_chords)
                        .then_some(draft.editor_chords),
                }
                .into(),
            );
        }
        if draft.bible_theme != opened.bible_theme {
            commands.push(
                SetBibleTheme {
                    theme: theme(draft.bible_theme),
                }
                .into(),
            );
        }
        let password = model.get_obs_password().to_string();
        if draft.obs_address.trim() != opened.obs_address.trim() || !password.is_empty() {
            commands.push(
                SetObs {
                    address: given(&draft.obs_address),
                    password: (!password.is_empty()).then_some(password),
                }
                .into(),
            );
        }
        if draft.obs_source.trim() != opened.obs_source.trim() {
            commands.push(
                SetObsTextSource {
                    source: given(&draft.obs_source),
                }
                .into(),
            );
        }
        for (i, moment) in OBS_MOMENTS.into_iter().enumerate() {
            if draft.obs_scenes[i].trim() != opened.obs_scenes[i].trim() {
                commands.push(
                    opal_api::SetObsScene {
                        moment,
                        scene: given(&draft.obs_scenes[i]),
                    }
                    .into(),
                );
            }
        }
        if draft.sound != opened.sound {
            self.window
                .global::<LiveModel<'_>>()
                .invoke_choose_sound(draft.sound);
        }
        for (index, colour) in colours.iter().enumerate() {
            if opened_colours.get(index) == Some(colour) {
                continue;
            }
            let Some(section_type) = SECTION_TYPES.get(index) else {
                continue;
            };
            let own = sections::DEFAULTS.get(index).copied() == Some(colour.as_str());
            commands.push(
                SetSectionColours {
                    section_type: Some((*section_type).to_owned()),
                    colour: (!own).then(|| colour.clone()),
                }
                .into(),
            );
        }
        if draft.preview_sound != opened.preview_sound {
            self.choose_preview_sound(draft.preview_sound);
        }
        if draft.live != opened.live {
            let (now, was) = (draft.live, opened.live);
            let changed = |now: bool, was: bool| (now != was).then_some(now);
            commands.push(
                opal_api::SetLiveBehaviour {
                    at_end: (now.at_end != was.at_end).then_some(now.at_end),
                    unblank_on_go_live: changed(now.unblank_on_go_live, was.unblank_on_go_live),
                    unblank_on_click: changed(now.unblank_on_click, was.unblank_on_click),
                    preview_next: changed(now.preview_next, was.preview_next),
                    double_click_live: changed(now.double_click_live, was.double_click_live),
                    click_previews: changed(now.click_previews, was.click_previews),
                    follow: (now.follow != was.follow).then_some(now.follow),
                }
                .into(),
            );
        }
        if draft.general != opened.general {
            let (now, was) = (draft.general, opened.general);
            let changed = |now: bool, was: bool| (now != was).then_some(now);
            commands.push(
                opal_api::SetGeneral {
                    recent_services: (now.recent_services != was.recent_services)
                        .then_some(now.recent_services),
                    search_as_you_type: changed(now.search_as_you_type, was.search_as_you_type),
                    confirm_quit: changed(now.confirm_quit, was.confirm_quit),
                    check_for_updates: changed(now.check_for_updates, was.check_for_updates),
                    check_plugin_updates: changed(
                        now.check_plugin_updates,
                        was.check_plugin_updates,
                    ),
                    developer_mode: changed(now.developer_mode, was.developer_mode),
                    message_seconds: (now.message_seconds != was.message_seconds)
                        .then_some(now.message_seconds),
                    window_backdrop: changed(now.window_backdrop, was.window_backdrop),
                }
                .into(),
            );
        }
        if (draft.spelling, draft.spelling_language) != (opened.spelling, opened.spelling_language)
        {
            let language = usize::try_from(draft.spelling_language - 1)
                .ok()
                .and_then(|i| spelling_languages.get(i).cloned());
            commands.push(
                opal_api::SetSpelling {
                    on: draft.spelling,
                    language,
                }
                .into(),
            );
        }
        if draft.presentations != opened.presentations {
            let (now, was) = (&draft.presentations, &opened.presentations);
            let changed = |now: bool, was: bool| (now != was).then_some(now);
            let app = |app: PresentationApp| changed(now.uses(app), was.uses(app));
            commands.push(
                opal_api::SetPresentations {
                    powerpoint: app(PresentationApp::Powerpoint),
                    keynote: app(PresentationApp::Keynote),
                    libreoffice: app(PresentationApp::Libreoffice),
                    slide_timings: changed(now.slide_timings, was.slide_timings),
                    presenter_view: changed(now.presenter_view, was.presenter_view),
                    click_plays_builds: changed(now.click_plays_builds, was.click_plays_builds),
                    app_chooses_screen: changed(now.app_chooses_screen, was.app_chooses_screen),
                }
                .into(),
            );
        }
        commands.extend(self.language_model_change(&opened.language_model));
        commands.extend(alert_style);
        commands.extend(self.plugin_setting_changes());
        for command in commands {
            self.dispatch(command);
        }
    }
}

fn show_draft(model: &SettingsModel<'_>, draft: &Draft) {
    model.set_reopen(draft.reopen);
    model.set_appearance(draft.appearance);
    model.set_logo(draft.logo.as_str().into());
    model.set_logo_name(draft.logo_name.as_str().into());
    model.set_logo_fit(draft.logo_fit);
    model.set_logo_background(draft.logo_background.as_str().into());
    model.set_licence(draft.licence.as_str().into());
    model.set_safe(ModelRc::new(VecModel::from(draft.safe.to_vec())));
    model.set_advance(draft.advance.as_str().into());
    model.set_countdown_minutes(draft.countdown_minutes);
    model.set_service_name(draft.service_name.as_str().into());
    model.set_service_day(draft.service_day);
    model.set_service_time_seconds(
        opal_core::service_name::parse_time(&draft.service_time).map_or(-1, |time| {
            i32::from(time.hour()) * 3600 + i32::from(time.minute()) * 60
        }),
    );
    model.set_service_folder(draft.service_folder.as_str().into());
    model.set_service_folder_shown(
        opal_core::service_name::default_folder(&draft.service_folder)
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    model.set_item_transition(draft.item_transition);
    model.set_item_transition_seconds(draft.item_transition_seconds.as_str().into());
    model.set_song_theme(draft.song_theme);
    model.set_theme_level(draft.theme_level);
    model.set_chord_notation(draft.chord_notation);
    model.set_editor_chords(draft.editor_chords);
    model.set_song_capitals(draft.song_capitals);
    model.set_update_service(draft.update_service);
    model.set_song_cover(draft.song_cover);
    model.set_footer(draft.footer.as_str().into());
    model.set_bible_footer(draft.bible_footer.as_str().into());
    model.set_bible_reference(draft.bible_reference.as_str().into());
    model.set_bible_theme(draft.bible_theme);
    model.set_verse_numbers(draft.verse_numbers);
    model.set_verse_layout(draft.verse_layout);
    model.set_verse_brackets(draft.verse_brackets);
    model.set_new_chapters(draft.new_chapters_only);
    model.set_book_names(draft.book_names);
    model.set_verse_separator(draft.separators[0].as_str().into());
    model.set_range_separator(draft.separators[1].as_str().into());
    model.set_list_separator(draft.separators[2].as_str().into());
    model.set_end_separator(draft.separators[3].as_str().into());
    model.set_sound_index(draft.sound);
    model.set_preview_sound_index(draft.preview_sound);
    model.set_obs_address(draft.obs_address.as_str().into());
    model.set_obs_source(draft.obs_source.as_str().into());
    model.set_obs_scenes(ModelRc::new(VecModel::from(
        draft
            .obs_scenes
            .iter()
            .map(|scene| SharedString::from(scene.as_str()))
            .collect::<Vec<_>>(),
    )));
    model.set_at_end(match draft.live.at_end {
        EndOfItem::Stay => 0,
        EndOfItem::Wrap => 1,
        EndOfItem::NextItem => 2,
    });
    model.set_unblank_go_live(draft.live.unblank_on_go_live);
    model.set_unblank_click(draft.live.unblank_on_click);
    model.set_preview_next(draft.live.preview_next);
    model.set_follow(follow_index(draft.live.follow));
    model.set_click_previews(draft.live.click_previews);
    model.set_double_click_live(draft.live.double_click_live);
    model.set_recent_services(i32::from(draft.general.recent_services));
    model.set_search_as_you_type(draft.general.search_as_you_type);
    model.set_confirm_quit(draft.general.confirm_quit);
    model.set_check_updates(draft.general.check_for_updates);
    model.set_check_plugin_updates(draft.general.check_plugin_updates);
    model.set_developer_mode(draft.general.developer_mode);
    model.set_message_seconds(i32::from(draft.general.message_seconds));
    model.set_window_backdrop(draft.general.window_backdrop);
    model.set_spelling(draft.spelling);
    model.set_spelling_language(draft.spelling_language);
    let presentations = &draft.presentations;
    model.set_use_powerpoint(presentations.uses(PresentationApp::Powerpoint));
    model.set_use_keynote(presentations.uses(PresentationApp::Keynote));
    model.set_use_libreoffice(presentations.uses(PresentationApp::Libreoffice));
    model.set_slide_timings(presentations.slide_timings);
    model.set_presenter_view(presentations.presenter_view);
    model.set_click_builds(presentations.click_plays_builds);
    model.set_audience_screen(!presentations.app_chooses_screen);
}

/// The usual service day's place in the list: Monday first, then today.
fn service_day_index(day: ServiceDay) -> i32 {
    ServiceDay::ALL
        .iter()
        .position(|d| *d == day)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(6)
}

/// What a service made now would be called, with this pattern, day and
/// time: the example under the pattern.
fn service_name_example(pattern: &str, day: i32, time: &str) -> String {
    let day = usize::try_from(day)
        .ok()
        .and_then(|i| ServiceDay::ALL.get(i).copied())
        .unwrap_or_default();
    let at = opal_core::service_name::occasion(opal_core::service_name::now(), day, time);
    opal_core::service_name::name(pattern, at)
}

/// The template to save: blank lines at the ends dropped, and nothing for
/// a template with no words.
/// A footer field's code and its pill's words, carried by a drag from its
/// pill.
struct FooterField(String, String);

/// The words of the footer field pill `data` is a drag of, for the drag's
/// ghost; `None` for any other drag.
pub(super) fn footer_field_label(data: &slint::DataTransfer) -> Option<String> {
    data.user_data()
        .and_then(|any| any.downcast_ref::<FooterField>().map(|f| f.1.clone()))
}

/// Types `text` into whatever has the keyboard in `window`, as if typed,
/// so a text field puts it at its cursor and its Undo takes it out.
fn type_text(window: &slint::Window, text: &str) {
    use slint::platform::WindowEvent;
    if text.is_empty() {
        return;
    }
    let text = slint::SharedString::from(text);
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn footer_template(typed: &str) -> String {
    let lines: Vec<&str> = typed.lines().map(str::trim_end).collect();
    let text = lines.join("\n");
    text.trim_matches('\n').to_owned()
}

/// A Bible footer or reference `template` filled in for Mark 12:28–31
/// in the BSB (`standard` when it is blank), for the example under it.
fn bible_example(template: &str, standard: &str) -> String {
    let footer = opal_model::theme::Footer {
        passage: Some("Mark 12:28\u{2013}31".into()),
        bible: Some("Berean Standard Bible".into()),
        abbreviation: Some("BSB".into()),
        attribution: Some("The Holy Bible, Berean Standard Bible, BSB".into()),
        ..opal_model::theme::Footer::default()
    };
    let template = footer_template(template);
    let template = if template.trim().is_empty() {
        standard.to_owned()
    } else {
        template
    };
    footer.fill(&template).join("\n")
}

/// What the footer field shows for the `stored` template: Opal's
/// `standard` one, written out, when nothing else is chosen.
fn shown_footer(stored: &str, standard: &str) -> String {
    if stored.trim().is_empty() {
        standard.to_owned()
    } else {
        stored.to_owned()
    }
}

/// The template to keep for what is `typed` in the field: nothing (Opal's
/// standard footer, so a later change to it reaches this computer too)
/// when it is the `standard` one or blank.
fn stored_footer(typed: &str, standard: &str) -> String {
    let template = footer_template(typed);
    if template == footer_template(standard) {
        String::new()
    } else {
        template
    }
}

/// The footer `template` gives a sample song (Opal's standard footer when
/// it is empty), with the church's `licence` as typed.
fn footer_example(template: &str, licence: &str) -> String {
    let footer = opal_model::theme::Footer {
        title: "Be Thou My Vision".into(),
        authors: vec!["Eleanor Hull".into(), "Mary Elizabeth Byrne".into()],
        words: vec!["Eleanor Hull".into()],
        copyright: Some("Public domain".into()),
        ccli: Some("30639".into()),
        songbooks: vec!["Hymns 103".into()],
        licence: Some(licence.trim())
            .filter(|l| !l.is_empty())
            .map(str::to_owned),
        song: true,
        ..opal_model::theme::Footer::default()
    }
    .with_template(Some(&footer_template(template)));
    opal_render::theme::footer_text(&footer.text(None))
        .chars()
        .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
        .collect()
}

#[allow(clippy::too_many_lines, reason = "one line for each setting")]
fn read_draft(model: &SettingsModel<'_>) -> Draft {
    let safe = model.get_safe();
    let edge = |i: usize| safe.row_data(i).unwrap_or(0);
    Draft {
        reopen: model.get_reopen(),
        appearance: model.get_appearance(),
        logo: model.get_logo().to_string(),
        logo_name: model.get_logo_name().to_string(),
        logo_fit: model.get_logo_fit(),
        logo_background: model.get_logo_background().to_string(),
        licence: model.get_licence().to_string(),
        safe: [edge(0), edge(1), edge(2), edge(3)],
        advance: model.get_advance().to_string(),
        countdown_minutes: model.get_countdown_minutes(),
        service_name: model.get_service_name().to_string(),
        service_day: model.get_service_day(),
        service_time: match model.get_service_time_seconds() {
            seconds if seconds >= 0 => {
                format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60)
            }
            _ => String::new(),
        },
        service_folder: model.get_service_folder().to_string(),
        item_transition: model.get_item_transition(),
        item_transition_seconds: model.get_item_transition_seconds().to_string(),
        song_theme: model.get_song_theme(),
        theme_level: model.get_theme_level(),
        chord_notation: model.get_chord_notation(),
        editor_chords: model.get_editor_chords(),
        song_capitals: model.get_song_capitals(),
        update_service: model.get_update_service(),
        song_cover: model.get_song_cover(),
        footer: model.get_footer().to_string(),
        bible_footer: model.get_bible_footer().to_string(),
        bible_reference: model.get_bible_reference().to_string(),
        bible_theme: model.get_bible_theme(),
        verse_numbers: model.get_verse_numbers(),
        verse_layout: model.get_verse_layout(),
        verse_brackets: model.get_verse_brackets(),
        new_chapters_only: model.get_new_chapters(),
        book_names: model.get_book_names(),
        separators: [
            model.get_verse_separator().to_string(),
            model.get_range_separator().to_string(),
            model.get_list_separator().to_string(),
            model.get_end_separator().to_string(),
        ],
        sound: model.get_sound_index(),
        preview_sound: model.get_preview_sound_index(),
        obs_address: model.get_obs_address().to_string(),
        obs_source: model.get_obs_source().to_string(),
        obs_scenes: std::array::from_fn(|i| {
            model
                .get_obs_scenes()
                .row_data(i)
                .map_or_else(String::new, |scene| scene.to_string())
        }),
        general: opal_api::GeneralSettings {
            recent_services: u8::try_from(model.get_recent_services().clamp(0, 20)).unwrap_or(0),
            search_as_you_type: model.get_search_as_you_type(),
            confirm_quit: model.get_confirm_quit(),
            check_for_updates: model.get_check_updates(),
            check_plugin_updates: model.get_check_plugin_updates(),
            developer_mode: model.get_developer_mode(),
            message_seconds: {
                let range = opal_api::GeneralSettings::MESSAGE_SECONDS;
                u8::try_from(
                    model
                        .get_message_seconds()
                        .clamp(i32::from(*range.start()), i32::from(*range.end())),
                )
                .unwrap_or(10)
            },
            window_backdrop: model.get_window_backdrop(),
        },
        spelling: model.get_spelling(),
        spelling_language: model.get_spelling_language(),
        live: LiveBehaviour {
            at_end: match model.get_at_end() {
                1 => EndOfItem::Wrap,
                2 => EndOfItem::NextItem,
                _ => EndOfItem::Stay,
            },
            unblank_on_go_live: model.get_unblank_go_live(),
            unblank_on_click: model.get_unblank_click(),
            preview_next: model.get_preview_next(),
            double_click_live: model.get_double_click_live(),
            click_previews: model.get_click_previews(),
            follow: follow_at(model.get_follow()),
        },
        presentations: {
            let mut apps_off = Vec::new();
            for (on, app) in [
                (model.get_use_powerpoint(), PresentationApp::Powerpoint),
                (model.get_use_keynote(), PresentationApp::Keynote),
                (model.get_use_libreoffice(), PresentationApp::Libreoffice),
            ] {
                if !on {
                    apps_off.push(app);
                }
            }
            opal_api::PresentationSettings {
                apps_off,
                slide_timings: model.get_slide_timings(),
                presenter_view: model.get_presenter_view(),
                click_plays_builds: model.get_click_builds(),
                app_chooses_screen: !model.get_audience_screen(),
            }
        },
        language_model: super::language_model::draft_settings(model),
    }
}

/// The slide lists' ways of scrolling, in the order Settings lists them.
const FOLLOWS: [opal_api::SlideFollow; 5] = [
    opal_api::SlideFollow::Off,
    opal_api::SlideFollow::Current,
    opal_api::SlideFollow::Next,
    opal_api::SlideFollow::Top,
    opal_api::SlideFollow::Middle,
];

/// Where `follow` is in Settings' list (and what the slide lists call it).
pub(super) fn follow_index(follow: opal_api::SlideFollow) -> i32 {
    FOLLOWS
        .iter()
        .position(|f| *f == follow)
        .and_then(|at| i32::try_from(at).ok())
        .unwrap_or(2)
}

fn follow_at(index: i32) -> opal_api::SlideFollow {
    usize::try_from(index)
        .ok()
        .and_then(|at| FOLLOWS.get(at).copied())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_are_typed_or_left_empty() {
        assert_eq!(seconds(""), Ok(None));
        assert_eq!(seconds(" 8 "), Ok(Some(8.0)));
        assert_eq!(seconds("2.5"), Ok(Some(2.5)));
        assert_eq!(seconds("0"), Err(()));
        assert_eq!(seconds("soon"), Err(()));
    }

    #[test]
    fn insets_are_whole_percentages() {
        assert_eq!(percent(0.05), 5);
        assert_eq!(percent(0.9), 40);
    }
}
