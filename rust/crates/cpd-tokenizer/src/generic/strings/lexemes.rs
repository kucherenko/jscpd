//! The lengths of comments, characters and the like at the start of a text, and
//! what stands at its ends.

/// How many of `byte` stand in a row from the start of `text`, `most` at most.
pub(super) fn run(text: &[u8], byte: u8, most: usize) -> usize {
    text.iter().take(most).take_while(|&&b| b == byte).count()
}

/// How many of `byte` stand in a row at the end of `text`.
pub(super) fn run_back(text: &[u8], byte: u8) -> usize {
    text.iter().rev().take_while(|&&b| b == byte).count()
}

pub(in crate::generic) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// Whether `before` ends with one of the string prefixes, and not with a
/// longer word.
pub(super) fn has_prefix(before: &[u8], prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| {
        before
            .strip_suffix(prefix.as_bytes())
            .is_some_and(|rest| !rest.last().is_some_and(|&b| is_word(b)))
    })
}

/// The length of the line comment at the start of `text`. In C++ it goes on
/// behind a line that ends with a backslash. `None` when it ends the file.
pub(super) fn line_comment_len(text: &[u8], is_c: bool) -> Option<usize> {
    (2..text.len()).find(|&at| {
        let line = text[..at].strip_suffix(b"\r").unwrap_or(&text[..at]);
        text[at] == b'\n' && !(is_c && line.ends_with(b"\\"))
    })
}

/// The length of the block comment at the start of `text`. If they nest, a
/// `/*` in it needs a `*/` of its own. `None` when it never ends.
pub(super) fn comment_len(text: &[u8], nest: bool) -> Option<usize> {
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

/// The name that a heredoc at the start of `text` ends with: `EOT` for
/// `<<-EOT` of HCL or `<<<"EOT"` of PHP. `None` if no heredoc starts there.
pub(super) fn heredoc_name<'a>(text: &'a [u8], opening: &str) -> Option<&'a [u8]> {
    let is_hcl = opening == "<<";
    let rest = text.strip_prefix(opening.as_bytes())?;
    let (quote, rest) = match rest.trim_ascii_start() {
        _ if is_hcl => (None, rest.strip_prefix(b"-").unwrap_or(rest)),
        [quote @ (b'"' | b'\''), rest @ ..] => (Some(quote), rest),
        rest => (None, rest),
    };
    // A name of HCL may hold a `-`, as `MY-DOC`, but not start with one.
    let is_name = |&&b: &&u8| is_word(b) || b == b'-' && is_hcl;
    let (name, rest) = rest.split_at(rest.iter().take_while(is_name).count());
    let rest = match quote {
        Some(quote) => rest.strip_prefix(&[*quote])?,
        None => rest,
    };
    let ends_its_line = rest.starts_with(b"\n") || rest.starts_with(b"\r\n");
    let starts_a_name = |&b: &u8| !b.is_ascii_digit() && b != b'-';
    (ends_its_line && name.first().is_some_and(starts_a_name)).then_some(name)
}

/// The length of the heredoc of PHP at the start of `text`, which ends with a
/// `name` at the start of a line. `None` when it never ends.
pub(super) fn heredoc_len(text: &[u8], name: &[u8]) -> Option<usize> {
    let mut at = text.iter().position(|&b| b == b'\n')? + 1;
    loop {
        let rest = &text[at..];
        let line = rest.split(|&b| b == b'\n').next()?;
        if let Some(behind) = line.trim_ascii_start().strip_prefix(name)
            && !behind.first().is_some_and(|&b| is_word(b))
        {
            return Some(at + line.len() - behind.len());
        }
        at += line.len() + 1;
        if at > text.len() {
            return None;
        }
    }
}

/// The length of the name between backticks at the start of `text`, as in
/// ``fun `it's a "test"`()`` of Kotlin; 1 if the line has no second backtick.
pub(super) fn quoted_name_len(text: &[u8]) -> usize {
    let mut line = text[1..].iter().take_while(|&&b| b != b'\n');
    line.position(|&b| b == b'`').map_or(1, |at| at + 2)
}

/// The length of the number of C++ at the start of `text`. The `'` in `1'000`
/// opens no character.
pub(super) fn number_len(text: &[u8]) -> usize {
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
pub(super) fn char_len(text: &str) -> usize {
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
pub(super) fn line_string_len(text: &[u8]) -> usize {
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

/// The length of the format at the start of `text`, as `:yyyy//MM` in
/// `$"{date:yyyy//MM}"` of C#. No comment starts in it, and a quote behind a
/// backslash belongs to it, as in `$"{time:hh\"h\"}"`.
pub(super) fn format_len(text: &[u8]) -> usize {
    (1..text.len())
        .find(|&at| match text[at] {
            b'"' => text[at - 1] != b'\\',
            byte => matches!(byte, b'}' | b'\n'),
        })
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_ends_at_its_own_closing() {
        assert_eq!(comment_len(b"/* a */ b", false), Some(7));
        assert_eq!(comment_len(b"/* /* */ */", false), Some(8));
        assert_eq!(comment_len(b"/* /* */ */", true), Some(11));
        assert_eq!(comment_len(b"/*/", false), None);
        assert_eq!(line_comment_len(b"// a\nb", false), Some(4));
        assert_eq!(line_comment_len(b"// a\\\nb\nc", false), Some(5));
        assert_eq!(line_comment_len(b"// a\\\r\nb\nc", true), Some(8));
        assert_eq!(line_comment_len(b"// a", false), None);
    }

    #[test]
    fn a_character_is_no_lifetime() {
        for (text, len) in [
            ("'a' b", 3),
            (r"'\'' b", 4),
            (r"'\u{1F600}' b", 11),
            ("'\u{e9}'", 4),
            ("'a, 'b", 1),
            ("'\n'", 1),
            ("'", 1),
        ] {
            assert_eq!(char_len(text), len, "{text:?}");
        }
    }

    #[test]
    fn a_digit_separator_belongs_to_its_number() {
        assert_eq!(number_len(b"1'000'000;"), 9);
        assert_eq!(number_len(b"0x1F.5'"), 6);
        assert_eq!(number_len(b"12"), 2);
    }

    #[test]
    fn a_prefix_is_a_word_of_its_own() {
        assert!(has_prefix(b"let a = br", &["r", "br"]));
        assert!(!has_prefix(b"for", &["r", "br"]));
    }
}
