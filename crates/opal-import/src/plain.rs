//! Plain lyrics, as pasted from an email or a document: an empty line
//! starts a new slide, and a line on its own that names a section ("Verse
//! 1", "Chorus", "Bridge") starts a new section. Chords written inline as
//! `[G]` are kept. The first line can be the title if a title is given
//! separately; otherwise the first slide's first line is.

use opal_model::{SectionType, Slide};

use crate::decode::{decode, lines};
use crate::draft::{Draft, DraftKind, DraftSection, section_word};
use crate::{Format, ImportOutput, Importer, TextFormat};

const FORMAT: Format = Format::File(TextFormat::Plain);

/// Whether `line` names a section: a section word, optionally numbered,
/// optionally followed by `:`.
fn heading(line: &str) -> Option<(SectionType, Option<String>)> {
    let line = line.trim().trim_end_matches(':').trim();
    if line.is_empty() || line.len() > 24 {
        return None;
    }
    let (word, number) = match line.rsplit_once(' ') {
        Some((word, number)) if number.chars().all(|c| c.is_ascii_digit()) => {
            (word, Some(number.to_owned()))
        }
        _ => (line, None),
    };
    // Single letters ("v", "c") are too easily lyrics.
    if word.chars().count() < 3 {
        return None;
    }
    section_word(word).map(|section| (section, number))
}

/// Reads plain lyrics into one song.
pub fn import(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let decoded = decode(bytes);
    let mut draft = Draft::new(DraftKind::Song);
    let mut section: Option<DraftSection> = None;
    let mut slide: Slide = Vec::new();
    let mut first_line = None;

    let finish_slide = |section: &mut Option<DraftSection>, slide: &mut Slide| {
        if slide.is_empty() {
            return;
        }
        let current = section.get_or_insert_with(|| DraftSection {
            name: String::new(),
            section_type: SectionType::Verse,
            number: None,
            label: None,
            slides: Vec::new(),
        });
        current.slides.push(std::mem::take(slide));
    };

    for line in lines(&decoded.text) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            finish_slide(&mut section, &mut slide);
            continue;
        }
        if slide.is_empty()
            && let Some((section_type, number)) = heading(trimmed)
        {
            finish_slide(&mut section, &mut slide);
            if let Some(done) = section.take() {
                draft.sections.push(done);
            }
            section = Some(DraftSection {
                name: String::new(),
                section_type,
                number,
                label: Some(trimmed.trim_end_matches(':').to_owned()),
                slides: Vec::new(),
            });
            continue;
        }
        if first_line.is_none() {
            first_line = Some(trimmed.to_owned());
        }
        // A plain line, with any `[G]` chords inline as in the file format.
        slide.push(opal_model::Line::Text(trimmed.to_owned()));
    }
    finish_slide(&mut section, &mut slide);
    if let Some(done) = section.take() {
        draft.sections.push(done);
    }
    if draft.sections.is_empty() {
        return out;
    }
    let title = first_line.map_or_else(String::new, |line| {
        line.split('[')
            .map(|part| part.split_once(']').map_or(part, |(_, rest)| rest))
            .collect::<String>()
            .trim_end_matches([',', ';', '.', ':', '!'])
            .to_owned()
    });
    draft.add_title(&title);
    draft.finish(importer, FORMAT, source, None, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ids;

    #[test]
    fn sections_and_slides_from_plain_text() {
        let text = "Verse 1\nAmazing [G]grace, how sweet the sound\nThat saved a wretch like me\n\nI once was lost, but now am found\n\nChorus:\nMy chains are gone\n";
        let out = import(
            &mut Importer::new(Ids::sequential()),
            text.as_bytes(),
            "pasted",
        );
        assert_eq!(out.items.len(), 1);
        let item = &out.items[0].item;
        assert_eq!(item.title, "Amazing grace, how sweet the sound");
        let lyrics = item.body.lyrics().unwrap();
        assert_eq!(lyrics.sections.len(), 2);
        assert_eq!(lyrics.sections[0].slides.len(), 2);
        assert_eq!(lyrics.sections[1].section_type, SectionType::Chorus);
        // The chord stayed inline.
        let first = &lyrics.sections[0].slides[0][0];
        assert_eq!(first.chords().len(), 1);
        assert!(
            opal_model::validate::validate_item(item)
                .iter()
                .all(|i| !i.is_error())
        );
    }

    #[test]
    fn lyrics_that_look_like_headings_are_kept() {
        assert!(heading("Verse 2").is_some());
        assert!(heading("Bridge:").is_some());
        assert!(heading("C").is_none());
        assert!(heading("Chorus of angels sing").is_none());
        let out = import(&mut Importer::new(Ids::sequential()), b"", "empty");
        assert_eq!(out.items.len(), 0);
    }
}
