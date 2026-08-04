//! URI parsing and slicing for `resources/read` and `resources/list`.
//!
//! Sub-task 1 of Unit 3: a thin adapter over upstream's [`PaneruQueryState`]
//! data shapes. Each URI maps to a slice of the same state document the legacy
//! `paneru query` subcommand returns. New URIs that need data not in
//! `PaneruQueryState` (strip, displays, config, rules, flags) land in later
//! sub-tasks.
//!
//! Pure logic: no Bevy or world access. The dispatch system extracts the
//! `PaneruQueryState`, then calls [`slice`].

use serde_json::{Value, json};

use crate::ecs::state::PaneruQueryState;
use crate::platform::{WinID, WorkspaceId};
use crate::rpc::error::RpcError;

/// Parsed `paneru://` resource URI for the URIs covered by sub-task 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceUri {
    /// `paneru://focus` — the active focus/workspace summary.
    Focus,
    /// `paneru://workspaces` — all virtual workspaces.
    Workspaces,
    /// `paneru://workspaces/active` — only the active virtual workspace, or null.
    ActiveWorkspace,
    /// `paneru://windows` — flat list of all managed windows across workspaces.
    Windows,
    /// `paneru://windows/{id}` — single window by id.
    WindowById(WinID),
    /// `paneru://strip/{workspace_id}` — column structure of a layout strip.
    Strip(WorkspaceId),
    /// `paneru://flags/{window_id}` — observable per-window markers.
    Flags(WinID),
    /// `paneru://config` — resolved runtime configuration snapshot.
    Config,
    /// `paneru://displays` — array of known displays with bounds and active flag.
    Displays,
    /// `paneru://rules` — configured per-window rules.
    Rules,
}

impl ResourceUri {
    /// Parse a `paneru://...` URI. Returns `None` for unrecognized URIs so the
    /// caller can surface `RESOURCE_NOT_FOUND` with the original string.
    pub fn parse(uri: &str) -> Option<Self> {
        let path = uri.strip_prefix("paneru://")?;
        let mut segments = path.split('/');
        match (segments.next(), segments.next(), segments.next()) {
            (Some("focus"), None, _) => Some(Self::Focus),
            (Some("workspaces"), None, _) => Some(Self::Workspaces),
            (Some("workspaces"), Some("active"), None) => Some(Self::ActiveWorkspace),
            (Some("windows"), None, _) => Some(Self::Windows),
            (Some("windows"), Some(id), None) => id.parse::<WinID>().ok().map(Self::WindowById),
            (Some("strip"), Some(id), None) => id.parse::<WorkspaceId>().ok().map(Self::Strip),
            (Some("flags"), Some(id), None) => id.parse::<WinID>().ok().map(Self::Flags),
            (Some("config"), None, _) => Some(Self::Config),
            (Some("displays"), None, _) => Some(Self::Displays),
            (Some("rules"), None, _) => Some(Self::Rules),
            _ => None,
        }
    }
}

/// Catalog returned by `resources/list`. Static for sub-task 1.
pub fn catalog() -> Value {
    json!({
        "resources": [
            {
                "uri": "paneru://focus",
                "name": "Active focus and workspace summary",
                "description": "Display, native and virtual workspace ids, and focused window metadata.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://workspaces",
                "name": "Virtual workspaces",
                "description": "All known virtual workspaces with their windows.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://workspaces/active",
                "name": "Active virtual workspace",
                "description": "The currently active virtual workspace, or null.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://windows",
                "name": "All managed windows",
                "description": "Flat list of every managed window across all virtual workspaces.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://config",
                "name": "Resolved runtime configuration",
                "description": "Runtime config values after defaults and legacy/modern key merging.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://displays",
                "name": "Known displays",
                "description": "Array of displays paneru is tracking, with bounds and active flag.",
                "mimeType": "application/json"
            },
            {
                "uri": "paneru://rules",
                "name": "Configured window rules",
                "description": "Per-window rules from [windows.*] config sections.",
                "mimeType": "application/json"
            }
        ],
        "resourceTemplates": [
            {
                "uriTemplate": "paneru://windows/{id}",
                "name": "Window by id",
                "description": "Single managed window matched by its CoreGraphics window id.",
                "mimeType": "application/json"
            },
            {
                "uriTemplate": "paneru://strip/{workspace_id}",
                "name": "Layout strip by workspace id",
                "description": "Column structure of a layout strip: Single, Stack, Tabs, or Fullscreen.",
                "mimeType": "application/json"
            },
            {
                "uriTemplate": "paneru://flags/{window_id}",
                "name": "Window flags",
                "description": "Observable per-window markers: focused, unmanaged, full_width, native_fullscreen.",
                "mimeType": "application/json"
            }
        ]
    })
}

/// Slice the full state document into the JSON returned by `resources/read`.
/// Returns `Err(resource_not_found)` for `WindowById` whose id isn't present.
pub fn slice(uri: &ResourceUri, state: &PaneruQueryState) -> Result<Value, RpcError> {
    match uri {
        ResourceUri::Focus => Ok(serde_json::to_value(&state.active).unwrap_or(Value::Null)),
        ResourceUri::Workspaces => {
            Ok(serde_json::to_value(&state.virtual_workspaces).unwrap_or(Value::Null))
        }
        ResourceUri::ActiveWorkspace => {
            let active = state
                .virtual_workspaces
                .iter()
                .find(|workspace| workspace.active);
            Ok(active
                .map(|w| serde_json::to_value(w).unwrap_or(Value::Null))
                .unwrap_or(Value::Null))
        }
        ResourceUri::Windows => {
            let windows: Vec<_> = state
                .virtual_workspaces
                .iter()
                .flat_map(|workspace| workspace.windows.iter())
                .collect();
            Ok(serde_json::to_value(windows).unwrap_or(Value::Null))
        }
        ResourceUri::WindowById(id) => state
            .virtual_workspaces
            .iter()
            .flat_map(|workspace| workspace.windows.iter())
            .find(|window| window.window_id == *id)
            .map(|w| serde_json::to_value(w).unwrap_or(Value::Null))
            .ok_or_else(|| RpcError::resource_not_found(&format!("paneru://windows/{id}"))),
        // Strip, Flags, Config, Displays, Rules need live access beyond
        // `PaneruQueryState`. The dispatcher must branch on these URIs before
        // calling `slice`.
        ResourceUri::Strip(_)
        | ResourceUri::Flags(_)
        | ResourceUri::Config
        | ResourceUri::Displays
        | ResourceUri::Rules => Err(RpcError::internal(
            "non-PaneruQueryState URI dispatched through slice(); use the dispatcher arm",
        )),
    }
}

/// Wrap a slice value into the MCP `resources/read` response envelope.
pub fn read_response(uri: &str, value: Value) -> Value {
    json!({
        "contents": [
            {
                "uri": uri,
                "mimeType": "application/json",
                "text": value.to_string(),
            }
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_uris() {
        assert_eq!(
            ResourceUri::parse("paneru://focus"),
            Some(ResourceUri::Focus)
        );
        assert_eq!(
            ResourceUri::parse("paneru://workspaces"),
            Some(ResourceUri::Workspaces)
        );
        assert_eq!(
            ResourceUri::parse("paneru://workspaces/active"),
            Some(ResourceUri::ActiveWorkspace)
        );
        assert_eq!(
            ResourceUri::parse("paneru://windows"),
            Some(ResourceUri::Windows)
        );
        assert_eq!(
            ResourceUri::parse("paneru://windows/42"),
            Some(ResourceUri::WindowById(42))
        );
        assert_eq!(
            ResourceUri::parse("paneru://strip/2"),
            Some(ResourceUri::Strip(2))
        );
        assert_eq!(
            ResourceUri::parse("paneru://flags/42"),
            Some(ResourceUri::Flags(42))
        );
        assert_eq!(
            ResourceUri::parse("paneru://config"),
            Some(ResourceUri::Config)
        );
        assert_eq!(
            ResourceUri::parse("paneru://displays"),
            Some(ResourceUri::Displays)
        );
        assert_eq!(
            ResourceUri::parse("paneru://rules"),
            Some(ResourceUri::Rules)
        );
    }

    #[test]
    fn rejects_unknown_and_malformed_uris() {
        assert_eq!(ResourceUri::parse("paneru://nonsense"), None);
        assert_eq!(ResourceUri::parse("paneru://windows/nope"), None);
        assert_eq!(ResourceUri::parse("paneru://strip/nope"), None);
        assert_eq!(ResourceUri::parse("paneru://flags/nope"), None);
        assert_eq!(ResourceUri::parse("paneru://windows/1/extra"), None);
        assert_eq!(ResourceUri::parse("foo://focus"), None);
        assert_eq!(ResourceUri::parse("paneru://"), None);
    }
}
