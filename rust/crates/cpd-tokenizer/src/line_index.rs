//! Lines of a source: which one a byte is in, and where each starts and ends.

use cpd_core::models::Location;

pub struct LineIndex {
    newlines: Vec<usize>,
}

impl LineIndex {
    pub fn new(content: &[u8]) -> Self {
        let newlines = content
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| (b == b'\n').then_some(i))
            .collect();
        Self { newlines }
    }

    pub fn location(&self, offset: usize) -> Location {
        let previous_newlines = self.newlines.partition_point(|&nl| nl < offset);
        let line_start = if previous_newlines == 0 {
            0
        } else {
            self.newlines[previous_newlines - 1] + 1
        };
        Location {
            line: previous_newlines as u32 + 1,
            column: (offset - line_start) as u32,
            offset: offset as u32,
        }
    }
}

/// A line: the bytes of its text, without its ending, and where the next one
/// starts.
pub struct LineSpan {
    pub start: usize,
    pub end: usize,
    pub next_start: usize,
}

pub fn line_spans(content: &str) -> Vec<LineSpan> {
    if content.is_empty() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let bytes = content.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    while pos <= len {
        let line_end = bytes[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|i| pos + i)
            .unwrap_or(len);
        let content_end = if line_end > pos && bytes[line_end - 1] == b'\r' {
            line_end - 1
        } else {
            line_end
        };
        let next_start = if line_end < len { line_end + 1 } else { len };
        spans.push(LineSpan {
            start: pos,
            end: content_end,
            next_start,
        });
        if next_start <= pos {
            break;
        }
        pos = next_start;
        if pos >= len && (len == 0 || bytes[len - 1] != b'\n') {
            break;
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_spans_basic() {
        let content = "hello\nworld\n";
        let spans = line_spans(content);
        assert_eq!(spans.len(), 3);
        assert_eq!(&content[spans[0].start..spans[0].end], "hello");
        assert_eq!(&content[spans[1].start..spans[1].end], "world");
    }

    #[test]
    fn line_spans_empty_content() {
        let spans = line_spans("");
        assert!(spans.is_empty());
    }

    #[test]
    fn line_spans_no_trailing_newline() {
        let content = "one\ntwo";
        let spans = line_spans(content);
        assert_eq!(spans.len(), 2);
        assert_eq!(&content[spans[0].start..spans[0].end], "one");
        assert_eq!(&content[spans[1].start..spans[1].end], "two");
    }
}
