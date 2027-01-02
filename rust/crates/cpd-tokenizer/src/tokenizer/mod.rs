//! The way into the crate: [`tokenize`] gives the tokens of a source for
//! display, [`tokenize_to_detection_maps`] the hashes that detection compares.
//!
//! A source goes through these steps:
//!
//! 1. `language` picks the tokenizer of its format: `javascript`, `embedded`
//!    for files that hold several languages, or `generic`.
//! 2. That tokenizer cuts the text into tokens. It marks those between
//!    `jscpd:ignore` markers.
//! 3. `detection` drops what the `options` leave out (`ranges`,
//!    `annotations`) and hashes the rest, with a placeholder for what they
//!    ignore (`names`, `normalize`).

mod annotations;
mod detection;
mod inline_tests;
mod keywords;
mod language;
mod names;
mod normalize;
mod options;
mod ranges;
#[cfg(test)]
pub(crate) mod testing;

use cpd_core::models::{DetectionToken, Token};

pub use annotations::strips_annotations;
pub(crate) use detection::tokens_to_detection;
pub use inline_tests::{inline_test_ranges, is_test_attribute};
pub use keywords::is_common_keyword;
use language::Language;
pub use names::{NameRules, names_ignore_case};
pub use options::{Mode, TokenizeOptions};
pub use ranges::{
    code_ignore_ranges, compile_ignore_patterns, ignored_ranges, merge_ranges, ranges_in,
};

/// A sub-format detection map produced by multi-format tokenizers.
///
/// For single-format files, `tokenize_to_detection_maps()` returns exactly one
/// TokenMap with the same format as the file.
///
/// For multi-format files (markdown, SFC), one TokenMap is returned per
/// detected sub-language, each carrying tokens that should enter that
/// format's detection pool.
#[derive(Debug, Clone)]
pub struct TokenMap {
    pub format: String,
    pub tokens: Vec<DetectionToken>,
}

/// The tokens of `source` that `mode` keeps, for display and reports. For
/// detection, use [`tokenize_to_detection_maps`].
pub fn tokenize(format: &str, source: &str, mode: Mode) -> Vec<Token> {
    let mut tokens = raw_tokens(format, source, mode);
    tokens.retain(|token| mode.keeps(&token.kind));
    tokens
}

/// Every token of `source`, those of `jscpd:ignore` regions marked as
/// [`TokenKind::Ignore`](cpd_core::models::TokenKind::Ignore). `mode` is for
/// the blocks of a file that holds several languages.
fn raw_tokens(format: &str, source: &str, mode: Mode) -> Vec<Token> {
    match Language::of(format) {
        Language::Script => crate::javascript::tokenize_js(source, format),
        Language::Component => crate::sfc::tokenize_sfc(source, format, mode),
        Language::Razor => crate::razor::tokenize_razor(source, mode),
        Language::Markdown => crate::markdown::tokenize_markdown(source, mode),
        Language::Generic => crate::generic::tokenize_generic(source, format),
    }
}

/// The detection tokens of `source`, one map for each language it holds: a
/// Markdown file gives its prose and the languages of its code fences, most
/// files one map of their own format.
///
/// The locations and ranges are those in `source`.
pub fn tokenize_to_detection_maps(
    format: &str,
    source: &str,
    options: &TokenizeOptions,
) -> Vec<TokenMap> {
    match Language::of(format) {
        Language::Markdown => crate::markdown::tokenize_markdown_maps(source, options),
        Language::Component => crate::sfc::tokenize_sfc_maps(source, format, options),
        Language::Razor => crate::razor::tokenize_razor_maps(source, options),
        Language::Script | Language::Generic => vec![TokenMap {
            format: format.to_string(),
            tokens: tokenize_to_detection(format, source, options),
        }],
    }
}

/// The detection tokens of `source` in one list, whatever languages it holds.
pub fn tokenize_to_detection(
    format: &str,
    source: &str,
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let mut raw = match Language::of(format) {
        Language::Script => tokenize_js_for(source, format, options),
        _ => raw_tokens(format, source, options.mode),
    };
    unify_strings(&mut raw, format, options);
    detection::without_annotations(raw, format, options)
}

/// The detection tokens of a block of `format` inside a file of another one.
/// A block of Markdown or Razor is read as plain text, and annotations stay.
pub fn tokenize_format_to_detection(
    format: &str,
    source: &str,
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let mut raw = match Language::of(format) {
        Language::Script => tokenize_js_for(source, format, options),
        Language::Component => crate::sfc::tokenize_sfc(source, format, options.mode),
        Language::Markdown | Language::Razor | Language::Generic => {
            crate::generic::tokenize_generic(source, format)
        }
    };
    unify_strings(&mut raw, format, options);
    tokens_to_detection(raw, options, NameRules::of(format))
}

/// [`tokenize_format_to_detection`] for the block of a host file that
/// starts at byte `offset`, such as a Markdown fence or a component's
/// script: the host's `ignore_ranges` apply at the block's own offsets.
pub fn tokenize_block_to_detection(
    format: &str,
    block: &str,
    offset: usize,
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    if options.ignore_ranges.is_empty() {
        return tokenize_format_to_detection(format, block, options);
    }
    let local = TokenizeOptions {
        ignore_ranges: ranges_in(&options.ignore_ranges, offset..offset + block.len()),
        // Their ranges are all a block needs.
        code_ignore_regexes: Vec::new(),
        strip_types_formats: options.strip_types_formats.clone(),
        ..*options
    };
    tokenize_format_to_detection(format, block, &local)
}

/// The tokens of a JavaScript or TypeScript source, as `options` ask for them.
fn tokenize_js_for(source: &str, format: &str, options: &TokenizeOptions) -> Vec<Token> {
    crate::javascript::tokenize_js_with(
        source,
        format,
        should_strip_types(format, options),
        options.ignore_identifiers,
    )
}

/// True when this format's TypeScript-only syntax must be stripped for
/// cross-format detection (see `TokenizeOptions::strip_types_formats`).
fn should_strip_types(format: &str, options: &TokenizeOptions) -> bool {
    matches!(format, "typescript" | "tsx") && options.strip_types_formats.contains(format)
}

/// Strings over several lines match like code does: whatever their line
/// endings, and in the modes that skip whitespace whatever their indentation.
fn unify_strings(tokens: &mut [Token], format: &str, options: &TokenizeOptions) {
    if format == "blood" {
        crate::generic::unify_lines(tokens, options.mode == Mode::Strict);
    }
}
