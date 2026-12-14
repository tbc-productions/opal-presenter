//! A scripted MCP client drives Opal over HTTP, as an assistant would: it
//! loads slides, steps through them, blanks, and takes a screenshot.
//!
//! The core runs in this process with the windowless main output, and the
//! server listens on a free port on 127.0.0.1.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use opal_api::Scope;
use opal_core::CoreBuilder;
use opal_mcp::access::Tokens;
use opal_output::HeadlessOutputs;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("opal-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

async fn connect(url: &str, token: &str) -> RunningService<RoleClient, ()> {
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url).auth_header(token),
    );
    ().serve(transport).await.expect("the client connects")
}

/// Runs the command or query `id` through its area's tool.
async fn call(client: &RunningService<RoleClient, ()>, id: &str, args: Value) -> CallToolResult {
    let tool = opal_mcp::tools::group_of(id)
        .expect("a tool offers it")
        .name;
    let mut params = CallToolRequestParams::new(tool);
    let mut arguments = serde_json::Map::new();
    arguments.insert("command".into(), Value::from(id));
    if !args.is_null() {
        arguments.insert("params".into(), args);
    }
    params.arguments = Some(arguments);
    client
        .peer()
        .call_tool(params)
        .await
        .expect("the call is answered")
}

fn envelope(result: &CallToolResult) -> Value {
    result
        .structured_content
        .clone()
        .expect("results are structured")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_assistant_steps_through_slides_and_takes_a_screenshot() {
    let outputs = HeadlessOutputs::new((960, 540));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    let dir = temp_dir("smoke");
    let server = opal_mcp::start(
        core.clone(),
        opal_mcp::Options {
            port: 0,
            dir: Some(dir.clone()),
        },
    )
    .await
    .unwrap();
    let local = opal_mcp::LocalAccess::read_from(&dir).unwrap();
    assert_eq!(local, server.local);

    let client = connect(&local.url, &local.token).await;
    let info = client
        .peer()
        .peer_info()
        .expect("the server introduced itself");
    assert_eq!(info.server_info.as_ref().unwrap().name, "opal-presenter");

    let tools = client.peer().list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    for expected in ["live", "output", "layout", "service", "library"] {
        assert!(
            names.contains(&expected),
            "{expected} is missing from {names:?}"
        );
    }
    assert!(tools.len() <= 25, "{names:?}");
    let live = tools.iter().find(|t| t.name == "live").unwrap();
    assert_eq!(live.title.as_deref(), Some("Live"));
    let commands = &live.input_schema["properties"]["command"]["enum"];
    for expected in ["live.load_slides", "live.next_slide", "live.blank"] {
        assert!(
            commands.as_array().unwrap().contains(&json!(expected)),
            "{expected} is missing from {commands}"
        );
    }

    // A short name and arguments beside `command` work too.
    let mut params = CallToolRequestParams::new("live");
    params.arguments = Some(
        json!({ "command": "load_slides", "slides": ["One"] })
            .as_object()
            .unwrap()
            .clone(),
    );
    let by_short_name = client.peer().call_tool(params).await.unwrap();
    assert_eq!(
        envelope(&by_short_name)["status"],
        "ok",
        "{by_short_name:?}"
    );

    // Load, step forward and back.
    let loaded = call(
        &client,
        "live.load_slides",
        json!({ "slides": ["Amazing grace", "How sweet the sound", "That saved a wretch like me"] }),
    )
    .await;
    assert_eq!(envelope(&loaded)["status"], "ok", "{loaded:?}");
    call(&client, "live.next_slide", json!({})).await;
    call(&client, "live.next_slide", Value::Null).await;
    call(&client, "live.previous_slide", json!({})).await;
    let state = envelope(&call(&client, "live.state", json!({})).await);
    assert_eq!(state["result"]["index"], 1);

    // Errors come back as envelopes the assistant can read.
    let missing = call(&client, "live.go_to_slide", json!({ "index": 9 })).await;
    assert_eq!(missing.is_error, Some(true));
    assert_eq!(envelope(&missing)["error"]["code"], "slide_out_of_range");

    // A screenshot is an image.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let shot = call(&client, "output.screenshot", json!({})).await;
    if outputs.can_render() {
        assert_eq!(envelope(&shot)["result"]["width"], 960);
        assert!(
            envelope(&shot)["result"].get("png").is_none(),
            "no PNG in the JSON"
        );
        let image = shot.content.iter().find_map(|block| match block {
            ContentBlock::Image(image) => Some(image),
            _ => None,
        });
        let image = image.expect("the screenshot is image content");
        assert_eq!(image.mime_type, "image/png");
        assert!(image.data.len() > 100);
    } else {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        assert_eq!(envelope(&shot)["error"]["code"], "output_unavailable");
    }

    // Blank and unblank.
    call(&client, "live.blank", json!({})).await;
    let state = envelope(&call(&client, "live.state", json!({})).await);
    assert_eq!(state["result"]["blank"], "black");
    call(&client, "live.unblank", json!({})).await;
    let state = envelope(&call(&client, "live.state", json!({})).await);
    assert_eq!(state["result"]["blank"], Value::Null);

    client.cancel().await.unwrap();
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tokens_are_required_and_scopes_respected() {
    let core = CoreBuilder::new().spawn();
    let dir = temp_dir("scopes");
    let server = opal_mcp::start(
        core.clone(),
        opal_mcp::Options {
            port: 0,
            dir: Some(dir.clone()),
        },
    )
    .await
    .unwrap();

    // No token: refused before MCP is involved.
    let status = reqwest_status(&server.local.url, None).await;
    assert_eq!(status, 401);
    let status = reqwest_status(&server.local.url, Some("wrong")).await;
    assert_eq!(status, 401);

    // A read-only token sees only queries, and cannot change anything.
    let mut tokens: Tokens =
        serde_json::from_str(&std::fs::read_to_string(dir.join("mcp-tokens.json")).unwrap())
            .unwrap();
    tokens.set("viewer", "Viewer", Scope::Read, "read-only-token");
    drop(server);
    let app = opal_mcp::router(
        core.clone(),
        opal_mcp::AccessStore::in_memory(tokens, "unused"),
        false,
        rmcp::transport::streamable_http_server::StreamableHttpServerConfig::default(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = connect(&format!("http://{address}/mcp"), "read-only-token").await;
    let tools = client.peer().list_all_tools().await.unwrap();
    let live = tools
        .iter()
        .find(|t| t.name == "live")
        .expect("live.state is read");
    let commands = live.input_schema["properties"]["command"]["enum"]
        .as_array()
        .unwrap();
    assert!(commands.contains(&json!("live.state")));
    assert!(!commands.contains(&json!("live.next_slide")));
    assert!(tools.iter().all(|t| t.name != "theme"), "theme only edits");
    let denied = call(&client, "live.next_slide", json!({})).await;
    assert_eq!(envelope(&denied)["error"]["code"], "permission_denied");
    client.cancel().await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The status of a bare POST to the MCP endpoint.
async fn reqwest_status(url: &str, token: Option<&str>) -> u16 {
    let address = url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let mut stream = tokio::net::TcpStream::connect(&address).await.unwrap();
    let auth = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    tokio::io::AsyncWriteExt::write_all(&mut stream, request.as_bytes())
        .await
        .unwrap();
    let mut response = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut stream, &mut response)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&response);
    text.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tokens_made_through_the_core_work_at_once() {
    use opal_api::{CreateMcpToken, Event, GetMcpAccess, RevokeMcpToken, SetMcpNetwork};

    let dir = temp_dir("pairing");
    let store = opal_mcp::AccessStore::open(&dir).unwrap();
    let core = CoreBuilder::new().access_port(store.clone()).spawn();
    let server = opal_mcp::start_with(
        core.clone(),
        opal_mcp::Options {
            port: 0,
            dir: Some(dir.clone()),
        },
        store,
    )
    .await
    .unwrap();

    let receipt = core
        .dispatch(CreateMcpToken {
            label: "Stage iPad".into(),
            scope: Scope::Control,
        })
        .await
        .unwrap();
    let id = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::McpTokenCreated { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let pairing = core.mcp_pairing(&id).await.unwrap();
    assert!(
        !serde_json::to_string(&receipt)
            .unwrap()
            .contains(&pairing.token)
    );
    // Past the token check (a bare ping is then a bad MCP request).
    assert_ne!(
        reqwest_status(&server.local.url, Some(&pairing.token)).await,
        401
    );
    // The token file holds only its hash.
    let stored = std::fs::read_to_string(dir.join("mcp-tokens.json")).unwrap();
    assert!(!stored.contains(&pairing.token));

    // On the network, the new token works and this computer's doesn't.
    core.dispatch(SetMcpNetwork { enabled: true })
        .await
        .unwrap();
    let access = core.ask(GetMcpAccess {}).await.unwrap();
    assert!(access.network);
    if let Some(url) = access.addresses.first() {
        let mut status = 0;
        for _ in 0..50 {
            if tokio::net::TcpStream::connect(
                url.trim_start_matches("http://").split('/').next().unwrap(),
            )
            .await
            .is_ok()
            {
                status = reqwest_status(url, Some(&pairing.token)).await;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_ne!(status, 401);
        assert_ne!(status, 0, "the network listener answered");
        assert_eq!(reqwest_status(url, Some(&server.local.token)).await, 401);
    } else {
        eprintln!("SKIPPED: this computer has no network address");
    }
    core.dispatch(SetMcpNetwork { enabled: false })
        .await
        .unwrap();

    core.dispatch(RevokeMcpToken { token: id }).await.unwrap();
    assert_eq!(
        reqwest_status(&server.local.url, Some(&pairing.token)).await,
        401
    );
    assert_ne!(
        reqwest_status(&server.local.url, Some(&server.local.token)).await,
        401
    );
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
