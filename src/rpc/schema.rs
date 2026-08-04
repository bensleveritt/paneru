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

use objc2_core_graphics::CGDirectDisplayID;

use crate::config::Config;
use crate::config::decorations::BorderRadiusOption;
use crate::ecs::layout::{Column, LayoutStrip, StackItem};
use crate::ecs::params::Windows;
use crate::ecs::{ActiveDisplayMarker, ActiveWorkspaceMarker, NativeFullscreenMarker, Unmanaged};
use crate::manager::{Application, Display};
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

/// Live `paneru://config` document — resolved runtime configuration values.
///
/// Reflects what paneru is actually applying after merging defaults and
/// legacy/modern config keys, not the raw TOML the user wrote. Captured as a
/// snapshot at read time; subscribers will need to re-read after a config
/// reload (Unit 4 wires the notification).
#[derive(Clone, Debug, Serialize)]
pub struct PaneruConfigState {
    pub animation_speed: f64,
    pub focus_follows_mouse: bool,
    pub mouse_follows_focus: bool,
    pub auto_center: bool,
    pub horizontal_mouse_warp: Option<i16>,
    pub horizontal_mouse_warp_offset: i32,
    pub preset_column_widths: Vec<f64>,
    pub sliver_height: f64,
    pub sliver_width: i32,
    pub edge_padding: PaneruEdgePadding,
    pub dim_inactive_opacity: f32,
    pub dim_inactive_color: PaneruColor,
    pub border_active_window: bool,
    pub border_color: PaneruColor,
    pub border_opacity: f64,
    pub border_width: f64,
    pub border_radius: PaneruBorderRadius,
    pub menubar_height: Option<i32>,
    pub window_hidden_ratio: f64,
    pub window_resize_cycle: bool,
    pub swipe_sensitivity: f64,
    pub swipe_deceleration: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PaneruEdgePadding {
    pub top: i32,
    pub bottom: i32,
    pub left: i32,
    pub right: i32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PaneruColor {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaneruBorderRadius {
    Auto,
    Value { value: f64 },
}

/// One configured window rule — keyed by its TOML `[windows.<key>]` heading.
#[derive(Clone, Debug, Serialize)]
pub struct PaneruRule {
    pub key: String,
    pub title_pattern: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floating: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical_padding: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub horizontal_padding: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dont_focus: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bindings_passthrough: Vec<String>,
}

impl PaneruRule {
    pub fn extract_all(config: &Config) -> Vec<Self> {
        config
            .rules_snapshot()
            .into_iter()
            .map(|(key, params)| Self {
                key,
                title_pattern: params.title_pattern().to_string(),
                bundle_id: params.bundle_id().map(str::to_string),
                floating: params.floating,
                index: params.index,
                vertical_padding: params.vertical_padding,
                horizontal_padding: params.horizontal_padding,
                dont_focus: params.dont_focus,
                width: params.width,
                grid: params.grid.clone(),
                border_radius: params.border_radius,
                bindings_passthrough: params.bindings_passthrough().to_vec(),
            })
            .collect()
    }
}

/// Live `paneru://displays` document — one entry per known display.
#[derive(Clone, Debug, Serialize)]
pub struct PaneruDisplayState {
    pub id: CGDirectDisplayID,
    pub active: bool,
    pub bounds: PaneruRect,
    pub menubar_height: i32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PaneruRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PaneruDisplayState {
    pub fn extract_all(
        displays: &bevy::ecs::system::Query<(&Display, bevy::ecs::query::Has<ActiveDisplayMarker>)>,
    ) -> Vec<Self> {
        displays
            .iter()
            .map(|(display, active)| {
                let bounds = display.bounds();
                Self {
                    id: display.id(),
                    active,
                    bounds: PaneruRect {
                        x: bounds.min.x,
                        y: bounds.min.y,
                        width: bounds.width(),
                        height: bounds.height(),
                    },
                    menubar_height: display.menubar_height(),
                }
            })
            .collect()
    }
}

impl PaneruConfigState {
    pub fn extract(config: &Config) -> Self {
        let (top, bottom, left, right) = config.edge_padding();
        let (dr, dg, db) = config.dim_inactive_color();
        let (br, bg, bb) = config.border_color();
        let border_radius = match config.border_radius() {
            BorderRadiusOption::Auto => PaneruBorderRadius::Auto,
            BorderRadiusOption::Value(value) => PaneruBorderRadius::Value { value },
        };

        Self {
            animation_speed: config.animation_speed(),
            focus_follows_mouse: config.focus_follows_mouse(),
            mouse_follows_focus: config.mouse_follows_focus(),
            auto_center: config.auto_center(),
            horizontal_mouse_warp: config.horizontal_mouse_warp(),
            horizontal_mouse_warp_offset: config.horizontal_mouse_warp_offset(),
            preset_column_widths: config.preset_column_widths(),
            sliver_height: config.sliver_height(),
            sliver_width: config.sliver_width(),
            edge_padding: PaneruEdgePadding {
                top,
                bottom,
                left,
                right,
            },
            dim_inactive_opacity: config.dim_inactive_opacity(),
            dim_inactive_color: PaneruColor {
                r: dr,
                g: dg,
                b: db,
            },
            border_active_window: config.border_active_window(),
            border_color: PaneruColor {
                r: br,
                g: bg,
                b: bb,
            },
            border_opacity: config.border_opacity(),
            border_width: config.border_width(),
            border_radius,
            menubar_height: config.menubar_height(),
            window_hidden_ratio: config.window_hidden_ratio(),
            window_resize_cycle: config.window_resize_cycle(),
            swipe_sensitivity: config.swipe_sensitivity(),
            swipe_deceleration: config.swipe_deceleration(),
        }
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
