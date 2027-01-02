//! Which strings a language has, and how each opens.

use super::lexemes::{has_prefix, is_word, run, run_back};
use super::text::{Escape, Expression, Text, plain};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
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
    Hcl,
}

impl Language {
    /// `None` for a format without strings to look for.
    pub(super) fn of(format: &str) -> Option<Self> {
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
            "hcl" => Self::Hcl,
            _ => return None,
        })
    }

    /// Whether a `/*` in a block comment needs a `*/` of its own.
    pub(super) fn nests_comments(self) -> bool {
        matches!(
            self,
            Self::Rust | Self::Kotlin | Self::Swift | Self::Scala | Self::Dart
        )
    }

    /// Whether `'` opens a string and not a character.
    pub(super) fn has_single_quoted_strings(self) -> bool {
        matches!(self, Self::Groovy | Self::Dart)
    }

    /// The brackets around an expression in a string.
    pub(super) fn brackets(self) -> (u8, u8) {
        match self {
            Self::Swift => (b'(', b')'),
            _ => (b'{', b'}'),
        }
    }

    /// The string that the quote at the start of `rest` opens behind `before`,
    /// and the length of its opening from there on.
    pub(super) fn opens<'a>(self, before: &[u8], rest: &'a str) -> (Text<'a>, usize) {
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
            Self::Hcl => Text {
                expression: Some(Expression::Dollar(1)),
                ..plain
            },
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
