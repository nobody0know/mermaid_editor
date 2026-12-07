use eframe::egui::{Rect, pos2, vec2};
use mermaid_rs_renderer::ir::{Graph, SequenceFrame};
use mermaid_rs_renderer::layout::{DiagramData, EdgeLayout, Layout, SequenceData, TextBlock};

/// Keep each message label with its arrow and give nested fragment headings their own rows.
pub fn arrange(graph: &Graph, layout: &mut Layout, font_size: f32, density: f32) {
    let DiagramData::Sequence(sequence) = &mut layout.diagram else {
        return;
    };
    if layout.edges.is_empty()
        || !sequence.notes.is_empty()
        || !sequence.boxes.is_empty()
        || !sequence.activations.is_empty()
        || layout
            .edges
            .iter()
            .any(|edge| edge.start_label.is_some() || edge.end_label.is_some())
    {
        let actors_bottom = layout
            .nodes
            .values()
            .map(|node| node.y + node.height)
            .fold(0.0, f32::max);
        space_timeline(
            sequence,
            &mut layout.edges,
            &mut layout.height,
            actors_bottom,
            density,
        );
        return;
    }
    let frames: Vec<_> = rendered_frames(graph, layout.edges.len())
        .into_iter()
        .map(|(_, frame)| frame)
        .collect();
    if frames.len() != sequence.frames.len() {
        return;
    }
    // The parser closes inner frames first. Give the outer frame the first header row
    // when nested fragments cover the same messages, while keeping the renderer's indices.
    let mut frame_order: Vec<_> = (0..frames.len()).collect();
    frame_order.sort_by_key(|&index| {
        let frame = frames[index];
        (
            frame.start_idx,
            std::cmp::Reverse(frame.end_idx),
            std::cmp::Reverse(index),
        )
    });
    let mut y = layout
        .nodes
        .values()
        .map(|node| node.y + node.height)
        .fold(0.0, f32::max)
        + 34.0 * density;
    let mut bottom = vec![0.0; frames.len()];
    let mut active = Vec::new();
    let mut bounds = layout.nodes.values().fold(Rect::NOTHING, |bounds, node| {
        bounds.union(Rect::from_min_size(
            pos2(node.x, node.y),
            vec2(node.width, node.height),
        ))
    });
    let first_lane = bounds.left();
    let spacing = 16.0 * density;
    for (index, edge) in layout.edges.iter_mut().enumerate() {
        for &frame_index in &frame_order {
            let frame = frames[frame_index];
            let output = &mut sequence.frames[frame_index];
            if frame.start_idx == index {
                let depth = active.len() as f32;
                let expand = (3.0 - depth).max(0.0) * 10.0;
                output.x -= expand;
                output.width += 2.0 * expand;
                output.y = y;
                output.label_box.0 = output.x;
                output.label_box.1 = y;
                output.label.x = output.x + output.label_box.2 / 2.0;
                output.label.y = y + output.label_box.3 / 2.0;
                let mut header_height = output.label_box.3;
                if frame
                    .sections
                    .first()
                    .is_some_and(|section| section.label.is_some())
                    && let Some(label) = output.section_labels.first_mut()
                {
                    let condition = frame.sections[0].label.as_deref().unwrap_or_default();
                    label.text = text_block(&format!("[{condition}]"), font_size, 54);
                    label.x = output.x + output.label_box.2 + spacing + label.text.width / 2.0;
                    label.y = y + 4.0 + label.text.height / 2.0;
                    header_height = header_height.max(label.text.height + 8.0);
                    output.width = output
                        .width
                        .max(label.x - output.x + label.text.width / 2.0 + spacing);
                }
                active.push(frame_index);
                y += header_height + 10.0 * density;
            }
            let mut label_index = usize::from(
                frame
                    .sections
                    .first()
                    .is_some_and(|section| section.label.is_some()),
            );
            for (section_index, section) in frame.sections.iter().enumerate().skip(1) {
                let label = if section.label.is_some() {
                    let label = output.section_labels.get_mut(label_index);
                    label_index += 1;
                    label
                } else {
                    None
                };
                if section.start_idx != index {
                    continue;
                }
                if let Some(divider) = output.dividers.get_mut(section_index - 1) {
                    *divider = y;
                }
                y += 7.0 * density;
                if let Some(label) = label {
                    let condition = section.label.as_deref().unwrap_or_default();
                    label.text = text_block(&format!("[{condition}]"), font_size, 54);
                    label.x = output.x + spacing + label.text.width / 2.0;
                    label.y = y + label.text.height / 2.0;
                    output.width = output.width.max(label.text.width + 2.0 * spacing);
                    y += label.text.height + 8.0 * density;
                }
            }
        }
        if let Some(label) = &mut edge.label {
            // Prefer the original Mermaid line breaks over the dependency's narrow wrap.
            if let Some(raw) = graph
                .edges
                .get(index)
                .and_then(|edge| edge.label.as_deref())
            {
                *label = text_block(raw, font_size, 58);
            }
            if let Some((x, _)) = edge.points.first().copied() {
                let to_x = edge.points.last().map_or(x, |point| point.0);
                let center = if edge.from == edge.to {
                    x + label.width / 2.0 + 8.0
                } else {
                    (x + to_x) / 2.0
                };
                let anchor = pos2(
                    center.max(first_lane + label.width / 2.0 - 12.0),
                    y + label.height / 2.0,
                );
                edge.label_anchor = Some((anchor.x, anchor.y));
                bounds = bounds.union(Rect::from_center_size(
                    anchor,
                    vec2(label.width + 12.0, label.height + 4.0),
                ));
            }
            y += label.height + 8.0 * density;
        }
        if let Some((_, first_y)) = edge.points.first().copied() {
            for point in &mut edge.points {
                point.1 += y - first_y;
                bounds.extend_with(pos2(point.0, point.1));
            }
        }
        if let Some(number) = sequence.numbers.get_mut(index) {
            number.y = y - 12.0;
        }
        y = edge.points.iter().map(|point| point.1).fold(y, f32::max) + spacing;
        while let Some(&frame_index) = active.last() {
            if frames[frame_index].end_idx != index + 1 {
                break;
            }
            bottom[frame_index] = y;
            active.pop();
            y += 8.0 * density;
        }
    }
    for (frame, bottom) in sequence.frames.iter_mut().zip(bottom) {
        frame.height = (bottom - frame.y).max(frame.label_box.3 + 8.0);
        bounds = bounds.union(Rect::from_min_size(
            pos2(frame.x, frame.y),
            vec2(frame.width, frame.height),
        ));
    }
    for lifeline in &mut sequence.lifelines {
        lifeline.y2 = y;
    }
    for node in &mut sequence.footboxes {
        node.y = y + 5.0;
    }
    let footer = sequence
        .footboxes
        .iter()
        .map(|node| node.y + node.height)
        .fold(y, f32::max);
    let shift = 20.0 - bounds.left();
    for node in layout
        .nodes
        .values_mut()
        .chain(sequence.footboxes.iter_mut())
    {
        node.x += shift;
    }
    for lifeline in &mut sequence.lifelines {
        lifeline.x += shift;
    }
    for number in &mut sequence.numbers {
        number.x += shift;
    }
    for frame in &mut sequence.frames {
        frame.x += shift;
        frame.label_box.0 += shift;
        frame.label.x += shift;
        for label in &mut frame.section_labels {
            label.x += shift;
        }
    }
    for edge in &mut layout.edges {
        for point in &mut edge.points {
            point.0 += shift;
        }
        if let Some(anchor) = &mut edge.label_anchor {
            anchor.0 += shift;
        }
    }
    layout.width = bounds.width() + 40.0;
    layout.height = bounds.bottom().max(footer) + 14.0;
}

fn space_timeline(
    sequence: &mut SequenceData,
    edges: &mut [EdgeLayout],
    height: &mut f32,
    top: f32,
    density: f32,
) {
    if density == 1.0 {
        return;
    }
    // Compress the gaps, leaving note text and participant boxes at their measured sizes.
    let mut notes = Vec::with_capacity(sequence.notes.len());
    for note in &sequence.notes {
        notes.push((note.y, note.height));
    }
    let map_y = |y: f32| {
        let notes_above: f32 = notes
            .iter()
            .map(|&(start, height)| (y - start).clamp(0.0, height))
            .sum();
        y + ((y - top).max(0.0) - notes_above).max(0.0) * (density - 1.0)
    };
    let space_rect = |y: &mut f32, height: &mut f32| {
        let bottom = map_y(*y + *height);
        *y = map_y(*y);
        *height = bottom - *y;
    };
    for line in &mut sequence.lifelines {
        line.y1 = map_y(line.y1);
        line.y2 = map_y(line.y2);
    }
    for node in &mut sequence.footboxes {
        node.y = map_y(node.y);
    }
    for group in &mut sequence.boxes {
        space_rect(&mut group.y, &mut group.height);
    }
    for note in &mut sequence.notes {
        note.y = map_y(note.y);
    }
    for bar in &mut sequence.activations {
        space_rect(&mut bar.y, &mut bar.height);
    }
    for number in &mut sequence.numbers {
        number.y = map_y(number.y);
    }
    for frame in &mut sequence.frames {
        space_rect(&mut frame.y, &mut frame.height);
        let label_y = map_y(frame.label_box.1);
        frame.label.y += label_y - frame.label_box.1;
        frame.label_box.1 = label_y;
        for y in &mut frame.dividers {
            *y = map_y(*y);
        }
        for label in &mut frame.section_labels {
            label.y = map_y(label.y);
        }
    }
    for edge in edges {
        for (_, y) in &mut edge.points {
            *y = map_y(*y);
        }
        for (_, y) in [
            &mut edge.label_anchor,
            &mut edge.start_label_anchor,
            &mut edge.end_label_anchor,
        ]
        .into_iter()
        .flatten()
        {
            *y = map_y(*y);
        }
    }
    *height = map_y(*height);
}

pub fn rendered_frames(graph: &Graph, edges: usize) -> Vec<(usize, &SequenceFrame)> {
    let mut frames: Vec<_> = graph
        .sequence_frames
        .iter()
        .enumerate()
        .filter(|(_, frame)| frame.start_idx < frame.end_idx && frame.start_idx < edges)
        .collect();
    frames.sort_by_key(|(_, frame)| (frame.start_idx, std::cmp::Reverse(frame.end_idx)));
    frames
}

fn text_block(raw: &str, font_size: f32, limit: usize) -> TextBlock {
    let lines = raw
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n");
    let mut wrapped = Vec::new();
    for paragraph in lines.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split_whitespace() {
            let width = text_width(word);
            if used != 0 && used + 1 + width > limit {
                wrapped.push(std::mem::take(&mut line));
                used = 0;
            }
            if used != 0 {
                line.push(' ');
                used += 1;
            }
            line.push_str(word);
            used += width;
        }
        wrapped.push(line);
    }
    let width = wrapped
        .iter()
        .map(|line| text_width(line))
        .max()
        .unwrap_or_default() as f32
        * font_size
        * 0.55;
    let height = wrapped.len() as f32 * font_size * 1.15;
    TextBlock {
        lines: wrapped,
        width,
        height,
    }
}

fn text_width(text: &str) -> usize {
    text.chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}
