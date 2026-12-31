// cpd-tokenizer: the strings that the generic tokenizer cannot tell from code
// while it reads one line at a time.
//
// A Go `...` string, a `"""` text block or a raw `r#"..."#` may go on over
// several lines, or hold a quote or a backslash that means nothing. Their text
// is still read as code, only no comment starts in it: a glob such as
// `src/*.go` would open a block comment that hides the rest of the file.
//
// Strings with expressions inside, as `"""${...}"""` of Kotlin or `$@"{...}"`
// of C#, are not looked for: a quote in an expression opens another string.
// Those of C# are only skipped, so that their end opens no string.

use std::ops::Range;

/// What ends a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close<'a> {
    /// The next backtick.
    Backtick,
    /// A `"` that no backslash escapes.
    Quote,
    /// `"""` that no backslash escapes.
    TextBlock,
    /// This many `"` in a row, then this many `#`.
    Raw { quotes: usize, hashes: usize },
    /// A `"` that is not doubled, as in `@"C:\dir"` of C#.
    Verbatim,
    /// `)`, this delimiter and `"`, as in `R"x(...)x"` of C++.
    Delimiter(&'a str),
}

/// Whether `format` has strings to look for.
fn has_long_strings(format: &str) -> bool {
    matches!(
        format,
        "go" | "rust" | "java" | "csharp" | "cpp" | "cpp-header" | "c-header"
    )
}

/// How many of `byte` stand in a row from the start of `text`.
fn run(text: &[u8], byte: u8) -> usize {
    text.iter().take_while(|&&b| b == byte).count()
}

/// Whether `before` ends with one of the string prefixes, and not with a
/// longer word.
fn has_prefix(before: &[u8], prefixes: &[&str]) -> bool {
    let is_word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || !b.is_ascii();
    prefixes.iter().any(|prefix| {
        before
            .strip_suffix(prefix.as_bytes())
            .is_some_and(|rest| !rest.last().is_some_and(is_word))
    })
}

/// The string that the `"` or backtick at `at` opens and the length of its
/// opening from there on. `None` for one that ends with its line.
fn opens<'a>(source: &'a str, at: usize, format: &str) -> Option<(Close<'a>, usize)> {
    let (before, rest) = source.as_bytes().split_at(at);
    let triple = rest.starts_with(b"\"\"\"");
    match (format, rest[0]) {
        ("go", b'`') => Some((Close::Backtick, 1)),
        (_, b'`') => None,
        ("rust", _) => {
            let hashes = before.iter().rev().take_while(|&&b| b == b'#').count();
            match has_prefix(&before[..at - hashes], &["r", "br", "cr"]) {
                true => Some((Close::Raw { quotes: 1, hashes }, 1)),
                false => Some((Close::Quote, 1)),
            }
        }
        ("java", _) if triple => Some((Close::TextBlock, 3)),
        ("csharp", _) if before.ends_with(b"@") || before.ends_with(b"@$") => {
            Some((Close::Verbatim, 1))
        }
        ("csharp", _) if triple && !before.ends_with(b"\"") => {
            let quotes = run(rest, b'"');
            let close = Close::Raw { quotes, hashes: 0 };
            // The text starts on the next line, or the string ends on this
            // one. Others are the end of a string, as in `$"{f(@"""")}"`.
            let text = &source[at + quotes..];
            let block = text.trim_start_matches([' ', '\t', '\r']).starts_with('\n');
            let one_line = || text_len(text, close).is_some_and(|len| !text[..len].contains('\n'));
            (block || one_line()).then_some((close, quotes))
        }
        ("cpp" | "cpp-header" | "c-header", _)
            if has_prefix(before, &["R", "LR", "uR", "UR", "u8R"]) =>
        {
            // The standard allows 16 characters.
            let len = rest[1..].iter().take(17).position(|&b| b == b'(')?;
            let delimiter = source.get(at + 1..at + 1 + len)?;
            Some((Close::Delimiter(delimiter), len + 2))
        }
        _ => None,
    }
}

/// How far the string goes on into `text`, which starts behind its opening,
/// with its closing. `None` when it never ends.
fn text_len(text: &str, close: Close) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    match close {
        Close::Backtick => text.find('`').map(|at| at + 1),
        Close::Delimiter(delimiter) => {
            let closing = format!("){delimiter}\"");
            text.find(&closing).map(|at| at + closing.len())
        }
        Close::Quote | Close::TextBlock => loop {
            let rest = bytes.get(at..)?;
            at += match rest.first()? {
                b'\\' => 2,
                b'"' if close == Close::Quote => return Some(at + 1),
                b'"' if rest.starts_with(b"\"\"\"") => return Some(at + 3),
                _ => 1,
            };
        },
        Close::Raw { quotes, hashes } => loop {
            at += text[at..].find('"')?;
            let end = bytes.len().min(at + quotes);
            let found = run(&bytes[at..end], b'"');
            at += found;
            if found == quotes && run(&bytes[at..], b'#') >= hashes {
                return Some(at + hashes);
            }
        },
        Close::Verbatim => loop {
            at += text[at..].find('"')?;
            match bytes.get(at + 1) {
                Some(b'"') => at += 2,
                _ => return Some(at + 1),
            }
        },
    }
}

/// Whether the string of C# that opens behind `before` holds expressions, as
/// `$@"{...}"`.
fn has_expressions(before: &str, format: &str) -> bool {
    format == "csharp" && before.trim_end_matches('@').ends_with('$')
}

/// The length of the string with expressions at the start of `text`, which
/// seems to be `len` long. The quote there may be in an expression, as the
/// second one of `$@"{f("a")}"`. Then the string is read up to the end of its
/// line, and `None` if it goes on, as its end is not known.
fn expressions_len(text: &str, len: usize, close: Close) -> Option<usize> {
    let string = text[..len].replace("{{", "").replace("}}", "");
    if close != Close::Verbatim || string.matches('{').count() == string.matches('}').count() {
        return Some(len);
    }
    let line = text.split('\n').next()?;
    // The quotes of a line come in pairs if no string is open at its end.
    let ends = len <= line.len() && line.matches('"').count() % 2 == 0;
    ends.then(|| line_string_len(line.as_bytes()))
}

/// The byte ranges of the strings of `source` in which no comment starts, in
/// order.
///
/// A string that never closes, as in a file being edited, is none, and what
/// follows it is read one line at a time. The same goes for one with
/// expressions whose end is not known.
pub(crate) fn long_strings(source: &str, format: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if !has_long_strings(format) {
        return found;
    }
    let is_c = matches!(format, "cpp" | "cpp-header" | "c-header");
    let text = source.as_bytes();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let len = match rest[0] {
            b'/' if rest.starts_with(b"//") => line_comment_len(rest, is_c),
            b'/' if rest.starts_with(b"/*") => comment_len(rest, format == "rust"),
            // A character may hold more than one, as `'R"('`.
            b'\'' if is_c => Some(line_string_len(rest)),
            b'0'..=b'9' if is_c && has_prefix(&text[..at], &[""]) => Some(number_len(rest)),
            b'\'' => Some(char_len(&source[at..])),
            b'"' | b'`' => match opens(source, at, format) {
                Some((close, opening)) => {
                    let len = text_len(&source[at + opening..], close).map(|len| opening + len);
                    if has_expressions(&source[..at], format) {
                        len.and_then(|len| expressions_len(&source[at..], len, close))
                    } else {
                        found.extend(len.map(|len| at..at + len));
                        len
                    }
                }
                None => Some(line_string_len(rest)),
            },
            _ => Some(1),
        };
        let Some(len) = len else { break };
        at += len;
    }
    found
}

/// The length of the line comment at the start of `text`. In C++ it goes on
/// behind a line that ends with a backslash. `None` when it ends the file.
fn line_comment_len(text: &[u8], is_c: bool) -> Option<usize> {
    (2..text.len()).find(|&at| {
        let line = text[..at].strip_suffix(b"\r").unwrap_or(&text[..at]);
        text[at] == b'\n' && !(is_c && line.ends_with(b"\\"))
    })
}

/// The length of the block comment at the start of `text`. If they nest, a
/// `/*` in it needs a `*/` of its own. `None` when it never ends.
fn comment_len(text: &[u8], nest: bool) -> Option<usize> {
    let mut at = 2;
    let mut open = 1;
    while open > 0 {
        let rest = text.get(at..)?;
        at += match rest.first()? {
            b'*' if rest.starts_with(b"*/") => {
                open -= 1;
                2
            }
            b'/' if nest && rest.starts_with(b"/*") => {
                open += 1;
                2
            }
            _ => 1,
        };
    }
    Some(at)
}

/// The length of the number of C++ at the start of `text`. The `'` in `1'000`
/// opens no character.
fn number_len(text: &[u8]) -> usize {
    let is_digit = |b: &u8| b.is_ascii_alphanumeric();
    (1..text.len())
        .find(|&at| {
            !is_digit(&text[at])
                && text[at] != b'.'
                && !(text[at] == b'\'' && text.get(at + 1).is_some_and(is_digit))
        })
        .unwrap_or(text.len())
}

/// The length of the character `text` starts with, such as `'"'` or `'\''`; 1
/// for a `'` that starts none, as in the Rust lifetime `'a`.
fn char_len(text: &str) -> usize {
    let mut chars = text.char_indices().skip(1);
    let closing_within = match chars.next() {
        // What stands behind a backslash is no closing quote. An escape such
        // as `'\u{1_0_f_f_f_f}'` has no longest form.
        Some((_, '\\')) => chars.next().map_or(0, |_| usize::MAX),
        Some((_, '\n')) | None => 0,
        Some(_) => 1,
    };
    chars
        .take(closing_within)
        .take_while(|&(_, c)| c != '\n')
        .find(|&(_, c)| c == '\'')
        .map_or(1, |(at, _)| at + 1)
}

/// The length of the string at the start of `text`, which ends with its line
/// at the latest.
fn line_string_len(text: &[u8]) -> usize {
    let mut at = 1;
    while let Some(&byte) = text.get(at).filter(|&&b| b != b'\n') {
        at += 1;
        if byte == text[0] {
            break;
        }
        if byte == b'\\' && text.get(at).is_some_and(|&b| b != b'\n') {
            at += 1;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::long_strings;
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    fn found<'a>(source: &'a str, format: &str) -> Vec<&'a str> {
        long_strings(source, format)
            .into_iter()
            .map(|range| &source[range])
            .collect()
    }

    /// The text that `format` reads as comments, and the last token.
    fn comments(source: &str, format: &str) -> (String, String) {
        let tokens = tokenize_generic(source, format);
        let mut end = 0;
        for token in &tokens {
            let start = token.start.offset as usize;
            assert!(start >= end, "{format}: {token:?}");
            end = token.end.offset as usize;
            assert_eq!(&source[start..end], token.value, "{format}: {token:?}");
        }
        let text = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Comment)
            .map(|t| t.value.as_str())
            .collect();
        (text, tokens.last().unwrap().value.clone())
    }

    /// One string per format and kind that holds what would open a comment.
    const STRINGS: &[(&str, &str)] = &[
        ("go", "`\nsrc/*.go https://a.b\n`"),
        ("go", r"`^/api/*\`"),
        ("java", "\"\"\"\n  src/*.java \\\"\"\" \"quoted\"\n  \"\"\""),
        ("csharp", "@\"\nsrc/*.cs \"\"quoted\"\" https://a.b\""),
        ("csharp", r#"@"C:\dir\""#),
        ("csharp", "\"\"\"\"\nsrc/* \"\"\"\n\"\"\"\""),
        ("rust", "\"\nsrc/*.rs \\\" https://a.b\n\""),
        ("rust", "r#\"\nsrc/* \" \\\n\"#"),
        ("rust", r#"br"C:\""#),
        ("cpp", "R\"(\nsrc/*.cc \")\""),
        ("cpp", "u8R\"x(\nsrc/* )\" \n)x\""),
        ("cpp-header", "R\"(\nsrc/*.h\n)\""),
        ("c-header", "R\"(\nsrc/*.h\n)\""),
    ];

    #[test]
    fn no_comment_starts_in_a_long_string() {
        for &(format, string) in STRINGS {
            for string in [string.to_string(), string.replace('\n', "\r\n")] {
                let source = format!("f({string}); /* one */ g('\"'); // two\nend");
                let expected = ("/* one */// two".to_string(), "end".to_string());
                assert_eq!(comments(&source, format), expected, "{format}: {source}");
            }
        }
    }

    #[test]
    fn a_long_string_after_another_is_found() {
        for &(format, string) in STRINGS {
            let quote = string.find(['"', '`']).unwrap();
            // The prefix and the `#` before the quote are no part of it.
            let source = format!("{string} + {string}");
            assert_eq!(
                found(&source, format),
                [&string[quote..]; 2],
                "{format}: {source}"
            );
        }
    }

    #[test]
    fn a_quote_in_a_comment_or_a_character_opens_no_string() {
        for (format, source) in [
            ("go", "// a ` b\n/* ` */ c('`', \"`\", '\\'')"),
            (
                "rust",
                "/* \" */ fn f<'a>(x: &'a u8) { ('\"', b'\"', '\\\"') }",
            ),
            ("java", r#"a('"', '\u0022', "\"\"\"")"#),
            ("cpp", "FOR\"(x\" 1'000'000"),
            ("cpp", "// a \\\nR\"(\nint b; // c\nd = \")\";"),
            ("cpp", "// a \\\r\nR\"(\r\nint b; // c\r\nd = \")\";"),
            ("python", "\"\"\"\na\n\"\"\""),
        ] {
            assert_eq!(found(source, format), [""; 0], "{format}: {source}");
        }
        assert_eq!(found("/* a /* b */ \" */ c /* \"\n */ d", "rust"), [""; 0]);
        for (format, source, string) in [
            // The underscores do not count towards the 6 digits.
            (
                "rust",
                r#"m!('\u{0_0_0_0_4_1}'"'"); g("b")"#,
                vec![r#""'""#, r#""b""#],
            ),
            ("cpp", r#"a = 'R"('; b = L'"'; c = ")";"#, vec![]),
            ("cpp", r#"a = 0xAB'CD'EF; b = R"(')";"#, vec![r#""(')""#]),
            ("cpp", r#"a = 0x1.1'Bp0; b = R"(')";"#, vec![r#""(')""#]),
            ("cpp", r#"a = 0x1.A'Bp0; b = R"(')";"#, vec![r#""(')""#]),
            ("cpp", r#"case'"': b = R"(")";"#, vec![r#""(")""#]),
            ("cpp", "// a\nb = R\"(')\";", vec!["\"(')\""]),
            // Only C++ joins the lines.
            ("go", "// a \\\nb = `'`", vec!["`'`"]),
        ] {
            assert_eq!(found(source, format), string, "{format}: {source}");
        }
        // The `'` of a lifetime does not take the quote after it along.
        assert_eq!(
            found(r#"f::<'a>("'"); g("b")"#, "rust"),
            [r#""'""#, r#""b""#]
        );
    }

    /// They are read one line at a time, and leave the code below them alone.
    #[test]
    fn a_string_with_expressions_is_not_looked_for() {
        for (format, string) in [
            ("csharp", "$@\"a {f(\"b\")}\n \"\"{c}\"\"\""),
            ("csharp", "@$\"a\n \"\"{c}\"\"\""),
            ("csharp", "$@\"{f(\"a\")}\n@\""),
            ("csharp", "$@\"{f(\"a\")}\n \"\"b\"\"\"\n"),
            ("csharp", "$\"\"\"\n{c}\n\"\"\""),
            ("csharp", "$$\"\"\"\"\"\n{{c}}\n\"\"\"\"\""),
            ("kotlin", "\"\"\"\n${f(\"b\")}\n\"\"\""),
            ("swift", "\"\"\"\n\\(f(\"b\"))\n\"\"\""),
        ] {
            let source = format!("f({string});\ng(); // c\nend");
            assert_eq!(found(&source, format), [""; 0], "{format}: {source}");
            let expected = ("// c".to_string(), "end".to_string());
            assert_eq!(comments(&source, format), expected, "{format}: {source}");
        }
    }

    /// Its closing quotes open no string, and the strings below are found.
    #[test]
    fn the_end_of_a_string_with_expressions_opens_no_string() {
        for string in [
            "$@\"a\n@\"",
            "@$\"{a} {f(\"\")}\n\"\"@\"",
            "$@\"say \"\"hi\"\"\"",
            "$\"\"\"\n{a}\n\"\"\"",
            "$$\"\"\"\"\n{ {{a}} \"\"\"\n\"\"\"\"",
            "$@\"if ({a}) {{\n\"",
            "$@\"{f(\", \", a)}\"",
            "$@\"{f('{')}\"",
            "$\"{f(@\"\"\"\", \"b\")}\"",
            "$\"{f(@\"a \"\"b\"\"\")}\"",
            "$\"{\"\"\"a\"\"\"}\"",
        ] {
            let source = format!("a = {string}\n; b = \"c\"; // d\ne = @\"/*\"; f");
            assert_eq!(found(&source, "csharp"), ["\"/*\""], "{source}");
            let expected = ("// d".to_string(), "f".to_string());
            assert_eq!(comments(&source, "csharp"), expected, "{source}");
        }
        // The same for the end of a raw string on one line.
        assert_eq!(
            found("a = \"\"\"b\"c\"\"\"\n; // d", "csharp"),
            ["\"\"\"b\"c\"\"\""]
        );
    }

    #[test]
    fn a_string_that_never_closes_changes_nothing() {
        for (format, source) in [
            ("go", "a ` b // c\nd"),
            ("java", "a \"\"\"\nc // c\nd"),
            ("rust", "f(r#\"a\"); // c\nd"),
            ("csharp", "a = @\"b\"\" // c\n e; // c\nd"),
            ("cpp", "a = R\"x(b)\"; // c\nd"),
        ] {
            assert_eq!(found(source, format), [""; 0], "{format}: {source}");
            let last = comments(source, format).1;
            assert_eq!(last, "d", "{format}: {source}");
        }
        for text in [
            "\"", "\"\\", "\"\"\"", "r#\"", "@\"", "R\"", "R\"(", "'", "'\\", "`", "#\"é",
        ] {
            for &(format, _) in STRINGS {
                comments(text, format);
                comments(&format!("{text}\nй x"), format);
            }
        }
    }

    #[test]
    fn many_quotes_are_read_in_one_pass() {
        let started = std::time::Instant::now();
        let quotes = "\"".repeat(50_000);
        let hashes = "#".repeat(50_000);
        for &(format, _) in STRINGS {
            for source in [
                quotes.clone(),
                format!("r{hashes}{quotes}{hashes}"),
                "R\"(".repeat(25_000),
                "\"\"\"x".repeat(25_000),
                "\"\"\"\"x \"\"\"".repeat(25_000),
                "/*".repeat(25_000),
                "'''\n".repeat(25_001),
                "@\"".repeat(25_001),
            ] {
                long_strings(&source, format);
            }
        }
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    }
}
