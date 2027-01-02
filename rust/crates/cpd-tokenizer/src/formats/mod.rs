//! Which format a file has, by its name, its extension or its first line.

mod table;

use std::collections::HashMap;
use std::sync::LazyLock;

pub use table::{FILE_NAMES, FormatEntry, SUPPORTED_FORMATS};

static EXT_TO_FORMAT: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for entry in SUPPORTED_FORMATS {
        for ext in entry.extensions {
            map.insert(*ext, entry.name);
        }
    }
    map
});

/// O(1) lookup: file extension → format name
pub fn get_format_by_extension(ext: &str) -> Option<&'static str> {
    EXT_TO_FORMAT.get(ext).copied()
}

static NAME_TO_FORMAT: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| FILE_NAMES.iter().copied().collect());

/// O(1) lookup: file name (`Makefile`, `go.mod`) → format name
pub fn get_format_by_file_name(name: &str) -> Option<&'static str> {
    NAME_TO_FORMAT.get(name).copied()
}

/// Shebang detection: first line → format name
pub fn get_format_by_shebang(first_line: &str) -> Option<&'static str> {
    if first_line.contains("python3") || first_line.contains("python") {
        Some("python")
    } else if first_line.contains("node") || first_line.contains("nodejs") {
        Some("javascript")
    } else if first_line.contains("ruby") {
        Some("ruby")
    } else if first_line.contains("bash")
        || first_line.contains("/sh")
        || first_line.strip_prefix("#!").is_some_and(|line| {
            let mut words = line.split_whitespace();
            let env = words.next().is_some_and(|path| path.ends_with("/env"));
            let command = match words.next() {
                Some("-S") => words.next(),
                command => command,
            };
            env && command == Some("sh")
        })
    {
        Some("bash")
    } else if first_line.contains("perl") {
        Some("perl")
    } else if first_line.contains("php") {
        Some("php")
    } else {
        None
    }
}

/// Returns all supported format names (for --list flag)
pub fn list_formats() -> Vec<&'static str> {
    SUPPORTED_FORMATS.iter().map(|e| e.name).collect()
}

static SYNONYMS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    map.insert("node", "javascript");
    map.insert("shell", "bash");
    map.insert("zsh", "bash");
    map.insert("golang", "go");
    map
});

pub fn resolve_format(hint: &str) -> Option<&'static str> {
    let normalized = hint.to_lowercase();
    if let Some(name) = SYNONYMS.get(normalized.as_str()) {
        return Some(*name);
    }
    if let Some(name) = get_format_by_extension(&normalized) {
        return Some(name);
    }
    SUPPORTED_FORMATS
        .iter()
        .find(|entry| entry.name == normalized)
        .map(|entry| entry.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_extension_resolves() {
        assert_eq!(get_format_by_extension("js"), Some("javascript"));
    }

    #[test]
    fn ts_extension_resolves() {
        assert_eq!(get_format_by_extension("ts"), Some("typescript"));
    }

    #[test]
    fn unknown_extension_returns_none() {
        assert_eq!(get_format_by_extension("unknown_xyz_abc"), None);
    }

    #[test]
    fn python_shebang_resolves() {
        assert_eq!(
            get_format_by_shebang("#!/usr/bin/env python3"),
            Some("python")
        );
    }

    #[test]
    fn conventional_file_names_resolve() {
        assert_eq!(get_format_by_file_name("Makefile"), Some("makefile"));
        assert_eq!(get_format_by_file_name("Dockerfile"), Some("docker"));
        assert_eq!(get_format_by_file_name("go.mod"), Some("go-module"));
        assert_eq!(get_format_by_file_name("CMakeLists.txt"), Some("cmake"));
        assert_eq!(get_format_by_file_name("Gemfile"), Some("ruby"));
        // Generated lists are not source.
        assert_eq!(get_format_by_file_name("go.sum"), None);
        assert_eq!(get_format_by_file_name("Gemfile.lock"), None);
    }

    #[test]
    fn generated_and_ambiguous_extensions_stay_unmapped() {
        // Sorbet stubs from tapioca, GNU as and Go assembler sources, slicer
        // output, and the XML formats behind `.gml` and `.csl`.
        for ext in ["rbi", "s", "S", "gcode", "gco", "gml", "csl"] {
            assert_eq!(get_format_by_extension(ext), None, "{ext}");
        }
    }

    #[test]
    fn formats_that_had_no_extension_now_have_one() {
        for (ext, format) in [
            ("ex", "elixir"),
            ("exs", "elixir"),
            ("nix", "nix"),
            ("nim", "nim"),
            ("vala", "vala"),
            ("odin", "odin"),
            ("bat", "batch"),
            ("mk", "makefile"),
            ("dockerfile", "docker"),
            ("rst", "rest"),
            ("zsh", "bash"),
        ] {
            assert_eq!(get_format_by_extension(ext), Some(format), "{ext}");
        }
    }

    #[test]
    fn an_extension_or_file_name_belongs_to_one_format() {
        // The lookup maps keep the last entry, so a second owner would win
        // silently.
        let mut owners: HashMap<&str, &str> = HashMap::new();
        for entry in SUPPORTED_FORMATS {
            for ext in entry.extensions {
                let first = owners.insert(ext, entry.name);
                assert_eq!(
                    first, None,
                    ".{ext} is claimed by {first:?} and {}",
                    entry.name
                );
            }
        }
        let mut names: HashMap<&str, &str> = HashMap::new();
        for (name, format) in FILE_NAMES {
            let first = names.insert(name, format);
            assert_eq!(first, None, "{name} is claimed twice");
            assert!(
                list_formats().contains(format),
                "{name}: unknown format {format}"
            );
        }
    }

    #[test]
    fn formats_without_files_of_their_own_are_the_known_ones() {
        // A new format needs an extension or a file name, or a line here
        // that says why it has none.
        let mut without: Vec<&str> = SUPPORTED_FORMATS
            .iter()
            .filter(|entry| entry.extensions.is_empty())
            .filter(|entry| FILE_NAMES.iter().all(|(_, format)| *format != entry.name))
            .map(|entry| entry.name)
            .collect();
        without.sort_unstable();
        assert_eq!(
            without,
            [
                "arff",       // data, its rows repeat by design
                "armasm",     // `.s` is mostly GNU as, where `;` is no comment
                "asm6502",    // `.asm` went to nasm, `.s` is mostly GNU as
                "clike",      // helper grammar, not a file type
                "comments",   // helper grammar
                "csp",        // an HTTP header value
                "css-extras", // helper grammar
                "flow",       // Flow code lives in `.js` files
                "gcode",      // generated by slicers and CAM tools
                "gedcom",     // data, its records repeat by design
                "git",        // git command output
                "gml",        // `.gml` is mostly Geography Markup Language XML
                "hpkp",       // an HTTP header value
                "hsts",       // an HTTP header value
                "ichigojam",  // typed into the machine, no file extension
                "keymap",     // QMK keymaps are C files
                "parigp",     // `.gp` is gnuplot's extension too
                "qore",       // `.q` belongs to q
                "roboconf",   // `.graph` and `.instances` are too generic
                "uri",        // a URI, not a file
                "xeora",      // no established extension
            ]
        );
    }

    #[test]
    fn list_formats_has_at_least_100_entries() {
        assert!(list_formats().len() >= 100);
    }

    #[test]
    fn supported_formats_has_225_entries() {
        assert_eq!(SUPPORTED_FORMATS.len(), 225);
    }

    #[test]
    fn resolve_format_js_extension() {
        assert_eq!(resolve_format("js"), Some("javascript"));
    }

    #[test]
    fn resolve_format_shell_synonym() {
        assert_eq!(resolve_format("shell"), Some("bash"));
    }

    #[test]
    fn resolve_format_golang_synonym() {
        assert_eq!(resolve_format("golang"), Some("go"));
    }

    #[test]
    fn resolve_format_unknown_returns_none() {
        assert_eq!(resolve_format("unknownxyz"), None);
    }

    #[test]
    fn resolve_format_python_name() {
        assert_eq!(resolve_format("python"), Some("python"));
    }

    #[test]
    fn empty_source_tokenize_returns_empty() {
        use crate::tokenizer::{Mode, tokenize};
        let result = std::panic::catch_unwind(|| tokenize("javascript", "", Mode::Mild));
        assert!(result.is_ok());
    }
}
