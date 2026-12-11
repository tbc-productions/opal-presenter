//! The SongSelect window: CCLI's SongSelect site in a web view, where the
//! user signs in and downloads songs as usual. Each finished download is
//! handed on for importing; nothing else is taken from the site.

use std::path::{Path, PathBuf};

use raw_window_handle::HasWindowHandle;

/// Where the window starts.
pub const SONGSELECT_URL: &str = "https://songselect.ccli.com/";

/// Whether `url` is one song's page (`/songs/<number>/…`), where the song
/// can be downloaded.
#[must_use]
pub fn is_song_page(url: &str) -> bool {
    let path = url.split_once("://").map_or(url, |(_, rest)| {
        rest.find('/').map_or("", |slash| &rest[slash..])
    });
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    segments.any(|segment| segment == "songs")
        && segments
            .next()
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

/// Where a download from `url`, suggested as `suggested`, is saved in
/// `folder`: the suggested file name, made safe, or a name of its own.
#[must_use]
pub fn download_path(folder: &Path, suggested: &Path, url: &str) -> PathBuf {
    let name = suggested
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|| {
            url.split(['?', '#'])
                .next()
                .and_then(|path| path.rsplit('/').next())
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '\0' => '_',
            c => c,
        })
        .collect();
    let safe = safe.trim_start_matches('.').trim();
    folder.join(if safe.is_empty() { "song.txt" } else { safe })
}

/// The SongSelect web view, filling its window.
pub struct SongSelect {
    #[cfg(any(target_os = "macos", windows))]
    view: crate::Placed,
}

impl std::fmt::Debug for SongSelect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongSelect").finish_non_exhaustive()
    }
}

impl SongSelect {
    /// Opens `url` (normally [`SONGSELECT_URL`]) in `window`, over `area`.
    /// Downloads are saved in `folder`, and `downloaded` is called with
    /// each finished one.
    ///
    /// # Errors
    ///
    /// When the web view cannot be made, or (on Linux) web pages cannot be
    /// shown at all.
    pub fn open(
        window: &impl HasWindowHandle,
        area: Area,
        url: &str,
        folder: PathBuf,
        downloaded: impl Fn(PathBuf) + 'static,
    ) -> Result<Self, String> {
        #[cfg(any(target_os = "macos", windows))]
        {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            // Where each download was sent, by address: the finished
            // handler is not always told (WebKit doesn't say).
            let sent = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::<
                String,
                PathBuf,
            >::new()));
            let started = std::rc::Rc::clone(&sent);
            let view = crate::builder()
                .with_url(url)
                .with_devtools(false)
                .with_navigation_handler(|url| crate::allowed(&url))
                .with_download_started_handler(move |url, path| {
                    *path = download_path(&folder, path, &url);
                    started.borrow_mut().insert(url, path.clone());
                    true
                })
                .with_download_completed_handler(move |url, path, done| {
                    let path = path.or_else(|| sent.borrow_mut().remove(&url));
                    if done && let Some(path) = path {
                        downloaded(path);
                    }
                });
            let view = crate::Placed::build(view, window, area.spot(), true, true)?;
            Ok(Self { view })
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (window, area, url, folder, downloaded);
            Err("web pages can't be shown on this system yet".into())
        }
    }

    /// Moves the page to `area` of its window.
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn place(&self, area: Area) {
        #[cfg(any(target_os = "macos", windows))]
        self.view.place(area.spot());
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = area;
    }

    /// The address of the page shown, including moves within the site
    /// that load no new page.
    #[must_use]
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn url(&self) -> Option<String> {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.view.url().ok()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            None
        }
    }
}

/// Where the page sits in its window, in physical pixels: the window's
/// width, from `top` down to `bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// The window's width.
    pub width: u32,
    /// The page's top edge, below anything Opal shows above it.
    pub top: u32,
    /// The page's bottom edge: the window's height.
    pub bottom: u32,
}

impl Area {
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn spot(self) -> crate::Spot {
        crate::Spot {
            x: 0,
            y: self.top,
            width: self.width,
            height: self.bottom.saturating_sub(self.top),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_song_pages() {
        for url in [
            "https://songselect.ccli.com/songs/6016351",
            "https://songselect.ccli.com/songs/6016351/10000-reasons-bless-the-lord",
            "https://songselect.ccli.com/songs/6016351/10000-reasons/viewlyrics?x=1",
        ] {
            assert!(is_song_page(url), "{url}");
        }
        for url in [
            "https://songselect.ccli.com/",
            "https://songselect.ccli.com/search/results?search=reasons",
            "https://songselect.ccli.com/songs",
            "https://songselect.ccli.com/setlists/12",
            "https://profile.ccli.com/account/signin?returnUrl=/songs/6016351",
        ] {
            assert!(!is_song_page(url), "{url}");
        }
    }

    #[test]
    fn downloads_get_safe_names() {
        let folder = Path::new("/cache/songselect");
        assert_eq!(
            download_path(
                folder,
                Path::new("/Users/me/Downloads/amazing-grace.txt"),
                "x"
            ),
            folder.join("amazing-grace.txt")
        );
        assert_eq!(
            download_path(
                folder,
                Path::new(""),
                "https://songselect.ccli.com/songs/22025/lyrics.chordpro?x=1"
            ),
            folder.join("lyrics.chordpro")
        );
        assert_eq!(
            download_path(folder, Path::new("..hidden"), "x"),
            folder.join("hidden")
        );
        assert_eq!(
            download_path(folder, Path::new(""), "https://example.org/"),
            folder.join("song.txt")
        );
    }
}
