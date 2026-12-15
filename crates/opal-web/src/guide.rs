//! The user guide's web view: the guide's pages (written by `opal-guide`)
//! shown in a window of Opal's own. The pages are served from their folder
//! under an address of the guide's own, so the view reads nothing else on
//! the computer; links to other sites go to the computer's browser.

use std::path::{Path, PathBuf};

use raw_window_handle::HasWindowHandle;

pub use crate::songselect::Area;

/// The address scheme the guide's pages are served under (no web view on
/// Linux yet).
#[cfg(any(target_os = "macos", windows))]
const SCHEME: &str = "opal-guide";

/// Where the guide's pages are, as the web view sees them: `WebKit` keeps
/// the scheme, `WebView2` serves it as a `localhost` site of its own.
#[cfg(not(windows))]
const BASE: &str = "opal-guide://localhost/";
#[cfg(windows)]
const BASE: &str = "http://opal-guide.localhost/";

/// The address of the guide's page called `name` (such as
/// `services.html`) in the view.
#[must_use]
pub fn page_url(name: &str) -> String {
    format!("{BASE}{name}")
}

/// Where a link the user follows goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Another place in the guide: the view goes there.
    Guide,
    /// Another site (or an email address): the computer's browser (or
    /// mail app) opens it, and the view stays where it is.
    Outside,
    /// Anywhere else, such as a file on the computer: nothing opens.
    Refused,
}

/// The topic of the guide's page at `url` (`…/services.html#top` is
/// `services`); `None` for the contents or anywhere else.
#[must_use]
pub fn topic_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix(BASE)?;
    let name = rest.split(['#', '?']).next()?;
    let topic = name.strip_suffix(".html")?;
    (!topic.is_empty() && topic != "index").then(|| topic.to_owned())
}

/// Where following `url` goes.
#[must_use]
pub fn link(url: &str) -> Link {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with(BASE) || lower == "about:blank" {
        Link::Guide
    } else if lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
    {
        Link::Outside
    } else {
        Link::Refused
    }
}

/// The file in `folder` that the guide's address `path` (such as
/// `/services.html`) names: only a page's own file name, never another
/// folder or a hidden file.
#[must_use]
pub fn served_file(folder: &Path, path: &str) -> Option<PathBuf> {
    let name = path.trim_start_matches('/');
    let name = if name.is_empty() { "index.html" } else { name };
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (plain
        && !name.starts_with('.')
        && Path::new(name).extension().is_some_and(|ext| ext == "html"))
    .then(|| folder.join(name))
}

/// Light or dark pages, as Opal is set: `None` follows the computer.
pub type Dark = Option<bool>;

/// `dark` as a page's `data-scheme`, or `None` to follow the computer.
#[cfg(any(target_os = "macos", windows, test))]
fn scheme_name(dark: Dark) -> Option<&'static str> {
    dark.map(|dark| if dark { "dark" } else { "light" })
}

/// `page` (a guide page's HTML) marked light or dark as `dark` says.
#[cfg(any(target_os = "macos", windows, test))]
fn with_scheme(page: Vec<u8>, dark: Dark) -> Vec<u8> {
    const TAG: &[u8] = b"<html ";
    let Some(name) = scheme_name(dark) else {
        return page;
    };
    let Some(at) = page.windows(TAG.len()).position(|w| w == TAG) else {
        return page;
    };
    let mark = format!("data-scheme=\"{name}\" ");
    let at = at + TAG.len();
    let mut out = Vec::with_capacity(page.len() + mark.len());
    out.extend_from_slice(&page[..at]);
    out.extend_from_slice(mark.as_bytes());
    out.extend_from_slice(&page[at..]);
    out
}

/// `dark` kept where the page server can read it, from any thread:
/// 0 follows the computer, 1 is light and 2 dark.
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "no web view here yet")
)]
#[derive(Clone, Default)]
struct SharedDark(std::sync::Arc<std::sync::atomic::AtomicU8>);

#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "no web view here yet")
)]
impl SharedDark {
    fn set(&self, dark: Dark) {
        let value = match dark {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        };
        self.0.store(value, std::sync::atomic::Ordering::Relaxed);
    }

    fn get(&self) -> Dark {
        match self.0.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }
}

/// The guide's web view, under Opal's toolbar in its window.
pub struct GuideView {
    #[cfg(any(target_os = "macos", windows))]
    view: crate::Placed,
    /// Whether a page has finished loading.
    #[cfg(any(target_os = "macos", windows))]
    loaded: std::rc::Rc<std::cell::Cell<bool>>,
    /// Light or dark, for each page served.
    #[cfg(any(target_os = "macos", windows))]
    dark: SharedDark,
}

impl std::fmt::Debug for GuideView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuideView").finish_non_exhaustive()
    }
}

#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(clippy::unused_self, reason = "the same calls on every system")
)]
impl GuideView {
    /// Shows `page`, one of the guide's pages, in `window` over `area`.
    /// The other pages are read from its folder as they are followed.
    /// `outside` is called with each link to another site, for the
    /// computer's browser to open. Pages are light or dark as `dark` says.
    ///
    /// # Errors
    ///
    /// When the web view cannot be made, or (on Linux) web pages cannot be
    /// shown at all.
    pub fn open(
        window: &impl HasWindowHandle,
        area: Area,
        page: &Path,
        dark: Dark,
        outside: impl Fn(String) + 'static,
    ) -> Result<Self, String> {
        #[cfg(any(target_os = "macos", windows))]
        {
            let shared = SharedDark::default();
            shared.set(dark);
            let serving = shared.clone();
            let folder = page.parent().ok_or("the page has no folder")?.to_path_buf();
            let name = page
                .file_name()
                .ok_or("the page has no name")?
                .to_string_lossy()
                .into_owned();
            let outside = std::rc::Rc::new(outside);
            let followed = std::rc::Rc::clone(&outside);
            let loaded = std::rc::Rc::new(std::cell::Cell::new(false));
            let finished = std::rc::Rc::clone(&loaded);
            let view = crate::builder()
                .with_url(page_url(&name))
                .with_devtools(false)
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, wry::PageLoadEvent::Finished) {
                        finished.set(true);
                    }
                })
                .with_custom_protocol(SCHEME.to_owned(), move |_, request| {
                    serve(&folder, request.uri().path(), serving.get())
                })
                .with_navigation_handler(move |url| match link(&url) {
                    Link::Guide => true,
                    Link::Outside => {
                        followed(url);
                        false
                    }
                    Link::Refused => false,
                })
                .with_new_window_req_handler(move |url, _| {
                    if link(&url) == Link::Outside {
                        outside(url);
                    }
                    wry::NewWindowResponse::Deny
                });
            let view = crate::Placed::build(view, window, area.spot(), true, true)?;
            Ok(Self {
                view,
                loaded,
                dark: shared,
            })
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (window, area, page, dark, outside);
            Err("web pages can't be shown on this system yet".into())
        }
    }

    /// Goes to `page`, another of the guide's pages (from the same folder).
    pub fn show(&self, page: &Path) {
        let Some(name) = page.file_name() else { return };
        #[cfg(any(target_os = "macos", windows))]
        let _ = self.view.load_url(&page_url(&name.to_string_lossy()));
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = name;
    }

    /// The guide's topic shown now (such as `services`), or `None` for the
    /// contents.
    #[must_use]
    pub fn topic(&self) -> Option<String> {
        #[cfg(any(target_os = "macos", windows))]
        {
            topic_of(&self.view.url().ok()?)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            None
        }
    }

    /// Whether a page has finished loading in the view.
    #[must_use]
    pub fn loaded(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.loaded.get()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }

    /// Makes the pages light or dark as `dark` says: the page shown at
    /// once, and each page served from now on.
    pub fn set_dark(&self, dark: Dark) {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.dark.set(dark);
            let script = match scheme_name(dark) {
                Some(name) => format!("document.documentElement.dataset.scheme = '{name}';"),
                None => "delete document.documentElement.dataset.scheme;".to_owned(),
            };
            let _ = self.view.evaluate_script(&script);
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = dark;
    }

    /// Goes back to the page before.
    pub fn back(&self) {
        #[cfg(any(target_os = "macos", windows))]
        let _ = self.view.go_back();
    }

    /// Goes forward again to the page gone back from.
    pub fn forward(&self) {
        #[cfg(any(target_os = "macos", windows))]
        let _ = self.view.go_forward();
    }

    /// Whether there is a page to go back to, and one to go forward to.
    #[must_use]
    pub fn can_go(&self) -> (bool, bool) {
        #[cfg(any(target_os = "macos", windows))]
        {
            (
                self.view.can_go_back().unwrap_or(false),
                self.view.can_go_forward().unwrap_or(false),
            )
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            (false, false)
        }
    }

    /// Gives the page the keyboard, so it scrolls with the arrow keys.
    pub fn focus(&self) {
        #[cfg(any(target_os = "macos", windows))]
        let _ = self.view.focus();
    }

    /// Moves the page to `area` of its window.
    pub fn place(&self, area: Area) {
        #[cfg(any(target_os = "macos", windows))]
        self.view.place(area.spot());
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = area;
    }
}

/// The answer to the view's request for `path`: the page, or "not found".
#[cfg(any(target_os = "macos", windows))]
fn serve(
    folder: &Path,
    path: &str,
    dark: Dark,
) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let page = served_file(folder, path).and_then(|file| std::fs::read(file).ok());
    let (status, body) = match page {
        Some(page) => (200, with_scheme(page, dark)),
        None => (404, b"Not found".to_vec()),
    };
    wry::http::Response::builder()
        .status(status)
        .header("Content-Type", "text/html; charset=utf-8")
        .body(std::borrow::Cow::Owned(body))
        .unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Owned(Vec::new())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_guide_links_in_the_view() {
        assert_eq!(link(&page_url("services.html")), Link::Guide);
        assert_eq!(
            link(&format!("{}#page", page_url("index.html"))),
            Link::Guide
        );
        assert_eq!(link("about:blank"), Link::Guide);
    }

    #[test]
    fn sends_other_sites_to_the_browser() {
        for url in [
            "https://www.ccli.com/",
            "HTTP://example.org/x",
            "mailto:help@example.org",
        ] {
            assert_eq!(link(url), Link::Outside, "{url}");
        }
        assert_eq!(
            topic_of(&page_url("services.html#top")).as_deref(),
            Some("services")
        );
        assert_eq!(topic_of(&page_url("index.html")), None);
        assert_eq!(topic_of("https://example.com/services.html"), None);
        for url in ["file:///etc/passwd", "javascript:alert(1)", "ftp://x/"] {
            assert_eq!(link(url), Link::Refused, "{url}");
        }
    }

    #[test]
    fn pages_are_marked_light_or_dark_as_opal_is() {
        let page = b"<!doctype html>\n<html lang=\"en-AU\">\n<head>".to_vec();
        assert_eq!(with_scheme(page.clone(), None), page);
        assert_eq!(
            with_scheme(page.clone(), Some(true)),
            b"<!doctype html>\n<html data-scheme=\"dark\" lang=\"en-AU\">\n<head>"
        );
        assert_eq!(
            with_scheme(page, Some(false)),
            b"<!doctype html>\n<html data-scheme=\"light\" lang=\"en-AU\">\n<head>"
        );
        let shared = SharedDark::default();
        for dark in [Some(true), Some(false), None] {
            shared.set(dark);
            assert_eq!(shared.get(), dark);
        }
    }

    #[test]
    fn serves_only_the_guides_pages() {
        let folder = Path::new("/cache/user-guide");
        assert_eq!(
            served_file(folder, "/services.html"),
            Some(folder.join("services.html"))
        );
        assert_eq!(served_file(folder, "/"), Some(folder.join("index.html")));
        for path in [
            "/../secret.html",
            "/sub/page.html",
            "/.index.html.partial",
            "/notes.txt",
            "/%2e%2e/x.html",
        ] {
            assert_eq!(served_file(folder, path), None, "{path}");
        }
    }
}
