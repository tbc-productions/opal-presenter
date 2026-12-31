//! Searching Settings: the field above the pages. Each card is found by
//! its page's name, its heading, its fields' labels and its help, in the
//! interface's language. Cards that don't match are hidden, pages with
//! none step back, and a page with matches is shown.

use slint::{ComponentHandle, ModelRc, VecModel};

use super::Operator;
use crate::SettingsModel;

/// The pages' names, by page number. The page list shows them in another
/// order ([`nav_order`]): each integration's page is indented under
/// Integrations.
pub(super) const PAGES: [&str; 13] = [
    "settings-page-general",
    "settings-page-screens",
    "settings-page-service",
    "settings-page-songs",
    "settings-page-bibles",
    "settings-page-media",
    "settings-page-alerts",
    "settings-page-integrations",
    "settings-page-language-model",
    "settings-page-advanced",
    "settings-page-obs",
    "settings-page-remote",
    "settings-page-ndi",
];

/// The Integrations page: the table of every integration.
pub(super) const INTEGRATIONS_PAGE: usize = 7;

/// Each integration's own page, shown under Integrations.
pub(super) const INTEGRATION_PAGES: [usize; 3] = [10, 11, 12];

/// The first added plugin's page; each plugin has the next.
pub(super) const PLUGIN_PAGES: usize = PAGES.len();

/// The page list's order: every page in number order, except that the
/// integrations' pages follow Integrations, indented, sorted by name
/// (`names`, by page number) whatever their numbers. Pages past
/// [`PAGES`] are added plugins' pages, among the integrations.
pub(super) fn nav_order(names: &[String]) -> Vec<(usize, bool)> {
    let mut integrations = INTEGRATION_PAGES.to_vec();
    integrations.extend(PLUGIN_PAGES..names.len().max(PLUGIN_PAGES));
    integrations.sort_by_cached_key(|page| {
        names
            .get(*page)
            .map_or_else(String::new, |name| name.to_lowercase())
    });
    let mut order = Vec::with_capacity(PAGES.len());
    for page in 0..PAGES.len() {
        if INTEGRATION_PAGES.contains(&page) {
            continue;
        }
        order.push((page, false));
        if page == INTEGRATIONS_PAGE {
            order.extend(integrations.iter().map(|page| (*page, true)));
        }
    }
    order
}

/// Each card, in the order `settings.slint` numbers them for
/// `SettingsModel.shows`: its page, and the words it is found by.
const CARDS: [(usize, &[&str]); 32] = [
    // General.
    (0, &["settings-ccli", "setup-licence"]),
    (
        0,
        &[
            "settings-startup",
            "settings-reopen",
            "settings-check-updates",
            "settings-check-updates-hint",
            "settings-check-plugin-updates",
            "settings-check-plugin-updates-hint",
            "settings-confirm-quit",
        ],
    ),
    (
        0,
        &[
            "settings-working",
            "settings-appearance",
            "settings-window-backdrop",
            "settings-window-backdrop-hint",
            "settings-recent-services",
            "settings-message-seconds",
            "settings-message-seconds-hint",
            "settings-search-as-you-type",
            "settings-spelling",
            "settings-spelling-language",
            "settings-developer-mode",
            "settings-developer-mode-hint",
        ],
    ),
    // Screens.
    (
        1,
        &[
            "settings-screens-label",
            "settings-screen",
            "settings-screen-role",
            "live-identify",
        ],
    ),
    (1, &["settings-safe", "settings-safe-hint"]),
    (
        1,
        &[
            "settings-logo",
            "settings-logo-hint",
            "settings-logo-image",
            "settings-logo-fit",
            "settings-logo-background",
        ],
    ),
    // Service.
    (
        2,
        &[
            "settings-service-name-heading",
            "settings-service-day",
            "settings-service-time-hint",
            "settings-service-name",
            "settings-service-folder",
        ],
    ),
    (
        2,
        &["settings-transitions-heading", "settings-item-transition"],
    ),
    (
        2,
        &["settings-slides", "settings-advance", "settings-countdown"],
    ),
    (
        2,
        &[
            "settings-live",
            "settings-at-end",
            "settings-unblank-go-live",
            "settings-unblank-click",
            "settings-preview-next",
            "settings-follow",
        ],
    ),
    (
        2,
        &[
            "settings-clicking",
            "settings-click-previews",
            "settings-double-click-live",
            "settings-double-click-hint",
        ],
    ),
    // Songs.
    (3, &["settings-theme", "settings-theme-level"]),
    (
        3,
        &[
            "settings-words",
            "settings-song-capitals",
            "settings-update-service",
            "settings-song-cover",
            "settings-song-cover-hint",
        ],
    ),
    (
        3,
        &[
            "settings-footer",
            "settings-footer-hint",
            "settings-footer-label",
        ],
    ),
    (
        3,
        &[
            "settings-chords",
            "settings-chord-notation",
            "settings-chord-notation-hint",
            "settings-editor-chords",
        ],
    ),
    (3, &["settings-section-colours"]),
    // Bibles.
    (
        4,
        &[
            "settings-verses-heading",
            "settings-manage-bibles-label",
            "settings-manage-bibles",
            "bibles-heading",
            "bible-layout",
            "settings-verse-numbers",
            "settings-verse-brackets",
            "settings-new-chapters",
        ],
    ),
    (
        4,
        &[
            "settings-references-heading",
            "settings-separators-hint",
            "settings-book-names",
            "settings-verse-separator",
            "settings-range-separator",
            "settings-list-separator",
            "settings-end-separator",
        ],
    ),
    (4, &["settings-reference", "settings-reference-label"]),
    (4, &["settings-footer", "settings-footer-label"]),
    // Media.
    (
        5,
        &[
            "settings-sound",
            "settings-sound-label",
            "settings-preview-sound-label",
        ],
    ),
    (
        5,
        &[
            "settings-presentations",
            "settings-presentation-apps",
            "settings-presentation-apps-hint",
            "settings-presentation-notes",
            "settings-presentation-notes-detail",
            "settings-powerpoint",
            "settings-powerpoint-timings",
            "settings-powerpoint-presenter",
            "settings-powerpoint-builds",
            "settings-powerpoint-screen",
        ],
    ),
    // Alerts.
    (
        6,
        &[
            "alert-style-look",
            "media-position",
            "alert-style-text-colour",
            "alert-style-background",
            "alert-style-background-opacity",
            "editor-mark-font",
            "editor-mark-size",
        ],
    ),
    (
        6,
        &[
            "alert-style-timing",
            "alert-style-scroll",
            "alert-style-repeat",
            "alert-style-seconds",
            "alert-style-seconds-hint",
        ],
    ),
    // OBS.
    (
        10,
        &[
            "settings-obs",
            "settings-obs-on",
            "settings-obs-address",
            "settings-obs-address-hint",
            "settings-obs-password",
            "settings-obs-source",
        ],
    ),
    // Remote access.
    (
        11,
        &[
            "settings-remote",
            "settings-remote-hint",
            "access-network",
            "access-tokens",
        ],
    ),
    // Libraries.
    (
        9,
        &[
            "settings-library",
            "settings-library-all",
            "settings-library-your-name",
            "menu-rescan",
            "settings-reset",
            "setup-import",
            "settings-export",
        ],
    ),
    // Language model.
    (
        8,
        &[
            "language-model-use",
            "language-model-use-help",
            "language-model-model",
            "language-model-custom",
        ],
    ),
    (
        8,
        &[
            "language-model-import-song",
            "language-model-instructions-label",
            "language-model-spelling",
            "language-model-spelling-help",
            "language-model-separator",
        ],
    ),
    // Integrations: the table.
    (
        7,
        &[
            "settings-obs",
            "settings-remote",
            "settings-ndi",
            "integrations-description",
        ],
    ),
    // OBS's scenes.
    (
        10,
        &[
            "settings-obs-scenes",
            "settings-obs-scene-song",
            "settings-obs-scene-scripture",
            "settings-obs-scene-slides",
            "settings-obs-scene-media",
            "settings-obs-scene-presentation",
            "settings-obs-scene-blank",
        ],
    ),
    // NDI.
    (
        12,
        &[
            "settings-ndi",
            "settings-ndi-on",
            "settings-ndi-on-detail",
            "settings-ndi-runtime",
            "settings-ndi-help",
        ],
    ),
];

/// Text made easy to compare: lower case, with curly apostrophes and
/// quotes as straight ones and the ellipsis dropped.
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '…')
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether every word of `query` is somewhere in `words`.
fn matches(words: &str, query: &str) -> bool {
    let words = fold(words);
    fold(query)
        .split_whitespace()
        .all(|word| words.contains(word))
}

/// What a search found: each card's match and each page's.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    cards: Vec<bool>,
    pages: Vec<bool>,
}

/// Finds the cards matching `query`, with `text` giving each Fluent key's
/// words.
fn find(query: &str, text: impl Fn(&str) -> String) -> Found {
    let cards: Vec<bool> = CARDS
        .iter()
        .map(|(page, keys)| {
            let words = std::iter::once(PAGES[*page])
                .chain(keys.iter().copied())
                .map(&text)
                .collect::<Vec<_>>()
                .join("\n");
            matches(&words, query)
        })
        .collect();
    let pages = (0..PAGES.len())
        .map(|page| {
            CARDS
                .iter()
                .zip(&cards)
                .any(|((card_page, _), hit)| *card_page == page && *hit)
        })
        .collect();
    Found { cards, pages }
}

impl Operator {
    /// Connects the search field, and clears it.
    pub(super) fn connect_settings_search(&self) {
        let model = self.window.global::<SettingsModel<'_>>();
        model.set_search_placeholder(self.text.text("settings-search").into());
        let this = self.this.clone();
        model.on_query_edited(move |query| {
            opal_crash::guard(|| {
                if let Some(operator) = this.upgrade() {
                    operator.search_settings(&query);
                }
            });
        });
        self.search_settings("");
    }

    /// Shows the cards matching `query`, on a page that has some.
    pub(super) fn search_settings(&self, query: &str) {
        let model = self.window.global::<SettingsModel<'_>>();
        if model.get_query() != query {
            model.set_query(query.into());
        }
        let found = find(query, |key| self.text.text(key));
        let any = found.pages.iter().any(|hit| *hit) || query.trim().is_empty();
        model.set_any_match(any);
        model.set_no_match_text(
            self.text
                .text_with("settings-search-none", &[("query", query.trim())])
                .into(),
        );
        let page = usize::try_from(model.get_page()).unwrap_or(0);
        if !query.trim().is_empty()
            && !found.pages.get(page).copied().unwrap_or(false)
            && let Some(first) = found.pages.iter().position(|hit| *hit)
        {
            model.set_page(i32::try_from(first).unwrap_or(0));
        }
        let list = |hits: Vec<bool>| ModelRc::new(VecModel::from(hits));
        model.set_card_matches(list(found.cards));
        model.set_page_matches(list(found.pages));
        model.set_scroll_y(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(key: &str) -> String {
        match key {
            "settings-page-general" => "General".into(),
            "settings-page-songs" => "Songs".into(),
            "settings-ccli" => "CCLI details".into(),
            "setup-licence" => "CCLI licence number".into(),
            "settings-confirm-quit" => "Ask before quitting while something’s live".into(),
            "settings-footer" => "Footer".into(),
            _ => String::new(),
        }
    }

    #[test]
    fn every_word_must_match_in_any_case() {
        let found = find("ccli LICENCE", words);
        assert!(found.cards[0]);
        assert_eq!(found.cards.iter().filter(|hit| **hit).count(), 1);
        assert!(found.pages[0]);
        assert!(!found.pages[3]);
        assert!(!find("ccli printer", words).cards[0]);
    }

    #[test]
    fn straight_apostrophes_find_curly_ones() {
        assert!(find("something's", words).cards[1]);
    }

    #[test]
    fn a_page_name_finds_all_its_cards() {
        let found = find("songs", words);
        let songs: Vec<bool> = CARDS.iter().map(|(page, _)| *page == 3).collect();
        assert_eq!(found.cards, songs);
    }

    #[test]
    fn nothing_typed_finds_everything() {
        let found = find("  ", words);
        assert!(found.cards.iter().all(|hit| *hit));
        assert!(found.pages.iter().all(|hit| *hit));
    }

    #[test]
    fn the_cards_name_real_words() {
        let text = crate::text::localiser();
        for (_, keys) in CARDS {
            for key in keys {
                assert!(text.has(key), "{key} is not a Fluent message");
            }
        }
        for key in PAGES {
            assert!(text.has(key), "{key} is not a Fluent message");
        }
    }
}
