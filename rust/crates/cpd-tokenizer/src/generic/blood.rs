//! The strings of Blood (https://blood-lang.org), which the generic tokenizer
//! cannot read one line at a time.
//!
//! `"..."`, `"""` blocks and raw `r#"..."#` may go on over several lines, and
//! `"${name("a // b")}"` holds an expression with strings of its own. They are
//! found in the whole source first. A string is one token however many lines
//! it takes, like a template literal of JavaScript.

use std::ops::Range;

use cpd_core::models::Token;

use super::strings::is_word;

/// A string, or an expression inside one, that is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    /// `"..."`; `holes` is false for bytes `b"..."` and C strings `c"..."`,
    /// where `$` is a character like any other.
    Quoted { holes: bool },
    /// `"""` at the end of a line, closed by `"""` at the start of one.
    Block,
    /// `r"..."` and `r#"..."#`, with this many `#`.
    Raw(usize),
    /// `${...}`, inside this many braces of its own.
    Hole(usize),
}

/// The string that starts at the start of `rest`, and the length of its
/// opening.
fn opens(rest: &[u8]) -> Option<(Open, usize)> {
    match rest.first()? {
        b'"' => {
            let block = rest.strip_prefix(b"\"\"\"").is_some_and(|after| {
                let text = after.iter().find(|b| !matches!(b, b' ' | b'\t' | b'\r'));
                text.is_none_or(|&b| b == b'\n')
            });
            Some(match block {
                true => (Open::Block, 3),
                false => (Open::Quoted { holes: true }, 1),
            })
        }
        b'b' | b'c' if rest.get(1) == Some(&b'"') => Some((Open::Quoted { holes: false }, 2)),
        b'r' => {
            let hashes = rest[1..].iter().take_while(|&&b| b == b'#').count();
            (rest.get(1 + hashes) == Some(&b'"')).then_some((Open::Raw(hashes), 2 + hashes))
        }
        _ => None,
    }
}

/// The length of the character literal `rest` starts with, such as `'"'` or
/// `'\u{22}'`; 1 for a quote that starts none.
fn char_len(rest: &[u8]) -> usize {
    // Up to four bytes of UTF-8, or an escape as long as `\u{+10ffff}`.
    let (from, longest) = match rest.get(1) {
        Some(b'\\') => (3, 10),
        _ => (2, 4),
    };
    (from..from + longest)
        .take_while(|&i| rest.get(i).is_some_and(|&b| b != b'\n'))
        .find(|&i| rest[i] == b'\'')
        .map_or(1, |end| end + 1)
}

/// Where the string that starts at `at` with `opening` ends, or `None` when
/// `text` ends first.
fn string_end(text: &[u8], at: usize, opening: (Open, usize)) -> Option<usize> {
    let mut open = vec![opening.0];
    let mut at = at + opening.1;
    // Whether the line has only whitespace before `at`.
    let mut blank = false;
    while let Some(&innermost) = open.last() {
        let rest = text.get(at..).filter(|rest| !rest.is_empty())?;
        let byte = rest[0];
        let len = match innermost {
            Open::Raw(hashes) => {
                let mut after = rest[1..].iter();
                match byte == b'"' && (0..hashes).all(|_| after.next() == Some(&b'#')) {
                    true => {
                        open.pop();
                        1 + hashes
                    }
                    false => 1,
                }
            }
            Open::Hole(depth) => match opens(rest) {
                Some((string, len)) if byte == b'"' || !is_word(text[at - 1]) => {
                    open.push(string);
                    len
                }
                _ if byte == b'\'' => char_len(rest),
                _ => {
                    let outer = open.len() - 1;
                    match byte {
                        b'{' => open[outer] = Open::Hole(depth + 1),
                        b'}' if depth > 0 => open[outer] = Open::Hole(depth - 1),
                        b'}' => open.truncate(outer),
                        _ => {}
                    }
                    1
                }
            },
            Open::Block if blank && rest.starts_with(b"\"\"\"") => {
                open.pop();
                3
            }
            Open::Quoted { .. } if byte == b'"' => {
                open.pop();
                1
            }
            Open::Quoted { .. } | Open::Block => {
                let holes = innermost != Open::Quoted { holes: false };
                if holes && rest.starts_with(b"${") {
                    open.push(Open::Hole(0));
                    2
                } else if byte == b'\\' || (holes && rest.starts_with(b"$$")) {
                    2
                } else {
                    1
                }
            }
        };
        blank = byte == b'\n' || (blank && matches!(byte, b' ' | b'\t'));
        at += len;
    }
    Some(at)
}

/// The byte ranges of the strings of `source`, in order.
///
/// A quote without its closing one, as in a file being edited or a piece cut
/// out of a string, would turn all the code after it into text. Every `"..."`
/// then ends with its line; blocks and raw strings that close stay whole.
pub(super) fn strings(source: &str) -> Vec<Range<usize>> {
    find_strings(source, false)
        .or_else(|| find_strings(source, true))
        .unwrap_or_default()
}

/// [`strings`], `None` when one never ends. With `recover` it ends with its
/// line at the latest.
fn find_strings(source: &str, recover: bool) -> Option<Vec<Range<usize>>> {
    let text = source.as_bytes();
    // An escape at the end of the text goes past it.
    let end_in =
        |text: &[u8], at, opening| string_end(text, at, opening).filter(|&end| end <= text.len());
    let mut found = Vec::new();
    let mut at = 0;
    // The end of the line of `at`, and that of its text without a `\r`.
    let (mut line, mut line_text) = (0, 0);
    // Whether a block or a raw string may go on over lines: one that never
    // closes was read to the end of the source, once is enough.
    let mut whole = true;
    while at < text.len() {
        let rest = &text[at..];
        if at >= line {
            let len = source[at..].find('\n').unwrap_or(rest.len());
            line = at + len.max(1);
            line_text = at + source[at..at + len].trim_end_matches('\r').len();
        }
        if let Some(opening) = opens(rest) {
            let long = matches!(opening.0, Open::Block | Open::Raw(_));
            let end = match recover {
                false => end_in(text, at, opening)?,
                true => {
                    let closed = match long && whole {
                        true => end_in(text, at, opening),
                        false => None,
                    };
                    whole &= !long || closed.is_some();
                    closed
                        .or_else(|| end_in(&text[..line_text], at, opening))
                        .unwrap_or(line_text)
                }
            };
            found.push(at..end);
            at = end;
        } else if rest.starts_with(b"//") {
            at = line;
        } else if rest[0] == b'\'' {
            at += char_len(rest);
        } else {
            at += rest.iter().take_while(|&&b| is_word(b)).count().max(1);
        }
    }
    Some(found)
}

/// Make the strings over several lines the same whatever their line endings
/// and, unless `keep_indent`, their indentation, as code is.
pub(crate) fn unify_lines(tokens: &mut [Token], keep_indent: bool) {
    for token in tokens.iter_mut().filter(|t| t.value.contains('\n')) {
        let lines: Vec<&str> = token
            .value
            .lines()
            .map(|line| if keep_indent { line } else { line.trim_start() })
            .collect();
        token.value = lines.join("\n");
    }
}

#[cfg(test)]
mod tests {
    use super::{strings, unify_lines};
    use crate::generic::tokenize_generic;
    use crate::tokenizer::{Mode, TokenizeOptions, tokenize_to_detection};
    use cpd_core::models::TokenKind;

    /// The tokens of `source` without whitespace; a literal in `<>`, a
    /// comment in `()`.
    fn read(source: &str) -> String {
        let mut tokens = tokenize_generic(source, "blood");
        for token in &tokens {
            let (start, end) = (token.start.offset as usize, token.end.offset as usize);
            assert_eq!(&source[start..end], token.value, "{token:?}");
            // The end is where a reader finds it in the file.
            let before = &source[..end];
            let line = before.rfind('\n').map_or(0, |at| at + 1);
            assert_eq!(token.end.column as usize, end - line, "{token:?}");
            assert_eq!(
                token.end.line as usize,
                before.matches('\n').count() + 1,
                "{token:?}"
            );
        }
        unify_lines(&mut tokens, false);
        let shown: Vec<String> = tokens
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .map(|t| match t.kind {
                TokenKind::Literal => format!("<{}>", t.value),
                TokenKind::Comment => format!("({})", t.value),
                _ => t.value,
            })
            .collect();
        shown.join(" ")
    }

    #[test]
    fn an_expression_in_a_string_may_hold_strings_and_braces() {
        assert_eq!(
            read(r#"f("${name("a // b", { x })} of $$${n}") // note"#),
            r#"f ( <"${name("a // b", { x })} of $$${n}"> ) (// note)"#
        );
        assert_eq!(read(r#""${f('"')}" x"#), r#"<"${f('"')}"> x"#);
        assert_eq!(
            read(r#""${f('\u{22}', "}")}" x"#),
            r#"<"${f('\u{22}', "}")}"> x"#
        );
        assert_eq!(
            read(r#""\"" b"${" c"\"${" x"#),
            r#"<"\""> <b"${"> <c"\"${"> x"#
        );
    }

    #[test]
    fn a_raw_string_ends_at_its_own_quote() {
        assert_eq!(
            read("let a = r#\"C:\\\" // \"#; let b = r\"\\\"; r#fn"),
            "let a = <r#\"C:\\\" // \"#> ; let b = <r\"\\\"> ; r # fn"
        );
    }

    #[test]
    fn a_string_over_several_lines_is_one_literal() {
        assert_eq!(
            read(
                "let a = \"\"\"\n    // no \"comment\"\n    ${f(\"\"\"\n    in\n    \"\"\")}\n    \"\"\"; b"
            ),
            "let a = <\"\"\"\n// no \"comment\"\n${f(\"\"\"\nin\n\"\"\")}\n\"\"\"> ; b"
        );
        // Neither CRLF nor the indentation makes it another string.
        assert_eq!(
            read("a(\"one\r\n  two\", r\"\n/*\n\") // c\r\nb"),
            "a ( <\"one\ntwo\"> , <r\"\n/*\n\"> ) (// c) b"
        );
    }

    #[test]
    fn an_ignore_marker_on_the_last_line_of_a_string_leaves_the_code_below() {
        let source = "// jscpd:ignore-start\nlet s = \"a\nb\" // jscpd:ignore-end\nfn next() {}";
        let shown = read(source);
        assert!(shown.ends_with(" fn next ( ) { }"), "{shown}");
    }

    #[test]
    fn a_quote_that_never_closes_takes_one_line() {
        assert_eq!(read("a(\"b\nc d // e"), "a ( <\"b> c d (// e)");
        assert_eq!(read("a(\"b\r\nc"), "a ( <\"b> c");
        // A piece cut out of a block string.
        assert_eq!(
            read("text\n\"\"\")\nlet a = f(\"b\")"),
            "text <\"\"> <\")> let a = f ( <\"b\"> )"
        );
        // Strings that close stay whole.
        assert_eq!(
            read("a(\"b\n\"\"\"\nc // d\n\"\"\" e\nr\"\n\" \"f\n\"\"\"\ng"),
            "a ( <\"b> <\"\"\"\nc // d\n\"\"\"> e <r\"\n\"> <\"f> <\"\"\"> g"
        );
    }

    #[test]
    fn a_line_of_many_quotes_is_read_once() {
        let quotes = "\"".repeat(200_000);
        let source = format!("\"\"\"\n{}x{quotes}\n\"\"\" b", " ".repeat(200_000));
        assert!(read(&source).ends_with(" b"));
        let hashes = "#".repeat(200_000);
        assert_eq!(strings(&format!("r{hashes}\"{quotes}\"{hashes}")).len(), 1);
        // One quote too many, so every string is read again within its line;
        // the last three open a block.
        assert_eq!(strings(&format!("{quotes}\"")).len(), 100_000);
        let returns = "\r".repeat(200_000);
        assert_eq!(strings(&format!("\"{returns}")).first(), Some(&(0..1)));
        assert_eq!(strings(&"\"\"\"\n".repeat(100_001)).len(), 50_001);
        assert_eq!(strings(&"r#\"\n".repeat(100_000)).len(), 100_000);
    }

    #[test]
    fn slash_star_opens_no_comment() {
        // The compiler refuses `/*`, so nothing after it is a comment.
        assert_eq!(
            read("/// a doc\na /* b\nc // d"),
            "(/// a doc) a / * b c (// d)"
        );
    }

    #[test]
    fn unfinished_strings_do_not_panic() {
        for source in [
            "\"", "\"${", "\"${'", "r#", "r##\"", "\"\"\"", "\"\\", "'", "'\\", "\"$", "b\"",
        ] {
            read(source);
            read(&format!("{source}\nй x"));
        }
    }

    #[test]
    fn the_indentation_of_a_blood_string_counts_in_strict_mode_only() {
        let hashes = |source: &str, mode: Mode| -> Vec<u64> {
            tokenize_to_detection("blood", source, &TokenizeOptions::new(mode))
                .iter()
                .map(|t| t.hash)
                .collect()
        };
        let plain = "f(\"one\n  two\")";
        for (mode, same) in [
            (Mode::Strict, false),
            (Mode::Mild, true),
            (Mode::Weak, true),
        ] {
            assert_eq!(hashes(plain, mode), hashes("f(\"one\r\n  two\")", mode));
            let indented = hashes("f(\"one\n    two\")", mode);
            assert_eq!(hashes(plain, mode) == indented, same);
        }
    }

    #[test]
    fn ignore_literals_folds_every_string_of_blood() {
        let mut options = TokenizeOptions::new(Mode::Mild);
        options.ignore_literals = true;
        let hashes = |source: &str| -> Vec<u64> {
            tokenize_to_detection("blood", source, &options)
                .iter()
                .map(|t| t.hash)
                .collect()
        };
        let plain = hashes("f(\"a\", 1)");
        for string in [
            "\"\"\"\n  1 item\n  ${n} more\n  \"\"\"",
            "\"one\ntwo\"",
            "r####\"x\"###\"####",
            "b\"x\"",
        ] {
            assert_eq!(hashes(&format!("f({string}, 2)")), plain, "{string}");
        }
    }

    #[test]
    fn ignore_annotations_drops_blood_attributes_named_like_keywords() {
        let options = TokenizeOptions {
            ignore_annotations: true,
            ..TokenizeOptions::new(Mode::Mild)
        };
        let plain = "pub fn size(l: Line) -> u64 { l.qty }";
        let marked = format!("@inline @derive(Copy, Eq) @overflow(wrap)\n{plain}");
        let hashes = |source: &str| -> Vec<u64> {
            tokenize_to_detection("blood", source, &options)
                .iter()
                .map(|t| t.hash)
                .collect()
        };
        assert_eq!(hashes(&marked), hashes(plain));
    }
}
