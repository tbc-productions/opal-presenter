//! Crash and recovery: Opal is killed outright in the middle of a service
//! (no chance to save), started again, and must come back whole.
//!
//! Runs the real program headless and drives it over MCP, as an assistant
//! would: a library with songs, a service with unsaved changes, the
//! licence number, an entry live, then a burst of edits just before the
//! kill.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

struct Dirs {
    root: PathBuf,
}

impl Dirs {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("opal-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn config(&self) -> PathBuf {
        self.root.join("config")
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Starts Opal headless with its own folders and a free MCP port.
fn start(dirs: &Dirs) -> Child {
    let _ = std::fs::remove_file(dirs.config().join("mcp-local.json"));
    Command::new(env!("CARGO_BIN_EXE_opal-presenter"))
        .arg("--headless")
        .env("OPAL_CONFIG_DIR", dirs.config())
        .env("OPAL_DATA_DIR", dirs.root.join("data"))
        .env("OPAL_CACHE_DIR", dirs.root.join("cache"))
        .env("OPAL_MCP_PORT", "0")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("opal-presenter starts")
}

/// The MCP address and token, once the server is up.
fn local_access(config: &Path) -> (String, String) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(text) = std::fs::read_to_string(config.join("mcp-local.json"))
            && let Ok(local) = serde_json::from_str::<Value>(&text)
        {
            return (
                local["url"].as_str().unwrap().to_owned(),
                local["token"].as_str().unwrap().to_owned(),
            );
        }
        assert!(Instant::now() < deadline, "the MCP server didn't start");
        std::thread::sleep(Duration::from_millis(100));
    }
}

async fn connect(config: &Path) -> RunningService<RoleClient, ()> {
    let (url, token) = local_access(config);
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(url).auth_header(token),
    );
    ().serve(transport).await.expect("the client connects")
}

/// Runs the command or query `id` through its area's tool and returns its
/// result, failing the test on an error.
async fn call(client: &RunningService<RoleClient, ()>, id: &str, args: Value) -> Value {
    let tool = opal_mcp::tools::group_of(id)
        .expect("a tool offers it")
        .name;
    let mut params = CallToolRequestParams::new(tool);
    params.arguments = Some(
        json!({ "command": id, "params": args })
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    let result: CallToolResult = client
        .peer()
        .call_tool(params)
        .await
        .expect("the call is answered");
    let envelope = result.structured_content.expect("results are structured");
    assert_eq!(envelope["status"], "ok", "{id}: {envelope}");
    envelope["result"].clone()
}

fn song(n: usize) -> Value {
    json!({
        "kind": "song",
        "title": format!("Hymn {n}"),
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [
            [format!("First line of hymn {n}"), "And the second"],
            ["A second slide", "To step through"]
        ]}]}
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opal_comes_back_whole_after_being_killed() {
    let dirs = Dirs::new();
    let library = dirs.root.join("Library");

    let mut opal = start(&dirs);
    let client = connect(&dirs.config()).await;
    call(
        &client,
        "library.create",
        json!({"path": library.to_string_lossy(), "name": "Church"}),
    )
    .await;
    call(
        &client,
        "settings.set_ccli_licence",
        json!({"licence": "123456"}),
    )
    .await;
    let mut ids = Vec::new();
    for n in 0..5 {
        let receipt = call(&client, "library.save_item", json!({"item": song(n)})).await;
        let id = receipt["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["type"] == "library_item_added")
            .map(|event| event["id"].as_str().unwrap().to_owned())
            .unwrap();
        ids.push(id);
    }
    call(&client, "service.new", json!({"title": "Sunday"})).await;
    for id in &ids {
        call(&client, "service.add", json!({"item": id})).await;
    }
    let state = call(&client, "service.state", json!({})).await;
    let first = state["service"]["entries"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(&client, "live.go_to_entry", json!({"entry": first})).await;
    call(&client, "live.next_slide", json!({})).await;
    // Let the unsaved service be kept safe, then keep working until the
    // moment it dies.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    for n in 5..25 {
        call(&client, "library.save_item", json!({"item": song(n)})).await;
    }
    drop(client);
    opal.kill().expect("Opal is killed");
    let _ = opal.wait();

    let mut again = start(&dirs);
    let client = connect(&dirs.config()).await;
    // The library it had open is open again, whole.
    let found = call(
        &client,
        "library.search",
        json!({"query": "", "kinds": ["song"], "sort": "title", "limit": 100}),
    )
    .await;
    assert_eq!(found["total"], 25, "every song saved before the crash");
    // The unsaved service is back, marked as recovered.
    let state = call(&client, "service.state", json!({})).await;
    assert_eq!(state["service"]["title"], "Sunday");
    assert_eq!(state["service"]["entries"].as_array().unwrap().len(), 5);
    assert_eq!(state["service"]["recovered"], true);
    // This computer's settings survived.
    let settings = call(&client, "settings.get", json!({})).await;
    assert_eq!(settings["ccli_licence"], "123456");
    drop(client);
    again.kill().ok();
    let _ = again.wait();
}
