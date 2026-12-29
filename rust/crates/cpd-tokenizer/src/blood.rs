// cpd-tokenizer: the strings of Blood (https://blood-lang.org), which the
// generic tokenizer cannot read one line at a time.
//
// `"..."`, `"""` blocks and raw `r#"..."#` may go on over several lines, and
// `"${name("a // b")}"` holds an expression with strings of its own.

/// A string, or an expression inside one, that is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Open {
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

type Chars = [(usize, char)];

fn is(chars: &Chars, at: usize, c: char) -> bool {
    chars.get(at).is_some_and(|&(_, found)| found == c)
}

/// The string that starts at `at`, and the length of its opening.
pub(crate) fn opens(chars: &Chars, at: usize) -> Option<(Open, usize)> {
    match chars.get(at)?.1 {
        '"' => {
            let block = is(chars, at + 1, '"')
                && is(chars, at + 2, '"')
                && chars[at + 3..].iter().all(|(_, c)| c.is_whitespace());
            Some(match block {
                true => (Open::Block, 3),
                false => (Open::Quoted { holes: true }, 1),
            })
        }
        'b' | 'c' if is(chars, at + 1, '"') => Some((Open::Quoted { holes: false }, 2)),
        'r' => {
            let hashes = (at + 1..).take_while(|&i| is(chars, i, '#')).count();
            is(chars, at + 1 + hashes, '"').then_some((Open::Raw(hashes), 2 + hashes))
        }
        _ => None,
    }
}

/// The length of the character literal at `at`, such as `'"'` or `'\u{22}'`.
fn char_len(chars: &Chars, at: usize) -> usize {
    let escaped = is(chars, at + 1, '\\');
    let from = at + if escaped { 3 } else { 2 };
    let longest = if escaped { 10 } else { 1 };
    (from..from + longest)
        .find(|&i| is(chars, i, '\''))
        .map_or(1, |end| end + 1 - at)
}

/// Where the text of the `open` strings ends in a line, read from `at`: after
/// the quote that closes the outermost one, or at the end of the line.
pub(crate) fn string_end(chars: &Chars, mut at: usize, open: &mut Vec<Open>) -> usize {
    while at < chars.len() {
        let Some(&innermost) = open.last() else {
            break;
        };
        let c = chars[at].1;
        at += match innermost {
            Open::Raw(hashes) => {
                let closes = c == '"' && (1..=hashes).all(|i| is(chars, at + i, '#'));
                if closes {
                    open.pop();
                }
                if closes { 1 + hashes } else { 1 }
            }
            Open::Hole(depth) => {
                let in_word = at > 0 && {
                    let before = chars[at - 1].1;
                    before.is_alphanumeric() || before == '_'
                };
                match opens(chars, at) {
                    Some((string, len)) if c == '"' || !in_word => {
                        open.push(string);
                        len
                    }
                    _ if c == '\'' => char_len(chars, at),
                    _ => {
                        match c {
                            '{' => *open.last_mut().expect("a hole") = Open::Hole(depth + 1),
                            '}' if depth > 0 => {
                                *open.last_mut().expect("a hole") = Open::Hole(depth - 1)
                            }
                            '}' => {
                                open.pop();
                            }
                            _ => {}
                        }
                        1
                    }
                }
            }
            Open::Quoted { .. } | Open::Block => {
                let block = innermost == Open::Block;
                let holes = innermost != Open::Quoted { holes: false };
                let closes = match block {
                    true => {
                        (0..3).all(|i| is(chars, at + i, '"'))
                            && chars[..at].iter().all(|(_, c)| c.is_whitespace())
                    }
                    false => c == '"',
                };
                if closes {
                    open.pop();
                    if block { 3 } else { 1 }
                } else if holes && c == '$' && is(chars, at + 1, '{') {
                    open.push(Open::Hole(0));
                    2
                } else if c == '\\' || (holes && c == '$' && is(chars, at + 1, '$')) {
                    2
                } else {
                    1
                }
            }
        };
    }
    at.min(chars.len())
}

#[cfg(test)]
mod tests {
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    /// The tokens of `source` without whitespace; a literal in `<>`, a
    /// comment in `()`.
    fn read(source: &str) -> String {
        let tokens = tokenize_generic(source, "blood");
        for token in &tokens {
            let (start, end) = (token.start.offset as usize, token.end.offset as usize);
            assert_eq!(&source[start..end], token.value, "{token:?}");
        }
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
    fn a_string_over_several_lines_is_one_literal_a_line() {
        assert_eq!(
            read(
                "let a = \"\"\"\n    // no \"comment\"\n\n    ${f(\"\"\"\n    in\n    \"\"\")}\n    \"\"\"; b"
            ),
            "let a = <\"\"\"> <// no \"comment\"> <${f(\"\"\"> <in> <\"\"\")}> <\"\"\"> ; b"
        );
        assert_eq!(
            read("a(\"one\r\n  two\", r\"\n/*\n\") // c\r\nb"),
            "a ( <\"one> <two\"> , <r\"> </*> <\"> ) (// c) b"
        );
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
}
