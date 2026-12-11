//! Freely licensed Bibles from fetch.bible (<https://fetch.bible>), run by
//! Gracious Tech: no key or account, and translations may be kept for
//! offline use. Each translation's own licence still applies, and goes with
//! it.
//!
//! - The catalogue is one JSON file, [`MANIFEST_URL`]. Its `bibles` object
//!   maps translation ids (`eng_bsb`) to their name (`name.english`,
//!   `name.local`, `name.english_abbrev`, `name.local_abbrev`), `year`,
//!   `copyright` (`licenses`: a licence key from the top-level `licenses`
//!   object, or an object of restrictions, with a `url`; `attribution` and
//!   `attribution_url`), `tags` and the books it has (`books_ot`,
//!   `books_nt`: `true` for all, or a list of book codes). `books_ordered`
//!   lists the 66 book codes, Old Testament first, and `languages` names
//!   each language by its three-letter code; `language2to3` maps
//!   two-letter codes to three.
//! - A book is USFM at `https://v1.fetch.bible/bibles/<id>/usfm/<book>.usfm`.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;

use crate::bible::Bible;
use crate::import::{ImportError, import};

/// The catalogue of translations.
pub const MANIFEST_URL: &str = "https://v1.fetch.bible/manifest.json";

/// Where each book's USFM is.
const BOOKS_URL: &str = "https://v1.fetch.bible/bibles";

/// How many books are fetched at once.
const WORKERS: usize = 6;

/// The largest response read: the catalogue is under a megabyte and a
/// book a few hundred kilobytes.
const LIMIT: u64 = 32 * 1024 * 1024;

/// Why the catalogue or a translation could not be fetched.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The network request failed.
    #[error("fetch.bible could not be reached: {0}")]
    Network(String),
    /// The catalogue was not what Opal expects.
    #[error("fetch.bible's catalogue could not be read: {0}")]
    Catalogue(String),
    /// No translation has this id.
    #[error("fetch.bible has no translation `{0}`")]
    Unknown(String),
    /// The books did not read as a Bible.
    #[error("the downloaded books could not be read: {0}")]
    Import(#[from] ImportError),
}

/// What a translation's licence allows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Restrictions {
    /// It may not be sold or used commercially.
    pub no_commercial: bool,
    /// It may not be changed.
    pub no_changes: bool,
    /// It must be credited.
    pub credit: bool,
}

/// One translation in the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    /// fetch.bible's id, such as `eng_bsb`.
    pub id: String,
    /// Its name in English.
    pub name: String,
    /// Its name in its own language, when that differs.
    pub local_name: Option<String>,
    /// Its short name, such as `BSB`.
    pub abbreviation: String,
    /// Its language: a two-letter code where there is one, otherwise
    /// three letters.
    pub language: String,
    /// The language's name in English.
    pub language_name: String,
    /// The year it was published.
    pub year: Option<u32>,
    /// Its licence by name, such as "Public domain" or "CC BY-SA".
    pub licence: String,
    /// Where its licence is written out.
    pub licence_url: Option<String>,
    /// What its licence forbids.
    pub restrictions: Restrictions,
    /// Who to credit, such as "BSB Publishing, LLC".
    pub attribution: String,
    /// Where the credit links to.
    pub attribution_url: Option<String>,
    /// fetch.bible recommends it.
    pub recommended: bool,
    /// Its books' codes, in order.
    pub books: Vec<String>,
}

impl Translation {
    /// Whether it has all 66 books.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.books.len() >= 66
    }
}

/// The catalogue, read from [`MANIFEST_URL`].
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    /// Every translation, English first, then by language and name.
    pub translations: Vec<Translation>,
}

impl Catalogue {
    /// Reads the catalogue's JSON.
    ///
    /// # Errors
    ///
    /// When it is not the shape described above.
    pub fn parse(json: &str) -> Result<Self, FetchError> {
        let manifest: Value =
            serde_json::from_str(json).map_err(|e| FetchError::Catalogue(e.to_string()))?;
        let bibles = manifest["bibles"]
            .as_object()
            .ok_or_else(|| FetchError::Catalogue("it lists no Bibles".into()))?;
        let ordered: Vec<String> = manifest["books_ordered"]
            .as_array()
            .map_or_default(|books| {
                books
                    .iter()
                    .filter_map(|b| b.as_str().map(str::to_owned))
                    .collect()
            });
        let three_to_two: BTreeMap<String, String> =
            manifest["language2to3"].as_object().map_or_default(|map| {
                map.iter()
                    .filter_map(|(two, three)| Some((three.as_str()?.to_owned(), two.clone())))
                    .collect()
            });
        let mut translations: Vec<Translation> = bibles
            .iter()
            .filter_map(|(id, entry)| translation(id, entry, &manifest, &ordered, &three_to_two))
            .collect();
        translations.sort_by(|a, b| {
            (
                a.language != "en",
                &a.language_name,
                !a.recommended,
                &a.name,
            )
                .cmp(&(
                    b.language != "en",
                    &b.language_name,
                    !b.recommended,
                    &b.name,
                ))
        });
        Ok(Self { translations })
    }

    /// The translation with id `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Translation> {
        self.translations.iter().find(|t| t.id == id)
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn translation(
    id: &str,
    entry: &Value,
    manifest: &Value,
    ordered: &[String],
    three_to_two: &BTreeMap<String, String>,
) -> Option<Translation> {
    let name = &entry["name"];
    let english = text(&name["english"]).or_else(|| text(&name["local"]))?;
    let local = text(&name["local"]).filter(|l| *l != english);
    let abbreviation = text(&name["english_abbrev"])
        .or_else(|| text(&name["local_abbrev"]))
        .unwrap_or_else(|| id.to_uppercase());
    let code = id.split('_').next().unwrap_or(id).to_owned();
    let language_name =
        text(&manifest["languages"][&code]["english"]).unwrap_or_else(|| code.clone());
    let language = three_to_two.get(&code).cloned().unwrap_or(code);
    let books = books_of(entry, ordered);
    if books.is_empty() {
        return None;
    }
    let copyright = &entry["copyright"];
    let first = &copyright["licenses"][0];
    let (licence, restrictions) = match &first["license"] {
        Value::String(key) => {
            let known = &manifest["licenses"][key.as_str()];
            (
                text(&known["name"]).unwrap_or_else(|| key.to_uppercase()),
                restrictions(&known["restrictions"]),
            )
        }
        Value::Object(_) => {
            let found = restrictions(&first["license"]);
            (describe(found), found)
        }
        _ => ("See the licence".to_owned(), Restrictions::default()),
    };
    Some(Translation {
        id: id.to_owned(),
        name: english,
        local_name: local,
        abbreviation,
        language,
        language_name,
        year: entry["year"].as_u64().and_then(|y| u32::try_from(y).ok()),
        licence,
        licence_url: text(&first["url"]),
        restrictions,
        attribution: text(&copyright["attribution"]).unwrap_or_default(),
        attribution_url: text(&copyright["attribution_url"]),
        recommended: entry["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|t| t.as_str() == Some("recommended"))),
        books,
    })
}

/// The books a translation has, in order: `true` for every book of a
/// testament, or a list of codes.
fn books_of(entry: &Value, ordered: &[String]) -> Vec<String> {
    let (old, new) = ordered.split_at(39.min(ordered.len()));
    let mut books = Vec::new();
    for (field, testament) in [("books_ot", old), ("books_nt", new)] {
        match &entry[field] {
            Value::Bool(true) => books.extend(testament.iter().cloned()),
            Value::Array(list) => books.extend(
                testament
                    .iter()
                    .filter(|b| list.iter().any(|l| l.as_str() == Some(b.as_str())))
                    .cloned(),
            ),
            _ => {}
        }
    }
    books
}

fn restrictions(value: &Value) -> Restrictions {
    let flag = |name: &str| value[name].as_bool().unwrap_or(false);
    Restrictions {
        no_commercial: flag("forbid_commercial"),
        no_changes: flag("forbid_derivatives"),
        credit: flag("forbid_attributionless"),
    }
}

/// A licence with no name, described by what it forbids.
fn describe(restrictions: Restrictions) -> String {
    let mut parts = vec!["Free to use"];
    if restrictions.credit {
        parts.push("with credit");
    }
    if restrictions.no_changes {
        parts.push("unchanged");
    }
    if restrictions.no_commercial {
        parts.push("not for sale");
    }
    parts.join(", ")
}

/// Fetches the catalogue and translations over HTTPS, trusting the
/// operating system's certificates.
pub struct Fetcher {
    agent: ureq::Agent,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher {
    /// A fetcher that gives up on a request after a minute.
    #[must_use]
    pub fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("Opal Presenter")
            .build()
            .into();
        Self { agent }
    }

    fn get(&self, url: &str) -> Result<String, FetchError> {
        self.agent
            .get(url)
            .call()
            .map_err(|e| FetchError::Network(e.to_string()))?
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_string()
            .map_err(|e| FetchError::Network(e.to_string()))
    }

    /// The catalogue.
    ///
    /// # Errors
    ///
    /// When fetch.bible can't be reached or its catalogue can't be read.
    pub fn catalogue(&self) -> Result<Catalogue, FetchError> {
        Catalogue::parse(&self.get(MANIFEST_URL)?)
    }

    /// Downloads `translation`'s books and reads them as a Bible, named and
    /// credited as the catalogue says. `progress` hears each book done and
    /// how many there are.
    ///
    /// # Errors
    ///
    /// When a book can't be fetched, or the books don't read as a Bible.
    pub fn download(
        &self,
        translation: &Translation,
        progress: impl FnMut(usize, usize),
    ) -> Result<Bible, FetchError> {
        let texts = self.download_books(translation, progress)?;
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let mut bible = import(&refs)?;
        apply(translation, &mut bible);
        Ok(bible)
    }

    /// Downloads `translation`'s books as USFM, in order. `progress` hears
    /// each book done and how many there are.
    ///
    /// # Errors
    ///
    /// When a book can't be fetched.
    pub fn download_books(
        &self,
        translation: &Translation,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Vec<String>, FetchError> {
        // A few books at a time: one after another takes most of a minute.
        let count = translation.books.len();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let texts = std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            for _ in 0..WORKERS.min(count) {
                let sender = sender.clone();
                let next = &next;
                scope.spawn(move || {
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(book) = translation.books.get(at) else {
                            break;
                        };
                        let url = format!("{BOOKS_URL}/{}/usfm/{book}.usfm", translation.id);
                        let fetched = self.get(&url);
                        let failed = fetched.is_err();
                        // Stop when the download has given up.
                        if sender.send((at, fetched)).is_err() || failed {
                            break;
                        }
                    }
                });
            }
            drop(sender);
            let mut texts: Vec<Option<String>> = vec![None; count];
            let mut done = 0;
            for (at, fetched) in receiver {
                texts[at] = Some(fetched?);
                done += 1;
                progress(done, count);
            }
            texts
                .into_iter()
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| FetchError::Network("some books did not arrive".to_owned()))
        })?;
        Ok(texts)
    }
}

/// Names and credits `bible` as the catalogue describes `translation`.
pub fn apply(translation: &Translation, bible: &mut Bible) {
    let info = &mut bible.info;
    info.name.clone_from(&translation.name);
    info.abbreviation.clone_from(&translation.abbreviation);
    info.language = Some(translation.language.clone());
    info.attribution = Some(
        if translation.attribution.is_empty()
            || translation
                .attribution
                .eq_ignore_ascii_case("public domain")
        {
            translation.licence.clone()
        } else {
            translation.attribution.clone()
        },
    );
    info.copyright = Some(match &translation.licence_url {
        Some(url) => format!("{} ({url}). From fetch.bible.", translation.licence),
        None => format!("{}. From fetch.bible.", translation.licence),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
      "bibles": {
        "eng_bsb": {"name": {"local": "Berean Standard Bible", "local_abbrev": "BSB", "english": "Berean Standard Bible", "english_abbrev": "BSB"},
          "year": 2020, "copyright": {"licenses": [{"license": "public", "url": "https://berean.bible/"}], "attribution": "BSB Publishing, LLC", "attribution_url": "https://berean.bible/"},
          "tags": ["recommended"], "books_ot": true, "books_nt": true},
        "eng_net": {"name": {"local": "NET Bible", "local_abbrev": "NET", "english": "NET Bible", "english_abbrev": "NET"},
          "year": 2005, "copyright": {"licenses": [{"license": {"forbid_attributionless": true, "forbid_derivatives": true, "forbid_commercial": true}, "url": "https://netbible.com/copyright/"}], "attribution": "Biblical Studies Press"},
          "tags": [], "books_ot": [], "books_nt": ["mat", "jhn"]},
        "fra_lsg": {"name": {"local": "Louis Segond", "english": "Louis Segond 1910", "english_abbrev": "LSG"},
          "copyright": {"licenses": [{"license": "cc-by-sa"}], "attribution": "public domain"}, "tags": [], "books_ot": true, "books_nt": true},
        "xyz_none": {"name": {"english": "Nothing"}, "copyright": {}, "books_ot": [], "books_nt": []}
      },
      "books_ordered": ["gen","exo","lev","num","deu","jos","jdg","rut","1sa","2sa","1ki","2ki","1ch","2ch","ezr","neh","est","job","psa","pro","ecc","sng","isa","jer","lam","ezk","dan","hos","jol","amo","oba","jon","mic","nam","hab","zep","hag","zec","mal","mat","mrk","luk","jhn","act","rom","1co","2co","gal","eph","php","col","1th","2th","1ti","2ti","tit","phm","heb","jas","1pe","2pe","1jn","2jn","3jn","jud","rev"],
      "languages": {"eng": {"english": "English"}, "fra": {"english": "French"}},
      "language2to3": {"en": "eng", "fr": "fra"},
      "licenses": {"public": {"name": "Public domain", "restrictions": {}}, "cc-by-sa": {"name": "CC BY-SA", "restrictions": {"forbid_attributionless": true}}}
    }"#;

    #[test]
    fn reads_the_catalogue() {
        let catalogue = Catalogue::parse(MANIFEST).unwrap();
        let ids: Vec<&str> = catalogue
            .translations
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["eng_bsb", "eng_net", "fra_lsg"],
            "English first, recommended first"
        );
        let bsb = catalogue.get("eng_bsb").unwrap();
        assert!(bsb.whole());
        assert_eq!(bsb.language, "en");
        assert_eq!(bsb.licence, "Public domain");
        let net = catalogue.get("eng_net").unwrap();
        assert_eq!(net.books, ["mat", "jhn"]);
        assert_eq!(
            net.licence,
            "Free to use, with credit, unchanged, not for sale"
        );
        assert!(net.restrictions.no_changes);
        let lsg = catalogue.get("fra_lsg").unwrap();
        assert_eq!(lsg.language, "fr");
        assert_eq!(lsg.language_name, "French");
        assert_eq!(lsg.licence, "CC BY-SA");
        assert!(lsg.restrictions.credit);
    }

    #[test]
    fn a_downloaded_bible_carries_its_credit_and_licence() {
        let catalogue = Catalogue::parse(MANIFEST).unwrap();
        let mut bible =
            import(&["\\id JHN Autogenerated BSB by bsb2usfm\n\\c 3\n\\v 16 For God so loved.\n"])
                .unwrap();
        apply(catalogue.get("eng_bsb").unwrap(), &mut bible);
        assert_eq!(bible.info.name, "Berean Standard Bible");
        assert_eq!(bible.info.abbreviation, "BSB");
        assert_eq!(bible.info.language.as_deref(), Some("en"));
        assert_eq!(
            bible.info.attribution.as_deref(),
            Some("BSB Publishing, LLC")
        );
        assert_eq!(
            bible.info.copyright.as_deref(),
            Some("Public domain (https://berean.bible/). From fetch.bible.")
        );
    }
}
