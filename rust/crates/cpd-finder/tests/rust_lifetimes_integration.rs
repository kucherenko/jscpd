// Regression test: the generic tokenizer read a Rust lifetime such as `'a` as
// the start of a string, which hid the names and comments after it.

use cpd_finder::orchestrate::{RunConfig, run};
use cpd_tokenizer::tokenizer::Mode;
use std::fs;

mod common;
use common::temp_dir;

const PARSER: &str = r#"impl<'a> Parser<'a> {
    pub fn pair(&self, prefix: &'a str) -> Option<(&'a str, &'a str)> { // first
        let rest = self.source.strip_prefix(prefix)?;
        rest.split_once(self.delimiter)
    }

    pub fn suffix(&self, prefix: &'a str) -> Option<&'a str> { // second
        self.source.strip_prefix(prefix)
    }
}
"#;

fn count_clones(name: &str, copy: &str, config: RunConfig) -> usize {
    let dir = temp_dir("rust-lifetimes", name);
    fs::write(dir.join("a.rs"), PARSER).unwrap();
    fs::write(dir.join("b.rs"), copy).unwrap();
    let config = RunConfig {
        paths: vec![dir],
        min_tokens: 50,
        min_lines: 5,
        no_gitignore: true,
        ..config
    };
    run(&config).unwrap().clones.len()
}

#[test]
fn a_copy_with_other_names_is_a_renamed_clone() {
    let copy = PARSER
        .replace("'a", "'input")
        .replace("prefix: ", "tag: ")
        .replace("(prefix)", "(tag)");
    let config = RunConfig {
        ignore_identifiers: true,
        ..Default::default()
    };
    assert_eq!(count_clones("renamed", &copy, config), 1);
}

#[test]
fn weak_mode_ignores_a_comment_after_a_lifetime() {
    let copy = PARSER
        .replace("// first", "// one")
        .replace("// second", "// two");
    let config = RunConfig {
        mode: Mode::Weak,
        ..Default::default()
    };
    assert_eq!(count_clones("comments", &copy, config), 1);
}
