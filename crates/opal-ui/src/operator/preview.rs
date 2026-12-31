//! Theme previews for the theme editor: a sample song drawn with the theme
//! being changed, at several screen shapes, with a warning where its text
//! would fall below its smallest size.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "preview sizes are a few hundred pixels"
)]

use std::sync::Arc;

use opal_model::Item;
use opal_model::style::NoStyles;
use opal_model::theme::{Placeholder, ThemeSource};
use opal_render::theme::{SlideTheme, ThemePart};
use opal_render::{
    DeckSource, HeadlessRenderer, NoAssets, Slide, SlideLook, TextFrame, ThemeSpec, VerticalAlign,
    build_deck, deck_flow,
};

use super::editor_video::EditorVideo;

/// Which slide of an item a deck is drawn for.
#[derive(Clone, Copy)]
enum Which<'a> {
    /// Every section once, as the words page shows them: line `.2` of
    /// slide `.1` of section `.0`.
    Words((usize, usize, usize)),
    /// The first slide of the section at this position in this
    /// arrangement, as it shows it.
    Arrangement(&'a opal_model::VariationId, usize),
    /// Slide `.1` of section `.0` translated into `.2`: under the
    /// original when `.3`, or alone.
    Translation(usize, usize, &'a opal_model::LanguageTag, bool),
}
pub use super::editor_video::{
    Problem as VideoProblem, Source as VideoSourceKind, VideoState, Wanted,
};

/// Where file `asset` of `item` (perhaps an earlier version of it) is in
/// the library at `root`: where the library has it, or else where the
/// item says it put it, since a file only an earlier version uses may not
/// be listed with the library's other files.
pub fn item_file(
    root: &std::path::Path,
    files: &[opal_model::AssetEntry],
    asset: &opal_model::AssetRef,
) -> Option<std::path::PathBuf> {
    if let Some(path) = opal_render::FolderAssets::new(root).path(asset) {
        return Some(path);
    }
    let hash = asset.hash()?;
    files
        .iter()
        .filter(|file| file.blake3 == hash && !file.path.is_empty())
        .map(|file| {
            let mut path = root.to_owned();
            path.extend(file.path.split('/'));
            path
        })
        .find(|path| path.is_file())
}

/// An item's files: the library's, or where the item says they are.
#[derive(Debug)]
struct ItemAssets {
    root: std::path::PathBuf,
    files: Vec<opal_model::AssetEntry>,
}

impl opal_render::AssetSource for ItemAssets {
    fn read(&self, asset: &opal_model::AssetRef) -> Option<Arc<Vec<u8>>> {
        std::fs::read(item_file(&self.root, &self.files, asset)?)
            .ok()
            .map(Arc::new)
    }
}

/// A frame of a background video and how the video fills the screen.
pub type VideoStill = (
    opal_model::media::VideoPlacement,
    std::rc::Rc<opal_render::RgbaImage>,
);

/// Draws previews, keeping its own small renderer.
#[derive(Default)]
pub struct Previewer {
    renderer: Renderer,
    /// The background video playing in the editors, if one is.
    video: Option<EditorVideo>,
    /// The theme editor's canvas and the song editor's slide as last
    /// drawn over the video (the slide and its size), to draw again with
    /// each new frame.
    canvas_over_video: Option<(Arc<Slide>, u32, u32)>,
    slide_over_video: Option<(Arc<Slide>, u32, u32)>,
    /// The theme editor's canvas and the song editor's slide when showing an
    /// animated gradient background, to redraw smoothly on each tick.
    canvas_animated: Option<(Arc<Slide>, u32, u32)>,
    slide_animated: Option<(Arc<Slide>, u32, u32)>,
    /// Clock origin for animated gradient previews in the editors.
    gradient_epoch: Option<std::time::Instant>,
    /// What date fields on the slides show.
    pub fields: opal_model::text::FieldValues,
}

/// `slide` as drawn over a playing background video: without its backdrop
/// (the video shows there) and with only the layers above the video, as
/// the outputs draw it.
fn over_video(slide: &Slide) -> Slide {
    let mut slide = slide.clone();
    slide.backdrop = None;
    slide.theme = slide.theme.take().map(|theme| {
        SlideTheme::new(theme.theme, theme.target, ThemePart::OverVideo)
            .with_footer_apart(theme.footer_apart)
    });
    slide
}

/// `image` as an interface picture.
fn image_of(image: &opal_render::RgbaImage) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &image.pixels,
        image.width,
        image.height,
    );
    slint::Image::from_rgba8(buffer)
}

/// `slide` drawn at `width` × `height`: over `video`'s newest frame when one
/// plays, else with its own background.
fn draw(
    renderer: &mut HeadlessRenderer,
    slide: &Slide,
    (width, height): (u32, u32),
    video: Option<&opal_render::VideoFrames>,
) -> Option<slint::Image> {
    let image = match video {
        Some(frames) => {
            let picture = opal_render::Picture::still(Some(Arc::new(over_video(slide))));
            renderer.render(&picture, Some(frames), width, height).ok()
        }
        None => renderer.render_slide(slide, width, height).ok(),
    };
    image.as_ref().map(image_of)
}

/// An item's slides, which of them is wanted, and its part (from 0) of
/// how many.
type ItemDeck = (Vec<Slide>, (usize, (usize, usize)));

/// The GPU every previewer draws with, made once and kept for the whole
/// run: each making its own device made the theme editor slow to open.
static PREVIEW_GPU: std::sync::OnceLock<Option<opal_render::Gpu>> = std::sync::OnceLock::new();

/// A renderer on the previewers' shared GPU.
fn new_renderer() -> Renderer {
    PREVIEW_GPU
        .get_or_init(|| opal_render::Gpu::new().ok())
        .clone()
        .and_then(|gpu| HeadlessRenderer::with_gpu(gpu, opal_render::Pipeline::Gpu).ok())
        .map_or(Renderer::NoGpu, |r| Renderer::Ready(Box::new(r)))
}

impl Previewer {
    /// Plays `wanted` behind the editors' pictures (or stops, for `None`),
    /// opening paused when `paused` and nothing played before.
    pub fn set_video(&mut self, wanted: Option<Wanted>, paused: bool) {
        let Some(wanted) = wanted else {
            self.video = None;
            self.canvas_over_video = None;
            self.slide_over_video = None;
            return;
        };
        if self
            .video
            .as_mut()
            .is_some_and(|video| video.plays(&wanted))
        {
            return;
        }
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &self.renderer else {
            return;
        };
        let paused = self.video.as_ref().map_or(paused, |v| v.state().paused);
        self.video = Some(EditorVideo::start(renderer.gpu(), wanted, paused));
    }

    /// Pauses the video (holding its frame) or plays it on.
    pub fn set_video_paused(&mut self, paused: bool) {
        if let Some(video) = &mut self.video {
            video.set_paused(paused);
        }
    }

    /// Where the video is, if one plays.
    pub fn video_state(&self) -> Option<VideoState> {
        self.video.as_ref().map(EditorVideo::state)
    }

    /// True when either editor preview is showing an animated gradient.
    pub fn has_animated_gradient(&self) -> bool {
        self.canvas_animated.is_some() || self.slide_animated.is_some()
    }

    /// Stops animated gradient preview tracking (when the editor closes).
    pub fn clear_animated_gradients(&mut self) {
        self.canvas_animated = None;
        self.slide_animated = None;
    }

    fn gradient_elapsed(&mut self) -> f32 {
        let epoch = *self
            .gradient_epoch
            .get_or_insert_with(std::time::Instant::now);
        epoch.elapsed().as_secs_f32()
    }

    /// Looks at the video and any animated gradient; with a new frame, the
    /// canvas and the slide drawn again, for those shown.
    pub fn video_tick(&mut self) -> (Option<slint::Image>, Option<slint::Image>) {
        let video_changed = self.video.as_mut().is_some_and(EditorVideo::tick);
        let animated = (self.canvas_animated.is_some() || self.slide_animated.is_some())
            && !crate::motion::system_reduces_motion();
        if !video_changed && !animated {
            return (None, None);
        }
        let elapsed = if animated {
            self.gradient_elapsed()
        } else {
            0.0
        };
        let frames = self.video.as_ref().and_then(EditorVideo::frames);
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return (None, None);
        };
        let canvas = if video_changed {
            self.canvas_over_video.as_ref().and_then(|(slide, w, h)| {
                let picture = opal_render::Picture::still(Some(slide.clone()));
                renderer
                    .render(&picture, frames, *w, *h)
                    .ok()
                    .as_ref()
                    .map(image_of)
            })
        } else if animated {
            self.canvas_animated.as_ref().and_then(|(slide, w, h)| {
                renderer
                    .render_slide_at(slide, elapsed, *w, *h)
                    .ok()
                    .as_ref()
                    .map(image_of)
            })
        } else {
            None
        };
        let slide = if video_changed {
            self.slide_over_video.as_ref().and_then(|(slide, w, h)| {
                let picture = opal_render::Picture::still(Some(slide.clone()));
                renderer
                    .render(&picture, frames, *w, *h)
                    .ok()
                    .as_ref()
                    .map(image_of)
            })
        } else if animated {
            self.slide_animated.as_ref().and_then(|(slide, w, h)| {
                renderer
                    .render_slide_at(slide, elapsed, *w, *h)
                    .ok()
                    .as_ref()
                    .map(image_of)
            })
        } else {
            None
        };
        (canvas, slide)
    }
}

/// The preview renderer, made the first time it is needed.
#[derive(Default)]
enum Renderer {
    #[default]
    NotYet,
    Ready(Box<HeadlessRenderer>),
    NoGpu,
}

impl Previewer {
    /// `slide` drawn at `width` × `height`, or `None` without a GPU.
    pub fn picture(
        &mut self,
        slide: &opal_render::Slide,
        width: u32,
        height: u32,
    ) -> Option<slint::Image> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let image = renderer.render_slide(slide, width, height).ok()?;
        let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &image.pixels,
            image.width,
            image.height,
        );
        Some(slint::Image::from_rgba8(buffer))
    }

    /// `slide` part of the way in by `transition` (`mix` from 0 to 1) over
    /// `from`, or over black without one, at `width` × `height`. `None`
    /// without a GPU.
    pub fn picture_coming(
        &mut self,
        slide: &Arc<opal_render::Slide>,
        from: Option<&Arc<opal_render::Slide>>,
        (transition, mix): (opal_render::Transition, f32),
        (width, height): (u32, u32),
    ) -> Option<slint::Image> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let picture = opal_render::Picture {
            from: from.cloned(),
            mix,
            transition,
            ..opal_render::Picture::still(Some(Arc::clone(slide)))
        };
        let image = renderer.render(&picture, None, width, height).ok()?;
        Some(image_of(&image))
    }

    /// `slide` drawn over `still`, a frame of its theme's background video
    /// (`content`), at `width` × `height`: as Preview shows a slide whose
    /// background is a video.
    pub fn picture_over_video(
        &mut self,
        slide: &opal_render::Slide,
        content: &opal_model::theme::ThemeContent,
        still: &opal_render::RgbaImage,
        width: u32,
        height: u32,
    ) -> Option<slint::Image> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let frames = opal_render::VideoFrames::new(renderer.gpu());
        frames.set_placement(opal_render::background_video_placement(content));
        frames.upload_still(still);
        draw(renderer, slide, (width, height), Some(&frames))
    }

    /// Slide `slide` of section `section` of `item` (a song or slides),
    /// drawn with `theme` (Opal's built-in one when `None`) at `width` ×
    /// `height`. Every section is drawn, once, whatever the arrangement, so
    /// a section the arrangement leaves out can be seen too. When the
    /// slide's words flow onto more than one slide, the part holding line
    /// `line` is drawn. Returns the picture, and which part it is of how
    /// many. `None` without a GPU or when there is no such slide.
    pub fn item_slide(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        place: (usize, usize, usize),
        (width, height): (u32, u32),
    ) -> Option<(slint::Image, (usize, usize))> {
        let (slides, (at, part)) =
            self.item_deck(item, theme, root, Which::Words(place), (width, height))?;
        let slide = slides.get(at)?;
        let elapsed = if slide.animated_gradient.is_some()
            && self.video.is_none()
            && !crate::motion::system_reduces_motion()
        {
            self.gradient_elapsed()
        } else {
            0.0
        };
        let video = self.video.as_ref().and_then(EditorVideo::frames);
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let image = if video.is_none() && slide.animated_gradient.is_some() {
            renderer
                .render_slide_at(slide, elapsed, width, height)
                .ok()
                .as_ref()
                .map(image_of)?
        } else {
            draw(renderer, slide, (width, height), video)?
        };
        // Drawn again over each frame while a video plays (its first
        // frame may still be coming).
        self.slide_over_video = self
            .video
            .is_some()
            .then(|| (Arc::new(over_video(slide)), width, height));
        self.slide_animated = (self.video.is_none() && slide.animated_gradient.is_some())
            .then(|| (Arc::new(slide.clone()), width, height));
        Some((image, part))
    }

    /// The transition into the slide `item_slide` draws, as `count`
    /// frames at `width` × `height`, from the slide before it (from
    /// black for the first), and how long it takes. Empty without a GPU.
    pub fn item_transition(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        place: (usize, usize, usize),
        (width, height): (u32, u32),
        count: usize,
    ) -> (Vec<slint::Image>, std::time::Duration) {
        let none = (Vec::new(), std::time::Duration::ZERO);
        let Some((slides, (at, _))) =
            self.item_deck(item, theme, root, Which::Words(place), (width, height))
        else {
            return none;
        };
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return none;
        };
        let Some(to) = slides.get(at) else {
            return none;
        };
        let transition = to
            .theme
            .as_ref()
            .map_or(opal_render::Transition::CUT, SlideTheme::transition);
        let from = at
            .checked_sub(1)
            .and_then(|i| slides.get(i))
            .map(|s| Arc::new(s.clone()));
        let to = Arc::new(to.clone());
        let mut frames = Vec::with_capacity(count);
        for i in 0..count {
            let t = (i + 1) as f32 / count as f32;
            let picture = opal_render::Picture {
                from: from.clone(),
                mix: transition.easing.apply(t),
                transition,
                ..opal_render::Picture::still(Some(to.clone()))
            };
            let Ok(image) = renderer.render(&picture, None, width, height) else {
                return none;
            };
            frames.push(image_of(&image));
        }
        (frames, transition.duration)
    }

    /// The first slide of the section at `position` in arrangement
    /// `variation` of `item`, as the arrangement shows it (its own words,
    /// key and languages), drawn with `theme` at `width` × `height`.
    /// `None` without a GPU or when there is no such slide.
    pub fn arrangement_slide(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        (variation, position): (&opal_model::VariationId, usize),
        (width, height): (u32, u32),
    ) -> Option<slint::Image> {
        let which = Which::Arrangement(variation, position);
        let (slides, (at, _)) = self.item_deck(item, theme, root, which, (width, height))?;
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        draw(renderer, slides.get(at)?, (width, height), None)
    }

    /// Slide `slide` of the section at `section` (among the song's
    /// sections) translated into `language`, drawn with `theme` at
    /// `width` × `height`: with the original as the main words when
    /// `with_original`, or the translation alone. A slide not translated
    /// yet shows only the original, or nothing. `None` without a GPU.
    pub fn translation_slide(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        (section, slide): (usize, usize),
        (language, with_original): (&opal_model::LanguageTag, bool),
        (width, height): (u32, u32),
    ) -> Option<slint::Image> {
        let which = Which::Translation(section, slide, language, with_original);
        let (slides, (at, _)) = self.item_deck(item, theme, root, which, (width, height))?;
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        draw(renderer, slides.get(at)?, (width, height), None)
    }

    /// `item`'s slides drawn with `theme`, each slide's words flowed onto
    /// as many slides as they need, and which of them `which` names, with
    /// its part (from 0) of how many.
    #[allow(clippy::too_many_lines, reason = "one step after another")]
    fn item_deck(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        which: Which<'_>,
        (width, height): (u32, u32),
    ) -> Option<ItemDeck> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let mut plain = item.clone();
        let (resolved, index, line) = match which {
            Which::Words((section, slide, line)) => {
                let lyrics = plain.body.lyrics_mut()?;
                lyrics.variations.clear();
                let id = lyrics.sections.get(section)?.id.clone();
                let resolved = plain.resolve(None, None).ok()?;
                let index = resolved
                    .slides
                    .iter()
                    .position(|s| s.section == id && s.slide_index == slide)?;
                (resolved, index, line)
            }
            Which::Arrangement(variation, position) => {
                let resolved = plain.resolve(Some(variation), None).ok()?;
                let index = resolved
                    .slides
                    .iter()
                    .position(|s| s.position == position)?;
                (resolved, index, 0)
            }
            Which::Translation(section, slide, language, with_original) => {
                let lyrics = plain.body.lyrics_mut()?;
                lyrics.variations.clear();
                let id = lyrics.sections.get(section)?.id.clone();
                let count = lyrics.sections.get(section)?.slides.len().max(slide + 1);
                // The original under a tag no translation has, so it is
                // found as itself.
                let original = lyrics
                    .language
                    .get_or_insert_with(|| opal_model::LanguageTag::new("und-x-original"))
                    .clone();
                let translated = lyrics
                    .translations
                    .get(language)
                    .and_then(|sections| sections.get(&id))
                    .and_then(|text| text.slides.get(slide))
                    .is_some_and(|lines| {
                        lines
                            .iter()
                            .any(|line| !line.plain_text().trim().is_empty())
                    });
                let choice = if with_original {
                    opal_model::LanguageChoice {
                        primary: original,
                        secondary: translated.then(|| language.clone()),
                    }
                } else {
                    // Not translated yet: empty, not the original.
                    if !translated {
                        let text = lyrics
                            .translations
                            .entry(language.clone())
                            .or_default()
                            .entry(id.clone())
                            .or_insert_with(|| opal_model::SectionText {
                                slides: Vec::new(),
                                extra: opal_model::Extra::new(),
                            });
                        text.slides.resize(count, Vec::new());
                    }
                    opal_model::LanguageChoice::one(language.clone())
                };
                let resolved = plain.resolve(None, Some(&choice)).ok()?;
                let index = resolved
                    .slides
                    .iter()
                    .position(|s| s.section == id && s.slide_index == slide)?;
                (resolved, index, 0)
            }
        };
        let assets: Arc<dyn opal_render::AssetSource> = match root {
            Some(root) => Arc::new(opal_render::FolderAssets::new(root)),
            None => Arc::new(NoAssets),
        };
        let spec = match theme {
            Some((theme, source)) => ThemeSpec::from_item(theme, source, assets.clone())
                .unwrap_or_else(|| ThemeSpec::builtin_with(assets)),
            None => ThemeSpec::builtin_with(assets),
        };
        let look = SlideLook {
            fields: self.fields.clone(),
            ..SlideLook::default()
        };
        Some(renderer.text(|text| {
            let source = |slides| DeckSource {
                item: &plain,
                slides,
                library: &NoStyles,
                licence: None,
                footer: None,
                look: &look,
                safe: opal_model::theme::SafeArea::NONE,
                clock: None,
            };
            // The words flowed onto as many slides as they need, as the
            // outputs show them.
            let cuts = deck_flow(text, &spec, &source(&resolved.slides), &[(width, height)])
                .unwrap_or_default();
            let mut flowed = Vec::new();
            let mut at = (0, (0, 1));
            for (i, whole) in resolved.slides.iter().enumerate() {
                let end = whole.primary.lines.len();
                let mut edges = vec![0];
                edges.extend(cuts.get(i).into_iter().flatten().copied());
                edges.push(end);
                let parts = edges.len() - 1;
                for (p, pair) in edges.windows(2).enumerate() {
                    if i == index && (line >= pair[0] || p == 0) {
                        at = (flowed.len(), (p, parts));
                    }
                    flowed.push(whole.piece(pair[0], pair[1]));
                }
            }
            let deck = build_deck(Some(text), &spec, &source(&flowed), &[(width, height)]);
            (deck, at)
        }))
    }

    /// A thumbnail of `theme` (a theme item): the first slide of `sample`
    /// (a song) drawn with it at `width` × `height`, with the library's
    /// pictures from `root`, over `still` (its background video's frame at
    /// the video's start) when there is one. `None` without a GPU.
    pub fn thumbnail(
        &mut self,
        theme: &Item,
        sample: &Item,
        root: Option<&std::path::Path>,
        still: Option<&opal_render::RgbaImage>,
        (width, height): (u32, u32),
    ) -> Option<slint::Image> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return None;
        };
        let assets: Arc<dyn opal_render::AssetSource> = match root {
            Some(root) => Arc::new(opal_render::FolderAssets::new(root)),
            None => Arc::new(NoAssets),
        };
        let spec = ThemeSpec::from_item(theme, ThemeSource::Direct, assets)?;
        let resolved = sample.resolve(None, None).ok()?;
        let slides = renderer.text(|text| {
            build_deck(
                Some(text),
                &spec,
                &DeckSource {
                    item: sample,
                    slides: &resolved.slides,
                    library: &NoStyles,
                    licence: None,
                    footer: None,
                    look: &SlideLook::default(),
                    safe: opal_model::theme::SafeArea::NONE,
                    clock: None,
                },
                &[(width, height)],
            )
        });
        let frames = still.and_then(|still| {
            let content = crate::editing::theme::content(theme)?;
            let frames = opal_render::VideoFrames::new(renderer.gpu());
            frames.set_placement(opal_render::background_video_placement(content));
            frames.upload_still(still);
            Some(frames)
        });
        draw(renderer, slides.first()?, (width, height), frames.as_ref())
    }

    /// Every slide of `item` (a song or slides) drawn with `theme`
    /// (Opal's built-in one when `None`) at `width` × `height`, with the
    /// library's pictures from `root`: each slide as it was written, once,
    /// every section whatever the arrangement, as History shows a kept
    /// version. A slide in `videos` (by section id and slide) is drawn
    /// over that frame of its background video, placed as it says. Keyed
    /// by section id and slide. Empty without a GPU.
    pub fn every_slide(
        &mut self,
        item: &Item,
        theme: Option<(&Item, ThemeSource)>,
        root: Option<&std::path::Path>,
        videos: &std::collections::HashMap<(String, usize), VideoStill>,
        (width, height): (u32, u32),
    ) -> std::collections::HashMap<(String, usize), slint::Image> {
        let mut pictures = std::collections::HashMap::new();
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return pictures;
        };
        let mut plain = item.clone();
        if let Some(lyrics) = plain.body.lyrics_mut() {
            lyrics.variations.clear();
        }
        let Ok(resolved) = plain.resolve(None, None) else {
            return pictures;
        };
        let assets: Arc<dyn opal_render::AssetSource> = match root {
            Some(root) => Arc::new(ItemAssets {
                root: root.to_owned(),
                files: item.assets.clone(),
            }),
            None => Arc::new(NoAssets),
        };
        let spec = match theme {
            Some((theme, source)) => ThemeSpec::from_item(theme, source, assets.clone())
                .unwrap_or_else(|| ThemeSpec::builtin_with(assets)),
            None => ThemeSpec::builtin_with(assets),
        };
        let look = SlideLook {
            fields: self.fields.clone(),
            ..SlideLook::default()
        };
        // No text layout: one slide for each slide as written.
        let deck = build_deck(
            None,
            &spec,
            &DeckSource {
                item: &plain,
                slides: &resolved.slides,
                library: &NoStyles,
                licence: None,
                footer: None,
                look: &look,
                safe: opal_model::theme::SafeArea::NONE,
                clock: None,
            },
            &[(width, height)],
        );
        for (written, slide) in resolved.slides.iter().zip(&deck) {
            let key = (written.section.as_str().to_owned(), written.slide_index);
            let frames = videos.get(&key).map(|(placement, still)| {
                let frames = opal_render::VideoFrames::new(renderer.gpu());
                frames.set_placement(*placement);
                frames.upload_still(still);
                frames
            });
            if let Some(image) = draw(renderer, slide, (width, height), frames.as_ref()) {
                pictures.insert(key, image);
            }
        }
        pictures
    }
}

/// A theme drawn at one size for the theme editor, with where one of its
/// layers landed.
pub struct ThemeView {
    /// The picture, or `None` without a GPU.
    pub image: Option<slint::Image>,
    /// The canvas size it was laid out at.
    pub canvas: opal_model::theme::Size,
    /// The chosen layer's box, in pixels of the canvas.
    pub layer: Option<opal_model::theme::Rect>,
    /// The chosen layer's area (the canvas or the safe area), in pixels.
    pub area: opal_model::theme::Rect,
    /// The output's safe area, in pixels.
    pub safe: opal_model::theme::Rect,
    /// The chosen layer as laid out (its properties merged from every
    /// level).
    pub resolved: Option<opal_model::theme::ResolvedLayer>,
    /// The words would be smaller than their minimum here.
    pub below_min: bool,
}

impl Previewer {
    /// `theme` (a theme item) drawn with `sample` (a song) at each of
    /// `sizes`, as the outputs draw it: with the library's pictures from
    /// `root`, the main output's safe area `safe` and this computer's
    /// footer template `footer`. `layer` is the layer
    /// whose box is wanted.
    #[allow(clippy::too_many_lines, reason = "one step after another")]
    pub fn theme_views(
        &mut self,
        theme: &Item,
        sample: &Item,
        root: Option<&std::path::Path>,
        (safe, footer): (opal_model::theme::SafeArea, Option<&str>),
        layer: Option<&opal_model::theme::LayerId>,
        sizes: &[(u32, u32)],
    ) -> Vec<ThemeView> {
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let assets: Arc<dyn opal_render::AssetSource> = match root {
            Some(root) => Arc::new(opal_render::FolderAssets::new(root)),
            None => Arc::new(NoAssets),
        };
        let Some(spec) = ThemeSpec::from_item(theme, ThemeSource::Direct, assets) else {
            return Vec::new();
        };
        let Ok(resolved) = sample.resolve(None, None) else {
            return Vec::new();
        };
        let mut views = Vec::new();
        self.canvas_over_video = None;
        self.canvas_animated = None;
        let elapsed = if crate::motion::system_reduces_motion() {
            0.0
        } else {
            self.gradient_elapsed()
        };
        let clock = sample_clock();
        for (n, &(width, height)) in sizes.iter().enumerate() {
            let source = DeckSource {
                item: sample,
                slides: &resolved.slides,
                library: &NoStyles,
                licence: None,
                footer,
                look: &SlideLook::default(),
                safe,
                clock: Some(&clock),
            };
            let slides = match &mut self.renderer {
                Renderer::Ready(renderer) => {
                    renderer.text(|text| build_deck(Some(text), &spec, &source, &[(width, height)]))
                }
                _ => build_deck(None, &spec, &source, &[(width, height)]),
            };
            let Some(slide) = slides.first() else {
                continue;
            };
            let laid = slide.theme.as_ref().map(|theme| {
                SlideTheme::new(
                    theme.theme.clone(),
                    theme.target.clone(),
                    ThemePart::Foreground,
                )
                .lay_out(width, height)
            });
            let full = opal_model::theme::Rect {
                x: 0.0,
                y: 0.0,
                width: f64::from(width),
                height: f64::from(height),
            };
            let chosen = laid
                .as_ref()
                .zip(layer)
                .and_then(|(laid, id)| laid.layer(id).cloned());
            let safe_rect = laid.as_ref().map_or(full, |laid| laid.safe);
            let area = chosen
                .as_ref()
                .and_then(|l| l.props.frame.as_ref())
                .and_then(|f| f.area.as_ref())
                .map_or(full, |area| {
                    if *area == opal_model::theme::Area::Safe {
                        safe_rect
                    } else {
                        full
                    }
                });
            let mut below_min = false;
            let mut image = None;
            if let Renderer::Ready(renderer) = &mut self.renderer {
                below_min = laid
                    .as_ref()
                    .and_then(|laid| laid.placeholder(&Placeholder::Lyrics))
                    .is_some_and(|words| {
                        let frame = TextFrame {
                            x: (words.rect.x / f64::from(width)) as f32,
                            y: (words.rect.y / f64::from(height)) as f32,
                            width: (words.rect.width / f64::from(width)) as f32,
                            height: (words.rect.height / f64::from(height)) as f32,
                            vertical: VerticalAlign::Middle,
                        };
                        slides.iter().any(|slide| {
                            renderer.text(|text| text.fit(slide, &frame, width, height).below_min)
                        })
                    });
                let video = self.video.as_ref().and_then(EditorVideo::frames);
                image = if n == 0 && video.is_none() && slide.animated_gradient.is_some() {
                    renderer
                        .render_slide_at(slide, elapsed, width, height)
                        .ok()
                        .as_ref()
                        .map(image_of)
                } else {
                    draw(renderer, slide, (width, height), video)
                };
                if n == 0 && self.video.is_some() {
                    self.canvas_over_video = Some((Arc::new(over_video(slide)), width, height));
                } else if n == 0 && slide.animated_gradient.is_some() {
                    self.canvas_animated = Some((Arc::new(slide.clone()), width, height));
                }
            }
            views.push(ThemeView {
                image,
                canvas: opal_model::theme::Size {
                    width: f64::from(width),
                    height: f64::from(height),
                },
                layer: chosen.as_ref().map(|l| l.rect),
                area,
                safe: safe_rect,
                resolved: chosen,
                below_min,
            });
        }
        views
    }
}

impl Previewer {
    /// The theme's transition from the sample's first slide to its second,
    /// drawn as the outputs draw it: `count` frames, eased, and how long the
    /// transition takes. Empty without a GPU.
    pub fn transition_frames(
        &mut self,
        theme: &Item,
        sample: &Item,
        root: Option<&std::path::Path>,
        (safe, footer): (opal_model::theme::SafeArea, Option<&str>),
        (width, height): (u32, u32),
        count: usize,
    ) -> (Vec<slint::Image>, std::time::Duration) {
        let none = (Vec::new(), std::time::Duration::ZERO);
        if matches!(self.renderer, Renderer::NotYet) {
            self.renderer = new_renderer();
        }
        let Renderer::Ready(renderer) = &mut self.renderer else {
            return none;
        };
        let assets: Arc<dyn opal_render::AssetSource> = match root {
            Some(root) => Arc::new(opal_render::FolderAssets::new(root)),
            None => Arc::new(NoAssets),
        };
        let Some(spec) = ThemeSpec::from_item(theme, ThemeSource::Direct, assets) else {
            return none;
        };
        let Ok(resolved) = sample.resolve(None, None) else {
            return none;
        };
        let clock = sample_clock();
        let source = DeckSource {
            item: sample,
            slides: &resolved.slides,
            library: &NoStyles,
            licence: None,
            footer,
            look: &SlideLook::default(),
            safe,
            clock: Some(&clock),
        };
        let slides =
            renderer.text(|text| build_deck(Some(text), &spec, &source, &[(width, height)]));
        let (Some(from), Some(to)) = (slides.first(), slides.get(1)) else {
            return none;
        };
        let transition = to
            .theme
            .as_ref()
            .map_or(opal_render::Transition::CUT, SlideTheme::transition);
        let (from, to) = (Arc::new(from.clone()), Arc::new(to.clone()));
        let mut frames = Vec::with_capacity(count);
        for i in 0..count {
            let t = (i + 1) as f32 / count as f32;
            let picture = opal_render::Picture {
                from: Some(from.clone()),
                mix: transition.easing.apply(t),
                transition,
                ..opal_render::Picture::still(Some(to.clone()))
            };
            let Ok(image) = renderer.render(&picture, None, width, height) else {
                return none;
            };
            let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &image.pixels,
                image.width,
                image.height,
            );
            frames.push(slint::Image::from_rgba8(buffer));
        }
        (frames, transition.duration)
    }
}

/// What a theme is shown with in the theme editor and its thumbnail: a
/// passage for a Bible theme, else a song. `together` puts a passage's
/// verses on one slide (for the canvas and thumbnails); apart, each verse
/// is a slide, so a transition has a slide to go to.
#[must_use]
pub fn sample_for(text: &opal_i18n::Localiser, theme: &Item, together: bool) -> Option<Item> {
    let bible = crate::editing::theme::content(theme)
        .is_some_and(|content| content.use_for == opal_model::theme::ThemeUse::Bible);
    if bible {
        sample_passage(text, together)
    } else {
        sample_song(text)
    }
}

/// What the theme editor shows a theme with: as [`sample_for`], but a
/// passage while the ribbon's Bible tab (`tab`) is open, and a song while
/// its Song tab is.
#[must_use]
pub fn sample_while_editing(
    text: &opal_i18n::Localiser,
    theme: &Item,
    together: bool,
    tab: &str,
) -> Option<Item> {
    match tab {
        "bible" => sample_passage(text, together),
        "song" => sample_song(text),
        _ => sample_for(text, theme, together),
    }
}

/// A sample Bible passage for previews: Mark 12:28–31 (BSB), as a
/// passage goes live, with its heading, Jesus' words and footnotes.
#[must_use]
pub fn sample_passage(text: &opal_i18n::Localiser, together: bool) -> Option<Item> {
    let t = |id: &str| text.text(&format!("sample-passage-{id}"));
    opal_core::scripture::sample_passage(
        &opal_core::scripture::SampleWords {
            book: t("book"),
            heading: t("heading"),
            verse_28: t("verse-28"),
            verse_29_narration: t("verse-29-narration"),
            verse_29: t("verse-29"),
            verse_30: t("verse-30"),
            verse_31: t("verse-31"),
            verse_31_more: t("verse-31-more"),
            note_30: t("note-30"),
            note_31: t("note-31"),
            bible: (t("bible"), t("abbreviation"), t("attribution")),
        },
        together,
    )
}

/// A sample song for previews: the interface's sample verses, with a
/// title, author, copyright and CCLI number so footers show.
#[must_use]
pub fn sample_song(text: &opal_i18n::Localiser) -> Option<Item> {
    let slides: Vec<Vec<String>> = crate::text::sample_slides(text)
        .iter()
        .take(4)
        .map(|slide| slide.lines().map(str::to_owned).collect())
        .collect();
    let json = serde_json::json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-000000000001",
        "kind": "song",
        "title": text.text("sample-song-title"),
        "core": {
            "authors": [
                {"name": "Eleanor Hull", "role": "words"},
                {"name": "Mary Elizabeth Byrne", "role": "translation"}
            ],
            "copyright": "Public domain",
            "ccli": "30639"
        },
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": slides}]}
    });
    Item::from_slice(&serde_json::to_vec(&json).ok()?)
        .ok()
        .map(|loaded| loaded.item)
}

/// The time a theme's `clock` areas show in the theme editor: a fixed time,
/// so the preview stays still.
fn sample_clock() -> String {
    opal_render::theme::clock_text(10, 30)
}
