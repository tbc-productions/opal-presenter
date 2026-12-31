//! Connects outputs to the core.
//!
//! Outputs are subscribers on the command bus: they follow the core's events
//! (the live slide, blanking, which monitor each output covers) and never
//! change state themselves. In the other direction they serve the core's
//! [`OutputPort`]: screenshots, and the monitors and output states that
//! `output.list` reports.
//!
//! - [`OutputLink`] drives real output windows through an [`OutputSystem`].
//! - [`HeadlessOutputs`] keeps a picture of the main output without any
//!   window, for tests and `opal-presenter --headless`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use opal_api::{self as api, ApiError, Event, ListOutputs, LiveState, OutputList, Screenshot};
use opal_core::CoreHandle;
use opal_core::items::{ItemSlides, LiveLogo, Logo};
use opal_core::ports::{BoxFuture, OutputPort, OutputReport};
use opal_media::{Playback, VideoSource};
use opal_model::theme::SafeArea;
use opal_render::{
    AssetSource, DeckSource, FolderAssets, HeadlessRenderer, LatestPicture, NoAssets, Picture,
    RgbaImage, Slide, SlideLook, ThemeSpec, VideoFrames, build_deck,
};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

use crate::{
    MonitorInfo, OutputConfig, OutputError, OutputId, OutputStatus, OutputSystem, Placement,
};

/// How long to wait for a render thread's screenshot. The core applies its
/// own, longer timeout on top.
const SHOT_TIMEOUT: Duration = Duration::from_secs(4);

/// How long to wait for the event loop to list the monitors.
const MONITOR_TIMEOUT: Duration = Duration::from_millis(500);

/// How long screens show their numbers for (`output.identify`).
const IDENTIFY_FOR: Duration = Duration::from_secs(4);

/// How long a list of the computer's sound outputs is used before asking
/// the system again.
const SOUND_OUTPUTS_FRESH: Duration = Duration::from_secs(10);

/// What the outputs show, as the core last announced it.
#[derive(Debug, Clone, Default)]
struct Live {
    blank: Option<api::BlankMode>,
    /// The alert over the slide on audience outputs.
    alert: Option<api::ShownAlert>,
    /// When the headless output first saw the alert, for where its
    /// scrolling words are in a screenshot.
    alert_since: Option<std::time::Instant>,
    /// The live slide's index and text.
    at: Option<(usize, String)>,
    /// How many clicks of the live slide's builds have played.
    build: usize,
    /// Whether the last change was a build of the slide already
    /// showing, which comes in at once.
    built: bool,
    /// The step of the live slide's animations that is playing (0 is
    /// what starts with the slide, 1 its first click), and when it
    /// started: a moment still to come while the slide's transition runs.
    playing: Option<(usize, std::time::Instant)>,
    /// Whether the playing step is being undone: its effects play from
    /// their end to their start, after going back one click.
    backwards: bool,
    /// While one of the live slide's own videos plays behind it: which
    /// of the slide's shapes it is, so the slide is drawn with a window
    /// for it.
    windowed: Option<usize>,
    /// For a slide coming in by Morph: the slide it comes from, counted
    /// in its own presentation, when it started and how long it takes.
    morph: Option<(usize, std::time::Instant, Duration)>,
}

impl Live {
    /// Takes in a `live_slide_changed` event. One more click of the slide
    /// already showing plays its effects, one click fewer plays that
    /// click's backwards, and another slide coming up plays the ones
    /// that start with it, where the outputs `move`.
    fn slide_changed(
        &mut self,
        index: Option<usize>,
        text: Option<&String>,
        build: usize,
        moves: bool,
    ) {
        let before = self.at.as_ref().map(|(index, _)| *index);
        self.built = before == index && self.build != build;
        let another =
            index.is_some() && (before != index || self.at.as_ref().map(|(_, text)| text) != text);
        // Back one click, the click left behind is the one that plays.
        let back = !another && index.is_some() && build + 1 == self.build;
        let step = if another {
            (build == 0).then_some(0)
        } else if back {
            Some(self.build)
        } else {
            (build == self.build + 1).then_some(build)
        };
        self.playing = step
            .filter(|_| moves)
            .map(|step| (step, std::time::Instant::now()));
        self.backwards = back && self.playing.is_some();
        self.at = index.zip(text.cloned());
        self.build = build;
    }

    fn from_state(state: &LiveState) -> Self {
        let text = state.index.and_then(|index| state.slides.get(index));
        Self {
            blank: state.blank,
            alert: state.alert_shown.clone(),
            alert_since: state
                .alert_shown
                .as_ref()
                .map(|_| std::time::Instant::now()),
            at: state.index.zip(text.cloned()),
            build: state.build,
            built: false,
            playing: None,
            backwards: false,
            windowed: None,
            morph: None,
        }
    }
}

/// The core's loaded item, followed alongside its events.
type LiveItem = watch::Receiver<Option<Arc<ItemSlides>>>;

/// The core's church logo, followed alongside its events.
type LogoWatch = watch::Receiver<LiveLogo>;

/// What one output shows: a slide, and whether it fades to black over it.
struct Shown {
    slide: Option<Arc<Slide>>,
    black: bool,
    /// The alert over everything.
    overlay: Option<Arc<opal_render::Overlay>>,
}

/// The loaded item's slides for each output, built once per item and
/// output (each output may have its own theme and safe area).
#[derive(Default)]
struct Decks {
    built: Mutex<Vec<Built>>,
    /// The live slide part-way through its clicks, as the stage display
    /// that last asked shows it beside its notes.
    stepped: Mutex<Option<Stepped>>,
    /// The logo slide for each output (each has its own safe area), with
    /// the logo's hash.
    logos: Mutex<HashMap<api::OutputId, (String, Arc<Slide>)>>,
    /// The names stage displays draw chords with.
    notation: Mutex<opal_model::Notation>,
}

/// An item, an output, the clock and countdown time it was built with, and
/// the item's slides for that output.
type Built = (Arc<ItemSlides>, api::OutputId, Ticks, Vec<Arc<Slide>>);

/// An item, an output, a slide of the item's, how many of its clicks have
/// played, which of its shapes is a video playing behind it and the
/// clock's time, and the slide the output shows for them.
type Stepped = (
    Arc<ItemSlides>,
    api::OutputId,
    (usize, usize, Option<usize>),
    Option<String>,
    Arc<Slide>,
);

/// What changes by itself on a slide: a stage display's clock, and a
/// countdown's (or clock item's) time.
type Ticks = (Option<String>, Option<String>);

/// A countdown or clock item's time now, such as "4:59", "Welcome" or
/// "10:42 am".
fn countdown_now(item: &ItemSlides) -> Option<String> {
    // A loop: each of its countdowns' times, each counting from when its
    // slide last showed.
    if !item.members.is_empty() {
        let times: Vec<String> = item
            .members
            .iter()
            .filter_map(|m| countdown_now(m))
            .collect();
        return (!times.is_empty()).then(|| times.join("\u{1f}"));
    }
    let countdown = item.countdown.as_ref()?;
    let now = jiff::ZonedDateTime::now();
    let of_day = f64::from(now.hour()) * 3600.0
        + f64::from(now.minute()) * 60.0
        + f64::from(now.second())
        + f64::from(now.subsec_nanosecond()) / 1e9;
    Some(countdown.time_text(of_day, item.started.elapsed().as_secs_f64(), &clock_now()))
}

/// The time of day for stage display clocks, such as "10:42 am".
fn clock_now() -> String {
    let now = jiff::ZonedDateTime::now();
    opal_render::theme::clock_text(
        u8::try_from(now.hour()).unwrap_or(0),
        u8::try_from(now.minute()).unwrap_or(0),
    )
}

impl Decks {
    /// The slide `output` shows for the live slide `at`: the loaded item's
    /// slide with the output's theme and formatting when it matches,
    /// otherwise plain text. Audience outputs hide chords.
    fn slide(
        &self,
        output: &api::OutputId,
        at: Option<&(usize, String)>,
        item: &LiveItem,
    ) -> Option<Arc<Slide>> {
        let (index, text) = at?;
        let item = item.borrow().clone();
        let themeed = item.as_ref().and_then(|item| {
            item.slide(*index, text)?;
            self.deck(item, output).get(*index).cloned()
        });
        Some(themeed.unwrap_or_else(|| Arc::new(Slide::from_text(text))))
    }

    /// What `output` shows while the core's live state is `live`. Stage
    /// displays ignore blanking, so the people on stage can carry on.
    fn shown(
        &self,
        output: &api::OutputId,
        live: &Live,
        item: &LiveItem,
        logo: Option<&LogoWatch>,
    ) -> Shown {
        let look = item
            .borrow()
            .as_ref()
            .and_then(|i| i.outputs.get(output).cloned());
        let stage = look.as_ref().is_some_and(|look| look.stage);
        // Alerts are for the audience, not the stage.
        let overlay = live.alert.as_ref().filter(|_| !stage).map(|alert| {
            let safe = look
                .as_ref()
                .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
            Arc::new(alert_overlay(alert, safe))
        });
        let (slide, black) = self.shown_slide(output, live, item, logo);
        Shown {
            slide,
            black,
            overlay,
        }
    }

    /// The slide `output` shows, and whether it fades to black over it.
    fn shown_slide(
        &self,
        output: &api::OutputId,
        live: &Live,
        item: &LiveItem,
        logo: Option<&LogoWatch>,
    ) -> (Option<Arc<Slide>>, bool) {
        let mut slide = self.slide(output, live.at.as_ref(), item);
        if let (Some((index, _)), Some(current)) = (&live.at, item.borrow().as_ref()) {
            let safe = current
                .outputs
                .get(output)
                .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
            before_click(&mut slide, current, *index, live, safe);
        }
        let stage = item
            .borrow()
            .as_ref()
            .and_then(|item| item.outputs.get(output))
            .is_some_and(|look| look.stage);
        // Beside its notes the slide is a picture: the one of the clicks
        // played so far.
        if stage
            && let Some((index, _)) = &live.at
            && let Some(current) = item.borrow().clone()
            && let Some(stepped) =
                self.stepped(&current, output, *index, (live.build, live.windowed))
        {
            slide = Some(stepped);
        }
        // Nothing under the black: a blank coming from the logo or the
        // theme fades to black, never through the hidden slide.
        let black = (None, true);
        match live.blank {
            _ if stage => (slide, false),
            None => (slide, false),
            // The window steps aside for the desktop (see `show`); black is
            // drawn in case it is seen at all.
            Some(api::BlankMode::Black | api::BlankMode::Desktop) => black,
            // The live slide's backdrop, or the loaded item's first. Plain
            // text slides, a video or a picture have none, so the output
            // shows black (never the video or picture itself).
            Some(api::BlankMode::Background) => {
                let backdrop = slide
                    .and_then(|slide| slide.background_only())
                    .or_else(|| self.first_backdrop(output, item));
                let none = backdrop.is_none();
                (backdrop, none)
            }
            Some(api::BlankMode::Logo) => {
                // The church's logo, or Opal's until one is chosen.
                let logo = logo.and_then(|logo| logo.borrow().clone());
                let logo: &Logo = match &logo {
                    Some(logo) => logo,
                    None => Logo::opal(),
                };
                (Some(self.logo(output, logo, item)), false)
            }
        }
    }

    fn first_backdrop(&self, output: &api::OutputId, item: &LiveItem) -> Option<Arc<Slide>> {
        let item = item.borrow().clone()?;
        self.deck(&item, output).first()?.background_only()
    }

    fn logo(&self, output: &api::OutputId, logo: &Logo, item: &LiveItem) -> Arc<Slide> {
        let mut logos = self.logos.lock().unwrap_or_else(PoisonError::into_inner);
        let safe = item
            .borrow()
            .as_ref()
            .and_then(|item| item.outputs.get(output))
            .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
        // The picture and how it shows key the cache.
        let key = format!("{}{:?}{}", logo.hash, logo.fit, logo.background);
        if let Some((cached, slide)) = logos.get(output)
            && *cached == key
            && slide.theme.as_ref().is_some_and(|d| d.target.safe == safe)
        {
            return slide.clone();
        }
        let slide = Arc::new(logo_slide(logo, safe));
        logos.insert(output.clone(), (key, slide.clone()));
        slide
    }

    /// Draws chords with `notation` from now on. Returns whether it
    /// changed, in which case the decks are built again.
    fn set_notation(&self, notation: api::ChordNotation) -> bool {
        let notation = match notation {
            api::ChordNotation::English => opal_model::Notation::English,
            api::ChordNotation::German => opal_model::Notation::German,
            api::ChordNotation::NeoLatin => opal_model::Notation::NeoLatin,
        };
        let mut current = self.notation.lock().unwrap_or_else(PoisonError::into_inner);
        if *current == notation {
            return false;
        }
        *current = notation;
        self.built
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        true
    }

    /// Slide `index` of `item` on the stage display `output` when only
    /// `build` of its clicks have played: `None` for a slide shown whole,
    /// or one the display shows without notes (which plays its clicks
    /// like any output). With `hole`, that one of its shapes is a video
    /// playing: the slide is drawn with a window for it, whatever its
    /// clicks.
    fn stepped(
        &self,
        item: &Arc<ItemSlides>,
        output: &api::OutputId,
        index: usize,
        (build, hole): (usize, Option<usize>),
    ) -> Option<Arc<Slide>> {
        let clicked = build < item.builds(index);
        if !item.members.is_empty() || !(clicked || hole.is_some()) {
            return None;
        }
        let clock = Some(clock_now());
        let mut stepped = self.stepped.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((kept, shown, at, time, slide)) = stepped.as_ref()
            && Arc::ptr_eq(kept, item)
            && shown == output
            && *at == (index, build, hole)
            && *time == clock
        {
            return Some(slide.clone());
        }
        let at = StageSlide {
            item,
            output,
            index,
            build,
            clock: clock.as_deref(),
        };
        let slide = hole
            .and_then(|hole| at.windowed(hole))
            .or_else(|| at.stepped().filter(|_| clicked))?;
        *stepped = Some((
            item.clone(),
            output.clone(),
            (index, build, hole),
            clock,
            slide.clone(),
        ));
        Some(slide)
    }

    fn deck(&self, item: &Arc<ItemSlides>, output: &api::OutputId) -> Vec<Arc<Slide>> {
        let mut built = self.built.lock().unwrap_or_else(PoisonError::into_inner);
        // Only the current item's decks are kept.
        built.retain(|(cached, _, _, _)| Arc::ptr_eq(cached, item));
        let stage = item.outputs.get(output).is_some_and(|look| look.stage);
        let ticks = (stage.then(clock_now), countdown_now(item));
        if let Some(at) = built.iter().position(|(_, o, _, _)| o == output) {
            if built[at].2 == ticks {
                return built[at].3.clone();
            }
            built.swap_remove(at);
        }
        let notation = *self.notation.lock().unwrap_or_else(PoisonError::into_inner);
        let deck = theme_deck(item, output, &ticks, notation);
        built.push((item.clone(), output.clone(), ticks, deck.clone()));
        deck
    }
}

/// An item's slides as the main audience output draws them, for pictures in
/// the interface such as the operator's Preview.
#[must_use]
pub fn main_output_deck(item: &ItemSlides) -> Vec<Arc<Slide>> {
    theme_deck(
        item,
        &api::OutputId::main(),
        &(None, countdown_now(item)),
        opal_model::Notation::English,
    )
}

/// How Preview's slide is playing, so the operator's Preview draws a
/// presentation as Live would: the clicks of its animations, and how it
/// came in (its file's transition, or Morph).
#[derive(Debug, Clone, Default)]
pub struct PreviewPlay {
    live: Live,
    /// The transition the slide is coming in by, and when it started.
    coming: Option<(opal_render::Transition, std::time::Instant)>,
    /// When the step that is playing ends.
    until: Option<std::time::Instant>,
}

impl PreviewPlay {
    /// Takes in Preview's chosen slide of `item` and how many clicks of
    /// its animations have played. Nothing plays unless it `moves`: the
    /// slide shows as it ends up.
    pub fn changed(
        &mut self,
        item: Option<&ItemSlides>,
        index: Option<usize>,
        build: usize,
        moves: bool,
    ) {
        let before = self.live.at.as_ref().map(|(index, _)| *index);
        let text = item.zip(index).and_then(|(item, at)| item.texts.get(at));
        self.live.slide_changed(index, text, build, moves);
        (self.coming, self.until, self.live.morph) = (None, None, None);
        let (Some(item), Some(index), true) = (item, index, moves) else {
            self.live.playing = None;
            return;
        };
        let now = std::time::Instant::now();
        let another = before != Some(index);
        let morph = before
            .filter(|_| another && build == 0)
            .and_then(|before| morph_length(item, index, before));
        self.live.morph = morph.map(|(from, length)| (from, now, length));
        if another && morph.is_none() {
            self.coming = slides_transition(item, Some(index))
                .filter(|coming| !coming.duration.is_zero())
                .map(|coming| (coming, now));
        }
        let length = self
            .live
            .playing
            .and_then(|(step, _)| build_length(item, index, step));
        if length.is_none() {
            self.live.playing = None;
        }
        // What starts with a slide waits for the slide to come in.
        let wait = morph.map(|(_, length)| length).or_else(|| {
            self.coming
                .map(|(coming, _)| coming.duration.min(Duration::from_secs(10)))
        });
        if let (Some((0, since)), Some(wait)) = (&mut self.live.playing, wait) {
            *since += wait;
        }
        self.until = self
            .live
            .playing
            .zip(length)
            .map(|((_, since), length)| since + length);
    }

    /// Whether anything is still moving at `now`.
    #[must_use]
    pub fn moving(&self, now: std::time::Instant) -> bool {
        self.until.is_some_and(|until| now < until)
            || self
                .live
                .morph
                .is_some_and(|(_, since, length)| now < since + length)
            || self.coming(now).is_some()
    }

    /// Slide `index` of `item` as it looks now, from `whole`, the slide
    /// with everything on it.
    #[must_use]
    pub fn slide(&self, item: &ItemSlides, index: usize, whole: Arc<Slide>) -> Arc<Slide> {
        let mut live = self.live.clone();
        if self
            .until
            .is_none_or(|until| std::time::Instant::now() >= until)
        {
            live.playing = None;
            live.backwards = false;
        }
        let safe = item
            .outputs
            .get(&api::OutputId::main())
            .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
        let mut slide = Some(Arc::clone(&whole));
        before_click(&mut slide, item, index, &live, safe);
        slide.unwrap_or(whole)
    }

    /// The transition the slide is coming in by at `now`, and how far
    /// through it is (eased, from 0 to 1). `None` once it is in.
    #[must_use]
    pub fn coming(&self, now: std::time::Instant) -> Option<(opal_render::Transition, f32)> {
        let (coming, since) = self.coming?;
        let passed = now.saturating_duration_since(since).as_secs_f32();
        let whole = coming.duration.as_secs_f32();
        (passed < whole).then(|| (coming, coming.easing.apply(passed / whole)))
    }
}

impl opal_ui::operator::PreviewPlayer for PreviewPlay {
    fn changed(
        &mut self,
        item: Option<&ItemSlides>,
        index: Option<usize>,
        build: usize,
        moves: bool,
    ) {
        Self::changed(self, item, index, build, moves);
    }

    fn moving(&self, now: std::time::Instant) -> bool {
        Self::moving(self, now)
    }

    fn slide(&self, item: &ItemSlides, index: usize, whole: Arc<Slide>) -> Arc<Slide> {
        Self::slide(self, item, index, whole)
    }

    fn coming(&self, now: std::time::Instant) -> Option<(opal_render::Transition, f32)> {
        Self::coming(self, now)
    }
}

/// The pictures of a presentation's slides: the files kept in its
/// folder, and, for a slide Opal draws that has none yet, its picture
/// drawn now.
#[derive(Debug)]
struct SlidePictureFiles {
    folder: FolderAssets,
    root: std::path::PathBuf,
}

impl AssetSource for SlidePictureFiles {
    fn read(&self, asset: &opal_model::AssetRef) -> Option<Arc<Vec<u8>>> {
        self.folder
            .read(asset)
            .or_else(|| crate::drawn::slide_picture(&self.root, asset.hash()?))
    }
}

/// A presentation shown as pictures: each slide its picture, the whole of
/// it on black, inside the output's safe area. On a stage display, a
/// presentation with speaker notes shows each slide smaller with its notes
/// beside it, the next slide and the clock.
fn picture_deck(
    item: &ItemSlides,
    pictures: &opal_core::ports::SlidePictures,
    output: &api::OutputId,
    clock: Option<&str>,
) -> Vec<Arc<Slide>> {
    let stage = item.outputs.get(output).is_some_and(|look| look.stage);
    let notes = if stage { item.notes() } else { &[] };
    let count = item.slides.len().min(pictures.pages.len());
    let assets: Arc<dyn AssetSource> = Arc::new(SlidePictureFiles {
        folder: FolderAssets::new(&pictures.root),
        root: pictures.root.clone(),
    });
    let safe = item
        .outputs
        .get(output)
        .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
    // A presentation Opal read itself is drawn from its shapes, sharp at
    // the output's own size and inside its safe area; its pictures are
    // for the slides an app's picture stands in for.
    // Each page says which slide it is: a loop shows some of them, in an
    // order of its own.
    let read = crate::drawn::read_deck(&pictures.root);
    let places = read.as_ref().map_or_default(|read| {
        crate::drawn::places(&pictures.root, read.slides.len(), &pictures.pages)
    });
    item.slides
        .iter()
        .zip(&pictures.pages)
        .enumerate()
        .filter_map(|(index, (slide, page))| {
            let place = places.get(index).copied().flatten();
            if let Some(drawn) = read
                .as_ref()
                .zip(place)
                .and_then(|(read, place)| read.slides.get(place))
                && notes.get(index).is_none()
                && !pictures.stand_ins.contains(&index)
            {
                return Some(Arc::new(inside(drawn, safe)));
            }
            let next = pictures
                .pages
                .get(index + 1)
                .filter(|_| index + 1 < count)
                .map(|next| opal_model::AssetRef::blake3(next));
            let shared = Pictured {
                item,
                assets: &assets,
                safe,
                stage,
                clock,
                count,
            };
            shared.slide(index, slide, opal_model::AssetRef::blake3(page), next)
        })
        .collect()
}

/// What a presentation's slides shown as pictures share: the item, where
/// its pictures are read from, the output's safe area and clock, and how
/// many slides there are.
struct Pictured<'a> {
    item: &'a ItemSlides,
    assets: &'a Arc<dyn AssetSource>,
    safe: SafeArea,
    /// On a stage display, where a slide with notes shows them.
    stage: bool,
    clock: Option<&'a str>,
    count: usize,
}

impl Pictured<'_> {
    /// What slide `index` shows: beside its notes, with the `next`
    /// slide's picture, on a stage display for a slide that has notes;
    /// otherwise the whole of its `picture`. With notes and no picture,
    /// the notes and the rest around where the slide is drawn itself.
    fn content(
        &self,
        index: usize,
        picture: Option<opal_model::AssetRef>,
        next: Option<opal_model::AssetRef>,
    ) -> opal_model::theme::ThemeContent {
        use opal_model::theme::ThemeContent;
        let notes = if self.stage { self.item.notes() } else { &[] };
        let position = format!("{} / {}", index + 1, self.count);
        match (notes.get(index), picture) {
            (Some(notes), Some(picture)) => {
                ThemeContent::stage_notes(picture, next, notes, &position)
            }
            (Some(notes), None) => ThemeContent::stage_notes_around(next, notes, &position),
            (None, Some(picture)) => {
                ThemeContent::picture(picture, Some(opal_model::theme::MediaFit::Contain), None)
            }
            (None, None) => ThemeContent::playing(),
        }
    }

    /// Slide `index` as `picture`: beside its notes, with the `next`
    /// slide's picture, on a stage display (`clock` is its time) for a
    /// slide that has notes; otherwise the whole of the picture.
    fn slide(
        &self,
        index: usize,
        slide: &opal_model::ResolvedSlide,
        picture: opal_model::AssetRef,
        next: Option<opal_model::AssetRef>,
    ) -> Option<Arc<Slide>> {
        self.built(index, slide, self.content(index, Some(picture), next))
    }

    /// Slide `index` built from `content`, with its notes' own bold and
    /// italic words.
    fn built(
        &self,
        index: usize,
        slide: &opal_model::ResolvedSlide,
        content: opal_model::theme::ThemeContent,
    ) -> Option<Arc<Slide>> {
        let item = self.item;
        let notes = if self.stage { item.notes() } else { &[] };
        let marks = item.notes_marks();
        let theme = ThemeSpec::new(
            None,
            "Slide picture",
            content,
            opal_model::theme::ThemeSource::Output,
            Arc::clone(self.assets),
        );
        let look = SlideLook::default();
        build_deck(
            None,
            &theme,
            &DeckSource {
                item: &item.item,
                slides: std::slice::from_ref(slide),
                library: &item.library,
                licence: None,
                footer: None,
                look: &look,
                safe: self.safe,
                clock: self.clock,
            },
            &[],
        )
        .into_iter()
        .next()
        .map(|mut built| {
            // The notes' own bold and italic words, where they have any.
            if let (Some(notes), Some(marks)) = (notes.get(index), marks.get(index))
                && !marks.is_empty()
            {
                built.notes = Some(marked_block(notes, marks));
            }
            Arc::new(built)
        })
    }
}

/// Slide `index` of a presentation on the stage display `output`, with
/// `build` of its clicks played, at the time `clock`.
struct StageSlide<'a> {
    item: &'a ItemSlides,
    output: &'a api::OutputId,
    index: usize,
    build: usize,
    clock: Option<&'a str>,
}

impl StageSlide<'_> {
    /// The presentation as Opal read it, the slide's place in it, and
    /// what the slide's picture shares with the others. `None` for a
    /// slide with no notes, or one Opal doesn't draw.
    fn read<'a>(
        &'a self,
        assets: &'a Arc<dyn AssetSource>,
    ) -> Option<(Arc<opal_pptx_draw::DrawnDeck>, usize, Pictured<'a>)> {
        let pictures = self.item.pictures.as_ref()?;
        self.item.notes().get(self.index)?;
        let read = crate::drawn::read_deck(&pictures.root)?;
        let places = crate::drawn::places(&pictures.root, read.slides.len(), &pictures.pages);
        let place = places.get(self.index).copied().flatten()?;
        let safe = self
            .item
            .outputs
            .get(self.output)
            .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
        let shared = Pictured {
            item: self.item,
            assets,
            safe,
            stage: true,
            clock: self.clock,
            count: self.item.slides.len().min(pictures.pages.len()),
        };
        Some((read, place, shared))
    }

    /// Where the slide's pictures are read from.
    fn assets(&self) -> Option<Arc<dyn AssetSource>> {
        let pictures = self.item.pictures.as_ref()?;
        Some(Arc::new(SlidePictureFiles {
            folder: FolderAssets::new(&pictures.root),
            root: pictures.root.clone(),
        }))
    }

    /// The next slide's picture, unless this is the last.
    fn next(&self, count: usize) -> Option<opal_model::AssetRef> {
        let pictures = self.item.pictures.as_ref()?;
        pictures
            .pages
            .get(self.index + 1)
            .filter(|_| self.index + 1 < count)
            .map(|next| opal_model::AssetRef::blake3(next))
    }

    /// Beside its notes, as it is when only `build` of its clicks have
    /// played. `None` for a slide with no notes, one Opal doesn't draw,
    /// or one with all its clicks played.
    fn stepped(&self) -> Option<Arc<Slide>> {
        let assets = self.assets()?;
        let (read, place, shared) = self.read(&assets)?;
        read.builds.get(place)?.get(self.build)?;
        let root = &self.item.pictures.as_ref()?.root;
        let name = crate::drawn::build_name(root, place, self.build);
        let content = shared.content(
            self.index,
            Some(opal_model::AssetRef::blake3(&name)),
            self.next(shared.count),
        );
        shared.built(self.index, self.item.slides.get(self.index)?, content)
    }

    /// Beside its notes while the video that is its shape `hole` plays:
    /// the slide drawn itself where its picture goes, with a window for
    /// the video, and the notes and the rest over it. `None` for a slide
    /// with no notes, or one Opal doesn't draw.
    fn windowed(&self, hole: usize) -> Option<Arc<Slide>> {
        let assets = self.assets()?;
        let (read, place, shared) = self.read(&assets)?;
        let main = read.media.get(place).and_then(Option::as_ref);
        let others = read.others.get(place).into_iter().flatten();
        let video = main
            .into_iter()
            .chain(others)
            .find(|media| media.video && media.shape == hole)?;
        let page = video
            .playing_builds
            .get(self.build)
            .or(video.playing.as_ref())?;
        let content = shared.content(self.index, None, self.next(shared.count));
        let around = shared.built(self.index, self.item.slides.get(self.index)?, content)?;
        let room = opal_model::theme::ThemeContent::stage_notes_room(shared.safe);
        Some(Arc::new(Slide {
            drawn: page.drawn.as_ref().map(|drawn| drawn.inside(room)),
            footer: Some(around),
            ..Slide::default()
        }))
    }
}

/// A slide a presentation draws itself, kept inside `safe`.
fn inside(slide: &Slide, safe: SafeArea) -> Slide {
    Slide {
        drawn: slide.drawn.as_ref().map(|drawn| drawn.inside(safe)),
        ..slide.clone()
    }
}

/// How often a slide is drawn again while a click's effects play on it.
const FRAME: Duration = Duration::from_millis(16);

/// How long slide `index` of `item` takes to come in by Morph after slide
/// `before`, with that slide's place in their presentation: `None` when
/// it comes in another way, the two aren't one presentation's, or the
/// service gives the item a transition of its own.
fn morph_length(item: &ItemSlides, index: usize, before: usize) -> Option<(usize, Duration)> {
    let (own, at) = item.own_slide(index);
    let (other, from) = item.own_slide(before);
    if !std::ptr::eq(own, other) || at == from || own.transition.is_some() {
        return None;
    }
    let deck = crate::drawn::read_deck(&own.pictures.as_ref()?.root)?;
    let seconds = (*deck.morphs.get(at)?)?;
    deck.morphing(at, from, 0)?;
    Some((from, Duration::from_secs_f64(seconds.clamp(0.0, 60.0))))
}

/// How long step `step` of slide `index`'s animations plays: 0 is what
/// starts with the slide, 1 its first click. `None` when nothing moves.
fn build_length(item: &ItemSlides, index: usize, step: usize) -> Option<Duration> {
    let (own, at) = item.own_slide(index);
    let deck = crate::drawn::read_deck(&own.pictures.as_ref()?.root)?;
    let seconds = match step.checked_sub(1) {
        Some(click) => *deck.lengths.get(at)?.get(click)?,
        None => *deck.openings.get(at)?,
    };
    (seconds > 0.0).then(|| Duration::from_secs_f64(seconds.min(60.0)))
}

/// Swaps a presentation's slide for how it looks when only some of its
/// animations' clicks have played, part-way through the one playing,
/// inside the output's `safe` area. A slide shown as a picture (with
/// notes on a stage display) stays whole.
fn before_click(
    slide: &mut Option<Arc<Slide>>,
    item: &ItemSlides,
    index: usize,
    live: &Live,
    safe: SafeArea,
) {
    let (own, at) = item.own_slide(index);
    // A step being undone is the one after the clicks that have played.
    let playing = live
        .playing
        .filter(|(step, _)| *step == live.build + usize::from(live.backwards));
    if live.build >= own.builds(at) && playing.is_none() && live.morph.is_none() {
        return;
    }
    let Some(deck) = own
        .pictures
        .as_ref()
        .and_then(|pictures| crate::drawn::read_deck(&pictures.root))
    else {
        return;
    };
    // As the output's own slides are: inside its safe area.
    let whole = deck
        .slides
        .get(at)
        .and_then(|whole| whole.drawn.as_ref())
        .map(|whole| whole.inside(safe));
    let whole = whole.as_ref();
    // Coming in by Morph, it is part of the way from the slide before.
    let morphing = live.morph.and_then(|(from, since, _)| {
        let millis = u32::try_from(since.elapsed().as_millis()).unwrap_or(u32::MAX);
        deck.morphing(at, from, millis)
    });
    if let (Some(whole), Some(page), Some(shown)) = (whole, morphing, slide.as_ref())
        && shown.drawn.as_ref() == Some(whole)
    {
        *slide = Some(Arc::new(inside(&page, safe)));
        return;
    }
    if live.build >= own.builds(at) && playing.is_none() {
        return;
    }
    let moving = playing.and_then(|(step, since)| {
        // Nothing has passed of a step that is yet to start.
        let passed = since.elapsed();
        // Undone, it runs from its end back to its start.
        let passed = if live.backwards {
            build_length(item, index, step)?.saturating_sub(passed)
        } else {
            passed
        };
        let millis = u32::try_from(passed.as_millis()).unwrap_or(u32::MAX);
        deck.playing(at, step, millis, live.windowed)
    });
    let page = moving.or_else(|| deck.builds.get(at)?.get(live.build).cloned());
    if let (Some(whole), Some(page), Some(shown)) = (whole, page, slide.as_ref())
        && shown.drawn.as_ref() == Some(whole)
    {
        *slide = Some(Arc::new(inside(&page, safe)));
    }
}

/// The transition chosen for showing slide `at` of the live item:
/// `between` items, the one between items (the entry's own, else this
/// computer's default); otherwise the entry's own for its slides, else
/// the slide's own from its file. A build of the slide already showing
/// (`cut`) comes in at once.
fn chosen_transition(
    item: &LiveItem,
    at: Option<usize>,
    between: bool,
    cut: bool,
) -> Option<opal_render::Transition> {
    if cut {
        return Some(opal_render::Transition::CUT);
    }
    let current = item.borrow();
    let current = current.as_ref()?;
    let entering = current
        .item_transition
        .as_ref()
        .filter(|_| between)
        .map(opal_render::transition_of);
    entering.or_else(|| slides_transition(current, at))
}

/// The transition slide `at` of `item` comes in by among the item's own
/// slides: the one chosen for the item, else the slide's own from its
/// file.
fn slides_transition(item: &ItemSlides, at: Option<usize>) -> Option<opal_render::Transition> {
    at.and_then(|index| item.member_at(index))
        .map_or(item, |member| member.as_ref())
        .transition
        .as_ref()
        .or_else(|| at.and_then(|index| item.slide_transition(index)))
        .map(opal_render::transition_of)
}

/// The transition a slide brings when nothing chose one: its theme's, or
/// for a presentation's slide (which has no transition of its own here) a
/// cut, as in a show.
fn own_transition(slide: Option<&Slide>) -> Option<opal_render::Transition> {
    let slide = slide?;
    slide
        .theme
        .as_ref()
        .map(opal_render::SlideTheme::transition)
        .or_else(|| {
            slide
                .drawn
                .is_some()
                .then_some(opal_render::Transition::CUT)
        })
}

/// `text` as lines to draw, with `marks` (counted in characters) as bold,
/// italic, underlined and struck through words.
fn marked_block(text: &str, marks: &[api::TextMark]) -> opal_render::TextBlock {
    use opal_render::{Span, SpanStyle, TextBlock, TextLine};
    let mut lines = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        let (from, to) = (at, at + chars.len());
        let mut spans = Vec::new();
        let mut done = from;
        let mut push = |start: usize, end: usize, style: SpanStyle| {
            if end > start {
                spans.push(Span {
                    text: chars[start - from..end - from].iter().collect(),
                    style,
                });
            }
        };
        for mark in marks {
            let (start, end) = (mark.start.max(done), mark.end.min(to));
            if start >= end {
                continue;
            }
            push(done, start, SpanStyle::default());
            push(
                start,
                end,
                SpanStyle {
                    bold: mark.bold.then_some(true),
                    italic: mark.italic.then_some(true),
                    underline: mark.underline,
                    strikethrough: mark.strike,
                    ..SpanStyle::default()
                },
            );
            done = end;
        }
        push(done, to, SpanStyle::default());
        if spans.is_empty() {
            spans.push(Span::plain(""));
        }
        lines.push(TextLine {
            spans,
            chords: Vec::new(),
        });
        // The line break counts as a character.
        at = to + 1;
    }
    TextBlock {
        lines,
        language: None,
    }
}

/// One picture, held in memory, as a slide's only file.
#[cfg(target_os = "macos")]
#[derive(Debug)]
struct OnePicture(Arc<Vec<u8>>);

#[cfg(target_os = "macos")]
impl AssetSource for OnePicture {
    fn read(&self, _asset: &opal_model::AssetRef) -> Option<Arc<Vec<u8>>> {
        Some(Arc::clone(&self.0))
    }
}

/// A slide that is the picture `png` and nothing else, filling the frame.
#[cfg(target_os = "macos")]
fn still_slide(item: &ItemSlides, png: Vec<u8>) -> Option<Arc<Slide>> {
    // Each still is its own picture to anything that remembers pictures by
    // name.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let hash = format!(
        "{:064x}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let assets: Arc<dyn AssetSource> = Arc::new(OnePicture(Arc::new(png)));
    let theme = ThemeSpec::new(
        None,
        "Still",
        opal_model::theme::ThemeContent::picture(
            opal_model::AssetRef::blake3(&hash),
            Some(opal_model::theme::MediaFit::Stretch),
            None,
        ),
        opal_model::theme::ThemeSource::Output,
        assets,
    );
    let slide = opal_model::media::empty_slide("still");
    build_deck(
        None,
        &theme,
        &DeckSource {
            item: &item.item,
            slides: std::slice::from_ref(&slide),
            library: &item.library,
            licence: None,
            footer: None,
            look: &SlideLook::default(),
            safe: SafeArea::NONE,
            clock: None,
        },
        &[],
    )
    .into_iter()
    .next()
    .map(Arc::new)
}

/// One of a loop's items' slides for `output`, with its own countdown's
/// time.
fn member_deck(
    member: &ItemSlides,
    output: &api::OutputId,
    ticks: &Ticks,
    notation: opal_model::Notation,
) -> Vec<Arc<Slide>> {
    let ticks = (ticks.0.clone(), countdown_now(member));
    theme_deck(member, output, &ticks, notation)
}

/// A loop's slides: each of its items as it would show alone; on a stage
/// display, only where it is.
fn members_deck(
    item: &ItemSlides,
    output: &api::OutputId,
    ticks: &Ticks,
    notation: opal_model::Notation,
) -> Vec<Arc<Slide>> {
    if let Some(plan) = &item.looping
        && item.outputs.get(output).is_some_and(|look| look.stage)
    {
        return loop_stage_deck(item, plan, output, ticks, notation);
    }
    item.members
        .iter()
        .flat_map(|member| member_deck(member, output, ticks, notation))
        .collect()
}

/// A loop's slides on a stage display: on each, only where the loop is,
/// "3 of 8" (the item showing, of the loop's items), with the stage
/// display's own title and clock.
fn loop_stage_deck(
    item: &ItemSlides,
    plan: &opal_core::loops::LoopPlan,
    output: &api::OutputId,
    ticks: &Ticks,
    notation: opal_model::Notation,
) -> Vec<Arc<Slide>> {
    let mut places = item.clone();
    places.members = Vec::new();
    places.looping = None;
    places.countdown = None;
    places.pictures = None;
    places.slides = plan
        .slides
        .iter()
        .map(|slide| place_slide(&opal_render::loop_place(slide.item + 1, plan.items)))
        .collect();
    theme_deck(&places, output, &(ticks.0.clone(), None), notation)
        .into_iter()
        .map(|slide| {
            // Nothing of what comes next.
            let mut slide = (*slide).clone();
            slide.next = None;
            Arc::new(slide)
        })
        .collect()
}

/// A slide of one line of words.
fn place_slide(words: &str) -> opal_model::ResolvedSlide {
    opal_model::ResolvedSlide {
        section: opal_model::SectionId::from("place"),
        section_type: opal_model::SectionType::Other,
        label: None,
        position: 0,
        occurrence: 0,
        slide_index: 0,
        slide_count: 1,
        primary: opal_model::ResolvedText {
            language: None,
            source: opal_model::TextSource::Original,
            lines: vec![opal_model::Line::Text(words.to_owned())],
            breaks: Vec::new(),
        },
        secondary: None,
    }
}

/// The item's slides for `output`: with the output's own theme, else the
/// item's, else Opal's built-in one, inside the output's safe area.
/// The core has already let words that don't fit flow onto more slides
/// so each of its slides is one slide here.
fn theme_deck(
    item: &ItemSlides,
    output: &api::OutputId,
    ticks: &Ticks,
    notation: opal_model::Notation,
) -> Vec<Arc<Slide>> {
    if !item.members.is_empty() {
        return members_deck(item, output, ticks, notation);
    }
    if let Some(pictures) = &item.pictures {
        return picture_deck(item, pictures, output, ticks.0.as_deref());
    }
    let (clock, count) = (ticks.0.as_deref(), ticks.1.as_deref());
    // A countdown's one slide, with its time now.
    let counted = item
        .countdown
        .as_ref()
        .zip(count)
        .map(|(countdown, time)| vec![countdown.slide(time)]);
    let look = item.outputs.get(output);
    let stage = look.is_some_and(|look| look.stage);
    let plays = match &item.item.body {
        opal_model::Body::Media { content, .. } => content.plays(),
        opal_model::Body::Camera { .. } => true,
        _ => false,
    };
    // The theme's background video plays behind the words, when this
    // output uses the item's theme and the build can play video.
    // Fill and key outputs show only what goes over the background.
    let keyed = look.is_some_and(|look| look.keying.is_some());
    let over_video = CAN_PLAY
        && !plays
        && !stage
        && !keyed
        && look.is_none_or(|look| look.theme.is_none())
        && (theme_video(item).is_some() || theme_feed(item).is_some());
    let item_assets = || -> Arc<dyn AssetSource> {
        match &item.root {
            Some(root) => Arc::new(FolderAssets::new(root)),
            None => Arc::new(NoAssets),
        }
    };
    let spec = |theme: &opal_core::items::LiveTheme| {
        let assets: Arc<dyn AssetSource> = match &theme.root {
            Some(root) => Arc::new(FolderAssets::new(root)),
            None => item_assets(),
        };
        ThemeSpec::from_item(&theme.item, theme.source, assets)
    };
    let own = look.and_then(|look| look.theme.as_ref()).and_then(spec);
    let theme = match own {
        Some(theme) => theme,
        // A stage display without a theme of its own uses Opal's.
        None if stage => ThemeSpec::new(
            None,
            "Stage",
            opal_model::theme::ThemeContent::stage(),
            opal_model::theme::ThemeSource::Output,
            Arc::new(NoAssets),
        ),
        None => item
            .theme
            .as_ref()
            .and_then(spec)
            .unwrap_or_else(|| ThemeSpec::builtin_with(item_assets())),
    };
    // The people on stage see chords.
    let slide_look = SlideLook {
        chords: if stage {
            opal_render::ChordDisplay::Above
        } else {
            opal_render::ChordDisplay::Hidden
        },
        notation,
        fields: item.fields.clone(),
        ..SlideLook::default()
    };
    let safe = look.map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
    build_deck(
        None,
        &theme,
        &DeckSource {
            item: &item.item,
            slides: counted.as_deref().unwrap_or(&item.slides),
            library: &item.library,
            licence: item.licence.as_deref(),
            footer: item.footer.as_deref(),
            look: &slide_look,
            safe,
            clock,
        },
        &[],
    )
    .into_iter()
    .map(|mut slide| {
        // A playing video (the item's or the theme's) shows where the
        // backdrop would be.
        if (plays && !stage) || keyed || over_video {
            slide.backdrop = None;
            slide.animated_gradient = None;
        }
        if over_video {
            slide.theme = slide.theme.take().map(|theme| {
                opal_render::SlideTheme::new(
                    theme.theme,
                    theme.target,
                    opal_render::ThemePart::OverVideo,
                )
                .with_footer_apart(theme.footer_apart)
            });
        }
        Arc::new(slide)
    })
    .collect()
}

/// What outputs draw for the alert on air.
fn alert_overlay(alert: &api::ShownAlert, safe: SafeArea) -> opal_render::Overlay {
    let style = &alert.style;
    let look = opal_render::AlertLook {
        place: match style.position {
            api::AlertPosition::Top => opal_render::AlertPlace::Top,
            api::AlertPosition::Middle => opal_render::AlertPlace::Middle,
            api::AlertPosition::Bottom => opal_render::AlertPlace::Bottom,
        },
        text: style.text_colour.clone(),
        band: style.background.clone(),
        band_opacity: (style.background_opacity.clamp(0.0, 100.0) / 100.0) as f32,
        font: style.font.clone(),
        size: (style.size / 100.0) as f32,
    };
    let scroll = alert
        .pass_seconds
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map(|seconds| opal_render::AlertScroll {
            pass: Duration::from_secs_f64(seconds),
            passes: alert.passes,
        });
    opal_render::alert_overlay(&alert.text, &look, scroll, safe, alert.number)
}

/// The logo as Blank to logo shows it: its picture, fitted as it says,
/// on its background, inside `safe`.
pub(crate) fn logo_slide(logo: &opal_core::items::Logo, safe: SafeArea) -> Slide {
    opal_render::logo_slide(
        &logo.hash,
        logo.bytes.clone(),
        safe,
        match logo.fit {
            api::LogoFit::Cover => opal_model::theme::MediaFit::Cover,
            api::LogoFit::Contain => opal_model::theme::MediaFit::Contain,
            api::LogoFit::Stretch => opal_model::theme::MediaFit::Stretch,
        },
        &logo.background,
    )
}

pub(crate) fn safe_area(insets: &api::SafeAreaInsets) -> SafeArea {
    SafeArea {
        top: insets.top,
        right: insets.right,
        bottom: insets.bottom,
        left: insets.left,
    }
}

/// Follows the core: calls `resync` with a fresh snapshot at the start and
/// whenever events were missed, and `apply` for every later event. Returns
/// when the core stops.
async fn follow(
    core: &CoreHandle,
    mut resync: impl FnMut(&LiveState, &OutputList),
    mut apply: impl FnMut(&Event),
) {
    // Subscribe before reading, so nothing falls between the snapshot and
    // the first event.
    let mut events = core.subscribe();
    let mut seen = None;
    loop {
        if seen.is_none() {
            // The live state first: a placement change that lands between
            // the two reads is then replayed from the stream, and placing an
            // output twice is harmless.
            let (Ok(live), Ok(outputs)) = (core.live_state().await, core.ask(ListOutputs {}).await)
            else {
                return;
            };
            resync(&live, &outputs);
            seen = Some(live.revision);
        }
        match events.recv().await {
            Ok(record) => {
                if seen.is_some_and(|seen| record.revision > seen) {
                    apply(&record.event);
                }
            }
            Err(RecvError::Lagged(_)) => seen = None,
            Err(RecvError::Closed) => return,
        }
    }
}

/// Makes output window titles, such as "Main screen – Opal Presenter". The
/// caller localises them.
pub type TitleFn = Arc<dyn Fn(&api::OutputId) -> String + Send + Sync>;

/// How [`OutputLink`] opens outputs.
#[derive(Clone)]
pub struct LinkConfig {
    /// The window title for each output.
    pub title: TitleFn,
    /// The inner size, in logical pixels, of an output shown as an ordinary
    /// window (for rehearsing with one screen).
    pub window_size: (f64, f64),
}

impl std::fmt::Debug for LinkConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkConfig")
            .field("window_size", &self.window_size)
            .finish_non_exhaustive()
    }
}

/// Whether this build can play video (with GStreamer).
const CAN_PLAY: bool = cfg!(feature = "video");

/// What is playing, to know when it changes.
#[derive(Clone)]
enum Source {
    /// A video or sound item: a new item (even the same one, loaded again)
    /// starts it again.
    Item(Arc<ItemSlides>),
    /// A theme's background video and the part of it that plays: it
    /// carries on through items with the same one.
    Background(std::path::PathBuf, f64, Option<f64>),
    /// A theme's background live feed: it carries on through items with
    /// the same one.
    BackgroundFeed(opal_render::BackgroundFeed),
    /// The video or sound on a slide of a presentation Opal draws: the
    /// live item and the slide, and which of the slide's it is. It starts
    /// when the slide is shown.
    Slide(Arc<ItemSlides>, usize, Which),
}

impl Source {
    /// Whether it plays an NDI source.
    fn is_ndi(&self) -> bool {
        match self {
            Self::Item(item) => item_ndi(item),
            Self::BackgroundFeed(feed) => matches!(feed, opal_render::BackgroundFeed::Ndi(_)),
            Self::Background(..) | Self::Slide(..) => false,
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Item(a), Self::Item(b)) => Arc::ptr_eq(a, b),
            (Self::BackgroundFeed(a), Self::BackgroundFeed(b)) => a == b,
            (Self::Slide(a, a_at, a_which), Self::Slide(b, b_at, b_which)) => {
                Arc::ptr_eq(a, b) && a_at == b_at && a_which == b_which
            }
            (Self::Background(a, a_start, a_end), Self::Background(b, b_start, b_end)) => {
                a == b
                    && a_start.to_bits() == b_start.to_bits()
                    && a_end.map(f64::to_bits) == b_end.map(f64::to_bits)
            }
            _ => false,
        }
    }
}

/// Whether `item` is a live feed from an NDI source.
fn item_ndi(item: &ItemSlides) -> bool {
    matches!(
        &item.item.body,
        opal_model::Body::Camera { content, .. }
            if content.device.is_none() && content.url.is_none() && content.ndi.is_some()
    )
}

/// A video or sound item playing in Preview, for the operator only.
struct Previewing {
    /// The item in Preview.
    item: Arc<ItemSlides>,
    /// For the video or sound on a presentation's slide: the slide.
    slide: Option<usize>,
    /// The player; dropping it stops playing.
    player: VideoSource,
    /// The slide's other sounds, which play and pause with it.
    extras: Vec<VideoSource>,
}

/// Carries out `action` on `player`.
fn control(
    player: &VideoSource,
    action: api::MediaAction,
    seconds: Option<f64>,
    volume: Option<f64>,
) {
    match action {
        api::MediaAction::Play => player.resume(),
        api::MediaAction::Pause => player.pause(),
        api::MediaAction::Restart => player.restart(),
        api::MediaAction::Seek => player.seek(seconds.unwrap_or(0.0)),
        api::MediaAction::Volume => player.set_volume(volume.unwrap_or(1.0)),
        api::MediaAction::Stop => player.rewind(),
        api::MediaAction::Loop => player.set_looped(true),
        api::MediaAction::Once => player.set_looped(false),
    }
}

/// `action` for a web page's video.
fn page_media(
    action: api::MediaAction,
    seconds: Option<f64>,
    volume: Option<f64>,
) -> opal_web::PageMedia {
    use opal_web::PageMedia;
    match action {
        api::MediaAction::Play => PageMedia::Play,
        api::MediaAction::Pause => PageMedia::Pause,
        api::MediaAction::Restart => PageMedia::Restart,
        api::MediaAction::Stop => PageMedia::Stop,
        api::MediaAction::Seek => PageMedia::Seek(seconds.unwrap_or(0.0)),
        api::MediaAction::Volume => PageMedia::Volume(volume.unwrap_or(1.0)),
        api::MediaAction::Loop => PageMedia::Looped(true),
        api::MediaAction::Once => PageMedia::Looped(false),
    }
}

/// How far `player` has got, for the command bus.
fn progress_of(player: &VideoSource) -> Option<api::MediaProgress> {
    player.progress().map(|progress| api::MediaProgress {
        seconds: progress.seconds,
        duration: progress.duration,
        volume: progress.volume,
        paused: progress.paused,
        looped: progress.looped,
    })
}

/// A video or sound file playing for the live item.
struct Playing {
    /// What it plays.
    source: Source,
    /// Where its pictures go, for a video.
    frames: Option<Arc<VideoFrames>>,
    /// The player; dropping it stops playing.
    player: VideoSource,
    /// For a video on a presentation's slide: the slide as it is drawn,
    /// and the one shown in its place while the video plays behind it;
    /// then the same for the slide before each click of its builds.
    behind: Vec<(opal_render::DrawnSlide, Arc<Slide>)>,
    /// For a video on a presentation's slide: which of the slide's shapes
    /// it is.
    hole: Option<usize>,
    /// For a video or sound on a presentation's slide: whether the
    /// slide's clicks have left it paused. The operator's own pause is
    /// the player's, and isn't undone until a click says otherwise.
    clicks_paused: bool,
}

impl Playing {
    /// Swaps a slide whose video is playing for the one that lets the
    /// video show through, inside the output's `safe` area as the slide
    /// is.
    fn show_through(&self, slide: &mut Option<Arc<Slide>>, safe: SafeArea) {
        let drawn = slide.as_ref().and_then(|slide| slide.drawn.as_ref());
        let found = self
            .behind
            .iter()
            .find(|(still, _)| Some(&still.inside(safe)) == drawn);
        if let Some((_, playing)) = found {
            *slide = Some(if safe == SafeArea::NONE {
                Arc::clone(playing)
            } else {
                Arc::new(inside(playing, safe))
            });
        }
    }
}

/// Which of a slide's videos and sounds one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// The one the slide plays.
    Main,
    /// The sound it plays beside its video.
    Beside,
    /// Another, by its place among the slide's others.
    Other(usize),
}

/// What each slide of a presentation plays: its video or sound, the
/// sound it plays beside a video, and its others.
#[derive(Clone, Copy)]
struct Media<'a> {
    main: &'a [Option<opal_pptx_draw::SlideMedia>],
    sounds: &'a [Option<opal_pptx_draw::SlideMedia>],
    others: &'a [Vec<opal_pptx_draw::SlideMedia>],
}

impl<'a> Media<'a> {
    fn of(deck: &'a opal_pptx_draw::DrawnDeck) -> Self {
        Self {
            main: &deck.media,
            sounds: &deck.sounds,
            others: &deck.others,
        }
    }

    /// One of the videos and sounds of slide `at`.
    fn get(self, at: usize, which: Which) -> Option<&'a opal_pptx_draw::SlideMedia> {
        match which {
            Which::Main => self.main.get(at)?.as_ref(),
            Which::Beside => self.sounds.get(at)?.as_ref(),
            Which::Other(place) => self.others.get(at)?.get(place),
        }
    }

    /// The sound slide `at` plays, and which of the slide's it is.
    fn sound(self, at: usize) -> Option<(&'a opal_pptx_draw::SlideMedia, Which)> {
        match self.get(at, Which::Main) {
            Some(main) if !main.video => Some((main, Which::Main)),
            Some(_) => self
                .get(at, Which::Beside)
                .map(|sound| (sound, Which::Beside)),
            None => None,
        }
    }

    /// The sound beside the video of slide `at`, once `build` of its
    /// clicks have played and while it plays.
    fn beside(self, at: usize, build: usize) -> Option<Played> {
        self.get(at, Which::Beside)
            .filter(|sound| sound.plays_at(build))
            .map(|_| (at, Which::Beside))
    }

    /// The video of slide `at` that plays once `build` of its clicks have
    /// played: of the ones whose click has come, the one started last
    /// (the slide's main one, of two started together).
    fn video(self, at: usize, build: usize) -> Option<Which> {
        let plays = |media: &&opal_pptx_draw::SlideMedia| media.video && media.plays_at(build);
        let main = self
            .get(at, Which::Main)
            .filter(plays)
            .map(|main| (main.click, Which::Main));
        let others = self.others.get(at).map_or(&[][..], Vec::as_slice);
        others
            .iter()
            .enumerate()
            .filter(|(_, other)| plays(other))
            .fold(main, |latest, (place, other)| {
                if latest.is_none_or(|(click, _)| other.click > click) {
                    Some((other.click, Which::Other(place)))
                } else {
                    latest
                }
            })
            .map(|(_, which)| which)
    }
}

/// The slide whose video or sound plays, and which of that slide's it is.
type Played = (usize, Which);

/// The nearest sound before slide `index` that lasts this far, given
/// what each slide has.
fn carried_sound(media: Media<'_>, index: usize) -> Option<Played> {
    let last = index.min(media.main.len());
    let (at, (sound, which)) = (0..last)
        .rev()
        .find_map(|at| Some((at, media.sound(at)?)))?;
    // One a click stops on its own slide ends there.
    (at + sound.slides > index && sound.stop.is_none()).then_some((at, which))
}

/// The slide whose video or sound plays while slide `index` shows with
/// `build` of its clicks played, given what each slide has: its own once
/// its click has come (of two videos, the one started last), or the sound
/// beside its video, or else the nearest sound before it that lasts this
/// far.
fn media_slide(media: Media<'_>, index: usize, build: usize) -> Option<Played> {
    let own = media.main.get(index)?;
    if let Some(video) = media.video(index, build) {
        return Some((index, video));
    }
    match own {
        Some(own) if own.plays_at(build) => Some((index, Which::Main)),
        _ => media
            .beside(index, build)
            .or_else(|| carried_sound(media, index)),
    }
}

/// The slide whose sound carries on beneath the video of slide `index`,
/// once the video has started: the slide's own sound when another of its
/// videos plays, the sound beside its video, or one from an earlier
/// slide. A sound gives way to another sound, but not to a video.
fn sound_beneath(media: Media<'_>, index: usize, build: usize) -> Option<Played> {
    let video = media.video(index, build)?;
    let own = media
        .get(index, Which::Main)
        .filter(|own| video != Which::Main && !own.video && own.plays_at(build));
    own.map(|_| (index, Which::Main)).or_else(|| {
        media
            .beside(index, build)
            .or_else(|| carried_sound(media, index))
    })
}

/// The other sounds that play while slide `index` shows with `build` of
/// its clicks played: each one's slide and its place among that slide's
/// others. The slide's own once their clicks have come; or, on a slide
/// with no sound of its own, those of the nearest slide before it that
/// has any, when the file has them last this far.
fn extras_at(media: Media<'_>, index: usize, build: usize) -> Vec<(usize, usize)> {
    let others = |at: usize| {
        let all = media.others.get(at).map_or(&[][..], Vec::as_slice);
        all.iter().enumerate().filter(|(_, other)| !other.video)
    };
    let sounds = |at: usize| media.sound(at).is_some() || others(at).next().is_some();
    if sounds(index) {
        return others(index)
            .filter(|(_, sound)| sound.plays_at(build))
            .map(|(which, _)| (index, which))
            .collect();
    }
    let Some(at) = (0..index.min(media.main.len()))
        .rev()
        .find(|at| sounds(*at))
    else {
        return Vec::new();
    };
    // One a click stops on its own slide ends there.
    others(at)
        .filter(|(_, sound)| at + sound.slides > index && sound.stop.is_none())
        .map(|(which, _)| (at, which))
        .collect()
}

/// The slide's videos that play beneath the one it shows on top, with
/// `build` of its clicks played: each other video whose click has come,
/// the first started at the bottom (the slide's main one first, of two
/// started together).
fn videos_beneath(media: Media<'_>, index: usize, build: usize) -> Vec<Which> {
    let Some(top) = media.video(index, build) else {
        return Vec::new();
    };
    let others = media.others.get(index).map_or(0, Vec::len);
    let mut beneath: Vec<(usize, Which)> = std::iter::once(Which::Main)
        .chain((0..others).map(Which::Other))
        .filter(|which| *which != top)
        .filter_map(|which| {
            let video = media
                .get(index, which)
                .filter(|video| video.video && video.plays_at(build))?;
            Some((video.click, which))
        })
        .collect();
    // Stable: those started together keep their order.
    beneath.sort_by_key(|(click, _)| *click);
    beneath.into_iter().map(|(_, which)| which).collect()
}

/// The video or sound slide `index` of `item` plays, when it is a
/// presentation Opal draws: the one `pick` chooses. Gives the read
/// presentation, the place in it of the slide the video or sound is on
/// and which of that slide's it is, with the file kept for playing.
fn slide_media(
    item: &ItemSlides,
    index: usize,
    build: usize,
    pick: impl Fn(Media<'_>, usize, usize) -> Option<Played>,
) -> Option<(Arc<opal_pptx_draw::DrawnDeck>, Played, std::path::PathBuf)> {
    let (own, index) = item.own_slide(index);
    let pictures = own.pictures.as_ref()?;
    let deck = crate::drawn::read_deck(&pictures.root)
        .filter(|deck| deck.slides.len() == pictures.pages.len())?;
    let played = pick(Media::of(&deck), index, build)?;
    if pictures.stand_ins.contains(&played.0) {
        return None;
    }
    let media = Media::of(&deck).get(played.0, played.1)?;
    let file = crate::drawn::media_file(&pictures.root, &media.part, media.link.as_deref())
        .filter(|file| crate::drawn::playable(file))?;
    Some((deck, played, file))
}

/// The video or sound on the slide chosen in Preview, and how it shows.
struct PreviewSlide {
    /// Its file, how to play it, and whether it has pictures.
    plays: (Feed, Playback, bool),
    /// Where a video goes: in its box on its slide.
    placement: Option<(opal_model::media::VideoPlacement, f64)>,
    /// The slide a video sits on, as a small picture.
    backdrop: Option<RgbaImage>,
}

/// The video or sound slide `index` of `item` has of its own, whichever
/// click starts it.
fn own_media(media: Media<'_>, index: usize, _build: usize) -> Option<Played> {
    media.get(index, Which::Main).map(|_| (index, Which::Main))
}

/// What slide `index` of `item` plays in Preview, when it is a slide of a
/// presentation Opal draws with a video or sound of its own: held at its
/// start, for the operator to play.
fn preview_slide(
    item: &Arc<ItemSlides>,
    index: usize,
    device: Option<&String>,
) -> Option<PreviewSlide> {
    let (deck, (at, _), file) = slide_media(item, index, 0, own_media)?;
    let media = deck.media.get(at)?.as_ref()?;
    let playback = Playback {
        looped: media.looped,
        start: Some(media.trim.0).filter(|start| *start > 0.0),
        end: crate::drawn::media_end(&file, media.trim.0, media.trim.1),
        volume: media.volume,
        device: device.cloned(),
        paused: true,
        to_streams: false,
    };
    let placement = media.video.then(|| {
        let within = opal_model::media::PageBox {
            x: media.place[0],
            y: media.place[1],
            width: media.place[2],
            height: media.place[3],
            aspect: deck.aspect,
        };
        let placement = opal_model::media::VideoPlacement {
            within: Some(within),
            ..opal_model::media::VideoPlacement::default()
        };
        // On a screen-shaped picture, as Preview shows every other slide:
        // a page of another shape sits whole in its middle.
        (placement, PREVIEW_ASPECT)
    });
    let backdrop = deck
        .slides
        .get(at)
        .filter(|_| media.video)
        .and_then(|slide| {
            let width = opal_render::LatestPicture::WIDTH;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let height = ((f64::from(width) / PREVIEW_ASPECT).round() as u32).max(1);
            crate::media::with_slide_renderer(|renderer| {
                renderer
                    .render_slide(slide, width, height)
                    .map_err(|error| error.to_string())
            })
            .ok()
        });
    Some(PreviewSlide {
        plays: (Feed::File(file), playback, media.video),
        placement,
        backdrop,
    })
}

/// Puts the video of a presentation's slide in its box on the slide, and
/// gives the slide as it is drawn with the one that lets the video show
/// through, and which of the slide's shapes the video is. Nothing for
/// anything else that plays.
fn slide_video(
    source: &Source,
    frames: Option<&VideoFrames>,
) -> (Vec<(opal_render::DrawnSlide, Arc<Slide>)>, Option<usize>) {
    let nothing = (Vec::new(), None);
    let (Source::Slide(item, index, which), Some(frames)) = (source, frames) else {
        return nothing;
    };
    // The source names the slide the video is on.
    let (own, at) = item.own_slide(*index);
    let deck = own.pictures.as_ref().and_then(|pictures| {
        crate::drawn::read_deck(&pictures.root)
            .filter(|deck| deck.slides.len() == pictures.pages.len())
    });
    let Some(deck) = deck else {
        return nothing;
    };
    let Some(media) = Media::of(&deck).get(at, *which).filter(|media| media.video) else {
        return nothing;
    };
    frames.set_placement(opal_model::media::VideoPlacement {
        within: Some(opal_model::media::PageBox {
            x: media.place[0],
            y: media.place[1],
            width: media.place[2],
            height: media.place[3],
            aspect: deck.aspect,
        }),
        ..opal_model::media::VideoPlacement::default()
    });
    let whole = deck.slides.get(at).zip(media.playing.as_ref());
    let builds = deck
        .builds
        .get(at)
        .into_iter()
        .flatten()
        .zip(&media.playing_builds);
    let behind = whole
        .into_iter()
        .chain(builds)
        .filter_map(|(still, playing)| Some((still.drawn.clone()?, Arc::new(playing.clone()))))
        .collect();
    (behind, Some(media.shape))
}

/// Whether what plays is on a presentation's slide that a stage display
/// draws itself, as an audience output does, whole or beside its notes:
/// a slide of an item that is no loop.
fn drawn_on_stage(source: &Source) -> bool {
    match source {
        Source::Slide(item, ..) => item.looping.is_none() && item.members.is_empty(),
        _ => false,
    }
}

/// Starts the sound of an earlier slide that carries on beneath the live
/// slide's video, and stops one that no longer does. A sound already
/// playing keeps going, whether it is now what the slide plays (`wanted`)
/// or beneath it.
fn sync_beneath(
    state: &mut LinkState,
    current: Option<&Arc<ItemSlides>>,
    at: Option<usize>,
    wanted: Option<&(Source, Feed, Playback, bool)>,
) {
    let device = state.sound_output.clone();
    let beneath = current
        .filter(|_| state.live.blank.is_none())
        .zip(at)
        .and_then(|(item, at)| {
            slide_playback(item, at, state.live.build, device.as_ref(), sound_beneath)
        });
    let is = |playing: &Option<Playing>, wanted: Option<&(Source, Feed, Playback, bool)>| {
        playing
            .as_ref()
            .zip(wanted)
            .is_some_and(|(playing, (source, ..))| playing.source.same(source))
    };
    if is(&state.playing, beneath.as_ref()) || is(&state.beneath, wanted) {
        std::mem::swap(&mut state.playing, &mut state.beneath);
    }
    if is(&state.beneath, beneath.as_ref()) {
        return;
    }
    // Dropping the player stops it.
    state.beneath = None;
    if let Some((source, feed, playback, _)) = beneath {
        match feed.start(None, &playback) {
            Ok(player) => {
                state.beneath = Some(Playing {
                    source,
                    frames: None,
                    player,
                    behind: Vec::new(),
                    hole: None,
                    clicks_paused: false,
                });
            }
            Err(error) => say_once(&error),
        }
    }
}

/// Another sound on the live slide of a presentation, beyond the one the
/// slide plays and the one beside its video.
struct Extra {
    /// The live item and the slide the sound is on, which may be before
    /// the one showing.
    slide: (Arc<ItemSlides>, usize),
    /// Which of the slide's other videos and sounds it is.
    which: usize,
    /// The player; dropping it stops playing.
    player: VideoSource,
    /// Whether the slide's clicks have left it paused.
    clicks_paused: bool,
}

/// The other sounds that play while slide `index` of `item` shows with
/// `build` of its clicks played, when it is a presentation Opal draws:
/// the slide each is on and which of that slide's it is, its file and
/// how to play it.
fn extra_sounds(
    item: &ItemSlides,
    index: usize,
    build: usize,
    device: Option<&String>,
) -> Vec<((usize, usize), std::path::PathBuf, Playback)> {
    let (own, at) = item.own_slide(index);
    let Some(pictures) = own.pictures.as_ref() else {
        return Vec::new();
    };
    let deck = crate::drawn::read_deck(&pictures.root)
        .filter(|deck| deck.slides.len() == pictures.pages.len());
    let Some(deck) = deck.filter(|_| !pictures.stand_ins.contains(&at)) else {
        return Vec::new();
    };
    extras_at(Media::of(&deck), at, build)
        .into_iter()
        .filter_map(|(from, which)| {
            let sound = deck.others.get(from)?.get(which)?;
            let file = crate::drawn::media_file(&pictures.root, &sound.part, sound.link.as_deref())
                .filter(|file| crate::drawn::playable(file))?;
            let playback = Playback {
                looped: sound.looped,
                start: Some(sound.trim.0).filter(|start| *start > 0.0),
                end: crate::drawn::media_end(&file, sound.trim.0, sound.trim.1),
                volume: sound.volume,
                device: device.cloned(),
                // Its own slide's clicks pause it; carried on to a later
                // slide, it plays.
                paused: from == at && paused_by_clicks(&sound.pauses, build),
                to_streams: false,
            };
            // The slide's place in the item, which may be a set.
            Some(((index - (at - from).min(index), which), file, playback))
        })
        .collect()
}

/// Starts the live slide's other sounds as their clicks come, pauses
/// them and carries on as its clicks say, and stops the ones a click has
/// stopped or whose slides have gone: one the file has last for several
/// slides plays on through them.
fn sync_extras(state: &mut LinkState, current: Option<&Arc<ItemSlides>>, at: Option<usize>) {
    let device = state.sound_output.clone();
    let live = current.filter(|_| state.live.blank.is_none()).zip(at);
    let wanted = live.map_or_else(Vec::new, |(item, index)| {
        extra_sounds(item, index, state.live.build, device.as_ref())
    });
    // Dropping a player stops it.
    state.extras.retain(|extra| {
        live.is_some_and(|(item, _)| Arc::ptr_eq(&extra.slide.0, item))
            && wanted
                .iter()
                .any(|(of, ..)| *of == (extra.slide.1, extra.which))
    });
    let Some((item, _)) = live else {
        return;
    };
    for ((from, which), file, playback) in wanted {
        let playing = state
            .extras
            .iter_mut()
            .find(|extra| (extra.slide.1, extra.which) == (from, which));
        if let Some(extra) = playing {
            if extra.clicks_paused != playback.paused {
                extra.clicks_paused = playback.paused;
                if playback.paused {
                    extra.player.pause();
                } else {
                    extra.player.resume();
                }
            }
            continue;
        }
        match Feed::File(file).start(None, &playback) {
            Ok(player) => state.extras.push(Extra {
                slide: (Arc::clone(item), from),
                which,
                player,
                clicks_paused: playback.paused,
            }),
            Err(error) => say_once(&error),
        }
    }
}

/// The live slide's other videos that play beneath the one it shows on
/// top (`wanted`), the first started at the bottom: each one's file and
/// how to play it. None unless what plays is a video on the slide.
fn slide_videos_beneath(
    wanted: Option<&(Source, Feed, Playback, bool)>,
    build: usize,
    device: Option<&String>,
) -> Vec<(Source, Feed, Playback, bool)> {
    let Some((Source::Slide(item, index, _), _, _, true)) = wanted else {
        return Vec::new();
    };
    let (own, at) = item.own_slide(*index);
    let deck = own.pictures.as_ref().and_then(|pictures| {
        crate::drawn::read_deck(&pictures.root)
            .filter(|deck| deck.slides.len() == pictures.pages.len())
    });
    let Some(deck) = deck else {
        return Vec::new();
    };
    videos_beneath(Media::of(&deck), at, build)
        .into_iter()
        .filter_map(|which| {
            slide_playback(item, *index, build, device, |_, at, _| Some((at, which)))
        })
        .collect()
}

/// Keeps the live slide's other videos playing beneath the one on top:
/// starts each as its click comes, pauses it and carries on as the
/// slide's clicks say, and stops the ones no longer wanted. One that
/// becomes the top video, or stops being it, keeps playing where it is.
fn sync_videos_beneath(
    state: &mut LinkState,
    gpu: &opal_render::Gpu,
    wanted: Option<&(Source, Feed, Playback, bool)>,
    beneath: Vec<(Source, Feed, Playback, bool)>,
) {
    let among = |playing: &Playing| {
        beneath
            .iter()
            .any(|(source, ..)| source.same(&playing.source))
    };
    // The top video goes beneath a newer one without starting again.
    if let Some(playing) = state.playing.take_if(|playing| among(playing)) {
        state.also.push(playing);
    }
    // One beneath comes to the top when the one over it stops.
    let top = wanted.map(|(source, ..)| source);
    let is_top = |playing: &Playing| top.is_some_and(|top| top.same(&playing.source));
    if !state.playing.as_ref().is_some_and(is_top)
        && let Some(place) = state.also.iter().position(is_top)
    {
        let mut promoted = state.also.remove(place);
        let (behind, hole) = slide_video(&promoted.source, promoted.frames.as_deref());
        (promoted.behind, promoted.hole) = (behind, hole);
        state.playing = Some(promoted);
    }
    // In order, the first started at the bottom. Dropping a player stops it.
    let mut playing = std::mem::take(&mut state.also);
    for (source, feed, playback, _) in beneath {
        let found = playing.iter().position(|was| was.source.same(&source));
        if let Some(mut was) = found.map(|place| playing.remove(place)) {
            if was.clicks_paused != playback.paused {
                was.clicks_paused = playback.paused;
                if playback.paused {
                    was.player.pause();
                } else {
                    was.player.resume();
                }
            }
            state.also.push(was);
            continue;
        }
        let frames = Arc::new(VideoFrames::new(gpu));
        let (behind, hole) = slide_video(&source, Some(&frames));
        match feed.start(Some(Arc::clone(&frames)), &playback) {
            Ok(player) => state.also.push(Playing {
                source,
                frames: Some(frames),
                player,
                behind,
                hole,
                clicks_paused: playback.paused,
            }),
            Err(error) => say_once(&error),
        }
    }
}

/// Pauses the slide's video or sound that is playing, or carries on with
/// it, when a click of the slide's has just said to (`wanted` is what the
/// slide plays now).
fn follow_clicks(playing: Option<&mut Playing>, wanted: Option<&(Source, Feed, Playback, bool)>) {
    if let Some(playing) = playing
        && let Some((source @ Source::Slide(..), _, playback, _)) = wanted
        && playing.source.same(source)
        && playing.clicks_paused != playback.paused
    {
        playing.clicks_paused = playback.paused;
        if playback.paused {
            playing.player.pause();
        } else {
            playing.player.resume();
        }
    }
}

/// Reports that something couldn't be played, once for each thing that
/// went wrong: a sound carried over many slides is started on each.
fn say_once(error: &dyn std::fmt::Display) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let error = error.to_string();
    let mut said = SAID
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !said.contains(&error) {
        eprintln!("[opal-output] {error}");
        said.push(error);
    }
}

/// Whether a video or sound is left paused once `build` of its slide's
/// clicks have played, given the clicks that pause it and carry on with it
/// in turn.
fn paused_by_clicks(pauses: &[usize], build: usize) -> bool {
    pauses.iter().filter(|click| **click <= build).count() % 2 == 1
}

/// What the live slide of a presentation plays with `build` of its clicks
/// played: the video or sound `pick` chooses for it, from where the file says, as loud as it says.
fn slide_playback(
    item: &Arc<ItemSlides>,
    index: usize,
    build: usize,
    device: Option<&String>,
    pick: impl Fn(Media<'_>, usize, usize) -> Option<Played>,
) -> Option<(Source, Feed, Playback, bool)> {
    let (deck, (at, which), file) = slide_media(item, index, build, pick)?;
    let media = Media::of(&deck).get(at, which)?;
    // Its own slide's clicks pause it; carried on to a later slide, it
    // plays.
    let own = item.own_slide(index).1 == at;
    let playback = Playback {
        looped: media.looped,
        start: Some(media.trim.0).filter(|start| *start > 0.0),
        end: crate::drawn::media_end(&file, media.trim.0, media.trim.1),
        volume: media.volume,
        device: device.cloned(),
        paused: own && paused_by_clicks(&media.pauses, build),
        to_streams: false,
    };
    // A sound carried on from an earlier slide is still that slide's.
    let (_, own) = item.own_slide(index);
    let index = index - own.saturating_sub(at).min(index);
    Some((
        Source::Slide(Arc::clone(item), index, which),
        Feed::File(file),
        playback,
        media.video,
    ))
}

/// What the live item plays: a video or sound file in a library, or its
/// theme's background video. With its file, how to play it, and whether it
/// has pictures.
/// Where playing comes from.
enum Feed {
    /// A file in the library.
    File(std::path::PathBuf),
    /// A network stream's address.
    Stream(String),
    /// A camera or capture device, by name.
    Camera(String),
    /// An NDI source, by name.
    Ndi(String),
}

impl Feed {
    fn start(
        &self,
        frames: Option<Arc<VideoFrames>>,
        playback: &Playback,
    ) -> Result<VideoSource, String> {
        // What plays live is heard on the NDI streams that send sound.
        let playback = &Playback {
            to_streams: true,
            ..playback.clone()
        };
        let result = match (self, frames) {
            (Self::File(path), frames) => VideoSource::play_file(frames, path, playback),
            (Self::Stream(url), Some(frames)) => VideoSource::play_stream(frames, url, playback),
            (Self::Camera(name), Some(frames)) => VideoSource::play_camera(frames, name),
            (Self::Ndi(name), Some(frames)) => VideoSource::play_ndi(frames, name, playback),
            (_, None) => return Err("a live feed needs somewhere to show".into()),
        };
        result.map_err(|error| format!("{}: {error}", self.name()))
    }

    fn name(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Stream(url) => url.clone(),
            Self::Camera(name) | Self::Ndi(name) => name.clone(),
        }
    }
}

/// What the live item plays: a live feed, a video or sound file in a
/// library, or its theme's background video. With where it comes from,
/// how to play it, and whether it has pictures.
/// The web page a web page item shows.
fn web_page(item: &Arc<ItemSlides>) -> Option<opal_web::WebPage> {
    let opal_model::Body::Web { content, .. } = &item.item.body else {
        return None;
    };
    Some(opal_web::WebPage {
        url: content.url.clone(),
        zoom: content.zoom.filter(|zoom| *zoom > 0.0).unwrap_or(1.0),
    })
}

fn playback_of(
    item: &Arc<ItemSlides>,
    device: Option<&String>,
) -> Option<(Source, Feed, Playback, bool)> {
    if let opal_model::Body::Camera { content, .. } = &item.item.body {
        let playback = Playback {
            volume: if content.audio.unwrap_or(false) {
                1.0
            } else {
                0.0
            },
            device: device.cloned(),
            ..Playback::default()
        };
        let feed = match (&content.url, &content.device, &content.ndi) {
            (Some(url), _, _) => Feed::Stream(url.clone()),
            (None, Some(name), _) => Feed::Camera(name.clone()),
            (None, None, Some(name)) => Feed::Ndi(name.clone()),
            (None, None, None) => return None,
        };
        return Some((Source::Item(item.clone()), feed, playback, true));
    }
    // A theme's live feed plays behind the words, without sound.
    if !matches!(&item.item.body, opal_model::Body::Media { .. })
        && let Some(background) = theme_feed(item)
    {
        let feed = match &background {
            opal_render::BackgroundFeed::Device(name) => Feed::Camera(name.clone()),
            opal_render::BackgroundFeed::Stream(url) => Feed::Stream(url.clone()),
            opal_render::BackgroundFeed::Ndi(name) => Feed::Ndi(name.clone()),
        };
        let playback = Playback {
            volume: 0.0,
            device: device.cloned(),
            ..Playback::default()
        };
        return Some((Source::BackgroundFeed(background), feed, playback, true));
    }
    let root = item.theme.as_ref()?.root.as_ref()?;
    let opal_model::Body::Media { content, .. } = &item.item.body else {
        let video = theme_video(item)?;
        let path = FolderAssets::new(root).path(&video.asset)?;
        // The part set, kept inside the clip once its length is known.
        let (start, end) = opal_model::media::clip_part(video.start, video.end, None);
        let playback = Playback {
            looped: video.looped,
            start: Some(start).filter(|s| *s > 0.0),
            end,
            volume: if video.sound { 1.0 } else { 0.0 },
            device: device.cloned(),
            paused: false,
            to_streams: false,
        };
        return Some((
            Source::Background(path.clone(), start, end),
            Feed::File(path),
            playback,
            true,
        ));
    };
    if !content.plays() {
        return None;
    }
    let path = FolderAssets::new(root).path(&content.asset)?;
    let playback = Playback {
        looped: content.looped.unwrap_or(false),
        start: content.start,
        end: content.end,
        volume: content.volume.unwrap_or(1.0),
        device: device.cloned(),
        paused: false,
        to_streams: false,
    };
    let video = content.media_type == opal_model::media::MediaType::Video;
    Some((
        Source::Item(item.clone()),
        Feed::File(path),
        playback,
        video,
    ))
}

/// The shape of the screen a video in Preview is placed on (width over
/// height).
const PREVIEW_ASPECT: f64 = 16.0 / 9.0;

/// Where a video item goes on the screen: its fit, focal point and the
/// colour around it. `None` for anything else.
fn placement_of(item: &ItemSlides) -> Option<opal_model::media::VideoPlacement> {
    match &item.item.body {
        opal_model::Body::Media { content, .. } => Some(content.placement()),
        opal_model::Body::Camera { content, .. } => Some(opal_model::media::VideoPlacement {
            fit: match content.fit {
                Some(opal_model::theme::MediaFit::Contain) => opal_model::media::VideoFit::Contain,
                Some(opal_model::theme::MediaFit::Stretch) => opal_model::media::VideoFit::Stretch,
                _ => opal_model::media::VideoFit::Cover,
            },
            ..opal_model::media::VideoPlacement::default()
        }),
        _ => None,
    }
}

/// The item's theme, if it has one, with the background the item chose for
/// all its slides (a video of its own, say).
fn theme_content(item: &ItemSlides) -> Option<opal_model::theme::ThemeContent> {
    let opal_model::Body::Theme { content, .. } = &item.theme.as_ref()?.item.body else {
        return None;
    };
    let change = item
        .item
        .theme
        .as_ref()
        .and_then(|theme| theme.overrides.background.as_ref());
    let mut content = opal_model::theme::ThemeContent::clone(content);
    if let Some(change) = change {
        opal_model::theme::edit::apply_background_change(&mut content, change);
    }
    Some(content)
}

/// The background video the item's slides play over, if there is one: its
/// file, whether it loops and has sound, and the part that plays.
fn theme_video(item: &ItemSlides) -> Option<opal_render::BackgroundVideo> {
    opal_render::background_video(&theme_content(item)?)
}

/// The live feed the item's slides show over, if its theme (or the
/// background it chose) is one.
fn theme_feed(item: &ItemSlides) -> Option<opal_render::BackgroundFeed> {
    opal_render::background_feed(&theme_content(item)?)
}

#[derive(Default)]
struct LinkState {
    /// The window behind each output the core knows, and where it is.
    windows: HashMap<api::OutputId, (OutputId, Option<usize>)>,
    live: Live,
    /// The still over each audience output that covers a presentation's
    /// own app while the app steps to a slide (see `cover_show`).
    stills: HashMap<api::OutputId, Arc<Slide>>,
    /// The core's loaded item, once the link runs.
    item: Option<LiveItem>,
    /// The church logo, once the link runs.
    logo: Option<LogoWatch>,
    /// The live item's video or sound, while one plays.
    playing: Option<Playing>,
    /// The sound of an earlier slide of a presentation, carrying on
    /// beneath the live slide's video.
    beneath: Option<Playing>,
    /// The live slide's other sounds, while they play.
    extras: Vec<Extra>,
    /// The live slide's other videos, playing beneath the one on top:
    /// the first started at the bottom.
    also: Vec<Playing>,
    /// The part of its monitor each output covers, where it covers only
    /// part.
    regions: HashMap<api::OutputId, api::OutputRegion>,
    /// The region each output's window was opened with.
    placed_regions: HashMap<api::OutputId, Option<api::OutputRegion>>,
    /// The live song's track, while one plays: the song it belongs to and
    /// its player.
    track: Option<(Arc<ItemSlides>, VideoSource)>,
    /// The sound output to play through, by name; `None` for the default.
    sound_output: Option<String>,
    /// The item in Preview, once the link runs.
    preview: Option<LiveItem>,
    /// The slide chosen in Preview.
    preview_index: Option<usize>,
    /// The video or sound in Preview, while it plays.
    previewing: Option<Previewing>,
    /// An item in Preview that isn't to play by itself: it went live (or
    /// couldn't play). Pressing play starts it again.
    preview_stopped: Option<Arc<ItemSlides>>,
    /// The sound output media in Preview plays through; `None` for the
    /// default.
    preview_sound_output: Option<String>,
    /// The live item last shown, to tell when another goes live.
    last_live: Option<Arc<ItemSlides>>,
    /// When the live item last shown went live, to tell a new item (which
    /// comes in with the transition between items) from a change to the
    /// same one.
    shown_started: Option<std::time::Instant>,
    /// How the outputs were blanked when last shown, to tell a blank
    /// going on or coming off (which uses the transition between items
    /// too) from a slide change.
    shown_blank: Option<api::BlankMode>,
    /// The computer's sound outputs, and when they were last listed (asking
    /// the system is slow).
    sound_outputs: Option<(std::time::Instant, Vec<String>)>,
    /// Whether a listing is running in the background.
    listing_sound: bool,
    /// The computer's cameras, and when they were last listed.
    cameras: Option<(std::time::Instant, Vec<String>)>,
    /// Whether a camera listing is running in the background.
    listing_cameras: bool,
    /// The NDI sources on the network, and when they were last listed.
    ndi_sources: Option<(std::time::Instant, Vec<String>)>,
    /// Set while the NDI sources are being listed.
    listing_ndi: bool,
    /// The camera or stream shown while a live feed is set up.
    feed_preview: Option<VideoSource>,
    /// How many times a feed to show while setting one up was asked for.
    feed_asked: u64,
    /// The NDI settings, for the streams' names, sizes and rates.
    ndi: api::NdiSettings,
    /// Each NDI stream being sent, and the size and rate it was opened
    /// with. Stopped before a stream opens again, so its name is free.
    ndi_streams: HashMap<api::OutputId, NdiStreamOpen>,
}

/// An NDI stream as it was opened.
struct NdiStreamOpen {
    sender: Arc<Mutex<Option<opal_media::NdiSender>>>,
    stream: api::NdiStream,
    size: (u32, u32),
}

/// An NDI stream's size when it follows a screen that isn't there.
const NDI_FALLBACK_SIZE: (u32, u32) = (1920, 1080);

/// Drives output windows from the core and answers the core's output port.
///
/// Cheap to clone. Plug a clone into the core with
/// `CoreBuilder::output_port`, then spawn [`OutputLink::run`] with the
/// core's handle.
#[derive(Clone)]
pub struct OutputLink {
    system: OutputSystem,
    config: LinkConfig,
    state: Arc<Mutex<LinkState>>,
    decks: Arc<Decks>,
    /// The latest picture of the video in Preview.
    preview_picture: Arc<LatestPicture>,
}

impl std::fmt::Debug for OutputLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputLink").finish_non_exhaustive()
    }
}

impl OutputLink {
    /// A link that opens outputs in `system`.
    #[must_use]
    pub fn new(system: OutputSystem, config: LinkConfig) -> Self {
        Self {
            system,
            config,
            state: Arc::default(),
            decks: Arc::default(),
            preview_picture: Arc::default(),
        }
    }

    /// Each open output's size in pixels, the main audience output first,
    /// for measuring words the way the outputs draw them
    /// ([`crate::VerseFit`]).
    #[must_use]
    pub fn open_sizes(&self) -> Vec<(api::OutputId, (u32, u32))> {
        let windows: Vec<(api::OutputId, OutputId)> = self
            .lock()
            .windows
            .iter()
            .map(|(output, (window, _))| (output.clone(), *window))
            .collect();
        let mut sizes: Vec<(api::OutputId, (u32, u32))> = windows
            .into_iter()
            .filter_map(|(output, window)| match self.system.status(window)? {
                OutputStatus::Open { size } if size.0 > 0 && size.1 > 0 => Some((output, size)),
                _ => None,
            })
            .collect();
        let main = api::OutputId::main();
        sizes.sort_by_key(|(output, _)| (*output != main, output.to_string()));
        sizes
    }

    /// Where pictures of the video in Preview go, for the operator's
    /// Preview panel. Empty while none plays.
    #[must_use]
    pub fn preview_picture(&self) -> Arc<LatestPicture> {
        self.preview_picture.clone()
    }

    /// Shows a camera or NDI source by name, or a stream by address, small in
    /// `picture`, for the operator to check while setting up a live feed;
    /// `None` stops. Only one shows at a time. A feed that can't be opened
    /// is noted on `picture` ([`LatestPicture::failed`]).
    pub fn preview_feed(
        &self,
        picture: &Arc<LatestPicture>,
        feed: Option<(api::FeedKind, String)>,
    ) {
        // Opening a device can take seconds, so it happens without the
        // lock; a newer request in the meantime wins.
        let asked = {
            let mut state = self.lock();
            state.feed_asked += 1;
            // Dropping the player stops it.
            state.feed_preview = None;
            state.feed_asked
        };
        picture.clear();
        let Some((kind, name)) = feed else {
            return;
        };
        let started = match kind {
            api::FeedKind::Camera => VideoSource::preview_camera(picture.clone(), &name),
            api::FeedKind::Stream => VideoSource::preview_stream(picture, &name),
            api::FeedKind::Ndi => VideoSource::preview_ndi(picture, &name),
        };
        let mut state = self.lock();
        match started {
            Ok(player) if state.feed_asked == asked => state.feed_preview = Some(player),
            Ok(_) => {}
            Err(error) => eprintln!("[opal-output] {name}: {error}"),
        }
    }

    /// The output system.
    #[must_use]
    pub fn system(&self) -> &OutputSystem {
        &self.system
    }

    /// The window currently behind `output`, if it has one.
    #[must_use]
    pub fn window_of(&self, output: &api::OutputId) -> Option<OutputId> {
        self.lock().windows.get(output).map(|(window, _)| *window)
    }

    /// The core's name for the output behind `window`.
    #[must_use]
    pub fn output_of(&self, window: OutputId) -> Option<api::OutputId> {
        self.lock()
            .windows
            .iter()
            .find(|(_, (id, _))| *id == window)
            .map(|(output, _)| output.clone())
    }

    fn lock(&self) -> MutexGuard<'_, LinkState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Follows the core until it stops: opens an output for each one the
    /// core lists, moves them when their monitor changes, and shows the live
    /// slide and blanking on all of them. Runs on any async executor.
    pub async fn run(self, core: CoreHandle) {
        let item = core.live_item();
        {
            let mut state = self.lock();
            state.item = Some(item.clone());
            state.logo = Some(core.live_logo());
            state.preview = Some(core.preview_item());
        }
        if let Ok(settings) = core.ask(api::GetSettings {}).await {
            self.decks.set_notation(settings.chords.notation);
            let mut state = self.lock();
            state.sound_output = settings.sound_output;
            state.preview_sound_output = settings.preview_sound_output;
            opal_media::ndi::set_on(settings.ndi.on);
            state.ndi = settings.ndi;
            state.regions = settings
                .outputs
                .iter()
                .filter_map(|(output, settings)| settings.region.map(|r| (output.clone(), r)))
                .collect();
        }
        // Stage display clocks move on each minute, and countdowns each
        // second: their slides change at once, without a transition.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let link = self.clone();
            let item = item.clone();
            let core = core.clone();
            runtime.spawn(async move {
                let ticks = || {
                    let count = item.borrow().as_deref().and_then(countdown_now);
                    (clock_now(), count)
                };
                let mut shown = ticks();
                // The live loop's video last said to have ended, so it is
                // said once.
                let mut ended = None;
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    let now = ticks();
                    if now != shown {
                        shown = now;
                        link.show_ticked();
                    }
                    // A video in a loop that runs until it ends: the loop
                    // moves on when it does.
                    let end = link.ended_loop_video();
                    if let Some((slide, video)) = end
                        && ended != Some(video)
                    {
                        core.media_ended(false, slide).await;
                    }
                    ended = end.map(|(_, video)| video);
                }
            });
        }
        follow(
            &core,
            |live, outputs| self.resync(live, outputs),
            |event| self.apply(event),
        )
        .await;
    }

    fn resync(&self, live: &LiveState, outputs: &OutputList) {
        self.lock().live = Live::from_state(live);
        for output in &outputs.outputs {
            self.place(&output.id, output.monitor);
        }
        self.show_everywhere();
    }

    #[allow(clippy::too_many_lines, reason = "one arm for each kind of event")]
    fn apply(&self, event: &Event) {
        match event {
            Event::LiveSlideChanged { index, text, build } => {
                let morphing;
                let playing = {
                    let mut state = self.lock();
                    let before = state.live.at.as_ref().map(|(index, _)| *index);
                    state
                        .live
                        .slide_changed(*index, text.as_ref(), *build, true);
                    // Another slide of the presentation may come in by
                    // Morph from the one that was showing.
                    let morph = index
                        .zip(before)
                        .filter(|_| *build == 0 && state.live.blank.is_none())
                        .and_then(|(index, before)| {
                            let item = state.item.as_ref()?.borrow();
                            morph_length(item.as_deref()?, index, before)
                        });
                    let now = std::time::Instant::now();
                    state.live.morph = morph.map(|(from, length)| (from, now, length));
                    morphing = morph.map(|(_, length)| (now, length));
                    let length = state
                        .live
                        .playing
                        .zip(*index)
                        .and_then(|((step, _), index)| {
                            let item = state.item.as_ref()?.borrow();
                            build_length(item.as_deref()?, index, step)
                        });
                    if length.is_none() {
                        state.live.playing = None;
                    }
                    // What starts with a slide waits for the slide to
                    // come in.
                    let wait = match morph {
                        Some((_, length)) => length,
                        None => state
                            .item
                            .as_ref()
                            .and_then(|item| chosen_transition(item, *index, false, false))
                            .map_or(Duration::ZERO, |coming| {
                                coming.duration.min(Duration::from_secs(10))
                            }),
                    };
                    if let Some((0, since)) = &mut state.live.playing {
                        *since += wait;
                    }
                    state.live.playing.map(|(_, since)| since).zip(length)
                };
                self.show_everywhere();
                if let Some((since, length)) = morphing {
                    self.play_morph(since, length);
                }
                if let Some((since, length)) = playing {
                    self.play_build(since, length);
                }
            }
            // A song's track, or else the item's own video or sound, is
            // controlled; a theme's background carries on.
            Event::MediaControlled {
                action,
                seconds,
                volume,
            } => {
                let state = self.lock();
                if let Some(player) = live_player(&state) {
                    control(player, *action, *seconds, *volume);
                } else {
                    // A web page's own video, such as YouTube's.
                    self.system
                        .control_web(page_media(*action, *seconds, *volume));
                }
            }
            Event::PreviewMediaControlled {
                action,
                seconds,
                volume,
            } => self.control_preview(*action, *seconds, *volume),
            Event::PreviewChanged { index, .. } => self.sync_preview(*index),
            Event::TrackChanged { track } => self.play_track(*track),
            Event::ScreensIdentified {} => self.identify_screens(),
            Event::NdiSettingsChanged { on } => self.ndi_turned(*on),
            // Anything playing starts again through the new output.
            Event::SoundOutputChanged { device, role } => {
                self.change_sound_output(device.as_ref(), *role);
            }
            // The footer or an output's look changed: the core sent the
            // item again, so the slides are built again.
            Event::CcliLicenceChanged { .. } => self.show_everywhere(),
            // A new region means the window moves.
            Event::OutputSettingsChanged { output, settings } => {
                let monitor = {
                    let mut state = self.lock();
                    match settings.region {
                        Some(region) => state.regions.insert(output.clone(), region),
                        None => state.regions.remove(output),
                    };
                    state.windows.get(output).and_then(|(_, monitor)| *monitor)
                };
                if monitor.is_some() {
                    self.place(output, monitor);
                }
                self.show_everywhere();
            }
            Event::ChordsChanged { chords } => {
                if self.decks.set_notation(chords.notation) {
                    self.show_everywhere();
                }
            }
            Event::LogoChanged { .. } => {
                if self.lock().live.blank == Some(api::BlankMode::Logo) {
                    self.show_everywhere();
                }
            }
            Event::BlankChanged { blank } => {
                self.lock().live.blank = *blank;
                self.show_everywhere();
            }
            Event::AlertChanged { shown, .. } => {
                self.lock().live.alert.clone_from(shown);
                self.show_everywhere();
            }
            Event::OutputMonitorChanged { output, monitor } => {
                let placed = self.place(output, *monitor);
                let resized = !output.is_ndi() && self.resize_streams();
                if placed || resized {
                    self.show_everywhere();
                }
            }
            // A stream being sent opens again with its new settings.
            Event::NdiStreamChanged { output, stream } => {
                let sending = {
                    let mut state = self.lock();
                    if *output == api::OutputId::ndi_stage() {
                        state.ndi.stage = stream.clone();
                    } else {
                        state.ndi.audience = stream.clone();
                    }
                    state.ndi_streams.contains_key(output)
                };
                if sending && self.place_stream(output) {
                    self.show_everywhere();
                }
            }
            Event::OutputRemoved { output } => {
                self.stop_stream(output);
                let mut state = self.lock();
                state.regions.remove(output);
                state.placed_regions.remove(output);
                if let Some((window, _)) = state.windows.remove(output) {
                    self.system.close(window);
                }
            }
            Event::SlidesReplaced { .. }
            | Event::HistoryChanged { .. }
            | Event::LayoutChanged { .. }
            | Event::EditorChanged { .. }
            | Event::LibraryOpened { .. }
            | Event::LibraryItemAdded { .. }
            | Event::LibraryItemChanged { .. }
            | Event::LibraryItemRemoved { .. }
            | Event::LibraryConflictFound { .. }
            | Event::LibraryConflictResolved { .. }
            | Event::LibraryFileUnreadable { .. }
            | Event::LibraryAssetAdded { .. }
            | Event::LibraryReindexed { .. }
            | Event::LibraryPackExported { .. }
            | Event::LibraryPackImported { .. }
            | Event::LibraryImported { .. }
            | Event::LibraryThemesChanged { .. }
            | Event::LibraryFoldersChanged { .. }
            | Event::LibraryFiltersChanged { .. }
            | Event::LibraryLanguagesChanged { .. }
            | Event::ServiceChanged { .. }
            | Event::LiveEntryChanged { .. }
            | Event::AdvanceChanged { .. }
            | Event::SlideNotesShown { .. }
            | Event::LoopChanged { .. }
            | Event::ReopenChanged { .. }
            | Event::PresentationImportChanged { .. }
            | Event::LibrariesChanged {}
            | Event::PluginsChanged {}
            | Event::PluginNotice { .. }
            | Event::ContributorNameChanged { .. }
            | Event::LayoutPresetsChanged { .. }
            | Event::LibraryMoveProgress { .. }
            | Event::LibraryImportProgress { .. }
            | Event::EntriesExpanded { .. }
            | Event::GeneralSettingsChanged { .. }
            | Event::SpellingChanged { .. }
            | Event::SpellingWordAccepted { .. }
            | Event::BibleChoiceChanged { .. }
            | Event::PanelsLockedChanged { .. }
            | Event::RemoteControlChanged { .. }
            | Event::KeepPointerOffChanged { .. }
            | Event::SectionNumberingChanged { .. }
            | Event::ServiceTimesChanged { .. }
            | Event::EditorSplitsChanged { .. }
            | Event::ThemeShapesChanged { .. }
            | Event::AlertsChanged { .. }
            | Event::AlertStyleChanged { .. }
            | Event::ShortcutsChanged { .. }
            | Event::SectionColoursChanged { .. }
            | Event::UsageTrackingChanged { .. }
            | Event::AppearanceChanged { .. }
            | Event::ThemeLevelChanged { .. }
            | Event::EditorRequested { .. }
            | Event::PaletteOpened { .. }
            | Event::HistoryShown { .. }
            | Event::SharedChangesCounted { .. }
            | Event::SharedChangesShown { .. }
            | Event::ItemsCopied { .. }
            | Event::LiveBehaviourChanged { .. }
            | Event::PresentationSettingsChanged { .. }
            | Event::SetupFinished {}
            | Event::TourStarted { .. }
            | Event::TourEnded { .. }
            | Event::McpTokenCreated { .. }
            | Event::McpAccessChanged {}
            | Event::ObsSettingsChanged {}
            | Event::DefaultsChanged { .. }
            | Event::LibraryColumnsChanged { .. }
            | Event::LibraryViewChanged { .. }
            | Event::BibleAdded { .. }
            | Event::BibleChanged { .. }
            | Event::BibleRemoved { .. }
            | Event::LanguageModelChanged { .. }
            | Event::LanguageModelStatusChanged { .. } => {}
        }
    }

    /// Makes sure `output` has a window on `monitor`, opening a new one if
    /// it has none or is elsewhere. Returns whether it opened one.
    fn place(&self, output: &api::OutputId, monitor: Option<usize>) -> bool {
        if output.is_ndi() {
            return self.place_stream(output);
        }
        let mut state = self.lock();
        let region = state.regions.get(output).copied();
        if let Some((window, current)) = state.windows.get(output) {
            let alive = !matches!(
                self.system.status(*window),
                None | Some(OutputStatus::Closed | OutputStatus::Failed(_))
            );
            let placed_region = state.placed_regions.get(output).copied().flatten();
            if alive && *current == monitor && placed_region == region {
                return false;
            }
            self.system.close(*window);
        }
        let placement = match (monitor, region) {
            (None, _) => Placement::Window {
                size: self.config.window_size,
                position: None,
            },
            (Some(monitor), None) => Placement::Monitor(monitor),
            (Some(monitor), Some(region)) => Placement::Region {
                monitor,
                area: (region.x, region.y, region.width, region.height),
            },
        };
        state.placed_regions.insert(output.clone(), region);
        let window = self.system.open(OutputConfig {
            title: (self.config.title)(output),
            placement,
        });
        state.windows.insert(output.clone(), (window, monitor));
        // The stage display is never for the audience, even before a look
        // says so.
        self.system
            .set_audience(window, *output != api::OutputId::stage());
        true
    }

    /// Makes sure NDI stream `output` is being sent as its settings say,
    /// opening it again when its name, size, rate or transparency changed.
    /// Returns whether it opened.
    fn place_stream(&self, output: &api::OutputId) -> bool {
        let mut state = self.lock();
        let stream = if *output == api::OutputId::ndi_stage() {
            state.ndi.stage.clone()
        } else {
            state.ndi.audience.clone()
        };
        let size = stream.resolution.size().unwrap_or_else(|| {
            // The screen its kind of output covers.
            let follows = if *output == api::OutputId::ndi_stage() {
                api::OutputId::stage()
            } else {
                api::OutputId::main()
            };
            state
                .windows
                .get(&follows)
                .and_then(|(_, monitor)| *monitor)
                .and_then(|index| {
                    self.system
                        .monitors()
                        .into_iter()
                        .find(|monitor| monitor.index == index)
                })
                .map_or(NDI_FALLBACK_SIZE, |monitor| monitor.size)
        });
        if let Some((window, _)) = state.windows.get(output) {
            let alive = !matches!(
                self.system.status(*window),
                None | Some(OutputStatus::Closed | OutputStatus::Failed(_))
            );
            let same = state.ndi_streams.get(output).is_some_and(|open| {
                open.size == size
                    && open.stream.name == stream.name
                    && open.stream.frame_rate == stream.frame_rate
                    && open.stream.transparent == stream.transparent
                    && open.stream.sound == stream.sound
            });
            if alive && same {
                return false;
            }
            self.system.close(*window);
        }
        // The old stream stops first, so the new one can take its name.
        if let Some(open) = state.ndi_streams.remove(output) {
            open.sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
        }
        let frame_rate = stream.frame_rate.fraction();
        let sender = match opal_media::NdiSender::start(
            &stream.name,
            size,
            frame_rate,
            stream.transparent,
            stream.sound,
        ) {
            Ok(sender) => sender,
            Err(error) => {
                eprintln!("[opal-output] the NDI stream {output} won't start: {error}");
                state.windows.remove(output);
                return false;
            }
        };
        let sender = Arc::new(Mutex::new(Some(sender)));
        let sink = {
            let sender = sender.clone();
            crate::types::FrameSink::new(move |frame| {
                if let Some(sender) = sender
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                {
                    sender.send(&frame);
                }
            })
        };
        let window = self.system.open(OutputConfig {
            title: (self.config.title)(output),
            placement: Placement::Stream(crate::types::StreamConfig {
                size,
                frame_rate,
                sink,
                alpha: stream.transparent,
            }),
        });
        state.windows.insert(output.clone(), (window, None));
        state.ndi_streams.insert(
            output.clone(),
            NdiStreamOpen {
                sender,
                stream,
                size,
            },
        );
        self.system
            .set_audience(window, *output != api::OutputId::ndi_stage());
        true
    }

    /// Stops NDI stream `output`, if it is being sent.
    fn stop_stream(&self, output: &api::OutputId) {
        let mut state = self.lock();
        if let Some(open) = state.ndi_streams.remove(output) {
            open.sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
        }
    }

    /// Opens again the NDI streams that follow the size of a screen, after
    /// an output moved to another one.
    fn resize_streams(&self) -> bool {
        let following: Vec<api::OutputId> = self
            .lock()
            .ndi_streams
            .iter()
            .filter(|(_, open)| open.stream.resolution == api::NdiResolution::Screen)
            .map(|(output, _)| output.clone())
            .collect();
        let mut opened = false;
        for output in following {
            opened |= self.place_stream(&output);
        }
        opened
    }

    fn show_everywhere(&self) {
        self.show(false);
    }

    /// Draws the live slide again and again while the effects of the step
    /// that starts at `since` play, for `length`; then as they leave it.
    /// Another click, or another slide, ends it at once.
    fn play_build(&self, since: std::time::Instant, length: Duration) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.lock().live.playing = None;
            return;
        };
        let link = self.clone();
        runtime.spawn(async move {
            // The slide's own transition plays first, left alone.
            tokio::time::sleep_until(since.into()).await;
            loop {
                tokio::time::sleep(FRAME).await;
                let over = since.elapsed() >= length;
                {
                    let mut state = link.lock();
                    if state.live.playing.map(|(_, started)| started) != Some(since) {
                        return;
                    }
                    if over {
                        state.live.playing = None;
                    }
                }
                link.show_ticked();
                if over {
                    return;
                }
            }
        });
    }

    /// Draws the live slide again and again while it comes in by Morph,
    /// from `since` for `length`. Another slide ends it at once.
    fn play_morph(&self, since: std::time::Instant, length: Duration) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.lock().live.morph = None;
            return;
        };
        let link = self.clone();
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(FRAME).await;
                let over = since.elapsed() >= length;
                {
                    let mut state = link.lock();
                    if state.live.morph.map(|(_, started, _)| started) != Some(since) {
                        return;
                    }
                    if over {
                        state.live.morph = None;
                    }
                }
                link.show_ticked();
                if over {
                    return;
                }
            }
        });
    }

    /// Shows a clock or countdown moving on: the same slide with a new
    /// time, so no transition.
    fn show_ticked(&self) {
        self.show(true);
    }

    /// Shows each monitor's number on it for a few seconds: over the output
    /// that covers it, or, where none does, in a small window in the middle
    /// of the screen, so the rest of that screen stays as it is.
    fn identify_screens(&self) {
        let monitors = self.system.monitors();
        let covered: HashMap<usize, OutputId> = self
            .lock()
            .windows
            .values()
            .filter_map(|(window, monitor)| monitor.map(|m| (m, *window)))
            .collect();
        let (width, height) = opal_model::theme::ThemeContent::SCREEN_NUMBER_SIZE;
        let mut opened = Vec::new();
        for monitor in &monitors {
            let over_output = covered.get(&monitor.index).copied();
            let number = Arc::new(opal_render::Overlay {
                slide: Arc::new(opal_render::screen_number_slide(
                    monitor.index + 1,
                    over_output.is_none(),
                )),
                words: None,
                shift: 0.0,
                ticker: None,
                number: 0,
            });
            let window = over_output.unwrap_or_else(|| {
                let window = self.system.open(OutputConfig {
                    title: format!("{}", monitor.index + 1),
                    placement: Placement::Region {
                        monitor: monitor.index,
                        area: ((1.0 - width) / 2.0, (1.0 - height) / 2.0, width, height),
                    },
                });
                opened.push(window);
                window
            });
            let _ = self.system.show_overlay(window, Some(number));
        }
        // Afterwards each output shows its own overlay (an alert) again.
        let link = self.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                tokio::time::sleep(IDENTIFY_FOR).await;
                for window in opened {
                    link.system.close(window);
                }
                link.show_everywhere();
            });
        }
    }

    /// Plays the live song's track `track`, stopping the one playing (or
    /// only stops it, for `None`). Sound only, through the chosen output.
    fn play_track(&self, track: Option<usize>) {
        let mut state = self.lock();
        // Dropping the player stops it.
        state.track = None;
        let Some(index) = track else { return };
        let Some(item) = state.item.as_ref().and_then(|item| item.borrow().clone()) else {
            return;
        };
        let Some(found) = item
            .item
            .body
            .song_core()
            .and_then(|core| core.tracks.get(index))
        else {
            return;
        };
        let Some(root) = item.theme.as_ref().and_then(|d| d.root.as_ref()) else {
            return;
        };
        let Some(path) = FolderAssets::new(root).path(&found.asset) else {
            eprintln!("[opal-output] the library doesn't have this track's file");
            return;
        };
        let playback = Playback {
            volume: found.volume.unwrap_or(1.0),
            device: state.sound_output.clone(),
            to_streams: true,
            ..Playback::default()
        };
        match VideoSource::play_file(None, &path, &playback) {
            Ok(player) => state.track = Some((item, player)),
            Err(error) => eprintln!("[opal-output] {}: {error}", path.display()),
        }
    }

    /// Plays through `device` from now on, starting again anything playing
    /// for `role`.
    fn change_sound_output(&self, device: Option<&String>, role: api::SoundRole) {
        match role {
            api::SoundRole::Live => {
                {
                    let mut state = self.lock();
                    state.sound_output = device.cloned();
                    state.playing = None;
                    state.beneath = None;
                    state.extras.clear();
                    state.also.clear();
                }
                self.show_everywhere();
            }
            api::SoundRole::Preview => {
                let mut state = self.lock();
                state.preview_sound_output = device.cloned();
                if let Some(previewing) = state.previewing.take() {
                    drop(previewing);
                    self.start_preview(&mut state);
                }
            }
        }
    }

    /// Starts the video or sound in Preview when Preview changes (stopping
    /// the last), through the preview sound output, with its pictures for
    /// the operator's Preview panel only.
    /// NDI was turned on or off: NDI feeds in Preview and Live start, or
    /// stop. Anything else playing carries on.
    fn ndi_turned(&self, on: bool) {
        let mut state = self.lock();
        // The interface may have set it already: what plays is checked
        // either way.
        opal_media::ndi::set_on(on);
        if state.playing.as_ref().is_some_and(|p| p.source.is_ndi()) {
            state.playing = None;
        }
        let preview_ndi = |item: &Arc<ItemSlides>| item_ndi(item);
        if state
            .previewing
            .as_ref()
            .is_some_and(|p| preview_ndi(&p.item))
            || state.preview_stopped.as_ref().is_some_and(preview_ndi)
        {
            state.previewing = None;
            state.preview_stopped = None;
            self.preview_picture.clear();
            self.start_preview(&mut state);
        }
        self.sync_playback(&mut state);
    }

    fn sync_preview(&self, index: Option<usize>) {
        let mut state = self.lock();
        state.preview_index = index;
        let current = state
            .preview
            .as_ref()
            .and_then(|item| item.borrow().clone());
        let same = |item: &Arc<ItemSlides>| current.as_ref().is_some_and(|c| Arc::ptr_eq(c, item));
        // A slide's video or sound plays only while its slide is chosen.
        let playing = |p: &Previewing| same(&p.item) && p.slide.is_none_or(|at| Some(at) == index);
        if state.previewing.as_ref().is_some_and(playing) {
            return;
        }
        // Dropping the player stops it.
        state.previewing = None;
        if state.preview_stopped.as_ref().is_some_and(same) {
            return;
        }
        state.preview_stopped = None;
        self.preview_picture.clear();
        self.start_preview(&mut state);
    }

    /// Plays the item in Preview, if it is a video or sound file, or shows
    /// its picture, if it is a live feed; for a presentation Opal draws,
    /// the video or sound of the chosen slide, the video in its place on
    /// the slide. A feed that can't be opened is noted on the picture, for
    /// the Preview panel to say so.
    fn start_preview(&self, state: &mut LinkState) {
        let Some(item) = state
            .preview
            .as_ref()
            .and_then(|item| item.borrow().clone())
        else {
            return;
        };
        let device = state.preview_sound_output.clone();
        let whole = match playback_of(&item, device.as_ref()) {
            Some((Source::Item(_), feed, playback, video)) => Some((feed, playback, video)),
            _ => None,
        };
        let on_slide = if whole.is_none() {
            state
                .preview_index
                .and_then(|index| Some((index, preview_slide(&item, index, device.as_ref())?)))
        } else {
            None
        };
        let slide = on_slide.as_ref().map(|(index, _)| *index);
        // The slide's other sounds wait with it, as they are with all
        // its clicks played.
        let extras: Vec<VideoSource> = slide.map_or_else(Vec::new, |index| {
            extra_sounds(&item, index, usize::MAX, device.as_ref())
                .into_iter()
                .filter(|((from, _), ..)| *from == index)
                .filter_map(|(_, file, playback)| {
                    let held = Playback {
                        paused: true,
                        ..playback
                    };
                    VideoSource::preview_file(None, &file, &held).ok()
                })
                .collect()
        });
        let (placement, backdrop) = match &on_slide {
            Some((_, on_slide)) => (on_slide.placement, on_slide.backdrop.clone()),
            None => (
                placement_of(&item).map(|placement| (placement, PREVIEW_ASPECT)),
                None,
            ),
        };
        let found = whole.or_else(|| on_slide.map(|(_, found)| found.plays));
        let Some((feed, playback, video)) = found else {
            if matches!(&item.item.body, opal_model::Body::Camera { .. }) {
                // A live feed naming neither a device nor an address.
                self.preview_picture.fail();
                state.preview_stopped = Some(item);
            }
            return;
        };
        // An NDI feed shows only while NDI is on.
        if matches!(feed, Feed::Ndi(_)) && !opal_media::ndi::is_on() {
            self.preview_picture.fail();
            state.preview_stopped = Some(item);
            return;
        }
        // Shown as the outputs would show it: placed on a screen-shaped
        // picture, with its colour around it.
        self.preview_picture.set_placement(placement);
        self.preview_picture.set_backdrop(backdrop);
        let picture = video.then(|| self.preview_picture.clone());
        let started = match (&feed, picture) {
            // Held at its first picture: the operator plays it, or it
            // plays once it goes live.
            (Feed::File(path), picture) => VideoSource::preview_file(
                picture,
                path,
                &Playback {
                    paused: true,
                    ..playback
                },
            ),
            (Feed::Camera(name), Some(picture)) => VideoSource::preview_camera(picture, name),
            (Feed::Stream(url), Some(picture)) => VideoSource::preview_stream(&picture, url),
            (Feed::Ndi(name), Some(picture)) => VideoSource::preview_ndi(&picture, name),
            (_, None) => return,
        };
        match started {
            Ok(player) => {
                state.previewing = Some(Previewing {
                    item,
                    slide,
                    player,
                    extras,
                });
            }
            Err(error) => {
                eprintln!("[opal-output] {error}");
                // The other slides' can still play.
                if slide.is_none() {
                    state.preview_stopped = Some(item);
                }
            }
        }
    }

    /// Controls the video or sound in Preview. Play and start again start
    /// one that stopped when it went live.
    fn control_preview(&self, action: api::MediaAction, seconds: Option<f64>, volume: Option<f64>) {
        let mut state = self.lock();
        if let Some(previewing) = &state.previewing {
            control(&previewing.player, action, seconds, volume);
            // The slide's other sounds play, pause and start again with
            // it; where it is, how loud and whether it loops are its own.
            let shared = matches!(
                action,
                api::MediaAction::Play
                    | api::MediaAction::Pause
                    | api::MediaAction::Restart
                    | api::MediaAction::Stop
            );
            if shared {
                for extra in &previewing.extras {
                    control(extra, action, None, None);
                }
            }
        } else if matches!(action, api::MediaAction::Play | api::MediaAction::Restart) {
            state.preview_stopped = None;
            self.start_preview(&mut state);
        }
    }

    /// Stops what plays in Preview when it is `live`, which has just gone
    /// live.
    fn stop_preview_of(&self, state: &mut LinkState, live: &Arc<ItemSlides>) {
        let Some(previewing) = state
            .previewing
            .take_if(|p| p.item.info.path == live.info.path)
        else {
            return;
        };
        if previewing.slide.is_some() {
            // A slide's is ready again when a slide is next chosen.
            self.preview_picture.clear();
        } else {
            state.preview_stopped = Some(previewing.item.clone());
        }
    }

    /// Starts the live item's video or sound when it changes (stopping the
    /// last), and puts its pictures behind the slides on audience outputs.
    /// Stage displays keep theirs clear.
    fn sync_playback(&self, state: &mut LinkState) {
        let current = state.item.as_ref().and_then(|item| item.borrow().clone());
        // Going live from Preview stops it playing there.
        let went_live = match (&current, &state.last_live) {
            (Some(now), Some(before)) => !Arc::ptr_eq(now, before),
            (Some(_), None) => true,
            (None, _) => false,
        };
        state.last_live.clone_from(&current);
        if went_live && let Some(now) = &current {
            self.stop_preview_of(state, now);
        }
        // A song's track stops when another item goes live.
        if state
            .track
            .as_ref()
            .is_some_and(|(song, _)| !current.as_ref().is_some_and(|c| Arc::ptr_eq(c, song)))
        {
            state.track = None;
        }
        let device = state.sound_output.clone();
        // In a loop, what the live slide's item plays.
        let at = state.live.at.as_ref().map(|(index, _)| *index);
        let playing_item = current.as_ref().map(|item| {
            at.and_then(|index| item.member_at(index))
                .unwrap_or(item)
                .clone()
        });
        let ndi_on = opal_media::ndi::is_on();
        let wanted = playing_item
            .as_ref()
            .and_then(|item| playback_of(item, device.as_ref()))
            // Or the video or sound on a presentation's slide, unless the
            // outputs are blanked.
            .or_else(|| {
                let item = current.as_ref().filter(|_| state.live.blank.is_none())?;
                slide_playback(item, at?, state.live.build, device.as_ref(), media_slide)
            })
            // An NDI feed plays only while NDI is on.
            .filter(|(_, feed, ..)| ndi_on || !matches!(feed, Feed::Ndi(_)));
        sync_beneath(state, current.as_ref(), at, wanted.as_ref());
        sync_extras(state, current.as_ref(), at);
        let videos = slide_videos_beneath(wanted.as_ref(), state.live.build, device.as_ref());
        sync_videos_beneath(state, self.system.gpu(), wanted.as_ref(), videos);
        let unchanged = match (&state.playing, &wanted) {
            (Some(playing), Some((source, ..))) => playing.source.same(source),
            (None, None) => true,
            _ => false,
        };
        follow_clicks(state.playing.as_mut(), wanted.as_ref());
        if !unchanged {
            // Dropping the player stops it.
            state.playing = None;
            if let Some((source, feed, playback, video)) = wanted {
                let frames = video.then(|| {
                    let frames = VideoFrames::new(self.system.gpu());
                    if let Source::Item(item) = &source
                        && let Some(placement) = placement_of(item)
                    {
                        frames.set_placement(placement);
                    }
                    if let Source::Background(..) | Source::BackgroundFeed(_) = &source
                        && let Some(content) =
                            playing_item.as_ref().and_then(|item| theme_content(item))
                    {
                        // A theme's video fills the screen as the theme
                        // says.
                        frames.set_placement(opal_render::background_video_placement(&content));
                    }
                    Arc::new(frames)
                });
                let (behind, hole) = slide_video(&source, frames.as_deref());
                match feed.start(frames.clone(), &playback) {
                    Ok(player) => {
                        state.playing = Some(Playing {
                            source,
                            frames,
                            player,
                            behind,
                            hole,
                            clicks_paused: playback.paused,
                        });
                    }
                    Err(error) => say_once(&error),
                }
            }
        }
        // The live slide's animations play around its own video.
        state.live.windowed = state.playing.as_ref().and_then(|playing| {
            let own = playing.frames.is_some()
                && matches!(&playing.source, Source::Slide(_, index, _) if Some(*index) == at);
            playing.hole.filter(|_| own)
        });
        self.put_videos(state, current.as_ref());
    }

    /// Puts the live video behind the slides of the outputs that show
    /// it, with the slide's other videos beneath it.
    fn put_videos(&self, state: &LinkState, current: Option<&Arc<ItemSlides>>) {
        let playing = state.playing.as_ref();
        let frames = playing.and_then(|p| p.frames.clone());
        let background = playing.is_some_and(|p| {
            matches!(p.source, Source::Background(..) | Source::BackgroundFeed(_))
        });
        // A stage display shows the video on a presentation's slide where
        // it draws the slide: not in a loop.
        let on_whole_slide = playing.is_some_and(|p| drawn_on_stage(&p.source));
        for (output, (window, _)) in &state.windows {
            let look = current.and_then(|item| item.outputs.get(output));
            let on_stage = look.is_some_and(|look| look.stage) && !on_whole_slide;
            // A theme's video belongs to outputs that use that theme.
            let own_theme = look.is_some_and(|look| look.theme.is_some());
            let keyed = look.is_some_and(|look| look.keying.is_some());
            let shown = if on_stage || keyed || (background && own_theme) {
                None
            } else {
                frames.clone()
            };
            // A slide's other videos play beneath it wherever it shows.
            let beneath = shown.as_ref().map_or_else(Vec::new, |_| {
                let also = state.also.iter();
                also.filter_map(|playing| playing.frames.clone()).collect()
            });
            let _ = self.system.set_video(*window, shown);
            let _ = self.system.set_videos_beneath(*window, beneath);
        }
    }

    fn show(&self, ticked: bool) {
        let mut state = self.lock();
        if !ticked {
            self.sync_playback(&mut state);
        }
        // Only the showing a build asked for is a build's.
        let built = !ticked && std::mem::take(&mut state.live.built);
        // Another item has gone live since the last showing: it comes in
        // with the transition between items.
        let started = state
            .item
            .as_ref()
            .and_then(|item| item.borrow().as_ref().map(|current| current.started));
        let entering = !ticked && started.is_some() && started != state.shown_started;
        // Blanking, clearing to the theme or showing the logo, and coming
        // back from any of them, change the whole picture as a new item
        // does, so they use the same transition.
        let blanking = !ticked && blank_changes(state.shown_blank, state.live.blank);
        // Black (or the desktop) was showing: what comes next comes out of
        // black, never out of the slide that was hidden under it.
        let from_black = blanking && covered_in_black(state.shown_blank);
        if !ticked {
            state.shown_started = started;
            state.shown_blank = state.live.blank;
        }
        let Some(item) = &state.item else { return };
        for (output, (window, _)) in &state.windows {
            // A still covering the app stays as it is until it comes off.
            if state.stills.contains_key(output) {
                continue;
            }
            // Only audience outputs keep the pointer off their screen.
            let for_stage = *output == api::OutputId::stage()
                || item
                    .borrow()
                    .as_ref()
                    .and_then(|item| item.outputs.get(output))
                    .is_some_and(|look| look.stage);
            self.system.set_audience(*window, !for_stage);
            // A presentation shown in its own app needs the screen; the
            // stage display carries on.
            // A presentation in its own app, or the desktop when blanked to
            // it, needs the screen; the stage display carries on.
            let step_aside = {
                let current = item.borrow();
                let current = current.as_ref();
                let on_stage = current
                    .and_then(|item| item.outputs.get(output))
                    .is_some_and(|look| look.stage);
                steps_aside(
                    on_stage,
                    current.is_some_and(|item| item.info.shown_in.is_some()),
                    state.live.blank,
                )
            };
            self.system.set_hidden(*window, step_aside);
            // A web page covers audience outputs; blanking hides it.
            let page = {
                let current = item.borrow();
                let current = current.as_ref();
                let on_stage = current
                    .and_then(|item| item.outputs.get(output))
                    .is_some_and(|look| look.stage);
                current.and_then(web_page).filter(|_| !on_stage)
            };
            self.system
                .show_web(*window, page, state.live.blank.is_none());
            let mut shown = self
                .decks
                .shown(output, &state.live, item, state.logo.as_ref());
            if let Some(playing) = &state.playing {
                let safe = item
                    .borrow()
                    .as_ref()
                    .and_then(|item| item.outputs.get(output))
                    .map_or(SafeArea::NONE, |look| safe_area(&look.safe_area));
                playing.show_through(&mut shown.slide, safe);
            }
            if ticked {
                let _ = self.system.replace_slide(*window, shown.slide);
            } else {
                // A new item, and a blank going on or off, come in with
                // the transition between items (the entry's own, else
                // this computer's default); a slide with the entry's own
                // transition, else the theme's.
                let at = state.live.at.as_ref().map(|(index, _)| *index);
                // A build comes in at once, and so does a slide that
                // draws its own way in.
                let cut = (built || state.live.morph.is_some()) && !entering && !blanking;
                let chosen = chosen_transition(item, at, entering || blanking, cut);
                if let Some(transition) = chosen.or_else(|| own_transition(shown.slide.as_deref()))
                {
                    let _ = self.system.set_transition(*window, transition);
                }
                if from_black {
                    let _ = self.system.replace_slide(*window, None);
                }
                let _ = self.system.show_shared_slide(*window, shown.slide);
            }
            let key = item
                .borrow()
                .as_ref()
                .and_then(|item| item.outputs.get(output))
                .is_some_and(|look| look.keying == Some(api::Keying::Key));
            let _ = self.system.set_key(*window, key);
            let _ = self.system.blank(*window, shown.black);
            let _ = self.system.show_overlay(*window, shown.overlay);
        }
    }
}

/// Whether the outputs show black over the live slide when blanked this
/// way, so the slide is still there underneath.
fn covered_in_black(blank: Option<api::BlankMode>) -> bool {
    matches!(blank, Some(api::BlankMode::Black | api::BlankMode::Desktop))
}

/// Whether going from one way of blanking to another (`None`: not
/// blanked) changes the whole picture, and so uses the transition between
/// items: black, the theme's background and the logo going on, coming off
/// or replacing each other.
fn blank_changes(before: Option<api::BlankMode>, now: Option<api::BlankMode>) -> bool {
    before != now
}

/// Whether an audience window steps aside: for the desktop, or for a
/// presentation shown in its own app while nothing blanks it. Blanked to
/// black, the theme or the logo, the window stays in front so the
/// audience sees the blank rather than the presentation. A stage display
/// never steps aside.
fn steps_aside(on_stage: bool, in_own_app: bool, blank: Option<api::BlankMode>) -> bool {
    !on_stage
        && match blank {
            Some(api::BlankMode::Desktop) => true,
            Some(_) => false,
            None => in_own_app,
        }
}

#[cfg(test)]
mod media_slide_tests {
    use opal_pptx_draw::SlideMedia;

    use super::{Media, Played, Which};

    fn media(video: bool, slides: usize) -> SlideMedia {
        on_click(video, slides, 0)
    }

    #[test]
    fn a_click_that_stops_it_ends_its_playing() {
        // A video started on the first click and stopped on the third.
        let stopped = SlideMedia {
            stop: Some(3),
            ..on_click(true, 1, 1)
        };
        let deck = [Some(stopped)];
        let playing: Vec<Option<usize>> =
            (0..5).map(|build| media_slide(&deck, 0, build)).collect();
        assert_eq!(playing, [None, Some(0), Some(0), None, None]);
        // A sound a click stops doesn't carry on to the next slide.
        let sound = SlideMedia {
            stop: Some(1),
            ..on_click(false, 3, 0)
        };
        let deck = [Some(sound), None];
        assert_eq!(media_slide(&deck, 0, 0), Some(0));
        assert_eq!(media_slide(&deck, 0, 1), None);
        assert_eq!(media_slide(&deck, 1, 0), None);
    }

    #[test]
    fn preview_plays_only_the_chosen_slides_own() {
        // A sound for three slides, then a video that waits for a click.
        let main = [Some(media(false, 3)), Some(on_click(true, 1, 1)), None];
        let media = Media {
            main: &main,
            sounds: &[],
            others: &[],
        };
        assert_eq!(super::own_media(media, 0, 0), Some((0, Which::Main)));
        // Whichever click starts it, and not the sound carried on.
        assert_eq!(super::own_media(media, 1, 0), Some((1, Which::Main)));
        assert_eq!(super::own_media(media, 2, 0), None);
        assert_eq!(super::own_media(media, 9, 0), None);
    }

    /// What plays for a slide of `deck`, none of whose videos has a
    /// sound beside it.
    fn media_slide(deck: &[Option<SlideMedia>], index: usize, build: usize) -> Option<usize> {
        let media = Media {
            main: deck,
            sounds: &[],
            others: &[],
        };
        super::media_slide(media, index, build).map(|(at, _)| at)
    }

    fn sound_beneath(deck: &[Option<SlideMedia>], index: usize, build: usize) -> Option<usize> {
        let media = Media {
            main: deck,
            sounds: &[],
            others: &[],
        };
        super::sound_beneath(media, index, build).map(|(at, _)| at)
    }

    #[test]
    fn a_second_video_takes_over_on_its_click() {
        // A sound from the start, a video on the first click and another
        // on the second.
        let main = [Some(on_click(true, 1, 1))];
        let sounds = [Some(media(false, 1))];
        let others = [vec![media(false, 1), on_click(true, 1, 2)]];
        let media = Media {
            main: &main,
            sounds: &sounds,
            others: &others,
        };
        let plays = |build| super::media_slide(media, 0, build);
        assert_eq!(plays(0), Some((0, Which::Beside)));
        assert_eq!(plays(1), Some((0, Which::Main)));
        assert_eq!(plays(2), Some((0, Which::Other(1))));
        // The sound beside the first video carries on beneath the second.
        assert_eq!(super::sound_beneath(media, 0, 2), Some((0, Which::Beside)));
        // The first video plays on beneath the second, in its own place.
        assert_eq!(super::videos_beneath(media, 0, 1), []);
        assert_eq!(super::videos_beneath(media, 0, 2), [Which::Main]);
        // Before any video plays there is none beneath.
        assert_eq!(super::videos_beneath(media, 0, 0), []);
    }

    #[test]
    fn other_sounds_carry_on_until_a_slide_with_a_sound_of_its_own() {
        // The first slide plays a sound, and has a second for three
        // slides on its first click and a third a click stops; the last
        // slide has a sound of its own.
        let stopped = SlideMedia {
            stop: Some(1),
            ..media(false, 4)
        };
        let main = [Some(media(false, 1)), None, None, Some(media(false, 1))];
        let others = [
            vec![on_click(false, 3, 1), stopped, media(true, 4)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ];
        let all = Media {
            main: &main,
            sounds: &[None, None, None, None],
            others: &others,
        };
        // On its own slide each waits for its click, and stops on its stop.
        assert_eq!(super::extras_at(all, 0, 0), [(0, 1)]);
        assert_eq!(super::extras_at(all, 0, 1), [(0, 0)]);
        // The one that lasts plays on, for as many slides as the file says.
        assert_eq!(super::extras_at(all, 1, 0), [(0, 0)]);
        assert_eq!(super::extras_at(all, 2, 0), [(0, 0)]);
        assert_eq!(super::extras_at(all, 3, 0), []);
        // A slide with a sound of its own ends it sooner.
        let main = [Some(media(false, 1)), Some(media(false, 1)), None, None];
        let all = Media { main: &main, ..all };
        assert_eq!(super::extras_at(all, 1, 0), []);
        assert_eq!(super::extras_at(all, 2, 0), []);
    }

    #[test]
    fn a_video_beside_a_sound_plays_over_it() {
        // The slide plays a sound, and has a video on its first click.
        let main = [Some(media(false, 1))];
        let others = [vec![on_click(true, 1, 1)]];
        let media = Media {
            main: &main,
            sounds: &[None],
            others: &others,
        };
        assert_eq!(super::media_slide(media, 0, 0), Some((0, Which::Main)));
        assert_eq!(super::sound_beneath(media, 0, 0), None);
        // On the click the video plays, and the sound carries on beneath.
        assert_eq!(super::media_slide(media, 0, 1), Some((0, Which::Other(0))));
        assert_eq!(super::sound_beneath(media, 0, 1), Some((0, Which::Main)));
    }

    #[test]
    fn a_sound_beside_a_video_plays_with_it() {
        // A video on the first click with a sound from the start, which
        // lasts for two slides.
        let main = [Some(on_click(true, 1, 1)), None, None];
        let sounds = [Some(media(false, 2)), None, None];
        let media = Media {
            main: &main,
            sounds: &sounds,
            others: &[],
        };
        let plays = |index, build| -> (Option<Played>, Option<Played>) {
            (
                super::media_slide(media, index, build),
                super::sound_beneath(media, index, build),
            )
        };
        // Before the video's click the sound is all that plays.
        assert_eq!(plays(0, 0), (Some((0, Which::Beside)), None));
        // Then the video plays, with the sound beneath it.
        assert_eq!(
            plays(0, 1),
            (Some((0, Which::Main)), Some((0, Which::Beside)))
        );
        // The sound carries on to the next slide, and ends after it.
        assert_eq!(plays(1, 0), (Some((0, Which::Beside)), None));
        assert_eq!(plays(2, 0), (None, None));
    }

    fn on_click(video: bool, slides: usize, click: usize) -> SlideMedia {
        SlideMedia {
            part: "ppt/media/media1.mp3".into(),
            link: None,
            slides,
            video,
            place: [0.0; 4],
            trim: (0.0, 0.0),
            looped: false,
            volume: 1.0,
            click,
            pauses: Vec::new(),
            stop: None,
            shape: 0,
            playing: None,
            playing_builds: Vec::new(),
        }
    }

    #[test]
    fn a_slides_clicks_pause_its_video_and_carry_on_with_it() {
        // Started on the first click, paused on the third, carrying on
        // from the fourth.
        let clicks = [3, 4];
        let paused: Vec<bool> = (0..6)
            .map(|build| super::paused_by_clicks(&clicks, build))
            .collect();
        assert_eq!(paused, [false, false, false, true, false, false]);
        // Every click played, as when a slide is shown as it ends up.
        assert!(super::paused_by_clicks(&[2], usize::MAX));
        assert!(!super::paused_by_clicks(&[], 9));
    }

    #[test]
    fn a_sound_carries_on_for_its_slides_until_another_starts() {
        // A sound for three slides with a video on the second, a gap, a
        // video, then a sound for four that another sound cuts short.
        let deck = [
            Some(media(false, 3)),
            Some(media(true, 1)),
            None,
            None,
            Some(media(true, 1)),
            None,
            Some(media(false, 4)),
            Some(media(false, 1)),
            None,
        ];
        let playing: Vec<Option<usize>> = (0..10).map(|at| media_slide(&deck, at, 0)).collect();
        assert_eq!(
            playing,
            [
                Some(0),
                // A slide's own video plays, and the sound picks up after.
                Some(1),
                Some(0),
                None,
                Some(4),
                // A video stops with its slide.
                None,
                Some(6),
                Some(7),
                // The longer sound gave way, and does not come back.
                None,
                None,
            ]
        );
        // The sound carries on beneath the video on the second slide; no
        // sound lasts as far as the other video.
        let beneath: Vec<Option<usize>> = (0..10).map(|at| sound_beneath(&deck, at, 0)).collect();
        assert_eq!(beneath[1], Some(0));
        assert_eq!(beneath.iter().flatten().count(), 1);
    }

    #[test]
    fn a_video_that_waits_for_a_click_starts_on_it() {
        let deck = [Some(media(false, 2)), Some(on_click(true, 1, 2))];
        // Until its click, the sound before it is all that plays.
        assert_eq!(media_slide(&deck, 1, 1), Some(0));
        assert_eq!(sound_beneath(&deck, 1, 1), None);
        // From then on the video plays, with the sound beneath it.
        assert_eq!(media_slide(&deck, 1, 2), Some(1));
        assert_eq!(sound_beneath(&deck, 1, 2), Some(0));
    }
}

#[cfg(test)]
mod live_tests {
    use super::Live;

    #[test]
    fn a_click_plays_forwards_and_going_back_one_plays_it_backwards() {
        let text = "Words".to_owned();
        let mut live = Live {
            blank: None,
            alert: None,
            alert_since: None,
            at: None,
            build: 0,
            built: false,
            playing: None,
            backwards: false,
            windowed: None,
            morph: None,
        };
        let playing = |live: &Live| (live.playing.map(|(step, _)| step), live.backwards);
        // A slide coming up plays what starts with it.
        live.slide_changed(Some(2), Some(&text), 0, true);
        assert_eq!(playing(&live), (Some(0), false));
        // Each click plays its own step.
        live.slide_changed(Some(2), Some(&text), 1, true);
        live.slide_changed(Some(2), Some(&text), 2, true);
        assert_eq!(playing(&live), (Some(2), false));
        // Back one click, the second click plays backwards.
        live.slide_changed(Some(2), Some(&text), 1, true);
        assert_eq!(playing(&live), (Some(2), true));
        assert!(live.built);
        // Forwards again, it plays forwards.
        live.slide_changed(Some(2), Some(&text), 2, true);
        assert_eq!(playing(&live), (Some(2), false));
        // Back to the start in one go shows at once.
        live.slide_changed(Some(2), Some(&text), 0, true);
        assert_eq!(playing(&live), (None, false));
        // Where the outputs don't move, nothing plays either way.
        live.slide_changed(Some(2), Some(&text), 1, false);
        live.slide_changed(Some(2), Some(&text), 0, false);
        assert_eq!(playing(&live), (None, false));
        // Another slide, come to with its clicks played, plays nothing.
        live.slide_changed(Some(1), Some(&text), 3, true);
        assert_eq!(playing(&live), (None, false));
    }
}

#[cfg(test)]
mod steps_aside_tests {
    use opal_api::BlankMode;

    use super::steps_aside;

    #[test]
    fn a_blank_covers_a_presentation_in_its_own_app() {
        // Showing the presentation: the window steps aside.
        assert!(steps_aside(false, true, None));
        // Blanked: the window comes back over it with the blank.
        for mode in [BlankMode::Black, BlankMode::Background, BlankMode::Logo] {
            assert!(!steps_aside(false, true, Some(mode)), "{mode:?}");
        }
        // The desktop steps aside for anything; the stage never does.
        assert!(steps_aside(false, false, Some(BlankMode::Desktop)));
        assert!(steps_aside(false, true, Some(BlankMode::Desktop)));
        assert!(!steps_aside(true, true, None));
        assert!(!steps_aside(false, false, None));
    }

    #[test]
    fn a_blank_going_on_or_off_uses_the_transition_between_items() {
        use super::blank_changes;
        for mode in [BlankMode::Black, BlankMode::Background, BlankMode::Logo] {
            assert!(blank_changes(None, Some(mode)), "{mode:?} on");
            assert!(blank_changes(Some(mode), None), "{mode:?} off");
            assert!(!blank_changes(Some(mode), Some(mode)), "{mode:?} kept");
        }
        assert!(blank_changes(Some(BlankMode::Black), Some(BlankMode::Logo)));
        // From black, the next picture comes out of black, not out of the
        // slide hidden under it.
        assert!(super::covered_in_black(Some(BlankMode::Black)));
        assert!(!super::covered_in_black(Some(BlankMode::Logo)));
        assert!(!super::covered_in_black(None));
        // A slide change while nothing is blanked keeps its own transition.
        assert!(!blank_changes(None, None));
    }
}

/// The live item's player, or its song's track's: whichever
/// `live.control_media` controls.
impl OutputLink {
    /// The live loop's video, when it has played to its end: the slide it
    /// shows on, and which showing of it (the core starts a new one each
    /// time its slide shows).
    fn ended_loop_video(&self) -> Option<(usize, usize)> {
        let state = self.lock();
        let current = state.item.as_ref()?.borrow().clone()?;
        current.looping.as_ref()?;
        let (index, _) = state.live.at.as_ref()?;
        let playing = state.playing.as_ref()?;
        let Source::Item(member) = &playing.source else {
            return None;
        };
        if !current
            .member_at(*index)
            .is_some_and(|shown| Arc::ptr_eq(shown, member))
        {
            return None;
        }
        let progress = playing.player.progress()?;
        if progress.paused || progress.looped {
            return None;
        }
        let duration = progress.duration?;
        (progress.seconds >= duration - 0.2).then(|| (*index, Arc::as_ptr(member).addr()))
    }
}

fn live_player(state: &LinkState) -> Option<&VideoSource> {
    state.track.as_ref().map(|(_, player)| player).or_else(|| {
        state
            .playing
            .as_ref()
            .filter(|playing| matches!(playing.source, Source::Item(_)))
            .map(|playing| &playing.player)
    })
}

impl OutputLink {
    /// Puts a still of each screen an audience output has stepped aside on
    /// over that screen, and answers once they are showing. `false` when
    /// there is none to cover, or the screen may not be recorded.
    #[cfg(target_os = "macos")]
    async fn cover(&self) -> bool {
        let (windows, item) = {
            let state = self.lock();
            let windows: Vec<(api::OutputId, OutputId)> = state
                .windows
                .iter()
                .map(|(output, (window, _))| (output.clone(), *window))
                .collect();
            let item = state.item.as_ref().and_then(|item| item.borrow().clone());
            (windows, item)
        };
        let Some(item) = item else { return false };
        let system = self.system.clone();
        // The screens are captured, and the stills drawn, off the runtime.
        let stills = tokio::task::spawn_blocking(move || {
            let mut stills = Vec::new();
            for (output, window) in windows {
                let Ok(Some(rect)) = system.aside_rect(window).recv_timeout(SHOT_TIMEOUT) else {
                    continue;
                };
                if !crate::macos::may_record_screen() {
                    return Vec::new();
                }
                let still = crate::macos::capture(rect)
                    .ok()
                    .and_then(|png| still_slide(&item, png));
                let Some(still) = still else { continue };
                // Drawn while the window is still out of sight: asking for
                // a copy of the frame waits for it.
                let _ = system.replace_slide(window, Some(Arc::clone(&still)));
                if let Ok(drawn) = system.request_screenshot(window) {
                    let _ = drawn.recv_timeout(SHOT_TIMEOUT);
                }
                stills.push((output, window, still));
            }
            // Then every window comes forward together.
            // A window that comes forward shows whatever it last had on
            // the screen (an earlier still) until its next frame arrives,
            // so each comes forward unseen, draws its still there, and
            // only then is seen.
            for (_, window, _) in &stills {
                system.set_alpha(*window, 0.0);
                system.set_hidden(*window, false);
            }
            if !stills.is_empty() {
                for (_, window, _) in &stills {
                    if let Ok(drawn) = system.request_screenshot(*window) {
                        let _ = drawn.recv_timeout(SHOT_TIMEOUT);
                    }
                }
                let _ = system.after_event_loop().recv_timeout(SHOT_TIMEOUT);
                std::thread::sleep(STILL_ON_SCREEN);
                // Then every window is seen together.
                for (_, window, _) in &stills {
                    system.set_alpha(*window, STILL_ALPHA);
                }
                let _ = system.after_event_loop().recv_timeout(SHOT_TIMEOUT);
                // And the system puts them on the screens.
                std::thread::sleep(STILL_ON_SCREEN);
            }
            stills
        })
        .await
        .unwrap_or_default();
        let covered = !stills.is_empty();
        let mut state = self.lock();
        for (output, _, still) in stills {
            state.stills.insert(output, still);
        }
        covered
    }

    /// Nothing steps aside for a show on other systems: nothing to cover.
    #[cfg(not(target_os = "macos"))]
    #[allow(
        clippy::unused_self,
        reason = "called as the macOS version, which waits, is"
    )]
    fn cover(&self) -> std::future::Ready<bool> {
        std::future::ready(false)
    }

    /// Takes the stills off: the windows step aside again, and show what
    /// is live.
    fn uncover(&self) {
        let (stills, windows) = {
            let mut state = self.lock();
            let stills = std::mem::take(&mut state.stills);
            let windows: Vec<OutputId> = stills
                .keys()
                .filter_map(|output| state.windows.get(output).map(|(window, _)| *window))
                .collect();
            (stills, windows)
        };
        if !stills.is_empty() {
            self.show(true);
            for window in windows {
                self.system.set_alpha(window, 1.0);
            }
        }
    }
}

/// How solid a still is: one part in 255 short of solid, too little to see.
///
/// macOS takes a window under a solid one to be out of sight, and an app
/// whose window is out of sight may stop drawing it: a slide show under a
/// solid still comes back showing the slide it had before the still went
/// up. Under a window that is not quite solid it goes on drawing.
#[cfg(target_os = "macos")]
const STILL_ALPHA: f64 = 254.0 / 255.0;

/// How long the system is given to put a window that has come forward on
/// its screen: a few frames.
#[cfg(target_os = "macos")]
const STILL_ON_SCREEN: Duration = Duration::from_millis(60);

impl OutputPort for OutputLink {
    fn cover_show(&self, covered: bool) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            if covered {
                self.cover().await
            } else {
                self.uncover();
                false
            }
        })
    }

    fn live_media(&self) -> Option<api::MediaProgress> {
        live_player(&self.lock()).and_then(progress_of).or_else(|| {
            // A video on a web page shown live.
            self.system
                .page_progress()
                .map(|progress| api::MediaProgress {
                    seconds: progress.seconds,
                    duration: progress.duration,
                    volume: progress.volume,
                    paused: progress.paused,
                    looped: progress.looped,
                })
        })
    }

    fn preview_media(&self) -> Option<api::MediaProgress> {
        self.lock()
            .previewing
            .as_ref()
            .and_then(|previewing| progress_of(&previewing.player))
    }

    fn ndi_sources(&self) -> Vec<String> {
        let mut state = self.lock();
        let old = state
            .ndi_sources
            .as_ref()
            .is_none_or(|(when, _)| when.elapsed() >= SOUND_OUTPUTS_FRESH);
        if old && !state.listing_ndi {
            state.listing_ndi = true;
            let shared = self.state.clone();
            let _ = std::thread::Builder::new()
                .name("opal-output ndi".into())
                .spawn(move || {
                    let names = opal_media::ndi_sources();
                    let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    state.ndi_sources = Some((std::time::Instant::now(), names));
                    state.listing_ndi = false;
                });
        }
        state
            .ndi_sources
            .as_ref()
            .map_or_else(Vec::new, |(_, names)| names.clone())
    }

    fn ndi_status(&self) -> api::NdiStatus {
        let runtime = opal_media::ndi::runtime_version();
        // GStreamer's NDI plugin can only load with the runtime.
        let ready = runtime.is_some() && opal_media::ndi::ready();
        let state = self.lock();
        let mut sending: Vec<api::OutputId> = state
            .ndi_streams
            .keys()
            .filter(|output| {
                state.windows.get(*output).is_some_and(|(window, _)| {
                    matches!(self.system.status(*window), Some(OutputStatus::Open { .. }))
                })
            })
            .cloned()
            .collect();
        sending.sort();
        api::NdiStatus {
            runtime,
            ready,
            sending,
        }
    }

    fn audience_frame(&self) -> BoxFuture<'_, Option<api::ScreenArea>> {
        let window = self
            .lock()
            .windows
            .get(&api::OutputId::main())
            .map(|(window, _)| *window);
        let system = self.system.clone();
        Box::pin(async move {
            let window = window?;
            let answer = system.window_frame(window);
            let (x, y, width, height) =
                tokio::task::spawn_blocking(move || answer.recv_timeout(MONITOR_TIMEOUT))
                    .await
                    .ok()?
                    .ok()??;
            Some(api::ScreenArea {
                x: f64::from(x),
                y: f64::from(y),
                width: f64::from(width),
                height: f64::from(height),
            })
        })
    }

    fn screenshot(
        &self,
        output: Option<api::OutputId>,
    ) -> BoxFuture<'_, Result<Screenshot, ApiError>> {
        let output = output.unwrap_or_else(api::OutputId::main);
        let window = {
            let state = self.lock();
            if state.windows.is_empty() {
                return Box::pin(async { Err(ApiError::OutputUnavailable) });
            }
            state.windows.get(&output).map(|(window, _)| *window)
        };
        let Some(window) = window else {
            return Box::pin(async move { Err(ApiError::OutputNotFound { output }) });
        };
        let system = self.system.clone();
        Box::pin(async move {
            let answer = system
                .request_screenshot(window)
                .map_err(|error| api_error(&error, &output))?;
            let image = tokio::task::spawn_blocking(move || answer.recv_timeout(SHOT_TIMEOUT))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the screenshot task failed: {error}"),
                })?
                .map_err(|error| match error {
                    std::sync::mpsc::RecvTimeoutError::Timeout => ApiError::OutputTimedOut,
                    std::sync::mpsc::RecvTimeoutError::Disconnected => ApiError::OutputUnavailable,
                })?
                .map_err(|error| api_error(&error, &output))?;
            screenshot(output, &image)
        })
    }

    fn report(&self) -> BoxFuture<'_, OutputReport> {
        let system = self.system.clone();
        let windows: Vec<(api::OutputId, OutputId)> = self
            .lock()
            .windows
            .iter()
            .map(|(output, (window, _))| (output.clone(), *window))
            .collect();
        // Asking the system for its sound outputs can be slow (or never
        // answer), so answer with the last list and refresh it behind.
        let sound_outputs = {
            let mut state = self.lock();
            let old = state
                .sound_outputs
                .as_ref()
                .is_none_or(|(when, _)| when.elapsed() >= SOUND_OUTPUTS_FRESH);
            if old && !state.listing_sound {
                state.listing_sound = true;
                let shared = self.state.clone();
                let _ = std::thread::Builder::new()
                    .name("opal-output sound outputs".into())
                    .spawn(move || {
                        let names = opal_media::sound_outputs();
                        let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        state.sound_outputs = Some((std::time::Instant::now(), names));
                        state.listing_sound = false;
                    });
            }
            state
                .sound_outputs
                .as_ref()
                .map_or_else(Vec::new, |(_, names)| names.clone())
        };
        let cameras = {
            let mut state = self.lock();
            let old = state
                .cameras
                .as_ref()
                .is_none_or(|(when, _)| when.elapsed() >= SOUND_OUTPUTS_FRESH);
            if old && !state.listing_cameras {
                state.listing_cameras = true;
                let shared = self.state.clone();
                let _ = std::thread::Builder::new()
                    .name("opal-output cameras".into())
                    .spawn(move || {
                        let names = opal_media::cameras();
                        let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        state.cameras = Some((std::time::Instant::now(), names));
                        state.listing_cameras = false;
                    });
            }
            state
                .cameras
                .as_ref()
                .map_or_else(Vec::new, |(_, names)| names.clone())
        };
        Box::pin(async move {
            let monitors = {
                let system = system.clone();
                tokio::task::spawn_blocking(move || system.monitors_now(MONITOR_TIMEOUT))
                    .await
                    .unwrap_or_default()
            };
            OutputReport {
                sound_outputs,
                cameras,
                monitors: monitors.iter().map(api_monitor).collect(),
                states: windows
                    .into_iter()
                    .map(|(output, window)| {
                        let state = system
                            .status(window)
                            .map_or(api::OutputState::Closed, |status| api_state(&status));
                        (output, state)
                    })
                    .collect(),
            }
        })
    }
}

fn api_error(error: &OutputError, output: &api::OutputId) -> ApiError {
    match error {
        OutputError::NoSuchOutput(_) => ApiError::OutputNotFound {
            output: output.clone(),
        },
        OutputError::Closed => ApiError::OutputUnavailable,
        OutputError::Timeout => ApiError::OutputTimedOut,
        OutputError::MonitorNotFound(monitor) => ApiError::MonitorNotFound { monitor: *monitor },
        OutputError::Window(_) | OutputError::Surface(_) | OutputError::Render(_) => {
            ApiError::Internal {
                problem: error.to_string(),
            }
        }
    }
}

fn screenshot(output: api::OutputId, image: &RgbaImage) -> Result<Screenshot, ApiError> {
    let png = image.to_png().map_err(|error| ApiError::Internal {
        problem: format!("the screenshot could not be encoded: {error}"),
    })?;
    Ok(Screenshot {
        output,
        width: image.width,
        height: image.height,
        png,
    })
}

/// Describes a monitor for the command bus.
#[must_use]
pub fn api_monitor(monitor: &MonitorInfo) -> api::Monitor {
    api::Monitor {
        index: monitor.index,
        name: monitor.name.clone(),
        width: monitor.size.0,
        height: monitor.size.1,
        x: monitor.position.0,
        y: monitor.position.1,
        refresh_hz: monitor.refresh_hz,
        primary: monitor.is_primary,
        arranged: Some(arranged(monitor)),
    }
}

/// Where `monitor` sits in the system's arrangement of screens. macOS
/// arranges screens in points and reports each screen's place in its own
/// pixels, so a Retina screen's pixels would reach into its neighbour:
/// points keep them apart. Elsewhere the desktop is one space of pixels.
fn arranged(monitor: &MonitorInfo) -> api::ScreenArea {
    let scale = if cfg!(target_os = "macos") && monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };
    api::ScreenArea {
        x: f64::from(monitor.position.0) / scale,
        y: f64::from(monitor.position.1) / scale,
        width: f64::from(monitor.size.0) / scale,
        height: f64::from(monitor.size.1) / scale,
    }
}

fn api_state(status: &OutputStatus) -> api::OutputState {
    match status {
        OutputStatus::Opening => api::OutputState::Opening,
        OutputStatus::Open { size } => api::OutputState::Open {
            width: size.0,
            height: size.1,
        },
        OutputStatus::MonitorLost => api::OutputState::MonitorLost,
        OutputStatus::Failed(error) => api::OutputState::Failed {
            problem: error.to_string(),
        },
        OutputStatus::Closed => api::OutputState::Closed,
    }
}

/// The main output without a window: it follows the core like a real output
/// and renders screenshots offscreen. For tests, scripted checks and
/// `opal-presenter --headless`.
///
/// Without a GPU it still follows the core, and screenshots fail with
/// `output_unavailable`.
///
/// Cheap to clone, like [`OutputLink`].
#[derive(Clone)]
pub struct HeadlessOutputs {
    inner: Arc<Headless>,
}

struct Headless {
    size: (u32, u32),
    live: Mutex<Live>,
    decks: Decks,
    /// The core's loaded item, once it runs.
    item: Mutex<Option<LiveItem>>,
    /// The church logo, once it runs.
    logo: Mutex<Option<LogoWatch>>,
    renderer: Mutex<Option<HeadlessRenderer>>,
}

impl std::fmt::Debug for HeadlessOutputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadlessOutputs")
            .field("size", &self.inner.size)
            .finish_non_exhaustive()
    }
}

impl HeadlessOutputs {
    /// A main output of `size` pixels. Sets up its own GPU device; if there
    /// is none, screenshots are unavailable.
    #[must_use]
    pub fn new(size: (u32, u32)) -> Self {
        let renderer = match HeadlessRenderer::new() {
            Ok(renderer) => Some(renderer),
            Err(error) => {
                eprintln!("[opal-output] headless screenshots are unavailable: {error}");
                None
            }
        };
        Self {
            inner: Arc::new(Headless {
                size,
                live: Mutex::default(),
                decks: Decks::default(),
                item: Mutex::default(),
                logo: Mutex::default(),
                renderer: Mutex::new(renderer),
            }),
        }
    }

    /// Whether screenshots can be taken (a GPU was found).
    #[must_use]
    pub fn can_render(&self) -> bool {
        self.inner
            .renderer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Follows the core until it stops.
    pub async fn run(self, core: CoreHandle) {
        let inner = &self.inner;
        *inner.item.lock().unwrap_or_else(PoisonError::into_inner) = Some(core.live_item());
        *inner.logo.lock().unwrap_or_else(PoisonError::into_inner) = Some(core.live_logo());
        follow(
            &core,
            |live, _| *inner.lock_live() = Live::from_state(live),
            |event| match event {
                Event::LiveSlideChanged { index, text, build } => {
                    inner
                        .lock_live()
                        .slide_changed(*index, text.as_ref(), *build, false);
                }
                Event::BlankChanged { blank } => inner.lock_live().blank = *blank,
                Event::AlertChanged { shown, .. } => {
                    let mut live = inner.lock_live();
                    if live.alert.as_ref().map(|a| a.number) != shown.as_ref().map(|a| a.number) {
                        live.alert_since = Some(std::time::Instant::now());
                    }
                    live.alert.clone_from(shown);
                }
                _ => {}
            },
        )
        .await;
    }
}

impl Headless {
    fn lock_live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn render(&self) -> Result<Screenshot, ApiError> {
        let live = self.lock_live().clone();
        let logo = self
            .logo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let shown = self
            .item
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|item| {
                self.decks
                    .shown(&api::OutputId::main(), &live, item, logo.as_ref())
            });
        let (slide, black, overlay) = shown.map_or((None, live.blank.is_some(), None), |shown| {
            (shown.slide, shown.black, shown.overlay)
        });
        // A theme's background video shows its frame at its start.
        let still = CAN_PLAY
            .then(|| {
                let item = self.item.lock().unwrap_or_else(PoisonError::into_inner);
                let item = item.as_ref()?.borrow();
                let item = item.as_ref()?;
                let video = theme_video(item)?;
                let path =
                    FolderAssets::new(item.theme.as_ref()?.root.as_ref()?).path(&video.asset)?;
                let content = theme_content(item)?;
                let (start, _) = opal_model::media::clip_part(video.start, video.end, None);
                Some((
                    path,
                    start,
                    opal_render::background_video_placement(&content),
                ))
            })
            .flatten()
            .and_then(|(path, start, placement)| {
                opal_media::video_frame(&path, start, Duration::from_secs(8))
                    .map(|frame| (frame, placement))
            });
        let mut renderer = self.renderer.lock().unwrap_or_else(PoisonError::into_inner);
        let renderer = renderer.as_mut().ok_or(ApiError::OutputUnavailable)?;
        let frames = still.map(|(frame, placement)| {
            let frames = opal_render::VideoFrames::new(renderer.gpu());
            frames.set_placement(placement);
            frames.upload_still(&frame);
            frames
        });
        let picture = Picture {
            black: if black { 1.0 } else { 0.0 },
            overlay_mix: if overlay.is_some() { 1.0 } else { 0.0 },
            overlay,
            overlay_age: live
                .alert_since
                .map_or(Duration::ZERO, |since| since.elapsed()),
            ..Picture::still(slide)
        };
        let image = renderer
            .render(&picture, frames.as_ref(), self.size.0, self.size.1)
            .map_err(|error| ApiError::Internal {
                problem: format!("the headless output could not render: {error}"),
            })?;
        screenshot(api::OutputId::main(), &image)
    }
}

impl OutputPort for HeadlessOutputs {
    fn screenshot(
        &self,
        output: Option<api::OutputId>,
    ) -> BoxFuture<'_, Result<Screenshot, ApiError>> {
        let this = self.inner.clone();
        Box::pin(async move {
            if let Some(output) = output.filter(|output| output.0 != api::OutputId::MAIN) {
                return Err(ApiError::OutputNotFound { output });
            }
            tokio::task::spawn_blocking(move || this.render())
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the screenshot task failed: {error}"),
                })?
        })
    }

    fn report(&self) -> BoxFuture<'_, OutputReport> {
        let (width, height) = self.inner.size;
        Box::pin(async move {
            OutputReport {
                monitors: Vec::new(),
                states: HashMap::from([(
                    api::OutputId::main(),
                    api::OutputState::Open { width, height },
                )]),
                sound_outputs: Vec::new(),
                cameras: Vec::new(),
            }
        })
    }
}

#[cfg(test)]
mod marked_block_tests {
    use super::{api, marked_block};

    #[test]
    fn notes_keep_their_marks_line_by_line() {
        let mark = |start, end| api::TextMark {
            start,
            end,
            ..api::TextMark::default()
        };
        // A mark that runs over a line break marks both lines.
        let block = marked_block(
            "Read slowly\n• Pause é here\n",
            &[
                api::TextMark {
                    bold: true,
                    ..mark(5, 13)
                },
                api::TextMark {
                    italic: true,
                    strike: true,
                    ..mark(20, 21)
                },
            ],
        );
        let lines: Vec<Vec<(&str, bool, bool, bool)>> = block
            .lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| {
                        (
                            span.text.as_str(),
                            span.style.bold == Some(true),
                            span.style.italic == Some(true),
                            span.style.strikethrough,
                        )
                    })
                    .collect()
            })
            .collect();
        assert_eq!(
            lines,
            [
                vec![
                    ("Read ", false, false, false),
                    ("slowly", true, false, false)
                ],
                vec![
                    ("•", true, false, false),
                    (" Pause ", false, false, false),
                    ("é", false, true, true),
                    (" here", false, false, false),
                ],
                vec![("", false, false, false)],
            ]
        );
    }
}
