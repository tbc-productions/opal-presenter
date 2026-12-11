//! A song's words as one sheet of text, and back.
//!
//! The sheet is what people type into:
//!
//! ```text
//! Verse 1
//! Amazing [G]grace, how sweet the sound
//! That saved a wretch like me
//!
//! I once was lost, but now am found
//!
//! Chorus
//! …
//! ```
//!
//! A **heading** line starts a section: the name of a section type ("Verse
//! 1", "Chorus", "Pre-chorus 2", in the interface's language) or a heading
//! the item already has ("Reference"), on its own line at the start or after
//! an empty line. An **empty line** starts a new slide. Everything else is
//! lyrics, chords inline as in the file format.
//!
//! Parsing is lenient and keeps what it can: a section whose text did not
//! change is kept exactly, and slides keep their formatting (see
//! [`super::lines`]).

/// How sections are named in sheets: the section types' names in the
/// interface's language.
#[derive(Debug, Clone, Default)]
pub struct Names {
    /// Each section type (`verse`) with its name (`Verse`).
    pub types: Vec<(String, String)>,
}

impl Names {
    /// The name of `section_type`, or the type as written.
    #[must_use]
    pub fn type_name(&self, section_type: &str) -> String {
        self.types
            .iter()
            .find(|(t, _)| t == section_type)
            .map_or_else(|| capitalise(section_type), |(_, name)| name.clone())
    }

    /// The section type a heading names, such as `verse` for "Verse 2" or
    /// "verse:". Headings that are not a type's name (with an optional
    /// number) give `None`.
    #[must_use]
    pub fn type_of(&self, heading: &str) -> Option<&str> {
        let heading = clean(heading);
        let lower = heading.to_lowercase();
        self.types.iter().find_map(|(section_type, name)| {
            let name = name.to_lowercase();
            let rest = lower.strip_prefix(&name)?;
            let rest = rest.trim();
            let numbered = rest.is_empty()
                || (rest.chars().next().is_some_and(|c| c.is_ascii_digit())
                    && rest.chars().all(|c| c.is_ascii_alphanumeric())
                    && rest.len() <= 4);
            numbered.then_some(section_type.as_str())
        })
    }
}

/// A heading as written, without spaces round it or a final colon.
#[must_use]
pub fn clean(heading: &str) -> &str {
    let heading = heading.trim();
    heading.strip_suffix(':').unwrap_or(heading).trim_end()
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The heading a section gets when it has no label: its type's name and the
/// number in its id (`v2` is "Verse 2", `c` is "Chorus").
#[must_use]
pub fn default_heading(names: &Names, section_type: &str, id: &str) -> String {
    let name = names.type_name(section_type);
    let number: String = id
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    if number.is_empty() {
        name
    } else {
        format!("{name} {number}")
    }
}

/// One section of a sheet, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The heading line (cleaned), or `None` for text before any heading.
    pub heading: Option<String>,
    /// Each slide's text: lines joined with `\n`.
    pub slides: Vec<String>,
    /// Where each slide is in the sheet, as byte ranges.
    pub spans: Vec<(usize, usize)>,
}

/// Writes sections as a sheet. Each is its heading and its slides' text.
#[must_use]
pub fn render(sections: &[(String, Vec<String>)]) -> String {
    let mut out = String::new();
    for (index, (heading, slides)) in sections.iter().enumerate() {
        if index > 0 {
            out.push_str("\n\n");
        }
        out.push_str(heading);
        for (number, slide) in slides.iter().enumerate() {
            out.push_str(if number == 0 { "\n" } else { "\n\n" });
            out.push_str(slide);
        }
    }
    out
}

/// Splits a sheet into sections and slides. `is_heading` says whether a
/// line (at the start, or after an empty line) is a heading.
#[must_use]
pub fn parse(text: &str, is_heading: &dyn Fn(&str) -> bool) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    // The slide being read: its lines and where it starts and ends.
    let mut slide: Option<(Vec<&str>, usize, usize)> = None;
    let mut after_gap = true;
    let mut offset = 0;

    let finish = |blocks: &mut Vec<Block>, slide: &mut Option<(Vec<&str>, usize, usize)>| {
        if let Some((lines, start, end)) = slide.take() {
            if blocks.is_empty() {
                blocks.push(Block {
                    heading: None,
                    slides: Vec::new(),
                    spans: Vec::new(),
                });
            }
            if let Some(block) = blocks.last_mut() {
                block.slides.push(lines.join("\n"));
                block.spans.push((start, end));
            }
        }
    };

    for line in text.split('\n') {
        let start = offset;
        offset += line.len() + 1;
        if line.trim().is_empty() {
            finish(&mut blocks, &mut slide);
            after_gap = true;
            continue;
        }
        if after_gap && slide.is_none() && is_heading(line) {
            blocks.push(Block {
                heading: Some(clean(line).to_owned()),
                slides: Vec::new(),
                spans: Vec::new(),
            });
            after_gap = false;
            continue;
        }
        after_gap = false;
        match &mut slide {
            Some((lines, _, end)) => {
                lines.push(line);
                *end = start + line.len();
            }
            None => slide = Some((vec![line], start, start + line.len())),
        }
    }
    finish(&mut blocks, &mut slide);
    blocks
}

/// Where byte `offset` of a sheet is: the block, the slide in it, and the
/// offset within that slide's text. An offset between slides is in none.
#[must_use]
pub fn locate(blocks: &[Block], offset: usize) -> Option<(usize, usize, usize)> {
    blocks.iter().enumerate().find_map(|(b, block)| {
        block
            .spans
            .iter()
            .position(|(start, end)| (*start..=*end).contains(&offset))
            .map(|s| (b, s, offset - block.spans[s].0))
    })
}

/// The block a byte offset is in or under (including its heading and the
/// gap after it), for showing the section being typed in.
#[must_use]
pub fn block_at(
    text: &str,
    blocks: &[Block],
    offset: usize,
    is_heading: &dyn Fn(&str) -> bool,
) -> Option<usize> {
    // Count the headings up to the end of the cursor's line, so the start
    // of a line that is not a heading ("Verse" in "Verse two begins") is
    // never taken for one.
    // A cursor left over from before an edit can fall inside a character.
    let offset = text.floor_char_boundary(offset);
    let end = text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at);
    let before = &text[..end];
    let headings = parse(before, is_heading)
        .iter()
        .filter(|block| block.heading.is_some())
        .count();
    let leading = usize::from(blocks.first().is_some_and(|b| b.heading.is_none()));
    if blocks.is_empty() {
        return None;
    }
    Some((headings + leading).saturating_sub(1).min(blocks.len() - 1))
}

/// What one line of a sheet is part of, for colouring it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineMark {
    /// The block it belongs to (as [`parse`] numbers them), or `None` for
    /// the empty lines between one section and the next heading.
    pub block: Option<usize>,
    /// Whether it is the block's heading.
    pub heading: bool,
}

/// Each line of a sheet (split at `\n`), marked with the block [`parse`]
/// puts it in.
#[must_use]
pub fn line_marks(text: &str, is_heading: &dyn Fn(&str) -> bool) -> Vec<LineMark> {
    let mut marks: Vec<LineMark> = Vec::new();
    let mut blocks: usize = 0;
    let mut in_slide = false;
    let mut after_gap = true;
    // How many empty lines came just before this one.
    let mut gap = 0;
    for line in text.split('\n') {
        if line.trim().is_empty() {
            marks.push(LineMark {
                block: blocks.checked_sub(1),
                heading: false,
            });
            in_slide = false;
            after_gap = true;
            gap += 1;
            continue;
        }
        let blank_before = std::mem::take(&mut gap);
        if after_gap && !in_slide && is_heading(line) {
            blocks += 1;
            // The gap before a heading belongs to neither section.
            let start = marks.len() - blank_before;
            for mark in &mut marks[start..] {
                mark.block = None;
            }
            marks.push(LineMark {
                block: Some(blocks - 1),
                heading: true,
            });
            after_gap = false;
            continue;
        }
        // Words before any heading are a block of their own.
        blocks = blocks.max(1);
        marks.push(LineMark {
            block: Some(blocks - 1),
            heading: false,
        });
        in_slide = true;
        after_gap = false;
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names {
            types: vec![
                ("verse".into(), "Verse".into()),
                ("chorus".into(), "Chorus".into()),
                ("pre-chorus".into(), "Pre-chorus".into()),
            ],
        }
    }

    #[test]
    fn headings_are_type_names_with_a_number() {
        let names = names();
        assert_eq!(names.type_of("Verse 1"), Some("verse"));
        assert_eq!(names.type_of("  chorus: "), Some("chorus"));
        assert_eq!(names.type_of("Pre-chorus 2b"), Some("pre-chorus"));
        assert_eq!(names.type_of("Versed in grace"), None);
        assert_eq!(names.type_of("Chorus of angels"), None);
        assert_eq!(default_heading(&names, "verse", "v12"), "Verse 12");
        assert_eq!(default_heading(&names, "chorus", "c"), "Chorus");
        assert_eq!(default_heading(&names, "bridge", "b"), "Bridge");
    }

    #[test]
    fn render_then_parse() {
        let sections = vec![
            (
                "Verse 1".to_owned(),
                vec!["A\nB".to_owned(), "C".to_owned()],
            ),
            ("Chorus".to_owned(), vec!["D".to_owned()]),
            ("Tag".to_owned(), Vec::new()),
        ];
        let text = render(&sections);
        assert_eq!(text, "Verse 1\nA\nB\n\nC\n\nChorus\nD\n\nTag");
        let is_heading = |line: &str| ["Verse 1", "Chorus", "Tag"].contains(&clean(line));
        let blocks = parse(&text, &is_heading);
        let back: Vec<(String, Vec<String>)> = blocks
            .iter()
            .map(|b| (b.heading.clone().unwrap(), b.slides.clone()))
            .collect();
        assert_eq!(back, sections);
        // "C" is bytes 13..14.
        assert_eq!(blocks[0].spans[1], (13, 14));
        assert_eq!(locate(&blocks, 13), Some((0, 1, 0)));
        assert_eq!(locate(&blocks, 12), None, "between slides");
    }

    #[test]
    fn headings_only_count_after_a_gap() {
        let is_heading = |line: &str| names().type_of(line).is_some();
        let blocks = parse("Some words\nChorus\n\n\n\nChorus\nMore", &is_heading);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].heading, None);
        assert_eq!(blocks[0].slides, vec!["Some words\nChorus".to_owned()]);
        assert_eq!(blocks[1].heading.as_deref(), Some("Chorus"));
        assert_eq!(blocks[1].slides, vec!["More".to_owned()]);
    }

    #[test]
    fn the_block_under_the_cursor() {
        let is_heading = |line: &str| names().type_of(line).is_some();
        let text = "Verse 1\nA\n\nChorus\nB";
        let blocks = parse(text, &is_heading);
        assert_eq!(block_at(text, &blocks, 0, &is_heading), Some(0));
        assert_eq!(block_at(text, &blocks, 9, &is_heading), Some(0));
        assert_eq!(block_at(text, &blocks, text.len(), &is_heading), Some(1));
        // On the heading line itself, its section.
        assert_eq!(block_at(text, &blocks, 13, &is_heading), Some(1));

        // A line that starts with a heading's words, cut by the cursor, is
        // not a heading.
        let text = "Verse 1
A

Chorus
B
Chorus line two";
        let blocks = parse(text, &is_heading);
        let inside = text.rfind("Chorus line").unwrap() + 6;
        assert_eq!(block_at(text, &blocks, inside, &is_heading), Some(1));
        let text = "Verse 1
A

Verse 2
Verse begins here";
        let blocks = parse(text, &is_heading);
        let inside = text.rfind("Verse begins").unwrap() + 5;
        assert_eq!(block_at(text, &blocks, inside, &is_heading), Some(1));
    }

    #[test]
    fn a_stale_cursor_inside_a_character_is_safe() {
        // A cursor from before a deletion can land inside a line break
        // (three bytes) or past the end of the shorter text.
        let is_heading = |line: &str| names().type_of(line).is_some();
        let text = "Verse 1\nAmazing\u{2028}grace";
        let blocks = parse(text, &is_heading);
        let inside = text.find('\u{2028}').unwrap() + 1;
        assert_eq!(block_at(text, &blocks, inside, &is_heading), Some(0));
        assert_eq!(
            block_at(text, &blocks, text.len() + 5, &is_heading),
            Some(0)
        );
    }

    #[test]
    fn lines_are_marked_with_their_section() {
        let is_heading = |line: &str| names().type_of(line).is_some();
        let text = "Intro words\n\nVerse 1\nA\n\nB\n\n\nChorus\nC\n";
        let marks: Vec<(Option<usize>, bool)> = line_marks(text, &is_heading)
            .iter()
            .map(|mark| (mark.block, mark.heading))
            .collect();
        assert_eq!(
            marks,
            [
                (Some(0), false),
                (None, false),
                (Some(1), true),
                (Some(1), false),
                (Some(1), false),
                (Some(1), false),
                (None, false),
                (None, false),
                (Some(2), true),
                (Some(2), false),
                (Some(2), false),
            ]
        );
        // The same blocks as the sheet is read into.
        assert_eq!(parse(text, &is_heading).len(), 3);
        assert_eq!(
            line_marks("", &is_heading),
            [LineMark {
                block: None,
                heading: false
            }]
        );
    }
}
