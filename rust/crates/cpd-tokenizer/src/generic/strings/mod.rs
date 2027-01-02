//! The strings that the generic tokenizer cannot tell from code while it reads
//! one line at a time.
//!
//! A Go `...` string, a `"""` text block or a raw `r#"..."#` may go on over
//! several lines, or hold a quote or a backslash that means nothing. Their text
//! is still read as code, only no comment starts in it: a glob such as
//! `src/*.go` would open a block comment that hides the rest of the file.
//!
//! A string may hold expressions, as `"""${...}"""` of Kotlin or `$@"{...}"` of
//! C#, and an expression may hold strings again. These count as a part of the
//! string around them, so a comment in an expression is read as code.
//!
//! A heredoc is such a string too, and so is the HTML around the code of a PHP
//! file (`php`).
//!
//! `language` says which strings a language has, `text` how each goes on. The
//! address in `url(https://a.b/*.png)` of a style sheet is such a string too,
//! without quotes (`urls`).

mod language;
mod lexemes;
mod php;
mod text;
mod urls;

use std::ops::Range;

use language::Language;
pub(super) use lexemes::is_word;
use lexemes::{
    char_len, comment_len, format_len, has_prefix, heredoc_name, line_comment_len, line_string_len,
    number_len, quoted_name_len,
};
use text::{Step, Text, template_step};
use urls::unquoted_urls;

/// The byte ranges of the strings of `source` in which no comment starts, in
/// order.
///
/// A string that never closes, as in a file being edited, is none, and what
/// follows it is read one line at a time.
pub(super) fn long_strings(source: &str, format: &str) -> Vec<Range<usize>> {
    if matches!(format, "css" | "less" | "scss") {
        return unquoted_urls(source, format != "css");
    }
    if format == "php" {
        return php::texts(source);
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
        if let Some(&Open::Heredoc(name, start)) = open.last() {
            // Its name ends it only on a line that holds nothing else.
            if text[at - 1] == b'\n' {
                let line = rest.split(|&b| b == b'\n').next().unwrap_or(rest);
                if line.trim_ascii() == name {
                    at += line.trim_ascii_end().len();
                    open.pop();
                    if open.is_empty() {
                        found.push(start..at);
                    }
                    continue;
                }
            }
            match template_step(rest) {
                Step::Expression(len) => {
                    at += len;
                    open.push(Open::Expression(0));
                }
                Step::Text(len) | Step::Close(len) => at += len,
                Step::Cut => at += 1,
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
            b'#' if language == Language::Hcl => rest.iter().position(|&b| b == b'\n'),
            b'<' if language == Language::Hcl
                && let Some(name) = heredoc_name(rest, "<<") =>
            {
                open.push(Open::Heredoc(name, at));
                rest.iter().position(|&b| b == b'\n').map(|end| end + 1)
            }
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

/// What the scan is in, from the outside in.
enum Open<'a> {
    /// A string, with where its quote stands and whether it is one to report.
    String(Text<'a>, usize, bool),
    /// A heredoc of HCL, with its name and where it starts.
    Heredoc(&'a [u8], usize),
    /// An expression in the string before it, with the number of brackets
    /// open in it.
    Expression(usize),
}

#[cfg(test)]
mod tests {
    use super::long_strings;
    use crate::generic::testing::found;
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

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

    #[test]
    fn a_heredoc_of_hcl_ends_with_its_name_alone_on_a_line() {
        for text in [
            "<<EOF\nrm -rf /tmp/* # \"a\nEOF",
            "<<-EOF\n  cat <<E > a\n  E\n  it's ${f(\"b\")} https://a.b\n  EOF a\n  EOF",
            "<<MY-DOC\n# a\nMY\nMY-DOC",
            "<<A\n${join(\"\", [<<A\n# b\nA\n])}\n# c %{ if a == \"}\" }\n$${\nA",
        ] {
            for text in [text.to_string(), text.replace('\n', "\r\n")] {
                let source = format!("# it's \" <<A\na = {text}\nb = \"<<C\" // <<D\nc = {text}\n");
                assert_eq!(found(&source, "hcl"), [text.as_str(); 2], "{source}");
            }
        }
        for source in [
            "a = <<EOF\nb # c\nd",
            "a = 1 << 2\n",
            "a = <<",
            "#",
            "<<-\n-\n",
            "<<--A\n-A\n",
        ] {
            assert_eq!(found(source, "hcl"), [""; 0], "{source}");
        }
    }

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
        ("hcl", r#""${f("/*", "}")}/*""#),
        ("hcl", r##""%{ if a == "#" }b%{ endif }""##),
        ("hcl", r##""$${ %%{ 100% $ ${f("#")}""##),
        ("hcl", "\"${join(\"#\", [<<A\nb\"\nA\n])}\""),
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
        for format in ["php", "hcl"] {
            for opening in ["<", "<<A", "<<<'A'", "<<A\n", "\"${", "\"{$", "<<A\n${"] {
                long_strings(&format!("<?php {}\n", opening.repeat(50_000)), format);
            }
        }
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
