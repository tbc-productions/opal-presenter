//! Who wrote an item and when (`history`), the version hash and the
//! arrangement hash, and the library settings for versions.

use opal_model::{Item, ItemHistory, LibraryManifest, Timestamp, arrangement_hash, version_hash};
use serde_json::{Value, json};

fn song_json() -> Value {
    json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f10", "kind": "song",
        "title": "Sample", "created": "2026-12-01T09:00:00+11:00",
        "modified": "2026-12-01T09:00:00+11:00", "core": {}, "metadata": {},
        "content": {
            "sections": [
                {"id": "v1", "type": "verse", "slides": [["Amber river"], ["Quiet harbour"]]},
                {"id": "c", "type": "chorus", "slides": [["Silver window"]]}
            ],
            "variations": [
                {"id": "youth", "name": "Youth band", "order": ["v1", "c", "c"], "key": "G"}
            ]
        },
        "assets": [{
            "path": "media/2026/12/river.jpg",
            "blake3": "0000000000000000000000000000000000000000000000000000000000000001"
        }]
    })
}

fn load(value: &Value) -> Item {
    Item::from_slice(&serde_json::to_vec(value).unwrap())
        .unwrap()
        .item
}

fn round_trip(item: &Item) -> Item {
    Item::from_slice(&item.to_canonical_bytes()).unwrap().item
}

#[test]
fn an_item_without_history_has_none_and_writes_none() {
    let item = load(&song_json());
    assert_eq!(item.history, None);
    let text = item.to_canonical_string();
    assert!(!text.contains("\"history\""), "{text}");
}

#[test]
fn history_round_trips_and_keeps_unknown_fields() {
    let mut file = song_json();
    file["history"] = json!({
        "by": "Sarah Nguyen", "at": "2026-12-08T09:14:03Z",
        "copied": {"from": "My library", "by": "Grace Lee", "at": "2026-12-08T10:00:00Z",
                   "futureCopy": 1},
        "futureField": true
    });
    let item = load(&file);
    let history = item.history.clone().unwrap();
    assert_eq!(history.by.as_deref(), Some("Sarah Nguyen"));
    let copied = history.copied.unwrap();
    assert_eq!(copied.from, "My library");
    assert_eq!(copied.by.as_deref(), Some("Grace Lee"));
    let again = round_trip(&item);
    assert_eq!(again, item);
    let text = item.to_canonical_string();
    assert!(
        text.contains("futureField") && text.contains("futureCopy"),
        "{text}"
    );
}

#[test]
fn the_version_hash_ignores_who_when_and_where_files_sit() {
    let first = load(&song_json());
    let mut second = first.clone();
    second.history = Some(ItemHistory {
        by: Some("Tom Walker".into()),
        at: Some(Timestamp::from("2026-12-09T08:00:00Z")),
        ..ItemHistory::default()
    });
    second.modified = Some(Timestamp::from("2026-12-09T08:00:00Z"));
    second.assets[0].path = "media/2027/01/river.jpg".into();
    assert_eq!(version_hash(&first), version_hash(&second));
}

#[test]
fn the_version_hash_changes_with_words_files_and_unknown_fields() {
    let base = load(&song_json());
    let hash = version_hash(&base);

    let mut words = song_json();
    words["content"]["sections"][0]["slides"][0] = json!(["Amber rivers"]);
    assert_ne!(version_hash(&load(&words)), hash);

    let mut file = song_json();
    file["assets"][0]["blake3"] =
        json!("0000000000000000000000000000000000000000000000000000000000000002");
    assert_ne!(version_hash(&load(&file)), hash);

    let mut unknown = song_json();
    unknown["futureField"] = json!(1);
    assert_ne!(version_hash(&load(&unknown)), hash);
}

#[test]
fn the_version_hash_survives_a_round_trip() {
    let item = load(&song_json());
    assert_eq!(version_hash(&item), version_hash(&round_trip(&item)));
    assert_eq!(version_hash(&item).as_str().len(), 64);
    assert_eq!(version_hash(&item).short().len(), 8);
}

#[test]
fn the_arrangement_hash_ignores_notes_but_not_the_order_or_key() {
    let item = load(&song_json());
    let youth = &item.body.lyrics().unwrap().variations[0];
    let hash = arrangement_hash(youth);

    let mut noted = youth.clone();
    noted.extra.insert("notes".into(), json!("Capo 2"));
    assert_eq!(arrangement_hash(&noted), hash);

    let mut keyed = youth.clone();
    keyed.key = Some("A".into());
    assert_ne!(arrangement_hash(&keyed), hash);

    let mut ordered = youth.clone();
    ordered.order = Some(vec!["v1".into(), "c".into()]);
    assert_ne!(arrangement_hash(&ordered), hash);
}

#[test]
fn library_version_settings_default_and_round_trip() {
    let plain = json!({"format": "opal-library", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f11", "name": "St Peter’s shared"});
    let loaded = LibraryManifest::from_slice(&serde_json::to_vec(&plain).unwrap()).unwrap();
    let manifest: &LibraryManifest = &loaded.manifest;
    assert!(!manifest.shared);
    assert_eq!(manifest.versions_to_keep(), 10);
    assert!(!manifest.require_contributor_name);
    let text = loaded.manifest.to_canonical_string();
    assert!(
        !text.contains("versionsToKeep") && !text.contains("\"shared\":"),
        "{text}"
    );

    let mut set = plain.clone();
    set["shared"] = json!(true);
    set["versionsToKeep"] = json!(70);
    set["requireContributorName"] = json!(true);
    let loaded = LibraryManifest::from_slice(&serde_json::to_vec(&set).unwrap()).unwrap();
    assert!(loaded.manifest.shared);
    assert_eq!(loaded.manifest.versions_to_keep(), 50);
    assert!(loaded.manifest.require_contributor_name);
    let text = loaded.manifest.to_canonical_string();
    assert!(text.contains("\"versionsToKeep\": 70"), "{text}");
}
