//! Spell checking with the computer's own spell checker.
//!
//! Opal bundles no dictionary. It asks the system's checker: `NSSpellChecker`
//! on macOS, the Windows spell checking API, and Enchant 2 on Linux (loaded
//! when Opal runs, so a computer without it simply has no spell check). On
//! any other system, or when the checker can't be reached, [`Checker`] says
//! it isn't available and finds nothing.
//!
//! Every call to the system checker happens on one thread of its own, so
//! checking never holds up typing. [`Checker::check`] answers through a
//! callback on that thread; a newer check for the same field replaces one
//! still waiting, so stale answers are never worked out. Which words get
//! checked is decided here, the same on every computer ([`words`]).
//!
//! `OPAL_FAKE_SPELL` replaces the system checker with [`Fake`] for tests
//! and screenshots: a comma-separated list of the words to mark as
//! misspelt, each optionally followed by `:` and its suggestions separated
//! by `|` (`lanturn:lantern|lanterns,brigth:bright`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod fake;
pub mod words;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win;

pub use fake::Fake;
pub use words::{Script, Word, words};

/// The most suggestions offered for a word.
pub const MAX_SUGGESTIONS: usize = 5;

/// A system spell checker. Each [`Checker`] owns one, on its own thread,
/// and makes it there, so it never moves between threads.
pub trait Backend {
    /// The language the computer checks in, as a tag (`en-AU`), if it has
    /// one.
    fn system_language(&mut self) -> Option<String>;
    /// The languages there are dictionaries for, as tags.
    fn languages(&mut self) -> Vec<String>;
    /// A language's name for people (“English (Australia)”), in the
    /// computer's language, when the system can say.
    fn display_name(&mut self, tag: &str) -> Option<String> {
        let _ = tag;
        None
    }
    /// Whether `word` is spelt correctly in `language`.
    fn is_correct(&mut self, word: &str, language: &str) -> bool;
    /// Spellings `word` might have been meant as, best first.
    fn suggest(&mut self, word: &str, language: &str) -> Vec<String>;
    /// Adds `word` to the user's own dictionary, for good.
    fn learn(&mut self, word: &str, language: &str);
}

/// A language the checker has a dictionary for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    /// Its tag, such as `en-AU`.
    pub tag: String,
    /// Its name for people, or the tag when the system can't say.
    pub name: String,
}

/// What the checker offers on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Languages {
    /// Whether there is a spell checker at all.
    pub available: bool,
    /// The language checked in when none is chosen.
    pub system: Option<String>,
    /// Every language there is a dictionary for, by name.
    pub languages: Vec<Language>,
}

/// One piece of text to check: a line of a field, say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Piece {
    /// The text.
    pub text: String,
    /// Ranges (in bytes) to leave out, such as chords in song words.
    pub hidden: Vec<Range<usize>>,
    /// A word ending here is being typed, so it isn't marked yet.
    pub typing_at: Option<usize>,
}

impl Piece {
    /// A piece with nothing hidden.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

/// A misspelt word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    /// Where it is in its piece, in bytes.
    pub range: Range<usize>,
    /// The word as checked (without anything hidden inside it).
    pub word: String,
    /// Up to [`MAX_SUGGESTIONS`] spellings it might have been meant as.
    pub suggestions: Vec<String>,
}

type Reply = Box<dyn FnOnce(Vec<Vec<Misspelling>>) + Send>;

enum Job {
    Check {
        field: u64,
        pieces: Vec<Piece>,
        reply: Reply,
    },
    SetLanguage(Option<String>),
    Ignore(String),
    Learn(String),
    Languages(Sender<Languages>),
}

/// The computer's spell checker, on a thread of its own. Clones share it.
#[derive(Clone)]
pub struct Checker {
    jobs: Option<Arc<Mutex<Sender<Job>>>>,
}

impl std::fmt::Debug for Checker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checker")
            .field("running", &self.jobs.is_some())
            .finish()
    }
}

impl Default for Checker {
    fn default() -> Self {
        Self::none()
    }
}

impl Checker {
    /// No spell checker: nothing is ever found.
    #[must_use]
    pub const fn none() -> Self {
        Self { jobs: None }
    }

    /// The checker `OPAL_FAKE_SPELL` describes, if it is set, or else the
    /// system's.
    #[must_use]
    pub fn from_environment() -> Self {
        match std::env::var("OPAL_FAKE_SPELL") {
            Ok(words) => {
                Self::with(move || Some(Box::new(Fake::parse(&words)) as Box<dyn Backend>))
            }
            Err(_) => Self::system(),
        }
    }

    /// The system's spell checker, or none where there isn't one.
    #[must_use]
    pub fn system() -> Self {
        Self::with(system_backend)
    }

    /// A checker using the backend `make` makes on the checker's thread
    /// (`None` when it can't).
    #[must_use]
    pub fn with(make: impl FnOnce() -> Option<Box<dyn Backend>> + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("opal-spell".into())
            .spawn(move || run(make(), &receiver));
        match spawned {
            Ok(_) => Self {
                jobs: Some(Arc::new(Mutex::new(sender))),
            },
            Err(_) => Self::none(),
        }
    }

    fn send(&self, job: Job) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|jobs| jobs.lock().is_ok_and(|jobs| jobs.send(job).is_ok()))
    }

    /// Whether there is a spell checker (waits for it to start, up to a few
    /// seconds).
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.languages().available
    }

    /// What the checker offers. Waits for the checker's thread, up to a few
    /// seconds; an empty answer when it doesn't reply.
    #[must_use]
    pub fn languages(&self) -> Languages {
        let (sender, receiver) = mpsc::channel();
        if !self.send(Job::Languages(sender)) {
            return Languages::default();
        }
        receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_default()
    }

    /// Checks in `language` from now on (a tag from [`Self::languages`]),
    /// or in the computer's own language for `None`.
    pub fn set_language(&self, language: Option<String>) {
        self.send(Job::SetLanguage(language));
    }

    /// Checks `pieces` for `field` (any number that tells fields apart),
    /// and calls `reply` on the checker's thread with each piece's
    /// misspelt words. A newer check for the same field that arrives before
    /// this one has started replaces it, and `reply` is never called; it
    /// isn't called either when there is no checker.
    pub fn check(
        &self,
        field: u64,
        pieces: Vec<Piece>,
        reply: impl FnOnce(Vec<Vec<Misspelling>>) + Send + 'static,
    ) {
        self.send(Job::Check {
            field,
            pieces,
            reply: Box::new(reply),
        });
    }

    /// Lets `word` be until Opal quits.
    pub fn ignore(&self, word: &str) {
        self.send(Job::Ignore(word.to_owned()));
    }

    /// Adds `word` to the user's dictionary, for good (and for other apps
    /// that use the same dictionary).
    pub fn learn(&self, word: &str) {
        self.send(Job::Learn(word.to_owned()));
    }
}

#[cfg(target_os = "macos")]
fn system_backend() -> Option<Box<dyn Backend>> {
    macos::Mac::new().map(|b| Box::new(b) as Box<dyn Backend>)
}

#[cfg(windows)]
fn system_backend() -> Option<Box<dyn Backend>> {
    win::Win::new().map(|b| Box::new(b) as Box<dyn Backend>)
}

#[cfg(target_os = "linux")]
fn system_backend() -> Option<Box<dyn Backend>> {
    linux::Enchant::new().map(|b| Box::new(b) as Box<dyn Backend>)
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn system_backend() -> Option<Box<dyn Backend>> {
    None
}

/// Straight apostrophes, as checkers know words.
fn plain_apostrophes(word: &str) -> String {
    word.chars()
        .map(|c| if words::is_apostrophe(c) { '\'' } else { c })
        .collect()
}

/// The checker's thread: its backend, and what it remembers.
struct Worker {
    backend: Box<dyn Backend>,
    chosen: Option<String>,
    language: String,
    ignored: HashSet<String>,
    known: HashMap<String, bool>,
    guesses: HashMap<String, Vec<String>>,
}

fn run(backend: Option<Box<dyn Backend>>, jobs: &Receiver<Job>) {
    let Some(mut backend) = backend else {
        // No checker: answer what is asked and find nothing.
        while let Ok(job) = jobs.recv() {
            if let Job::Languages(reply) = job {
                let _ = reply.send(Languages::default());
            }
        }
        return;
    };
    let language = backend.system_language().unwrap_or_else(|| "en".to_owned());
    let mut worker = Worker {
        backend,
        chosen: None,
        language,
        ignored: HashSet::new(),
        known: HashMap::new(),
        guesses: HashMap::new(),
    };
    while let Ok(job) = jobs.recv() {
        let mut waiting = vec![job];
        waiting.extend(jobs.try_iter());
        // Only the newest check of each field is worth doing.
        let mut newest: HashMap<u64, usize> = HashMap::new();
        for (index, job) in waiting.iter().enumerate() {
            if let Job::Check { field, .. } = job {
                newest.insert(*field, index);
            }
        }
        for (index, job) in waiting.into_iter().enumerate() {
            match job {
                Job::Check {
                    field,
                    pieces,
                    reply,
                } => {
                    if newest.get(&field) == Some(&index) {
                        let found = pieces.iter().map(|piece| worker.check(piece)).collect();
                        reply(found);
                    }
                }
                Job::SetLanguage(language) => worker.set_language(language),
                Job::Ignore(word) => {
                    worker.ignored.insert(plain_apostrophes(&word));
                }
                Job::Learn(word) => {
                    let plain = plain_apostrophes(&word);
                    worker.backend.learn(&plain, &worker.language);
                    worker.known.insert(plain, true);
                }
                Job::Languages(reply) => {
                    let _ = reply.send(worker.languages());
                }
            }
        }
    }
}

impl Worker {
    fn set_language(&mut self, chosen: Option<String>) {
        if chosen == self.chosen {
            return;
        }
        let available = self.backend.languages();
        self.language = chosen
            .clone()
            .filter(|tag| available.contains(tag))
            .or_else(|| self.backend.system_language())
            .unwrap_or_else(|| "en".to_owned());
        self.chosen = chosen;
        self.known.clear();
        self.guesses.clear();
    }

    fn languages(&mut self) -> Languages {
        let mut languages: Vec<Language> = self
            .backend
            .languages()
            .into_iter()
            .map(|tag| Language {
                name: self
                    .backend
                    .display_name(&tag)
                    .unwrap_or_else(|| tag.clone()),
                tag,
            })
            .collect();
        languages.sort_by_key(|l| l.name.to_lowercase());
        languages.dedup_by(|a, b| a.tag == b.tag);
        Languages {
            available: true,
            system: self.backend.system_language(),
            languages,
        }
    }

    fn check(&mut self, piece: &Piece) -> Vec<Misspelling> {
        let script = Script::of_language(&self.language);
        words(&piece.text, &piece.hidden, script)
            .into_iter()
            .filter(|word| piece.typing_at != Some(word.range.end))
            .filter_map(|word| {
                let plain = plain_apostrophes(&word.text);
                if self.ignored.contains(&plain) || self.is_correct(&plain) {
                    return None;
                }
                let curly = word.text.contains('’');
                let suggestions = self
                    .suggestions(&plain)
                    .into_iter()
                    .map(|s| if curly { s.replace('\'', "’") } else { s })
                    .collect();
                Some(Misspelling {
                    range: word.range,
                    word: word.text,
                    suggestions,
                })
            })
            .collect()
    }

    fn is_correct(&mut self, word: &str) -> bool {
        if let Some(&known) = self.known.get(word) {
            return known;
        }
        let correct = self.backend.is_correct(word, &self.language);
        self.known.insert(word.to_owned(), correct);
        correct
    }

    fn suggestions(&mut self, word: &str) -> Vec<String> {
        if let Some(guesses) = self.guesses.get(word) {
            return guesses.clone();
        }
        let mut guesses = self.backend.suggest(word, &self.language);
        guesses.retain(|g| g != word);
        guesses.truncate(MAX_SUGGESTIONS);
        self.guesses.insert(word.to_owned(), guesses.clone());
        guesses
    }
}

/// A language tag in the form Opal stores and shows (`en-AU`), from the
/// forms systems use (`en_AU`, `en_AU.UTF-8`).
#[must_use]
pub fn normal_tag(tag: &str) -> String {
    let tag = tag.split(['.', '@']).next().unwrap_or_default();
    tag.replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(words: &str) -> Checker {
        let words = words.to_owned();
        Checker::with(move || Some(Box::new(Fake::parse(&words)) as Box<dyn Backend>))
    }

    fn check(checker: &Checker, pieces: Vec<Piece>) -> Vec<Vec<Misspelling>> {
        let (sender, receiver) = mpsc::channel();
        checker.check(1, pieces, move |found| {
            let _ = sender.send(found);
        });
        receiver.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn misspelt_words_come_back_with_their_ranges_and_suggestions() {
        let checker = fake("lanturn:lantern|lanterns,brigth:bright");
        let found = check(
            &checker,
            vec![
                Piece::plain("A lanturn glows"),
                Piece::plain("all brigth here"),
            ],
        );
        assert_eq!(found[0].len(), 1);
        assert_eq!(found[0][0].range, 2..9);
        assert_eq!(found[0][0].suggestions, ["lantern", "lanterns"]);
        assert_eq!(found[1][0].word, "brigth");
    }

    #[test]
    fn ignored_and_learnt_words_are_no_longer_marked() {
        let checker = fake("medow,mornin");
        checker.ignore("medow");
        checker.learn("mornin");
        let found = check(&checker, vec![Piece::plain("the medow in the mornin")]);
        assert_eq!(found[0], [] as [Misspelling; 0]);
    }

    #[test]
    fn the_word_being_typed_waits() {
        let checker = fake("glo");
        let piece = Piece {
            text: "it glo".into(),
            hidden: vec![],
            typing_at: Some(6),
        };
        assert_eq!(check(&checker, vec![piece])[0], [] as [Misspelling; 0]);
        assert_eq!(check(&checker, vec![Piece::plain("it glo")])[0].len(), 1);
    }

    #[test]
    fn curly_apostrophes_are_checked_as_straight_ones() {
        let checker = fake("cant't:can't");
        let found = check(&checker, vec![Piece::plain("I cant’t")]);
        assert_eq!(found[0][0].suggestions, ["can’t"]);
    }

    #[test]
    fn no_checker_finds_nothing_and_has_no_languages() {
        let checker = Checker::none();
        assert!(!checker.is_available());
        let none = Checker::with(|| None);
        assert!(!none.is_available());
        assert_eq!(none.languages().languages, [] as [Language; 0]);
    }

    #[test]
    fn languages_are_listed_by_name() {
        let checker = fake("");
        let languages = checker.languages();
        assert!(languages.available);
        assert_eq!(languages.system.as_deref(), Some("en-AU"));
        assert!(languages.languages.iter().any(|l| l.tag == "en-GB"));
    }

    #[test]
    fn tags_are_written_with_hyphens() {
        assert_eq!(normal_tag("en_AU.UTF-8"), "en-AU");
        assert_eq!(normal_tag("de"), "de");
    }
}
