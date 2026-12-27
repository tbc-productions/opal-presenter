//! Presentations Opal draws itself: a picture of each slide of a
//! `PowerPoint` (`.pptx`) file, made with Opal's own renderer and no other
//! app.
//!
//! A file is drawn once. Its pictures are kept in the cache under the hash
//! of the file's contents, so a changed file is drawn again and the same
//! file added twice is drawn once. Beside them is what each slide has that
//! Opal doesn't draw.

use std::path::{Path, PathBuf};

use opal_api::{ApiError, PresentationFont};
use opal_core::ports::{BoxFuture, DrawFonts, DrawPort, Progress, SlidePictures};
use opal_pptx_draw::FontChoices;
use opal_render::HeadlessRenderer;

/// How tall pictures are drawn, in pixels: enough for a 1080p output.
const HEIGHT: u32 = 1080;

/// The widest a picture is drawn, for a very wide slide.
const MAX_WIDTH: u32 = 7680;

/// Which round of drawing the kept pictures are from. Raise it when slides
/// come out differently, so they are drawn again.
const ROUND: u32 = 2;

/// How many presentations stay read, ready to draw: the ones in Preview
/// and Live, and a couple just left.
const DECKS: usize = 4;

/// The presentations read lately, by the folder of their pictures, the
/// latest last.
static READ: std::sync::Mutex<Vec<(PathBuf, std::sync::Arc<opal_pptx_draw::DrawnDeck>)>> =
    std::sync::Mutex::new(Vec::new());

/// How long each video or sound with its end left off plays for, by
/// where it is kept: read once, as a presentation is made ready, since
/// reading it takes a moment.
static LENGTHS: std::sync::Mutex<Vec<(PathBuf, f64)>> = std::sync::Mutex::new(Vec::new());

/// How long reading a video's or sound's length may take.
const LENGTH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// How many seconds into the video or sound kept at `file` it stops, with
/// `start` seconds left off its start and `end` off its end. `None` when
/// it plays to its end, its length isn't known, or the two would leave
/// nothing to play.
pub(crate) fn media_end(file: &Path, start: f64, end: f64) -> Option<f64> {
    if end <= 0.0 {
        return None;
    }
    let lengths = LENGTHS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_, length) = lengths.iter().find(|(kept, _)| kept == file)?;
    stops_at(*length, start, end)
}

/// Where a video or sound `length` seconds long stops, with `start` left
/// off its start and `end` off its end.
fn stops_at(length: f64, start: f64, end: f64) -> Option<f64> {
    let stop = length - end;
    (end > 0.0 && stop.is_finite() && stop > start.max(0.0)).then_some(stop)
}

/// Reads how long the videos and sounds of `deck` with their ends left
/// off play for, where it isn't read yet.
fn keep_lengths(root: &Path, deck: &opal_pptx_draw::DrawnDeck) {
    let trimmed = deck
        .media
        .iter()
        .flatten()
        .filter(|media| media.trim.1 > 0.0)
        .filter_map(|media| media_file(root, &media.part, media.link.as_deref()));
    for file in trimmed {
        let known = LENGTHS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|(kept, _)| *kept == file);
        if known || !file.exists() {
            continue;
        }
        if let (_, Some(length)) = opal_media::probe_file(&file, LENGTH_TIMEOUT) {
            LENGTHS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((file, length));
        }
    }
}

/// Where a presentation's video or sound is kept for playing, beside the
/// pictures under `root`: one in `part` of the file, or one the file
/// reaches by `link`.
pub(crate) fn media_file(root: &Path, part: &str, link: Option<&str>) -> Option<PathBuf> {
    let folder = root.join("media");
    let Some(link) = link else {
        return Some(folder.join(Path::new(part).file_name()?));
    };
    // Two links can end in the same name, so each has its own.
    let name = opal_pptx::linked_name(link);
    let end = Path::new(&name).extension()?.to_str()?.to_ascii_lowercase();
    let known = blake3::hash(link.as_bytes()).to_hex();
    Some(folder.join(format!("linked-{}.{end}", &known[..16])))
}

/// Copies out the videos and sounds the slides of `deck` play, from the
/// presentation at `path` or, for the ones it links to, from the files
/// `linked` to it, unless they are already beside its pictures.
fn keep_media(
    path: &Path,
    root: &Path,
    deck: &opal_pptx_draw::DrawnDeck,
    linked: &[(String, PathBuf)],
) {
    let mut wanted: Vec<(String, Option<String>)> = deck
        .media
        .iter()
        .flatten()
        .map(|media| (media.part.clone(), media.link.clone()))
        .filter(|(part, link)| {
            media_file(root, part, link.as_deref()).is_some_and(|file| !file.exists())
        })
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    for (part, link) in wanted {
        let Some(file) = media_file(root, &part, link.as_deref()) else {
            continue;
        };
        let from = link.as_ref().and_then(|link| {
            let (_, from) = linked.iter().find(|(known, _)| known == link)?;
            Some(from)
        });
        if link.is_some() && from.is_none() {
            continue;
        }
        // Written under another name first, so a half-written file is
        // never played.
        let partial = file.with_extension("partial");
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| match from {
                Some(from) => std::fs::copy(from, &partial),
                None => opal_pptx::copy_part(path, &part, &partial),
            })
            .and_then(|_| std::fs::rename(&partial, &file));
        if let Err(error) = written {
            eprintln!("[opal-output] {}: {error}", file.display());
        }
    }
    keep_lengths(root, deck);
}

/// Keeps `deck` ready to draw, for the pictures under `root`.
fn remember(root: &Path, deck: opal_pptx_draw::DrawnDeck) {
    let mut read = READ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read.retain(|(kept, _)| kept != root);
    read.push((root.to_owned(), std::sync::Arc::new(deck)));
    let extra = read.len().saturating_sub(DECKS);
    read.drain(..extra);
}

/// The presentation whose pictures are under `root`, when it is still
/// read: its slides draw at any size, where a picture has only its own.
pub(crate) fn read_deck(root: &Path) -> Option<std::sync::Arc<opal_pptx_draw::DrawnDeck>> {
    let read = READ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read.iter()
        .rev()
        .find(|(kept, _)| kept == root)
        .map(|(_, deck)| std::sync::Arc::clone(deck))
}

/// Draws presentations with Opal's renderer, keeping the pictures under
/// `cache` (nowhere, and so drawing nothing, without one).
#[derive(Debug, Default, Clone)]
pub struct SlideDrawer {
    /// The cache folder.
    pub cache: Option<PathBuf>,
}

impl DrawPort for SlideDrawer {
    fn draw(
        &self,
        path: PathBuf,
        hash: String,
        fonts: DrawFonts,
        progress: Progress,
    ) -> BoxFuture<'_, Result<SlidePictures, ApiError>> {
        let cache = self.cache.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                draw(cache.as_deref(), &path, &hash, &fonts, &progress)
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the drawing task failed: {error}"),
            })?
        })
    }

    fn fonts_missing(&self, files: &[(String, DrawFonts)]) -> Vec<Vec<String>> {
        // This computer's fonts are read once, and only if something was
        // drawn without one.
        let mut installed = None;
        files
            .iter()
            .map(|(hash, fonts)| {
                let kept = kept_folder(self.cache.as_deref(), hash)
                    .map(|kept| kept.join(folder(hash, &choices(fonts), true)))
                    .and_then(|root| read_index(&root));
                let mut missing: Vec<String> = kept
                    .into_iter()
                    .flat_map(|kept| kept.fonts)
                    .filter(|font| font.source == "missing")
                    .map(|font| font.name)
                    .collect();
                if !missing.is_empty() {
                    // One installed since shows the next time it is drawn.
                    let here = installed.get_or_insert_with(opal_render::fonts::installed_families);
                    missing.retain(|name| !here.iter().any(|font| font.eq_ignore_ascii_case(name)));
                }
                missing
            })
            .collect()
    }
}

/// Where pictures of the file whose contents hash to `hash` are kept under
/// `cache`: nowhere without a cache, or for anything but a hash.
fn kept_folder(cache: Option<&Path>, hash: &str) -> Option<PathBuf> {
    let safe = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    cache
        .filter(|_| safe)
        .map(|cache| cache.join("presentations").join(format!("drawn-{ROUND}")))
}

/// The item's font choices, with its font files read: one that is gone or
/// unreadable is as if it were never added.
fn choices(fonts: &DrawFonts) -> FontChoices {
    FontChoices {
        replacements: fonts.replacements.clone(),
        files: fonts
            .files
            .iter()
            .filter_map(|(name, file)| Some((name.clone(), std::fs::read(file).ok()?)))
            .collect(),
        links: fonts
            .linked
            .iter()
            .filter(|(_, file)| file.is_file())
            .map(|(link, _)| link.clone())
            .collect(),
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
    fonts: &DrawFonts,
    progress: &Progress,
) -> Result<SlidePictures, ApiError> {
    let not_imported = |reason: &str| ApiError::PresentationNotImported {
        file: path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        reason: reason.to_owned(),
    };
    let choices = choices(fonts);
    let kept = kept_folder(cache, hash);
    // The same slides, drawn before the item had its linked files.
    let unlinked = kept
        .as_ref()
        .filter(|_| !choices.links.is_empty())
        .map(|kept| kept.join(folder(hash, &choices, false)));
    let Some(root) = kept.map(|kept| kept.join(folder(hash, &choices, true))) else {
        return Err(failed("there is nowhere to keep the pictures"));
    };
    // One at a time for the same pictures: whoever else asks waits, and
    // then finds them made.
    let turn = turn_for(&root);
    let _turn = turn
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(kept) = read_index(&root) {
        // Drawn while a font was missing: drawn again once it is here.
        let found = kept.fonts.iter().any(|font| font.source == "missing") && {
            let installed = opal_render::fonts::installed_families();
            kept.fonts
                .iter()
                .filter(|font| font.source == "missing")
                .any(|font| {
                    installed
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&font.name))
                })
        };
        if !found {
            // Read again for the outputs to draw from, if it isn't still.
            if read_deck(&root).is_none() {
                let key = u64::from_str_radix(&hash[..16], 16).unwrap_or_default();
                if let Some(deck) = opal_pptx_draw::deck(path, key, &choices) {
                    keep_media(path, &root, &deck, &fonts.linked);
                    remember(&root, deck);
                }
            }
            return Ok(kept);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    let key = u64::from_str_radix(&hash[..16], 16).unwrap_or_default();
    let deck =
        opal_pptx_draw::deck(path, key, &choices).ok_or_else(|| not_imported("unreadable"))?;
    if deck.slides.is_empty() {
        return Err(not_imported("no_slides"));
    }
    let used = fonts_of(&deck);
    let made = (|| {
        // Linked files change what plays, not what is drawn.
        let reused = unlinked
            .as_deref()
            .and_then(|from| reuse(from, &root, deck.slides.len()));
        if let Some(pages) = reused {
            return index(&root, &deck, &used, pages);
        }
        let pages = render(&root, &deck, progress)?;
        index(&root, &deck, &used, pages)
    })();
    match made {
        Ok(pages) => {
            let missing = deck.missing.clone();
            keep_media(path, &root, &deck, &fonts.linked);
            remember(&root, deck);
            Ok(SlidePictures {
                fonts: used,
                ..pictures(root, pages, missing)
            })
        }
        Err(error) => {
            // Nothing half made is left behind.
            let _ = std::fs::remove_dir_all(&root);
            Err(error)
        }
    }
}

/// The turn taken by whoever draws the pictures under `root`.
fn turn_for(root: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    type Turns = Vec<(PathBuf, std::sync::Arc<std::sync::Mutex<()>>)>;
    static TURNS: std::sync::Mutex<Turns> = std::sync::Mutex::new(Vec::new());
    let mut turns = TURNS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Turns nobody holds or waits for are forgotten.
    turns.retain(|(kept, turn)| kept == root || std::sync::Arc::strong_count(turn) > 1);
    if let Some((_, turn)) = turns.iter().find(|(kept, _)| kept == root) {
        return std::sync::Arc::clone(turn);
    }
    let turn = std::sync::Arc::default();
    turns.push((root.to_owned(), std::sync::Arc::clone(&turn)));
    turn
}

/// Draws each slide of `deck` and keeps its picture under `root`, saying
/// how far it has got through `progress` and giving up between slides once
/// that is stopped. Gives the pictures' names, in order.
fn render(
    root: &Path,
    deck: &opal_pptx_draw::DrawnDeck,
    progress: &Progress,
) -> Result<Vec<String>, ApiError> {
    let width = size(deck.aspect);
    let mut renderer = HeadlessRenderer::new().map_err(failed)?;
    let mut pages = Vec::with_capacity(deck.slides.len());
    let total = u64::try_from(deck.slides.len()).ok();
    for slide in &deck.slides {
        if progress.stopped() {
            return Err(failed("it was stopped"));
        }
        let png = renderer
            .render_slide(slide, width, HEIGHT)
            .map_err(failed)?
            .to_png_fast()
            .map_err(failed)?;
        let name = blake3::hash(&png).to_hex().to_string();
        let file = picture(root, &name);
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        std::fs::write(&file, png).map_err(failed)?;
        pages.push(name);
        progress.report(u64::try_from(pages.len()).unwrap_or(u64::MAX), total);
    }
    Ok(pages)
}

/// Writes what was drawn of `deck` under `root`: what each slide is
/// missing, its fonts, and last its `pages`, so drawing cut short is done
/// again.
fn index(
    root: &Path,
    deck: &opal_pptx_draw::DrawnDeck,
    used: &[PresentationFont],
    pages: Vec<String>,
) -> Result<Vec<String>, ApiError> {
    std::fs::create_dir_all(root).map_err(failed)?;
    let missing: Vec<String> = deck.missing.iter().map(|slide| slide.join("\t")).collect();
    std::fs::write(root.join("missing.txt"), missing.join("\n")).map_err(failed)?;
    std::fs::write(root.join("fonts.txt"), fonts_text(used)).map_err(failed)?;
    let part = root.join("pages.txt.part");
    std::fs::write(&part, pages.join("\n")).map_err(failed)?;
    std::fs::rename(&part, root.join("pages.txt")).map_err(failed)?;
    Ok(pages)
}

/// Puts the pictures kept under `from` under `root` as well, when they
/// are of as many slides as `count`: the same files under two names where
/// the disk allows, else copies. Gives the pictures' names, in order.
fn reuse(from: &Path, root: &Path, count: usize) -> Option<Vec<String>> {
    let kept = read_index(from).filter(|kept| kept.pages.len() == count)?;
    for name in &kept.pages {
        let (old, new) = (picture(from, name), picture(root, name));
        if new.is_file() {
            continue;
        }
        std::fs::create_dir_all(new.parent()?).ok()?;
        std::fs::hard_link(&old, &new)
            .or_else(|_| std::fs::copy(&old, &new).map(|_| ()))
            .ok()?;
    }
    Some(kept.pages)
}

/// The folder for a file with this hash drawn with these font choices:
/// the hash alone when its item made none. `linked` counts the linked
/// files the item keeps among them.
fn folder(hash: &str, choices: &FontChoices, linked: bool) -> String {
    let links: &[String] = if linked { &choices.links } else { &[] };
    if choices.replacements.is_empty() && choices.files.is_empty() && links.is_empty() {
        return hash.to_owned();
    }
    let mut hasher = blake3::Hasher::new();
    for (from, to) in &choices.replacements {
        hasher.update(from.as_bytes());
        hasher.update(&[0]);
        hasher.update(to.as_bytes());
        hasher.update(&[0]);
    }
    for (name, file) in &choices.files {
        hasher.update(name.as_bytes());
        hasher.update(&[1]);
        hasher.update(blake3::hash(file).as_bytes());
    }
    // A slide says whether its linked video or sound is here.
    for link in links {
        hasher.update(&[2]);
        hasher.update(link.as_bytes());
    }
    format!("{hash}-{}", &hasher.finalize().to_hex()[..16])
}

/// The fonts `deck` names, and where each comes from here.
fn fonts_of(deck: &opal_pptx_draw::DrawnDeck) -> Vec<PresentationFont> {
    use opal_pptx_draw::FontSource;
    deck.fonts()
        .into_iter()
        .map(|font| {
            let (source, other) = match font.source {
                FontSource::Installed => ("installed", None),
                FontSource::StandIn(other) => ("stand_in", Some(other)),
                FontSource::InFile => ("in_file", None),
                FontSource::Added => ("added", None),
                FontSource::Replaced(other) => ("replaced", Some(other)),
                FontSource::Missing => ("missing", None),
            };
            PresentationFont {
                name: font.name,
                slides: font.slides,
                source: source.to_owned(),
                other,
            }
        })
        .collect()
}

/// The fonts as kept beside the pictures: a line each, of its name, its
/// slides, where it comes from and the font used instead.
fn fonts_text(fonts: &[PresentationFont]) -> String {
    let line = |font: &PresentationFont| {
        let clean = |text: &str| text.replace(['\t', '\n'], " ");
        format!(
            "{}\t{}\t{}\t{}",
            clean(&font.name),
            font.slides,
            font.source,
            clean(font.other.as_deref().unwrap_or_default())
        )
    };
    fonts.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn font_line(line: &str) -> Option<PresentationFont> {
    let mut parts = line.split('\t');
    Some(PresentationFont {
        name: parts.next().filter(|name| !name.is_empty())?.to_owned(),
        slides: parts.next()?.parse().ok()?,
        source: parts.next()?.to_owned(),
        other: parts
            .next()
            .filter(|other| !other.is_empty())
            .map(str::to_owned),
    })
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
    let fonts = std::fs::read_to_string(root.join("fonts.txt")).unwrap_or_default();
    Some(SlidePictures {
        fonts: fonts.lines().filter_map(font_line).collect(),
        ..pictures(root.to_owned(), pages, missing)
    })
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
    fn pictures_drawn_before_are_used_again_under_another_folder() {
        let dir = std::env::temp_dir().join(format!("opal-drawn-reuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (from, root) = (dir.join("from"), dir.join("to"));
        let names = ["a".repeat(64), "b".repeat(64)];
        for name in &names {
            let file = picture(&from, name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, name).unwrap();
        }
        std::fs::write(from.join("pages.txt"), names.join("\n")).unwrap();
        // Only for as many slides as were drawn.
        assert_eq!(reuse(&from, &root, 3), None);
        assert_eq!(reuse(&from, &root, 2), Some(names.to_vec()));
        for name in &names {
            assert_eq!(
                std::fs::read_to_string(picture(&root, name)).unwrap(),
                *name
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_is_no_presentation_is_not_imported() {
        let cache = std::env::temp_dir().join(format!("opal-drawn-none-{}", std::process::id()));
        let (file, none) = (Path::new("/nowhere/talk.pptx"), DrawFonts::default());
        let going = Progress::default();
        let error = draw(Some(&cache), file, &"c".repeat(64), &none, &going);
        assert!(matches!(
            error,
            Err(ApiError::PresentationNotImported { reason, .. }) if reason == "unreadable"
        ));
        // A hash that isn't one names no folder.
        assert!(draw(Some(&cache), file, "../x", &none, &going).is_err());
        assert!(draw(None, file, &"c".repeat(64), &none, &going).is_err());
    }

    #[test]
    fn font_choices_have_their_own_pictures_and_fonts_are_kept_as_lines() {
        let hash = "c".repeat(64);
        assert_eq!(folder(&hash, &FontChoices::default(), true), hash);
        let replaced = FontChoices {
            replacements: [("Gotham".to_owned(), "Inter".to_owned())].into(),
            ..FontChoices::default()
        };
        let added = FontChoices {
            replacements: std::collections::BTreeMap::new(),
            files: vec![("Gotham".to_owned(), b"a font".to_vec())],
            links: Vec::new(),
        };
        // A linked file the item keeps changes what its slides say.
        let linked = FontChoices {
            links: vec!["file:///D:/Music/Song.mp3".to_owned()],
            ..FontChoices::default()
        };
        assert_ne!(folder(&hash, &linked, true), hash);
        // Leaving them out names the folder its pictures were first drawn in.
        assert_eq!(folder(&hash, &linked, false), hash);
        let root = Path::new("/cache/drawn");
        assert_eq!(
            media_file(root, "ppt/media/media1.mp4", None),
            Some(root.join("media/media1.mp4"))
        );
        let kept = media_file(root, "", Some("file:///D:/Music/Song.MP3")).unwrap();
        let name = kept.file_stem().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("linked-") && name.len() == 23, "{name}");
        assert_eq!(kept.extension().and_then(|end| end.to_str()), Some("mp3"));
        let (one, two) = (folder(&hash, &replaced, true), folder(&hash, &added, true));
        assert!(
            one.starts_with(&format!("{hash}-")) && one.len() == 81,
            "{one}"
        );
        assert_ne!(one, two);
        assert_eq!(folder(&hash, &replaced, true), one);

        let font = |name: &str, source: &str, other: Option<&str>| PresentationFont {
            name: name.to_owned(),
            slides: 3,
            source: source.to_owned(),
            other: other.map(str::to_owned),
        };
        let fonts = [
            font("Gotham", "replaced", Some("Inter")),
            font("Calibri", "missing", None),
        ];
        let text = fonts_text(&fonts);
        assert_eq!(text, "Gotham\t3\treplaced\tInter\nCalibri\t3\tmissing\t");
        let read: Vec<PresentationFont> = text.lines().filter_map(font_line).collect();
        assert_eq!(read, fonts);
        assert_eq!(font_line("no slides"), None);
    }

    #[test]
    fn missing_fonts_are_known_without_drawing() {
        let cache = std::env::temp_dir().join(format!("opal-fonts-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let drawer = SlideDrawer {
            cache: Some(cache.clone()),
        };
        let (drawn, never) = ("d".repeat(64), "e".repeat(64));
        let ask = |hash: &str| vec![(hash.to_owned(), DrawFonts::default())];
        // Nothing is known of a presentation not drawn here.
        assert_eq!(drawer.fonts_missing(&ask(&drawn)), [Vec::<String>::new()]);

        let root = kept_folder(Some(&cache), &drawn).unwrap().join(&drawn);
        let page = "a".repeat(64);
        let file = picture(&root, &page);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"png").unwrap();
        // One font nothing has, one this computer has had installed since,
        // and one the presentation carries.
        let here = opal_render::fonts::installed_families().remove(0);
        let fonts =
            format!("No Such Font 4096\t2\tmissing\t\n{here}\t1\tmissing\t\nCarried\t1\tin_file\t");
        std::fs::write(root.join("fonts.txt"), fonts).unwrap();
        std::fs::write(root.join("pages.txt"), &page).unwrap();
        let asked = [ask(&drawn), ask(&never), ask("not a hash")].concat();
        assert_eq!(
            drawer.fonts_missing(&asked),
            [vec!["No Such Font 4096".to_owned()], vec![], vec![]]
        );
        // Another font in its place is another drawing, not made yet.
        let replaced = DrawFonts {
            replacements: [("No Such Font 4096".to_owned(), here)].into(),
            ..DrawFonts::default()
        };
        assert_eq!(
            drawer.fonts_missing(&[(drawn, replaced)]),
            [Vec::<String>::new()]
        );
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn a_trimmed_end_stops_before_the_files_end() {
        // Two seconds off the end of a ten-second video.
        assert_eq!(super::stops_at(10.0, 0.0, 2.0), Some(8.0));
        assert_eq!(super::stops_at(10.0, 3.0, 2.0), Some(8.0));
        // Nothing off the end plays to the end.
        assert_eq!(super::stops_at(10.0, 3.0, 0.0), None);
        // Trims that leave nothing are not kept to.
        assert_eq!(super::stops_at(10.0, 8.0, 2.0), None);
        assert_eq!(super::stops_at(10.0, 0.0, 12.0), None);
        assert_eq!(super::stops_at(f64::NAN, 0.0, 2.0), None);
        // A length nobody read gives no end.
        let unread = std::path::Path::new("/Users/me/unread.mp4");
        assert_eq!(super::media_end(unread, 0.0, 2.0), None);
    }

    #[test]
    fn a_few_presentations_stay_read_for_drawing() {
        let root = |n: usize| PathBuf::from(format!("/kept-for-drawing/{n}"));
        for n in 0..=DECKS {
            remember(&root(n), opal_pptx_draw::DrawnDeck::default());
        }
        // The oldest has made way; one read again is kept once.
        assert!(read_deck(&root(0)).is_none());
        assert!(read_deck(&root(1)).is_some());
        remember(&root(1), opal_pptx_draw::DrawnDeck::default());
        assert!(read_deck(&root(2)).is_some());
        assert!(read_deck(&root(DECKS)).is_some());
    }
}
