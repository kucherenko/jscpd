//! Annotations and decorators, which `--ignore-annotations` leaves out.

use cpd_core::models::{Token, TokenKind};

use super::{NameRules, is_common_keyword};

/// Formats where `@Name` / `@Name(...)` means an annotation or decorator.
/// Elsewhere (`Ruby`, `Perl`, `T-SQL`, `Razor`, `CSS`) `@` prefixes variables
/// or directives and must not be dropped.
pub fn strips_annotations(format: &str) -> bool {
    matches!(
        format,
        "javascript"
            | "typescript"
            | "jsx"
            | "tsx"
            | "java"
            | "kotlin"
            | "scala"
            | "groovy"
            | "python"
            | "dart"
            | "swift"
            | "blood"
    )
}

/// Flag `@Name`, `@a.b.Name` and `@Name(...)` token runs so the detection
/// path drops them (issue #998). Whitespace tokens inside a run are tolerated
/// only between the name and its argument list. Returns one flag per token,
/// or an empty vector when nothing matched.
pub(super) fn mark_annotations(tokens: &[Token], format: &str) -> Vec<bool> {
    // `@inline` and `@export` are attributes of Blood.
    let any_name = format == "blood" || NameRules::of(format).own_keywords;
    let n = tokens.len();
    let mut i = 0;
    let mut flags: Vec<bool> = Vec::new();
    while i < n {
        // `@` followed by an identifier — but never by a keyword: Java's
        // `@interface Name { … }` declares an annotation type rather than
        // applying one, and the generic tokenizer reports `interface` as an
        // identifier.
        let starts_annotation = tokens[i].value == "@"
            && tokens[i].kind != TokenKind::Ignore
            && tokens.get(i + 1).is_some_and(|t| {
                t.kind == TokenKind::Identifier && (any_name || !is_common_keyword(&t.value))
            });
        if !starts_annotation {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + 2;
        while j + 1 < n && tokens[j].value == "." && tokens[j + 1].kind == TokenKind::Identifier {
            j += 2;
        }
        let mut k = j;
        while k < n && tokens[k].kind == TokenKind::Whitespace {
            k += 1;
        }
        if k < n && tokens[k].value == "(" {
            let mut depth = 0usize;
            j = k;
            while j < n {
                match tokens[j].value.as_str() {
                    "(" => depth += 1,
                    ")" => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        if flags.is_empty() {
            flags = vec![false; n];
        }
        for flag in &mut flags[start..j] {
            *flag = true;
        }
        i = j;
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::testing::{det, hashes};
    use crate::tokenizer::{Mode, TokenizeOptions};

    #[test]
    fn a_dropped_annotation_leaves_the_name_before_it_alone() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        opts.ignore_annotations = true;
        let code = "def f(self):\n    return result\n@staticmethod\ndef g():\n    return result\n";
        let tokens = det(code, "python", &opts);
        let results: Vec<_> = tokens
            .iter()
            .filter(|t| &code[t.range[0]..t.range[1]] == "result")
            .collect();
        assert_eq!(results.len(), 2);
        // The decorator salts the raw hash of the `result` before it.
        assert_ne!(results[0].raw_hash, results[1].raw_hash);
        assert_eq!(results[0].name, results[1].name);
    }

    #[test]
    fn a_decorator_can_have_the_name_of_a_keyword_of_another_language() {
        for ignore_identifiers in [false, true] {
            let mut opts = TokenizeOptions::new(Mode::Mild);
            opts.ignore_annotations = true;
            opts.ignore_identifiers = ignore_identifiers;
            let plain = hashes(&det("class A {}", "typescript", &opts));
            for name in ["Component", "end", "match", "ref"] {
                let code = format!("@{name} class A {{}}");
                assert_eq!(hashes(&det(&code, "typescript", &opts)), plain, "{name}");
            }
        }
    }

    #[test]
    fn ignore_annotations_drops_decorators_in_listed_formats_only() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_annotations = true;
        let plain = det("class A { m() { return 1; } }", "typescript", &opts);
        let decorated = det(
            "@Component({ selector: 'a' })\nclass A { @Input() m() { return 1; } }",
            "typescript",
            &opts,
        );
        assert_eq!(hashes(&plain), hashes(&decorated));
        // the token before an inner annotation carries a salted raw hash
        assert!(decorated.iter().any(|t| t.raw_hash != t.hash));

        let java_a = det(
            "class A {\n  @Override\n  int f() { return 1; }\n}",
            "java",
            &opts,
        );
        let java_b = det(
            "class A {\n  @Deprecated\n  int f() { return 1; }\n}",
            "java",
            &opts,
        );
        assert_eq!(hashes(&java_a), hashes(&java_b));
        assert_ne!(
            java_a.iter().map(|t| t.raw_hash).collect::<Vec<_>>(),
            java_b.iter().map(|t| t.raw_hash).collect::<Vec<_>>(),
            "different annotations must leave different raw hashes"
        );

        // `@interface` declares an annotation type; it is not an annotation use
        let decl = "public @interface Marker {\n  String value() default \"\";\n}";
        let stripped = det(decl, "java", &opts);
        let untouched = det(decl, "java", &TokenizeOptions::new(Mode::Mild));
        assert_eq!(hashes(&stripped), hashes(&untouched));

        // Ruby instance variables use `@` and must survive
        let ruby = det("@count = 1", "ruby", &opts);
        assert!(strips_annotations("kotlin"));
        assert!(!strips_annotations("ruby"));
        assert_eq!(
            ruby.len(),
            det("@count = 1", "ruby", &TokenizeOptions::new(Mode::Mild)).len()
        );
    }
}
