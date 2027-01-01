//! Tokens from the oxc parser.

use cpd_core::models::{Token, TokenKind};
use oxc_allocator::Allocator;
use oxc_parser::{Kind, Parser, config::TokensParserConfig};

use super::kinds::map_kind;
use super::names::KeywordNames;
use super::tokens::TokenMaker;
use super::{source_type_for_format, ts_strip};

/// The tokens of a source that parses. `None` when the parser gives up on it.
pub(super) fn parse_with_oxc(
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
        ts_strip::collect_erasable_spans(&parser_return.program, source)
    } else {
        ts_strip::ErasableSpans::default()
    };
    let names = if keyword_names {
        KeywordNames::of(&parser_return.program)
    } else {
        KeywordNames::default()
    };

    let maker = TokenMaker::new(source);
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
            Some(maker.token(start, end, || match names.has(token.start()) {
                true => TokenKind::Identifier,
                false => map_kind(kind),
            }))
        })
        .collect();
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::javascript::tokenize_js;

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
