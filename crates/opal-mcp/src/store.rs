//! The token store the running server and the core share: tokens made and
//! revoked from the interface take effect at once, and the network
//! listener turns on and off (`mcp.create_token`, `mcp.revoke_token`,
//! `mcp.set_network`, through the core's `AccessPort`).
//!
//! A new token's secret is kept in memory for [`PAIRING_FOR`] so Opal's
//! own interface can show it (as text and a QR code), then forgotten: only
//! its hash is stored. It never goes through the API.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use opal_api::{ApiError, McpAccess, McpPairing, McpToken, Scope};
use opal_core::ports::AccessPort;
use tokio::sync::watch;

use crate::access::{Access, LOCAL_TOKEN_ID, LocalAccess, Tokens};

/// How long a new token's secret can be shown.
pub const PAIRING_FOR: Duration = Duration::from_mins(10);

/// Who may use the server. Shared by the server, which checks tokens on
/// every request, and the core, which changes them.
#[derive(Debug)]
pub struct AccessStore {
    /// Where the token file lives; `None` keeps everything in memory.
    dir: Option<PathBuf>,
    tokens: RwLock<Tokens>,
    local_token: String,
    /// New tokens' secrets, while they may still be shown.
    fresh: Mutex<HashMap<String, (String, Instant)>>,
    /// Whether other computers may connect; the server follows it.
    network: watch::Sender<bool>,
    /// The port the server listens on, once it does.
    port: AtomicU16,
}

impl AccessStore {
    /// Loads the tokens in `dir` (making this computer's token if needed).
    pub fn open(dir: &Path) -> io::Result<Arc<Self>> {
        let access = Access::load_or_create(dir)?;
        let network = access.tokens.network;
        Ok(Arc::new(Self {
            dir: Some(dir.to_owned()),
            tokens: RwLock::new(access.tokens),
            local_token: access.local_token,
            fresh: Mutex::new(HashMap::new()),
            network: watch::Sender::new(network),
            port: AtomicU16::new(0),
        }))
    }

    /// Tokens kept only in memory, with `local` as this computer's token.
    /// For tests.
    #[must_use]
    pub fn in_memory(tokens: Tokens, local: &str) -> Arc<Self> {
        let network = tokens.network;
        Arc::new(Self {
            dir: None,
            tokens: RwLock::new(tokens),
            local_token: local.to_owned(),
            fresh: Mutex::new(HashMap::new()),
            network: watch::Sender::new(network),
            port: AtomicU16::new(0),
        })
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Tokens> {
        self.tokens.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// The scope `token` grants on a listener for this computer only
    /// (`network` false) or for the network. This computer's own token
    /// works only on this computer.
    #[must_use]
    pub fn scope_of(&self, token: &str, network: bool) -> Option<Scope> {
        let tokens = self.read();
        let entry = tokens.entry_of(token)?;
        if network && entry.id == LOCAL_TOKEN_ID {
            return None;
        }
        Some(entry.scope)
    }

    /// This computer's token.
    #[must_use]
    pub fn local_token(&self) -> &str {
        &self.local_token
    }

    /// Writes `mcp-local.json` for a server listening at `address`.
    pub fn publish(&self, address: SocketAddr) -> io::Result<LocalAccess> {
        self.port.store(address.port(), Ordering::Relaxed);
        let base = format!("http://{address}");
        let local = LocalAccess {
            url: format!("{base}/mcp"),
            events_url: format!("{base}/events"),
            token: self.local_token.clone(),
        };
        if let Some(dir) = &self.dir {
            crate::access::write_local(dir, &local)?;
        }
        Ok(local)
    }

    /// Follows whether other computers may connect.
    #[must_use]
    pub fn network_watch(&self) -> watch::Receiver<bool> {
        self.network.subscribe()
    }

    fn save(&self, tokens: &Tokens) -> Result<(), ApiError> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        crate::access::write_tokens(dir, tokens).map_err(|error| ApiError::Internal {
            problem: format!("could not save the MCP tokens: {error}"),
        })
    }

    /// The addresses other computers use while the network is on.
    fn network_urls(&self) -> Vec<String> {
        let port = self.port.load(Ordering::Relaxed);
        if !*self.network.borrow() || port == 0 {
            return Vec::new();
        }
        network_address().map_or_else(Vec::new, |ip| {
            vec![format!("http://{}/mcp", SocketAddr::new(ip, port))]
        })
    }
}

/// This computer's address on the network: the one it would use to reach
/// the internet. Nothing is sent; the system only picks a route.
#[must_use]
pub fn network_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    // TEST-NET-1: never answered, never routed to anyone.
    socket.connect(("192.0.2.1", 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// A token's id from its label: lowercase letters and digits joined by
/// dashes, made unique among `taken`.
fn id_for(label: &str, taken: &[String]) -> String {
    let base: String = label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() || base == LOCAL_TOKEN_ID {
        "token".to_owned()
    } else {
        base.chars().take(32).collect()
    };
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

impl AccessPort for AccessStore {
    fn access(&self) -> McpAccess {
        let tokens = self.read();
        let mut list: Vec<McpToken> = tokens
            .tokens
            .iter()
            .map(|entry| McpToken {
                id: entry.id.clone(),
                label: entry.label.clone(),
                scope: entry.scope,
                this_computer_only: entry.id == LOCAL_TOKEN_ID,
            })
            .collect();
        list.sort_by_key(|token| !token.this_computer_only);
        McpAccess {
            network: *self.network.borrow(),
            addresses: self.network_urls(),
            tokens: list,
        }
    }

    fn create_token(&self, label: &str, scope: Scope) -> Result<McpToken, ApiError> {
        let secret = crate::access::new_token().map_err(|error| ApiError::Internal {
            problem: format!("could not make a token: {error}"),
        })?;
        let mut tokens = self.tokens.write().unwrap_or_else(PoisonError::into_inner);
        let taken: Vec<String> = tokens.tokens.iter().map(|e| e.id.clone()).collect();
        let id = id_for(label, &taken);
        let mut changed = tokens.clone();
        changed.set(&id, label, scope, &secret);
        self.save(&changed)?;
        *tokens = changed;
        drop(tokens);
        let mut fresh = self.fresh.lock().unwrap_or_else(PoisonError::into_inner);
        fresh.retain(|_, (_, made)| made.elapsed() < PAIRING_FOR);
        fresh.insert(id.clone(), (secret, Instant::now()));
        Ok(McpToken {
            id,
            label: label.to_owned(),
            scope,
            this_computer_only: false,
        })
    }

    fn revoke_token(&self, id: &str) -> Result<(), ApiError> {
        let refuse = |problem: String| ApiError::InvalidArguments {
            command: "mcp.revoke_token".into(),
            problem,
        };
        if id == LOCAL_TOKEN_ID {
            return Err(refuse("this computer's own token can't be revoked".into()));
        }
        let mut tokens = self.tokens.write().unwrap_or_else(PoisonError::into_inner);
        if !tokens.tokens.iter().any(|entry| entry.id == id) {
            return Err(refuse(format!("there is no token `{id}`")));
        }
        let mut changed = tokens.clone();
        changed.tokens.retain(|entry| entry.id != id);
        self.save(&changed)?;
        *tokens = changed;
        self.fresh
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        Ok(())
    }

    fn pairing(&self, id: &str) -> Result<McpPairing, ApiError> {
        let fresh = self.fresh.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((secret, made)) = fresh
            .get(id)
            .filter(|(_, made)| made.elapsed() < PAIRING_FOR)
        else {
            return Err(ApiError::InvalidArguments {
                command: "mcp.create_token".into(),
                problem: format!("token `{id}` can no longer be shown; revoke it and make another"),
            });
        };
        let _ = made;
        let url = self.network_urls().into_iter().next().unwrap_or_else(|| {
            format!("http://127.0.0.1:{}/mcp", self.port.load(Ordering::Relaxed))
        });
        Ok(McpPairing {
            id: id.to_owned(),
            url,
            token: secret.clone(),
        })
    }

    fn set_network(&self, enabled: bool) -> Result<(), ApiError> {
        let mut tokens = self.tokens.write().unwrap_or_else(PoisonError::into_inner);
        if tokens.network != enabled {
            let mut changed = tokens.clone();
            changed.network = enabled;
            self.save(&changed)?;
            *tokens = changed;
        }
        drop(tokens);
        self.network.send_replace(enabled);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Arc<AccessStore> {
        let mut tokens = Tokens::default();
        tokens.set(LOCAL_TOKEN_ID, "This computer", Scope::Edit, "local-secret");
        AccessStore::in_memory(tokens, "local-secret")
    }

    #[test]
    fn makes_shows_and_revokes_tokens() {
        let store = store();
        let made = store
            .create_token("Worship leader's iPad", Scope::Control)
            .unwrap();
        assert_eq!(made.id, "worship-leader-s-ipad");
        let pairing = store.pairing(&made.id).unwrap();
        assert_eq!(store.scope_of(&pairing.token, true), Some(Scope::Control));
        assert_eq!(store.scope_of(&pairing.token, false), Some(Scope::Control));
        // The same label again gets its own id.
        let again = store
            .create_token("Worship leader's iPad", Scope::Read)
            .unwrap();
        assert_eq!(again.id, "worship-leader-s-ipad-2");

        let access = store.access();
        assert_eq!(access.tokens.len(), 3);
        assert!(access.tokens[0].this_computer_only);

        store.revoke_token(&made.id).unwrap();
        assert_eq!(store.scope_of(&pairing.token, false), None);
        assert!(store.pairing(&made.id).is_err());
        assert!(store.revoke_token(LOCAL_TOKEN_ID).is_err());
        assert!(store.revoke_token("nobody").is_err());
    }

    #[test]
    fn this_computers_token_stays_on_this_computer() {
        let store = store();
        assert_eq!(store.scope_of("local-secret", false), Some(Scope::Edit));
        assert_eq!(store.scope_of("local-secret", true), None);
        assert_eq!(store.scope_of("guess", false), None);
    }

    #[test]
    fn the_network_switch_is_kept_and_followed() {
        let store = store();
        let watch = store.network_watch();
        assert!(!*watch.borrow());
        store.set_network(true).unwrap();
        assert!(*watch.borrow());
        assert!(store.access().network);
    }

    #[test]
    fn ids_are_tidy() {
        assert_eq!(id_for("Local", &[]), "token");
        assert_eq!(id_for("  ", &[]), "token");
        assert_eq!(id_for("Stage iPad", &["stage-ipad".into()]), "stage-ipad-2");
    }
}
