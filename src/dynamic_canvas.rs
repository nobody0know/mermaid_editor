use eframe::egui::{
    self, Color32, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2,
};

use crate::{
    dynamic::{DynamicDiagram, Element, StateMove, special_state},
    preview::{DiagramImage, HitRegions, Renderer},
    state_layout,
};

pub enum Action {
    Select(Option<Element>),
    Move(StateMove),
}

#[derive(Clone, Copy)]
struct Drag {
    element: Element,
    press: Pos2,
    bounds: Rect,
}

#[derive(Default)]
pub struct DynamicCanvas {
    pub selection: Option<Element>,
    pub zoom: Option<f32>,
    pan: Vec2,
    show_all: bool,
    state_midpoint: Option<Vec2>,
    drag: Option<Drag>,
    live: Option<(StateMove, DiagramImage)>,
}

impl DynamicCanvas {
    pub fn fit(&mut self) {
        self.zoom = None;
        self.pan = Vec2::ZERO;
        self.show_all = false;
        self.state_midpoint = None;
        self.cancel_drag();
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.live = None;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        base: &DiagramImage,
        renderer: &Renderer,
        diagram: &DynamicDiagram,
        connecting: bool,
    ) -> Option<Action> {
        let regions = base.regions.as_ref()?;
        let size = base.size;
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let sequence = diagram.sequence();
        let rect = response.rect;
        let available = (rect.size() - Vec2::splat(48.0)).max(Vec2::splat(1.0));
        let max_fit = (available / size).min_elem().clamp(0.02, 1.0);
        let initial_zoom = if sequence && !self.show_all {
            (available.x / size.x).clamp(0.02, 1.0)
        } else {
            max_fit
        };
        if self.zoom.is_none() {
            self.zoom = Some(initial_zoom);
            if sequence && !self.show_all {
                self.pan.y = (size.y * initial_zoom - available.y).max(0.0) / 2.0;
            }
        }
        let mut zoom = self.zoom.unwrap_or(initial_zoom);
        if !sequence {
            let midpoint = regions.origin + size / 2.0;
            if let Some(before) = self.state_midpoint.replace(midpoint) {
                self.pan += (midpoint - before) * zoom;
            }
        }
        if self.drag.is_none()
            && response.hovered()
            && let Some(pointer) = response.hover_pos()
        {
            let (scroll, pinch) = ui.input(|input| (input.smooth_scroll_delta, input.zoom_delta()));
            if sequence && pinch == 1.0 {
                self.pan += scroll;
            }
            let factor = if sequence {
                pinch
            } else {
                (scroll.y * 0.003).exp() * pinch
            };
            if factor != 1.0 {
                let next = (zoom * factor).clamp(max_fit.min(0.1), 3.0);
                let offset = pointer - rect.center();
                self.pan = offset - (offset - self.pan) * (next / zoom);
                self.zoom = Some(next);
                zoom = next;
            }
        }
        let image_before_pan = Rect::from_center_size(rect.center() + self.pan, size * zoom);
        if !sequence
            && !connecting
            && response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui.input(|input| input.pointer.press_origin())
            && let Some((element, bounds)) = self.drag_target(
                regions,
                diagram,
                ((press - image_before_pan.min) / zoom).to_pos2(),
                5.0 / zoom,
            )
        {
            self.drag = Some(Drag {
                element,
                press,
                bounds,
            });
        }
        if self.drag.is_none()
            && (response.dragged_by(PointerButton::Primary)
                || response.dragged_by(PointerButton::Middle))
        {
            self.zoom = Some(zoom);
            self.pan += response.drag_delta();
        }
        let image = Rect::from_center_size(rect.center() + self.pan, size * zoom);
        let mut committed = None;
        if let Some(drag) = self.drag {
            let released = response.drag_stopped_by(PointerButton::Primary);
            let movement = ui
                .input(|input| input.pointer.interact_pos())
                .and_then(|pointer| {
                    let delta = (pointer - drag.press) / zoom;
                    if delta.length_sq() < 0.01 {
                        return None;
                    }
                    match drag.element {
                        Element::Node(index) => Some(StateMove::Node(index, delta)),
                        Element::Link(index) => state_layout::project_label(
                            &regions.links.get(index)?.path,
                            drag.bounds.center() + delta,
                        )
                        .map(|position| StateMove::Label(index, position)),
                        _ => None,
                    }
                });
            if released {
                committed = movement.map(Action::Move);
            }
            if released || response.dragged_by(PointerButton::Primary) {
                if self.live.as_ref().map(|(motion, _)| *motion) != movement {
                    self.live = movement.and_then(|movement| {
                        let layout = base.state_layout.as_ref()?.clone();
                        let (tree, hits) = renderer
                            .render_dynamic_layout(diagram, layout, Some(movement))
                            .ok()?;
                        let scale = (zoom * ui.ctx().pixels_per_point()).clamp(0.25, 2.0);
                        let frame = DiagramImage::new(ui.ctx(), &tree, Some(hits), scale).ok()?;
                        Some((movement, frame))
                    });
                }
            } else {
                self.cancel_drag();
            }
        }
        let (texture, visible, paint_regions) = self
            .live
            .as_ref()
            .and_then(|(_, frame)| {
                let paint_regions = frame.regions.as_ref()?;
                let min = image.min + (paint_regions.origin - regions.origin) * zoom;
                Some((
                    &frame.texture,
                    Rect::from_min_size(min, frame.size * zoom),
                    paint_regions,
                ))
            })
            .unwrap_or((&base.texture, image, regions));
        painter.image(
            texture.id(),
            visible,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let under_pointer = response.hover_pos().and_then(|pos| {
            let position = ((pos - image.min) / zoom).to_pos2();
            regions.at(position, 7.0 / zoom).or_else(|| {
                if sequence {
                    return None;
                }
                self.drag_target(regions, diagram, position, 5.0 / zoom)
                    .map(|(element, _)| element)
            })
        });
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if !sequence
            && !connecting
            && response.hover_pos().is_some_and(|pos| {
                self.drag_target(
                    regions,
                    diagram,
                    ((pos - image.min) / zoom).to_pos2(),
                    5.0 / zoom,
                )
                .is_some()
            })
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        } else if under_pointer.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let screen = |pos: Pos2| visible.min + pos.to_vec2() * zoom;
        let highlight = Stroke::new(1.8, renderer.accent());
        match self.drag.map(|drag| drag.element).or(self.selection) {
            Some(Element::Node(index)) => {
                for &(_, bounds) in paint_regions.nodes.iter().filter(|(i, _)| *i == index) {
                    let bounds = Rect::from_min_max(screen(bounds.min), screen(bounds.max));
                    painter.rect_stroke(bounds.expand(3.0), 4, highlight, StrokeKind::Outside);
                }
            }
            Some(Element::Link(index)) => {
                if let Some(link) = paint_regions.links.get(index) {
                    painter.add(egui::Shape::line(
                        link.path.iter().copied().map(screen).collect(),
                        highlight,
                    ));
                    if let Some(bounds) = link.label {
                        painter.rect_stroke(
                            Rect::from_min_max(screen(bounds.min), screen(bounds.max)).expand(2.0),
                            3,
                            highlight,
                            StrokeKind::Outside,
                        );
                    }
                }
            }
            Some(label) => {
                for &(_, bounds) in paint_regions
                    .labels
                    .iter()
                    .filter(|(element, _)| *element == label)
                {
                    let bounds = Rect::from_min_max(screen(bounds.min), screen(bounds.max));
                    painter.rect_stroke(bounds.expand(2.0), 3, highlight, StrokeKind::Outside);
                }
            }
            None => {}
        }
        if response.drag_stopped_by(PointerButton::Primary) {
            self.cancel_drag();
        }
        committed.or_else(|| response.clicked().then_some(Action::Select(under_pointer)))
    }

    fn drag_target(
        &self,
        regions: &HitRegions,
        diagram: &DynamicDiagram,
        position: Pos2,
        marker_tolerance: f32,
    ) -> Option<(Element, Rect)> {
        let link_bounds = |index| {
            if !diagram.link_editable(index) {
                return None;
            }
            let link = regions.links.get(index)?;
            let bounds = link.label.filter(|bounds| bounds.contains(position))?;
            (link.path.len() >= 2).then_some((Element::Link(index), bounds))
        };
        if let Some(Element::Link(index)) = self.selection
            && let Some(selected) = link_bounds(index)
        {
            return Some(selected);
        }
        if let Some(&(index, bounds)) = regions
            .nodes
            .iter()
            .find(|(_, bounds)| bounds.contains(position))
        {
            return diagram
                .state_node_movable(index)
                .then_some((Element::Node(index), bounds));
        }
        if let Some(&(index, bounds)) = regions.nodes.iter().find(|(index, bounds)| {
            special_state(diagram.node_id(*index))
                && diagram.state_node_movable(*index)
                && bounds.expand(marker_tolerance).contains(position)
        }) {
            return Some((Element::Node(index), bounds));
        }
        regions.link_label_at(position).and_then(link_bounds)
    }

    pub fn fit_all(&mut self) {
        self.fit();
        self.show_all = true;
    }
}
