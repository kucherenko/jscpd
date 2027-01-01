//! What the token kinds of oxc are to jscpd.

use cpd_core::models::TokenKind;
use oxc_parser::Kind;

/// A token as oxc gives it: where it starts and ends, and its kind.
pub(super) type RawToken = (usize, usize, Kind);

pub(super) const fn map_kind(kind: Kind) -> TokenKind {
    if matches!(kind, Kind::Ident) {
        return TokenKind::Identifier;
    }
    if kind.is_any_keyword() {
        return TokenKind::Keyword;
    }
    if kind.is_literal() {
        return TokenKind::Literal;
    }
    if kind.is_assignment_operator() {
        return TokenKind::Operator;
    }
    if kind.is_binary_operator()
        || kind.is_logical_operator()
        || kind.is_unary_operator()
        || kind.is_update_operator()
    {
        return TokenKind::Operator;
    }
    match kind {
        Kind::Arrow => TokenKind::Operator,
        Kind::Semicolon
        | Kind::Comma
        | Kind::Dot
        | Kind::Dot3
        | Kind::Colon
        | Kind::LParen
        | Kind::RParen
        | Kind::LCurly
        | Kind::RCurly
        | Kind::LBrack
        | Kind::RBrack
        | Kind::At => TokenKind::Punctuation,
        Kind::QuestionDot => TokenKind::Punctuation,
        _ => TokenKind::Other,
    }
}

/// Whether a word of `kind` is a keyword in some places and a name in others,
/// as both `from` in `import { from } from 'x'`. `undefined` and
/// `constructor` are names nobody picks, so they count as keywords.
pub(super) const fn is_sometimes_a_name(kind: Kind) -> bool {
    kind.is_any_keyword()
        && !kind.is_reserved_keyword()
        && !matches!(kind, Kind::Undefined | Kind::Constructor)
}
