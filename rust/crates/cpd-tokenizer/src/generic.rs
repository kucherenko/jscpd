// cpd-tokenizer: generic whitespace-and-punctuation tokenizer for non-JS/TS formats.
// Handles comment styles, ignore regions, and per-line token scanning without regex.

use crate::blood;
use cpd_core::models::{Location, Token, TokenKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommentStyle {
    /// Single-line `//`, block `/* */`
    CStyle,
    /// Single-line `//`
    DoubleSlash,
    /// Single-line `#`
    Hash,
    /// Single-line `--`
    DoubleDash,
    /// Single-line `--`, block `--[[ ]]`
    Lua,
    /// Single-line `;`
    Semicolon,
    /// Single-line `'`
    VisualBasic,
    /// Single-line `%`
    Percent,
    /// No comments
    None,
}

fn comment_style(format: &str) -> CommentStyle {
    match format {
        "c" | "c-header" | "cpp" | "cpp-header" | "csharp" | "java" | "go" | "rust" | "swift"
        | "kotlin" | "scala" | "dart" | "php" | "typescript" | "jsx" | "tsx" | "javascript"
        | "groovy" | "d" | "glsl" | "hlsl" | "wgsl" | "openqasm" | "solidity" | "bicep" | "hcl"
        | "json5" | "less" | "scss" | "css" | "objectivec" | "protobuf" | "apex" | "verilog"
        | "zig" | "odin" | "fsharp" | "actionscript" | "cfscript" => CommentStyle::CStyle,

        // Blood refuses `/*`.
        "blood" => CommentStyle::DoubleSlash,

        // Nix belongs here although it also has `/* */`: its `//` is the
        // attribute-set update operator, not a comment. `dockerfile` stays
        // for configs that named the format that way in `formatsNames`.
        "python" | "ruby" | "perl" | "bash" | "sh" | "zsh" | "fish" | "r" | "julia" | "yaml"
        | "toml" | "docker" | "dockerfile" | "makefile" | "cmake" | "coffeescript" | "crystal"
        | "nim" | "gdscript" | "elixir" | "awk" | "tcl" | "powershell" | "puppet" | "ignore"
        | "apacheconf" | "nginx" | "nix" | "bro" | "http" | "icon" | "renpy" | "rip" | "jq"
        | "promql" | "rego" | "smali" | "typoscript" | "editorconfig" => CommentStyle::Hash,

        "sql" | "haskell" | "elm" | "ada" | "plsql" | "agda" | "dhall" | "applescript" | "n1ql" => {
            CommentStyle::DoubleDash
        }

        "lua" => CommentStyle::Lua,

        "ini" | "properties" | "asm6502" | "nasm" | "lisp" | "clojure" | "scheme" | "racket"
        | "autohotkey" | "autoit" | "wasm" | "abnf" | "dns-zone-file" | "gcode" => {
            CommentStyle::Semicolon
        }

        "vb" | "vbs" | "basic" | "vbnet" | "visual-basic" | "monkey" | "xojo" => {
            CommentStyle::VisualBasic
        }

        "erlang" | "matlab" => CommentStyle::Percent,

        // Comment markers this tokenizer does not read: `%%` (Mermaid), `REM`
        // and `::` (batch), `*>` (COBOL), `NB.` (J), `BTW`
        // (LOLCODE), `"` (Vim, ABAP), `!` (Factor), `[ ]` (Inform 7), and the
        // comment tags of template languages. Their comments stay ordinary
        // tokens, which costs less than the C fallback: in a template or a
        // batch file `https://` and `src/*` are common, and would hide code.
        "batch" | "cobol" | "j" | "lolcode" | "vim" | "abap" | "factor" | "inform7" | "mizar"
        | "bnf" | "ebnf" | "regex" | "shell-session" | "django" | "erb" | "liquid" | "ftl"
        | "mermaid" => CommentStyle::None,

        // Prose markup, like Markdown below.
        "asciidoc" | "rest" | "wiki" => CommentStyle::None,

        // Markdown has no comment of its own. CommonMark defines only the HTML
        // comment, as HTML block type 2. Without this arm Markdown prose falls
        // to the C style below, and then a `/*` that prose can hold — inside a
        // glob such as `docs/**`, or in a code span — opens a block comment
        // that never closes. Every later clone in that file goes unreported.
        "markdown" | "md" => CommentStyle::None,

        // Plain text, logs and CSV have no comment syntax either, and take the
        // same loss through the C fallback: a path glob such as `logs/**`
        // hides the rest of the file, and `https://` hides the rest of a line.
        "txt" | "log" | "csv" => CommentStyle::None,

        _ => CommentStyle::CStyle,
    }
}

fn is_ignore_start(text: &str) -> bool {
    text.contains("jscpd:ignore-start")
}

fn is_ignore_end(text: &str) -> bool {
    text.contains("jscpd:ignore-end")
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

/// Whether `format` writes a color as `#` and hex digits, as in `#fee3c909`.
fn has_hex_colors(format: &str) -> bool {
    matches!(format, "css" | "less" | "sass" | "scss" | "stylus")
}

/// A line being cut into tokens: its characters, how far the cut has reached,
/// and the column that position sits at. Columns count UTF-8 bytes, as token
/// offsets do.
struct LineCursor<'a> {
    line: &'a str,
    chars: Vec<(usize, char)>,
    at: usize,
    col: u32,
    line_num: u32,
    line_offset: u32,
    in_ignore: bool,
    tokens: Vec<Token>,
}

impl<'a> LineCursor<'a> {
    fn new(line: &'a str, line_num: u32, line_offset: u32, in_ignore: bool) -> Self {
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

    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).map(|&(_, c)| c)
    }

    /// Whether the characters from the cursor on spell `text`.
    fn looking_at(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(ahead, c)| self.peek(ahead) == Some(c))
    }

    /// `kind`, unless the line lies inside a `jscpd:ignore` region.
    fn kind(&self, kind: TokenKind) -> TokenKind {
        match self.in_ignore {
            true => TokenKind::Ignore,
            false => kind,
        }
    }

    fn advance(&mut self) {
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
    fn take(&mut self, kind: TokenKind, count: usize) {
        let (start, start_col) = (self.at, self.col);
        for _ in 0..count {
            self.advance();
        }
        self.emit_from(kind, start, start_col);
    }

    /// Characters for as long as `keep` holds, as one token.
    fn take_while(&mut self, kind: TokenKind, keep: impl Fn(char) -> bool) {
        let (start, start_col) = (self.at, self.col);
        while self.peek(0).is_some_and(&keep) {
            self.advance();
        }
        self.emit_from(kind, start, start_col);
    }

    /// Everything left on the line, as one token.
    fn take_rest(&mut self, kind: TokenKind) {
        let (start, start_col) = (self.at, self.col);
        self.at = self.chars.len();
        self.emit_from(kind, start, start_col);
    }

    /// A quoted string up to and including its closing quote, or to the end
    /// of the line when it has none. A backslash escapes the character after
    /// it.
    fn take_string(&mut self) {
        let (start, start_col) = (self.at, self.col);
        let quote = self.peek(0);
        self.advance();
        while let Some(c) = self.peek(0) {
            if Some(c) == quote {
                break;
            }
            if c == '\\' && self.peek(1).is_some() {
                self.advance();
            }
            self.advance();
        }
        self.advance();
        let kind = self.kind(TokenKind::Literal);
        self.emit_from(kind, start, start_col);
    }

    /// An identifier or keyword; a word of digits alone is a literal.
    fn take_word(&mut self) {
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
    fn hex_color_len(&self) -> Option<usize> {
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
    /// `'a` and `'static`, while `'a'` is a character. A string over several
    /// lines is read as code, so a `'` in front of a glob such as `src/**` is
    /// quoted text. Read as a lifetime, it would let the `/*` open a comment.
    fn lifetime(&self, glob: Option<usize>) -> Option<&'a str> {
        let start = self.byte(self.at);
        if glob.is_some_and(|glob| start < glob) {
            return None;
        }
        let rest = self.line[start..].strip_prefix('\'')?;
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let (name, after) = rest.split_at(rest.find(|c| !is_name(c)).unwrap_or(rest.len()));
        (!name.is_empty() && !after.starts_with('\'')).then_some(name)
    }
}

/// Where the last `/*` of the line starts, if it follows a word directly and
/// is not closed on the line, as in `src/**`.
fn open_glob(line: &str) -> Option<usize> {
    let (before, inside) = line.rsplit_once("/*")?;
    let is_glob = !before.ends_with(char::is_whitespace) && !inside.contains("*/");
    is_glob.then_some(before.len())
}

/// Whether a line comment in this style starts at the cursor.
///
/// Lua's long comment `--[[` starts with its line comment `--`, and is read
/// the same way: the rest of the line is the comment.
fn opens_line_comment(style: CommentStyle, cursor: &LineCursor) -> bool {
    match style {
        CommentStyle::CStyle | CommentStyle::DoubleSlash => cursor.looking_at("//"),
        CommentStyle::Hash => cursor.looking_at("#"),
        CommentStyle::DoubleDash | CommentStyle::Lua => cursor.looking_at("--"),
        CommentStyle::Semicolon => cursor.looking_at(";"),
        CommentStyle::VisualBasic => cursor.looking_at("'"),
        CommentStyle::Percent => cursor.looking_at("%"),
        CommentStyle::None => false,
    }
}

/// How the lines of a source are read, and what one leaves to the next.
struct LineState {
    style: CommentStyle,
    in_block_comment: bool,
    /// In a style sheet, whether the cursor is in the value of a declaration.
    in_value: Option<bool>,
    /// Whether a `'` can start a lifetime.
    has_lifetimes: bool,
    /// In Blood, the byte ranges of the strings from here on.
    strings: std::iter::Peekable<std::vec::IntoIter<std::ops::Range<usize>>>,
}

/// The token of `text`, a string that starts at the cursor and may go on over
/// several lines.
fn string_token(kind: TokenKind, text: &str, cursor: &LineCursor) -> Token {
    let mut token = make_token(
        kind,
        text,
        cursor.line_num,
        cursor.col,
        cursor.line_offset + cursor.col,
    );
    if let Some((before, last)) = text.rsplit_once('\n') {
        token.end.line += before.matches('\n').count() as u32 + 1;
        token.end.column = last.len() as u32;
    }
    token
}

fn tokenize_line_content(
    source: &str,
    line: &str,
    line_num: u32,
    line_offset: u32,
    in_ignore: bool,
    state: &mut LineState,
) -> Vec<Token> {
    let mut cursor = LineCursor::new(line, line_num, line_offset, in_ignore);
    let style = state.style;
    let c_style = style == CommentStyle::CStyle;
    let glob = state.has_lifetimes.then(|| open_glob(line)).flatten();
    while let Some(ch) = cursor.peek(0) {
        let offset = (line_offset + cursor.col) as usize;
        while state
            .strings
            .next_if(|string| string.end <= offset)
            .is_some()
        {}
        if let Some(string) = state.strings.peek().filter(|s| s.start <= offset) {
            if string.start == offset {
                let kind = cursor.kind(TokenKind::Literal);
                cursor
                    .tokens
                    .push(string_token(kind, &source[string.clone()], &cursor));
            }
            // The token has the lines after this one too.
            let end = string.end.min(line_offset as usize + line.len());
            while ((line_offset + cursor.col) as usize) < end {
                cursor.advance();
            }
        } else if state.in_block_comment {
            // Inside `/* … */` each character is a comment token of its own.
            let closes = c_style && cursor.looking_at("*/");
            cursor.take(cursor.kind(TokenKind::Comment), if closes { 2 } else { 1 });
            state.in_block_comment = !closes;
        } else if c_style && cursor.looking_at("/*") {
            cursor.take(cursor.kind(TokenKind::Comment), 2);
            state.in_block_comment = true;
        } else if opens_line_comment(style, &cursor) {
            cursor.take_rest(cursor.kind(TokenKind::Comment));
            break;
        } else if ch == '\''
            && state.has_lifetimes
            && let Some(name) = cursor.lifetime(glob)
        {
            cursor.take(cursor.kind(TokenKind::Identifier), 1 + name.chars().count());
        } else if ch == '"' || ch == '\'' {
            cursor.take_string();
        } else if ch.is_whitespace() {
            cursor.take_while(cursor.kind(TokenKind::Whitespace), char::is_whitespace);
        } else if ch.is_ascii_digit() {
            cursor.take_while(cursor.kind(TokenKind::Literal), |c| {
                c.is_ascii_digit() || c == '.'
            });
        } else if ch.is_alphabetic() || ch == '_' {
            cursor.take_word();
        } else if ch == '#'
            && state.in_value == Some(true)
            && let Some(len) = cursor.hex_color_len()
        {
            // Read as `#` and a word, `#fee3c909` was a name, which
            // `--ignore-identifiers` renames: a list of colors then matched
            // itself one line down.
            cursor.take(cursor.kind(TokenKind::Literal), len);
        } else {
            // A value runs from a `:` to the end of its declaration or block.
            if let Some(in_value) = state.in_value.as_mut() {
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

/// The byte ranges whose tokens [`tokenize_generic`] marks as ignored or
/// drops: from the start of a line with `jscpd:ignore-start` through the
/// end of the next line with `jscpd:ignore-end`, to the end of the source
/// when none follows. A line with `jscpd:ignore-end` is dropped whole, even
/// outside a block.
pub(crate) fn ignore_line_ranges(source: &str) -> Vec<[usize; 2]> {
    let mut ranges = Vec::new();
    let mut open: Option<usize> = None;
    let mut offset = 0usize;
    for raw in source.split_inclusive('\n') {
        let trimmed = raw.trim();
        let end = offset + raw.len();
        if is_ignore_start(trimmed) && open.is_none() {
            open = Some(offset);
        }
        if is_ignore_end(trimmed) {
            ranges.push([open.take().unwrap_or(offset), end]);
        }
        offset = end;
    }
    ranges.extend(open.map(|start| [start, source.len()]));
    ranges
}

/// Tokenize source in the given format. Never panics on empty input.
pub fn tokenize_generic(source: &str, format: &str) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }

    let mut tokens = Vec::new();
    let mut in_ignore = false;
    let mut state = LineState {
        style: comment_style(format),
        in_block_comment: false,
        in_value: has_hex_colors(format).then_some(false),
        has_lifetimes: format == "rust",
        strings: match format {
            "blood" => blood::strings(source),
            _ => Vec::new(),
        }
        .into_iter()
        .peekable(),
    };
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

        if is_ignore_start(trimmed) {
            in_ignore = true;
        }
        if is_ignore_end(trimmed) {
            in_ignore = false;
            // Advance offset past this line and continue
            offset += raw.len() as u32;
            continue;
        }

        let line_tokens =
            tokenize_line_content(source, line, line_num, offset, in_ignore, &mut state);
        tokens.extend(line_tokens);
        offset += raw.len() as u32;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn python_hash_comment_marked_as_comment() {
        let tokens = tokenize_generic("# this is a comment\nx = 1\n", "python");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment, "Python # comments must be Comment kind");
    }

    #[test]
    fn lisp_family_semicolon_comment_marked_as_comment() {
        for format in ["lisp", "clojure", "scheme", "racket"] {
            let tokens = tokenize_generic(";; a comment\n(def x 1)\n", format);
            let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
            assert!(has_comment, "{format} ; comments must be Comment kind");
        }
    }

    #[test]
    fn go_c_style_comment_recognized() {
        let tokens = tokenize_generic("// hello\nfunc main() {}\n", "go");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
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
    fn sql_double_dash_comment_recognized() {
        let tokens = tokenize_generic("-- a comment\nSELECT * FROM foo;\n", "sql");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
    }

    #[test]
    fn c_block_comment_recognized() {
        let tokens = tokenize_generic("/* block */\nint x = 1;\n", "c");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
    }

    #[test]
    fn markdown_has_no_block_comment() {
        // A glob in prose holds `/*`. Markdown has no block comment, so the
        // text after it must stay ordinary code tokens.
        let tokens = tokenize_generic("Ignore `docs/**` here.\nThe next line.\n", "markdown");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(
            !has_comment,
            "Markdown has no block comment, so `/*` must not open one"
        );
        let last = tokens.last().expect("at least one token");
        assert_eq!(
            last.start.line, 2,
            "text after `/*` must still produce tokens"
        );
    }

    #[test]
    fn markdown_has_no_line_comment() {
        let tokens = tokenize_generic("A URL like https://example.com/x\n", "markdown");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(!has_comment, "`//` must not open a comment in Markdown");
    }

    #[test]
    fn plain_text_formats_have_no_comments() {
        for format in ["txt", "log", "csv"] {
            let tokens = tokenize_generic(
                "Skip `docs/**` and see https://example.com/x
The next line.
",
                format,
            );
            let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
            assert!(!has_comment, "{format} has no comment syntax");
            let last = tokens.last().expect("at least one token");
            assert_eq!(
                last.start.line, 2,
                "{format}: text after `/*` must still produce tokens"
            );
        }
    }

    /// The lines on which `format` reads a comment in `source`.
    fn comment_lines(source: &str, format: &str) -> Vec<u32> {
        let mut lines: Vec<u32> = tokenize_generic(source, format)
            .iter()
            .filter(|t| t.kind == TokenKind::Comment)
            .map(|t| t.start.line)
            .collect();
        lines.dedup();
        lines
    }

    #[test]
    fn dockerfile_comments_are_hash_comments() {
        // `src/*` used to open a C block comment that hid the rest of the file.
        let source = "# build stage\nCOPY src/* /app/\nRUN make\n";
        assert_eq!(comment_lines(source, "docker"), [1]);
        let tokens = tokenize_generic(source, "docker");
        assert_eq!(tokens.last().map(|t| t.start.line), Some(3));
    }

    #[test]
    fn erlang_and_matlab_comments_start_with_percent() {
        // `src/*` inside a `%` comment used to open a C block comment.
        let source = "%% records for src/* modules\n-record(user, {id}).\n";
        assert_eq!(comment_lines(source, "erlang"), [1]);
        assert_eq!(comment_lines("% total\nx = sum(a);\n", "matlab"), [1]);
    }

    #[test]
    fn a_dockerfile_format_from_a_mapping_reads_hash_comments() {
        let source = "# build stage\nCOPY src/* /app/\nRUN make\n";
        assert_eq!(comment_lines(source, "dockerfile"), [1]);
    }

    #[test]
    fn nix_update_operator_is_not_a_comment() {
        assert_eq!(
            comment_lines("# defaults\nbase // { x = 1; }\n", "nix"),
            [1]
        );
    }

    #[test]
    fn line_comments_of_newly_mapped_formats() {
        for (format, source) in [
            ("nginx", "# c\nlisten 80;\n"),
            ("rego", "# c\nallow { true }\n"),
            ("wasm", ";; c\n(module)\n"),
            ("autohotkey", "; c\nx := 1\n"),
            ("dns-zone-file", "; c\n@ IN A 10.0.0.1\n"),
            ("dhall", "-- c\nlet x = 1\n"),
            ("applescript", "-- c\nset x to 1\n"),
            ("monkey", "' c\nLocal x:Int\n"),
            ("xojo", "' c\nDim x As Integer\n"),
        ] {
            assert_eq!(comment_lines(source, format), [1], "{format}");
        }
    }

    #[test]
    fn formats_without_a_comment_rule_keep_urls_and_globs() {
        for format in [
            "batch", "django", "erb", "liquid", "ftl", "vim", "cobol", "asciidoc", "rest", "wiki",
        ] {
            let source = "see https://example.com/x and src/*.txt\nnext line\n";
            assert!(comment_lines(source, format).is_empty(), "{format}");
            let tokens = tokenize_generic(source, format);
            assert_eq!(tokens.last().map(|t| t.start.line), Some(2), "{format}");
        }
    }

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
    fn location_line_numbers_are_1_based() {
        let tokens = tokenize_generic("x = 1\ny = 2\n", "python");
        let first = tokens.first().expect("at least one token");
        assert_eq!(first.start.line, 1);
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

    /// Strings over several lines are read as code.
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

    #[test]
    fn a_comment_can_follow_a_rust_lifetime() {
        for (source, lines) in [
            ("x: &'a/*c*/ str", vec![1]),
            ("x: &'a // c\n str", vec![1]),
            ("x: &'a str /* c\n c */", vec![1, 2]),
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

    #[test]
    fn rust_characters_on_a_long_line_are_read_in_one_pass() {
        // A search for the glob at every `'` would read the rest of the line
        // each time.
        let source = "'a',".repeat(200_000);
        let started = std::time::Instant::now();
        assert_eq!(tokenize_generic(&source, "rust").len(), 400_000);
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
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
}
