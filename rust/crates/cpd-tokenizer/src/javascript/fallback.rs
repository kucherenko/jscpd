//! The last resort for a source that neither the parser nor the lexer reads.

use cpd_core::models::{Token, TokenKind};

use super::tokens::TokenMaker;

/// Words and single characters, without their kind. Never panics.
pub(super) fn tokenize(source: &str) -> Vec<Token> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let maker = TokenMaker::new(source);
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(first) = source[at..].chars().next() {
        let len = match is_word(first) {
            true => source[at..]
                .find(|c| !is_word(c))
                .unwrap_or(source.len() - at),
            false => first.len_utf8(),
        };
        if !first.is_whitespace() {
            tokens.push(maker.token(at, at + len, || TokenKind::Other));
        }
        at += len;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_splits_into_words_and_characters() {
        let tokens = tokenize("a_1+=$b\u{a0}\u{e9}t\u{e9}`\n");
        let values: Vec<&str> = tokens.iter().map(|t| t.value.as_str()).collect();
        assert_eq!(values, ["a_1", "+", "=", "$b", "\u{e9}t\u{e9}", "`"]);
        assert!(tokens.iter().all(|t| t.kind == TokenKind::Other));
    }
}
