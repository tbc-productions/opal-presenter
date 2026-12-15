//! Checking for a newer release (`app.check_for_updates`). Opal's releases
//! are published on GitHub, whose API names the newest one: its tag is the
//! version (`v1.2.0` or `1.2.0`). Nothing is downloaded or installed;
//! `app.open_download_page` opens the release's page in the browser.

use std::cmp::Ordering;
use std::time::Duration;

use opal_api::ApiError;

/// Opal's repository on GitHub, where releases are published.
/// `OPAL_UPDATES_REPOSITORY` overrides it, to try the check against another
/// repository.
pub const REPOSITORY: &str = "https://github.com/tbc-productions/opal-presenter";

/// The environment variable that overrides [`REPOSITORY`].
pub const REPOSITORY_VARIABLE: &str = "OPAL_UPDATES_REPOSITORY";

/// How long the check waits for GitHub.
const TIMEOUT: Duration = Duration::from_secs(15);

/// The most of GitHub's answer read: a release's details are a few
/// kilobytes, more with long notes.
const LIMIT: u64 = 4 * 1024 * 1024;

/// This copy's version.
#[must_use]
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The GitHub repository releases are checked in: `OPAL_UPDATES_REPOSITORY`
/// when set, otherwise [`REPOSITORY`].
///
/// # Errors
///
/// [`ApiError::NoUpdateSource`] when neither names a repository as
/// `https://github.com/<owner>/<repository>`.
pub fn repository() -> Result<Repository, ApiError> {
    let address = std::env::var(REPOSITORY_VARIABLE)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| REPOSITORY.to_owned());
    Repository::parse(&address).ok_or(ApiError::NoUpdateSource)
}

/// A repository on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    owner: String,
    name: String,
}

impl Repository {
    /// Reads `https://github.com/<owner>/<repository>`, with or without a
    /// trailing `/` or `.git`.
    #[must_use]
    pub fn parse(address: &str) -> Option<Self> {
        let path = address.trim().strip_prefix("https://github.com/")?;
        let path = path.trim_end_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        let (owner, name) = path.split_once('/')?;
        let allowed = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        (allowed(owner) && allowed(name)).then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    /// Where GitHub's API describes the newest release.
    #[must_use]
    pub fn latest_release_api(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/{}/releases/latest",
            self.owner, self.name
        )
    }

    /// Where GitHub serves `path` as it is on the default branch.
    #[must_use]
    pub fn raw_file(&self, path: &str) -> String {
        format!(
            "https://raw.githubusercontent.com/{}/{}/HEAD/{path}",
            self.owner, self.name
        )
    }

    /// The newest release's page, where it can be downloaded.
    #[must_use]
    pub fn download_page(&self) -> String {
        format!(
            "https://github.com/{}/{}/releases/latest",
            self.owner, self.name
        )
    }
}

/// The newest release, as GitHub describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its version, without a leading `v`.
    pub version: String,
    /// Its page.
    pub url: String,
}

/// Reads GitHub's description of the newest release in `repository`.
///
/// # Errors
///
/// When there is no `tag_name`, or it isn't a version.
pub fn parse_release(repository: &Repository, body: &str) -> Result<Release, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|error| format!("GitHub's answer isn't JSON: {error}"))?;
    let tag = value
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or("GitHub's answer has no release tag")?;
    let version = tag.trim().trim_start_matches(['v', 'V']);
    if Version::parse(version).is_none() {
        return Err(format!("the newest release's tag `{tag}` isn't a version"));
    }
    // GitHub's own page for the release, if it gave one there.
    let page = value
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://github.com/"))
        .map_or_else(|| repository.download_page(), str::to_owned);
    Ok(Release {
        version: version.to_owned(),
        url: page,
    })
}

/// Asks GitHub for the newest release in `repository`. Blocks until it
/// answers or [`TIMEOUT`] passes.
///
/// # Errors
///
/// [`ApiError::UpdateCheckFailed`] when GitHub can't be reached, has no
/// release, or answers with something unexpected.
pub fn fetch_latest(repository: &Repository) -> Result<Release, ApiError> {
    let failed = |problem: String| ApiError::UpdateCheckFailed { problem };
    let body = match agent(TIMEOUT)
        .get(&repository.latest_release_api())
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(mut response) => response
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_string()
            .map_err(|error| failed(error.to_string()))?,
        Err(ureq::Error::StatusCode(404)) => {
            return Err(failed("no release has been published yet".into()));
        }
        Err(error) => return Err(failed(error.to_string())),
    };
    parse_release(repository, &body).map_err(failed)
}

/// A client for GitHub that gives up after `timeout`.
pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .user_agent(format!("Opal Presenter/{}", current_version()))
        .build()
        .into()
}

/// Whether `latest` is a newer version than `current`. False when either
/// isn't a version.
#[must_use]
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (Version::parse(latest), Version::parse(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// A version as Opal's releases are numbered: `1.2.0`, or a pre-release
/// such as `1.2.0-beta.1`. Build details after `+` are ignored, and a
/// missing minor or patch number counts as 0.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    numbers: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (numbers, pre) = match text.split_once('-') {
            Some((numbers, pre)) => (numbers, Some(pre)),
            None => (text, None),
        };
        let mut parts = [0; 3];
        for (index, part) in numbers.split('.').enumerate() {
            if index == 3 || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[index] = part.parse().ok()?;
        }
        let pre = match pre {
            Some(pre) if pre.split('.').any(str::is_empty) => return None,
            Some(pre) => pre.split('.').map(str::to_owned).collect(),
            None => Vec::new(),
        };
        Some(Self {
            numbers: parts,
            pre,
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            // A release comes after its own pre-releases.
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_pre(&self.pre, &other.pre),
            }
        })
    }
}

/// Orders pre-release labels part by part: numbers by value and before
/// words, words alphabetically, and fewer parts first when the rest match.
fn compare_pre(left: &[String], right: &[String]) -> Ordering {
    for (a, b) in left.iter().zip(right) {
        let order = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_repository_addresses() {
        let repo = Repository::parse("https://github.com/example/opal-presenter/").unwrap();
        assert_eq!(
            repo.latest_release_api(),
            "https://api.github.com/repos/example/opal-presenter/releases/latest"
        );
        assert_eq!(
            repo.download_page(),
            "https://github.com/example/opal-presenter/releases/latest"
        );
        assert_eq!(
            Repository::parse("https://github.com/example/opal.git"),
            Repository::parse("https://github.com/example/opal")
        );
        for bad in [
            "",
            "github.com/example/opal",
            "http://github.com/example/opal",
            "https://github.com/example",
            "https://github.com/example/opal/releases",
            "https://gitlab.com/example/opal",
            "https://github.com/ex ample/opal",
        ] {
            assert!(Repository::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("v1.1", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(is_newer("1.0.0-beta.10", "1.0.0-beta.2"));
        assert!(is_newer("1.0.0-rc.1", "1.0.0-beta.9"));
        assert!(is_newer("1.0.0-beta.1", "1.0.0-beta"));
        assert!(is_newer("1.0.0-beta", "1.0.0-7"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0+build.5", "1.0.0"));
        assert!(!is_newer("1.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.0.0-beta.2", "1.0.0"));
        assert!(!is_newer("latest", "1.0.0"));
        assert!(!is_newer("1.0.0.0", "0.1.0"));
        assert!(!is_newer("1..0", "0.1.0"));
        assert!(!is_newer("1.0.0-", "0.1.0"));
    }

    #[test]
    fn reads_github_releases() {
        let repo = Repository::parse("https://github.com/example/opal").unwrap();
        let release = parse_release(
            &repo,
            r#"{"tag_name": "v1.2.0", "html_url": "https://github.com/example/opal/releases/tag/v1.2.0", "name": "Opal 1.2"}"#,
        )
        .unwrap();
        assert_eq!(release.version, "1.2.0");
        assert_eq!(
            release.url,
            "https://github.com/example/opal/releases/tag/v1.2.0"
        );

        // A page somewhere other than GitHub is not opened.
        let release = parse_release(
            &repo,
            r#"{"tag_name": "1.3.0", "html_url": "file:///etc/passwd"}"#,
        )
        .unwrap();
        assert_eq!(release.url, repo.download_page());

        assert!(parse_release(&repo, r#"{"tag_name": "nightly"}"#).is_err());
        assert!(parse_release(&repo, r#"{"message": "Not Found"}"#).is_err());
        assert!(parse_release(&repo, "<html>").is_err());
    }
}
