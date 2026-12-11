//! What a new service is called, and when it is.
//!
//! A new service is dated the next day services are usually on (Settings ›
//! Service: a weekday and a starting time, or today), and named from a
//! pattern with placeholders in braces:
//!
//! | Placeholder     | Gives                              |
//! |-----------------|------------------------------------|
//! | `{weekday}`     | Sunday                             |
//! | `{date}`        | 6 December                         |
//! | `{day}`         | 6                                  |
//! | `{month}`       | December                           |
//! | `{year}`        | 2026                               |
//! | `{time}`        | 10:00 am                           |
//! | `{time of day}` | morning, afternoon or evening      |
//!
//! Placeholders ignore case and extra spaces inside the braces; others are
//! left as written, and `{{` and `}}` are literal braces. The words come
//! from the interface's language (`service-name-*` in `service.ftl`). The
//! standard pattern, `{weekday} {date} {time}`, gives "Sunday 6
//! December 9:00 am".

use jiff::civil::{Date, DateTime, Time};
use opal_api::{ItemDefaults, ServiceDay};

thread_local! {
    /// The words names are made of, in the interface's language.
    static WORDS: Option<opal_i18n::Localiser> = opal_i18n::Localiser::new(
        opal_i18n::DEFAULT_LOCALE,
        &[include_str!("../../../i18n/en-AU/service.ftl")],
    )
    .ok();
}

/// How long after a service starts a new one is still dated that day,
/// rather than a week later: someone making it during the service, or just
/// after, means today's.
const STILL_ON_HOURS: i64 = 3;

/// Every placeholder, as written in a pattern.
pub const PLACEHOLDERS: [&str; 7] = [
    "weekday",
    "date",
    "day",
    "month",
    "year",
    "time",
    "time of day",
];

/// When a service made at `now` is: the next `day` at `time` (today if it
/// is that day and the service started less than three hours ago), or, for
/// [`ServiceDay::Today`], now.
#[must_use]
pub fn occasion(now: DateTime, day: ServiceDay, time: &str) -> DateTime {
    let weekday = match day {
        ServiceDay::Today => return now,
        ServiceDay::Monday => jiff::civil::Weekday::Monday,
        ServiceDay::Tuesday => jiff::civil::Weekday::Tuesday,
        ServiceDay::Wednesday => jiff::civil::Weekday::Wednesday,
        ServiceDay::Thursday => jiff::civil::Weekday::Thursday,
        ServiceDay::Friday => jiff::civil::Weekday::Friday,
        ServiceDay::Saturday => jiff::civil::Weekday::Saturday,
        ServiceDay::Sunday => jiff::civil::Weekday::Sunday,
    };
    let start = parse_time(time).unwrap_or_else(|| Time::constant(9, 0, 0, 0));
    let ahead = i64::from(now.date().weekday().until(weekday));
    let mut date = add_days(now.date(), ahead);
    if ahead == 0 {
        let over = date
            .to_datetime(start)
            .checked_add(jiff::Span::new().hours(STILL_ON_HOURS))
            .unwrap_or(DateTime::MAX);
        if now >= over {
            date = add_days(date, 7);
        }
    }
    date.to_datetime(start)
}

fn add_days(date: Date, days: i64) -> Date {
    date.checked_add(jiff::Span::new().days(days))
        .unwrap_or(date)
}

/// `HH:MM` (24-hour) as a time, if it is one.
#[must_use]
pub fn parse_time(text: &str) -> Option<Time> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: i8 = hour.trim().parse().ok()?;
    let minute: i8 = minute.trim().parse().ok()?;
    Time::new(hour, minute, 0, 0).ok()
}

/// `pattern` filled in for a service at `at`. An empty pattern, or one
/// that comes out empty, gives the standard name.
#[must_use]
pub fn name(pattern: &str, at: DateTime) -> String {
    let pattern = if pattern.trim().is_empty() {
        opal_api::DEFAULT_SERVICE_NAME
    } else {
        pattern
    };
    let filled = fill(pattern, at);
    let tidy = filled.split_whitespace().collect::<Vec<_>>().join(" ");
    if tidy.is_empty() {
        fill(opal_api::DEFAULT_SERVICE_NAME, at)
    } else {
        tidy
    }
}

/// The name, date (`YYYY-MM-DD`) and starting time (`HH:MM`) of a service
/// made at `now` with these defaults.
#[must_use]
pub fn new_service(defaults: &ItemDefaults, now: DateTime) -> (String, String, String) {
    let at = occasion(now, defaults.service_day, &defaults.service_time);
    (
        name(&defaults.service_name, at),
        at.date().to_string(),
        format!("{:02}:{:02}", at.hour(), at.minute()),
    )
}

/// The time on this computer's clock, to the minute.
#[must_use]
pub fn now() -> DateTime {
    let now = jiff::ZonedDateTime::now().datetime();
    now.date()
        .to_datetime(Time::constant(now.hour(), now.minute(), 0, 0))
}

fn fill(pattern: &str, at: DateTime) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find(['{', '}']) {
        out.push_str(&rest[..open]);
        let tail = &rest[open..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if tail.starts_with('{')
            && let Some(close) = tail.find('}')
            && let Some(value) = placeholder(&tail[1..close], at)
        {
            out.push_str(&value);
            rest = &tail[close + 1..];
            continue;
        }
        out.push_str(&tail[..1]);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// What placeholder `name` gives for a service at `at`, if it is one.
fn placeholder(name: &str, at: DateTime) -> Option<String> {
    let key = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let month = || words("service-name-month", &[("month", MONTHS[month_index(at)])]);
    Some(match key.as_str() {
        "weekday" => words(
            "service-name-weekday",
            &[(
                "weekday",
                WEEKDAYS[usize::try_from(at.date().weekday().to_monday_zero_offset()).unwrap_or(0)],
            )],
        ),
        "date" => words(
            "service-name-date",
            &[("day", &at.day().to_string()), ("month", &month())],
        ),
        "day" => at.day().to_string(),
        "month" => month(),
        "year" => at.year().to_string(),
        "time" => {
            let hour = at.hour();
            let twelve = match hour % 12 {
                0 => 12,
                h => h,
            };
            words(
                "service-name-time",
                &[
                    ("hour", &twelve.to_string()),
                    ("minute", &format!("{:02}", at.minute())),
                    ("period", if hour < 12 { "am" } else { "pm" }),
                ],
            )
        }
        "time of day" => words(
            "service-name-time-of-day",
            &[(
                "part",
                match at.hour() {
                    0..12 => "morning",
                    12..17 => "afternoon",
                    _ => "evening",
                },
            )],
        ),
        _ => return None,
    })
}

/// What date fields show for a service whose `core` says when it is: its
/// own date and time, or without one (or with no service), the next
/// service day at the usual time from `defaults` (Settings › Service).
/// Never the computer's own date.
#[must_use]
pub fn fields_for(
    core: Option<&opal_model::service::ServiceCore>,
    defaults: &ItemDefaults,
) -> opal_model::text::FieldValues {
    let (date, time) = core.and_then(service_when).unwrap_or_else(|| {
        let at = occasion(now(), defaults.service_day, &defaults.service_time);
        (at.date(), Some(at.time()))
    });
    date_fields(date, time)
}

/// What a slide's date fields show for a service on `date` starting at
/// `time` (`None` when it has no time: `time` fields show nothing), in each
/// format, in the interface's language.
#[must_use]
pub fn date_fields(date: Date, time: Option<Time>) -> opal_model::text::FieldValues {
    let at = date.to_datetime(time.unwrap_or(Time::midnight()));
    let weekday = placeholder("weekday", at).unwrap_or_default();
    let month = words("service-name-month", &[("month", MONTHS[month_index(at)])]);
    let day = at.day().to_string();
    let year = at.year().to_string();
    let number = at.month().to_string();
    let parts = [
        ("weekday", weekday.as_str()),
        ("day", day.as_str()),
        ("month", month.as_str()),
        ("year", year.as_str()),
        ("number", number.as_str()),
    ];
    let mut values = opal_model::text::FieldValues::default();
    let mut put = |format: &str, text: String| {
        values.date.insert(format.to_owned(), text);
    };
    put(
        "weekday_day_month",
        words("field-date-weekday-day-month", &parts),
    );
    put("day_month_year", words("field-date-day-month-year", &parts));
    put(
        "weekday_day_month_year",
        words("field-date-weekday-day-month-year", &parts),
    );
    put("short", words("field-date-short", &parts));
    put("weekday", weekday.clone());
    if time.is_some() {
        put("time", placeholder("time", at).unwrap_or_default());
    }
    values
}

/// The date and starting time a service's `core` gives, if its date reads.
#[must_use]
pub fn service_when(core: &opal_model::service::ServiceCore) -> Option<(Date, Option<Time>)> {
    let date: Date = core.date.as_deref()?.trim().parse().ok()?;
    Some((date, core.time.as_deref().and_then(parse_time)))
}

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn month_index(at: DateTime) -> usize {
    usize::try_from(at.month() - 1).unwrap_or(0).min(11)
}

/// The title of a new loop that wasn't given one: "Loop".
#[must_use]
pub fn loop_title() -> String {
    Some(words("service-loop-title", &[]))
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| "Loop".to_owned())
}

fn words(id: &str, args: &[(&str, &str)]) -> String {
    WORDS.with(|words| {
        words
            .as_ref()
            .map_or_else(String::new, |words| words.text_with(id, args))
    })
}

/// A service's title as a file name: the characters files can't have
/// become spaces; "Service" when nothing is left.
#[must_use]
pub fn file_name(title: &str) -> String {
    let safe: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = safe.trim_matches('.').trim().to_owned();
    if safe.is_empty() {
        "Service".to_owned()
    } else {
        safe
    }
}

/// The folder services are saved in to begin with: `chosen` (Settings ›
/// Service), or the Documents folder when it is empty.
#[must_use]
pub fn default_folder(chosen: &str) -> std::path::PathBuf {
    let chosen = chosen.trim();
    if chosen.is_empty() {
        opal_dirs::documents_dir().unwrap_or_else(std::env::temp_dir)
    } else {
        std::path::PathBuf::from(chosen)
    }
}

/// The title a service takes from its file: the file's name without
/// `.opal-service`.
#[must_use]
pub fn title_of(path: &std::path::Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let title = name
        .strip_suffix(".opal-service")
        .or_else(|| path.file_stem().and_then(|s| s.to_str()))
        .unwrap_or(name);
    (!title.trim().is_empty()).then(|| title.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn the_standard_name_reads_like_a_sunday_morning() {
        // Tuesday 1 December 2026, mid-morning.
        let now = date(2026, 12, 1).at(9, 30, 0, 0);
        let (title, day, time) = new_service(&ItemDefaults::default(), now);
        assert_eq!(title, "Sunday 6 December 9:00 am");
        assert_eq!(day, "2026-12-06");
        assert_eq!(time, "09:00");
    }

    #[test]
    fn every_placeholder_fills_in() {
        let at = date(2027, 1, 3).at(18, 5, 0, 0);
        assert_eq!(
            name(
                "{weekday}|{date}|{day}|{month}|{year}|{time}|{time of day}",
                at
            ),
            "Sunday|3 January|3|January|2027|6:05 pm|evening"
        );
        assert_eq!(name("{ Time  Of Day }", at), "evening");
        assert_eq!(name("{time}", date(2027, 1, 3).at(0, 0, 0, 0)), "12:00 am");
        assert_eq!(
            name("{time of day}", date(2027, 1, 3).at(12, 0, 0, 0)),
            "afternoon"
        );
    }

    #[test]
    fn other_braces_are_kept() {
        let at = date(2026, 12, 6).at(10, 0, 0, 0);
        assert_eq!(name("Youth {night} {{date}}", at), "Youth {night} {date}");
        assert_eq!(name("Carols {date", at), "Carols {date");
        assert_eq!(name("  ", at), "Sunday 6 December 10:00 am");
        assert_eq!(name("Prayer   {weekday} ", at), "Prayer Sunday");
    }

    #[test]
    fn a_service_today_stays_today_until_it_is_over() {
        let sunday = date(2026, 12, 6);
        let made = |hour| occasion(sunday.at(hour, 0, 0, 0), ServiceDay::Sunday, "10:00");
        assert_eq!(made(8).date(), sunday);
        assert_eq!(made(12).date(), sunday);
        assert_eq!(made(13).date(), date(2026, 12, 13));
        // The usual day just past: next week.
        assert_eq!(
            occasion(
                date(2026, 12, 7).at(8, 0, 0, 0),
                ServiceDay::Sunday,
                "10:00"
            )
            .date(),
            date(2026, 12, 13)
        );
        // Today: now, to the minute given.
        let now = date(2026, 12, 2).at(19, 45, 0, 0);
        assert_eq!(occasion(now, ServiceDay::Today, "10:00"), now);
        // A time that isn't one: 9:00.
        assert_eq!(
            occasion(now, ServiceDay::Friday, "late").time(),
            Time::constant(9, 0, 0, 0)
        );
    }
}
