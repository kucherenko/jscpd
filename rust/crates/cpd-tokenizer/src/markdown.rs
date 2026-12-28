// markdown.rs

use std::collections::BTreeMap;

use cpd_core::models::{DetectionToken, Location, Token, TokenKind};

use crate::embedded::blank_ranges_preserve_newlines;
use crate::formats::resolve_format;
use crate::line_index::LineIndex;
use crate::tokenizer::{Mode, NameRules, TokenMap, TokenizeOptions, tokenize_block_to_detection};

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

#[derive(Debug, Clone)]
struct MarkdownFence {
    format: String,
    block_start: usize,
    inner_start: usize,
    inner_end: usize,
    block_end: usize,
}

struct FenceOpen {
    marker: u8,
    len: usize,
    info: String,
}

fn parse_opening_fence(line: &str) -> Option<FenceOpen> {
    // ponytail: split on first byte so the marker check and run-length are separate phases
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

fn extract_code_fences(content: &str, lines: &[LineSpan]) -> Vec<MarkdownFence> {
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

/// Front matter: YAML between a `---` on the first line and the next line
/// that is `---` or `...` from its first column. The first `---` is a
/// thematic break instead when a blank line follows it, as Pandoc reads it,
/// or when a code fence opens before the closing line: front matter holds no
/// fence (issue #1223).
fn extract_front_matter(content: &str, lines: &[LineSpan]) -> Option<MarkdownFence> {
    // ponytail: front-matter opener is `---` on its own line; reject anything else
    // up front so the line scan only runs on real candidates.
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
    // ponytail: skip the opener line (idx 0) and walk the rest with a numeric
    // counter so we avoid the `.enumerate().skip(1)` chain shape used in jscpd-rs.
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

/// The blocks of a Markdown file in order: its front matter, then its code
/// fences. No two overlap, since front matter holds no fence.
fn markdown_blocks(content: &str) -> Vec<MarkdownFence> {
    let lines = line_spans(content);
    extract_front_matter(content, &lines)
        .into_iter()
        .chain(extract_code_fences(content, &lines))
        .collect()
}

pub(crate) fn collect_ignore_byte_ranges(content: &str) -> Vec<[usize; 2]> {
    let lines = line_spans(content);
    let mut ranges = Vec::new();
    let mut in_ignore = false;
    let mut ignore_start: usize = 0;
    for span in &lines {
        let line = &content[span.start..span.end];
        if line.contains("jscpd:ignore-start") {
            in_ignore = true;
            ignore_start = span.start;
        } else if line.contains("jscpd:ignore-end") && in_ignore {
            let end = span.next_start.min(content.len());
            ranges.push([ignore_start, end]);
            in_ignore = false;
        }
    }
    ranges
}

/// Detection tokens of `tokens`, whose names compare by `rules` (see
/// [`NameRules::of`]).
pub fn tokens_to_detection(
    tokens: Vec<Token>,
    options: &TokenizeOptions,
    rules: NameRules,
) -> Vec<DetectionToken> {
    crate::tokenizer::detection_tokens(tokens, options, rules, &[])
}

pub fn offset_detection_tokens(
    tokens: &mut [DetectionToken],
    byte_offset: usize,
    start_location: &Location,
) {
    let line_offset = start_location.line.saturating_sub(1);
    let col_offset = start_location.column;
    for t in tokens.iter_mut() {
        t.start.line += line_offset;
        t.end.line += line_offset;
        t.start.offset += byte_offset as u32;
        t.end.offset += byte_offset as u32;
        t.range[0] += byte_offset;
        t.range[1] += byte_offset;
        if t.start.line == start_location.line {
            t.start.column += col_offset;
        }
        if t.end.line == start_location.line {
            t.end.column += col_offset;
        }
    }
}

/// The code fences of a Markdown file as [`tokenize_markdown_maps`] splits
/// them: each fence's format, resolved the same way, and the byte range of
/// its code in `source`. Fences inside a `jscpd:ignore` region and empty
/// fences are left out; front matter is not a fence.
pub fn code_blocks(source: &str) -> Vec<(String, std::ops::Range<usize>)> {
    blocks_with_code(source, extract_code_fences(source, &line_spans(source)))
}

/// Every block of a Markdown file that [`tokenize_markdown_maps`] tokenizes
/// in a language of its own: the front matter, as YAML, and the code fences
/// as [`code_blocks`] gives them.
pub fn embedded_blocks(source: &str) -> Vec<(String, std::ops::Range<usize>)> {
    blocks_with_code(source, markdown_blocks(source))
}

/// The format and the byte range of the code of each of `blocks` that holds
/// code outside a `jscpd:ignore` region.
fn blocks_with_code(
    source: &str,
    blocks: Vec<MarkdownFence>,
) -> Vec<(String, std::ops::Range<usize>)> {
    let ignore_ranges = collect_ignore_byte_ranges(source);
    blocks
        .into_iter()
        .filter(|f| f.inner_start < f.inner_end)
        .filter(|f| {
            !ignore_ranges
                .iter()
                .any(|[rs, re]| f.inner_start < *re && f.inner_end > *rs)
        })
        .map(|f| {
            let format = resolve_format(&f.format).unwrap_or("text").to_string();
            (format, f.inner_start..f.inner_end)
        })
        .collect()
}

/// The tokens of what `fences` leave of a Markdown file.
fn prose_detection(
    source: &str,
    fences: &[MarkdownFence],
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let sanitized = blank_ranges_preserve_newlines(
        source,
        &fences
            .iter()
            .map(|f| [f.block_start, f.block_end])
            .collect::<Vec<_>>(),
    );
    let body_tokens = crate::generic::tokenize_generic(&sanitized, "markdown");
    // Prose has words, not code identifiers. Keep their values while still
    // applying the original normalization options to the embedded languages.
    let prose_options = TokenizeOptions {
        ignore_identifiers: false,
        ..options.clone()
    };
    let mut tokens = tokens_to_detection(body_tokens, &prose_options, NameRules::default());
    tokens.retain(|t| t.range[0] < t.range[1]);
    tokens
}

pub fn tokenize_markdown_maps(source: &str, options: &TokenizeOptions) -> Vec<TokenMap> {
    if source.is_empty() {
        return Vec::new();
    }

    let ignore_ranges = collect_ignore_byte_ranges(source);

    let fences = markdown_blocks(source);
    let line_index = LineIndex::new(source.as_bytes());

    let mut maps = Vec::new();
    if !options.no_prose {
        let prose = prose_detection(source, &fences, options);
        if !prose.is_empty() {
            maps.push(TokenMap {
                format: "markdown".to_string(),
                tokens: prose,
            });
        }
    }

    let mut embedded_maps: BTreeMap<String, Vec<DetectionToken>> = BTreeMap::new();
    for fence in &fences {
        let inner = &source[fence.inner_start..fence.inner_end];
        let resolved = resolve_format(&fence.format).unwrap_or("text");
        // A fence of Markdown holds prose too.
        if options.no_prose && resolved == "markdown" {
            continue;
        }
        let outer_ignored = ignore_ranges
            .iter()
            .any(|[rs, re]| fence.inner_start < *re && fence.inner_end > *rs);

        let mut inner_tokens =
            tokenize_block_to_detection(resolved, inner, fence.inner_start, options);

        if outer_ignored {
            for t in &mut inner_tokens {
                t.range = [0, 0]; // mark as ignored by zeroing range
            }
            continue;
        }

        let inner_start_loc = line_index.location(fence.inner_start);
        offset_detection_tokens(&mut inner_tokens, fence.inner_start, &inner_start_loc);

        embedded_maps
            .entry(resolved.to_string())
            .or_default()
            .extend(inner_tokens);
    }

    for (format, tokens) in embedded_maps {
        maps.push(TokenMap { format, tokens });
    }

    maps
}

/// The display tokens of a Markdown file with its prose removed, fences of
/// Markdown and the fences the prose tells to ignore included: those a full
/// scan of the blocks that stay gives, with line numbers that count only
/// these blocks (see [`TokenizeOptions::no_prose`]).
pub fn tokenize_markdown_code(source: &str, mode: Mode) -> Vec<Token> {
    let mut blocks = markdown_blocks(source);
    blocks.retain(|block| resolve_format(&block.format) != Some("markdown"));
    // A region marked inside the blocks stays with them for the full scan.
    let mut ignore_ranges = collect_ignore_byte_ranges(source);
    let in_block = |at: usize| {
        blocks
            .iter()
            .any(|block| (block.block_start..block.block_end).contains(&at))
    };
    ignore_ranges.retain(|[start, end]| !(in_block(*start) && in_block(*end - 1)));
    blocks.retain(|block| {
        !ignore_ranges
            .iter()
            .any(|[start, end]| (*start..*end).contains(&block.inner_start))
    });
    let code: String = blocks
        .iter()
        .map(|block| &source[block.block_start..block.block_end])
        .collect();
    crate::tokenizer::tokenize("markdown", &code, mode)
}

pub fn tokenize_markdown(source: &str, mode: Mode) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }

    let mut in_ignore = false;
    let mut ignore_ranges: Vec<(u32, u32)> = Vec::new();
    let mut ignore_start = 0u32;

    for (line_idx, line) in source.lines().enumerate() {
        let line_num = line_idx as u32 + 1;
        if line.contains("jscpd:ignore-start") {
            in_ignore = true;
            ignore_start = line_num;
        } else if line.contains("jscpd:ignore-end") && in_ignore {
            ignore_ranges.push((ignore_start, line_num));
            in_ignore = false;
        }
    }

    let fences = extract_fences(source);
    let mut all_tokens = Vec::new();

    // Prose body: blank out fenced code blocks and front matter, then
    // tokenize the remainder as markdown — mirrors tokenize_markdown_maps so
    // prose-only files (no code fences) still produce display tokens and are
    // counted as analyzed.
    let blanked_ranges: Vec<[usize; 2]> = markdown_blocks(source)
        .iter()
        .map(|f| [f.block_start, f.block_end])
        .collect();
    let sanitized = blank_ranges_preserve_newlines(source, &blanked_ranges);
    let mut body_tokens = crate::generic::tokenize_generic(&sanitized, "markdown");
    for token in &mut body_tokens {
        let in_outer_ignore = ignore_ranges
            .iter()
            .any(|(start, end)| token.start.line >= *start && token.start.line <= *end);
        if in_outer_ignore {
            token.kind = TokenKind::Ignore;
        }
    }
    all_tokens.extend(body_tokens);

    for fence in &fences {
        let in_outer_ignore = ignore_ranges
            .iter()
            .any(|(start, end)| fence.start_line >= *start && fence.start_line <= *end);

        let format = fence.language.as_deref().unwrap_or("text");
        let mut fence_tokens = crate::tokenizer::tokenize(format, &fence.content, mode);

        let line_offset = fence.start_line.saturating_sub(1);
        for token in &mut fence_tokens {
            token.start.line += line_offset;
            token.end.line += line_offset;
            if in_outer_ignore {
                token.kind = TokenKind::Ignore;
            }
        }

        all_tokens.extend(fence_tokens);
    }

    // Body and fence tokens are collected separately — restore source order.
    all_tokens.sort_by_key(|t| (t.start.line, t.start.column));
    all_tokens
}

// Legacy line-based fence extraction used by the display-path tokenize_markdown()
struct CodeFence {
    language: Option<String>,
    content: String,
    start_line: u32,
}

fn extract_fences(source: &str) -> Vec<CodeFence> {
    let mut fences = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_lang: Option<String> = None;
    let mut fence_content = String::new();
    let mut fence_start_line = 0u32;

    for (line_idx, line) in source.lines().enumerate() {
        let line_num = line_idx as u32 + 1;
        let trimmed = line.trim_start();

        if !in_fence {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let fc = trimmed.chars().next().unwrap_or('`');
                let rest = trimmed.trim_start_matches(fc).trim();
                fence_lang = if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                };
                fence_char = fc;
                in_fence = true;
                fence_content.clear();
                fence_start_line = line_num + 1;
            }
        } else {
            let close_trimmed = trimmed.trim_end();
            if is_closing_fence_legacy(close_trimmed, fence_char) {
                fences.push(CodeFence {
                    language: fence_lang.take(),
                    content: fence_content.clone(),
                    start_line: fence_start_line,
                });
                fence_content.clear();
                in_fence = false;
            } else {
                fence_content.push_str(line);
                fence_content.push('\n');
            }
        }
    }

    fences
}

fn is_closing_fence_legacy(line: &str, fence_char: char) -> bool {
    if !line.starts_with(fence_char) {
        return false;
    }
    let count = line.chars().take_while(|&c| c == fence_char).count();
    if count < 3 {
        return false;
    }
    line.chars().skip(count).all(|c| c == ' ' || c == '\t')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::Mode;

    // --- legacy display-path tests ---

    const MD_WITH_JS: &str = "# Header\n\nSome prose.\n\n```javascript\nfunction hello() { return 42; }\n```\n\nMore prose.\n";
    const MD_NO_FENCES: &str = "# Just a Header\n\nSome plain text with no code.\n";
    const MD_UNKNOWN_LANG: &str = "```unknownlang999\nhello world\n```\n";
    const MD_WITH_IGNORE: &str = "<!-- jscpd:ignore-start -->\n```javascript\nconst x = 1;\n```\n<!-- jscpd:ignore-end -->\n```javascript\nconst y = 2;\n```\n";

    #[test]
    fn js_fence_produces_tokens() {
        let tokens = tokenize_markdown(MD_WITH_JS, Mode::Mild);
        let hello = tokens
            .iter()
            .find(|t| t.value == "hello")
            .expect("the fenced function name is a token");
        assert_eq!(hello.start.line, 6, "placed on its line of the file");
        assert!(tokens.iter().any(|t| t.value == "prose"), "{tokens:?}");
    }

    #[test]
    fn no_fences_produces_prose_tokens() {
        let tokens = tokenize_markdown(MD_NO_FENCES, Mode::Mild);
        assert!(
            !tokens.is_empty(),
            "Markdown with no fences must still produce prose tokens (issue #883)"
        );
    }

    #[test]
    fn unknown_lang_fence_does_not_panic() {
        let result = std::panic::catch_unwind(|| tokenize_markdown(MD_UNKNOWN_LANG, Mode::Mild));
        assert!(result.is_ok(), "unknown language fence must not panic");
    }

    #[test]
    fn empty_markdown_returns_empty() {
        let tokens = tokenize_markdown("", Mode::Mild);
        assert!(tokens.is_empty());
    }

    #[test]
    fn ignore_region_suppresses_fence_tokens() {
        let tokens = tokenize_markdown(MD_WITH_IGNORE, Mode::Mild);
        let kind_of = |value: &str| {
            tokens
                .iter()
                .find(|t| t.value == value)
                .map(|t| t.kind.clone())
                .unwrap_or_else(|| panic!("no token {value}: {tokens:?}"))
        };
        assert_eq!(kind_of("x"), TokenKind::Ignore, "inside the region");
        assert_ne!(kind_of("y"), TokenKind::Ignore, "after the region");
    }

    // --- tokenize_markdown_maps tests ---

    fn default_options() -> TokenizeOptions {
        TokenizeOptions::new(Mode::Mild)
    }

    fn find_map<'a>(maps: &'a [TokenMap], format: &str) -> Option<&'a TokenMap> {
        maps.iter().find(|m| m.format == format)
    }

    fn assert_has_format(maps: &[TokenMap], format: &str, msg: &str) {
        assert!(find_map(maps, format).is_some(), "{}", msg);
    }

    #[test]
    fn maps_empty_source_returns_empty() {
        let maps = tokenize_markdown_maps("", &default_options());
        assert!(maps.is_empty());
    }

    #[test]
    fn maps_js_fence_produces_javascript_entry() {
        let source = "# Title\n\n```javascript\nfunction hello() { return 42; }\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js_map = find_map(&maps, "javascript");
        assert!(js_map.is_some(), "must have a javascript TokenMap");
        assert!(
            !js_map.unwrap().tokens.is_empty(),
            "javascript tokens must be non-empty"
        );
    }

    #[test]
    fn maps_multi_format_returns_separate_token_maps() {
        let source = "```javascript\nvar x = 1;\n```\n```python\ny = 2\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert_has_format(&maps, "javascript", "must have javascript TokenMap");
        assert_has_format(&maps, "python", "must have python TokenMap");
    }

    #[test]
    fn maps_no_fences_produces_markdown_prose_only() {
        let source = "# Just prose\n\nNo code here.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert_has_format(&maps, "markdown", "must have markdown TokenMap for prose");
        assert!(
            maps.iter().all(|m| m.format == "markdown"),
            "no other formats expected"
        );
    }

    #[test]
    fn maps_unknown_language_skipped() {
        let source = "```xyzunknown999\nhello world\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            maps.iter().all(|m| m.format != "xyzunknown999"),
            "unknown language should not produce its own format map"
        );
    }

    #[test]
    fn maps_tilde_fences_supported() {
        let source = "~~~javascript\nconst x = 1;\n~~~\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "tilde fences must produce javascript TokenMap"
        );
    }

    #[test]
    fn maps_yaml_front_matter() {
        let source = "---\ntitle: Hello\nauthor: World\n---\n\nSome prose.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_some(),
            "YAML front matter must produce yaml TokenMap"
        );
    }

    #[test]
    fn maps_front_matter_with_ellipsis_terminator() {
        let source = "---\ntitle: Hello\n...\n\nMore text.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_some(),
            "... must terminate front matter as yaml"
        );
    }

    #[test]
    fn maps_front_matter_without_closing_is_prose() {
        let source = "---\nthis is not front matter\nit has no closing marker\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_none(),
            "unclosed --- must not be treated as yaml"
        );
    }

    #[test]
    fn maps_ignore_region_suppresses_fence_tokens() {
        let source = "<!-- jscpd:ignore-start -->\n```javascript\nconst x = 1;\n```\n<!-- jscpd:ignore-end -->\n```javascript\nconst y = 2;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        let texts: Vec<&str> = js
            .tokens
            .iter()
            .map(|t| &source[t.range[0]..t.range[1]])
            .collect();
        assert_eq!(texts, ["const", "y", "=", "2", ";"]);
    }

    #[test]
    fn maps_backtick_tilde_do_not_close_each_other() {
        let source = "```javascript\nconst a = 1;\n~~~\nconst b = 2;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        assert!(
            js.tokens
                .iter()
                .any(|t| &source[t.range[0]..t.range[1]] == "b"),
            "the code after `~~~` is still inside the backtick fence"
        );
    }

    #[test]
    fn fences_that_never_close_are_skipped_in_one_pass() {
        // Every opener used to read the rest of the file for its closer:
        // 20 000 of them took 3.6 s in a release build and 92 s in a debug
        // one.
        let source = "```x\n~~~y\n".repeat(10_000);
        let started = std::time::Instant::now();
        assert!(code_blocks(&source).is_empty());
        let maps = tokenize_markdown_maps(&source, &default_options());
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert_eq!(formats, ["markdown"]);
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    }

    #[test]
    fn maps_closing_fence_length_must_match() {
        let source = "````javascript\nconst x = 1;\n```\nconst z = 2;\n````\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        assert!(
            js.tokens
                .iter()
                .any(|t| &source[t.range[0]..t.range[1]] == "z"),
            "a shorter fence does not close a longer one"
        );
    }

    #[test]
    fn maps_fence_with_info_string_space() {
        let source = "```javascript extra info\nconst x = 1;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "first whitespace-delimited token is the language"
        );
    }

    #[test]
    fn maps_returns_markdown_prose_tokens() {
        let source = "# Header\n\nSome prose.\n\n```javascript\nvar x;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let md_map = find_map(&maps, "markdown");
        assert!(md_map.is_some(), "must have markdown TokenMap for prose");
        assert!(
            !md_map.unwrap().tokens.is_empty(),
            "prose must produce tokens"
        );
    }

    #[test]
    fn maps_detection_tokens_have_valid_positions() {
        let source = "Intro.\n\n```javascript\nconst x = 1;\n  return x;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        let placed: Vec<(&str, u32, u32)> = js
            .tokens
            .iter()
            .map(|t| {
                (
                    &source[t.range[0]..t.range[1]],
                    t.start.line,
                    t.start.column,
                )
            })
            .collect();
        assert_eq!(placed[0], ("const", 4, 0));
        assert!(placed.contains(&("return", 5, 2)), "{placed:?}");
    }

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

    #[test]
    fn byte_offsets_are_correct_for_front_matter() {
        let source = "---\ntitle: Hello\n---\n\nText.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let yaml = find_map(&maps, "yaml").expect("yaml map");
        let texts: Vec<&str> = yaml
            .tokens
            .iter()
            .map(|t| &source[t.range[0]..t.range[1]])
            .collect();
        assert_eq!(texts, ["title", ":", "Hello"]);
        let prose = find_map(&maps, "markdown").expect("prose");
        assert!(
            prose
                .tokens
                .iter()
                .all(|t| &source[t.range[0]..t.range[1]] != "title"),
            "front matter is not prose"
        );
    }

    #[test]
    fn maps_synonym_resolution() {
        let source = "```node\nconst x = 1;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "node must resolve to javascript"
        );
    }

    #[test]
    fn maps_shell_resolves_to_bash() {
        let source = "```shell\necho hello\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "bash").is_some(),
            "shell must resolve to bash"
        );
    }
}
