//! The sample service a tour of the main window shows, so the Service,
//! Preview and Live panels have something in them to point at.
//!
//! It lives in memory only: it never reaches the library or a service
//! file, and the service open before the tour comes back when it ends.

use opal_model::service::{PassageRef, ServiceContent, ServiceCore, ServiceEntry};
use opal_model::{Body, Item, ItemId};

/// Public-domain songs, each kept whole in its entry, so they show with no
/// library open.
const SONGS: [&str; 2] = [
    include_str!("tour/amazing-grace.opal"),
    include_str!("tour/holy-holy-holy.opal"),
];

/// The passage the sample service shows.
const PASSAGE: &str = "Psalm 23:1-3";

/// The service open while a tour of the main window shows: two songs with
/// a Bible passage between them, from `bible` (a Bible in the library, by
/// id). Titled and dated like a new service.
pub(crate) fn sample_service(title: String, date: Option<String>, bible: String) -> Item {
    let mut content = ServiceContent::default();
    let mut songs = SONGS.iter().filter_map(|text| {
        let item = Item::from_slice(text.as_bytes()).ok()?.item;
        let snapshot = serde_json::from_str(text).ok()?;
        Some((item, snapshot))
    });
    add_song(&mut content, songs.next());
    let passage = ServiceEntry::of_passage(
        content.new_entry_id(),
        PassageRef {
            bible,
            reference: PASSAGE.to_owned(),
            ..PassageRef::default()
        },
        PASSAGE,
    );
    content.entries.push(passage);
    add_song(&mut content, songs.next());
    Item::new(
        ItemId::generate(),
        title,
        Body::Service {
            core: ServiceCore {
                date,
                ..ServiceCore::default()
            },
            content,
        },
    )
}

/// Adds `song`, carrying its words in its entry.
fn add_song(content: &mut ServiceContent, song: Option<(Item, serde_json::Value)>) {
    if let Some((item, snapshot)) = song {
        // Not in the library, so the entry shows the words it carries.
        let mut entry = ServiceEntry::of_item(content.new_entry_id(), &item);
        entry.item = None;
        entry.snapshot = Some(snapshot);
        content.entries.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_holds_both_songs_and_a_passage() {
        let item = sample_service("Sunday".into(), None, "bsb".into());
        let content = item.body.service().expect("a service");
        assert_eq!(content.entries.len(), 3);
        let songs: Vec<_> = content
            .entries
            .iter()
            .filter_map(ServiceEntry::snapshot_item)
            .map(|song| song.title)
            .collect();
        assert_eq!(songs, ["Amazing Grace", "Holy, Holy, Holy"]);
        assert!(content.entries[1].is_passage());
    }
}
