//! A song's cover slide: a first slide with its title, authors, copyright
//! and songbooks, shown before the words.
//!
//! Whether a song has one is the computer's choice (Settings › Songs) unless
//! the song says otherwise (`content.cover`). The slide is made when the
//! song is shown, never stored: its section is [`SECTION`], which no song's
//! sections use. A theme draws it with its master whose id is
//! [`MASTER`] if it has one; otherwise with the master the song would use,
//! with the words in the lyrics placeholder and the copyright footer left
//! empty, since the slide already says it.

use crate::ids::SectionId;
use crate::item::{Body, Item};
use crate::lyrics::SectionType;
use crate::resolve::{ResolvedSlide, ResolvedText, TextSource};
use crate::text::{Line, Marks, Run, RunBody};
use crate::theme::Footer;

/// The section a cover slide comes from.
pub const SECTION: &str = "opal-cover";

/// The id of the master a theme draws cover slides with.
pub const MASTER: &str = "cover";

/// How large the lines under the title are, beside the title.
const DETAIL_SIZE: f64 = 0.5;

/// Whether `item` is shown with a cover slide: its own choice, or else
/// `default` (the computer's). Only songs have one.
#[must_use]
pub fn wanted(item: &Item, default: bool) -> bool {
    match &item.body {
        Body::Song { content, .. } => content.cover.unwrap_or(default),
        _ => false,
    }
}

/// Whether `section` is a cover slide's.
#[must_use]
pub fn is_cover(section: &SectionId) -> bool {
    section.as_str() == SECTION
}

/// `item`'s cover slide: its title, then smaller lines for its authors,
/// copyright and songbooks (those it has). `None` for an item with no
/// title and nothing else to show.
#[must_use]
pub fn slide(item: &Item) -> Option<ResolvedSlide> {
    let footer = Footer::of_item(item, None);
    let mut lines = Vec::new();
    if !footer.title.is_empty() {
        lines.push(Line::Text(escape(&footer.title)));
    }
    let details = [
        (!footer.authors.is_empty()).then(|| footer.authors.join(", ")),
        footer.copyright.clone(),
        (!footer.songbooks.is_empty()).then(|| footer.songbooks.join(", ")),
    ];
    for detail in details.into_iter().flatten() {
        lines.push(Line::Runs(vec![Run {
            body: RunBody::Text(detail),
            format: None,
            style: None,
            marks: Marks {
                size: Some(DETAIL_SIZE),
                ..Marks::default()
            },
            extra: crate::Extra::new(),
        }]));
    }
    if lines.is_empty() {
        return None;
    }
    Some(ResolvedSlide {
        section: SectionId::from(SECTION),
        section_type: SectionType::Other,
        label: None,
        position: 0,
        occurrence: 0,
        slide_index: 0,
        slide_count: 1,
        primary: ResolvedText {
            language: None,
            source: TextSource::Original,
            lines,
            breaks: Vec::new(),
        },
        secondary: None,
    })
}

/// Plain text as a [`Line::Text`]: brackets and backslashes are not chords.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('[', "\\[")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(json: &str) -> Item {
        Item::from_slice(json.as_bytes()).unwrap().item
    }

    #[test]
    fn a_cover_has_the_title_then_smaller_details() {
        let item = song(
            r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-5747a27e00aa",
            "kind":"song","title":"Amazing [Grace]",
            "core":{"authors":[{"name":"John Newton"}],"copyright":"Public domain",
                    "songbooks":[{"name":"Hymns","entry":"103"}]},
            "content":{"sections":[{"id":"v1","type":"verse","slides":[["Amazing grace"]]}]}}"#,
        );
        let slide = slide(&item).unwrap();
        assert!(is_cover(&slide.section));
        let text: Vec<String> = slide.primary.lines.iter().map(Line::plain_text).collect();
        assert_eq!(
            text,
            [
                "Amazing [Grace]",
                "John Newton",
                "Public domain",
                "Hymns 103"
            ]
        );
        assert!(!wanted(&item, false));
        assert!(wanted(&item, true));
    }

    #[test]
    fn a_song_can_choose() {
        let item = song(
            r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-5747a27e00ab",
            "kind":"song","title":"Be Thou My Vision",
            "content":{"cover":false,"sections":[{"id":"v1","type":"verse","slides":[["Be thou"]]}]}}"#,
        );
        assert!(!wanted(&item, true));
        let slide = slide(&item).unwrap();
        assert_eq!(slide.primary.lines.len(), 1);
    }
}
