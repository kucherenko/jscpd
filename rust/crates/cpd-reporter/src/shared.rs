// shared.rs — common reporter utilities to keep output formatting DRY.

use cpd_core::models::{CloneKind, CpdClone, Fragment, SimilarityMethod, StatRow, Statistics};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

/// ANSI terminal styling that respects `--no-colors`.
pub struct Style {
    no_colors: bool,
}

impl Style {
    pub fn new(no_colors: bool) -> Self {
        Self { no_colors }
    }

    pub fn dim(&self, text: &str) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[90m{}\x1b[39m", text)
        }
    }

    pub fn red(&self, text: &str) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[31m{}\x1b[39m", text)
        }
    }

    /// `text` in the ANSI foreground colour `code` (32 green, 33 yellow, ...).
    pub fn paint(&self, text: &str, code: u8) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[{code}m{text}\x1b[39m")
        }
    }

    pub fn bold(&self, text: &str) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[1m{}\x1b[22m", text)
        }
    }

    pub fn bold_green(&self, text: &str) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[1m\x1b[32m{}\x1b[39m\x1b[22m", text)
        }
    }

    pub fn green_prefix(&self, message: &str) -> String {
        if self.no_colors {
            message.to_string()
        } else {
            format!("\x1b[32m{}\x1b[39m", message)
        }
    }

    /// `text` as a solid badge chip: `code` becomes the background, via
    /// reverse video, so it reads as a filled pill rather than coloured text.
    pub fn chip(&self, text: &str, code: u8) -> String {
        if self.no_colors {
            text.to_string()
        } else {
            format!("\x1b[1m\x1b[{code}m\x1b[7m{text}\x1b[27m\x1b[39m\x1b[22m")
        }
    }
}

pub fn make_row(fmt: &str, row: &StatRow) -> [String; 7] {
    [
        fmt.to_string(),
        row.sources.to_string(),
        row.lines.to_string(),
        row.tokens.to_string(),
        row.clones.to_string(),
        format!("{} ({:.2}%)", row.duplicated_lines, row.percentage),
        format!("{} ({:.2}%)", row.duplicated_tokens, row.percentage_tokens),
    ]
}

/// Iterate over format statistics sorted by format name.
///
/// `callback` receives `(format_name, stat_row)` for each known format, followed
/// by `("Total:", total_row)`.
pub fn for_each_sorted_format<F>(stats: &Statistics, mut callback: F)
where
    F: FnMut(&str, &StatRow),
{
    let mut format_names: Vec<&str> = stats.formats.keys().map(|s| s.as_str()).collect();
    format_names.sort();
    for fmt in &format_names {
        if let Some(row) = stats.formats.get(*fmt) {
            callback(fmt, row);
        }
    }
    callback("Total:", &stats.total);
}

/// Prints the statistics table in the jscpd console style.
pub fn print_table(stats: &Statistics, style: &Style, box_chars: BoxChars) {
    let headers = [
        "Format",
        "Files analyzed",
        "Total lines",
        "Total tokens",
        "Clones found",
        "Duplicated lines",
        "Duplicated tokens",
    ];

    let sorted_formats: BTreeMap<&str, &StatRow> =
        stats.formats.iter().map(|(k, v)| (k.as_str(), v)).collect();

    let format_rows: Vec<[String; 7]> = sorted_formats
        .iter()
        .map(|(fmt, row)| make_row(fmt, row))
        .collect();

    let total_row = make_row("Total:", &stats.total);

    let mut widths = [0usize; 7];
    for (i, h) in headers.iter().enumerate() {
        widths[i] = h.len();
    }
    for row in format_rows.iter().chain(std::iter::once(&total_row)) {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.len());
        }
    }

    print_sep(
        &widths,
        box_chars.top_left,
        box_chars.top_mid,
        box_chars.top_right,
        style,
    );
    print_row(
        &headers.map(|h| h.to_string()),
        &widths,
        true,
        style,
        box_chars.vsep,
    );
    for row in &format_rows {
        print_sep(
            &widths,
            box_chars.mid_left,
            box_chars.mid_mid,
            box_chars.mid_right,
            style,
        );
        print_row(row, &widths, false, style, box_chars.vsep);
    }
    print_sep(
        &widths,
        box_chars.mid_left,
        box_chars.mid_mid,
        box_chars.mid_right,
        style,
    );
    print_row(&total_row, &widths, false, style, box_chars.vsep);
    print_sep(
        &widths,
        box_chars.bot_left,
        box_chars.bot_mid,
        box_chars.bot_right,
        style,
    );
}

/// Set of box-drawing characters used by `print_table`.
pub struct BoxChars {
    pub top_left: char,
    pub top_mid: char,
    pub top_right: char,
    pub mid_left: char,
    pub mid_mid: char,
    pub mid_right: char,
    pub bot_left: char,
    pub bot_mid: char,
    pub bot_right: char,
    pub hsep: char,
    pub vsep: char,
}

impl BoxChars {
    /// ASCII-friendly box drawing characters.
    pub fn ascii() -> Self {
        Self {
            top_left: '┌',
            top_mid: '┬',
            top_right: '┐',
            mid_left: '├',
            mid_mid: '┼',
            mid_right: '┤',
            bot_left: '└',
            bot_mid: '┴',
            bot_right: '┘',
            hsep: '─',
            vsep: '│',
        }
    }

    /// Unicode box drawing characters.
    pub fn unicode() -> Self {
        Self {
            top_left: '\u{250c}',
            top_mid: '\u{252c}',
            top_right: '\u{2510}',
            mid_left: '\u{251c}',
            mid_mid: '\u{253c}',
            mid_right: '\u{2524}',
            bot_left: '\u{2514}',
            bot_mid: '\u{2534}',
            bot_right: '\u{2518}',
            hsep: '\u{2500}',
            vsep: '\u{2502}',
        }
    }
}

fn print_sep(widths: &[usize], left: char, mid: char, right: char, style: &Style) {
    let mut s = String::new();
    s.push(left);
    for (i, &w) in widths.iter().enumerate() {
        for _ in 0..(w + 2) {
            s.push('─');
        }
        if i < widths.len() - 1 {
            s.push(mid);
        }
    }
    s.push(right);
    println!("{}", style.dim(&s));
}

fn print_row(cells: &[String; 7], widths: &[usize], header: bool, style: &Style, vsep: char) {
    let sep = style.dim(&vsep.to_string());
    print!("{}", sep);
    for (i, cell) in cells.iter().enumerate() {
        if header {
            let text = style.red(&format!(" {:width$} ", cell, width = widths[i]));
            print!("{}{}", text, sep);
        } else if i == 0 && cell == "Total:" {
            let padded = format!("{:<width$}", cell, width = widths[i]);
            print!(" {}{} {}", style.bold(cell), &padded[cell.len()..], sep);
        } else {
            print!(" {:width$} {}", cell, sep, width = widths[i]);
        }
    }
    println!();
}

// Canonical implementations live in cpd-core so cpd-finder (blame) resolves
// paths identically; re-exported here to keep the reporter-facing API stable.
pub use cpd_core::paths::{clean_source_id, resolve_fragment_path};

/// The folder a fragment's file path starts from and the path itself, for the
/// reports a code host reads: `base` and the path from it when the file lies
/// inside `base`; the scan path and the file's path otherwise.
pub fn path_from_base(base: Option<&Path>, frag: &Fragment) -> (Option<String>, String) {
    let file = clean_source_id(&frag.source_id).to_string();
    let Some(root) = &frag.source_root else {
        return (None, file);
    };
    match join_from_base(base, Path::new(root), &file) {
        Some(path) => (base.map(|b| b.to_string_lossy().into_owned()), path),
        // From the root itself: only the separators change.
        None => {
            let path = join_from_base(Some(Path::new(root)), Path::new(root), &file);
            (Some(root.clone()), path.unwrap_or(file))
        }
    }
}

/// `file` of the folder `root` as a path from `base`, with `/` separators;
/// none when the file is outside `base`. The root itself may be above `base`:
/// that of a scan of `.` and `../b` is the parent of the working directory.
pub fn join_from_base(base: Option<&Path>, root: &Path, file: &str) -> Option<String> {
    let path = root.join(file);
    // Windows file paths come with backslashes, elsewhere a backslash
    // is part of the name: components() splits only at separators.
    let parts: Vec<_> = path
        .strip_prefix(base?)
        .ok()?
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    Some(parts.join("/"))
}

/// Read the text lines from `content` between `[start_line, end_line]` (1-indexed, inclusive).
pub fn extract_lines(content: &str, start_line: u32, end_line: u32) -> String {
    content
        .lines()
        .skip(start_line.saturating_sub(1) as usize)
        .take(end_line.saturating_sub(start_line.saturating_sub(1)) as usize)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A file's text and where its lines start, so that a fragment is found
/// without walking the lines before it.
#[derive(Clone)]
pub struct SourceText {
    pub(crate) text: String,
    /// Line `n` starts at `line_starts[n - 1]`.
    pub(crate) line_starts: Vec<usize>,
}

impl SourceText {
    pub fn new(text: String) -> Self {
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { text, line_starts }
    }

    /// Lines `start..=end`, as [`extract_lines`] reads them from the whole
    /// text.
    pub fn lines(&self, start: u32, end: u32) -> String {
        let from = self
            .line_starts
            .get(start.saturating_sub(1) as usize)
            .map_or(self.text.len(), |&at| at);
        let count = end.saturating_sub(start.saturating_sub(1));
        extract_lines(&self.text[from..], 1, count)
    }
}

/// Load file contents once per resolved path. Returns the cached entry when available.
pub fn read_file_cached<'a>(
    cache: &'a mut HashMap<String, SourceText>,
    fragment: &Fragment,
) -> &'a SourceText {
    cache
        .entry(resolve_fragment_path(fragment))
        .or_insert_with_key(|path| {
            SourceText::new(cpd_finder::source::read(path).unwrap_or_default())
        })
}

/// Read the source text for a fragment from disk, if available.
pub fn fragment_text(cache: &mut HashMap<String, SourceText>, fragment: &Fragment) -> String {
    read_file_cached(cache, fragment).lines(fragment.start.line, fragment.end.line)
}

/// Byte offset where 1-indexed `line` begins in `content`, matching
/// `cpd_tokenizer::line_index::LineIndex`.
fn line_start_byte(content: &str, line: u32) -> Option<usize> {
    if line == 0 {
        return None;
    }
    if line == 1 {
        return Some(0);
    }
    let target = (line - 1) as usize;
    let mut seen = 0usize;
    for (idx, &b) in content.as_bytes().iter().enumerate() {
        if b == b'\n' {
            seen += 1;
            if seen == target {
                return Some(idx + 1);
            }
        }
    }
    None
}

/// Byte span `(start_byte, end_byte)` of `fragment` inside `content`.
///
/// Uses `start`/`end` byte offsets (verified against `(line, column)`) when
/// available so tokens on the first or last line outside the clone are
/// excluded. Falls back to `(line, column)` offsets when columns are present,
/// and to whole lines for synthetic line-only fragments.
pub fn fragment_byte_span(content: &str, fragment: &Fragment) -> Option<(usize, usize)> {
    if content.is_empty() {
        return None;
    }
    if let (Some(s_line), Some(e_line)) = (
        line_start_byte(content, fragment.start.line),
        line_start_byte(content, fragment.end.line),
    ) {
        let s_expected = s_line.saturating_add(fragment.start.column as usize);
        let e_expected = e_line.saturating_add(fragment.end.column as usize);
        let s_off = fragment.start.offset as usize;
        let e_off = fragment.end.offset as usize;
        let offsets_match = s_off == s_expected && e_off == e_expected;
        let has_columns = fragment.start.column > 0 || fragment.end.column > 0;
        if (offsets_match || has_columns)
            && s_expected < e_expected
            && e_expected <= content.len()
            && content.is_char_boundary(s_expected)
            && content.is_char_boundary(e_expected)
        {
            return Some((s_expected, e_expected));
        }

        // Line-only fallback: cover [start.line ..= end.line] inclusive.
        let end_line_end =
            line_start_byte(content, fragment.end.line.saturating_add(1)).unwrap_or(content.len());
        if s_line < end_line_end {
            return Some((s_line, end_line_end));
        }
    }
    None
}

/// The texts a clone is known by, in SARIF and in a baseline: its two
/// snippets. None when neither snippet can be read from disk.
pub fn identity_texts(
    cache: &mut HashMap<String, SourceText>,
    clone: &CpdClone,
) -> Option<(String, String)> {
    let snippet_a = fragment_text(cache, &clone.fragment_a);
    let snippet_b = fragment_text(cache, &clone.fragment_b);
    if snippet_a.is_empty() && snippet_b.is_empty() {
        return None;
    }
    Some((snippet_a, snippet_b))
}

fn is_embedded_fragment(fragment: &Fragment, format: &str) -> bool {
    fragment
        .source_id
        .strip_suffix(format)
        .and_then(|rest| rest.strip_suffix(':'))
        .is_some_and(|path| !path.is_empty())
}

fn host_format_for_path(path: &str) -> Option<&'static str> {
    let p = std::path::Path::new(path);
    if let Some(name) = p.file_name().and_then(|n| n.to_str())
        && let Some(fmt) = cpd_tokenizer::formats::get_format_by_file_name(name)
    {
        return Some(fmt);
    }
    let ext = p.extension().and_then(|e| e.to_str())?;
    cpd_tokenizer::formats::get_format_by_extension(ext)
}

fn tokenize_file_for_identity(
    resolved_path: &str,
    content: &str,
    format: &str,
    embedded: bool,
) -> Vec<cpd_core::models::DetectionToken> {
    let options =
        cpd_tokenizer::tokenizer::TokenizeOptions::new(cpd_tokenizer::tokenizer::Mode::Weak);
    let mut tokens = if embedded && let Some(host_fmt) = host_format_for_path(resolved_path) {
        cpd_tokenizer::tokenizer::tokenize_to_detection_maps(host_fmt, content, &options)
            .into_iter()
            .find(|m| m.format == format)
            .map(|m| m.tokens)
            .unwrap_or_default()
    } else {
        cpd_tokenizer::tokenizer::tokenize_to_detection(format, content, &options)
    };
    if tokens.windows(2).any(|w| w[0].range[0] > w[1].range[0]) {
        tokens.sort_by_key(|t| (t.range[0], t.range[1]));
    }
    tokens
}

fn slice_token_hashes(
    tokens: &[cpd_core::models::DetectionToken],
    start_byte: usize,
    end_byte: usize,
) -> Vec<u64> {
    let lo = tokens.partition_point(|t| t.range[0] < start_byte);
    tokens[lo..]
        .iter()
        .take_while(|t| t.range[0] < end_byte)
        .filter(|t| t.range[1] <= end_byte)
        .map(|t| t.raw_hash)
        .collect()
}

type TokenKey = (String, String, bool);

/// The files of a set of clones and their tokens without whitespace and
/// comments, for the fingerprints of a baseline. Each file is read and
/// tokenized once, in parallel on the pool detection runs on: its 64 MiB
/// stack holds the deeply nested files detection holds.
pub(crate) struct FingerprintCache {
    files: HashMap<String, String>,
    tokens: HashMap<TokenKey, Vec<cpd_core::models::DetectionToken>>,
}

impl FingerprintCache {
    pub(crate) fn new(clones: &[CpdClone]) -> Self {
        use rayon::prelude::*;
        let mut keys: Vec<TokenKey> = clones
            .iter()
            .flat_map(|clone| {
                [&clone.fragment_a, &clone.fragment_b].map(|fragment| {
                    (
                        resolve_fragment_path(fragment),
                        clone.format.clone(),
                        is_embedded_fragment(fragment, &clone.format),
                    )
                })
            })
            .collect();
        keys.sort();
        keys.dedup();
        let pool = cpd_finder::orchestrate::build_thread_pool(None);
        let loaded: Vec<_> = pool.install(|| {
            keys.into_par_iter()
                .map(|key| {
                    let content = cpd_finder::source::read(&key.0).unwrap_or_default();
                    let tokens = tokenize_file_for_identity(&key.0, &content, &key.1, key.2);
                    (key, content, tokens)
                })
                .collect()
        });
        let mut cache = Self {
            files: HashMap::new(),
            tokens: HashMap::new(),
        };
        for (key, content, tokens) in loaded {
            cache.files.insert(key.0.clone(), content);
            cache.tokens.insert(key, tokens);
        }
        cache
    }

    pub(crate) fn clone_pair_hash(&self, clone: &CpdClone) -> Option<String> {
        let (hashes_a, text_a) = self.fragment_identity(&clone.fragment_a, &clone.format);
        let (hashes_b, text_b) = self.fragment_identity(&clone.fragment_b, &clone.format);
        if text_a.is_empty() && text_b.is_empty() {
            return None;
        }
        let digest = if !hashes_a.is_empty() || !hashes_b.is_empty() {
            cpd_core::hash::token_pair_hash(&hashes_a, &hashes_b)
        } else {
            cpd_core::hash::snippet_pair_hash(text_a, text_b)
        };
        Some(format!("{:016x}", digest))
    }

    fn fragment_identity(&self, fragment: &Fragment, format: &str) -> (Vec<u64>, &str) {
        let resolved = resolve_fragment_path(fragment);
        let Some(content) = self.files.get(&resolved) else {
            return (Vec::new(), "");
        };
        let Some((start, end)) = fragment_byte_span(content, fragment) else {
            return (Vec::new(), "");
        };
        let key = (
            resolved,
            format.to_string(),
            is_embedded_fragment(fragment, format),
        );
        let hashes = self
            .tokens
            .get(&key)
            .map(|tokens| slice_token_hashes(tokens, start, end))
            .unwrap_or_default();
        (hashes, &content[start..end])
    }
}

/// Content hash identifying a clone pair: the 16-hex-char `snippet_pair_hash`
/// of the texts it is known by ([`identity_texts`]), insensitive to fragment
/// order. This is the same identity used by SARIF `partialFingerprints` and
/// the baseline file. None when neither snippet can be read from disk.
pub fn clone_pair_hash(
    cache: &mut HashMap<String, SourceText>,
    clone: &CpdClone,
) -> Option<String> {
    let (a, b) = identity_texts(cache, clone)?;
    Some(format!(
        "{:016x}",
        cpd_core::hash::snippet_pair_hash(&a, &b)
    ))
}

/// Print a source snippet for a fragment, with optional color dimming.
pub fn print_snippet(fragment: &Fragment, style: &Style, max_display: usize) {
    let resolved = resolve_fragment_path(fragment);
    let content = match cpd_finder::source::read(&resolved) {
        Ok(c) => c,
        Err(_) => return,
    };

    let start = fragment.start.line.saturating_sub(1) as usize;
    let end = fragment.end.line as usize;

    let lines: Vec<&str> = content.lines().collect();
    let snippet_lines = lines.get(start..end.min(lines.len())).unwrap_or(&[]);

    let truncated = snippet_lines.len() > max_display;
    let display_lines = if truncated {
        &snippet_lines[..max_display]
    } else {
        snippet_lines
    };

    for (i, line) in display_lines.iter().enumerate() {
        let line_num = fragment.start.line as usize + i;
        let prefix = format!("{:>4} │ ", line_num);
        println!("{}{}", style.dim(&prefix), line);
    }
    if truncated {
        let remaining = snippet_lines.len() - max_display;
        println!("{}", style.dim(&format!("     … {} more lines", remaining)));
    }
}

/// Format a clone location summary line, e.g. `file [1:1 - 10:10]`.
pub fn format_location(
    source_id: &str,
    start_line: u32,
    start_col: u32,
    end_line: u32,
    end_col: u32,
) -> String {
    format!(
        "{} [{}:{} - {}:{}]",
        source_id,
        start_line,
        start_col + 1,
        end_line,
        end_col + 1
    )
}

/// Label for a clone header: the format, plus `, renamed` for Type-2 clones,
/// `, similar (gap) ~0.91` / `, similar (ast) ~0.75` for near-miss clones —
/// the method matters because the two scores are not comparable — and
/// `, semantic ~0.78` for Type-4 clones, whose score is a cosine similarity.
pub fn clone_label(
    format: &str,
    kind: CloneKind,
    similarity: Option<f32>,
    method: Option<SimilarityMethod>,
) -> String {
    match (kind, similarity) {
        (CloneKind::Exact, _) => format.to_string(),
        (CloneKind::Renamed, _) => format!("{format}, renamed"),
        (CloneKind::Similar, Some(s)) => match method {
            Some(m) => format!("{format}, similar ({}) ~{s:.2}", m.as_str()),
            None => format!("{format}, similar ~{s:.2}"),
        },
        (CloneKind::Similar, None) => format!("{format}, similar"),
        (CloneKind::Semantic, Some(s)) => format!("{format}, semantic ~{s:.2}"),
        (CloneKind::Semantic, None) => format!("{format}, semantic"),
    }
}

/// Print a clone header line in console style: `Clone found (format)`, with a
/// `, renamed` / `, similar ~0.91` suffix for non-exact clones and a ` [NEW]`
/// marker for clones absent from the baseline.
pub fn print_clone_header(style: &Style, clone: &CpdClone) {
    let header = style.bold(&format!(
        "Clone found ({})",
        clone_label(
            &clone.format,
            clone.kind,
            clone.similarity,
            clone.similarity_method
        )
    ));
    let is_new = clone.is_new;
    if is_new {
        println!("{} {}", header, style.red("[NEW]"));
    } else {
        println!("{}", header);
    }
}

/// Print the two fragment location lines for a clone (console-full style).
pub fn print_clone_locations(_style: &Style, clone: &CpdClone) {
    let fa = &clone.fragment_a;
    let fb = &clone.fragment_b;
    println!(
        " - {}",
        format_location(
            &fa.source_id,
            fa.start.line,
            fa.start.column,
            fa.end.line,
            fa.end.column
        )
    );
    println!(
        "   {}",
        format_location(
            &fb.source_id,
            fb.start.line,
            fb.start.column,
            fb.end.line,
            fb.end.column
        )
    );
}

/// Build the standard duplication summary sentence used by silent/markdown reporters.
pub fn summary_line(
    clones_len: usize,
    total: &cpd_core::models::StatRow,
    format_count: usize,
) -> String {
    format!(
        "Duplications detection: Found {} exact clones with {}({:.2}%) duplicated lines in {} ({} formats) files.",
        clones_len, total.duplicated_lines, total.percentage, total.sources, format_count,
    )
}

/// Print the trailing "Found N clones" summary line. When a baseline marked
/// clones as new, the count is qualified with "(M new)".
pub fn print_found_count(clones: &[CpdClone], new_clones: u64, style: &Style) {
    let suffix = if new_clones > 0 {
        format!(" ({} new)", new_clones)
    } else {
        String::new()
    };
    println!(
        "{}",
        style.dim(&format!("Found {} clones{}.", clones.len(), suffix))
    );
}

/// Print the report trailer shared by console-style reporters.
pub fn print_report_trailer(
    clones: &[CpdClone],
    stats: &Statistics,
    style: &Style,
    box_chars: BoxChars,
) {
    print_table(stats, style, box_chars);
    print_found_count(clones, stats.total.new_clones, style);
}

/// Print the "No duplicates found." message used by console-style reporters.
pub fn print_no_duplicates(style: &Style) {
    println!("{}", style.dim("No duplicates found."));
}

/// Shared skeleton for console-style reporters.
///
/// Prints the empty-clones message, invokes `render_clone` for each clone, then prints the
/// statistics table and found-count summary.
pub fn report_console_style<F>(
    clones: &[CpdClone],
    stats: &Statistics,
    style: &Style,
    box_chars: BoxChars,
    mut render_clone: F,
) where
    F: FnMut(&CpdClone),
{
    if clones.is_empty() {
        print_no_duplicates(style);
    } else {
        for clone in clones {
            render_clone(clone);
        }
    }
    print_report_trailer(clones, stats, style, box_chars);
}

/// Print a green "X report saved to PATH" message, respecting `--no-colors`.
/// `label` is the kind of report, e.g. `CSV`.
pub fn print_saved_report(style: &Style, label: &str, path: &std::path::Path) {
    let msg = format!("{} report saved to {}", label, path.display());
    println!("{}", style.green_prefix(&msg));
}

/// Write serialized report content to `output_dir/<filename>` and print the saved message.
pub fn write_report_file<C: AsRef<[u8]>>(
    output_dir: &std::path::Path,
    filename: &str,
    content: C,
    style: &Style,
    label: &str,
) -> Result<std::path::PathBuf, std::io::Error> {
    write_report_file_with(output_dir, filename, style, label, |out| {
        out.write_all(content.as_ref())
    })
}

/// [`write_report_file`] for a report too large to hold in memory: `write`
/// writes the content piece by piece.
pub fn write_report_file_with(
    output_dir: &std::path::Path,
    filename: &str,
    style: &Style,
    label: &str,
    write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> Result<std::path::PathBuf, std::io::Error> {
    std::fs::create_dir_all(output_dir)?;
    let path = output_dir.join(filename);
    replace_file(&path, write)?;
    print_saved_report(style, label, &path);
    Ok(path)
}

/// Write the file at `path` through a temporary file renamed into place. A
/// scanned repository can commit a link where jscpd writes, so a link at
/// `path` is replaced, never followed: its target may be a file git or a
/// shell runs. A run stopped halfway leaves the old file whole.
pub fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let old = std::fs::symlink_metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|old| old.permissions());
    let (temporary, file) = temporary_beside(path, old.as_ref())?;
    let replaces_file = old.is_some();
    let mut out = BufWriter::new(file);
    let written = write(&mut out)
        // Dropping the writer would hide the error of the last write.
        .and_then(|()| out.flush())
        .and_then(|()| match old {
            Some(old) => std::fs::set_permissions(&temporary, old),
            None => Ok(()),
        });
    // Windows does not rename a file that is still open.
    drop(out);
    written
        .and_then(|()| move_into_place(&temporary, path, replaces_file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
}

#[cfg(not(windows))]
fn move_into_place(temporary: &Path, path: &Path, _replaces_file: bool) -> std::io::Result<()> {
    std::fs::rename(temporary, path)
}

/// A renamed file has the access rules of its folder on Windows, which could
/// open up a report kept private. `ReplaceFileW` gives it those of the file
/// it replaces.
#[cfg(windows)]
fn move_into_place(temporary: &Path, path: &Path, replaces_file: bool) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut c_void,
            reserved: *mut c_void,
        ) -> i32;
    }

    if !replaces_file {
        return std::fs::rename(temporary, path);
    }
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    // The full form of a path has no limit of 260 characters. Only the folder
    // is resolved: a link put at `path` by now must not lead to its target.
    let folder = match path.parent() {
        Some(folder) if folder != Path::new("") => folder.canonicalize()?,
        _ => Path::new(".").canonicalize()?,
    };
    let full = |file: &Path| wide(&folder.join(file.file_name().unwrap_or_default()));
    let (replaced, replacement) = (full(path), full(temporary));
    let null = std::ptr::null_mut();
    // SAFETY: both names end in a zero and outlive the call, and the other
    // pointers may be null.
    let done = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            std::ptr::null(),
            0,
            null,
            null,
        )
    };
    if done != 0 {
        return Ok(());
    }
    let failed = std::io::Error::last_os_error();
    // A replacement that stops halfway can have removed the old file, and the
    // temporary one is then the only copy.
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => std::fs::rename(temporary, path),
        _ => Err(failed),
    }
}

/// A new file in the folder of `path`. `create_new` refuses a name that is
/// taken, by a link too, so a link committed under a guessed name is passed
/// over. The file starts with no more access than `old`, the permissions of
/// the file it replaces: a private report stays private while it is written.
fn temporary_beside(
    path: &Path,
    old: Option<&std::fs::Permissions>,
) -> std::io::Result<(std::path::PathBuf, File)> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(old) = old {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(old.mode() & 0o777);
    }
    // Nobody else can open the file before it has the rules of the old one.
    #[cfg(windows)]
    if old.is_some() {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let mut attempt = 0u32;
    loop {
        let name = format!(".jscpd-{}-{attempt}.tmp", std::process::id());
        let temporary = path.with_file_name(name);
        match options.open(&temporary) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists && attempt < 1000 => attempt += 1,
            opened => return opened.map(|file| (temporary, file)),
        }
    }
}

/// Print the opt-in blocks that follow a console-style report: the repeated
/// responses of `--har`, the `--summary` tables and the `--history` chart.
/// Shared by every reporter that writes to stdout so these features render the
/// same everywhere.
pub fn print_appendices(ctx: &crate::context::ReportContext, style: &Style) {
    if let Some(boundaries) = ctx.boundaries {
        crate::boundaries_render::print_boundaries(boundaries, style);
    }
    if let Some(repeats) = ctx.repeats {
        crate::repeats_render::print_repeats(repeats, style);
    }
    if let Some(summary) = ctx.summary {
        crate::summary_render::print_summary(summary, style);
    }
    if let Some(history) = ctx.history {
        crate::history_render::print_history(history, style);
    }
}

/// A path as SARIF's `artifactLocation.uri`: the bytes a URI cannot carry as
/// they are (RFC 3986), `#`, `?` and `%` among them, are percent-encoded. So
/// is `:`, since what comes before it in `c:d.ts` reads as a scheme.
pub(crate) fn uri_path(path: &str) -> String {
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    let mut uri = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=@/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(test)]
pub mod fixtures {
    use crate::context::ReportContext;
    use cpd_core::models::{CpdClone, Fragment, Location, StatRow, Statistics};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// Build a minimal Statistics total with the given duplication percentage and duplicated lines.
    pub fn stats_with_pct(pct: f64, lines: u64) -> Statistics {
        Statistics {
            total: StatRow {
                lines: 100,
                tokens: 500,
                sources: 5,
                clones: 2,
                duplicated_lines: lines,
                duplicated_tokens: 50,
                percentage: pct,
                percentage_tokens: pct,
                new_duplicated_lines: 0,
                new_clones: 0,
            },
            formats: HashMap::new(),
            detection_date: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    /// Generate a test asserting that `Reporter::report` succeeds on an empty clone list.
    #[macro_export]
    macro_rules! assert_empty_report_ok {
        ($test_name:ident, $reporter:ty) => {
            #[test]
            fn $test_name() {
                let output_dir = std::path::PathBuf::from("/tmp");
                let opts = $crate::reporter::ReporterOptions::new(output_dir.clone());
                let reporter = <$reporter>::new(&opts);
                let ctx = $crate::shared::fixtures::empty_ctx();
                assert!(
                    $crate::reporter::Reporter::report(&reporter, &[], &ctx, &output_dir,).is_ok()
                );
            }
        };
    }

    /// Generate a test asserting that the reporter `name()` returns the expected value.
    #[macro_export]
    macro_rules! assert_reporter_name {
        ($test_name:ident, $reporter:ty, $expected:expr) => {
            #[test]
            fn $test_name() {
                let opts = $crate::reporter::ReporterOptions::new(std::path::PathBuf::from("/tmp"));
                let reporter = <$reporter>::new(&opts);
                assert_eq!($crate::reporter::Reporter::name(&reporter), $expected);
            }
        };
    }

    /// Run a file-writing reporter over `clones` with `stats` into a fresh
    /// temp dir and return the content of `file_name`. `configure` adjusts the
    /// options before `make` builds the reporter from them.
    pub fn report_to_file<R: crate::reporter::Reporter>(
        prefix: &str,
        file_name: &str,
        clones: &[CpdClone],
        stats: &Statistics,
        configure: impl FnOnce(&mut crate::reporter::ReporterOptions),
        make: impl FnOnce(&crate::reporter::ReporterOptions) -> R,
    ) -> String {
        report_to_file_timed(
            prefix,
            file_name,
            clones,
            stats,
            Duration::ZERO,
            configure,
            make,
        )
    }

    /// [`report_to_file`] with an explicit detection duration, for reporters
    /// that print the elapsed time.
    pub fn report_to_file_timed<R: crate::reporter::Reporter>(
        prefix: &str,
        file_name: &str,
        clones: &[CpdClone],
        stats: &Statistics,
        duration: Duration,
        configure: impl FnOnce(&mut crate::reporter::ReporterOptions),
        make: impl FnOnce(&crate::reporter::ReporterOptions) -> R,
    ) -> String {
        let dir = tmp_dir(prefix);
        let mut opts = crate::reporter::ReporterOptions::new(dir.clone());
        configure(&mut opts);
        let reporter = make(&opts);
        let ctx = ReportContext::new(stats, duration);
        reporter.report(clones, &ctx, &dir).unwrap();
        std::fs::read_to_string(dir.join(file_name)).unwrap()
    }

    /// Run a stdout reporter over an empty clone list with `stats` and return
    /// its result, for reporters that write nothing to disk.
    pub fn report_result<R: crate::reporter::Reporter>(
        stats: &Statistics,
        configure: impl FnOnce(&mut crate::reporter::ReporterOptions),
        make: impl FnOnce(&crate::reporter::ReporterOptions) -> R,
    ) -> Result<(), crate::reporter::ReporterError> {
        let dir = PathBuf::from("/tmp");
        let mut opts = crate::reporter::ReporterOptions::new(dir.clone());
        configure(&mut opts);
        let reporter = make(&opts);
        let ctx = ReportContext::new(stats, Duration::ZERO);
        reporter.report(&[], &ctx, &dir)
    }

    /// Leaked empty statistics for tests that need a `ReportContext<'static>`.
    pub fn empty_ctx() -> ReportContext<'static> {
        let stats = Box::leak(Box::new(empty_stats()));
        ReportContext::new(stats, Duration::ZERO)
    }

    /// Write `text` to `name` under `dir` and return a fragment covering
    /// lines `start..=end` of it.
    pub fn file_fragment(dir: &Path, name: &str, text: &str, start: u32, end: u32) -> Fragment {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        Fragment::new(
            path.to_string_lossy().into_owned(),
            Location::new(start, 0, 0),
            Location::new(end, 0, 0),
            [0, text.len() as u32],
        )
    }

    pub fn tmp_dir(prefix: &str) -> PathBuf {
        // A process-wide counter guarantees uniqueness across parallel test
        // threads; timestamps alone can collide and make tests share a dir.
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cpd-{}-{}-{}",
            prefix,
            std::process::id(),
            NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).ok();
        dir
    }

    pub fn empty_stats() -> Statistics {
        Statistics {
            total: StatRow::default(),
            formats: HashMap::new(),
            detection_date: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    pub fn one_clone_stats() -> Statistics {
        let mut formats = HashMap::new();
        formats.insert(
            "javascript".to_string(),
            StatRow {
                lines: 100,
                tokens: 500,
                sources: 5,
                clones: 1,
                duplicated_lines: 10,
                duplicated_tokens: 50,
                percentage: 10.0,
                percentage_tokens: 10.0,
                new_duplicated_lines: 0,
                new_clones: 0,
            },
        );
        Statistics {
            total: StatRow {
                lines: 100,
                tokens: 500,
                sources: 5,
                clones: 1,
                duplicated_lines: 10,
                duplicated_tokens: 50,
                percentage: 10.0,
                percentage_tokens: 10.0,
                new_duplicated_lines: 0,
                new_clones: 0,
            },
            formats,
            detection_date: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    pub fn make_clone(source_a: &str, source_b: &str, token_count: u32) -> CpdClone {
        make_clone_with_lines(source_a, source_b, 1, 10, token_count)
    }

    pub fn make_clone_with_lines(
        source_a: &str,
        source_b: &str,
        start_line: u32,
        end_line: u32,
        token_count: u32,
    ) -> CpdClone {
        let start = Location {
            line: start_line,
            column: 0,
            offset: 0,
        };
        let end = Location {
            line: end_line,
            column: 0,
            offset: 100,
        };
        make_clone_with_locations(source_a, source_b, start.clone(), end.clone(), token_count)
    }

    pub fn make_clone_with_locations(
        source_a: &str,
        source_b: &str,
        start: Location,
        end: Location,
        token_count: u32,
    ) -> CpdClone {
        let frag_a = Fragment {
            source_id: source_a.to_string(),
            source_root: None,
            start: start.clone(),
            end: end.clone(),
            range: [0, 100],
            blame: None,
        };
        let frag_b = Fragment {
            source_id: source_b.to_string(),
            source_root: None,
            start,
            end,
            range: [0, 100],
            blame: None,
        };
        CpdClone::exact("javascript".to_string(), frag_a, frag_b, token_count)
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use cpd_core::models::Location;

    fn path_in_src(source_id: &str) -> String {
        let at = Location::new(1, 0, 0);
        let mut frag = Fragment::new(source_id, at.clone(), at, [0, 0]);
        frag.source_root = Some("/repo/src".to_string());
        path_from_base(Some(Path::new("/repo")), &frag).1
    }

    #[test]
    fn path_from_base_joins_with_slashes_only() {
        // join() puts a backslash here on Windows.
        let file = Path::new("sub").join("a.ts");
        assert_eq!(path_in_src(&file.to_string_lossy()), "src/sub/a.ts");
    }

    #[test]
    fn path_from_base_outside_the_base_has_slashes_only() {
        let at = cpd_core::models::Location {
            line: 1,
            column: 0,
            offset: 0,
        };
        let file = Path::new("sub").join("a.ts");
        let mut frag = Fragment::new(&*file.to_string_lossy(), at.clone(), at, [0, 0]);
        frag.source_root = Some("/repo/src".to_string());
        let (root, path) = path_from_base(None, &frag);
        assert_eq!(
            (root.as_deref(), path.as_str()),
            (Some("/repo/src"), "sub/a.ts")
        );
    }

    #[test]
    fn join_from_base_takes_a_root_above_the_base() {
        let from = |file| join_from_base(Some(Path::new("/repo/a")), Path::new("/repo"), file);
        assert_eq!(from("a/src/x.ts").as_deref(), Some("src/x.ts"));
        assert_eq!(from("b/src/x.ts"), None);
        assert_eq!(from("ab/x.ts"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn path_from_base_keeps_a_backslash_in_a_file_name() {
        assert_eq!(path_in_src(r"sub/a\b.ts"), r"src/sub/a\b.ts");
    }
}

#[cfg(test)]
mod replace_file_tests {
    use super::replace_file;
    use std::io::Write;

    #[test]
    fn a_failed_write_keeps_the_old_file_and_leaves_no_temporary_one() {
        let dir = super::fixtures::tmp_dir("replace-failed");
        let path = dir.join("report.csv");
        std::fs::write(&path, "old").unwrap();
        let failed = replace_file(&path, |out| {
            out.write_all(b"half")?;
            Err(std::io::Error::other("stopped"))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn links_at_the_path_and_at_the_temporary_name_are_not_followed() {
        let dir = super::fixtures::tmp_dir("replace-link");
        let target = dir.join("target");
        std::fs::write(&target, "mine").unwrap();
        let path = dir.join("report.csv");
        let guessed = dir.join(format!(".jscpd-{}-0.tmp", std::process::id()));
        for link in [&path, &guessed] {
            std::os::unix::fs::symlink(&target, link).unwrap();
        }
        replace_file(&path, |out| out.write_all(b"report")).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "report");
        assert!(!std::fs::symlink_metadata(&path).unwrap().is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_private_while_it_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let dir = super::fixtures::tmp_dir("replace-private");
        let path = dir.join("report.csv");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let mode =
            |file: &std::path::Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        replace_file(&path, |out| {
            for entry in std::fs::read_dir(&dir)? {
                assert_eq!(mode(&entry?.path()), 0o600);
            }
            out.write_all(b"new")
        })
        .unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn a_file_at_a_long_path_is_replaced() {
        let dir = super::fixtures::tmp_dir("replace-long").join("long-folder-name/".repeat(20));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.csv");
        for content in ["first", "second"] {
            replace_file(&path, |out| out.write_all(content.as_bytes())).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        }
    }

    #[test]
    fn a_file_that_goes_away_during_the_write_is_written_again() {
        let dir = super::fixtures::tmp_dir("replace-gone");
        let path = dir.join("report.csv");
        std::fs::write(&path, "old").unwrap();
        replace_file(&path, |out| {
            std::fs::remove_file(&path)?;
            out.write_all(b"new")
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_link_put_there_during_the_write_is_not_followed() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_file as symlink;
        let dir = super::fixtures::tmp_dir("replace-swapped");
        let (path, target) = (dir.join("report.csv"), dir.join("target"));
        std::fs::write(&path, "old").unwrap();
        std::fs::write(&target, "mine").unwrap();
        // Windows can refuse to replace the link, but not write through it.
        let _ = replace_file(&path, |out| {
            std::fs::remove_file(&path)?;
            symlink(&target, &path)?;
            out.write_all(b"new")
        });
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
    }

    #[cfg(windows)]
    #[test]
    fn a_replaced_file_keeps_its_access_rules() {
        let dir = super::fixtures::tmp_dir("replace-acl");
        let path = dir.join("report.csv");
        std::fs::write(&path, "a longer old report").unwrap();
        let icacls = |args: &[&str]| {
            let out = std::process::Command::new("icacls")
                .arg(&path)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let inherited = icacls(&[]);
        // Everyone, by the id that is the same in every language.
        icacls(&["/grant", "*S-1-1-0:R"]);
        let private = icacls(&[]);
        assert_ne!(private, inherited);
        replace_file(&path, |out| out.write_all(b"new")).unwrap();
        assert_eq!(icacls(&[]), private);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn source_text_reads_the_lines_extract_lines_does() {
        for text in [
            "",
            "\n",
            "a",
            "a\n",
            "a\r\nb\rc\n\n\u{e9}\nlast",
            "a\n\nb\n",
        ] {
            let source = SourceText::new(text.to_string());
            for start in 0..8 {
                for end in 0..8 {
                    assert_eq!(
                        source.lines(start, end),
                        extract_lines(text, start, end),
                        "lines {start}..={end} of {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn clone_label_shows_kind_method_and_score() {
        assert_eq!(
            clone_label("javascript", CloneKind::Exact, None, None),
            "javascript"
        );
        assert_eq!(
            clone_label("javascript", CloneKind::Renamed, None, None),
            "javascript, renamed"
        );
        assert_eq!(
            clone_label(
                "javascript",
                CloneKind::Similar,
                Some(0.91),
                Some(SimilarityMethod::Gap)
            ),
            "javascript, similar (gap) ~0.91"
        );
        assert_eq!(
            clone_label(
                "typescript",
                CloneKind::Similar,
                Some(0.752),
                Some(SimilarityMethod::Ast)
            ),
            "typescript, similar (ast) ~0.75"
        );
        assert_eq!(
            clone_label("java", CloneKind::Similar, None, None),
            "java, similar"
        );
        assert_eq!(
            clone_label("rust", CloneKind::Semantic, Some(0.7849), None),
            "rust, semantic ~0.78"
        );
    }
}
