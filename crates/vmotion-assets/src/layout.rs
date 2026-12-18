//! `taffy` Flex & Grid Layout Engine for responsive HUDs, kinetic lyric boxes, terminal panels,
//! and data-visualization grids.

use crate::error::AssetError;
use std::collections::HashMap;
use taffy::prelude::*;

/// Computed screen-space pixel rectangle produced by `FlexLayout`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedRect {
    /// Left edge in pixels.
    pub x: f32,
    /// Top edge in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
}

/// Declarative Flexbox node for composing clean video UI / HUD / lyric layouts.
#[derive(Debug, Clone)]
pub struct LayoutNode {
    /// Stable node identifier returned in `HashMap<String, ComputedRect>`.
    pub id: String,
    /// `taffy::Style` governing flex direction, padding, gap, alignment, size, and flex grow.
    pub style: Style,
    /// Child layout nodes.
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    /// Create a leaf layout node with an explicit `taffy::Style`.
    pub fn leaf(id: impl Into<String>, style: Style) -> Self {
        Self {
            id: id.into(),
            style,
            children: Vec::new(),
        }
    }

    /// Create a horizontal Flexbox row container.
    pub fn row(id: impl Into<String>, gap_px: f32, padding_px: f32, children: Vec<LayoutNode>) -> Self {
        Self {
            id: id.into(),
            style: Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(gap_px),
                    height: length(gap_px),
                },
                padding: Rect {
                    left: length(padding_px),
                    right: length(padding_px),
                    top: length(padding_px),
                    bottom: length(padding_px),
                },
                ..Default::default()
            },
            children,
        }
    }

    /// Create a vertical Flexbox column container.
    pub fn column(
        id: impl Into<String>,
        gap_px: f32,
        padding_px: f32,
        children: Vec<LayoutNode>,
    ) -> Self {
        Self {
            id: id.into(),
            style: Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(gap_px),
                    height: length(gap_px),
                },
                padding: Rect {
                    left: length(padding_px),
                    right: length(padding_px),
                    top: length(padding_px),
                    bottom: length(padding_px),
                },
                ..Default::default()
            },
            children,
        }
    }

    /// Override `style` via a builder closure.
    pub fn with_style(mut self, f: impl FnOnce(&mut Style)) -> Self {
        f(&mut self.style);
        self
    }
}

/// Solve a `LayoutNode` tree against a `(viewport_width, viewport_height)` canvas and return
/// absolute screen-space `ComputedRect`s keyed by node `id`.
pub fn solve_layout(
    root: &LayoutNode,
    viewport_width: f32,
    viewport_height: f32,
) -> Result<HashMap<String, ComputedRect>, AssetError> {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let mut id_map: Vec<(NodeId, String)> = Vec::new();
    let root_id = build_node(&mut tree, root, &mut id_map)?;

    tree.compute_layout(
        root_id,
        Size {
            width: AvailableSpace::Definite(viewport_width),
            height: AvailableSpace::Definite(viewport_height),
        },
    )
    .map_err(|e| AssetError::Layout(format!("{e:?}")))?;

    let mut out = HashMap::with_capacity(id_map.len());
    collect_rects(&tree, root_id, 0.0, 0.0, &id_map, &mut out)?;
    Ok(out)
}

fn build_node(
    tree: &mut TaffyTree<()>,
    node: &LayoutNode,
    id_map: &mut Vec<(NodeId, String)>,
) -> Result<NodeId, AssetError> {
    let mut child_ids = Vec::with_capacity(node.children.len());
    for c in &node.children {
        child_ids.push(build_node(tree, c, id_map)?);
    }
    let tid = tree
        .new_with_children(node.style.clone(), &child_ids)
        .map_err(|e| AssetError::Layout(format!("{e:?}")))?;
    id_map.push((tid, node.id.clone()));
    Ok(tid)
}

fn collect_rects(
    tree: &TaffyTree<()>,
    node_id: NodeId,
    parent_x: f32,
    parent_y: f32,
    id_map: &[(NodeId, String)],
    out: &mut HashMap<String, ComputedRect>,
) -> Result<(), AssetError> {
    let layout = tree
        .layout(node_id)
        .map_err(|e| AssetError::Layout(format!("{e:?}")))?;
    let abs_x = parent_x + layout.location.x;
    let abs_y = parent_y + layout.location.y;

    if let Some((_, name)) = id_map.iter().find(|(id, _)| *id == node_id) {
        out.insert(
            name.clone(),
            ComputedRect {
                x: abs_x,
                y: abs_y,
                width: layout.size.width,
                height: layout.size.height,
            },
        );
    }

    let children = tree
        .children(node_id)
        .map_err(|e| AssetError::Layout(format!("{e:?}")))?;
    for child in children {
        collect_rects(tree, child, abs_x, abs_y, id_map, out)?;
    }
    Ok(())
}
