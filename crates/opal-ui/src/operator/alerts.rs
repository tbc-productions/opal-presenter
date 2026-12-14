//! Tools › Alerts… (F7): the saved alerts, a message with the name or
//! number for its `<>`, and Display. And the alert style, a page of
//! Settings. Everything runs through `alerts.*`, `live.show_alert`,
//! `live.hide_alert` and `settings.set_alert_style`.

use opal_api::{
    ALERT_PLACEHOLDER, AlertPosition, AlertStyle, Command, DeleteAlert, Event, LiveState,
    SaveAlert, SavedAlert, SetAlertStyle, ShowAlert,
};
use slint::{ComponentHandle, ModelRc, SharedString, StandardListViewItem, VecModel};

use super::{Operator, spawn};
use crate::{AlertStyleModel, AlertsModel, LiveModel, SettingsModel};

/// The Settings page the alert style is on.
pub(super) const ALERTS_PAGE: i32 = 6;

/// What the Alerts dialog and the style page hold.
#[derive(Default)]
pub(super) struct AlertsView {
    /// The saved alerts, in the list's order.
    saved: Vec<SavedAlert>,
    /// The style as the Settings dialog opened with it.
    style: AlertStyle,
}

/// The colour `#RRGGBB` (or `#RRGGBBAA` when `alpha`) names.
fn colour(text: &str, alpha: bool) -> Option<slint::Color> {
    let hex = text.trim().strip_prefix('#')?;
    if !(hex.len() == 6 || (alpha && hex.len() == 8)) || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let a = if hex.len() == 8 { byte(6)? } else { 255 };
    Some(slint::Color::from_argb_u8(a, byte(0)?, byte(2)?, byte(4)?))
}

fn position_index(position: AlertPosition) -> i32 {
    match position {
        AlertPosition::Top => 0,
        AlertPosition::Middle => 1,
        AlertPosition::Bottom => 2,
    }
}

fn position_of(index: i32) -> AlertPosition {
    match index {
        0 => AlertPosition::Top,
        1 => AlertPosition::Middle,
        _ => AlertPosition::Bottom,
    }
}

/// The style's size as the whole percentage the page shows.
fn size_percent(size: f64) -> i32 {
    #[allow(clippy::cast_possible_truncation, reason = "2 to 20")]
    let percent = size.round() as i32;
    percent.clamp(2, 20)
}

/// The style's band opacity as the whole percentage the page shows.
fn opacity_percent(opacity: f64) -> i32 {
    #[allow(clippy::cast_possible_truncation, reason = "0 to 100")]
    let percent = opacity.round() as i32;
    percent.clamp(0, 100)
}

/// `text` on one line, its runs of spaces and line breaks made single
/// spaces, as alerts are shown.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The font alerts are drawn in unless another is chosen.
const DEFAULT_FONT: &str = "Inter";

impl Operator {
    pub(super) fn set_alerts_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let model = self.window.global::<AlertsModel<'_>>();
        model.set_heading(t("alerts-heading"));
        model.set_message_label(t("alerts-message"));
        model.set_message_hint(t("alerts-message-hint"));
        model.set_value_label(t("alerts-value"));
        model.set_saved_label(t("alerts-saved"));
        model.set_empty_text(t("alerts-empty"));
        model.set_new_text(t("alerts-new"));
        model.set_save_text(t("alerts-save"));
        model.set_delete_text(t("alerts-delete"));
        model.set_style_text(t("alerts-style"));
        model.set_display_text(t("alerts-display"));
        model.set_on_air_label(t("alerts-on-air"));
        model.set_hide_text(t("alerts-hide"));
        {
            let weak = self.this.clone();
            model.on_open_requested(move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.open_alerts();
                    }
                });
            });
        }

        let style = self.window.global::<AlertStyleModel<'_>>();
        // The faint slide behind the sample alert: another slide's first
        // line, as the alert is the first slide's.
        let slides = crate::text::sample_slides(&self.text);
        style.set_sample_words(
            slides
                .get(1)
                .or(slides.first())
                .and_then(|slide| slide.lines().next())
                .unwrap_or_default()
                .into(),
        );
        style.set_look_heading(t("alert-style-look"));
        style.set_timing_heading(t("alert-style-timing"));
        style.set_position_label(t("alert-style-position"));
        style.set_positions(ModelRc::new(VecModel::from(vec![
            t("alert-style-top"),
            t("alert-style-middle"),
            t("alert-style-bottom"),
        ])));
        style.set_text_colour_label(t("alert-style-text-colour"));
        style.set_background_label(t("alert-style-background"));
        style.set_background_opacity_label(t("alert-style-background-opacity"));
        style.set_font_label(t("alert-style-font"));
        style.set_size_label(t("alert-style-size"));
        style.set_scroll_text(t("alert-style-scroll"));
        style.set_repeat_label(t("alert-style-repeat"));
        style.set_seconds_label(t("alert-style-seconds"));
        style.set_seconds_hint(t("alert-style-seconds-hint"));
        style.set_preview_label(t("alert-style-preview"));
        // On one line, as alerts are shown.
        let sample = one_line(&self.text.text("sample-alert"));
        style.set_sample_letters(i32::try_from(sample.chars().count()).unwrap_or(i32::MAX));
        style.set_sample(sample.into());
    }

    pub(super) fn connect_alerts(&self) {
        let model = self.window.global::<AlertsModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_close(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<AlertsModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            model.on_choose(move |index| opal_crash::guard(|| with(&|o| o.choose_alert(index))));
        }
        {
            let with = with.clone();
            model.on_message_edited(move |_| {
                opal_crash::guard(|| with(&Operator::alert_message_edited));
            });
        }
        {
            let with = with.clone();
            model.on_save_new(move || opal_crash::guard(|| with(&|o| o.save_alert(false))));
        }
        {
            let with = with.clone();
            model.on_save_changes(move || opal_crash::guard(|| with(&|o| o.save_alert(true))));
        }
        {
            let with = with.clone();
            model.on_delete(move || opal_crash::guard(|| with(&Operator::delete_alert)));
        }
        {
            let with = with.clone();
            model.on_display(move |close| opal_crash::guard(|| with(&|o| o.display_alert(close))));
        }
        {
            let with = with.clone();
            model.on_hide(move || {
                opal_crash::guard(|| with(&|o| o.dispatch(opal_api::HideAlert {}.into())));
            });
        }
        {
            let with = with.clone();
            model.on_open_style(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.window.global::<AlertsModel<'_>>().set_open(false);
                        o.window.global::<SettingsModel<'_>>().set_page(ALERTS_PAGE);
                        o.open_settings();
                    });
                });
            });
        }

        let style = self.window.global::<AlertStyleModel<'_>>();
        {
            let with = with.clone();
            style.on_text_colour_edited(move |text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        if let Some(colour) = colour(&text, false) {
                            o.window
                                .global::<AlertStyleModel<'_>>()
                                .set_text_swatch(colour);
                        }
                    });
                });
            });
        }
        style.on_background_edited(move |text| {
            opal_crash::guard(|| {
                with(&|o| {
                    if let Some(colour) = colour(&text, false) {
                        o.window
                            .global::<AlertStyleModel<'_>>()
                            .set_band_swatch(colour.into());
                    }
                });
            });
        });
    }

    /// Tools › Alerts… (F7): opens the dialog with the saved alerts and an
    /// empty message.
    pub(super) fn open_alerts(&self) {
        self.open_alerts_choosing(None, String::new());
    }

    /// Opens the dialog with saved alert `chosen` (if any) in the message
    /// and `value` for its `<>`.
    pub(super) fn open_alerts_choosing(&self, chosen: Option<usize>, value: String) {
        let operator = self.rc();
        spawn(async move {
            let saved = match operator.core.ask(opal_api::ListAlerts {}).await {
                Ok(list) => list.alerts,
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            let model = operator.window.global::<AlertsModel<'_>>();
            model.set_message(SharedString::new());
            model.set_value(value.into());
            model.set_has_placeholder(false);
            model.set_edited(false);
            operator.show_saved_alerts(saved, chosen);
            if let Some(index) = chosen.and_then(|i| i32::try_from(i).ok()) {
                operator.choose_alert(index);
            }
            if let Some(live) = operator.view.borrow().live.as_ref() {
                operator.show_alert_on_air(live);
            }
            model.set_open(true);
        });
    }

    /// Fills the dialog's list, choosing the alert at `chosen` (or none).
    fn show_saved_alerts(&self, saved: Vec<SavedAlert>, chosen: Option<usize>) {
        let model = self.window.global::<AlertsModel<'_>>();
        let rows: Vec<StandardListViewItem> = saved
            .iter()
            .map(|alert| StandardListViewItem::from(alert.text.as_str()))
            .collect();
        model.set_saved(ModelRc::new(VecModel::from(rows)));
        let chosen = chosen
            .filter(|&index| index < saved.len())
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1);
        self.alerts.borrow_mut().saved = saved;
        model.set_chosen(chosen);
        self.alert_message_edited();
    }

    /// A saved alert was chosen: its words go in the message.
    fn choose_alert(&self, index: i32) {
        let model = self.window.global::<AlertsModel<'_>>();
        let text = usize::try_from(index)
            .ok()
            .and_then(|i| self.alerts.borrow().saved.get(i).map(|a| a.text.clone()));
        let Some(text) = text else {
            return;
        };
        model.set_message(text.as_str().into());
        if !text.contains(ALERT_PLACEHOLDER) {
            model.set_value(SharedString::new());
        }
        self.alert_message_edited();
    }

    /// Works out what the message needs: a name or number, and whether it
    /// differs from the saved alert chosen.
    fn alert_message_edited(&self) {
        let model = self.window.global::<AlertsModel<'_>>();
        let message = model.get_message().to_string();
        model.set_has_placeholder(message.contains(ALERT_PLACEHOLDER));
        let chosen = usize::try_from(model.get_chosen())
            .ok()
            .and_then(|i| self.alerts.borrow().saved.get(i).map(|a| a.text.clone()));
        model.set_edited(chosen.is_some_and(|saved| saved != message.trim()));
    }

    /// Saves the message as a new alert, or (`changes`) over the one
    /// chosen, then chooses it.
    fn save_alert(&self, changes: bool) {
        let model = self.window.global::<AlertsModel<'_>>();
        let text = model.get_message().to_string();
        let chosen = usize::try_from(model.get_chosen()).ok();
        let id = if changes {
            let Some(id) =
                chosen.and_then(|i| self.alerts.borrow().saved.get(i).map(|a| a.id.clone()))
            else {
                return;
            };
            Some(id)
        } else {
            None
        };
        let operator = self.rc();
        spawn(async move {
            match operator
                .core
                .dispatch(SaveAlert {
                    alert: id.clone(),
                    text,
                })
                .await
            {
                Ok(receipt) => {
                    for event in receipt.events {
                        if let Event::AlertsChanged { alerts } = event {
                            let place = match &id {
                                Some(id) => alerts.iter().position(|a| a.id == *id),
                                None => alerts.len().checked_sub(1),
                            };
                            if let Some(text) =
                                place.and_then(|i| alerts.get(i)).map(|a| a.text.clone())
                            {
                                operator
                                    .window
                                    .global::<AlertsModel<'_>>()
                                    .set_message(text.into());
                            }
                            operator.show_saved_alerts(alerts, place);
                        }
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Deletes the saved alert chosen.
    fn delete_alert(&self) {
        let model = self.window.global::<AlertsModel<'_>>();
        let Some(id) = usize::try_from(model.get_chosen())
            .ok()
            .and_then(|i| self.alerts.borrow().saved.get(i).map(|a| a.id.clone()))
        else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(DeleteAlert { alert: id }).await {
                Ok(receipt) => {
                    for event in receipt.events {
                        if let Event::AlertsChanged { alerts } = event {
                            operator.show_saved_alerts(alerts, None);
                        }
                    }
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Shows the message over the live slide, with its `<>` filled in;
    /// `close` closes the dialog once it shows.
    fn display_alert(&self, close: bool) {
        let model = self.window.global::<AlertsModel<'_>>();
        let text = model.get_message().to_string();
        let value = model.get_value().to_string();
        let operator = self.rc();
        spawn(async move {
            let shown = operator
                .core
                .dispatch(ShowAlert {
                    text,
                    seconds: None,
                    alert: None,
                    value: (!value.trim().is_empty()).then_some(value),
                })
                .await;
            match shown {
                Ok(_) if close => operator.window.global::<AlertsModel<'_>>().set_open(false),
                Ok(_) => {}
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Another window or a remote changed the saved alerts.
    pub(super) fn alerts_event(&self, event: &Event) {
        if let Event::AlertsChanged { alerts } = event {
            let model = self.window.global::<AlertsModel<'_>>();
            // Keep the same alert chosen, by id.
            let chosen = usize::try_from(model.get_chosen()).ok().and_then(|i| {
                let id = self.alerts.borrow().saved.get(i).map(|a| a.id.clone())?;
                alerts.iter().position(|a| a.id == id)
            });
            self.show_saved_alerts(alerts.clone(), chosen);
        }
    }

    /// The alert on air, and those waiting, in the Live panel and the
    /// dialog.
    pub(super) fn show_alert_on_air(&self, live: &LiveState) {
        let waiting = if live.alerts_waiting.is_empty() {
            SharedString::new()
        } else {
            self.text
                .text_with(
                    "alerts-waiting",
                    &[("count", &live.alerts_waiting.len().to_string())],
                )
                .into()
        };
        self.window
            .global::<LiveModel<'_>>()
            .set_alert_waiting(waiting.clone());
        let model = self.window.global::<AlertsModel<'_>>();
        model.set_on_air(live.alert.clone().unwrap_or_default().into());
        model.set_waiting(waiting);
    }

    /// Puts `style` in the Settings page's draft, and keeps it to tell
    /// what changed.
    pub(super) fn show_alert_style(&self, style: &AlertStyle) {
        let model = self.window.global::<AlertStyleModel<'_>>();
        model.set_position(position_index(style.position));
        model.set_text_colour(style.text_colour.as_str().into());
        model.set_background(style.background.as_str().into());
        model.set_background_opacity(opacity_percent(style.background_opacity));
        // Opal's own font unless another is chosen.
        model.set_font(
            style
                .font
                .clone()
                .unwrap_or_else(|| DEFAULT_FONT.to_owned())
                .into(),
        );
        if self.editor.borrow().theme_editor.installed.is_none() {
            let installed = opal_render::fonts::installed_families();
            self.editor.borrow_mut().theme_editor.installed = Some(installed);
        }
        let fonts: Vec<slint::SharedString> = self
            .editor
            .borrow()
            .theme_editor
            .installed
            .iter()
            .flatten()
            .map(|name| name.as_str().into())
            .collect();
        let chosen = model.get_font();
        model.set_font_index(
            fonts
                .iter()
                .position(|name| name.eq_ignore_ascii_case(&chosen))
                .and_then(|at| i32::try_from(at).ok())
                .unwrap_or(-1),
        );
        model.set_fonts(slint::ModelRc::new(slint::VecModel::from(fonts)));
        model.set_size(size_percent(style.size));
        model.set_scroll(style.scroll);
        model.set_repeat(i32::try_from(style.repeat).unwrap_or(1).clamp(1, 10));
        model.set_seconds(i32::try_from(style.seconds).unwrap_or(0).clamp(0, 3600));
        if let Some(colour) = colour(&style.text_colour, false) {
            model.set_text_swatch(colour);
        }
        if let Some(colour) = colour(&style.background, true) {
            model.set_band_swatch(colour.into());
        }
        self.alerts.borrow_mut().style = style.clone();
    }

    /// Settings › Reset to defaults, for the alert style.
    pub(super) fn reset_alert_style(&self) {
        let opened = self.alerts.borrow().style.clone();
        self.show_alert_style(&AlertStyle::default());
        self.alerts.borrow_mut().style = opened;
    }

    /// The command that applies the page's changes, if anything changed;
    /// an error when a colour can't be read.
    pub(super) fn alert_style_change(&self) -> Result<Option<Command>, ()> {
        let model = self.window.global::<AlertStyleModel<'_>>();
        let text_colour = model.get_text_colour().trim().to_ascii_uppercase();
        let background = model.get_background().trim().to_ascii_uppercase();
        // A band colour with alpha from an earlier file still reads; the
        // colour picker gives #RRGGBB.
        if colour(&text_colour, false).is_none() || colour(&background, true).is_none() {
            return Err(());
        }
        let font = model.get_font().trim().to_owned();
        let draft = AlertStyle {
            position: position_of(model.get_position()),
            text_colour,
            background,
            background_opacity: f64::from(model.get_background_opacity()),
            font: (!font.is_empty() && font != DEFAULT_FONT).then_some(font),
            size: f64::from(model.get_size()),
            scroll: model.get_scroll(),
            repeat: u32::try_from(model.get_repeat()).unwrap_or(1),
            seconds: u32::try_from(model.get_seconds()).unwrap_or(0),
        };
        let opened = self.alerts.borrow().style.clone();
        let opened_size = f64::from(size_percent(opened.size));
        let opened_opacity = f64::from(opacity_percent(opened.background_opacity));
        let same = AlertStyle {
            size: opened_size,
            background_opacity: opened_opacity,
            ..opened.clone()
        } == draft;
        if same {
            return Ok(None);
        }
        let changed = |a: bool| a.then_some(());
        Ok(Some(
            SetAlertStyle {
                position: changed(draft.position != opened.position).map(|()| draft.position),
                text_colour: changed(draft.text_colour != opened.text_colour)
                    .map(|()| draft.text_colour.clone()),
                background: changed(draft.background != opened.background)
                    .map(|()| draft.background.clone()),
                background_opacity: changed(
                    (draft.background_opacity - opened_opacity).abs() > f64::EPSILON,
                )
                .map(|()| draft.background_opacity),
                font: changed(draft.font != opened.font)
                    .map(|()| draft.font.clone().unwrap_or_default()),
                size: changed((draft.size - opened_size).abs() > f64::EPSILON).map(|()| draft.size),
                scroll: changed(draft.scroll != opened.scroll).map(|()| draft.scroll),
                repeat: changed(draft.repeat != opened.repeat).map(|()| draft.repeat),
                seconds: changed(draft.seconds != opened.seconds).map(|()| draft.seconds),
            }
            .into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_with_and_without_alpha() {
        assert_eq!(
            colour("#FF0000", false),
            Some(slint::Color::from_argb_u8(255, 255, 0, 0))
        );
        assert_eq!(colour("#FF000080", false), None);
        assert_eq!(
            colour(" #FF000080 ", true),
            Some(slint::Color::from_argb_u8(128, 255, 0, 0))
        );
        assert_eq!(colour("red", true), None);
    }

    #[test]
    fn positions_round_trip() {
        for position in [
            AlertPosition::Top,
            AlertPosition::Middle,
            AlertPosition::Bottom,
        ] {
            assert_eq!(position_of(position_index(position)), position);
        }
        assert_eq!(size_percent(5.5), 6);
        assert_eq!(size_percent(40.0), 20);
        assert_eq!(opacity_percent(89.6), 90);
        assert_eq!(opacity_percent(140.0), 100);
    }

    #[test]
    fn the_sample_shows_on_one_line() {
        assert_eq!(
            one_line("Be Thou my vision, O Lord of my heart;\n  Naught be all else"),
            "Be Thou my vision, O Lord of my heart; Naught be all else"
        );
    }
}
