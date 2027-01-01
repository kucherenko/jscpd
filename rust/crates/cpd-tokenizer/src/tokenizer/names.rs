//! How names compare under `--ignore-identifiers`: which of them fold their
//! case, and which are members of something else.

use super::language::Language;

/// How the names of a format compare when `--ignore-identifiers` matches
/// them consistently (see [`DetectionToken::name`](cpd_core::models::DetectionToken::name)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NameRules {
    /// `Customer` and `customer` are one name ([`names_ignore_case`]).
    pub fold_case: bool,
    /// A name after `.` is a member, another name than a local of the same
    /// text: `this.url = url` copied as `this.url = link` pairs each name
    /// with one name.
    pub members: bool,
    /// A name after `->` is a member, as in C, C++ and PHP.
    pub arrows: bool,
    /// The tokenizer tells keywords from names, so a name listed in
    /// [`is_common_keyword`](super::is_common_keyword), such as `end`, is a name like any other.
    pub own_keywords: bool,
}

impl NameRules {
    /// The rules of `format`: `.` reaches a member in the languages of
    /// [`DOT_MEMBERS`], `->` in those of [`ARROW_MEMBERS`]. In other formats
    /// a name after them is a name like any other: PHP and Perl join
    /// strings with `.`, Fortran compares with `.gt.`, Haskell composes
    /// functions, and prose ends a sentence.
    pub fn of(format: &str) -> Self {
        Self {
            fold_case: names_ignore_case(format),
            members: DOT_MEMBERS.contains(&format),
            arrows: ARROW_MEMBERS.contains(&format),
            own_keywords: Language::of(format) == Language::Script,
        }
    }
}

/// Whether the names of `format` ignore case, so that `Customer` and
/// `customer` are one name to consistent matching.
pub fn names_ignore_case(format: &str) -> bool {
    matches!(
        format,
        "abap"
            | "ada"
            | "apex"
            | "autohotkey"
            | "autoit"
            | "basic"
            | "batch"
            | "cfml"
            | "cfscript"
            | "cobol"
            | "excel-formula"
            | "fortran"
            | "ichigojam"
            | "pascal"
            | "plsql"
            | "powershell"
            | "sas"
            | "sql"
            | "vbnet"
            | "vhdl"
            | "visual-basic"
            | "xojo"
    )
}

/// The formats where `.` reaches a member of what comes before it.
const DOT_MEMBERS: &[&str] = &[
    "actionscript",
    "apex",
    "arduino",
    "bison",
    "blood",
    "c",
    "c-header",
    "cfscript",
    "clike",
    "coffeescript",
    "cpp",
    "cpp-header",
    "crystal",
    "csharp",
    "d",
    "dart",
    "flow",
    "fsharp",
    "gdscript",
    "glsl",
    "go",
    "groovy",
    "haxe",
    "hlsl",
    "java",
    "javascript",
    "jsx",
    "julia",
    "kotlin",
    "livescript",
    "lua",
    "n4js",
    "nim",
    "objectivec",
    "ocaml",
    "odin",
    "opencl",
    "powershell",
    "processing",
    "python",
    "reason",
    "rescript",
    "ruby",
    "rust",
    "scala",
    "solidity",
    "swift",
    "tsx",
    "typescript",
    "unrealscript",
    "vala",
    "vbnet",
    "visual-basic",
    "wgsl",
    "xojo",
    "zig",
];

/// The formats where `->` reaches a member of what comes before it.
const ARROW_MEMBERS: &[&str] = &[
    "arduino",
    "bison",
    "c",
    "c-header",
    "clike",
    "cpp",
    "cpp-header",
    "objectivec",
    "opencl",
    "perl",
    "php",
];

/// Whether each name of a token stream is reached as a member, by the
/// [`NameRules`] of its format: after a single `.` or `?.` (most tokenizers
/// give `..` and `...`, ranges, spreads, varargs and Dart's cascades, as one
/// dot after another), after the `.` that ends a number such as Rust's
/// `x.0.url`, or after `->` given as `-` and `>`, but not `-->`. The tokens
/// it is shown are the ones detection keeps, without comments.
#[derive(Debug, Clone, Copy)]
pub(super) struct MemberAccess {
    rules: NameRules,
    /// The last three tokens shown, oldest first: what each is and where it
    /// starts and ends.
    last: [(Access, usize, usize); 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Dot,
    /// A number that a single dot ends, as `0.` in `x.0.url`.
    NumberDot,
    Minus,
    Greater,
    Other,
}

impl MemberAccess {
    pub(super) fn new(rules: NameRules) -> Self {
        Self {
            rules,
            last: [(Access::Other, 0, 0); 3],
        }
    }

    /// Whether the rules can make any name a member's.
    pub(super) fn tracks(&self) -> bool {
        self.rules.members || self.rules.arrows
    }

    /// Whether a name that comes next is a member's.
    pub(super) fn next_is_member(&self) -> bool {
        let [
            (oldest, _, oldest_end),
            (older, older_start, older_end),
            (newer, newer_start, _),
        ] = self.last;
        match newer {
            Access::Dot => {
                self.rules.members && !(older == Access::Dot && older_end == newer_start)
            }
            Access::NumberDot => self.rules.members,
            Access::Greater => {
                self.rules.arrows
                    && older == Access::Minus
                    && older_end == newer_start
                    && !(oldest == Access::Minus && oldest_end == older_start)
            }
            Access::Minus | Access::Other => false,
        }
    }

    /// Takes in the token `value` at `start..end`.
    pub(super) fn see(&mut self, value: &str, start: usize, end: usize) {
        let access = match value {
            "." | "?." => Access::Dot,
            "-" => Access::Minus,
            ">" => Access::Greater,
            _ if value.ends_with('.')
                && !value.ends_with("..")
                && value.starts_with(|c: char| c.is_ascii_digit()) =>
            {
                Access::NumberDot
            }
            _ => Access::Other,
        };
        self.last = [self.last[1], self.last[2], (access, start, end)];
    }
}

#[cfg(test)]
mod tests {
    use crate::tokenizer::testing::names;
    use crate::tokenizer::{Mode, TokenizeOptions};

    #[test]
    fn renamed_identifiers_keep_their_names() {
        // Consistent matching (issue #1217) pairs the names of two clones.
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        for (code, format) in [("a = b + a", "python"), ("let a = b + a;", "javascript")] {
            let names = names(code, format, &opts);
            let texts: Vec<&str> = names.iter().map(|(text, _)| *text).collect();
            assert_eq!(texts, ["a", "b", "a"], "{format}: only identifiers");
            assert_eq!(names[0].1, names[2].1, "{format}");
            assert_ne!(names[0].1, names[1].1, "{format}");
        }
        opts.ignore_identifiers = false;
        assert!(names("a = b + a", "python", &opts).is_empty());
    }

    #[test]
    fn names_ignore_case_where_the_language_does() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let sql = "SELECT Customer.Name FROM Customer WHERE customer.City = 1";
        let customer: Vec<u64> = names(sql, "sql", &opts)
            .into_iter()
            .filter(|(text, _)| text.eq_ignore_ascii_case("customer"))
            .map(|(_, name)| name)
            .collect();
        assert_eq!(customer.len(), 3, "{customer:?}");
        assert!(customer.iter().all(|&name| name == customer[0]));
        let js = names("Customer = customer;", "javascript", &opts);
        assert_ne!(js[0].1, js[1].1, "JavaScript names keep their case");
        // --ignore-case compares tokens; it does not make two names one.
        opts.ignore_case = true;
        let js = names("Customer = customer;", "javascript", &opts);
        assert_ne!(js[0].1, js[1].1, "with --ignore-case too");
    }

    #[test]
    fn a_member_is_another_name_than_the_local_it_spells() {
        let mut opts = TokenizeOptions::new(Mode::Mild);
        opts.ignore_identifiers = true;
        let urls = |code: &str, format: &str| -> Vec<u64> {
            names(code, format, &opts)
                .into_iter()
                .filter(|(text, _)| *text == "url")
                .map(|(_, name)| name)
                .collect()
        };
        // A member, the local, and a member again.
        for (format, code) in [
            ("javascript", "this.url = url; a?.url;"),
            ("python", "self.url = url\nother.url\n"),
            ("java", "this.url = url; that.url = 1;"),
            ("kotlin", "this.url = url; a?.url"),
            ("go", "s.url = url; t.url = 1"),
            ("c", "p->url = url; q.url = 1;"),
            ("arduino", "p->url = url; q.url = 1;"),
            ("php", "<?php $this->url = $url; $o->url;"),
            ("rust", "s.0.url = url; t.url = 1;"),
        ] {
            let urls = urls(code, format);
            assert_eq!(urls.len(), 3, "{format}");
            assert_ne!(urls[0], urls[1], "{format}");
            assert_eq!(urls[0], urls[2], "{format}");
        }
        // Ranges, spreads, varargs, a Rust return type and prose.
        for (format, code) in [
            ("rust", "let r = url..url;"),
            ("ruby", "r = (url...url)"),
            ("javascript", "f(...url, url);"),
            ("java", "void f(String... url) { g(url); }"),
            ("rust", "fn f(url: u8) -> url { url }"),
            ("markdown", "Read it. url\nurl"),
            ("html", "<p>Read it. url url</p>"),
            // `.` joins strings in PHP and compares in Fortran.
            ("php", "<?php $a = $b . url($c) . url($d);"),
            ("fortran", "if (a .gt. url) url = 1"),
            // `i-- > url` written without spaces.
            ("c", "while (i-->url) url++;"),
        ] {
            let urls = urls(code, format);
            assert!(urls.len() >= 2, "{format}: {urls:?}");
            assert!(urls.iter().all(|&name| name == urls[0]), "{format}: {code}");
        }
    }
}
