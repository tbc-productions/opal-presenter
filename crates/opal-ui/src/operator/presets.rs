//! The layout presets: Opal's three (Workspace, Prepare and Live) on the
//! rail and in View › Layout, then the operator's own in the menu, with the
//! one in use ticked; and Save current layout as…, Rename preset…, Delete
//! Preset and Reset layout. Each runs a `layout.*` command; the presets are
//! kept with the settings.

use opal_api::{DeleteLayoutPreset, LayoutPreset};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::Operator;
use super::library::folders::Asking;
use crate::{LayoutEntry, MainMenu};

/// The Fluent message naming each of Opal's presets.
pub(super) fn preset_title_id(preset: LayoutPreset) -> &'static str {
    match preset {
        LayoutPreset::Workspace => "menu-layout-workspace",
        LayoutPreset::Prepare => "menu-layout-prepare",
        LayoutPreset::Live => "menu-layout-live",
    }
}

impl Operator {
    /// Shows the presets in View › Layout and on the rail, marking
    /// `current`.
    pub(super) fn show_presets(&self, current: Option<&str>, saved: &[String]) {
        let menu = self.window.global::<MainMenu<'_>>();
        let entry = |name: &str, title: String| LayoutEntry {
            name: name.into(),
            title: title.into(),
            current: current == Some(name),
        };
        let builtins: Vec<LayoutEntry> = LayoutPreset::ALL
            .iter()
            .map(|preset| entry(preset.name(), self.text.text(preset_title_id(*preset))))
            .collect();
        let own: Vec<LayoutEntry> = saved.iter().map(|name| entry(name, name.clone())).collect();
        menu.set_layout_own(current.is_some_and(|c| saved.iter().any(|name| name == c)));
        menu.set_layout_presets(ModelRc::new(VecModel::from(builtins)));
        menu.set_layout_saved(ModelRc::new(VecModel::from(own)));
        let on_rail = current
            .and_then(|name| LayoutPreset::ALL.iter().position(|p| p.name() == name))
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1);
        self.window
            .global::<crate::OperatorModel<'_>>()
            .set_preset(on_rail);
        let mut view = self.view.borrow_mut();
        view.layout_preset = current.map(str::to_owned);
    }

    /// Shows the presets as the settings keep them.
    pub(super) fn refresh_presets(&self) {
        let operator = self.rc();
        super::spawn(async move {
            if let Ok(settings) = operator.core.ask(opal_api::GetSettings {}).await {
                let presets = settings.layout_presets;
                let saved: Vec<String> = presets.saved.into_iter().map(|s| s.name).collect();
                operator.show_presets(presets.current.as_deref(), &saved);
            }
        });
    }

    /// Asks for a name, then saves the panels as they are under it.
    pub(super) fn save_layout_as(&self) {
        let heading = self.text.text("menu-layout-save-as");
        self.open_prompt(Asking::SaveLayout, &heading, "");
    }

    /// Asks for a new name for the operator's preset in use.
    pub(super) fn rename_layout(&self) {
        let Some(current) = self.view.borrow().layout_preset.clone() else {
            return;
        };
        if LayoutPreset::named(&current).is_some() {
            return;
        }
        let heading = self.text.text("menu-layout-rename");
        self.open_prompt(
            Asking::RenameLayout {
                preset: current.clone(),
            },
            &heading,
            &current,
        );
    }

    /// Deletes the operator's preset in use.
    pub(super) fn delete_layout(&self) {
        let Some(current) = self.view.borrow().layout_preset.clone() else {
            return;
        };
        if LayoutPreset::named(&current).is_none() {
            self.dispatch(DeleteLayoutPreset { preset: current }.into());
        }
    }
}
