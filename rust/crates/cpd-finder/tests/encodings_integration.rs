// Regression test: a file that is not UTF-8 was left out of the scan without
// a word, so two copies of it gave 0 clones and passed any threshold.

use cpd_finder::orchestrate::{RunConfig, RunResult, run};
use std::fs;

mod common;
use common::{duplicate_js, temp_dir};

fn scan(name: &str, files: &[(&str, Vec<u8>)], max_lines: Option<usize>) -> RunResult {
    let dir = temp_dir("encodings", name);
    for (file, bytes) in files {
        fs::write(dir.join(file), bytes).unwrap();
    }
    run(&RunConfig {
        paths: vec![dir],
        min_tokens: 30,
        max_lines,
        no_gitignore: true,
        ..Default::default()
    })
    .unwrap()
}

/// The code below a comment of `word`, in bytes of an older encoding.
fn below(word: &[u8]) -> Vec<u8> {
    [b"// ", word, b"\n", duplicate_js().as_bytes()].concat()
}

fn utf16(text: &str) -> Vec<u8> {
    let marked = format!("\u{feff}{text}");
    marked.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_file_in_an_older_encoding_is_scanned() {
    for (name, word) in [
        ("windows-1252", &b"Gr\xF6\xDFe"[..]),
        ("windows-1251", b"\xD6\xE5\xED\xE0"),
        ("shift-jis", b"\x92l\x92i"),
    ] {
        let found = scan(
            name,
            &[("a.js", below(word)), ("b.js", below(b"size"))],
            None,
        );
        assert_eq!(found.clones.len(), 1, "{name}");
        assert_eq!(found.statistics.total.sources, 2, "{name}");
        let clone = &found.clones[0];
        assert_eq!(clone.fragment_a.start.line, 2, "{name}");
        assert_eq!(clone.fragment_b.start.line, 2, "{name}");
    }
}

#[test]
fn a_utf16_file_is_a_clone_of_its_utf8_copy() {
    let code = duplicate_js();
    let lines = code.lines().count();
    let files = [("a.js", utf16(code)), ("b.js", code.as_bytes().to_vec())];
    let found = scan("utf16", &files, Some(lines));
    assert_eq!(found.clones.len(), 1);
    assert_eq!(found.skipped.too_long, Vec::<String>::new());
    // The size of a file is that on disk.
    let mut sizes: Vec<u64> = found.sources.iter().map(|source| source.bytes).collect();
    sizes.sort();
    assert_eq!(sizes, [code.len() as u64, utf16(code).len() as u64]);
}

#[test]
fn strings_that_differ_in_an_older_encoding_are_no_clone() {
    // A list of Cyrillic words of the same lengths, in windows-1251.
    let list = |first: u8| -> Vec<u8> {
        (0..20u8)
            .flat_map(|i| [b"add('", &[first + i, first + i + 1][..], b"');\n"].concat())
            .collect()
    };
    let files = |other| [("a.js", list(0xC0)), ("b.js", list(other))];
    assert_eq!(scan("same", &files(0xC0), None).clones.len(), 1);
    assert_eq!(scan("differ", &files(0xE0), None).clones.len(), 0);
}

#[test]
fn a_binary_file_is_left_out() {
    let video = [&b"\x47\x40\x00\x10\xFF\n"[..]; 200].concat();
    let found = scan("binary", &[("a.ts", video.clone()), ("b.ts", video)], None);
    assert_eq!(found.statistics.total.sources, 0);
}
