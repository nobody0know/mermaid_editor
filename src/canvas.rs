use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use mermaid_rs_renderer::ir::NodeStyle;

use crate::flow::{Direction, Edge, EdgeKind, Flowchart, Shape, dash_pattern};
use crate::settings::{Palette, Routing, Settings};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Node(usize),
    Edge(usize),
}

pub enum Action {
    Select(Option<Selection>),
    Move(usize, Pos2),
    Add(Pos2),
    AddConnected { node: usize, incoming: bool },
    ConnectFrom(usize),
    DeleteNode(usize),
}

#[derive(Clone, Copy)]
enum Drag {
    Node(usize, Vec2),
    Pan { start: Pos2, initial: Vec2 },
}

pub struct Canvas {
    pub zoom: f32,
    pan: Vec2,
    pub fit: bool,
    first_frame: bool,
    drag: Option<Drag>,
    menu_node: Option<usize>,
    reveal_node: Option<usize>,
    geometry: Option<CanvasGeometry>,
}

struct CanvasGeometry {
    direction: Direction,
    density: f32,
    routing: Routing,
    nodes: Vec<(Rect, Shape, bool)>,
    edges: Vec<Edge>,
    paths: Vec<Vec<Pos2>>,
    labels: Vec<Pos2>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit: true,
            first_frame: true,
            drag: None,
            menu_node: None,
            reveal_node: None,
            geometry: None,
        }
    }
}

impl Canvas {
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub fn reveal(&mut self, node: usize) {
        self.reveal_node = Some(node);
    }

    pub fn menu_open(&self) -> bool {
        self.menu_node.is_some()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        graph: &Flowchart,
        selected: Option<Selection>,
        connecting: Option<usize>,
        settings: Settings,
    ) -> Option<Action> {
        let palette = settings.style.palette();
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        let center = rect.center();
        if self.fit {
            self.frame_graph(rect, graph, settings.routing);
            self.fit = false;
        }
        if let Some(index) = self.reveal_node.take()
            && let Some(node) = graph.nodes.get(index)
        {
            let on_screen = center + self.pan + node.position.to_vec2() * self.zoom;
            let visible = rect.shrink2(
                (node.size() * (self.zoom / 2.0) + Vec2::splat(24.0)).min(rect.size() / 2.0),
            );
            self.pan += on_screen.clamp(visible.min, visible.max) - on_screen;
        }
        let pointer = ui.input(|input| input.pointer.interact_pos());
        if response.hovered()
            && self.drag.is_none()
            && let Some(pointer) = pointer
        {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let next = (self.zoom * (scroll * 0.003).exp()).clamp(0.025, 2.5);
                self.pan = pointer - center - (pointer - center - self.pan) * (next / self.zoom);
                self.zoom = next;
            }
        }

        let world = |position: Pos2, pan: Vec2| ((position - center - pan) / self.zoom).to_pos2();
        let primary_drag = response.drag_started_by(PointerButton::Primary);
        if (primary_drag || response.drag_started_by(PointerButton::Middle))
            && let Some(start) = ui.input(|input| input.pointer.press_origin())
        {
            let origin = world(start, self.pan);
            let pan_drag = Drag::Pan {
                start,
                initial: self.pan,
            };
            self.drag = Some(if primary_drag && connecting.is_none() {
                node_at(graph, origin).map_or(pan_drag, |i| {
                    Drag::Node(i, origin - graph.nodes[i].position)
                })
            } else {
                pan_drag
            });
        }
        if let (Some(Drag::Pan { start, initial }), Some(pointer)) = (self.drag, pointer) {
            self.pan = initial + (pointer - start);
        }
        let to_screen = |position: Pos2| center + self.pan + position.to_vec2() * self.zoom;
        let mut action = None;
        let mut positions: Vec<_> = graph.nodes.iter().map(|node| node.position).collect();
        if let (Some(Drag::Node(index, offset)), Some(pointer)) = (self.drag, pointer) {
            let position = world(pointer, self.pan) - offset;
            positions[index] = position.clamp(pos2(-1e6, -1e6), pos2(1e6, 1e6));
            if response.drag_stopped() {
                action = Some(Action::Move(index, positions[index]));
            }
        }
        if response.drag_stopped() {
            self.drag = None;
        }

        let world_nodes: Vec<_> = graph
            .nodes
            .iter()
            .zip(positions)
            .map(|(node, position)| Rect::from_center_size(position, node.size()))
            .collect();
        let nodes: Vec<_> = world_nodes
            .iter()
            .map(|bounds| {
                Rect::from_center_size(to_screen(bounds.center()), bounds.size() * self.zoom)
            })
            .collect();
        let node_key: Vec<_> = graph
            .nodes
            .iter()
            .zip(&world_nodes)
            .map(|(node, &bounds)| (bounds, node.shape, node.pinned))
            .collect();
        if self.geometry.as_ref().is_none_or(|geometry| {
            geometry.direction != graph.direction
                || geometry.density != graph.density()
                || geometry.routing != settings.routing
                || geometry.nodes != node_key
                || geometry.edges != graph.edges
        }) {
            let paths = paths(graph, &world_nodes, 1.0, settings.routing);
            let labels = label_positions(graph, &world_nodes, &paths, 1.0);
            self.geometry = Some(CanvasGeometry {
                direction: graph.direction,
                density: graph.density(),
                routing: settings.routing,
                nodes: node_key,
                edges: graph.edges.clone(),
                paths,
                labels,
            });
        }
        let geometry = self.geometry.as_ref().unwrap();
        let edges: Vec<Vec<_>> = geometry
            .paths
            .iter()
            .map(|path| path.iter().map(|&point| to_screen(point)).collect())
            .collect();
        let label_positions: Vec<_> = geometry
            .labels
            .iter()
            .map(|&point| to_screen(point))
            .collect();
        let node_at = |pos| nodes.iter().rposition(|bounds| bounds.contains(pos));
        let hovered_node = response.hover_pos().and_then(node_at);
        let hit_edge = |pos: Pos2| {
            edges.iter().enumerate().rev().find_map(|(i, points)| {
                let label = Rect::from_center_size(
                    label_positions[i],
                    label_size(&graph.edges[i].label, self.zoom),
                );
                let hit =
                    (!graph.edges[i].label.is_empty() && self.zoom >= 0.26 && label.contains(pos))
                        || points
                            .windows(2)
                            .any(|pair| distance_to_segment(pos, pair[0], pair[1]) < 7.0);
                hit.then_some(Selection::Edge(i))
            })
        };
        if response.clicked()
            && !response.context_menu_opened()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let node = node_at(pos);
            if response.double_clicked()
                && node.is_none()
                && hit_edge(pos).is_none()
                && connecting.is_none()
            {
                action = Some(Action::Add(world(pos, self.pan)));
            } else {
                action = Some(Action::Select(
                    node.map(Selection::Node).or_else(|| hit_edge(pos)),
                ));
            }
        }
        let popup = egui::Popup::context_menu(&response);
        if response.secondary_clicked() {
            self.menu_node = response.interact_pointer_pos().and_then(node_at);
        }
        if let Some(node) = self.menu_node.filter(|&node| node < graph.nodes.len()) {
            if let Some(menu) = popup.show(|ui| node_menu(ui, node, settings)) {
                action = menu.inner.or(action);
            }
            if !response.context_menu_opened() {
                self.menu_node = None;
            }
        } else if response.context_menu_opened() {
            egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&response));
        }
        if response.hovered() || self.drag.is_some() {
            let cursor = if connecting.is_some() {
                CursorIcon::Crosshair
            } else if self.drag.is_some() {
                CursorIcon::Grabbing
            } else if hovered_node.is_some() {
                CursorIcon::Grab
            } else {
                CursorIcon::Default
            };
            ui.ctx().set_cursor_icon(cursor);
        }

        draw_grid(&painter, rect, center + self.pan, self.zoom, palette);
        for (i, (edge, points)) in graph.edges.iter().zip(&edges).enumerate() {
            let color = if selected == Some(Selection::Edge(i)) {
                palette.accent
            } else {
                palette.edge
            };
            let width = if matches!(edge.kind, EdgeKind::Thick | EdgeKind::ThickLine) {
                3.4
            } else {
                1.7
            };
            let stroke = Stroke::new(width * self.zoom.clamp(0.65, 1.6), color);
            if matches!(edge.kind, EdgeKind::Dotted | EdgeKind::DottedLine) {
                painter.extend(egui::epaint::Shape::dashed_line(
                    points,
                    stroke,
                    5.0 * self.zoom,
                    4.0 * self.zoom,
                ));
            } else {
                painter.add(egui::Shape::line(points.clone(), stroke));
            }
            if edge.kind.has_arrowhead() {
                arrow(
                    &painter,
                    points[points.len() - 1],
                    points[points.len() - 2],
                    color,
                    self.zoom,
                );
            }
            if edge.kind == EdgeKind::Both {
                arrow(&painter, points[0], points[1], color, self.zoom);
            }
        }
        // Paint labels above all edges so a later route cannot cross over the text.
        for (i, edge) in graph.edges.iter().enumerate() {
            if !edge.label.is_empty() && self.zoom >= 0.26 {
                let label = painter.layout(
                    edge.label.clone(),
                    FontId::proportional(12.0 * self.zoom),
                    palette.text,
                    164.0 * self.zoom,
                );
                let bounds = Rect::from_center_size(label_positions[i], label.size());
                painter.rect_filled(
                    bounds.expand2(vec2(6.0, 2.0) * self.zoom),
                    5_u8,
                    palette.edge_label,
                );
                painter.galley(bounds.min, label, palette.text);
            }
        }
        if let (Some(from), Some(pointer)) = (connecting, response.hover_pos()) {
            painter.line_segment(
                [nodes[from].center(), pointer],
                Stroke::new(1.5, palette.accent),
            );
        }
        for (i, (node, &bounds)) in graph.nodes.iter().zip(&nodes).enumerate() {
            let active = selected == Some(Selection::Node(i))
                || connecting == Some(i)
                || self.menu_node == Some(i)
                || matches!(self.drag, Some(Drag::Node(index, _)) if index == i);
            let style = graph.node_style(node);
            let highlight = if active {
                NodeHighlight::Active
            } else if hovered_node == Some(i) {
                NodeHighlight::Hovered
            } else {
                NodeHighlight::None
            };
            draw_node(
                &painter, bounds, node.shape, highlight, style, self.zoom, palette,
            );
            if self.zoom >= 0.22 {
                let color = style_color(
                    style.and_then(|style| style.text_color.as_deref()),
                    palette.text,
                );
                let label = painter.layout(
                    node.label.clone(),
                    FontId::proportional(14.0 * self.zoom),
                    color,
                    bounds.width() * node.label_width_fraction(),
                );
                let label_rect = Rect::from_center_size(bounds.center(), label.size());
                let clip = bounds.shrink(6.0 * self.zoom).intersect(rect);
                painter
                    .with_clip_rect(clip)
                    .galley(label_rect.min, label, color);
            }
        }
        if graph.nodes.is_empty() {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                settings.language.text("Double-click to add a node"),
                FontId::proportional(17.0),
                palette.text,
            );
        }
        action
    }

    fn frame_graph(&mut self, rect: Rect, graph: &Flowchart, routing: Routing) {
        let first_frame = std::mem::take(&mut self.first_frame);
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .map(|node| Rect::from_center_size(node.position, node.size()))
            .collect();
        if !nodes.is_empty() {
            let mut bounds = nodes
                .iter()
                .fold(Rect::NOTHING, |total, node| total.union(*node));
            let routes = paths(graph, &nodes, 1.0, routing);
            for &point in routes.iter().flatten() {
                bounds.extend_with(point);
            }
            let anchors = label_positions(graph, &nodes, &routes, 1.0);
            for (edge, anchor) in graph.edges.iter().zip(anchors) {
                if !edge.label.is_empty() {
                    bounds =
                        bounds.union(Rect::from_center_size(anchor, label_size(&edge.label, 1.0)));
                }
            }
            let available = (rect.size() - vec2(120.0, 120.0)).max(vec2(1.0, 1.0));
            self.zoom = (available.x / bounds.width())
                .min(available.y / bounds.height())
                .clamp(0.025, 1.0);
            self.pan = -bounds.center().to_vec2() * self.zoom;
            if first_frame && graph.nodes.len() >= 12 && self.zoom < 0.26 {
                self.zoom = 0.62;
                let forward = graph.direction.forward();
                let entry = nodes
                    .iter()
                    .min_by(|a, b| {
                        a.center()
                            .to_vec2()
                            .dot(forward)
                            .total_cmp(&b.center().to_vec2().dot(forward))
                    })
                    .unwrap();
                let extent = entry.size().dot(forward.abs()) * self.zoom / 2.0;
                let inset = (rect.size().dot(forward.abs()) / 2.0 - extent - 38.0).max(0.0);
                self.pan = -entry.center().to_vec2() * self.zoom - forward * inset;
            }
        } else {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }
}

fn node_menu(ui: &mut egui::Ui, node: usize, settings: Settings) -> Option<Action> {
    for (label, action) in [
        (
            "Add next node",
            Action::AddConnected {
                node,
                incoming: false,
            },
        ),
        (
            "Add previous node",
            Action::AddConnected {
                node,
                incoming: true,
            },
        ),
        ("Connect to existing node…", Action::ConnectFrom(node)),
    ] {
        if ui.button(settings.language.text(label)).clicked() {
            ui.close();
            return Some(action);
        }
    }
    ui.separator();
    if ui.button(settings.language.text("Delete node")).clicked() {
        ui.close();
        return Some(Action::DeleteNode(node));
    }
    None
}

fn node_at(graph: &Flowchart, pos: Pos2) -> Option<usize> {
    graph
        .nodes
        .iter()
        .rposition(|node| Rect::from_center_size(node.position, node.size()).contains(pos))
}

fn draw_grid(painter: &Painter, rect: Rect, origin: Pos2, zoom: f32, palette: Palette) {
    painter.rect_filled(rect, CornerRadius::ZERO, palette.canvas);
    let step = (24.0 * zoom).max(16.0);
    let left = rect.left() + (origin.x - rect.left()).rem_euclid(step);
    let top = rect.top() + (origin.y - rect.top()).rem_euclid(step);
    let mut x = left;
    while x < rect.right() {
        let mut y = top;
        while y < rect.bottom() {
            painter.circle_filled(pos2(x, y), 0.95, palette.grid);
            y += step;
        }
        x += step;
    }
}

pub fn paths(graph: &Flowchart, nodes: &[Rect], zoom: f32, routing: Routing) -> Vec<Vec<Pos2>> {
    let mut counts = HashMap::new();
    let mut incident = vec![Vec::new(); nodes.len()];
    for (index, edge) in graph.edges.iter().enumerate() {
        *counts
            .entry((edge.from.min(edge.to), edge.from.max(edge.to)))
            .or_insert(0) += 1;
        if edge.from != edge.to {
            incident[edge.from].push((index, edge.to));
            incident[edge.to].push((index, edge.from));
        }
    }
    let mut slots = HashMap::new();
    let mut order: Vec<_> = (0..graph.edges.len()).collect();
    // Place short links first so a long branch can choose a less crowded route.
    order.sort_by(|&a, &b| {
        let distance = |index: usize| {
            let edge = &graph.edges[index];
            nodes[edge.from]
                .center()
                .distance_sq(nodes[edge.to].center())
        };
        distance(a).total_cmp(&distance(b))
    });
    let lanes: Vec<_> = order
        .into_iter()
        .map(|index| {
            let edge = &graph.edges[index];
            let key = (edge.from.min(edge.to), edge.from.max(edge.to));
            let slot = slots.entry(key).or_insert(0);
            let lane = *slot as f32;
            *slot += 1;
            (index, lane, counts[&key])
        })
        .collect();
    let router = FlowRouter {
        graph,
        nodes,
        incident: &incident,
        zoom,
        routing,
    };
    let mut paths = vec![Vec::new(); graph.edges.len()];
    let mut occupied = Vec::new();
    occupied.resize_with(graph.edges.len(), || None);
    for &(index, lane, parallels) in &lanes {
        let edge = &graph.edges[index];
        let obstacles = router.obstacles(edge);
        let path = router.route(index, lane, parallels, &obstacles, &occupied);
        occupied[index] = Some(RouteGeometry::new(&path));
        paths[index] = path;
    }
    // Early routes could not see later links. Give intersecting routes one more attempt,
    // longest first, keeping changes only when they remove a crossing without adding clutter.
    for &(index, lane, parallels) in lanes.iter().rev() {
        let edge = &graph.edges[index];
        if edge.from == edge.to {
            continue;
        }
        let mut geometry = occupied[index].take().unwrap();
        let (crossings, overlap) = route_interference(&geometry, &occupied, zoom);
        if crossings > 0 {
            let obstacles = router.obstacles(edge);
            let path = router.route(index, lane, parallels, &obstacles, &occupied);
            let candidate = RouteGeometry::new(&path);
            let (new_crossings, new_overlap) = route_interference(&candidate, &occupied, zoom);
            if new_crossings < crossings
                && new_overlap <= overlap + 6.0 * zoom
                && node_hits(&candidate, &obstacles, zoom) <= node_hits(&geometry, &obstacles, zoom)
            {
                paths[index] = path;
                geometry = candidate;
            }
        }
        occupied[index] = Some(geometry);
    }
    paths
}

struct FlowRouter<'a> {
    graph: &'a Flowchart,
    nodes: &'a [Rect],
    incident: &'a [Vec<(usize, usize)>],
    zoom: f32,
    routing: Routing,
}

struct RouteChoice {
    points: Vec<Pos2>,
    score: RouteScore,
    polyline: bool,
    penalty: f32,
}

impl FlowRouter<'_> {
    fn obstacles(&self, edge: &Edge) -> Vec<Rect> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != edge.from && *i != edge.to)
            .map(|(_, &rect)| rect)
            .collect()
    }

    fn route(
        &self,
        index: usize,
        lane: f32,
        parallels: usize,
        obstacles: &[Rect],
        occupied: &[Option<RouteGeometry>],
    ) -> Vec<Pos2> {
        let Self {
            graph,
            nodes,
            incident,
            zoom,
            routing,
        } = *self;
        let forward = graph.direction.forward();
        let spacing = zoom * graph.density();
        let edge = &graph.edges[index];
        let from = nodes[edge.from];
        let to = nodes[edge.to];
        let delta = to.center() - from.center();
        if edge.from == edge.to {
            let start = from.center_top();
            let end = from.right_center();
            let top = start - vec2(0.0, (80.0 + lane * 34.0) * spacing);
            let right = end + vec2((95.0 + lane * 34.0) * spacing, 0.0);
            return if routing == Routing::Orthogonal {
                vec![start, top, pos2(right.x, top.y), right, end]
            } else {
                cubic(start, top, right, end)
            };
        }
        if delta == Vec2::ZERO {
            return vec![from.right_center(), to.right_center()];
        }

        let depth = delta.dot(forward);
        let rank_gap = depth.abs() - (from.size() + to.size()).dot(forward.abs()) / 2.0;
        let axis = if rank_gap >= 4.0 * zoom {
            forward.abs()
        } else if delta.x.abs() > delta.y.abs() * 1.15 {
            Vec2::X
        } else {
            Vec2::Y
        };
        let tangent = axis * delta.dot(axis).signum();
        let across = tangent.rot90();
        let backwards = depth < -32.0 * zoom;
        let prefer_return_lane = backwards && routing == Routing::Orthogonal;
        let waypoints = graph.waypoints(edge.from, edge.to);
        let cross_rank = backwards || !waypoints.is_empty() || rank_gap > 150.0 * spacing;
        let port =
            |node: usize, side| spread_port(graph, nodes, &incident[node], index, node, side, zoom);
        let start = port(edge.from, tangent);
        let end = port(edge.to, -tangent);
        let bend = ((end - start).dot(tangent).abs() * 0.45).max(14.0 * spacing);
        let normal = across * if edge.from <= edge.to { 1.0 } else { -1.0 };
        let spread = normal * ((lane - (parallels - 1) as f32 / 2.0) * 46.0 * spacing);
        let points = match routing {
            Routing::Smooth => cubic(
                start,
                start + tangent * bend + spread,
                end - tangent * bend + spread,
                end,
            ),
            Routing::Direct => vec![start, end],
            Routing::Orthogonal => [start]
                .into_iter()
                .chain(orthogonal_elbow(start, end, tangent, 0.5))
                .collect(),
        };
        let score = |path: &[Pos2]| route_score(path, obstacles, occupied, zoom);
        let mut best = RouteChoice {
            score: score(&points),
            points,
            polyline: false,
            penalty: if prefer_return_lane {
                delta.length()
            } else {
                0.0
            },
        };
        let consider = |best: &mut RouteChoice, points: Vec<Pos2>, polyline: bool| {
            let score = score(&points);
            let penalty = if polyline && routing != Routing::Orthogonal {
                8.0 * zoom * points.len().saturating_sub(2) as f32
            } else {
                0.0
            };
            if score.key(cross_rank, zoom, penalty) < best.score.key(cross_rank, zoom, best.penalty)
            {
                *best = RouteChoice {
                    points,
                    score,
                    polyline,
                    penalty,
                };
            }
        };

        if routing != Routing::Orthogonal && best.score.needs_detour(zoom) {
            let side = across * delta.dot(across).signum();
            for (exit, entrance) in [
                (tangent, -tangent),
                (tangent, -side),
                (side, -tangent),
                (side, -side),
                (across, across),
                (-across, -across),
            ] {
                if exit == Vec2::ZERO || entrance == Vec2::ZERO {
                    continue;
                }
                let a = port(edge.from, exit);
                let d = port(edge.to, entrance);
                let shift = d - a;
                if routing == Routing::Direct {
                    if shift.dot(exit) > 0.0 && shift.dot(entrance) < 0.0 {
                        consider(&mut best, vec![a, d], false);
                    }
                } else {
                    let handle = |direction: Vec2| {
                        (shift.dot(direction).abs() * 0.5)
                            .max((shift.length() * 0.18).clamp(12.0 * spacing, 140.0 * spacing))
                    };
                    for scale in [1.0, 1.55, 2.25] {
                        consider(
                            &mut best,
                            cubic(
                                a,
                                a + exit * (handle(exit) * scale) + spread,
                                d + entrance * (handle(entrance) * scale) + spread,
                                d,
                            ),
                            false,
                        );
                    }
                }
            }
        }
        let primary = if cross_rank { forward } else { tangent };
        let sides = [primary.rot90(), -primary.rot90()];
        let outside = |start, end, side| {
            let nodes_only = outside_extent(nodes.iter().copied(), start, end, side);
            let with_edges = outside_extent(
                occupied.iter().flatten().map(|route| route.bounds),
                start,
                end,
                side,
            );
            [nodes_only, nodes_only.max(with_edges)]
        };
        if routing == Routing::Smooth && best.score.needs_detour(zoom) {
            // Try a single arc before introducing any extra turns. A second extent lets
            // the arc run outside other links that already occupy the edge of the diagram.
            for side in sides {
                let start = port(edge.from, side);
                let end = port(edge.to, side);
                let [nodes_only, with_edges] = outside(start, end, side);
                for (extent, margin) in [
                    (nodes_only, 32.0),
                    (nodes_only, 100.0),
                    (nodes_only, 200.0),
                    (nodes_only, 380.0),
                    (with_edges, 52.0),
                    (with_edges, 130.0),
                ] {
                    let outer = extent + (margin + lane * 24.0) * spacing;
                    let control =
                        |point: Pos2| point + side * ((outer - point.to_vec2().dot(side)) * 1.5);
                    consider(
                        &mut best,
                        cubic(start, control(start), control(end), end),
                        false,
                    );
                }
            }
        }
        if !best.score.needs_detour(zoom) && !prefer_return_lane {
            return best.points;
        }

        let from_world = graph.nodes[edge.from].position;
        let to_world = graph.nodes[edge.to].position;
        if !waypoints.is_empty()
            && ((to_world - from_world) * zoom - delta).length() < 0.1
            && !graph.nodes[edge.from].pinned
            && !graph.nodes[edge.to].pinned
        {
            let points: Vec<_> = std::iter::once(start)
                .chain(
                    waypoints
                        .iter()
                        .map(|&point| from.center() + (point - from_world) * zoom),
                )
                .chain([end])
                .collect();
            let mut candidate = vec![start];
            for pair in points.windows(2) {
                candidate.extend(orthogonal_elbow(pair[0], pair[1], tangent, 0.5));
            }
            consider(&mut best, candidate, true);
        }
        if !backwards && rank_gap >= 20.0 * zoom {
            for split in [0.28, 0.44, 0.58, 0.72] {
                let mut candidate = vec![start];
                candidate.extend(orthogonal_elbow(start, end, tangent, split));
                consider(&mut best, candidate, true);
            }
        }
        if best.score.needs_detour(zoom) || prefer_return_lane {
            for side in sides.into_iter().chain([primary, -primary]) {
                if backwards && side.dot(forward).abs() > 0.5 {
                    continue;
                }
                let start = port(edge.from, side);
                let end = port(edge.to, side);
                let cross = side.rot90();
                if (end - start).dot(cross).abs() < zoom {
                    continue;
                }
                let [nodes_only, with_edges] = outside(start, end, side);
                for (extent, margin) in [
                    (nodes_only, 26.0),
                    (nodes_only, 50.0),
                    (nodes_only, 74.0),
                    (nodes_only, 98.0),
                    (with_edges, 38.0),
                    (with_edges, 86.0),
                ] {
                    let outer = extent + (margin + lane * 24.0) * spacing;
                    let out = |point| point_on_lane(point, side, outer);
                    consider(&mut best, vec![start, out(start), out(end), end], true);
                }
            }
        }
        if best.score.blocked > 0 || best.score.crossings > 0 || best.score.overlap > 20.0 * zoom {
            // A direct side exit may be blocked by a same-rank neighbor or link.
            // Try leaving from a rank gap, then use either peripheral lane.
            for exit in [forward, -forward] {
                for entrance in [forward, -forward] {
                    let start = port(edge.from, exit);
                    let end = port(edge.to, entrance);
                    for margin in [18.0, 32.0, 46.0, 60.0] {
                        let leave = start + exit * (margin * spacing);
                        let join = end + entrance * (margin * spacing);
                        for side in [forward.rot90(), -forward.rot90()] {
                            let [nodes_only, with_edges] = outside(leave, join, side);
                            let extents = [
                                Some(nodes_only),
                                (with_edges > nodes_only).then_some(with_edges),
                            ];
                            for extent in extents.into_iter().flatten() {
                                let outer = extent + (30.0 + lane * 24.0) * spacing;
                                let out = |point| point_on_lane(point, side, outer);
                                consider(
                                    &mut best,
                                    vec![start, leave, out(leave), out(join), join, end],
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
        if routing == Routing::Smooth && best.polyline {
            smooth_fallback(&best.points, obstacles, occupied, zoom)
        } else {
            best.points
        }
    }
}

fn outside_extent(bounds: impl Iterator<Item = Rect>, start: Pos2, end: Pos2, side: Vec2) -> f32 {
    let axis = side.rot90();
    let first = start.to_vec2().dot(axis);
    let last = end.to_vec2().dot(axis);
    bounds
        .filter_map(|rect| {
            let center = rect.center().to_vec2();
            let half = rect.size() / 2.0;
            let along = center.dot(axis);
            let radius = half.dot(axis.abs());
            (along + radius >= first.min(last) && along - radius <= first.max(last))
                .then_some(center.dot(side) + half.dot(side.abs()))
        })
        .fold(
            start.to_vec2().dot(side).max(end.to_vec2().dot(side)),
            f32::max,
        )
}

fn smooth_fallback(
    path: &[Pos2],
    obstacles: &[Rect],
    occupied: &[Option<RouteGeometry>],
    zoom: f32,
) -> Vec<Pos2> {
    let score = |points: &[Pos2]| route_score(points, obstacles, occupied, zoom);
    let original = score(path);
    let preserves_clearance = |candidate: RouteScore| {
        candidate.blocked <= original.blocked
            && candidate.crossings <= original.crossings
            && candidate.overlap <= original.overlap + 6.0 * zoom
    };
    let mut simplified = vec![path[0]];
    let mut start = 0;
    while start + 1 < path.len() {
        let mut end = path.len() - 1;
        while end > start + 1 {
            let shortcut = score(&[path[start], path[end]]);
            let current = score(&path[start..=end]);
            if shortcut.blocked == 0
                && shortcut.crossings <= current.crossings
                && shortcut.overlap <= current.overlap + 6.0 * zoom
            {
                break;
            }
            end -= 1;
        }
        simplified.push(path[end]);
        start = end;
    }
    let rounded = round_corners(&simplified, zoom);
    if preserves_clearance(score(&rounded)) {
        return rounded;
    }
    let rounded = round_corners(path, zoom);
    if preserves_clearance(score(&rounded)) {
        rounded
    } else {
        path.to_vec()
    }
}

fn round_corners(path: &[Pos2], zoom: f32) -> Vec<Pos2> {
    let mut route = vec![path[0]];
    for (i, triple) in path.windows(3).enumerate() {
        let [a, b, c] = [triple[0], triple[1], triple[2]];
        let incoming = b - a;
        let outgoing = c - b;
        let trim = (incoming.length().min(outgoing.length()) * 0.44).min(20.0 * zoom);
        if trim >= 1.0 * zoom && incoming.normalized().dot(outgoing.normalized()).abs() < 0.97 {
            let entry = b - incoming.normalized() * trim;
            let exit = b + outgoing.normalized() * trim;
            for step in 0..=6 {
                let t = step as f32 / 6.0;
                route.push(entry.lerp(b, t).lerp(b.lerp(exit, t), t));
            }
        } else {
            route.push(path[i + 1]);
        }
    }
    route.push(*path.last().unwrap());
    route
}

fn orthogonal_elbow(start: Pos2, end: Pos2, axis: Vec2, split: f32) -> [Pos2; 3] {
    let lane = start.to_vec2().dot(axis) + (end - start).dot(axis) * split;
    [
        point_on_lane(start, axis, lane),
        point_on_lane(end, axis, lane),
        end,
    ]
}

fn point_on_lane(point: Pos2, axis: Vec2, lane: f32) -> Pos2 {
    if axis.x == 0.0 {
        pos2(point.x, axis.y * lane)
    } else {
        pos2(axis.x * lane, point.y)
    }
}

fn spread_port(
    graph: &Flowchart,
    nodes: &[Rect],
    incident: &[(usize, usize)],
    index: usize,
    node: usize,
    side: Vec2,
    zoom: f32,
) -> Pos2 {
    let rect = nodes[node];
    let across = side.rot90();
    let normal_position = |other: usize| (nodes[other].center() - rect.center()).dot(across);
    let mut peers: Vec<_> = incident
        .iter()
        .copied()
        .filter(|&(i, other)| {
            i == index || (nodes[other].center() - rect.center()).dot(side) >= -2.0 * zoom
        })
        .collect();
    peers.sort_by(|&(a, left), &(b, right)| {
        normal_position(left)
            .total_cmp(&normal_position(right))
            .then(a.cmp(&b))
    });
    let position = peers.iter().position(|&(i, _)| i == index).unwrap_or(0);
    let center = (peers.len().saturating_sub(1)) as f32 * 0.5;
    let half_cross = rect.size().dot(across.abs()) / 2.0;
    let quarter = (half_cross * 0.62).min(44.0 * zoom);
    let spacing = (13.0 * zoom).min(quarter / center.max(1.0));
    let offset = (position as f32 - center) * spacing;
    let half = rect.size().dot(side.abs()) / 2.0;
    let distance = match graph.nodes[node].shape {
        Shape::Diamond => half * (1.0 - offset.abs() / half_cross),
        Shape::Circle => (half * half - offset * offset).max(0.0).sqrt(),
        Shape::Stadium if side.x != 0.0 => {
            half - half_cross + (half_cross * half_cross - offset * offset).max(0.0).sqrt()
        }
        _ => half,
    };
    rect.center() + side * distance + across * offset
}

#[derive(Clone, Copy)]
struct RouteSegment {
    start: Pos2,
    end: Pos2,
    bounds: Rect,
}

fn segments(path: &[Pos2]) -> impl Iterator<Item = RouteSegment> + '_ {
    path.windows(2)
        .filter(|pair| pair[0].distance_sq(pair[1]) > 0.0001)
        .map(|pair| RouteSegment {
            start: pair[0],
            end: pair[1],
            bounds: Rect::from_two_pos(pair[0], pair[1]),
        })
}

fn hits_node(segment: RouteSegment, bounds: Rect, clearance: f32) -> bool {
    let bounds = bounds.expand(clearance);
    let direction = (segment.end - segment.start).normalized();
    bounds.intersects(segment.bounds)
        && bounds.intersects_ray(segment.start, direction)
        && bounds.intersects_ray(segment.end, -direction)
}

struct RouteGeometry {
    bounds: Rect,
    endpoints: [Pos2; 2],
    segments: Vec<RouteSegment>,
}

impl RouteGeometry {
    fn new(points: &[Pos2]) -> Self {
        let mut bounds = Rect::NOTHING;
        for &point in points {
            bounds.extend_with(point);
        }
        Self {
            bounds,
            endpoints: [points[0], points[points.len() - 1]],
            segments: segments(points).collect(),
        }
    }
}

struct RouteScore {
    blocked: usize,
    crossings: usize,
    overlap: f32,
    distance: f32,
}

impl RouteScore {
    fn needs_detour(&self, zoom: f32) -> bool {
        self.blocked > 0 || self.crossings > 0 || self.overlap > 5.0 * zoom
    }

    fn key(&self, cross_rank: bool, zoom: f32, bend_penalty: f32) -> (usize, usize, f32) {
        // Cross-rank and return links can afford a longer path around the main flow.
        // Count long stretches of shared line as conflicts too.
        let conflicts = if cross_rank {
            self.crossings + (self.overlap / (40.0 * zoom)) as usize
        } else {
            0
        };
        let cost = self.distance + self.overlap * 2.5 + self.crossings as f32 * 85.0 * zoom;
        (self.blocked, conflicts, cost + bend_penalty)
    }
}

fn node_hits(route: &RouteGeometry, obstacles: &[Rect], zoom: f32) -> usize {
    let clearance = 3.0 * zoom;
    let bounds = route.bounds.expand(clearance);
    obstacles
        .iter()
        .filter(|&&rect| {
            bounds.intersects(rect)
                && route
                    .segments
                    .iter()
                    .any(|&segment| hits_node(segment, rect, clearance))
        })
        .count()
}

fn route_interference(
    route: &RouteGeometry,
    occupied: &[Option<RouteGeometry>],
    zoom: f32,
) -> (usize, f32) {
    let clearance = 2.5 * zoom;
    let bounds = route.bounds.expand(clearance);
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let near_endpoint = |route: &RouteGeometry, point: Pos2| {
        route
            .endpoints
            .iter()
            .any(|end| end.distance_sq(point) <= (6.0 * zoom).powi(2))
    };
    let mut overlap = 0.0;
    let mut crossings = 0;
    for other in occupied
        .iter()
        .flatten()
        .filter(|other| bounds.intersects(other.bounds))
    {
        let mut crossing_points: Vec<Pos2> = Vec::new();
        for segment in &route.segments {
            let close = segment.bounds.expand(clearance);
            if !close.intersects(other.bounds) {
                continue;
            }
            let displacement = segment.end - segment.start;
            let length = displacement.length();
            let direction = displacement / length;
            for line in other
                .segments
                .iter()
                .filter(|line| close.intersects(line.bounds))
            {
                let offset = line.start - segment.start;
                let other_delta = line.end - line.start;
                let determinant = cross(displacement, other_delta);
                if determinant.abs() > 0.0001 * zoom * zoom {
                    let a = cross(offset, other_delta) / determinant;
                    let b = cross(offset, displacement) / determinant;
                    let range = -0.00001..=1.00001;
                    if range.contains(&a) && range.contains(&b) {
                        let point = segment.start + displacement * a;
                        // Count a crossing at a corner or a sampled curve vertex once.
                        // Shared ports can meet without counting as a crossing.
                        if !(near_endpoint(route, point) && near_endpoint(other, point))
                            && !crossing_points
                                .iter()
                                .any(|previous| previous.distance_sq(point) < (0.5 * zoom).powi(2))
                        {
                            crossing_points.push(point);
                        }
                    }
                }
                if cross(direction, offset).abs() < clearance
                    && cross(direction, line.end - segment.start).abs() < clearance
                    && determinant.abs() <= 0.05 * length * other_delta.length()
                {
                    let a = offset.dot(direction);
                    let b = (line.end - segment.start).dot(direction);
                    overlap += (a.max(b).min(length) - a.min(b).max(0.0)).max(0.0);
                }
            }
        }
        crossings += crossing_points.len();
    }
    (crossings, overlap)
}

fn route_score(
    path: &[Pos2],
    obstacles: &[Rect],
    occupied: &[Option<RouteGeometry>],
    zoom: f32,
) -> RouteScore {
    let geometry = RouteGeometry::new(path);
    let (crossings, overlap) = route_interference(&geometry, occupied, zoom);
    RouteScore {
        blocked: node_hits(&geometry, obstacles, zoom),
        crossings,
        overlap,
        distance: geometry
            .segments
            .iter()
            .map(|s| s.start.distance(s.end))
            .sum(),
    }
}

pub fn edge_label_position(path: &[Pos2]) -> Pos2 {
    point_along(path, 0.5).0
}

fn point_along(path: &[Pos2], fraction: f32) -> (Pos2, Vec2) {
    let segments = path.windows(2);
    let mut remaining = segments
        .clone()
        .map(|pair| pair[0].distance(pair[1]))
        .sum::<f32>()
        * fraction;
    for pair in segments {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        if length > 0.0 && remaining <= length {
            return (
                pair[0].lerp(pair[1], remaining / length),
                delta.normalized().rot90(),
            );
        }
        remaining -= length;
    }
    (path[0], Vec2::X)
}

fn label_size(label: &str, zoom: f32) -> Vec2 {
    let mut width: f32 = 0.0;
    let mut height: f32 = 0.0;
    for line in label.lines() {
        let estimate: f32 = line
            .chars()
            .map(|ch| if ch.is_ascii() { 6.5 } else { 12.0 })
            .sum();
        width = width.max(estimate.min(164.0));
        height += (estimate / 164.0).ceil().max(1.0) * 15.0;
    }
    vec2(width + 12.0, height + 6.0) * zoom
}

pub fn label_positions(
    graph: &Flowchart,
    nodes: &[Rect],
    paths: &[Vec<Pos2>],
    zoom: f32,
) -> Vec<Pos2> {
    let segments: Vec<_> = paths
        .iter()
        .map(|path| segments(path).collect::<Vec<_>>())
        .collect();
    let mut labels: Vec<Rect> = Vec::new();
    graph
        .edges
        .iter()
        .zip(paths)
        .enumerate()
        .map(|(index, (edge, path))| {
            let midpoint = edge_label_position(path);
            if edge.label.is_empty() {
                return midpoint;
            }
            let size = label_size(&edge.label, zoom);
            let mut best = midpoint;
            let mut best_score = (usize::MAX, usize::MAX, usize::MAX, f32::INFINITY);
            for fraction in [0.50, 0.36, 0.64, 0.24, 0.76, 0.16, 0.84] {
                let (center, normal) = point_along(path, fraction);
                for offset in [0.0, 10.0, -10.0, 20.0, -20.0] {
                    let point = center + normal * (offset * zoom);
                    let bounds = Rect::from_center_size(point, size);
                    let nodes_hit = nodes
                        .iter()
                        .filter(|node| node.expand(3.0 * zoom).intersects(bounds))
                        .count();
                    let labels_hit = labels
                        .iter()
                        .filter(|other| other.intersects(bounds))
                        .count();
                    let edges_hit = segments
                        .iter()
                        .enumerate()
                        .filter(|(i, line)| {
                            *i != index
                                && line.iter().any(|segment| {
                                    let d = (segment.end - segment.start).normalized();
                                    bounds.intersects(segment.bounds)
                                        && bounds.intersects_ray(segment.start, d)
                                        && bounds.intersects_ray(segment.end, -d)
                                })
                        })
                        .count();
                    let score = (nodes_hit, labels_hit, edges_hit, point.distance(midpoint));
                    if score < best_score {
                        best_score = score;
                        best = point;
                    }
                    if nodes_hit == 0 && labels_hit == 0 && edges_hit == 0 {
                        break;
                    }
                }
                if best_score == (0, 0, 0, 0.0) {
                    break;
                }
            }
            labels.push(Rect::from_center_size(best, size));
            best
        })
        .collect()
}

fn cubic(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let t = i as f32 / 24.0;
            let s = 1.0 - t;
            (a.to_vec2() * (s * s * s)
                + b.to_vec2() * (3.0 * s * s * t)
                + c.to_vec2() * (3.0 * s * t * t)
                + d.to_vec2() * (t * t * t))
                .to_pos2()
        })
        .collect()
}

pub(crate) fn distance_to_segment(pos: Pos2, start: Pos2, end: Pos2) -> f32 {
    let line = end - start;
    let t = ((pos - start).dot(line) / line.length_sq().max(0.0001)).clamp(0.0, 1.0);
    pos.distance(start + line * t)
}

fn arrow(painter: &Painter, end: Pos2, before: Pos2, color: Color32, zoom: f32) {
    let tangent = (end - before).normalized();
    let normal = vec2(-tangent.y, tangent.x);
    let base = end - tangent * (9.0 * zoom);
    painter.add(egui::Shape::convex_polygon(
        vec![
            end,
            base + normal * (4.3 * zoom),
            base - normal * (4.3 * zoom),
        ],
        color,
        Stroke::NONE,
    ));
}

fn style_color(value: Option<&str>, fallback: Color32) -> Color32 {
    value
        .and_then(|value| Color32::from_hex(value).ok())
        .unwrap_or(fallback)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeHighlight {
    None,
    Hovered,
    Active,
}

fn draw_node(
    painter: &Painter,
    rect: Rect,
    shape: Shape,
    highlight: NodeHighlight,
    style: Option<&NodeStyle>,
    zoom: f32,
    palette: Palette,
) {
    let stroke = if highlight == NodeHighlight::Active {
        Stroke::new(2.2, palette.accent)
    } else {
        let color = style_color(
            style.and_then(|style| style.stroke.as_deref()),
            palette.node_border,
        );
        let width = style
            .and_then(|style| style.stroke_width)
            .map_or(1.15, |width| width * zoom);
        Stroke::new(width, color)
    };
    let fill = if highlight == NodeHighlight::Active {
        palette.selection
    } else if highlight == NodeHighlight::Hovered {
        palette.hovered
    } else {
        let fallback = match shape {
            Shape::Diamond => palette.node_decision,
            Shape::Stadium => palette.node_terminal,
            _ => palette.node_fill,
        };
        style_color(style.and_then(|style| style.fill.as_deref()), fallback)
    };
    let dash = style
        .and_then(|style| style.stroke_dasharray.as_deref())
        .and_then(dash_pattern);
    let c = rect.center();
    let x = rect.width();
    let y = rect.height();
    let mut outline = match shape {
        Shape::Diamond => vec![
            rect.center_top(),
            rect.right_center(),
            rect.center_bottom(),
            rect.left_center(),
        ],
        Shape::Hexagon => {
            let cut = x * 0.15;
            vec![
                rect.left_top() + vec2(cut, 0.0),
                rect.right_top() - vec2(cut, 0.0),
                rect.right_center(),
                rect.right_bottom() - vec2(cut, 0.0),
                rect.left_bottom() + vec2(cut, 0.0),
                rect.left_center(),
            ]
        }
        Shape::Flag => {
            let slant = vec2(x * 0.22, 0.0);
            vec![
                rect.left_top(),
                rect.right_top() - slant,
                rect.right_center(),
                rect.right_bottom() - slant,
                rect.left_bottom(),
            ]
        }
        Shape::Circle if dash.is_none() => {
            painter.circle(c, x / 2.0, fill, stroke);
            return;
        }
        Shape::Circle => (0..64)
            .map(|step| c + Vec2::angled(std::f32::consts::TAU * step as f32 / 64.0) * (x / 2.0))
            .collect(),
        _ => {
            let radius = match shape {
                Shape::Stadium => y / 2.0,
                Shape::Rounded => y * 0.22,
                Shape::Cylinder => y * 0.16,
                _ => 0.0,
            };
            if dash.is_none() {
                painter.rect(
                    rect,
                    CornerRadius::same(radius as u8),
                    fill,
                    stroke,
                    StrokeKind::Inside,
                );
                Vec::new()
            } else {
                use egui::epaint::{CornerRadiusF32, tessellator::path::rounded_rectangle};
                let mut points = Vec::new();
                rounded_rectangle(&mut points, rect, CornerRadiusF32::same(radius));
                points
            }
        }
    };
    if let Some((dash, gap)) = dash {
        painter.add(egui::Shape::convex_polygon(
            outline.clone(),
            fill,
            Stroke::NONE,
        ));
        outline.push(outline[0]);
        painter.extend(egui::Shape::dashed_line(
            &outline,
            stroke,
            dash * zoom,
            gap * zoom,
        ));
    } else if !outline.is_empty() {
        painter.add(egui::Shape::convex_polygon(outline, fill, stroke));
    }
    if shape == Shape::Cylinder {
        painter.add(egui::Shape::ellipse_stroke(
            pos2(c.x, rect.top() + y * 0.13),
            vec2(x * 0.49, y * 0.12),
            stroke,
        ));
    }
    if shape == Shape::Subroutine {
        for side in [-1.0, 1.0] {
            let x = c.x + side * x * 0.41;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Flowchart, Rect, RouteGeometry, Routing, edge_label_position, label_positions, label_size,
        paths, pos2, route_interference, route_score, segments, vec2,
    };
    use crate::document::Document;
    use crate::settings::Density;

    #[test]
    fn a_skipped_step_does_not_hide_the_branch() {
        let graph = Flowchart::parse(
            "flowchart TD\nA{Ready?} -->|Yes| B[Prepare]\nB --> C[Finish]\nA -->|No| C\n",
        )
        .unwrap();
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .map(|node| Rect::from_center_size(node.position, node.size()))
            .collect();
        let routes = paths(&graph, &nodes, 1.0, Routing::Smooth);
        assert!(edge_label_position(&routes[2]).x.abs() > nodes[1].right());
        assert_eq!(route_score(&routes[2], &[nodes[1]], &[], 1.0).blocked, 0);
    }

    #[test]
    fn return_and_parallel_edges_use_distinct_routes() {
        let graph = Flowchart::parse(
            "flowchart LR\nA --> B\nB --> C\nA -->|Fast| C\nA -->|Slow| C\nC -->|Retry| A\n",
        )
        .unwrap();
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .map(|node| Rect::from_center_size(node.position, node.size()))
            .collect();
        let routes = paths(&graph, &nodes, 1.0, Routing::Smooth);
        for path in &routes[2..] {
            assert_eq!(route_score(path, &[nodes[1]], &[], 1.0).blocked, 0);
        }
        for (index, path) in routes[2..].iter().enumerate() {
            for other in &routes[index + 3..] {
                assert!(edge_label_position(path).distance(edge_label_position(other)) >= 20.0);
            }
        }
    }

    #[test]
    fn open_cross_rank_branches_prefer_one_curve() {
        let source = "flowchart TD\nA --> B\nB --> C\nC --> D\nA --> D\nE\nF\nG\nH\n";
        let graph = Flowchart::parse(source).unwrap();
        assert!(graph.waypoints(0, 3).len() >= 2);
        let nodes = [
            pos2(0.0, 0.0),
            pos2(-280.0, 180.0),
            pos2(-230.0, 360.0),
            pos2(240.0, 650.0),
            pos2(-650.0, 0.0),
            pos2(-650.0, 180.0),
            pos2(-650.0, 360.0),
            pos2(-650.0, 650.0),
        ]
        .map(|center| Rect::from_center_size(center, vec2(98.0, 55.0)));
        let smooth = paths(&graph, &nodes, 1.0, Routing::Smooth);
        let orthogonal = paths(&graph, &nodes, 1.0, Routing::Orthogonal);
        let direct = paths(&graph, &nodes, 1.0, Routing::Direct);
        assert_eq!(
            smooth[3].len(),
            super::cubic(
                pos2(0.0, 0.0),
                pos2(0.0, 10.0),
                pos2(10.0, 10.0),
                pos2(10.0, 20.0)
            )
            .len()
        );
        assert!(smooth[3].windows(2).all(|pair| pair[0].y <= pair[1].y));
        assert_eq!(direct[3].len(), 2);
        assert!(
            segments(&orthogonal[3])
                .all(|line| line.start.x == line.end.x || line.start.y == line.end.y)
        );
        for routes in [&smooth, &orthogonal, &direct] {
            assert_eq!(route_score(&routes[3], &nodes[1..3], &[], 1.0).blocked, 0);
        }
    }

    #[test]
    fn long_links_go_around_a_crossing_even_when_the_middle_has_no_nodes() {
        let graph = Flowchart::parse("flowchart TD\nB --> C\nA --> D\n").unwrap();
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .map(|node| {
                let center = match node.id.as_str() {
                    "A" => pos2(0.0, 0.0),
                    "B" => pos2(-140.0, 300.0),
                    "C" => pos2(140.0, 300.0),
                    "D" => pos2(0.0, 600.0),
                    _ => unreachable!(),
                };
                Rect::from_center_size(center, vec2(70.0, 40.0))
            })
            .collect();
        let middle = [pos2(0.0, 20.0), pos2(0.0, 580.0)];
        let obstacles = [nodes[graph.edges[0].from], nodes[graph.edges[0].to]];
        for routing in Routing::ALL {
            let routes = paths(&graph, &nodes, 1.0, routing);
            let occupied = [Some(RouteGeometry::new(&routes[0]))];
            let straight = route_score(&middle, &obstacles, &occupied, 1.0);
            assert_eq!((straight.blocked, straight.crossings), (0, 1));
            let outer = route_score(&routes[1], &obstacles, &occupied, 1.0);
            assert_eq!((outer.blocked, outer.crossings), (0, 0), "{routing:?}");
            assert!(edge_label_position(&routes[1]).x.abs() > obstacles[1].right());
            if routing == Routing::Smooth {
                assert_eq!(routes[1].len(), 25);
            } else if routing == Routing::Orthogonal {
                assert!(segments(&routes[1]).all(|segment| {
                    segment.start.x == segment.end.x || segment.start.y == segment.end.y
                }));
            }
        }
    }

    #[test]
    fn crossing_at_a_vertex_is_counted_once_and_a_shared_port_is_ignored() {
        let vertical = RouteGeometry::new(&[pos2(0.0, -30.0), pos2(0.0, 0.0), pos2(0.0, 30.0)]);
        let across = RouteGeometry::new(&[pos2(-30.0, 0.0), pos2(0.0, 0.0), pos2(30.0, 0.0)]);
        let join = RouteGeometry::new(&[pos2(0.0, 30.0), pos2(30.0, 30.0)]);
        assert_eq!(route_interference(&vertical, &[Some(across)], 1.0).0, 1);
        assert_eq!(route_interference(&vertical, &[Some(join)], 1.0).0, 0);
    }

    #[test]
    fn playback_flow_shortens_its_cross_rank_detours() {
        let document =
            Document::parse(include_str!("../test/AppoBrightnessRamp_function_flows.md").into());
        let graph = document
            .blocks
            .iter()
            .filter_map(|block| Flowchart::parse(&block.source).ok())
            .find(|graph| {
                graph
                    .nodes
                    .first()
                    .is_some_and(|node| node.label.contains("BrightnessRamp_SetDMDPlayState("))
            })
            .unwrap();
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .map(|node| Rect::from_center_size(node.position, node.size()))
            .collect();
        let smooth = paths(&graph, &nodes, 1.0, Routing::Smooth);
        let orthogonal = paths(&graph, &nodes, 1.0, Routing::Orthogonal);
        let detour_length = |routes: &[Vec<super::Pos2>]| {
            graph
                .edges
                .iter()
                .zip(routes)
                .filter(|(edge, path)| {
                    path[0].distance(*path.last().unwrap()) > 800.0
                        && graph.nodes[edge.to].id == "n6"
                })
                .flat_map(|(_, path)| segments(path))
                .map(|line| line.start.distance(line.end))
                .sum::<f32>()
        };
        let smooth_length = detour_length(&smooth);
        let orthogonal_length = detour_length(&orthogonal);
        assert!(
            smooth_length < orthogonal_length * 0.99,
            "smooth {smooth_length}, orthogonal {orthogonal_length}"
        );
    }

    #[test]
    fn complex_brightness_flows_keep_routes_and_labels_clear() {
        let document =
            Document::parse(include_str!("../test/AppoBrightnessRamp_function_flows.md").into());
        let mut largest = document
            .blocks
            .iter()
            .filter_map(|block| Flowchart::parse(&block.source).ok())
            .collect::<Vec<_>>();
        largest.sort_by_key(|graph| std::cmp::Reverse(graph.edges.len()));
        for (base, density) in largest.iter().take(3).flat_map(|graph| {
            [Density::Compact, Density::Comfortable, Density::Spacious]
                .into_iter()
                .map(move |density| (graph, density))
        }) {
            let mut graph = base.clone();
            graph.set_density(density.scale());
            let nodes: Vec<_> = graph
                .nodes
                .iter()
                .map(|node| Rect::from_center_size(node.position, node.size()))
                .collect();
            for routing in Routing::ALL {
                let routes = paths(&graph, &nodes, 1.0, routing);
                let anchors = label_positions(&graph, &nodes, &routes, 1.0);
                let mut previous_labels = Vec::new();
                for (index, (edge, path)) in graph.edges.iter().zip(&routes).enumerate() {
                    let obstacles: Vec<_> = nodes
                        .iter()
                        .enumerate()
                        .filter(|(node, _)| *node != edge.from && *node != edge.to)
                        .map(|(_, rect)| *rect)
                        .collect();
                    assert_eq!(
                        route_score(path, &obstacles, &[], 1.0).blocked,
                        0,
                        "{} {routing:?} route {} → {}",
                        graph.nodes[0].label,
                        graph.nodes[edge.from].id,
                        graph.nodes[edge.to].id
                    );
                    if !edge.label.is_empty() {
                        let bounds =
                            Rect::from_center_size(anchors[index], label_size(&edge.label, 1.0));
                        assert!(
                            nodes.iter().all(|node| !node.intersects(bounds)),
                            "{} label {} → {}",
                            graph.nodes[0].label,
                            graph.nodes[edge.from].id,
                            graph.nodes[edge.to].id
                        );
                        assert!(
                            previous_labels
                                .iter()
                                .all(|label| !bounds.intersects(*label)),
                            "{} overlapping label {} → {}",
                            graph.nodes[0].label,
                            graph.nodes[edge.from].id,
                            graph.nodes[edge.to].id
                        );
                        previous_labels.push(bounds);
                    }
                }
            }
        }
    }
}
