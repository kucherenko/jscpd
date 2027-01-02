//! The `>` of a source that does not parse.

use oxc_parser::Kind;

use super::kinds::RawToken;

/// The lexer gives every `>` alone, because in TypeScript `>>` can close two
/// type arguments, and the parser joins them where they are operators. Join
/// them back so `>=` and `>>` match a parsed file: `>` and `=` written
/// together always, two or three `>` when an operand follows them, as in
/// `a >> 2`; before `(`, `,`, `;` or `{` they stay type argument closers.
pub(super) fn join_right_angles(raw: Vec<RawToken>) -> Vec<RawToken> {
    let touching = |i: usize| raw[i].0 == raw[i - 1].1;
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let (start, _, kind) = raw[i];
        if kind != Kind::RAngle {
            out.push(raw[i]);
            i += 1;
            continue;
        }
        let mut n = 1;
        while n < 3 && i + n < raw.len() && raw[i + n].2 == Kind::RAngle && touching(i + n) {
            n += 1;
        }
        let next = raw.get(i + n).map(|t| t.2);
        let joined = if next == Some(Kind::Eq) && touching(i + n) {
            [Kind::GtEq, Kind::ShiftRightEq, Kind::ShiftRight3Eq]
                .get(n - 1)
                .map(|k| (*k, n + 1))
        } else if n > 1
            && next.is_some_and(|k| {
                matches!(
                    k,
                    Kind::Ident
                        | Kind::This
                        | Kind::Str
                        | Kind::NoSubstitutionTemplate
                        | Kind::TemplateHead
                ) || k.is_number()
            })
        {
            Some((
                if n == 2 {
                    Kind::ShiftRight
                } else {
                    Kind::ShiftRight3
                },
                n,
            ))
        } else {
            None
        };
        match joined {
            Some((kind, len)) => {
                out.push((start, raw[i + len - 1].1, kind));
                i += len;
            }
            None => {
                out.push(raw[i]);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds that the `>` of `source` are joined to, an operand after them
    /// when `operand`.
    fn joined(angles: usize, equals: bool, operand: bool) -> Vec<Kind> {
        let mut raw: Vec<RawToken> = (0..angles).map(|i| (i, i + 1, Kind::RAngle)).collect();
        let mut at = angles;
        if equals {
            raw.push((at, at + 1, Kind::Eq));
            at += 1;
        }
        if operand {
            raw.push((at + 1, at + 2, Kind::Ident));
        }
        join_right_angles(raw).into_iter().map(|t| t.2).collect()
    }

    #[test]
    fn angles_join_before_an_equals_sign_or_an_operand() {
        use Kind::*;
        assert_eq!(joined(1, true, false), [GtEq]);
        assert_eq!(joined(2, true, false), [ShiftRightEq]);
        assert_eq!(joined(3, true, false), [ShiftRight3Eq]);
        assert_eq!(joined(1, false, true), [RAngle, Ident]);
        assert_eq!(joined(2, false, true), [ShiftRight, Ident]);
        assert_eq!(joined(3, false, true), [ShiftRight3, Ident]);
    }

    #[test]
    fn angles_that_close_type_arguments_stay_alone() {
        assert_eq!(joined(2, false, false), [Kind::RAngle; 2]);
        // `> >` with a space between is no operator.
        let apart = vec![
            (0, 1, Kind::RAngle),
            (2, 3, Kind::RAngle),
            (4, 5, Kind::Ident),
        ];
        assert_eq!(join_right_angles(apart.clone()), apart);
    }
}
