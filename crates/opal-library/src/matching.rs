//! Finding the song a set of words, a title or a CCLI number belongs to, so
//! that a service put together from an email or an order of service uses
//! the library's songs instead of adding them again.
//!
//! Everything is compared from the search index (no files are read but the
//! matches'), folded as search folds it: lowercase, accents removed,
//! punctuation ignored. Words are compared in pairs, so a line matches a
//! song that has those words together, not one that merely uses them.

use std::collections::HashSet;

use opal_model::{ItemId, Kind};
use rusqlite::params;

use crate::library::{ItemEntry, Library};
use crate::search::fold;

/// What to match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongQuery {
    /// Words from the song: a line, a verse or all of it.
    pub text: String,
    /// Its title.
    pub title: String,
    /// Its CCLI song number.
    pub ccli: String,
    /// At most this many matches.
    pub limit: usize,
}

/// What a match agreed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedOn {
    /// The CCLI number is the same.
    Ccli,
    /// The title (or an alternate title) is the same or nearly.
    Title,
    /// Most of the words are in the song, in the same order.
    Words,
}

/// A song that may be the one asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct SongMatch {
    /// The song.
    pub entry: ItemEntry,
    /// How sure: 1 is certain, and anything under a half is a guess.
    pub score: f64,
    /// What agreed, strongest first.
    pub matched: Vec<MatchedOn>,
    /// Its variations' ids and names, the default first.
    pub variations: Vec<(String, String)>,
}

/// Matches below this are left out.
const MIN_SCORE: f64 = 0.25;
/// A title or words score at least this to count as agreeing.
const AGREES: f64 = 0.5;
/// How much the title counts against the words when both are given.
const TITLE_WEIGHT: f64 = 0.35;

/// The folded words of some text.
fn words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Neighbouring pairs of words (or the single word of a one-word text).
fn pairs(words: &[String]) -> HashSet<(String, String)> {
    match words {
        [] => HashSet::new(),
        [only] => HashSet::from([(only.clone(), String::new())]),
        _ => words
            .windows(2)
            .map(|pair| (pair[0].clone(), pair[1].clone()))
            .collect(),
    }
}

/// How much of `wanted` is in `found`: the share of its pairs that are.
fn containment(wanted: &HashSet<(String, String)>, found: &HashSet<(String, String)>) -> f64 {
    if wanted.is_empty() {
        return 0.0;
    }
    let shared = wanted.intersection(found).count();
    ratio(shared, wanted.len())
}

#[allow(clippy::cast_precision_loss, reason = "word counts are small")]
fn ratio(part: usize, whole: usize) -> f64 {
    part as f64 / whole as f64
}

/// How alike two titles are: 1 when they are the same, otherwise the
/// share of words they have in common (Dice's coefficient).
fn title_likeness(wanted: &[String], title: &str) -> f64 {
    let title = words(title);
    if title.is_empty() || wanted.is_empty() {
        return 0.0;
    }
    if title == wanted {
        return 1.0;
    }
    let a: HashSet<&String> = wanted.iter().collect();
    let b: HashSet<&String> = title.iter().collect();
    let shared = a.intersection(&b).count();
    // Short of the same title, a title can at most nearly agree.
    0.9 * ratio(2 * shared, a.len() + b.len())
}

/// The digits of a CCLI number ("CCLI #22025" is 22025).
fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

impl Library {
    /// Finds the songs most like what was given, best first.
    pub fn match_songs(&self, query: &SongQuery) -> rusqlite::Result<Vec<SongMatch>> {
        let text = pairs(&words(&query.text));
        let title = words(&query.title);
        let ccli = digits(&query.ccli);
        let conn = &self.cache.conn;
        let mut statement = conn.prepare(
            "SELECT s.id, s.title, s.alternate, s.lyrics, s.ccli
             FROM search s JOIN docs d ON d.id = s.id WHERE d.kind = ?1",
        )?;
        let rows = statement.query_map(params![Kind::Song.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut scored = Vec::new();
        for row in rows {
            let (id, song_title, alternate, lyrics, song_ccli) = row?;
            let same_ccli = !ccli.is_empty() && digits(&song_ccli) == ccli;
            let title_score = std::iter::once(song_title.as_str())
                .chain(alternate.lines())
                .map(|t| title_likeness(&title, t))
                .fold(0.0, f64::max);
            let word_score = if text.is_empty() {
                0.0
            } else {
                containment(&text, &pairs(&words(&lyrics)))
            };
            let score = if same_ccli {
                1.0
            } else if text.is_empty() {
                title_score
            } else if title.is_empty() {
                word_score
            } else {
                // A song often goes by another title, so strong words are
                // enough on their own.
                word_score.max(TITLE_WEIGHT * title_score + (1.0 - TITLE_WEIGHT) * word_score)
            };
            if score < MIN_SCORE {
                continue;
            }
            let mut matched = Vec::new();
            if same_ccli {
                matched.push(MatchedOn::Ccli);
            }
            let mut agreeing = [
                (MatchedOn::Title, title_score),
                (MatchedOn::Words, word_score),
            ];
            agreeing.sort_by(|a, b| b.1.total_cmp(&a.1));
            matched.extend(
                agreeing
                    .iter()
                    .filter(|(_, score)| *score >= AGREES)
                    .map(|(on, _)| *on),
            );
            scored.push((score, fold(&song_title), id, matched));
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(query.limit);

        let mut matches = Vec::new();
        for (score, _, id, matched) in scored {
            let Some(id) = ItemId::parse(&id).ok() else {
                continue;
            };
            let Some(entry) = self.entry(&id) else {
                continue;
            };
            let variations = self
                .read_item(&id)
                .ok()
                .and_then(|read| {
                    read.item.body.lyrics().map(|content| {
                        content
                            .variations
                            .iter()
                            .map(|v| (v.id.to_string(), v.name.clone()))
                            .collect()
                    })
                })
                .unwrap_or_default();
            matches.push(SongMatch {
                entry,
                score: (score * 100.0).round() / 100.0,
                matched,
                variations,
            });
        }
        Ok(matches)
    }
}

#[cfg(test)]
mod tests {
    use super::{containment, digits, pairs, title_likeness, words};

    #[test]
    fn words_fold_and_ignore_punctuation() {
        assert_eq!(
            words("Ángel, señor's  GRACE!"),
            ["angel", "senor", "s", "grace"]
        );
    }

    #[test]
    fn pairs_need_words_together() {
        let song = pairs(&words("Amazing grace how sweet the sound"));
        assert!(
            (containment(&pairs(&words("how sweet the sound")), &song) - 1.0).abs() < f64::EPSILON
        );
        // The same words apart are not a match.
        assert!(containment(&pairs(&words("sound the sweet how")), &song) < f64::EPSILON);
    }

    #[test]
    fn titles_match_whole_or_in_part() {
        let wanted = words("Amazing Grace");
        assert!((title_likeness(&wanted, "amazing grace") - 1.0).abs() < f64::EPSILON);
        let partly = title_likeness(&wanted, "Amazing Grace (My Chains Are Gone)");
        assert!(partly > 0.4 && partly < 0.9, "{partly}");
        assert!(title_likeness(&wanted, "Be Thou My Vision") < f64::EPSILON);
    }

    #[test]
    fn ccli_numbers_are_their_digits() {
        assert_eq!(digits("CCLI #22025"), "22025");
    }
}
