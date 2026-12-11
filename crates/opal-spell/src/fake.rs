//! A pretend spell checker, the same on every computer, for tests and
//! screenshots.

use std::collections::{HashMap, HashSet};

use crate::Backend;

/// A spell checker that knows every word but the ones it was given.
#[derive(Debug, Clone, Default)]
pub struct Fake {
    misspelt: HashMap<String, Vec<String>>,
    learnt: HashSet<String>,
}

impl Fake {
    /// The words to mark (any case), each with what to suggest for it.
    #[must_use]
    pub fn new(words: impl IntoIterator<Item = (String, Vec<String>)>) -> Self {
        Self {
            misspelt: words
                .into_iter()
                .map(|(word, suggestions)| (word.to_lowercase(), suggestions))
                .collect(),
            learnt: HashSet::new(),
        }
    }

    /// Reads `OPAL_FAKE_SPELL`'s form: words separated by commas, each
    /// optionally followed by `:` and its suggestions separated by `|`.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self::new(
            text.split(',')
                .map(str::trim)
                .filter(|word| !word.is_empty())
                .map(|entry| {
                    let (word, suggestions) = entry.split_once(':').unwrap_or((entry, ""));
                    let suggestions = suggestions
                        .split('|')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    (word.trim().to_owned(), suggestions)
                }),
        )
    }
}

impl Backend for Fake {
    fn system_language(&mut self) -> Option<String> {
        Some("en-AU".into())
    }

    fn languages(&mut self) -> Vec<String> {
        vec!["en-AU".into(), "en-GB".into(), "en-US".into()]
    }

    fn display_name(&mut self, tag: &str) -> Option<String> {
        let name = match tag {
            "en-AU" => "English (Australia)",
            "en-GB" => "English (United Kingdom)",
            "en-US" => "English (United States)",
            _ => return None,
        };
        Some(name.into())
    }

    fn is_correct(&mut self, word: &str, _language: &str) -> bool {
        let word = word.to_lowercase();
        self.learnt.contains(&word) || !self.misspelt.contains_key(&word)
    }

    fn suggest(&mut self, word: &str, _language: &str) -> Vec<String> {
        self.misspelt
            .get(&word.to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    fn learn(&mut self, word: &str, _language: &str) {
        self.learnt.insert(word.to_lowercase());
    }
}
