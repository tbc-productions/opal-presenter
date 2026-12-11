//! The text of a document a song is read from (`library.prepare_song`):
//! plain text, Rich Text Format or a Word document (`.docx`). PDFs are read
//! by the core's thumbnail port, which has pdfium.

use std::io::Read;
use std::path::Path;

use crate::decode::decode;

/// Kinds of document a song can be read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    /// Plain text (`.txt`, or anything not listed here).
    Text,
    /// Rich Text Format (`.rtf`).
    Rtf,
    /// A Word document (`.docx`).
    Word,
    /// A PDF, read elsewhere.
    Pdf,
}

impl DocumentKind {
    /// The kind of `path`, by its extension.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("rtf") => Self::Rtf,
            Some("docx") => Self::Word,
            Some("pdf") => Self::Pdf,
            _ => Self::Text,
        }
    }
}

/// The text of the document at `path`, a line per line. Not for PDFs.
///
/// # Errors
///
/// When the file can't be read, or isn't the kind its name says, in
/// English.
pub fn text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    match DocumentKind::of(path) {
        DocumentKind::Text => Ok(decode(&bytes).text),
        DocumentKind::Rtf => Ok(crate::rtf::plain_text(&decode(&bytes).text)),
        DocumentKind::Word => word_text(&bytes),
        DocumentKind::Pdf => Err("PDFs are read by the thumbnail port".into()),
    }
}

/// The paragraphs of a Word document, a line each; line breaks inside a
/// paragraph start new lines too.
///
/// # Errors
///
/// When the bytes aren't a Word document, in English.
pub fn word_text(bytes: &[u8]) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "this isn't a Word document".to_owned())?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|_| "this Word document has no text".to_owned())?
        .read_to_string(&mut xml)
        .map_err(|error| error.to_string())?;
    let document = roxmltree::Document::parse(&xml).map_err(|error| error.to_string())?;
    let mut text = String::new();
    for paragraph in document
        .descendants()
        .filter(|node| node.tag_name().name() == "p")
    {
        for node in paragraph.descendants() {
            match node.tag_name().name() {
                "t" => text.push_str(node.text().unwrap_or_default()),
                "tab" => text.push('\t'),
                "br" | "cr" => text.push('\n'),
                _ => {}
            }
        }
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn docx(body: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            write!(
                zip,
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
            )
            .unwrap();
            zip.finish().unwrap();
        }
        bytes
    }

    #[test]
    fn paragraphs_and_breaks_of_a_word_document() {
        let bytes = docx(
            "<w:p><w:r><w:t>Verse 1</w:t></w:r></w:p>\
             <w:p><w:r><w:t>Amazing grace,</w:t><w:br/><w:t xml:space=\"preserve\">how sweet</w:t></w:r><w:r><w:t> the sound</w:t></w:r></w:p>",
        );
        assert_eq!(
            word_text(&bytes).unwrap(),
            "Verse 1\nAmazing grace,\nhow sweet the sound\n"
        );
        assert!(word_text(b"not a zip").is_err());
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(DocumentKind::of(Path::new("a.DOCX")), DocumentKind::Word);
        assert_eq!(DocumentKind::of(Path::new("a.rtf")), DocumentKind::Rtf);
        assert_eq!(DocumentKind::of(Path::new("a.pdf")), DocumentKind::Pdf);
        assert_eq!(DocumentKind::of(Path::new("a.txt")), DocumentKind::Text);
    }
}
