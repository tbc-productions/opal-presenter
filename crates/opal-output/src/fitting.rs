//! Measuring slides' text for the core, the way the outputs draw it: so a
//! Bible passage can put as many whole verses on a slide as fit, and words
//! that don't fit flow onto more slides.

use std::sync::{Arc, Mutex, PoisonError};

use opal_api::OutputId;
use opal_core::items::ItemSlides;
use opal_core::ports::TextFit;
use opal_render::{
    AssetSource, DeckSource, FolderAssets, NoAssets, SlideLook, ThemeSpec, deck_fits, deck_flow,
    text::TextLayout,
};

/// Where the outputs' sizes come from: each open output and its size in
/// pixels, the main audience output first.
pub type OutputSizes = Arc<dyn Fn() -> Vec<(OutputId, (u32, u32))> + Send + Sync>;

/// The core's [`TextFit`] port: the renderer's text layout, with the
/// item's theme (or Opal's own), at the audience outputs' sizes (the usual
/// 1920 × 1080 when none is open, or none is known). The layout and its
/// fonts are made the first time they are needed and kept.
#[derive(Default)]
pub struct VerseFit {
    text: Mutex<Option<TextLayout>>,
    sizes: Option<OutputSizes>,
}

impl std::fmt::Debug for VerseFit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerseFit").finish_non_exhaustive()
    }
}

impl VerseFit {
    /// Measures at the sizes `sizes` gives when asked: the outputs open
    /// then.
    #[must_use]
    pub fn with_sizes(sizes: OutputSizes) -> Self {
        Self {
            text: Mutex::default(),
            sizes: Some(sizes),
        }
    }

    /// The audience outputs' sizes for `slides`: every open output but
    /// stage displays, which show the same slides with a theme of their
    /// own. Empty for the usual size.
    fn sizes(&self, slides: &ItemSlides) -> Vec<(u32, u32)> {
        let Some(sizes) = &self.sizes else {
            return Vec::new();
        };
        let mut found: Vec<(u32, u32)> = Vec::new();
        for (output, size) in sizes() {
            let stage = slides.outputs.get(&output).is_some_and(|look| look.stage);
            if !stage && !found.contains(&size) {
                found.push(size);
            }
        }
        found
    }

    /// Runs `measure` with the item's theme and the text layout.
    fn measure<T>(
        &self,
        slides: &ItemSlides,
        measure: impl FnOnce(&mut TextLayout, &Arc<ThemeSpec>, &DeckSource<'_>, &[(u32, u32)]) -> T,
    ) -> T {
        let assets = |root: Option<&std::path::PathBuf>| -> Arc<dyn AssetSource> {
            match root.or(slides.root.as_ref()) {
                Some(root) => Arc::new(FolderAssets::new(root)),
                None => Arc::new(NoAssets),
            }
        };
        let theme = slides.theme.as_ref().map_or_else(
            || ThemeSpec::builtin_with(assets(None)),
            |theme| {
                ThemeSpec::from_item(&theme.item, theme.source, assets(theme.root.as_ref()))
                    .unwrap_or_else(|| ThemeSpec::builtin_with(assets(None)))
            },
        );
        let sizes = self.sizes(slides);
        let look = SlideLook {
            fields: slides.fields.clone(),
            ..SlideLook::default()
        };
        let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        let text = text.get_or_insert_with(TextLayout::new);
        measure(
            text,
            &theme,
            &DeckSource {
                item: &slides.item,
                slides: &slides.slides,
                library: &slides.library,
                licence: slides.licence.as_deref(),
                footer: slides.footer.as_deref(),
                look: &look,
                safe: opal_model::theme::SafeArea::NONE,
                clock: None,
            },
            &sizes,
        )
    }
}

impl TextFit for VerseFit {
    fn fits(&self, slides: &ItemSlides) -> Option<Vec<bool>> {
        self.measure(slides, deck_fits)
    }

    fn flow(&self, slides: &ItemSlides) -> Option<Vec<Vec<usize>>> {
        self.measure(slides, deck_flow)
    }
}
