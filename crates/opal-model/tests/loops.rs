//! Loops, loop entries in services and date fields: written and read back
//! unchanged, unknown fields included.

use opal_model::loops::RepeatThen;
use opal_model::text::{FieldValues, Line, Run, RunBody};
use opal_model::{Body, Item};
use serde_json::{Value, json};

fn round_trip(value: &Value) -> Item {
    let bytes = serde_json::to_vec(value).unwrap();
    let item = Item::from_slice(&bytes).unwrap().item;
    let again = Item::from_slice(&item.to_canonical_bytes()).unwrap().item;
    assert_eq!(again, item);
    assert_eq!(
        serde_json::from_slice::<Value>(&item.to_canonical_bytes()).unwrap(),
        *value
    );
    item
}

#[test]
fn a_library_loop_keeps_everything() {
    let value = json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a31",
        "kind": "loop",
        "title": "Notices",
        "core": {"later": 1},
        "metadata": {},
        "content": {
            "defaults": {"seconds": 6, "transition": {"type": "fade", "duration": 0.6}, "zzz": true},
            "repeat": {"times": 2, "then": "sideways"},
            "items": [
                {"id": "i1", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a14", "title": "Welcome",
                 "seconds": 3, "pages": "1-2", "sound": false, "endsLoop": true, "glow": "soft"}
            ],
            "shuffle": false
        },
        "styleFallbacks": {},
        "assets": []
    });
    let item = round_trip(&value);
    let Body::Loop { content, .. } = &item.body else {
        panic!("a loop")
    };
    assert_eq!(content.repeat.rounds(), Some(2));
    // A `then` Opal doesn't know is kept, and shows as staying on the last.
    assert_eq!(content.repeat.then(), RepeatThen::Last);
    assert!((content.default_seconds() - 6.0).abs() < f64::EPSILON);
    assert!(content.items[0].ends_loop);
    assert_eq!(content.items[0].extra["glow"], "soft");
}

#[test]
fn a_service_keeps_its_loops_and_an_old_loop_name() {
    let value = json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a20",
        "kind": "service",
        "title": "Sunday",
        "core": {"date": "2026-12-06", "time": "10:00", "titleAuto": true},
        "metadata": {},
        "content": {
            "entries": [
                {"id": "e1", "type": "loop", "loop": {
                    "items": [{"id": "i1", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a14",
                               "title": "Welcome", "snapshot": {"x": 1}, "ownCopy": true}]
                 }, "title": "Before"},
                {"id": "e2", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a14", "loop": "loop1",
                 "title": "Welcome", "advance": {"seconds": 8, "loop": true}},
                {"id": "e3", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a31", "title": "Notices",
                 "snapshot": {"y": 2}, "useSnapshot": true, "ownCopy": true}
            ]
        },
        "styleFallbacks": {},
        "assets": []
    });
    let item = round_trip(&value);
    let Body::Service { core, content } = &item.body else {
        panic!("a service")
    };
    assert!(core.title_auto);
    let entries = &content.entries;
    assert!(entries[0].is_loop());
    assert!(entries[0].loop_content().unwrap().items[0].own_copy);
    // The old loop name leaves an ordinary entry, which still goes round
    // by itself.
    assert!(!entries[1].is_loop() && entries[1].loop_content().is_none());
    assert_eq!(entries[1].advance.as_ref().unwrap().looped, Some(true));
    assert!(entries[2].own_copy && entries[2].use_snapshot);
}

#[test]
fn a_date_field_is_a_run() {
    let line: Line = serde_json::from_value(json!([
        {"text": "Today is "},
        {"field": "date", "format": "short", "b": true}
    ]))
    .unwrap();
    let Line::Runs(runs) = &line else {
        panic!("runs")
    };
    assert_eq!(runs[1].body, RunBody::Field("date".into()));
    assert_eq!(runs[1].format.as_deref(), Some("short"));
    assert_eq!(
        serde_json::to_value(&line).unwrap(),
        json!([{"text": "Today is "}, {"field": "date", "format": "short", "b": true}])
    );
    // Never written as a plain line, even unformatted.
    let plain = Line::from_runs(vec![Run::text("On "), Run::field("date", None)]);
    assert!(matches!(plain, Line::Runs(_)));

    let mut values = FieldValues::default();
    values.date.insert("short".into(), "6/12/2026".into());
    values
        .date
        .insert("weekday_day_month".into(), "Sunday 6 December".into());
    assert_eq!(line.plain_text(), "Today is ");
    assert_eq!(line.shown_text(&values), "Today is 6/12/2026");
    // A format Opal doesn't know shows as the default; a field it doesn't
    // know shows nothing.
    assert_eq!(values.text("date", Some("lunar")), "Sunday 6 December");
    assert_eq!(values.text("weather", None), "");
}
