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

/// Where on this computer the video or sound `link` names might be, the
/// likeliest first: where the link says, then beside the presentation in
/// `folder`. Empty for a link to anything Opal doesn't play, or to
/// somewhere that is no file here (a web address).
#[must_use]
pub fn linked_places(link: &str, folder: &Path) -> Vec<PathBuf> {
    let name = linked_name(link);
    let played = Path::new(&name)
        .extension()
        .and_then(|end| end.to_str())
        .is_some_and(|end| PLAYED.contains(&end.to_ascii_lowercase().as_str()));
    if !played {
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
