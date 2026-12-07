use std::{
    fs, io,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
};

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

pub struct Document {
    text: String,
    pub blocks: Vec<Block>,
}

pub struct Block {
    pub source: String,
    pub line: usize,
    body: Range<usize>,
    opener: Range<usize>,
    closer: Option<Range<usize>>,
    prefix: String,
    newline: &'static str,
    needs_newline: bool,
}

impl Document {
    pub fn parse(text: String) -> Self {
        let mut blocks = Vec::new();
        let mut pending = None;
        let options = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
        for (event, range) in Parser::new_ext(&text, options).into_offset_iter() {
            match event {
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                    if info
                        .split_whitespace()
                        .next()
                        .is_some_and(|s| s.eq_ignore_ascii_case("mermaid")) =>
                {
                    pending = Some((range, String::new(), None, 0));
                }
                Event::Text(value) => {
                    if let Some((_, source, first_content, last_text_end)) = &mut pending {
                        source.push_str(&value);
                        if !value.trim().is_empty() && first_content.is_none() {
                            *first_content = Some(range.start);
                        }
                        *last_text_end = range.end;
                    }
                }
                Event::End(TagEnd::CodeBlock) => {
                    if let Some((range, source, first_content, last_text_end)) = pending.take() {
                        blocks.push(block(&text, range, source, first_content, last_text_end));
                    }
                }
                _ => {}
            }
        }
        Self { text, blocks }
    }

    pub fn updated(&self, sources: &[&str]) -> Result<Self, String> {
        if sources.len() != self.blocks.len() {
            return Err("The document's diagram list has changed.".into());
        }
        let mut text = self.text.clone();
        for (block, &source) in self.blocks.iter().zip(sources).rev() {
            if block.source.lines().eq(source.lines()) {
                continue;
            }
            let marker = self.text.as_bytes()[block.opener.start] as char;
            let mut body = String::new();
            let mut longest_run = 0;
            for line in source.lines() {
                longest_run = longest_run.max(
                    line.trim_start()
                        .chars()
                        .take_while(|&c| c == marker)
                        .count(),
                );
                body.push_str(&block.prefix);
                body.push_str(line);
                body.push_str(block.newline);
            }
            if block.needs_newline && !body.is_empty() {
                body.insert_str(0, block.newline);
            }
            if longest_run >= block.opener.len() {
                let marks = marker.to_string().repeat(longest_run + 1);
                if let Some(closer) = &block.closer
                    && closer.len() < marks.len()
                {
                    text.replace_range(closer.clone(), &marks);
                }
                text.replace_range(block.body.clone(), &body);
                text.replace_range(block.opener.clone(), &marks);
            } else {
                text.replace_range(block.body.clone(), &body);
            }
        }

        let updated = Self::parse(text);
        if updated.blocks.len() != sources.len() {
            return Err("The Markdown structure would change. The file was left untouched.".into());
        }
        for (block, &source) in updated.blocks.iter().zip(sources) {
            if !block.source.lines().eq(source.lines()) {
                return Err(format!(
                    "Could not preserve the Mermaid block near line {}. The file was left untouched.",
                    block.line
                ));
            }
        }
        Ok(updated)
    }

    pub fn matches_file(&self, path: &Path) -> io::Result<bool> {
        Ok(fs::read(path)? == self.text.as_bytes())
    }

    pub fn same_text(&self, other: &Self) -> bool {
        self.text == other.text
    }

    pub fn prepare_save(&self, path: &Path) -> io::Result<StagedWrite> {
        StagedWrite::prepare(path, self.text.as_bytes())
    }
}

fn block(
    text: &str,
    range: Range<usize>,
    source: String,
    first_content: Option<usize>,
    last_text_end: usize,
) -> Block {
    let marker = text.as_bytes()[range.start];
    let open_len = text.as_bytes()[range.start..]
        .iter()
        .take_while(|&&c| c == marker)
        .count();
    let opener = range.start..range.start + open_len;
    let opening_line = line_start(text, range.start);
    let opening_prefix = &text[opening_line..range.start];
    let eol = text[range.start..range.end]
        .find(['\r', '\n'])
        .map(|offset| range.start + offset);
    let newline = if eol.is_some_and(|i| text[i..].starts_with("\r\n")) {
        "\r\n"
    } else {
        "\n"
    };
    let body_start = eol.map_or(range.end, |i| i + newline.len());

    let tail_start = line_start(text, range.end);
    let tail = text[tail_start..range.end].trim_end_matches(' ');
    let mark_len = tail
        .as_bytes()
        .iter()
        .rev()
        .take_while(|&&c| c == marker)
        .count();
    let closer = (tail_start >= body_start && tail_start >= last_text_end && mark_len >= open_len)
        .then(|| tail_start + tail.len() - mark_len..tail_start + tail.len());
    let body_end = if closer.is_some() {
        tail_start
    } else {
        range.end
    };

    let prefix = if opening_prefix.bytes().all(|c| c == b' ') {
        opening_prefix
    } else if let Some(i) = first_content {
        &text[line_start(text, i)..i]
    } else if let Some(close) = &closer {
        &text[tail_start..close.start]
    } else {
        ""
    };
    Block {
        source,
        line: text[..range.start].bytes().filter(|&c| c == b'\n').count() + 1,
        body: body_start..body_end,
        opener,
        closer,
        prefix: prefix.to_owned(),
        newline,
        needs_newline: eol.is_none(),
    }
}

fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind(['\r', '\n']).map_or(0, |i| i + 1)
}

pub fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    StagedWrite::prepare(path, bytes)?.commit()
}

pub struct StagedWrite {
    target: PathBuf,
    temp: tempfile::NamedTempFile,
}

impl StagedWrite {
    fn prepare(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        // Follow an existing symlink and replace the file atomically in its own directory.
        let target = match fs::canonicalize(path) {
            Ok(target) => target,
            Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
            Err(error) => return Err(error),
        };
        let parent = target
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(bytes)?;
        if let Ok(metadata) = fs::metadata(&target) {
            temp.as_file().set_permissions(metadata.permissions())?;
        }
        temp.as_file().sync_all()?;
        Ok(Self { target, temp })
    }

    pub fn commit(self) -> io::Result<()> {
        self.temp.persist(self.target)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Document;

    #[test]
    fn updates_a_nested_diagram_without_touching_neighbors() {
        let original = "# Header\r\n\r\n> ~~~mermaid\r\n> flowchart LR\r\n> A-->B\r\n> ~~~\r\n\r\n```mermaid\r\nsequenceDiagram\r\nA->>B: hello\r\n```\r\n\r\nTail\r\n";
        let document = Document::parse(original.into());
        assert_eq!(document.blocks.len(), 2);
        let second = &document.blocks[1].source;
        let edited = document
            .updated(&["flowchart LR\nA-->C\n", second])
            .unwrap();
        assert_eq!(edited.text, original.replace("A-->B", "A-->C"));
    }

    #[test]
    fn preserves_source_containing_its_fence_marker() {
        let document = Document::parse("```mermaid\nflowchart LR\n```\n\nTail\n".into());
        let edited = document.updated(&["flowchart LR\n```\n"]).unwrap();
        assert_eq!(
            edited.text,
            "````mermaid\nflowchart LR\n```\n````\n\nTail\n"
        );
    }
}
