//! What the tests of the generic tokenizer share.

use cpd_core::models::TokenKind;

use super::strings::long_strings;
use super::tokenize_generic;

/// The lines on which `format` reads a comment in `source`.
pub(super) fn comment_lines(source: &str, format: &str) -> Vec<u32> {
    let mut lines: Vec<u32> = tokenize_generic(source, format)
        .iter()
        .filter(|t| t.kind == TokenKind::Comment)
        .map(|t| t.start.line)
        .collect();
    lines.dedup();
    lines
}

pub(super) fn found<'a>(source: &'a str, format: &str) -> Vec<&'a str> {
    long_strings(source, format)
        .into_iter()
        .map(|range| &source[range])
        .collect()
}
