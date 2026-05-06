//! `tools/list` + `tools/call` — JSON-RPC surface that maps to paneru's
//! `Command`/`Operation` enum. Tools are fire-and-forget: dispatch sends an
//! `Event::Command` and replies with a small ack. Future work could thread a
//! oneshot back through `Event::Command` for synchronous confirmation.
//!
//! Schema philosophy: hand-written JSON Schemas (`serde_json::json!`) rather
//! than `schemars` derives on `Direction`/`Operation`. Avoids churning
//! upstream types and keeps the schema close to the dispatch arms.

use serde_json::{Value, json};

use crate::commands::{Command, Direction, MouseMove, MoveFocus, Operation, ResizeDirection};
use crate::rpc::error::RpcError;

/// `tools/list` response.
pub fn catalog() -> Value {
    json!({
        "tools": [
            tool("window.focus", "Move keyboard focus to an adjacent window.", direction_schema()),
            tool("window.swap", "Swap the focused window with the adjacent window in the given direction.", direction_schema()),
            tool("window.center", "Center the focused window on the active display.", empty_schema()),
            tool("window.resize", "Cycle the focused window's width through the configured presets (grow|shrink).", resize_schema()),
            tool("window.fullwidth", "Toggle the focused window to full display width.", empty_schema()),
            tool("window.next_display", "Move the focused window to the next display.", move_focus_schema()),
            tool("window.equalize", "Distribute stack heights evenly within the focused stack.", empty_schema()),
            tool("window.manage", "Toggle managed/floating state of the focused window.", empty_schema()),
            tool("window.stack", "Stack the focused window with the previous column, or unstack.", stack_schema()),
            tool("window.snap", "Resize and reposition the focused window to fit the visible viewport.", empty_schema()),
            tool("workspace.switch", "Cyclically switch the active virtual workspace by direction.", direction_schema()),
            tool("workspace.switch_to", "Switch to a virtual workspace by zero-based index.", number_schema("index")),
            tool("workspace.send", "Move the focused window to a virtual workspace by direction.", direction_with_follow_schema()),
            tool("workspace.send_to", "Move the focused window to a virtual workspace by zero-based index.", number_with_follow_schema("index")),
            tool("mouse.next_display", "Move the mouse pointer to the next available display.", empty_schema()),
            tool("system.print_state", "Print paneru's full internal state to the daemon log.", empty_schema()),
            tool("system.quit", "Request paneru to exit.", empty_schema()),
        ]
    })
}

fn tool(name: &'static str, description: &'static str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

fn empty_schema() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn direction_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "direction": {
                "type": "string",
                "enum": ["north", "south", "east", "west", "first", "last"],
            },
        },
        "required": ["direction"],
        "additionalProperties": false,
    })
}

fn resize_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "direction": { "type": "string", "enum": ["grow", "shrink"] },
        },
        "required": ["direction"],
        "additionalProperties": false,
    })
}

fn move_focus_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "follow": { "type": "boolean", "default": true, "description": "Whether focus follows the window after the move." },
        },
        "additionalProperties": false,
    })
}

fn stack_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "stacked": { "type": "boolean", "description": "true to stack with the previous column; false to unstack." },
        },
        "required": ["stacked"],
        "additionalProperties": false,
    })
}

fn number_schema(field: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            field: { "type": "integer", "minimum": 0 },
        },
        "required": [field],
        "additionalProperties": false,
    })
}

fn direction_with_follow_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "direction": {
                "type": "string",
                "enum": ["north", "south", "east", "west", "first", "last"],
            },
            "follow": { "type": "boolean", "default": true },
        },
        "required": ["direction"],
        "additionalProperties": false,
    })
}

fn number_with_follow_schema(field: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            field: { "type": "integer", "minimum": 0 },
            "follow": { "type": "boolean", "default": true },
        },
        "required": [field],
        "additionalProperties": false,
    })
}

/// Resolve a `tools/call` request into a `Command` ready for `Event::Command`.
/// Returns INVALID_PARAMS on bad arguments and METHOD_NOT_FOUND on unknown
/// tool names (the JSON-RPC dispatcher converts the latter to MCP's
/// tool-not-found surface as the spec evolves).
pub fn parse_call(name: &str, args: &Value) -> Result<Command, RpcError> {
    match name {
        "window.focus" => Ok(Command::Window(Operation::Focus(parse_direction(args)?))),
        "window.swap" => Ok(Command::Window(Operation::Swap(parse_direction(args)?))),
        "window.center" => Ok(Command::Window(Operation::Center)),
        "window.resize" => Ok(Command::Window(Operation::Resize(parse_resize(args)?))),
        "window.fullwidth" => Ok(Command::Window(Operation::FullWidth)),
        "window.next_display" => Ok(Command::Window(Operation::ToNextDisplay(
            parse_follow(args, true),
        ))),
        "window.equalize" => Ok(Command::Window(Operation::Equalize)),
        "window.manage" => Ok(Command::Window(Operation::Manage)),
        "window.stack" => {
            let stacked = args
                .get("stacked")
                .and_then(Value::as_bool)
                .ok_or_else(|| RpcError::invalid_params("missing 'stacked' boolean"))?;
            Ok(Command::Window(Operation::Stack(stacked)))
        }
        "window.snap" => Ok(Command::Window(Operation::Snap)),
        "workspace.switch" => Ok(Command::Window(Operation::Virtual(parse_direction(args)?))),
        "workspace.switch_to" => Ok(Command::Window(Operation::VirtualNumber(parse_index(
            args, "index",
        )?))),
        "workspace.send" => Ok(Command::Window(Operation::VirtualMove(
            parse_direction(args)?,
            parse_follow(args, true),
        ))),
        "workspace.send_to" => Ok(Command::Window(Operation::VirtualMoveNumber(
            parse_index(args, "index")?,
            parse_follow(args, true),
        ))),
        "mouse.next_display" => Ok(Command::Mouse(MouseMove::ToNextDisplay)),
        "system.print_state" => Ok(Command::PrintState),
        "system.quit" => Ok(Command::Quit),
        unknown => Err(RpcError::method_not_found(unknown)),
    }
}

/// Successful `tools/call` response envelope. MCP convention.
pub fn ok_response(tool_name: &str) -> Value {
    json!({
        "content": [
            { "type": "text", "text": format!("ok: {tool_name}") }
        ],
        "isError": false,
    })
}

fn parse_direction(args: &Value) -> Result<Direction, RpcError> {
    match args.get("direction").and_then(Value::as_str) {
        Some("north") => Ok(Direction::North),
        Some("south") => Ok(Direction::South),
        Some("east") => Ok(Direction::East),
        Some("west") => Ok(Direction::West),
        Some("first") => Ok(Direction::First),
        Some("last") => Ok(Direction::Last),
        Some(other) => Err(RpcError::invalid_params(format!(
            "invalid direction: {other}"
        ))),
        None => Err(RpcError::invalid_params("missing 'direction'")),
    }
}

fn parse_resize(args: &Value) -> Result<ResizeDirection, RpcError> {
    match args.get("direction").and_then(Value::as_str) {
        Some("grow") => Ok(ResizeDirection::Grow),
        Some("shrink") => Ok(ResizeDirection::Shrink),
        Some(other) => Err(RpcError::invalid_params(format!(
            "invalid resize direction: {other}"
        ))),
        None => Err(RpcError::invalid_params("missing 'direction'")),
    }
}

fn parse_follow(args: &Value, default: bool) -> MoveFocus {
    let follow = args
        .get("follow")
        .and_then(Value::as_bool)
        .unwrap_or(default);
    if follow {
        MoveFocus::Follow
    } else {
        MoveFocus::Stay
    }
}

fn parse_index(args: &Value, field: &str) -> Result<u32, RpcError> {
    match args.get(field).and_then(Value::as_u64) {
        Some(n) if n <= u64::from(u32::MAX) => Ok(n as u32),
        Some(_) => Err(RpcError::invalid_params(format!(
            "{field} exceeds u32 range"
        ))),
        None => Err(RpcError::invalid_params(format!(
            "missing or non-integer '{field}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_call_dispatches_window_focus() {
        let cmd = parse_call("window.focus", &json!({ "direction": "east" })).unwrap();
        assert!(matches!(
            cmd,
            Command::Window(Operation::Focus(Direction::East))
        ));
    }

    #[test]
    fn parse_call_rejects_bad_direction() {
        let err = parse_call("window.focus", &json!({ "direction": "diagonal" })).unwrap_err();
        assert_eq!(err.code, crate::rpc::error::INVALID_PARAMS);
    }

    #[test]
    fn parse_call_unknown_tool() {
        let err = parse_call("not.a.tool", &json!({})).unwrap_err();
        assert_eq!(err.code, crate::rpc::error::METHOD_NOT_FOUND);
    }

    #[test]
    fn parse_call_workspace_send_to_with_follow_default() {
        let cmd = parse_call("workspace.send_to", &json!({ "index": 2 })).unwrap();
        match cmd {
            Command::Window(Operation::VirtualMoveNumber(2, MoveFocus::Follow)) => {}
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parse_call_workspace_send_to_explicit_no_follow() {
        let cmd = parse_call(
            "workspace.send_to",
            &json!({ "index": 2, "follow": false }),
        )
        .unwrap();
        match cmd {
            Command::Window(Operation::VirtualMoveNumber(2, MoveFocus::Stay)) => {}
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn catalog_includes_all_tools() {
        let cat = catalog();
        let tools = cat["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"window.focus"));
        assert!(names.contains(&"workspace.send_to"));
        assert!(names.contains(&"system.quit"));
        assert_eq!(tools.len(), 17);
    }
}
