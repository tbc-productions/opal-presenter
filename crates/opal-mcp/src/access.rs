//! Who may use the MCP server, and with which scope.
//!
//! Clients send `Authorization: Bearer <token>`. Tokens are kept hashed
//! (SHA-256) in `mcp-tokens.json`, each with a scope and a label, so later
//! milestones can add more (scoped tokens for other computers, created and
//! shown as a QR code in the interface) without changing the format.
//!
//! For M1 there is one token, for this computer, with every scope. Its plain
//! text is written to `mcp-local.json` (readable only by the user, on Unix),
//! together with the server's address, so local clients such as
//! `opal-mcp-stdio` can find and use the running app without setup.
//!
//! Both files live in the configuration directory (`OPAL_CONFIG_DIR` if
//! set), never in a library folder.

use std::io;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use opal_api::Scope;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const TOKENS_FILE: &str = "mcp-tokens.json";
const LOCAL_FILE: &str = "mcp-local.json";
const TOKENS_VERSION: u32 = 1;
/// The id of the token for this computer.
pub const LOCAL_TOKEN_ID: &str = "local";

/// The configuration directory: `OPAL_CONFIG_DIR`, or the platform's own.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    opal_dirs::config_dir()
}

/// One stored token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenEntry {
    /// A stable id, such as `local`.
    pub id: String,
    /// Who it is for, shown when managing tokens.
    pub label: String,
    /// What it allows.
    pub scope: Scope,
    /// The SHA-256 of the token, in lower-case hex.
    pub sha256: String,
    /// Fields from newer versions, kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Every token the server accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// The file format's version.
    pub version: u32,
    /// The tokens.
    pub tokens: Vec<TokenEntry>,
    /// Whether other computers on the network may connect.
    #[serde(default)]
    pub network: bool,
    /// Fields from newer versions, kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Tokens {
    fn default() -> Self {
        Self {
            version: TOKENS_VERSION,
            tokens: Vec::new(),
            network: false,
            extra: serde_json::Map::new(),
        }
    }
}

impl Tokens {
    /// The scope `token` grants, if it is one of these.
    #[must_use]
    pub fn scope_of(&self, token: &str) -> Option<Scope> {
        self.entry_of(token).map(|entry| entry.scope)
    }

    /// The entry for `token`, if it is one of these.
    #[must_use]
    pub fn entry_of(&self, token: &str) -> Option<&TokenEntry> {
        let hash = hash(token);
        self.tokens.iter().find(|entry| entry.sha256 == hash)
    }

    /// Adds or replaces the token with `id`.
    pub fn set(&mut self, id: &str, label: &str, scope: Scope, token: &str) {
        self.tokens.retain(|entry| entry.id != id);
        self.tokens.push(TokenEntry {
            id: id.to_owned(),
            label: label.to_owned(),
            scope,
            sha256: hash(token),
            extra: serde_json::Map::new(),
        });
    }
}

/// How local clients reach the running app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAccess {
    /// The MCP endpoint, such as `http://127.0.0.1:7311/mcp`.
    pub url: String,
    /// The `/events` stream.
    pub events_url: String,
    /// The bearer token for this computer.
    pub token: String,
}

impl LocalAccess {
    /// Reads `mcp-local.json` from the configuration directory.
    pub fn read() -> io::Result<Self> {
        let dir = config_dir().ok_or_else(no_config_dir)?;
        Self::read_from(&dir)
    }

    /// Reads `mcp-local.json` from `dir`.
    pub fn read_from(dir: &Path) -> io::Result<Self> {
        let text = std::fs::read_to_string(dir.join(LOCAL_FILE))?;
        serde_json::from_str(&text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

fn no_config_dir() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "there is no configuration directory; set OPAL_CONFIG_DIR",
    )
}

/// The tokens and the local token, loaded or created in `dir`.
#[derive(Debug, Clone)]
pub struct Access {
    dir: PathBuf,
    /// Every accepted token.
    pub tokens: Tokens,
    /// This computer's token, in plain text.
    pub local_token: String,
}

impl Access {
    /// Loads the token file from `dir`, making sure this computer has a
    /// token with every scope. Reuses the token in `mcp-local.json` when it
    /// is still valid, so configured clients keep working across restarts.
    pub fn load_or_create(dir: &Path) -> io::Result<Self> {
        let mut tokens = match std::fs::read_to_string(dir.join(TOKENS_FILE)) {
            Ok(text) => serde_json::from_str::<Tokens>(&text)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Tokens::default(),
            Err(error) => return Err(error),
        };
        if tokens.version > TOKENS_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} is from a newer version of Opal Presenter",
                    dir.join(TOKENS_FILE).display()
                ),
            ));
        }
        let existing = LocalAccess::read_from(dir)
            .ok()
            .map(|local| local.token)
            .filter(|token| tokens.scope_of(token) == Some(Scope::Edit));
        let local_token = if let Some(token) = existing {
            token
        } else {
            let token = new_token()?;
            tokens.set(LOCAL_TOKEN_ID, "This computer", Scope::Edit, &token);
            write_tokens(dir, &tokens)?;
            token
        };
        Ok(Self {
            dir: dir.to_owned(),
            tokens,
            local_token,
        })
    }

    /// Writes `mcp-local.json` for a server listening at `base`, such as
    /// `http://127.0.0.1:7311`.
    pub fn publish(&self, base: &str) -> io::Result<LocalAccess> {
        let local = LocalAccess {
            url: format!("{base}/mcp"),
            events_url: format!("{base}/events"),
            token: self.local_token.clone(),
        };
        write_local(&self.dir, &local)?;
        Ok(local)
    }
}

/// Writes the token file in `dir`, readable only by the user.
pub(crate) fn write_tokens(dir: &Path, tokens: &Tokens) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    write_private(
        &dir.join(TOKENS_FILE),
        &serde_json::to_string_pretty(tokens).map_err(io::Error::other)?,
    )
}

/// Writes `mcp-local.json` in `dir`, readable only by the user.
pub(crate) fn write_local(dir: &Path, local: &LocalAccess) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    write_private(
        &dir.join(LOCAL_FILE),
        &serde_json::to_string_pretty(local).map_err(io::Error::other)?,
    )
}

/// A new random token: 32 bytes, base64url.
pub(crate) fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn hash(token: &str) -> String {
    use std::fmt::Write as _;
    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// Writes `text` to `path` atomically, readable only by the user on Unix.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let temporary = path.with_extension("json.tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opal-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn creates_a_local_token_and_keeps_it() {
        let dir = temp_dir("keep");
        let access = Access::load_or_create(&dir).unwrap();
        assert_eq!(
            access.tokens.scope_of(&access.local_token),
            Some(Scope::Edit)
        );
        assert_eq!(access.tokens.scope_of("guess"), None);
        let stored = std::fs::read_to_string(dir.join(TOKENS_FILE)).unwrap();
        assert!(
            !stored.contains(&access.local_token),
            "tokens are stored hashed"
        );

        access.publish("http://127.0.0.1:1").unwrap();
        let again = Access::load_or_create(&dir).unwrap();
        assert_eq!(again.local_token, access.local_token);
        assert_eq!(
            LocalAccess::read_from(&dir).unwrap().token,
            access.local_token
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_unknown_fields() {
        let mut tokens: Tokens =
            serde_json::from_str(r#"{ "version": 1, "tokens": [], "pairing": { "qr": true } }"#)
                .unwrap();
        tokens.set("x", "X", Scope::Read, "secret");
        let text = serde_json::to_string(&tokens).unwrap();
        assert!(text.contains("pairing"));
        assert_eq!(tokens.scope_of("secret"), Some(Scope::Read));
    }
}
