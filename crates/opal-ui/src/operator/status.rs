//! The status bar along the bottom of the window: the library, the theme
//! (of what is live, or the library's default), where the main output
//! is, the sound output, and the MCP server. Each part is updated where
//! the window already learns about it, and is a button: the library, the
//! theme, the screen and the sound open a menu upwards from the bar
//! (`MenuFlyout`), and the server opens Remote access.

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::{LiveModel, MenuFlyoutItem, OperatorModel, StatusItem};

/// What the status bar shows, as last heard.
#[derive(Default)]
pub(super) struct StatusView {
    /// The live item's theme, as shown ("Theme: Opal Light"); `None`
    /// when nothing from the library is live.
    pub theme: Option<String>,
    /// The library's default theme, by title (`None`: Opal's built-in
    /// one), shown while nothing is live.
    pub default_theme: Option<String>,
    /// Where the main output is, and whether that needs attention.
    pub output: Option<(String, bool)>,
    /// The sound output chosen for what the audience hears, as shown, and
    /// whether it is missing (sound plays through the default meanwhile).
    pub sound: Option<(String, bool)>,
    /// The same for media playing in Preview.
    pub preview_sound: Option<(String, bool)>,
    /// The open library's name and its conflicts.
    pub library: Option<(String, usize)>,
    /// How many of the library's files can't be read.
    pub unreadable: usize,
    /// Each shared library that isn't open, with its changes; empty when
    /// there is none.
    pub shared: Vec<opal_api::SharedCount>,
    /// The MCP server, as shown ("MCP: 127.0.0.1:7311", or that it is
    /// off), once known; `None` also while remote control is off, which
    /// hides it.
    pub mcp: Option<String>,
    /// The chosen sound output that has gone, once said.
    pub sound_missing: Option<String>,
    /// A look at the sound outputs is due.
    pub sound_watch: bool,
    /// What each line of the open status bar menu does.
    pub menu: Vec<MenuAction>,
}

/// What a line of a status bar menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MenuAction {
    /// A heading or a separator.
    Nothing,
    /// Opens the library in this folder.
    OpenLibrary(String),
    /// Asks for another library's folder and opens it.
    OpenOtherLibrary,
    /// Asks for a folder and makes a new library there.
    NewLibrary,
    LibrarySettings,
    /// Makes this theme (or Opal's built-in one) the library's default.
    DefaultTheme(Option<String>),
    OpenThemes,
    /// Chooses a screen, as the Live panel's list numbers them.
    Screen(i32),
    Identify,
    /// Chooses a sound output, as the Live panel's list numbers them.
    Sound(i32),
    /// Chooses Preview's sound output, numbered the same way.
    PreviewSound(i32),
}

/// A line of a menu.
fn line(text: &str, checked: bool, enabled: bool) -> MenuFlyoutItem {
    MenuFlyoutItem {
        text: text.into(),
        checked,
        enabled,
        ..MenuFlyoutItem::default()
    }
}

fn separator() -> MenuFlyoutItem {
    MenuFlyoutItem {
        separator: true,
        ..MenuFlyoutItem::default()
    }
}

fn heading(text: &str) -> MenuFlyoutItem {
    MenuFlyoutItem {
        text: text.into(),
        heading: true,
        ..MenuFlyoutItem::default()
    }
}

/// The library menu: every library this computer knows (the open one
/// ticked, one whose folder can't be found greyed by its folder's name and
/// saying why in its tooltip, each with its name and folder in its
/// tooltip), then the ways to open or make another and the library
/// settings. `text` gives the words for a key.
pub(super) fn library_menu(
    libraries: &[opal_api::KnownLibrary],
    text: &dyn Fn(&str) -> String,
) -> Vec<(MenuFlyoutItem, MenuAction)> {
    let mut menu: Vec<(MenuFlyoutItem, MenuAction)> = libraries
        .iter()
        .map(|library| {
            let path = std::path::Path::new(&library.path);
            let folder = path.file_name().map_or_else(
                || library.path.clone(),
                |name| name.to_string_lossy().into_owned(),
            );
            let (shown, tooltip) = match &library.name {
                Some(name) => (name.clone(), format!("{name}\n{}", library.path)),
                // Greyed, by its folder's name; the tooltip says why.
                None => (
                    folder,
                    format!("{}\n{}", library.path, text("status-library-missing-tip")),
                ),
            };
            // Choosing the open library again does nothing.
            let action = if library.open || library.name.is_none() {
                MenuAction::Nothing
            } else {
                MenuAction::OpenLibrary(library.path.clone())
            };
            (
                MenuFlyoutItem {
                    tooltip: tooltip.into(),
                    ..line(&shown, library.open, library.name.is_some())
                },
                action,
            )
        })
        .collect();
    if !menu.is_empty() {
        menu.push((separator(), MenuAction::Nothing));
    }
    menu.push((
        line(&text("library-panel-open-other"), false, true),
        MenuAction::OpenOtherLibrary,
    ));
    menu.push((
        line(&text("library-panel-create"), false, true),
        MenuAction::NewLibrary,
    ));
    menu.push((separator(), MenuAction::Nothing));
    menu.push((
        line(&text("status-library-settings"), false, true),
        MenuAction::LibrarySettings,
    ));
    menu
}

/// Whether a theme used for `theme_for` can be the default theme: one for
/// everything, or for songs and presentations.
pub(super) fn can_be_default(theme_for: Option<&str>) -> bool {
    matches!(theme_for, None | Some("all" | "songsAndPresentations"))
}

/// The default theme menu: its heading, the themes that may be the
/// default (`id`, title, use) with `current` ticked, and the way to the
/// Themes tab.
pub(super) fn theme_menu(
    heading_text: &str,
    themes: &[(String, String, Option<String>)],
    current: Option<&str>,
    open_themes: &str,
) -> Vec<(MenuFlyoutItem, MenuAction)> {
    let mut menu = vec![(heading(heading_text), MenuAction::Nothing)];
    for (id, title, theme_for) in themes {
        if can_be_default(theme_for.as_deref()) {
            menu.push((
                line(title, current == Some(id.as_str()), true),
                MenuAction::DefaultTheme(Some(id.clone())),
            ));
        }
    }
    menu.push((separator(), MenuAction::Nothing));
    menu.push((line(open_themes, false, true), MenuAction::OpenThemes));
    menu
}

impl Operator {
    /// Tells the status bar where the MCP server is listening, or that it
    /// could not start.
    pub fn set_mcp_address(&self, address: Option<String>) {
        let shown = match address {
            Some(address) => self.text.text_with("status-mcp", &[("address", &address)]),
            None => self.text.text("status-mcp-off"),
        };
        self.status.borrow_mut().mcp = Some(shown);
        self.show_status_bar();
    }

    /// Takes the MCP server out of the status bar: remote control is off.
    pub(super) fn hide_mcp_address(&self) {
        self.status.borrow_mut().mcp = None;
        self.show_status_bar();
    }

    /// The status bar's words for the live item's theme (`None`: Opal's
    /// built-in one).
    pub(super) fn theme_status(&self, theme: Option<&str>) -> String {
        match theme {
            Some(title) => self.text.text_with("status-theme", &[("theme", title)]),
            None => self.text.text("status-theme-builtin"),
        }
    }

    pub(super) fn show_status_bar(&self) {
        let text = &self.text;
        let view = self.status.borrow();
        // Each part has an icon, and names itself in its tooltip.
        let item = |icon: &str, label: &str, value: &str, alert: bool| StatusItem {
            text: value.into(),
            alert,
            icon: icon.into(),
            label: text.text(label).into(),
        };
        let mut items = Vec::new();
        match &view.library {
            Some((name, 0)) => items.push(item("library", "status-library-label", name, false)),
            Some((name, conflicts)) => items.push(item(
                "library",
                "status-library-label",
                &text.text_with(
                    "status-library-conflicts",
                    &[("library", name), ("count", &conflicts.to_string())],
                ),
                true,
            )),
            None => items.push(item(
                "library",
                "status-library-label",
                &text.text("status-no-library"),
                false,
            )),
        }
        if !view.shared.is_empty() {
            let total: u32 = view.shared.iter().map(|library| library.count).sum();
            let changed: Vec<&opal_api::SharedCount> = view
                .shared
                .iter()
                .filter(|library| library.count > 0)
                .collect();
            let label = match changed.as_slice() {
                [] => text.text("status-shared-none"),
                [one] => text.text_with(
                    "status-shared-one",
                    &[("count", &one.count.to_string()), ("library", &one.name)],
                ),
                _ => text.text_with("status-shared-several", &[("count", &total.to_string())]),
            };
            items.push(StatusItem {
                text: if total == 0 {
                    SharedString::new()
                } else {
                    total.to_string().into()
                },
                alert: false,
                icon: "shared".into(),
                label: label.into(),
            });
        }
        if view.unreadable > 0 {
            items.push(item(
                "unreadable",
                "status-unreadable-label",
                &text.text_with(
                    "status-unreadable",
                    &[("count", &view.unreadable.to_string())],
                ),
                true,
            ));
        }
        match (&view.theme, &view.library) {
            (Some(theme), _) => items.push(item("theme", "status-theme-label", theme, false)),
            // Nothing live: the theme things go live in.
            (None, Some(_)) => items.push(item(
                "theme",
                "status-default-theme-label",
                &self.theme_status(view.default_theme.as_deref()),
                false,
            )),
            (None, None) => {}
        }
        if let Some((output, alert)) = &view.output {
            items.push(item("screen", "status-output-label", output, *alert));
        }
        // Where Preview is heard, then where the audience hears Live.
        if let Some((sound, alert)) = &view.preview_sound {
            items.push(item(
                "preview-sound",
                "status-preview-sound-label",
                sound,
                *alert,
            ));
        }
        if let Some((sound, alert)) = &view.sound {
            items.push(item("sound", "status-sound-label", sound, *alert));
        }
        if let Some(mcp) = &view.mcp {
            items.push(item("remote", "status-mcp-label", mcp, false));
        }
        let model = self.window.global::<OperatorModel<'_>>();
        model.set_status(ModelRc::new(VecModel::from(items)));
        model.set_status_label(text.text("status-label").into());
    }

    /// A part of the status bar without a menu was clicked.
    pub(super) fn status_chosen(&self, part: &str) {
        match part {
            "remote" => self.open_access(),
            "unreadable" => self.open_unreadable(),
            "shared" => self.dispatch(opal_api::ShowSharedChanges { library: None }.into()),
            _ => {}
        }
    }

    /// Fills and opens the menu of a part of the status bar.
    #[allow(clippy::too_many_lines, reason = "one short arm per status bar item")]
    pub(super) fn status_menu_requested(&self, part: &str) {
        let text = &self.text;
        match part {
            "library" => {
                // Asked afresh each time, so it lists every library this
                // computer knows however the window came to be open.
                let operator = self.rc();
                spawn(async move {
                    let libraries = operator
                        .core
                        .ask(opal_api::ListLibraries {})
                        .await
                        .map_or_else(|_| Vec::new(), |list| list.libraries);
                    let menu = library_menu(&libraries, &|key| operator.text.text(key));
                    operator.open_status_menu("status-library-label", menu);
                });
            }
            "screen" => {
                let live = self.window.global::<LiveModel<'_>>();
                let chosen = live.get_screen_index();
                let mut menu: Vec<(MenuFlyoutItem, MenuAction)> = live
                    .get_screens()
                    .iter()
                    .enumerate()
                    .map(|(row, screen)| {
                        let row = i32::try_from(row).unwrap_or(-1);
                        (line(&screen, row == chosen, true), MenuAction::Screen(row))
                    })
                    .collect();
                menu.push((separator(), MenuAction::Nothing));
                menu.push((
                    line(&text.text("status-identify-screens"), false, true),
                    MenuAction::Identify,
                ));
                self.open_status_menu("status-output-label", menu);
            }
            "sound" | "preview-sound" => {
                let preview = part == "preview-sound";
                let live = self.window.global::<LiveModel<'_>>();
                let chosen = if preview {
                    self.preview_sound_choice()
                } else {
                    live.get_sound_index()
                };
                let menu = live
                    .get_sounds()
                    .iter()
                    .enumerate()
                    .map(|(row, sound)| {
                        let row = i32::try_from(row).unwrap_or(-1);
                        let action = if preview {
                            MenuAction::PreviewSound(row)
                        } else {
                            MenuAction::Sound(row)
                        };
                        (line(&sound, row == chosen, true), action)
                    })
                    .collect();
                self.open_status_menu(
                    if preview {
                        "status-preview-sound-label"
                    } else {
                        "status-sound-label"
                    },
                    menu,
                );
            }
            "theme" => {
                let operator = self.rc();
                spawn(async move {
                    let themes = operator.default_theme_choices().await;
                    let current = operator
                        .core
                        .ask(opal_api::GetLibraryState {})
                        .await
                        .ok()
                        .and_then(|state| state.library)
                        .and_then(|library| library.default_theme);
                    let menu = theme_menu(
                        &operator.text.text("status-default-theme-label"),
                        &themes,
                        current.as_deref(),
                        &operator.text.text("status-open-themes"),
                    );
                    operator.open_status_menu("status-default-theme-label", menu);
                });
            }
            _ => {}
        }
    }

    fn open_status_menu(&self, label: &str, menu: Vec<(MenuFlyoutItem, MenuAction)>) {
        let model = self.window.global::<OperatorModel<'_>>();
        let (items, actions): (Vec<_>, Vec<_>) = menu.into_iter().unzip();
        let checks = items.iter().any(|item| item.checked)
            || actions.iter().any(|action| {
                matches!(
                    action,
                    MenuAction::OpenLibrary(_)
                        | MenuAction::DefaultTheme(_)
                        | MenuAction::Screen(_)
                        | MenuAction::Sound(_)
                        | MenuAction::PreviewSound(_)
                )
            });
        self.status.borrow_mut().menu = actions;
        model.set_status_menu(ModelRc::new(VecModel::from(items)));
        model.set_status_menu_checks(checks);
        model.set_status_menu_label(SharedString::from(self.text.text(label)));
        model.set_status_menu_shown(model.get_status_menu_shown().wrapping_add(1));
    }

    /// A line of the open status bar menu was chosen.
    pub(super) fn status_menu_chosen(&self, index: i32) {
        let action = usize::try_from(index)
            .ok()
            .and_then(|index| self.status.borrow().menu.get(index).cloned());
        match action {
            Some(MenuAction::OpenLibrary(path)) => {
                self.dispatch(opal_api::OpenLibrary { path }.into());
            }
            Some(MenuAction::OpenOtherLibrary) => self.choose_library(false),
            Some(MenuAction::NewLibrary) => self.choose_library(true),
            Some(MenuAction::LibrarySettings) => {
                self.open_settings();
                self.window
                    .global::<crate::SettingsModel<'_>>()
                    .set_page(super::settings::LIBRARIES_PAGE);
            }
            Some(MenuAction::DefaultTheme(theme)) => {
                self.dispatch(opal_api::SetDefaultTheme { theme }.into());
            }
            Some(MenuAction::OpenThemes) => {
                if let Some(descriptor) = opal_api::registry().get("layout.show_panel") {
                    self.run(descriptor, serde_json::json!({ "panel": "themes" }), false);
                }
            }
            Some(MenuAction::Screen(row)) => self.choose_screen(row),
            Some(MenuAction::Identify) => self.dispatch(opal_api::IdentifyScreens {}.into()),
            Some(MenuAction::Sound(row)) => self.choose_sound(row),
            Some(MenuAction::PreviewSound(row)) => self.choose_preview_sound(row),
            Some(MenuAction::Nothing) | None => {}
        }
    }

    /// Shows the sound output in the status bar: `chosen` (`None`, the
    /// computer's default) among the outputs `listed`. A chosen output
    /// that has gone is said once in a message; sound plays through the
    /// default until it comes back. While one is chosen, the outputs are
    /// looked at again every few seconds, to notice it going.
    pub(super) fn show_sound_status(
        &self,
        chosen: Option<&str>,
        preview: Option<&str>,
        listed: &[String],
    ) {
        let default = self.text.text("live-sound-default");
        let shown = |chosen: Option<&str>| {
            let missing =
                chosen.filter(|name| !listed.is_empty() && !listed.iter().any(|o| o == name));
            match (chosen, missing) {
                (_, Some(_)) | (None, _) => (default.clone(), missing.is_some()),
                (Some(name), None) => (name.to_owned(), false),
            }
        };
        let missing = chosen.filter(|name| !listed.is_empty() && !listed.iter().any(|o| o == name));
        let warn = {
            let mut view = self.status.borrow_mut();
            view.sound = Some(shown(chosen));
            view.preview_sound = Some(shown(preview));
            let warn = missing.is_some() && view.sound_missing.as_deref() != missing;
            view.sound_missing = missing.map(str::to_owned);
            warn
        };
        if warn && let Some(name) = missing {
            self.show_message(
                &self
                    .text
                    .text_with("status-sound-missing", &[("device", name)]),
                false,
            );
        }
        self.show_status_bar();
        if (chosen.is_some() || preview.is_some()) && !self.status.borrow().sound_watch {
            self.status.borrow_mut().sound_watch = true;
            let operator = std::rc::Rc::downgrade(&self.rc());
            slint::Timer::single_shot(std::time::Duration::from_secs(10), move || {
                if let Some(operator) = operator.upgrade() {
                    operator.status.borrow_mut().sound_watch = false;
                    let again = operator.clone();
                    spawn(async move { again.refresh_outputs().await });
                }
            });
        }
    }

    /// The library's themes that can be its default: id, title and use,
    /// by title.
    pub(super) async fn default_theme_choices(&self) -> Vec<(String, String, Option<String>)> {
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
                    .map(|hit| (hit.item.id, hit.item.title, hit.item.theme_for))
                    .collect()
            },
        )
    }

    /// Learns the library's default theme's title again, for the status
    /// bar while nothing is live.
    pub(super) async fn refresh_default_theme(&self) {
        let default = self
            .core
            .ask(opal_api::GetLibraryState {})
            .await
            .ok()
            .and_then(|state| state.library)
            .and_then(|library| library.default_theme);
        let title = match default {
            Some(id) => self
                .default_theme_choices()
                .await
                .into_iter()
                .find(|(theme, _, _)| *theme == id)
                .map(|(_, title, _)| title),
            None => None,
        };
        self.status.borrow_mut().default_theme = title;
        self.show_status_bar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(id: &str, use_for: Option<&str>) -> (String, String, Option<String>) {
        (id.into(), id.to_uppercase(), use_for.map(Into::into))
    }

    fn known(path: &str, name: Option<&str>, open: bool) -> opal_api::KnownLibrary {
        opal_api::KnownLibrary {
            path: path.into(),
            name: name.map(Into::into),
            open,
            shared: false,
            versions_to_keep: 10,
            require_contributor_name: false,
        }
    }

    #[test]
    fn the_library_menu_lists_every_library_then_the_ways_to_another() {
        let libraries = [
            known("/libs/sunday", Some("Sunday"), true),
            known("/libs/youth", Some("Youth"), false),
            known("/Volumes/Old/christmas", None, false),
        ];
        let menu = library_menu(&libraries, &|key| key.to_owned());
        let shown: Vec<(&str, bool, bool)> = menu
            .iter()
            .map(|(item, _)| (item.text.as_str(), item.checked, item.enabled))
            .collect();
        assert_eq!(
            shown,
            [
                ("Sunday", true, true),
                ("Youth", false, true),
                ("christmas", false, false),
                ("", false, false),
                ("library-panel-open-other", false, true),
                ("library-panel-create", false, true),
                ("", false, false),
                ("status-library-settings", false, true),
            ]
        );
        // The open library is chosen already; a missing one can't be.
        assert_eq!(menu[0].1, MenuAction::Nothing);
        assert_eq!(menu[1].1, MenuAction::OpenLibrary("/libs/youth".into()));
        assert_eq!(menu[2].1, MenuAction::Nothing);
        assert_eq!(menu[1].0.tooltip.as_str(), "Youth\n/libs/youth");
        assert_eq!(menu[5].1, MenuAction::NewLibrary);
    }

    #[test]
    fn the_library_menu_without_libraries_starts_with_the_ways_to_one() {
        let menu = library_menu(&[], &|key| key.to_owned());
        assert_eq!(menu[0].1, MenuAction::OpenOtherLibrary);
        assert_eq!(menu.len(), 4);
    }

    #[test]
    fn the_theme_menu_offers_themes_for_everything_or_songs_and_presentations() {
        let themes = [
            theme("a", None),
            theme("b", Some("all")),
            theme("c", Some("bible")),
            theme("d", Some("songsAndPresentations")),
            theme("e", Some("songs")),
            theme("f", Some("countdown")),
        ];
        let menu = theme_menu("Default theme", &themes, Some("d"), "Open Themes tab");
        let shown: Vec<(String, bool)> = menu
            .iter()
            .map(|(item, _)| (item.text.to_string(), item.checked))
            .collect();
        assert_eq!(
            shown,
            [
                ("Default theme".to_owned(), false),
                ("A".to_owned(), false),
                ("B".to_owned(), false),
                ("D".to_owned(), true),
                (String::new(), false),
                ("Open Themes tab".to_owned(), false),
            ]
        );
        assert!(menu[0].0.heading);
        assert!(menu[4].0.separator);
        assert_eq!(menu[3].1, MenuAction::DefaultTheme(Some("d".into())));
        assert_eq!(menu[5].1, MenuAction::OpenThemes);
    }
}
