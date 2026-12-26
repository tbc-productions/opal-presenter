//! Thumbnails: small pictures of media and presentations, for the library,
//! the media picker, the Service panel and Preview and Live's slide lists
//! (`library.thumbnail`).
//!
//! The library lane says what to picture ([`ThumbnailSource`]: a picture,
//! a frame of a video, a page of a PDF, or a custom slide drawn whole with
//! its theme); a [`ThumbnailPort`] draws it
//! off the core, and the PNG is kept in Opal's cache folder, never in a
//! library:
//!
//! - **Keyed by the file as it is now** (a custom slide, by the item and
//!   its theme as they are now). A thumbnail's name is a hash of
//!   what is pictured (the file's path, its size and when it was last
//!   changed, and the page or moment), so a changed file gets a new one
//!   and an old one is never shown for it.
//! - **Capped.** After thumbnails are made, the folder is trimmed to its
//!   cap, the least recently used going first (using one counts as a
//!   change of its time).
//! - **A few at once.** Half the computer's cores draw at most, so a
//!   long list asking for many never holds up anything else.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use opal_api::{Thumbnail, ThumbnailMissing};

use crate::ports::{ThumbnailPort, ThumbnailSource};

/// The longest side of a thumbnail, in pixels: sharp at twice the size of
/// the largest place one is shown (the library's grid).
pub const LONGEST_SIDE: u32 = 384;

/// How much the cache may hold before the least used are removed.
pub const DEFAULT_CAP: u64 = 256 * 1024 * 1024;

/// Changes when the way thumbnails are drawn changes, so old ones are
/// drawn again.
const VERSION: u32 = 2;

/// How many thumbnails are drawn at once: half the computer's cores
/// (between 2 and 6), so a screenful of new ones arrives quickly while
/// the rest of Opal keeps its share.
fn at_once() -> usize {
    std::thread::available_parallelism().map_or(2, |cores| (cores.get() / 2).clamp(2, 6))
}

/// Thumbnails made between trims of the cache.
const TRIM_EVERY: u32 = 32;

/// The moment of a video its thumbnail shows: where it is set to start,
/// or a little way in (a tenth of the way, at most three seconds), past
/// the black or fade a video often starts with.
pub(crate) fn video_moment(start: Option<f64>, duration: Option<f64>) -> f64 {
    if let Some(start) = start.filter(|s| s.is_finite() && *s > 0.0) {
        return start;
    }
    match duration.filter(|d| d.is_finite() && *d > 0.0) {
        Some(duration) => (duration * 0.1).min(3.0),
        None => 1.0,
    }
}

/// What to picture for an item, as the library lane works it out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ThumbnailPlan {
    /// Draw this.
    Draw(ThumbnailSource),
    /// There is nothing to draw, for this reason.
    None(ThumbnailMissing),
}

/// The thumbnail cache and what draws for it.
pub(crate) struct Thumbnails {
    cache: Option<ThumbnailCache>,
    port: Arc<dyn ThumbnailPort>,
    drawing: tokio::sync::Semaphore,
    made: std::sync::atomic::AtomicU32,
}

impl std::fmt::Debug for Thumbnails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumbnails")
            .field("cache", &self.cache)
            .finish_non_exhaustive()
    }
}

impl Thumbnails {
    pub(crate) fn new(dir: Option<PathBuf>, port: Arc<dyn ThumbnailPort>) -> Self {
        Self {
            cache: dir.map(|dir| ThumbnailCache::new(dir, DEFAULT_CAP)),
            port,
            drawing: tokio::sync::Semaphore::new(at_once()),
            made: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// The thumbnail for `plan`, drawn now if it isn't cached. Runs the
    /// drawing on `runtime`'s blocking threads.
    pub(crate) async fn get(
        self: &Arc<Self>,
        plan: ThumbnailPlan,
        runtime: &tokio::runtime::Handle,
    ) -> Thumbnail {
        let source = match plan {
            ThumbnailPlan::Draw(source) => source,
            ThumbnailPlan::None(reason) => return Thumbnail::none(reason),
        };
        let Some(cache) = &self.cache else {
            return Thumbnail::none(ThumbnailMissing::NoPicture);
        };
        let Some(key) = cache_key(&source) else {
            return Thumbnail::none(ThumbnailMissing::FileMissing);
        };
        let file = cache.path(&key);
        let found = file.clone();
        if let Ok(Some(thumbnail)) = runtime.spawn_blocking(move || cached(&found)).await {
            return thumbnail;
        }
        let Ok(_permit) = self.drawing.acquire().await else {
            return Thumbnail::none(ThumbnailMissing::Unreadable);
        };
        let this = Arc::clone(self);
        let drawn = runtime
            .spawn_blocking(move || {
                // Another request may have drawn it while this one waited.
                if let Some(thumbnail) = cached(&file) {
                    return thumbnail;
                }
                let Some(cache) = &this.cache else {
                    return Thumbnail::none(ThumbnailMissing::NoPicture);
                };
                let thumbnail = match this.port.draw(&source, LONGEST_SIDE) {
                    Ok(drawn) => cache.store(&key, &drawn.png).map_or_else(
                        |error| {
                            eprintln!("[opal-core] a thumbnail was not kept: {error}");
                            Thumbnail::none(ThumbnailMissing::Unreadable)
                        },
                        |path| Thumbnail {
                            path: Some(path.to_string_lossy().into_owned()),
                            width: drawn.width,
                            height: drawn.height,
                            missing: None,
                        },
                    ),
                    Err(problem) => {
                        eprintln!("[opal-core] no thumbnail for {source:?}: {problem}");
                        Thumbnail::none(ThumbnailMissing::Unreadable)
                    }
                };
                let made = this.made.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if made % TRIM_EVERY == TRIM_EVERY - 1 {
                    cache.trim();
                }
                thumbnail
            })
            .await;
        drawn.unwrap_or(Thumbnail::none(ThumbnailMissing::Unreadable))
    }
}

impl Thumbnails {
    /// The folder for print previews' pages, in the cache. `None` without
    /// a cache.
    pub(crate) fn print_dir(&self) -> Option<PathBuf> {
        self.cache.as_ref().map(|cache| cache.dir.join("print"))
    }

    /// Draws every page of the PDF at `pdf`, longest side `longest`, as
    /// PNG files in `dir`, replacing the last preview's. Each file has a
    /// new name, so a picture shown before is never mistaken for it.
    pub(crate) fn draw_pages(&self, pdf: &Path, dir: &Path, longest: u32) -> Vec<Thumbnail> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|e| e == "png") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let mut pages = Vec::new();
        for page in 0..MAX_PRINT_PAGES {
            let source = ThumbnailSource::PdfPage {
                path: pdf.to_path_buf(),
                page,
            };
            let Ok(drawn) = self.port.draw(&source, longest) else {
                break;
            };
            let file = dir.join(format!("page-{stamp}-{}.png", page + 1));
            if std::fs::write(&file, &drawn.png).is_err() {
                break;
            }
            pages.push(Thumbnail {
                path: Some(file.to_string_lossy().into_owned()),
                width: drawn.width,
                height: drawn.height,
                missing: None,
            });
        }
        pages
    }
}

/// The most pages a print preview draws.
const MAX_PRINT_PAGES: u32 = 200;

/// A thumbnail already in the cache, its use noted.
fn cached(file: &Path) -> Option<Thumbnail> {
    use std::io::Read as _;
    // Only the header: the interface reads the picture itself.
    let mut header = [0; 24];
    std::fs::File::open(file)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    let (width, height) = png_size(&header)?;
    // Used now: it is kept longer than ones not used for a while.
    if let Ok(handle) = std::fs::File::options().append(true).open(file) {
        let _ = handle.set_modified(SystemTime::now());
    }
    Some(Thumbnail {
        path: Some(file.to_string_lossy().into_owned()),
        width,
        height,
        missing: None,
    })
}

/// A PNG's width and height, from its header.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let number =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((number(16), number(20))).filter(|(w, h)| *w > 0 && *h > 0)
}

/// The cache key for `source`: a hash of what is pictured and the file as
/// it is now. `None` when the file is not there.
pub(crate) fn cache_key(source: &ThumbnailSource) -> Option<String> {
    let (kind, path, detail) = match source {
        ThumbnailSource::Picture(path) => ("picture", path, String::new()),
        ThumbnailSource::Video { path, at } => ("video", path, format!("{at:.3}")),
        ThumbnailSource::PdfPage { path, page } => ("pdf", path, page.to_string()),
        ThumbnailSource::DrawnSlide { path, slide, fonts } => {
            ("drawn", path, format!("{slide} {fonts:?}"))
        }
        ThumbnailSource::Slide(slide) => return Some(slide_key(slide)),
    };
    let meta = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    let changed = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let mut hasher = blake3::Hasher::new();
    hasher.update(
        format!(
            "{VERSION}\n{kind}\n{}\n{}\n{changed}\n{detail}\n{LONGEST_SIDE}",
            path.display(),
            meta.len()
        )
        .as_bytes(),
    );
    Some(hasher.finalize().to_hex().to_string())
}

/// The cache key for a custom slide: a hash of the item and its theme as
/// they are now (any change to either draws it again), which slide, and
/// its background video's file.
fn slide_key(slide: &crate::ports::SlideThumbnail) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(format!("{VERSION}\nslide\n{}\n{LONGEST_SIDE}\n", slide.index).as_bytes());
    hasher.update(slide.root.to_string_lossy().as_bytes());
    hasher.update(b"\n");
    hasher.update(&slide.item.to_canonical_bytes());
    hasher.update(b"\n");
    if let Some(theme) = &slide.theme {
        hasher.update(&theme.to_canonical_bytes());
    }
    if let Some((path, at)) = &slide.video {
        let changed = std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        hasher.update(format!("\n{}\n{changed}\n{at:.3}", path.display()).as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

/// The folder thumbnails are kept in.
#[derive(Debug, Clone)]
pub(crate) struct ThumbnailCache {
    dir: PathBuf,
    cap: u64,
}

impl ThumbnailCache {
    pub(crate) const fn new(dir: PathBuf, cap: u64) -> Self {
        Self { dir, cap }
    }

    /// Where the thumbnail with `key` is kept: `<first two>/<key>.png`.
    pub(crate) fn path(&self, key: &str) -> PathBuf {
        self.dir.join(&key[..2]).join(format!("{key}.png"))
    }

    /// Keeps `png` as the thumbnail with `key`, written whole (to a
    /// temporary file first), and returns where.
    pub(crate) fn store(&self, key: &str, png: &[u8]) -> std::io::Result<PathBuf> {
        let path = self.path(key);
        let folder = path.parent().unwrap_or(&self.dir);
        std::fs::create_dir_all(folder)?;
        let partial = folder.join(format!(".{key}.{}.part", std::process::id()));
        std::fs::write(&partial, png)?;
        std::fs::rename(&partial, &path)?;
        Ok(path)
    }

    /// Removes the least recently used thumbnails until the cache holds
    /// at most three quarters of its cap, if it holds more than the cap.
    pub(crate) fn trim(&self) {
        let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let Ok(folders) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for folder in folders.flatten() {
            let Ok(entries) = std::fs::read_dir(folder.path()) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_file() {
                    let used = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    files.push((used, meta.len(), entry.path()));
                }
            }
        }
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        if total <= self.cap {
            return;
        }
        files.sort_by_key(|(used, _, _)| *used);
        let goal = self.cap / 4 * 3;
        for (_, size, path) in files {
            if total <= goal {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::DrawnThumbnail;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "opal-core-thumbnails-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A 3 × 2 PNG header and nothing else: enough to be measured.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    /// Draws every source as a 3 × 2 picture, counting how often.
    struct Counting(std::sync::atomic::AtomicUsize);

    impl ThumbnailPort for Counting {
        fn draw(&self, source: &ThumbnailSource, longest: u32) -> Result<DrawnThumbnail, String> {
            assert_eq!(longest, LONGEST_SIDE);
            if let ThumbnailSource::Video { path, .. } = source
                && path.extension().is_some_and(|e| e == "bad")
            {
                return Err("not a video".into());
            }
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(DrawnThumbnail {
                width: 3,
                height: 2,
                png: png(3, 2),
            })
        }
    }

    #[test]
    fn the_key_follows_the_file_and_what_is_pictured() {
        let dir = TempDir::new("key");
        let file = dir.0.join("sunrise.png");
        std::fs::write(&file, b"one").unwrap();
        let picture = ThumbnailSource::Picture(file.clone());
        let key = cache_key(&picture).unwrap();
        assert_eq!(key.len(), 64);
        assert_eq!(cache_key(&picture), Some(key.clone()), "the same file");
        // Another page or moment of the same file is another picture.
        let page = |page| ThumbnailSource::PdfPage {
            path: file.clone(),
            page,
        };
        assert_ne!(cache_key(&page(0)), cache_key(&page(1)));
        assert_ne!(cache_key(&page(0)), Some(key.clone()));
        let video = |at| ThumbnailSource::Video {
            path: file.clone(),
            at,
        };
        assert_ne!(cache_key(&video(1.0)), cache_key(&video(2.0)));

        // A changed file (here a different length) gets a new key.
        std::fs::write(&file, b"two, longer").unwrap();
        assert_ne!(cache_key(&picture), Some(key.clone()));
        // So does one changed in place, by its time.
        let now = cache_key(&picture).unwrap();
        std::fs::File::options()
            .append(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(60))
            .unwrap();
        assert_ne!(cache_key(&picture), Some(now));
    }

    #[test]
    fn a_missing_file_has_no_key() {
        let dir = TempDir::new("missing");
        assert_eq!(
            cache_key(&ThumbnailSource::Picture(dir.0.join("gone.png"))),
            None
        );
        // Nor does a folder.
        assert_eq!(cache_key(&ThumbnailSource::Picture(dir.0.clone())), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn thumbnails_are_drawn_once_and_again_when_the_file_changes() {
        let dir = TempDir::new("drawn");
        let file = dir.0.join("sunrise.png");
        std::fs::write(&file, b"one").unwrap();
        let port = Arc::new(Counting(std::sync::atomic::AtomicUsize::new(0)));
        let thumbnails = Arc::new(Thumbnails::new(Some(dir.0.join("cache")), port.clone()));
        let runtime = tokio::runtime::Handle::current();
        let plan = ThumbnailPlan::Draw(ThumbnailSource::Picture(file.clone()));

        let first = thumbnails.get(plan.clone(), &runtime).await;
        assert_eq!((first.width, first.height, first.missing), (3, 2, None));
        let kept = PathBuf::from(first.path.clone().unwrap());
        assert!(kept.starts_with(dir.0.join("cache")), "{kept:?}");
        assert!(kept.is_file());
        // Asked again: from the cache, not drawn again.
        assert_eq!(thumbnails.get(plan.clone(), &runtime).await, first);
        assert_eq!(port.0.load(std::sync::atomic::Ordering::SeqCst), 1);

        // The file changes: drawn again, to a new file.
        std::fs::write(&file, b"changed").unwrap();
        let again = thumbnails.get(plan.clone(), &runtime).await;
        assert_eq!(port.0.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_ne!(again.path, first.path);

        // A missing file, an undrawable one, and nothing to draw.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            thumbnails.get(plan, &runtime).await,
            Thumbnail::none(ThumbnailMissing::FileMissing)
        );
        let bad = dir.0.join("clip.bad");
        std::fs::write(&bad, b"?").unwrap();
        let video = ThumbnailPlan::Draw(ThumbnailSource::Video { path: bad, at: 1.0 });
        assert_eq!(
            thumbnails.get(video, &runtime).await,
            Thumbnail::none(ThumbnailMissing::Unreadable)
        );
        assert_eq!(
            thumbnails
                .get(ThumbnailPlan::None(ThumbnailMissing::NoPicture), &runtime)
                .await,
            Thumbnail::none(ThumbnailMissing::NoPicture)
        );
    }

    #[test]
    fn trimming_removes_the_least_recently_used_first() {
        let dir = TempDir::new("trim");
        // Room for four 100-byte thumbnails; trimmed to three.
        let cache = ThumbnailCache::new(dir.0.clone(), 400);
        let start = SystemTime::now() - std::time::Duration::from_secs(3600);
        let mut paths = Vec::new();
        for i in 0..6u64 {
            let key = format!("{i:02}{}", "a".repeat(62));
            let path = cache.store(&key, &[0; 100]).unwrap();
            std::fs::File::options()
                .append(true)
                .open(&path)
                .unwrap()
                .set_modified(start + std::time::Duration::from_secs(i * 60))
                .unwrap();
            paths.push(path);
        }
        // The oldest is used now, so it is kept.
        assert!(cached(&paths[0]).is_none(), "not a PNG, so not a thumbnail");
        std::fs::File::options()
            .append(true)
            .open(&paths[0])
            .unwrap()
            .set_modified(SystemTime::now())
            .unwrap();
        cache.trim();
        let kept: Vec<bool> = paths.iter().map(|p| p.is_file()).collect();
        assert_eq!(kept, [true, false, false, false, true, true]);
        // Under the cap, nothing goes.
        cache.trim();
        assert_eq!(paths.iter().filter(|p| p.is_file()).count(), 3);
    }

    #[test]
    fn png_sizes_come_from_the_header() {
        assert_eq!(png_size(&png(640, 360)), Some((640, 360)));
        assert_eq!(png_size(b"not a png"), None);
        assert_eq!(png_size(&png(0, 10)), None);
    }
}
