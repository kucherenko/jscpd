//! From the tokens of a source to the hashes that detection compares.

use cpd_core::hash::hash_token;
use cpd_core::models::{DetectionToken, MEMBER_NAME, Token, TokenKind};

use super::annotations::mark_annotations;
use super::names::MemberAccess;
use super::normalize::{RENAMED_IDENTIFIER, normalized_value};
use super::{NameRules, TokenizeOptions, strips_annotations};

/// The detection tokens of `raw`, the tokens of a source of `format`, with its
/// annotations dropped where `options` ask for it.
pub(crate) fn without_annotations(
    raw: Vec<Token>,
    format: &str,
    options: &TokenizeOptions,
) -> Vec<DetectionToken> {
    let annotation = match options.ignore_annotations && strips_annotations(format) {
        true => mark_annotations(&raw, format),
        false => Vec::new(),
    };
    detection_tokens(raw, options, NameRules::of(format), &annotation)
}

/// Detection tokens of `tokens`, whose names compare by `rules` (see
/// [`NameRules::of`]).
pub(crate) fn tokens_to_detection(
    tokens: Vec<Token>,
    options: &TokenizeOptions,
    rules: NameRules,
) -> Vec<DetectionToken> {
    detection_tokens(tokens, options, rules, &[])
}

/// The detection tokens of `raw`, the tokens of a source whose names compare
/// by `rules`. A token that `annotation` marks is a dropped annotation: its
/// text goes into the raw hash of the token before it. A clone whose
/// matched run contains that token then classifies as `renamed` when the
/// annotations differ, while a run that starts after the annotation is
/// unaffected and stays `exact`: the reported fragment text really is
/// identical there.
fn detection_tokens(
    raw: Vec<Token>,
    options: &TokenizeOptions,
    rules: NameRules,
    annotation: &[bool],
) -> Vec<DetectionToken> {
    let mut members = MemberAccess::new(rules);
    let track = options.ignore_identifiers && members.tracks();
    let mut detection: Vec<DetectionToken> = Vec::with_capacity(raw.len());
    for (i, token) in raw.iter().enumerate() {
        if annotation.get(i).copied().unwrap_or(false) {
            if let Some(prev) = detection.last_mut() {
                let h = hash_token(token.kind.discriminant(), &token.value, false);
                prev.raw_hash = prev.raw_hash.rotate_left(7) ^ h;
            }
            continue;
        }
        let range = [token.start.offset as usize, token.end.offset as usize];
        if !options.mode.keeps(&token.kind) || is_ignored(range, options) {
            continue;
        }
        let member = track && members.next_is_member();
        detection.push(detection_token(token, range, options, rules, member));
        if track && !matches!(token.kind, TokenKind::Comment | TokenKind::BlockComment) {
            members.see(&token.value, range[0], range[1]);
        }
    }
    detection
}

/// Whether the bytes of `range` overlap code that `--ignore-pattern` matches.
#[inline]
fn is_ignored([start, end]: [usize; 2], options: &TokenizeOptions) -> bool {
    options
        .ignore_ranges
        .iter()
        .any(|[from, to]| start < *to && end > *from)
}

/// `token` as its hashes. Its text is not kept.
#[inline]
fn detection_token(
    token: &Token,
    range: [usize; 2],
    options: &TokenizeOptions,
    rules: NameRules,
    member: bool,
) -> DetectionToken {
    let kind = token.kind.discriminant();
    let raw_hash = hash_token(kind, &token.value, options.ignore_case);
    let (hash, name) = match normalized_value(&token.kind, &token.value, options, rules) {
        Some(RENAMED_IDENTIFIER) => {
            // The language decides whether a name keeps its case, whatever
            // --ignore-case says, and a member is another name than a local
            // of its text; 0 marks the tokens that are not renamed
            // identifiers.
            let name = match rules.fold_case == options.ignore_case {
                true => raw_hash,
                false => hash_token(kind, &token.value, rules.fold_case),
            };
            let name = match member {
                true => name | MEMBER_NAME,
                false => (name & !MEMBER_NAME).max(1),
            };
            (hash_token(kind, RENAMED_IDENTIFIER, false), name)
        }
        Some(placeholder) => (hash_token(kind, placeholder, false), 0),
        None => (raw_hash, 0),
    };
    DetectionToken {
        hash,
        raw_hash,
        name,
        start: token.start.clone(),
        end: token.end.clone(),
        range,
    }
}

#[cfg(test)]
mod tests {
    use crate::tokenizer::testing::det;
    use crate::tokenizer::{Mode, TokenizeOptions};

    #[test]
    fn default_options_keep_raw_hash_equal_to_hash() {
        let opts = TokenizeOptions::new(Mode::Mild);
        let tokens = det("function a(x) { return x + 1; }", "javascript", &opts);
        assert!(!tokens.is_empty());
        assert!(tokens.iter().all(|t| t.raw_hash == t.hash));
    }
}
