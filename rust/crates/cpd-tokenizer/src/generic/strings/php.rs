//! The texts of a PHP file in which no comment starts: strings over several
//! lines, heredocs, and the HTML around the code.

use std::ops::Range;

use super::lexemes::{comment_len, heredoc_len, heredoc_name, line_string_len};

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
            b'<' if let Some(name) = heredoc_name(rest, "<<<") => (heredoc_len(rest, name), true),
            b'"' | b'\'' | b'`' => {
                let len = string_len(rest);
                // The tokenizer reads a quoted string by itself if it ends on its
                // line, and at the first quote of its kind.
                let is_text = rest[0] == b'`' || len != Some(line_string_len(rest));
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
/// code behind it: `<?php`, `<?=` or a `<?` alone, as in `<?echo`. `None`
/// without such a tag. `<?xml` opens no code.
fn html_len(text: &[u8]) -> Option<usize> {
    let tags = text.windows(2).enumerate().filter(|(_, tag)| tag == b"<?");
    tags.map(|(at, _)| at + 2).find_map(|at| {
        let rest = &text[at..];
        let word = rest.get(..3).unwrap_or_default().to_ascii_lowercase();
        match &word[..] {
            b"xml" => None,
            b"php" => Some(at + 3),
            _ if rest.starts_with(b"=") => Some(at + 1),
            _ => Some(at),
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
/// An expression in it may hold strings again, as in `"{$a["b"]}"`.
fn string_len(text: &[u8]) -> Option<usize> {
    // The quotes of the strings, and the `{` of the expressions, open at `at`.
    let mut open = vec![text[0]];
    let mut at = 1;
    while let Some(&inner) = open.last() {
        let rest = text.get(at..)?;
        let byte = *rest.first()?;
        at += 1;
        if inner == b'{' {
            match byte {
                b'/' if rest.starts_with(b"/*") => at += comment_len(rest, false)? - 1,
                b'/' if rest.starts_with(b"//") => at += line_comment_len(rest) - 1,
                b'#' if !rest.starts_with(b"#[") => at += line_comment_len(rest) - 1,
                b'{' | b'"' | b'\'' | b'`' => open.push(byte),
                b'}' => _ = open.pop(),
                _ => {}
            }
        } else if byte == b'\\' {
            at += 1;
        } else if byte == inner {
            open.pop();
        } else if inner != b'\'' && (rest.starts_with(b"{$") || rest.starts_with(b"${")) {
            open.push(b'{');
            at += 1;
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use crate::generic::testing::{comment_lines, found};
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    #[test]
    fn a_string_over_several_lines_is_a_text() {
        for text in [
            "'\nsrc/*.php it\\'s \"a\" #b\n'",
            "\"\nsrc/*.php \\\" 'a' https://a.b\n\"",
            "`ls src/*`",
            "<<<EOT\nsrc/*.php it's {$a[\"b\"]}\nEOTs\nEOT",
            "<<< \"EOT\"\nsrc/* #a\n  EOT",
            "<<<'EOT'\nhttps://a.b/*\n\tEOT",
            "\"{$a[\"#\"]}\"",
            "\"\\\" ${a[\"/*\"]} {$f(function () { return \"}{$b[\"#\"]}\"; })}\"",
            "\"{$a['}']} {$b[\"//\"]} {\"",
            "\"{$a[/* ' */ // \"\n # }\n 0]}\n# b\"",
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
        assert_eq!(found("#a\n<?echo 1; ?> #b", "php"), ["#a\n<?", "?> #b"]);
    }

    #[test]
    fn a_comment_starts_with_a_hash_or_two_slashes() {
        let source = "<p>#a\nhttps://a.b</p>\n<?php\n# src/*\n// src/*\n#[A] /* b */\nf(1); # c\n";
        assert_eq!(comment_lines(source, "php"), [4, 5, 6, 7]);
    }

    #[test]
    fn a_comment_ends_before_the_tag_that_ends_the_code() {
        let source = "<?php # a ?> <b>#c</b> <?php echo 1; // d ?>\n#e\n<?php // f";
        let comments: Vec<_> = tokenize_generic(source, "php")
            .into_iter()
            .filter(|token| token.kind == TokenKind::Comment)
            .map(|token| token.value)
            .collect();
        assert_eq!(comments, ["# a ", "// d ", "// f"]);
    }

    #[test]
    fn a_string_on_one_line_is_left_to_the_tokenizer() {
        let source = r##"<?php f("a \" # $b {$c['d']}", '{$a["', "{", "$");"##;
        assert_eq!(found(source, "php"), ["<?php"]);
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
            "\"{$a[\"",
            "\"{$a # b\nc\"",
        ] {
            assert_eq!(found(source, "php"), [""; 0], "{source}");
        }
    }
}
