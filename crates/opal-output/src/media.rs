//! Reading media files for the core: their sizes and lengths, with
//! `opal-media` (GStreamer, when the `video` feature is on).

use std::time::Duration;

use std::sync::{Arc, Mutex};

use opal_core::ports::{
    DrawnThumbnail, MediaFacts, MediaProbe, SlideThumbnail, ThumbnailPort, ThumbnailSource,
};
use opal_render::RgbaImage;

/// Where the NDI runtime was installed, when GStreamer's NDI plugin
/// doesn't look there by itself: the app names it in
/// `NDI_RUNTIME_DIR_V6` before GStreamer starts.
#[must_use]
pub fn ndi_runtime_folder() -> Option<std::path::PathBuf> {
    opal_media::ndi::runtime_folder()
}

/// How long to spend reading one file.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to spend finding one video's frame for a thumbnail.
const FRAME_TIMEOUT: Duration = Duration::from_secs(8);

/// Draws a page of a PDF: its path, the page (0 first) and the longest
/// side; its width, height and RGBA pixels.
pub type PdfPageDrawer = fn(&std::path::Path, u32, u32) -> Result<(u32, u32, Vec<u8>), String>;

/// Reads the text of a PDF's pages: [`MediaThumbnails::pdf_text`].
pub type PdfTextReader = fn(&std::path::Path) -> Result<String, String>;

/// Draws thumbnails: pictures with the renderer's decoders, videos'
/// frames with `opal-media` (GStreamer, when the `video` feature is on),
/// PDF pages with what it is given (`opal-present`'s pdfium), and custom
/// slides with an offscreen renderer. Plug it
/// into the core with `CoreBuilder::thumbnail_port`.
#[derive(Debug, Clone, Default)]
pub struct MediaThumbnails {
    /// Draws PDF pages, when something can.
    pub pdf: Option<PdfPageDrawer>,
    /// Reads PDFs' text, when something can.
    pub pdf_text: Option<PdfTextReader>,
    /// The cache folder, where the pictures of presentations Opal draws
    /// are kept (see [`crate::SlideDrawer`]).
    pub cache: Option<std::path::PathBuf>,
}

impl ThumbnailPort for MediaThumbnails {
    fn draw(&self, source: &ThumbnailSource, longest: u32) -> Result<DrawnThumbnail, String> {
        let image = match source {
            ThumbnailSource::Picture(path) => {
                let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
                opal_render::thumbnail::picture(&bytes, longest)
                    .ok_or("not a picture Opal can read")?
            }
            ThumbnailSource::Video { path, at } => {
                let frame = opal_media::video_frame(path, *at, FRAME_TIMEOUT)
                    .ok_or("the video could not be decoded")?;
                opal_render::thumbnail::shrink(frame, longest)
            }
            ThumbnailSource::PdfPage { path, page } => {
                let draw = self.pdf.ok_or("nothing here can draw PDFs")?;
                let (width, height, pixels) = draw(path, *page, longest)?;
                opal_render::thumbnail::shrink(
                    RgbaImage {
                        width,
                        height,
                        pixels,
                    },
                    longest,
                )
            }
            ThumbnailSource::DrawnSlide { path, slide, fonts } => {
                // The slide's picture, as it shows; drawn now if it
                // hasn't been.
                let file = std::fs::read(path).map_err(|error| error.to_string())?;
                let hash = blake3::hash(&file).to_hex().to_string();
                drop(file);
                let pictures = crate::drawn::draw(
                    self.cache.as_deref(),
                    path,
                    &hash,
                    fonts,
                    &opal_core::ports::Progress::default(),
                )
                .map_err(|error| error.to_string())?;
                let page = pictures
                    .pages
                    .get(*slide as usize)
                    .ok_or("the presentation has no such slide")?;
                let bytes =
                    std::fs::read(pictures.picture(page)).map_err(|error| error.to_string())?;
                opal_render::thumbnail::picture(&bytes, longest)
                    .ok_or("not a picture Opal can read")?
            }
            ThumbnailSource::Slide(slide) => slide_picture(slide, longest)?,
        };
        if image.width == 0 || image.height == 0 {
            return Err("the picture is empty".into());
        }
        Ok(DrawnThumbnail {
            width: image.width,
            height: image.height,
            png: opal_render::thumbnail::png(&image)?,
        })
    }

    fn pdf_text(&self, path: &std::path::Path) -> Result<String, String> {
        let read = self.pdf_text.ok_or("nothing here can read PDFs")?;
        read(path)
    }
}

/// Reads media files with `opal-media`. Plug it into the core with
/// `CoreBuilder::media_probe`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFiles;

impl MediaProbe for MediaFiles {
    fn probe(&self, path: &std::path::Path) -> MediaFacts {
        let (size, duration) = opal_media::probe_file(path, PROBE_TIMEOUT);
        MediaFacts {
            width: size.map(|(w, _)| w),
            height: size.map(|(_, h)| h),
            duration,
        }
    }
}

/// The offscreen renderer custom slides' thumbnails are drawn with: made
/// the first time one is wanted, and kept (`Err` when there is no GPU, so
/// it isn't tried again and again).
static SLIDE_RENDERER: Mutex<Option<Result<opal_render::HeadlessRenderer, String>>> =
    Mutex::new(None);

/// A custom slide drawn as the outputs draw it, 16:9 with its longest side
/// `longest`: its words in its theme, over its background (or its
/// background video's frame).
fn slide_picture(slide: &SlideThumbnail, longest: u32) -> Result<RgbaImage, String> {
    use opal_model::theme::{SafeArea, ThemeContent, ThemeSource};
    use opal_render::{DeckSource, FolderAssets, SlideLook, ThemeSpec};
    let item = &slide.item;
    let (section, at) = item
        .body
        .lyrics()
        .and_then(|lyrics| {
            lyrics
                .sections
                .iter()
                .flat_map(|section| (0..section.slides.len()).map(move |i| (&section.id, i)))
                .nth(usize::try_from(slide.index).ok()?)
        })
        .ok_or("there is no such slide")?;
    let resolved = item
        .resolve(None, None)
        .map_err(|error| error.to_string())?;
    let words = resolved
        .slides
        .iter()
        .find(|s| s.section == *section && s.slide_index == at)
        .ok_or("the slide isn't shown")?;
    let assets: Arc<dyn opal_render::AssetSource> = Arc::new(FolderAssets::new(&slide.root));
    let spec = slide
        .theme
        .as_ref()
        .and_then(|theme| ThemeSpec::from_item(theme, ThemeSource::Direct, assets.clone()))
        .unwrap_or_else(|| ThemeSpec::builtin_with(assets));
    let still = slide
        .video
        .as_ref()
        .and_then(|(path, at)| opal_media::video_frame(path, *at, FRAME_TIMEOUT));
    let (width, height) = (longest, longest * 9 / 16);
    let mut held = SLIDE_RENDERER
        .lock()
        .map_err(|_| "the slide renderer stopped")?;
    let renderer = held
        .get_or_insert_with(|| {
            opal_render::HeadlessRenderer::new().map_err(|error| error.to_string())
        })
        .as_mut()
        .map_err(|error| error.clone())?;
    let deck = renderer.text(|text| {
        opal_render::build_deck(
            Some(text),
            &spec,
            &DeckSource {
                item,
                slides: std::slice::from_ref(words),
                library: &opal_model::style::NoStyles,
                licence: None,
                footer: None,
                look: &SlideLook::default(),
                safe: SafeArea::NONE,
                clock: None,
            },
            &[(width, height)],
        )
    });
    let drawn = deck.first().ok_or("the slide is empty")?;
    let image = match still {
        Some(still) => {
            let content = match slide.theme.as_ref().map(|theme| &theme.body) {
                Some(opal_model::Body::Theme { content, .. }) => (**content).clone(),
                _ => ThemeContent::basic(),
            };
            let frames = opal_render::VideoFrames::new(renderer.gpu());
            frames.set_placement(opal_render::background_video_placement(&content));
            frames.upload_still(&still);
            let mut over = drawn.clone();
            over.backdrop = None;
            over.theme = over.theme.take().map(|theme| {
                opal_render::SlideTheme::new(
                    theme.theme,
                    theme.target,
                    opal_render::ThemePart::OverVideo,
                )
                .with_footer_apart(theme.footer_apart)
            });
            let picture = opal_render::Picture::still(Some(Arc::new(over)));
            renderer.render(&picture, Some(&frames), width, height)
        }
        None => renderer.render_slide(drawn, width, height),
    };
    image.map_err(|error| error.to_string())
}
