//! Razor views: HTML around C#.

use cpd_core::models::Token;

use super::{blank_ranges_preserve_newlines, markup_maps, tokenize_blocks_shifted};
use crate::generic::tokenize_generic;
use crate::tokenizer::{Mode, TokenMap, TokenizeOptions};

/// The detection tokens of a view: its HTML and its C#.
pub fn tokenize_razor_maps(source: &str, options: &TokenizeOptions) -> Vec<TokenMap> {
    let blocks: Vec<_> = extract_razor_blocks(source)
        .iter()
        .map(|b| ("csharp", b.start_offset..b.start_offset + b.content.len()))
        .collect();
    markup_maps(source, &blocks, true, options)
}

/// The tokens of a view for display, in the order of its text.
pub fn tokenize_razor(source: &str, mode: Mode) -> Vec<Token> {
    let blocks = extract_razor_blocks(source);
    let ranges: Vec<[usize; 2]> = blocks
        .iter()
        .map(|b| [b.start_offset, b.start_offset + b.content.len()])
        .collect();
    let markup = blank_ranges_preserve_newlines(source, &ranges);
    let mut tokens = tokenize_generic(&markup, "html");
    tokens.extend(tokenize_blocks_shifted(
        source,
        blocks.iter().map(|b| ("csharp", b.content, b.start_offset)),
        mode,
    ));
    // The HTML and then the C# went back to line 1 where the C# began, and a
    // clone across that seam ended before it started (issue #1221).
    tokens.sort_by_key(|token| token.start.offset);
    tokens
}

/// A piece of C# in a view, from its `@` on.
#[derive(Debug, Clone)]
struct RazorBlock<'s> {
    content: &'s str,
    start_offset: usize,
}

/// The C# of a view: `@name`, `@(...)`, `@{...}` and control structures such
/// as `@if (a) {...}` with their body. `@@` is an `@` in the text.
fn extract_razor_blocks(source: &str) -> Vec<RazorBlock<'_>> {
    let mut blocks = Vec::new();
    let mut at = 0;
    while let Some(found) = source[at..].find('@') {
        let start = at + found;
        match source[start + 1..].chars().next() {
            Some('@') => at = start + 2,
            Some(c) if c.is_alphabetic() || matches!(c, '_' | '{' | '(') => {
                at = start + code_len(&source[start..]);
                blocks.push(RazorBlock {
                    content: &source[start..at],
                    start_offset: start,
                });
            }
            _ => at = start + 1,
        }
    }
    blocks
}

/// The length of the C# that starts with the `@` of `text`: up to the `}` of
/// its first `{`, or without one to the character that ends an expression.
fn code_len(text: &str) -> usize {
    let word = text[1..]
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next();
    // `@if (a) {`: the blanks before the `{` do not end it.
    let mut waits_for_brace = matches!(word, Some("if" | "foreach" | "for" | "while" | "switch"));
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => {
                depth += 1;
                waits_for_brace = false;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            '[' | ']' | '<' | '>' | '&' | ';' | ',' if depth == 0 && !waits_for_brace => return at,
            c if c.is_whitespace() && depth == 0 && !waits_for_brace => return at,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAZOR_CSHARP: &str = r#"@page "/products"
@using MyApp.Models

<div>
    <h1>@Model.Title</h1>
    @foreach (var item in Model.Items) {
        <p>@item.Name - @item.Price</p>
    }
    @if (Model.IsSpecial) {
        <span class="badge">Special Offer</span>
    }
    @for (var i = 0; i < 3; i++) {
        <span>@i</span>
    }
    @while (ready) {
        <em>@ready</em>
    }
    @switch (Model.Kind) {
        case "A":
            <span>Alpha</span>
            break;
        default:
            <span>Other</span>
            break;
    }

    <span>@(Model.SpecialDescription)</span>
</div>"#;

    const RAZOR_WITH_EXPRESSION: &str = r#"<div>
    Current time: @DateTime.Now
    User: @User.Identity.Name
</div>"#;

    const PURE_HTML: &str = r#"<div>
    <h1>No Code Here</h1>
    <p>Just HTML</p>
</div>"#;

    const RAZOR_WITH_UNICODE: &str = r#"<div>
    @("Привет")
</div>"#;

    #[test]
    fn razor_file_extracts_code_blocks() {
        let blocks = extract_razor_blocks(RAZOR_CSHARP);
        assert!(!blocks.is_empty(), "must extract code blocks");
    }

    #[test]
    fn razor_detects_foreach_block() {
        let blocks = extract_razor_blocks(RAZOR_CSHARP);
        let foreach_block = blocks
            .iter()
            .find(|b| b.content.contains("@foreach"))
            .expect("must detect @foreach block");
        assert!(
            foreach_block
                .content
                .contains("@foreach (var item in Model.Items) {"),
            "must capture the full @foreach signature"
        );
        assert!(
            foreach_block
                .content
                .contains("<p>@item.Name - @item.Price</p>"),
            "must capture the @foreach body"
        );
        assert!(
            foreach_block.content.trim_end().ends_with('}'),
            "must capture the @foreach closing brace"
        );
    }

    #[test]
    fn razor_detects_if_block() {
        let blocks = extract_razor_blocks(RAZOR_CSHARP);
        let if_block = blocks
            .iter()
            .find(|b| b.content.contains("@if"))
            .expect("must detect @if block");
        assert!(
            if_block.content.contains("@if (Model.IsSpecial) {"),
            "must capture the full @if signature"
        );
        assert!(
            if_block
                .content
                .contains("<span class=\"badge\">Special Offer</span>"),
            "must capture the @if body"
        );
        assert!(
            if_block.content.trim_end().ends_with('}'),
            "must capture the @if closing brace"
        );
    }

    #[test]
    fn razor_control_structures_with_whitespace_keep_parameters_and_body() {
        let blocks = extract_razor_blocks(RAZOR_CSHARP);
        let for_block = blocks
            .iter()
            .find(|b| b.content.contains("@for ("))
            .expect("must detect @for block");
        let while_block = blocks
            .iter()
            .find(|b| b.content.contains("@while"))
            .expect("must detect @while block");

        assert!(
            for_block.content.contains("@for (var i = 0; i < 3; i++) {"),
            "must capture the full @for signature"
        );
        assert!(
            for_block.content.contains("<span>@i</span>"),
            "must capture the @for body"
        );
        assert!(
            while_block.content.contains("@while (ready) {"),
            "must capture the full @while signature"
        );
        assert!(
            while_block.content.contains("<em>@ready</em>"),
            "must capture the @while body"
        );
    }

    #[test]
    fn razor_switch_with_whitespace_keeps_expression_and_body() {
        let blocks = extract_razor_blocks(RAZOR_CSHARP);
        let switch_block = blocks
            .iter()
            .find(|b| b.content.contains("@switch"))
            .expect("must detect @switch block");

        assert!(
            switch_block.content.contains("@switch (Model.Kind) {"),
            "must capture the full @switch signature"
        );
        assert!(
            switch_block.content.contains("case \"A\":"),
            "must capture @switch case labels"
        );
        assert!(
            switch_block.content.contains("<span>Alpha</span>"),
            "must capture the @switch case body"
        );
        assert!(
            switch_block.content.contains("default:"),
            "must capture the @switch default label"
        );
        assert!(
            switch_block.content.trim_end().ends_with('}'),
            "must capture the @switch closing brace"
        );
    }

    #[test]
    fn razor_detects_single_expression() {
        let blocks = extract_razor_blocks(RAZOR_WITH_EXPRESSION);
        assert!(!blocks.is_empty(), "must detect single-line expressions");
    }

    #[test]
    fn pure_html_returns_no_blocks() {
        let blocks = extract_razor_blocks(PURE_HTML);
        assert!(blocks.is_empty(), "pure HTML must produce no code blocks");
    }

    #[test]
    fn razor_maps_produces_html_and_csharp() {
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_razor_maps(RAZOR_CSHARP, &options);
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(formats.contains(&"html"), "must have html map");
        assert!(formats.contains(&"csharp"), "must have csharp map");
    }

    #[test]
    fn razor_maps_pure_html_returns_html_only() {
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_razor_maps(PURE_HTML, &options);
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(
            formats.contains(&"html"),
            "must have html map for pure HTML"
        );
    }

    #[test]
    fn tokenize_razor_does_not_panic() {
        let result = std::panic::catch_unwind(|| tokenize_razor(RAZOR_CSHARP, Mode::Mild));
        assert!(result.is_ok(), "tokenize_razor must not panic");
    }

    #[test]
    fn tokenize_razor_includes_html_and_csharp_tokens() {
        let tokens = tokenize_razor(RAZOR_CSHARP, Mode::Mild);
        assert!(
            tokens.iter().any(|t| t.value == "div"),
            "must include html tokens"
        );
        assert!(
            tokens.iter().any(|t| t.value == "foreach"),
            "must include csharp tokens"
        );
    }

    #[test]
    fn tokenize_razor_reads_a_view_in_the_order_of_its_text() {
        // The C# of `<h1>@Model.Title</h1>` comes between the tags of its
        // line, not after the HTML of the whole view (issue #1221).
        let tokens = tokenize_razor(RAZOR_CSHARP, Mode::Mild);
        assert!(
            tokens
                .windows(2)
                .all(|pair| pair[0].start.offset <= pair[1].start.offset)
        );
        let line: Vec<&str> = tokens
            .iter()
            .filter(|t| t.start.line == 5 && !t.value.trim().is_empty())
            .map(|t| t.value.as_str())
            .collect();
        let title = line.iter().position(|&v| v == "Title").unwrap();
        assert_eq!(line.iter().filter(|&&v| v == "h1").count(), 2, "{line:?}");
        assert!(
            line[..title].contains(&"h1") && line[title..].contains(&"h1"),
            "{line:?}"
        );
    }

    #[test]
    fn tokenize_razor_pure_html_is_not_empty() {
        let tokens = tokenize_razor(PURE_HTML, Mode::Mild);
        assert!(!tokens.is_empty(), "pure HTML must produce html tokens");
    }

    #[test]
    fn escaped_at_sign_not_treated_as_code() {
        let source = "Price: @@50.00";
        let blocks = extract_razor_blocks(source);
        assert!(blocks.is_empty(), "@@ must not start a code block");
    }

    #[test]
    fn razor_blocks_preserve_unicode_content() {
        let blocks = extract_razor_blocks(RAZOR_WITH_UNICODE);
        let expression_block = blocks
            .iter()
            .find(|b| b.content.starts_with("@("))
            .expect("must extract unicode expression block");

        assert!(
            expression_block.content.contains("Привет"),
            "unicode text must remain intact"
        );
        assert_eq!(
            expression_block.start_offset,
            RAZOR_WITH_UNICODE
                .find("@(")
                .expect("must find expression start in source")
        );
    }
}
