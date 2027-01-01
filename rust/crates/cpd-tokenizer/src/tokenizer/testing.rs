//! What the tests of the normalizations share.

use cpd_core::models::DetectionToken;

use super::{TokenizeOptions, tokenize_to_detection};

pub(crate) fn det(source: &str, format: &str, opts: &TokenizeOptions) -> Vec<DetectionToken> {
    tokenize_to_detection(format, source, opts)
}

pub(crate) fn hashes(tokens: &[DetectionToken]) -> Vec<u64> {
    tokens.iter().map(|t| t.hash).collect()
}

/// The text and the name of every token of `code` that has a name.
pub(crate) fn names<'a>(
    code: &'a str,
    format: &str,
    opts: &TokenizeOptions,
) -> Vec<(&'a str, u64)> {
    det(code, format, opts)
        .iter()
        .filter(|t| t.name != 0)
        .map(|t| (&code[t.range[0]..t.range[1]], t.name))
        .collect()
}
