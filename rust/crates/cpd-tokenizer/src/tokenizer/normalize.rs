//! The placeholders that names and literals hash as under `--ignore-identifiers`
//! and `--ignore-literals`.

use cpd_core::models::TokenKind;

use super::{NameRules, TokenizeOptions, is_common_keyword};

/// The placeholder every identifier hashes as under `--ignore-identifiers`.
pub(super) const RENAMED_IDENTIFIER: &str = "$id";

/// Placeholder that replaces `value` under the active normalization options,
/// or `None` when the token hashes as-is (issue #998).
#[inline]
pub(super) fn normalized_value(
    kind: &TokenKind,
    value: &str,
    options: &TokenizeOptions,
    rules: NameRules,
) -> Option<&'static str> {
    match kind {
        TokenKind::Identifier if options.ignore_identifiers => {
            if !rules.own_keywords && is_common_keyword(value) {
                None
            } else {
                Some(RENAMED_IDENTIFIER)
            }
        }
        TokenKind::Literal if options.ignore_literals => literal_placeholder(value),
        _ => None,
    }
}

/// `$str` for quoted literals (with an optional short alphabetic prefix such
/// as Python's `r"..."` or C#'s `@"..."`), `$num` for numbers and the hex
/// colors of style sheets (`#fee3c909`), `None` for anything else (`true`,
/// `null`, regex literals) which keeps its own hash.
fn literal_placeholder(value: &str) -> Option<&'static str> {
    let bytes = value.as_bytes();
    let first = *bytes.first()?;
    if matches!(first, b'"' | b'\'' | b'`') {
        return Some("$str");
    }
    if first.is_ascii_digit() || is_hex_color(value) {
        return Some("$num");
    }
    if first == b'.' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
        return Some("$num");
    }
    if first.is_ascii_alphabetic() || first == b'@' {
        // Raw strings such as Blood's `r###"..."###` take any number of `#`.
        let hashes = bytes[1..].iter().take_while(|&&b| b == b'#').count();
        let quoted = bytes
            .iter()
            .take(4.max(hashes + 2))
            .any(|b| matches!(b, b'"' | b'\'' | b'`'));
        if quoted {
            return Some("$str");
        }
    }
    None
}

/// `#` and 3, 4, 6 or 8 hex digits, as the style sheet tokenizer reads a
/// color. Other literals that start with `#` keep their value.
fn is_hex_color(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::Mode;
    use crate::tokenizer::testing::{det, hashes};

    #[test]
    fn ignore_identifiers_matches_renamed_code_and_keeps_keywords() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let a = det("function a(x) { return x + 1; }", "javascript", &opts);
        let b = det("function b(y) { return y + 1; }", "javascript", &opts);
        assert_eq!(
            hashes(&a),
            hashes(&b),
            "renamed identifiers must hash alike"
        );
        // raw hashes still differ where the names differ
        assert_ne!(
            a.iter().map(|t| t.raw_hash).collect::<Vec<_>>(),
            b.iter().map(|t| t.raw_hash).collect::<Vec<_>>()
        );
        // keywords are not folded: `return` vs `throw` must stay distinct
        let c = det("function a(x) { throw x + 1; }", "javascript", &opts);
        assert_ne!(hashes(&a), hashes(&c));
    }

    #[test]
    fn ignore_identifiers_renames_rust_lifetimes_but_keeps_static() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let hashes_of = |code| hashes(&det(code, "rust", &opts));
        assert_eq!(hashes_of("x: &'a str"), hashes_of("y: &'b str"));
        assert_ne!(hashes_of("x: &'a str"), hashes_of("x: &'static str"));
    }

    #[test]
    fn ignore_identifiers_keeps_common_keywords_in_generic_languages() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let a = det("if x:\n    return y\n", "python", &opts);
        let b = det("if p:\n    return q\n", "python", &opts);
        let c = det("while x:\n    return y\n", "python", &opts);
        assert_eq!(hashes(&a), hashes(&b));
        assert_ne!(
            hashes(&a),
            hashes(&c),
            "`if` and `while` are keywords, not identifiers"
        );
        assert!(is_common_keyword("return"));
        assert!(!is_common_keyword("total"));
    }

    #[test]
    fn ignore_literals_folds_strings_and_numbers_separately() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_literals = true;
        let a = det("const a = 10; const b = 'x';", "javascript", &opts);
        let b = det("const a = 25; const b = \"yy\";", "javascript", &opts);
        assert_eq!(hashes(&a), hashes(&b));
        let c = det("const a = 'ten'; const b = 'x';", "javascript", &opts);
        assert_ne!(hashes(&a), hashes(&c), "a string is not a number");
        // A leading-dot number, a prefixed string and a keyword literal.
        let d = det("const a = .5; const b = 'x';", "javascript", &opts);
        assert_eq!(hashes(&a), hashes(&d), ".5 is a number too");
        let raw_a = det("p = r'one'\n", "python", &opts);
        let raw_b = det("p = r\"two\"\n", "python", &opts);
        assert_eq!(hashes(&raw_a), hashes(&raw_b), "a prefixed string folds");
        let t = det("const a = true;", "javascript", &opts);
        let f = det("const a = false;", "javascript", &opts);
        assert_ne!(hashes(&t), hashes(&f), "true and false are not folded");
    }

    #[test]
    fn hex_colors_are_numbers_not_names() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let a = det("a { color: #fee3c909; }", "css", &opts);
        let b = det("a { color: #e9eaf71a; }", "css", &opts);
        assert_ne!(hashes(&a), hashes(&b), "a color is not renamed");
        opts.ignore_literals = true;
        let a = det("a { color: #fee3c909; }", "css", &opts);
        let b = det("a { color: #e9eaf71a; }", "css", &opts);
        assert_eq!(hashes(&a), hashes(&b), "colors fold like numbers");
        assert_eq!(literal_placeholder("#t"), None, "only a color is a number");
        assert_eq!(literal_placeholder("#\"re\""), None);
    }
}
