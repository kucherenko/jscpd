//! Addresses without quotes in style sheets, as in `url(https://a.b/*.png)`.

use std::ops::Range;

use super::lexemes::{comment_len, is_word, line_comment_len, line_string_len};

/// The byte ranges of the addresses in the `url(...)` of a style sheet that
/// have no quotes. One that does not close on its line is none.
pub(super) fn unquoted_urls(source: &str, has_line_comments: bool) -> Vec<Range<usize>> {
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

#[cfg(test)]
mod tests {
    use crate::generic::testing::found;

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
}
