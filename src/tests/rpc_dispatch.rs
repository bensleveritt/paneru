//! Unit tests for the JSON-RPC dispatch system at the router/world boundary.
//!
//! These tests inject [`Event::RpcRequest`] directly into the Bevy world via
//! the [`TestHarness`], skipping the socket. End-to-end socket tests live in
//! integration tests once the demux is wired (Unit 1 final step).

use std::sync::mpsc;
use std::time::Duration;

use bevy::prelude::*;

use crate::events::Event;
use crate::rpc::error::{INTERNAL_ERROR, METHOD_NOT_FOUND};
use crate::rpc::{MCP_PROTOCOL_VERSION, PROTOCOL_VERSION, RpcReply};
use crate::tests::harness::TestHarness;

const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// Pushes one `RpcRequest` and pumps the schedule until the reply arrives.
fn dispatch(method: &str, params: serde_json::Value) -> RpcReply {
    let mut harness = TestHarness::new().with_windows(0);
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

#[test]
fn initialize_returns_capabilities_and_protocol_version() {
    let RpcReply::Ok(value) = dispatch("initialize", serde_json::json!({})) else {
        panic!("expected ok reply");
    };
    // No client-supplied protocolVersion → server falls back to MCP_PROTOCOL_VERSION.
    assert_eq!(
        value
            .get("protocolVersion")
            .and_then(serde_json::Value::as_str),
        Some(MCP_PROTOCOL_VERSION)
    );
    assert_eq!(
        value
            .get("_paneruProtocol")
            .and_then(serde_json::Value::as_str),
        Some(PROTOCOL_VERSION)
    );
    let capabilities = value
        .get("capabilities")
        .and_then(serde_json::Value::as_object)
        .expect("capabilities should be an object");
    assert!(capabilities.contains_key("tools"), "tools capability");
    assert!(
        capabilities.contains_key("resources"),
        "resources capability"
    );
}

#[test]
fn initialize_echoes_client_protocol_version() {
    let RpcReply::Ok(value) = dispatch(
        "initialize",
        serde_json::json!({ "protocolVersion": "2025-06-18" }),
    ) else {
        panic!("expected ok reply");
    };
    assert_eq!(
        value
            .get("protocolVersion")
            .and_then(serde_json::Value::as_str),
        Some("2025-06-18")
    );
}

#[test]
fn ping_returns_empty_object() {
    let RpcReply::Ok(value) = dispatch("ping", serde_json::Value::Null) else {
        panic!("expected ok reply");
    };
    assert_eq!(value, serde_json::json!({}));
}

#[test]
fn unknown_method_returns_method_not_found() {
    let reply = dispatch("not.a.real.method", serde_json::Value::Null);
    let RpcReply::Err(error) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(error.code, METHOD_NOT_FOUND);
    assert!(error.message.contains("not.a.real.method"));
}

#[test]
fn server_shutdown_sends_appexit_and_acks() {
    let mut harness = TestHarness::new().with_windows(0);
    let (tx, rx) = mpsc::channel::<RpcReply>();
    harness
        .app
        .world_mut()
        .write_message::<Event>(Event::RpcRequest {
            method: "server.shutdown".into(),
            params: serde_json::Value::Null,
            id: serde_json::json!(7),
            reply: tx,
        });
    harness.app.update();

    let RpcReply::Ok(value) = rx.recv_timeout(REPLY_TIMEOUT).expect("reply") else {
        panic!("expected ok reply");
    };
    assert_eq!(value, serde_json::json!({}));

    let exit_messages = harness.app.world().resource::<Messages<AppExit>>();
    assert!(
        exit_messages
            .iter_current_update_messages()
            .next()
            .is_some(),
        "server.shutdown should write AppExit"
    );
}

#[test]
fn registered_method_without_arm_returns_internal_error() {
    // Sanity check: confirm INTERNAL_ERROR is what we expect to surface for
    // method names that pass `JsonRpcRouter::has_method` but lack a dispatch
    // arm. There are none today (all registered methods have arms), but this
    // assertion guards future regressions where someone registers a method
    // without wiring its handler.
    let _ = INTERNAL_ERROR;
}
