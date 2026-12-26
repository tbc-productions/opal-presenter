//! The fonts a presentation carries.
//!
//! PowerPoint can save a presentation's fonts in the file
//! (`embeddedFontLst` in `ppt/presentation.xml`), each face as an Embedded
//! OpenType part. Such a part is a header, then the font file, which may
//! be scrambled, compressed or both. The scrambling is undone here; a
//! compressed face is left out, and its font is looked for like any other.

use std::io::{Read, Seek};

use roxmltree::Node;

use crate::{Links, Parts, RELATIONSHIPS};

/// In an embedded font's flags: the font is compressed.
const COMPRESSED: u32 = 0x0000_0004;
/// In an embedded font's flags: every byte of the font is exclusive-ored with
/// [`KEY`].
const SCRAMBLED: u32 = 0x1000_0000;
const KEY: u8 = 0x50;
/// Marks an embedded font's header, at byte 34.
const MAGIC: u16 = 0x504C;

/// Every font file the presentation carries that can be read, as plain
/// TrueType or OpenType files.
pub(crate) fn embedded<R: Read + Seek>(
    parts: &mut Parts<R>,
    root: Node<'_, '_>,
    links: &Links,
) -> Vec<Vec<u8>> {
    let names: Vec<String> = root
        .descendants()
        .filter(|node| node.has_tag_name("embeddedFont"))
        .flat_map(|font| font.children())
        .filter_map(|face| links.target(face.attribute((RELATIONSHIPS, "id"))?))
        .collect();
    let mut fonts = Vec::new();
    for name in names {
        if let Some(font) = parts.bytes(&name).and_then(|bytes| font_file(&bytes))
            && !fonts.contains(&font)
        {
            fonts.push(font);
        }
    }
    fonts
}

/// True for the start of a TrueType or OpenType file or collection.
fn is_font(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")
    )
}

/// The font file inside an embedded font part; `None` when it is
/// compressed or isn't one.
pub(crate) fn font_file(part: &[u8]) -> Option<Vec<u8>> {
    if is_font(part) {
        return Some(part.to_vec());
    }
    let number = |at: usize| {
        let bytes = part.get(at..at + 4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let magic = part.get(34..36)?;
    if u16::from_le_bytes([magic[0], magic[1]]) != MAGIC {
        return None;
    }
    let (size, flags) = (usize::try_from(number(4)?).ok()?, number(12)?);
    if flags & COMPRESSED != 0 || size == 0 || size > part.len() {
        return None;
    }
    // The font is the last thing in the part.
    let mut font = part[part.len() - size..].to_vec();
    if flags & SCRAMBLED != 0 {
        for byte in &mut font {
            *byte ^= KEY;
        }
    }
    is_font(&font).then_some(font)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(flags: u32, font: &[u8]) -> Vec<u8> {
        let mut part = vec![0_u8; 82];
        let size = u32::try_from(font.len()).unwrap();
        part[4..8].copy_from_slice(&size.to_le_bytes());
        part[12..16].copy_from_slice(&flags.to_le_bytes());
        part[34..36].copy_from_slice(&MAGIC.to_le_bytes());
        part.extend_from_slice(font);
        let whole = u32::try_from(part.len()).unwrap();
        part[0..4].copy_from_slice(&whole.to_le_bytes());
        part
    }

    #[test]
    fn reads_the_font_inside_a_part() {
        let font = b"OTTO a font".to_vec();
        assert_eq!(font_file(&part(0, &font)), Some(font.clone()));
        // Scrambled.
        let scrambled: Vec<u8> = font.iter().map(|byte| byte ^ KEY).collect();
        assert_eq!(font_file(&part(SCRAMBLED, &scrambled)), Some(font.clone()));
        // A plain font file.
        assert_eq!(font_file(&font), Some(font.clone()));
        // Compressed, cut short, or something else.
        assert_eq!(font_file(&part(COMPRESSED, &font)), None);
        assert_eq!(font_file(&part(0, &font)[..60]), None);
        assert_eq!(
            font_file(b"not a font at all, but long enough to hold a header"),
            None
        );
        assert_eq!(font_file(&part(0, b"nope")), None);
    }
}
