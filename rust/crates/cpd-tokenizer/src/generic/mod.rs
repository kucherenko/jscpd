//! The tokenizer of every format without one of its own.
//!
//! It reads a source line by line (`line`), with a cursor that cuts words,
//! numbers, strings and punctuation (`cursor`). A format differs in how it
//! writes comments (`comments`) and in the strings that a look at one line
//! cannot tell (`strings`, `blood`).

mod blood;
mod comments;
mod cursor;
mod line;
mod strings;
#[cfg(test)]
mod testing;

use cpd_core::models::Token;

use crate::markers;
use line::LineReader;

pub(crate) use blood::unify_lines;
pub(crate) use strings::{comment_len, long_strings};

/// Tokenize source in the given format. Never panics on empty input.
pub fn tokenize_generic(source: &str, format: &str) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }

    let mut tokens = Vec::new();
    let mut in_ignore = false;
    let mut reader = LineReader::new(source, format);
    let mut offset = 0u32;

    // `split_inclusive` keeps each line's ending, so offsets advance by the
    // bytes really there: `\r\n` counts two, and CRLF files keep true byte
    // offsets (with `lines()`, every line drifted by the dropped `\r`).
    for (line_idx, raw) in source.split_inclusive('\n').enumerate() {
        let line = raw
            .strip_suffix('\n')
            .map_or(raw, |l| l.strip_suffix('\r').unwrap_or(l));
        let line_num = line_idx as u32 + 1;
        let trimmed = line.trim();

        if markers::is_start(trimmed) {
            in_ignore = true;
        }
        if markers::is_end(trimmed) {
            in_ignore = false;
            // Advance offset past this line and continue
            offset += raw.len() as u32;
            continue;
        }

        tokens.extend(reader.read(line, line_num, offset, in_ignore));
        offset += raw.len() as u32;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::TokenKind;

    #[test]
    fn crlf_offsets_are_byte_offsets() {
        let src = "let a = 1;\r\nlet b = 2;\r\n";
        for token in tokenize_generic(src, "rust") {
            let slice = &src[token.start.offset as usize..token.end.offset as usize];
            assert_eq!(slice, token.value, "{token:?}");
        }
        let b = tokenize_generic(src, "rust")
            .into_iter()
            .find(|t| t.value == "b")
            .unwrap();
        assert_eq!((b.start.line, b.start.column, b.start.offset), (2, 4, 16));
    }

    #[test]
    fn python_produces_tokens() {
        let tokens = tokenize_generic("def hello():\n    return 42\n", "python");
        assert!(!tokens.is_empty());
    }

    #[test]
    fn empty_input_returns_empty() {
        let tokens = tokenize_generic("", "python");
        assert!(
            tokens.is_empty(),
            "empty input must return empty vec, not panic"
        );
    }

    #[test]
    fn unknown_format_does_not_panic() {
        let result =
            std::panic::catch_unwind(|| tokenize_generic("hello world", "unknown_format_xyz"));
        assert!(result.is_ok());
    }

    #[test]
    fn ignore_region_tokens_marked_as_ignore() {
        let source = "x = 1\n# jscpd:ignore-start\ny = 2\n# jscpd:ignore-end\nz = 3\n";
        let tokens = tokenize_generic(source, "python");
        let has_ignore = tokens.iter().any(|t| t.kind == TokenKind::Ignore);
        assert!(has_ignore, "tokens in ignore region must be Ignore kind");
    }

    #[test]
    fn location_line_numbers_are_1_based() {
        let tokens = tokenize_generic("x = 1\ny = 2\n", "python");
        let first = tokens.first().expect("at least one token");
        assert_eq!(first.start.line, 1);
    }
}
