//! The search index: SQLite FTS5 in the library's cache.
//!
//! The index lives in the same cache file as what start-up found, in the
//! app's cache folder, never in the library. It holds one row per item (the
//! primary file of an item in conflict) and is brought up to date whenever
//! an item changes, so it can always be rebuilt from the files
//! ([`Library::reindex`]).
//!
//! Indexed: the title, alternate titles, lyrics in every language (sections,
//! variation overrides and translations, without chords), authors, the
//! CCLI number, songbooks, topics, tags, notes and custom metadata. Words match by their
//! start, ignoring case and accents (`unicode61` with diacritics removed),
//! so search-as-you-type works from the first letter.
//!
//! Each item also keeps its type ([`item_type`]) and the values of the
//! columns the library panels show ([`COLUMNS`]), so a page of results
//! needs no files read.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use opal_model::{Body, Item, ItemId, Kind, MetadataKey};
use rusqlite::{Connection, params, params_from_iter};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::library::{ItemEntry, Library};

/// The search tables, created with the cache's other tables.
pub(crate) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS docs (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        type TEXT NOT NULL,
        sort_title TEXT NOT NULL,
        created TEXT,
        modified TEXT,
        columns TEXT NOT NULL,
        folder TEXT NOT NULL DEFAULT ''
    );
    CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
        id UNINDEXED, title, alternate, lyrics, authors, ccli, songbooks, topics, metadata,
        tokenize = 'unicode61 remove_diacritics 2',
        prefix = '1 2 3'
    );
    CREATE TABLE IF NOT EXISTS fields (
        id TEXT NOT NULL,
        key TEXT NOT NULL,
        value TEXT NOT NULL,
        number REAL
    );
    CREATE INDEX IF NOT EXISTS fields_by_key ON fields (key, value COLLATE NOCASE);
    CREATE INDEX IF NOT EXISTS fields_by_id ON fields (id);
";

/// The field row that marks a favourite.
const FAVOURITE_FIELD: &str = "favourite";

/// The field rows that hold an item's tags, one each. Like favourites, the
/// key has no namespace, so no metadata key can be it.
const TAG_FIELD: &str = "tag";

/// How much each column counts in ranking: id, title, alternate titles,
/// lyrics, authors, CCLI, songbooks, topics, metadata.
const WEIGHTS: &str = "0.0, 10.0, 6.0, 1.0, 3.0, 5.0, 2.0, 2.0, 1.0";

/// The columns kept for each item (besides the title, type and dates,
/// which every item has): their names, as `library.search` returns them.
pub const COLUMNS: &[&str] = &[
    "authors",
    "ccli",
    "key",
    "tempo",
    "copyright",
    "topics",
    "songbooks",
    "alternate_titles",
    "duration",
    "size",
    "file_name",
    "folder",
    "tags",
    "items",
];

/// What sort of thing an item is, finer than its kind: a song, custom
/// slides, a countdown, a web page, a theme, a text style, a service, a
/// live feed (a camera, capture device or stream), an image, a video, a
/// sound (`audio`), or a presentation file of its type (`pdf`,
/// `powerpoint`, `keynote`, `impress`).
#[must_use]
pub fn item_type(item: &Item) -> String {
    match &item.body {
        Body::Media { content, .. } => content.media_type.as_str().to_owned(),
        Body::Presentation { content, .. } => content.presentation_type.as_str().to_owned(),
        _ => match item.kind() {
            Kind::Camera => "live_feed".to_owned(),
            kind => kind.as_str().to_owned(),
        },
    }
}

/// The column values an item shows: plain text, or a number for the tempo.
fn column_values(item: &Item) -> serde_json::Map<String, Value> {
    let mut values = serde_json::Map::new();
    let put = |values: &mut serde_json::Map<String, Value>, name: &str, value: String| {
        if !value.trim().is_empty() {
            values.insert(name.to_owned(), Value::String(value));
        }
    };
    if let Body::Song { core, .. } = &item.body {
        put(
            &mut values,
            "authors",
            core.authors
                .iter()
                .map(|author| author.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        );
        put(&mut values, "ccli", core.ccli.clone().unwrap_or_default());
        put(&mut values, "key", core.key.clone().unwrap_or_default());
        put(
            &mut values,
            "copyright",
            core.copyright.clone().unwrap_or_default(),
        );
        put(&mut values, "topics", core.topics.join(", "));
        put(
            &mut values,
            "songbooks",
            core.songbooks
                .iter()
                .map(|book| match &book.entry {
                    Some(entry) => format!("{} {entry}", book.name),
                    None => book.name.clone(),
                })
                .collect::<Vec<_>>()
                .join(", "),
        );
        put(
            &mut values,
            "alternate_titles",
            core.alternate_titles.join(", "),
        );
        if let Some(tempo) = core.tempo.and_then(serde_json::Number::from_f64) {
            values.insert("tempo".to_owned(), Value::Number(tempo));
        }
    }
    if let Body::Presentation { content, .. } = &item.body {
        put(
            &mut values,
            "file_name",
            content.file_name.clone().unwrap_or_default(),
        );
    }
    if let Body::Loop { content, .. } = &item.body {
        values.insert("items".to_owned(), Value::from(content.items.len()));
    }
    if let Body::Media { content, .. } = &item.body {
        if let Some(duration) = content.duration.and_then(serde_json::Number::from_f64) {
            values.insert("duration".to_owned(), Value::Number(duration));
        }
        if let (Some(width), Some(height)) = (content.width, content.height) {
            put(&mut values, "size", format!("{width} × {height}"));
        }
        put(
            &mut values,
            "file_name",
            content.file_name.clone().unwrap_or_default(),
        );
    }
    values
}

/// How to order results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sort {
    /// Best match first; by title without a query.
    #[default]
    Relevance,
    /// By title, ignoring case and accents.
    Title,
    /// Most recently changed first.
    Modified,
    /// Most recently created first.
    Created,
    /// By a custom metadata field (numbers by value).
    Field(MetadataKey),
    /// By one of [`COLUMNS`], or `type`.
    Column(String),
}

/// What to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Only items in this folder of their tab (`""` for the top;
    /// [`crate::folder_of`]), and with `subfolders`, the folders in it.
    pub folder: Option<String>,
    /// With `folder`, the folders in it too.
    pub subfolders: bool,
    /// Only items with every one of these tags, ignoring case.
    pub tags: Vec<String>,
    /// Words to find (each by its start). Empty finds everything.
    pub text: String,
    /// Only these kinds; empty means all.
    pub kinds: Vec<Kind>,
    /// Only these types ([`item_type`]); empty means all.
    pub types: Vec<String>,
    /// Only items whose metadata field (key) has this value, ignoring case.
    /// Every filter must match.
    pub fields: Vec<(MetadataKey, String)>,
    /// Only favourites.
    pub favourites: bool,
    /// The order.
    pub sort: Sort,
    /// Reverses the order.
    pub descending: bool,
    /// At most this many hits.
    pub limit: usize,
    /// Skips this many hits first.
    pub offset: usize,
}

/// One result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// The item.
    pub entry: ItemEntry,
    /// Where the words matched outside the title, with the matching words
    /// in `[` `]`.
    pub snippet: Option<String>,
    /// Its type ([`item_type`]).
    pub item_type: String,
    /// Its column values ([`COLUMNS`], then custom metadata by key), as
    /// text. Columns with no value are left out.
    pub columns: BTreeMap<String, String>,
}

/// The results of a search.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    /// How many items match in all.
    pub total: usize,
    /// The hits from `offset`, at most `limit` of them.
    pub hits: Vec<SearchHit>,
}

/// Text folded for sorting: lowercase, accents removed.
pub(crate) fn fold(text: &str) -> String {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// An FTS5 query for what someone typed: every word must match by its
/// start. Punctuation separates words, as the tokenizer does.
fn match_expression(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(16)
        .collect();
    if words.is_empty() {
        return None;
    }
    let mut expression = String::new();
    for word in words {
        if !expression.is_empty() {
            expression.push(' ');
        }
        let _ = write!(expression, "\"{word}\"*");
    }
    Some(expression)
}

/// An item's words as the index has them, a line each.
pub(crate) fn lyrics_text(item: &Item) -> String {
    item.body.lyrics().map_or_else(String::new, |content| {
        content
            .lines()
            .map(opal_model::Line::search_text)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Replaces an item's row in the index. `path` is its file.
pub(crate) fn put(conn: &Connection, item: &Item, path: &str) -> rusqlite::Result<()> {
    let id = item.id.to_string();
    remove(conn, &id)?;
    let core = item.body.song_core();
    let join = |parts: Vec<String>| parts.join("\n");
    let lyrics = lyrics_text(item);
    let mut metadata = Vec::new();
    // Favourites are a field with a key no metadata key can have (those
    // have a namespace).
    if item.favourite {
        conn.execute(
            "INSERT INTO fields (id, key, value, number) VALUES (?1, ?2, 'true', NULL)",
            params![id, FAVOURITE_FIELD],
        )?;
    }
    // Notes are found with the metadata.
    if let Some(notes) = &item.notes {
        metadata.push(notes.clone());
    }
    for tag in &item.tags {
        conn.execute(
            "INSERT INTO fields (id, key, value, number) VALUES (?1, ?2, ?3, NULL)",
            params![id, TAG_FIELD, tag],
        )?;
    }
    for (key, value) in &item.metadata {
        for (text, number) in field_values(value) {
            conn.execute(
                "INSERT INTO fields (id, key, value, number) VALUES (?1, ?2, ?3, ?4)",
                params![id, key.as_str(), text, number],
            )?;
            metadata.push(text);
        }
    }
    let folder = crate::folders::folder_of(path, &item.kind());
    let mut columns = column_values(item);
    if !folder.is_empty() {
        columns.insert("folder".to_owned(), Value::String(folder.clone()));
    }
    if !item.tags.is_empty() {
        columns.insert("tags".to_owned(), Value::String(item.tags.join(", ")));
    }
    conn.execute(
        "INSERT INTO docs (id, kind, type, sort_title, created, modified, columns, folder)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            item.kind().as_str(),
            item_type(item),
            fold(&item.title),
            item.created.as_ref().map(|t| t.as_str().to_owned()),
            item.modified.as_ref().map(|t| t.as_str().to_owned()),
            Value::Object(columns).to_string(),
            folder,
        ],
    )?;
    // Tags are found with the topics.
    let mut topics = core.map_or_else(Vec::new, |c| c.topics.clone());
    topics.extend(item.tags.iter().cloned());
    conn.execute(
        "INSERT INTO search (id, title, alternate, lyrics, authors, ccli, songbooks, topics, metadata)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id,
            item.title,
            join(core.map_or_else(Vec::new, |c| c.alternate_titles.clone())),
            lyrics,
            join(core.map_or_else(Vec::new, |c| c.authors.iter().map(|a| a.name.clone()).collect())),
            core.and_then(|c| c.ccli.clone()).unwrap_or_default(),
            join(core.map_or_else(Vec::new, |c| {
                c.songbooks
                    .iter()
                    .map(|book| match &book.entry {
                        Some(entry) => format!("{} {entry}", book.name),
                        None => book.name.clone(),
                    })
                    .collect()
            })),
            join(topics),
            join(metadata),
        ],
    )?;
    Ok(())
}

/// The text (and number) of each value a metadata field holds.
fn field_values(value: &Value) -> Vec<(String, Option<f64>)> {
    match value {
        Value::String(text) => vec![(text.clone(), None)],
        Value::Number(number) => vec![(number.to_string(), number.as_f64())],
        Value::Bool(flag) => vec![(flag.to_string(), None)],
        Value::Array(values) => values.iter().flat_map(field_values).collect(),
        Value::Null | Value::Object(_) => Vec::new(),
    }
}

/// Past this many hits, a search reads every item's fields at once.
const MANY_HITS: usize = 200;

/// Removes an item from the index.
pub(crate) fn remove(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM search WHERE id = ?1", params![id])?;
    conn.execute("DELETE FROM docs WHERE id = ?1", params![id])?;
    conn.execute("DELETE FROM fields WHERE id = ?1", params![id])?;
    Ok(())
}

/// Empties the index.
pub(crate) fn clear(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("DELETE FROM search; DELETE FROM docs; DELETE FROM fields;")
}

/// The ids of every item in the index.
pub(crate) fn indexed(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT id FROM docs")?;
    statement.query_map([], |row| row.get(0))?.collect()
}

/// The `ORDER BY` expression for `sort` (pushing the values it needs), and
/// whether that order is reversed unless asked otherwise.
fn order(sort: &Sort, matched: bool, values: &mut Vec<rusqlite::types::Value>) -> (String, bool) {
    match sort {
        Sort::Relevance if matched => ("rank".to_owned(), false),
        Sort::Modified => ("d.modified".to_owned(), true),
        Sort::Created => ("d.created".to_owned(), true),
        Sort::Field(key) => {
            // The expression appears twice (nulls last, then the value), so
            // it needs its key twice.
            values.push(key.as_str().to_owned().into());
            values.push(key.as_str().to_owned().into());
            (
                "(SELECT MIN(COALESCE(f.number, f.value)) FROM fields f \
                 WHERE f.id = d.id AND f.key = ?)"
                    .to_owned(),
                false,
            )
        }
        Sort::Column(name) if name == "type" => ("d.type".to_owned(), false),
        Sort::Column(name) if name == "folder" => {
            ("NULLIF(d.folder, '') COLLATE NOCASE".to_owned(), false)
        }
        Sort::Column(name) if COLUMNS.contains(&name.as_str()) => {
            // Twice, as for fields. Text ignores case; tempos are numbers.
            values.push(format!("$.{name}").into());
            values.push(format!("$.{name}").into());
            (
                "json_extract(d.columns, ?) COLLATE NOCASE".to_owned(),
                false,
            )
        }
        Sort::Relevance | Sort::Title | Sort::Column(_) => ("d.sort_title".to_owned(), false),
    }
}

impl Library {
    /// Finds items.
    pub fn search(&self, query: &SearchQuery) -> rusqlite::Result<SearchResults> {
        let conn = &self.cache.conn;
        let expression = match_expression(&query.text);
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        let mut sql = String::new();
        if let Some(expression) = &expression {
            let _ = write!(
                sql,
                "SELECT d.id, snippet(search, -1, '[', ']', '…', 10), bm25(search, {WEIGHTS}) AS rank,
                 d.type, d.columns
                 FROM search JOIN docs d ON d.id = search.id WHERE search MATCH ?"
            );
            values.push(expression.clone().into());
        } else {
            sql.push_str("SELECT d.id, NULL, 0 AS rank, d.type, d.columns FROM docs d WHERE 1");
        }
        if !query.kinds.is_empty() {
            sql.push_str(" AND d.kind IN (");
            for (n, kind) in query.kinds.iter().enumerate() {
                sql.push_str(if n == 0 { "?" } else { ", ?" });
                values.push(kind.as_str().to_owned().into());
            }
            sql.push(')');
        }
        if !query.types.is_empty() {
            sql.push_str(" AND d.type IN (");
            for (n, kind) in query.types.iter().enumerate() {
                sql.push_str(if n == 0 { "?" } else { ", ?" });
                values.push(kind.clone().into());
            }
            sql.push(')');
        }
        if query.favourites {
            sql.push_str(" AND EXISTS (SELECT 1 FROM fields f WHERE f.id = d.id AND f.key = ?)");
            values.push(FAVOURITE_FIELD.to_owned().into());
        }
        for tag in &query.tags {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM fields f WHERE f.id = d.id AND f.key = ? \
                 AND f.value = ? COLLATE NOCASE)",
            );
            values.push(TAG_FIELD.to_owned().into());
            values.push(tag.trim().to_owned().into());
        }
        if let Some(folder) = &query.folder {
            if query.subfolders && !folder.is_empty() {
                sql.push_str(" AND (d.folder = ? OR substr(d.folder, 1, ?) = ?)");
                let inside = format!("{folder}/");
                values.push(folder.clone().into());
                values.push(i64::try_from(inside.len()).unwrap_or(i64::MAX).into());
                values.push(inside.into());
            } else if !query.subfolders {
                sql.push_str(" AND d.folder = ?");
                values.push(folder.clone().into());
            }
        }
        for (key, value) in &query.fields {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM fields f WHERE f.id = d.id AND f.key = ? \
                 AND f.value = ? COLLATE NOCASE)",
            );
            values.push(key.as_str().to_owned().into());
            values.push(value.clone().into());
        }
        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM ({sql})"),
            params_from_iter(values.iter()),
            |row| row.get(0),
        )?;
        let total = usize::try_from(total).unwrap_or_default();

        let (order, reverse_default) = order(&query.sort, expression.is_some(), &mut values);
        let direction = if query.descending == reverse_default {
            "ASC"
        } else {
            "DESC"
        };
        let _ = write!(
            sql,
            " ORDER BY {order} IS NULL, {order} {direction}, d.sort_title ASC, d.id ASC \
             LIMIT ? OFFSET ?"
        );
        values.push(i64::try_from(query.limit).unwrap_or(i64::MAX).into());
        values.push(i64::try_from(query.offset).unwrap_or(i64::MAX).into());

        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let rows: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        let hits = self.hits(rows)?;
        Ok(SearchResults { total, hits })
    }

    /// The hits for rows of (id, snippet, type, stored columns), with their
    /// custom metadata as columns too.
    fn hits(
        &self,
        rows: Vec<(String, Option<String>, String, String)>,
    ) -> rusqlite::Result<Vec<SearchHit>> {
        let conn = &self.cache.conn;
        let mut fields = conn
            .prepare("SELECT key, value FROM fields WHERE id = ?1 AND key != ?2 AND key != ?3")?;
        // Many hits (a whole tab): every item's fields in one pass, rather
        // than a query each.
        let mut all: Option<HashMap<String, Vec<(String, String)>>> = if rows.len() > MANY_HITS {
            let mut statement = conn.prepare(
                "SELECT id, key, value FROM fields WHERE key != ?1 AND key != ?2 \
                 ORDER BY rowid",
            )?;
            let mut all: HashMap<String, Vec<(String, String)>> = HashMap::new();
            let found = statement.query_map(params![FAVOURITE_FIELD, TAG_FIELD], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for field in found {
                let (id, key, value) = field?;
                all.entry(id).or_default().push((key, value));
            }
            Some(all)
        } else {
            None
        };
        let mut hits = Vec::with_capacity(rows.len());
        for (id, snippet, item_type, stored) in rows {
            let Some(entry) = ItemId::parse(&id).ok().and_then(|id| self.entry(&id)) else {
                continue;
            };
            let snippet =
                snippet.filter(|s| s.contains('[') && fold(s) != fold(&entry.summary.title));
            let mut columns: BTreeMap<String, String> =
                serde_json::from_str::<serde_json::Map<String, Value>>(&stored)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(name, value)| match value {
                        Value::String(text) => (name, text),
                        other => (name, other.to_string()),
                    })
                    .collect();
            let found: Vec<(String, String)> = match &mut all {
                Some(all) => all.remove(&id).unwrap_or_default(),
                None => fields
                    .query_map(params![id, FAVOURITE_FIELD, TAG_FIELD], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                    .collect::<rusqlite::Result<_>>()?,
            };
            for (key, value) in found {
                columns
                    .entry(key)
                    .and_modify(|values| {
                        values.push_str(", ");
                        values.push_str(&value);
                    })
                    .or_insert(value);
            }
            hits.push(SearchHit {
                entry,
                snippet,
                item_type,
                columns,
            });
        }
        Ok(hits)
    }

    /// The tags items of these kinds have (every kind when empty), each
    /// with how many items have it, in alphabetical order. Spellings that
    /// differ only in case count as one, written as most items write it.
    pub fn tags(&self, kinds: &[Kind]) -> rusqlite::Result<Vec<(String, usize)>> {
        let conn = &self.cache.conn;
        let mut sql = String::from(
            "SELECT f.value, COUNT(DISTINCT f.id) FROM fields f JOIN docs d ON d.id = f.id \
             WHERE f.key = ?",
        );
        let mut values: Vec<rusqlite::types::Value> = vec![TAG_FIELD.to_owned().into()];
        if !kinds.is_empty() {
            sql.push_str(" AND d.kind IN (");
            for (n, kind) in kinds.iter().enumerate() {
                sql.push_str(if n == 0 { "?" } else { ", ?" });
                values.push(kind.as_str().to_owned().into());
            }
            sql.push(')');
        }
        sql.push_str(" GROUP BY f.value");
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        // One entry per tag ignoring case: the most used spelling, and
        // every spelling's items.
        let mut tags: BTreeMap<String, (String, i64, usize)> = BTreeMap::new();
        for row in rows {
            let (tag, count) = row?;
            let count_items = usize::try_from(count).unwrap_or_default();
            let entry = tags
                .entry(fold(&tag))
                .or_insert_with(|| (tag.clone(), count, 0));
            if count > entry.1 {
                entry.0 = tag;
                entry.1 = count;
            }
            entry.2 += count_items;
        }
        Ok(tags
            .into_values()
            .map(|(tag, _, items)| (tag, items))
            .collect())
    }

    /// Rebuilds the search index from the files, reading every item.
    /// Returns how many items were indexed.
    pub fn reindex(&mut self) -> usize {
        let conn = &self.cache.conn;
        let _ = conn.execute_batch("BEGIN");
        let _ = clear(conn);
        let ids: Vec<ItemId> = self.entries().iter().map(|e| e.summary.id).collect();
        let mut count = 0;
        for id in &ids {
            if self.index_item(id) {
                count += 1;
            }
        }
        let _ = self.cache.conn.execute_batch("COMMIT");
        count
    }

    /// Brings one item's row up to date from its primary file. Returns
    /// whether it is in the index now.
    pub(crate) fn index_item(&self, id: &ItemId) -> bool {
        let conn = &self.cache.conn;
        match self.read_item(id) {
            Ok(read) => put(conn, &read.item, &read.path).is_ok(),
            Err(crate::LibraryError::ItemNotFound(_)) => {
                let _ = remove(conn, &id.to_string());
                false
            }
            // Unreadable for now: keep what was indexed.
            Err(_) => self.entry(id).is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fold, match_expression};

    #[test]
    fn queries_match_word_starts() {
        assert_eq!(match_expression("  "), None);
        assert_eq!(match_expression("amaz"), Some("\"amaz\"*".into()));
        assert_eq!(
            match_expression("How great, thou\"art"),
            Some("\"How\"* \"great\"* \"thou\"* \"art\"*".into())
        );
        assert_eq!(match_expression("señor"), Some("\"señor\"*".into()));
    }

    #[test]
    fn folds_for_sorting() {
        assert_eq!(fold("Ángel Señor"), "angel senor");
    }
}
