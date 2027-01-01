// cpd-tokenizer: the strings that the generic tokenizer cannot tell from code
// while it reads one line at a time.
//
// A Go `...` string, a `"""` text block or a raw `r#"..."#` may go on over
// several lines, or hold a quote or a backslash that means nothing. Their text
// is still read as code, only no comment starts in it: a glob such as
// `src/*.go` would open a block comment that hides the rest of the file.
//
// A string may hold expressions, as `"""${...}"""` of Kotlin or `$@"{...}"` of
// C#, and an expression may hold strings again. These count as a part of the
// string around them, so a comment in an expression is read as code.
//
// The address in `url(https://a.b/*.png)` of a style sheet is such a string
// too, without quotes.

use std::ops::Range;

/// What a backslash or a doubled quote means in a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    /// Nothing: the first closing ends the string.
    None,
    /// A backslash escapes the character after it. In Swift, the `#` of the
    /// opening stand between the two.
    Backslash,
    /// `""` is a quote in the text, as in `@"C:\dir"` of C#.
    Doubled,
}

/// What opens an expression in a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expression {
    /// `${`, or more `$` in Kotlin, as many as stand before the string.
    Dollar(usize),
    /// `${` in Scala, where `$$` is a dollar in the text.
    OddDollars,
    /// `\(`, in Swift with the `#` of the opening between the two.
    Paren,
    /// A `{` that is not doubled.
    Brace,
    /// At least this many `{` in a row, as in `$$"""{{a}}"""` of C#.
    Braces(usize),
}

/// How a string goes on behind its opening.
#[derive(Debug, Clone, Copy)]
struct Text<'a> {
    quote: u8,
    /// How many quotes in a row close it, and how many `#` stand behind them.
    quotes: usize,
    hashes: usize,
    /// Whether further quotes behind the closing ones belong to the string.
    takes_all_quotes: bool,
    escape: Escape,
    expression: Option<Expression>,
    /// Whether it ends with its line at the latest.
    one_line: bool,
    /// In `R"x(...)x"` of C++, the `x`.
    delimiter: Option<&'a str>,
}

/// A string on one line in which a backslash escapes.
const fn plain(quote: u8) -> Text<'static> {
    Text {
        quote,
        quotes: 1,
        hashes: 0,
        takes_all_quotes: false,
        escape: Escape::Backslash,
        expression: None,
        one_line: true,
        delimiter: None,
    }
}

/// What the text of a string goes on with.
enum Step {
    /// This many bytes of text.
    Text(usize),
    /// An opening of an expression, this long.
    Expression(usize),
    /// The closing of the string, this long.
    Close(usize),
    /// The end of the line, in a string that cannot go on behind it.
    Cut,
}

impl Text<'_> {
    /// Whether the generic tokenizer needs to know the string even if it holds
    /// no expression. It reads a string of one line correctly by itself, if a
    /// backslash escapes the quote in it.
    fn is_long(&self) -> bool {
        !self.one_line || self.hashes > 0 || self.escape != Escape::Backslash
    }

    /// The step at the start of `rest`, which is not empty.
    fn step(&self, rest: &[u8]) -> Step {
        let byte = rest[0];
        if let Some(delimiter) = self.delimiter {
            let closes = byte == b')'
                && rest[1..]
                    .strip_prefix(delimiter.as_bytes())
                    .is_some_and(|rest| rest.starts_with(b"\""));
            return match closes {
                true => Step::Close(delimiter.len() + 2),
                false => Step::Text(1),
            };
        }
        if byte == self.quote {
            return self.quote_step(rest);
        }
        match (byte, self.expression) {
            (b'\n', _) if self.one_line => Step::Cut,
            (b'\\', expression) if self.escape == Escape::Backslash => {
                let hashes = run(&rest[1..], b'#', self.hashes);
                match rest.get(1 + hashes) {
                    _ if hashes < self.hashes => Step::Text(1),
                    Some(b'(') if expression == Some(Expression::Paren) => {
                        Step::Expression(hashes + 2)
                    }
                    Some(b'\n') | None => Step::Text(1),
                    Some(_) => Step::Text(hashes + 2),
                }
            }
            (b'$', Some(Expression::Dollar(count))) => {
                let dollars = run(rest, b'$', usize::MAX);
                match rest.get(dollars) {
                    Some(b'{') if dollars >= count => Step::Expression(dollars + 1),
                    _ => Step::Text(dollars),
                }
            }
            (b'$', Some(Expression::OddDollars)) => {
                let dollars = run(rest, b'$', usize::MAX);
                match rest.get(dollars) {
                    Some(b'{') if dollars % 2 == 1 => Step::Expression(dollars + 1),
                    _ => Step::Text(dollars),
                }
            }
            (b'{', Some(Expression::Brace)) => match rest.get(1) {
                Some(b'{') => Step::Text(2),
                _ => Step::Expression(1),
            },
            (b'{', Some(Expression::Braces(count))) => {
                let braces = run(rest, b'{', usize::MAX);
                match braces >= count {
                    true => Step::Expression(braces),
                    false => Step::Text(braces),
                }
            }
            _ => Step::Text(1),
        }
    }

    /// The step at a quote of the kind that closes the string.
    fn quote_step(&self, rest: &[u8]) -> Step {
        if self.escape == Escape::Doubled && rest.get(1) == Some(&self.quote) {
            return Step::Text(2);
        }
        let found = run(rest, self.quote, self.quotes);
        if found < self.quotes {
            Step::Text(found)
        } else if self.takes_all_quotes {
            Step::Close(run(rest, self.quote, usize::MAX))
        } else if run(&rest[found..], b'#', self.hashes) == self.hashes {
            Step::Close(found + self.hashes)
        } else {
            Step::Text(1)
        }
    }
}

/// How many of `byte` stand in a row from the start of `text`, `most` at most.
fn run(text: &[u8], byte: u8, most: usize) -> usize {
    text.iter().take(most).take_while(|&&b| b == byte).count()
}

/// How many of `byte` stand in a row at the end of `text`.
fn run_back(text: &[u8], byte: u8) -> usize {
    text.iter().rev().take_while(|&&b| b == byte).count()
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// Whether `before` ends with one of the string prefixes, and not with a
/// longer word.
fn has_prefix(before: &[u8], prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| {
        before
            .strip_suffix(prefix.as_bytes())
            .is_some_and(|rest| !rest.last().is_some_and(|&b| is_word(b)))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Go,
    Rust,
    Java,
    CSharp,
    Cpp,
    Kotlin,
    Swift,
    Scala,
    Groovy,
    Dart,
}

impl Language {
    /// `None` for a format without strings to look for.
    fn of(format: &str) -> Option<Self> {
        Some(match format {
            "go" => Self::Go,
            "rust" => Self::Rust,
            "java" => Self::Java,
            "csharp" => Self::CSharp,
            "cpp" | "cpp-header" | "c-header" => Self::Cpp,
            "kotlin" => Self::Kotlin,
            "swift" => Self::Swift,
            "scala" => Self::Scala,
            "groovy" => Self::Groovy,
            "dart" => Self::Dart,
            _ => return None,
        })
    }

    /// Whether a `/*` in a block comment needs a `*/` of its own.
    fn nests_comments(self) -> bool {
        matches!(
            self,
            Self::Rust | Self::Kotlin | Self::Swift | Self::Scala | Self::Dart
        )
    }

    /// Whether `'` opens a string and not a character.
    fn has_single_quoted_strings(self) -> bool {
        matches!(self, Self::Groovy | Self::Dart)
    }

    /// The brackets around an expression in a string.
    fn brackets(self) -> (u8, u8) {
        match self {
            Self::Swift => (b'(', b')'),
            _ => (b'{', b'}'),
        }
    }

    /// The string that the quote at the start of `rest` opens behind `before`,
    /// and the length of its opening from there on.
    fn opens<'a>(self, before: &[u8], rest: &'a str) -> (Text<'a>, usize) {
        let bytes = rest.as_bytes();
        let quote = bytes[0];
        let plain = plain(quote);
        let triple = run(bytes, quote, 3) == 3;
        // A string over several lines, between three quotes if it has them.
        let quotes = if triple { 3 } else { 1 };
        let long = Text {
            quotes,
            one_line: !triple,
            ..plain
        };
        let raw = Text {
            escape: Escape::None,
            one_line: false,
            ..plain
        };
        let text = match self {
            Self::Go if quote == b'`' => raw,
            Self::Go => plain,
            Self::Java => long,
            Self::Rust => {
                let hashes = run_back(before, b'#');
                match has_prefix(&before[..before.len() - hashes], &["r", "br", "cr"]) {
                    true => Text { hashes, ..raw },
                    false => Text {
                        one_line: false,
                        ..plain
                    },
                }
            }
            Self::Cpp if has_prefix(before, &["R", "LR", "uR", "UR", "u8R"]) => {
                // The standard allows 16 characters.
                let len = bytes[1..].iter().take(17).position(|&b| b == b'(');
                let Some(delimiter) = len.and_then(|len| rest.get(1..1 + len)) else {
                    return (plain, 1);
                };
                let text = Text {
                    delimiter: Some(delimiter),
                    ..raw
                };
                return (text, delimiter.len() + 2);
            }
            Self::Cpp => plain,
            Self::CSharp => return csharp_string(before, bytes),
            Self::Kotlin => Text {
                takes_all_quotes: triple,
                escape: if triple { Escape::None } else { plain.escape },
                expression: Some(Expression::Dollar(run_back(before, b'$').max(1))),
                ..long
            },
            Self::Scala => Text {
                takes_all_quotes: triple,
                escape: if triple { Escape::None } else { plain.escape },
                // Only `s"..."` and the like hold expressions.
                expression: before
                    .last()
                    .is_some_and(|&b| is_word(b))
                    .then_some(Expression::OddDollars),
                ..long
            },
            Self::Swift => {
                let hashes = run_back(before, b'#');
                // The text starts on the next line. `#"""#` is a quote.
                let block = triple
                    && rest[3..]
                        .trim_start_matches([' ', '\t', '\r'])
                        .starts_with('\n');
                Text {
                    quotes: if block { 3 } else { 1 },
                    one_line: !block,
                    hashes,
                    expression: Some(Expression::Paren),
                    ..plain
                }
            }
            Self::Groovy => Text {
                expression: (quote == b'"').then_some(Expression::Dollar(1)),
                ..long
            },
            Self::Dart => match has_prefix(before, &["r"]) {
                true => Text {
                    escape: Escape::None,
                    ..long
                },
                false => Text {
                    expression: Some(Expression::Dollar(1)),
                    ..long
                },
            },
        };
        (text, text.quotes)
    }
}

/// [`Language::opens`] for a `"` of C#: `"..."`, `@"..."` or `"""..."""`, each
/// with expressions behind a `$`.
fn csharp_string(before: &[u8], rest: &[u8]) -> (Text<'static>, usize) {
    let dollars = run_back(before.strip_suffix(b"@").unwrap_or(before), b'$');
    let verbatim = before.ends_with(b"@") || before[..before.len() - dollars].ends_with(b"@");
    let expression = (dollars > 0).then_some(Expression::Brace);
    let quotes = run(rest, b'"', usize::MAX);
    let text = if verbatim {
        Text {
            escape: Escape::Doubled,
            expression,
            one_line: false,
            ..plain(b'"')
        }
    } else if quotes >= 3 {
        Text {
            quotes,
            escape: Escape::None,
            expression: expression.map(|_| Expression::Braces(dollars)),
            one_line: false,
            ..plain(b'"')
        }
    } else {
        Text {
            expression,
            ..plain(b'"')
        }
    };
    (text, text.quotes)
}

/// What the scan is in, from the outside in.
enum Open<'a> {
    /// A string, with where its quote stands and whether it is one to report.
    String(Text<'a>, usize, bool),
    /// An expression in the string before it, with the number of brackets
    /// open in it.
    Expression(usize),
}

/// The byte ranges of the strings of `source` in which no comment starts, in
/// order.
///
/// A string that never closes, as in a file being edited, is none, and what
/// follows it is read one line at a time.
pub(crate) fn long_strings(source: &str, format: &str) -> Vec<Range<usize>> {
    if matches!(format, "css" | "less" | "scss") {
        return unquoted_urls(source, format != "css");
    }
    let mut found = Vec::new();
    let Some(language) = Language::of(format) else {
        return found;
    };
    let is_c = language == Language::Cpp;
    let is_csharp = language == Language::CSharp;
    let (opening_bracket, closing_bracket) = language.brackets();
    let text = source.as_bytes();
    let mut open: Vec<Open> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if let Some(Open::String(string, start, is_long)) = open.last_mut() {
            match string.step(rest) {
                Step::Text(len) => at += len,
                Step::Expression(len) => {
                    at += len;
                    *is_long = true;
                    open.push(Open::Expression(0));
                }
                Step::Close(len) => {
                    at += len;
                    let string = *start..at;
                    let is_long = *is_long;
                    open.pop();
                    if is_long && open.is_empty() {
                        found.push(string);
                    }
                }
                Step::Cut => {
                    open.pop();
                }
            }
            continue;
        }
        if let Some(Open::Expression(brackets)) = open.last_mut() {
            if is_csharp && *brackets == 0 && rest[0] == b':' {
                at += format_len(rest);
                continue;
            }
            // In C#, a `:` between other brackets starts no format.
            if rest[0] == opening_bracket || is_csharp && matches!(rest[0], b'(' | b'[') {
                *brackets += 1;
            } else if is_csharp && matches!(rest[0], b')' | b']') {
                *brackets = brackets.saturating_sub(1);
            } else if rest[0] == closing_bracket {
                match brackets.checked_sub(1) {
                    Some(left) => *brackets = left,
                    None => {
                        open.pop();
                    }
                }
            }
        }
        let len = match rest[0] {
            b'/' if rest.starts_with(b"//") => line_comment_len(rest, is_c),
            b'/' if rest.starts_with(b"/*") => comment_len(rest, language.nests_comments()),
            // A character may hold more than one, as `'R"('`.
            b'\'' if is_c => Some(line_string_len(rest)),
            b'0'..=b'9' if is_c && has_prefix(&text[..at], &[""]) => Some(number_len(rest)),
            b'\'' if language == Language::Swift => Some(1),
            b'\'' if !language.has_single_quoted_strings() => Some(char_len(&source[at..])),
            b'`' if language != Language::Go => Some(quoted_name_len(rest)),
            b'"' | b'\'' | b'`' => {
                let (string, len) = language.opens(&text[..at], &source[at..]);
                open.push(Open::String(string, at, string.is_long()));
                Some(len)
            }
            _ => Some(1),
        };
        let Some(len) = len else { break };
        at += len;
    }
    found
}

/// The byte ranges of the addresses in the `url(...)` of a style sheet that
/// have no quotes. One that does not close on its line is none.
fn unquoted_urls(source: &str, has_line_comments: bool) -> Vec<Range<usize>> {
    let text = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let len = match rest[0] {
            b'/' if rest.starts_with(b"/*") => comment_len(rest, false),
            b'/' if has_line_comments && rest.starts_with(b"//") => line_comment_len(rest, false),
            b'"' | b'\'' => Some(line_string_len(rest)),
            b'(' if is_url(&text[..at]) => {
                let len = rest
                    .iter()
                    .position(|b| matches!(b, b')' | b'"' | b'\'' | b'\n'));
                let len = len.unwrap_or(rest.len());
                if rest.get(len) == Some(&b')') {
                    found.push(at..at + len);
                }
                Some(len)
            }
            _ => Some(1),
        };
        let Some(len) = len else { break };
        at += len;
    }
    found
}

/// Whether `before` ends with the word `url`, in any case.
fn is_url(before: &[u8]) -> bool {
    before
        .split_last_chunk::<3>()
        .is_some_and(|(before, word)| {
            word.eq_ignore_ascii_case(b"url")
                && !before.last().is_some_and(|&b| is_word(b) || b == b'-')
        })
}

/// The length of the format at the start of `text`, as `:yyyy//MM` in
/// `$"{date:yyyy//MM}"` of C#. No comment starts in it, and a quote behind a
/// backslash belongs to it, as in `$"{time:hh\"h\"}"`.
fn format_len(text: &[u8]) -> usize {
    (1..text.len())
        .find(|&at| match text[at] {
            b'"' => text[at - 1] != b'\\',
            byte => matches!(byte, b'}' | b'\n'),
        })
        .unwrap_or(text.len())
}

/// The length of the name between backticks at the start of `text`, as in
/// ``fun `it's a "test"`()`` of Kotlin; 1 if the line has no second backtick.
fn quoted_name_len(text: &[u8]) -> usize {
    let mut line = text[1..].iter().take_while(|&&b| b != b'\n');
    line.position(|&b| b == b'`').map_or(1, |at| at + 2)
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
        ("kotlin", "\"\"\"\nsrc/*.kt \\ \"\" https://a.b\n\"\"\""),
        ("kotlin", r#""""say "src/*"""""#),
        ("kotlin", r#"$$"""{"id": "$${f("/*")}", "a": "${"}""""#),
        ("swift", "\"\"\"\n src/*.swift \\\"\"\" \"a\"\n \"\"\""),
        ("swift", r##"#"C:\"#"##),
        ("scala", "\"\"\"\nsrc/*.scala ${ \\ https://a.b\n\"\"\""),
        ("groovy", "\"\"\"\n**/*.xml \\\"\"\" https://a.b\n\"\"\""),
        ("groovy", "'''\n**/*.xml ${ it's \\''' \n'''"),
        ("dart", "\"\"\"\nlib/*.dart \\\"\"\"\n\"\"\""),
        ("dart", "'''\nlib/*.dart it's \\${\n'''"),
        ("dart", r"r'C:\'"),
        ("dart", "r\"\"\"\nlib/* ${ \\\"\"\""),
    ];

    /// The same with an expression in it, which may hold strings again.
    const WITH_EXPRESSIONS: &[(&str, &str)] = &[
        ("csharp", "$@\"a\n{b}@\""),
        ("csharp", "@$\"{a} {f(\"\")}\n\"\"@\""),
        ("csharp", "$@\"a {f(\"/*\")}\n \"\"{c}\"\"\""),
        ("csharp", "$\"\"\"\n{a} src/*\n\"\"\""),
        ("csharp", "$$\"\"\"\"\n{ {{a}} \"\"\" /*\n\"\"\"\""),
        ("csharp", "$@\"if ({a}) {{\n\""),
        ("csharp", r#"$@"{f(", ", a)}""#),
        ("csharp", r#"$@"{f('{')}""#),
        ("csharp", r#"$"{f(@"""", "b")}""#),
        ("csharp", r#"$"{f(@"a ""b""")}""#),
        ("csharp", r#"$"{"""a"""}""#),
        ("csharp", r#"$"{f(@"x""")}/*""#),
        ("csharp", r#"$@"{a:yyyy//MM}/*""#),
        ("csharp", r#"$"{a:hh\"h\"}/*""#),
        ("csharp", r#"$"{(a ? b : "}")} {c["}"]:x/*}""#),
        (
            "kotlin",
            "\"\"\"\n${a.map { \"${it[\"b\"]}/*\" }} $c {\n\"\"\"",
        ),
        ("kotlin", r#""${f("a", '"', '}')}/*""#),
        ("kotlin", r#""${f(/* } */ 1)}""#),
        ("swift", r#""\(f("a", (1)))/*""#),
        ("swift", "\"\"\"\n\\(a.map { \"\\($0)/*\" }) (\n\"\"\""),
        ("swift", r###"##"\(a "# \##(f("c"))/*"##"###),
        ("scala", "s\"\"\"\n${f(\"\"\"a\"\"\")} $b /*\n\"\"\""),
        ("scala", r#"f"${a("b")}%s/*""#),
        ("scala", r#"s"$$${a("}")} $${/*""#),
        ("groovy", "\"\"\"\n${a.collect { \"${it}/*\" }}\n\"\"\""),
        ("groovy", r#""${a['b']}/${f("*")}/*""#),
        ("dart", "'''\n${a['b'] ?? '''/*'''} $c {\n'''"),
        ("dart", "'${a['b']}/*'"),
    ];

    #[test]
    fn no_comment_starts_in_a_long_string() {
        for &(format, string) in STRINGS.iter().chain(WITH_EXPRESSIONS) {
            for string in [string.to_string(), string.replace('\n', "\r\n")] {
                let source = format!("f({string}); /* one */ g('\"'); // two\nend");
                let expected = ("/* one */// two".to_string(), "end".to_string());
                assert_eq!(comments(&source, format), expected, "{format}: {source}");
            }
        }
    }

    #[test]
    fn a_long_string_after_another_is_found() {
        for &(format, string) in STRINGS.iter().chain(WITH_EXPRESSIONS) {
            let quote = string.find(['"', '\'', '`']).unwrap();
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
    fn an_address_without_quotes_is_a_string() {
        for format in ["css", "less", "scss"] {
            for (source, urls) in [
                (
                    "a { b: url(https://a.b/*.png), URL( //c ) }",
                    vec!["(https://a.b/*.png", "( //c "],
                ),
                ("/* url(//a) */ b: url(//c)", vec!["(//c"]),
                // No address, or one that the tokenizer reads by itself.
                (r#"b: url("//a"), "url(//b)", my-url(//c)"#, vec![]),
                ("b: url(//a\n)", vec![]),
                ("b: url(//a", vec![]),
            ] {
                assert_eq!(found(source, format), urls, "{format}: {source}");
            }
        }
        // Only CSS has no line comments.
        assert_eq!(found("// it's url(//a)\nb: url(//c)", "scss"), ["(//c"]);
        assert_eq!(found("//a url(//b)", "css"), ["(//b"]);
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

    #[test]
    fn a_string_on_one_line_is_left_to_the_tokenizer() {
        for (format, source) in [
            ("csharp", r#"f("a \" {", "", '"')"#),
            ("kotlin", r#"f("a $b \${", "", '"')"#),
            // A name between backticks holds no string, as in tests.
            ("kotlin", "fun `it's \"\"\"`() {}\nfun `it's /*`() {}"),
            ("swift", "f(\"a \\\\(b)\", \"\")\nlet `default` = 1"),
            ("scala", r#"f("${", 'a, '"')"#),
            ("scala", "f(s\"$${\") // a \"}\""),
            ("groovy", r#"f('${', "\${", "it's") =~ /it's/"#),
            ("dart", r#"f('\${', "$b it's", '"')"#),
        ] {
            assert_eq!(found(source, format), [""; 0], "{format}: {source}");
        }
        // One that is still being typed does not reach the next line.
        assert_eq!(
            found("val a = \"b\nval c = \"\"\"d\"\"\"", "kotlin"),
            ["\"\"\"d\"\"\""]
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
            ("csharp", "a = $@\"{b\" // c\n; // c\nd"),
            ("kotlin", "a = \"\"\"${b\"\"\"\n c // c\nd"),
            ("swift", "a = \"\\(b\"; // c\nd"),
            ("scala", "a = s\"${b\"; // c\nd"),
            ("groovy", "a = '''b\" // c\nd"),
            ("dart", "a = '${b'; // c\nd"),
        ] {
            assert_eq!(found(source, format), [""; 0], "{format}: {source}");
            let last = comments(source, format).1;
            assert_eq!(last, "d", "{format}: {source}");
        }
        for text in [
            "\"", "\"\\", "\"\"\"", "r#\"", "@\"", "R\"", "R\"(", "'", "'\\", "`", "#\"é", "\"${",
            "$\"{", "\"\\(", "\"$",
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
                "\"${".repeat(25_000),
                "$\"{".repeat(25_000),
                "\"\\(".repeat(25_000),
                format!("s\"{}", "$".repeat(50_000)),
            ] {
                long_strings(&source, format);
            }
        }
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    }
}
