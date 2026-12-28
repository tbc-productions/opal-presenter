//! The fonts a presentation carries.
//!
//! PowerPoint can save a presentation's fonts in the file
//! (`embeddedFontLst` in `ppt/presentation.xml`), each face as an Embedded
//! OpenType part. Such a part is a header, then the font file, which may
//! be scrambled, compressed or both, and is read either way. PowerPoint
//! compresses the ones it saves. Each is kept with the name the
//! presentation calls its font, which is often not the name inside the
//! font file (`Inter ExtraBold` for a face of `Inter`).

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

/// The fonts a presentation carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Carried {
    /// Every font file that can be read, as plain TrueType or OpenType
    /// files.
    pub files: Vec<Vec<u8>>,
    /// What the presentation calls each font, and which of `files` are its
    /// faces.
    pub named: Vec<(String, Vec<usize>)>,
}

/// Every font file the presentation carries that can be read, under the
/// names it calls them.
pub(crate) fn embedded<R: Read + Seek>(
    parts: &mut Parts<R>,
    root: Node<'_, '_>,
    links: &Links,
) -> Carried {
    let mut carried = Carried::default();
    for font in root
        .descendants()
        .filter(|node| node.has_tag_name("embeddedFont"))
    {
        let typeface = font
            .children()
            .find(|node| node.has_tag_name("font"))
            .and_then(|node| node.attribute("typeface"))
            .unwrap_or_default()
            .trim();
        let mut faces = Vec::new();
        for face in font.children() {
            let Some(file) = face
                .attribute((RELATIONSHIPS, "id"))
                .and_then(|id| links.target(id))
                .and_then(|name| parts.bytes(&name))
                .and_then(|bytes| font_file(&bytes))
            else {
                continue;
            };
            let at = carried
                .files
                .iter()
                .position(|held| *held == file)
                .unwrap_or_else(|| {
                    carried.files.push(file);
                    carried.files.len() - 1
                });
            if !faces.contains(&at) {
                faces.push(at);
            }
        }
        if !typeface.is_empty() && !faces.is_empty() {
            carried.named.push((typeface.to_owned(), faces));
        }
    }
    carried
}

/// True for the start of a TrueType or OpenType file or collection.
fn is_font(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")
    )
}

/// The font file inside an embedded font part, unpacked if it is
/// compressed; `None` when it isn't one or can't be read.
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
    if size == 0 || size > part.len() {
        return None;
    }
    if flags & COMPRESSED != 0 {
        // A damaged one must never stop the presentation being read.
        let font = std::panic::catch_unwind(|| eotrs::decode(part))
            .ok()
            .flatten()?
            .data;
        return is_font(&font).then_some(font);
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
        // Compressed but not truly, cut short, or something else.
        assert_eq!(font_file(&part(COMPRESSED, &font)), None);
        assert_eq!(font_file(&part(0, &font)[..60]), None);
        assert_eq!(
            font_file(b"not a font at all, but long enough to hold a header"),
            None
        );
        assert_eq!(font_file(&part(0, b"nope")), None);
    }
}
