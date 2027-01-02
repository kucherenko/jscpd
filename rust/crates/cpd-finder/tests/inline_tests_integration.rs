// Issue #1104: with --skip-inline-tests the tests inside a Rust file are
// neither compared nor counted.

use cpd_finder::orchestrate::{RunConfig, RunResult, run};
use std::path::Path;

mod common;

const TESTS: &str = r#"
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_line() {
        let text = "a=1\nb=2\nc=3";
        let pairs: Vec<_> = text.lines().filter_map(|l| l.split_once('=')).collect();
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], ("a", "1"));
        assert_eq!(pairs[2], ("c", "3"));
    }
}
"#;

fn scan(dir: &Path, skip_inline_tests: bool, similarity: Option<f64>) -> RunResult {
    run(&RunConfig {
        paths: vec![dir.to_path_buf()],
        min_tokens: 30,
        no_gitignore: true,
        skip_inline_tests,
        similarity,
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn a_file_counts_like_its_code_alone() {
    let dir = common::temp_dir("inline-tests", "statistics");
    let code = |name: &str| {
        let sums: String = (0..12)
            .map(|i| format!("    total += {name}[{i}] * {i};\n"))
            .collect();
        format!(
            "pub fn {name}({name}: &[u32]) -> u32 {{\n    let mut total = 0;\n{sums}    total\n}}\n"
        )
    };
    let write = |tests: &str| {
        for name in ["red", "blue"] {
            std::fs::write(dir.join(format!("{name}.rs")), code(name) + tests).unwrap();
        }
    };

    write("");
    let alone = scan(&dir, false, None);
    assert!(alone.clones.is_empty());

    write(TESTS);
    let all = scan(&dir, false, None);
    assert_eq!(all.clones.len(), 1);
    let skipped = scan(&dir, true, None);
    assert!(skipped.clones.is_empty());
    assert_eq!(skipped.statistics.total, alone.statistics.total);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lines_around_the_tests_count_as_if_they_met() {
    let dir = common::temp_dir("inline-tests", "between");
    let half = |name: &str, sign: char| {
        let sums: String = (0..8)
            .map(|i| format!("    total += values[{i}] {sign} {i};\n"))
            .collect();
        format!(
            "pub fn {name}(values: &[u32]) -> u32 {{\n    let mut total = 0;\n{sums}    total\n}}"
        )
    };
    let write = |tests: &str| {
        let code = format!("{}{tests}{}\n", half("first", '*'), half("second", '-'));
        std::fs::write(dir.join("a.rs"), &code).unwrap();
        std::fs::write(dir.join("b.rs"), &code).unwrap();
    };

    write("\n\n");
    let alone = scan(&dir, false, None);
    assert_eq!(alone.clones.len(), 1);

    write(TESTS);
    let skipped = scan(&dir, true, None);
    assert_eq!(skipped.clones.len(), 1);
    assert_eq!(skipped.statistics.total, alone.statistics.total);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_with_nothing_but_tests_is_not_analyzed() {
    let dir = common::temp_dir("inline-tests", "only-tests");
    for name in ["a.rs", "b.rs"] {
        std::fs::write(dir.join(name), TESTS).unwrap();
    }
    assert_eq!(scan(&dir, false, None).clones.len(), 1);
    let skipped = scan(&dir, true, Some(0.8));
    assert!(skipped.clones.is_empty());
    assert!(skipped.sources.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}
