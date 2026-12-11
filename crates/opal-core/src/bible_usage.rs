//! `bible.usage`: which services have passages from a Bible, so removing it
//! can say what it leaves without words.
//!
//! Services are files of their own, saved anywhere, so only those Opal
//! knows of are looked at: the open one and the recent ones. Their passages
//! carry the words they show, so they still show without the Bible, but
//! changing their verses needs it.

use std::path::Path;

use opal_api::BibleServiceUse;
use opal_model::Item;

/// Whether `service` has a passage from the Bible `bible`.
#[must_use]
pub fn uses(service: &Item, bible: &str) -> bool {
    service.body.service().is_some_and(|content| {
        content.entries.iter().any(|entry| {
            entry.passage.as_ref().is_some_and(|passage| {
                [
                    Some(passage.bible.as_str()),
                    passage.second_bible.as_deref(),
                ]
                .into_iter()
                .flatten()
                .any(|id| id == bible)
            })
        })
    })
}

/// The services that use `bible`: the open one (with its file, if it has
/// one) and then the recent service files, skipping the open one's file
/// and files that can't be read.
#[must_use]
pub fn services(
    bible: &str,
    open: Option<(Item, Option<String>)>,
    recent: &[String],
) -> Vec<BibleServiceUse> {
    let mut found = Vec::new();
    let open_path = open.as_ref().and_then(|(_, path)| path.clone());
    if let Some((service, path)) = open
        && uses(&service, bible)
    {
        found.push(BibleServiceUse {
            title: service.title,
            path,
        });
    }
    for path in recent {
        if open_path.as_deref() == Some(path.as_str()) {
            continue;
        }
        let Ok(reader) =
            opal_library::PackReader::open(Path::new(path), opal_library::PackLimits::default())
        else {
            continue;
        };
        if let Some(service) = reader
            .items
            .into_iter()
            .find(|item| item.body.service().is_some())
            && uses(&service, bible)
        {
            found.push(BibleServiceUse {
                title: service.title,
                path: Some(path.clone()),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use opal_model::service::{PassageRef, ServiceContent, ServiceEntry};

    fn service(passages: &[(&str, Option<&str>)]) -> Item {
        let content = ServiceContent {
            entries: passages
                .iter()
                .enumerate()
                .map(|(i, (bible, second))| ServiceEntry {
                    id: format!("e{i}"),
                    passage: Some(PassageRef {
                        bible: (*bible).to_owned(),
                        reference: "John 3:16".into(),
                        second_bible: second.map(str::to_owned),
                        ..PassageRef::default()
                    }),
                    ..ServiceEntry::default()
                })
                .collect(),
            ..ServiceContent::default()
        };
        Item::new(
            opal_model::ItemId::generate(),
            "Sunday",
            opal_model::Body::Service {
                core: opal_model::service::ServiceCore::default(),
                content,
            },
        )
    }

    #[test]
    fn a_service_uses_the_bibles_its_passages_read() {
        let sunday = service(&[("web", None), ("kjv", Some("bsb"))]);
        assert!(uses(&sunday, "web"));
        assert!(uses(&sunday, "bsb"));
        assert!(!uses(&sunday, "niv"));
        let found = services(
            "bsb",
            Some((sunday, None)),
            &["/nowhere.opal-service".into()],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Sunday");
        assert_eq!(found[0].path, None);
    }
}
