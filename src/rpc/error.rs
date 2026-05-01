//! JSON-RPC 2.0 error envelopes and paneru-reserved error codes.
//!
//! The standard JSON-RPC codes (-32700, -32600, -32601, -32602, -32603) are
//! reused verbatim. Paneru-specific codes live in `-32000..=-32099` per the
//! JSON-RPC 2.0 server-error reservation.

use serde::Serialize;
use serde_json::Value;

/// Standard JSON-RPC parse error: invalid JSON received.
pub const PARSE_ERROR: i32 = -32700;
/// Standard JSON-RPC invalid request: not a well-formed request object.
pub const INVALID_REQUEST: i32 = -32600;
/// Standard JSON-RPC method not found.
pub const METHOD_NOT_FOUND: i32 = -32601;
/// Standard JSON-RPC invalid params.
pub const INVALID_PARAMS: i32 = -32602;
/// Standard JSON-RPC internal error.
pub const INTERNAL_ERROR: i32 = -32603;

/// Paneru: required capability is not satisfied during `initialize`.
pub const MISSING_CAPABILITY: i32 = -32001;
/// Paneru: a non-`initialize` method was called before `initialize`.
pub const SERVER_NOT_INITIALIZED: i32 = -32002;
/// Paneru: resource URI does not resolve to a known entity.
pub const RESOURCE_NOT_FOUND: i32 = -32004;

/// JSON-RPC error envelope. Serializes to `{ "code", "message", "data"? }`.
#[derive(Clone, Debug, Serialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn parse_error(detail: impl Into<String>) -> Self {
        Self::new(PARSE_ERROR, "Parse error").with_data(Value::String(detail.into()))
    }

    pub fn invalid_request(detail: impl Into<String>) -> Self {
        Self::new(INVALID_REQUEST, "Invalid Request").with_data(Value::String(detail.into()))
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(METHOD_NOT_FOUND, format!("Method not found: {method}"))
    }

    pub fn invalid_params(detail: impl Into<String>) -> Self {
        Self::new(INVALID_PARAMS, "Invalid params").with_data(Value::String(detail.into()))
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new(INTERNAL_ERROR, "Internal error").with_data(Value::String(detail.into()))
    }

    pub fn server_not_initialized() -> Self {
        Self::new(SERVER_NOT_INITIALIZED, "Server not initialized")
    }

    pub fn missing_capability(name: &str) -> Self {
        Self::new(
            MISSING_CAPABILITY,
            format!("Missing required capability: {name}"),
        )
    }

    pub fn resource_not_found(uri: &str) -> Self {
        Self::new(RESOURCE_NOT_FOUND, format!("Resource not found: {uri}"))
    }
}
