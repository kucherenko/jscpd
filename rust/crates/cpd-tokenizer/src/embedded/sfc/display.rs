//! The tokens of a component for display.

use cpd_core::models::Token;

use super::lang::detect_block_format;
use super::sfc_tag_names;
use super::tags::find_tag_bounds;
use crate::embedded::tokenize_blocks_shifted;
use crate::tokenizer::Mode;

#[derive(Debug, Clone)]
pub struct Block {
    pub block_format: String,
    pub content: String,
    pub start_offset: usize,
    pub start_line: u32,
}

pub fn tokenize_sfc(source: &str, file_format: &str, mode: Mode) -> Vec<Token> {
    let blocks = extract_blocks(source, file_format);
    tokenize_blocks_shifted(
        source,
        blocks
            .iter()
            .map(|b| (b.block_format.as_str(), b.content.as_str(), b.start_offset)),
        mode,
    )
}

/// Extract blocks from a Vue/Svelte/Astro file (display path).
pub fn extract_blocks(source: &str, file_format: &str) -> Vec<Block> {
    let source_lower = source.to_ascii_lowercase();
    let mut blocks = Vec::new();
    for tag in sfc_tag_names(file_format) {
        let mut search_from = 0;
        while let Some((block, next_from)) =
            find_display_block(source, &source_lower, tag, search_from)
        {
            search_from = next_from;
            blocks.push(block);
        }
    }
    blocks.sort_by_key(|b: &Block| b.start_offset);
    blocks
}

fn find_display_block(
    source: &str,
    source_lower: &str,
    tag: &str,
    from: usize,
) -> Option<(Block, usize)> {
    let (open_start, tag_end, close_start) = find_tag_bounds(source, source_lower, tag, from)?;

    let attrs = &source[open_start + 1 + tag.len()..tag_end];
    let content = source[tag_end..close_start].to_string();
    let content_len = content.len();
    let start_line = source[..tag_end].lines().count() as u32 + 1;
    let block_format = detect_block_format(attrs, tag, false);

    Some((
        Block {
            block_format,
            content,
            start_offset: tag_end,
            start_line,
        },
        tag_end + content_len,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedded::sfc::testing::{VUE_FILE, VUE_TS_FILE};

    #[test]
    fn vue_file_extracts_three_blocks() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        assert_eq!(blocks.len(), 3, "must find template, script, style blocks");
    }

    #[test]
    fn script_block_default_format_is_javascript() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        let script = blocks.iter().find(|b| b.block_format == "javascript");
        assert!(script.is_some(), "plain <script> must be javascript format");
    }

    #[test]
    fn script_lang_ts_produces_typescript_format() {
        let blocks = extract_blocks(VUE_TS_FILE, "vue");
        let ts_block = blocks.iter().find(|b| b.block_format == "typescript");
        assert!(
            ts_block.is_some(),
            "<script lang=\"ts\"> must produce typescript format"
        );
    }

    #[test]
    fn unknown_lang_does_not_panic() {
        let source = "<script lang=\"unknownlang123\">\nconst x = 1;\n</script>\n";
        let result = std::panic::catch_unwind(|| extract_blocks(source, "vue"));
        assert!(result.is_ok(), "unknown lang must not panic");
    }

    #[test]
    fn no_blocks_returns_empty() {
        let source = "just plain text no tags";
        let blocks = extract_blocks(source, "vue");
        assert!(blocks.is_empty());
    }

    #[test]
    fn start_offset_is_after_opening_tag() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        for block in &blocks {
            assert!(block.start_offset > 0);
        }
    }
}
