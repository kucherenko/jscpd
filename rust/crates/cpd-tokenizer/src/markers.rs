//! The code between `jscpd:ignore-start` and `jscpd:ignore-end`.
//!
//! A marker is found by its text, in a comment or not. What one without its
//! partner does differs by tokenizer, so each has its function here.

const START: &str = "jscpd:ignore-start";
const END: &str = "jscpd:ignore-end";

pub(crate) fn is_start(line: &str) -> bool {
    line.contains(START)
}

pub(crate) fn is_end(line: &str) -> bool {
    line.contains(END)
}

/// The byte ranges between `jscpd:ignore-start` and `jscpd:ignore-end`,
/// as the JavaScript tokenizer reads them. Each runs from the end of
/// a start marker to the next end marker: a second start inside it changes
/// nothing, and a start with no end after it marks nothing. The markers are
/// found by their text, as the generic tokenizer finds them, so a `/*` or
/// `//` in a string, template or regular expression has no say in where a
/// range ends (issue #1257), and a marker inside a template literal or JSX
/// text still counts.
pub(crate) fn between_markers(source: &str) -> Vec<[usize; 2]> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(at) = source[from..].find(START) {
        let start = from + at + START.len();
        let Some(length) = source[start..].find(END) else {
            break;
        };
        ranges.push([start, start + length]);
        from = start + length + END.len();
    }
    ranges
}

/// The byte ranges whose tokens the generic tokenizer marks as ignored or
/// drops: from the start of a line with `jscpd:ignore-start` through the
/// end of the next line with `jscpd:ignore-end`, to the end of the source
/// when none follows. A line with `jscpd:ignore-end` is dropped whole, even
/// outside a block.
pub(crate) fn lines_with_markers(source: &str) -> Vec<[usize; 2]> {
    let mut ranges = Vec::new();
    let mut open: Option<usize> = None;
    let mut offset = 0usize;
    for raw in source.split_inclusive('\n') {
        let trimmed = raw.trim();
        let end = offset + raw.len();
        if is_start(trimmed) && open.is_none() {
            open = Some(offset);
        }
        if is_end(trimmed) {
            ranges.push([open.take().unwrap_or(offset), end]);
        }
        offset = end;
    }
    ranges.extend(open.map(|start| [start, source.len()]));
    ranges
}

/// The byte ranges of the lines from one with `jscpd:ignore-start` through the
/// next with `jscpd:ignore-end`, as the Markdown tokenizer reads them: a start
/// with no end after it marks nothing, and of two starts the last counts.
pub(crate) fn closed_line_regions(content: &str) -> Vec<[usize; 2]> {
    let lines = crate::line_index::line_spans(content);
    let mut ranges = Vec::new();
    let mut in_ignore = false;
    let mut ignore_start: usize = 0;
    for span in &lines {
        let line = &content[span.start..span.end];
        if is_start(line) {
            in_ignore = true;
            ignore_start = span.start;
        } else if is_end(line) && in_ignore {
            let end = span.next_start.min(content.len());
            ranges.push([ignore_start, end]);
            in_ignore = false;
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of the ranges each tokenizer reads in `source`: JavaScript,
    /// the generic one and Markdown.
    fn regions(source: &str) -> [Vec<&str>; 3] {
        [
            between_markers(source),
            lines_with_markers(source),
            closed_line_regions(source),
        ]
        .map(|ranges| ranges.iter().map(|&[from, to]| &source[from..to]).collect())
    }

    #[test]
    fn a_region_holds_whole_lines_but_in_javascript() {
        let source = "a\n# jscpd:ignore-start\nb\n# jscpd:ignore-end\nc\n";
        let lines = "# jscpd:ignore-start\nb\n# jscpd:ignore-end\n";
        assert_eq!(regions(source), [vec!["\nb\n# "], vec![lines], vec![lines]]);
    }

    #[test]
    fn a_start_without_an_end_counts_in_generic_languages_only() {
        let source = "a\n# jscpd:ignore-start\nb\n";
        let rest = vec!["# jscpd:ignore-start\nb\n"];
        assert_eq!(regions(source), [vec![], rest, vec![]]);
    }

    #[test]
    fn an_end_without_a_start_drops_its_line_in_generic_languages_only() {
        let source = "a\nb # jscpd:ignore-end\nc\n";
        let line = vec!["b # jscpd:ignore-end\n"];
        assert_eq!(regions(source), [vec![], line, vec![]]);
    }

    #[test]
    fn of_two_starts_markdown_takes_the_last() {
        let source = "jscpd:ignore-start\na\njscpd:ignore-start\nb\njscpd:ignore-end";
        let last = vec!["jscpd:ignore-start\nb\njscpd:ignore-end"];
        assert_eq!(
            regions(source),
            [vec!["\na\njscpd:ignore-start\nb\n"], vec![source], last]
        );
    }
}
