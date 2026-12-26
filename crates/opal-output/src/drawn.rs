//! Presentations Opal draws itself: a picture of each slide of a
//! `PowerPoint` (`.pptx`) file, made with Opal's own renderer and no other
//! app.
//!
//! A file is drawn once. Its pictures are kept in the cache under the hash
//! of the file's contents, so a changed file is drawn again and the same
//! file added twice is drawn once. Beside them is what each slide has that
//! Opal doesn't draw.

use std::path::{Path, PathBuf};

use opal_api::ApiError;
use opal_core::ports::{BoxFuture, DrawPort, SlidePictures};
use opal_render::HeadlessRenderer;

/// How tall pictures are drawn, in pixels: enough for a 1080p output.
const HEIGHT: u32 = 1080;

/// The widest a picture is drawn, for a very wide slide.
const MAX_WIDTH: u32 = 7680;

/// Which round of drawing the kept pictures are from. Raise it when slides
/// come out differently, so they are drawn again.
const ROUND: u32 = 1;

/// Draws presentations with Opal's renderer, keeping the pictures under
/// `cache` (nowhere, and so drawing nothing, without one).
#[derive(Debug, Default, Clone)]
pub struct SlideDrawer {
    /// The cache folder.
    pub cache: Option<PathBuf>,
}

impl DrawPort for SlideDrawer {
    fn draw(&self, path: PathBuf, hash: String) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        let cache = self.cache.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || draw(cache.as_deref(), &path, &hash))
                .await
                .map_err(|error| ApiError::Internal {
                    problem: format!("the drawing task failed: {error}"),
                })?
        })
    }
}

fn failed(problem: impl std::fmt::Display) -> ApiError {
    ApiError::Internal {
        problem: format!("drawing a presentation failed: {problem}"),
    }
}

/// The pictures of the file at `path`, from the cache or drawn now.
pub(crate) fn draw(
    cache: Option<&Path>,
    path: &Path,
    hash: &str,
) -> Result<SlidePictures, ApiError> {
    let not_imported = |reason: &str| ApiError::PresentationNotImported {
        file: path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        reason: reason.to_owned(),
    };
    let safe = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    let Some(root) = cache.filter(|_| safe).map(|cache| {
        cache
            .join("presentations")
            .join(format!("drawn-{ROUND}"))
            .join(hash)
    }) else {
        return Err(failed("there is nowhere to keep the pictures"));
    };
    if let Some(kept) = read_index(&root) {
        return Ok(kept);
    }
    let key = u64::from_str_radix(&hash[..16], 16).unwrap_or_default();
    let deck = opal_render::drawn::deck(path, key).ok_or_else(|| not_imported("unreadable"))?;
    if deck.slides.is_empty() {
        return Err(not_imported("no_slides"));
    }
    let width = size(deck.aspect);
    let mut renderer = HeadlessRenderer::new().map_err(failed)?;
    let made = (|| {
        let mut pages = Vec::with_capacity(deck.slides.len());
        for slide in &deck.slides {
            let png = renderer
                .render_slide_png(slide, width, HEIGHT)
                .map_err(failed)?;
            let name = blake3::hash(&png).to_hex().to_string();
            let file = picture(&root, &name);
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder).map_err(failed)?;
            }
            std::fs::write(&file, png).map_err(failed)?;
            pages.push(name);
        }
        // The index is written last, so drawing cut short is done again.
        let missing: Vec<String> = deck.missing.iter().map(|slide| slide.join("\t")).collect();
        std::fs::write(root.join("missing.txt"), missing.join("\n")).map_err(failed)?;
        let part = root.join("pages.txt.part");
        std::fs::write(&part, pages.join("\n")).map_err(failed)?;
        std::fs::rename(&part, root.join("pages.txt")).map_err(failed)?;
        Ok(pages)
    })();
    match made {
        Ok(pages) => Ok(pictures(root, pages, deck.missing)),
        Err(error) => {
            // Nothing half made is left behind.
            let _ = std::fs::remove_dir_all(&root);
            Err(error)
        }
    }
}

/// How wide a slide `aspect` times as wide as it is tall is drawn: a whole,
/// even number of pixels.
fn size(aspect: f64) -> u32 {
    let width = (f64::from(HEIGHT) * aspect).round();
    if !width.is_finite() || width < 2.0 {
        return HEIGHT * 16 / 9;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 2 and MAX_WIDTH"
    )]
    let width = width.min(f64::from(MAX_WIDTH)) as u32;
    width - width % 2
}

fn picture(root: &Path, name: &str) -> PathBuf {
    root.join("assets")
        .join(&name[..2])
        .join(format!("{name}.png"))
}

fn pictures(root: PathBuf, pages: Vec<String>, mut missing: Vec<Vec<String>>) -> SlidePictures {
    if missing.iter().all(Vec::is_empty) {
        missing.clear();
    }
    SlidePictures {
        root,
        pages,
        missing,
        ..SlidePictures::default()
    }
}

/// What was kept under `root`, when all of it is still there.
fn read_index(root: &Path) -> Option<SlidePictures> {
    let text = std::fs::read_to_string(root.join("pages.txt")).ok()?;
    let pages: Vec<String> = text.lines().map(str::to_owned).collect();
    let whole = !pages.is_empty()
        && pages
            .iter()
            .all(|name| name.len() == 64 && name.is_ascii() && picture(root, name).is_file());
    if !whole {
        return None;
    }
    let missing = std::fs::read_to_string(root.join("missing.txt")).unwrap_or_default();
    let mut missing: Vec<Vec<String>> = missing
        .split('\n')
        .map(|line| {
            line.split('\t')
                .filter(|thing| !thing.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .collect();
    missing.resize(pages.len(), Vec::new());
    Some(pictures(root.to_owned(), pages, missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_as_wide_as_their_slides() {
        assert_eq!(size(16.0 / 9.0), 1920);
        assert_eq!(size(4.0 / 3.0), 1440);
        assert_eq!(size(100.0), MAX_WIDTH);
        assert_eq!(size(f64::NAN), 1920);
    }

    #[test]
    fn what_was_kept_is_read_back_and_anything_lost_means_drawing_again() {
        let root = std::env::temp_dir().join(format!("opal-drawn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let names = ["a".repeat(64), "b".repeat(64)];
        for name in &names {
            let file = picture(&root, name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"png").unwrap();
        }
        assert_eq!(read_index(&root), None);
        std::fs::write(root.join("pages.txt"), names.join("\n")).unwrap();
        std::fs::write(root.join("missing.txt"), "\nchart\ttable").unwrap();
        let kept = read_index(&root).unwrap();
        assert_eq!(kept.pages, names);
        assert_eq!(
            kept.missing,
            [vec![], vec!["chart".to_owned(), "table".to_owned()]]
        );
        // With every slide drawn in full, nothing is missing at all.
        std::fs::write(root.join("missing.txt"), "\n").unwrap();
        assert_eq!(
            read_index(&root).unwrap().missing,
            Vec::<Vec<String>>::new()
        );
        std::fs::remove_file(picture(&root, &names[1])).unwrap();
        assert_eq!(read_index(&root), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_that_is_no_presentation_is_not_imported() {
        let cache = std::env::temp_dir().join(format!("opal-drawn-none-{}", std::process::id()));
        let error = draw(
            Some(&cache),
            Path::new("/nowhere/talk.pptx"),
            &"c".repeat(64),
        );
        assert!(matches!(
            error,
            Err(ApiError::PresentationNotImported { reason, .. }) if reason == "unreadable"
        ));
        // A hash that isn't one names no folder.
        assert!(draw(Some(&cache), Path::new("/nowhere/talk.pptx"), "../x").is_err());
        assert!(draw(None, Path::new("/nowhere/talk.pptx"), &"c".repeat(64)).is_err());
    }
}
