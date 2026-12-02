//! Structure commands: group, ungroup, make clip, release clip, convert to
//! path, and path edits (`docs/design/phase-2-editor.md`, milestone 5 plan).
//!
//! Placement is computed from base values (Design mode). Nodes that change
//! parent keep their placement on the canvas; their x/y keys move with them
//! when the change is a translation, and the edit is refused when it is not
//! and the node's transform is animated.

use std::collections::HashSet;

use animate_core::{Mat2D, Shape};
use animate_geometry::{Rect, build_path};

use crate::{
    editor::{EditError, Selection, Tx, invalid},
    geom::{decompose, geometry_bounds, is_translation, mapped_bounds},
    model::*,
    path,
};

type Result<T, E = EditError> = std::result::Result<T, E>;

const TRANSFORM_PROPS: [PropPath; 7] = [
    PropPath::X,
    PropPath::Y,
    PropPath::Rotation,
    PropPath::ScaleX,
    PropPath::ScaleY,
    PropPath::OriginX,
    PropPath::OriginY,
];

impl Tx<'_> {
    /// Groups nodes of one artboard. The group takes the place of the
    /// top-most node; its transform is a translation to the center of the
    /// nodes' bounds. Selects the group.
    pub fn group(&mut self, nodes: &[NodeKey]) -> Result<NodeKey> {
        self.design_only("group layers")?;
        let (artboard, items) = self.top_items(nodes)?;
        if items.iter().any(|&n| self.doc.nodes[n].data.locked) {
            return invalid("locked layers can't be grouped");
        }
        let top = *items.last().expect("not empty");
        let parent = self.doc.nodes[top].parent;
        let index = self
            .doc
            .siblings(artboard, parent)
            .iter()
            .position(|&k| k == top)
            .expect("attached");
        let parent_world = parent.map_or(Mat2D::IDENTITY, |p| self.doc.world_matrix(p));
        let Some(to_parent) = parent_world.invert() else {
            return invalid("the parent is collapsed to a line");
        };
        let center = items
            .iter()
            .filter_map(|&n| self.subtree_bounds(n, &to_parent))
            .reduce(|a, b| a.union(&b))
            .map_or([0.0, 0.0], |b| {
                [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0]
            });
        let mut data = NodeData::new("", Geometry::Group);
        data.transform.x = center[0];
        data.transform.y = center[1];
        let group = self.add_node(artboard, parent, index, data)?;
        let group_world = parent_world * Mat2D::translate(center[0], center[1]);
        let to_group = group_world
            .invert()
            .expect("a translation of an invertible matrix");
        for (i, &node) in items.iter().enumerate() {
            let map = to_group * self.doc.parent_matrix(node);
            self.retransform(node, &map, 1.0)?;
            self.move_node(node, Some(group), i)?;
        }
        self.selection = Selection::nodes(vec![group]);
        Ok(group)
    }

    /// Ungroups groups: their children take their place, with the group's
    /// transform and opacity applied. Selects the children.
    pub fn ungroup(&mut self, nodes: &[NodeKey]) -> Result<Vec<NodeKey>> {
        self.design_only("ungroup layers")?;
        let mut released = Vec::new();
        let mut kept = Vec::new();
        for &node in nodes {
            let n = self.live_node(node)?;
            if !n.data.is_group() {
                kept.push(node);
                continue;
            }
            if self.has_tracks(node, None) {
                return invalid("an animated group can't be ungrouped");
            }
            let children = n.children.clone();
            if children.iter().any(|&c| self.doc.nodes[c].data.clip) {
                return invalid("release the clip first");
            }
            let (artboard, parent) = (n.artboard, n.parent);
            let local = transform_matrix(&n.data.transform);
            let opacity = n.data.opacity;
            let index = self
                .doc
                .siblings(artboard, parent)
                .iter()
                .position(|&k| k == node)
                .expect("attached");
            for (i, &child) in children.iter().enumerate() {
                self.retransform(child, &local, opacity)?;
                self.move_node(child, parent, index + i)?;
            }
            self.delete_nodes(&[node])?;
            released.extend(children);
        }
        if released.is_empty() {
            return invalid("select a group to ungroup");
        }
        kept.extend(released.iter().copied());
        self.selection = Selection::nodes(kept);
        Ok(released)
    }

    /// Several nodes: grouped, with the bottom-most as the clip. One shape:
    /// clips its later siblings in place.
    pub fn make_clip(&mut self, nodes: &[NodeKey]) -> Result<()> {
        self.design_only("make clips")?;
        let (_, items) = self.top_items(nodes)?;
        let bottom = items[0];
        if self.doc.nodes[bottom].data.is_group() {
            return invalid("the bottom layer must be a shape to clip");
        }
        if items.len() > 1 {
            self.group(&items)?;
        }
        let mut data = self.doc.nodes[bottom].data.clone();
        data.clip = true;
        self.set_node(bottom, data)
    }

    /// Turns clipping off for clip shapes, and for the clips that start
    /// selected groups. The selection stays.
    pub fn release_clip(&mut self, nodes: &[NodeKey]) -> Result<()> {
        self.design_only("release clips")?;
        let mut any = false;
        for &node in nodes {
            let n = self.live_node(node)?;
            let target = if n.data.clip {
                Some(node)
            } else {
                n.children
                    .first()
                    .copied()
                    .filter(|&c| self.doc.nodes[c].data.clip)
            };
            if let Some(t) = target {
                let mut data = self.doc.nodes[t].data.clone();
                data.clip = false;
                self.set_node(t, data)?;
                any = true;
            }
        }
        if any {
            Ok(())
        } else {
            invalid("nothing to release")
        }
    }

    /// Releases when the nodes hold a clip, otherwise makes one.
    pub fn toggle_clip(&mut self, nodes: &[NodeKey]) -> Result<()> {
        let holds_clip = nodes.iter().any(|&n| {
            self.doc.node(n).is_some_and(|node| {
                node.data.clip
                    || node
                        .children
                        .first()
                        .is_some_and(|&c| self.doc.nodes[c].data.clip)
            })
        });
        if holds_clip {
            self.release_clip(nodes)
        } else {
            self.make_clip(nodes)
        }
    }

    /// Replaces rects' and ellipses' geometry with the same curves as a path.
    pub fn convert_to_path(&mut self, nodes: &[NodeKey]) -> Result<()> {
        self.design_only("convert to paths")?;
        let mut any = false;
        for &node in nodes {
            let mut data = self.live_node(node)?.data.clone();
            let shape = match data.geometry {
                Geometry::Rect { w, h, r } => Shape::Rect { w, h, r },
                Geometry::Ellipse { w, h } => Shape::Ellipse { w, h },
                _ => continue,
            };
            let built = build_path(&shape).expect("shapes have paths");
            data.geometry = Geometry::Path {
                contours: path::contours_from_path(&built),
                fill_rule: FillRule::Nonzero,
            };
            self.set_node(node, data)?;
            any = true;
        }
        if any {
            Ok(())
        } else {
            invalid("select a rectangle or an ellipse to convert")
        }
    }

    /// Replaces a path's contours.
    pub fn set_contours(&mut self, node: NodeKey, contours: Vec<Contour>) -> Result<()> {
        self.design_only("edit points")?;
        let mut data = self.live_node(node)?.data.clone();
        let Geometry::Path { contours: c, .. } = &mut data.geometry else {
            return invalid("not a path");
        };
        *c = contours;
        self.set_node(node, data)
    }

    /// Sets the handle mode of path vertices.
    pub fn set_vertex_mode(
        &mut self,
        node: NodeKey,
        vertices: &[VertexRef],
        mode: HandleMode,
    ) -> Result<()> {
        let mut contours = self.contours(node)?;
        for r in vertices {
            check_ref(&contours, *r)?;
            path::set_mode(&mut contours[r.contour], r.index, mode);
        }
        self.set_contours(node, contours)
    }

    /// Moves a path vertex (with its handles) to `pos` (path space).
    pub fn set_vertex_position(
        &mut self,
        node: NodeKey,
        vertex: VertexRef,
        pos: [f32; 2],
    ) -> Result<()> {
        let mut contours = self.contours(node)?;
        check_ref(&contours, vertex)?;
        let v = &mut contours[vertex.contour].vertices[vertex.index];
        v.x = pos[0];
        v.y = pos[1];
        self.set_contours(node, contours)
    }

    /// Removes path vertices; a path left without vertices is deleted.
    pub fn delete_vertices(&mut self, node: NodeKey, vertices: &[VertexRef]) -> Result<()> {
        self.design_only("edit points")?;
        let mut contours = self.contours(node)?;
        for r in vertices {
            check_ref(&contours, *r)?;
        }
        path::remove_vertices(&mut contours, vertices);
        self.selection.vertices.clear();
        if contours.is_empty() {
            self.selection.nodes.retain(|&n| n != node);
            self.delete_nodes(&[node])
        } else {
            self.set_contours(node, contours)
        }
    }

    /// A path's contours.
    pub fn contours(&self, node: NodeKey) -> Result<Vec<Contour>> {
        match &self.live_node(node)?.data.geometry {
            Geometry::Path { contours, .. } => Ok(contours.clone()),
            _ => invalid("not a path"),
        }
    }

    /// Live nodes of one artboard, without those inside another of them, in
    /// paint order.
    fn top_items(&self, nodes: &[NodeKey]) -> Result<(ArtboardKey, Vec<NodeKey>)> {
        let mut artboard = None;
        for &n in nodes {
            let a = self.live_node(n)?.artboard;
            if artboard.is_some_and(|b| b != a) {
                return invalid("the layers are in different artboards");
            }
            artboard = Some(a);
        }
        let Some(artboard) = artboard else {
            return invalid("nothing is selected");
        };
        let set: HashSet<NodeKey> = nodes.iter().copied().collect();
        let items = self
            .doc
            .preorder(artboard)
            .into_iter()
            .filter(|&n| set.contains(&n) && !self.ancestors(n).any(|a| set.contains(&a)))
            .collect();
        Ok((artboard, items))
    }

    /// Bounds of a node's drawn subtree mapped by `to · world`.
    fn subtree_bounds(&self, node: NodeKey, to: &Mat2D) -> Option<Rect> {
        self.doc
            .subtree(node)
            .into_iter()
            .filter(|&n| !self.doc.nodes[n].data.clip)
            .filter_map(|n| {
                let b = geometry_bounds(&self.doc.nodes[n].data.geometry)?;
                Some(mapped_bounds(&b, &(*to * self.doc.world_matrix(n))))
            })
            .reduce(|a, b| a.union(&b))
    }

    /// Applies `map` (old parent space → new parent space) to a node's
    /// transform, and `opacity` to its opacity, keys included.
    fn retransform(&mut self, node: NodeKey, map: &Mat2D, opacity: f32) -> Result<()> {
        let mut data = self.doc.nodes[node].data.clone();
        if is_translation(map) {
            data.transform.x += map.e;
            data.transform.y += map.f;
            self.map_keys(node, PropPath::X, |v| v + map.e)?;
            self.map_keys(node, PropPath::Y, |v| v + map.f)?;
        } else {
            if TRANSFORM_PROPS
                .iter()
                .any(|&p| self.has_tracks(node, Some(p)))
            {
                return invalid("an animated layer can't change space");
            }
            let t = &data.transform;
            let m = *map * transform_matrix(t);
            let Some(new) = decompose(&m, [t.origin_x, t.origin_y]) else {
                return invalid("the result would be skewed");
            };
            data.transform = new;
        }
        if opacity != 1.0 {
            data.opacity *= opacity;
            self.map_keys(node, PropPath::Opacity, |v| v * opacity)?;
        }
        self.set_node(node, data)
    }

    fn has_tracks(&self, node: NodeKey, prop: Option<PropPath>) -> bool {
        let artboard = self.doc.nodes[node].artboard;
        self.doc.artboards[artboard].animations.iter().any(|&a| {
            self.doc.animations[a]
                .tracks
                .iter()
                .any(|t| t.node == node && prop.is_none_or(|p| t.prop == p))
        })
    }

    fn map_keys(&mut self, node: NodeKey, prop: PropPath, f: impl Fn(f32) -> f32) -> Result<()> {
        let artboard = self.doc.nodes[node].artboard;
        let animations = self.doc.artboards[artboard].animations.clone();
        for animation in animations {
            let keys = self.doc.animations[animation]
                .tracks
                .iter()
                .find(|t| t.node == node && t.prop == prop)
                .map(|t| t.keys.clone());
            if let Some(mut keys) = keys {
                for k in &mut keys {
                    if let KeyValue::Number(v) = &mut k.v {
                        *v = f(*v);
                    }
                }
                self.set_track(animation, node, prop, Some(keys))?;
            }
        }
        Ok(())
    }
}

fn check_ref(contours: &[Contour], r: VertexRef) -> Result<()> {
    if contours
        .get(r.contour)
        .is_some_and(|c| r.index < c.vertices.len())
    {
        Ok(())
    } else {
        invalid("no such vertex")
    }
}
