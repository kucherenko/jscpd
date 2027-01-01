// cpd-tokenizer: OXC-based tokenizer for JavaScript/TypeScript/JSX/TSX.
// Dispatched for formats: javascript, typescript, jsx, tsx.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast::ast::{
    JSXClosingElement, JSXClosingFragment, JSXElement, JSXExpressionContainer, JSXFragment,
    JSXOpeningElement, JSXOpeningFragment, JSXSpreadAttribute, JSXSpreadChild, Program,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::{Kind, Parser, config::TokensParserConfig};
use oxc_span::{SourceType, Span};

use cpd_core::models::{Token, TokenKind};

use crate::line_index::LineIndex;

// ── fallback tokenizer ────────────────────────────────────────────────────────

mod fallback {
    use super::{LineIndex, find_ignore_ranges, in_ignore};
    use cpd_core::models::{Token, TokenKind};

    /// Simple word-split fallback tokenizer. Never panics.
    pub fn tokenize(source: &str, _format: &str) -> Vec<Token> {
        let ignore_ranges = find_ignore_ranges(source);
        let bytes = source.as_bytes();
        let line_index = LineIndex::new(bytes);
        let mut tokens = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let ch = match source[i..].chars().next() {
                Some(c) => c,
                None => break,
            };
            if ch.is_whitespace() {
                i += ch.len_utf8();
                continue;
            }
            if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                let start = i;
                while i < bytes.len() {
                    let c = source[i..].chars().next().unwrap_or('\0');
                    if c.is_alphanumeric() || c == '_' || c == '$' {
                        i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                let kind = if in_ignore(start, i, &ignore_ranges) {
                    TokenKind::Ignore
                } else {
                    TokenKind::Other
                };
                tokens.push(Token {
                    kind,
                    value: source[start..i].to_string(),
                    start: line_index.location(start),
                    end: line_index.location(i),
                });
            } else {
                let start = i;
                i += ch.len_utf8();
                let kind = if in_ignore(start, i, &ignore_ranges) {
                    TokenKind::Ignore
                } else {
                    TokenKind::Other
                };
                tokens.push(Token {
                    kind,
                    value: ch.to_string(),
                    start: line_index.location(start),
                    end: line_index.location(i),
                });
            }
        }
        tokens
    }
}

// ── helpers ──────────────────────────────────────────────────────────────────

/// The byte ranges between `jscpd:ignore-start` and `jscpd:ignore-end`,
/// whose tokens [`tokenize_js`] marks as ignored. Each runs from the end of
/// a start marker to the next end marker: a second start inside it changes
/// nothing, and a start with no end after it marks nothing. The markers are
/// found by their text, as the generic tokenizer finds them, so a `/*` or
/// `//` in a string, template or regular expression has no say in where a
/// range ends (issue #1257), and a marker inside a template literal or JSX
/// text still counts.
pub(crate) fn find_ignore_ranges(source: &str) -> Vec<[usize; 2]> {
    const START: &str = "jscpd:ignore-start";
    const END: &str = "jscpd:ignore-end";
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(at) = source[from..].find(START) {
        let start = from + at + START.len();
        let Some(length) = source[start..].find(END) else {
            break;
        };
        ranges.push([start, start + length]);
        from = start + length + END.len();
    }
    ranges
}

fn in_ignore(offset: usize, end: usize, ranges: &[[usize; 2]]) -> bool {
    ranges.iter().any(|[rs, re]| offset < *re && end > *rs)
}

const fn map_kind(kind: Kind) -> TokenKind {
    if matches!(kind, Kind::Ident) {
        return TokenKind::Identifier;
    }
    if kind.is_any_keyword() {
        return TokenKind::Keyword;
    }
    if kind.is_literal() {
        return TokenKind::Literal;
    }
    if kind.is_assignment_operator() {
        return TokenKind::Operator;
    }
    if kind.is_binary_operator()
        || kind.is_logical_operator()
        || kind.is_unary_operator()
        || kind.is_update_operator()
    {
        return TokenKind::Operator;
    }
    match kind {
        Kind::Arrow => TokenKind::Operator,
        Kind::Semicolon
        | Kind::Comma
        | Kind::Dot
        | Kind::Dot3
        | Kind::Colon
        | Kind::LParen
        | Kind::RParen
        | Kind::LCurly
        | Kind::RCurly
        | Kind::LBrack
        | Kind::RBrack
        | Kind::At => TokenKind::Punctuation,
        Kind::QuestionDot => TokenKind::Punctuation,
        _ => TokenKind::Other,
    }
}

// ── names that are keywords elsewhere ─────────────────────────────────────────

/// Whether a word of `kind` is a keyword in some places and a name in others,
/// as both `from` in `import { from } from 'x'`. `undefined` and
/// `constructor` are names nobody picks, so they count as keywords.
const fn is_sometimes_a_name(kind: Kind) -> bool {
    kind.is_any_keyword()
        && !kind.is_reserved_keyword()
        && !matches!(kind, Kind::Undefined | Kind::Constructor)
}

/// The starts of the names in a program that are keywords elsewhere, sorted.
#[derive(Default)]
struct KeywordNames(Vec<u32>);

impl KeywordNames {
    fn of(program: &Program) -> Self {
        let mut names = Self::default();
        names.visit_program(program);
        names.0.sort_unstable();
        names
    }
}

impl<'a> Visit<'a> for KeywordNames {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        let (name, span) = match kind {
            AstKind::IdentifierName(it) => (it.name.as_str(), it.span),
            AstKind::IdentifierReference(it) => (it.name.as_str(), it.span),
            AstKind::BindingIdentifier(it) => (it.name.as_str(), it.span),
            AstKind::LabelIdentifier(it) => (it.name.as_str(), it.span),
            AstKind::JSXIdentifier(it) => (it.name.as_str(), it.span),
            _ => return,
        };
        if is_sometimes_a_name(Kind::match_keyword(name)) {
            self.0.push(span.start);
        }
    }
}

/// Whether an expression can end with a token of `kind`, so that a word
/// after it is an operator (`a as B`) and not a name (`f(as)`).
const fn ends_an_expression(kind: Kind) -> bool {
    kind.is_literal()
        || matches!(
            kind,
            Kind::Ident
                | Kind::PrivateIdentifier
                | Kind::This
                | Kind::Super
                | Kind::Undefined
                | Kind::NoSubstitutionTemplate
                | Kind::TemplateTail
                | Kind::RParen
                | Kind::RBrack
                | Kind::RCurly
                | Kind::Star
        )
        || is_sometimes_a_name(kind)
}

/// Whether the `(` at `open` starts the parameters of an arrow function. One
/// that is not closed near by, as at the end of a chunk, is taken for it.
fn opens_arrow_parameters(raw: &[(usize, usize, Kind)], open: usize) -> bool {
    let mut depth = 0usize;
    for (i, token) in raw.iter().enumerate().skip(open).take(512) {
        match token.2 {
            Kind::LParen => depth += 1,
            Kind::RParen => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return raw
                .get(i + 1)
                .is_some_and(|t| matches!(t.2, Kind::Arrow | Kind::Colon));
        }
    }
    true
}

/// Whether the name of a type, such as `string`, at `i` is a name of the
/// code: `const string = 1`, `f(string)`. Where both are possible, as in
/// `[string, number]`, it is taken for the type.
fn type_reads_as_name(raw: &[(usize, usize, Kind)], i: usize) -> bool {
    let kind_at = |i: usize| raw.get(i).map_or(Kind::Eof, |t| t.2);
    let next = kind_at(i + 1);
    let Some(before) = i.checked_sub(1).map(kind_at) else {
        return false;
    };
    if matches!(next, Kind::Dot | Kind::QuestionDot | Kind::LParen) {
        return true;
    }
    match before {
        Kind::Const
        | Kind::Let
        | Kind::Var
        | Kind::Function
        | Kind::Return
        | Kind::LCurly
        | Kind::Typeof
        | Kind::Bang => true,
        Kind::LParen => !matches!(next, Kind::Pipe | Kind::Amp | Kind::LBrack),
        Kind::Comma => matches!(next, Kind::Colon | Kind::Eq | Kind::RParen | Kind::RCurly),
        Kind::Semicolon => matches!(next, Kind::Colon | Kind::Eq),
        _ => false,
    }
}

/// Whether the token at `i` of a source without a syntax tree is a name that
/// is a keyword elsewhere, by the tokens around it.
fn reads_as_name(raw: &[(usize, usize, Kind)], i: usize) -> bool {
    let kind_at = |i: usize| raw.get(i).map_or(Kind::Eof, |t| t.2);
    let (kind, next) = (kind_at(i), kind_at(i + 1));
    if !is_sometimes_a_name(kind) {
        return false;
    }
    if i > 0 && matches!(kind_at(i - 1), Kind::Dot | Kind::QuestionDot) {
        // `import.meta` and `new.target` are keywords.
        return i == 1 || !matches!(kind_at(i - 2), Kind::Import | Kind::New);
    }
    match (kind, next) {
        (
            Kind::Any
            | Kind::BigInt
            | Kind::Boolean
            | Kind::Intrinsic
            | Kind::Never
            | Kind::Number
            | Kind::Object
            | Kind::String
            | Kind::Symbol
            | Kind::Unknown,
            _,
        ) => type_reads_as_name(raw, i),
        (Kind::Async, Kind::LParen) => !opens_arrow_parameters(raw, i + 1),
        (Kind::KeyOf, Kind::LParen) => false,
        (Kind::As | Kind::Satisfies | Kind::Is | Kind::Of, Kind::LParen | Kind::LAngle) => {
            i > 0 && !ends_an_expression(kind_at(i - 1))
        }
        // `from[0]` and `from * 2`, but `get [a]() {}` and `async *a() {}`.
        (
            Kind::From | Kind::Type | Kind::Source | Kind::Target | Kind::Out | Kind::Module,
            Kind::LBrack,
        )
        | (Kind::From | Kind::Of | Kind::Source | Kind::Target, Kind::Star) => true,
        // A keyword stands before what it applies to, a name before an
        // operator, one spelled as a word included.
        (
            _,
            Kind::As
            | Kind::From
            | Kind::In
            | Kind::Instanceof
            | Kind::Is
            | Kind::Of
            | Kind::Satisfies,
        ) => true,
        (
            _,
            Kind::Ident
            | Kind::PrivateIdentifier
            | Kind::LBrack
            | Kind::LCurly
            | Kind::Star
            | Kind::TemplateHead
            | Kind::NoSubstitutionTemplate,
        ) => false,
        _ => !next.is_any_keyword() && !next.is_literal(),
    }
}

/// The oxc source type a jscpd format parses as.
pub fn source_type_for_format(format: &str) -> SourceType {
    let filename = match format {
        "typescript" => "input.ts",
        "tsx" => "input.tsx",
        _ => "input.jsx", // javascript + jsx both use jsx
    };
    SourceType::from_path(Path::new(filename)).unwrap_or_default()
}

// ── public API ───────────────────────────────────────────────────────────────

/// Tokenize JS/TS/JSX/TSX source. Never panics.
pub fn tokenize_js(source: &str, format: &str) -> Vec<Token> {
    tokenize_js_with(source, format, false, false)
}

/// Tokenize JS/TS/JSX/TSX source as detection asks for it. Never panics.
///
/// `keyword_names` gives a name that is a keyword elsewhere, such as `from`
/// in `[from, to]`, as the identifier it is, for `--ignore-identifiers`.
///
/// `strip_types` strips erasable TypeScript-only syntax from the token stream
/// of TS/TSX source (cross-format detection). Token locations still reference
/// the original source.
///
/// A source the parser gives up on (a copied chunk that cuts across
/// functions, a file with a syntax error) is tokenized by the oxc lexer
/// alone, so it still matches parsed files, but WITHOUT stripping: it won't
/// cross-match JavaScript files. Only if that fails too, the word-split
/// tokenizer takes it.
/// Recoverable errors keep the oxc token stream (and best-effort stripping
/// from the partial AST).
pub fn tokenize_js_with(
    source: &str,
    format: &str,
    strip_types: bool,
    keyword_names: bool,
) -> Vec<Token> {
    if source.is_empty() {
        return Vec::new();
    }

    match catch_unwind(AssertUnwindSafe(|| {
        parse_with_oxc(source, format, strip_types, keyword_names)
    })) {
        Ok(Some(tokens)) => tokens,
        Ok(None) => match catch_unwind(AssertUnwindSafe(|| {
            lex_with_oxc(source, format, keyword_names)
        })) {
            Ok(Some(tokens)) if !tokens.is_empty() => tokens,
            _ => {
                log::debug!("cpd-tokenizer: OXC parse errors in {format} source, using fallback");
                fallback::tokenize(source, format)
            }
        },
        Err(_) => {
            log::debug!("cpd-tokenizer: OXC panicked on {format} source, using fallback");
            fallback::tokenize(source, format)
        }
    }
}

fn parse_with_oxc(
    source: &str,
    format: &str,
    strip_types: bool,
    keyword_names: bool,
) -> Option<Vec<Token>> {
    let allocator = Allocator::new();
    let source_type = source_type_for_format(format);

    let parser_return = Parser::new(&allocator, source, source_type)
        .with_config(TokensParserConfig)
        .parse();

    // Parse diagnostics (redeclarations, recoverable syntax errors) do not
    // touch the token stream: tokens come from the lexer. Only a parser that
    // gave up, or one that produced no tokens, sends the file to the
    // word-split fallback. Anything else would tokenize a file with one
    // error differently from every other file, so it could never match
    // them (issue #1023).
    if parser_return.fatal_error || parser_return.tokens.is_empty() {
        return None;
    }

    let erasable = if strip_types {
        crate::ts_strip::collect_erasable_spans(&parser_return.program, source)
    } else {
        crate::ts_strip::ErasableSpans::default()
    };
    let names = if keyword_names {
        KeywordNames::of(&parser_return.program)
    } else {
        KeywordNames::default()
    };

    let ignore_ranges = find_ignore_ranges(source);
    let bytes = source.as_bytes();
    // Build LineIndex once — O(n) — then all location calls are O(log n).
    let line_index = LineIndex::new(bytes);

    let tokens = parser_return
        .tokens
        .into_iter()
        .filter_map(|token| {
            let start = (token.start() as usize).min(source.len());
            let end = (token.end() as usize).min(source.len());
            if start >= end {
                return None;
            }
            let kind = token.kind();
            if matches!(kind, Kind::Eof | Kind::Undetermined | Kind::Skip) {
                return None;
            }
            let value = &source[start..end];
            if !erasable.is_empty()
                && (erasable.intersects_range(start as u32, end as u32)
                    || erasable.is_modifier_token(start as u32, end as u32, value))
            {
                return None;
            }
            let token_kind = if in_ignore(start, end, &ignore_ranges) {
                TokenKind::Ignore
            } else if names.0.binary_search(&token.start()).is_ok() {
                TokenKind::Identifier
            } else {
                map_kind(kind)
            };

            Some(Token {
                kind: token_kind,
                value: value.to_string(),
                start: line_index.location(start),
                end: line_index.location(end),
            })
        })
        .collect::<Vec<Token>>();

    Some(tokens)
}

/// Tokens of a source the parser gave up on, straight from the oxc lexer.
///
/// The lexer alone cannot tell where a template substitution ends, because
/// that `}` looks like any other. So braces are counted, and at the `}` that
/// closes a `${` the rest of the template is read here as one token, as the
/// parser would give it, and the lexer goes on after it. So is a regex, which
/// the lexer takes for a division: the `/*` of `/[/*]/` would open a comment
/// and the `9a` of `/[0-9a-f]/` is no number, either one ends the tokens.
///
/// `None` when an unterminated template swallows the lines after it (a
/// chunk cut inside a multi-line template, a stray backtick): the
/// word-split fallback does better there. Smaller lexer errors, such as the
/// `\\` of a regex read outside one, only cost that token.
fn lex_with_oxc(source: &str, format: &str, keyword_names: bool) -> Option<Vec<Token>> {
    use oxc_parser::{Source, config::TokensLexerConfig, lexer::Lexer};

    // The lexer copies the text it is given, so it gets a window from
    // `from`, doubled until a substitution's `}` or the end of the source
    // falls inside it. A run of templates then costs a copy of each window,
    // not of the whole rest of the source per substitution.
    const FIRST_WINDOW: usize = 256;

    let source_type = source_type_for_format(format);
    let mut allocator = Allocator::new();
    let mut raw: Vec<(usize, usize, Kind)> = Vec::new();
    let mut from = 0usize;
    let mut window = FIRST_WINDOW;
    // Brace depth, and the depths at which an open `${` waits for its `}`.
    let (mut depth, mut open) = (0usize, Vec::new());
    loop {
        allocator.reset();
        let mut until = from.saturating_add(window).min(source.len());
        while !source.is_char_boundary(until) {
            until += 1;
        }
        let whole = until == source.len();
        let saved = (raw.len(), depth, open.len());
        let text = &source[from..until];
        let src = Source::from_str(text, source_type, &allocator);
        let stop = Lexer::scope(src, TokensLexerConfig, |mut lexer| {
            let mut token = lexer.first_token();
            loop {
                let kind = token.kind();
                if kind == Kind::Eof {
                    return Ok(None);
                }
                let (start, end) = (token.start() as usize, token.end() as usize);
                if kind == Kind::Undetermined && text[start..end].contains('\n') {
                    return Err(());
                }
                let (start, end) = (from + start, from + end);
                match kind {
                    Kind::Slash | Kind::SlashEq if regex_may_follow(&raw) => {
                        if let Some(end) = regex_end(source, start) {
                            return Ok(Some((start, Some(end))));
                        }
                    }
                    Kind::TemplateHead => open.push(depth),
                    Kind::LCurly => depth += 1,
                    Kind::RCurly if open.last() == Some(&depth) => return Ok(Some((start, None))),
                    Kind::RCurly => depth = depth.saturating_sub(1),
                    _ => {}
                }
                raw.push((start, end, kind));
                token = lexer.next_token();
            }
        });
        let at = match stop {
            Ok(Some((at, Some(end)))) => {
                raw.push((at, end, Kind::RegExp));
                window = FIRST_WINDOW;
                from = end;
                continue;
            }
            Ok(Some((at, None))) => at,
            // The window may have cut a token: lex the same text in a wider one.
            _ if !whole => {
                raw.truncate(saved.0);
                depth = saved.1;
                open.truncate(saved.2);
                window = window.saturating_mul(2);
                continue;
            }
            Ok(None) => break,
            Err(()) => return None,
        };
        window = FIRST_WINDOW;
        open.pop();
        match template_continuation(source, at + 1) {
            Some((end, true)) => {
                raw.push((at, end, Kind::TemplateMiddle));
                open.push(depth);
                from = end;
            }
            Some((end, false)) => {
                raw.push((at, end, Kind::TemplateTail));
                from = end;
            }
            None if source[at..].contains('\n') => return None,
            None => break,
        }
    }
    let raw = join_right_angles(raw);

    let ignore_ranges = find_ignore_ranges(source);
    let line_index = LineIndex::new(source.as_bytes());
    let tokens = raw
        .iter()
        .enumerate()
        .filter_map(|(i, &(start, end, kind))| {
            let end = end.min(source.len());
            if start >= end || matches!(kind, Kind::Undetermined | Kind::Skip) {
                return None;
            }
            let token_kind = if in_ignore(start, end, &ignore_ranges) {
                TokenKind::Ignore
            } else if keyword_names && reads_as_name(&raw, i) {
                TokenKind::Identifier
            } else {
                map_kind(kind)
            };
            Some(Token {
                kind: token_kind,
                value: source[start..end].to_string(),
                start: line_index.location(start),
                end: line_index.location(end),
            })
        })
        .collect();
    Some(tokens)
}

/// Whether a `/` after the tokens so far can open a regex rather than divide.
/// `<` is there for a JSX closing tag.
fn regex_may_follow(before: &[(usize, usize, Kind)]) -> bool {
    let Some(&(_, _, previous)) = before.last() else {
        return true;
    };
    match previous {
        // The loop keyword follows its binding; a name `of` follows an operator.
        Kind::Of => match before {
            [.., (_, _, Kind::Ident | Kind::RBrack | Kind::RCurly), _] => true,
            // A binding named like a keyword, `const type of`.
            [
                ..,
                (_, _, Kind::Const | Kind::Let | Kind::Var),
                (_, _, name),
                _,
            ] => name.is_any_keyword(),
            _ => false,
        },
        Kind::Return
        | Kind::Typeof
        | Kind::Case
        | Kind::Delete
        | Kind::Void
        | Kind::Throw
        | Kind::In
        | Kind::Instanceof
        | Kind::Yield
        | Kind::Await
        | Kind::Do
        | Kind::Else => {
            // As a property name, `obj.case`, it is an operand.
            !matches!(before, [.., (_, _, Kind::Dot | Kind::QuestionDot), _])
        }
        // Any other keyword can be a name, such as `type` or `this`.
        _ => {
            !(previous.is_any_keyword()
                || previous.is_literal()
                || matches!(
                    previous,
                    Kind::Ident
                        | Kind::PrivateIdentifier
                        | Kind::NoSubstitutionTemplate
                        | Kind::TemplateTail
                        | Kind::RParen
                        | Kind::RBrack
                        | Kind::RCurly
                        | Kind::Plus2
                        | Kind::Minus2
                        | Kind::LAngle
                ))
        }
    }
}

/// The offset after the regex opening at `start` and its flags. `None` when
/// the line ends first. The scan is bounded, so a long line of unclosed
/// classes stays linear.
fn regex_end(source: &str, start: usize) -> Option<usize> {
    const MAX_REGEX_BYTES: usize = 4096;
    let bytes = source.as_bytes();
    // A comment, seen as a lone `/` where a lexer window cut it.
    if matches!(bytes.get(start + 1), Some(b'*' | b'/')) {
        return None;
    }
    let (mut i, mut in_class) = (start + 1, false);
    while i < bytes.len().min(start + MAX_REGEX_BYTES) {
        match bytes[i] {
            b'\n' | b'\r' => return None,
            b'\\' => i += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => {
                let flags = bytes[i + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_alphabetic());
                return Some(i + 1 + flags.count());
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Where the template text after a substitution's `}` at `i - 1` ends: the
/// offset after its closing backtick or its next `${`, and whether a `${`
/// ended it. `None` when the source ends first.
fn template_continuation(source: &str, mut i: usize) -> Option<(usize, bool)> {
    let bytes = source.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => return Some((i + 1, false)),
            b'$' if bytes.get(i + 1) == Some(&b'{') => return Some((i + 2, true)),
            _ => i += 1,
        }
    }
    None
}

/// The lexer gives every `>` alone, because in TypeScript `>>` can close two
/// type arguments, and the parser joins them where they are operators. Join
/// them back so `>=` and `>>` match a parsed file: `>` and `=` written
/// together always, two or three `>` when an operand follows them, as in
/// `a >> 2`; before `(`, `,`, `;` or `{` they stay type argument closers.
fn join_right_angles(raw: Vec<(usize, usize, Kind)>) -> Vec<(usize, usize, Kind)> {
    let touching = |i: usize| raw[i].0 == raw[i - 1].1;
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let (start, _, kind) = raw[i];
        if kind != Kind::RAngle {
            out.push(raw[i]);
            i += 1;
            continue;
        }
        let mut n = 1;
        while n < 3 && i + n < raw.len() && raw[i + n].2 == Kind::RAngle && touching(i + n) {
            n += 1;
        }
        let next = raw.get(i + n).map(|t| t.2);
        let joined = if next == Some(Kind::Eq) && touching(i + n) {
            [Kind::GtEq, Kind::ShiftRightEq, Kind::ShiftRight3Eq]
                .get(n - 1)
                .map(|k| (*k, n + 1))
        } else if n > 1
            && next.is_some_and(|k| {
                matches!(
                    k,
                    Kind::Ident
                        | Kind::This
                        | Kind::Str
                        | Kind::NoSubstitutionTemplate
                        | Kind::TemplateHead
                ) || k.is_number()
            })
        {
            Some((
                if n == 2 {
                    Kind::ShiftRight
                } else {
                    Kind::ShiftRight3
                },
                n,
            ))
        } else {
            None
        };
        match joined {
            Some((kind, len)) => {
                out.push((start, raw[i + len - 1].1, kind));
                i += len;
            }
            None => {
                out.push(raw[i]);
                i += 1;
            }
        }
    }
    out
}

// ── ignore markers in JSX ─────────────────────────────────────────────────────

/// Where a `jscpd:ignore` marker goes in a JavaScript source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerSpot {
    /// The byte the marker goes at.
    pub offset: usize,
    /// The marker stands among the children of a JSX element or fragment,
    /// where `//` and `/* */` are text on the page, so it has to be
    /// `{/* … */}`.
    pub jsx_child: bool,
}

/// Where the markers around the code from byte `start` to byte `end` of
/// `source` go. A marker stays at its byte unless the byte is inside a JSX
/// tag: then the start marker goes before the tag and the end marker after
/// it, as TypeScript reads no comment between the `<` and the `/` of
/// `</ul>`. `None` when the parser gives up on the source.
pub fn ignore_marker_spots(
    source: &str,
    format: &str,
    start: usize,
    end: usize,
) -> Option<[MarkerSpot; 2]> {
    let asked = [u32::try_from(start).ok()?, u32::try_from(end).ok()?];
    catch_unwind(AssertUnwindSafe(|| {
        let allocator = Allocator::new();
        let parsed = Parser::new(&allocator, source, source_type_for_format(format)).parse();
        if parsed.fatal_error {
            return None;
        }
        let places_of = |offsets: [u32; 2]| {
            let mut places = Places {
                offsets,
                places: [Place::Code; 2],
            };
            places.visit_program(&parsed.program);
            places.places
        };
        // A marker out of a tag stands where it lands: after `<li>` it is
        // among the children of the `li`, before `</ul>` among those of the
        // `ul`, and in the tag around it when the element is the value of an
        // attribute, as `<C />` in `<A b=<C /> />`, which it leaves too.
        let (mut offsets, mut places) = (asked, places_of(asked));
        loop {
            let moved = [
                match places[0] {
                    Place::Tag(tag) => tag.start,
                    _ => offsets[0],
                },
                match places[1] {
                    Place::Tag(tag) => tag.end,
                    _ => offsets[1],
                },
            ];
            if moved == offsets {
                break;
            }
            (offsets, places) = (moved, places_of(moved));
        }
        Some([0, 1].map(|n| MarkerSpot {
            offset: offsets[n] as usize,
            jsx_child: places[n] == Place::Children,
        }))
    }))
    .ok()
    .flatten()
}

/// What a byte of a JSX source stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Code,
    /// Among the children of an element or fragment.
    Children,
    /// Inside the tag at this span.
    Tag(Span),
}

/// The [`Place`] of two bytes. The visitor meets the nodes that hold a byte
/// outermost first, so the last place it marks is the innermost one.
struct Places {
    offsets: [u32; 2],
    places: [Place; 2],
}

impl Places {
    /// The bytes from `from` to `to`, both included, the end of an opening
    /// tag and the start of its closing tag, are among children.
    fn children(&mut self, from: u32, to: u32) {
        for (offset, place) in self.offsets.iter().zip(&mut self.places) {
            if from <= *offset && *offset <= to {
                *place = Place::Children;
            }
        }
    }

    /// The bytes strictly inside `span`, a tag or a `{…}` of code.
    fn inside(&mut self, span: Span, tag: bool) {
        for (offset, place) in self.offsets.iter().zip(&mut self.places) {
            if span.start < *offset && *offset < span.end {
                *place = match tag {
                    true => Place::Tag(span),
                    false => Place::Code,
                };
            }
        }
    }
}

impl<'a> Visit<'a> for Places {
    fn visit_jsx_element(&mut self, it: &JSXElement<'a>) {
        if let Some(closing) = &it.closing_element {
            self.children(it.opening_element.span.end, closing.span.start);
        }
        walk::walk_jsx_element(self, it);
    }

    fn visit_jsx_fragment(&mut self, it: &JSXFragment<'a>) {
        self.children(it.opening_fragment.span.end, it.closing_fragment.span.start);
        walk::walk_jsx_fragment(self, it);
    }

    fn visit_jsx_opening_element(&mut self, it: &JSXOpeningElement<'a>) {
        self.inside(it.span, true);
        walk::walk_jsx_opening_element(self, it);
    }

    fn visit_jsx_closing_element(&mut self, it: &JSXClosingElement<'a>) {
        self.inside(it.span, true);
    }

    fn visit_jsx_opening_fragment(&mut self, it: &JSXOpeningFragment) {
        self.inside(it.span, true);
    }

    fn visit_jsx_closing_fragment(&mut self, it: &JSXClosingFragment) {
        self.inside(it.span, true);
    }

    fn visit_jsx_expression_container(&mut self, it: &JSXExpressionContainer<'a>) {
        self.inside(it.span, false);
        walk::walk_jsx_expression_container(self, it);
    }

    fn visit_jsx_spread_child(&mut self, it: &JSXSpreadChild<'a>) {
        self.inside(it.span, false);
        walk::walk_jsx_spread_child(self, it);
    }

    fn visit_jsx_spread_attribute(&mut self, it: &JSXSpreadAttribute<'a>) {
        self.inside(it.span, false);
        walk::walk_jsx_spread_attribute(self, it);
    }
}

// ── tests ─────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #1023: a redeclaration is a parse diagnostic, not a lexing
    /// failure, so the file must keep the oxc token stream and stay
    /// comparable with files that parse cleanly.
    #[test]
    fn parse_diagnostics_keep_the_oxc_token_stream() {
        let clean = "export function save(row, db) {\n  db.put(row.id, row);\n  return row;\n}\n";
        let twice = format!("{clean}\n{clean}");
        let a = tokenize_js(clean, "javascript");
        let b = tokenize_js(&twice, "javascript");
        assert!(a.len() > 10);
        assert_eq!(b.len(), a.len() * 2, "both copies lexed by oxc");
        assert_eq!(
            a.iter().map(|t| (&t.kind, &t.value)).collect::<Vec<_>>(),
            b[..a.len()]
                .iter()
                .map(|t| (&t.kind, &t.value))
                .collect::<Vec<_>>(),
            "the first copy must tokenize exactly like the clean file"
        );
        assert_eq!(
            b[0].kind,
            TokenKind::Keyword,
            "`export` classified by oxc, not word-split"
        );
    }

    #[test]
    fn empty_and_unlexable_sources_still_fall_back_safely() {
        assert!(tokenize_js("", "javascript").is_empty());
        // A stray token soup parses with errors but lexes fine: still tokens.
        assert!(!tokenize_js("function (", "javascript").is_empty());
    }

    #[test]
    fn valid_js_produces_tokens() {
        let tokens = tokenize_js("function hello() { return 42; }", "javascript");
        assert!(!tokens.is_empty(), "valid JS must produce tokens");
    }

    #[test]
    fn typescript_produces_tokens() {
        let tokens = tokenize_js("const x: number = 5;", "typescript");
        assert!(!tokens.is_empty());
    }

    #[test]
    fn fragment_across_a_function_boundary_tokenizes_like_its_source() {
        // The tail of one function and the head of the next: a stray `}` and
        // an unclosed body make the parser give up. Its tokens must still be
        // the ones the whole file gets, or the copy never matches its source.
        let source = "export function a(x: string) {\n  const y = x.map(i => i !== 1);\n  return y;\n}\n\nexport function b(z: string) {\n  if (z !== 'a') throw new Error(z + ' bad');\n  return z;\n}\n";
        let fragment = "  return y;\n}\n\nexport function b(z: string) {\n  if (z !== 'a') throw new Error(z + ' bad');\n  return z;\n";
        let values = |src: &str| -> Vec<String> {
            tokenize_js(src, "typescript")
                .into_iter()
                .map(|t| t.value)
                .collect()
        };
        let whole = values(source);
        let part = values(fragment);
        assert!(!part.is_empty());
        assert!(
            whole.windows(part.len()).any(|w| w == part.as_slice()),
            "fragment tokens {part:?} are not a run of the source tokens {whole:?}"
        );
    }

    #[test]
    fn fragment_ending_in_a_line_comment_tokenizes_like_its_source() {
        let source = "function b(z) {\n  if (z) throw new Error(z);\n  return z; // tail\n}\n";
        let fragment = "function b(z) {\n  if (z) throw new Error(z);\n  return z; // tail";
        let values = |src: &str| -> Vec<String> {
            tokenize_js(src, "javascript")
                .into_iter()
                .map(|t| t.value)
                .collect()
        };
        let whole = values(source);
        let part = values(fragment);
        assert!(
            part.iter().any(|v| v == "throw"),
            "fragment fell back: {part:?}"
        );
        assert!(
            whole.windows(part.len()).any(|w| w == part.as_slice()),
            "fragment tokens {part:?} are not a run of the source tokens {whole:?}"
        );
    }

    #[test]
    fn fragment_with_template_substitutions_tokenizes_like_its_source() {
        // A `}` that closes a `${` must not end the template: the text after
        // it, nested templates included, is one token as the parser gives it.
        let source = "function f(a, b) {\n  return `x ${a} y ${b ? `(${b})` : ''} z`;\n}\n\nfunction g(c) {\n  const s = `n ${c}`;\n  return s + 'ok';\n}\n";
        let fragment = "  return `x ${a} y ${b ? `(${b})` : ''} z`;\n}\n\nfunction g(c) {\n  const s = `n ${c}`;\n";
        let values = |src: &str| -> Vec<String> {
            tokenize_js(src, "javascript")
                .into_iter()
                .map(|t| t.value)
                .collect()
        };
        let whole = values(source);
        let part = values(fragment);
        assert!(part.iter().any(|v| v == "} z`"), "{part:?}");
        assert!(
            whole.windows(part.len()).any(|w| w == part.as_slice()),
            "fragment tokens {part:?} are not a run of the source tokens {whole:?}"
        );
    }

    /// Kind and value of each token: the two parts a clone hash is made of.
    fn kinds_and_values(src: &str, format: &str) -> Vec<(TokenKind, String)> {
        tokenize_js(src, format)
            .into_iter()
            .map(|t| (t.kind, t.value))
            .collect()
    }

    fn assert_run_of(part: &[(TokenKind, String)], whole: &[(TokenKind, String)]) {
        assert!(
            whole.windows(part.len()).any(|w| w == part),
            "fragment tokens {part:?} are not a run of the source tokens {whole:?}"
        );
    }

    #[test]
    fn fragment_with_right_angle_operators_tokenizes_like_its_source() {
        // The lexer gives every `>` alone; operators must come out joined as
        // the parser gives them, type argument closers apart.
        let source = "function f(a: number, b: number): Map<string, Array<number>> {\n  let c = a >= b ? a >> 2 : b >>> 1;\n  c >>>= 3;\n  c >>= 1;\n  const s = useState<Array<Array<number>>>();\n  return new Map<string, Array<number>>();\n}\n\nfunction g(x: number) {\n  return x > 1;\n}\n";
        let fragment = "  let c = a >= b ? a >> 2 : b >>> 1;\n  c >>>= 3;\n  c >>= 1;\n  const s = useState<Array<Array<number>>>();\n  return new Map<string, Array<number>>();\n}\n\nfunction g(x: number) {\n";
        let part = kinds_and_values(fragment, "typescript");
        for op in [">=", ">>", ">>>", ">>>=", ">>="] {
            assert!(part.iter().any(|(_, v)| v == op), "{op} in {part:?}");
        }
        assert_run_of(&part, &kinds_and_values(source, "typescript"));
    }

    #[test]
    fn fragment_with_a_comment_opener_in_a_regex_keeps_the_code_after_it() {
        let source = "function f(s) {\n  const a = s.replace(/[^/*]/g, '');\n  return /[/*]+/g.test(a);\n}\n\nfunction g(tail) {\n  return tail;\n}\n";
        let fragment = "  const a = s.replace(/[^/*]/g, '');\n  return /[/*]+/g.test(a);\n}\n\nfunction g(tail) {\n";
        let part = kinds_and_values(fragment, "javascript");
        assert!(part.iter().any(|(_, v)| v == "tail"), "{part:?}");
        assert_run_of(&part, &kinds_and_values(source, "javascript"));

        // A division is not a regex: the comment between two of them stays one.
        for operand in [
            "total",
            "type",
            "this",
            "of",
            "obj.default",
            "obj.case",
            "obj.const.of",
            "`t`",
        ] {
            let code = format!("}}\nx = {operand} / sizes[0 /* first */] / 2;\n");
            let division = kinds_and_values(&code, "javascript");
            assert!(division.iter().any(|(_, v)| v == "sizes"), "{division:?}");
        }

        // Nor is a comment whose `/` is the last byte of the first lexer window.
        let cut = format!("}}\n{};\n/* note [/*] */\ny;\n", "x".repeat(251));
        assert_eq!(cut.find("/*"), Some(255));
        let cut = kinds_and_values(&cut, "javascript");
        assert!(cut.iter().all(|(_, v)| !v.contains("note")), "{cut:?}");
    }

    #[test]
    fn a_regex_in_a_fragment_is_one_token() {
        for regex in [
            "/[0-9a-f]{40}/",
            r"/^\/*|\/*$/g",
            r#"/["'`]/"#,
            r"/https?:\/\//i",
            r"/\$\{/",
        ] {
            let source = format!("const a = b.replace({regex}, '') / 2;\nuse(tail);\n");
            let whole = kinds_and_values(&source, "javascript");
            let part = kinds_and_values(&format!("}}\n{source}"), "javascript");
            assert!(whole.iter().any(|(_, v)| v == regex), "{whole:?}");
            assert_eq!(part[1..], whole, "{regex}");
        }
    }

    #[test]
    fn a_regex_after_for_of_keeps_the_code_after_it() {
        for binding in ["c", "type"] {
            let looped = format!("}}\nfor (const {binding} of /[/*]/g.source) use(tail);\n");
            let tokens = kinds_and_values(&looped, "javascript");
            assert!(tokens.iter().any(|(_, v)| v == "tail"), "{tokens:?}");
        }
    }

    #[test]
    fn fragment_with_many_template_substitutions_keeps_lexer_tokens() {
        // A stray `}` makes the parser give up; a template with more
        // substitutions than any fixed limit must still be read to its end.
        let template = (0..1100).map(|i| format!("${{a{i}}}")).collect::<String>();
        let fragment = format!("}}\nconst s = `{template}`;\nconst t = s + 1;\n");
        let tokens = kinds_and_values(&fragment, "javascript");
        assert!(
            tokens.iter().any(|(_, v)| v == "}`"),
            "template tail missing"
        );
        assert!(
            tokens.iter().any(|(_, v)| v == "t"),
            "code after the template"
        );
    }

    #[test]
    fn fragment_with_tokens_longer_than_a_lexer_window_tokenizes_like_its_source() {
        // A string and a multi-line template longer than the first window
        // must not be cut where the window ends.
        let long = "x".repeat(700);
        let source = format!(
            "function f(a) {{\n  const s = '{long}';\n  const t = `{long}\n${{a}}\n{long}`;\n  return s + t + 'ü';\n}}\n\nfunction g(b) {{\n  return b;\n}}\n"
        );
        let fragment = format!(
            "  const s = '{long}';\n  const t = `{long}\n${{a}}\n{long}`;\n  return s + t + 'ü';\n}}\n\nfunction g(b) {{\n"
        );
        let part = kinds_and_values(&fragment, "javascript");
        assert!(part.iter().any(|(_, v)| v.len() > 700), "{part:?}");
        assert_run_of(&part, &kinds_and_values(&source, "javascript"));
    }

    #[test]
    fn malformed_js_does_not_panic() {
        let result = std::panic::catch_unwind(|| tokenize_js("let x = {{{", "javascript"));
        assert!(result.is_ok(), "malformed JS must not panic");
    }

    #[test]
    fn empty_source_returns_empty() {
        let tokens = tokenize_js("", "javascript");
        drop(tokens);
    }

    #[test]
    fn ignore_region_tokens_marked_as_ignore() {
        let source = r#"
const a = 1;
// jscpd:ignore-start
const b = 2;
// jscpd:ignore-end
const c = 3;
"#;
        let tokens = tokenize_js(source, "javascript");
        let has_ignore = tokens
            .iter()
            .any(|t| t.kind == cpd_core::models::TokenKind::Ignore);
        assert!(has_ignore, "tokens in ignore region must be marked Ignore");
    }

    /// A source oxc gives up on is tokenized by the lexer alone, which finds
    /// the markers the same way: a `/*` in a string does not end the region
    /// there either.
    #[test]
    fn unparsable_sources_keep_their_marked_regions() {
        // The type annotation in a .js file makes the parser give up.
        let source = "/* jscpd:ignore-start */\nconst p: string = 'a /* b';\nhidden(1);\n/* jscpd:ignore-end */\nafter(2);\n";
        let tokens = tokenize_js(source, "javascript");
        let kept: Vec<&str> = tokens
            .iter()
            .filter(|t| t.kind != TokenKind::Ignore)
            .map(|t| t.value.as_str())
            .collect();
        assert!(!kept.contains(&"hidden"), "{kept:?}");
        assert!(kept.contains(&"after"), "{kept:?}");
    }

    /// The markers [`ignore_marker_spots`] places around the code from `‹`
    /// to `›` of `marked`, drawn into the source: `/*S*/` and `/*E*/` in
    /// code, `{/*S*/}` and `{/*E*/}` among JSX children.
    fn placed(format: &str, marked: &str) -> String {
        let start = marked.find('‹').expect("a start");
        let source = marked.replacen('‹', "", 1);
        let end = source.find('›').expect("an end");
        let mut source = source.replacen('›', "", 1);
        let spots = ignore_marker_spots(&source, format, start, end).expect("a parsed source");
        for (spot, word) in spots.into_iter().zip(["S", "E"]).rev() {
            let marker = match spot.jsx_child {
                true => format!("{{/*{word}*/}}"),
                false => format!("/*{word}*/"),
            };
            source.insert_str(spot.offset, &marker);
        }
        source
    }

    /// Among the children of a JSX element a comment is text on the page,
    /// and TypeScript reads none between the `<` and `/` of a closing tag.
    #[test]
    fn markers_in_jsx_go_among_children_in_braces_and_never_inside_a_tag() {
        for (format, marked, expected) in [
            // Code, also the code around an element: the bytes asked for.
            (
                "javascript",
                "f();\n‹g();\nh();›\n",
                "f();\n/*S*/g();\nh();/*E*/\n",
            ),
            (
                "jsx",
                "const a = (\n  ‹<ul>\n    <li>a</li>\n  </ul>›\n);\n",
                "const a = (\n  /*S*/<ul>\n    <li>a</li>\n  </ul>/*E*/\n);\n",
            ),
            // Among children, on lines of their own or beside text.
            (
                "jsx",
                "const a = <ul>\n  ‹<li>a</li>\n  <li>b</li>›\n</ul>;\n",
                "const a = <ul>\n  {/*S*/}<li>a</li>\n  <li>b</li>{/*E*/}\n</ul>;\n",
            ),
            (
                "tsx",
                "const a = <p>Hi ‹<b>x</b> and <i>y</i>›!</p>;\n",
                "const a = <p>Hi {/*S*/}<b>x</b> and <i>y</i>{/*E*/}!</p>;\n",
            ),
            (
                "javascript",
                "const a = <>\n  ‹<b />\n  <i />›\n</>;\n",
                "const a = <>\n  {/*S*/}<b />\n  <i />{/*E*/}\n</>;\n",
            ),
            // Inside a tag: before the tag at the start, after it at the end.
            (
                "jsx",
                "const a = (\n  <ul className=\"a\"‹>\n    <li>a</li><›/ul>\n);\n",
                "const a = (\n  /*S*/<ul className=\"a\">\n    <li>a</li></ul>/*E*/\n);\n",
            ),
            (
                "jsx",
                "const a = <nav>\n  <ul id=\"a\"‹>\n    <li>a</li>\n  </›ul>\n</nav>;\n",
                "const a = <nav>\n  {/*S*/}<ul id=\"a\">\n    <li>a</li>\n  </ul>{/*E*/}\n</nav>;\n",
            ),
            // Out of a tag, a marker stands where it lands: after an opening
            // tag among the children of its element, before a closing tag too.
            (
                "jsx",
                "const a = (\n  ‹f(),\n  <ul›>\n    <li>a</li>\n  </ul>\n);\n",
                "const a = (\n  /*S*/f(),\n  <ul>{/*E*/}\n    <li>a</li>\n  </ul>\n);\n",
            ),
            (
                "jsx",
                "const a = (\n  <ul>\n    <li>a</li>\n  </ul‹>,\n  f()›\n);\n",
                "const a = (\n  <ul>\n    <li>a</li>\n  {/*S*/}</ul>,\n  f()/*E*/\n);\n",
            ),
            (
                "tsx",
                "const a = (\n  ‹f(),\n  <›>\n    <b />\n  </>\n);\n",
                "const a = (\n  /*S*/f(),\n  <>{/*E*/}\n    <b />\n  </>\n);\n",
            ),
            // An element as the value of an attribute is in the tag around it.
            (
                "jsx",
                "const a = <A b=<C ‹x=\"1\" />› c=\"2\" />;\n",
                "const a = /*S*/<A b=<C x=\"1\" /> c=\"2\" />/*E*/;\n",
            ),
            // A `{…}` holds code, in a tag or among children, and the JSX in
            // that code has children of its own.
            (
                "jsx",
                "const a = <b onClick={() => {\n  ‹f();\n  g();›\n}} />;\n",
                "const a = <b onClick={() => {\n  /*S*/f();\n  g();/*E*/\n}} />;\n",
            ),
            (
                "jsx",
                "const a = <ul>{items.map((i) => ‹f(i)›)}</ul>;\n",
                "const a = <ul>{items.map((i) => /*S*/f(i)/*E*/)}</ul>;\n",
            ),
            (
                "jsx",
                "const a = <ul>{items.map((i) => <li>‹{i}›</li>)}</ul>;\n",
                "const a = <ul>{items.map((i) => <li>{/*S*/}{i}{/*E*/}</li>)}</ul>;\n",
            ),
            // So does the `{...}` of a spread attribute.
            (
                "jsx",
                "const a = <b {...{ f() { ‹g();\n  h();› } }} i={j} />;\n",
                "const a = <b {...{ f() { /*S*/g();\n  h();/*E*/ } }} i={j} />;\n",
            ),
            (
                "jsx",
                "const a = <b {...{ icon: <i ‹size={3} />› }} />;\n",
                "const a = <b {...{ icon: /*S*/<i size={3} />/*E*/ }} />;\n",
            ),
        ] {
            assert_eq!(placed(format, marked), expected, "{format} {marked:?}");
        }
        assert_eq!(ignore_marker_spots("const a = <ul>", "jsx", 0, 5), None);
    }

    #[test]
    fn jsx_produces_tokens() {
        let tokens = tokenize_js("const el = <div>hello</div>;", "jsx");
        assert!(!tokens.is_empty());
    }

    #[test]
    fn tsx_with_type_annotation() {
        let tokens = tokenize_js("const fn = (x: React.FC): void => {};", "tsx");
        assert!(!tokens.is_empty());
    }

    #[test]
    fn multiline_location_uses_binary_search() {
        let source = "const a = 1;\nconst b = 2;\nconst c = 3;";
        let tokens = tokenize_js(source, "javascript");
        // "b" is on line 2
        let b_token = tokens.iter().find(|t| t.value == "b");
        assert!(b_token.is_some(), "must find token b");
        assert_eq!(b_token.unwrap().start.line, 2, "b must be on line 2");
    }
}
