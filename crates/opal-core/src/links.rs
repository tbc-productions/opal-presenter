//! Addresses on other sites that Opal opens, kept in `links.json` next to
//! this crate's manifest.
//!
//! A copy is built in. When a link is opened, Opal first reads the file
//! from its repository on GitHub, so a link that moves can be changed
//! there without a new release. A link read from GitHub is used only if it
//! is `https` and on a site the built-in copy already links to; otherwise,
//! or when GitHub can't be reached, the built-in link is used.

use std::collections::BTreeMap;
use std::time::Duration;

/// The links built into this copy.
const BUILT_IN: &str = include_str!("../links.json");

/// Where the file is in the repository.
const PATH: &str = "crates/opal-core/links.json";

/// How long opening a link waits for GitHub before using the built-in one.
const TIMEOUT: Duration = Duration::from_secs(3);

/// The most of the file read.
const LIMIT: u64 = 64 * 1024;

/// NDI's own site.
pub(crate) const NDI_WEBSITE: &str = "ndi-website";
/// The NDI runtime's installer for macOS: NDI's own link for apps to use.
pub(crate) const NDI_RUNTIME_MACOS: &str = "ndi-runtime-macos";
/// The NDI runtime's installer for Windows: NDI's own link for apps to use.
pub(crate) const NDI_RUNTIME_WINDOWS: &str = "ndi-runtime-windows";
/// NDI's SDK downloads, for Linux, which has no runtime installer.
pub(crate) const NDI_RUNTIME_LINUX: &str = "ndi-runtime-linux";

type Links = BTreeMap<String, String>;

fn parse(text: &str) -> Option<Links> {
    serde_json::from_str(text).ok()
}

fn built_in() -> Links {
    parse(BUILT_IN).unwrap_or_default()
}

/// The link named `key`: the one on GitHub when it can be read and is
/// allowed, otherwise the built-in one. `None` when neither has it.
pub(crate) fn link(key: &str) -> Option<String> {
    choose(&built_in(), fetch().as_ref(), key)
}

/// `key`'s link from `fetched` when it is `https` and on a site `built_in`
/// links to, otherwise from `built_in`.
fn choose(built_in: &Links, fetched: Option<&Links>, key: &str) -> Option<String> {
    let known: Vec<String> = built_in.values().filter_map(|link| host(link)).collect();
    let allowed = |link: &&String| host(link).is_some_and(|site| known.contains(&site));
    fetched
        .and_then(|links| links.get(key))
        .filter(allowed)
        .or_else(|| built_in.get(key))
        .cloned()
}

/// The host of an `https` link, in lower case. `None` for anything else,
/// and for a link that names a user (`https://user@host`).
fn host(link: &str) -> Option<String> {
    let rest = link.trim().strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(authority.to_ascii_lowercase())
}

/// The file as it is on GitHub now, if it can be read in time.
fn fetch() -> Option<Links> {
    let repository = crate::updates::repository().ok()?;
    let mut response = crate::updates::agent(TIMEOUT)
        .get(&repository.raw_file(PATH))
        .call()
        .ok()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_string()
        .ok()?;
    parse(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(pairs: &[(&str, &str)]) -> Links {
        pairs
            .iter()
            .map(|(key, link)| ((*key).to_owned(), (*link).to_owned()))
            .collect()
    }

    #[test]
    fn the_built_in_file_has_every_link_as_https() {
        let built_in = built_in();
        for key in [
            NDI_WEBSITE,
            NDI_RUNTIME_MACOS,
            NDI_RUNTIME_WINDOWS,
            NDI_RUNTIME_LINUX,
        ] {
            let link = built_in.get(key).expect(key);
            assert!(host(link).is_some(), "{key}: {link}");
        }
    }

    #[test]
    fn a_link_from_github_is_used_only_on_a_known_site() {
        let built_in = links(&[("a", "https://ndi.link/Old"), ("b", "https://ndi.video")]);
        let choose =
            |fetched: &str| choose(&built_in, Some(&links(&[("a", fetched)])), "a").unwrap();
        assert_eq!(choose("https://ndi.link/New"), "https://ndi.link/New");
        assert_eq!(choose("https://NDI.video/get"), "https://NDI.video/get");
        assert_eq!(
            choose("https://elsewhere.example/x"),
            "https://ndi.link/Old"
        );
        assert_eq!(choose("http://ndi.link/New"), "https://ndi.link/Old");
        assert_eq!(
            choose("https://ndi.link@elsewhere.example/"),
            "https://ndi.link/Old"
        );
        // Missing from GitHub's copy, or GitHub can't be reached.
        assert_eq!(
            super::choose(&built_in, Some(&Links::new()), "b").as_deref(),
            Some("https://ndi.video")
        );
        assert_eq!(
            super::choose(&built_in, None, "a").as_deref(),
            Some("https://ndi.link/Old")
        );
        assert_eq!(super::choose(&built_in, None, "c"), None);
    }
}
