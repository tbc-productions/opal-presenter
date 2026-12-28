//! Presentations Opal draws itself: the slides of a `PowerPoint` (`.pptx`)
//! file, drawn with Opal's own renderer and no other app.
//!
//! A file is read, not drawn, to be opened: its slides are drawn as they
//! are shown, at the size they are shown at. What is kept in the cache,
//! under the hash of the file's contents, is what reading it found: a
//! name for each slide, what each has that Opal doesn't draw, and its
//! fonts. A slide's picture is made, and kept there too, only when
//! something asks for the picture itself.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use opal_api::{ApiError, PresentationFont};
use opal_core::ports::{BoxFuture, DrawFonts, DrawPort, Progress, SlidePictures};
use opal_pptx_draw::{DrawnDeck, FontChoices};

/// How tall pictures are drawn, in pixels: enough for a 1080p output.
const HEIGHT: u32 = 1080;

/// The widest a picture is drawn, for a very wide slide.
const MAX_WIDTH: u32 = 7680;

/// Which round of drawing what is kept is from. Raise it when slides come
/// out differently, so they are read again.
const ROUND: u32 = 5;

/// How many presentations stay read, ready to draw: the ones in Preview
/// and Live, and a couple just left.
const DECKS: usize = 4;

/// How many presentations' files are remembered, to read one again that
/// is no longer read.
const SOURCES: usize = 64;

/// A presentation that is read, by the folder of what is kept of it.
type Read = (PathBuf, Arc<DrawnDeck>);

/// The presentations read lately to be shown, the latest used last.
static READ: Mutex<Vec<Read>> = Mutex::new(Vec::new());

/// The presentation read last for its thumbnails alone: looking through
/// a library never puts aside one that is being shown.
static BROWSED: Mutex<Option<Read>> = Mutex::new(None);

/// Where a presentation was read from: its file, the hash of its
/// contents and what its item says of its fonts.
type Source = (PathBuf, String, DrawFonts);

/// Where each presentation opened lately was read from, by the folder of
/// what is kept of it.
static FROM: Mutex<Vec<(PathBuf, Source)>> = Mutex::new(Vec::new());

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
        .all_media()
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
/// reaches by `link`. One linked to on the web is kept nowhere: its
/// address stands as its place, and the player takes an address as it is.
pub(crate) fn media_file(root: &Path, part: &str, link: Option<&str>) -> Option<PathBuf> {
    let folder = root.join("media");
    let Some(link) = link else {
        return Some(folder.join(Path::new(part).file_name()?));
    };
    if let Some(address) = opal_pptx::linked_address(link) {
        return Some(PathBuf::from(address));
    }
    // Two links can end in the same name, so each has its own.
    let name = opal_pptx::linked_name(link);
    let end = Path::new(&name).extension()?.to_str()?.to_ascii_lowercase();
    let known = blake3::hash(link.as_bytes()).to_hex();
    Some(folder.join(format!("linked-{}.{end}", &known[..16])))
}

/// Whether there is something to play at `file`, a place [`media_file`]
/// gave: the file is there, or it is an address on the web.
pub(crate) fn playable(file: &Path) -> bool {
    file.exists() || file.to_str().is_some_and(opal_pptx::linked_on_web)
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
        .all_media()
        .map(|media| (media.part.clone(), media.link.clone()))
        .filter(|(part, link)| {
            media_file(root, part, link.as_deref()).is_some_and(|file| !playable(&file))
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

/// Keeps `deck` ready to draw, for what is kept under `root`: among the
/// ones being shown, or, when it is `browsed`, as the one last looked
/// through.
fn remember(root: &Path, deck: &Arc<DrawnDeck>, browsed: bool) {
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let mut last = BROWSED.lock().unwrap_or_else(PoisonError::into_inner);
    if browsed {
        if !read.iter().any(|(kept, _)| kept == root) {
            *last = Some((root.to_owned(), Arc::clone(deck)));
        }
        return;
    }
    if last.as_ref().is_some_and(|(kept, _)| kept == root) {
        *last = None;
    }
    read.retain(|(kept, _)| kept != root);
    read.push((root.to_owned(), Arc::clone(deck)));
    let extra = read.len().saturating_sub(DECKS);
    read.drain(..extra);
}

/// The presentation kept under `root`, if it is still read. One being
/// shown stays read longest when it was used latest.
fn held(root: &Path) -> Option<Arc<DrawnDeck>> {
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = read.iter().position(|(kept, _)| kept == root) {
        let found = read.remove(at);
        let deck = Arc::clone(&found.1);
        read.push(found);
        return Some(deck);
    }
    drop(read);
    let last = BROWSED.lock().unwrap_or_else(PoisonError::into_inner);
    last.as_ref()
        .filter(|(kept, _)| kept == root)
        .map(|(_, deck)| Arc::clone(deck))
}

/// Forgets the presentation kept under `root`.
fn forget(root: &Path) {
    READ.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(kept, _)| kept != root);
    let mut last = BROWSED.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref().is_some_and(|(kept, _)| kept == root) {
        *last = None;
    }
}

/// The presentation kept under `root`, to draw its slides at any size.
/// It is read again from its file when it has been put aside since it
/// was opened, which takes a moment.
pub(crate) fn read_deck(root: &Path) -> Option<Arc<DrawnDeck>> {
    if let Some(deck) = held(root) {
        return Some(deck);
    }
    let (path, hash, fonts) = FROM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(kept, _)| kept == root)
        .map(|(_, from)| from.clone())?;
    let cache = root.parent()?.parent()?.parent()?;
    let (pictures, deck) = open(Some(cache), &path, &hash, &fonts, false).ok()?;
    (pictures.root == root).then_some(deck)
}

/// Notes where the presentation kept under `root` was read from.
fn note_source(root: &Path, path: &Path, hash: &str, fonts: &DrawFonts) {
    let mut from = FROM.lock().unwrap_or_else(PoisonError::into_inner);
    from.retain(|(kept, _)| kept != root);
    from.push((
        root.to_owned(),
        (path.to_owned(), hash.to_owned(), fonts.clone()),
    ));
    let extra = from.len().saturating_sub(SOURCES);
    from.drain(..extra);
}

/// Reads presentations for Opal's renderer to draw, keeping what it
/// finds under `cache` (nowhere, and so reading nothing, without one).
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

/// The slides of the file at `path`, read now if they aren't still. None
/// of them is drawn.
pub(crate) fn draw(
    cache: Option<&Path>,
    path: &Path,
    hash: &str,
    fonts: &DrawFonts,
    progress: &Progress,
) -> Result<SlidePictures, ApiError> {
    if progress.stopped() {
        return Err(failed("it was stopped"));
    }
    open(cache, path, hash, fonts, false).map(|(pictures, _)| pictures)
}

/// The slides of the file at `path` and the presentation itself, ready
/// to draw: read now if it isn't still. `browsed` is for a look at its
/// thumbnails, which leaves the presentations being shown as they are.
pub(crate) fn open(
    cache: Option<&Path>,
    path: &Path,
    hash: &str,
    fonts: &DrawFonts,
    browsed: bool,
) -> Result<(SlidePictures, Arc<DrawnDeck>), ApiError> {
    let not_imported = |reason: &str| ApiError::PresentationNotImported {
        file: path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        reason: reason.to_owned(),
    };
    let choices = choices(fonts);
    let Some(kept) = kept_folder(cache, hash) else {
        return Err(failed("there is nowhere to keep the slides"));
    };
    clear_old_rounds(&kept);
    let root = kept.join(folder(hash, &choices, true));
    // One at a time for the same presentation: whoever else asks waits,
    // and then finds it read.
    let turn = turn_for(&root);
    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    let mut kept = read_index(&root);
    // Read while a font was missing: read again once it is here.
    let found = kept.as_ref().is_some_and(|kept| {
        let mut missing = kept.fonts.iter().filter(|font| font.source == "missing");
        let installed = missing
            .clone()
            .next()
            .map(|_| opal_render::fonts::installed_families());
        missing.any(|font| {
            installed
                .iter()
                .flatten()
                .any(|name| name.eq_ignore_ascii_case(&font.name))
        })
    });
    if found {
        forget(&root);
        let _ = std::fs::remove_dir_all(&root);
        kept = None;
    }
    let deck = if let Some(deck) = held(&root) {
        deck
    } else {
        let key = u64::from_str_radix(&hash[..16], 16).unwrap_or_default();
        let deck =
            opal_pptx_draw::deck(path, key, &choices).ok_or_else(|| not_imported("unreadable"))?;
        keep_media(path, &root, &deck, &fonts.linked);
        Arc::new(deck)
    };
    if deck.slides.is_empty() {
        return Err(not_imported("no_slides"));
    }
    let kept = kept.filter(|kept| kept.pages.len() == deck.slides.len());
    let pictures = if let Some(kept) = kept {
        kept
    } else {
        let used = fonts_of(&deck);
        let pages = (0..deck.slides.len())
            .map(|slide| page_name(&root, slide))
            .collect();
        let pages = index(&root, &deck, &used, pages).inspect_err(|_| {
            // Nothing half made is left behind.
            let _ = std::fs::remove_dir_all(&root);
        })?;
        SlidePictures {
            fonts: used,
            ..pictures(root.clone(), pages, deck.missing.clone())
        }
    };
    note_source(&root, path, hash, fonts);
    remember(&root, &deck, browsed);
    Ok((pictures, deck))
}

/// The name of slide `slide` of the presentation kept under `root`: its
/// own, whatever else is kept anywhere, and the same each time.
fn page_name(root: &Path, slide: usize) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"opal drawn slide");
    hasher.update(&ROUND.to_le_bytes());
    if let Some(name) = root.file_name() {
        hasher.update(name.as_encoded_bytes());
    }
    hasher.update(&(slide as u64).to_le_bytes());
    hasher.finalize().to_hex().to_string()
}

/// What the picture of slide `slide` of the presentation kept under
/// `root` is called when `build` of its clicks have played.
pub(crate) fn build_name(root: &Path, slide: usize, build: usize) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"opal drawn build");
    hasher.update(page_name(root, slide).as_bytes());
    hasher.update(&(build as u64).to_le_bytes());
    hasher.finalize().to_hex().to_string()
}

/// The slide of `deck` (kept under `root`) whose picture is called
/// `name`: a whole slide, or one with only some of its clicks played.
fn named<'a>(root: &Path, deck: &'a DrawnDeck, name: &str) -> Option<&'a opal_render::Slide> {
    if let Some(at) = (0..deck.slides.len()).find(|slide| page_name(root, *slide) == name) {
        return deck.slides.get(at);
    }
    deck.builds.iter().enumerate().find_map(|(slide, builds)| {
        let at = (0..builds.len()).find(|build| build_name(root, slide, *build) == name)?;
        builds.get(at)
    })
}

/// For each of `pages`, which slide of the presentation kept under
/// `root` it names, of its `count`: `None` for a page that is another
/// picture, standing in for a slide.
pub(crate) fn places(root: &Path, count: usize, pages: &[String]) -> Vec<Option<usize>> {
    let names: Vec<String> = (0..count).map(|slide| page_name(root, slide)).collect();
    pages
        .iter()
        .enumerate()
        .map(|(at, page)| {
            // Mostly a page is the slide in its own place.
            if names.get(at) == Some(page) {
                return Some(at);
            }
            names.iter().position(|name| name == page)
        })
        .collect()
}

/// The picture named `name` of a slide of the presentation kept under
/// `root` (whole, or with only some of its clicks played), as a PNG
/// file's contents: drawn now, and kept, when it hasn't been. `None`
/// when `name` is no slide of it or it can't be drawn.
pub(crate) fn slide_picture(root: &Path, name: &str) -> Option<Arc<Vec<u8>>> {
    if name.len() != 64 || !name.is_ascii() {
        return None;
    }
    let file = picture(root, name);
    if let Ok(kept) = std::fs::read(&file) {
        return Some(Arc::new(kept));
    }
    let deck = read_deck(root)?;
    let slide = named(root, &deck, name)?;
    let png = crate::media::with_slide_renderer(|renderer| {
        renderer
            .render_slide(slide, size(deck.aspect), HEIGHT)
            .map_err(|error| error.to_string())?
            .to_png_fast()
            .map_err(|error| error.to_string())
    })
    .inspect_err(|error| eprintln!("[opal-output] {}: {error}", file.display()))
    .ok()?;
    // Kept for the next time; it is drawn again if it can't be.
    let partial = file.with_extension("partial");
    let _ = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&partial, &png))
        .and_then(|()| std::fs::rename(&partial, &file));
    Some(Arc::new(png))
}

/// Removes what earlier rounds of drawing kept beside `kept`, this
/// round's folder: once each time Opal runs.
fn clear_old_rounds(kept: &Path) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let Some(beside) = kept.parent().and_then(|all| std::fs::read_dir(all).ok()) else {
            return;
        };
        for entry in beside.flatten() {
            let name = entry.file_name();
            let old = name
                .to_str()
                .and_then(|name| name.strip_prefix("drawn-"))
                .and_then(|round| round.parse::<u32>().ok())
                .is_some_and(|round| round < ROUND);
            if old {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    });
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

/// Writes what was read of `deck` under `root`/// Writes what was drawn of `deck` under `root`: what each slide is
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

/// The folder for a file with this hash drawn with these font choices:/// The folder for a file with this hash drawn with these font choices:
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

/// What was kept under `root` of a presentation read before.
fn read_index(root: &Path) -> Option<SlidePictures> {
    let text = std::fs::read_to_string(root.join("pages.txt")).ok()?;
    let pages: Vec<String> = text.lines().map(str::to_owned).collect();
    let whole = !pages.is_empty() && pages.iter().all(|name| name.len() == 64 && name.is_ascii());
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
    fn what_was_kept_is_read_back_with_no_picture_drawn() {
        let root = std::env::temp_dir().join(format!("opal-drawn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let names = [page_name(&root, 0), page_name(&root, 1)];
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
        // Anything that is no slide's name means reading it again.
        std::fs::write(root.join("pages.txt"), "1\n2").unwrap();
        assert_eq!(read_index(&root), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_slide_has_a_name_of_its_own_that_says_where_it_is() {
        let (one, other) = (Path::new("/cache/drawn/aa"), Path::new("/cache/drawn/bb"));
        let names: Vec<String> = (0..3).map(|slide| page_name(one, slide)).collect();
        assert!(names.iter().all(|name| name.len() == 64));
        assert_ne!(names[0], names[1]);
        // The same slide of another presentation is another picture.
        assert_ne!(names[0], page_name(other, 0));
        assert_eq!(names[0], page_name(one, 0));
        assert_eq!(places(one, 3, &names), [Some(0), Some(1), Some(2)]);
        // Some of its slides, in another order, and one that is another
        // picture standing in.
        let chosen = [names[2].clone(), "f".repeat(64), names[0].clone()];
        assert_eq!(places(one, 3, &chosen), [Some(2), None, Some(0)]);
        // No picture is kept, and nothing is read, for what isn't one.
        assert_eq!(slide_picture(one, "not a name"), None);
        assert_eq!(slide_picture(one, &names[0]), None);
    }

    #[test]
    fn a_slide_part_way_through_its_clicks_has_a_picture_of_its_own() {
        let root = Path::new("/cache/drawn/aa");
        let slide = |words: &str| opal_render::Slide::from_text(words);
        let mut deck = DrawnDeck::default();
        deck.slides = vec![slide("one"), slide("two")];
        deck.builds = vec![
            Vec::new(),
            vec![slide("two, bare"), slide("two, one click")],
        ];
        let stepped = build_name(root, 1, 1);
        assert_eq!(stepped.len(), 64);
        assert_ne!(stepped, page_name(root, 1));
        assert_ne!(stepped, build_name(root, 1, 0));
        assert_ne!(stepped, build_name(root, 0, 1));
        assert_eq!(
            named(root, &deck, &page_name(root, 1)),
            Some(&deck.slides[1])
        );
        assert_eq!(named(root, &deck, &stepped), Some(&deck.builds[1][1]));
        // Not a click the slide has, nor a slide the file has.
        assert_eq!(named(root, &deck, &build_name(root, 1, 2)), None);
        assert_eq!(named(root, &deck, &build_name(root, 0, 0)), None);
        assert_eq!(named(root, &deck, &page_name(root, 2)), None);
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
        // One on the web plays from its address.
        let address = "https://example.com/clips/a.mp4?size=large";
        let on_web = media_file(root, "", Some(address)).unwrap();
        assert_eq!(on_web.to_str(), Some(address));
        assert!(playable(&on_web));
        assert!(!playable(&root.join("media/none.mp4")));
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
        std::fs::create_dir_all(&root).unwrap();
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
        let deck = || Arc::new(DrawnDeck::default());
        for n in 0..=DECKS {
            remember(&root(n), &deck(), false);
        }
        // The oldest has made way; one read again is kept once.
        assert!(read_deck(&root(0)).is_none());
        assert!(read_deck(&root(1)).is_some());
        remember(&root(1), &deck(), false);
        assert!(read_deck(&root(2)).is_some());
        assert!(read_deck(&root(DECKS)).is_some());
        // One looked through for its thumbnails puts none of them aside,
        // and makes way for the next one looked through.
        let browsed = |n: usize| PathBuf::from(format!("/kept-for-thumbnails/{n}"));
        remember(&browsed(0), &deck(), true);
        assert!(read_deck(&browsed(0)).is_some());
        assert!(read_deck(&root(1)).is_some());
        remember(&browsed(1), &deck(), true);
        assert!(read_deck(&browsed(0)).is_none());
        // The one used latest stays longest.
        assert!(read_deck(&root(2)).is_some());
        remember(&root(DECKS + 1), &deck(), false);
        assert!(read_deck(&root(2)).is_some());
        assert!(read_deck(&root(3)).is_none());
    }
}
