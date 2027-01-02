//! The texts of a PHP file in which no comment starts: strings over several
//! lines, heredocs, and the HTML around the code.

use std::ops::Range;

use super::lexemes::{comment_len, heredoc_len, heredoc_name};

/// The byte ranges of these texts. One that never closes is none, and ends the
/// scan like any other string.
pub(super) fn texts(source: &str) -> Vec<Range<usize>> {
    let text = source.as_bytes();
    let mut found = Vec::new();
    // A source without a tag, as a code block in Markdown, is all code.
    let mut at = match html_len(text) {
        Some(len) => {
            found.push(0..len);
            len
        }
        None => 0,
    };
    while at < text.len() {
        let rest = &text[at..];
        let (len, is_text) = match rest[0] {
            b'?' if rest.starts_with(b"?>") => (Some(html_len(rest).unwrap_or(rest.len())), true),
            b'#' if rest.starts_with(b"#[") => (Some(2), false),
            b'#' => (Some(line_comment_len(rest)), false),
            b'/' if rest.starts_with(b"//") => (Some(line_comment_len(rest)), false),
            b'/' if rest.starts_with(b"/*") => (comment_len(rest, false), false),
            b'<' if let Some(name) = heredoc_name(rest, "<<<") => {
                (heredoc_len(rest, name, false), true)
            }
            b'"' | b'\'' | b'`' => {
                let len = string_len(rest);
                // The tokenizer reads a quoted string on one line by itself.
                let is_text =
                    rest[0] == b'`' || len.is_some_and(|len| rest[..len].contains(&b'\n'));
                (len, is_text)
            }
            _ => (Some(1), false),
        };
        let Some(len) = len else { break };
        if is_text {
            found.push(at..at + len);
        }
        at += len;
    }
    found
}

/// The length of the HTML at the start of `text`, with the tag that opens the
/// code behind it. `None` without such a tag. `<?xml` opens no code.
fn html_len(text: &[u8]) -> Option<usize> {
    let tags = text.windows(2).enumerate().filter(|(_, tag)| tag == b"<?");
    tags.map(|(at, _)| at + 2).find_map(|at| {
        let rest = &text[at..];
        match rest.first() {
            Some(b'=') => Some(at + 1),
            Some(byte) if byte.is_ascii_whitespace() => Some(at),
            _ => rest
                .get(..3)
                .is_some_and(|word| word.eq_ignore_ascii_case(b"php"))
                .then_some(at + 3),
        }
    })
}

/// The length of the line comment at the start of `text`. The code ends at a
/// `?>` in it.
fn line_comment_len(text: &[u8]) -> usize {
    (1..text.len())
        .find(|&at| text[at] == b'\n' || text[at..].starts_with(b"?>"))
        .unwrap_or(text.len())
}

/// The length of the string at the start of `text`, `None` when it never ends.
fn string_len(text: &[u8]) -> Option<usize> {
    let mut at = 1;
    loop {
        match *text.get(at)? {
            b'\\' => at += 2,
            byte if byte == text[0] => return Some(at + 1),
            _ => at += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::generic::testing::{comment_lines, found};

    #[test]
    fn a_string_over_several_lines_is_a_text() {
        for text in [
            "'\nsrc/*.php it\\'s \"a\" #b\n'",
            "\"\nsrc/*.php \\\" 'a' https://a.b\n\"",
            "`ls src/*`",
            "<<<EOT\nsrc/*.php it's {$a[\"b\"]}\nEOTs\nEOT",
            "<<< \"EOT\"\nsrc/* #a\n  EOT",
            "<<<'EOT'\nhttps://a.b/*\n\tEOT",
        ] {
            for text in [text.to_string(), text.replace('\n', "\r\n")] {
                let source = format!("f({text}, 'a', \"/*\"); # c\n/* d */ g({text});");
                assert_eq!(found(&source, "php"), [text.as_str(); 2], "{source}");
            }
        }
    }

    #[test]
    fn the_html_around_the_code_is_a_text() {
        assert_eq!(
            found(
                "<?xml src/*?>\n<?php f(); // it's ?> src/* <?= $a ?>\nhttps://a.b",
                "php"
            ),
            ["<?xml src/*?>\n<?php", "?> src/* <?=", "?>\nhttps://a.b"]
        );
        assert_eq!(found("a\n<? f() ?>", "php"), ["a\n<?", "?>"]);
    }

    #[test]
    fn a_comment_starts_with_a_hash_or_two_slashes() {
        let source = "<p>#a\nhttps://a.b</p>\n<?php\n# src/*\n// src/*\n#[A] /* b */\nf(1); # c\n";
        assert_eq!(comment_lines(source, "php"), [4, 5, 6, 7]);
    }

    #[test]
    fn a_text_that_never_closes_changes_nothing() {
        for source in [
            "f('a // b\nc",
            "f(<<<EOT\n# b\nc",
            "f(`a # b\nc",
            "/* a\n'\n'",
            "f(1 <<< 2)",
            "<<<",
            "<<<'EOT\nEOT",
            "#",
            "'\\",
        ] {
            assert_eq!(found(source, "php"), [""; 0], "{source}");
        }
    }
}
