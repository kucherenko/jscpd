//! JavaScript, TypeScript, JSX and TSX, read by oxc.
//!
//! A source that parses gives the tokens of the parser (`parse`). One that does
//! not, such as a chunk cut across functions, gives those of the lexer alone
//! (`lex`), and the same token is the same in both, so the two can match. What
//! the lexer cannot read either is split into words (`fallback`).

mod angles;
mod fallback;
mod kinds;
mod lex;
mod literals;
mod marker_spots;
mod names;
mod parse;
mod tokens;
pub mod ts_strip;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use cpd_core::models::Token;
use oxc_span::SourceType;

use lex::lex_with_oxc;
pub use marker_spots::{MarkerSpot, ignore_marker_spots};
use parse::parse_with_oxc;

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

    // oxc is fast because it trusts its input; a panic in it must not end
    // the run.
    let parsed = catch_unwind(AssertUnwindSafe(|| {
        parse_with_oxc(source, format, strip_types, keyword_names)
    }));
    let tokens = match parsed {
        Ok(Some(tokens)) => return tokens,
        Ok(None) => catch_unwind(AssertUnwindSafe(|| {
            lex_with_oxc(source, format, keyword_names)
        })),
        Err(panic) => Err(panic),
    };
    match tokens {
        Ok(Some(tokens)) if !tokens.is_empty() => tokens,
        _ => {
            log::debug!("cpd-tokenizer: oxc cannot read a {format} source, using the fallback");
            fallback::tokenize(source)
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::TokenKind;

    #[test]
    fn empty_and_unlexable_sources_still_fall_back_safely() {
        assert!(tokenize_js("", "javascript").is_empty());
        // A stray token soup parses with errors but lexes fine: still tokens.
        assert!(!tokenize_js("function (", "javascript").is_empty());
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
}
