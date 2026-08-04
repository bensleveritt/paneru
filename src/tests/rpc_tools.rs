//! End-to-end tests for `tools/list` and `tools/call`.
//!
//! Exercise the dispatcher via injected `Event::RpcRequest` and assert that
//! the right `Event::Command` shows up in the message queue afterward. Tool-
//! parsing edge cases live in `src/rpc/tools.rs` inline tests; these tests
//! validate the JSON-RPC plumbing.

use std::sync::mpsc;
use std::time::Duration;

use bevy::ecs::message::Messages;
use serde_json::Value;

use crate::commands::{Command, Direction, MoveFocus, Operation};
use crate::events::Event;
use crate::rpc::RpcReply;
use crate::rpc::error::{INVALID_PARAMS, METHOD_NOT_FOUND};
use crate::tests::harness::TestHarness;

const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

fn dispatch(harness: &mut TestHarness, method: &str, params: Value) -> RpcReply {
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

/// Find the first `Event::Command` written during the current update.
fn last_command(harness: &mut TestHarness) -> Option<Command> {
    let messages = harness.app.world().resource::<Messages<Event>>();
    messages.iter_current_update_messages().find_map(|e| {
        if let Event::Command { command } = e {
            Some(command.clone())
        } else {
            None
        }
    })
}

#[test]
fn tools_list_returns_full_catalog() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let value = ok(dispatch(&mut harness, "tools/list", Value::Null));

    let tools = value["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"window.focus"));
    assert!(names.contains(&"workspace.send_to"));
    assert!(names.contains(&"system.quit"));
    assert!(tools.len() >= 15);

    // Each tool must declare an inputSchema.
    for tool in tools {
        assert!(
            tool["inputSchema"].is_object(),
            "{} missing inputSchema",
            tool["name"]
        );
    }
}

#[test]
fn tools_call_window_focus_writes_event_command() {
    let mut harness = TestHarness::new().with_windows(2);
    harness.app.update();
    let reply = ok(dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({
            "name": "window.focus",
            "arguments": { "direction": "east" },
        }),
    ));
    assert_eq!(reply["isError"], false);

    match last_command(&mut harness) {
        Some(Command::Window(Operation::Focus(Direction::East))) => {}
        other => panic!("expected Focus(East), got {other:?}"),
    }
}

#[test]
fn tools_call_workspace_send_to_with_follow_default() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let _ = ok(dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({
            "name": "workspace.send_to",
            "arguments": { "number": 3 },
        }),
    ));

    match last_command(&mut harness) {
        Some(Command::Window(Operation::VirtualMoveNumber(2, MoveFocus::Follow))) => {}
        other => panic!("expected VirtualMoveNumber(2, Follow), got {other:?}"),
    }
}

#[test]
fn tools_call_workspace_switch_to_converts_number_to_zero_based_index() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let _ = ok(dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({
            "name": "workspace.switch_to",
            "arguments": { "number": 1 },
        }),
    ));

    match last_command(&mut harness) {
        Some(Command::Window(Operation::VirtualNumber(0))) => {}
        other => panic!("expected VirtualNumber(0), got {other:?}"),
    }
}

#[test]
fn tools_call_workspace_switch_to_rejects_zero_and_queues_nothing() {
    let mut harness = TestHarness::new().with_windows(1);
    harness.app.update();
    let reply = dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({
            "name": "workspace.switch_to",
            "arguments": { "number": 0 },
        }),
    );
    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, INVALID_PARAMS);
    assert!(
        last_command(&mut harness).is_none(),
        "a rejected call must not queue a command"
    );
}

#[test]
fn tools_call_system_quit_writes_quit_command() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let _ = ok(dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({ "name": "system.quit" }),
    ));

    match last_command(&mut harness) {
        Some(Command::Quit) => {}
        other => panic!("expected Quit, got {other:?}"),
    }
}

#[test]
fn tools_call_unknown_name_returns_method_not_found() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({ "name": "not.a.tool" }),
    );
    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, METHOD_NOT_FOUND);
}

#[test]
fn tools_call_invalid_arguments_returns_invalid_params() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = dispatch(
        &mut harness,
        "tools/call",
        serde_json::json!({
            "name": "window.focus",
            "arguments": { "direction": "diagonal" },
        }),
    );
    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, INVALID_PARAMS);
}

#[test]
fn tools_call_missing_name_returns_invalid_params() {
    let mut harness = TestHarness::new().with_windows(0);
    harness.app.update();
    let reply = dispatch(&mut harness, "tools/call", serde_json::json!({}));
    let RpcReply::Err(err) = reply else {
        panic!("expected error reply");
    };
    assert_eq!(err.code, INVALID_PARAMS);
}
