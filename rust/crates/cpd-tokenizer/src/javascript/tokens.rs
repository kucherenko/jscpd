//! How the parser, the lexer and the fallback make a token.

use cpd_core::models::{Token, TokenKind};

use crate::line_index::LineIndex;
use crate::markers::between_markers;

/// Makes the tokens of one source.
pub(super) struct TokenMaker<'s> {
    source: &'s str,
    lines: LineIndex,
    ignored: Vec<[usize; 2]>,
}

impl<'s> TokenMaker<'s> {
    pub(super) fn new(source: &'s str) -> Self {
        Self {
            source,
            lines: LineIndex::new(source.as_bytes()),
            ignored: between_markers(source),
        }
    }

    /// The token of the bytes from `start` to `end`. It is of `kind`, unless
    /// it stands between `jscpd:ignore` markers.
    #[inline]
    pub(super) fn token(
        &self,
        start: usize,
        end: usize,
        kind: impl FnOnce() -> TokenKind,
    ) -> Token {
        let ignored = self
            .ignored
            .iter()
            .any(|[from, to]| start < *to && end > *from);
        Token {
            kind: if ignored { TokenKind::Ignore } else { kind() },
            value: self.source[start..end].to_string(),
            start: self.lines.location(start),
            end: self.lines.location(end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_knows_its_place_and_its_region() {
        let source = "a\n/* jscpd:ignore-start */ b /* jscpd:ignore-end */ c";
        let maker = TokenMaker::new(source);
        let at = |text: &str| {
            let start = source.find(text).unwrap() + 1;
            maker.token(start, start + 1, || TokenKind::Identifier)
        };
        let (b, c) = (at(" b "), at(" c"));
        assert_eq!((b.kind, b.value.as_str()), (TokenKind::Ignore, "b"));
        assert_eq!((c.kind, c.value.as_str()), (TokenKind::Identifier, "c"));
        assert_eq!((b.start.line, b.start.column), (2, 25));
        assert_eq!(b.end.offset, b.start.offset + 1);
    }
}
