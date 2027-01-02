//! What the text of a string is made of.

use super::lexemes::run;

/// How a string goes on behind its opening.
#[derive(Debug, Clone, Copy)]
pub(super) struct Text<'a> {
    pub(super) quote: u8,
    /// How many quotes in a row close it, and how many `#` stand behind them.
    pub(super) quotes: usize,
    pub(super) hashes: usize,
    /// Whether further quotes behind the closing ones belong to the string.
    pub(super) takes_all_quotes: bool,
    pub(super) escape: Escape,
    pub(super) expression: Option<Expression>,
    /// Whether it ends with its line at the latest.
    pub(super) one_line: bool,
    /// In `R"x(...)x"` of C++, the `x`.
    pub(super) delimiter: Option<&'a str>,
}

/// What a backslash or a doubled quote means in a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Escape {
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
pub(super) enum Expression {
    /// `${`, or more `$` in Kotlin, as many as stand before the string.
    Dollar(usize),
    /// `${` or `%{` in HCL, where `$${` and `%%{` are text.
    Template,
    /// `${` in Scala, where `$$` is a dollar in the text.
    OddDollars,
    /// `\(`, in Swift with the `#` of the opening between the two.
    Paren,
    /// A `{` that is not doubled.
    Brace,
    /// At least this many `{` in a row, as in `$$"""{{a}}"""` of C#.
    Braces(usize),
}

/// A string on one line in which a backslash escapes.
pub(super) const fn plain(quote: u8) -> Text<'static> {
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
pub(super) enum Step {
    /// This many bytes of text.
    Text(usize),
    /// An opening of an expression, this long.
    Expression(usize),
    /// The closing of the string, this long.
    Close(usize),
    /// The end of the line, in a string that cannot go on behind it.
    Cut,
}

/// The step at the start of `rest` in a template of HCL, which is not empty.
pub(super) fn template_step(rest: &[u8]) -> Step {
    if !matches!(rest[0], b'$' | b'%') {
        return Step::Text(1);
    }
    let marks = run(rest, rest[0], usize::MAX);
    match rest.get(marks) {
        Some(b'{') if marks == 1 => Step::Expression(2),
        _ => Step::Text(marks),
    }
}

impl Text<'_> {
    /// Whether the generic tokenizer needs to know the string even if it holds
    /// no expression. It reads a string of one line correctly by itself, if a
    /// backslash escapes the quote in it.
    pub(super) fn is_long(&self) -> bool {
        !self.one_line || self.hashes > 0 || self.escape != Escape::Backslash
    }

    /// The step at the start of `rest`, which is not empty.
    pub(super) fn step(&self, rest: &[u8]) -> Step {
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
            (b'$' | b'%', Some(Expression::Template)) => template_step(rest),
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
