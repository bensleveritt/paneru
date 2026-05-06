// Unit 1 only consumes a subset of the registry; later units pick up the rest.
#![allow(dead_code)]

//! Typed JSON-RPC 2.0 surface for paneru.
//!
//! Three transports plug into one router:
//! - [`transport_socket`] speaks paneru-native NDJSON JSON-RPC over the
//!   existing Unix socket, alongside the legacy argv protocol.
//! - The MCP/stdio adapter (Unit 5) wraps `rmcp` and proxies into the same
//!   router.
//! - The legacy argv path (`reader.rs`) is unchanged; first-byte demux on the
//!   socket lets both share the same socket file.
//!
//! See `docs/plans/2026-05-01-001-feat-paneru-typed-ipc-mcp-plan.md` for
//! the full design.

pub mod error;
pub mod resources;
pub mod router;
pub mod schema;
pub mod stdio_bridge;
pub mod tools;
pub mod transport_socket;

use serde_json::Value;
use std::sync::mpsc::Sender;

pub use error::RpcError;
pub use router::JsonRpcRouter;

/// Reply delivered from the dispatch system back to a transport worker.
///
/// Transports cannot receive a reply concurrent with the Bevy main loop, so
/// dispatchers send via the contained one-message channel after each request
/// and the worker `recv()`s.
#[derive(Debug)]
pub enum RpcReply {
    /// Successful invocation; payload is the `result` field of the JSON-RPC
    /// response.
    Ok(Value),
    /// Failed invocation; payload becomes the `error` field of the JSON-RPC
    /// response.
    Err(RpcError),
}

/// Channel a transport hands to the dispatcher to receive a single reply.
///
/// `std::sync::mpsc::Sender` is `Clone`, so the surrounding `Event` enum still
/// derives `Clone` per Bevy's `Message` requirement; in practice the dispatcher
/// only sends once before dropping the sender.
pub type RpcReplySender = Sender<RpcReply>;

/// Paneru-native protocol version. Surfaced via `initialize._paneruProtocol`.
pub const PROTOCOL_VERSION: &str = "paneru-rpc/1";

/// MCP protocol version paneru is built against. Used as a fallback when the
/// client doesn't include a `protocolVersion` in `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-11-25";
