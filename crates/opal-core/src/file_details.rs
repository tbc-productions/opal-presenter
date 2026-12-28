//! What a library item's file says about itself, for
//! `library.file_details`: its size, its type, and for a presentation or
//! PDF how many slides it has, their shape and when it was last changed.
//! Everything is read from the file each time, so it goes wherever the
//! file goes.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use opal_api::FileDetails;

/// Reads the details of the file at `path`. A file that is missing or
/// can't be read gives what could be found, down to nothing.
pub(crate) fn read(path: &Path) -> FileDetails {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase);
    let mut details = FileDetails {
        size: std::fs::metadata(path).ok().map(|m| m.len()),
        format: format(&extension).map(str::to_owned),
        ..FileDetails::default()
    };
    match extension.as_str() {
        "mp4" | "m4v" | "mov" => {
            details.codec = File::open(path)
                .ok()
                .and_then(|mut file| video_codec(&mut file))
                .map(str::to_owned);
        }
        "mkv" | "webm" => {
            details.codec = File::open(path)
                .ok()
                .and_then(|mut file| matroska_codec(&mut file))
                .map(str::to_owned);
        }
        "pptx" | "ppsx" => {
            if let Ok(file) = File::open(path) {
                presentation(file, &mut details);
            }
            details.slides = opal_pptx::Presentation::open(path)
                .map(|show| show.slides.iter().filter(|slide| !slide.hidden).count())
                .and_then(|count| u32::try_from(count).ok());
        }
        "pdf" => {
            if let Ok(mut file) = File::open(path) {
                let parts = pdf_parts(&mut file);
                details.modified = parts.iter().find_map(|bytes| pdf_date(bytes));
                details.slides = parts.iter().filter_map(|bytes| pdf_pages(bytes)).max();
            }
        }
        _ => {}
    }
    details
}

/// The name people know a file type by, from its extension.
fn format(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "jpg" | "jpeg" => "JPEG",
        "png" => "PNG",
        "gif" => "GIF",
        "webp" => "WebP",
        "heic" | "heif" => "HEIC",
        "avif" => "AVIF",
        "bmp" => "BMP",
        "tif" | "tiff" => "TIFF",
        "svg" => "SVG",
        "mp4" | "m4v" => "MP4",
        "mov" => "QuickTime",
        "mkv" => "Matroska",
        "webm" => "WebM",
        "avi" => "AVI",
        "wmv" => "WMV",
        "mpg" | "mpeg" => "MPEG",
        "mp3" => "MP3",
        "m4a" | "aac" => "AAC",
        "wav" => "WAV",
        "flac" => "FLAC",
        "ogg" | "oga" => "Ogg",
        "opus" => "Opus",
        "aif" | "aiff" => "AIFF",
        "wma" => "WMA",
        _ => return None,
    })
}

/// How far into an MP4 or `QuickTime` file's boxes the search for its video
/// track goes before it gives up.
const BOXES: usize = 4096;

/// The codec of an MP4 or `QuickTime` file's video, from its first video
/// track's sample description. `None` when there is none, or it is one
/// this doesn't name.
fn video_codec(file: &mut (impl Read + Seek)) -> Option<&'static str> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let mut seen = 0;
    find_codec(file, 0, end, &mut seen)
}

/// Walks the boxes between `from` and `to`, into the ones that lead to a
/// track's sample description.
fn find_codec(
    file: &mut (impl Read + Seek),
    from: u64,
    to: u64,
    seen: &mut usize,
) -> Option<&'static str> {
    let mut at = from;
    while at.checked_add(8)? <= to {
        *seen += 1;
        if *seen > BOXES {
            return None;
        }
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head[..8]).ok()?;
        let mut size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let mut header = 8;
        if size == 1 {
            file.read_exact(&mut head[8..]).ok()?;
            size = u64::from_be_bytes(head[8..].try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = to - at;
        }
        if size < header || at.checked_add(size)? > to {
            return None;
        }
        let (inside, next) = (at + header, at + size);
        match &head[4..8] {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                if let Some(codec) = find_codec(file, inside, next, seen) {
                    return Some(codec);
                }
            }
            // A full box: version and flags, a count, then each entry as
            // its size and its four-letter type.
            b"stsd" if size >= header + 16 => {
                let mut entry = [0u8; 16];
                file.read_exact(&mut entry).ok()?;
                if let Some(codec) = codec_name(&entry[12..]) {
                    return Some(codec);
                }
            }
            _ => {}
        }
        at = next;
    }
    None
}

/// The name of a video sample entry's four-letter type.
fn codec_name(kind: &[u8]) -> Option<&'static str> {
    Some(match kind {
        b"avc1" | b"avc3" => "H.264",
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => "HEVC",
        b"av01" => "AV1",
        b"vp09" => "VP9",
        b"vp08" => "VP8",
        b"mp4v" => "MPEG-4",
        b"jpeg" | b"mjpa" | b"mjpb" => "Motion JPEG",
        b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => "ProRes",
        _ => return None,
    })
}

/// How much of a Matroska or `WebM` file's start is searched for its
/// tracks, which come before the pictures themselves.
const TRACKS_SEARCH: u64 = 4 * 1024 * 1024;

/// The codec of a Matroska or `WebM` file's video: the first video codec
/// its tracks name.
fn matroska_codec(file: &mut impl Read) -> Option<&'static str> {
    let mut start = Vec::new();
    file.take(TRACKS_SEARCH).read_to_end(&mut start).ok()?;
    let at = |mark: &[u8]| start.windows(mark.len()).position(|w| w == mark);
    [
        (&b"V_MPEG4/ISO/AVC"[..], "H.264"),
        (b"V_MPEGH/ISO/HEVC", "HEVC"),
        (b"V_AV1", "AV1"),
        (b"V_VP9", "VP9"),
        (b"V_VP8", "VP8"),
        (b"V_PRORES", "ProRes"),
        (b"V_MPEG4/ISO/", "MPEG-4"),
        (b"V_MPEG2", "MPEG-2"),
        (b"V_MJPEG", "Motion JPEG"),
    ]
    .into_iter()
    .filter_map(|(mark, name)| Some((at(mark)?, name)))
    .min_by_key(|(place, _)| *place)
    .map(|(_, name)| name)
}

/// A presentation file's slides, their shape, and when it says it was
/// last changed.
fn presentation(file: impl Read + Seek, details: &mut FileDetails) {
    let Ok(mut parts) = zip::ZipArchive::new(file) else {
        return;
    };
    let mut text = |name: &str| {
        let mut part = String::new();
        parts.by_name(name).ok()?.read_to_string(&mut part).ok()?;
        Some(part)
    };
    if let Some(core) = text("docProps/core.xml")
        && let Ok(core) = roxmltree::Document::parse(&core)
    {
        details.modified = core
            .descendants()
            .find(|node| node.has_tag_name("modified"))
            .and_then(|node| node.text())
            .map(|at| at.trim().to_owned())
            .filter(|at| at.parse::<jiff::Timestamp>().is_ok());
    }
    if let Some(presentation) = text("ppt/presentation.xml")
        && let Ok(presentation) = roxmltree::Document::parse(&presentation)
    {
        let size = presentation
            .descendants()
            .find(|node| node.has_tag_name("sldSz"));
        let edge = |name| {
            size?
                .attribute(name)?
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
        };
        // A file without a size has `PowerPoint`'s own: widescreen.
        details.slide_size = Some(match (edge("cx"), edge("cy")) {
            (Some(width), Some(height)) => [width, height],
            _ => [12_192_000, 6_858_000],
        });
    }
}

/// The largest PDF that is searched whole for its dates and pages; of a
/// larger one, this much of its end and then of its start is.
const PDF_SEARCH: u64 = 64 * 1024 * 1024;

/// The parts of a PDF to search: all of it, or of a very large one its
/// end and its start, where what describes it is kept.
fn pdf_parts(file: &mut (impl Read + Seek)) -> Vec<Vec<u8>> {
    let Ok(end) = file.seek(SeekFrom::End(0)) else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    for from in [end.saturating_sub(PDF_SEARCH), 0] {
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(from)).is_ok()
            && file.take(PDF_SEARCH).read_to_end(&mut bytes).is_ok()
        {
            parts.push(bytes);
        }
        if end <= PDF_SEARCH {
            break;
        }
    }
    parts
}

/// How many pages a PDF has: the largest count any of its page lists
/// gives, which is the whole document's. `None` when the file keeps them
/// packed away.
fn pdf_pages(bytes: &[u8]) -> Option<u32> {
    const NEAR: usize = 400;
    let mut most = None;
    let mut from = 0;
    while let Some(found) = find(&bytes[from..], b"/Pages") {
        let at = from + found;
        from = at + 6;
        // `/Type /Pages` names a page list; `/Pages 2 0 R` points at one.
        let before = bytes[..at].trim_ascii_end();
        if !before.ends_with(b"/Type") || bytes.get(from).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        let start = bytes[..at]
            .windows(2)
            .rposition(|w| w == b"<<")
            .unwrap_or(at);
        let near = &bytes[start.max(at.saturating_sub(NEAR))..bytes.len().min(at + NEAR)];
        let near = near
            .windows(2)
            .skip(2)
            .position(|w| w == b">>")
            .map_or(near, |end| &near[..end + 2]);
        let count = find(near, b"/Count").and_then(|place| {
            let digits = near[place + 6..].trim_ascii_start();
            let digits = &digits[..digits.iter().take_while(|b| b.is_ascii_digit()).count()];
            std::str::from_utf8(digits).ok()?.parse::<u32>().ok()
        });
        most = most.max(count);
    }
    most
}

/// Where `mark` first is in `bytes`.
fn find(bytes: &[u8], mark: &[u8]) -> Option<usize> {
    bytes.windows(mark.len()).position(|w| w == mark)
}

/// When a PDF says it was last changed: the last `ModDate` in `bytes`,
/// else the last XMP `ModifyDate`, as an RFC 3339 time. `None` when the
/// file keeps them packed away or has neither.
fn pdf_date(bytes: &[u8]) -> Option<String> {
    let after = |mark: &[u8]| {
        let at = bytes.windows(mark.len()).rposition(|w| w == mark)?;
        Some(&bytes[at + mark.len()..])
    };
    if let Some(rest) = after(b"/ModDate") {
        let rest = rest.trim_ascii_start().strip_prefix(b"(")?;
        let rest = rest.strip_prefix(b"D:").unwrap_or(rest);
        let text = rest.split(|b| *b == b')').next()?;
        return pdf_time(std::str::from_utf8(text).ok()?);
    }
    for mark in [&b"<xmp:ModifyDate>"[..], b"xmp:ModifyDate=\""] {
        if let Some(rest) = after(mark) {
            let text = rest.split(|b| matches!(b, b'<' | b'"')).next()?;
            let text = std::str::from_utf8(text).ok()?.trim();
            return rfc3339(text);
        }
    }
    None
}

/// An XMP date as an RFC 3339 time; one without a zone is read as UTC.
fn rfc3339(text: &str) -> Option<String> {
    if text.parse::<jiff::Timestamp>().is_ok() {
        return Some(text.to_owned());
    }
    let zoned = format!("{text}Z");
    zoned.parse::<jiff::Timestamp>().ok().map(|_| zoned)
}

/// A PDF date (`YYYYMMDDHHmmSS+HH'mm'`, cut short anywhere after the
/// year) as an RFC 3339 time. One without a zone is read as UTC.
fn pdf_time(text: &str) -> Option<String> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 || !digits.len().is_multiple_of(2) {
        return None;
    }
    let part = |from: usize, or: &'static str| digits.get(from..from + 2).unwrap_or(or).to_owned();
    let zone = &text[digits.len()..];
    let zone = match zone.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let numbers: String = zone.chars().filter(char::is_ascii_digit).collect();
            let hours = numbers.get(..2)?;
            let minutes = numbers.get(2..4).unwrap_or("00");
            format!("{sign}{hours}:{minutes}")
        }
        _ => "Z".to_owned(),
    };
    let time = format!(
        "{}-{}-{}T{}:{}:{}{zone}",
        &digits[..4],
        part(4, "01"),
        part(6, "01"),
        part(8, "00"),
        part(10, "00"),
        part(12, "00"),
    );
    time.parse::<jiff::Timestamp>().ok().map(|_| time)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;

    fn boxed(kind: &[u8], inside: &[u8]) -> Vec<u8> {
        let mut bytes = u32::try_from(inside.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(inside);
        bytes
    }

    fn movie(kind: &[u8]) -> Vec<u8> {
        let mut entry = vec![0u8; 8];
        entry.extend_from_slice(&86u32.to_be_bytes());
        entry.extend_from_slice(kind);
        entry.extend_from_slice(&[0u8; 78]);
        let track = boxed(
            b"trak",
            &boxed(
                b"mdia",
                &boxed(b"minf", &boxed(b"stbl", &boxed(b"stsd", &entry))),
            ),
        );
        let mut file = boxed(b"ftyp", b"isom0000");
        file.extend(boxed(b"mdat", &[7u8; 40]));
        file.extend(boxed(
            b"moov",
            &[boxed(b"mvhd", &[0u8; 20]), track].concat(),
        ));
        file
    }

    #[test]
    fn a_videos_codec_is_its_first_named_sample_entry() {
        assert_eq!(video_codec(&mut Cursor::new(movie(b"hvc1"))), Some("HEVC"));
        assert_eq!(video_codec(&mut Cursor::new(movie(b"avc1"))), Some("H.264"));
        // Sound alone, a cut-off file and one that isn't boxes name nothing.
        assert_eq!(video_codec(&mut Cursor::new(movie(b"mp4a"))), None);
        let mut cut = movie(b"hvc1");
        cut.truncate(cut.len() - 60);
        assert_eq!(video_codec(&mut Cursor::new(cut)), None);
        assert_eq!(video_codec(&mut Cursor::new(b"not a film".to_vec())), None);
    }

    #[test]
    fn a_matroska_files_codec_is_the_first_its_tracks_name() {
        let file = b"\x1a\x45\xdf\xa3 matroska \x86\x90V_MPEGH/ISO/HEVC \x86\x85A_AAC".to_vec();
        assert_eq!(matroska_codec(&mut Cursor::new(file)), Some("HEVC"));
        let file = b"webm \x86\x85V_VP9 \x86\x86A_OPUS".to_vec();
        assert_eq!(matroska_codec(&mut Cursor::new(file)), Some("VP9"));
        assert_eq!(matroska_codec(&mut Cursor::new(b"A_OPUS".to_vec())), None);
    }

    #[test]
    fn a_pdfs_date_comes_from_its_information_or_its_xmp() {
        let info = b"%PDF-1.4 /CreationDate (D:20250101000000Z) /ModDate (D:20261218093000+11'00')";
        assert_eq!(pdf_date(info).as_deref(), Some("2026-12-18T09:30:00+11:00"));
        let xmp = b"%PDF-1.7 <xmp:ModifyDate>2026-12-03T10:00:00Z</xmp:ModifyDate>";
        assert_eq!(pdf_date(xmp).as_deref(), Some("2026-12-03T10:00:00Z"));
        assert_eq!(pdf_time("2026").as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(pdf_time("20261340"), None);
        assert_eq!(pdf_date(b"%PDF-1.4"), None);
        assert_eq!(pdf_parts(&mut Cursor::new(info.to_vec())), [info.to_vec()]);
    }

    #[test]
    fn a_pdfs_pages_are_its_largest_page_lists_count() {
        let file = b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj \
            2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 23 >> endobj \
            3 0 obj << /Count 10 /Type/Pages /Parent 2 0 R >> endobj \
            5 0 obj << /Type /Page /Parent 3 0 R >> endobj";
        assert_eq!(pdf_pages(file), Some(23));
        assert_eq!(pdf_pages(b"<< /Type /Page /Count 4 >>"), None);
    }

    #[test]
    fn a_presentation_says_its_shape_and_when_it_changed() {
        let mut file = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        file.start_file("docProps/core.xml", options).unwrap();
        file.write_all(
            br#"<cp:coreProperties xmlns:cp="c" xmlns:dcterms="d"><dcterms:modified>2026-12-03T01:02:03Z</dcterms:modified></cp:coreProperties>"#,
        )
        .unwrap();
        file.start_file("ppt/presentation.xml", options).unwrap();
        file.write_all(
            br#"<p:presentation xmlns:p="p"><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#,
        )
        .unwrap();
        let file = file.finish().unwrap();
        let mut details = FileDetails::default();
        presentation(file, &mut details);
        assert_eq!(details.modified.as_deref(), Some("2026-12-03T01:02:03Z"));
        assert_eq!(details.slide_size, Some([9_144_000, 6_858_000]));
        // A file that has gone still has the type its name says.
        let gone = read(Path::new("/nowhere/gone.jpg"));
        assert_eq!((gone.format.as_deref(), gone.size), (Some("JPEG"), None));
    }
}
