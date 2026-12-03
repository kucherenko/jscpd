use crate::orchestrate::{FilePreparer, pool_key, splits_blocks};
use cpd_core::detect::PreparedSource;
use cpd_core::models::{CloneKind, CpdClone, Fragment};
use cpd_tokenizer::tokenizer::{Mode, code_ignore_ranges, ignored_ranges};
use std::collections::HashSet;

const START: &str = "jscpd:ignore-start";
const END: &str = "jscpd:ignore-end";
const AMBIGUOUS: &str = "unable to audit an ambiguous jscpd:ignore region";

#[derive(Debug, Default, Clone, Copy)]
pub struct IgnoreAudit {
    pub require_reason: bool,
    pub unused: bool,
    pub fail_on_unused: bool,
}

#[derive(Debug)]
pub struct IgnoreDiagnostic {
    pub path: String,
    pub line: usize,
    pub message: String,
    pub error: bool,
    pub(crate) unverified_format: Option<String>,
}

pub(crate) struct IgnoreProbe {
    pub path: String,
    pub real_path: String,
    pub regions: Vec<(usize, [usize; 2])>,
    pub replacement: Vec<PreparedSource>,
    format: String,
}

/// Extract the body of a standalone comment. A block closer must be the
/// first closer in the line, so code after a comment cannot be stripped.
pub(crate) fn standalone_comment(line: &str) -> Option<&str> {
    let line = line.trim_start_matches('\u{feff}').trim();
    for (open, close) in [("<!--", "-->"), ("{/*", "*/}"), ("/*", "*/"), ("@*", "*@")] {
        if let Some(body) = line.strip_prefix(open) {
            let body = body.strip_suffix(close)?;
            let delimiter = if open == "{/*" { "*/" } else { close };
            return (!body.contains(delimiter)).then(|| body.trim());
        }
    }
    ["//", "#", "--", ";"]
        .into_iter()
        .find_map(|prefix| line.strip_prefix(prefix))
        .map(str::trim)
}

fn standalone_marker_line(source: &str, marker: usize, name: &str) -> Option<[usize; 2]> {
    let start = source[..marker].rfind('\n').map_or(0, |at| at + 1);
    let end = marker + source[marker..].find('\n').unwrap_or(source.len() - marker);
    let body = standalone_comment(&source[start..end])?;
    body.starts_with(name).then_some([start, end])
}

pub(crate) fn inspect(
    audit: IgnoreAudit,
    preparer: &FilePreparer<'_>,
    id: &str,
    real_path: &str,
    format: &str,
    content: &str,
    directive_ranges: &[[usize; 2]],
) -> (Vec<IgnoreDiagnostic>, Option<IgnoreProbe>) {
    let mut diagnostics = Vec::new();
    let mut regions = Vec::new();
    let mut marker_spans = Vec::new();
    let mut removed_ranges = Vec::new();
    let js = matches!(format, "javascript" | "typescript" | "jsx" | "tsx");
    let ranges = (audit.unused || js).then(|| ignored_ranges(format, content));
    for (opening, _) in content.match_indices(START) {
        let start = opening + START.len();
        // The JS tokenizer only activates paired opening markers.
        if js
            && !ranges
                .as_ref()
                .is_some_and(|ranges| ranges.iter().any(|r| r[0] == start))
        {
            continue;
        }
        let trailing = &content[start..];
        let reason = trailing.split(['\r', '\n']).next().unwrap_or_default();
        let reason_end = ["*/", "-->", "*@", END, START]
            .iter()
            .filter_map(|delimiter| reason.find(delimiter))
            .min()
            .unwrap_or(reason.len());
        let line = || {
            1 + content.as_bytes()[..opening]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
        };
        if audit.require_reason
            && (!reason.starts_with(char::is_whitespace) || reason[..reason_end].trim().is_empty())
        {
            diagnostics.push(IgnoreDiagnostic {
                path: id.into(),
                line: line(),
                message: "jscpd:ignore-start requires a reason".into(),
                error: true,
                unverified_format: None,
            });
        }
        let Some(ranges) = ranges.as_ref().filter(|_| audit.unused) else {
            continue;
        };
        let unverified = || IgnoreDiagnostic {
            path: id.into(),
            line: line(),
            message: AMBIGUOUS.into(),
            error: false,
            unverified_format: Some(format.into()),
        };
        let Some(length) = trailing.find(END) else {
            diagnostics.push(unverified());
            continue;
        };
        if trailing[..length].contains(START)
            || content[..opening].rfind(START) > content[..opening].rfind(END)
        {
            diagnostics.push(unverified());
            continue;
        }
        let end = start + length;
        let marker_lines = standalone_marker_line(content, opening, START)
            .zip(standalone_marker_line(content, end, END));
        let Some(([first, last], [closing, final_byte])) =
            marker_lines.filter(|(a, b)| a[1] < b[0] && preparer.mode() != Mode::Strict)
        else {
            diagnostics.push(unverified());
            continue;
        };
        // Blank whole comment lines so a generic tokenizer cannot see them as
        // tokens. Keeping their width lets us compare the two scans' offsets.
        let mut alternative = content.to_owned();
        alternative.replace_range(closing..final_byte, &" ".repeat(final_byte - closing));
        alternative.replace_range(first..last, &" ".repeat(last - first));
        let remaining = ignored_ranges(format, &alternative);
        let mut removed = ranges.iter().filter(|range| !remaining.contains(range));
        let Some(&removed_range) = removed.next() else {
            diagnostics.push(unverified());
            continue;
        };
        if removed.next().is_some() || remaining.iter().any(|range| !ranges.contains(range)) {
            diagnostics.push(unverified());
            continue;
        }
        removed_ranges.push(removed_range);
        marker_spans.extend([[first, last], [closing, final_byte]]);
        regions.push((line(), [last + 1, closing]));
    }
    if regions.is_empty() {
        return (diagnostics, None);
    }

    let mut alternative = content.to_owned();
    for &[start, end] in &marker_spans {
        alternative.replace_range(start..end, &" ".repeat(end - start));
    }
    let remaining: Vec<_> = ranges
        .unwrap_or_default()
        .into_iter()
        .filter(|range| !removed_ranges.contains(range))
        .collect();
    let replacement = preparer
        .prepare_with_ranges(
            id.to_owned(),
            real_path.to_owned(),
            format,
            &alternative,
            directive_ranges.to_vec(),
        )
        .map(|file| file.prepared)
        .unwrap_or_default();
    let touched_literal = replacement.iter().any(|source| {
        source.spans.iter().any(|(start, end)| {
            marker_spans.iter().any(|&[left, right]| {
                (start.offset as usize) < right && (end.offset as usize) > left
            })
        })
    });
    if touched_literal
        || ignored_ranges(format, &alternative) != remaining
        || code_ignore_ranges(content, preparer.code_ignore_regexes())
            != code_ignore_ranges(&alternative, preparer.code_ignore_regexes())
    {
        diagnostics.extend(regions.into_iter().map(|(line, _)| IgnoreDiagnostic {
            path: id.into(),
            line,
            message: AMBIGUOUS.into(),
            error: false,
            unverified_format: Some(format.into()),
        }));
        return (diagnostics, None);
    }

    (
        diagnostics,
        Some(IgnoreProbe {
            path: id.into(),
            real_path: real_path.into(),
            regions,
            replacement,
            format: format.into(),
        }),
    )
}

impl IgnoreProbe {
    fn contains_source(&self, id: &str) -> bool {
        id == self.path
            || (splits_blocks(&self.format)
                && id
                    .strip_prefix(self.path.as_str())
                    .is_some_and(|suffix| suffix.starts_with(':')))
    }
}

fn span(fragment: &Fragment) -> (&str, u32, u32) {
    (
        &fragment.source_id,
        fragment.start.offset,
        fragment.end.offset,
    )
}

fn clone_spans(clone: &CpdClone) -> ([(&str, u32, u32); 2], u32) {
    let mut spans = [span(&clone.fragment_a), span(&clone.fragment_b)];
    spans.sort_unstable();
    (spans, clone.token_count)
}

pub(crate) fn clone_key(clone: &CpdClone) -> ([(String, u32, u32); 2], u32) {
    let (spans, count) = clone_spans(clone);
    (
        spans.map(|(path, start, end)| (path.to_owned(), start, end)),
        count,
    )
}

pub(crate) fn check_unused(
    config: &crate::orchestrate::RunConfig,
    detect: impl FnOnce(Vec<PreparedSource>) -> Vec<CpdClone>,
    sources: &[PreparedSource],
    clones: &[CpdClone],
    probes: Vec<IgnoreProbe>,
    diagnostics: &mut Vec<IgnoreDiagnostic>,
) {
    let baseline: HashSet<_> = clones
        .iter()
        .filter(|clone| clone.kind == CloneKind::Exact)
        .map(clone_spans)
        .collect();
    let mut probes = probes;
    let mut alternative: Vec<_> = sources
        .iter()
        .filter(|source| !probes.iter().any(|probe| probe.contains_source(&source.id)))
        .cloned()
        .collect();
    for probe in &mut probes {
        alternative.append(&mut probe.replacement);
    }
    let restored = detect(alternative);
    let new_spans: Vec<_> = restored
        .iter()
        .filter(|clone| clone.kind == CloneKind::Exact)
        .map(clone_spans)
        .filter(|key| !baseline.contains(key))
        .flat_map(|(spans, _)| spans)
        .collect();
    // A region we could not restore might hide the other copy.
    let mut incomplete_pools = HashSet::new();
    let mut incomplete_embedded = false;
    for format in diagnostics
        .iter()
        .filter_map(|d| d.unverified_format.as_deref())
    {
        incomplete_pools.insert(pool_key(format, &config.cross_formats));
        incomplete_embedded |= splits_blocks(format);
    }
    for probe in probes {
        let incomplete = incomplete_embedded
            || (splits_blocks(&probe.format) && !incomplete_pools.is_empty())
            || incomplete_pools.contains(&pool_key(&probe.format, &config.cross_formats));
        for &(line, [left, right]) in &probe.regions {
            if !new_spans.iter().any(|&(path, start, end)| {
                probe.contains_source(path) && (start as usize) < right && (end as usize) > left
            }) {
                diagnostics.push(IgnoreDiagnostic {
                    path: probe.path.clone(),
                    line,
                    message: if incomplete {
                        "unable to verify jscpd:ignore region while other regions remain suppressed"
                    } else {
                        "unused jscpd:ignore region (checked for exact clones)"
                    }
                    .into(),
                    error: !incomplete && config.ignore_audit.fail_on_unused,
                    unverified_format: None,
                });
            }
        }
    }
}
