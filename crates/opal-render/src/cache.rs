//! Drawn slides, cached per output size and shared by every render thread.

use std::sync::{Arc, Mutex, PoisonError};

use crate::filter::FilterChain;
use crate::renderer::{Layer, RenderError, SlideRenderer};
use crate::slide::Slide;

struct Entry {
    key: u64,
    slide: Arc<Slide>,
    filters: FilterChain,
    size: (u32, u32),
    layer: Arc<Layer>,
    /// The layer's size in memory, in bytes.
    bytes: u64,
    last_used: u64,
}

struct Entries {
    list: Vec<Entry>,
    clock: u64,
    /// The bytes held by every entry's layer.
    bytes: u64,
}

/// What an output's cache may hold: about twenty slides at 1080p, or six
/// at 4K (where it holds [`MIN_ENTRIES`] anyway).
pub const OUTPUT_BUDGET: u64 = 160 << 20;

/// How many drawn slides are kept however large they are: enough for a
/// transition (each side's slide, backdrop and footer).
const MIN_ENTRIES: usize = 6;

/// The memory a drawn layer of `width` × `height` takes.
fn layer_bytes((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

impl Entries {
    fn find(
        &mut self,
        slide: &Slide,
        filters: &FilterChain,
        key: u64,
        size: (u32, u32),
    ) -> Option<Arc<Layer>> {
        self.clock += 1;
        let clock = self.clock;
        let entry = self.list.iter_mut().find(|e| {
            e.key == key && e.size == size && *e.slide == *slide && e.filters == *filters
        })?;
        entry.last_used = clock;
        Some(entry.layer.clone())
    }
}

/// A cache of drawn slides keyed by the slide and the output size.
///
/// A slide is drawn once for each output size that shows it, then the
/// compositor reuses the texture every frame. Outputs of the same size share
/// one texture.
pub struct SlideCache {
    renderer: Mutex<SlideRenderer>,
    entries: Mutex<Entries>,
    budget: u64,
    /// Alerts' scrolling words, by slide and height, newest last.
    tickers: Mutex<Vec<Ticker>>,
}

/// Scrolling words: the slide, the height drawn at, and the drawing.
type Ticker = (Arc<Slide>, u32, Arc<Layer>);

/// How many alerts' scrolling words are kept drawn.
const TICKERS: usize = 4;

/// How wide text is laid out to measure one line of it, in pixels.
const MEASURE_WIDTH: u32 = 1_000_000;

impl SlideCache {
    /// Creates a cache that keeps drawn slides up to `budget` bytes of
    /// layers, dropping the least recently used first. A few slides are
    /// always kept, so a transition between large slides still draws each
    /// only once.
    #[must_use]
    pub fn new(renderer: SlideRenderer, budget: u64) -> Self {
        Self {
            renderer: Mutex::new(renderer),
            entries: Mutex::new(Entries {
                list: Vec::new(),
                clock: 0,
                bytes: 0,
            }),
            budget,
            tickers: Mutex::new(Vec::new()),
        }
    }

    /// Returns `slide` drawn at `width` × `height`, drawing it if needed.
    /// Returns `None` for an empty slide, which has nothing to draw.
    pub fn get(
        &self,
        slide: &Arc<Slide>,
        width: u32,
        height: u32,
    ) -> Result<Option<Arc<Layer>>, RenderError> {
        self.get_filtered(slide, width, height, &FilterChain::none())
    }

    /// Returns `slide` drawn at `width` × `height` with `filters` applied,
    /// drawing and filtering it only if this exact result is not cached:
    /// filters run once, never every frame.
    pub fn get_filtered(
        &self,
        slide: &Arc<Slide>,
        width: u32,
        height: u32,
        filters: &FilterChain,
    ) -> Result<Option<Arc<Layer>>, RenderError> {
        if slide.is_empty() {
            return Ok(None);
        }
        let key = slide.cache_key();
        let size = (width.max(1), height.max(1));
        if let Some(layer) = self.lock_entries().find(slide, filters, key, size) {
            return Ok(Some(layer));
        }
        // Draw outside the entries lock so other threads can still hit the
        // cache; check again once we hold the renderer, in case another
        // thread drew the same slide meanwhile.
        let mut renderer = self.renderer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(layer) = self.lock_entries().find(slide, filters, key, size) {
            return Ok(Some(layer));
        }
        let layer = Arc::new(renderer.render_filtered(slide, size.0, size.1, filters)?);
        drop(renderer);
        let bytes = layer_bytes(size);
        let mut entries = self.lock_entries();
        while entries.list.len() >= MIN_ENTRIES && entries.bytes + bytes > self.budget {
            let Some(oldest) = entries
                .list
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(i, _)| i)
            else {
                break;
            };
            let dropped = entries.list.swap_remove(oldest);
            entries.bytes -= dropped.bytes;
        }
        let last_used = entries.clock;
        entries.bytes += bytes;
        entries.list.push(Entry {
            key,
            slide: slide.clone(),
            filters: filters.clone(),
            size,
            layer: layer.clone(),
            bytes,
            last_used,
        });
        Ok(Some(layer))
    }

    /// The backdrop of a theme slide at `width` by `height`, with the
    /// backdrop's filters applied: what goes behind the slide's own layer.
    /// `None` for slides without a theme. Slides sharing a backdrop get the
    /// same layer, so a transition between them leaves it still.
    pub fn backdrop(
        &self,
        slide: &Slide,
        width: u32,
        height: u32,
    ) -> Result<Option<Arc<Layer>>, RenderError> {
        let Some(backdrop) = &slide.backdrop else {
            return Ok(None);
        };
        let filters = backdrop
            .theme
            .as_ref()
            .map_or_else(FilterChain::none, |theme| theme.filters.clone());
        self.get_filtered(backdrop, width, height, &filters)
    }

    /// The footer of a theme slide drawn apart at `width` by `height`: what
    /// goes over the transition, still. `None` for slides whose footer
    /// takes part in transitions (or that have none).
    pub fn footer(
        &self,
        slide: &Slide,
        width: u32,
        height: u32,
    ) -> Result<Option<Arc<Layer>>, RenderError> {
        match &slide.footer {
            Some(footer) => self.get(footer, width, height),
            None => Ok(None),
        }
    }

    /// `slide`'s words on one line, drawn `height` pixels tall and just as
    /// wide as they need, for an alert's scrolling words. Words wider than
    /// the GPU's largest texture are made smaller to fit. `None` for an
    /// empty slide or words that could not be laid out.
    pub fn ticker(
        &self,
        slide: &Arc<Slide>,
        height: u32,
    ) -> Result<Option<Arc<Layer>>, RenderError> {
        if slide.is_empty() {
            return Ok(None);
        }
        let height = height.max(1);
        let find = |tickers: &[Ticker]| {
            tickers
                .iter()
                .find(|(drawn, h, _)| *h == height && **drawn == **slide)
                .map(|(_, _, layer)| layer.clone())
        };
        if let Some(layer) = find(&self.lock_tickers()) {
            return Ok(Some(layer));
        }
        let mut renderer = self.renderer.lock().unwrap_or_else(PoisonError::into_inner);
        let widest = renderer.max_texture_size().max(1) as f32;
        let Some(natural) = renderer
            .text()
            .lay_out(slide, MEASURE_WIDTH, height)
            .bounds()
            .map(|bounds| bounds.width())
            .filter(|width| *width > 0.0)
        else {
            return Ok(None);
        };
        let pad = (height as f32 * 0.25).ceil();
        let mut words = Slide::clone(slide);
        let width = if natural + 2.0 * pad > widest {
            let scale = ((widest - 2.0 * pad) / natural).max(0.05);
            words.style.font_size *= scale;
            words.style.fit.min_size *= scale;
            words.style.fit.max_size *= scale;
            widest
        } else {
            (natural + 2.0 * pad).ceil()
        };
        let layer = Arc::new(renderer.render(&words, width as u32, height)?);
        drop(renderer);
        let mut tickers = self.lock_tickers();
        if tickers.len() >= TICKERS {
            tickers.remove(0);
        }
        tickers.push((slide.clone(), height, layer.clone()));
        Ok(Some(layer))
    }

    fn lock_tickers(&self) -> std::sync::MutexGuard<'_, Vec<Ticker>> {
        self.tickers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number of drawn slides held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock_entries().list.len()
    }

    /// The memory the drawn slides held take, in bytes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.lock_entries().bytes
    }

    /// True if nothing is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every drawn slide.
    pub fn clear(&self) {
        let mut entries = self.lock_entries();
        entries.list.clear();
        entries.bytes = 0;
        drop(entries);
        self.lock_tickers().clear();
    }

    /// Makes the fonts in `data` available to slides and returns their
    /// family names. Drops every drawn slide, since text may now look
    /// different.
    pub fn register_font(&self, data: Vec<u8>) -> Vec<String> {
        let families = self.with_renderer(|renderer| renderer.register_font(data));
        self.clear();
        families
    }

    /// Loads a theme's embedded font into `scope` and returns its family
    /// name. Drops every drawn slide, since text may now look different.
    pub fn embed_font(
        &self,
        scope: crate::FontScope,
        data: Vec<u8>,
    ) -> Result<String, crate::FontError> {
        let family = self.with_renderer(|renderer| renderer.embed_font(scope, data))?;
        self.clear();
        Ok(family)
    }

    /// Runs `f` with the renderer, for example to measure text.
    pub fn with_renderer<R>(&self, f: impl FnOnce(&mut SlideRenderer) -> R) -> R {
        f(&mut self.renderer.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn lock_entries(&self) -> std::sync::MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
