//! Opal's user guide.
//!
//! The pages are Markdown files in `docs/user-guide`, built into the app so
//! the guide always matches the version it came with. [`write`] turns them
//! into plain HTML pages in a folder (the app uses its cache folder), ready
//! to open in the computer's browser; `cargo xtask user-guide` writes the
//! same pages for checking or putting on a website.
//!
//! Links between pages are written as `services.md` or
//! `services.md#looping-sets`, so they also work when the Markdown is read
//! on its own; the HTML links to `services.html`. Every heading gets an
//! anchor made from its words.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// One page of the guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    /// Its name, which is also its file's name without `.md`: `services`.
    pub topic: &'static str,
    /// The page in Markdown, starting with a `# Title` line.
    pub markdown: &'static str,
}

macro_rules! pages {
    ($($topic:literal),* $(,)?) => {
        &[$(Page {
            topic: $topic,
            markdown: include_str!(concat!("../../../docs/user-guide/", $topic, ".md")),
        }),*]
    };
}

/// Every page, in reading order. The first is the contents.
pub const PAGES: &[Page] = pages!(
    "index",
    "getting-started",
    "main-window",
    "library",
    "song-editor",
    "media-and-presentations",
    "powerpoint-files",
    "services",
    "preview-and-live",
    "bibles",
    "themes",
    "settings-and-shortcuts",
    "integrations",
    "importing",
    "troubleshooting",
);

/// The contents page's topic, opened when no topic is asked for.
pub const CONTENTS: &str = "index";

/// The guide's name, in each page's title and header.
const GUIDE: &str = "Opal Presenter User Guide";

/// The page called `topic`, if there is one.
#[must_use]
pub fn page(topic: &str) -> Option<&'static Page> {
    PAGES.iter().find(|page| page.topic == topic)
}

/// Every topic, in reading order, for messages that list them.
#[must_use]
pub fn topics() -> Vec<&'static str> {
    PAGES.iter().map(|page| page.topic).collect()
}

impl Page {
    /// The page's title: its first `# ` line.
    #[must_use]
    pub fn title(&self) -> &'static str {
        self.markdown
            .lines()
            .find_map(|line| line.strip_prefix("# "))
            .map_or(self.topic, str::trim)
    }

    /// The HTML file's name: `services.html`.
    #[must_use]
    pub fn file_name(&self) -> String {
        format!("{}.html", self.topic)
    }

    /// The whole HTML page: the guide's header, the list of pages, this
    /// page, and links to the pages before and after it.
    #[must_use]
    pub fn html(&self) -> String {
        let at = PAGES.iter().position(|page| page == self);
        let mut out = String::with_capacity(self.markdown.len() * 2 + STYLE.len());
        let title = if self.topic == CONTENTS {
            GUIDE.to_owned()
        } else {
            format!("{} – {GUIDE}", self.title())
        };
        let _ = write!(
            out,
            "<!doctype html>\n<html lang=\"en-AU\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <meta name=\"color-scheme\" content=\"light dark\">\n\
             <title>{}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n\
             <a class=\"skip\" href=\"#page\">Skip to the page</a>\n\
             <header><a href=\"{CONTENTS}.html\">{}</a></header>\n<div class=\"layout\">\n\
             <nav aria-label=\"Pages of the guide\"><ol>\n",
            escape(&title),
            escape(GUIDE)
        );
        for page in PAGES {
            let name = if page.topic == CONTENTS {
                "Contents"
            } else {
                page.title()
            };
            let current = if page == self {
                " aria-current=\"page\""
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "<li><a href=\"{}\"{current}>{}</a></li>",
                page.file_name(),
                escape(name)
            );
        }
        out.push_str("</ol></nav>\n<main id=\"page\">\n");
        out.push_str(&body(self.markdown));
        out.push_str("<footer>\n");
        if let Some(at) = at {
            if let Some(before) = at.checked_sub(1).and_then(|i| PAGES.get(i)) {
                let name = if before.topic == CONTENTS {
                    "Contents"
                } else {
                    before.title()
                };
                let _ = writeln!(
                    out,
                    "<a class=\"before\" href=\"{}\" rel=\"prev\"><span>Previous</span>{}</a>",
                    before.file_name(),
                    escape(name)
                );
            }
            if let Some(after) = PAGES.get(at + 1) {
                let _ = writeln!(
                    out,
                    "<a class=\"after\" href=\"{}\" rel=\"next\"><span>Next</span>{}</a>",
                    after.file_name(),
                    escape(after.title())
                );
            }
        }
        out.push_str("</footer>\n</main>\n</div>\n</body>\n</html>\n");
        out
    }
}

/// Writes every page into `dir` (made if need be) as HTML, leaving files
/// that already say the same alone. Returns where the page for `topic` is.
///
/// # Panics
///
/// Never: `topic` names a page or the contents are used.
pub fn write(dir: &Path, topic: Option<&str>) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for page in PAGES {
        let path = dir.join(page.file_name());
        let html = page.html();
        if std::fs::read(&path).ok().as_deref() != Some(html.as_bytes()) {
            // Written beside it, then moved over it, so a browser never
            // reads half a page.
            let partial = dir.join(format!(".{}.partial", page.file_name()));
            std::fs::write(&partial, html)?;
            std::fs::rename(&partial, &path)?;
        }
    }
    let page = topic
        .and_then(page)
        .or_else(|| page(CONTENTS))
        .expect("the guide has a contents page");
    Ok(dir.join(page.file_name()))
}

/// The page's Markdown as HTML: headings with anchors, and links to other
/// pages' `.md` files pointing at their `.html` files.
fn body(markdown: &str) -> String {
    let options = Options::ENABLE_TABLES | Options::ENABLE_HEADING_ATTRIBUTES;
    let events: Vec<Event<'_>> = Parser::new_ext(markdown, options).collect();
    let mut taken = Vec::new();
    let mut out = Vec::with_capacity(events.len());
    for (index, event) in events.iter().enumerate() {
        out.push(match event {
            Event::Start(Tag::Heading {
                level,
                id: None,
                classes,
                attrs,
            }) if *level != HeadingLevel::H1 => {
                let id = unique(&anchor(&heading_text(&events[index + 1..])), &mut taken);
                Event::Start(Tag::Heading {
                    level: *level,
                    id: Some(CowStr::from(id)),
                    classes: classes.clone(),
                    attrs: attrs.clone(),
                })
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => Event::Start(Tag::Link {
                link_type: *link_type,
                dest_url: CowStr::from(html_link(dest_url)),
                title: title.clone(),
                id: id.clone(),
            }),
            other => other.clone(),
        });
    }
    let mut html = String::with_capacity(markdown.len() * 2);
    pulldown_cmark::html::push_html(&mut html, out.into_iter());
    html
}

/// The words of a heading whose events start at `events`.
fn heading_text(events: &[Event<'_>]) -> String {
    let mut text = String::new();
    for event in events {
        match event {
            Event::End(TagEnd::Heading(_)) => break,
            Event::Text(words) | Event::Code(words) => text.push_str(words),
            _ => {}
        }
    }
    text
}

/// A heading's anchor: its words in lower case, joined by hyphens, with
/// apostrophes left out. `Looping sets` becomes `looping-sets`, and
/// `Opal isn’t allowed` `opal-isnt-allowed`.
#[must_use]
pub fn anchor(heading: &str) -> String {
    let heading: String = heading
        .chars()
        .filter(|c| !matches!(c, '’' | '\''))
        .collect();
    let mut out = String::new();
    for word in heading
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        if !out.is_empty() {
            out.push('-');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

/// `id`, or `id-2`, `id-3` and so on if a heading before it took it.
fn unique(id: &str, taken: &mut Vec<String>) -> String {
    let mut candidate = id.to_owned();
    let mut number = 2;
    while taken.contains(&candidate) {
        candidate = format!("{id}-{number}");
        number += 1;
    }
    taken.push(candidate.clone());
    candidate
}

/// A link to another page's Markdown file as a link to its HTML file.
/// Web addresses and anything else are left as they are.
fn html_link(url: &str) -> String {
    if url.contains("://") || url.starts_with("mailto:") {
        return url.to_owned();
    }
    let (path, fragment) = url
        .split_once('#')
        .map_or((url, None), |(p, f)| (p, Some(f)));
    match (path.strip_suffix(".md"), fragment) {
        (Some(topic), Some(fragment)) => format!("{topic}.html#{fragment}"),
        (Some(topic), None) => format!("{topic}.html"),
        _ => url.to_owned(),
    }
}

/// `text` safe to put in HTML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The pages' look: the computer's own font, light or dark, and a column of
/// comfortable width. Pages are light or dark as the computer is set,
/// unless the page says otherwise: Opal's guide window marks each page
/// `data-scheme="light"` or `"dark"` to match Opal's own appearance.
const STYLE: &str = r#"
:root {
  --text: #1b1c1e; --muted: #5d6068; --background: #ffffff; --surface: #f4f5f7;
  --line: #dfe1e6; --accent: #0f6cbd; --accent-soft: #e8f1fb; --code: #f0f1f4;
  color-scheme: light dark;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-scheme="light"]) {
    --text: #e8e9ec; --muted: #a3a7b0; --background: #1c1d20; --surface: #24262a;
    --line: #36383e; --accent: #6cb0f5; --accent-soft: #1f3247; --code: #2b2d32;
  }
}
:root[data-scheme="dark"] {
  --text: #e8e9ec; --muted: #a3a7b0; --background: #1c1d20; --surface: #24262a;
  --line: #36383e; --accent: #6cb0f5; --accent-soft: #1f3247; --code: #2b2d32;
  color-scheme: dark;
}
:root[data-scheme="light"] { color-scheme: light; }
* { box-sizing: border-box; }
html { -webkit-text-size-adjust: 100%; }
body {
  margin: 0; background: var(--background); color: var(--text);
  font: 16px/1.6 system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, "Helvetica Neue", sans-serif;
  text-rendering: optimizeLegibility;
}
a { color: var(--accent); text-underline-offset: 0.15em; }
a:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 3px; }
.skip { position: absolute; left: -999px; }
.skip:focus { left: 16px; top: 8px; background: var(--background); padding: 4px 8px; }
header { border-bottom: 1px solid var(--line); padding: 14px 24px; }
header a { color: var(--text); font-weight: 600; text-decoration: none; letter-spacing: -0.01em; }
.layout { display: flex; gap: 48px; max-width: 1080px; margin: 0 auto; padding: 0 24px; }
nav { flex: 0 0 220px; padding: 28px 0; }
nav ol { list-style: none; margin: 0; padding: 0; position: sticky; top: 24px; }
nav a {
  display: block; padding: 5px 10px; border-radius: 6px; color: var(--muted);
  text-decoration: none; font-size: 14.5px; line-height: 1.35;
}
nav a:hover { color: var(--text); background: var(--surface); }
nav a[aria-current="page"] { color: var(--accent); background: var(--accent-soft); font-weight: 600; }
main { flex: 1 1 auto; min-width: 0; max-width: 44rem; padding: 28px 0 64px; }
h1 { font-size: 2rem; line-height: 1.2; letter-spacing: -0.02em; margin: 0.2em 0 0.6em; text-wrap: balance; }
h2 { font-size: 1.35rem; line-height: 1.3; letter-spacing: -0.01em; margin: 2em 0 0.5em; text-wrap: balance; }
h3 { font-size: 1.08rem; margin: 1.6em 0 0.4em; }
h2, h3 { scroll-margin-top: 16px; }
p, ul, ol, table { margin: 0 0 1em; }
li { margin: 0.25em 0; }
li > p { margin: 0; }
strong { font-weight: 600; }
code { font: 0.9em ui-monospace, "SF Mono", Menlo, Consolas, monospace; background: var(--code); padding: 0.1em 0.35em; border-radius: 4px; }
kbd {
  font: 0.85em ui-monospace, "SF Mono", Menlo, Consolas, monospace; padding: 0.1em 0.45em;
  border: 1px solid var(--line); border-bottom-width: 2px; border-radius: 5px; background: var(--surface);
  white-space: nowrap;
}
blockquote { margin: 0 0 1em; padding: 10px 16px; background: var(--accent-soft); border-radius: 8px; }
blockquote p:last-child { margin: 0; }
table { border-collapse: collapse; width: 100%; font-size: 15px; display: block; overflow-x: auto; }
th, td { text-align: left; vertical-align: top; padding: 7px 12px 7px 0; border-bottom: 1px solid var(--line); }
th { font-weight: 600; color: var(--muted); }
footer { display: flex; gap: 16px; justify-content: space-between; margin-top: 56px; padding-top: 20px; border-top: 1px solid var(--line); }
footer a { text-decoration: none; display: flex; flex-direction: column; font-weight: 600; }
footer a span { font-size: 13px; font-weight: 400; color: var(--muted); }
footer .after { margin-left: auto; text-align: right; }
@media (max-width: 820px) {
  .layout { display: block; padding: 0 16px; }
  header { padding: 12px 16px; }
  /* The header leads back to the contents, which lists every page. */
  nav { display: none; }
  h1 { font-size: 1.7rem; }
}
@media print {
  nav, header, footer, .skip { display: none; }
  .layout { display: block; }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_first_heading() {
        assert_eq!(page("services").unwrap().title(), "Services");
        assert!(page("nothing-here").is_none());
    }

    #[test]
    fn links_to_markdown_pages_point_at_html_pages() {
        assert_eq!(html_link("services.md"), "services.html");
        assert_eq!(
            html_link("services.md#looping-sets"),
            "services.html#looping-sets"
        );
        assert_eq!(html_link("#later"), "#later");
        assert_eq!(
            html_link("https://example.org/a.md"),
            "https://example.org/a.md"
        );
    }

    #[test]
    fn headings_get_anchors() {
        assert_eq!(anchor("Looping sets"), "looping-sets");
        assert_eq!(
            anchor("Preview and Live: the keys"),
            "preview-and-live-the-keys"
        );
        assert_eq!(anchor("Opal isn’t allowed"), "opal-isnt-allowed");
        let html = body("# Title\n\n## Notes\n\n## Notes\n");
        assert!(html.contains("<h2 id=\"notes\">"), "{html}");
        assert!(html.contains("<h2 id=\"notes-2\">"), "{html}");
        assert!(html.contains("<h1>Title</h1>"), "{html}");
    }

    #[test]
    fn pages_name_themselves_and_their_neighbours() {
        let html = page("services").unwrap().html();
        assert!(html.contains("<title>Services – Opal Presenter User Guide</title>"));
        assert!(html.contains("href=\"services.html\" aria-current=\"page\""));
        assert!(html.contains("rel=\"prev\""));
        assert!(html.contains("rel=\"next\""));
        assert!(html.contains("prefers-color-scheme: dark"));
        assert!(html.contains(":root[data-scheme=\"dark\"]"));
        assert!(html.contains("<html lang=\"en-AU\">"));
    }

    #[test]
    fn writes_every_page_and_finds_the_one_asked_for() {
        let dir = std::env::temp_dir().join(format!("opal-guide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = write(&dir, Some("bibles")).unwrap();
        assert_eq!(path, dir.join("bibles.html"));
        for page in PAGES {
            assert!(dir.join(page.file_name()).is_file(), "{}", page.topic);
        }
        assert_eq!(write(&dir, None).unwrap(), dir.join("index.html"));
        assert_eq!(
            write(&dir, Some("no-such")).unwrap(),
            dir.join("index.html")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
