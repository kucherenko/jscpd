//! A cursor that cuts a line into tokens.

use cpd_core::models::{Location, Token, TokenKind};

/// A line being cut into tokens: its characters, how far the cut has reached,
/// and the column that position sits at. Columns count UTF-8 bytes, as token
/// offsets do.
pub(super) struct LineCursor<'a> {
    pub(super) line: &'a str,
    chars: Vec<(usize, char)>,
    at: usize,
    pub(super) col: u32,
    pub(super) line_num: u32,
    pub(super) line_offset: u32,
    pub(super) in_ignore: bool,
    pub(super) tokens: Vec<Token>,
}

impl<'a> LineCursor<'a> {
    pub(super) fn new(line: &'a str, line_num: u32, line_offset: u32, in_ignore: bool) -> Self {
        Self {
            line,
            chars: line.char_indices().collect(),
            at: 0,
            col: 0,
            line_num,
            line_offset,
            in_ignore,
            tokens: Vec::new(),
        }
    }

    pub(super) fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).map(|&(_, c)| c)
    }

    /// Whether the characters from the cursor on spell `text`.
    pub(super) fn looking_at(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(ahead, c)| self.peek(ahead) == Some(c))
    }

    /// `kind`, unless the line lies inside a `jscpd:ignore` region.
    pub(super) fn kind(&self, kind: TokenKind) -> TokenKind {
        match self.in_ignore {
            true => TokenKind::Ignore,
            false => kind,
        }
    }

    pub(super) fn advance(&mut self) {
        if let Some(&(_, c)) = self.chars.get(self.at) {
            self.col += c.len_utf8() as u32;
            self.at += 1;
        }
    }

    fn byte(&self, index: usize) -> usize {
        self.chars
            .get(index)
            .map_or(self.line.len(), |&(byte, _)| byte)
    }

    /// Emit the characters from `start`, which sat at column `start_col`, up
    /// to the cursor.
    fn emit_from(&mut self, kind: TokenKind, start: usize, start_col: u32) {
        let text = &self.line[self.byte(start)..self.byte(self.at)];
        self.tokens.push(make_token(
            kind,
            text,
            self.line_num,
            start_col,
            self.line_offset + start_col,
        ));
    }

    /// The next `count` characters, as one token.
    pub(super) fn take(&mut self, kind: TokenKind, count: usize) {
        let (start, start_col) = (self.at, self.col);
        for _ in 0..count {
            self.advance();
        }
        self.emit_from(kind, start, start_col);
    }

    /// Characters for as long as `keep` holds, as one token.
    pub(super) fn take_while(&mut self, kind: TokenKind, keep: impl Fn(char) -> bool) {
        let (start, start_col) = (self.at, self.col);
        while self.peek(0).is_some_and(&keep) {
            self.advance();
        }
        self.emit_from(kind, start, start_col);
    }

    /// Everything left on the line, as one token.
    pub(super) fn take_rest(&mut self, kind: TokenKind) {
        let (start, start_col) = (self.at, self.col);
        self.at = self.chars.len();
        self.emit_from(kind, start, start_col);
    }

    /// A quoted string up to and including its closing quote, or to the end
    /// of the line when it has none, but not past the column `limit`. The
    /// character after an `escape` does not close it.
    pub(super) fn take_string(&mut self, limit: usize, escape: Option<char>) {
        let (start, start_col) = (self.at, self.col);
        let quote = self.peek(0);
        self.advance();
        while let Some(c) = self.peek(0)
            && (self.col as usize) < limit
        {
            self.advance();
            if Some(c) == quote {
                break;
            }
            if Some(c) == escape && (self.col as usize) < limit {
                self.advance();
            }
        }
        let kind = self.kind(TokenKind::Literal);
        self.emit_from(kind, start, start_col);
    }

    /// An identifier or keyword; a word of digits alone is a literal.
    pub(super) fn take_word(&mut self) {
        let (start, start_col) = (self.at, self.col);
        while self
            .peek(0)
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            self.advance();
        }
        let kind = match self.in_ignore {
            true => TokenKind::Ignore,
            false => classify_word(&self.line[self.byte(start)..self.byte(self.at)]),
        };
        self.emit_from(kind, start, start_col);
    }

    /// The length of the hex color at the cursor, which sits on a `#` in the
    /// value of a declaration: 3, 4, 6 or 8 hex digits follow it, and no
    /// other character of a name, so an id selector such as `#add-button` is
    /// none. A `{` before the next `;` or `}` makes it a selector, as in
    /// `a:hover #add {`.
    pub(super) fn hex_color_len(&self) -> Option<usize> {
        // Nine digits are no color already, no need to read further.
        let digits = (1..=9)
            .take_while(|&ahead| self.peek(ahead).is_some_and(|c| c.is_ascii_hexdigit()))
            .count();
        let name_goes_on = self
            .peek(1 + digits)
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
        let opens_block = self.chars[self.at..]
            .iter()
            .find(|&&(_, c)| matches!(c, ';' | '{' | '}'))
            .is_some_and(|&(_, c)| c == '{');
        (matches!(digits, 3 | 4 | 6 | 8) && !name_goes_on && !opens_block).then_some(1 + digits)
    }

    /// The Rust lifetime or loop label at the cursor, which sits on a `'`:
    /// `'a` and `'static`, while `'a'` is a character.
    pub(super) fn lifetime(&self) -> Option<&'a str> {
        let rest = self.line[self.byte(self.at)..].strip_prefix('\'')?;
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let (name, after) = rest.split_at(rest.find(|c| !is_name(c)).unwrap_or(rest.len()));
        (!name.is_empty() && !after.starts_with('\'')).then_some(name)
    }

    /// The length of the identifier of VHDL at the cursor, which sits on a
    /// backslash: `\a--b\` may hold any character.
    pub(super) fn extended_identifier_len(&self) -> Option<usize> {
        let mut name = self.chars[self.at + 1..].iter();
        name.position(|&(_, c)| c == '\\').map(|len| len + 2)
    }

    /// Emit `text`, a string that starts at the cursor and may go on over
    /// several lines. The cursor stays.
    pub(super) fn emit_string(&mut self, text: &str) {
        let kind = self.kind(TokenKind::Literal);
        let mut token = make_token(
            kind,
            text,
            self.line_num,
            self.col,
            self.line_offset + self.col,
        );
        if let Some((before, last)) = text.rsplit_once('\n') {
            token.end.line += before.matches('\n').count() as u32 + 1;
            token.end.column = last.len() as u32;
        }
        self.tokens.push(token);
    }
}

fn make_token(kind: TokenKind, value: &str, line: u32, col: u32, offset: u32) -> Token {
    let len = value.len() as u32;
    Token {
        kind,
        value: value.to_string(),
        start: Location {
            line,
            column: col,
            offset,
        },
        end: Location {
            line,
            column: col + len,
            offset: offset + len,
        },
    }
}

fn classify_word(word: &str) -> TokenKind {
    if word.chars().all(|c| c.is_ascii_digit()) {
        return TokenKind::Literal;
    }
    if word.chars().all(|c| c.is_ascii_punctuation()) {
        return TokenKind::Punctuation;
    }
    TokenKind::Identifier
}

#[cfg(test)]
mod tests {
    use crate::generic::testing::comment_lines;
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    #[test]
    fn a_hex_color_is_one_literal_in_style_sheets() {
        for format in ["css", "less", "sass", "scss", "stylus"] {
            for color in ["#fff", "#FFFF", "#fee3c9", "#fee3c909", "#9b1c0002"] {
                let source = format!("a {{ color: {color}; }}\n");
                let tokens = tokenize_generic(&source, format);
                assert!(
                    tokens
                        .iter()
                        .any(|t| t.kind == TokenKind::Literal && t.value == color),
                    "{format}: {color} must be one literal"
                );
            }
        }
    }

    #[test]
    fn an_id_selector_or_interpolation_is_not_a_hex_color() {
        for (format, source) in [
            ("css", "#header { margin: 0; }"),
            ("css", "#add-button { margin: 0; }"),
            ("css", "#fade_in { margin: 0; }"),
            ("css", "#a1b2c { margin: 0; }"),
            ("scss", "#{$name} { margin: 0; }"),
            // Ids spelled in hex digits only.
            ("css", "#add { margin: 0; }"),
            ("css", "#bad, #cafe { margin: 0; }"),
            ("css", "#bad,\n#cafe {\n  margin: 0;\n}"),
            ("css", "a { color: red; }\n#c0ffee { margin: 0; }"),
            ("css", "a:hover #fade { margin: 0; }"),
            ("css", "#abc\\:hover { margin: 0; }"),
            ("scss", "a { &:hover #feed { margin: 0; } }"),
            ("css", "a { color: #0123456789; }"),
        ] {
            let tokens = tokenize_generic(&format!("{source}\n"), format);
            assert!(
                !tokens
                    .iter()
                    .any(|t| t.kind == TokenKind::Literal && t.value.starts_with('#')),
                "{source}"
            );
        }
    }

    #[test]
    fn rust_lifetimes_and_labels_are_names() {
        let source =
            "fn f<'a>(x: &'a str) -> &'static str { // note\n'outer: loop { break 'outer }\n";
        let tokens = tokenize_generic(source, "rust");
        let names: Vec<&str> = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Identifier && t.value.starts_with('\''))
            .map(|t| t.value.as_str())
            .collect();
        assert_eq!(names, ["'a", "'a", "'static", "'outer", "'outer"]);
        assert!(tokens.iter().all(|t| t.kind != TokenKind::Literal));
        assert_eq!(comment_lines(source, "rust"), [1]);
    }

    #[test]
    fn rust_characters_stay_literals() {
        let source = r"['x', '_', '\n', '\'', '\\', '\x7f', '\u{1F600}', '🦀', b'q']";
        let tokens = tokenize_generic(source, "rust");
        let literals: Vec<&str> = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Literal)
            .map(|t| t.value.as_str())
            .collect();
        let expected = [
            "'x'",
            "'_'",
            r"'\n'",
            r"'\''",
            r"'\\'",
            r"'\x7f'",
            r"'\u{1F600}'",
            "'🦀'",
            "'q'",
        ];
        assert_eq!(literals, expected);
    }

    #[test]
    fn a_comment_can_follow_a_rust_lifetime() {
        for (source, lines) in [
            ("x: &'a/*c*/ str", vec![1]),
            ("x: &'a // c\n str", vec![1]),
            ("x: &'a str /* c\n c */", vec![1, 2]),
            ("x: &'a/* c\n c */ str", vec![1, 2]),
        ] {
            assert_eq!(comment_lines(source, "rust"), lines, "{source}");
            let tokens = tokenize_generic(source, "rust");
            let names = tokens.iter().filter(|t| t.kind == TokenKind::Identifier);
            assert!(
                names.map(|t| t.value.as_str()).eq(["x", "'a", "str"]),
                "{source}"
            );
        }
    }
}
