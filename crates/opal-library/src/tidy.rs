//! Tidying a library: songs that are probably the same song, and the
//! authors, topics and songbooks used across the songs, which can be
//! renamed (or merged, by renaming one to another) in every song at once.

use std::collections::{BTreeMap, HashMap, HashSet};

use opal_model::{Body, ItemId, Kind};
use rusqlite::params;

use crate::LibraryError;
use crate::library::{Edits, ItemEntry, Library, Outcome};
use crate::search::fold;

/// A field of songs that names things shared between songs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SharedField {
    /// Authors, by name.
    Authors,
    /// Topics.
    Topics,
    /// Songbooks, by name (each song keeps its own number in the book).
    Songbooks,
}

/// A value of a shared field and how many songs use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedValue {
    /// The value as written.
    pub value: String,
    /// How many songs use it.
    pub songs: usize,
    /// Their titles, in alphabetical order.
    pub titles: Vec<String>,
}

/// Songs that are probably the same song.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateGroup {
    /// The songs, by title.
    pub songs: Vec<ItemEntry>,
    /// The CCLI number is the same.
    pub same_ccli: bool,
    /// The title is the same (ignoring case, accents and punctuation).
    pub same_title: bool,
    /// How alike the words are, from 0 to 1.
    pub words: f64,
}

/// Words alike at least this much make two songs duplicates.
const ALIKE_WORDS: f64 = 0.8;
/// With the same title, words alike this much are enough.
const ALIKE_WORDS_SAME_TITLE: f64 = 0.5;

/// The folded words of a song's lyrics, as neighbouring pairs.
fn pairs(text: &str) -> HashSet<(String, String)> {
    let words: Vec<String> = fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    words
        .windows(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

/// How alike two sets of pairs are: shared over the smaller, so a song and
/// the same song with an extra verse are alike.
#[allow(clippy::cast_precision_loss, reason = "word counts are small")]
fn likeness(a: &HashSet<(String, String)>, b: &HashSet<(String, String)>) -> f64 {
    let smaller = a.len().min(b.len());
    if smaller == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / smaller as f64
}

/// A song's title and words reduced to letters and digits, folded, so
/// two copies of the same song match whatever their spacing, punctuation,
/// case and accents.
fn fingerprint(title: &str, lyrics: &str) -> String {
    let words = |text: &str| -> String {
        fold(text)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!("{}\n{}", words(title), words(lyrics))
}

/// What makes `item` the same song as another: its title and words. None
/// for anything that isn't a song, or a song with no words.
#[must_use]
pub fn song_fingerprint(item: &opal_model::Item) -> Option<String> {
    if item.kind() != Kind::Song {
        return None;
    }
    let lyrics = crate::search::lyrics_text(item);
    if lyrics.trim().is_empty() {
        return None;
    }
    Some(fingerprint(&item.title, &lyrics))
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// Finds a group's root (union–find).
fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

struct Song {
    id: String,
    title: String,
    ccli: String,
    pairs: HashSet<(String, String)>,
}

/// The pairs of songs worth comparing: those that share a CCLI number, a
/// title, or at least half of the smaller song's pairs of words.
fn candidates(songs: &[Song]) -> HashSet<(usize, usize)> {
    // Only songs that share something are compared: a CCLI number, a
    // title or a pair of words.
    let mut by_pair: HashMap<&(String, String), Vec<usize>> = HashMap::new();
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, song) in songs.iter().enumerate() {
        for pair in &song.pairs {
            by_pair.entry(pair).or_default().push(i);
        }
        if !song.ccli.is_empty() {
            by_key
                .entry(format!("ccli:{}", song.ccli))
                .or_default()
                .push(i);
        }
        if !song.title.trim().is_empty() {
            by_key
                .entry(format!("title:{}", song.title))
                .or_default()
                .push(i);
        }
    }
    let mut candidates: HashSet<(usize, usize)> = HashSet::new();
    for group in by_key.values() {
        for (n, &a) in group.iter().enumerate() {
            for &b in &group[n + 1..] {
                candidates.insert((a.min(b), a.max(b)));
            }
        }
    }
    for (i, song) in songs.iter().enumerate() {
        let mut shared: HashMap<usize, usize> = HashMap::new();
        for pair in &song.pairs {
            for &other in &by_pair[pair] {
                if other > i {
                    *shared.entry(other).or_default() += 1;
                }
            }
        }
        // Shared pairs are counted both ways, so each pair of songs is
        // looked at once, against the smaller of the two.
        candidates.extend(
            shared
                .into_iter()
                .filter(|&(other, count)| {
                    let smaller = song.pairs.len().min(songs[other].pairs.len());
                    2 * count >= smaller.max(1)
                })
                .map(|(other, _)| (i, other)),
        );
    }
    candidates
}

impl Library {
    /// The [`song_fingerprint`] of every song in the library with words,
    /// to leave out songs an import would add again.
    pub fn song_fingerprints(&self) -> rusqlite::Result<HashSet<String>> {
        let mut statement = self.cache.conn.prepare(
            "SELECT s.title, s.lyrics
             FROM search s JOIN docs d ON d.id = s.id WHERE d.kind = ?1",
        )?;
        let rows = statement.query_map(params![Kind::Song.as_str()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut all = HashSet::new();
        for row in rows {
            let (title, lyrics) = row?;
            if !lyrics.trim().is_empty() {
                all.insert(fingerprint(&title, &lyrics));
            }
        }
        Ok(all)
    }

    /// Groups of songs that are probably the same song: the same CCLI
    /// number, mostly the same words, or the same title with many of the
    /// same words. Groups come largest first, then by title.
    pub fn find_duplicates(&self) -> rusqlite::Result<Vec<DuplicateGroup>> {
        let mut statement = self.cache.conn.prepare(
            "SELECT s.id, s.title, s.lyrics, s.ccli
             FROM search s JOIN docs d ON d.id = s.id WHERE d.kind = ?1",
        )?;
        let songs: Vec<Song> = statement
            .query_map(params![Kind::Song.as_str()], |row| {
                Ok(Song {
                    id: row.get(0)?,
                    title: fold(&row.get::<_, String>(1)?),
                    pairs: pairs(&row.get::<_, String>(2)?),
                    ccli: digits(&row.get::<_, String>(3)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let candidates = candidates(&songs);

        let mut parents: Vec<usize> = (0..songs.len()).collect();
        let mut links: BTreeMap<usize, (bool, bool, f64)> = BTreeMap::new();
        for (a, b) in candidates {
            let (x, y) = (&songs[a], &songs[b]);
            let same_ccli = !x.ccli.is_empty() && x.ccli == y.ccli;
            let same_title = !x.title.trim().is_empty() && x.title == y.title;
            let words = likeness(&x.pairs, &y.pairs);
            let duplicate = same_ccli
                || words >= ALIKE_WORDS
                || (same_title && words >= ALIKE_WORDS_SAME_TITLE);
            if !duplicate {
                continue;
            }
            let (ra, rb) = (root(&mut parents, a), root(&mut parents, b));
            if ra != rb {
                parents[rb] = ra;
            }
            for i in [a, b] {
                let link = links.entry(i).or_insert((false, false, 1.0));
                link.0 |= same_ccli;
                link.1 |= same_title;
                link.2 = link.2.min(words);
            }
        }

        let mut grouped: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &i in links.keys() {
            let r = root(&mut parents, i);
            grouped.entry(r).or_default().push(i);
        }
        let mut groups: Vec<DuplicateGroup> = grouped
            .into_values()
            .filter(|members| members.len() > 1)
            .filter_map(|members| {
                let mut entries: Vec<ItemEntry> = members
                    .iter()
                    .filter_map(|&i| {
                        let id = ItemId::parse(&songs[i].id).ok()?;
                        self.entry(&id)
                    })
                    .collect();
                if entries.len() < 2 {
                    return None;
                }
                entries.sort_by(|a, b| {
                    fold(&a.summary.title)
                        .cmp(&fold(&b.summary.title))
                        .then(a.path.cmp(&b.path))
                });
                let same_ccli = members.iter().all(|i| links[i].0);
                let same_title = members.iter().all(|i| links[i].1);
                let words = members.iter().map(|i| links[i].2).fold(1.0, f64::min);
                Some(DuplicateGroup {
                    songs: entries,
                    same_ccli,
                    same_title,
                    words,
                })
            })
            .collect();
        groups.sort_by(|a, b| {
            b.songs
                .len()
                .cmp(&a.songs.len())
                .then_with(|| fold(&a.songs[0].summary.title).cmp(&fold(&b.songs[0].summary.title)))
        });
        Ok(groups)
    }

    /// Every value of `field` across the library's songs, with how many
    /// songs use it, in alphabetical order (ignoring case and accents).
    #[must_use]
    pub fn shared_values(&self, field: SharedField) -> Vec<SharedValue> {
        let mut found: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for entry in self.entries() {
            if entry.summary.kind != Kind::Song {
                continue;
            }
            let Ok(read) = self.read_item(&entry.summary.id) else {
                continue;
            };
            let Body::Song { core, .. } = &read.item.body else {
                continue;
            };
            let values: HashSet<String> = match field {
                SharedField::Authors => core.authors.iter().map(|a| a.name.clone()).collect(),
                SharedField::Topics => core.topics.iter().cloned().collect(),
                SharedField::Songbooks => core.songbooks.iter().map(|b| b.name.clone()).collect(),
            };
            for value in values {
                let value = value.trim().to_owned();
                if !value.is_empty() {
                    found
                        .entry((fold(&value), value))
                        .or_default()
                        .push(read.item.title.clone());
                }
            }
        }
        found
            .into_iter()
            .map(|((_, value), mut titles)| {
                titles.sort_by_key(|title| fold(title));
                SharedValue {
                    value,
                    songs: titles.len(),
                    titles,
                }
            })
            .collect()
    }

    /// Renames `from` to `to` in `field` of every song that has it. When a
    /// song already has `to`, the two become one (an author keeps the role
    /// it had under `to`, or else the one under `from`; a songbook keeps
    /// its number). Returns what changed, undoable as one step.
    pub fn rename_shared_value(
        &mut self,
        field: SharedField,
        from: &str,
        to: &str,
    ) -> Result<Outcome, LibraryError> {
        let to = to.trim();
        let mut outcome = Outcome {
            changes: Vec::new(),
            edits: Edits {
                library: self.id(),
                files: Vec::new(),
                renames: Vec::new(),
            },
        };
        if from == to || to.is_empty() {
            return Ok(outcome);
        }
        for entry in self.entries() {
            if entry.summary.kind != Kind::Song {
                continue;
            }
            let Ok(read) = self.read_item(&entry.summary.id) else {
                continue;
            };
            let mut item = read.item;
            let Body::Song { core, .. } = &mut item.body else {
                continue;
            };
            if !rename_in(core, field, from, to) {
                continue;
            }
            let saved = self.save_item(item)?;
            outcome.changes.extend(saved.changes);
            outcome.edits.files.extend(saved.edits.files);
        }
        Ok(outcome)
    }
}

/// Renames the value in one song. Returns whether anything changed.
fn rename_in(core: &mut opal_model::SongCore, field: SharedField, from: &str, to: &str) -> bool {
    match field {
        SharedField::Authors => {
            let Some(index) = core.authors.iter().position(|a| a.name.trim() == from) else {
                return false;
            };
            if let Some(kept) = core.authors.iter().position(|a| a.name == to) {
                let renamed = core.authors.remove(index);
                let kept = if kept > index { kept - 1 } else { kept };
                if core.authors[kept].role.is_none() {
                    core.authors[kept].role = renamed.role;
                }
            } else {
                to.clone_into(&mut core.authors[index].name);
            }
        }
        SharedField::Topics => {
            let Some(index) = core.topics.iter().position(|t| t.trim() == from) else {
                return false;
            };
            if core.topics.iter().any(|t| t == to) {
                core.topics.remove(index);
            } else {
                to.clone_into(&mut core.topics[index]);
            }
        }
        SharedField::Songbooks => {
            let Some(index) = core.songbooks.iter().position(|b| b.name.trim() == from) else {
                return false;
            };
            if let Some(kept) = core.songbooks.iter().position(|b| b.name == to) {
                let renamed = core.songbooks.remove(index);
                let kept = if kept > index { kept - 1 } else { kept };
                if core.songbooks[kept].entry.is_none() {
                    core.songbooks[kept].entry = renamed.entry;
                }
            } else {
                to.clone_into(&mut core.songbooks[index].name);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn likeness_uses_the_smaller_song() {
        let short = pairs("amazing grace how sweet the sound");
        let long = pairs("amazing grace how sweet the sound that saved a wretch like me");
        assert!((likeness(&short, &long) - 1.0).abs() < f64::EPSILON);
        assert!(likeness(&short, &pairs("something else entirely")) < 0.1);
        assert!(likeness(&HashSet::new(), &long).abs() < f64::EPSILON);
    }

    #[test]
    fn renames_and_merges_in_one_song() {
        let mut core: opal_model::SongCore = serde_json::from_value(serde_json::json!({
            "authors": [
                {"name": "J. Newton", "role": "words"},
                {"name": "John Newton"}
            ],
            "topics": ["grace", "Grace"],
            "songbooks": [{"name": "Hymns A&M", "entry": "12"}, {"name": "Hymns Ancient & Modern"}]
        }))
        .unwrap();
        assert!(rename_in(
            &mut core,
            SharedField::Authors,
            "J. Newton",
            "John Newton"
        ));
        assert_eq!(core.authors.len(), 1);
        assert_eq!(core.authors[0].name, "John Newton");
        assert_eq!(core.authors[0].role, Some(opal_model::AuthorRole::Words));
        assert!(rename_in(&mut core, SharedField::Topics, "grace", "Grace"));
        assert_eq!(core.topics, ["Grace"]);
        assert!(rename_in(
            &mut core,
            SharedField::Songbooks,
            "Hymns A&M",
            "Hymns Ancient & Modern"
        ));
        assert_eq!(core.songbooks.len(), 1);
        assert_eq!(core.songbooks[0].entry.as_deref(), Some("12"));
        assert!(!rename_in(&mut core, SharedField::Topics, "Peace", "Joy"));
    }
}
