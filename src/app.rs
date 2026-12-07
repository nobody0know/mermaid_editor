use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align, Color32, Context, Frame, Key, Layout, Margin, Modifiers, RichText, ScrollArea,
    Stroke, TextEdit, ViewportCommand, pos2, vec2,
};
use mermaid_rs_renderer::ir::SequenceFrameKind;

use crate::{
    canvas::{Action, Canvas, Selection},
    document::{Document, write_file},
    dynamic::{
        CONDITION_KINDS, DynamicDiagram, Element, StateMove, condition_keyword, special_state,
    },
    dynamic_canvas::{self, DynamicCanvas},
    flow::{Direction, EdgeKind, Flowchart, Shape},
    layout_file::{self, LayoutFile},
    locale::Language,
    preview::{self, DiagramImage, Renderer},
    settings::{Density, Settings, Style},
};

const IDLE_TIME: Duration = Duration::from_millis(650);
const DEMO: &str = "# Order approval\n\nReview incoming orders before fulfillment.\n\n```mermaid\nflowchart LR\n    A([Order received]) --> B[Review order]\n    B --> C{Approved?}\n    C -->|Yes| D([Send to fulfillment])\n    C -.->|No| E[Request changes]\n```\n\n## Notifications\n\n```mermaid\nsequenceDiagram\n    participant C as Customer\n    participant S as Order service\n    C->>S: Submit order\n    S-->>C: Send confirmation\n```\n";
const NEW_DOCUMENT: &str = "# Untitled\n\n```mermaid\nflowchart LR\n```\n";

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Canvas,
    Source,
    Preview,
}

enum ConditionTarget {
    Fragment {
        kind: SequenceFrameKind,
        last: usize,
    },
    Branch,
}

struct ConditionDraft {
    target: ConditionTarget,
    label: String,
}

struct Diagram {
    source: String,
    density: Density,
    graph: Result<Flowchart, String>,
    dynamic: Option<Result<DynamicDiagram, String>>,
    view: View,
    canvas: Canvas,
    dynamic_canvas: DynamicCanvas,
    dynamic_label: Option<(Element, String)>,
    condition_draft: Option<ConditionDraft>,
    dynamic_link: Option<usize>,
    selected: Option<Selection>,
    connecting: Option<usize>,
    previous: Vec<String>,
    next: Vec<String>,
    last_typing: Option<Instant>,
}

impl Diagram {
    fn new(source: String, density: Density) -> Self {
        let graph = Flowchart::parse_with_density(&source, density.scale());
        let dynamic =
            DynamicDiagram::kind(&source).map(|kind| DynamicDiagram::parse(&source, kind));
        let view = if graph.is_ok() || dynamic.as_ref().is_some_and(Result::is_ok) {
            View::Canvas
        } else {
            View::Source
        };
        Self {
            source,
            density,
            graph,
            dynamic,
            view,
            canvas: Canvas::default(),
            dynamic_canvas: DynamicCanvas::default(),
            dynamic_label: None,
            condition_draft: None,
            dynamic_link: None,
            selected: None,
            connecting: None,
            previous: vec![],
            next: vec![],
            last_typing: None,
        }
    }

    fn title(&self, language: Language) -> &str {
        if let Some(title) = self
            .dynamic
            .as_ref()
            .and_then(|diagram| diagram.as_ref().ok())
            .and_then(DynamicDiagram::title)
        {
            return title;
        }
        if let Some(node) = self
            .graph
            .as_ref()
            .ok()
            .and_then(|graph| graph.nodes.first())
        {
            let label = node.label.trim();
            return if label.is_empty() { &node.id } else { label };
        }

        self.source
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with("%%"))
            .unwrap_or_else(|| language.text("Empty diagram"))
    }

    fn change_graph<T>(&mut self, change: impl FnOnce(&mut Flowchart) -> T) -> Option<T> {
        let graph = self.graph.as_mut().ok()?;
        let result = change(graph);
        let source = graph.source();
        self.record_source(source);
        Some(result)
    }

    fn change_layout(&mut self, change: impl FnOnce(&mut Flowchart)) {
        if let Ok(graph) = &mut self.graph {
            change(graph);
            let source = graph.update_position_source(&self.source);
            self.record_source(source);
        }
    }

    fn record_source(&mut self, source: String) -> bool {
        let changed = source != self.source;
        if changed {
            push_history(
                &mut self.previous,
                std::mem::replace(&mut self.source, source),
            );
            self.next.clear();
            self.last_typing = None;
        }
        changed
    }

    fn edit_source(&mut self, before: String) {
        let now = Instant::now();
        if self
            .last_typing
            .is_none_or(|last| now.duration_since(last) >= IDLE_TIME)
            || !self.next.is_empty()
        {
            push_history(&mut self.previous, before);
        }
        self.next.clear();
        self.last_typing = Some(now);
        self.reparse();
    }

    fn undo(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.next, &mut self.previous)
        } else {
            (&mut self.previous, &mut self.next)
        };
        if let Some(source) = from.pop() {
            push_history(to, std::mem::replace(&mut self.source, source));
            self.last_typing = None;
            self.reparse();
        }
    }

    fn reparse(&mut self) {
        self.graph = Flowchart::parse_with_density(&self.source, self.density.scale());
        self.reparse_dynamic();
        self.canvas = Canvas::default();
        self.dynamic_canvas = DynamicCanvas::default();
        self.dynamic_label = None;
        self.condition_draft = None;
        self.dynamic_link = None;
        self.selected = None;
        self.connecting = None;
    }

    fn reparse_dynamic(&mut self) {
        self.dynamic = DynamicDiagram::kind(&self.source)
            .map(|kind| DynamicDiagram::parse(&self.source, kind));
    }

    fn change_dynamic(&mut self, source: String) {
        if self.record_source(source) {
            self.reparse_dynamic();
        }
    }

    fn pick_dynamic(&mut self, selection: Option<Element>) {
        self.dynamic_label = None;
        self.condition_draft = None;
        if let Some(from) = self.dynamic_link.take()
            && let Some(Element::Node(to)) = selection
            && let Some(Ok(dynamic)) = &self.dynamic
            && let Some(source) = dynamic.add_link(&self.source, from, to)
        {
            let index = dynamic.graph.edges.len();
            self.change_dynamic(source);
            self.dynamic_canvas.selection = Some(Element::Link(index));
            self.dynamic_canvas.fit();
        } else {
            self.dynamic_canvas.selection = selection;
        }
    }

    fn dynamic_action(&mut self, action: dynamic_canvas::Action) {
        let Some(Ok(dynamic)) = &self.dynamic else {
            return;
        };
        let (selection, source) = match action {
            dynamic_canvas::Action::Select(selection) => {
                self.pick_dynamic(selection);
                return;
            }
            dynamic_canvas::Action::Move(StateMove::Node(index, delta)) => (
                Element::Node(index),
                dynamic.move_state_node(&self.source, index, delta),
            ),
            dynamic_canvas::Action::Move(StateMove::Label(index, position)) => (
                Element::Link(index),
                dynamic.move_state_label(&self.source, index, position),
            ),
        };
        if let Some(source) = source {
            self.change_dynamic(source);
        }
        if self.dynamic_canvas.selection != Some(selection) {
            self.dynamic_label = None;
        }
        self.dynamic_canvas.selection = Some(selection);
    }

    fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.canvas.cancel_drag();
            self.dynamic_canvas.cancel_drag();
            self.condition_draft = None;
            self.connecting = None;
            self.dynamic_link = None;
            self.last_typing = None;
        }
    }

    fn add(&mut self, position: Option<egui::Pos2>) {
        let added = self.change_graph(|graph| {
            let position = position
                .unwrap_or_else(|| {
                    let step = graph.direction.forward()
                        * if graph.direction.horizontal() {
                            215.0
                        } else {
                            128.0
                        };
                    graph
                        .nodes
                        .last()
                        .map_or(pos2(0.0, 0.0), |node| node.position + step)
                })
                .clamp(pos2(-1e6, -1e6), pos2(1e6, 1e6));
            let added = graph.add_node(position, Shape::Rectangle);
            graph.pin_positions();
            added
        });
        self.selected = added.map(Selection::Node);
        self.connecting = None;
        if position.is_none() {
            self.canvas.fit = true;
        }
    }

    fn delete_selection(&mut self) {
        if let Some(selection) = self.selected {
            self.delete(selection);
        } else if let Some(Element::Node(index)) = self.dynamic_canvas.selection {
            self.delete_state(index);
        }
    }

    fn delete_state(&mut self, index: usize) {
        let Some(Ok(dynamic)) = &self.dynamic else {
            return;
        };
        let Some(source) = dynamic.delete_state(&self.source, index) else {
            return;
        };
        self.change_dynamic(source);
        self.dynamic_canvas.selection = None;
        self.dynamic_canvas.fit();
        self.dynamic_label = None;
        self.dynamic_link = None;
    }

    fn delete(&mut self, selection: Selection) {
        self.selected = None;
        self.canvas.cancel_drag();
        self.connecting = None;
        self.change_graph(|graph| {
            match selection {
                Selection::Node(i) => graph.remove_node(i),
                Selection::Edge(i) => {
                    graph.edges.remove(i);
                }
            }
            graph.pin_positions();
        });
    }

    fn start_connection(&mut self, from: usize) {
        self.selected = Some(Selection::Node(from));
        self.connecting = Some(from);
    }

    fn canvas_action(&mut self, action: Action) {
        match action {
            Action::Select(Some(Selection::Node(to))) if self.connecting.is_some() => {
                let from = self.connecting.take().unwrap();
                let index = self.change_graph(|graph| {
                    let index = graph.add_connection(from, to);
                    graph.pin_positions();
                    index
                });
                self.selected = index.map(Selection::Edge);
            }
            Action::Select(selection) => {
                self.connecting = None;
                self.selected = selection;
            }
            Action::Move(index, position) => {
                self.change_layout(|graph| {
                    graph.nodes[index].position = position;
                    graph.nodes[index].pinned = true;
                });
                self.selected = Some(Selection::Node(index));
            }
            Action::Add(position) => self.add(Some(position)),
            Action::AddConnected { node, incoming } => {
                let added = self.change_graph(|graph| {
                    let added = graph.add_connected_node(node, incoming);
                    graph.pin_positions();
                    added
                });
                self.connecting = None;
                self.selected = added.map(Selection::Node);
                if let Some(added) = added {
                    self.canvas.reveal(added);
                }
            }
            Action::ConnectFrom(node) => self.start_connection(node),
            Action::DeleteNode(node) => self.delete(Selection::Node(node)),
        }
    }
}

fn push_history(history: &mut Vec<String>, source: String) {
    const HISTORY_LIMIT: usize = 80;
    if history.len() == HISTORY_LIMIT {
        history.remove(0);
    }
    history.push(source);
}

#[cfg(target_os = "linux")]
fn refresh_ime_commit_cursor(events: &mut Vec<egui::Event>) {
    use egui::{Event, ImeEvent};

    let is_commit = |event: &Event| matches!(event, Event::Ime(ImeEvent::Commit(_)));
    if !events.iter().any(is_commit) {
        return;
    }
    for event in std::mem::take(events) {
        if is_commit(&event) {
            // Linux IMEs may commit text without any preedit. egui checks the saved
            // IME cursor on commit, so snapshot the current insertion point or selection.
            events.push(Event::Ime(ImeEvent::Enabled));
        }
        events.push(event);
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Diagram, Element, Selection};
    use crate::layout_file::LayoutFile;
    use eframe::egui::pos2;

    #[test]
    fn deleting_the_last_state_can_be_undone_and_redone() {
        let source = "stateDiagram-v2\n    state S1\n";
        let mut diagram = Diagram::new(source.into(), Default::default());
        diagram.dynamic_canvas.selection = Some(Element::Node(0));
        diagram.delete_selection();
        assert!(diagram.dynamic_canvas.selection.is_none());
        assert_eq!(diagram.source, "stateDiagram-v2\n");
        assert_eq!(
            diagram
                .dynamic
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .node_count(),
            0
        );
        diagram.undo(false);
        assert_eq!(diagram.source, source);
        diagram.undo(true);
        assert_eq!(diagram.source, "stateDiagram-v2\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ime_commits_without_preedit_append_chinese_at_the_current_cursor() {
        use eframe::egui::{self, Event, ImeEvent};

        let ctx = egui::Context::default();
        let id = egui::Id::new("node-label");
        let mut label = "步骤：".to_owned();
        let mut frame = |mut input: egui::RawInput| {
            super::refresh_ime_commit_cursor(&mut input.events);
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut label).id(id));
                });
            });
        };
        ctx.memory_mut(|memory| memory.request_focus(id));
        frame(egui::RawInput::default());
        frame(egui::RawInput {
            events: vec![
                Event::Ime(ImeEvent::Disabled),
                Event::Ime(ImeEvent::Commit("开始".into())),
                Event::Ime(ImeEvent::Disabled),
                Event::Ime(ImeEvent::Commit("播放".into())),
                Event::Ime(ImeEvent::Disabled),
            ],
            ..Default::default()
        });
        assert_eq!(label, "步骤：开始播放");
    }

    #[test]
    fn moving_a_flowchart_node_preserves_the_mermaid_statements() {
        let source = "graph TD\n  A[Start]-->B[Move me]-->C[Done]\n  %% Keep this comment\n";
        let mut diagram = Diagram::new(source.into(), Default::default());
        diagram.canvas_action(Action::Move(1, pos2(40.0, 80.0)));
        let (sources, _) = LayoutFile::split(&[&diagram.source]);
        assert_eq!(sources[0], source);
        assert!(
            diagram
                .source
                .contains("%% mermaid-editor:position B 40.00 80.00")
        );
        diagram.undo(false);
        assert_eq!(diagram.source, source);
    }

    #[test]
    fn adding_a_connected_node_can_be_undone_in_one_step() {
        let source = "flowchart LR\nA[Start] --> B[Next]\n";
        let mut diagram = Diagram::new(source.into(), Default::default());
        diagram.canvas_action(Action::AddConnected {
            node: 0,
            incoming: true,
        });
        assert!(diagram.selected == Some(Selection::Node(2)));
        let graph = diagram.graph.as_ref().unwrap();
        assert_eq!((graph.edges[1].from, graph.edges[1].to), (2, 0));
        assert!(graph.nodes[2].position.x < graph.nodes[0].position.x);
        let edited = diagram.source.clone();
        diagram.undo(false);
        assert_eq!(diagram.source, source);
        assert_eq!(diagram.graph.as_ref().unwrap().nodes.len(), 2);
        assert_eq!(diagram.graph.as_ref().unwrap().edges.len(), 1);
        diagram.undo(true);
        assert_eq!(diagram.source, edited);
    }
}

enum Pending {
    Open,
    OpenPath(PathBuf),
    New,
    Close,
}

#[derive(Clone, Copy)]
enum Export {
    Mermaid,
    Svg,
    Png,
}

impl Export {
    fn extension(self) -> &'static str {
        match self {
            Self::Mermaid => "mmd",
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }
}

struct RasterPreview {
    source: String,
    image: Result<DiagramImage, String>,
}

pub struct Editor {
    path: Option<PathBuf>,
    name: String,
    document: Document,
    saved_sources: Vec<String>,
    saved_layout: Option<Vec<u8>>,
    diagrams: Vec<Diagram>,
    active: usize,
    generation: u64,
    notice: Result<String, String>,
    pending: Option<Pending>,
    closing: bool,
    renderer: Renderer,
    preview: Option<RasterPreview>,
    settings: Settings,
    settings_draft: Option<Settings>,
}

impl Editor {
    pub fn new(ctx: &Context, path: Option<PathBuf>) -> Self {
        let settings = Settings::load();
        setup_style(ctx, settings.style);
        ctx.send_viewport_cmd(ViewportCommand::Title(
            settings.language.text("Mermaid Editor").into(),
        ));
        let mut renderer = Renderer::new(ctx);
        renderer.set_preferences(settings);
        let mut editor = Self {
            path: None,
            name: String::new(),
            document: Document::parse(String::new()),
            saved_sources: vec![],
            saved_layout: None,
            diagrams: vec![],
            active: 0,
            generation: 0,
            notice: Ok(String::new()),
            pending: None,
            closing: false,
            renderer,
            preview: None,
            settings,
            settings_draft: None,
        };
        editor.load(Document::parse(DEMO.into()), None, "Order approval.md");
        if let Some(path) = path {
            editor.open(path);
        }
        editor
    }

    fn load(&mut self, document: Document, path: Option<PathBuf>, name: &str) {
        let mut layout = LayoutFile::default();
        self.saved_layout = None;
        self.notice = Ok(String::new());
        if let Some(path) = &path {
            let companion = layout_file::companion_path(path);
            match layout_file::read(&companion) {
                Ok(Some(bytes)) => {
                    if let Some(decoded) = LayoutFile::decode(&bytes) {
                        layout = decoded;
                    } else {
                        self.notice = Err(format!(
                            "Could not read {}: Unsupported layout file",
                            companion.display()
                        ));
                    }
                    self.saved_layout = Some(bytes);
                }
                Ok(None) => {}
                Err(error) => {
                    self.notice = Err(format!("Could not read {}: {error}", companion.display()));
                }
            }
        }
        self.saved_sources = layout.sources(&document);
        self.diagrams = self
            .saved_sources
            .iter()
            .map(|source| Diagram::new(source.clone(), self.settings.density))
            .collect();
        self.document = document;
        self.path = path;
        self.name = name.into();
        self.active = 0;
        self.preview = None;
        self.generation += 1;
    }

    fn apply_settings(&mut self, ctx: &Context, settings: Settings) {
        if settings.density != self.settings.density {
            for diagram in &mut self.diagrams {
                diagram.density = settings.density;
                if let Ok(graph) = &mut diagram.graph {
                    graph.set_density(settings.density.scale());
                    diagram.canvas.fit = true;
                }
                diagram.dynamic_canvas.fit();
            }
        }
        if settings.style != self.settings.style
            || settings.density != self.settings.density
            || settings.routing != self.settings.routing
        {
            self.preview = None;
            self.renderer.set_preferences(settings);
        }
        if settings.style != self.settings.style {
            setup_style(ctx, settings.style);
        }
        if settings.language != self.settings.language {
            ctx.send_viewport_cmd(ViewportCommand::Title(
                settings.language.text("Mermaid Editor").into(),
            ));
        }
        self.settings = settings;
        ctx.request_repaint();
    }

    fn settings_dialog(&mut self, ctx: &Context) {
        let Some(draft) = &mut self.settings_draft else {
            return;
        };
        let saved = self.settings;
        let lang = draft.language;
        let mut apply = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("settings-dialog")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(lang.text("Settings"));
            ui.add_space(8.0);
            draft.show(ui);
            let lang = draft.language;
            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                apply = ui
                    .add_enabled(*draft != saved, egui::Button::new(lang.text("Apply")))
                    .clicked();
                cancel = ui.button(lang.text("Cancel")).clicked();
            });
            if let Err(error) = &self.notice
                && error.starts_with("Could not save settings:")
            {
                ui.colored_label(saved.style.palette().error, lang.notice(error));
            }
        });
        if apply {
            let draft = *draft;
            match draft.save() {
                Ok(()) => {
                    self.notice = Ok("Settings saved".into());
                    self.apply_settings(ctx, draft);
                    self.settings_draft = None;
                }
                Err(error) => self.notice = Err(format!("Could not save settings: {error}")),
            }
        } else if cancel || modal.should_close() {
            self.settings_draft = None;
        }
    }

    fn open(&mut self, path: PathBuf) {
        match fs::read_to_string(&path) {
            Ok(text) => {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                self.load(Document::parse(text), Some(path), &name);
            }
            Err(error) => self.notice = Err(format!("Could not open {}: {error}", path.display())),
        }
    }

    fn dirty(&self) -> bool {
        self.diagrams
            .iter()
            .zip(&self.saved_sources)
            .any(|(diagram, saved)| &diagram.source != saved)
    }

    fn file_dialog(&self) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .and_then(|path| fs::canonicalize(path).ok())
        {
            dialog = dialog.set_directory(directory);
        }
        dialog
    }

    fn save(&mut self, save_as: bool) -> bool {
        let path = if let Some(path) = self.path.as_ref().filter(|_| !save_as) {
            path.clone()
        } else {
            let Some(path) = self
                .file_dialog()
                .add_filter("Markdown", &["md", "markdown"])
                .set_file_name(&self.name)
                .save_file()
            else {
                return false;
            };
            path
        };
        let sources: Vec<&str> = self
            .diagrams
            .iter()
            .map(|diagram| diagram.source.as_str())
            .collect();
        let (updated, layout) = if self.settings.separate_layout {
            let (clean, layout) = LayoutFile::split(&sources);
            let clean: Vec<_> = clean.iter().map(String::as_str).collect();
            (self.document.updated(&clean), layout)
        } else {
            (self.document.updated(&sources), LayoutFile::default())
        };
        let document = match updated {
            Ok(document) => document,
            Err(error) => {
                self.notice = Err(error);
                return false;
            }
        };
        let same_path = self.path.as_deref().is_some_and(|current| {
            current == path.as_path()
                || fs::canonicalize(current)
                    .ok()
                    .zip(fs::canonicalize(&path).ok())
                    .is_some_and(|(current, target)| current == target)
        });
        match layout_file::save(
            &path,
            &document,
            same_path.then_some(&self.document),
            self.saved_layout.as_deref(),
            &layout,
        ) {
            Ok(bytes) => self.saved_layout = bytes,
            Err(error) => {
                self.notice = Err(error);
                return false;
            }
        }
        self.saved_sources = layout.sources(&document);
        for (diagram, saved) in self.diagrams.iter_mut().zip(&self.saved_sources) {
            if &diagram.source != saved {
                diagram.source.clone_from(saved);
                diagram.reparse_dynamic();
            }
        }
        self.document = document;
        self.name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.notice = Ok(format!("Saved {}", path.display()));
        self.path = Some(path);
        true
    }

    fn export(&mut self, kind: Export) {
        let Some(diagram) = self.diagrams.get(self.active) else {
            return;
        };
        let contents = match kind {
            Export::Mermaid => Ok(diagram.source.as_bytes().to_vec()),
            Export::Svg => self
                .renderer
                .render(&diagram.source, diagram.graph.as_ref().ok())
                .map(|tree| preview::svg(&tree).into_bytes()),
            Export::Png => self
                .renderer
                .render(&diagram.source, diagram.graph.as_ref().ok())
                .and_then(|tree| preview::png(&tree)),
        };
        let contents = match contents {
            Ok(contents) => contents,
            Err(error) => {
                self.notice = Err(format!("Export failed: {error}"));
                return;
            }
        };
        let stem = Path::new(&self.name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let extension = kind.extension();
        let name = format!("{stem}-diagram-{}.{extension}", self.active + 1);
        if let Some(path) = self
            .file_dialog()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(name)
            .save_file()
        {
            self.notice = write_file(&path, &contents)
                .map(|_| format!("Exported {}", path.display()))
                .map_err(|error| format!("Could not export {}: {error}", path.display()));
        }
    }

    fn request(&mut self, ctx: &Context, action: Pending) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.perform(ctx, action);
        }
    }

    fn perform(&mut self, ctx: &Context, action: Pending) {
        match action {
            Pending::Open => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("Markdown", &["md", "markdown", "mdown", "mkd"])
                    .pick_file()
                {
                    self.open(path);
                }
            }
            Pending::OpenPath(path) => self.open(path),
            Pending::New => self.load(Document::parse(NEW_DOCUMENT.into()), None, "Untitled.md"),
            Pending::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        let consume = |modifiers, key| ctx.input_mut(|input| input.consume_key(modifiers, key));
        if consume(Modifiers::COMMAND, Key::O) {
            self.request(ctx, Pending::Open);
        }
        if consume(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S) {
            self.save(true);
        } else if consume(Modifiers::COMMAND, Key::S) {
            self.save(false);
        }
        if let Some(diagram) = self.diagrams.get_mut(self.active) {
            if ctx.wants_keyboard_input() && diagram.view != View::Source {
                return;
            }
            if consume(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z)
                || consume(Modifiers::COMMAND, Key::Y)
            {
                diagram.undo(true);
            } else if consume(Modifiers::COMMAND, Key::Z) {
                diagram.undo(false);
            }
            if diagram.view == View::Canvas && !diagram.canvas.menu_open() {
                if consume(Modifiers::NONE, Key::Escape) {
                    diagram.connecting = None;
                    diagram.selected = None;
                    diagram.dynamic_canvas.cancel_drag();
                    diagram.dynamic_canvas.selection = None;
                    diagram.dynamic_label = None;
                    diagram.condition_draft = None;
                    diagram.dynamic_link = None;
                }
                if consume(Modifiers::NONE, Key::Delete) || consume(Modifiers::NONE, Key::Backspace)
                {
                    diagram.delete_selection();
                }
                if diagram.graph.is_ok() && consume(Modifiers::NONE, Key::N) {
                    diagram.add(None);
                }
            }
        }
    }

    fn top_bar(&mut self, ctx: &Context) {
        let settings = self.settings;
        let lang = settings.language;
        let palette = settings.style.palette();
        egui::TopBottomPanel::top("header")
            .frame(panel_frame(settings.style, palette.node_fill, 17, 11))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (square, _) =
                        ui.allocate_exact_size(vec2(33.0, 33.0), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(square, 8_u8, palette.accent);
                    let icon = accent_text(palette.accent);
                    let points = [
                        square.min + vec2(10.0, 11.0),
                        square.min + vec2(22.0, 15.0),
                        square.min + vec2(12.0, 24.0),
                    ];
                    painter.line_segment([points[0], points[1]], Stroke::new(1.5, icon));
                    painter.line_segment([points[1], points[2]], Stroke::new(1.5, icon));
                    for point in points {
                        painter.circle_filled(point, 2.8, icon);
                    }
                    ui.label(
                        RichText::new(lang.text("Mermaid Editor"))
                            .size(18.0)
                            .strong(),
                    );
                    ui.separator();
                    if ui
                        .button(lang.text("Open…"))
                        .on_hover_text(lang.text("Open Markdown (Ctrl/⌘+O)"))
                        .clicked()
                    {
                        self.request(ctx, Pending::Open);
                    }
                    if ui.button(lang.text("New")).clicked() {
                        self.request(ctx, Pending::New);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(lang.text("Settings")).clicked() {
                            self.settings_draft = Some(settings);
                        }
                        let enabled = !self.diagrams.is_empty();
                        let mut export = None;
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.menu_button(lang.text("Export"), |ui| {
                                for (kind, name) in [
                                    (Export::Mermaid, "Mermaid (.mmd)"),
                                    (Export::Svg, "Vector image (.svg)"),
                                    (Export::Png, "Raster image (.png)"),
                                ] {
                                    if ui.button(lang.text(name)).clicked() {
                                        export = Some(kind);
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                if ui.button(lang.text("Copy Mermaid source")).clicked() {
                                    ctx.copy_text(self.diagrams[self.active].source.clone());
                                    self.notice = Ok("Copied Mermaid source".into());
                                    ui.close();
                                }
                            });
                        });
                        if let Some(kind) = export {
                            self.export(kind);
                        }
                        if ui.button(lang.text("Save as…")).clicked() {
                            self.save(true);
                        }
                        if primary(ui, lang.text("Save Markdown"), settings.style)
                            .on_hover_text("Ctrl/⌘+S")
                            .clicked()
                        {
                            self.save(false);
                        }
                    });
                });
            });
    }

    fn navigator(&mut self, ctx: &Context) {
        let lang = self.settings.language;
        let palette = self.settings.style.palette();
        egui::SidePanel::left("document")
            .exact_width(218.0)
            .resizable(false)
            .frame(panel_frame(self.settings.style, palette.panel, 14, 16))
            .show(ctx, |ui| {
                ui.add(egui::Label::new(RichText::new(&self.name).size(17.0).strong()).truncate())
                    .on_hover_text(
                        self.path
                            .as_ref()
                            .map_or_else(|| self.name.clone(), |path| path.display().to_string()),
                    );
                let summary = lang.diagram_count(self.diagrams.len());
                ui.label(RichText::new(summary).small().color(palette.muted));
                ui.add_space(13.0);
                ui.separator();
                ui.add_space(8.0);
                ScrollArea::vertical().show(ui, |ui| {
                    for (index, (diagram, block)) in
                        self.diagrams.iter().zip(&self.document.blocks).enumerate()
                    {
                        let dirty = diagram.source != block.source;
                        let title = diagram.title(lang);
                        let row_title = title.replace('\n', " ");
                        let prefix = if dirty { "• " } else { "" };
                        let button = egui::Button::selectable(
                            self.active == index,
                            format!("{prefix}{row_title}"),
                        )
                        .min_size(vec2(ui.available_width(), 31.0))
                        .wrap();
                        if ui.add(button).on_hover_text(title).clicked() && self.active != index {
                            self.active = index;
                            self.preview = None;
                        }
                        ui.label(
                            RichText::new(lang.line_number(block.line))
                                .small()
                                .color(palette.muted),
                        );
                        ui.add_space(8.0);
                    }
                });
            });
    }

    fn status_bar(&self, ctx: &Context) {
        let lang = self.settings.language;
        let palette = self.settings.style.palette();
        egui::TopBottomPanel::bottom("status")
            .frame(panel_frame(self.settings.style, palette.panel, 15, 7))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (status, color) = match &self.notice {
                        Err(error) => (lang.notice(error), palette.error),
                        Ok(message) => (lang.notice(message), palette.muted),
                    };
                    if !status.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(status.as_ref()).small().color(color))
                                .truncate(),
                        )
                        .on_hover_text(status);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(diagram) = self.diagrams.get(self.active)
                            && diagram.view == View::Canvas
                            && diagram.graph.is_ok()
                        {
                            ui.label(
                                RichText::new(format!(
                                    "{}%",
                                    (diagram.canvas.zoom * 100.0).round()
                                ))
                                .small()
                                .color(palette.muted),
                            );
                        }
                        if self.dirty() {
                            ui.label(
                                RichText::new(lang.text("Unsaved changes"))
                                    .small()
                                    .color(palette.accent),
                            );
                        }
                    });
                });
            });
    }

    fn inspector(&mut self, ctx: &Context) {
        let settings = self.settings;
        let Some(diagram) = self.diagrams.get_mut(self.active) else {
            return;
        };
        if diagram.view != View::Canvas
            || (diagram.graph.is_err() && !diagram.dynamic.as_ref().is_some_and(Result::is_ok))
        {
            return;
        }
        egui::SidePanel::right("inspector")
            .exact_width(212.0)
            .resizable(false)
            .frame(panel_frame(
                settings.style,
                settings.style.palette().panel,
                14,
                16,
            ))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    if diagram.graph.is_ok() {
                        show_inspector(ui, diagram, settings);
                    } else {
                        show_dynamic_inspector(ui, diagram, settings);
                    }
                });
            });
    }

    fn workspace(&mut self, ctx: &Context) {
        let settings = self.settings;
        let lang = settings.language;
        let palette = settings.style.palette();
        egui::CentralPanel::default().frame(Frame::NONE.fill(palette.node_fill)).show(ctx, |ui| {
            let Some(diagram) = self.diagrams.get_mut(self.active) else {
                empty_state(ui, settings, "No Mermaid diagrams", "Open Markdown containing a fenced mermaid code block, or create a new document.");
                return;
            };
            Frame::new().inner_margin(Margin::symmetric(13, 9)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (view, title) in [(View::Canvas, "Canvas"), (View::Source, "Source"), (View::Preview, "Preview")] {
                        if ui.selectable_label(diagram.view == view, lang.text(title)).clicked() { diagram.set_view(view); }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(!diagram.next.is_empty(), egui::Button::new(lang.text("Redo"))).clicked() { diagram.undo(true); }
                        if ui.add_enabled(!diagram.previous.is_empty(), egui::Button::new(lang.text("Undo"))).clicked() { diagram.undo(false); }
                    });
                });
            });
            ui.separator();
            match diagram.view {
                View::Canvas => {
                    match &diagram.graph {
                        Ok(graph) => {
                            let action = ui.push_id(("canvas", self.generation, self.active), |ui| {
                                diagram.canvas.show(ui, graph, diagram.selected, diagram.connecting, settings)
                            }).inner;
                            if let Some(action) = action {
                                diagram.canvas_action(action);
                                ctx.request_repaint();
                            }
                        }
                        Err(error) => {
                            match &diagram.dynamic {
                                Some(Ok(dynamic)) if !dynamic.sequence() && dynamic.node_count() == 0 && dynamic.graph.subgraphs.is_empty() => {
                                    empty_state(ui, settings, "No states", "Use Add state to create a state.");
                                }
                                Some(Ok(dynamic)) => {
                                    let image = diagram_image(&mut self.preview, &self.renderer, ctx, &diagram.source, None, Some(dynamic));
                                    match image {
                                        Ok(image) => {
                                            let action = ui.push_id(("dynamic-canvas", self.generation, self.active), |ui| {
                                                diagram.dynamic_canvas.show(ui, image, &self.renderer, dynamic, diagram.dynamic_link.is_some())
                                            }).inner;
                                            if let Some(action) = action {
                                                diagram.dynamic_action(action);
                                                ctx.request_repaint();
                                            }
                                        }
                                        Err(error) => empty_state(ui, settings, "Canvas unavailable", error),
                                    }
                                }
                                Some(Err(error)) => empty_state(ui, settings, "Canvas unavailable", error),
                                None => empty_state(ui, settings, "Canvas unavailable", error),
                            }
                        }
                    }
                }
                View::Source => {
                    let mut before = diagram.source.clone();
                    let id = egui::Id::new(("source", self.generation, self.active));
                    ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                        let response = ui.add_sized(ui.available_size(), TextEdit::multiline(&mut diagram.source)
                            .id(id).code_editor().frame(false).margin(Margin::same(15)).desired_width(f32::INFINITY));
                        if response.changed() && diagram.source != before { diagram.edit_source(std::mem::take(&mut before)); }
                    });
                }
                View::Preview => {
                    let dynamic = diagram.dynamic.as_ref().and_then(|diagram| diagram.as_ref().ok());
                    match diagram_image(&mut self.preview, &self.renderer, ctx, &diagram.source, diagram.graph.as_ref().ok(), dynamic) {
                        Ok(image) => {
                            let size = image.texture.size_vec2();
                            let available = (ui.available_size() - vec2(48.0, 48.0)).max(vec2(1.0, 1.0));
                            let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
                            let rect = egui::Rect::from_center_size(ui.available_rect_before_wrap().center(), size * scale);
                            ui.painter().image(image.texture.id(), rect, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        Err(error) => empty_state(ui, settings, "Preview unavailable", error),
                    }
                }
            }
        });
    }

    fn confirm_discard(&mut self, ctx: &Context) {
        if self.pending.is_none() {
            return;
        }
        let mut choice = None;
        let settings = self.settings;
        let lang = settings.language;
        egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
            ui.heading(lang.text("Save your changes?"));
            ui.label(lang.text("This Markdown document has unsaved diagram edits."));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, lang.text("Save"), settings.style).clicked() {
                    choice = Some(true);
                }
                if ui.button(lang.text("Discard")).clicked() {
                    choice = Some(false);
                }
                if ui.button(lang.text("Cancel")).clicked() {
                    self.pending = None;
                }
            });
            if let Err(error) = &self.notice {
                ui.colored_label(settings.style.palette().error, lang.notice(error));
            }
        });
        if let Some(save) = choice
            && (!save || self.save(false))
            && let Some(action) = self.pending.take()
        {
            self.perform(ctx, action);
        }
    }
}

impl eframe::App for Editor {
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut egui::RawInput) {
        refresh_ime_commit_cursor(&mut input.events);
    }

    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if !self.closing && self.dirty() && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
        if self.pending.is_none() && self.settings_draft.is_none() {
            self.shortcuts(ctx);
            if let Some(path) = ctx.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .find_map(|file| file.path.clone())
            }) {
                self.request(ctx, Pending::OpenPath(path));
            }
        }
        self.top_bar(ctx);
        self.status_bar(ctx);
        self.navigator(ctx);
        self.inspector(ctx);
        self.workspace(ctx);
        if self.pending.is_none() {
            self.settings_dialog(ctx);
        }
        self.confirm_discard(ctx);
    }
}

fn diagram_image<'a>(
    cache: &'a mut Option<RasterPreview>,
    renderer: &Renderer,
    ctx: &Context,
    source: &str,
    graph: Option<&Flowchart>,
    dynamic: Option<&DynamicDiagram>,
) -> &'a Result<DiagramImage, String> {
    if cache
        .as_ref()
        .is_none_or(|preview| preview.source != source)
    {
        let image = if let Some(dynamic) = dynamic {
            let layout = renderer.dynamic_layout(dynamic);
            let (render_layout, state_layout) = if dynamic.sequence() {
                (layout, None)
            } else {
                (layout.clone(), Some(layout))
            };
            renderer
                .render_dynamic_layout(dynamic, render_layout, None)
                .and_then(|(tree, hits)| {
                    let mut image = DiagramImage::new(ctx, &tree, Some(hits), 2.0)?;
                    image.state_layout = state_layout;
                    Ok(image)
                })
        } else {
            renderer
                .render(source, graph)
                .and_then(|tree| DiagramImage::new(ctx, &tree, None, 2.0))
        };
        *cache = Some(RasterPreview {
            source: source.to_owned(),
            image,
        });
    }
    &cache.as_ref().unwrap().image
}

fn show_dynamic_inspector(ui: &mut egui::Ui, diagram: &mut Diagram, settings: Settings) {
    let lang = settings.language;
    let palette = settings.style.palette();
    let Some(Ok(dynamic)) = &diagram.dynamic else {
        return;
    };
    let sequence = dynamic.sequence();
    let (title, nodes, links) = if sequence {
        ("Sequence diagram", "participants", "messages")
    } else {
        ("State diagram", "nodes", "transitions")
    };
    ui.label(RichText::new(lang.text(title)).size(17.0).strong());
    ui.label(
        RichText::new(lang.element_counts(
            dynamic.node_count(),
            nodes,
            dynamic.graph.edges.len(),
            links,
        ))
        .small()
        .color(palette.muted),
    );
    ui.add_space(10.0);
    let add = if sequence {
        "+ Add participant"
    } else {
        "+ Add state"
    };
    if primary(ui, lang.text(add), settings.style).clicked() {
        let (source, id) = dynamic.add_element(&diagram.source);
        diagram.change_dynamic(source);
        diagram.dynamic_canvas.selection = diagram
            .dynamic
            .as_ref()
            .and_then(|dynamic| dynamic.as_ref().ok())
            .and_then(|dynamic| dynamic.node_index(&id))
            .map(Element::Node);
        diagram.dynamic_label = None;
        diagram.condition_draft = None;
        diagram.dynamic_link = None;
        diagram.dynamic_canvas.fit();
        return;
    }
    if ui.button(lang.text("Fit canvas")).clicked() {
        diagram.dynamic_canvas.fit_all();
    }
    if !sequence && dynamic.graph.subgraphs.is_empty() {
        let mut direction = dynamic.direction();
        Combo::show(
            ui,
            "state-direction",
            lang.text("Direction"),
            lang.text(direction.label()),
            Direction::ALL,
            |value| lang.text(value.label()),
            &mut direction,
        );
        if direction != dynamic.direction() {
            let source = dynamic.edit_direction(&diagram.source, direction);
            diagram.change_dynamic(source);
            diagram.dynamic_canvas.fit();
            return;
        }
    }
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    let Some(selection) = diagram.dynamic_canvas.selection else {
        diagram.dynamic_label = None;
        let help = if sequence {
            "Select a message to add a condition. Select a label to edit it. Ctrl/⌘ + scroll to zoom."
        } else if dynamic.graph.subgraphs.is_empty() {
            "Drag a state or an initial/final marker to move it. Drag a label along its transition."
        } else {
            "Drag a label along its transition. Composite states use automatic layout. Drag the background to pan and scroll to zoom."
        };
        ui.label(RichText::new(lang.text(help)).color(palette.muted));
        return;
    };
    let (kind, detail, label, editable) = match selection {
        Element::Node(index) if index < dynamic.node_count() => {
            let id = dynamic.node_id(index);
            let kind = match id {
                _ if sequence => "Participant",
                id if id.starts_with("__start_") => "Initial state",
                id if id.starts_with("__end_") => "Final state",
                _ => "State",
            };
            let display = if !sequence && special_state(id) {
                "[*]"
            } else {
                id
            };
            (
                kind,
                display.to_owned(),
                dynamic.node_label(index),
                dynamic.node_editable(index),
            )
        }
        Element::Link(index) if index < dynamic.graph.edges.len() => {
            let link = &dynamic.graph.edges[index];
            let short = |id: &str| {
                if crate::dynamic::special_state(id) {
                    "[*]".to_owned()
                } else {
                    id.to_owned()
                }
            };
            let kind = if sequence { "Message" } else { "Transition" };
            (
                kind,
                format!("{} → {}", short(&link.from), short(&link.to)),
                link.label.as_deref().unwrap_or_default(),
                dynamic.link_editable(index),
            )
        }
        element => {
            let Some((detail, label)) = dynamic.sequence_label(element) else {
                diagram.dynamic_canvas.selection = None;
                diagram.dynamic_label = None;
                return;
            };
            let kind = match element {
                Element::Fragment(..) => "Fragment condition",
                Element::Note(_) => "Note",
                Element::Group(_) => "Participant group",
                _ => unreachable!(),
            };
            (kind, detail.to_owned(), label, true)
        }
    };
    ui.label(RichText::new(lang.text(kind)).strong());
    ui.label(
        RichText::new(detail)
            .monospace()
            .small()
            .color(palette.muted),
    );
    if let Element::Node(index) = selection
        && dynamic.state_deletable(index)
        && ui
            .button(RichText::new(lang.text("Delete state")).color(palette.error))
            .clicked()
    {
        diagram.delete_state(index);
        return;
    }
    if !sequence
        && dynamic.manual_position(selection).is_some()
        && ui.button(lang.text("Reset position")).clicked()
        && let Some(source) = dynamic.reset_state_position(&diagram.source, selection)
    {
        diagram.change_dynamic(source);
        return;
    }
    let text = label
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n");
    if !editable {
        if !text.is_empty() {
            ui.label(text);
        }
        return;
    }
    if diagram
        .dynamic_label
        .as_ref()
        .is_none_or(|(element, _)| *element != selection)
    {
        diagram.dynamic_label = Some((selection, text.clone()));
    }
    let (_, draft) = diagram.dynamic_label.as_mut().unwrap();
    ui.add(
        TextEdit::multiline(draft)
            .desired_width(f32::INFINITY)
            .desired_rows(3)
            .hint_text(lang.text("Label")),
    );
    if ui
        .add_enabled(
            *draft != text && (!matches!(selection, Element::Note(_)) || !draft.trim().is_empty()),
            egui::Button::new(lang.text("Apply label")),
        )
        .clicked()
        && let Some(source) = dynamic.edit_label(&diagram.source, selection, draft)
    {
        diagram.change_dynamic(source);
        diagram.dynamic_label = None;
        return;
    }
    if sequence && let Element::Link(index) = selection {
        show_sequence_condition_editor(ui, diagram, index, lang);
        return;
    }
    if let Element::Node(index) = selection
        && dynamic.link_endpoint(index)
    {
        if diagram.dynamic_link == Some(index) {
            ui.colored_label(
                palette.accent,
                lang.text(if sequence {
                    "Select the recipient"
                } else {
                    "Select the target state"
                }),
            );
            if ui.button(lang.text("Cancel connection")).clicked() {
                diagram.dynamic_link = None;
            }
        } else if ui
            .button(lang.text(if sequence {
                "Add message to…"
            } else {
                "Add transition to…"
            }))
            .clicked()
        {
            diagram.dynamic_link = Some(index);
        }
    }
}

fn show_sequence_condition_editor(
    ui: &mut egui::Ui,
    diagram: &mut Diagram,
    first: usize,
    lang: Language,
) {
    let Some(Ok(dynamic)) = &diagram.dynamic else {
        return;
    };
    let branch = dynamic.branch_keyword(first);
    if diagram.condition_draft.is_none() {
        let target = if ui.button(lang.text("+ Add condition…")).clicked() {
            Some(ConditionTarget::Fragment {
                kind: SequenceFrameKind::Alt,
                last: first,
            })
        } else if let Some(keyword) = branch
            && ui.button(lang.branch_action(keyword)).clicked()
        {
            Some(ConditionTarget::Branch)
        } else {
            None
        };
        diagram.condition_draft = target.map(|target| ConditionDraft {
            target,
            label: String::new(),
        });
    }
    let Some(draft) = &mut diagram.condition_draft else {
        return;
    };
    ui.separator();
    match &mut draft.target {
        ConditionTarget::Fragment { kind, last } => {
            Combo::show(
                ui,
                "condition-kind",
                lang.text("Fragment"),
                condition_keyword(*kind),
                CONDITION_KINDS,
                condition_keyword,
                kind,
            );
            let message = |index: usize| {
                let edge = &dynamic.graph.edges[index];
                let text = edge.label.as_deref().unwrap_or_default();
                let short: String = text.chars().take(32).collect();
                if short.is_empty() {
                    format!("{}. {} → {}", index + 1, edge.from, edge.to)
                } else {
                    format!("{}. {short}", index + 1)
                }
            };
            Combo::show(
                ui,
                "condition-last",
                lang.text("Last message"),
                &message(*last),
                dynamic.condition_end_messages(first),
                message,
                last,
            );
        }
        ConditionTarget::Branch => {
            ui.label(lang.branch_title(branch.unwrap_or_default()));
        }
    }
    ui.add(TextEdit::singleline(&mut draft.label).hint_text(lang.text("Condition")));
    if ui
        .add_enabled(
            !draft.label.trim().is_empty(),
            egui::Button::new(lang.text("Add")),
        )
        .clicked()
    {
        let change = match draft.target {
            ConditionTarget::Fragment { kind, last } => {
                dynamic.new_condition(&diagram.source, kind, first, last, &draft.label)
            }
            ConditionTarget::Branch => dynamic.new_branch(&diagram.source, first, &draft.label),
        };
        if let Some((source, line)) = change {
            diagram.change_dynamic(source);
            diagram.dynamic_canvas.selection = diagram
                .dynamic
                .as_ref()
                .and_then(|dynamic| dynamic.as_ref().ok())
                .and_then(|dynamic| dynamic.sequence_condition_at(line));
            diagram.condition_draft = None;
            diagram.dynamic_label = None;
            return;
        }
    }
    if ui.button(lang.text("Cancel")).clicked() {
        diagram.condition_draft = None;
    }
}

fn show_inspector(ui: &mut egui::Ui, diagram: &mut Diagram, settings: Settings) {
    let lang = settings.language;
    let palette = settings.style.palette();
    let graph = diagram.graph.as_ref().unwrap();
    let mut direction = graph.direction;
    ui.label(RichText::new(lang.text("Flowchart")).size(17.0).strong());
    ui.label(
        RichText::new(lang.element_counts(graph.nodes.len(), "nodes", graph.edges.len(), "edges"))
            .small()
            .color(palette.muted),
    );
    ui.add_space(10.0);
    if primary(ui, lang.text("+ Add node"), settings.style).clicked() {
        diagram.add(None);
    }
    Combo::show(
        ui,
        "direction",
        lang.text("Direction"),
        lang.text(direction.label()),
        Direction::ALL,
        |value| lang.text(value.label()),
        &mut direction,
    );
    let layout = ui.button(lang.text("Auto layout")).clicked();
    if direction != diagram.graph.as_ref().unwrap().direction {
        diagram.change_graph(|graph| {
            graph.direction = direction;
            graph.layout();
        });
        diagram.canvas.fit = true;
    } else if layout {
        diagram.change_layout(Flowchart::layout);
        diagram.canvas.fit = true;
    }
    if ui.button(lang.text("Fit canvas")).clicked() {
        diagram.canvas.fit = true;
    }
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    match diagram.selected {
        Some(Selection::Node(index)) => {
            let node = &diagram.graph.as_ref().unwrap().nodes[index];
            ui.label(RichText::new(lang.text("Node")).strong());
            ui.label(
                RichText::new(&node.id)
                    .monospace()
                    .small()
                    .color(palette.muted),
            );
            let mut label = node.label.clone();
            let mut shape = node.shape;
            let edited = ui
                .add(
                    TextEdit::multiline(&mut label)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(lang.text("Node label")),
                )
                .changed();
            Combo::show(
                ui,
                "shape",
                lang.text("Shape"),
                lang.text(shape.label()),
                Shape::ALL,
                |value| lang.text(value.label()),
                &mut shape,
            );
            if edited || shape != node.shape {
                diagram.change_graph(|graph| {
                    graph.nodes[index].label = label;
                    graph.nodes[index].shape = shape;
                });
            }
            if diagram.connecting == Some(index) {
                ui.colored_label(palette.accent, lang.text("Select the target node"));
                if ui.button(lang.text("Cancel connection")).clicked() {
                    diagram.connecting = None;
                }
            } else if ui.button(lang.text("Connect to…")).clicked() {
                diagram.start_connection(index);
            }
        }
        Some(Selection::Edge(index)) => {
            let graph = diagram.graph.as_ref().unwrap();
            let edge = &graph.edges[index];
            ui.label(RichText::new(lang.text("Connection")).strong());
            ui.label(
                RichText::new(format!(
                    "{} → {}",
                    graph.nodes[edge.from].id, graph.nodes[edge.to].id
                ))
                .monospace()
                .small()
                .color(palette.muted),
            );
            let mut label = edge.label.clone();
            let mut kind = edge.kind;
            let edited = ui
                .add(
                    TextEdit::multiline(&mut label)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .hint_text(lang.text("Edge label")),
                )
                .changed();
            Combo::show(
                ui,
                "line",
                lang.text("Line style"),
                kind.token(),
                EdgeKind::ALL,
                |value| value.token(),
                &mut kind,
            );
            if edited || kind != edge.kind {
                diagram.change_graph(|graph| {
                    graph.edges[index].label = label;
                    graph.edges[index].kind = kind;
                });
            }
        }
        None => {
            ui.label(
                RichText::new(lang.text("Right-click a node to add a connection. Drag to move a node or pan the canvas, and scroll to zoom."))
                .color(palette.muted),
            );
            return;
        }
    }
    ui.add_space(8.0);
    if ui
        .button(RichText::new(lang.text("Delete selected")).color(palette.error))
        .clicked()
    {
        diagram.delete_selection();
    }
}

struct Combo;

impl Combo {
    fn show<T: Copy + PartialEq, Label: Into<egui::WidgetText>>(
        ui: &mut egui::Ui,
        id: &str,
        label: &str,
        current: &str,
        values: impl IntoIterator<Item = T>,
        display: impl Fn(T) -> Label,
        value: &mut T,
    ) {
        ui.label(RichText::new(label).small().weak());
        egui::ComboBox::from_id_salt(id)
            .width(ui.available_width())
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                for option in values {
                    ui.selectable_value(value, option, display(option));
                }
            });
    }
}

fn setup_style(ctx: &Context, theme: Style) {
    let palette = theme.palette();
    let mut style = egui::Style {
        visuals: if theme == Style::Dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        },
        ..Default::default()
    };
    style.visuals.panel_fill = palette.panel;
    style.visuals.window_fill = palette.node_fill;
    style.visuals.extreme_bg_color = palette.node_fill;
    style.visuals.faint_bg_color = palette.panel;
    style.visuals.override_text_color = Some(palette.text);
    style.visuals.selection.bg_fill = palette.selection;
    style.visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
    style.visuals.widgets.inactive.weak_bg_fill = palette.button;
    style.visuals.widgets.hovered.weak_bg_fill = palette.hovered;
    style.spacing.item_spacing = vec2(8.0, 7.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    ctx.set_style(style);
}

fn panel_frame(theme: Style, fill: Color32, x: i8, y: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(x, y))
        .stroke(Stroke::new(1.0, theme.palette().border))
}

fn accent_text(accent: Color32) -> Color32 {
    if accent.intensity() > 0.5 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn primary(ui: &mut egui::Ui, label: &str, theme: Style) -> egui::Response {
    let accent = theme.palette().accent;
    ui.add(egui::Button::new(RichText::new(label).color(accent_text(accent)).strong()).fill(accent))
}

fn empty_state(ui: &mut egui::Ui, settings: Settings, title: &str, detail: &str) {
    ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.add_space(ui.available_height() * 0.28);
        ui.heading(settings.language.text(title));
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(settings.language.diagnostic(detail))
                    .color(settings.style.palette().muted),
            )
            .wrap(),
        );
    });
}
