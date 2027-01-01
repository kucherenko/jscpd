//! The code fences and the front matter of a Markdown file.

use crate::formats::resolve_format;
use crate::line_index::{LineSpan, line_spans};

/// A block of a Markdown file: a code fence or the front matter. It starts at
/// its opening line, its code at `inner_start`.
#[derive(Debug, Clone)]
pub(super) struct MarkdownFence {
    pub(super) format: String,
    pub(super) block_start: usize,
    pub(super) inner_start: usize,
    pub(super) inner_end: usize,
    pub(super) block_end: usize,
}

impl MarkdownFence {
    /// Whether its code overlaps one of `ranges`.
    pub(super) fn is_in(&self, ranges: &[[usize; 2]]) -> bool {
        ranges
            .iter()
            .any(|[start, end]| self.inner_start < *end && self.inner_end > *start)
    }
}

/// The blocks of a Markdown file in order: its front matter, then its code
/// fences. No two overlap, since front matter holds no fence.
pub(super) fn markdown_blocks(content: &str) -> Vec<MarkdownFence> {
    let lines = line_spans(content);
    extract_front_matter(content, &lines)
        .into_iter()
        .chain(extract_code_fences(content, &lines))
        .collect()
}

pub(super) fn extract_code_fences(content: &str, lines: &[LineSpan]) -> Vec<MarkdownFence> {
    // The longest closing run of each marker from every line on: an opener
    // whose run is longer has no closer, and is skipped at once. Without it
    // every unclosed opener read the file to its end, and a page of them
    // took time quadratic in its lines.
    let mut longest = vec![[0usize; 2]; lines.len() + 1];
    for idx in (0..lines.len()).rev() {
        let mut runs = longest[idx + 1];
        if let Some((marker, len)) = closing_run(&content[lines[idx].start..lines[idx].end]) {
            let run = &mut runs[usize::from(marker == b'~')];
            *run = (*run).max(len);
        }
        longest[idx] = runs;
    }
    let mut fences = Vec::new();
    let mut idx = 0usize;
    while idx < lines.len() {
        let line_text = &content[lines[idx].start..lines[idx].end];
        let Some(open) = parse_opening_fence(line_text) else {
            idx += 1;
            continue;
        };
        if longest[idx + 1][usize::from(open.marker == b'~')] < open.len {
            idx += 1;
            continue;
        }
        let resolved = resolve_fence_format(&open.info);
        let close_idx = lines[idx + 1..]
            .iter()
            .position(|span| {
                let candidate = &content[span.start..span.end];
                is_closing_fence(candidate, &open)
            })
            .map(|p| idx + 1 + p);
        let Some(close_idx) = close_idx else {
            idx += 1;
            continue;
        };
        let inner_start = lines
            .get(idx + 1)
            .map(|s| s.start)
            .unwrap_or(lines[idx].next_start);
        let (inner_end, block_end) = fence_bounds(content, lines, close_idx, inner_start);
        let format = resolved.map(|r| r.to_string()).unwrap_or_else(|| {
            open.info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string()
        });
        fences.push(MarkdownFence {
            format,
            block_start: lines[idx].start,
            inner_start,
            inner_end,
            block_end,
        });
        idx = close_idx + 1;
    }
    fences
}

struct FenceOpen {
    marker: u8,
    len: usize,
    info: String,
}

fn parse_opening_fence(line: &str) -> Option<FenceOpen> {
    let (&first, rest) = line.as_bytes().split_first()?;
    let marker = first;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let len = 1 + rest.iter().take_while(|&&b| b == marker).count();
    if len < 3 {
        return None;
    }
    Some(FenceOpen {
        marker,
        len,
        info: line[len..].trim().to_string(),
    })
}

fn is_closing_fence(line: &str, open: &FenceOpen) -> bool {
    let trimmed = line.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let len = bytes.iter().take_while(|&&b| b == open.marker).count();
    len >= open.len && bytes[len..].iter().all(|&b| b == b' ' || b == b'\t')
}

/// The marker and the length of the run that `line` would close a fence
/// with, as [`is_closing_fence`] reads it.
fn closing_run(line: &str) -> Option<(u8, usize)> {
    let bytes = line.trim().as_bytes();
    let &marker = bytes.first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let len = bytes.iter().take_while(|&&b| b == marker).count();
    bytes[len..]
        .iter()
        .all(|&b| b == b' ' || b == b'\t')
        .then_some((marker, len))
}

fn resolve_fence_format(info: &str) -> Option<&'static str> {
    let tag = info.split_whitespace().next()?;
    resolve_format(tag)
}

fn fence_bounds(
    content: &str,
    lines: &[LineSpan],
    close_idx: usize,
    inner_start: usize,
) -> (usize, usize) {
    let inner_end = content[..lines[close_idx].start]
        .strip_suffix('\n')
        .map(|prefix| prefix.len())
        .unwrap_or(lines[close_idx].start)
        .max(inner_start);
    let block_end = lines[close_idx].next_start.min(content.len());
    (inner_end, block_end)
}

/// Front matter: YAML between a `---` on the first line and the next line
/// that is `---` or `...` from its first column. The first `---` is a
/// thematic break instead when a blank line follows it, as Pandoc reads it,
/// or when a code fence opens before the closing line: front matter holds no
/// fence (issue #1223).
fn extract_front_matter(content: &str, lines: &[LineSpan]) -> Option<MarkdownFence> {
    let opener_len = if content.starts_with("---\r\n") {
        5
    } else if content.starts_with("---\n") {
        4
    } else {
        return None;
    };
    let second = lines.get(1)?;
    if content[second.start..second.end].trim().is_empty() {
        return None;
    }

    // Body begins right after the opener line.
    let inner_start = opener_len;
    let close_idx = front_matter_closer(content, lines)?;
    let (inner_end, block_end) = fence_bounds(content, lines, close_idx, inner_start);
    Some(MarkdownFence {
        format: "yaml".to_string(),
        block_start: 0,
        inner_start,
        inner_end,
        block_end,
    })
}

/// Index of the first line after the opener that closes front matter, `---`
/// or `...` from the first column. `None` when no line does, or when a code
/// fence opens first.
fn front_matter_closer(content: &str, lines: &[LineSpan]) -> Option<usize> {
    let mut idx = 1usize;
    while idx < lines.len() {
        let line = &content[lines[idx].start..lines[idx].end];
        if matches!(line.trim_end(), "---" | "...") {
            return Some(idx);
        }
        if parse_opening_fence(line).is_some() {
            return None;
        }
        idx += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fences(source: &str) -> Vec<(&str, String)> {
        markdown_blocks(source)
            .into_iter()
            .map(|f| (&source[f.inner_start..f.inner_end], f.format))
            .collect()
    }

    #[test]
    fn a_fence_closes_with_its_own_marker_at_least_as_long() {
        let source = "````js\na\n```\n~~~~\n`````\nb\n~~~ Python x\nc\n~~~\n";
        assert_eq!(
            fences(source),
            [
                ("a\n```\n~~~~", "javascript".to_string()),
                ("c", "python".to_string())
            ]
        );
    }

    #[test]
    fn front_matter_comes_first_and_holds_no_fence() {
        let source = "---\na: 1\n---\n```\nb\n```\n";
        let yaml = ("a: 1", "yaml".to_string());
        assert_eq!(fences(source), [yaml, ("b", String::new())]);
        assert_eq!(fences("---\n\na\n---\n"), [], "a thematic break");
        let fence = "---\n```\nb\n```\n---\n";
        assert_eq!(fences(fence), [("b", String::new())]);
    }
}
