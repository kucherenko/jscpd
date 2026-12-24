//! The responses a recording of `--har` holds more than once, in the console
//! reporters and the `ai` report. The JSON report writes every one of them
//! under `repeatedResponses`.

use crate::shared::Style;
use crate::summary_render::human_size;
use cpd_core::repeats::RepeatedResponse;

/// The entries the console lists; the JSON report has them all.
const SHOWN: usize = 10;

/// The console block:
///
/// ```text
/// Repeated responses:
///   4x cdn.example.com/lib.js, 120.5K each, 241.0K over the network
///   2x example.com/a.css and 1 more URL, 8.0K each
///   and 3 more
/// ```
pub fn print_repeats(repeats: &[RepeatedResponse], style: &Style) {
    if repeats.is_empty() {
        return;
    }
    println!();
    println!("{}", style.bold("Repeated responses:"));
    for line in lines(repeats) {
        println!("  {line}");
    }
}

/// The `ai` lines: the same entries without the indent.
pub fn print_repeats_compact(repeats: &[RepeatedResponse], style: &Style) {
    println!("{}", style.bold("Repeated responses:"));
    for line in lines(repeats) {
        println!("{line}");
    }
}

fn lines(repeats: &[RepeatedResponse]) -> Vec<String> {
    let mut lines: Vec<String> = repeats.iter().take(SHOWN).map(line).collect();
    if repeats.len() > SHOWN {
        lines.push(format!("and {} more", repeats.len() - SHOWN));
    }
    lines
}

fn line(repeat: &RepeatedResponse) -> String {
    let mut line = format!("{}x ", repeat.count);
    if let Some(first) = repeat.files.first() {
        line.push_str(first);
    }
    match repeat.files.len() {
        0 | 1 => {}
        2 => line.push_str(" and 1 more URL"),
        n => line.push_str(&format!(" and {} more URLs", n - 1)),
    }
    line.push_str(&format!(", {} each", human_size(repeat.size)));
    if let Some(bytes) = repeat.transferred {
        line.push_str(&format!(", {} over the network", human_size(bytes)));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repeat(files: &[&str], transferred: Option<u64>) -> RepeatedResponse {
        RepeatedResponse {
            count: 4,
            files: files.iter().map(|f| f.to_string()).collect(),
            size: 2048,
            transferred,
        }
    }

    #[test]
    fn a_line_says_how_often_which_file_and_how_many_bytes() {
        assert_eq!(
            line(&repeat(&["a.com/lib.js"], Some(3072))),
            "4x a.com/lib.js, 2.0K each, 3.0K over the network"
        );
        assert_eq!(
            line(&repeat(&["a.com/lib.js", "b.com/lib.js"], None)),
            "4x a.com/lib.js and 1 more URL, 2.0K each"
        );
        assert_eq!(
            line(&repeat(
                &["a.com/1.js", "a.com/2.js", "a.com/3.js"],
                Some(0)
            )),
            "4x a.com/1.js and 2 more URLs, 2.0K each, 0 over the network"
        );
    }

    #[test]
    fn a_long_list_ends_with_how_many_more() {
        let repeats = vec![repeat(&["a.com/lib.js"], None); SHOWN + 3];
        let lines = lines(&repeats);
        assert_eq!(lines.len(), SHOWN + 1);
        assert_eq!(lines.last().map(String::as_str), Some("and 3 more"));
    }
}
