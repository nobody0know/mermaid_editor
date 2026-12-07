use std::collections::{HashMap, HashSet};
use std::ops::Range;

use eframe::egui::{Vec2, vec2};
use mermaid_rs_renderer::ir::SequenceFrameKind;
use mermaid_rs_renderer::{self as mermaid, DiagramKind, Graph};

use crate::{
    flow::Direction,
    layout_file::{STATE_LABEL, STATE_POSITION},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Element {
    Node(usize),
    Link(usize),
    Fragment(usize, usize),
    Note(usize),
    Group(usize),
}

pub const MAX_STATE_LABEL_OFFSET: f32 = 24.0;

#[derive(Clone, Copy, PartialEq)]
pub struct StateLabelPosition {
    pub fraction: f32,
    pub normal: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum StateMove {
    Node(usize, Vec2),
    Label(usize, StateLabelPosition),
}

pub const CONDITION_KINDS: [SequenceFrameKind; 6] = [
    SequenceFrameKind::Alt,
    SequenceFrameKind::Opt,
    SequenceFrameKind::Loop,
    SequenceFrameKind::Par,
    SequenceFrameKind::Critical,
    SequenceFrameKind::Break,
];

pub fn condition_keyword(kind: SequenceFrameKind) -> &'static str {
    match kind {
        SequenceFrameKind::Alt => "alt",
        SequenceFrameKind::Opt => "opt",
        SequenceFrameKind::Loop => "loop",
        SequenceFrameKind::Par => "par",
        SequenceFrameKind::Critical => "critical",
        SequenceFrameKind::Break => "break",
        SequenceFrameKind::Rect => "rect",
    }
}

pub struct DynamicDiagram {
    pub graph: Graph,
    pub mirror_actors: bool,
    nodes: Vec<String>,
    node_sources: HashMap<String, NodeSource>,
    link_sources: Vec<Option<LinkSource>>,
    sequence_labels: HashMap<Element, SequenceLabelSource>,
    state_positions: HashMap<String, (Range<usize>, Vec2)>,
    header_end: usize,
    direction: Option<Range<usize>>,
}

struct NodeSource {
    line: Range<usize>,
    declaration: String,
}

struct LinkSource {
    line: Range<usize>,
    comment: String,
    prefix: String,
    from: String,
    operator: String,
    to: String,
    raw_label: String,
    state_label: Option<(Range<usize>, StateLabelPosition)>,
}

struct SequenceLabelSource {
    line: Range<usize>,
    head: String,
    label: String,
}

impl DynamicDiagram {
    pub fn kind(source: &str) -> Option<DiagramKind> {
        let header = source
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with("%%"))?;
        let (header, _) = split_comment(header);
        let header = header.trim_end();
        match header {
            "sequenceDiagram" => Some(DiagramKind::Sequence),
            "stateDiagram" | "stateDiagram-v2" => Some(DiagramKind::State),
            _ => None,
        }
    }

    pub fn parse(source: &str, kind: DiagramKind) -> Result<Self, String> {
        let sequence = kind == DiagramKind::Sequence;
        let mut normalized = String::with_capacity(source.len());
        let mut links = HashMap::new();
        let mut node_sources = HashMap::new();
        let mut state_positions = HashMap::new();
        let mut state_label = None;
        let mut sequence_sources = HashMap::new();
        let mut marker = "MERMAIDEDITORLABEL".to_owned();
        while source.contains(&marker) {
            marker.push('_');
        }
        let mut header_end = None;
        let mut direction = None;
        let mut nested_state = false;
        let mut offset = 0;
        for raw in source.split_inclusive('\n') {
            let line = raw.trim_end_matches(['\r', '\n']);
            let start = offset;
            offset += raw.len();
            let trimmed = line.trim_start();
            let preceding_label = state_label.take();
            if trimmed.is_empty() || trimmed.starts_with("%%") {
                if !sequence {
                    if let Some(text) = trimmed.strip_prefix(STATE_POSITION)
                        && let Some((id, delta)) = state_position(text)
                    {
                        state_positions.insert(id.to_owned(), (start..offset, delta));
                    }
                    if let Some(text) = trimmed.strip_prefix(STATE_LABEL) {
                        state_label = Some((start..offset, text));
                    }
                }
                normalized.push_str(raw);
                continue;
            }
            if header_end.is_none() {
                header_end = Some(offset);
                normalized.push_str(raw);
                continue;
            }
            let (code, comment) = split_comment(trimmed);
            let range = start..start + line.len();
            let prefix = &line[..line.len() - trimmed.len()];
            if sequence && let Some((head, label, normalized_head)) = sequence_label_parts(code) {
                let token = format!("{marker}{}", sequence_sources.len());
                let syntax = normalized_head.as_deref().unwrap_or(&head);
                normalized.push_str(&format!("{prefix}{syntax} {token}\n"));
                sequence_sources.insert(
                    token,
                    SequenceLabelSource {
                        line: range,
                        head,
                        label,
                    },
                );
                continue;
            }
            if let Some(link) = link_parts(code, sequence) {
                let (from, operator, to, label) = link;
                let token = format!("{marker}LINK{}", links.len());
                let arrow = match operator {
                    "-)" | "-x" => "->>",
                    "--)" | "--x" => "-->>",
                    other => other,
                };
                // Hide arrow-like characters in the text and keep a source identity for
                // each parsed edge, even when another edge uses unsupported edit syntax.
                normalized.push_str(&format!("{prefix}{from}{arrow}{to}: {token}\n"));
                links.insert(
                    token,
                    LinkSource {
                        line: range,
                        comment: comment.to_owned(),
                        prefix: prefix.to_owned(),
                        from: from.to_owned(),
                        operator: operator.to_owned(),
                        to: to.to_owned(),
                        raw_label: label.to_owned(),
                        state_label: preceding_label.and_then(|(line, text)| {
                            parse_state_label(text, from, operator, to)
                                .map(|position| (line, position))
                        }),
                    },
                );
                continue;
            }
            if let Some((id, declaration)) = node_declaration(code, sequence) {
                node_sources.insert(
                    id,
                    NodeSource {
                        line: range.clone(),
                        declaration,
                    },
                );
            }
            if !sequence && code.starts_with("state ") && code.trim_end().ends_with('{') {
                nested_state = true;
            }
            if !sequence && code.starts_with("direction ") && !nested_state {
                direction = Some(range);
            }
            normalized.push_str(raw);
        }
        let parsed = mermaid::parse_mermaid_strict(&normalized).map_err(|err| err.to_string())?;
        let mut graph = parsed.graph;
        let mut link_sources = Vec::with_capacity(graph.edges.len());
        for edge in &mut graph.edges {
            let Some(link) = edge.label.as_deref().and_then(|token| links.remove(token)) else {
                link_sources.push(None);
                continue;
            };
            edge.label = (!link.raw_label.is_empty()).then(|| link.raw_label.clone());
            if sequence {
                match link.operator.trim_end_matches(['+', '-']) {
                    "-)" | "--)" => {
                        edge.arrow_end_kind = Some(mermaid::EdgeArrowhead::OpenTriangle)
                    }
                    "-x" | "--x" => {
                        edge.arrow_end = false;
                        edge.end_decoration = Some(mermaid::EdgeDecoration::Cross);
                    }
                    "->" | "-->" => edge.arrow_end = false,
                    _ => {}
                }
            }
            link_sources.push(Some(link));
        }
        let sequence_labels = restore_sequence_labels(&mut graph, sequence_sources);
        let nodes = if sequence {
            graph.sequence_participants.clone()
        } else {
            let mut ids: Vec<_> = graph.nodes.keys().cloned().collect();
            ids.sort_by_key(|id| graph.node_order.get(id).copied().unwrap_or(usize::MAX));
            ids
        };
        let mirror_actors = parsed
            .init_config
            .and_then(|config| config.get("sequence")?.get("mirrorActors")?.as_bool())
            .unwrap_or(true);
        Ok(Self {
            graph,
            mirror_actors,
            nodes,
            node_sources,
            link_sources,
            sequence_labels,
            state_positions,
            header_end: header_end.unwrap_or(0),
            direction,
        })
    }

    pub fn sequence(&self) -> bool {
        self.graph.kind == DiagramKind::Sequence
    }

    pub fn title(&self) -> Option<&str> {
        self.nodes.iter().enumerate().find_map(|(index, id)| {
            if special_state(id) {
                return None;
            }
            let label = self.node_label(index).trim();
            Some(if label.is_empty() { id.as_str() } else { label })
        })
    }

    pub fn node_id(&self, index: usize) -> &str {
        &self.nodes[index]
    }

    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|candidate| candidate == id)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn node_label(&self, index: usize) -> &str {
        self.graph.nodes[self.node_id(index)]
            .label
            .split("\n---\n")
            .next()
            .unwrap_or_default()
    }

    pub fn node_editable(&self, index: usize) -> bool {
        let id = self.node_id(index);
        !special_state(id)
            && self.graph.nodes.contains_key(id)
            && (self.node_sources.contains_key(id)
                || plain_id(id) && (self.sequence() || self.graph.subgraphs.is_empty()))
    }

    pub fn link_editable(&self, index: usize) -> bool {
        self.link_source(index).is_some()
    }

    fn link_source(&self, index: usize) -> Option<&LinkSource> {
        self.link_sources.get(index)?.as_ref()
    }

    pub fn sequence_label(&self, element: Element) -> Option<(&str, &str)> {
        let source = self.sequence_source(element)?;
        let detail = match element {
            Element::Note(_) => source.head.trim_end_matches(':'),
            _ => source.head.split_whitespace().next().unwrap_or_default(),
        };
        Some((detail, &source.label))
    }

    fn sequence_source(&self, element: Element) -> Option<&SequenceLabelSource> {
        self.sequence_labels.get(&element)
    }

    pub fn sequence_condition_at(&self, line_start: usize) -> Option<Element> {
        self.sequence_labels.iter().find_map(|(&element, label)| {
            (matches!(element, Element::Fragment(..)) && label.line.start == line_start)
                .then_some(element)
        })
    }

    fn sequence_sections_at(&self, message: usize) -> Vec<(usize, usize)> {
        self.graph
            .sequence_frames
            .iter()
            .enumerate()
            .filter_map(|(frame_index, frame)| {
                let section = frame
                    .sections
                    .iter()
                    .position(|section| (section.start_idx..section.end_idx).contains(&message))?;
                Some((frame_index, section))
            })
            .collect()
    }

    pub fn condition_end_messages(&self, first: usize) -> impl Iterator<Item = usize> + '_ {
        let scope = self.sequence_sections_at(first);
        (first..self.graph.edges.len()).filter(move |&last| {
            self.sequence()
                && self.link_editable(first)
                && self.link_editable(last)
                && self.sequence_sections_at(last) == scope
        })
    }

    pub fn new_condition(
        &self,
        source: &str,
        kind: SequenceFrameKind,
        first: usize,
        last: usize,
        label: &str,
    ) -> Option<(String, usize)> {
        if !CONDITION_KINDS.contains(&kind)
            || !self.condition_end_messages(first).any(|end| end == last)
        {
            return None;
        }
        let label = encode_label(label);
        let label = label.trim();
        if label.is_empty() {
            return None;
        }
        let first = self.link_source(first)?;
        let range = first.line.start..self.link_source(last)?.line.end;
        let newline = line_ending(source);
        let mut replacement = format!(
            "{}{kind} {label}{newline}",
            first.prefix,
            kind = condition_keyword(kind)
        );
        for line in source[range.clone()].split_inclusive('\n') {
            if !line.trim().is_empty() {
                replacement.push_str("    ");
            }
            replacement.push_str(line);
        }
        replacement.push_str(&format!("{newline}{}end", first.prefix));
        let mut next = source.to_owned();
        next.replace_range(range.clone(), &replacement);
        Some((next, range.start))
    }

    pub fn branch_keyword(&self, before: usize) -> Option<&'static str> {
        let (frame, section) = *self.sequence_sections_at(before).first()?;
        let frame = &self.graph.sequence_frames[frame];
        if !self.link_editable(before) || before <= frame.sections[section].start_idx {
            return None;
        }
        match frame.kind {
            SequenceFrameKind::Alt => Some("else"),
            SequenceFrameKind::Par => Some("and"),
            SequenceFrameKind::Critical => Some("option"),
            _ => None,
        }
    }

    pub fn new_branch(&self, source: &str, before: usize, label: &str) -> Option<(String, usize)> {
        let keyword = self.branch_keyword(before)?;
        let (frame, _) = *self.sequence_sections_at(before).first()?;
        let opener = self.sequence_source(Element::Fragment(frame, 0))?;
        let line = &source[opener.line.clone()];
        let indent = &line[..line.len() - line.trim_start().len()];
        let label = encode_label(label);
        let label = label.trim();
        if label.is_empty() {
            return None;
        }
        let start = self.link_source(before)?.line.start;
        let mut next = source.to_owned();
        next.insert_str(
            start,
            &format!("{indent}{keyword} {label}{}", line_ending(source)),
        );
        Some((next, start))
    }

    pub fn state_node_movable(&self, index: usize) -> bool {
        !self.sequence()
            && self.nodes.get(index).is_some_and(|id| {
                self.graph.subgraphs.is_empty()
                    || special_state(id)
                        && !self
                            .graph
                            .subgraphs
                            .iter()
                            .any(|group| group.nodes.contains(id))
            })
    }

    pub fn state_node_offset(&self, id: &str) -> Vec2 {
        self.state_positions
            .get(id)
            .map_or(Vec2::ZERO, |(_, delta)| *delta)
    }

    pub fn state_label_position(&self, index: usize) -> Option<StateLabelPosition> {
        self.link_source(index)?
            .state_label
            .as_ref()
            .map(|(_, position)| *position)
    }

    pub fn move_state_node(&self, source: &str, index: usize, delta: Vec2) -> Option<String> {
        if !self.state_node_movable(index) || !delta.is_finite() || delta.length_sq() < 0.01 {
            return None;
        }
        let id = self.node_id(index);
        let delta = self.state_node_offset(id) + delta;
        let value = format!("    {STATE_POSITION}{id} {:.2} {:.2}", delta.x, delta.y);
        Some(if let Some((range, _)) = self.state_positions.get(id) {
            replace_line(source, range.clone(), &value)
        } else {
            append_line(source, &value)
        })
    }

    pub fn move_state_label(
        &self,
        source: &str,
        index: usize,
        position: StateLabelPosition,
    ) -> Option<String> {
        if self.sequence() || self.graph.edges.get(index)?.label.is_none() {
            return None;
        }
        let link = self.link_source(index)?;
        let value = format!(
            "{}{STATE_LABEL}{} {} {} {:.5} {:.2}",
            link.prefix, link.from, link.operator, link.to, position.fraction, position.normal,
        );
        Some(if let Some((range, _)) = &link.state_label {
            replace_line(source, range.clone(), &value)
        } else {
            let mut text = source.to_owned();
            text.insert_str(link.line.start, &format!("{value}{}", line_ending(source)));
            text
        })
    }

    pub fn manual_position(&self, element: Element) -> Option<Range<usize>> {
        match element {
            Element::Node(index) if self.state_node_movable(index) => {
                Some(self.state_positions.get(self.node_id(index))?.0.clone())
            }
            Element::Link(index) => Some(self.link_source(index)?.state_label.as_ref()?.0.clone()),
            _ => None,
        }
    }

    pub fn reset_state_position(&self, source: &str, element: Element) -> Option<String> {
        let mut text = source.to_owned();
        text.replace_range(self.manual_position(element)?, "");
        Some(text)
    }

    pub fn direction(&self) -> Direction {
        match self.graph.direction {
            mermaid::Direction::TopDown => Direction::Down,
            mermaid::Direction::BottomTop => Direction::Up,
            mermaid::Direction::LeftRight => Direction::Right,
            mermaid::Direction::RightLeft => Direction::Left,
        }
    }

    pub fn edit_direction(&self, source: &str, direction: Direction) -> String {
        let token = if direction == Direction::Down {
            "TB"
        } else {
            direction.token()
        };
        if let Some(range) = &self.direction {
            return replace_code(source, range.clone(), &format!("direction {token}"));
        }
        self.insert_after_header(source, &format!("    direction {token}"))
    }

    pub fn add_element(&self, source: &str) -> (String, String) {
        let (prefix, keyword) = if self.sequence() {
            ("P", "participant ")
        } else {
            ("S", "state ")
        };
        let id = (1..)
            .map(|index| format!("{prefix}{index}"))
            .find(|id| !self.graph.nodes.contains_key(id))
            .unwrap();
        let declaration = format!("    {keyword}{id}");
        (append_line(source, &declaration), id)
    }

    pub fn state_deletable(&self, index: usize) -> bool {
        let Some(id) = self.nodes.get(index) else {
            return false;
        };
        !self.sequence()
            && !self
                .graph
                .subgraphs
                .iter()
                .any(|group| group.id.as_ref() == Some(id))
            && self.graph.edges.iter().enumerate().all(|(index, edge)| {
                (&edge.from != id && &edge.to != id) || self.link_source(index).is_some()
            })
    }

    pub fn delete_state(&self, source: &str, index: usize) -> Option<String> {
        if !self.state_deletable(index) {
            return None;
        }
        let id = self.node_id(index);
        let mut transitions = HashMap::new();
        let mut labels = HashSet::new();
        for (index, edge) in self.graph.edges.iter().enumerate() {
            let other = if edge.from == id {
                edge.to.as_str()
            } else if edge.to == id {
                edge.from.as_str()
            } else {
                continue;
            };
            let link = self.link_source(index)?;
            transitions.insert(link.line.start, (other, link.prefix.as_str()));
            if let Some((range, _)) = &link.state_label {
                labels.insert(range.start);
            }
        }

        let rewrite = |mut keep: HashSet<&str>,
                       remove_positions: &HashSet<&str>|
         -> Option<String> {
            let mut result = String::with_capacity(source.len());
            let mut offset = 0;
            for raw in source.split_inclusive('\n') {
                let start = offset;
                offset += raw.len();
                let (code, _) = split_comment(raw.trim());
                let transition = transitions.get(&start);
                let owns_statement = state_owns_statement(code, id);
                if (transition.is_some() || owns_statement)
                    && code.trim_end().trim_end_matches(';').contains(';')
                {
                    // Source maps are line-based. Keep lines that may contain other statements intact.
                    return None;
                }
                if let Some(&(other, indent)) = transition {
                    if keep.remove(other) {
                        result.push_str(&format!("{indent}state {other}{}", line_ending(source)));
                    }
                } else if !labels.contains(&start)
                    && !state_annotation(raw, remove_positions)
                    && !owns_statement
                {
                    result.push_str(raw);
                }
            }
            Some(result)
        };

        let mut remove_positions = HashSet::from([id]);
        let draft = rewrite(HashSet::new(), &remove_positions)?;
        let parsed = Self::parse(&draft, DiagramKind::State).ok()?;
        if parsed.graph.nodes.contains_key(id)
            || parsed.graph.edges.len() + transitions.len() != self.graph.edges.len()
        {
            return None;
        }
        let mut keep = HashSet::new();
        for other in self.nodes.iter().map(String::as_str) {
            if other == id || parsed.graph.nodes.contains_key(other) {
                continue;
            }
            if special_state(other) {
                remove_positions.insert(other);
            } else if plain_id(other)
                && transitions.values().any(|&(neighbor, _)| neighbor == other)
            {
                // A link may have been the neighbor's only declaration. Recreate it
                // where the link was so that it stays in the same composite state.
                keep.insert(other);
            } else {
                return None;
            }
        }
        if keep.is_empty() && remove_positions.len() == 1 {
            return Some(draft);
        }
        rewrite(keep, &remove_positions)
    }

    pub fn add_link(&self, source: &str, from: usize, to: usize) -> Option<String> {
        if !self.link_endpoint(from) || !self.link_endpoint(to) {
            return None;
        }
        let from = self.node_id(from);
        let to = self.node_id(to);
        let link = if self.sequence() {
            format!("    {from}->>{to}: New message")
        } else {
            format!("    {from} --> {to}: New transition")
        };
        Some(append_line(source, &link))
    }

    pub fn link_endpoint(&self, index: usize) -> bool {
        let id = self.node_id(index);
        plain_id(id) && !special_state(id)
    }

    pub fn edit_label(&self, source: &str, element: Element, label: &str) -> Option<String> {
        let label = encode_label(label);
        match element {
            Element::Node(index) if self.node_editable(index) => {
                let id = self.node_id(index);
                let declaration = self.node_sources.get(id);
                let text = if self.sequence() {
                    let syntax = declaration.map_or("participant", |s| s.declaration.as_str());
                    if label.trim().is_empty() {
                        format!("{syntax} {id}")
                    } else {
                        format!("{syntax} {id} as \"{}\"", label.replace('"', "#quot;"))
                    }
                } else {
                    let label = label.replace('"', "#quot;");
                    let suffix = declaration.map_or("", |s| s.declaration.as_str());
                    format!("state \"{label}\" as {id}{suffix}")
                };
                Some(if let Some(declaration) = declaration {
                    replace_code(source, declaration.line.clone(), &text)
                } else {
                    self.insert_after_header(source, &format!("    {text}"))
                })
            }
            Element::Link(index) => {
                let link = self.link_source(index)?;
                let separator = if self.sequence() { "" } else { " " };
                let colon = if label.trim().is_empty() && !self.sequence() {
                    String::new()
                } else {
                    format!(": {label}")
                };
                let updated = format!(
                    "{}{left}{separator}{operator}{separator}{right}{colon}{}",
                    link.prefix,
                    link.comment,
                    left = link.from,
                    operator = link.operator,
                    right = link.to
                );
                let mut source = source.to_owned();
                source.replace_range(link.line.clone(), &updated);
                Some(source)
            }
            _ => {
                let entry = self.sequence_source(element)?;
                let label = label.trim();
                let replacement = match element {
                    Element::Note(_) if label.is_empty() => return None,
                    Element::Group(_) if !label.is_empty() => {
                        format!(
                            "{} \"{}\"",
                            entry.head,
                            label.replace('\\', "\\\\").replace('"', "#quot;")
                        )
                    }
                    Element::Group(_) if entry.head.contains(' ') => {
                        format!("{} \" \"", entry.head)
                    }
                    _ if label.is_empty() => entry.head.clone(),
                    _ => format!("{} {label}", entry.head),
                };
                Some(replace_code(source, entry.line.clone(), &replacement))
            }
        }
    }

    fn insert_after_header(&self, source: &str, declaration: &str) -> String {
        let mut text = source.to_owned();
        let separator = if source[..self.header_end].ends_with('\n') {
            ""
        } else {
            "\n"
        };
        text.insert_str(self.header_end, &format!("{separator}{declaration}\n"));
        text
    }
}

fn encode_label(label: &str) -> String {
    label
        .replace("\r\n", "\n")
        .replace(['\r', '\n'], "<br/>")
        .replace("%%", "#37;#37;")
}

fn append_line(source: &str, line: &str) -> String {
    let newline = line_ending(source);
    let separator = if source.ends_with('\n') { "" } else { newline };
    format!("{source}{separator}{line}{newline}")
}

fn line_ending(source: &str) -> &'static str {
    if source
        .find('\n')
        .is_some_and(|i| source[..i].ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

fn replace_line(source: &str, range: Range<usize>, line: &str) -> String {
    let end = range.start + source[range.clone()].trim_end_matches(['\r', '\n']).len();
    let mut text = source.to_owned();
    text.replace_range(range.start..end, line);
    text
}

fn state_position(input: &str) -> Option<(&str, Vec2)> {
    let (before, y) = input.trim().rsplit_once(char::is_whitespace)?;
    let (id, x) = before.trim_end().rsplit_once(char::is_whitespace)?;
    let delta = vec2(x.parse().ok()?, y.parse().ok()?);
    (!id.is_empty() && delta.is_finite()).then_some((id.trim_end(), delta))
}

fn state_annotation(line: &str, removed: &HashSet<&str>) -> bool {
    line.trim_start()
        .strip_prefix(STATE_POSITION)
        .and_then(state_position)
        .is_some_and(|(id, _)| removed.contains(id))
}

fn state_owns_statement(code: &str, id: &str) -> bool {
    let code = code.trim_end().trim_end_matches(';').trim_end();
    if let Some((alias, _)) = node_declaration(code, false) {
        return alias == id;
    }
    if let Some(target) = code.strip_prefix("style ") {
        return target.split_whitespace().next() == Some(id);
    }
    let (target, declared) = if let Some(target) = code.strip_prefix("state ") {
        if target.contains('{') || target.contains('}') {
            return false;
        }
        (target.trim_start(), true)
    } else if code
        .get(..13)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("note left of "))
    {
        (code[13..].trim_start(), false)
    } else if code
        .get(..14)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("note right of "))
    {
        (code[14..].trim_start(), false)
    } else {
        (code, false)
    };
    let quoted = target
        .strip_prefix('"')
        .and_then(|target| target.split_once('"'));
    let rest = if let Some((_, rest)) = quoted.filter(|(target, _)| *target == id) {
        Some(rest)
    } else {
        target.strip_prefix(id)
    };
    let Some(rest) = rest else {
        return false;
    };
    let rest = rest.trim_start();
    if let Some(annotation) = rest.strip_prefix(":::") {
        return declared || annotation.contains(':');
    }
    rest.starts_with(':') || declared && (rest.is_empty() || rest.starts_with("<<"))
}

fn parse_state_label(
    input: &str,
    from: &str,
    operator: &str,
    to: &str,
) -> Option<StateLabelPosition> {
    let mut fields = input.split_whitespace();
    if fields.next()? != from || fields.next()? != operator || fields.next()? != to {
        return None;
    }
    let fraction: f32 = fields.next()?.parse().ok()?;
    let normal: f32 = fields.next()?.parse().ok()?;
    ((0.0..=1.0).contains(&fraction)
        && normal.abs() <= MAX_STATE_LABEL_OFFSET
        && fields.next().is_none())
    .then_some(StateLabelPosition { fraction, normal })
}

fn sequence_label_parts(code: &str) -> Option<(String, String, Option<String>)> {
    let code = code.trim_end();
    let (keyword, rest) = code.split_once(' ').unwrap_or((code, ""));
    let rest = rest.trim();
    match keyword.to_ascii_lowercase().as_str() {
        "alt" | "else" | "opt" | "loop" | "par" | "and" | "critical" | "option" | "break" => {
            Some((keyword.to_owned(), unquote(rest).to_owned(), None))
        }
        "note" => {
            let (target, label) = rest.split_once(':')?;
            let lower = target.to_ascii_lowercase();
            if label.trim().is_empty()
                || !["left of ", "right of ", "over "].iter().any(|&prefix| {
                    lower.starts_with(prefix) && !lower[prefix.len()..].trim().is_empty()
                })
            {
                return None;
            }
            let colon = code.find(':')?;
            Some((code[..=colon].to_owned(), label.trim().to_owned(), None))
        }
        "box" => {
            let end = if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
                let end = rest[1..].find(quote)? + 2;
                if !rest[end..].is_empty() && !rest[end..].starts_with(char::is_whitespace) {
                    return None;
                }
                end
            } else {
                rest.find(char::is_whitespace).unwrap_or(rest.len())
            };
            let (first, label) = rest.split_at(end);
            let label = label.trim();
            if first.contains('\\') {
                return None;
            }
            let token = unquote(first).to_ascii_lowercase();
            let color = !label.is_empty()
                || token == "transparent"
                || ["#", "rgb(", "rgba(", "hsl(", "hsla("]
                    .iter()
                    .any(|&prefix| token.starts_with(prefix));
            // Put the marker after the existing title. The renderer can then handle its
            // quoting and the ambiguous one-word color/title syntax as usual.
            let (head, normalized_head) = if color {
                (format!("{keyword} {first}"), code.to_owned())
            } else {
                (keyword.to_owned(), format!("{keyword} transparent {first}"))
            };
            Some((head, String::new(), Some(normalized_head)))
        }
        _ => None,
    }
}

fn unquote(text: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(text) = text
            .strip_prefix(quote)
            .and_then(|text| text.strip_suffix(quote))
        {
            return text;
        }
    }
    text
}

fn restore_sequence_labels(
    graph: &mut Graph,
    mut pending: HashMap<String, SequenceLabelSource>,
) -> HashMap<Element, SequenceLabelSource> {
    let mut sources = HashMap::new();
    // The renderer decides which frame or branch owns each token, including nested frames
    // with identical message ranges. Replace tokens before measurement or rendering.
    let mut restore = |element, label: &mut Option<String>| {
        let Some(text) = label.as_deref() else {
            return;
        };
        let (raw, token) = text.rsplit_once(' ').unwrap_or(("", text));
        if let Some(mut source) = pending.remove(token) {
            if matches!(element, Element::Group(_)) && !raw.trim().is_empty() {
                source.label = raw.to_owned();
            }
            *label = (!source.label.trim().is_empty()).then(|| source.label.clone());
            sources.insert(element, source);
        }
    };
    for (frame, entry) in graph.sequence_frames.iter_mut().enumerate() {
        for (section, entry) in entry.sections.iter_mut().enumerate() {
            restore(Element::Fragment(frame, section), &mut entry.label);
        }
    }
    for (index, entry) in graph.sequence_notes.iter_mut().enumerate() {
        let mut label = Some(std::mem::take(&mut entry.label));
        restore(Element::Note(index), &mut label);
        entry.label = label.unwrap_or_default();
    }
    for (index, entry) in graph.sequence_boxes.iter_mut().enumerate() {
        restore(Element::Group(index), &mut entry.label);
    }
    sources
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
}

pub fn special_state(id: &str) -> bool {
    id.starts_with("__start_") || id.starts_with("__end_")
}

fn node_declaration(code: &str, sequence: bool) -> Option<(String, String)> {
    if sequence {
        let (keyword, rest) = code.trim_end().split_once(char::is_whitespace)?;
        if !matches!(
            keyword.to_ascii_lowercase().as_str(),
            "participant" | "actor" | "boundary" | "control" | "entity" | "database"
        ) {
            return None;
        }
        let id = rest.split_whitespace().next()?;
        return plain_id(id).then(|| (id.to_owned(), keyword.to_owned()));
    }
    if let Some(rest) = code.trim_end().strip_prefix("state \"") {
        let (_, alias) = rest.split_once('"')?;
        let tail = alias.trim().strip_prefix("as ")?.trim();
        let (id, suffix) = tail
            .find(":::")
            .map_or((tail, ""), |index| tail.split_at(index));
        return plain_id(id.trim()).then(|| (id.trim().to_owned(), suffix.to_owned()));
    }
    if let Some(id) = code.trim_end().strip_prefix("state ")
        && plain_id(id)
    {
        return Some((id.to_owned(), String::new()));
    }
    let id = code.trim_end();
    plain_id(id).then(|| (id.to_owned(), String::new()))
}

fn link_parts(code: &str, sequence: bool) -> Option<(&str, &str, &str, &str)> {
    let (connection, label) = code
        .trim_end()
        .split_once(':')
        .unwrap_or((code.trim_end(), ""));
    let operator_start = connection.find(['-', '<', '.'])?;
    let from = connection[..operator_start].trim_end();
    let tail = &connection[operator_start..];
    let operators: &[&str] = if sequence {
        &[
            "-->>+", "-->>-", "->>+", "->>-", "-->+", "-->-", "->+", "->-", "<--+", "<-+", "-->>",
            "->>", "--)", "-)", "--x", "-x", "-->", "->", "<--", "<-",
        ]
    } else {
        &["<-->", "<--", "-->", "<->", "->", "<-", "..>", "<.."]
    };
    let operator = operators
        .iter()
        .copied()
        .find(|operator| tail.starts_with(operator))?;
    let to = tail[operator.len()..].trim();
    let endpoint = |id| plain_id(id) || !sequence && matches!(id, "[*]" | "*");
    (endpoint(from) && endpoint(to)).then_some((from, operator, to, label.trim()))
}

fn split_comment(line: &str) -> (&str, &str) {
    let mut quoted = None;
    for (offset, character) in line.char_indices() {
        if let Some(quote) = quoted {
            if character == quote {
                quoted = None;
            }
            continue;
        }
        if character == '"'
            || character == '\'' && (offset == 0 || line[..offset].ends_with(char::is_whitespace))
        {
            quoted = Some(character);
        }
        if line[offset..].starts_with("%%") {
            return (&line[..offset], &line[line[..offset].trim_end().len()..]);
        }
    }
    (line, "")
}

fn replace_code(source: &str, range: Range<usize>, replacement: &str) -> String {
    let before = &source[range.clone()];
    let trimmed = before.trim_start();
    let (_, comment) = split_comment(trimmed);
    let mut text = source.to_owned();
    text.replace_range(
        range,
        &format!(
            "{}{replacement}{comment}",
            &before[..before.len() - trimmed.len()]
        ),
    );
    text
}

#[cfg(test)]
mod tests {
    use super::{DynamicDiagram, Element, StateLabelPosition};
    use crate::{document::Document, flow::Direction};
    use eframe::egui::vec2;
    use mermaid_rs_renderer::ir::SequenceFrameKind;
    use mermaid_rs_renderer::{DiagramKind, EdgeArrowhead};

    #[test]
    fn deleting_a_state_preserves_neighbors_and_removes_its_layout() {
        let source = "stateDiagram-v2\r\n    %% Keep this comment\r\n    state \"Waiting\" as A\r\n    A: An optional description\r\n    note right of A: A note for the deleted state\r\n    [*] --> A\r\n    %% mermaid-editor:state-label A --> B 0.5 10\r\n    A --> B: Continue\r\n    A --> A: Retry\r\n    C --> A\r\n    %% mermaid-editor:state-position A 1 2\r\n    %% mermaid-editor:state-position __start_root__ 3 4\r\n    %% mermaid-editor:state-position B 5 6\r\n    D --> E: Unrelated\r\n";
        let diagram = DynamicDiagram::parse(source, DiagramKind::State).unwrap();
        let deleted = diagram
            .delete_state(source, diagram.node_index("A").unwrap())
            .unwrap();
        assert_eq!(
            deleted,
            "stateDiagram-v2\r\n    %% Keep this comment\r\n    state B\r\n    state C\r\n    %% mermaid-editor:state-position B 5 6\r\n    D --> E: Unrelated\r\n"
        );
        let reopened = DynamicDiagram::parse(&deleted, DiagramKind::State).unwrap();
        assert_eq!(reopened.node_count(), 4);
        assert_eq!(reopened.graph.edges.len(), 1);
        assert_eq!(reopened.state_node_offset("B"), vec2(5.0, 6.0));
    }

    #[test]
    fn brightness_sample_preserves_messages_frames_and_state_transitions() {
        let document = sample();
        assert_eq!(document.blocks.len(), 3);
        let diagrams: Vec<_> = document
            .blocks
            .iter()
            .map(|block| {
                DynamicDiagram::parse(&block.source, DynamicDiagram::kind(&block.source).unwrap())
                    .unwrap()
            })
            .collect();
        assert_eq!(diagrams[0].title(), Some("媒体调用方 / Media caller"));
        assert_eq!(diagrams[0].node_count(), 5);
        assert_eq!(diagrams[0].graph.edges.len(), 13);
        assert_eq!(diagrams[0].graph.sequence_frames.len(), 5);
        assert!(!diagrams[0].mirror_actors);
        assert_eq!(diagrams[1].graph.edges.len(), 13);
        assert_eq!(diagrams[1].graph.sequence_frames.len(), 6);
        assert_eq!(
            diagrams[1]
                .graph
                .edges
                .iter()
                .filter(|edge| edge.arrow_end_kind == Some(EdgeArrowhead::OpenTriangle))
                .count(),
            2
        );
        assert_eq!(diagrams[2].title(), Some("无活动渐变 / No active ramp"));
        assert_eq!(diagrams[2].graph.edges.len(), 12);
        assert_eq!(
            diagrams[2]
                .graph
                .edges
                .iter()
                .filter(|edge| edge.from == edge.to)
                .count(),
            3
        );
        for diagram in &diagrams {
            assert!((0..diagram.graph.edges.len()).all(|index| diagram.link_editable(index)));
        }
    }

    #[test]
    fn dynamic_edits_preserve_the_surrounding_mermaid_and_markdown() {
        let document = sample();
        let sources: Vec<_> = document
            .blocks
            .iter()
            .map(|block| block.source.as_str())
            .collect();
        let sequence = DynamicDiagram::parse(sources[1], DiagramKind::Sequence).unwrap();
        let index = sequence
            .graph
            .edges
            .iter()
            .position(|edge| edge.to == "P")
            .unwrap();
        let edited = sequence
            .edit_label(sources[1], Element::Link(index), "通知 / Notify\n保持异步")
            .unwrap();
        assert!(edited.contains("A-)P: 通知 / Notify<br/>保持异步"));
        assert!(edited.contains("A-)T: xTaskNotifyGive(media_task)"));
        assert!(edited.contains("opt DLP 播放任务句柄非空"));
        let state = DynamicDiagram::parse(sources[2], DiagramKind::State).unwrap();
        let idle = state.node_index("Idle").unwrap();
        let state_with_label = state
            .edit_label(sources[2], Element::Node(idle), "空闲 / Idle")
            .unwrap();
        let state_edited = state.edit_direction(&state_with_label, Direction::Left);
        let updated = document
            .updated(&[sources[0], &edited, &state_edited])
            .unwrap();
        assert_eq!(updated.blocks[0].source, sources[0]);
        let parsed = DynamicDiagram::parse(&updated.blocks[2].source, DiagramKind::State).unwrap();
        assert_eq!(parsed.direction(), Direction::Left);
        assert_eq!(parsed.graph.nodes["Idle"].label, "空闲 / Idle");
        assert_eq!(parsed.graph.edges.len(), 12);
    }

    #[test]
    fn sequence_conditions_notes_and_groups_edit_their_own_source_lines() {
        let source = "sequenceDiagram\n\
            box lightblue Client team\n\
            participant A\n\
            end\n\
            participant B\n\
            alt Outer condition\n\
                opt Inner condition\n\
                    A->>B: Request\n\
                end\n\
            else %% fallback comment\n\
                B-->>A: Retry\n\
            end\n\
            Note over A,B: Follow-up\n";
        let parse = |source: &str| DynamicDiagram::parse(source, DiagramKind::Sequence).unwrap();
        let diagram = parse(source);
        assert_eq!(
            diagram.sequence_label(Element::Fragment(0, 0)),
            Some(("opt", "Inner condition"))
        );
        assert_eq!(
            diagram.sequence_label(Element::Fragment(1, 0)),
            Some(("alt", "Outer condition"))
        );
        let edited = diagram
            .edit_label(source, Element::Fragment(1, 1), "Try again")
            .unwrap();
        assert!(edited.contains("else Try again %% fallback comment"));
        assert!(edited.contains("opt Inner condition"));
        let diagram = parse(&edited);
        let edited = diagram
            .edit_label(&edited, Element::Note(0), "Handled\nby B")
            .unwrap();
        assert!(edited.contains("Note over A,B: Handled<br/>by B"));
        let diagram = parse(&edited);
        let edited = diagram
            .edit_label(&edited, Element::Group(0), "New group")
            .unwrap();
        let diagram = parse(&edited);
        assert_eq!(
            diagram.graph.sequence_boxes[0].color.as_deref(),
            Some("lightblue")
        );
        assert_eq!(
            diagram.graph.sequence_boxes[0].label.as_deref(),
            Some("New group")
        );
    }

    #[test]
    fn adds_a_nested_condition_and_splits_an_existing_branch() {
        let source = "sequenceDiagram\r\n    alt Main\r\n        A->>B: One\r\n        A->>B: Two\r\n    else Other\r\n        B->>A: Three\r\n    end\r\n    B->>A: Four\r\n";
        let parse = |source: &str| DynamicDiagram::parse(source, DiagramKind::Sequence).unwrap();
        let diagram = parse(source);
        assert_eq!(
            diagram.condition_end_messages(0).collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert!(
            diagram
                .new_condition(source, SequenceFrameKind::Opt, 1, 2, "Crosses else")
                .is_none()
        );
        assert!(
            diagram
                .new_branch(source, 0, "Empty first branch")
                .is_none()
        );
        let (branched, line) = diagram.new_branch(source, 1, "Fallback").unwrap();
        let diagram = parse(&branched);
        assert!(branched.contains("    else Fallback\r\n        A->>B: Two"));
        let branch = diagram.sequence_condition_at(line).unwrap();
        assert_eq!(diagram.sequence_label(branch), Some(("else", "Fallback")));
        let (wrapped, line) = diagram
            .new_condition(&branched, SequenceFrameKind::Opt, 1, 1, "Retry")
            .unwrap();
        let diagram = parse(&wrapped);
        let condition = diagram.sequence_condition_at(line).unwrap();
        assert_eq!(diagram.sequence_label(condition), Some(("opt", "Retry")));
        assert!(wrapped.contains("        opt Retry\r\n            A->>B: Two\r\n        end"));
        assert_eq!(diagram.graph.edges.len(), 4);
        assert!(wrapped.ends_with("    B->>A: Four\r\n"));
    }

    #[test]
    fn state_positions_round_trip_with_distinct_parallel_transitions() {
        let document = sample();
        let source = &document.blocks[2].source;
        let state = DynamicDiagram::parse(source, DiagramKind::State).unwrap();
        let normal = state.node_index("Normal").unwrap();
        let mut parallel = state
            .graph
            .edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| edge.from == "Normal" && edge.to == "Idle");
        let original = parallel.next().unwrap().0;
        let selected = parallel.next().unwrap().0;
        let delta = vec2(-125.0, 50.0);
        let position = StateLabelPosition {
            fraction: 0.31,
            normal: -6.0,
        };
        let edited = state.move_state_node(source, normal, delta).unwrap();
        let parsed = DynamicDiagram::parse(&edited, DiagramKind::State).unwrap();
        let edited = parsed
            .move_state_label(&edited, selected, position)
            .unwrap();
        let saved = document
            .updated(&[
                &document.blocks[0].source,
                &document.blocks[1].source,
                &edited,
            ])
            .unwrap();
        let source = &saved.blocks[2].source;
        let parsed = DynamicDiagram::parse(source, DiagramKind::State).unwrap();
        assert_eq!(parsed.state_node_offset("Normal"), delta);
        assert!(parsed.state_label_position(original).is_none());
        assert_eq!(
            parsed.state_label_position(selected).unwrap().normal,
            position.normal
        );
        let reset = parsed
            .reset_state_position(source, Element::Link(selected))
            .unwrap();
        let parsed = DynamicDiagram::parse(&reset, DiagramKind::State).unwrap();
        assert!(parsed.state_label_position(selected).is_none());
        assert_eq!(parsed.state_node_offset("Normal"), delta);
    }

    #[test]
    fn new_elements_and_links_keep_diagram_specific_syntax() {
        for (kind, source) in [
            (DiagramKind::State, "stateDiagram-v2\n    state A\n"),
            (
                DiagramKind::Sequence,
                "sequenceDiagram\n    participant A\n",
            ),
        ] {
            let diagram = DynamicDiagram::parse(source, kind).unwrap();
            let (edited, id) = diagram.add_element(source);
            let added = DynamicDiagram::parse(&edited, kind).unwrap();
            let with_link = added
                .add_link(
                    &edited,
                    added.node_index("A").unwrap(),
                    added.node_index(&id).unwrap(),
                )
                .unwrap();
            let reopened = DynamicDiagram::parse(&with_link, kind).unwrap();
            assert_eq!(reopened.graph.edges[0].from, "A");
            assert_eq!(reopened.graph.edges[0].to, id);
        }
    }

    fn sample() -> Document {
        Document::parse(include_str!("../test/AppoBrightnessRamp_dynamic_behavior.md").to_owned())
    }
}
