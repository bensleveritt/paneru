//! End-to-end tests for `resources/list` and `resources/read`.
//!
//! Drive the dispatcher via `Event::RpcRequest` injected into a `TestHarness`,
//! then assert on the `RpcReply`. Sub-task 1 of Unit 3 — covers the URIs that
//! are pure slices of `PaneruQueryState`.

use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

use crate::events::Event;
use crate::rpc::RpcReply;
use crate::rpc::error::{INVALID_PARAMS, RESOURCE_NOT_FOUND};
use crate::tests::harness::TestHarness;

const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

fn dispatch_with_world(harness: &mut TestHarness, method: &str, params: Value) -> RpcReply {
    let (tx, rx) = mpsc::channel::<RpcReply>();
    harness
        .app
        .world_mut()
        .write_message::<Event>(Event::RpcRequest {
            method: method.into(),
            params,
            id: serde_json::json!(1),
            reply: tx,
        });
    harness.app.update();
    rx.recv_timeout(REPLY_TIMEOUT)
        .expect("dispatcher should reply within timeout")
}

fn ok(reply: RpcReply) -> Value {
    match reply {
        RpcReply::Ok(v) => v,
        RpcReply::Err(err) => panic!("expected ok, got {err:?}"),
    }
}

/// Parse the `text` field of the first content entry as JSON.
fn read_text(reply: Value) -> Value {
    let text = reply["contents"][0]["text"]
        .as_str()
        .expect("contents[0].text should be a string");
    serde_json::from_str(text).expect("contents[0].text should parse as JSON")
}

#[test]
fn resources_list_returns_catalog() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let value = ok(dispatch_with_world(
        &mut harness,
        "resources/list",
        Value::Null,
    ));

    let resources = value["resources"]
        .as_array()
        .expect("resources array present");
    let uris: Vec<&str> = resources
        .iter()
        .filter_map(|r| r["uri"].as_str())
        .collect();
    assert!(uris.contains(&"paneru://focus"));
    assert!(uris.contains(&"paneru://workspaces"));
    assert!(uris.contains(&"paneru://workspaces/active"));
    assert!(uris.contains(&"paneru://windows"));

    let templates = value["resourceTemplates"]
        .as_array()
        .expect("resourceTemplates array present");
    assert!(
        templates
            .iter()
            .any(|t| t["uriTemplate"].as_str() == Some("paneru://windows/{id}"))
    );
}

#[test]
fn resources_read_focus_returns_active_state() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://focus" }),
    ));

    assert_eq!(
        reply["contents"][0]["uri"].as_str(),
        Some("paneru://focus")
    );
    let active = read_text(reply);
    assert_eq!(active["focused_window_id"], 0);
    assert_eq!(active["focused_bundle_id"], "test");
    assert_eq!(active["virtual_workspace_number"], 1);
}

#[test]
fn resources_read_workspaces_returns_array() {
    let mut harness = TestHarness::new().with_windows(2);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://workspaces" }),
    ));

    let workspaces = read_text(reply);
    let arr = workspaces.as_array().expect("workspaces should be an array");
    assert!(!arr.is_empty(), "at least one workspace expected");
    assert!(
        arr.iter().any(|w| w["active"] == true),
        "one workspace should be active"
    );
}

#[test]
fn resources_read_active_workspace_returns_single_workspace() {
    let mut harness = TestHarness::new().with_windows(2);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://workspaces/active" }),
    ));

    let workspace = read_text(reply);
    assert_eq!(workspace["active"], true);
    let windows = workspace["windows"]
        .as_array()
        .expect("active workspace has windows array");
    assert_eq!(windows.len(), 2, "two managed windows expected");
}

#[test]
fn resources_read_windows_returns_flat_list() {
    let mut harness = TestHarness::new().with_windows(3);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://windows" }),
    ));

    let windows = read_text(reply);
    let arr = windows.as_array().expect("windows should be an array");
    assert_eq!(arr.len(), 3);
    let mut ids: Vec<i64> = arr.iter().filter_map(|w| w["window_id"].as_i64()).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![0, 1, 2]);
}

#[test]
fn resources_read_window_by_id_returns_match() {
    let mut harness = TestHarness::new().with_windows(3);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://windows/1" }),
    ));

    let window = read_text(reply);
    assert_eq!(window["window_id"], 1);
    assert_eq!(window["bundle_id"], "test");
}

#[test]
fn resources_read_window_by_id_missing_returns_resource_not_found() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://windows/9999" }),
    );

    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, RESOURCE_NOT_FOUND);
    assert!(err.message.contains("paneru://windows/9999"));
}

#[test]
fn resources_read_unknown_uri_returns_resource_not_found() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://flags/1" }),
    );

    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, RESOURCE_NOT_FOUND);
}

#[test]
fn resources_read_missing_uri_param_returns_invalid_params() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = dispatch_with_world(&mut harness, "resources/read", serde_json::json!({}));

    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, INVALID_PARAMS);
}
