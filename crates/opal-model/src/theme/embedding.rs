//! Whether a font file's maker lets it be embedded: what its `OS/2`
//! table says, which is what apps go by before sending a font along with
//! a document.

/// In `fsType`: the font may not be embedded, when it is the only
/// permission set.
const RESTRICTED: u16 = 0x0002;
/// In `fsType`: it may be embedded to look at and print, or to edit.
const ALLOWED: u16 = 0x0004 | 0x0008;

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([four[0], four[1], four[2], four[3]]))
}

/// Whether the TrueType or OpenType file `font` may be embedded (the
/// first font of a collection speaks for it). `None` when the file
/// doesn't say, or isn't such a file.
#[must_use]
pub fn font_embeddable(font: &[u8]) -> Option<bool> {
    let start = if font.get(..4)? == b"ttcf" {
        usize::try_from(number(font, 12)?).ok()?
    } else {
        0
    };
    let tables = usize::from(u16::from_be_bytes([
        *font.get(start.checked_add(4)?)?,
        *font.get(start.checked_add(5)?)?,
    ]));
    let table = (0..tables)
        .map(|at| start + 12 + at * 16)
        .find(|record| font.get(*record..*record + 4) == Some(b"OS/2"))?;
    let at = usize::try_from(number(font, table + 8)?).ok()?;
    let kind = font.get(at.checked_add(8)?..at.checked_add(10)?)?;
    let kind = u16::from_be_bytes([kind[0], kind[1]]);
    Some(kind & RESTRICTED == 0 || kind & ALLOWED != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font file with only an `OS/2` table, whose `fsType` is `kind`.
    fn font(kind: u16) -> Vec<u8> {
        let mut font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        font.extend_from_slice(b"OS/2");
        font.extend_from_slice(&[0; 4]);
        font.extend_from_slice(&28_u32.to_be_bytes());
        font.extend_from_slice(&10_u32.to_be_bytes());
        font.extend_from_slice(&[0; 8]);
        font.extend_from_slice(&kind.to_be_bytes());
        font
    }

    #[test]
    fn a_font_says_whether_it_may_be_embedded() {
        assert_eq!(font_embeddable(&font(0)), Some(true));
        assert_eq!(font_embeddable(&font(0x0008)), Some(true));
        assert_eq!(font_embeddable(&font(RESTRICTED)), Some(false));
        // The freer permission wins where both are set.
        assert_eq!(font_embeddable(&font(RESTRICTED | 0x0004)), Some(true));
        // In a collection, the first font is read.
        let mut collection = b"ttcf".to_vec();
        collection.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 16]);
        let mut inside = font(RESTRICTED);
        // Its table's place counts from the file's start.
        inside[20..24].copy_from_slice(&44_u32.to_be_bytes());
        collection.extend_from_slice(&inside);
        assert_eq!(font_embeddable(&collection), Some(false));
        // Not a font, or cut short.
        assert_eq!(font_embeddable(b"nope"), None);
        assert_eq!(font_embeddable(&font(0)[..30]), None);
        assert_eq!(font_embeddable(&[]), None);
    }
}
