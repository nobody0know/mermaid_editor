use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;

use eframe::egui::{Color32, Pos2, Vec2, pos2, vec2};
use mermaid_rs_renderer::ir::NodeStyle;

use crate::layout_file::FLOW_POSITION;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
    Right,
    Left,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Down, Self::Right, Self::Up, Self::Left];

    pub fn token(self) -> &'static str {
        match self {
            Self::Down => "TD",
            Self::Up => "BT",
            Self::Right => "LR",
            Self::Left => "RL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Down => "Top to bottom",
            Self::Up => "Bottom to top",
            Self::Right => "Left to right",
            Self::Left => "Right to left",
        }
    }

    pub fn horizontal(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }

    pub fn forward(self) -> Vec2 {
        match self {
            Self::Down => Vec2::Y,
            Self::Up => -Vec2::Y,
            Self::Right => Vec2::X,
            Self::Left => -Vec2::X,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rectangle,
    Rounded,
    Stadium,
    Diamond,
    Circle,
    Hexagon,
    Cylinder,
    Subroutine,
    Flag,
}

impl Shape {
    pub const ALL: [Self; 9] = [
        Self::Rectangle,
        Self::Rounded,
        Self::Stadium,
        Self::Diamond,
        Self::Circle,
        Self::Hexagon,
        Self::Cylinder,
        Self::Subroutine,
        Self::Flag,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Rounded => "Rounded",
            Self::Stadium => "Stadium",
            Self::Diamond => "Decision",
            Self::Circle => "Circle",
            Self::Hexagon => "Hexagon",
            Self::Cylinder => "Database",
            Self::Subroutine => "Subroutine",
            Self::Flag => "Flag",
        }
    }

    fn delimiters(self) -> (&'static str, &'static str) {
        match self {
            Self::Rectangle => ("[", "]"),
            Self::Rounded => ("(", ")"),
            Self::Stadium => ("([", "])"),
            Self::Diamond => ("{", "}"),
            Self::Circle => ("((", "))"),
            Self::Hexagon => ("{{", "}}"),
            Self::Cylinder => ("[(", ")]"),
            Self::Subroutine => ("[[", "]]"),
            Self::Flag => (">", "]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    Arrow,
    Line,
    Dotted,
    DottedLine,
    Thick,
    ThickLine,
    Both,
}

impl EdgeKind {
    pub const ALL: [Self; 7] = [
        Self::Arrow,
        Self::Line,
        Self::Dotted,
        Self::DottedLine,
        Self::Thick,
        Self::ThickLine,
        Self::Both,
    ];

    pub fn token(self) -> &'static str {
        match self {
            Self::Arrow => "-->",
            Self::Line => "---",
            Self::Dotted => "-.->",
            Self::DottedLine => "-.-",
            Self::Thick => "==>",
            Self::ThickLine => "===",
            Self::Both => "<-->",
        }
    }

    pub fn has_arrowhead(self) -> bool {
        !matches!(self, Self::Line | Self::DottedLine | Self::ThickLine)
    }
}

#[derive(Clone)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: Shape,
    pub position: Pos2,
    pub pinned: bool,
    class: Option<String>,
}

impl Node {
    pub fn label_width_fraction(&self) -> f32 {
        match self.shape {
            Shape::Diamond => 0.60,
            Shape::Circle => 0.70,
            _ => 0.82,
        }
    }

    pub fn size(&self) -> Vec2 {
        let minimum = match self.shape {
            Shape::Circle => vec2(90.0, 90.0),
            Shape::Diamond => vec2(166.0, 96.0),
            Shape::Cylinder => vec2(152.0, 72.0),
            _ => vec2(152.0, 60.0),
        };
        let mut width: f32 = 0.0;
        let mut lines = 0.0;
        for line in self.label.split('\n') {
            let estimated_width: f32 = line
                .chars()
                .map(|ch| if ch.is_ascii() { 9.0 } else { 14.0 })
                .sum();
            width = width.max(estimated_width.min(360.0) + 12.0);
            lines += if estimated_width <= 360.0 {
                1.0
            } else {
                (estimated_width / 320.0).ceil()
            };
        }
        let height = if self.shape == Shape::Diamond {
            (18.0 * lines + 6.0) / 0.40
        } else {
            18.0 * lines + 24.0
        };
        let size = vec2(width / self.label_width_fraction(), height).max(minimum);
        if self.shape == Shape::Circle {
            Vec2::splat(size.max_elem())
        } else {
            size
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub kind: EdgeKind,
}

#[derive(Clone)]
pub struct Flowchart {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    preamble: Vec<String>,
    comments: Vec<String>,
    classes: Vec<ClassDefinition>,
    header: &'static str,
    density: f32,
    waypoints: HashMap<(usize, usize), Vec<Pos2>>,
}

#[derive(Clone)]
struct ClassDefinition {
    name: String,
    source: String,
    style: NodeStyle,
}

impl Flowchart {
    #[cfg(test)]
    pub fn parse(source: &str) -> Result<Self, String> {
        Self::parse_with_density(source, 1.0)
    }

    pub fn parse_with_density(source: &str, density: f32) -> Result<Self, String> {
        let mut graph = Self {
            direction: Direction::Down,
            nodes: vec![],
            edges: vec![],
            preamble: vec![],
            comments: vec![],
            classes: vec![],
            header: "flowchart",
            density: 1.0,
            waypoints: HashMap::new(),
        };
        let mut ids = HashMap::new();
        let mut positions = HashMap::new();
        let mut has_header = false;
        for (index, line) in source.lines().enumerate() {
            let line = line.trim();
            let error = || {
                format!(
                    "Source line {} uses syntax outside the visual editor's flowchart subset.",
                    index + 1
                )
            };
            if line.is_empty() {
                continue;
            }
            if let Some(position) = line.strip_prefix(FLOW_POSITION)
                && let Some((id, point)) = parse_position(position)
            {
                positions.insert(id, point);
                continue;
            }
            if line.starts_with("%%{") {
                if !is_init_directive(line) {
                    return Err(error());
                }
                graph.preamble.push(line.to_owned());
                continue;
            }
            if line.starts_with("%%") {
                let comments = if has_header {
                    &mut graph.comments
                } else {
                    &mut graph.preamble
                };
                comments.push(line.to_owned());
                continue;
            }
            for line in statements(line).ok_or_else(error)? {
                if !has_header {
                    let words: Vec<_> = line.split_whitespace().collect();
                    match words.as_slice() {
                        ["graph" | "flowchart"] | ["graph" | "flowchart", "TD" | "TB" | "BT" | "LR" | "RL"] => {}
                        _ => return Err("The canvas supports basic Mermaid flowcharts. Open Source to edit this diagram.".into()),
                    }
                    graph.header = if words[0] == "graph" {
                        "graph"
                    } else {
                        "flowchart"
                    };
                    graph.direction = match words.get(1).copied() {
                        Some("BT") => Direction::Up,
                        Some("LR") => Direction::Right,
                        Some("RL") => Direction::Left,
                        _ => Direction::Down,
                    };
                    has_header = true;
                    continue;
                }
                if let Some(definition) = line
                    .strip_prefix("classDef")
                    .filter(|rest| rest.starts_with(char::is_whitespace))
                {
                    graph
                        .classes
                        .push(parse_class(definition, line).ok_or_else(error)?);
                } else {
                    graph.parse_statement(line, &mut ids).ok_or_else(error)?;
                }
            }
        }
        if !has_header {
            return Err("Add a flowchart header such as `flowchart LR` to use the canvas.".into());
        }
        graph.layout_with_density(density);
        for (id, position) in positions {
            if let Some(&index) = ids.get(id) {
                graph.nodes[index].position = position;
                graph.nodes[index].pinned = true;
            }
        }
        Ok(graph)
    }

    fn parse_statement<'a>(
        &mut self,
        line: &'a str,
        ids: &mut HashMap<&'a str, usize>,
    ) -> Option<()> {
        let (mut from, mut rest) = self.endpoint(line, ids)?;
        while !rest.is_empty() {
            let (kind, after_arrow) = EdgeKind::ALL
                .into_iter()
                .find_map(|kind| rest.strip_prefix(kind.token()).map(|tail| (kind, tail)))?;
            // Mermaid treats an adjacent o or x as an edge decoration.
            if kind == EdgeKind::Line && after_arrow.starts_with(['o', 'x']) {
                return None;
            }
            let after_arrow = after_arrow.trim_start();
            let (label, after_label) = if let Some(tail) = after_arrow.strip_prefix('|') {
                let end = closing_delimiter(tail, "|")?;
                (read_label(&tail[..end])?, tail[end + 1..].trim_start())
            } else {
                (String::new(), after_arrow)
            };
            let (to, tail) = self.endpoint(after_label, ids)?;
            self.edges.push(Edge {
                from,
                to,
                label,
                kind,
            });
            from = to;
            rest = tail;
        }
        Some(())
    }

    fn endpoint<'a>(
        &mut self,
        line: &'a str,
        ids: &mut HashMap<&'a str, usize>,
    ) -> Option<(usize, &'a str)> {
        let end = identifier_length(line);
        let (id, rest) = line.split_at(end);
        if id.is_empty()
            || matches!(
                id,
                "end"
                    | "subgraph"
                    | "click"
                    | "style"
                    | "class"
                    | "classDef"
                    | "linkStyle"
                    | "direction"
                    | "accTitle"
                    | "accDescr"
                    | "flowchart"
                    | "graph"
                    | "title"
                    | "default"
            )
        {
            return None;
        }
        let rest = rest.trim_start();
        let matches_shape = [
            Shape::Stadium,
            Shape::Circle,
            Shape::Hexagon,
            Shape::Subroutine,
            Shape::Cylinder,
            Shape::Rectangle,
            Shape::Rounded,
            Shape::Diamond,
            Shape::Flag,
        ];
        let mut shape = None;
        let mut tail = rest;
        for kind in matches_shape {
            let (open, close) = kind.delimiters();
            if let Some(label) = rest.strip_prefix(open) {
                let end = closing_delimiter(label, close)?;
                shape = Some((kind, read_label(&label[..end])?));
                tail = label[end + close.len()..].trim_start();
                break;
            }
        }
        let mut class = None;
        if let Some(value) = tail.strip_prefix(":::") {
            let end = identifier_length(value);
            if end == 0 {
                return None;
            }
            class = Some(&value[..end]);
            tail = value[end..].trim_start();
        }
        let index = *ids.entry(id).or_insert_with(|| {
            let index = self.nodes.len();
            self.nodes.push(Node {
                id: id.to_owned(),
                label: id.to_owned(),
                shape: Shape::Rectangle,
                position: Pos2::ZERO,
                pinned: false,
                class: None,
            });
            index
        });
        if let Some((kind, label)) = shape {
            self.nodes[index].shape = kind;
            self.nodes[index].label = label;
        }
        if let Some(class) = class {
            let assigned = &mut self.nodes[index].class;
            if assigned
                .as_deref()
                .is_some_and(|existing| existing != class)
            {
                return None;
            }
            *assigned = Some(class.to_owned());
        }
        Some((index, tail))
    }

    pub fn node_style(&self, node: &Node) -> Option<&NodeStyle> {
        let name = node.class.as_deref()?;
        self.classes
            .iter()
            .rev()
            .find(|definition| definition.name == name)
            .map(|definition| &definition.style)
    }

    pub fn source(&self) -> String {
        let mut source = String::new();
        for line in &self.preamble {
            writeln!(source, "{line}").unwrap();
        }
        writeln!(source, "{} {}", self.header, self.direction.token()).unwrap();
        for comment in &self.comments {
            writeln!(source, "{comment}").unwrap();
        }
        for definition in &self.classes {
            writeln!(source, "    {}", definition.source).unwrap();
        }
        for node in &self.nodes {
            let (start, end) = node.shape.delimiters();
            let label = safe_label(&node.label);
            write!(source, "    {}{start}\"{label}\"{end}", node.id).unwrap();
            if let Some(class) = &node.class {
                write!(source, ":::{class}").unwrap();
            }
            source.push('\n');
        }
        for edge in &self.edges {
            let from = &self.nodes[edge.from].id;
            let to = &self.nodes[edge.to].id;
            let arrow = edge.kind.token();
            if edge.label.is_empty() {
                writeln!(source, "    {from} {arrow} {to}").unwrap();
            } else {
                let label = safe_label(&edge.label);
                writeln!(source, "    {from} {arrow}|\"{label}\"| {to}").unwrap();
            }
        }
        self.write_positions(&mut source);
        source
    }

    pub fn update_position_source(&self, source: &str) -> String {
        let mut source: String = source
            .split_inclusive('\n')
            .filter(|line| !line.trim_start().starts_with(FLOW_POSITION))
            .collect();
        self.write_positions(&mut source);
        source
    }

    fn write_positions(&self, source: &mut String) {
        for node in self.nodes.iter().filter(|node| node.pinned) {
            if !source.is_empty() && !source.ends_with('\n') {
                source.push('\n');
            }
            writeln!(
                source,
                "{FLOW_POSITION}{} {:.2} {:.2}",
                node.id, node.position.x, node.position.y
            )
            .unwrap();
        }
    }

    pub fn add_node(&mut self, position: Pos2, shape: Shape) -> usize {
        let index = self.nodes.len();
        let id = (index + 1..)
            .map(|i| format!("N{i}"))
            .find(|id| self.nodes.iter().all(|node| node.id != *id))
            .unwrap();
        self.nodes.push(Node {
            id,
            label: "New step".into(),
            shape,
            position,
            pinned: true,
            class: None,
        });
        index
    }

    pub fn add_connected_node(&mut self, anchor: usize, incoming: bool) -> usize {
        let origin = self.nodes[anchor].position;
        let added = self.add_node(origin, Shape::Rectangle);
        let size = self.nodes[added].size();
        let forward = self.direction.forward();
        let axis = if incoming { -forward } else { forward };
        let across = axis.rot90();
        let gap = (self.nodes[anchor].size() + size).dot(axis.abs()) / 2.0 + 76.0 * self.density;
        let min = pos2(-1e6, -1e6);
        let max = pos2(1e6, 1e6);
        let base = (origin + axis * gap).clamp(min, max);
        let occupied: Vec<_> = self.nodes[..added]
            .iter()
            .filter_map(|node| {
                let delta = node.position - base;
                let clearance = (node.size() + size) / 2.0 + Vec2::splat(24.0);
                if delta.dot(axis).abs() >= clearance.dot(axis.abs()) {
                    return None;
                }
                let center = delta.dot(across);
                let radius = clearance.dot(across.abs());
                Some((center - radius, center + radius))
            })
            .collect();
        let position = std::iter::once(0.0)
            .chain(occupied.iter().flat_map(|&(left, right)| [left, right]))
            .filter(|&offset| {
                let position = base + across * offset;
                position == position.clamp(min, max)
                    && occupied
                        .iter()
                        .all(|&(left, right)| offset <= left || offset >= right)
            })
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .map_or(base, |offset| base + across * offset);
        self.nodes[added].position = position;
        let (from, to) = if incoming {
            (added, anchor)
        } else {
            (anchor, added)
        };
        self.add_connection(from, to);
        added
    }

    pub fn add_connection(&mut self, from: usize, to: usize) -> usize {
        let index = self.edges.len();
        self.edges.push(Edge {
            from,
            to,
            label: String::new(),
            kind: EdgeKind::Arrow,
        });
        index
    }

    pub fn remove_node(&mut self, index: usize) {
        self.nodes.remove(index);
        self.waypoints.clear();
        self.edges
            .retain(|edge| edge.from != index && edge.to != index);
        for edge in &mut self.edges {
            edge.from -= usize::from(edge.from > index);
            edge.to -= usize::from(edge.to > index);
        }
    }

    pub fn pin_positions(&mut self) {
        for node in &mut self.nodes {
            node.pinned = true;
        }
    }

    pub fn density(&self) -> f32 {
        self.density
    }

    pub fn waypoints(&self, from: usize, to: usize) -> &[Pos2] {
        self.waypoints
            .get(&(from, to))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn set_density(&mut self, density: f32) {
        let pinned: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(index, node)| node.pinned.then_some((index, node.position)))
            .collect();
        self.layout_with_density(density);
        for (index, position) in pinned {
            self.nodes[index].position = position;
            self.nodes[index].pinned = true;
        }
    }

    pub fn layout(&mut self) {
        self.layout_with_density(self.density);
    }

    pub fn layout_with_density(&mut self, density: f32) {
        self.density = if density.is_finite() {
            density.clamp(0.6, 1.8)
        } else {
            1.0
        };
        let count = self.nodes.len();
        let mut incoming = vec![0; count];
        let mut outgoing = vec![vec![]; count];
        let mut links = vec![0; count];
        for edge in &self.edges {
            links[edge.from] += 1;
            if edge.from != edge.to {
                links[edge.to] += 1;
                incoming[edge.to] += 1;
                outgoing[edge.from].push(edge.to);
            }
        }
        let mut side_notes = vec![None; count];
        for edge in self
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::DottedLine)
        {
            for (note, anchor) in [(edge.from, edge.to), (edge.to, edge.from)] {
                if links[note] == 1
                    && self.node_style(&self.nodes[note]).is_some()
                    && self.nodes[anchor].class.is_none()
                {
                    side_notes[note] = Some(anchor);
                }
            }
        }
        let roots = (0..count).filter(|&i| incoming[i] == 0);
        let return_edges = feedback_edges(&outgoing, roots.chain(0..count));
        incoming.fill(0);
        for edge in &self.edges {
            if edge.from != edge.to && !return_edges.contains(&(edge.from, edge.to)) {
                incoming[edge.to] += 1;
            }
        }
        let mut queue: VecDeque<_> = (0..count).filter(|&i| incoming[i] == 0).collect();
        let mut levels = vec![0; count];
        while let Some(index) = queue.pop_front() {
            for &target in &outgoing[index] {
                if !return_edges.contains(&(index, target)) {
                    levels[target] = levels[target].max(levels[index] + 1);
                    incoming[target] -= 1;
                    if incoming[target] == 0 {
                        queue.push_back(target);
                    }
                }
            }
        }
        for (index, anchor) in side_notes.iter().enumerate() {
            if let Some(anchor) = anchor {
                levels[index] = levels[*anchor];
            }
        }
        let horizontal = self.direction.horizontal();
        let orient = |size: Vec2| {
            if horizontal {
                size
            } else {
                vec2(size.y, size.x)
            }
        };
        let step = if horizontal {
            vec2(240.0, 128.0)
        } else {
            vec2(148.0, 225.0)
        };
        let mut spans: Vec<_> = self
            .nodes
            .iter()
            .map(|node| {
                (orient(node.size()) + vec2(58.0, 40.0) * self.density).max(step * self.density)
            })
            .collect();
        let mut depth = vec![0.0_f32; count];
        let mut ranks = vec![Vec::new(); count];
        for (index, ((&level, span), note)) in
            levels.iter().zip(&spans).zip(&side_notes).enumerate()
        {
            depth[level] = depth[level].max(span.x);
            if note.is_none() {
                ranks[level].push(index);
            }
        }
        let mut neighbors = vec![Vec::new(); count];
        let mut waypoint_indices = HashMap::new();
        // Bound the extra lane slots for dense generated graphs.
        let mut free_slots = count.saturating_mul(12).min(24_000);
        if count >= 8 {
            // Reserve a slot for links that cross intermediate ranks. Keeping these slots
            // in the ordering sweep gives the branches a corridor outside the other nodes.
            for edge in &self.edges {
                if side_notes[edge.from].is_some()
                    || side_notes[edge.to].is_some()
                    || levels[edge.from] >= levels[edge.to]
                    || return_edges.contains(&(edge.from, edge.to))
                {
                    continue;
                }
                let mut from = edge.from;
                let start = levels[edge.from] + 1;
                let end = levels[edge.to];
                let spots = end - start;
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    waypoint_indices.entry((from, edge.to))
                    && spots > 0
                    && spots <= free_slots
                {
                    free_slots -= spots;
                    let first_waypoint = levels.len();
                    for (level, rank) in ranks.iter_mut().enumerate().take(end).skip(start) {
                        let waypoint = levels.len();
                        rank.push(waypoint);
                        levels.push(level);
                        spans.push(vec2(0.0, 58.0 * self.density));
                        neighbors.push(vec![from]);
                        neighbors[from].push(waypoint);
                        from = waypoint;
                    }
                    entry.insert(first_waypoint..levels.len());
                }
                neighbors[from].push(edge.to);
                neighbors[edge.to].push(from);
            }
        } else {
            for edge in &self.edges {
                if levels[edge.from] < levels[edge.to]
                    && side_notes[edge.from].is_none()
                    && side_notes[edge.to].is_none()
                {
                    neighbors[edge.from].push(edge.to);
                    neighbors[edge.to].push(edge.from);
                }
            }
        }
        order_ranks(&mut ranks, &levels, &neighbors);
        let mut centers = vec![0.0; count];
        for level in 1..count {
            centers[level] = centers[level - 1] + (depth[level - 1] + depth[level]) / 2.0;
        }
        // Keep annotation leaves beside the flow so they do not cover branches spanning ranks.
        let mut side_slots = vec![0.0; count];
        let mut across = vec![0.0; levels.len()];
        for (level, rank) in ranks.iter().enumerate() {
            let width: f32 = rank.iter().map(|&index| spans[index].y).sum();
            let mut slot = -width / 2.0;
            for &index in rank {
                across[index] = slot + spans[index].y / 2.0;
                slot += spans[index].y;
            }
            side_slots[level] = slot + 26.0 * self.density;
        }
        let sign = if matches!(self.direction, Direction::Up | Direction::Left) {
            -1.0
        } else {
            1.0
        };
        let position = |level: usize, across| {
            let along = sign * centers[level];
            if horizontal {
                pos2(along, across)
            } else {
                pos2(across, along)
            }
        };
        self.waypoints = waypoint_indices
            .into_iter()
            .map(|(edge, indices)| {
                (
                    edge,
                    indices.map(|i| position(levels[i], across[i])).collect(),
                )
            })
            .collect();
        for (index, node) in self.nodes.iter_mut().enumerate() {
            let level = levels[index];
            if side_notes[index].is_some() {
                across[index] = side_slots[level] + spans[index].y / 2.0;
                side_slots[level] += spans[index].y;
            }
            node.position = position(level, across[index]);
            node.pinned = false;
        }
    }
}

fn order_ranks(ranks: &mut [Vec<usize>], levels: &[usize], neighbors: &[Vec<usize>]) {
    let mut positions = vec![0.0; levels.len()];
    let rank_positions = |rank: &[usize], positions: &mut [f32]| {
        for (slot, &node) in rank.iter().enumerate() {
            positions[node] = (slot as f32 + 0.5) / rank.len() as f32;
        }
    };
    for rank in ranks.iter() {
        rank_positions(rank, &mut positions);
    }
    // Sweep in both directions, aligning nodes with their neighbors in nearby ranks.
    for forward in [true, false, true, false] {
        for step in 0..ranks.len() {
            let level = if forward {
                step
            } else {
                ranks.len() - step - 1
            };
            let preference = |node: usize| {
                let (sum, count) = neighbors[node]
                    .iter()
                    .filter(|&&neighbor| (levels[neighbor] < level) == forward)
                    .fold((0.0, 0), |(sum, count), &neighbor| {
                        (sum + positions[neighbor], count + 1)
                    });
                if count == 0 {
                    positions[node]
                } else {
                    sum / count as f32
                }
            };
            let rank = &mut ranks[level];
            rank.sort_by(|&a, &b| preference(a).total_cmp(&preference(b)));
            rank_positions(rank, &mut positions);
        }
    }
}

fn feedback_edges(
    outgoing: &[Vec<usize>],
    roots: impl Iterator<Item = usize>,
) -> std::collections::HashSet<(usize, usize)> {
    let mut visiting = vec![false; outgoing.len()];
    let mut finished = vec![false; outgoing.len()];
    let mut feedback = std::collections::HashSet::new();
    for root in roots {
        if finished[root] {
            continue;
        }
        visiting[root] = true;
        let mut stack = vec![(root, outgoing[root].iter())];
        while let Some((node, rest)) = stack.last_mut() {
            if let Some(&next) = rest.next() {
                if visiting[next] {
                    feedback.insert((*node, next));
                } else if !finished[next] {
                    visiting[next] = true;
                    stack.push((next, outgoing[next].iter()));
                }
            } else {
                visiting[*node] = false;
                finished[*node] = true;
                stack.pop();
            }
        }
    }
    feedback
}

fn identifier_length(text: &str) -> usize {
    text.bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count()
}

fn is_init_directive(line: &str) -> bool {
    let Some((kind, value)) = line
        .strip_prefix("%%{")
        .and_then(|line| line.strip_suffix("}%%"))
        .and_then(|line| line.split_once(':'))
    else {
        return false;
    };
    let value = value.trim();
    matches!(kind.trim(), "init" | "initialize") && value.starts_with('{') && value.ends_with('}')
}

fn parse_class(definition: &str, source: &str) -> Option<ClassDefinition> {
    let (name, properties) = definition.trim_start().split_once(char::is_whitespace)?;
    if name == "default" || identifier_length(name) != name.len() {
        return None;
    }
    let mut style = NodeStyle::default();
    for property in properties.split(',') {
        let (key, value) = property.split_once(':')?;
        let value = value.trim();
        match key.trim() {
            "fill" | "stroke" | "color" if Color32::from_hex(value).is_ok() => {
                let color = match key.trim() {
                    "fill" => &mut style.fill,
                    "stroke" => &mut style.stroke,
                    _ => &mut style.text_color,
                };
                *color = Some(value.to_owned());
            }
            "stroke-width" => {
                let width = value.trim_end_matches("px").parse::<f32>().ok()?;
                if !width.is_finite() || width < 0.0 {
                    return None;
                }
                style.stroke_width = Some(width);
            }
            "stroke-dasharray" if dash_pattern(value).is_some() => {
                style.stroke_dasharray = Some(value.to_owned());
            }
            _ => return None,
        }
    }
    Some(ClassDefinition {
        name: name.to_owned(),
        source: source.to_owned(),
        style,
    })
}

pub fn dash_pattern(value: &str) -> Option<(f32, f32)> {
    let mut parts = value.split_whitespace();
    let dash = parts.next()?.parse::<f32>().ok()?;
    let gap = parts
        .next()
        .map(str::parse)
        .transpose()
        .ok()?
        .unwrap_or(dash);
    (parts.next().is_none() && dash.is_finite() && gap.is_finite() && dash >= 1.0 && gap >= 1.0)
        .then_some((dash, gap))
}

fn parse_position(text: &str) -> Option<(&str, Pos2)> {
    let mut parts = text.split_whitespace();
    let id = parts.next()?;
    let x: f32 = parts.next()?.parse().ok()?;
    let y: f32 = parts.next()?.parse().ok()?;
    (parts.next().is_none() && x.abs() <= 1e6 && y.abs() <= 1e6).then(|| (id, pos2(x, y)))
}

fn statements(line: &str) -> Option<Vec<&str>> {
    let mut braces = Vec::new();
    let mut quotes = false;
    let mut pipe = false;
    let mut start = 0;
    let mut result = Vec::new();
    for (i, character) in line.char_indices() {
        match character {
            '"' => quotes = !quotes,
            _ if quotes => {}
            '|' if braces.is_empty() => pipe = !pipe,
            _ if pipe => {}
            '[' => braces.push(']'),
            '(' => braces.push(')'),
            '{' => braces.push('}'),
            '>' if i > 0 && !line[..i].ends_with(['-', '=']) && braces.is_empty() => {
                braces.push(']')
            }
            ']' | ')' | '}' if braces.pop() != Some(character) => return None,
            ';' if braces.is_empty() => {
                // The semicolon also terminates a Mermaid numeric character reference.
                let part = &line[start..i];
                if part.rsplit_once('#').is_some_and(|(_, code)| {
                    !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit())
                }) {
                    continue;
                }
                if !part.trim().is_empty() {
                    result.push(part.trim());
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if quotes || pipe || !braces.is_empty() {
        return None;
    }
    if !line[start..].trim().is_empty() {
        result.push(line[start..].trim());
    }
    Some(result)
}

fn closing_delimiter(label: &str, close: &str) -> Option<usize> {
    let mut quotes = false;
    for (i, character) in label.char_indices() {
        if character == '"' {
            quotes = !quotes;
        }
        if !quotes && label[i..].starts_with(close) {
            return Some(i);
        }
    }
    None
}

fn read_label(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let raw = if let Some(rest) = raw.strip_prefix('"') {
        rest.strip_suffix('"')?
    } else {
        raw
    };
    if raw.contains(['"', '`', '\\']) {
        return None;
    }
    let mut label = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find(['<', '>', '#', '&']) {
        label.push_str(&rest[..index]);
        let token = &rest[index..];
        let (marker, after) = token.split_at(1);
        if marker == "<" {
            let end = token.find('>')?;
            if !matches!(&token[..=end], "<br>" | "<br/>" | "<br />") {
                return None;
            }
            label.push('\n');
            rest = &token[end + 1..];
            continue;
        }
        if marker == ">" {
            return None;
        }
        if let Some((code, tail)) = after.split_once(';') {
            let character = if let Some(number) = code.strip_prefix('#').filter(|_| marker == "&") {
                let number = if let Some(hex) = number.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    number.parse().ok()
                };
                number.and_then(char::from_u32)
            } else {
                match code {
                    "quot" => Some('"'),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "apos" if marker == "&" => Some('\''),
                    _ if marker == "#" => code.parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                }
            };
            if let Some(character) = character {
                if character.is_control() {
                    return None;
                }
                label.push(character);
                rest = tail;
                continue;
            }
            if marker == "#" && !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                return None;
            }
        }
        label.push_str(marker);
        rest = after;
    }
    label.push_str(rest);
    Some(label)
}

fn safe_label(label: &str) -> String {
    let mut out = String::new();
    for character in label.replace("\r\n", "\n").chars() {
        match character {
            '\r' | '\n' => out.push_str("<br/>"),
            '"' | '|' | '#' | '&' | '<' | '>' | '`' | '\\' | '[' | ']' | '{' | '}' | '(' | ')' => {
                write!(out, "#{};", character as u32).unwrap();
            }
            _ => out.push(character),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Direction, EdgeKind, Flowchart, Shape, pos2};
    use crate::document::Document;
    use eframe::egui::Rect;

    #[test]
    fn round_trips_visual_edits() {
        let source = "graph LR; A([等待]) --> B{Ready?}; B -.->|\"Q | A\"| C[(Store)]\n";
        let mut graph = Flowchart::parse(source).unwrap();
        graph.nodes[0].position = pos2(-50.0, 100.0);
        graph.nodes[0].label = "Start \"here\" [#1]".into();
        graph.pin_positions();
        let edited = Flowchart::parse(&graph.source()).unwrap();
        assert_eq!(edited.direction, Direction::Right);
        assert_eq!(edited.nodes[0].position, pos2(-50.0, 100.0));
        assert_eq!(edited.nodes[0].label, "Start \"here\" [#1]");
        assert_eq!(edited.nodes[0].shape, Shape::Stadium);
        assert_eq!(edited.nodes[2].shape, Shape::Cylinder);
        assert_eq!(edited.edges[1].kind, EdgeKind::Dotted);
        assert_eq!(edited.edges[1].label, "Q | A");
    }

    #[test]
    fn rejects_constructs_the_canvas_cannot_preserve() {
        for source in [
            "flowchart LR\nA---oB",
            "flowchart LR\nA-->B\nclassDef accent font-weight:bold",
            "flowchart LR\nsubgraph title\nA\nend",
            "flowchart LR\nA[\"<b>Rich text</b>\"]",
        ] {
            assert!(Flowchart::parse(source).is_err());
        }
    }

    #[test]
    fn layout_aligns_branches_even_if_nodes_are_declared_in_reverse_order() {
        let graph = Flowchart::parse("flowchart TD\nA\nB\nC\nD\nA --> D\nB --> C\n").unwrap();
        assert!(graph.nodes[0].position.x < graph.nodes[1].position.x);
        assert!(graph.nodes[3].position.x < graph.nodes[2].position.x);
    }

    #[test]
    fn density_reflows_automatic_nodes_but_preserves_manual_positions() {
        let source = "flowchart TD\nA --> B --> C\n%% mermaid-editor:position A -30 80\n";
        let mut graph = Flowchart::parse_with_density(source, 0.75).unwrap();
        let before = graph.nodes[2].position.y - graph.nodes[1].position.y;
        graph.set_density(1.45);
        assert_eq!(graph.nodes[0].position, pos2(-30.0, 80.0));
        assert!(graph.nodes[0].pinned);
        assert!(graph.nodes[2].position.y - graph.nodes[1].position.y > before);
        graph.layout();
        assert!(!graph.nodes[0].pinned);
        assert_eq!(graph.density(), 1.45);
    }

    #[test]
    fn connected_successor_uses_the_flow_direction_and_avoids_occupied_space() {
        for direction in Direction::ALL {
            let mut graph = Flowchart::parse("flowchart TD\nA[Start] --> B[Next]\n").unwrap();
            graph.direction = direction;
            graph.layout();
            let added = graph.add_connected_node(0, false);
            let new_node = &graph.nodes[added];
            assert!(
                direction
                    .forward()
                    .dot(new_node.position - graph.nodes[0].position)
                    > 0.0
            );
            let bounds = Rect::from_center_size(new_node.position, new_node.size());
            assert!(graph.nodes[..added].iter().all(|node| {
                !bounds.intersects(Rect::from_center_size(node.position, node.size()))
            }));
            assert_eq!((graph.edges[1].from, graph.edges[1].to), (0, added));
        }
    }

    #[test]
    fn loads_and_round_trips_the_brightness_ramp_document() {
        let markdown = include_str!("../test/AppoBrightnessRamp_function_flows.md");
        let document = Document::parse(markdown.into());
        assert_eq!(document.blocks.len(), 72);
        for block in &document.blocks {
            let mut graph = Flowchart::parse(&block.source)
                .unwrap_or_else(|error| panic!("Markdown line {}: {error}", block.line));
            assert!(!graph.nodes.is_empty());
            graph.nodes[0].position = pos2(25.0, -18.0);
            graph.nodes[0].pinned = true;
            let source = graph.source();
            assert_eq!(source.lines().next(), block.source.lines().next());
            assert_eq!(
                source
                    .lines()
                    .filter(|line| line.contains(":::annotation"))
                    .count(),
                block
                    .source
                    .lines()
                    .filter(|line| line.contains(":::annotation"))
                    .count()
            );
            let reopened = Flowchart::parse(&source).unwrap();
            assert_eq!(reopened.nodes[0].position, pos2(25.0, -18.0));
            assert_eq!(reopened.nodes.len(), graph.nodes.len());
            assert_eq!(reopened.edges.len(), graph.edges.len());
            for (before, after) in graph.nodes.iter().zip(&reopened.nodes) {
                assert_eq!(
                    (&before.id, &before.label, &before.class, before.shape),
                    (&after.id, &after.label, &after.class, after.shape)
                );
            }
            assert_eq!(reopened.source(), source);
        }
        let annotated = Flowchart::parse(&document.blocks[2].source).unwrap();
        let note = annotated
            .nodes
            .iter()
            .find(|node| node.id == "note1")
            .unwrap();
        let decision = annotated.nodes.iter().find(|node| node.id == "n4").unwrap();
        assert!(note.label.contains('\n'));
        assert_eq!(note.position.y, decision.position.y);
        assert!(
            note.position.x - note.size().x / 2.0 > decision.position.x + decision.size().x / 2.0
        );
        let style = annotated.node_style(note).unwrap();
        assert_eq!(style.fill.as_deref(), Some("#fff4cc"));
        assert_eq!(style.stroke_dasharray.as_deref(), Some("4 3"));
        let entities = Flowchart::parse(&document.blocks[6].source).unwrap();
        assert!(
            entities
                .nodes
                .iter()
                .any(|node| node.label.contains("channel's"))
        );
    }
}
