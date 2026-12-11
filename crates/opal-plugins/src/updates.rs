//! Plugin updates: a plugin's `updates` address is an HTTPS JSON file
//! listing its versions.
//!
//! ```json
//! {
//!   "format": "opal.plugin.updates",
//!   "formatVersion": 1,
//!   "versions": [
//!     {
//!       "version": "1.2.0",
//!       "opal": ">=0.2, <2",
//!       "url": "https://example.org/opal/planning-centre-1.2.0.opalplugin",
//!       "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
//!       "notes": "Brings in songs’ keys."
//!     }
//!   ]
//! }
//! ```
//!
//! Opal offers the newest version that is newer than the installed one and
//! whose `opal` range includes this Opal. Nothing installs on its own: the
//! downloaded file goes through the same dialog as any other.

use std::io::Read;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::version;

/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The most an updates file may hold.
const FILE_LIMIT: u64 = 1024 * 1024;
/// The most a plugin file may hold.
const PLUGIN_LIMIT: u64 = 64 * 1024 * 1024;

/// An updates file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesFile {
    /// `opal.plugin.updates`.
    #[serde(default)]
    pub format: String,
    /// The versions, in any order.
    #[serde(default)]
    pub versions: Vec<Release>,
}

/// One version in an updates file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Release {
    /// Its version, such as `1.2.0`.
    pub version: String,
    /// The Opal versions it works with; empty for any.
    #[serde(default)]
    pub opal: String,
    /// Where its plugin file is, over HTTPS.
    pub url: String,
    /// The plugin file's SHA-256, in hex.
    pub sha256: String,
    /// What is new; may be empty.
    #[serde(default)]
    pub notes: String,
}

impl UpdatesFile {
    /// Reads an updates file.
    ///
    /// # Errors
    ///
    /// When it isn't one, in English.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: Self = serde_json::from_str(text)
            .map_err(|error| format!("its updates file isn’t valid: {error}"))?;
        if file.format != "opal.plugin.updates" {
            return Err("its updates file isn’t an Opal plugin updates file".into());
        }
        Ok(file)
    }

    /// The newest release newer than `installed` that works with Opal
    /// `opal`, if any.
    #[must_use]
    pub fn newest(&self, installed: &str, opal: &str) -> Option<&Release> {
        let installed = version::parse(installed)?;
        let opal = version::parse(opal)?;
        self.versions
            .iter()
            .filter(|release| version::parse(&release.version).is_some_and(|v| v > installed))
            .filter(|release| {
                release.opal.trim().is_empty()
                    || version::Range::parse(&release.opal)
                        .is_some_and(|range| range.contains(opal))
            })
            .filter(|release| release.url.starts_with("https://"))
            .max_by(|a, b| version::compare(&a.version, &b.version))
    }
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_global(Some(TIMEOUT))
        .user_agent(format!("Opal Presenter/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Downloads the updates file at `url`.
///
/// # Errors
///
/// When it can't be reached or read, in English.
pub fn fetch(url: &str) -> Result<UpdatesFile, String> {
    if !url.starts_with("https://") {
        return Err("its updates address isn’t https://".into());
    }
    let text = agent()
        .get(url)
        .call()
        .map_err(|error| error.to_string())?
        .body_mut()
        .with_config()
        .limit(FILE_LIMIT)
        .read_to_string()
        .map_err(|error| error.to_string())?;
    UpdatesFile::parse(&text)
}

/// Whether `bytes` are the file `sha256` (hex) names.
#[must_use]
pub fn matches(bytes: &[u8], sha256: &str) -> bool {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex.eq_ignore_ascii_case(sha256.trim())
}

/// Downloads `release`'s plugin file and checks it.
///
/// # Errors
///
/// When it can't be downloaded, or isn't the file the updates file names,
/// in English.
pub fn download(release: &Release) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    agent()
        .get(&release.url)
        .call()
        .map_err(|error| error.to_string())?
        .body_mut()
        .with_config()
        .limit(PLUGIN_LIMIT)
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if matches(&bytes, &release.sha256) {
        Ok(bytes)
    } else {
        Err("the download didn’t match its checksum".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
        "format": "opal.plugin.updates",
        "formatVersion": 1,
        "future": true,
        "versions": [
            { "version": "1.1.0", "url": "https://example.org/a-1.1.0.opalplugin", "sha256": "00" },
            { "version": "1.3.0", "opal": ">=9", "url": "https://example.org/a-1.3.0.opalplugin", "sha256": "00" },
            { "version": "1.2.0", "opal": ">=0.1, <2", "url": "https://example.org/a-1.2.0.opalplugin", "sha256": "00", "notes": "Faster." },
            { "version": "1.2.5", "url": "http://example.org/a-1.2.5.opalplugin", "sha256": "00" }
        ]
    }"#;

    #[test]
    fn the_newest_version_that_fits_is_offered() {
        let file = UpdatesFile::parse(FILE).unwrap();
        let newest = file.newest("1.0.0", "0.4.0").unwrap();
        assert_eq!(newest.version, "1.2.0");
        assert_eq!(newest.notes, "Faster.");
        assert_eq!(file.newest("1.2.0", "0.4.0"), None);
        assert!(UpdatesFile::parse(r#"{ "versions": [] }"#).is_err());
    }

    #[test]
    fn a_download_is_checked() {
        let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(matches(b"hello", hash));
        assert!(matches(b"hello", &hash.to_uppercase()));
        assert!(!matches(b"hello!", hash));
    }
}
