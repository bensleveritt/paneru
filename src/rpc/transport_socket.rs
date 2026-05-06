//! Unix-socket NDJSON adapter for the JSON-RPC router.
//!
//! Each connection runs in its own thread (mirroring the legacy
//! [`crate::reader::CommandReader`] pattern). Lines are framed with a single
//! `\n` separator. After parsing a line into a JSON-RPC request, the worker
//! creates a one-shot `mpsc` channel, sends [`crate::events::Event::RpcRequest`]
//! to the Bevy main thread via the existing event sender, blocks on the reply,
//! and writes the JSON-RPC response back as a single line.
//!
//! Connections that send a malformed line still stay open; the server returns
//! a JSON-RPC parse error and continues reading. This matches the JSON-RPC 2.0
//! convention.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tracing::{debug, error, warn};

use super::RpcReply;
use super::error::{INVALID_REQUEST, RpcError};
use crate::errors::Result;
use crate::events::{Event, EventSender};

/// How long a transport will wait for the dispatch system to reply before
/// giving up on a request. This is generous because the Bevy main loop may be
/// blocked on a slow AX call; aborting earlier risks dropping replies that
/// would have arrived a tick later.
const DISPATCH_REPLY_TIMEOUT: Duration = Duration::from_secs(10);

/// Monotonic source of opaque client identifiers used in
/// [`Event::RpcDisconnect`].
static NEXT_CLIENT_ID: AtomicU64 = AtomicU64::new(1);

/// Allocates a fresh client id for a newly accepted connection.
pub fn next_client_id() -> u64 {
    NEXT_CLIENT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Drives a single NDJSON-framed connection until EOF or unrecoverable error.
///
/// The caller is responsible for ensuring `stream` is at the start of the JSON
/// payload — `reader::runner` already consumed the first byte to dispatch
/// between legacy and new framing.
pub fn serve(stream: UnixStream, first_byte: u8, events: &EventSender) -> Result<()> {
    let client_id = next_client_id();
    debug!("rpc: client {client_id} connected");

    let writer = stream.try_clone()?;
    let mut writer = std::io::BufWriter::new(writer);
    let reader = BufReader::new(stream);

    // Re-prepend the byte the demux already consumed so JSON parsing sees it.
    let primed = std::io::Cursor::new(vec![first_byte]).chain(reader);
    let mut reader = BufReader::new(primed);

    let mut line = String::new();
    loop {
        line.clear();
        let read = match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) => {
                debug!("rpc: client {client_id} read error: {err}");
                break;
            }
        };
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let outcome = handle_line(trimmed, events);
        let Some(response) = outcome else {
            // Notification — JSON-RPC 2.0 says no response is sent.
            continue;
        };
        let mut payload = serde_json::to_vec(&response).unwrap_or_else(|err| {
            error!("rpc: serializing response failed: {err}");
            br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal error"}}"#
                .to_vec()
        });
        payload.push(b'\n');
        if let Err(err) = writer.write_all(&payload).and_then(|()| writer.flush()) {
            debug!("rpc: client {client_id} write error: {err}");
            break;
        }
    }

    debug!("rpc: client {client_id} disconnected");
    let _ = events.send(Event::RpcDisconnect { client_id });
    Ok(())
}

/// JSON-RPC response on the wire. `result` and `error` are mutually exclusive
/// per spec.
#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<RpcError>,
}

impl JsonRpcResponse {
    fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Value, error: RpcError) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// Parses one NDJSON line, dispatches to the Bevy world, and synthesizes the
/// JSON-RPC response. Returns `None` for notification-shaped requests (no
/// `id` field) since JSON-RPC 2.0 forbids responding to notifications.
fn handle_line(line: &str, events: &EventSender) -> Option<JsonRpcResponse> {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            warn!("rpc: parse error: {err}");
            return Some(JsonRpcResponse::err(
                Value::Null,
                RpcError::parse_error(err.to_string()),
            ));
        }
    };

    let Some(obj) = value.as_object() else {
        return Some(JsonRpcResponse::err(
            Value::Null,
            RpcError::invalid_request("request must be a JSON object"),
        ));
    };

    let is_notification = !obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        if is_notification {
            return None;
        }
        return Some(JsonRpcResponse::err(
            id,
            RpcError {
                code: INVALID_REQUEST,
                message: "Invalid Request".into(),
                data: Some(Value::String("jsonrpc must be \"2.0\"".into())),
            },
        ));
    }

    let method = match obj.get("method").and_then(Value::as_str) {
        Some(m) => m.to_string(),
        None => {
            if is_notification {
                return None;
            }
            return Some(JsonRpcResponse::err(
                id,
                RpcError::invalid_request("missing \"method\" field"),
            ));
        }
    };

    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    let (tx, rx) = mpsc::channel::<RpcReply>();
    let request = Event::RpcRequest {
        method: method.clone(),
        params,
        id: id.clone(),
        reply: tx,
    };

    if let Err(err) = events.send(request) {
        error!("rpc: failed to enqueue request: {err}");
        if is_notification {
            return None;
        }
        return Some(JsonRpcResponse::err(
            id,
            RpcError::internal("dispatcher unavailable"),
        ));
    }

    let dispatched = rx.recv_timeout(DISPATCH_REPLY_TIMEOUT);
    if is_notification {
        return None;
    }

    Some(match dispatched {
        Ok(RpcReply::Ok(value)) => JsonRpcResponse::ok(id, value),
        Ok(RpcReply::Err(error)) => JsonRpcResponse::err(id, error),
        Err(err) => {
            error!("rpc: timed out waiting for dispatcher: {err}");
            JsonRpcResponse::err(id, RpcError::internal("dispatcher timeout"))
        }
    })
}
