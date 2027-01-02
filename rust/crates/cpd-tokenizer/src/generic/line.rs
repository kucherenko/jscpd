//! Reads a source one line at a time, with what a line leaves to the next.

use cpd_core::models::{Token, TokenKind};
use std::ops::Range;

use super::blood;
use super::comments::CommentStyle;
use super::cursor::LineCursor;
use super::strings::long_strings;

/// How the lines of a source are read, and what one leaves to the next.
pub(super) struct LineReader<'s> {
    source: &'s str,
    style: CommentStyle,
    in_block_comment: bool,
    /// In a style sheet, whether the cursor is in the value of a declaration.
    in_value: Option<bool>,
    /// What escapes a quote in a string on one line.
    escape: Option<char>,
    /// Whether a `'` can start a lifetime.
    has_lifetimes: bool,
    /// In Blood, the byte ranges of the strings from here on.
    strings: Ranges,
    /// In other formats, those of the strings read as code.
    long_strings: Ranges,
}

impl<'s> LineReader<'s> {
    pub(super) fn new(source: &'s str, format: &str) -> Self {
        Self {
            source,
            style: CommentStyle::of(format),
            in_block_comment: false,
            in_value: has_hex_colors(format).then_some(false),
            escape: match format {
                "eiffel" => Some('%'),
                "vhdl" => None,
                _ => Some('\\'),
            },
            has_lifetimes: format == "rust",
            strings: match format {
                "blood" => blood::strings(source),
                _ => Vec::new(),
            }
            .into_iter()
            .peekable(),
            long_strings: long_strings(source, format).into_iter().peekable(),
        }
    }

    /// The tokens of `line`, which starts at byte `line_offset`. In an ignored
    /// region they are marked so.
    pub(super) fn read(
        &mut self,
        line: &str,
        line_num: u32,
        line_offset: u32,
        in_ignore: bool,
    ) -> Vec<Token> {
        let mut cursor = LineCursor::new(line, line_num, line_offset, in_ignore);
        while let Some(ch) = cursor.peek(0) {
            let offset = (line_offset + cursor.col) as usize;
            // Where the long string around the cursor ends.
            let text_end = range_at(&mut self.long_strings, offset).map(|text| text.end);
            if let Some(string) = range_at(&mut self.strings, offset) {
                if string.start == offset {
                    cursor.emit_string(&self.source[string.clone()]);
                }
                // The token has the lines after this one too.
                let end = string.end.min(line_offset as usize + line.len());
                while ((line_offset + cursor.col) as usize) < end {
                    cursor.advance();
                }
            } else if self.in_block_comment {
                // Inside `/* … */` each character is a comment token of its own.
                let closes = self.style.has_blocks() && cursor.looking_at("*/");
                cursor.take(cursor.kind(TokenKind::Comment), if closes { 2 } else { 1 });
                self.in_block_comment = !closes;
            } else if text_end.is_none() && self.style.has_blocks() && cursor.looking_at("/*") {
                cursor.take(cursor.kind(TokenKind::Comment), 2);
                self.in_block_comment = true;
            } else if text_end.is_none() && self.style.opens_line_comment(&cursor) {
                cursor.take_rest(cursor.kind(TokenKind::Comment));
                break;
            } else if ch == '\''
                && self.has_lifetimes
                && text_end.is_none()
                && let Some(name) = cursor.lifetime()
            {
                cursor.take(cursor.kind(TokenKind::Identifier), 1 + name.chars().count());
            } else if ch == '"' || ch == '\'' {
                let limit = text_end.map_or(line.len(), |end| end - line_offset as usize);
                cursor.take_string(limit, self.escape);
            } else if ch == '\\'
                && self.style == CommentStyle::Vhdl
                && let Some(len) = cursor.extended_identifier_len()
            {
                cursor.take(cursor.kind(TokenKind::Identifier), len);
            } else if ch.is_whitespace() {
                cursor.take_while(cursor.kind(TokenKind::Whitespace), char::is_whitespace);
            } else if ch.is_ascii_digit() {
                cursor.take_while(cursor.kind(TokenKind::Literal), |c| {
                    c.is_ascii_digit() || c == '.'
                });
            } else if ch.is_alphabetic() || ch == '_' {
                cursor.take_word();
            } else if ch == '#'
                && self.in_value == Some(true)
                && let Some(len) = cursor.hex_color_len()
            {
                // Read as `#` and a word, `#fee3c909` was a name, which
                // `--ignore-identifiers` renames: a list of colors then matched
                // itself one line down.
                cursor.take(cursor.kind(TokenKind::Literal), len);
            } else {
                // A value runs from a `:` to the end of its declaration or block.
                if let Some(in_value) = self.in_value.as_mut() {
                    match ch {
                        ':' => *in_value = true,
                        ';' | '{' | '}' => *in_value = false,
                        _ => {}
                    }
                }
                cursor.take(cursor.kind(TokenKind::Punctuation), 1);
            }
        }
        cursor.tokens
    }
}

/// Whether `format` writes a color as `#` and hex digits, as in `#fee3c909`.
fn has_hex_colors(format: &str) -> bool {
    matches!(format, "css" | "less" | "sass" | "scss" | "stylus")
}

type Ranges = std::iter::Peekable<std::vec::IntoIter<Range<usize>>>;

/// The range that holds `offset`. Those that end before it are dropped.
fn range_at(ranges: &mut Ranges, offset: usize) -> Option<&Range<usize>> {
    while ranges.next_if(|range| range.end <= offset).is_some() {}
    ranges.peek().filter(|range| range.start <= offset)
}

#[cfg(test)]
mod tests {
    use crate::generic::testing::comment_lines;
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    #[test]
    fn a_hex_color_is_read_wherever_a_value_goes() {
        for (format, source, color) in [
            (
                "css",
                "a {\n  box-shadow:\n    0 0 2px #fee3c9,\n    0 1px #000;\n}",
                "#000",
            ),
            ("scss", "$tint: #fee3c909;", "#fee3c909"),
            ("less", "@tint: #fff;", "#fff"),
            ("scss", "a { color: darken(#fee3c9, 10%); }", "#fee3c9"),
            ("css", "#add { color: #add; }", "#add"),
        ] {
            let tokens = tokenize_generic(&format!("{source}\n"), format);
            let colors: Vec<_> = tokens
                .iter()
                .filter(|t| t.kind == TokenKind::Literal && t.value.starts_with('#'))
                .map(|t| t.value.as_str())
                .collect();
            assert!(colors.contains(&color), "{source}: {colors:?}");
        }
    }

    #[test]
    fn a_glob_in_a_rust_string_opens_no_comment() {
        for text in [
            "'src/**' or 'https://a.b/*'",
            "'some path/**'",
            "it's docs/* pattern",
        ] {
            let source = format!("let help = \"\n  {text}\n\";\nrun();\n");
            assert_eq!(comment_lines(&source, "rust"), [], "{text}");
        }
    }
}
