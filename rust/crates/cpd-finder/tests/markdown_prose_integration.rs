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
        md_sources.iter().all(|s| s.tokens > 0),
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

// Issue #1004: with --no-prose only the code of a Markdown file counts.
#[test]
fn no_prose_leaves_prose_only_files_out() {
    let result = run(&RunConfig {
        no_prose: true,
        ..config(vec![fixtures("markdown_prose")], vec![])
    })
    .unwrap();

    assert!(
        result.sources.iter().all(|s| s.format != "markdown"),
        "a file of prose only has nothing to analyze"
    );
    assert!(
        result.clones.iter().all(|c| c.format != "markdown"),
        "copied prose must not be reported"
    );
    assert!(
        result.clones.iter().any(|c| c.format == "txt"),
        "only Markdown prose is left out"
    );
}

#[test]
fn no_prose_keeps_code_fences_and_front_matter() {
    let dir = common::temp_dir("markdown-prose", "no-prose-blocks");
    let front_matter = (0..12)
        .map(|i| format!("key{i}: value number {i}\n"))
        .collect::<String>();
    let page = |prose: &str| {
        format!(
            "---\n{front_matter}---\n\n{prose}\n```javascript\n{}```\n\n{prose}",
            common::duplicate_js()
        )
    };
    let prose = "The same words in both files, long enough to be a clone of its own.\n".repeat(8);
    std::fs::write(dir.join("a.md"), page(&prose)).unwrap();
    std::fs::write(dir.join("b.md"), page(&prose)).unwrap();

    let scan = |no_prose: bool| {
        run(&RunConfig {
            no_prose,
            ..config(vec![dir.clone()], vec![])
        })
        .unwrap()
    };
    let formats = |result: &cpd_finder::orchestrate::RunResult| {
        let mut formats: Vec<_> = result.clones.iter().map(|c| c.format.clone()).collect();
        formats.sort();
        formats.dedup();
        formats
    };

    let all = scan(false);
    assert_eq!(formats(&all), ["javascript", "markdown", "yaml"]);
    let code = scan(true);
    assert_eq!(formats(&code), ["javascript", "yaml"]);

    for format in ["javascript", "yaml"] {
        let fragments = |result: &cpd_finder::orchestrate::RunResult| -> Vec<_> {
            result
                .clones
                .iter()
                .filter(|c| c.format == format)
                .map(|c| (c.fragment_a.start.line, c.fragment_a.end.line))
                .collect()
        };
        assert_eq!(fragments(&code), fragments(&all), "{format} clones");
        assert_eq!(
            code.statistics.formats[format].lines, all.statistics.formats[format].lines,
            "{format} lines"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With --no-prose a page counts as the same page without its prose does in a
/// full scan.
#[test]
fn no_prose_counts_a_page_like_its_code_alone() {
    let dir = common::temp_dir("markdown-prose", "no-prose-statistics");
    let keys = (0..12)
        .map(|i| format!("key{i}: value number {i}\n"))
        .collect::<String>();
    let front_matter = format!("---\n{keys}---\n");
    let fence = format!("```javascript\n{}```\n", common::duplicate_js());
    let comments = "# A comment after the code.\n".repeat(10);
    let statements = (0..10)
        .map(|i| format!("value_{i} = {i} + offset\n"))
        .collect::<String>();
    let short_label = format!("```py\n{statements}{comments}```\n");
    let titled = format!("```js title=\"a.js\"\n{}```\n", common::duplicate_js());
    let partly_ignored = format!(
        "```python\n{statements}# jscpd:ignore-start\nskipped = 1\n# jscpd:ignore-end\n```\n"
    );
    let total = |page: &str, no_prose: bool, mode: Mode| {
        for name in ["a.md", "b.md"] {
            std::fs::write(dir.join(name), page).unwrap();
        }
        let result = run(&RunConfig {
            no_prose,
            mode,
            ..config(vec![dir.clone()], vec![])
        })
        .unwrap();
        result.statistics.total
    };

    let many_lines = "Many lines of documentation.\n\n".repeat(30);
    let in_a_list = format!(
        "1. A fence in a list item is prose:\n\n   ```javascript\n   {}\n   ```\n",
        common::duplicate_js().replace('\n', "\n   ")
    );
    let ignored =
        "<!-- jscpd:ignore-start -->\n```css\n.a { color: red; }\n```\n<!-- jscpd:ignore-end -->\n";
    for code in [
        &[&*front_matter][..],
        &[&fence],
        &[&short_label],
        &[&titled],
        &[&front_matter, &fence],
        &[&partly_ignored, &fence],
    ] {
        // Not Mode::Strict: a full scan then compares the blank lines it puts in
        // the place of the blocks, as prose.
        for mode in [Mode::Mild, Mode::Weak] {
            let expected = total(&code.concat(), false, mode);
            assert!(expected.percentage > 0.0);
            assert_eq!(total(&code.concat(), true, mode), expected, "no prose");
            for prose in ["One line.\n", &many_lines, &in_a_list, ignored] {
                let page = code
                    .iter()
                    .map(|block| format!("{block}\n{prose}\n"))
                    .collect::<String>();
                assert_eq!(total(&page, true, mode), expected, "{mode:?}: {page}");
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_prose_leaves_a_fence_of_markdown_out() {
    let dir = common::temp_dir("markdown-prose", "no-prose-md-fence");
    let sample = "A sample document inside a fence, copied word for word.\n".repeat(6);
    for name in ["a.md", "b.md"] {
        let page = format!(
            "```md\n{sample}```\n\n```javascript\n{}```\n",
            common::duplicate_js()
        );
        std::fs::write(dir.join(name), page).unwrap();
    }
    let result = run(&RunConfig {
        no_prose: true,
        ..config(vec![dir.clone()], vec![])
    })
    .unwrap();

    assert!(result.clones.iter().all(|c| c.format == "javascript"));
    let rows = &result.statistics.formats;
    assert_eq!(rows["markdown"].sources, 2);
    assert_eq!(rows["markdown"].tokens, rows["javascript"].tokens);
    std::fs::remove_dir_all(&dir).unwrap();
}
