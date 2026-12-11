//! Section colours: each type of section (verse, chorus…) is shown in a
//! colour of its own, in the editor, Preview, Live and the service. Opal
//! has its own colours; this computer can change them
//! (`settings.set_section_colours`, on the Songs page of the settings).

use std::collections::BTreeMap;

use opal_api::GetSettings;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::Operator;
use super::editor::SECTION_TYPES;
use crate::SectionColours;

/// Opal's own colour for each type in [`SECTION_TYPES`], as in
/// `SectionColours` in `theme.slint`.
pub(super) const DEFAULTS: [&str; 9] = [
    "#3f7fc8", "#d0514c", "#d98a2b", "#8a5ad0", "#2a978a", "#5b6a80", "#c0559a", "#5f9a37",
    "#767a85",
];

/// A colour written `#rrggbb` (or without the `#`), in any case.
pub(super) fn parse(text: &str) -> Option<slint::Color> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some(slint::Color::from_rgb_u8(part(0)?, part(2)?, part(4)?))
}

/// `colour` as `#rrggbb`.
pub(super) fn hex(colour: slint::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        colour.red(),
        colour.green(),
        colour.blue()
    )
}

/// Each type's colour as `#rrggbb`, in [`SECTION_TYPES`] order: this
/// computer's where it has one, otherwise Opal's own.
pub(super) fn colours(changed: &BTreeMap<String, String>) -> Vec<String> {
    SECTION_TYPES
        .iter()
        .zip(DEFAULTS)
        .map(|(section_type, default)| {
            changed
                .get(*section_type)
                .filter(|colour| parse(colour).is_some())
                .map_or_else(|| default.to_owned(), Clone::clone)
        })
        .collect()
}

/// A list of colours for Slint.
pub(super) fn model(colours: &[String]) -> ModelRc<slint::Color> {
    ModelRc::new(VecModel::from(
        colours
            .iter()
            .map(|colour| parse(colour).unwrap_or_default())
            .collect::<Vec<_>>(),
    ))
}

impl Operator {
    /// Reads this computer's section colours and shows them.
    pub(super) async fn refresh_section_colours(&self) {
        if let Ok(settings) = self.core.ask(GetSettings {}).await {
            self.show_section_colours(&settings.section_colours);
        }
    }

    /// Shows sections in these colours (changed from Opal's own, by type)
    /// in both windows: each window has its own copy of the colours.
    pub(super) fn show_section_colours(&self, changed: &BTreeMap<String, String>) {
        let colours = model(&colours(changed));
        self.window
            .global::<SectionColours<'_>>()
            .set_colours(colours.clone());
        self.editor_window
            .global::<SectionColours<'_>>()
            .set_colours(colours);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_typed_as_hex() {
        let colour = parse(" #3F7fc8 ").unwrap();
        assert_eq!(hex(colour), "#3f7fc8");
        assert_eq!(parse("3f7fc8"), Some(colour));
        for bad in ["", "#3f7fc", "#3f7fc8a", "blue!!", "#3f7fçå"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn changed_colours_replace_opal_s_own() {
        let changed = BTreeMap::from([
            ("chorus".to_owned(), "#123456".to_owned()),
            ("verse".to_owned(), "not a colour".to_owned()),
        ]);
        let colours = colours(&changed);
        assert_eq!(colours.len(), SECTION_TYPES.len());
        assert_eq!(colours[0], DEFAULTS[0]);
        assert_eq!(colours[1], "#123456");
        assert!(DEFAULTS.iter().all(|c| parse(c).is_some()));
    }
}
