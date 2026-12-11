//! Plugin signatures: optional, minisign (Ed25519), and
//! checked by key continuity. A signed plugin holds [`PUBLIC_KEY_FILE`], a
//! minisign public key, and [`SIGNATURE_FILE`], which signs the plugin's
//! content digest ([`Digest`]). The key proves only that two versions
//! came from the same hands; Opal remembers it and flags a change.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read;

use sha2::{Digest as _, Sha256};

/// The publisher's minisign public key, in `minisign.pub` form.
pub const PUBLIC_KEY_FILE: &str = "publisher.pub";
/// The minisign signature of the content digest.
pub const SIGNATURE_FILE: &str = "signature.minisig";

/// Keys Opal knows by name, as `(name, public key in base64)`. Opal's own
/// key goes here once the owner has made it.
pub const KNOWN_KEYS: &[(&str, &str)] = &[];

/// A plugin's content digest: one line per file, `sha256  name`, sorted by
/// name, leaving out the key and signature themselves. This text is what
/// a signature signs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Digest {
    files: BTreeMap<String, String>,
}

impl Digest {
    /// Adds a file, by its path in the plugin (`/` between folders).
    pub fn add(&mut self, name: &str, mut content: impl Read) -> std::io::Result<()> {
        if name == PUBLIC_KEY_FILE || name == SIGNATURE_FILE {
            return Ok(());
        }
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = content.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        let mut hash = String::with_capacity(64);
        for byte in hasher.finalize() {
            let _ = write!(hash, "{byte:02x}");
        }
        self.files.insert(name.to_owned(), hash);
        Ok(())
    }

    /// The digest's text.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (name, hash) in &self.files {
            let _ = writeln!(text, "{hash}  {name}");
        }
        text
    }
}

/// Who signed a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer {
    /// The public key, in base64: what Opal remembers.
    pub key: String,
    /// Its short fingerprint, such as `4F2A 91C3 0B77 E512`.
    pub fingerprint: String,
    /// Its name, if Opal knows the key ([`KNOWN_KEYS`]).
    pub known_as: Option<String>,
}

impl Signer {
    /// Reads a `minisign.pub`-form public key, without checking anything
    /// it signed.
    pub fn from_public_key(text: &str) -> Result<Self, String> {
        let key = key_line(text).ok_or("the publisher key is empty")?;
        minisign_verify::PublicKey::from_base64(key)
            .map_err(|error| format!("the publisher key can't be read: {error}"))?;
        let fingerprint = fingerprint(key).ok_or("the publisher key can't be read")?;
        let known_as = KNOWN_KEYS
            .iter()
            .find(|(_, known)| *known == key)
            .map(|(name, _)| (*name).to_owned());
        Ok(Self {
            key: key.to_owned(),
            fingerprint,
            known_as,
        })
    }
}

/// Checks that `signature` signs `digest` with `public_key`. Returns who
/// signed it.
pub fn verify(public_key: &str, signature: &str, digest: &Digest) -> Result<Signer, String> {
    let signer = Signer::from_public_key(public_key)?;
    let key = minisign_verify::PublicKey::from_base64(&signer.key)
        .map_err(|error| format!("the publisher key can't be read: {error}"))?;
    let signature = minisign_verify::Signature::decode(signature)
        .map_err(|error| format!("the signature can't be read: {error}"))?;
    key.verify(digest.text().as_bytes(), &signature, false)
        .map_err(|_| "the signature doesn't match the plugin's files".to_owned())?;
    Ok(signer)
}

/// The key line of a `minisign.pub` file: its last line that isn't a
/// comment.
fn key_line(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
}

/// The key's id (bytes 2 to 10 of the key), in four groups of hex.
fn fingerprint(key: &str) -> Option<String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(key).ok()?;
    let id = bytes.get(2..10)?;
    let mut text = String::new();
    for (index, byte) in id.iter().enumerate() {
        if index > 0 && index % 2 == 0 {
            text.push(' ');
        }
        let _ = write!(text, "{byte:02X}");
    }
    Some(text)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Signs `digest` with a new throwaway key: the key file's text, then
    /// the signature's.
    pub(crate) fn sign(digest: &Digest) -> (String, String) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        let signature = minisign::sign(
            Some(&pair.pk),
            &pair.sk,
            digest.text().as_bytes(),
            Some("test"),
            None,
        )
        .unwrap();
        (pair.pk.to_box().unwrap().to_string(), signature.to_string())
    }

    #[test]
    fn the_digest_lists_files_by_name_without_the_signature() {
        let mut digest = Digest::default();
        digest.add("b.txt", &b"b"[..]).unwrap();
        digest.add("a.txt", &b"a"[..]).unwrap();
        digest.add(SIGNATURE_FILE, &b"x"[..]).unwrap();
        let text = digest.text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0],
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb  a.txt"
        );
    }

    #[test]
    fn a_signature_is_checked_against_the_files() {
        let mut digest = Digest::default();
        digest.add("manifest.json", &b"{}"[..]).unwrap();
        let (key, signature) = sign(&digest);
        let signer = verify(&key, &signature, &digest).unwrap();
        assert_eq!(signer.fingerprint.len(), 19);
        assert_eq!(signer.known_as, None);

        let mut changed = Digest::default();
        changed.add("manifest.json", &b"{ }"[..]).unwrap();
        assert!(verify(&key, &signature, &changed).is_err());
        let (other_key, _) = sign(&digest);
        assert!(verify(&other_key, &signature, &digest).is_err());
    }

    #[test]
    fn a_bad_key_is_refused() {
        assert!(Signer::from_public_key("untrusted comment: minisign public key\nRWQ=").is_err());
        assert!(Signer::from_public_key("").is_err());
    }
}
