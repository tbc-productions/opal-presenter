//! A song's lists of names: its authors, topics, songbooks and alternative
//! titles, and any item's tags. Each is added to the same way, from one text
//! box: one name, or several separated by commas or semicolons; names
//! already on the item are not added again.

/// Which of a song's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongList {
    /// Who wrote the words, the music or the translation.
    Authors,
    /// What the song is about.
    Topics,
    /// The books the song is in, with its number in each.
    Songbooks,
    /// Other names the song is known by.
    AlternativeTitles,
    /// Any item's tags, for finding it in its library tab.
    Tags,
}

impl SongList {
    /// Every list, in the order the editor shows them.
    pub const ALL: [Self; 5] = [
        Self::AlternativeTitles,
        Self::Authors,
        Self::Songbooks,
        Self::Topics,
        Self::Tags,
    ];

    /// The list's name in the interface's callbacks and Fluent ids.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Authors => "authors",
            Self::Topics => "topics",
            Self::Songbooks => "songbooks",
            Self::AlternativeTitles => "alternative-titles",
            Self::Tags => "tags",
        }
    }

    /// The list called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.as_str() == name)
    }
}

/// The names typed into a list's text box: split at commas and
/// semicolons, trimmed, without empty ones, each once (ignoring case).
#[must_use]
pub fn split_names(typed: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in typed.split([',', ';']).map(str::trim) {
        if !name.is_empty() && !names.iter().any(|n| same_name(n, name)) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Whether two names are the same one: equal ignoring case and the spaces
/// at their ends.
#[must_use]
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The names in `known` that `typed` could be the start of (or, after
/// those, contain), ignoring case, leaving out names already in `taken`.
/// At most `limit`.
#[must_use]
pub fn suggestions(known: &[String], taken: &[String], typed: &str, limit: usize) -> Vec<String> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    let free = |name: &&String| !taken.iter().any(|t| same_name(t, name));
    let lower = |name: &String| name.to_lowercase();
    let starts = known
        .iter()
        .filter(free)
        .filter(|name| lower(name).starts_with(&typed) && lower(name) != typed);
    let contains = known
        .iter()
        .filter(free)
        .filter(|name| !lower(name).starts_with(&typed) && lower(name).contains(&typed));
    starts.chain(contains).take(limit).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_names_are_split_at_commas_and_semicolons() {
        assert_eq!(
            split_names(" Anne Example ; Bo Sample, anne example,, ;"),
            vec!["Anne Example".to_owned(), "Bo Sample".to_owned()]
        );
        assert_eq!(split_names("One name"), vec!["One name".to_owned()]);
        assert_eq!(split_names(" , ; "), Vec::<String>::new());
    }

    #[test]
    fn suggestions_start_with_what_is_typed_and_skip_names_taken() {
        let known: Vec<String> = ["Anne Example", "Bo Sample", "Joanne Test", "Annabel Other"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let taken = vec!["annabel other".to_owned()];
        assert_eq!(
            suggestions(&known, &taken, "ann", 5),
            vec!["Anne Example".to_owned(), "Joanne Test".to_owned()]
        );
        assert_eq!(suggestions(&known, &taken, "  ", 5), Vec::<String>::new());
        // A name typed in full suggests nothing more.
        assert_eq!(
            suggestions(&known, &taken, "bo sample", 5),
            Vec::<String>::new()
        );
    }

    #[test]
    fn lists_have_names() {
        for list in SongList::ALL {
            assert_eq!(SongList::from_name(list.as_str()), Some(list));
        }
    }
}
