//! The tests a Rust file keeps among its code, which `--skip-inline-tests`
//! leaves out.

use cpd_core::models::{Token, TokenKind};

use super::{Mode, raw_tokens};
use crate::generic::{comment_len, long_strings};

/// The byte ranges of the tests among the code of `source`, sorted and
/// disjoint. Each is a Rust item built for tests only, from its first
/// attribute or doc comment to its end: one under a `#[cfg(...)]` that needs
/// `test`, or a function under `#[test]` and the like. A file that says
/// `#![cfg(test)]` is one range. Empty for the other formats.
pub fn inline_test_ranges(format: &str, source: &str) -> Vec<[usize; 2]> {
    if format != "rust" || !source.contains("test") {
        return Vec::new();
    }
    // Without the strings, as the text of one over several lines is read as
    // code, and without the comments but `/// ...` and the start of `/** ... */`,
    // as a block comment is read one character at a time and ends before its
    // outer `*/` when it nests: a bracket in either would count.
    let strings = long_strings(source, format);
    let mut strings = strings.iter().peekable();
    let mut comment_end = header_len(source);
    let mut tokens = raw_tokens(format, source, Mode::Mild);
    tokens.retain(|token| {
        let at = token.start.offset as usize;
        while strings.next_if(|string| string.end <= at).is_some() {}
        if at >= comment_end && token.value == "/*" {
            let text = &source.as_bytes()[at..];
            comment_end = at + comment_len(text, true).unwrap_or(text.len());
            return text.starts_with(b"/**") && !matches!(text.get(3), Some(b'*' | b'/'));
        }
        let is_code = match token.kind {
            TokenKind::Whitespace | TokenKind::BlockComment => false,
            TokenKind::Comment => is_doc_comment(token),
            _ => true,
        };
        is_code && at >= comment_end && strings.peek().is_none_or(|string| at < string.start)
    });
    if is_test_file(&tokens) {
        return vec![[0, source.len()]];
    }
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        if !is_attribute(&tokens[at..]) && !is_doc_comment(&tokens[at]) {
            at += 1;
            continue;
        }
        let start = tokens[at].start.offset as usize;
        // Not a parameter, an array element or an argument.
        let starts_item = at == 0 || matches!(&*tokens[at - 1].value, "{" | "}" | ";" | "]");
        let mut test = false;
        while at < tokens.len() {
            if is_attribute(&tokens[at..]) {
                let end = group_end(&tokens, at + 1);
                test |= is_test_only(&tokens[at + 2..end]);
                at = end;
            } else if is_doc_comment(&tokens[at]) {
                at += 1;
            } else {
                break;
            }
        }
        if !test || !starts_item {
            continue;
        }
        if let Some(end) = item_end(&tokens, at) {
            ranges.push([start, tokens[end - 1].end.offset as usize]);
            at = end;
        }
    }
    ranges
}

/// The length of the byte order mark and the `#!/...` line `source` may start
/// with.
fn header_len(source: &str) -> usize {
    let text = source.trim_start_matches('\u{feff}');
    let line = match text.strip_prefix("#!") {
        Some(rest) if !rest.trim_start().starts_with('[') => text.lines().next(),
        _ => None,
    };
    source.len() - text.len() + line.map_or(0, str::len)
}

/// Whether the attribute `path` marks a test function: `test`, one that ends
/// in it (`tokio::test`), `rstest` or `test_case`.
pub fn is_test_attribute(path: &str) -> bool {
    let name = path.rsplit("::").next().unwrap_or(path);
    name == "test" || name.starts_with("test_") || name == "rstest"
}

fn is_doc_comment(token: &Token) -> bool {
    token.value == "/*"
        || token.kind == TokenKind::Comment
            && token.value.starts_with("///")
            && !token.value.starts_with("////")
}

fn starts_with(tokens: &[Token], values: &[&str]) -> bool {
    tokens.len() >= values.len() && tokens.iter().zip(values).all(|(t, v)| t.value == *v)
}

fn is_attribute(tokens: &[Token]) -> bool {
    starts_with(tokens, &["#", "["])
}

/// Whether `#![cfg(test)]` is among the attributes at the top of a file.
fn is_test_file(tokens: &[Token]) -> bool {
    let mut at = 0;
    while at < tokens.len() {
        if is_doc_comment(&tokens[at]) {
            at += 1;
        } else if starts_with(&tokens[at..], &["#", "!", "["]) {
            let end = group_end(tokens, at + 2);
            if starts_with(&tokens[at + 3..], &["cfg"]) && is_test_only(&tokens[at + 3..end]) {
                return true;
            }
            at = end;
        } else {
            break;
        }
    }
    false
}

/// Whether an attribute, given as the tokens after its `[`, keeps its item
/// out of every build but a test.
fn is_test_only(attribute: &[Token]) -> bool {
    let values: Vec<&str> = attribute
        .iter()
        .filter(|token| !is_doc_comment(token))
        .map(|token| token.value.as_str())
        .collect();
    if let ["cfg", "(", condition @ .., ")", "]"] = values.as_slice() {
        return arguments(condition).any(needs_test);
    }
    let path: String = values
        .iter()
        .take_while(|value| !matches!(**value, "(" | "=" | "]"))
        .copied()
        .collect();
    is_test_attribute(&path)
}

/// Whether a `cfg` condition can hold in tests only. `any(test, unix)` and
/// `not(test)` hold in other builds too.
fn needs_test(condition: &[&str]) -> bool {
    match condition {
        ["test"] => true,
        ["all", "(", parts @ .., ")"] => arguments(parts).any(needs_test),
        ["any", "(", parts @ .., ")"] => !parts.is_empty() && arguments(parts).all(needs_test),
        _ => false,
    }
}

/// The parts of `list` between its own commas, without an empty last one.
fn arguments<'a>(list: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> {
    let mut depth = 0usize;
    list.split(move |value| {
        match *value {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && *value == ","
    })
    .filter(|part| !part.is_empty())
}

/// The index after the bracket that closes the one at `open`, or the number
/// of tokens when none does.
fn group_end(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token.value.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    tokens.len()
}

/// The index after the last token of the item at `start`, or `None` when
/// something else stands there, such as a field, a match arm or a statement.
fn item_end(tokens: &[Token], start: usize) -> Option<usize> {
    let value = |at: usize| tokens.get(at).map_or("", |token| token.value.as_str());
    let mut at = start;
    let mut constant = false;
    let to_semicolon = loop {
        match value(at) {
            "pub" if value(at + 1) == "(" => at = group_end(tokens, at + 1),
            // `const { ... }` is an expression.
            "const" if value(at + 1) != "{" => {
                constant = true;
                at += 1;
            }
            "pub" | "async" | "unsafe" | "safe" | "default" | "extern" | "auto" => at += 1,
            "fn" | "mod" | "struct" | "enum" | "union" | "impl" | "trait" => break false,
            "use" | "static" | "type" => break true,
            "crate" if at > start && value(at - 1) == "extern" => break true,
            // `extern "C" { ... }`, without its string.
            "{" if at > start && value(at - 1) == "extern" => break false,
            _ if constant => break true,
            // `::std::thread_local! { ... }`
            ":" => at += 1,
            _ if value(at + 1) == ":" && value(at + 2) == ":" => at += 1,
            _ if value(at + 1) == "!" => return macro_end(tokens, at + 2),
            _ => return None,
        }
    };
    while at < tokens.len() {
        match value(at) {
            ";" => return Some(at + 1),
            // The end of the block the item stands in: the code is broken.
            ")" | "]" | "}" => return None,
            "{" => {
                let end = group_end(tokens, at);
                // `Matrix<{ N }>` holds a value, not the body.
                if !to_semicolon && !matches!(value(end), ">" | ",") {
                    return Some(end);
                }
                at = end;
            }
            "(" | "[" => at = group_end(tokens, at),
            _ => at += 1,
        }
    }
    None
}

/// The index after the macro call or `macro_rules!` whose `!` stands before
/// `at`, or `None` when it is a part of something else, such as the pattern
/// of a match arm.
fn macro_end(tokens: &[Token], at: usize) -> Option<usize> {
    let value = |at: usize| tokens.get(at).map_or("", |token| token.value.as_str());
    let is_open = |at: usize| matches!(value(at), "(" | "[" | "{");
    let open = [at, at + 1].into_iter().find(|&at| is_open(at))?;
    let end = group_end(tokens, open);
    match (value(open), value(end)) {
        (_, ";") => Some(end + 1),
        ("{", next) if !matches!(next, "=" | "=>" | "|" | ",") => Some(end),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `source` without its inline tests.
    fn code(source: &str) -> String {
        let mut rest = source.to_string();
        for [start, end] in inline_test_ranges("rust", source).into_iter().rev() {
            rest.replace_range(start..end, "");
        }
        rest
    }

    #[test]
    fn a_test_module_and_the_test_functions_are_left_out() {
        let source = "fn add() {}\n#[tokio::test(flavor = \"multi_thread\")]\nasync fn adds() { add() }\nfn sub() {}\n/// Checks.\n#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod tests {\n    #[test]\n    fn a() { let s = (\"}\", '}', r#\"}\"#); } // }\n}\nfn mul() {}\n";
        assert_eq!(code(source), "fn add() {}\n\nfn sub() {}\n\nfn mul() {}\n");
    }

    #[test]
    fn a_bracket_in_a_string_over_several_lines_closes_nothing() {
        for string in ["r#\"{ a: [\n}\n\"#", "\"}\\\n  }\"", "b\"{\n\""] {
            let source = format!("#[test]\nfn a() {{\n    b({string});\n}}\nfn c() {{}}\n");
            assert_eq!(code(&source), "\nfn c() {}\n", "{string}");
        }
    }

    #[test]
    fn a_test_in_a_comment_is_none() {
        let source = "fn a() {}\n/* }\n#[test]\nfn b() { { }\n*/\nfn c() {}\n";
        assert_eq!(code(source), source);
        let source =
            "fn a() {\n    /* b /* c */\n    #[cfg(test)] fn d() { */\n    e();\n}\nfn e() {}\n";
        assert_eq!(code(source), source);
        let source = "#[test]\n// Not yet }\n/* { */\nfn b() { /* } */ } // b\nfn c() {}\n";
        assert_eq!(code(source), " // b\nfn c() {}\n");
    }

    #[test]
    fn a_doc_comment_goes_with_its_test() {
        for comment in [
            "/// Adds }",
            "/** Adds }\n * /* { */\n */",
            "/** a */ /// b",
        ] {
            let source = format!("fn a() {{}}\n{comment}\n#[test]\nfn b() {{}}\nfn c() {{}}\n");
            assert_eq!(code(&source), "fn a() {}\n\nfn c() {}\n", "{comment}");
        }
        for comment in ["/* b */", "/**/", "/*** b */", "//// b"] {
            let source = format!("{comment}\n#[test]\nfn b() {{}}\n");
            assert_eq!(code(&source), format!("{comment}\n\n"));
        }
    }

    #[test]
    fn every_kind_of_item_ends_where_rust_ends_it() {
        for item in [
            "mod tests;",
            "use std::{fs, io};",
            "const LIMITS: [Limit; 2] = [Limit { at: 1 }, Limit { at: 2 }];",
            "const DEFAULT: Limit = Limit { at: 1 };",
            "pub const fn limit() -> [u8; 2] { [1, 2] }",
            "static mut COUNT: u8 = { 1 };",
            "type Grid = Matrix<{ 2 + 1 }, 3>;",
            "struct Pair(u8, u8);",
            "struct Pair<T> where T: Copy { a: T }",
            "impl Shape for Matrix<{ N }, 3> { fn area(&self) {} }",
            "unsafe extern \"C\" fn call(x: [u8; 2]) {}",
            "extern \"C\" { fn call(); }",
            "extern crate alloc;",
            "macro_rules! check { ($a:expr) => { assert!($a); }; }",
            "thread_local! { static A: u8 = 1; }",
            "::std::thread_local! { static A: u8 = 1; }",
            "crate::check!(1, 2);",
            "check! { a }",
        ] {
            let source = format!("fn a() {{}}\n#[cfg(test)]\n{item}\nfn b() {{}}\n");
            assert_eq!(code(&source), "fn a() {}\n\nfn b() {}\n", "{item}");
        }
    }

    #[test]
    fn a_macro_ends_before_the_statement_after_it() {
        let source = "fn a() {\n    #[cfg(test)]\n    b! { c }\n    if d {}\n}\n";
        assert_eq!(code(source), "fn a() {\n    \n    if d {}\n}\n");
    }

    #[test]
    fn code_that_is_also_built_without_tests_stays() {
        for condition in [
            "not(test)",
            "any(test, unix)",
            "any(test, feature = \"test\")",
            "all(unix, not(test))",
            "feature = \"test\"",
            "testing",
        ] {
            let source = format!("#[cfg({condition})]\nfn a() {{}}\n");
            assert_eq!(code(&source), source);
        }
        for condition in ["test,", "all(unix, test,)", "any(test, all(test, unix))"] {
            let source = format!("#[cfg({condition})]\nfn a() {{}}\n");
            assert_eq!(code(&source), "\n", "{condition}");
        }
    }

    #[test]
    fn only_items_are_left_out() {
        for source in [
            "struct A {\n    #[cfg(test)]\n    calls: HashMap<u8, u8>,\n    name: u8,\n}\n",
            "fn a(x: u8) {\n    match x {\n        #[cfg(test)]\n        1 => {}\n        _ => b(),\n    }\n}\n",
            "fn a(x: u8) {\n    match x {\n        #[cfg(test)]\n        crate::p!() => { b(); },\n        _ => { c(); }\n    }\n}\n",
            "fn a(x: u8) {\n    match x {\n        #[cfg(test)]\n        p! { 1 } | 2 => { b(); }\n        _ => { c(); }\n    }\n}\n",
            "struct A<#[cfg(test)] const N: usize> { a: u8 }\nfn b() {}\nconst C: u8 = 1;\n",
            "fn a() {\n    b([#[cfg(test)] c!(1), d]);\n    e();\n}\n",
            "fn a() {\n    #[cfg(test)]\n    const { () }\n    b();\n}\n",
            "fn a() {\n    #[cfg(test)]\n    unsafe { b() }\n    c();\n}\n",
            "#[cfg_attr(test, derive(Debug))]\nstruct A;\n",
            "#![test_runner(run)]\nfn a() {}\n",
            "#[cfg(test)]\nfn a(",
        ] {
            assert_eq!(code(source), source);
        }
    }

    #[test]
    fn a_method_for_tests_leaves_the_rest_of_its_impl() {
        let source =
            "impl A {\n    #[cfg(test)]\n    fn calls(&self) {}\n    fn run(&self) {}\n}\n";
        assert_eq!(code(source), "impl A {\n    \n    fn run(&self) {}\n}\n");
    }

    #[test]
    fn a_file_can_be_a_test_as_a_whole() {
        for header in [
            "",
            "\u{feff}",
            "#!/usr/bin/env run-cargo-script\n",
            "\u{feff}#!/bin/it's\n",
        ] {
            let source =
                format!("{header}//! Helpers.\n#![allow(dead_code)]\n#![cfg(test)]\nfn a() {{}}\n");
            assert_eq!(code(&source), "", "{header}");
            let source = format!("{header}#[test]\nfn a() {{}}\nfn b() {{}}\n");
            assert_eq!(code(&source), format!("{header}\nfn b() {{}}\n"));
        }
    }

    #[test]
    fn other_languages_have_none() {
        let source = "#[cfg(test)]\nfn a() {}\n";
        assert!(inline_test_ranges("swift", source).is_empty());
    }
}
