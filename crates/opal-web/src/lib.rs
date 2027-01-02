//! Web page items, the SongSelect sign-in window and the user guide's view.
//!
//! A web page item is shown with the system's own web view (`WebKit` on
//! macOS, `WebView2` on Windows), laid over an output window as a child of
//! it, so the page covers the output's slides until something else goes
//! live. Pages are never part of the slide path: slides stay native.
//!
//! Web views belong to the thread that made them, which must be the window
//! thread, so [`WebPages`] is kept there (one per output) and is not
//! `Send`. On Linux, pages are not shown yet: [`WebPages::show`] says so.

use raw_window_handle::HasWindowHandle;

mod edit;
pub mod guide;
#[cfg(windows)]
mod host;
mod snapshot;
pub mod songselect;

pub use edit::{Edit, edit_page};
pub use snapshot::Snapshot;

/// A page to show.
#[derive(Debug, Clone, PartialEq)]
pub struct WebPage {
    /// Its address: `https` or `http` only.
    pub url: String,
    /// How much to magnify it: 1 is the page's own size.
    pub zoom: f64,
}

/// What to do to the video on a page shown live: Opal's own play, pause
/// and restart (and the rest of `live.control_media`) reach the page's
/// main video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageMedia {
    /// Play on from where it is.
    Play,
    /// Hold where it is.
    Pause,
    /// Play from the start.
    Restart,
    /// Back to the start, paused.
    Stop,
    /// To this many seconds from the start.
    Seek(f64),
    /// How loud, from 0 to 1.
    Volume(f64),
    /// Play it again from the start when it ends (`true`) or not.
    Looped(bool),
}

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
impl PageMedia {
    /// The script that does it, to the largest video on the page (an
    /// advert or a preview is smaller).
    fn script(self) -> String {
        let (action, value) = match self {
            Self::Play => ("play", 0.0),
            Self::Pause => ("pause", 0.0),
            Self::Restart => ("restart", 0.0),
            Self::Stop => ("stop", 0.0),
            Self::Seek(seconds) => ("seek", finite(seconds).max(0.0)),
            Self::Volume(volume) => ("volume", finite(volume).clamp(0.0, 1.0)),
            Self::Looped(looped) => ("loop", if looped { 1.0 } else { 0.0 }),
        };
        format!("({PAGE_MEDIA_SCRIPT})({action:?}, {value});")
    }
}

/// Where the video on a page shown live has got: what Live's media strip
/// shows for it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct PageProgress {
    /// Seconds played.
    pub seconds: f64,
    /// How long it plays, in seconds, or `None` while not known (such as a
    /// live stream).
    pub duration: Option<f64>,
    /// How loud it is, from 0 to 1 (0 when muted).
    pub volume: f64,
    /// Whether it is paused.
    pub paused: bool,
    /// Whether it plays again from the start when it ends.
    pub looped: bool,
}

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
impl PageProgress {
    /// Reads what [`PAGE_PROGRESS_SCRIPT`] answers, as the web view gives
    /// it (JSON): `None` for a page without a video, or anything else.
    fn parse(json: &str) -> Option<Self> {
        let progress: Self = serde_json::from_str::<Option<Self>>(json).ok()??;
        let sound = |value: f64| finite(value).clamp(0.0, 1.0);
        Some(Self {
            seconds: finite(progress.seconds).max(0.0),
            duration: progress
                .duration
                .filter(|duration| duration.is_finite() && *duration > 0.0),
            volume: sound(progress.volume),
            ..progress
        })
    }
}

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
/// Answers where the page's largest video has got (the one Opal plays and
/// pauses), or null without one.
const PAGE_PROGRESS_SCRIPT: &str = r#"(() => {
  const video = Array.from(document.querySelectorAll("video"))
    .sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  if (!video) return null;
  return {
    seconds: video.currentTime || 0,
    duration: isFinite(video.duration) ? video.duration : null,
    volume: video.muted ? 0 : video.volume,
    paused: video.paused,
    looped: video.loop,
  };
})()"#;

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
/// Acts on the page's largest video: `action` as [`PageMedia::script`]
/// names it, with its number.
const PAGE_MEDIA_SCRIPT: &str = r#"function (action, value) {
  const video = Array.from(document.querySelectorAll("video"))
    .sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  if (!video) return;
  const play = () => { const playing = video.play(); if (playing) playing.catch(() => {}); };
  switch (action) {
    case "play": play(); break;
    case "pause": video.pause(); break;
    case "restart": video.currentTime = 0; play(); break;
    case "stop": video.pause(); video.currentTime = 0; break;
    case "seek": video.currentTime = value; break;
    case "volume": video.muted = false; video.volume = value; break;
    case "loop": video.loop = value > 0; break;
  }
}"#;

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
/// On a YouTube video's page, shows only the video, filling the screen,
/// as the page's own full screen (F) would, without YouTube's controls,
/// titles or captions over it: Opal plays, pauses and restarts it instead.
/// Everything beside the player, at every level up to the page, is hidden,
/// and hidden again as YouTube rebuilds the page or moves the player.
const YOUTUBE_FILL_SCRIPT: &str = r#"(() => {
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
  const css = `
    html, body { overflow: hidden !important; background: #000 !important; }
    [data-opal-aside] { display: none !important; }
    [data-opal-path] {
      position: static !important; transform: none !important; filter: none !important;
      contain: none !important; overflow: visible !important; z-index: auto !important;
    }
    #movie_player {
      position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important;
      z-index: 2147483647 !important; background: #000 !important;
    }
    #movie_player > :not(.html5-video-container) { display: none !important; }
    #movie_player .html5-video-container { position: absolute !important; inset: 0 !important; }
    #movie_player video {
      position: absolute !important; left: 0 !important; top: 0 !important;
      width: 100vw !important; height: 100vh !important; object-fit: contain !important;
    }
  `;
  const style = () => {
    if (document.getElementById("opal-fill") || !document.documentElement) return;
    const sheet = document.createElement("style");
    sheet.id = "opal-fill";
    sheet.textContent = css;
    (document.head || document.documentElement).appendChild(sheet);
  };
  const mark = () => {
    style();
    const found = document.getElementById("movie_player");
    if (!found || !document.body) return;
    // Marked afresh each time: YouTube moves the player between
    // containers (as for its theatre view).
    for (const old of document.querySelectorAll("[data-opal-path]")) old.removeAttribute("data-opal-path");
    for (const old of document.querySelectorAll("[data-opal-aside]")) old.removeAttribute("data-opal-aside");
    for (let node = found; node && node !== document.documentElement; node = node.parentElement) {
      const parent = node.parentElement;
      if (!parent) break;
      if (node !== found) node.setAttribute("data-opal-path", "");
      for (const other of parent.children) {
        if (other !== node && !["STYLE", "SCRIPT", "LINK", "HEAD"].includes(other.tagName)) {
          other.setAttribute("data-opal-aside", "");
        }
      }
    }
    window.dispatchEvent(new Event("resize"));
  };
  let waiting = false;
  const soon = () => {
    if (waiting) return;
    waiting = true;
    setTimeout(() => { waiting = false; mark(); }, 250);
  };
  const watch = () => {
    mark();
    new MutationObserver(soon).observe(document.documentElement, { childList: true, subtree: true });
  };
  style();
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", watch);
  else watch();
})();"#;

/// Whether web pages can be shown on this system.
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", windows));

/// Whether a page, or a frame in it, may go to `url`: web addresses and
/// the blank and in-page frames sites build for themselves (sign-in checks
/// such as Cloudflare's need these), never files or scripts.
#[must_use]
pub fn allowed(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("blob:https://")
        || lower.starts_with("blob:http://")
        || lower == "about:blank"
        || lower == "about:srcdoc"
}

/// How web views introduce themselves to sites. On macOS, `WebKit` leaves
/// out the Safari version that Safari itself sends, so sites that check
/// for a supported browser (`SongSelect` among them) turn it away; this
/// adds the version of the Safari installed alongside it.
#[cfg(target_os = "macos")]
fn user_agent() -> String {
    let version = std::fs::read_to_string("/Applications/Safari.app/Contents/Info.plist")
        .ok()
        .and_then(|plist| plist_string(&plist, "CFBundleShortVersionString"))
        .filter(|version| {
            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .unwrap_or_else(|| "26.0".to_owned());
    format!(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
         (KHTML, like Gecko) Version/{version} Safari/605.1.15"
    )
}

/// The string stored under `key` in an XML property list.
#[cfg(any(target_os = "macos", test))]
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let after_key = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = after_key.find("<string>")? + "<string>".len();
    let end = after_key[start..].find("</string>")?;
    Some(after_key[start..start + end].trim().to_owned())
}

/// A web view builder set up the way every Opal web view starts.
#[cfg(any(target_os = "macos", windows))]
fn builder<'a>() -> wry::WebViewBuilder<'a> {
    let builder = wry::WebViewBuilder::new();
    #[cfg(target_os = "macos")]
    let builder = builder.with_user_agent(user_agent());
    builder
}

/// Where a web view sits in its window, in physical pixels from the top
/// left of the window's inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Spot {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[cfg_attr(
    target_os = "linux",
    allow(dead_code, reason = "pages are not shown on Linux yet")
)]
impl Spot {
    #[cfg(target_os = "macos")]
    fn rect(self) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(self.x, self.y).into(),
            size: wry::dpi::PhysicalSize::new(self.width, self.height).into(),
        }
    }

    #[cfg(windows)]
    fn place(self) -> host::Place {
        let whole = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
        host::Place {
            x: whole(self.x),
            y: whole(self.y),
            width: whole(self.width),
            height: whole(self.height),
        }
    }
}

/// A web view laid over part of an Opal window. On macOS it is a view
/// inside the window. On Windows it has a borderless window of its own
/// kept over that part ([`host`]), since what Opal draws in its windows
/// would cover a window inside them.
#[cfg(any(target_os = "macos", windows))]
pub(crate) struct Placed {
    // The view closes before its window.
    view: wry::WebView,
    #[cfg(windows)]
    host: host::Host,
    /// The editing keys, for a page that takes the keyboard.
    #[cfg(target_os = "macos")]
    _keys: Option<edit::EditKeys>,
}

#[cfg(any(target_os = "macos", windows))]
impl Placed {
    /// Makes the view from `builder` over `spot` in `window`. One that may
    /// `activate` takes the keyboard when clicked; an output's page never
    /// does.
    fn build(
        builder: wry::WebViewBuilder<'_>,
        window: &impl HasWindowHandle,
        spot: Spot,
        activate: bool,
        visible: bool,
    ) -> Result<Self, String> {
        let builder = builder.with_visible(visible);
        #[cfg(windows)]
        {
            let host = host::Host::new(window, spot.place(), activate, visible)?;
            // Not a child: the view fills its own window, and follows it as
            // it resizes and takes the keyboard.
            let view = builder.build(&host).map_err(|e| e.to_string())?;
            Ok(Self { view, host })
        }
        #[cfg(target_os = "macos")]
        {
            let view = builder
                .with_bounds(spot.rect())
                .build_as_child(window)
                .map_err(|e| e.to_string())?;
            Ok(Self {
                view,
                _keys: activate.then(edit::EditKeys::watch),
            })
        }
    }

    /// Moves the view to `spot` of its window.
    fn place(&self, spot: Spot) {
        #[cfg(windows)]
        self.host.place(spot.place());
        #[cfg(target_os = "macos")]
        let _ = self.view.set_bounds(spot.rect());
    }

    /// Shows or hides the view, keeping its page loaded.
    fn set_visible(&self, visible: bool) -> Result<(), String> {
        self.view.set_visible(visible).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        self.host.set_shown(visible);
        Ok(())
    }
}

#[cfg(any(target_os = "macos", windows))]
impl std::ops::Deref for Placed {
    type Target = wry::WebView;

    fn deref(&self) -> &wry::WebView {
        &self.view
    }
}

/// The page shown over one output window, if any.
#[derive(Default)]
pub struct WebPages {
    #[cfg(any(target_os = "macos", windows))]
    shown: Option<Shown>,
    /// Whether this system has said it can't show pages, so it says it
    /// once rather than on every slide.
    #[cfg(not(any(target_os = "macos", windows)))]
    refused: bool,
}

#[cfg(any(target_os = "macos", windows))]
struct Shown {
    view: Placed,
    page: WebPage,
    visible: bool,
}

impl std::fmt::Debug for WebPages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebPages").finish_non_exhaustive()
    }
}

impl WebPages {
    /// Shows `page` over `window`, sized `size` (in physical pixels), or no
    /// page. Hidden (`visible` false) keeps the page loaded but out of
    /// sight, as when the output is blanked. Showing the page already shown
    /// changes nothing, so this can be called on every slide change.
    ///
    /// # Errors
    ///
    /// When the web view cannot be made, or (on Linux) pages cannot be
    /// shown at all.
    pub fn show(
        &mut self,
        window: &impl HasWindowHandle,
        size: (u32, u32),
        page: Option<&WebPage>,
        visible: bool,
    ) -> Result<(), String> {
        #[cfg(any(target_os = "macos", windows))]
        {
            let Some(page) = page else {
                self.shown = None;
                return Ok(());
            };
            match &mut self.shown {
                Some(shown) if shown.page.url == page.url => {
                    if (shown.page.zoom - page.zoom).abs() > f64::EPSILON {
                        shown.view.zoom(page.zoom).map_err(|e| e.to_string())?;
                        shown.page.zoom = page.zoom;
                    }
                    if shown.visible != visible {
                        shown.view.set_visible(visible)?;
                        shown.visible = visible;
                    }
                }
                _ => {
                    // The old page goes first, so two never play sound at once.
                    self.shown = None;
                    let mut view = builder();
                    if opal_model::presentation::is_youtube_video(&page.url) {
                        view = view.with_initialization_script(YOUTUBE_FILL_SCRIPT);
                    }
                    let view = view
                        .with_url(page.url.clone())
                        .with_focused(false)
                        .with_autoplay(true)
                        .with_devtools(false)
                        .with_back_forward_navigation_gestures(false)
                        // Links may go to other web pages, never to files.
                        .with_navigation_handler(|url| allowed(&url))
                        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
                    let view = Placed::build(view, window, whole_window(size), false, visible)?;
                    if (page.zoom - 1.0).abs() > f64::EPSILON {
                        view.zoom(page.zoom).map_err(|e| e.to_string())?;
                    }
                    self.shown = Some(Shown {
                        view,
                        page: page.clone(),
                        visible,
                    });
                }
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (window, size, visible);
            match page {
                Some(_) if !self.refused => {
                    self.refused = true;
                    Err("web pages can't be shown on this system yet".into())
                }
                _ => Ok(()),
            }
        }
    }

    /// Fits the page to the window's new size.
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn resize(&self, size: (u32, u32)) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(shown) = &self.shown {
            shown.view.place(whole_window(size));
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = size;
    }

    /// Does `media` to the video on the page shown, if there is one.
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn control(&self, media: PageMedia) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(shown) = &self.shown {
            let _ = shown.view.evaluate_script(&media.script());
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = media;
    }

    /// Asks for a picture of the page shown, at most `widest` pixels
    /// across, as it is on the screen. `done` gets it on this thread once
    /// it is ready, or `None` when it could not be taken. Returns false,
    /// without calling `done`, when there is no page or this system can't
    /// take pictures of one.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn snapshot(&self, widest: u32, done: impl FnOnce(Option<Snapshot>) + 'static) -> bool {
        #[cfg(target_os = "macos")]
        {
            use wry::WebViewExtMacOS;
            let Some(shown) = &self.shown else {
                return false;
            };
            snapshot::macos::take(&shown.view.webview(), widest, Box::new(done))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (widest, done);
            false
        }
    }

    /// Asks where the video on the page shown has got. `done` gets the
    /// answer later, on another thread: `None` when the page has no video.
    /// Returns false, without calling `done`, when there is no page.
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn progress(&self, done: impl Fn(Option<PageProgress>) + Send + 'static) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            let Some(shown) = &self.shown else {
                return false;
            };
            shown
                .view
                .evaluate_script_with_callback(PAGE_PROGRESS_SCRIPT, move |json| {
                    done(PageProgress::parse(&json));
                })
                .is_ok()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = done;
            false
        }
    }

    /// The page shown, if any.
    #[must_use]
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(clippy::unused_self, reason = "the same call on every system")
    )]
    pub fn page(&self) -> Option<&WebPage> {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.shown.as_ref().map(|shown| &shown.page)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            None
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn whole_window((width, height): (u32, u32)) -> Spot {
    Spot {
        x: 0,
        y: 0,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_allowed() {
        assert!(allowed("https://example.org/notices"));
        assert!(allowed("HTTP://example.org"));
        assert!(allowed("about:blank"));
        assert!(allowed("about:srcdoc"));
        assert!(allowed("blob:https://example.org/5a1f"));
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ftp://example.org",
            "blob:null/5a1f",
        ] {
            assert!(!allowed(url), "{url}");
        }
    }

    #[test]
    fn page_progress_is_read_and_made_safe() {
        let read = PageProgress::parse(
            r#"{"seconds":12.5,"duration":596.4,"volume":0.8,"paused":false,"looped":true}"#,
        );
        assert_eq!(
            read,
            Some(PageProgress {
                seconds: 12.5,
                duration: Some(596.4),
                volume: 0.8,
                paused: false,
                looped: true,
            })
        );
        let stream = PageProgress::parse(
            r#"{"seconds":-1,"duration":null,"volume":3,"paused":true,"looped":false}"#,
        );
        assert_eq!(
            stream.map(|p| (p.seconds, p.duration, p.volume)),
            Some((0.0, None, 1.0))
        );
        assert_eq!(PageProgress::parse("null"), None);
        assert_eq!(PageProgress::parse("not json"), None);
    }

    #[test]
    fn media_scripts_name_the_action_and_a_safe_number() {
        let script = PageMedia::Volume(f64::NAN).script();
        assert!(script.ends_with(r#")("volume", 0);"#), "{script}");
        assert!(PageMedia::Seek(-4.0).script().ends_with(r#")("seek", 0);"#));
        assert!(
            PageMedia::Seek(12.5)
                .script()
                .ends_with(r#")("seek", 12.5);"#)
        );
        assert!(
            PageMedia::Looped(true)
                .script()
                .ends_with(r#")("loop", 1);"#)
        );
        assert!(
            PageMedia::Restart
                .script()
                .starts_with("(function (action, value)")
        );
    }

    #[test]
    fn reads_strings_from_property_lists() {
        let plist = "<dict>\n\t<key>CFBundleName</key>\n\t<string>Safari</string>\n\
                     \t<key>CFBundleShortVersionString</key>\n\t<string>27.0.1</string>\n</dict>";
        assert_eq!(
            plist_string(plist, "CFBundleShortVersionString").as_deref(),
            Some("27.0.1")
        );
        assert_eq!(plist_string(plist, "Missing"), None);
    }
}
