# Paneru RPC

Paneru exposes structured state and a typed command surface via JSON-RPC 2.0
over a Unix socket and over stdio. The protocol shape is MCP-compatible
(`2025-11-25`), so any MCP host can drive paneru with `paneru rpc` as its
server entry.

## Transports

### Unix socket — `/tmp/paneru.socket`

Same socket file the legacy `paneru send-cmd` uses. The daemon multiplexes
based on the first byte of each connection:

- First byte `{` (0x7B) → JSON-RPC 2.0 over NDJSON.
- Anything else → legacy argv protocol (`u32` LE size header + null-separated
  argv), unchanged.

Socket file permissions: `0600` (owner-only). No network exposure, no auth
beyond filesystem permissions.

NDJSON framing: one request per line, terminated by `\n`. Server replies one
line per request, except for JSON-RPC notifications (no `id` field), which are
silent per the spec.

### Stdio — `paneru rpc`

Runs as an MCP server: bridges its stdin/stdout to the running daemon's
socket. Use this in MCP host configs (Claude Desktop, Claude Code, etc.):

```json
{
  "mcpServers": {
    "paneru": { "command": "paneru", "args": ["rpc"] }
  }
}
```

The bridge requires a running daemon. If `/tmp/paneru.socket` isn't
connectable, `paneru rpc` exits 1 with a clear message on stderr.

Strict stdout discipline: only NDJSON lines from the daemon hit stdout. All
diagnostics, errors, and tracing go to stderr.

## Lifecycle

### Initialize

```jsonrpc
→ { "jsonrpc": "2.0", "id": 1, "method": "initialize",
    "params": { "protocolVersion": "2025-11-25", "clientInfo": {...} } }

← { "jsonrpc": "2.0", "id": 1,
    "result": {
      "protocolVersion": "2025-11-25",      // echoes client; falls back to MCP_PROTOCOL_VERSION
      "serverInfo": { "name": "paneru", "version": "0.4.1" },
      "capabilities": {
        "tools":     { "listChanged": false },
        "resources": { "subscribe": false, "listChanged": false }
      },
      "_paneruProtocol": "paneru-rpc/1"     // paneru-native protocol version (informational)
    } }
```

The socket transport doesn't strictly require an `initialize` for read-only
methods; MCP hosts always send it. `notifications/initialized` (no `id`) is
accepted silently.

`subscribe: false` for now. Server-pushed notifications are planned but not
implemented in this revision; for live status-bar integrations use the legacy
`paneru subscribe --json` channel (also on the same socket).

### Other lifecycle

- `ping` → returns `{}`.
- `server.shutdown` → triggers `AppExit`, returns `{}`.

## Resources

### Methods

- `resources/list` — returns `{ resources: [...], resourceTemplates: [...] }`.
- `resources/read { uri }` — returns `{ contents: [{ uri, mimeType, text }] }`.
  The `text` field is a JSON string (parse with `JSON.parse(contents[0].text)`).

### URIs

| URI | Type | Returns |
|---|---|---|
| `paneru://focus` | resource | Active display + native/virtual workspace + focused window. |
| `paneru://workspaces` | resource | Array of all virtual workspaces. |
| `paneru://workspaces/active` | resource | The active workspace, or `null`. |
| `paneru://windows` | resource | Flat list of all managed windows. |
| `paneru://windows/{id}` | template | Single managed window by CG window id. |
| `paneru://strip/{workspace_id}` | template | Layout topology of a workspace's `LayoutStrip` (Single / Stack / Tabs / Fullscreen). |
| `paneru://flags/{window_id}` | template | Per-window markers: `focused`, `unmanaged`, `full_width`, `native_fullscreen`. |
| `paneru://config` | resource | Resolved runtime configuration after defaults and legacy/modern key merging. |
| `paneru://displays` | resource | Array of displays paneru is tracking. |
| `paneru://rules` | resource | Per-window rules from `[windows.*]` config sections. |

### Errors

- Missing `uri` param → `-32602 Invalid params` with `data: "missing 'uri'"`.
- Unknown URI → `-32004 Resource not found`.
- Window/workspace id not present → `-32004 Resource not found`.

## Tools

### Methods

- `tools/list` — returns `{ tools: [{ name, description, inputSchema }] }`.
- `tools/call { name, arguments }` — dispatches the matching `Operation` and
  returns `{ content: [{ type: "text", text }], isError: false }` immediately
  after queueing the command. The command takes effect on the next Bevy tick
  (no synchronous confirmation in this revision).

### Tool catalog

| Tool | Arguments | Effect |
|---|---|---|
| `window.focus` | `{ direction }` | Move keyboard focus. |
| `window.swap` | `{ direction }` | Swap with adjacent window. |
| `window.center` | `{}` | Center on the active display. |
| `window.resize` | `{ direction: "grow"\|"shrink" }` | Cycle preset widths. |
| `window.fullwidth` | `{}` | Toggle full display width. |
| `window.next_display` | `{ follow?: bool }` | Move to next display. |
| `window.equalize` | `{}` | Distribute stack heights. |
| `window.manage` | `{}` | Toggle managed/floating. |
| `window.stack` | `{ stacked: bool }` | Stack with previous column / unstack. |
| `window.snap` | `{}` | Resize/reposition into the visible viewport. |
| `workspace.switch` | `{ direction }` | Cycle virtual workspaces. |
| `workspace.switch_to` | `{ number }` | Switch by 1-based workspace number. |
| `workspace.send` | `{ direction, follow?: bool }` | Move focused window to a workspace by direction. |
| `workspace.send_to` | `{ number, follow?: bool }` | Move focused window to a workspace by 1-based number. |
| `mouse.next_display` | `{}` | Move pointer to next display. |
| `system.print_state` | `{}` | Dump full daemon state to its log. |
| `system.quit` | `{}` | Request daemon shutdown. |

`direction` enum: `"north" \| "south" \| "east" \| "west" \| "first" \| "last"`.

`follow` defaults to `true` (keeps focus on the moved window).

#### Index base convention

Two numbering bases appear in this API, and the field name tells you which:

- A field named `*_number` — `workspace.switch_to`'s and `workspace.send_to`'s
  `number`, and `virtual_workspace_number` on `paneru://focus` and the
  `subscribe` stream — is **1-based**. The first virtual workspace is `1`.
- A field named `*_index` — such as `virtual_index` on
  `paneru://strip/{workspace_id}` — is **0-based**, matching paneru's internal
  representation.

A workspace number read from `paneru://focus` can therefore be passed straight
back into `workspace.switch_to` without adjustment.

### Errors

- Missing `name` → `-32602 Invalid params`.
- Unknown tool name → `-32601 Method not found`.
- Bad enum value or missing required arg → `-32602 Invalid params` with `data`
  describing the offending input.
- A workspace `number` below `1` → `-32602 Invalid params`. The argument is
  1-based, so `0` is never valid.

## Error code registry

| Code | Source | Meaning |
|---|---|---|
| -32700 | JSON-RPC | Parse error (malformed JSON). |
| -32600 | JSON-RPC | Invalid request (not an object, missing `method`, etc.). |
| -32601 | JSON-RPC | Method not found. |
| -32602 | JSON-RPC | Invalid params. |
| -32603 | JSON-RPC | Internal error. |
| -32001 | paneru | Missing required capability during `initialize`. |
| -32002 | paneru | Server not initialized. |
| -32004 | paneru | Resource not found. |

## Worked examples

### Read focus from a shell

```sh
echo '{"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"paneru://focus"}}' \
  | nc -U -N /tmp/paneru.socket
```

### Drive paneru from Python

```python
import json, socket

def call(method, params=None, id_=1):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect("/tmp/paneru.socket")
    req = {"jsonrpc": "2.0", "id": id_, "method": method}
    if params is not None:
        req["params"] = params
    s.sendall((json.dumps(req) + "\n").encode())
    buf = b""
    while not buf.endswith(b"\n"):
        buf += s.recv(4096)
    s.close()
    return json.loads(buf)

# Inspect:
print(call("resources/read", {"uri": "paneru://focus"}))

# Drive:
call("tools/call", {"name": "window.focus", "arguments": {"direction": "east"}})
```

### Register as an MCP server

```json
// ~/.config/claude-code/mcp.json (or your MCP host's equivalent)
{
  "mcpServers": {
    "paneru": { "command": "paneru", "args": ["rpc"] }
  }
}
```

Restart your MCP host and the `paneru` server should appear with all tools
and resources discoverable.

## Compatibility

- Adding a new tool / resource is additive — existing clients continue to work.
- Removing or renaming a tool / resource is breaking. Pin the daemon version if
  scripts depend on a specific surface.
- The legacy `paneru send-cmd` argv protocol stays indefinitely as a sibling
  channel on the same socket; legacy clients see no behaviour change.
- The `paneru query|subscribe --json` upstream subcommands likewise stay
  unchanged. They share `/tmp/paneru.socket` with the new RPC and route via
  the same first-byte demux (their first byte isn't `{`).

## Not yet implemented

- `resources/subscribe` / server-pushed notifications. The legacy
  `paneru subscribe --json` channel covers status-bar use cases for now.
- Synchronous tool-call confirmation. `tools/call` returns immediately after
  queueing; the command takes effect on the next tick. A future revision
  could thread a oneshot back through `Event::Command`.
- A build-time `paneru-schema.json` bundle for offline tooling. The runtime
  `tools/list` + `resources/list` enumerations are the source of truth for
  now.
