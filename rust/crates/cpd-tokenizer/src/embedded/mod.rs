//! Files that hold several languages: `markdown`, components of Vue, Svelte and
//! Astro (`sfc`) and `razor`.
//!
//! Each finds its blocks in the source. What is left around them is read with
//! the blocks blanked out, and each block in its own language. All tokens keep
//! their place in the file.

pub mod markdown;
pub mod razor;
pub mod sfc;

use std::collections::BTreeMap;
use std::ops::Range;

use cpd_core::models::{DetectionToken, Location, Token};

use crate::generic::tokenize_generic;
use crate::line_index::LineIndex;
use crate::tokenizer::{
    Mode, NameRules, TokenMap, TokenizeOptions, tokenize_block_to_detection, tokens_to_detection,
};

/// The detection tokens of markup with `blocks` of other languages in it, each
/// with its format, one map for each language. `keeps_markup` is false for a
/// file whose markup outside the blocks says nothing about it.
fn markup_maps(
    source: &str,
    blocks: &[(&str, Range<usize>)],
    keeps_markup: bool,
    options: &TokenizeOptions,
) -> Vec<TokenMap> {
    let mut maps: BTreeMap<&str, Vec<DetectionToken>> = BTreeMap::new();
    if keeps_markup {
        let ranges: Vec<[usize; 2]> = blocks.iter().map(|(_, b)| [b.start, b.end]).collect();
        let markup = tokenize_generic(&blank_ranges_preserve_newlines(source, &ranges), "html");
        maps.insert(
            "html",
            tokens_to_detection(markup, options, NameRules::default()),
        );
    }
    let lines = LineIndex::new(source.as_bytes());
    for (format, block) in blocks {
        let tokens = block_detection(source, &lines, format, block, options);
        maps.entry(format).or_default().extend(tokens);
    }
    // A template stands between the markup before and after it. Clones end
    // where the file goes on, so the tokens go in the order of the text.
    if let Some(tokens) = maps.get_mut("html") {
        tokens.sort_by_key(|token| token.range[0]);
    }
    token_maps(maps)
}

/// The detection tokens of the block `block` of `source`, in `format`, with
/// their place in `source`.
fn block_detection(
    source: &str,
    lines: &LineIndex,
    format: &str,
    block: &Range<usize>,
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let mut tokens =
        tokenize_block_to_detection(format, &source[block.clone()], block.start, options);
    offset_detection_tokens(&mut tokens, block.start, &lines.location(block.start));
    tokens
}

/// `maps` as detection takes them, without the empty ones.
fn token_maps(maps: BTreeMap<&str, Vec<DetectionToken>>) -> Vec<TokenMap> {
    maps.into_iter()
        .filter(|(_, tokens)| !tokens.is_empty())
        .map(|(format, tokens)| TokenMap {
            format: format.to_string(),
            tokens,
        })
        .collect()
}

fn offset_detection_tokens(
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

/// Display-path tokens for embedded blocks: each `(format, content,
/// start_offset)` block, the part of `source` from that byte on, is
/// tokenized as its own format, and its tokens are placed in `source`:
/// lines, columns and byte offsets, so `--ignore-pattern` ranges of the
/// host apply to them.
fn tokenize_blocks_shifted<'a>(
    source: &str,
    blocks: impl IntoIterator<Item = (&'a str, &'a str, usize)>,
    mode: Mode,
) -> Vec<Token> {
    let host = LineIndex::new(source.as_bytes());
    let mut all_tokens = Vec::new();
    for (format, content, start_offset) in blocks {
        let mut block_tokens = crate::tokenizer::tokenize(format, content, mode);
        for token in &mut block_tokens {
            token.start = host.location(start_offset + token.start.offset as usize);
            token.end = host.location(start_offset + token.end.offset as usize);
        }
        all_tokens.extend(block_tokens);
    }
    all_tokens
}

/// `source` with the bytes of `ranges` turned into spaces, newlines kept, so
/// the rest keeps its lines and columns. The ranges need no order and may
/// overlap (issue #1223).
fn blank_ranges_preserve_newlines(source: &str, ranges: &[[usize; 2]]) -> String {
    let mut src_bytes = source.as_bytes().to_vec();
    for &[start, end] in ranges {
        for byte in &mut src_bytes[start..end] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(src_bytes).expect("blanking preserves UTF-8 validity")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_ranges_returns_source_unchanged() {
        let s = "hello\nworld";
        let result = blank_ranges_preserve_newlines(s, &[]);
        assert_eq!(result, s);
    }

    #[test]
    fn single_range_blanks_non_newlines() {
        let s = "ab\ncd";
        let result = blank_ranges_preserve_newlines(s, &[[0, 5]]);
        assert_eq!(result, "  \n  ");
    }

    #[test]
    fn overlapping_ranges_blank_their_union() {
        let s = "hello\nworld";
        let result = blank_ranges_preserve_newlines(s, &[[0, 8], [2, 5]]);
        assert_eq!(result, "     \n  rld");
    }

    #[test]
    fn multiple_ranges_all_blanked() {
        let s = "foo\nbar\nbaz";
        let result = blank_ranges_preserve_newlines(s, &[[0, 3], [4, 7]]);
        assert_eq!(result, "   \n   \nbaz");
    }

    #[test]
    fn unsorted_ranges_are_blanked_alike() {
        let s = "abcdefghij";
        let result = blank_ranges_preserve_newlines(s, &[[6, 9], [0, 3]]);
        assert_eq!(result, "   def   j");
    }

    #[test]
    fn markup_and_blocks_keep_their_place_in_the_file() {
        let source = "<p>\n<b>x = 1</b>\n</p>";
        let block = source.find("x = 1").unwrap();
        let blocks = [("python", block..block + 5)];
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = markup_maps(source, &blocks, true, &options);
        let formats: Vec<&str> = maps.iter().map(|map| map.format.as_str()).collect();
        assert_eq!(formats, ["html", "python"]);
        let x = &maps[1].tokens[0];
        assert_eq!((x.start.line, x.start.column), (2, 3));
        assert_eq!(x.range, [block, block + 1]);
        assert!(
            maps[0]
                .tokens
                .iter()
                .all(|t| !(block..block + 5).contains(&t.range[0]))
        );

        let maps = markup_maps(source, &blocks, false, &options);
        assert_eq!(maps.len(), 1, "only the block");
    }
}
