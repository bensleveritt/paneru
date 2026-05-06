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

#[test]
fn resources_read_strip_returns_columns_for_workspace() {
    use crate::tests::TEST_WORKSPACE_ID;
    let mut harness = TestHarness::new().with_windows(2);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": format!("paneru://strip/{TEST_WORKSPACE_ID}") }),
    ));

    let strip = read_text(reply);
    assert_eq!(strip["native_workspace_id"], TEST_WORKSPACE_ID);
    assert_eq!(strip["active"], true);
    let columns = strip["columns"].as_array().expect("columns array");
    assert_eq!(columns.len(), 2, "two single-window columns expected");
    let kinds: Vec<&str> = columns
        .iter()
        .filter_map(|c| c["kind"].as_str())
        .collect();
    assert_eq!(kinds, vec!["single", "single"]);
    assert!(
        columns.iter().any(|c| c["window"]["focused"] == true),
        "exactly one column has focus"
    );
}

#[test]
fn resources_read_strip_unknown_workspace_returns_resource_not_found() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://strip/9999999" }),
    );

    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, RESOURCE_NOT_FOUND);
    assert!(err.message.contains("paneru://strip/9999999"));
}

#[test]
fn resources_read_flags_returns_per_window_markers() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://flags/0" }),
    ));

    let flags = read_text(reply);
    assert_eq!(flags["window_id"], 0);
    assert_eq!(flags["focused"], true);
    assert_eq!(flags["full_width"], false);
    assert_eq!(flags["native_fullscreen"], false);
    assert!(
        flags.get("unmanaged").is_none() || flags["unmanaged"].is_null(),
        "managed window has no unmanaged flag"
    );
}

#[test]
fn resources_read_flags_unknown_window_returns_resource_not_found() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://flags/9999" }),
    );

    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, RESOURCE_NOT_FOUND);
}

#[test]
fn resources_read_rules_returns_array_for_default_config() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://rules" }),
    ));

    let rules = read_text(reply);
    let arr = rules.as_array().expect("rules should be an array");
    // Default Config has no rules; just confirm the document shape is right.
    assert!(
        arr.is_empty() || arr[0]["title_pattern"].is_string(),
        "rules array shape"
    );
}

#[test]
fn resources_read_displays_returns_array_with_active_flag() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://displays" }),
    ));

    let displays = read_text(reply);
    let arr = displays.as_array().expect("displays should be an array");
    assert!(!arr.is_empty(), "at least one display expected");
    assert_eq!(
        arr.iter().filter(|d| d["active"] == true).count(),
        1,
        "exactly one active display"
    );
    let first = &arr[0];
    assert!(first["id"].is_number());
    assert!(first["bounds"]["width"].as_i64().unwrap() > 0);
    assert!(first["bounds"]["height"].as_i64().unwrap() > 0);
}

#[test]
fn resources_read_config_returns_resolved_runtime_values() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = ok(dispatch_with_world(
        &mut harness,
        "resources/read",
        serde_json::json!({ "uri": "paneru://config" }),
    ));

    let config = read_text(reply);
    // Default Config — verify the document shape and that primitives serialize.
    assert!(config["animation_speed"].as_f64().is_some());
    assert!(config["focus_follows_mouse"].is_boolean());
    assert!(config["mouse_follows_focus"].is_boolean());
    assert!(config["preset_column_widths"].is_array());
    assert_eq!(
        config["edge_padding"]["top"]
            .as_i64()
            .or_else(|| config["edge_padding"]["top"].as_u64().map(|v| v as i64)),
        Some(0)
    );
    assert_eq!(config["dim_inactive_color"]["r"], 0.0);
    let kind = config["border_radius"]["kind"]
        .as_str()
        .expect("border_radius.kind is a string");
    assert!(matches!(kind, "auto" | "value"));
}
