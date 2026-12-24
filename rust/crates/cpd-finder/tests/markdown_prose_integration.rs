// Regression tests for https://github.com/kucherenko/jscpd/issues/883:
// prose-only Markdown files (no code fences) were silently dropped — they
// never counted as analyzed and `-f markdown` matched 0 files.

use cpd_finder::orchestrate::{RunConfig, run};
use cpd_tokenizer::tokenizer::Mode;
use std::path::PathBuf;

mod common;
use common::fixtures;

fn config(paths: Vec<PathBuf>, formats: Vec<String>) -> RunConfig {
    RunConfig {
        paths,
        min_tokens: 20,
        min_lines: 2,
        mode: Mode::Mild,
        formats,
        no_gitignore: true,
        ..Default::default()
    }
}

#[test]
fn autodetect_analyzes_prose_markdown_files() {
    let result = run(&config(vec![fixtures("markdown_prose")], vec![])).unwrap();

    let md_sources: Vec<_> = result
        .sources
        .iter()
        .filter(|s| s.format == "markdown")
        .collect();
    assert_eq!(
        md_sources.len(),
        2,
        "both prose-only .md files must be analyzed during autodetect"
    );
    assert!(
        md_sources.iter().all(|s| !s.tokens.is_empty()),
        "prose-only markdown must produce display tokens"
    );

    assert!(
        result.clones.iter().any(|c| c.format == "markdown"),
        "identical prose-only .md pair must be reported as a markdown clone"
    );
    assert!(
        result.clones.iter().any(|c| c.format == "txt"),
        "the identical .txt pair must still be detected alongside markdown"
    );
}

#[test]
fn markdown_format_filter_matches_prose_markdown_files() {
    let result = run(&config(
        vec![fixtures("markdown_prose")],
        vec!["markdown".to_string()],
    ))
    .unwrap();

    assert_eq!(
        result
            .sources
            .iter()
            .filter(|s| s.format == "markdown")
            .count(),
        2,
        "-f markdown must analyze prose-only .md files"
    );
    assert!(
        result.sources.iter().all(|s| s.format == "markdown"),
        "-f markdown must not pick up the .txt files"
    );
    assert!(
        result.clones.iter().any(|c| c.format == "markdown"),
        "identical prose-only .md pair must be reported as a clone with -f markdown"
    );
}

#[test]
fn embedded_code_fences_detected_as_sub_format_clones() {
    let result = run(&config(vec![fixtures("markdown_embedded")], vec![])).unwrap();

    assert_eq!(
        result
            .sources
            .iter()
            .filter(|s| s.format == "markdown")
            .count(),
        2,
        "both fence-bearing .md files must be analyzed"
    );
    assert!(
        result.clones.iter().any(|c| c.format == "javascript"),
        "identical javascript fences in two .md files must be reported as a javascript clone"
    );
    assert!(
        !result.clones.iter().any(|c| c.format == "markdown"),
        "differing prose must not be reported as a markdown clone"
    );
}

// Issue #1403: identical table layouts do not make different prose clones.
#[test]
fn ignore_identifiers_keeps_markdown_prose_words() {
    use cpd_core::models::CloneKind;
    let dir = common::temp_dir("markdown-prose", "ignore-identifiers");
    let tables = r#"# Webhooks

## order.created

| Field | Type |
| --- | --- |
| `order_id` | string |
| `customer_id` | string |
| `total` | number |
| `currency` | string |
| `placed_at` | date |

## refund.issued

| Field | Type |
| --- | --- |
| `refund_id` | string |
| `charge_id` | string |
| `amount` | number |
| `reason` | string |
| `issued_at` | date |
"#;
    let distinct = dir.join("webhooks.md");
    std::fs::write(&distinct, tables).unwrap();
    let duplicate = dir.join("copy.md");
    std::fs::write(&duplicate, tables).unwrap();

    let code = |name: &str, list: &str, sum: &str| {
        format!(
            "```javascript\nfunction {name}({list}, rate) {{\n  let {sum} = 0;\n  for (const it of {list}) {{\n    {sum} += it.price * it.quantity;\n  }}\n  const tax = {sum} * rate;\n  return {{ {sum}, tax, total: {sum} + tax }};\n}}\n```\n"
        )
    };
    let first = dir.join("first.md");
    let second = dir.join("second.md");
    std::fs::write(&first, code("cartTotal", "items", "subtotal")).unwrap();
    std::fs::write(&second, code("basketTotal", "entries", "net")).unwrap();

    let scan = |paths: Vec<PathBuf>, ignore_identifiers: bool, blind_identifiers: bool| {
        run(&RunConfig {
            paths,
            ignore_identifiers,
            blind_identifiers,
            no_gitignore: true,
            ..Default::default()
        })
        .unwrap()
        .clones
    };

    assert!(scan(vec![distinct.clone()], false, false).is_empty());
    assert!(scan(vec![first.clone(), second.clone()], false, false).is_empty());
    for blind in [false, true] {
        let different_tables = scan(vec![distinct.clone()], true, blind);
        assert!(different_tables.is_empty(), "{different_tables:?}");
        let copied_tables = scan(vec![distinct.clone(), duplicate.clone()], true, blind);
        assert!(
            copied_tables
                .iter()
                .any(|c| c.format == "markdown" && c.kind == CloneKind::Exact)
        );
        assert!(copied_tables.iter().all(|c| c.kind == CloneKind::Exact));
        let code_clones = scan(vec![first.clone(), second.clone()], true, blind);
        assert!(
            code_clones
                .iter()
                .any(|c| c.format == "javascript" && c.kind == CloneKind::Renamed)
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
