//! Names that are keywords elsewhere, as both `from` in
//! `import { from } from 'x'`. In a parsed source the syntax tree tells them, in
//! one that does not parse the tokens around them do.

use oxc_ast::AstKind;
use oxc_ast::ast::Program;
use oxc_ast_visit::Visit;
use oxc_parser::Kind;

use super::kinds::{RawToken, is_sometimes_a_name};

/// The starts of the names in a program that are keywords elsewhere, sorted.
#[derive(Default)]
pub(super) struct KeywordNames(Vec<u32>);

impl KeywordNames {
    pub(super) fn of(program: &Program) -> Self {
        let mut names = Self::default();
        names.visit_program(program);
        names.0.sort_unstable();
        names
    }

    /// Whether one of the names starts at byte `start`.
    pub(super) fn has(&self, start: u32) -> bool {
        self.0.binary_search(&start).is_ok()
    }
}

impl<'a> Visit<'a> for KeywordNames {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        let (name, span) = match kind {
            AstKind::IdentifierName(it) => (it.name.as_str(), it.span),
            AstKind::IdentifierReference(it) => (it.name.as_str(), it.span),
            AstKind::BindingIdentifier(it) => (it.name.as_str(), it.span),
            AstKind::LabelIdentifier(it) => (it.name.as_str(), it.span),
            AstKind::JSXIdentifier(it) => (it.name.as_str(), it.span),
            _ => return,
        };
        if is_sometimes_a_name(Kind::match_keyword(name)) {
            self.0.push(span.start);
        }
    }
}

/// Whether the token at `i` of a source without a syntax tree is a name that
/// is a keyword elsewhere, by the tokens around it.
pub(super) fn reads_as_name(raw: &[RawToken], i: usize) -> bool {
    let kind_at = |i: usize| raw.get(i).map_or(Kind::Eof, |t| t.2);
    let (kind, next) = (kind_at(i), kind_at(i + 1));
    if !is_sometimes_a_name(kind) {
        return false;
    }
    if i > 0 && matches!(kind_at(i - 1), Kind::Dot | Kind::QuestionDot) {
        // `import.meta` and `new.target` are keywords.
        return i == 1 || !matches!(kind_at(i - 2), Kind::Import | Kind::New);
    }
    match (kind, next) {
        (
            Kind::Any
            | Kind::BigInt
            | Kind::Boolean
            | Kind::Intrinsic
            | Kind::Never
            | Kind::Number
            | Kind::Object
            | Kind::String
            | Kind::Symbol
            | Kind::Unknown,
            _,
        ) => type_reads_as_name(raw, i),
        (Kind::Async, Kind::LParen) => !opens_arrow_parameters(raw, i + 1),
        (Kind::KeyOf, Kind::LParen) => false,
        (Kind::As | Kind::Satisfies | Kind::Is | Kind::Of, Kind::LParen | Kind::LAngle) => {
            i > 0 && !ends_an_expression(kind_at(i - 1))
        }
        // `from[0]` and `from * 2`, but `get [a]() {}` and `async *a() {}`.
        (
            Kind::From | Kind::Type | Kind::Source | Kind::Target | Kind::Out | Kind::Module,
            Kind::LBrack,
        )
        | (Kind::From | Kind::Of | Kind::Source | Kind::Target, Kind::Star) => true,
        // A keyword stands before what it applies to, a name before an
        // operator, one spelled as a word included.
        (
            _,
            Kind::As
            | Kind::From
            | Kind::In
            | Kind::Instanceof
            | Kind::Is
            | Kind::Of
            | Kind::Satisfies,
        ) => true,
        (
            _,
            Kind::Ident
            | Kind::PrivateIdentifier
            | Kind::LBrack
            | Kind::LCurly
            | Kind::Star
            | Kind::TemplateHead
            | Kind::NoSubstitutionTemplate,
        ) => false,
        _ => !next.is_any_keyword() && !next.is_literal(),
    }
}

/// Whether the name of a type, such as `string`, at `i` is a name of the
/// code: `const string = 1`, `f(string)`. Where both are possible, as in
/// `[string, number]`, it is taken for the type.
fn type_reads_as_name(raw: &[RawToken], i: usize) -> bool {
    let kind_at = |i: usize| raw.get(i).map_or(Kind::Eof, |t| t.2);
    let next = kind_at(i + 1);
    let Some(before) = i.checked_sub(1).map(kind_at) else {
        return false;
    };
    if matches!(next, Kind::Dot | Kind::QuestionDot | Kind::LParen) {
        return true;
    }
    match before {
        Kind::Const
        | Kind::Let
        | Kind::Var
        | Kind::Function
        | Kind::Return
        | Kind::LCurly
        | Kind::Typeof
        | Kind::Bang => true,
        Kind::LParen => !matches!(next, Kind::Pipe | Kind::Amp | Kind::LBrack),
        Kind::Comma => matches!(next, Kind::Colon | Kind::Eq | Kind::RParen | Kind::RCurly),
        Kind::Semicolon => matches!(next, Kind::Colon | Kind::Eq),
        _ => false,
    }
}

/// Whether the `(` at `open` starts the parameters of an arrow function. One
/// that is not closed near by, as at the end of a chunk, is taken for it.
fn opens_arrow_parameters(raw: &[RawToken], open: usize) -> bool {
    let mut depth = 0usize;
    for (i, token) in raw.iter().enumerate().skip(open).take(512) {
        match token.2 {
            Kind::LParen => depth += 1,
            Kind::RParen => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return raw
                .get(i + 1)
                .is_some_and(|t| matches!(t.2, Kind::Arrow | Kind::Colon));
        }
    }
    true
}

/// Whether an expression can end with a token of `kind`, so that a word
/// after it is an operator (`a as B`) and not a name (`f(as)`).
const fn ends_an_expression(kind: Kind) -> bool {
    kind.is_literal()
        || matches!(
            kind,
            Kind::Ident
                | Kind::PrivateIdentifier
                | Kind::This
                | Kind::Super
                | Kind::Undefined
                | Kind::NoSubstitutionTemplate
                | Kind::TemplateTail
                | Kind::RParen
                | Kind::RBrack
                | Kind::RCurly
                | Kind::Star
        )
        || is_sometimes_a_name(kind)
}

#[cfg(test)]
mod tests {
    use crate::tokenizer::testing::{det, hashes, names};
    use crate::tokenizer::{Mode, TokenizeOptions};

    #[test]
    fn a_name_that_is_a_keyword_elsewhere_is_renamed() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let code = |name: &str| {
            format!(
                "const [{name}, b] = f(a.{name});\nfor (const {name} of c) g({{ {name}, d: {name} + 1 }});\n"
            )
        };
        for format in ["javascript", "typescript", "jsx", "tsx"] {
            let renamed = hashes(&det(&code("start"), format, &opts));
            // The last three are keywords in other languages only.
            for name in [
                "from", "of", "as", "type", "get", "set", "async", "source", "target", "meta",
                "module", "require", "symbol", "object", "string", "number", "end", "match", "ref",
            ] {
                assert_eq!(
                    hashes(&det(&code(name), format, &opts)),
                    renamed,
                    "{format}: {name}"
                );
            }
        }
        let a = det("const a = <Field type={b} />;", "tsx", &opts);
        let b = det("const a = <Field size={b} />;", "tsx", &opts);
        assert_eq!(hashes(&a), hashes(&b), "a JSX attribute is a name");
    }

    #[test]
    fn a_keyword_that_is_a_name_elsewhere_is_kept() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        for (a, b) in [
            ("let a: string;", "let a: number;"),
            ("let a: string;", "let a: B;"),
            ("a as B;", "a satisfies B;"),
            ("a as const;", "a as B;"),
            (
                "({ get a() { return 1; } });",
                "({ async a() { return 1; } });",
            ),
            ("for (const a of b) c();", "for (const a in b) c();"),
            ("class A { readonly b = 1 }", "class A { static b = 1 }"),
            ("class A { constructor() {} }", "class A { start() {} }"),
            ("f(undefined);", "f(a);"),
        ] {
            assert_ne!(
                hashes(&det(a, "typescript", &opts)),
                hashes(&det(b, "typescript", &opts)),
                "{a} / {b}"
            );
        }
        let code = "import { from } from 'a';\nimport.meta.url;";
        let texts: Vec<&str> = names(code, "typescript", &opts)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert_eq!(texts, ["from", "url"], "only the imported `from`");
    }

    #[test]
    fn a_fragment_renames_the_names_its_source_does() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        // The tail of one function and the head of the next, which the parser
        // gives up on.
        let fragment = "  const { type, end } = await import(from);\n  return { get: b.get(type), of: end as string, meta: import.meta };\n}\n\nexport async function g(source: string) {\n  for (const target of source) if (target in set) set.type = target;\n";
        let source = format!("async function f(from, b) {{\n{fragment}}}\n");
        let whole = hashes(&det(&source, "typescript", &opts));
        let part = hashes(&det(fragment, "typescript", &opts));
        assert!(part.len() > 60, "{}", part.len());
        assert!(whole.windows(part.len()).any(|w| w == part));
    }

    #[test]
    fn a_word_in_a_fragment_is_the_name_it_is_in_its_source() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        for code in [
            "async(value);",
            "a = async (x) => x;",
            "a = async (x: B): Promise<C> => x;",
            "const string = 1; use(string);",
            "function f(object: object, symbol = 1) { return object; }",
            "const a = { string, number: 1, object };",
            "if (typeof string !== 'string' || !object) f(a, string);",
            "const a = from[b] * from * c + out[0];",
            "const a = of(b); for (const c of (d)) f(of(c));",
            "type A = keyof (B);",
            "const a = b as (C);",
            "const a = 3 as 2;",
            "if (!satisfies(a, b)) f();",
            "let a: [string, number]; let b: Map<string, number>;",
            "class A { get [b]() { return 1; } async *c() {} }",
        ] {
            // The parser gives up on the first `}`.
            let fragment = format!("}}\n{code}\n");
            let whole = hashes(&det(
                &format!("function f() {{\n{fragment}"),
                "typescript",
                &opts,
            ));
            let part = hashes(&det(&fragment, "typescript", &opts));
            assert!(whole.ends_with(&part), "{code}");
        }
    }
}
