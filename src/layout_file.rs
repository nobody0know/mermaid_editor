use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

use crate::document::{Document, write_file};

pub const FLOW_POSITION: &str = "%% mermaid-editor:position ";
pub const STATE_POSITION: &str = "%% mermaid-editor:state-position ";
pub const STATE_LABEL: &str = "%% mermaid-editor:state-label ";
const HEADER: &str = "mermaid-editor layout v1";

#[derive(Default)]
pub struct LayoutFile {
    diagrams: BTreeMap<(u64, usize), Vec<PositionLine>>,
}

struct PositionLine {
    row: usize,
    comment: String,
}

impl LayoutFile {
    pub fn split(sources: &[&str]) -> (Vec<String>, Self) {
        let mut layout = Self::default();
        let mut occurrences = HashMap::new();
        let sources = sources
            .iter()
            .map(|source| {
                let mut clean = String::new();
                let mut positions = Vec::new();
                let mut row = 0;
                let header = source
                    .lines()
                    .map(|line| line.split("%%").next().unwrap_or_default())
                    .find(|line| !line.trim().is_empty());
                let prefixes: &[_] = match header.and_then(|line| line.split_whitespace().next()) {
                    Some("flowchart" | "graph") => &[FLOW_POSITION],
                    Some("stateDiagram" | "stateDiagram-v2") => &[STATE_POSITION, STATE_LABEL],
                    _ => &[],
                };
                for line in source.split_inclusive('\n') {
                    if prefixes
                        .iter()
                        .any(|&prefix| line.trim_start().starts_with(prefix))
                    {
                        positions.push(PositionLine {
                            row,
                            comment: line.trim_end_matches(['\r', '\n']).to_owned(),
                        });
                    } else {
                        clean.push_str(line);
                        row += 1;
                    }
                }
                let key = diagram_key(&clean, &mut occurrences);
                if !positions.is_empty() {
                    layout.diagrams.insert(key, positions);
                }
                clean
            })
            .collect();
        (sources, layout)
    }

    pub fn sources(&self, document: &Document) -> Vec<String> {
        if self.diagrams.is_empty() {
            return document
                .blocks
                .iter()
                .map(|block| block.source.clone())
                .collect();
        }
        let mut occurrences = HashMap::new();
        document
            .blocks
            .iter()
            .map(|block| {
                let source = &block.source;
                let key = diagram_key(source, &mut occurrences);
                let Some(positions) = self.diagrams.get(&key) else {
                    return source.clone();
                };
                if source.lines().any(is_position_comment)
                    || positions
                        .last()
                        .is_some_and(|line| line.row > source.lines().count())
                {
                    return source.clone();
                }

                // State transition positions belong immediately above their transition.
                // Keep the row within the clean block rather than its Markdown line number.
                let mut merged = String::new();
                let mut positions = positions.iter().peekable();
                for (row, line) in source.split_inclusive('\n').chain([""]).enumerate() {
                    while positions.peek().is_some_and(|position| position.row == row) {
                        if !merged.is_empty() && !merged.ends_with('\n') {
                            merged.push('\n');
                        }
                        merged.push_str(&positions.next().unwrap().comment);
                        merged.push('\n');
                    }
                    merged.push_str(line);
                }
                merged
            })
            .collect()
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut lines = std::str::from_utf8(bytes).ok()?.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut layout = Self::default();
        for line in lines {
            let mut fields = line.splitn(4, '\t');
            let fingerprint = u64::from_str_radix(fields.next()?, 16).ok()?;
            let occurrence = fields.next()?.parse().ok()?;
            let row = fields.next()?.parse().ok()?;
            let comment = fields.next()?;
            if !is_position_comment(comment) {
                return None;
            }
            layout
                .diagrams
                .entry((fingerprint, occurrence))
                .or_default()
                .push(PositionLine {
                    row,
                    comment: comment.to_owned(),
                });
        }
        for lines in layout.diagrams.values_mut() {
            lines.sort_by_key(|line| line.row);
        }
        Some(layout)
    }

    fn encode(&self) -> Option<Vec<u8>> {
        if self.diagrams.is_empty() {
            return None;
        }
        let mut text = format!("{HEADER}\n");
        for (&(fingerprint, occurrence), lines) in &self.diagrams {
            for line in lines {
                writeln!(
                    text,
                    "{fingerprint:016x}\t{occurrence}\t{}\t{}",
                    line.row, line.comment
                )
                .unwrap();
            }
        }
        Some(text.into_bytes())
    }
}

fn is_position_comment(line: &str) -> bool {
    let line = line.trim_start();
    [FLOW_POSITION, STATE_POSITION, STATE_LABEL]
        .iter()
        .any(|&prefix| line.starts_with(prefix))
}

fn diagram_key(source: &str, occurrences: &mut HashMap<u64, usize>) -> (u64, usize) {
    // FNV-1a gives the same key across releases and ignores LF/CRLF differences.
    let mut fingerprint = 0xcbf29ce484222325_u64;
    for line in source.lines() {
        for byte in line.bytes().chain([b'\n']) {
            fingerprint = (fingerprint ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    let occurrence = occurrences.entry(fingerprint).or_default();
    let key = (fingerprint, *occurrence);
    *occurrence += 1;
    key
}

pub fn companion_path(markdown: &Path) -> PathBuf {
    let mut name = fs::canonicalize(markdown)
        .unwrap_or_else(|_| markdown.to_path_buf())
        .into_os_string();
    name.push(".mermaid-layout");
    name.into()
}

pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => fs::read(path).map(Some),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected a regular layout file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn save(
    path: &Path,
    document: &Document,
    previous_document: Option<&Document>,
    previous_layout: Option<&[u8]>,
    layout: &LayoutFile,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(previous) = previous_document {
        match previous.matches_file(path) {
            Ok(true) => {}
            Ok(false) => {
                return Err("The file changed on disk. Use Save as to keep your draft.".into());
            }
            Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
        }
    }
    let companion = companion_path(path);
    let current = read(&companion)
        .map_err(|error| format!("Could not read {}: {error}", companion.display()))?;
    let next = layout.encode();
    let managed = current
        .as_deref()
        .is_some_and(|bytes| LayoutFile::decode(bytes).is_some());
    if previous_document.is_some()
        && current.as_deref() != previous_layout
        && (managed || previous_layout.is_some() || next.is_some())
    {
        return Err("The layout file changed on disk. Use Save as to keep your draft.".into());
    }
    if next.is_some() && current.is_some() && !managed {
        return Err(format!(
            "Could not save {}: Unsupported layout file",
            companion.display()
        ));
    }
    let change_layout = (managed || next.is_some()) && current != next;
    let markdown_error = |error| format!("Could not save {}: {error}", path.display());
    let document = previous_document
        .is_none_or(|previous| !document.same_text(previous))
        .then(|| document.prepare_save(path))
        .transpose()
        .map_err(markdown_error)?;
    if change_layout {
        // Write the positions before removing embedded comments. Restore the previous
        // layout if replacing the Markdown fails, so retrying the save remains safe.
        replace(&companion, next.as_deref())
            .map_err(|error| format!("Could not save {}: {error}", companion.display()))?;
    }
    if let Some(document) = document
        && let Err(error) = document.commit()
    {
        let error = markdown_error(error);
        if change_layout {
            return match replace(&companion, current.as_deref()) {
                Ok(()) => Err(error),
                Err(restore) => Err(format!(
                    "{error}. Could not restore {}: {restore}",
                    companion.display()
                )),
            };
        }
        return Err(error);
    }
    Ok(if change_layout { next } else { current })
}

fn replace(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    if let Some(bytes) = bytes {
        write_file(path, bytes)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::{LayoutFile, companion_path, read, save};
    use crate::{document::Document, dynamic::DynamicDiagram};
    use eframe::egui::vec2;
    use std::fs;

    #[test]
    fn positions_round_trip_separately_from_markdown_and_content_edits() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("diagrams.md");
        let original = "# Diagrams\r\n\r\n> ~~~mermaid\r\n> flowchart TD\r\n> A[Old] --> B\r\n> ~~~\r\n\r\n```mermaid\r\nstateDiagram-v2\r\n[*] --> A\r\nA --> B: first\r\nA --> B: second\r\n```\r\n";
        fs::write(&path, original).unwrap();
        let previous = Document::parse(original.into());
        let flow = format!(
            "{}%% mermaid-editor:position A 23 65\n",
            previous.blocks[0].source
        );
        let state = previous.blocks[1].source.replace(
            "A --> B: second\n",
            "    %% mermaid-editor:state-label A --> B 0.7 12\nA --> B: second\n%% mermaid-editor:state-position A 18 10\n",
        );
        let (sources, layout) = LayoutFile::split(&[&flow, &state]);
        let current = previous.updated(&[&sources[0], &sources[1]]).unwrap();
        let saved_layout = save(&path, &current, Some(&previous), None, &layout).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let bytes = read(&companion_path(&path)).unwrap().unwrap();
        let reopened = LayoutFile::decode(&bytes).unwrap().sources(&current);
        assert_eq!(reopened[0], flow);
        assert_eq!(reopened[1], state);
        let kind = DynamicDiagram::kind(&reopened[1]).unwrap();
        let state = DynamicDiagram::parse(&reopened[1], kind).unwrap();
        assert_eq!(state.state_node_offset("A"), vec2(18.0, 10.0));
        let transition = |label| {
            state
                .graph
                .edges
                .iter()
                .position(|edge| edge.label.as_deref() == Some(label))
                .unwrap()
        };
        assert!(state.state_label_position(transition("first")).is_none());
        assert_eq!(
            state
                .state_label_position(transition("second"))
                .unwrap()
                .fraction,
            0.7
        );

        let flow = reopened[0].replace("A[Old]", "A[New]");
        let (sources, layout) = LayoutFile::split(&[&flow, &reopened[1]]);
        let edited = current.updated(&[&sources[0], &sources[1]]).unwrap();
        let saved_layout = save(
            &path,
            &edited,
            Some(&current),
            saved_layout.as_deref(),
            &layout,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("A[Old]", "A[New]")
        );
        let copy = directory.path().join("copy.md");
        save(&copy, &edited, None, None, &layout).unwrap();
        let clean_copy = Document::parse(fs::read_to_string(&copy).unwrap());
        let copy_layout = read(&companion_path(&copy)).unwrap().unwrap();
        let reopened = LayoutFile::decode(&copy_layout)
            .unwrap()
            .sources(&clean_copy);
        assert_eq!(reopened[0], flow);

        let embedded = edited.updated(&[&reopened[0], &reopened[1]]).unwrap();
        save(
            &path,
            &embedded,
            Some(&edited),
            saved_layout.as_deref(),
            &LayoutFile::default(),
        )
        .unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("%% mermaid-editor:position A 23 65")
        );
        assert!(read(&companion_path(&path)).unwrap().is_none());
        assert!(read(&companion_path(&copy)).unwrap().is_some());
    }
}
