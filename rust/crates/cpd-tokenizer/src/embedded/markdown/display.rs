//! The tokens of a Markdown file for display.
//!
//! It finds its fences line by line, in a simpler way than detection does.

use cpd_core::models::{Token, TokenKind};

use super::fences::markdown_blocks;
use crate::embedded::blank_ranges_preserve_newlines;
use crate::markers;
use crate::tokenizer::Mode;

pub fn tokenize_markdown(source: &str, mode: Mode) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }

    let mut in_ignore = false;
    let mut ignore_ranges: Vec<(u32, u32)> = Vec::new();
    let mut ignore_start = 0u32;

    for (line_idx, line) in source.lines().enumerate() {
        let line_num = line_idx as u32 + 1;
        if markers::is_start(line) {
            in_ignore = true;
            ignore_start = line_num;
        } else if markers::is_end(line) && in_ignore {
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
