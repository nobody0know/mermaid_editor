use eframe::egui::{
    Color32, ColorImage, Context, FontData, FontDefinitions, Pos2, Rect, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};
use mermaid_rs_renderer::{self as mermaid, RenderOptions, render_strict};
use resvg::{tiny_skia, usvg};

use crate::{
    canvas,
    dynamic::{DynamicDiagram, Element, StateMove},
    flow::{Direction, EdgeKind, Flowchart, Shape},
    sequence_layout,
    settings::{Routing, Settings, Style},
    state_layout,
};

pub struct Renderer {
    options: usvg::Options<'static>,
    settings: Settings,
}

pub struct DiagramImage {
    pub texture: TextureHandle,
    pub size: Vec2,
    pub regions: Option<HitRegions>,
    pub state_layout: Option<mermaid::Layout>,
}

impl DiagramImage {
    pub fn new(
        ctx: &Context,
        tree: &usvg::Tree,
        regions: Option<HitRegions>,
        scale: f32,
    ) -> Result<Self, String> {
        Ok(Self {
            texture: texture(ctx, tree, scale)?,
            size: vec2(tree.size().width(), tree.size().height()),
            regions,
            state_layout: None,
        })
    }
}

impl Renderer {
    pub fn new(ctx: &Context) -> Self {
        let mut options = usvg::Options::default();
        options.fontdb_mut().load_system_fonts();
        Self::with_fonts(ctx, options)
    }

    fn with_fonts(ctx: &Context, mut options: usvg::Options<'static>) -> Self {
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
        let mut fonts = FontDefinitions::default();
        let database = options.fontdb_mut();
        let sans = ["DejaVu Sans", "Arial", "Helvetica", "Liberation Sans"];
        let name = find_font(database, &sans).map_or_else(
            || {
                database.load_font_data(fonts.font_data["Ubuntu-Light"].font.to_vec());
                "Ubuntu"
            },
            |(_, name)| name,
        );
        database.set_sans_serif_family(name);
        let serif = [
            "DejaVu Serif",
            "Times New Roman",
            "Times",
            "Liberation Serif",
        ];
        let serif_name = find_font(database, &serif).map_or(name, |(_, name)| name);
        database.set_serif_family(serif_name);
        options.font_family = name.to_owned();
        let cjk = [
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Microsoft YaHei",
            "PingFang SC",
            "WenQuanYi Zen Hei",
        ];
        if let Some((id, _)) = find_font(&options.fontdb, &cjk)
            && let Some(data) = options.fontdb.with_face_data(id, |bytes, index| {
                let mut font = FontData::from_owned(bytes.to_vec());
                font.index = index;
                font
            })
        {
            let name = "system-cjk".to_owned();
            fonts.font_data.insert(name.clone(), data.into());
            for family in fonts.families.values_mut() {
                family.push(name.clone());
            }
            ctx.set_fonts(fonts);
        }
        Self {
            options,
            settings: Settings::default(),
        }
    }

    pub fn set_preferences(&mut self, settings: Settings) {
        self.settings = settings;
    }

    pub fn accent(&self) -> Color32 {
        self.settings.style.palette().accent
    }

    pub fn render(&self, source: &str, graph: Option<&Flowchart>) -> Result<usvg::Tree, String> {
        if let Some(kind) = DynamicDiagram::kind(source) {
            let diagram = DynamicDiagram::parse(source, kind)?;
            return self.render_dynamic(&diagram).map(|(tree, _)| tree);
        }
        let options = self.render_options();
        let svg = if let Some(graph) = graph.filter(|graph| !graph.nodes.is_empty()) {
            render_flowchart(graph, options, self.settings.style, self.settings.routing)
        } else {
            render_strict(source, options).map_err(|error| error.to_string())?
        };
        usvg::Tree::from_str(&svg, &self.options).map_err(|error| error.to_string())
    }

    pub fn render_dynamic(
        &self,
        diagram: &DynamicDiagram,
    ) -> Result<(usvg::Tree, HitRegions), String> {
        self.render_dynamic_layout(diagram, self.dynamic_layout(diagram), None)
    }

    fn dynamic_options(&self) -> RenderOptions {
        let mut options = self.render_options();
        options.layout.max_label_width_chars = 32;
        options
    }

    fn render_options(&self) -> RenderOptions {
        let mut options = RenderOptions::default();
        let palette = self.settings.style.palette();
        let theme = &mut options.theme;
        theme.font_family = self.options.font_family.clone();
        theme.primary_color = hex(palette.node_fill);
        theme.primary_text_color = hex(palette.text);
        theme.primary_border_color = hex(palette.node_border);
        theme.line_color = hex(palette.edge);
        theme.secondary_color = hex(palette.node_decision);
        theme.tertiary_color = hex(palette.node_terminal);
        theme.edge_label_background = hex(palette.edge_label);
        theme.cluster_background = hex(palette.panel);
        theme.cluster_border = hex(palette.node_border);
        theme.background = hex(palette.canvas);
        theme.sequence_actor_fill = hex(palette.node_fill);
        theme.sequence_actor_border = hex(palette.node_border);
        theme.sequence_actor_line = hex(palette.edge);
        theme.sequence_note_fill = hex(palette.node_decision);
        theme.sequence_note_border = hex(palette.node_border);
        theme.sequence_activation_fill = hex(palette.node_terminal);
        theme.sequence_activation_border = hex(palette.node_border);
        theme.text_color = hex(palette.text);
        options.layout.node_spacing *= self.settings.density.scale();
        options.layout.rank_spacing *= self.settings.density.scale();
        options
    }

    pub fn dynamic_layout(&self, diagram: &DynamicDiagram) -> mermaid::Layout {
        let options = self.dynamic_options();
        mermaid::compute_layout(&diagram.graph, &options.theme, &options.layout)
    }

    pub fn render_dynamic_layout(
        &self,
        diagram: &DynamicDiagram,
        mut layout: mermaid::Layout,
        movement: Option<StateMove>,
    ) -> Result<(usvg::Tree, HitRegions), String> {
        let options = self.dynamic_options();
        let origin = if diagram.sequence() {
            sequence_layout::arrange(
                &diagram.graph,
                &mut layout,
                options.theme.font_size.max(16.0),
                self.settings.density.scale(),
            );
            Vec2::ZERO
        } else {
            state_layout::arrange(
                diagram,
                &mut layout,
                movement,
                self.settings.density.scale(),
            )
        };
        if !diagram.mirror_actors
            && let mermaid::layout::DiagramData::Sequence(data) = &mut layout.diagram
        {
            if let Some(end) = data
                .footboxes
                .iter()
                .map(|footbox| footbox.y)
                .reduce(f32::min)
            {
                layout.height = layout.height.min(end + 12.0);
            }
            data.footboxes.clear();
        }
        let dimensions = mermaid::measure_svg_dimensions(&layout, &options.layout, None);
        let offset = vec2(dimensions.viewbox_x, dimensions.viewbox_y);
        let mut nodes = Vec::new();
        let mut labels = Vec::new();
        for node in layout
            .nodes
            .values()
            .filter(|node| !node.hidden && node.anchor_subgraph.is_none())
        {
            if let Some(index) = diagram.node_index(&node.id) {
                let rect = Rect::from_min_size(
                    pos2(node.x, node.y) - offset,
                    vec2(node.width, node.height),
                );
                nodes.push((index, rect));
            }
        }
        if let mermaid::layout::DiagramData::Sequence(data) = &layout.diagram {
            for node in &data.footboxes {
                if let Some(index) = diagram.node_index(&node.id) {
                    let rect = Rect::from_min_size(
                        pos2(node.x, node.y) - offset,
                        vec2(node.width, node.height),
                    );
                    nodes.push((index, rect));
                }
            }
            let frames = sequence_layout::rendered_frames(&diagram.graph, layout.edges.len());
            for ((index, frame), rendered) in frames.into_iter().zip(&data.frames) {
                let mut text = rendered.section_labels.iter();
                for (section, branch) in frame.sections.iter().enumerate() {
                    let text = branch.label.is_some().then(|| text.next()).flatten();
                    let element = Element::Fragment(index, section);
                    if diagram.sequence_label(element).is_none() {
                        continue;
                    }
                    if let Some(label) = text {
                        let bounds = Rect::from_center_size(
                            pos2(label.x, label.y) - offset,
                            vec2(label.text.width + 8.0, label.text.height + 4.0),
                        );
                        labels.push((element, bounds));
                    }
                    let (x, y, width, height) = rendered.label_box;
                    if section == 0 {
                        let bounds = Rect::from_min_size(pos2(x, y) - offset, vec2(width, height));
                        labels.push((element, bounds));
                    } else if text.is_none()
                        && let Some(&y) = rendered.dividers.get(section - 1)
                    {
                        let bounds =
                            Rect::from_min_size(pos2(x, y - 4.0) - offset, vec2(width, 12.0));
                        labels.push((element, bounds));
                    }
                }
            }
            for (index, note) in data.notes.iter().enumerate() {
                let element = Element::Note(index);
                if diagram.sequence_label(element).is_some() {
                    let bounds = Rect::from_min_size(
                        pos2(note.x, note.y) - offset,
                        vec2(note.width, note.height),
                    );
                    labels.push((element, bounds));
                }
            }
            let groups = diagram
                .graph
                .sequence_boxes
                .iter()
                .enumerate()
                .filter(|(_, group)| {
                    group
                        .participants
                        .iter()
                        .any(|id| layout.nodes.contains_key(id))
                });
            for ((index, _), group) in groups.zip(&data.boxes) {
                let element = Element::Group(index);
                if diagram.sequence_label(element).is_some() {
                    let font = options.theme.font_size;
                    let bounds = if let Some(label) = &group.label {
                        let start = pos2(group.x + font * 0.8 - 4.0, group.y + font * 0.9 - 2.0);
                        Rect::from_min_size(
                            start - offset,
                            vec2(label.width + 8.0, label.height + 4.0),
                        )
                    } else {
                        Rect::from_min_size(
                            pos2(group.x, group.y) - offset,
                            vec2(group.width, font * 0.9),
                        )
                    };
                    labels.push((element, bounds));
                }
            }
        }
        let links = layout
            .edges
            .iter()
            .map(|edge| {
                let path = edge
                    .points
                    .iter()
                    .map(|&(x, y)| pos2(x, y) - offset)
                    .collect();
                let label = edge
                    .label
                    .as_ref()
                    .zip(edge.label_anchor)
                    .map(|(label, (x, y))| {
                        let size = if diagram.sequence() {
                            vec2(label.width + 10.0, label.height + 6.0)
                        } else {
                            state_layout::label_size(label.width, label.height)
                        };
                        Rect::from_center_size(pos2(x, y) - offset, size)
                    });
                LinkRegion { path, label }
            })
            .collect();
        let mut svg = mermaid::render_svg(&layout, &options.theme, &options.layout);
        if diagram.sequence()
            && layout
                .edges
                .iter()
                .any(|edge| edge.arrow_end_kind == Some(mermaid::EdgeArrowhead::OpenTriangle))
        {
            // The sequence renderer draws a filled marker for all arrowheads. Preserve the
            // open arrowheads of Mermaid's asynchronous messages in the exported SVG.
            for (index, edge) in layout.edges.iter().enumerate() {
                if edge.arrow_end_kind != Some(mermaid::EdgeArrowhead::OpenTriangle) {
                    continue;
                }
                let edge_id = format!("<path id=\"edge-{index}\"");
                if let Some(start) = svg.find(&edge_id)
                    && let Some(end) = svg[start..].find("/>")
                    && let Some(marker) = svg[start..start + end].find("marker-end=\"")
                {
                    let attr = start + marker + "marker-end=\"".len();
                    if let Some(len) = svg[attr..].find('"') {
                        svg.replace_range(attr..attr + len, "url(#mermaid-editor-async)");
                    }
                }
            }
            if let Some(defs) = svg.find("</defs>") {
                svg.insert_str(defs, &format!(r#"<marker id="mermaid-editor-async" viewBox="0 0 12 12" refX="10" refY="6" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 2 1 L 10 6 L 2 11" fill="none" stroke="{}" stroke-width="1.4"/></marker>"#, options.theme.line_color));
            }
        }
        let tree = usvg::Tree::from_str(&svg, &self.options).map_err(|error| error.to_string())?;
        Ok((
            tree,
            HitRegions {
                nodes,
                links,
                labels,
                origin: origin + offset,
            },
        ))
    }
}

pub struct HitRegions {
    pub nodes: Vec<(usize, Rect)>,
    pub links: Vec<LinkRegion>,
    pub labels: Vec<(Element, Rect)>,
    pub origin: Vec2,
}

pub struct LinkRegion {
    pub path: Vec<Pos2>,
    pub label: Option<Rect>,
}

impl HitRegions {
    pub fn at(&self, position: Pos2, tolerance: f32) -> Option<Element> {
        if let Some((index, _)) = self.nodes.iter().find(|(_, rect)| rect.contains(position)) {
            return Some(Element::Node(*index));
        }
        if let Some(index) = self.link_label_at(position) {
            return Some(Element::Link(index));
        }
        if let Some((element, _)) = self
            .labels
            .iter()
            .filter(|(_, rect)| rect.contains(position))
            .min_by(|(_, a), (_, b)| {
                a.center()
                    .distance_sq(position)
                    .total_cmp(&b.center().distance_sq(position))
            })
        {
            return Some(*element);
        }
        let index = self
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let distance = link
                    .path
                    .windows(2)
                    .map(|pair| canvas::distance_to_segment(position, pair[0], pair[1]))
                    .reduce(f32::min)?;
                (distance <= tolerance).then_some((index, distance))
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(index, _)| index)?;
        Some(Element::Link(index))
    }

    pub fn link_label_at(&self, position: Pos2) -> Option<usize> {
        self.links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let bounds = link.label?;
                bounds
                    .contains(position)
                    .then(|| (index, bounds.center().distance_sq(position)))
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(index, _)| index)
    }
}

fn render_flowchart(
    graph: &Flowchart,
    mut options: RenderOptions,
    style: Style,
    routing: Routing,
) -> String {
    let mut input = mermaid::Graph::new();
    let palette = style.palette();
    input.direction = match graph.direction {
        Direction::Down => mermaid::Direction::TopDown,
        Direction::Up => mermaid::Direction::BottomTop,
        Direction::Right => mermaid::Direction::LeftRight,
        Direction::Left => mermaid::Direction::RightLeft,
    };
    for node in &graph.nodes {
        use mermaid::NodeShape;
        let shape = match node.shape {
            Shape::Rectangle => NodeShape::Rectangle,
            Shape::Rounded => NodeShape::RoundRect,
            Shape::Stadium => NodeShape::Stadium,
            Shape::Diamond => NodeShape::Diamond,
            Shape::Circle => NodeShape::Circle,
            Shape::Hexagon => NodeShape::Hexagon,
            Shape::Cylinder => NodeShape::Cylinder,
            Shape::Subroutine => NodeShape::Subroutine,
            Shape::Flag => NodeShape::Asymmetric,
        };
        input.ensure_node(&node.id, Some(node.label.clone()), Some(shape));
        let mut style = graph.node_style(node).cloned().unwrap_or_default();
        style.fill.get_or_insert_with(|| {
            hex(match node.shape {
                Shape::Diamond => palette.node_decision,
                Shape::Stadium => palette.node_terminal,
                _ => palette.node_fill,
            })
        });
        input.node_styles.insert(node.id.clone(), style);
    }
    for edge in &graph.edges {
        input.edges.push(mermaid::Edge {
            from: graph.nodes[edge.from].id.clone(),
            to: graph.nodes[edge.to].id.clone(),
            label: (!edge.label.is_empty()).then(|| edge.label.clone()),
            start_label: None,
            end_label: None,
            directed: edge.kind.has_arrowhead(),
            arrow_start: edge.kind == EdgeKind::Both,
            arrow_end: edge.kind.has_arrowhead(),
            arrow_start_kind: None,
            arrow_end_kind: None,
            start_decoration: None,
            end_decoration: None,
            style: match edge.kind {
                EdgeKind::Dotted | EdgeKind::DottedLine => mermaid::EdgeStyle::Dotted,
                EdgeKind::Thick | EdgeKind::ThickLine => mermaid::EdgeStyle::Thick,
                _ => mermaid::EdgeStyle::Solid,
            },
        });
    }

    // Measure label wrapping, then use the same geometry and edge paths as the canvas.
    options.layout.max_label_width_chars = 44;
    let mut layout = mermaid::compute_layout(&input, &options.theme, &options.layout);
    let nodes: Vec<_> = graph
        .nodes
        .iter()
        .map(|node| Rect::from_center_size(node.position, node.size()))
        .collect();
    let paths = canvas::paths(graph, &nodes, 1.0, routing);
    let anchors = canvas::label_positions(graph, &nodes, &paths, 1.0);
    let mut bounds = nodes
        .iter()
        .fold(Rect::NOTHING, |total, rect| total.union(*rect));
    for ((edge, path), &anchor) in layout.edges.iter().zip(&paths).zip(&anchors) {
        for &point in path {
            bounds = bounds.union(Rect::from_min_max(point, point));
        }
        if let Some(label) = &edge.label {
            bounds = bounds.union(Rect::from_center_size(
                anchor,
                vec2(label.width + 20.0, label.height + 16.0),
            ));
        }
    }
    let bounds = bounds.expand(28.0);
    for (node, rect) in graph.nodes.iter().zip(nodes) {
        let output = layout.nodes.get_mut(&node.id).unwrap();
        let origin = rect.min - bounds.min;
        output.x = origin.x;
        output.y = origin.y;
        output.width = rect.width();
        output.height = rect.height();
    }
    for ((edge, path), anchor) in layout.edges.iter_mut().zip(paths).zip(anchors) {
        let center = anchor - bounds.min;
        edge.label_anchor = Some((center.x, center.y));
        edge.points = path
            .into_iter()
            .map(|point| {
                let offset = point - bounds.min;
                (offset.x, offset.y)
            })
            .collect();
    }
    layout.width = bounds.width();
    layout.height = bounds.height();
    let svg = mermaid::render_svg(&layout, &options.theme, &options.layout);
    preserve_flowchart_routes(&svg, &layout.edges)
}

fn preserve_flowchart_routes(svg: &str, edges: &[mermaid::layout::EdgeLayout]) -> String {
    use std::fmt::Write;

    // The renderer normally rounds every polyline. Keep the same points, corners and
    // tangents used for canvas hit-testing and labels, including the right-angle preset.
    let mut result = String::with_capacity(svg.len());
    let mut remaining = svg;
    let mut index = 0;
    while let Some(start) = remaining.find("<path id=\"edge-") {
        let path = &remaining[start..];
        let Some((tag, rest)) = path.split_once('>') else {
            break;
        };
        let Some((head, tail)) = tag.split_once(" d=\"") else {
            break;
        };
        let Some((_, tail)) = tail.split_once('"') else {
            break;
        };
        let Some(edge) = edges.get(index) else {
            break;
        };
        result.push_str(&remaining[..start]);
        result.push_str(head);
        result.push_str(" d=\"");
        for (point, &(x, y)) in edge.points.iter().enumerate() {
            let command = if point == 0 { "M" } else { " L" };
            let _ = write!(result, "{command} {x:.3},{y:.3}");
        }
        result.push('"');
        result.push_str(tail);
        result.push('>');
        remaining = rest;
        index += 1;
    }
    result.push_str(remaining);
    result
}

fn hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

fn find_font(
    db: &usvg::fontdb::Database,
    names: &[&'static str],
) -> Option<(usvg::fontdb::ID, &'static str)> {
    use usvg::fontdb::{Family, Query};
    names.iter().find_map(|&name| {
        let query = Query {
            families: &[Family::Name(name)],
            ..Default::default()
        };
        db.query(&query).map(|id| (id, name))
    })
}

fn texture(ctx: &Context, tree: &usvg::Tree, scale: f32) -> Result<TextureHandle, String> {
    let limit = ctx.input(|input| input.max_texture_side).min(2400) as f32;
    let pixmap = rasterize(tree, limit, scale)?;
    let size = [pixmap.width() as usize, pixmap.height() as usize];
    let image = ColorImage::from_rgba_premultiplied(size, pixmap.data());
    Ok(ctx.load_texture("mermaid-preview", image, TextureOptions::LINEAR))
}

pub fn svg(tree: &usvg::Tree) -> String {
    tree.to_string(&usvg::WriteOptions::default())
}

pub fn png(tree: &usvg::Tree) -> Result<Vec<u8>, String> {
    rasterize(tree, 4096.0, 2.0)?
        .encode_png()
        .map_err(|error| error.to_string())
}

fn rasterize(
    tree: &usvg::Tree,
    limit: f32,
    preferred_scale: f32,
) -> Result<tiny_skia::Pixmap, String> {
    let size = tree.size();
    let scale = preferred_scale.min(limit / size.width().max(size.height()));
    let width = (size.width() * scale).ceil().max(1.0) as u32;
    let height = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("Invalid image size")?;
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

#[cfg(test)]
mod tests {
    use super::{Context, DynamicDiagram, Element, Flowchart, Renderer, png, svg, usvg};
    use crate::{
        document::Document,
        dynamic::{StateLabelPosition, StateMove},
        settings::{Density, Routing, Settings, Style},
        state_layout,
    };
    use eframe::egui::vec2;
    use mermaid_rs_renderer::DiagramKind;

    #[test]
    fn diagram_labels_render_without_system_fonts() {
        let renderer = Renderer::with_fonts(&Context::default(), usvg::Options::default());
        let tree = usvg::Tree::from_str(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><text x="5" y="20">Hello</text></svg>"#,
            &renderer.options,
        ).unwrap();
        assert!(svg(&tree).contains("<path"));
    }

    #[test]
    fn image_exports_follow_manual_flowchart_positions() {
        let renderer = Renderer::new(&Context::default());
        let source = "flowchart LR\nA[Start] -->|Next| B{Ready?}\nB --> B\n";
        let graph = Flowchart::parse(source).unwrap();
        let original = renderer.render(source, Some(&graph)).unwrap();
        let moved = format!("{source}%% mermaid-editor:position B 1800 120\n");
        let graph = Flowchart::parse(&moved).unwrap();
        let tree = renderer.render(&moved, Some(&graph)).unwrap();
        assert!(tree.size().width() > original.size().width() + 1000.0);
        assert!(svg(&tree).contains("<path"));
        assert!(png(&tree).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn source_only_sequence_diagram_renders() {
        let renderer = Renderer::new(&Context::default());
        let source = "sequenceDiagram\n    Alice->>Bob: Hello\n";
        let tree = renderer.render(source, None).unwrap();
        assert!(svg(&tree).contains("<path"));
        assert!(tree.size().width() > 0.0 && tree.size().height() > 0.0);
    }

    #[test]
    fn preview_and_export_use_the_selected_theme_and_spacing() {
        let ctx = Context::default();
        let mut renderer = Renderer::with_fonts(&ctx, usvg::Options::default());
        let source = "sequenceDiagram\n    participant A\n    participant B\n    Note over A,B: Setup\n    A->>B: First\n    B-->>A: Second\n    A->>B: Third\n";
        renderer.set_preferences(Settings {
            style: Style::Dark,
            density: Density::Compact,
            ..Settings::default()
        });
        let compact = renderer.render(source, None).unwrap();
        renderer.set_preferences(Settings {
            style: Style::Blueprint,
            density: Density::Spacious,
            ..Settings::default()
        });
        let spacious = renderer.render(source, None).unwrap();
        assert!(spacious.size().height() > compact.size().height());
        assert!(svg(&compact).contains(&super::hex(Style::Dark.palette().canvas)));
        assert!(svg(&spacious).contains(&super::hex(Style::Blueprint.palette().canvas)));
        let flow = "flowchart TD\n    Start([Start]) --> Choice{Choice}\n";
        let graph = Flowchart::parse(flow).unwrap();
        let styled = svg(&renderer.render(flow, Some(&graph)).unwrap());
        assert!(styled.contains(&super::hex(Style::Blueprint.palette().node_decision)));
    }

    #[test]
    fn selected_routing_changes_exported_paths() {
        let source = "flowchart TD\nA --> B\n%% mermaid-editor:position A 0 0\n%% mermaid-editor:position B 180 200\n";
        let graph = Flowchart::parse(source).unwrap();
        let renderer = Renderer::with_fonts(&Context::default(), usvg::Options::default());
        let exports = Routing::ALL.map(|routing| {
            let svg =
                super::render_flowchart(&graph, renderer.render_options(), Style::Light, routing);
            usvg::Tree::from_str(&svg, &renderer.options).unwrap();
            svg.split_once("<path id=\"edge-0\"")
                .unwrap()
                .1
                .split_once(" d=\"")
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0
                .to_owned()
        });
        assert!(exports[0].matches(" L ").count() > 4);
        assert_eq!(exports[1].matches(" L ").count(), 3);
        assert_eq!(exports[2].matches(" L ").count(), 1);
    }

    #[test]
    fn a_new_nested_condition_gets_a_row_under_the_outer_condition() {
        let source = "sequenceDiagram\n    alt Outer\n        A->>B: Request\n    end\n";
        let parse = |source: &str| DynamicDiagram::parse(source, DiagramKind::Sequence).unwrap();
        let diagram = parse(source);
        let (source, line) = diagram
            .new_condition(
                source,
                mermaid_rs_renderer::ir::SequenceFrameKind::Opt,
                0,
                0,
                "Inner",
            )
            .unwrap();
        let diagram = parse(&source);
        let inner = diagram.sequence_condition_at(line).unwrap();
        let outer = diagram
            .sequence_condition_at("sequenceDiagram\n".len())
            .unwrap();
        let (_, hits) = Renderer::new(&Context::default())
            .render_dynamic(&diagram)
            .unwrap();
        let header = |element| {
            hits.labels
                .iter()
                .find_map(|(id, bounds)| (*id == element).then_some(bounds.center()))
                .unwrap()
        };
        assert!(header(outer).y < header(inner).y);
        assert_eq!(hits.at(header(inner), 3.0), Some(inner));
    }

    #[test]
    fn renders_and_exports_every_brightness_dynamic_diagram() {
        let document =
            Document::parse(include_str!("../test/AppoBrightnessRamp_dynamic_behavior.md").into());
        let renderer = Renderer::new(&Context::default());
        for block in document.blocks {
            let kind = DynamicDiagram::kind(&block.source).unwrap();
            let dynamic = DynamicDiagram::parse(&block.source, kind).unwrap();
            let (tree, hits) = renderer.render_dynamic(&dynamic).unwrap();
            assert_eq!(hits.links.len(), dynamic.graph.edges.len());
            if dynamic.sequence() {
                assert_eq!(hits.nodes.len(), 5);
                assert!(hits.labels.iter().any(|&(element, rect)| {
                    matches!(element, Element::Fragment(_, 1))
                        && hits.at(rect.center(), 4.0) == Some(element)
                }));
            }
            for (index, rect) in &hits.nodes {
                assert_eq!(hits.at(rect.center(), 4.0), Some(Element::Node(*index)));
            }
            assert!(svg(&tree).contains("<path"));
            assert!(png(&tree).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    #[test]
    fn state_render_keeps_manual_label_on_its_route_after_moving_a_node() {
        let document =
            Document::parse(include_str!("../test/AppoBrightnessRamp_dynamic_behavior.md").into());
        let source = &document.blocks[2].source;
        let parse = |source: &str| DynamicDiagram::parse(source, DiagramKind::State).unwrap();
        let renderer = Renderer::new(&Context::default());
        let diagram = parse(source);
        let normal = diagram.node_index("Normal").unwrap();
        let edge = diagram
            .graph
            .edges
            .iter()
            .rposition(|edge| edge.from == "Normal" && edge.to == "Idle")
            .unwrap();
        let position = StateLabelPosition {
            fraction: 0.32,
            normal: 8.0,
        };
        let source = diagram.move_state_label(source, edge, position).unwrap();
        let diagram = parse(&source);
        let (_, before) = renderer.render_dynamic(&diagram).unwrap();
        let delta = vec2(-180.0, 90.0);
        let moved = diagram.move_state_node(&source, normal, delta).unwrap();
        let (_, after) = renderer.render_dynamic(&parse(&moved)).unwrap();
        let center = |regions: &super::HitRegions| {
            regions
                .nodes
                .iter()
                .find(|(index, _)| *index == normal)
                .unwrap()
                .1
                .center()
                + regions.origin
        };
        assert!((center(&after) - center(&before) - delta).length() < 0.05);
        let link = &after.links[edge];
        let anchor = state_layout::label_anchor(&link.path, position).unwrap();
        assert!(anchor.distance(link.label.unwrap().center()) < 0.05);
    }

    #[test]
    fn dragging_an_initial_state_updates_its_arrow_before_save() {
        let source = "stateDiagram-v2\n    [*] --> A: Start\n    A --> [*]: Finish\n";
        let parse = |source: &str| DynamicDiagram::parse(source, DiagramKind::State).unwrap();
        let diagram = parse(source);
        let marker = diagram.node_index(&diagram.graph.edges[0].from).unwrap();
        let renderer = Renderer::new(&Context::default());
        let base = renderer.dynamic_layout(&diagram);
        let (_, before) = renderer
            .render_dynamic_layout(&diagram, base.clone(), None)
            .unwrap();
        let delta = vec2(-110.0, -55.0);
        let (_, live) = renderer
            .render_dynamic_layout(&diagram, base, Some(StateMove::Node(marker, delta)))
            .unwrap();
        let world_center = |regions: &super::HitRegions| {
            regions
                .nodes
                .iter()
                .find(|(i, _)| *i == marker)
                .unwrap()
                .1
                .center()
                + regions.origin
        };
        assert!((world_center(&live) - world_center(&before) - delta).length() < 0.05);
        let start = live.links[0].path[0] + live.origin;
        assert!(start.distance(world_center(&live)) < 20.0);
        assert!(start.distance(before.links[0].path[0] + before.origin) > 80.0);
        let source = diagram.move_state_node(source, marker, delta).unwrap();
        let (_, after) = renderer.render_dynamic(&parse(&source)).unwrap();
        assert!(world_center(&after).distance(world_center(&live)) < 0.05);
        assert!((after.links[0].path[0] + after.origin).distance(start) < 0.05);
    }

    #[test]
    fn imported_annotation_style_renders_in_images() {
        let renderer = Renderer::new(&Context::default());
        let source = "%%{init: {\"flowchart\": {\"useMaxWidth\": false}}}%%\n\
            flowchart TD\n\
            classDef annotation fill:#fff4cc,stroke:#b8860b,color:#222,stroke-dasharray:4 3\n\
            A[\"One<br/>Two\"]:::annotation -.- B[Step]\n";
        let graph = Flowchart::parse(source).unwrap();
        let tree = renderer.render(source, Some(&graph)).unwrap();
        let svg = svg(&tree);
        assert!(svg.contains("#fff4cc"));
        assert!(svg.contains("#b8860b"));
        assert!(
            svg.contains("stroke-dasharray=\"4, 3\"") || svg.contains("stroke-dasharray=\"4 3\"")
        );
        assert!(png(&tree).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
