// Regression test: a `/*` in a Go raw string opened a block comment that hid
// the rest of the file. Weak mode dropped the code there, the other modes
// compared it character by character.

use cpd_finder::orchestrate::{RunConfig, run};
use cpd_tokenizer::tokenizer::Mode;
use std::fs;

mod common;
use common::temp_dir;

const LOAD: &str = "
func load(path string) (*Config, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Errorf(\"read %s: %w\", path, err)
	}
	var config Config
	if err := json.Unmarshal(data, &config); err != nil {
		return nil, err
	}
	return &config, nil
}
";

fn count_clones(name: &str, mode: Mode, min_tokens: usize) -> usize {
    let dir = temp_dir("long-strings", name);
    for (file, usage) in [
        ("a.go", "const usage = `\n  a src/*.go\n`"),
        ("b.go", "var help = `\n  b 'docs/*'\n  b docs/*\n`"),
    ] {
        fs::write(dir.join(file), format!("package main\n\n{usage}\n{LOAD}")).unwrap();
    }
    let config = RunConfig {
        paths: vec![dir],
        min_tokens,
        min_lines: 5,
        mode,
        no_gitignore: true,
        ..Default::default()
    };
    run(&config).unwrap().clones.len()
}

#[test]
fn weak_mode_finds_a_clone_below_a_glob_in_a_raw_string() {
    assert_eq!(count_clones("weak", Mode::Weak, 50), 1);
}

#[test]
fn code_below_a_glob_in_a_raw_string_is_counted_in_tokens() {
    assert_eq!(count_clones("mild", Mode::Mild, 50), 1);
    // The function has fewer than 100 tokens, but more characters.
    assert_eq!(count_clones("mild-longer", Mode::Mild, 100), 0);
}
