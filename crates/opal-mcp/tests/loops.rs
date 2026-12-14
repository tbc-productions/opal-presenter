//! An assistant makes and runs a loop over MCP: each loop command and
//! query, through its area's tool, from a service's entries to a loop
//! playing live.

use std::path::PathBuf;
use std::time::Duration;

use opal_core::CoreBuilder;
use rmcp::model::{CallToolRequestParams, CallToolResult};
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

/// Calls a tool that must succeed, and returns its result.
async fn ok(client: &RunningService<RoleClient, ()>, name: &str, args: Value) -> Value {
    let result = call(client, name, args).await;
    let envelope = result
        .structured_content
        .clone()
        .expect("results are structured");
    assert_eq!(envelope["status"], "ok", "{name}: {envelope}");
    envelope["result"].clone()
}

/// Calls a tool that must be refused, and returns the error's code.
async fn refused(client: &RunningService<RoleClient, ()>, name: &str, args: Value) -> String {
    let result = call(client, name, args).await;
    assert_eq!(result.is_error, Some(true), "{name} should be refused");
    let envelope = result.structured_content.expect("results are structured");
    envelope["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// The id of the library item a receipt says was added.
fn added(receipt: &Value) -> String {
    receipt["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == "library_item_added")
        .and_then(|event| event["id"].as_str())
        .expect("an item was added")
        .to_owned()
}

/// The editor request in a receipt.
fn request(receipt: &Value) -> Value {
    receipt["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == "editor_requested")
        .map(|event| event["request"].clone())
        .expect("the editor was asked")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines, reason = "one story, every loop tool in turn")]
async fn an_assistant_makes_and_runs_a_loop() {
    let dir = temp_dir("loops");
    let cache = dir.join("cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache)
        .library_watching(false, Duration::from_millis(100))
        .spawn();
    let server = opal_mcp::start(
        core.clone(),
        opal_mcp::Options {
            port: 0,
            dir: Some(dir.join("mcp")),
        },
    )
    .await
    .unwrap();
    let client = connect(&server.local.url, &server.local.token).await;

    let tools = client.peer().list_all_tools().await.unwrap();
    let listed: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool.input_schema["properties"]["command"]["enum"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for expected in [
        "service.new_loop",
        "service.add_to_loop",
        "service.save_loop_to_library",
        "service.edit_here",
        "service.use_library_copy",
        "service.set_details",
        "loops.new",
        "loop.add_items",
        "loop.remove_items",
        "loop.move_items",
        "loop.set_timing",
        "loop.set_transition",
        "loop.reset_items",
        "loop.set_repeat",
        "loop.set_item",
        "live.control_loop",
        "preview.control_loop",
        "palette.open",
    ] {
        assert!(listed.contains(&expected), "{expected} is missing");
    }

    ok(
        &client,
        "library.create",
        json!({"path": dir.join("Library").to_string_lossy(), "name": "Church"}),
    )
    .await;
    let welcome = added(
        &ok(
            &client,
            "library.save_item",
            json!({"item": {
                "kind": "slides",
                "title": "Welcome",
                "content": {"sections": [{"id": "s1", "type": "other", "slides": [["Welcome"]]}]},
            }}),
        )
        .await,
    );
    let page = added(
        &ok(
            &client,
            "library.add_web_page",
            json!({"title": "Notices", "url": "https://example.com"}),
        )
        .await,
    );
    let countdown = added(
        &ok(
            &client,
            "library.save_item",
            json!({"item": {"kind": "countdown", "title": "Soon", "content": {"seconds": 60}}}),
        )
        .await,
    );
    ok(&client, "service.new", json!({"title": "Sunday"})).await;
    for item in [&welcome, &page, &countdown] {
        ok(&client, "service.add", json!({"item": item})).await;
    }
    ok(
        &client,
        "service.set_details",
        json!({"date": "2026-12-13", "time": "09:30"}),
    )
    .await;

    // A loop of the first two entries; the countdown goes in after.
    ok(
        &client,
        "service.new_loop",
        json!({"entries": ["e1", "e2"], "title": "Notices loop"}),
    )
    .await;
    let state = ok(&client, "service.state", json!({})).await;
    let entries = state["service"]["entries"].as_array().unwrap().clone();
    assert_eq!(state["service"]["date"], "2026-12-13");
    assert_eq!(entries.len(), 2);
    let loop_entry = entries[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(entries[0]["kind"], "loop");
    ok(
        &client,
        "service.add_to_loop",
        json!({"loop_entry": loop_entry, "entries": [entries[1]["id"]]}),
    )
    .await;
    let state = ok(&client, "service.state", json!({})).await;
    let looping = &state["service"]["entries"][0]["looping"];
    assert_eq!(looping["items"].as_array().unwrap().len(), 3);
    assert_eq!(looping["items"][2]["kind"], "countdown");
    assert_eq!(looping["items"][2]["until_end"], true);

    // Changed here, then kept in the library.
    let mut item =
        ok(&client, "service.entry_item", json!({"entry": loop_entry})).await["item"].clone();
    item["content"]["defaults"] = json!({"seconds": 10});
    ok(
        &client,
        "service.edit_here",
        json!({"entry": loop_entry, "item": item}),
    )
    .await;
    ok(
        &client,
        "service.save_loop_to_library",
        json!({"entry": loop_entry}),
    )
    .await;
    let state = ok(&client, "service.state", json!({})).await;
    let entry = &state["service"]["entries"][0];
    assert_eq!(entry["item_kind"], "loop");
    assert_eq!(entry["looping"]["default_seconds"], 10.0);
    assert_eq!(
        refused(&client, "service.use_library_copy", json!({"entry": "e99"})).await,
        "entry_not_found"
    );
    ok(
        &client,
        "service.use_library_copy",
        json!({"entry": loop_entry}),
    )
    .await;

    // The editor, on a new library loop.
    let library_loop =
        added(&ok(&client, "loops.new", json!({"title": "Before the service"})).await);
    ok(&client, "editor.open", json!({"id": library_loop})).await;
    let receipt = ok(&client, "loop.add_items", json!({"items": [welcome, page]})).await;
    assert_eq!(request(&receipt)["action"], "loop_add_items");
    assert_eq!(request(&receipt)["items"][1]["kind"], "web");
    let receipt = ok(&client, "loop.remove_items", json!({"items": ["i2"]})).await;
    assert_eq!(request(&receipt)["action"], "loop_remove_items");
    let receipt = ok(
        &client,
        "loop.move_items",
        json!({"items": ["i2"], "to": 0}),
    )
    .await;
    assert_eq!(request(&receipt)["to"], 0);
    let receipt = ok(
        &client,
        "loop.set_timing",
        json!({"items": ["i1"], "seconds": 12}),
    )
    .await;
    assert_eq!(request(&receipt)["time"], json!({"seconds": 12.0}));
    let receipt = ok(
        &client,
        "loop.set_timing",
        json!({"all": true, "default": true}),
    )
    .await;
    assert_eq!(request(&receipt)["time"], "default");
    assert_eq!(
        refused(&client, "loop.set_timing", json!({"items": ["i1"]})).await,
        "invalid_arguments"
    );
    let receipt = ok(
        &client,
        "loop.set_transition",
        json!({"items": ["i1"], "transition": "fade", "transition_seconds": 1.0}),
    )
    .await;
    assert_eq!(request(&receipt)["transition"]["kind"], "fade");
    let receipt = ok(&client, "loop.reset_items", json!({"items": ["i1"]})).await;
    assert_eq!(request(&receipt)["action"], "loop_reset_items");
    let receipt = ok(
        &client,
        "loop.set_repeat",
        json!({"times": 2, "then": "black"}),
    )
    .await;
    assert_eq!(request(&receipt)["then"], "black");
    let receipt = ok(
        &client,
        "loop.set_item",
        json!({"item": "i1", "sound": false}),
    )
    .await;
    assert_eq!(request(&receipt)["sound"], false);

    // Playing it live, and in Preview.
    ok(&client, "live.go_to_entry", json!({"entry": loop_entry})).await;
    let live = ok(&client, "live.state", json!({})).await;
    assert_eq!(live["looping"]["items"], 3);
    ok(&client, "live.control_loop", json!({"action": "pause"})).await;
    let live = ok(&client, "live.state", json!({})).await;
    assert_eq!(live["looping"]["paused"], true);
    ok(
        &client,
        "live.control_loop",
        json!({"action": "repeat", "on": false}),
    )
    .await;
    ok(&client, "live.control_loop", json!({"action": "restart"})).await;
    ok(&client, "preview.load_entry", json!({"entry": loop_entry})).await;
    ok(&client, "preview.control_loop", json!({"action": "play"})).await;
    let preview = ok(&client, "preview.state", json!({})).await;
    assert_eq!(preview["looping"]["paused"], false);

    let receipt = ok(&client, "palette.open", json!({"scope": "loop"})).await;
    assert_eq!(receipt["events"][0]["type"], "palette_opened");

    client.cancel().await.unwrap();
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
