//! Videos and sounds a presentation links to instead of keeping: which
//! they are, and where on this computer each might be.

use std::path::{Path, PathBuf};

/// The kinds of file Opal plays. A link to anything else is left alone,
/// so a presentation can't have some other file copied by naming it as
/// its sound.
const PLAYED: [&str; 19] = [
    "aac", "aif", "aiff", "avi", "flac", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "mpeg", "mpg",
    "oga", "ogg", "wav", "webm", "wma", "wmv",
];

/// The links to videos and sounds in the relationships part `text`, as
/// the file writes them, in order.
pub(crate) fn links(text: &str) -> Vec<String> {
    let Ok(xml) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    xml.descendants()
        .filter(|node| {
            node.has_tag_name("Relationship")
                && node.attribute("TargetMode") == Some("External")
                && node.attribute("Type").is_some_and(|kind| {
                    ["/audio", "/video", "/media"]
                        .iter()
                        .any(|end| kind.ends_with(end))
                })
        })
        .filter_map(|node| node.attribute("Target").map(str::to_owned))
        .collect()
}

/// `text` with each `%41` as the character it stands for.
fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        if let Some(code) = code {
            out.push(code);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The name of the file `link` names, such as `Song.mp3`.
#[must_use]
pub fn linked_name(link: &str) -> String {
    let plain = unescaped(link);
    plain
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Whether `link` is to somewhere on the web.
#[must_use]
pub fn linked_on_web(link: &str) -> bool {
    let start = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    start.starts_with("http://") || start.starts_with("https://")
}

/// Whether the file named `name` is one Opal plays.
fn played(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|end| end.to_str())
        .is_some_and(|end| PLAYED.contains(&end.to_ascii_lowercase().as_str()))
}

/// The web address to play `link` from, when it is to a video or sound
/// file on the web. A link to a page, as an online video is, has none.
#[must_use]
pub fn linked_address(link: &str) -> Option<&str> {
    let file = link.split(['?', '#']).next().unwrap_or(link);
    (linked_on_web(link) && played(&linked_name(file))).then_some(link)
}

/// Whether `name`, a part of the file or a link, is a MIDI file: notes
/// to play, with no sound of their own.
#[must_use]
pub fn is_midi(name: &str) -> bool {
    let file = linked_name(name.split(['?', '#']).next().unwrap_or(name));
    Path::new(&file)
        .extension()
        .and_then(|end| end.to_str())
        .is_some_and(|end| {
            ["mid", "midi", "rmi", "kar"].contains(&end.to_ascii_lowercase().as_str())
        })
}

/// Where on this computer the video or sound `link` names might be, the
/// likeliest first: where the link says, then beside the presentation in
/// `folder`. Empty for a link to anything Opal doesn't play, or to
/// somewhere that is no file here (a web address).
#[must_use]
pub fn linked_places(link: &str, folder: &Path) -> Vec<PathBuf> {
    let name = linked_name(link);
    if !played(&name) {
        return Vec::new();
    }
    let plain = unescaped(link).replace('\\', "/");
    let mut places = Vec::new();
    if let Some(rest) = plain
        .strip_prefix("file:")
        .or_else(|| plain.strip_prefix("FILE:"))
    {
        let rest = rest.trim_start_matches('/');
        // A drive letter stands as it is; anything else starts at the top.
        let drive = rest.as_bytes().get(1) == Some(&b':');
        places.push(if drive {
            PathBuf::from(rest)
        } else {
            PathBuf::from(format!("/{rest}"))
        });
    } else if plain.contains("://") {
        return Vec::new();
    } else if Path::new(&plain).is_absolute() {
        places.push(PathBuf::from(&plain));
    } else {
        places.push(folder.join(&plain));
    }
    let beside = folder.join(&name);
    if !places.contains(&beside) {
        places.push(beside);
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_on_the_web_has_an_address_and_a_page_has_none() {
        let file = "https://example.com/clips/Welcome%20clip.MP4?size=large#start";
        assert_eq!(linked_address(file), Some(file));
        assert_eq!(
            linked_address("HTTP://example.com/a.mp3"),
            Some("HTTP://example.com/a.mp3")
        );
        // An online video is a page, and nothing else is fetched.
        let page = "https://www.youtube.com/embed/abc123?feature=oembed";
        assert!(linked_on_web(page));
        assert_eq!(linked_address(page), None);
        assert_eq!(linked_address("https://example.com/notes.txt"), None);
        assert_eq!(linked_address("file:///D:/Music/a.mp3"), None);
        assert_eq!(linked_address("ftp://example.com/a.mp3"), None);
        assert!(!linked_on_web("file:///D:/https://a.mp3"));
    }

    #[test]
    fn midi_files_are_told_by_their_names() {
        assert!(is_midi("/ppt/media/media1.mid"));
        assert!(is_midi("file:///D:/Music/Hymn.MIDI"));
        assert!(!is_midi("/ppt/media/media1.mp3"));
        assert!(!is_midi("/ppt/media/midi.wav"));
    }

    #[test]
    fn only_links_to_videos_and_sounds_are_listed() {
        let text = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.microsoft.com/office/2007/relationships/media" Target="file:///D:/Music/A%20song.mp3" TargetMode="External"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/video" Target="../media/media1.mp4"/></Relationships>"#;
        assert_eq!(links(text), ["file:///D:/Music/A%20song.mp3"]);
    }

    #[test]
    fn a_link_is_looked_for_where_it_says_and_beside_the_presentation() {
        let folder = Path::new("/Users/me/Talks");
        assert_eq!(linked_name("file:///D:/Music/A%20song.mp3"), "A song.mp3");
        assert_eq!(
            linked_places("file:////Users/me/Music/A%20song.mp3", folder),
            [
                PathBuf::from("/Users/me/Music/A song.mp3"),
                PathBuf::from("/Users/me/Talks/A song.mp3"),
            ]
        );
        assert_eq!(
            linked_places("file:///D:/Music/A%20song.mp3", folder),
            [
                PathBuf::from("D:/Music/A song.mp3"),
                PathBuf::from("/Users/me/Talks/A song.mp3"),
            ]
        );
        assert_eq!(
            linked_places(r"clips\intro.mp4", folder),
            [
                PathBuf::from("/Users/me/Talks/clips/intro.mp4"),
                PathBuf::from("/Users/me/Talks/intro.mp4"),
            ]
        );
        // Nothing but a video or sound, and nothing on the web.
        assert_eq!(
            linked_places("file:///Users/me/.ssh/id_ed25519", folder),
            Vec::<PathBuf>::new()
        );
        assert_eq!(
            linked_places("https://example.com/a.mp4", folder),
            Vec::<PathBuf>::new()
        );
    }
}
