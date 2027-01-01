//! Tokens of a source that does not parse, from the oxc lexer alone.
//!
//! The lexer needs help with what only a parser knows: where a template goes on,
//! which `/` opens a regex and which `>` belong together. `literals` and `angles`
//! answer that by the text and the tokens around.

use cpd_core::models::{Token, TokenKind};
use oxc_allocator::Allocator;
use oxc_parser::{Kind, Source, config::TokensLexerConfig, lexer::Lexer};

use super::angles::join_right_angles;
use super::kinds::{RawToken, map_kind};
use super::literals::{regex_end, regex_may_follow, template_continuation};
use super::names::reads_as_name;
use super::source_type_for_format;
use super::tokens::TokenMaker;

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
pub(super) fn lex_with_oxc(source: &str, format: &str, keyword_names: bool) -> Option<Vec<Token>> {
    // The lexer copies the text it is given, so it gets a window from
    // `from`, doubled until a substitution's `}` or the end of the source
    // falls inside it. A run of templates then costs a copy of each window,
    // not of the whole rest of the source per substitution.
    const FIRST_WINDOW: usize = 256;

    let source_type = source_type_for_format(format);
    let mut allocator = Allocator::new();
    let mut raw: Vec<RawToken> = Vec::new();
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

    let maker = TokenMaker::new(source);
    let tokens = raw
        .iter()
        .enumerate()
        .filter_map(|(i, &(start, end, kind))| {
            let end = end.min(source.len());
            if start >= end || matches!(kind, Kind::Undetermined | Kind::Skip) {
                return None;
            }
            Some(maker.token(start, end, || {
                match keyword_names && reads_as_name(&raw, i) {
                    true => TokenKind::Identifier,
                    false => map_kind(kind),
                }
            }))
        })
        .collect();
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::javascript::tokenize_js;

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
}
