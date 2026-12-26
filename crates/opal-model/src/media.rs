//! Media files (`kind: media`) and live feeds (`kind: camera`).
//!
//! A media item is one picture, video or sound file in the library (kept
//! beside the item), with how to play it: part of it (`start`, `end`), round
//! again (`loop`), how loud, and how a picture or video fills the screen
//! (`fit` and `focus`, as for a theme's image layers). Its size and length
//! are what Opal read from the file, kept so the library can show them
//! without opening it; they are never used for layout.
//!
//! A live feed is a camera or capture device on this computer, found by its
//! name on each computer it is used on, or a network stream by its address.
//!
//! The format is specified in `docs/format/library-item.md` (Media files
//! and Live feeds).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::AssetRef;
use crate::names::named_enum;
use crate::theme::{Focus, MediaFit};

named_enum! {
    /// What a media file is.
    pub enum MediaType {
        /// A picture: PNG, JPEG, WebP and so on.
        Image = "image",
        /// A video, with or without sound.
        Video = "video",
        /// Sound only.
        Audio = "audio",
    }
}

/// The extensions of the pictures Opal knows.
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "avif",
];
/// The extensions of the videos Opal knows.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "ts", "mts", "m2ts",
];
/// The extensions of the sound files Opal knows.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aif", "aiff",
];

impl MediaType {
    /// The type of a file, from its extension (ignoring case), if Opal
    /// knows it.
    #[must_use]
    pub fn from_extension(extension: &str) -> Option<Self> {
        let extension = extension.to_ascii_lowercase();
        let has = |list: &[&str]| list.contains(&extension.as_str());
        if has(IMAGE_EXTENSIONS) {
            Some(Self::Image)
        } else if has(VIDEO_EXTENSIONS) {
            Some(Self::Video)
        } else if has(AUDIO_EXTENSIONS) {
            Some(Self::Audio)
        } else {
            None
        }
    }
}

/// A media item's `content`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaContent {
    /// What the file is.
    #[serde(rename = "type")]
    pub media_type: MediaType,
    /// The file, in the library's assets. It must also be in the item's
    /// `assets`.
    pub asset: AssetRef,
    /// The file's name when it was added, such as `sunrise.mp4`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// The picture's width in pixels, as read from the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// The picture's height in pixels, as read from the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The length in seconds, as read from the file (video and sound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Play from this many seconds in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// Stop this many seconds in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// Start again at the end.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<bool>,
    /// How loud, from 0 (silent) to 1 (as recorded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    /// How a picture or video fills the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<MediaFit>,
    /// The point to keep in view when cropping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    /// The colour behind a picture or video, `#RRGGBB`: what shows around
    /// one that is contained, and through a picture's transparent parts.
    /// Black when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A live feed's `content`: a device on this computer, or a network stream.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraContent {
    /// The camera or capture device's name, as the computer lists it,
    /// such as "Studio Camera". Each computer finds its own device by
    /// this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Or a network stream's address: `srt://`, `rtmp://`, `rtsp://`, or an
    /// `https://` HLS playlist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Or an NDI source's name, as NDI lists it, such as
    /// "STUDIO-PC (Camera 1)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ndi: Option<String>,
    /// Play the feed's sound too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// How the picture fills the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<MediaFit>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The part of a clip `length` seconds long (when known) that plays from
/// `start` to `end` seconds in: both kept inside the clip, the start a
/// little before its end, and no end at or before the start (it plays to
/// the end of the clip instead).
#[must_use]
pub fn clip_part(start: Option<f64>, end: Option<f64>, length: Option<f64>) -> (f64, Option<f64>) {
    let length = length.filter(|l| l.is_finite() && *l > 0.0);
    let mut start = start.filter(|s| s.is_finite()).unwrap_or(0.0).max(0.0);
    if let Some(length) = length {
        start = start.min((length - 0.1).max(0.0));
    }
    let end = end
        .filter(|e| e.is_finite())
        .map(|e| length.map_or(e, |length| e.min(length)))
        .filter(|e| *e > start);
    (start, end)
}

/// Where a clip playing round from `start` to `end` (see [`clip_part`])
/// is `elapsed` seconds after it began.
#[must_use]
pub fn clip_position(start: f64, end: Option<f64>, elapsed: f64) -> f64 {
    let elapsed = elapsed.max(0.0);
    match end {
        Some(end) if end > start => start + elapsed % (end - start),
        _ => start + elapsed,
    }
}

impl MediaContent {
    /// Whether this is a picture.
    #[must_use]
    pub fn is_image(&self) -> bool {
        self.media_type == MediaType::Image
    }

    /// The one slide a media item shows: no words, so only its theme (the
    /// picture, or the playing video) is drawn.
    #[must_use]
    pub fn slide(&self) -> crate::resolve::ResolvedSlide {
        empty_slide("picture")
    }

    /// The theme a media item is shown with: a picture alone on its
    /// background colour (black by default), with its own `fit` and
    /// `focus`; for video and sound, nothing drawn, so the playing video
    /// (placed by [`MediaContent::placement`]) or black shows.
    #[must_use]
    pub fn theme(&self) -> crate::theme::ThemeContent {
        if self.is_image() {
            let mut theme = crate::theme::ThemeContent::picture(
                self.asset.clone(),
                self.fit.clone(),
                self.focus.clone(),
            );
            if let Some(colour) = self.background_colour() {
                theme.background = Some(colour.to_owned());
            }
            theme
        } else {
            crate::theme::ThemeContent::playing()
        }
    }

    /// The background colour, if one is set and reads as a colour.
    #[must_use]
    pub fn background_colour(&self) -> Option<&str> {
        self.background
            .as_deref()
            .filter(|colour| crate::text::is_colour(colour))
    }

    /// How a video fills the screen: its fit (covering it by default), the
    /// point kept in view, and the colour around it.
    #[must_use]
    pub fn placement(&self) -> VideoPlacement {
        let fit = match &self.fit {
            Some(MediaFit::Contain) => VideoFit::Contain,
            Some(MediaFit::Stretch) => VideoFit::Stretch,
            _ => VideoFit::Cover,
        };
        let focus = self.focus.as_ref();
        let at = |value: Option<f64>| {
            value
                .filter(|v| v.is_finite())
                .map_or(0.5, |v| v.clamp(0.0, 1.0))
        };
        VideoPlacement {
            fit,
            focus: (at(focus.and_then(|f| f.x)), at(focus.and_then(|f| f.y))),
            background: self
                .background_colour()
                .and_then(crate::theme::Colour::parse)
                .map(|c| [c.r, c.g, c.b, c.a]),
            within: None,
        }
    }

    /// Whether it plays (video or sound) rather than shows a picture.
    #[must_use]
    pub fn plays(&self) -> bool {
        matches!(self.media_type, MediaType::Video | MediaType::Audio)
    }
}

/// How a video fills the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoFit {
    /// Fill the screen, cropping around the focal point.
    #[default]
    Cover,
    /// Show all of it, with the background colour around it.
    Contain,
    /// Fill the screen exactly, changing its shape.
    Stretch,
}

/// Where a playing video goes on the screen, for the outputs and Preview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoPlacement {
    /// How it fills the screen.
    pub fit: VideoFit,
    /// The point kept in view when cropping, as fractions across and down.
    pub focus: (f64, f64),
    /// The colour around it (red, green, blue, alpha), or black.
    pub background: Option<[u8; 4]>,
    /// A box on a page that it fills exactly, in place of the screen: a
    /// video on a presentation's slide.
    pub within: Option<PageBox>,
}

/// A box on a page, the page itself shown whole in the middle of the
/// screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageBox {
    /// Its left edge, as a fraction of the page's width.
    pub x: f64,
    /// Its top edge, as a fraction of the page's height.
    pub y: f64,
    /// Its width, as a fraction of the page's.
    pub width: f64,
    /// Its height, as a fraction of the page's.
    pub height: f64,
    /// The page's width over its height.
    pub aspect: f64,
}

impl Default for VideoPlacement {
    fn default() -> Self {
        Self {
            fit: VideoFit::Cover,
            focus: (0.5, 0.5),
            background: None,
            within: None,
        }
    }
}

impl VideoPlacement {
    /// Where a video of `video_aspect` (width over height) goes on a screen
    /// of `screen_aspect`: its scale and offset in screen fractions (so it
    /// covers `offset .. offset + scale`). Covering crops around the focal
    /// point; containing leaves bars; stretching fills the screen exactly.
    /// With [`Self::within`], it fills that box on its page instead.
    #[must_use]
    pub fn rect(&self, video_aspect: f64, screen_aspect: f64) -> ([f64; 2], [f64; 2]) {
        if !(video_aspect.is_finite() && screen_aspect.is_finite())
            || video_aspect <= 0.0
            || screen_aspect <= 0.0
        {
            return ([1.0, 1.0], [0.0, 0.0]);
        }
        if let Some(place) = self.within.filter(|place| place.aspect > 0.0) {
            // The page sits whole in the middle of the screen, and the
            // video fills its box on it whatever its own shape.
            let ratio = place.aspect / screen_aspect;
            let page = if ratio >= 1.0 {
                [1.0, 1.0 / ratio]
            } else {
                [ratio, 1.0]
            };
            return (
                [page[0] * place.width, page[1] * place.height],
                [
                    (1.0 - page[0]) / 2.0 + page[0] * place.x,
                    (1.0 - page[1]) / 2.0 + page[1] * place.y,
                ],
            );
        }
        let ratio = video_aspect / screen_aspect;
        let scale = match self.fit {
            VideoFit::Stretch => [1.0, 1.0],
            VideoFit::Cover if ratio >= 1.0 => [ratio, 1.0],
            VideoFit::Cover => [1.0, 1.0 / ratio],
            VideoFit::Contain if ratio >= 1.0 => [1.0, 1.0 / ratio],
            VideoFit::Contain => [ratio, 1.0],
        };
        let place = |scale: f64, focus: f64| {
            if scale > 1.0 {
                // Keep the focal point where it is on the screen, as far as
                // the video reaches.
                (focus - focus * scale).clamp(1.0 - scale, 0.0)
            } else {
                (1.0 - scale) / 2.0
            }
        };
        (
            scale,
            [place(scale[0], self.focus.0), place(scale[1], self.focus.1)],
        )
    }
}

/// A slide with no words, so only its theme is drawn: what pictures,
/// playing media and live feeds show. `section` names it.
#[must_use]
pub fn empty_slide(section: &str) -> crate::resolve::ResolvedSlide {
    use crate::lyrics::SectionType;
    use crate::resolve::{ResolvedSlide, ResolvedText, TextSource};
    ResolvedSlide {
        section: crate::ids::SectionId::from(section),
        section_type: SectionType::Other,
        label: None,
        position: 0,
        occurrence: 0,
        slide_index: 0,
        slide_count: 1,
        primary: ResolvedText {
            language: None,
            source: TextSource::Original,
            lines: Vec::new(),
            breaks: Vec::new(),
        },
        secondary: None,
    }
}

/// The network addresses a live feed may use.
pub const STREAM_SCHEMES: &[&str] = &["srt", "rtmp", "rtmps", "rtsp", "https", "http"];

/// Whether `url` is a network address a live feed may use.
#[must_use]
pub fn is_stream_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, rest)| {
        STREAM_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()) && !rest.trim().is_empty()
    })
}

#[cfg(test)]
mod clip_tests {
    use super::*;

    #[test]
    fn a_clips_part_stays_inside_it() {
        // The whole clip by default.
        assert_eq!(clip_part(None, None, Some(30.0)), (0.0, None));
        assert_eq!(
            clip_part(Some(2.0), Some(5.0), Some(30.0)),
            (2.0, Some(5.0))
        );
        // Past the clip's length: clamped to it.
        assert_eq!(
            clip_part(Some(2.0), Some(45.0), Some(30.0)),
            (2.0, Some(30.0))
        );
        let (start, end) = clip_part(Some(10.0), None, Some(3.0));
        assert!((start - 2.9).abs() < 1e-9 && end.is_none());
        // An end at or before the start plays to the end of the clip.
        assert_eq!(clip_part(Some(4.0), Some(4.0), Some(30.0)), (4.0, None));
        assert_eq!(clip_part(Some(4.0), Some(1.0), None), (4.0, None));
        // Nonsense is left out.
        assert_eq!(clip_part(Some(-3.0), Some(f64::NAN), None), (0.0, None));
    }

    #[test]
    fn a_looping_part_wraps_inside_start_and_end() {
        assert!((clip_position(2.0, Some(5.0), 0.0) - 2.0).abs() < 1e-9);
        assert!((clip_position(2.0, Some(5.0), 2.5) - 4.5).abs() < 1e-9);
        assert!((clip_position(2.0, Some(5.0), 3.5) - 2.5).abs() < 1e-9);
        assert!((clip_position(2.0, Some(5.0), 31.0) - 3.0).abs() < 1e-9);
        assert!((clip_position(2.0, None, 31.0) - 33.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_on_a_page_fills_its_box_wherever_the_page_sits() {
        let placement = VideoPlacement {
            within: Some(PageBox {
                x: 0.5,
                y: 0.25,
                width: 0.5,
                height: 0.5,
                aspect: 4.0 / 3.0,
            }),
            ..VideoPlacement::default()
        };
        // On a screen of the page's shape, the box is where it is drawn.
        assert_eq!(
            placement.rect(16.0 / 9.0, 4.0 / 3.0),
            ([0.5, 0.5], [0.5, 0.25])
        );
        // On a wider screen the page has bars at its sides.
        let (scale, offset) = placement.rect(1.0, 16.0 / 9.0);
        assert!((scale[0] - 0.375).abs() < 1e-9 && (scale[1] - 0.5).abs() < 1e-9);
        assert!((offset[0] - 0.5).abs() < 1e-9 && (offset[1] - 0.25).abs() < 1e-9);
    }

    #[test]
    fn types_come_from_extensions() {
        assert_eq!(MediaType::from_extension("JPG"), Some(MediaType::Image));
        assert_eq!(MediaType::from_extension("mov"), Some(MediaType::Video));
        assert_eq!(MediaType::from_extension("m4a"), Some(MediaType::Audio));
        assert_eq!(MediaType::from_extension("pdf"), None);
    }

    #[test]
    fn streams_need_a_known_scheme() {
        assert!(is_stream_url("srt://10.0.0.5:9000"));
        assert!(is_stream_url("https://example.org/live.m3u8"));
        assert!(!is_stream_url("file:///etc/passwd"));
        assert!(!is_stream_url("rtmp://"));
        assert!(!is_stream_url("camera"));
    }

    #[test]
    fn videos_cover_contain_or_stretch() {
        let close =
            |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        let mut placement = VideoPlacement::default();
        // A 4:3 video on a 16:9 screen covers it, cropping top and bottom
        // around the middle.
        let (scale, offset) = placement.rect(4.0 / 3.0, 16.0 / 9.0);
        assert!(close(scale, [1.0, 4.0 / 3.0]));
        assert!(close(offset, [0.0, -1.0 / 6.0]));
        // With the focal point at the top, the top stays in view.
        placement.focus = (0.5, 0.0);
        let (_, offset) = placement.rect(4.0 / 3.0, 16.0 / 9.0);
        assert!(close(offset, [0.0, 0.0]));
        // Contained, it has bars at the sides.
        placement.fit = VideoFit::Contain;
        let (scale, offset) = placement.rect(4.0 / 3.0, 16.0 / 9.0);
        assert!(close(scale, [0.75, 1.0]));
        assert!(close(offset, [0.125, 0.0]));
        placement.fit = VideoFit::Stretch;
        assert!(close(placement.rect(4.0 / 3.0, 16.0 / 9.0).0, [1.0, 1.0]));
    }

    #[test]
    fn placement_comes_from_the_item() {
        let content: MediaContent = serde_json::from_value(serde_json::json!({
            "type": "video", "asset": "blake3:ab", "fit": "contain",
            "focus": {"x": 2.0}, "background": "#102030"
        }))
        .unwrap();
        let placement = content.placement();
        assert_eq!(placement.fit, VideoFit::Contain);
        assert_eq!(placement.focus, (1.0, 0.5));
        assert_eq!(placement.background, Some([0x10, 0x20, 0x30, 0xff]));
        // A picture shows on its background colour.
        let picture = MediaContent {
            media_type: MediaType::Image,
            ..content
        };
        assert_eq!(picture.theme().background.as_deref(), Some("#102030"));
    }

    #[test]
    fn content_round_trips_with_unknown_fields() {
        let json = serde_json::json!({
            "type": "video", "asset": "blake3:ab", "fileName": "a.mp4",
            "duration": 12.5, "loop": true, "fit": "contain", "shiny": 1
        });
        let content: MediaContent = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(content.media_type, MediaType::Video);
        assert_eq!(content.looped, Some(true));
        assert_eq!(serde_json::to_value(&content).unwrap(), json);
    }
}
