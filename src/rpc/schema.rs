//! Live wire types for `resources/read` URIs that need data outside the
//! upstream `PaneruQueryState` document.
//!
//! These intentionally live in `src/rpc/` rather than `src/ecs/state.rs` so
//! upstream's testing-branch `state.rs` stays untouched and easy to rebase
//! against. Types in this file are the canonical schema for the RPC layer.

use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::ChildOf;
use bevy::ecs::query::Has;
use bevy::ecs::system::Query;
use serde::Serialize;

use crate::ecs::layout::{Column, LayoutStrip, StackItem};
use crate::ecs::params::Windows;
use crate::ecs::{ActiveWorkspaceMarker, NativeFullscreenMarker, Unmanaged};
use crate::manager::Application;
use crate::platform::{WinID, WorkspaceId};

/// Live view of a single managed window inside a strip column. Smaller than
/// `PaneruWindowState` — no `floating` flag (columns only contain managed
/// windows) and no native-workspace duplication.
#[derive(Clone, Debug, Serialize)]
pub struct PaneruStripWindow {
    pub window_id: WinID,
    pub bundle_id: String,
    pub app_name: String,
    pub title: String,
    pub focused: bool,
}

/// One panel inside a `LayoutStrip`. Mirrors [`Column`] but with serialized
/// window data instead of opaque `Entity` ids.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaneruStripColumn {
    Single { window: PaneruStripWindow },
    Stack { items: Vec<PaneruStripStackItem> },
    Tabs { windows: Vec<PaneruStripWindow> },
    Fullscreen { window: PaneruStripWindow },
}

/// Item inside a stacked column. Mirrors [`StackItem`].
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaneruStripStackItem {
    Single { window: PaneruStripWindow },
    Tabs { windows: Vec<PaneruStripWindow> },
}

/// Live `paneru://strip/{id}` document.
#[derive(Clone, Debug, Serialize)]
pub struct PaneruStripState {
    pub native_workspace_id: WorkspaceId,
    pub virtual_index: u32,
    pub active: bool,
    pub columns: Vec<PaneruStripColumn>,
}

impl PaneruStripState {
    /// Build the strip view for the requested workspace id, or `None` if no
    /// `LayoutStrip` matches.
    #[allow(clippy::type_complexity)]
    pub fn extract(
        workspace_id: WorkspaceId,
        workspaces: &Query<(&ChildOf, &LayoutStrip, Has<ActiveWorkspaceMarker>)>,
        windows: &Windows,
        apps: &Query<&Application>,
    ) -> Option<Self> {
        let focused_entity = windows.focused().map(|(_, entity)| entity);

        let (_, strip, active) = workspaces
            .iter()
            .find(|(_, strip, _)| strip.id() == workspace_id)?;

        let columns = strip
            .columns()
            .map(|column| build_column(column, focused_entity, windows, apps))
            .collect::<Vec<_>>();

        Some(Self {
            native_workspace_id: strip.id(),
            virtual_index: strip.virtual_index,
            active,
            columns,
        })
    }
}

/// Live `paneru://flags/{id}` document — observable per-window marker state.
#[derive(Clone, Debug, Serialize)]
pub struct PaneruFlagsState {
    pub window_id: WinID,
    pub focused: bool,
    /// `Some("Floating"|"Minimized"|"Hidden")` if the window carries an
    /// [`Unmanaged`] marker, else `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unmanaged: Option<String>,
    pub full_width: bool,
    pub native_fullscreen: bool,
}

impl PaneruFlagsState {
    /// Build the flags view for the requested window id, or `None` if no
    /// window with that id exists.
    pub fn extract(
        window_id: WinID,
        windows: &Windows,
        fullscreen_markers: &Query<&NativeFullscreenMarker>,
    ) -> Option<Self> {
        let (_, entity) = windows.find(window_id)?;
        let focused_entity = windows.focused().map(|(_, entity)| entity);

        let unmanaged = windows
            .get_managed(entity)
            .and_then(|(_, _, unmanaged)| unmanaged.map(unmanaged_label));

        Some(Self {
            window_id,
            focused: focused_entity == Some(entity),
            unmanaged,
            full_width: windows.full_width(entity).is_some(),
            native_fullscreen: fullscreen_markers.get(entity).is_ok(),
        })
    }
}

fn unmanaged_label(unmanaged: &Unmanaged) -> String {
    match unmanaged {
        Unmanaged::Floating => "floating",
        Unmanaged::Minimized => "minimized",
        Unmanaged::Hidden => "hidden",
    }
    .to_string()
}

fn build_column(
    column: &Column,
    focused_entity: Option<Entity>,
    windows: &Windows,
    apps: &Query<&Application>,
) -> PaneruStripColumn {
    match column {
        Column::Single(entity) => PaneruStripColumn::Single {
            window: build_window(*entity, focused_entity, windows, apps),
        },
        Column::Stack(items) => PaneruStripColumn::Stack {
            items: items
                .iter()
                .map(|item| build_stack_item(item, focused_entity, windows, apps))
                .collect(),
        },
        Column::Tabs(tabs) => PaneruStripColumn::Tabs {
            windows: tabs
                .iter()
                .map(|entity| build_window(*entity, focused_entity, windows, apps))
                .collect(),
        },
        Column::Fullscren(entity) => PaneruStripColumn::Fullscreen {
            window: build_window(*entity, focused_entity, windows, apps),
        },
    }
}

fn build_stack_item(
    item: &StackItem,
    focused_entity: Option<Entity>,
    windows: &Windows,
    apps: &Query<&Application>,
) -> PaneruStripStackItem {
    match item {
        StackItem::Single(entity) => PaneruStripStackItem::Single {
            window: build_window(*entity, focused_entity, windows, apps),
        },
        StackItem::Tabs(tabs) => PaneruStripStackItem::Tabs {
            windows: tabs
                .iter()
                .map(|entity| build_window(*entity, focused_entity, windows, apps))
                .collect(),
        },
    }
}

fn build_window(
    entity: Entity,
    focused_entity: Option<Entity>,
    windows: &Windows,
    apps: &Query<&Application>,
) -> PaneruStripWindow {
    let window = windows.get(entity);
    let window_id = window.map_or(0, |w| w.id());
    let title = window.and_then(|w| w.title().ok()).unwrap_or_default();

    let (bundle_id, app_name) = windows
        .find_parent(window_id)
        .and_then(|(_, _, parent)| apps.get(parent).ok())
        .map_or_else(
            || (String::new(), String::new()),
            |app| {
                (
                    app.bundle_id().unwrap_or_default().to_string(),
                    app.name().to_string(),
                )
            },
        );

    PaneruStripWindow {
        window_id,
        bundle_id,
        app_name,
        title,
        focused: focused_entity == Some(entity),
    }
}
