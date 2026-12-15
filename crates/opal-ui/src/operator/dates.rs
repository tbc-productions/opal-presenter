//! The words of the date field and its calendar (Service properties), in
//! the interface's language.

use std::rc::Rc;

use opal_fluent::dates::{weekday, ymd_from_days};
use opal_i18n::Localiser;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::Operator;
use crate::DateTools;

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn month_key(month: u32) -> &'static str {
    MONTHS[usize::try_from(month.clamp(1, 12) - 1).unwrap_or(0)]
}

fn weekday_key(days: i32) -> &'static str {
    WEEKDAYS[usize::try_from(weekday(days)).unwrap_or(0)]
}

/// A date in the field, short: "Sun 6 Dec 2026".
fn short(text: &Localiser, days: i32) -> String {
    let (year, month, day) = ymd_from_days(days);
    let weekday = text.text_with("date-field-weekday", &[("weekday", weekday_key(days))]);
    let month = text.text_with("date-field-month", &[("month", month_key(month))]);
    text.text_with(
        "date-field-date",
        &[
            ("weekday", &weekday),
            ("day", &day.to_string()),
            ("month", &month),
            ("year", &year.to_string()),
        ],
    )
}

/// A date in full, for screen readers: "Sunday 6 December 2026".
fn spoken(text: &Localiser, days: i32) -> String {
    let (year, month, day) = ymd_from_days(days);
    let weekday = text.text_with("service-name-weekday", &[("weekday", weekday_key(days))]);
    let month = text.text_with("service-name-month", &[("month", month_key(month))]);
    text.text_with(
        "field-date-weekday-day-month-year",
        &[
            ("weekday", &weekday),
            ("day", &day.to_string()),
            ("month", &month),
            ("year", &year.to_string()),
        ],
    )
}

/// A month's heading: "December 2026".
fn month_title(text: &Localiser, year: i32, month: i32) -> String {
    let month = text.text_with(
        "service-name-month",
        &[("month", month_key(u32::try_from(month).unwrap_or(1)))],
    );
    text.text_with(
        "date-field-month-title",
        &[("month", &month), ("year", &year.to_string())],
    )
}

impl Operator {
    /// Fills the date field's words and helpers in the main window.
    pub(super) fn install_dates(&self) {
        let tools = self.window.global::<DateTools<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let text: Rc<Localiser> = Rc::clone(&self.text);
        tools.on_format(move |days| opal_crash::guard(|| short(&text, days).into()));
        let text: Rc<Localiser> = Rc::clone(&self.text);
        tools.on_spoken(move |days| opal_crash::guard(|| spoken(&text, days).into()));
        let text: Rc<Localiser> = Rc::clone(&self.text);
        tools.on_month_title(move |year, month| {
            opal_crash::guard(|| month_title(&text, year, month).into())
        });
        let headings: Vec<SharedString> = WEEKDAYS
            .iter()
            .map(|day| {
                self.text
                    .text_with("date-field-weekday-heading", &[("weekday", day)])
                    .into()
            })
            .collect();
        tools.set_weekdays(ModelRc::new(VecModel::from(headings)));
        tools.set_first_weekday(0);
        tools.set_previous_month(t("date-field-previous-month"));
        tools.set_next_month(t("date-field-next-month"));
        tools.set_calendar(t("date-field-calendar"));
        tools.set_clear(t("date-field-clear"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_their_names() {
        assert_eq!(weekday_key(20_793), "sun");
        assert_eq!(month_key(12), "dec");
        assert_eq!(month_key(1), "jan");
    }
}
