// statistics.rs
// Compute Statistics from a set of source files and detected clones.

use cpd_core::models::{
    CloneKind, CpdClone, Fragment, SourceFile, StatRow, Statistics, covered_lines,
};
use std::borrow::Cow;
use std::collections::HashMap;

pub type ExpectationSpans = HashMap<String, Vec<[u32; 2]>>;

pub(crate) fn source_id(fragment: &Fragment) -> Cow<'_, str> {
    match &fragment.source_root {
        Some(root) => Cow::Owned(
            std::path::Path::new(root)
                .join(&fragment.source_id)
                .to_string_lossy()
                .into_owned(),
        ),
        None => Cow::Borrowed(&fragment.source_id),
    }
}

/// Statistics of `sources` with `clones` found among them. The sources are
/// read once, so a caller that keeps them in several places (a server's
/// index holds them per file) passes an iterator instead of a copy.
pub fn compute<'a>(
    sources: impl IntoIterator<Item = &'a SourceFile>,
    clones: &[CpdClone],
) -> Statistics {
    compute_with_expectations(sources, clones, &ExpectationSpans::new())
}

pub fn compute_with_expectations<'a>(
    sources: impl IntoIterator<Item = &'a SourceFile>,
    clones: &[CpdClone],
    expectation_spans: &ExpectationSpans,
) -> Statistics {
    // Per-format stats, and the totals with them.
    let mut formats: HashMap<String, StatRow> = HashMap::new();
    let mut source_formats = HashMap::new();
    let (mut total_sources, mut total_lines, mut total_tokens) = (0u64, 0u64, 0u64);
    for source in sources {
        if !expectation_spans.is_empty() {
            source_formats.insert(source.id.as_str(), source.format.as_str());
        }
        let (lines, tokens) = (source.line_count(), source.tokens.len() as u64);
        total_sources += 1;
        total_lines += lines;
        total_tokens += tokens;
        let entry = formats.entry(source.format.clone()).or_default();
        entry.sources += 1;
        entry.tokens += tokens;
        entry.lines += lines;
    }

    // Matched lines of the primary fragment; whatever its span covers without
    // duplicating stays out of the percentage.
    let (mut duplicated_lines, mut duplicated_tokens) = (0, 0);
    let mut exact = HashMap::<_, Vec<&CpdClone>>::new();
    for clone in clones {
        if let Some(entry) = formats.get_mut(&clone.format) {
            entry.clones += 1;
        }
        if !expectation_spans.is_empty()
            && clone.kind == CloneKind::Exact
            && clone.unmatched_lines[0] == 0
            && expectation_spans
                .get(source_id(&clone.fragment_a).as_ref())
                .is_some_and(|spans| {
                    let [start, end] = clone.fragment_a.range;
                    spans
                        .iter()
                        .any(|&[left, right]| left <= end && start <= right)
                })
        {
            exact
                .entry((&clone.fragment_a.source_root, &clone.fragment_a.source_id))
                .or_default()
                .push(clone);
        } else {
            duplicated_lines += clone.matched_lines();
            duplicated_tokens += u64::from(clone.token_count);
            if let Some(entry) = formats.get_mut(&clone.format) {
                entry.duplicated_lines += clone.matched_lines();
                entry.duplicated_tokens += u64::from(clone.token_count);
            }
        }
    }
    // Expectations may report several counterparts for the same location.
    // Count each actionable line and token in that location once.
    for matches in exact.into_values() {
        let mut lines: Vec<_> = matches
            .iter()
            .map(|clone| (clone.fragment_a.start.line, clone.fragment_a.end.line))
            .collect();
        let mut tokens: Vec<_> = matches
            .iter()
            // Token indexes start at zero. covered_lines expects one-based spans.
            .map(|clone| (clone.fragment_a.range[0] + 1, clone.fragment_a.range[1] + 1))
            .collect();
        lines.sort_unstable();
        tokens.sort_unstable();
        let lines = covered_lines(lines);
        let tokens = covered_lines(tokens);
        duplicated_lines += u64::from(lines);
        duplicated_tokens += u64::from(tokens);
        let id = source_id(&matches[0].fragment_a);
        let format = source_formats
            .get(id.as_ref())
            .copied()
            .unwrap_or(&matches[0].format);
        if let Some(entry) = formats.get_mut(format) {
            entry.duplicated_lines += u64::from(lines);
            entry.duplicated_tokens += u64::from(tokens);
        }
    }
    let percentage = if total_lines > 0 {
        (duplicated_lines as f64 / total_lines as f64) * 100.0
    } else {
        0.0
    };
    let percentage_tokens = if total_tokens > 0 {
        (duplicated_tokens as f64 / total_tokens as f64) * 100.0
    } else {
        0.0
    };

    for row in formats.values_mut() {
        if row.lines > 0 {
            row.percentage = (row.duplicated_lines as f64 / row.lines as f64) * 100.0;
        }
        if row.tokens > 0 {
            row.percentage_tokens = (row.duplicated_tokens as f64 / row.tokens as f64) * 100.0;
        }
    }

    let detection_date = cpd_core::time::now_iso8601();

    Statistics {
        total: StatRow {
            lines: total_lines,
            tokens: total_tokens,
            sources: total_sources,
            clones: clones.len() as u64,
            duplicated_lines,
            duplicated_tokens,
            percentage,
            percentage_tokens,
            new_duplicated_lines: 0,
            new_clones: 0,
        },
        formats,
        detection_date,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::{CpdClone, Fragment, Location, SourceFile, Token, TokenKind};

    fn loc(line: u32) -> Location {
        Location {
            line,
            column: 0,
            offset: 0,
        }
    }

    fn make_token(line: u32) -> Token {
        Token {
            kind: TokenKind::Keyword,
            value: "x".to_string(),
            start: loc(line),
            end: loc(line),
        }
    }

    fn make_source(id: &str, format: &str, lines: u32) -> SourceFile {
        let tokens = (1..=lines).map(make_token).collect();
        SourceFile {
            id: id.to_string(),
            format: format.to_string(),
            tokens,
            bytes: 0,
        }
    }

    fn make_clone(format: &str, start_line: u32, end_line: u32, tc: u32) -> CpdClone {
        CpdClone::exact(
            format.to_string(),
            Fragment {
                source_id: "a.js".to_string(),
                source_root: None,
                start: loc(start_line),
                end: loc(end_line),
                range: [0, tc],
                expected: false,
                blame: None,
            },
            Fragment {
                source_id: "b.js".to_string(),
                source_root: None,
                start: loc(start_line),
                end: loc(end_line),
                range: [0, tc],
                expected: false,
                blame: None,
            },
            tc,
        )
    }

    #[test]
    fn empty_inputs_produce_zero_stats() {
        let stats = compute(&[], &[]);
        assert_eq!(stats.total.sources, 0);
        assert_eq!(stats.total.clones, 0);
        assert_eq!(stats.total.lines, 0);
        assert_eq!(stats.total.tokens, 0);
        assert_eq!(stats.total.percentage, 0.0);
    }

    #[test]
    fn sources_counted_correctly() {
        let sources = vec![make_source("a.js", "javascript", 10)];
        let stats = compute(&sources, &[]);
        assert_eq!(stats.total.sources, 1);
        assert_eq!(stats.total.tokens, 10);
        assert_eq!(stats.total.clones, 0);
    }

    #[test]
    fn clone_stats_computed() {
        let sources = vec![
            make_source("a.js", "javascript", 100),
            make_source("b.js", "javascript", 100),
        ];
        let clones = vec![make_clone("javascript", 1, 10, 50)];
        let stats = compute(&sources, &clones);
        assert_eq!(stats.total.clones, 1);
        assert_eq!(stats.total.duplicated_tokens, 50);
        // Lines 1 through 10 is ten lines, out of 200 total => 5%
        assert_eq!(stats.total.duplicated_lines, 10);
        assert!((stats.total.percentage - 5.0).abs() < 0.01);
    }

    #[test]
    fn gap_lines_of_a_merged_clone_are_not_duplicated() {
        let sources = vec![
            make_source("a.js", "javascript", 100),
            make_source("b.js", "javascript", 100),
        ];
        let mut merged = make_clone("javascript", 1, 15, 120);
        merged.unmatched_lines = [2, 0];
        let stats = compute(&sources, &[merged]);
        assert_eq!(
            stats.total.duplicated_lines, 13,
            "15-line span minus 2 gap lines"
        );
        assert_eq!(stats.formats["javascript"].duplicated_lines, 13);
    }

    #[test]
    fn per_format_stats_populated() {
        let sources = vec![make_source("a.js", "javascript", 10)];
        let stats = compute(&sources, &[]);
        assert!(stats.formats.contains_key("javascript"));
        assert_eq!(stats.formats["javascript"].sources, 1);
    }
}
