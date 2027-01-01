//! Where a regex and the rest of a template end in a source that does not parse.

use oxc_parser::Kind;

use super::kinds::RawToken;

/// Whether a `/` after the tokens so far can open a regex rather than divide.
/// `<` is there for a JSX closing tag.
pub(super) fn regex_may_follow(before: &[RawToken]) -> bool {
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
pub(super) fn regex_end(source: &str, start: usize) -> Option<usize> {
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
pub(super) fn template_continuation(source: &str, mut i: usize) -> Option<(usize, bool)> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regex_ends_after_its_flags() {
        fn end(source: &str) -> Option<&str> {
            regex_end(source, 0).map(|end| &source[..end])
        }
        assert_eq!(end("/a/gi.test(b)"), Some("/a/gi"));
        assert_eq!(end(r"/[/]\//;"), Some(r"/[/]\//"));
        assert_eq!(end("/a\n/"), None, "the line ends first");
        assert_eq!(end("// a/"), None, "a comment");
        assert_eq!(end("/* a */"), None, "a comment");
        assert_eq!(end(&format!("/{}/", "a".repeat(5000))), None, "too long");
    }

    #[test]
    fn a_slash_after_an_operand_divides() {
        let after = |kinds: &[Kind]| {
            let raw: Vec<RawToken> = kinds.iter().map(|&kind| (0, 0, kind)).collect();
            regex_may_follow(&raw)
        };
        for kinds in [
            &[][..],
            &[Kind::LParen],
            &[Kind::Eq],
            &[Kind::Return],
            &[Kind::Const, Kind::Ident, Kind::Of],
        ] {
            assert!(after(kinds), "{kinds:?}");
        }
        for kinds in [
            &[Kind::Ident][..],
            &[Kind::RParen],
            &[Kind::Plus2],
            &[Kind::This],
            &[Kind::Ident, Kind::Dot, Kind::Return],
            &[Kind::Eq, Kind::Of],
        ] {
            assert!(!after(kinds), "{kinds:?}");
        }
    }

    #[test]
    fn a_template_goes_on_to_its_backtick_or_the_next_expression() {
        let rest = |source: &str| {
            template_continuation(source, 0).map(|(end, opens)| (source[..end].to_string(), opens))
        };
        assert_eq!(rest("a` + b"), Some(("a`".to_string(), false)));
        assert_eq!(rest("a ${b}`"), Some(("a ${".to_string(), true)));
        assert_eq!(rest(r"\` $ \${`;"), Some((r"\` $ \${`".to_string(), false)));
        assert_eq!(rest("a"), None);
        assert_eq!(rest("a\\"), None);
    }
}
