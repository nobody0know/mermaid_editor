use std::collections::HashMap;

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use mermaid_rs_renderer::layout::DiagramData;
use mermaid_rs_renderer::{Layout, NodeShape};

use crate::dynamic::{
    DynamicDiagram, MAX_STATE_LABEL_OFFSET, StateLabelPosition, StateMove, special_state,
};

/// Apply manual positions and return the layout coordinate at the rendered image origin.
pub fn arrange(
    diagram: &DynamicDiagram,
    layout: &mut Layout,
    movement: Option<StateMove>,
    density: f32,
) -> Vec2 {
    let flat = layout.subgraphs.is_empty() && diagram.graph.subgraphs.is_empty();
    let states: Vec<_> = (0..diagram.node_count())
        .map(|index| diagram.node_id(index))
        .filter(|&id| !special_state(id) && layout.nodes.contains_key(id))
        .collect();
    let mut counts = HashMap::new();
    for edge in &layout.edges {
        *counts.entry(pair(&edge.from, &edge.to)).or_insert(0usize) += 1;
    }
    let forward = diagram.direction().forward();
    let across = if diagram.direction().horizontal() {
        Vec2::Y
    } else {
        Vec2::X
    };
    let has_notes =
        matches!(&layout.diagram, DiagramData::Graph { state_notes } if !state_notes.is_empty());
    let expanded = flat
        && !has_notes
        && (2..=10).contains(&states.len())
        && layout
            .nodes
            .keys()
            .all(|id| special_state(id) || states.contains(&id.as_str()))
        && (layout.edges.iter().any(|edge| edge.from == edge.to)
            || counts.values().any(|&count| count > 1));
    let offsets: HashMap<_, _> = (0..diagram.node_count())
        .filter(|&index| diagram.state_node_movable(index))
        .filter_map(|index| {
            let id = diagram.node_id(index);
            let mut offset = diagram.state_node_offset(id);
            if let Some(StateMove::Node(moving, delta)) = movement
                && moving == index
            {
                offset += delta;
            }
            (offset != Vec2::ZERO && layout.nodes.contains_key(id)).then_some((id, offset))
        })
        .collect();
    if !expanded
        && offsets.is_empty()
        && movement.is_none()
        && !(0..layout.edges.len()).any(|index| diagram.state_label_position(index).is_some())
    {
        return Vec2::ZERO;
    }
    let mut rects: HashMap<_, _> = if expanded {
        spread_states(diagram, layout, &states, forward, across, density)
    } else {
        layout
            .nodes
            .iter()
            .map(|(id, node)| {
                (
                    id.clone(),
                    Rect::from_min_size(pos2(node.x, node.y), vec2(node.width, node.height)),
                )
            })
            .collect()
    };
    let middle = rects
        .values()
        .fold(Rect::NOTHING, |bounds, rect| bounds.union(*rect))
        .center();
    for (&id, &delta) in &offsets {
        let rect = rects.get_mut(id).unwrap();
        *rect = rect.translate(delta);
    }
    if let DiagramData::Graph { state_notes } = &mut layout.diagram {
        for note in state_notes {
            if let Some(delta) = offsets.get(note.target.as_str()) {
                note.x += delta.x;
                note.y += delta.y;
            }
        }
    }
    let mut slots = HashMap::new();
    let mut rerouted = Vec::with_capacity(layout.edges.len());
    for edge in &mut layout.edges {
        let key = pair(&edge.from, &edge.to);
        let count = counts[&key];
        let slot = slots.entry(key).or_insert(0);
        let lane = *slot;
        *slot += 1;
        let moved = expanded
            || offsets.contains_key(edge.from.as_str())
            || offsets.contains_key(edge.to.as_str());
        let route = if moved {
            rects.get(&edge.from).zip(rects.get(&edge.to))
        } else {
            None
        };
        if let Some((&from, &to)) = route {
            let points = if edge.from == edge.to {
                loop_route(from, middle, across, lane, density)
            } else {
                let delta = to.center() - from.center();
                let normal =
                    delta.normalized().rot90() * if edge.from <= edge.to { 1.0 } else { -1.0 };
                let separation = (lane as f32 - (count - 1) as f32 / 2.0) * 122.0 * density;
                let control = from.center().lerp(to.center(), 0.5) + normal * separation;
                let start = boundary(
                    from,
                    control - from.center(),
                    layout.nodes[&edge.from].shape,
                );
                let end = boundary(to, control - to.center(), layout.nodes[&edge.to].shape);
                cubic(
                    start,
                    start.lerp(control, 0.77),
                    end.lerp(control, 0.77),
                    end,
                )
            };
            edge.points = points.iter().map(|point| (point.x, point.y)).collect();
            rerouted.push(Some(points));
        } else {
            rerouted.push(None);
        }
    }

    let obstacle_bounds: Vec<_> = rects.values().map(|rect| rect.expand(12.0)).collect();
    let mut label_bounds = Vec::new();
    for (index, edge) in layout.edges.iter_mut().enumerate() {
        let position = match movement {
            Some(StateMove::Label(moving, position)) if moving == index => Some(position),
            _ => diagram.state_label_position(index),
        };
        if let Some(position) = position
            && edge.label.is_some()
        {
            let path: Vec<_> = edge.points.iter().map(|&(x, y)| pos2(x, y)).collect();
            if let Some(anchor) = label_anchor(&path, position) {
                edge.label_anchor = Some((anchor.x, anchor.y));
                rerouted[index] = None;
            }
        }
        if rerouted[index].is_none()
            && let Some(rect) = label_rect(edge)
        {
            label_bounds.push(rect.expand(7.0));
        }
    }
    for (edge, path) in layout.edges.iter_mut().zip(rerouted) {
        if let Some(path) = path
            && let Some(label) = &edge.label
        {
            let size = label_size(label.width, label.height);
            let anchor = place_label(&path, size, &obstacle_bounds, &label_bounds);
            edge.label_anchor = Some((anchor.x, anchor.y));
            label_bounds.push(Rect::from_center_size(anchor, size).expand(7.0));
        }
    }
    fit_layout(layout, &rects)
}

/// Give small flat state machines with loops or reverse transitions room for distinct routes.
fn spread_states(
    diagram: &DynamicDiagram,
    layout: &Layout,
    states: &[&str],
    forward: Vec2,
    across: Vec2,
    density: f32,
) -> HashMap<String, Rect> {
    let largest = states.iter().fold(Vec2::ZERO, |size, id| {
        let node = &layout.nodes[*id];
        size.max(vec2(node.width, node.height))
    });
    let step_x = (largest.dot(across) + 330.0 * density).max(480.0 * density);
    let step_y = (largest.dot(forward.abs()) + 300.0 * density).max(360.0 * density);
    let mut rects = HashMap::new();
    let initial = diagram
        .graph
        .edges
        .iter()
        .find(|edge| edge.from.starts_with("__start_"))
        .map(|edge| edge.to.as_str());
    let mut ordered = states.to_vec();
    if let Some(first) = initial.and_then(|id| ordered.iter().position(|state| *state == id)) {
        ordered.swap(0, first);
    }
    for (index, id) in ordered.iter().enumerate() {
        let node = &layout.nodes[*id];
        let center = if ordered.len() == 3 {
            match index {
                0 => Vec2::ZERO,
                1 => -across * (step_x / 2.0) + forward * step_y,
                _ => across * (step_x / 2.0) + forward * step_y,
            }
        } else if ordered.len() == 2 {
            forward * step_y * index as f32
        } else {
            let angle = std::f32::consts::TAU * index as f32 / ordered.len() as f32;
            let radius = (ordered.len() as f32 / 5.0).max(0.85);
            across * (angle.sin() * step_x * radius)
                + forward * ((1.0 - angle.cos()) * step_y * radius)
        };
        rects.insert(
            (*id).to_owned(),
            Rect::from_center_size(center.to_pos2(), vec2(node.width, node.height)),
        );
    }
    let bounds = rects
        .values()
        .fold(Rect::NOTHING, |bounds, rect| bounds.union(*rect));
    let middle = bounds.center();
    for (id, node) in &layout.nodes {
        if !special_state(id) {
            continue;
        }
        let start = id.starts_with("__start_");
        let direction = if start { -forward } else { forward };
        let mut center = layout
            .edges
            .iter()
            .find_map(|edge| {
                if start && edge.from == *id {
                    rects.get(&edge.to)
                } else if !start && edge.to == *id {
                    rects.get(&edge.from)
                } else {
                    None
                }
            })
            .map_or(middle, |rect| rect.center());
        let extent = if start {
            bounds
                .min
                .to_vec2()
                .dot(forward)
                .min(bounds.max.to_vec2().dot(forward))
        } else {
            bounds
                .min
                .to_vec2()
                .dot(forward)
                .max(bounds.max.to_vec2().dot(forward))
        };
        center += forward * (extent - center.to_vec2().dot(forward)) + direction * (96.0 * density);
        let size = vec2(node.width, node.height);
        rects.insert(id.clone(), Rect::from_center_size(center, size));
    }
    rects
}

fn loop_route(from: Rect, middle: Pos2, across: Vec2, lane: usize, density: f32) -> Vec<Pos2> {
    let outward = (from.center() - middle).dot(across);
    let side = if outward < -1.0 { -across } else { across };
    let perpendicular = side.rot90();
    let size = from.size();
    let center = from.center() + side * (size.dot(side.abs()) / 2.0);
    let width = size.dot(perpendicular.abs()) / 2.0;
    let start = center - perpendicular * width * 0.55;
    let end = center + perpendicular * width * 0.55;
    let offset = side * ((102.0 + lane as f32 * 90.0) * density);
    cubic(
        start,
        start + offset - perpendicular * 60.0,
        end + offset + perpendicular * 60.0,
        end,
    )
}

fn fit_layout(layout: &mut Layout, rects: &HashMap<String, Rect>) -> Vec2 {
    let mut bounds = rects
        .values()
        .fold(Rect::NOTHING, |bounds, rect| bounds.union(*rect));
    for edge in &layout.edges {
        for &(x, y) in &edge.points {
            bounds.extend_with(pos2(x, y));
        }
        if let Some(rect) = label_rect(edge) {
            bounds = bounds.union(rect);
        }
    }
    for subgraph in &layout.subgraphs {
        bounds = bounds.union(Rect::from_min_size(
            pos2(subgraph.x, subgraph.y),
            vec2(subgraph.width, subgraph.height),
        ));
    }
    if let DiagramData::Graph { state_notes } = &layout.diagram {
        for note in state_notes {
            bounds = bounds.union(Rect::from_min_size(
                pos2(note.x, note.y),
                vec2(note.width, note.height),
            ));
        }
    }
    let bounds = bounds.expand(26.0);
    let offset = bounds.min.to_vec2();
    for (id, node) in &mut layout.nodes {
        let rect = rects[id];
        node.x = rect.min.x - offset.x;
        node.y = rect.min.y - offset.y;
    }
    for edge in &mut layout.edges {
        for (x, y) in &mut edge.points {
            *x -= offset.x;
            *y -= offset.y;
        }
        for (x, y) in [
            &mut edge.label_anchor,
            &mut edge.start_label_anchor,
            &mut edge.end_label_anchor,
        ]
        .into_iter()
        .flatten()
        {
            *x -= offset.x;
            *y -= offset.y;
        }
    }
    for subgraph in &mut layout.subgraphs {
        subgraph.x -= offset.x;
        subgraph.y -= offset.y;
    }
    if let DiagramData::Graph { state_notes } = &mut layout.diagram {
        for note in state_notes {
            note.x -= offset.x;
            note.y -= offset.y;
        }
    }
    layout.width = bounds.width();
    layout.height = bounds.height();
    offset
}

pub fn label_size(width: f32, height: f32) -> Vec2 {
    vec2(width * 0.85 + 14.0, height * 0.85 + 10.0)
}

fn label_rect(edge: &mermaid_rs_renderer::layout::EdgeLayout) -> Option<Rect> {
    let label = edge.label.as_ref()?;
    let (x, y) = edge.label_anchor?;
    Some(Rect::from_center_size(
        pos2(x, y),
        label_size(label.width, label.height),
    ))
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.min(to).to_owned(), from.max(to).to_owned())
}

fn boundary(rect: Rect, direction: Vec2, shape: NodeShape) -> Pos2 {
    let direction = direction.normalized();
    if direction == Vec2::ZERO {
        return rect.center();
    }
    if matches!(shape, NodeShape::Circle | NodeShape::DoubleCircle) {
        return rect.center() + direction * (rect.width() / 2.0);
    }
    rect.intersects_ray_from_center(direction)
}

pub fn project_label(path: &[Pos2], target: Pos2) -> Option<StateLabelPosition> {
    let total: f32 = segments(path).map(|(_, _, length)| length).sum();
    let mut along = 0.0;
    let mut nearest = f32::INFINITY;
    let mut position = None;
    for (start, tangent, length) in segments(path) {
        let distance = (target - start).dot(tangent).clamp(0.0, length);
        let offset = target - (start + tangent * distance);
        if offset.length_sq() < nearest {
            nearest = offset.length_sq();
            position = Some(StateLabelPosition {
                fraction: ((along + distance) / total).clamp(0.0, 1.0),
                normal: offset
                    .dot(tangent.rot90())
                    .clamp(-MAX_STATE_LABEL_OFFSET, MAX_STATE_LABEL_OFFSET),
            });
        }
        along += length;
    }
    position
}

pub fn label_anchor(path: &[Pos2], position: StateLabelPosition) -> Option<Pos2> {
    let total: f32 = segments(path).map(|(_, _, length)| length).sum();
    let mut remaining = total * position.fraction;
    let mut anchor = None;
    for (start, tangent, length) in segments(path) {
        anchor = Some(start + tangent * remaining.min(length) + tangent.rot90() * position.normal);
        if remaining <= length {
            break;
        }
        remaining -= length;
    }
    anchor
}

fn segments(path: &[Pos2]) -> impl Iterator<Item = (Pos2, Vec2, f32)> + '_ {
    path.windows(2).filter_map(|pair| {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        (length > f32::EPSILON).then(|| (pair[0], delta / length, length))
    })
}

fn place_label(path: &[Pos2], size: Vec2, nodes: &[Rect], labels: &[Rect]) -> Pos2 {
    let middle = path.len() / 2;
    let normal = (path[middle + 1] - path[middle - 1]).normalized().rot90();
    for offset in [
        0.0, 15.0, -15.0, 32.0, -32.0, 55.0, -55.0, 80.0, -80.0, 115.0, -115.0,
    ] {
        for index in [middle, middle - 4, middle + 4, middle - 7, middle + 7] {
            let point = path[index] + normal * offset;
            let rect = Rect::from_center_size(point, size);
            if nodes
                .iter()
                .chain(labels)
                .all(|other| !other.intersects(rect))
            {
                return point;
            }
        }
    }
    path[middle]
}

fn cubic(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> Vec<Pos2> {
    (0..=24)
        .map(|index| {
            let t = index as f32 / 24.0;
            let ab = a.lerp(b, t);
            let bc = b.lerp(c, t);
            let cd = c.lerp(d, t);
            ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
        })
        .collect()
}
