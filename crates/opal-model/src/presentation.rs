//! Presentation files (`kind: presentation`) and web pages (`kind: web`).
//!
//! A presentation is a PDF, PowerPoint, Keynote or Impress file in the
//! library (kept beside the item), with how it is shown: drawn by Opal from
//! the file itself, converted to pictures that Opal shows (both with its
//! transitions and outputs), or opened in its own application and moved
//! through from Opal ("live").
//!
//! A web page is an address shown over an output.
//!
//! The format is specified in `docs/format/library-item.md` (Presentations
//! and Web pages).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::AssetRef;
use crate::names::named_enum;

named_enum! {
    /// What a presentation file is.
    pub enum PresentationType {
        /// A PDF.
        Pdf = "pdf",
        /// A PowerPoint presentation.
        Powerpoint = "powerpoint",
        /// A Keynote presentation.
        Keynote = "keynote",
        /// An Impress presentation (an `OpenDocument` file, from `LibreOffice`).
        Impress = "impress",
    }
}

impl PresentationType {
    /// The type of a file, from its extension (ignoring case), if Opal
    /// knows it.
    #[must_use]
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "pptx" | "ppt" | "pps" | "ppsx" => Some(Self::Powerpoint),
            "key" => Some(Self::Keynote),
            "odp" => Some(Self::Impress),
            _ => None,
        }
    }

    /// Every extension Opal knows for presentations.
    pub const EXTENSIONS: &'static [&'static str] =
        &["pdf", "pptx", "ppt", "pps", "ppsx", "key", "odp"];
}

named_enum! {
    /// How a presentation is shown.
    pub enum PresentationShow {
        /// Read and drawn by Opal itself, on every output, with no other
        /// application. For `PowerPoint` (`.pptx`) files.
        Drawn = "drawn",
        /// Converted to pictures that Opal shows itself, with its own
        /// transitions, on every output.
        Images = "images",
        /// Opened in its own application, which shows it; Opal moves
        /// through it. Keeps the application's animations and video.
        Live = "live",
    }
}

/// A presentation item's `content`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationContent {
    /// What the file is.
    #[serde(rename = "type")]
    pub presentation_type: PresentationType,
    /// The file, in the library's assets. It must also be in the item's
    /// `assets`.
    pub asset: AssetRef,
    /// The file's name when it was added, such as `sermon.pptx`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// How it is shown. Without one, Opal draws `PowerPoint` (`.pptx`)
    /// files, PDFs are converted to pictures and other files are
    /// controlled live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<PresentationShow>,
    /// Whether its slides move on by themselves after the times the file
    /// sets, when Opal draws it: `true` or `false` for this presentation,
    /// whatever the computer's setting. Without it, the setting decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timings: Option<bool>,
    /// Whether its speaker notes show beside its slides in Preview and
    /// Live: `true` or `false` for this presentation, whatever the
    /// computer's setting. Without it, the setting decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<bool>,
    /// The slides as pictures, once converted, in order. Each must also be
    /// in the item's `assets`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<AssetRef>,
    /// The file the pictures were made from, by the BLAKE3 hash of its
    /// contents then. When the file no longer has that hash (it was changed
    /// in place), the pictures are out of date and are made again where an
    /// app can. Without it, `images` are taken as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images_from: Option<AssetRef>,
    /// Font files added for the fonts the file names, for a presentation
    /// Opal draws. They travel with the item, as a theme's do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<crate::theme::FontFamily>,
    /// The font to use in place of one the file names, by that one's
    /// name, for a presentation Opal draws.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub font_replacements: std::collections::BTreeMap<String, String>,
    /// The videos and sounds the file links to instead of keeping, copied
    /// in when the file was added. They travel with the item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<LinkedFile>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A video or sound a presentation's file links to, kept with its item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedFile {
    /// The link, as the presentation's file writes it.
    pub link: String,
    /// The file it named, in the library's assets. It must also be in the
    /// item's `assets`.
    pub asset: AssetRef,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl PresentationContent {
    /// How it is shown: its own choice, else drawn by Opal for a file it
    /// can read, pictures for PDFs and live for the rest. A file Opal can't
    /// read is never drawn, whatever the item says.
    #[must_use]
    pub fn shown(&self) -> PresentationShow {
        let usual = match self.presentation_type {
            PresentationType::Pdf => PresentationShow::Images,
            _ if self.drawable() => PresentationShow::Drawn,
            _ => PresentationShow::Live,
        };
        match self.show.clone() {
            Some(PresentationShow::Drawn) if !self.drawable() => PresentationShow::Live,
            Some(show) => show,
            None => usual,
        }
    }

    /// Chooses how it is shown: `drawn`, `live` or `images`, or `None`
    /// for the usual way for its kind of file.
    ///
    /// # Errors
    ///
    /// Says why not, for a way that isn't one or `drawn` for a file Opal
    /// can't read; nothing changes.
    pub fn choose_show(&mut self, show: Option<&str>) -> Result<(), &'static str> {
        self.show = match show {
            None => None,
            Some("drawn") if self.drawable() => Some(PresentationShow::Drawn),
            Some("drawn") => return Err("Opal draws only .pptx and .ppsx files itself"),
            Some("live") => Some(PresentationShow::Live),
            Some("images") => Some(PresentationShow::Images),
            Some(_) => return Err("show is drawn, live or images"),
        };
        Ok(())
    }

    /// Whether Opal can read the file and draw its slides itself: a
    /// `PowerPoint` file in the newer format (`.pptx` or `.ppsx`), going by
    /// the name it was added with.
    #[must_use]
    pub fn drawable(&self) -> bool {
        self.presentation_type == PresentationType::Powerpoint
            && self.file_name.as_deref().is_some_and(is_drawable)
    }
}

/// A web page item's `content`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebContent {
    /// The page's address (`https://`, or `http://` on a local network).
    pub url: String,
    /// How large to show it, where 1 is as the page asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Whether Opal can read a presentation file called `name` and draw its
/// slides itself: a `PowerPoint` file in the newer format (`.pptx` or
/// `.ppsx`).
#[must_use]
pub fn is_drawable(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(extension.to_ascii_lowercase().as_str(), "pptx" | "ppsx")
    })
}

/// Whether `url` is a web page address an item may use.
#[must_use]
pub fn is_web_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, rest)| {
        matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") && !rest.trim().is_empty()
    })
}

/// Whether `url` is a YouTube video's page (`youtube.com/watch`,
/// `/shorts/`, `/live/`, `/embed/`, or a `youtu.be` link), whose video
/// Opal can play, pause and restart, and fit to the screen.
#[must_use]
pub fn is_youtube_video(url: &str) -> bool {
    let Some((scheme, rest)) = url.trim().split_once("://") else {
        return false;
    };
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return false;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let path = path.split('#').next().unwrap_or_default();
    if host == "youtu.be" {
        return path.split('?').next().is_some_and(|id| !id.is_empty());
    }
    let youtube = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com");
    if !youtube {
        return false;
    }
    let (page, query) = path.split_once('?').unwrap_or((path, ""));
    match page.trim_end_matches('/') {
        "watch" => query
            .split('&')
            .any(|pair| pair.strip_prefix("v=").is_some_and(|id| !id.is_empty())),
        page => ["shorts/", "live/", "embed/"]
            .iter()
            .any(|start| page.strip_prefix(start).is_some_and(|id| !id.is_empty())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_videos_are_known_by_address() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=30",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/abc123",
            "https://www.youtube.com/live/abc123",
            "https://www.youtube-nocookie.com/embed/abc123",
            "HTTPS://WWW.YOUTUBE.COM/watch?v=x",
        ] {
            assert!(is_youtube_video(url), "{url}");
        }
        for url in [
            "https://www.youtube.com/",
            "https://www.youtube.com/watch",
            "https://www.youtube.com/@channel",
            "https://youtu.be/",
            "https://notyoutube.com/watch?v=x",
            "https://example.org/?u=https://youtube.com/watch?v=x",
            "file:///youtube.com/watch?v=x",
        ] {
            assert!(!is_youtube_video(url), "{url}");
        }
    }

    #[test]
    fn types_come_from_extensions() {
        assert_eq!(
            PresentationType::from_extension("PPTX"),
            Some(PresentationType::Powerpoint)
        );
        assert_eq!(
            PresentationType::from_extension("key"),
            Some(PresentationType::Keynote)
        );
        assert_eq!(PresentationType::from_extension("mp4"), None);
    }

    #[test]
    fn pdfs_are_pictures_and_the_rest_live_by_default() {
        let content = |kind: &str| -> PresentationContent {
            serde_json::from_value(serde_json::json!({
                "type": kind, "asset": format!("blake3:{}", "a".repeat(64))
            }))
            .unwrap()
        };
        assert_eq!(content("pdf").shown(), PresentationShow::Images);
        assert_eq!(content("keynote").shown(), PresentationShow::Live);
        // Without a name to go by, a PowerPoint file is taken as one Opal
        // can't read.
        assert_eq!(content("powerpoint").shown(), PresentationShow::Live);
    }

    #[test]
    fn opal_draws_the_powerpoint_files_it_can_read_unless_told_otherwise() {
        let content = |name: &str, show: Option<&str>| -> PresentationContent {
            serde_json::from_value(serde_json::json!({
                "type": "powerpoint", "asset": format!("blake3:{}", "a".repeat(64)),
                "fileName": name, "show": show
            }))
            .unwrap()
        };
        assert_eq!(content("Talk.PPTX", None).shown(), PresentationShow::Drawn);
        assert_eq!(content("talk.ppsx", None).shown(), PresentationShow::Drawn);
        assert_eq!(
            content("talk.pptx", Some("live")).shown(),
            PresentationShow::Live
        );
        assert_eq!(
            content("talk.pptx", Some("images")).shown(),
            PresentationShow::Images
        );
        // The older format isn't read, so it is never drawn.
        assert_eq!(content("talk.ppt", None).shown(), PresentationShow::Live);
        assert_eq!(
            content("talk.ppt", Some("drawn")).shown(),
            PresentationShow::Live
        );
        // Choosing a way: only one there is, and drawn only for a file
        // Opal reads.
        let mut new = content("talk.pptx", None);
        assert_eq!(new.choose_show(Some("live")), Ok(()));
        assert_eq!(new.shown(), PresentationShow::Live);
        assert_eq!(new.choose_show(None), Ok(()));
        assert_eq!(new.shown(), PresentationShow::Drawn);
        assert!(new.choose_show(Some("sideways")).is_err());
        let mut old = content("talk.ppt", None);
        assert!(old.choose_show(Some("drawn")).is_err());
        assert_eq!(old.choose_show(Some("images")), Ok(()));
        assert_eq!(old.shown(), PresentationShow::Images);
    }

    #[test]
    fn web_pages_need_a_web_address() {
        assert!(is_web_url("https://example.org/notices"));
        assert!(is_web_url("http://192.168.1.20:8080"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
    }
}
