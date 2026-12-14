//! Bridges a local MCP client (stdio) to a running Opal Presenter.
//!
//! MCP clients that start a program and talk to it over stdin and stdout
//! (Claude Desktop, for one) run this. It reads the running app's address
//! and token from `mcp-local.json` in Opal's settings folder, and forwards
//! every request to the app's HTTP server on 127.0.0.1.
//!
//! The tool list is the same registry the app uses, so tools show up even
//! if the app starts after the client; calls made while the app is not
//! running return an error saying so. It is the list with developer mode
//! off, and without the plugin command tool: plugin commands run through
//! `plugin.run`.
//!
//! This is a developer and power-user tool, so its own messages are not
//! translated.

use std::process::ExitCode;

use opal_api::{ApiError, Envelope, Scope};
use opal_i18n::{DEFAULT_LOCALE, Localiser};
use opal_mcp::LocalAccess;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt};
use tokio::sync::Mutex;

const HELP: &str = "\
opal-mcp-stdio: connect an MCP client that speaks stdio to Opal Presenter

Usage:
  opal-mcp-stdio             bridge stdin and stdout to the running app
  opal-mcp-stdio --config    print the app's MCP address and token, and
                             example client settings
  opal-mcp-stdio --help      show this message

The app must be running; it writes its address and token to mcp-local.json
in Opal's settings folder (or OPAL_CONFIG_DIR).
";

const COMMANDS_FTL: &str = include_str!("../../../i18n/en-AU/commands.ftl");

fn main() -> ExitCode {
    let argument = std::env::args().nth(1);
    match argument.as_deref() {
        None => {}
        Some("--help" | "-h") => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("--config") => return print_config(),
        Some(other) => {
            eprintln!("unknown option {other}\n\n{HELP}");
            return ExitCode::FAILURE;
        }
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("opal-mcp-stdio: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(bridge()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("opal-mcp-stdio: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn bridge() -> Result<(), Box<dyn std::error::Error>> {
    let text = Localiser::new(DEFAULT_LOCALE, &[COMMANDS_FTL])?;
    let bridge = Bridge {
        tools: opal_mcp::tools::tools(Scope::Edit, false, &text),
        app: Mutex::new(None),
    };
    let service = bridge.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}

fn print_config() -> ExitCode {
    let local = match LocalAccess::read() {
        Ok(local) => local,
        Err(error) => {
            let folder = opal_mcp::config_dir()
                .map_or_else(|| "(none)".to_owned(), |dir| dir.display().to_string());
            eprintln!(
                "Opal Presenter's MCP settings could not be read from {folder} ({error}). \
                 Start Opal Presenter first."
            );
            return ExitCode::FAILURE;
        }
    };
    let bridge = std::env::current_exe().map_or_else(
        |_| "opal-mcp-stdio".into(),
        |path| path.display().to_string(),
    );
    println!("MCP address: {}", local.url);
    println!("Token:       {}", local.token);
    println!("Events:      {}", local.events_url);
    println!();
    println!("Claude Code, over HTTP:");
    println!(
        "  claude mcp add --transport http opal {} --header \"Authorization: Bearer {}\"",
        local.url, local.token
    );
    println!();
    println!("Claude Code, through this bridge:");
    println!("  claude mcp add opal -- \"{bridge}\"");
    println!();
    println!("Claude Desktop (claude_desktop_config.json):");
    println!(
        "  {}",
        serde_json::json!({ "mcpServers": { "opal": { "command": bridge } } })
    );
    ExitCode::SUCCESS
}

type AppClient = RunningService<RoleClient, ()>;

/// Answers the client on stdio, forwarding calls to the app.
struct Bridge {
    tools: Vec<Tool>,
    app: Mutex<Option<AppClient>>,
}

impl Bridge {
    /// Connects to the app if not connected, reading its address afresh.
    async fn connect(&self) -> Result<(), String> {
        let mut app = self.app.lock().await;
        if app.as_ref().is_some_and(|client| !client.is_closed()) {
            return Ok(());
        }
        let local = LocalAccess::read().map_err(|error| error.to_string())?;
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(local.url.as_str())
                .auth_header(local.token),
        );
        let client = ().serve(transport).await.map_err(|error| error.to_string())?;
        *app = Some(client);
        Ok(())
    }

    async fn forward(&self, params: CallToolRequestParams) -> Result<CallToolResult, String> {
        self.connect().await?;
        let app = self.app.lock().await;
        let client = app.as_ref().ok_or("not connected")?;
        client
            .peer()
            .call_tool(params)
            .await
            .map_err(|error| error.to_string())
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "opal-presenter",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(opal_mcp::tools::INSTRUCTIONS)
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        std::future::ready(Ok(ListToolsResult::with_all_items(self.tools.clone())))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let result = if let Ok(result) = self.forward(request.clone()).await {
            result
        } else {
            // The app may have restarted on a new port or token: try once
            // more from scratch.
            *self.app.lock().await = None;
            match self.forward(request).await {
                Ok(result) => result,
                Err(problem) => not_running(&problem),
            }
        };
        Ok(result.into())
    }
}

fn not_running(problem: &str) -> CallToolResult {
    let envelope: Envelope<()> = Err(ApiError::CoreStopped).into();
    let mut envelope = serde_json::to_value(envelope).unwrap_or_default();
    envelope["error"]["message"] = format!(
        "Opal Presenter is not running, or cannot be reached ({problem}). Start it and try again."
    )
    .into();
    let mut result = CallToolResult::error(vec![ContentBlock::text(envelope.to_string())]);
    result.structured_content = Some(envelope);
    result
}
