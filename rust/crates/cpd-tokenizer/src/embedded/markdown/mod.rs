//! Markdown: prose around code fences (`fences`).

mod display;
mod fences;

use std::collections::BTreeMap;

use cpd_core::models::{DetectionToken, Token};

pub use display::tokenize_markdown;
use fences::{MarkdownFence, extract_code_fences, markdown_blocks};

use super::{blank_ranges_preserve_newlines, block_detection};
use crate::formats::resolve_format;
use crate::line_index::{LineIndex, line_spans};
use crate::markers::closed_line_regions;
use crate::tokenizer::{Mode, NameRules, TokenMap, TokenizeOptions, tokens_to_detection};

/// The detection tokens of a Markdown file: one map for its prose and one for
/// each language of its front matter and code fences. A fence in a
/// `jscpd:ignore` region is left out.
pub fn tokenize_markdown_maps(source: &str, options: &TokenizeOptions) -> Vec<TokenMap> {
    let ignored = closed_line_regions(source);
    let blocks = markdown_blocks(source);
    let lines = LineIndex::new(source.as_bytes());

    let mut maps = Vec::new();
    if !options.no_prose {
        let tokens = prose_detection(source, &blocks, options);
        if !tokens.is_empty() {
            maps.push(TokenMap {
                format: "markdown".to_string(),
                tokens,
            });
        }
    }

    let mut embedded: BTreeMap<&str, Vec<DetectionToken>> = BTreeMap::new();
    for block in &blocks {
        let format = resolve_format(&block.format).unwrap_or("text");
        // A fence of Markdown holds prose too.
        if options.no_prose && format == "markdown" || block.is_in(&ignored) {
            continue;
        }
        let code = block.inner_start..block.inner_end;
        let tokens = block_detection(source, &lines, format, &code, options);
        embedded.entry(format).or_default().extend(tokens);
    }
    maps.extend(embedded.into_iter().map(|(format, tokens)| TokenMap {
        format: format.to_string(),
        tokens,
    }));
    maps
}

/// The code fences of a Markdown file as [`tokenize_markdown_maps`] splits
/// them: each fence's format, resolved the same way, and the byte range of
/// its code in `source`. Fences inside a `jscpd:ignore` region and empty
/// fences are left out; front matter is not a fence.
pub fn code_blocks(source: &str) -> Vec<(String, std::ops::Range<usize>)> {
    blocks_with_code(source, extract_code_fences(source, &line_spans(source)))
}

/// Every block of a Markdown file that [`tokenize_markdown_maps`] tokenizes
/// in a language of its own: the front matter, as YAML, and the code fences
/// as [`code_blocks`] gives them.
pub fn embedded_blocks(source: &str) -> Vec<(String, std::ops::Range<usize>)> {
    blocks_with_code(source, markdown_blocks(source))
}

/// The format and the byte range of the code of each of `blocks` that holds
/// code outside a `jscpd:ignore` region.
fn blocks_with_code(
    source: &str,
    blocks: Vec<MarkdownFence>,
) -> Vec<(String, std::ops::Range<usize>)> {
    let ignore_ranges = closed_line_regions(source);
    blocks
        .into_iter()
        .filter(|f| f.inner_start < f.inner_end)
        .filter(|f| !f.is_in(&ignore_ranges))
        .map(|f| {
            let format = resolve_format(&f.format).unwrap_or("text").to_string();
            (format, f.inner_start..f.inner_end)
        })
        .collect()
}

/// The tokens of what `fences` leave of a Markdown file.
fn prose_detection(
    source: &str,
    fences: &[MarkdownFence],
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let sanitized = blank_ranges_preserve_newlines(
        source,
        &fences
            .iter()
            .map(|f| [f.block_start, f.block_end])
            .collect::<Vec<_>>(),
    );
    let body_tokens = crate::generic::tokenize_generic(&sanitized, "markdown");
    // Prose has words, not code identifiers. Keep their values while still
    // applying the original normalization options to the embedded languages.
    let prose_options = TokenizeOptions {
        ignore_identifiers: false,
        ..options.clone()
    };
    let mut tokens = tokens_to_detection(body_tokens, &prose_options, NameRules::default());
    tokens.retain(|t| t.range[0] < t.range[1]);
    tokens
}

/// The display tokens of a Markdown file with its prose removed, fences of
/// Markdown and the fences the prose tells to ignore included: those a full
/// scan of the blocks that stay gives, with line numbers that count only
/// these blocks (see [`TokenizeOptions::no_prose`]).
pub fn tokenize_markdown_code(source: &str, mode: Mode) -> Vec<Token> {
    let mut blocks = markdown_blocks(source);
    blocks.retain(|block| resolve_format(&block.format) != Some("markdown"));
    // A region marked inside the blocks stays with them for the full scan.
    let mut ignore_ranges = closed_line_regions(source);
    let in_block = |at: usize| {
        blocks
            .iter()
            .any(|block| (block.block_start..block.block_end).contains(&at))
    };
    ignore_ranges.retain(|[start, end]| !(in_block(*start) && in_block(*end - 1)));
    blocks.retain(|block| {
        !ignore_ranges
            .iter()
            .any(|[start, end]| (*start..*end).contains(&block.inner_start))
    });
    let code: String = blocks
        .iter()
        .map(|block| &source[block.block_start..block.block_end])
        .collect();
    crate::tokenizer::tokenize("markdown", &code, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::TokenKind;

    const MD_WITH_JS: &str = "# Header\n\nSome prose.\n\n```javascript\nfunction hello() { return 42; }\n```\n\nMore prose.\n";

    const MD_NO_FENCES: &str = "# Just a Header\n\nSome plain text with no code.\n";

    const MD_UNKNOWN_LANG: &str = "```unknownlang999\nhello world\n```\n";

    const MD_WITH_IGNORE: &str = "<!-- jscpd:ignore-start -->\n```javascript\nconst x = 1;\n```\n<!-- jscpd:ignore-end -->\n```javascript\nconst y = 2;\n```\n";

    #[test]
    fn js_fence_produces_tokens() {
        let tokens = tokenize_markdown(MD_WITH_JS, Mode::Mild);
        let hello = tokens
            .iter()
            .find(|t| t.value == "hello")
            .expect("the fenced function name is a token");
        assert_eq!(hello.start.line, 6, "placed on its line of the file");
        assert!(tokens.iter().any(|t| t.value == "prose"), "{tokens:?}");
    }

    #[test]
    fn no_fences_produces_prose_tokens() {
        let tokens = tokenize_markdown(MD_NO_FENCES, Mode::Mild);
        assert!(
            !tokens.is_empty(),
            "Markdown with no fences must still produce prose tokens (issue #883)"
        );
    }

    #[test]
    fn unknown_lang_fence_does_not_panic() {
        let result = std::panic::catch_unwind(|| tokenize_markdown(MD_UNKNOWN_LANG, Mode::Mild));
        assert!(result.is_ok(), "unknown language fence must not panic");
    }

    #[test]
    fn empty_markdown_returns_empty() {
        let tokens = tokenize_markdown("", Mode::Mild);
        assert!(tokens.is_empty());
    }

    #[test]
    fn ignore_region_suppresses_fence_tokens() {
        let tokens = tokenize_markdown(MD_WITH_IGNORE, Mode::Mild);
        let kind_of = |value: &str| {
            tokens
                .iter()
                .find(|t| t.value == value)
                .map(|t| t.kind.clone())
                .unwrap_or_else(|| panic!("no token {value}: {tokens:?}"))
        };
        assert_eq!(kind_of("x"), TokenKind::Ignore, "inside the region");
        assert_ne!(kind_of("y"), TokenKind::Ignore, "after the region");
    }

    fn default_options() -> TokenizeOptions {
        TokenizeOptions::new(Mode::Mild)
    }

    fn find_map<'a>(maps: &'a [TokenMap], format: &str) -> Option<&'a TokenMap> {
        maps.iter().find(|m| m.format == format)
    }

    fn assert_has_format(maps: &[TokenMap], format: &str, msg: &str) {
        assert!(find_map(maps, format).is_some(), "{}", msg);
    }

    #[test]
    fn maps_empty_source_returns_empty() {
        let maps = tokenize_markdown_maps("", &default_options());
        assert!(maps.is_empty());
    }

    #[test]
    fn maps_js_fence_produces_javascript_entry() {
        let source = "# Title\n\n```javascript\nfunction hello() { return 42; }\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js_map = find_map(&maps, "javascript");
        assert!(js_map.is_some(), "must have a javascript TokenMap");
        assert!(
            !js_map.unwrap().tokens.is_empty(),
            "javascript tokens must be non-empty"
        );
    }

    #[test]
    fn maps_multi_format_returns_separate_token_maps() {
        let source = "```javascript\nvar x = 1;\n```\n```python\ny = 2\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert_has_format(&maps, "javascript", "must have javascript TokenMap");
        assert_has_format(&maps, "python", "must have python TokenMap");
    }

    #[test]
    fn maps_no_fences_produces_markdown_prose_only() {
        let source = "# Just prose\n\nNo code here.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert_has_format(&maps, "markdown", "must have markdown TokenMap for prose");
        assert!(
            maps.iter().all(|m| m.format == "markdown"),
            "no other formats expected"
        );
    }

    #[test]
    fn maps_unknown_language_skipped() {
        let source = "```xyzunknown999\nhello world\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            maps.iter().all(|m| m.format != "xyzunknown999"),
            "unknown language should not produce its own format map"
        );
    }

    #[test]
    fn maps_tilde_fences_supported() {
        let source = "~~~javascript\nconst x = 1;\n~~~\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "tilde fences must produce javascript TokenMap"
        );
    }

    #[test]
    fn maps_yaml_front_matter() {
        let source = "---\ntitle: Hello\nauthor: World\n---\n\nSome prose.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_some(),
            "YAML front matter must produce yaml TokenMap"
        );
    }

    #[test]
    fn maps_front_matter_with_ellipsis_terminator() {
        let source = "---\ntitle: Hello\n...\n\nMore text.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_some(),
            "... must terminate front matter as yaml"
        );
    }

    #[test]
    fn maps_front_matter_without_closing_is_prose() {
        let source = "---\nthis is not front matter\nit has no closing marker\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "yaml").is_none(),
            "unclosed --- must not be treated as yaml"
        );
    }

    #[test]
    fn maps_ignore_region_suppresses_fence_tokens() {
        let source = "<!-- jscpd:ignore-start -->\n```javascript\nconst x = 1;\n```\n<!-- jscpd:ignore-end -->\n```javascript\nconst y = 2;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        let texts: Vec<&str> = js
            .tokens
            .iter()
            .map(|t| &source[t.range[0]..t.range[1]])
            .collect();
        assert_eq!(texts, ["const", "y", "=", "2", ";"]);
    }

    #[test]
    fn maps_backtick_tilde_do_not_close_each_other() {
        let source = "```javascript\nconst a = 1;\n~~~\nconst b = 2;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        assert!(
            js.tokens
                .iter()
                .any(|t| &source[t.range[0]..t.range[1]] == "b"),
            "the code after `~~~` is still inside the backtick fence"
        );
    }

    #[test]
    fn fences_that_never_close_are_skipped_in_one_pass() {
        // Every opener used to read the rest of the file for its closer:
        // 20 000 of them took 3.6 s in a release build and 92 s in a debug
        // one.
        let source = "```x\n~~~y\n".repeat(10_000);
        let started = std::time::Instant::now();
        assert!(code_blocks(&source).is_empty());
        let maps = tokenize_markdown_maps(&source, &default_options());
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert_eq!(formats, ["markdown"]);
        let elapsed = started.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    }

    #[test]
    fn maps_closing_fence_length_must_match() {
        let source = "````javascript\nconst x = 1;\n```\nconst z = 2;\n````\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        assert!(
            js.tokens
                .iter()
                .any(|t| &source[t.range[0]..t.range[1]] == "z"),
            "a shorter fence does not close a longer one"
        );
    }

    #[test]
    fn maps_fence_with_info_string_space() {
        let source = "```javascript extra info\nconst x = 1;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "first whitespace-delimited token is the language"
        );
    }

    #[test]
    fn maps_returns_markdown_prose_tokens() {
        let source = "# Header\n\nSome prose.\n\n```javascript\nvar x;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let md_map = find_map(&maps, "markdown");
        assert!(md_map.is_some(), "must have markdown TokenMap for prose");
        assert!(
            !md_map.unwrap().tokens.is_empty(),
            "prose must produce tokens"
        );
    }

    #[test]
    fn maps_detection_tokens_have_valid_positions() {
        let source = "Intro.\n\n```javascript\nconst x = 1;\n  return x;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let js = find_map(&maps, "javascript").expect("javascript map");
        let placed: Vec<(&str, u32, u32)> = js
            .tokens
            .iter()
            .map(|t| {
                (
                    &source[t.range[0]..t.range[1]],
                    t.start.line,
                    t.start.column,
                )
            })
            .collect();
        assert_eq!(placed[0], ("const", 4, 0));
        assert!(placed.contains(&("return", 5, 2)), "{placed:?}");
    }

    #[test]
    fn byte_offsets_are_correct_for_front_matter() {
        let source = "---\ntitle: Hello\n---\n\nText.\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        let yaml = find_map(&maps, "yaml").expect("yaml map");
        let texts: Vec<&str> = yaml
            .tokens
            .iter()
            .map(|t| &source[t.range[0]..t.range[1]])
            .collect();
        assert_eq!(texts, ["title", ":", "Hello"]);
        let prose = find_map(&maps, "markdown").expect("prose");
        assert!(
            prose
                .tokens
                .iter()
                .all(|t| &source[t.range[0]..t.range[1]] != "title"),
            "front matter is not prose"
        );
    }

    #[test]
    fn maps_synonym_resolution() {
        let source = "```node\nconst x = 1;\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "javascript").is_some(),
            "node must resolve to javascript"
        );
    }

    #[test]
    fn maps_shell_resolves_to_bash() {
        let source = "```shell\necho hello\n```\n";
        let maps = tokenize_markdown_maps(source, &default_options());
        assert!(
            find_map(&maps, "bash").is_some(),
            "shell must resolve to bash"
        );
    }
}
