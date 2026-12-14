//! The MCP server: every Opal command and query, through tools, for
//! assistants.
//!
//! - **Transport.** Streamable HTTP (rmcp) through axum, at `/mcp`, on
//!   127.0.0.1 and, when `mcp.set_network` turns it on, on this computer's
//!   network address too (same port). Clients that only speak stdio use the
//!   `opal-mcp-stdio` bridge.
//! - **Tools** are generated from the registry ([`tools`]): one per area,
//!   such as `live` or `service`, taking `{"command": <id>, "params": …}`.
//!   Input schemas and results come from `opal-api`, so a new command joins
//!   its area's tool with no code here. Results are envelopes; screenshots
//!   are images.
//! - **Access.** Every request needs `Authorization: Bearer <token>`. A
//!   token carries a scope (`read`, `control` or `edit`): commands a token
//!   cannot use are not listed, and the core checks the scope again on every
//!   call. Tokens are made, shown (once, with a QR code in the interface)
//!   and revoked through commands, and take effect at once; this
//!   computer's own token is refused on the network listener. See
//!   [`access`] and [`store`].
//! - **Events.** `GET /events` streams the core's events as server-sent
//!   events, one JSON `EventRecord` per event, named by its `type`.

pub mod access;
pub mod store;
pub mod tools;

use std::convert::Infallible;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures::Stream;
use opal_api::Scope;
use opal_core::CoreHandle;
use opal_i18n::{DEFAULT_LOCALE, Localiser};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::oneshot;

pub use access::{Access, LocalAccess, config_dir};
pub use store::AccessStore;

/// The port the server listens on unless told otherwise. If it is taken,
/// the server picks a free one and says so in `mcp-local.json`.
pub const DEFAULT_PORT: u16 = 7311;

/// The command text the tool titles come from.
const COMMANDS_FTL: &str = include_str!("../../../i18n/en-AU/commands.ftl");

/// How to start the server.
#[derive(Debug, Clone)]
pub struct Options {
    /// The port on 127.0.0.1. Zero picks a free one.
    pub port: u16,
    /// Where the token files live. `None` uses [`config_dir`].
    pub dir: Option<PathBuf>,
}

impl Default for Options {
    /// [`DEFAULT_PORT`], or `OPAL_MCP_PORT` if set.
    fn default() -> Self {
        let port = std::env::var("OPAL_MCP_PORT")
            .ok()
            .and_then(|port| port.parse().ok())
            .unwrap_or(DEFAULT_PORT);
        Self { port, dir: None }
    }
}

/// A running server. Dropping it stops the server.
#[derive(Debug)]
pub struct McpServer {
    /// Where it listens.
    pub address: SocketAddr,
    /// How local clients reach it.
    pub local: LocalAccess,
    stop: Option<oneshot::Sender<()>>,
}

impl Drop for McpServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// Starts the server on the current tokio runtime: loads or creates the
/// tokens, listens on 127.0.0.1, and writes `mcp-local.json`.
pub async fn start(core: CoreHandle, options: Options) -> io::Result<McpServer> {
    let dir = options
        .dir
        .clone()
        .or_else(config_dir)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
    let store = AccessStore::open(&dir)?;
    start_with(core, options, store).await
}

/// Starts the server with `store`, which the core shares (plug it in with
/// `CoreBuilder::access_port`, so tokens made in the interface work at
/// once).
pub async fn start_with(
    core: CoreHandle,
    options: Options,
    store: Arc<AccessStore>,
) -> io::Result<McpServer> {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", options.port)).await {
        Ok(listener) => listener,
        Err(error) if options.port != 0 => {
            eprintln!(
                "[opal-mcp] port {} is not available ({error}); using another",
                options.port
            );
            tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?
        }
        Err(error) => return Err(error),
    };
    let address = listener.local_addr()?;
    let local = store.publish(address)?;

    let mut config = StreamableHttpServerConfig::default();
    // Browsers on other sites must not drive the operator's screens.
    config.allowed_origins = vec!["http://localhost:*".into(), "http://127.0.0.1:*".into()];
    let sessions = config.cancellation_token.clone();
    let app = router(core.clone(), Arc::clone(&store), false, config.clone());
    let (stop, stopped) = oneshot::channel::<()>();
    let (stop_all, _) = tokio::sync::watch::channel(false);
    let mut stopping = stop_all.subscribe();
    tokio::spawn(async move {
        let shutdown = async move {
            let _ = stopped.await;
            sessions.cancel();
            let _ = stop_all.send(true);
        };
        if let Err(error) = axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await
        {
            eprintln!("[opal-mcp] the server stopped: {error}");
        }
    });
    // The network listener follows `mcp.set_network`.
    let network_app = router(core, Arc::clone(&store), true, config);
    let mut network = store.network_watch();
    let port = address.port();
    tokio::spawn(async move {
        loop {
            if *stopping.borrow() {
                return;
            }
            let on = *network.borrow_and_update();
            if on {
                serve_network(network_app.clone(), port, &mut network, &mut stopping).await;
            } else {
                tokio::select! {
                    changed = network.changed() => if changed.is_err() { return },
                    _ = stopping.changed() => return,
                }
            }
        }
    });
    Ok(McpServer {
        address,
        local,
        stop: Some(stop),
    })
}

/// Serves `app` on this computer's network address until the network is
/// turned off or the server stops.
async fn serve_network(
    app: Router,
    port: u16,
    network: &mut tokio::sync::watch::Receiver<bool>,
    stopping: &mut tokio::sync::watch::Receiver<bool>,
) {
    let Some(ip) = store::network_address() else {
        eprintln!("[opal-mcp] this computer has no network address; waiting");
        tokio::select! {
            _ = network.changed() => {}
            _ = stopping.changed() => {}
            () = tokio::time::sleep(std::time::Duration::from_secs(10)) => {}
        }
        return;
    };
    let listener = match tokio::net::TcpListener::bind((ip, port)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("[opal-mcp] can't listen on {ip}:{port}: {error}");
            tokio::select! {
                _ = network.changed() => {}
                _ = stopping.changed() => {}
                () = tokio::time::sleep(std::time::Duration::from_secs(10)) => {}
            }
            return;
        }
    };
    let mut off = network.clone();
    let mut stop = stopping.clone();
    let shutdown = async move {
        tokio::select! {
            () = async {
                while off.changed().await.is_ok() {
                    if !*off.borrow() {
                        break;
                    }
                }
            } => {}
            _ = stop.changed() => {}
        }
    };
    if let Err(error) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
    {
        eprintln!("[opal-mcp] the network listener stopped: {error}");
    }
    // Let the loop see the change that stopped it.
    network.borrow_and_update();
}

/// The HTTP routes: `/mcp` and `/events`, behind bearer tokens.
/// `network` routes refuse this computer's own token.
pub fn router(
    core: CoreHandle,
    store: Arc<AccessStore>,
    network: bool,
    config: StreamableHttpServerConfig,
) -> Router {
    let handler = OpalMcp::new(core.clone());
    let mcp = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .nest_service("/mcp", mcp)
        .route("/events", get(events))
        .with_state(core)
        .layer(middleware::from_fn_with_state(
            (store, network),
            authenticate,
        ))
}

/// Checks the bearer token and records its scope on the request.
async fn authenticate(
    State((store, network)): State<(Arc<AccessStore>, bool)>,
    mut request: Request,
    next: Next,
) -> Response {
    let scope = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| store.scope_of(token.trim(), network));
    match scope {
        Some(scope) => {
            request.extensions_mut().insert(scope);
            next.run(request).await
        }
        None => (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))],
            "Opal Presenter needs a token: send `Authorization: Bearer <token>`. \
             The token for this computer is in mcp-local.json in Opal's settings folder.",
        )
            .into_response(),
    }
}

/// `GET /events`: the core's events as server-sent events.
async fn events(
    State(core): State<CoreHandle>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let receiver = core.subscribe();
    let stream = futures::stream::unfold(receiver, |mut receiver| async move {
        let event = match receiver.recv().await {
            Ok(record) => {
                let name = serde_json::to_value(&record.event)
                    .ok()
                    .and_then(|value| {
                        value
                            .get("type")
                            .and_then(|t| t.as_str())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "event".into());
                SseEvent::default()
                    .event(name)
                    .id(record.revision.to_string())
                    .data(serde_json::to_string(&record).unwrap_or_default())
            }
            // Missed events: re-read `live_state` and carry on.
            Err(RecvError::Lagged(missed)) => SseEvent::default()
                .event("lagged")
                .data(format!("{{\"missed\":{missed}}}")),
            Err(RecvError::Closed) => return None,
        };
        Some((Ok(event), receiver))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// The tools for each scope, with and without developer mode, made once:
/// tool titles come from Fluent, whose bundles cannot be shared between
/// threads.
#[derive(Debug)]
struct ToolLists {
    /// The tools for a scope and whether developer mode is on.
    lists: Vec<(Scope, bool, Vec<Tool>)>,
    /// The title of the plugin command tool.
    plugin_title: String,
}

fn all_tools() -> Arc<ToolLists> {
    let text =
        Localiser::new(DEFAULT_LOCALE, &[COMMANDS_FTL]).expect("the bundled command text loads");
    let mut lists = Vec::new();
    for scope in [Scope::Read, Scope::Control, Scope::Edit] {
        for developer in [false, true] {
            lists.push((scope, developer, tools::tools(scope, developer, &text)));
        }
    }
    Arc::new(ToolLists {
        lists,
        plugin_title: tools::plugin_tool_title(&text),
    })
}

/// The clients to tell when the tools change.
type Peers = Arc<std::sync::Mutex<Vec<rmcp::Peer<RoleServer>>>>;

/// The MCP handler.
#[derive(Clone)]
pub struct OpalMcp {
    core: CoreHandle,
    tools: Arc<ToolLists>,
    peers: Peers,
}

impl OpalMcp {
    /// A handler for `core`. On a tokio runtime, it tells clients that have
    /// listed the tools when plugins change them (`tools/list_changed`).
    #[must_use]
    pub fn new(core: CoreHandle) -> Self {
        let peers = Peers::default();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(tell_of_plugin_changes(core.subscribe(), Arc::clone(&peers)));
        }
        Self {
            core,
            tools: all_tools(),
            peers,
        }
    }

    /// Remembers a client, to tell it when the tools change.
    fn remember(&self, peer: &rmcp::Peer<RoleServer>) {
        let mut peers = self
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        peers.retain(|known| !known.is_transport_closed());
        if peers.len() < 64 {
            peers.push(peer.clone());
        }
    }

    /// The tools a caller holding `scope` sees, but not the plugin command
    /// tool. Developer commands are listed only if `developer`.
    #[must_use]
    pub fn tools_for(&self, scope: Scope, developer: bool) -> Vec<Tool> {
        self.tools
            .lists
            .iter()
            .find(|(s, d, _)| *s == scope && *d == developer)
            .map_or_default(|(_, _, tools)| tools.clone())
    }
}

/// Tells the clients in `peers` that the tools changed whenever plugins
/// change, or developer mode is turned on or off.
async fn tell_of_plugin_changes(
    mut events: tokio::sync::broadcast::Receiver<opal_api::EventRecord>,
    peers: Peers,
) {
    let mut developer = None;
    loop {
        match events.recv().await {
            Ok(record) if matches!(record.event, opal_api::Event::PluginsChanged {}) => {}
            Ok(opal_api::EventRecord {
                event: opal_api::Event::GeneralSettingsChanged { general },
                ..
            }) if developer.replace(general.developer_mode) != Some(general.developer_mode) => {}
            Ok(_) | Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        }
        let known: Vec<_> = peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .drain(..)
            .collect();
        let mut still = Vec::with_capacity(known.len());
        for peer in known {
            if !peer.is_transport_closed() && peer.notify_tool_list_changed().await.is_ok() {
                still.push(peer);
            }
        }
        peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(still);
    }
}

/// The scope the authentication layer recorded. Requests that did not come
/// through it (none should) get the least.
fn scope_of(context: &RequestContext<RoleServer>) -> Scope {
    context
        .extensions
        .get::<axum::http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<Scope>().copied())
        .unwrap_or(Scope::Read)
}

impl ServerHandler for OpalMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
        )
        .with_server_info(Implementation::new(
            "opal-presenter",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(tools::INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.remember(&context.peer);
        let scope = scope_of(&context);
        let developer = self
            .core
            .ask(opal_api::GetSettings {})
            .await
            .is_ok_and(|settings| settings.general.developer_mode);
        let mut tools = self.tools_for(scope, developer);
        let plugins = self
            .core
            .ask(opal_api::ListPlugins {})
            .await
            .unwrap_or_default();
        tools.extend(tools::plugin_tool(
            &plugins,
            scope,
            &self.tools.plugin_title,
        ));
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let result = tools::call(
            &self.core,
            &request.name,
            request.arguments,
            scope_of(&context),
        )
        .await;
        Ok(result.into())
    }
}
