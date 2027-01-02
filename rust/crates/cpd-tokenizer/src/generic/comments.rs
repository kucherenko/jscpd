//! How the formats of the generic tokenizer write comments.

use super::cursor::LineCursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommentStyle {
    /// Single-line `//`, block `/* */`
    CStyle,
    /// Single-line `//`
    DoubleSlash,
    /// Block `/* */` only
    Block,
    /// Single-line `#`
    Hash,
    /// Single-line `--`
    DoubleDash,
    /// Single-line `--`, block `--[[ ]]`
    Lua,
    /// Single-line `--`, block `/* */`
    Vhdl,
    /// Single-line `;`
    Semicolon,
    /// Single-line `;`, block `/* */`
    Llvm,
    /// Single-line `'`
    VisualBasic,
    /// Single-line `%`
    Percent,
    /// No comments
    None,
}

impl CommentStyle {
    pub(super) fn of(format: &str) -> Self {
        match format {
            "c" | "c-header" | "cpp" | "cpp-header" | "csharp" | "java" | "go" | "rust"
            | "swift" | "kotlin" | "scala" | "dart" | "php" | "typescript" | "jsx" | "tsx"
            | "javascript" | "groovy" | "d" | "glsl" | "hlsl" | "wgsl" | "openqasm"
            | "solidity" | "bicep" | "hcl" | "json5" | "less" | "scss" | "objectivec"
            | "protobuf" | "apex" | "verilog" | "zig" | "odin" | "fsharp" | "actionscript"
            | "cfscript" => CommentStyle::CStyle,

            // Blood refuses `/*`.
            "blood" => CommentStyle::DoubleSlash,

            // Nix belongs here although it also has `/* */`: its `//` is the
            // attribute-set update operator, not a comment. `dockerfile` stays
            // for configs that named the format that way in `formatsNames`.
            "python" | "ruby" | "perl" | "bash" | "sh" | "zsh" | "fish" | "r" | "julia"
            | "yaml" | "toml" | "docker" | "dockerfile" | "makefile" | "cmake" | "coffeescript"
            | "crystal" | "nim" | "gdscript" | "elixir" | "awk" | "tcl" | "powershell"
            | "puppet" | "ignore" | "apacheconf" | "nginx" | "nix" | "bro" | "http" | "icon"
            | "renpy" | "rip" | "jq" | "promql" | "rego" | "smali" | "typoscript"
            | "editorconfig" | "graphql" | "gettext" => CommentStyle::Hash,

            "sql" | "haskell" | "elm" | "ada" | "plsql" | "agda" | "dhall" | "applescript"
            | "n1ql" | "eiffel" | "purescript" | "idris" => CommentStyle::DoubleDash,

            // The block comment is there since VHDL-2008.
            "vhdl" => CommentStyle::Vhdl,

            "lua" => CommentStyle::Lua,

            "css" => CommentStyle::Block,

            "ini" | "properties" | "asm6502" | "nasm" | "lisp" | "clojure" | "scheme"
            | "racket" | "autohotkey" | "autoit" | "wasm" | "abnf" | "dns-zone-file" | "gcode" => {
                CommentStyle::Semicolon
            }

            "llvm" => CommentStyle::Llvm,

            "vb" | "vbs" | "basic" | "vbnet" | "visual-basic" | "monkey" | "xojo" => {
                CommentStyle::VisualBasic
            }

            "erlang" | "matlab" => CommentStyle::Percent,

            // Comment markers this tokenizer does not read: `%%` (Mermaid), `REM`
            // and `::` (batch), `*>` (COBOL), `NB.` (J), `BTW`
            // (LOLCODE), `"` (Vim, ABAP), `!` (Factor), `[ ]` (Inform 7), and the
            // comment tags of template languages. Their comments stay ordinary
            // tokens, which costs less than the C fallback: in a template or a
            // batch file `https://` and `src/*` are common, and would hide code.
            "batch" | "cobol" | "j" | "lolcode" | "vim" | "abap" | "factor" | "inform7"
            | "mizar" | "bnf" | "ebnf" | "regex" | "shell-session" | "django" | "erb"
            | "liquid" | "ftl" | "mermaid" => CommentStyle::None,

            // The same for `<!-- -->`. A pattern such as `**/*.java` is common in XML,
            // in the build file of Maven for example. A `//` in a `<script>` becomes
            // code too, the markup around it has more to lose.
            "markup" | "html" => CommentStyle::None,

            // Template languages, with HTML around their own comment tags.
            "aspnet" | "cfml" | "haml" | "handlebars" | "smarty" | "tt2" | "twig" | "velocity" => {
                CommentStyle::None
            }

            // `//` is an operator here: it joins strings (Fortran), divides (Smalltalk),
            // applies a function (Wolfram) or starts a path step (XQuery).
            "fortran" | "smalltalk" | "wolfram" | "xquery" => CommentStyle::None,

            // `(* *)` (OCaml), and markers that start a comment only in some places:
            // `%` but not `\%` (LaTeX), `#` but not in an IRI (Turtle, SPARQL), at the
            // start of a line (Gherkin) or of a cell (Robot Framework).
            "ocaml" | "latex" | "turtle" | "sparql" | "gherkin" | "robotframework" => {
                CommentStyle::None
            }

            // A patch holds lines of any language, and a hunk may end in a comment.
            "diff" => CommentStyle::None,

            // Prose markup, like Markdown below.
            "asciidoc" | "rest" | "wiki" | "textile" => CommentStyle::None,

            // Markdown has no comment of its own. CommonMark defines only the HTML
            // comment, as HTML block type 2. Without this arm Markdown prose falls
            // to the C style below, and then a `/*` that prose can hold — inside a
            // glob such as `docs/**`, or in a code span — opens a block comment
            // that never closes. Every later clone in that file goes unreported.
            "markdown" | "md" => CommentStyle::None,

            // Plain text, logs and CSV have no comment syntax either, and take the
            // same loss through the C fallback: a path glob such as `logs/**`
            // hides the rest of the file, and `https://` hides the rest of a line.
            "txt" | "log" | "csv" => CommentStyle::None,

            _ => CommentStyle::CStyle,
        }
    }

    /// Whether a line comment in this style starts at the cursor.
    ///
    /// Lua's long comment `--[[` starts with its line comment `--`, and is read
    /// the same way: the rest of the line is the comment.
    pub(super) fn opens_line_comment(self, cursor: &LineCursor) -> bool {
        match self {
            CommentStyle::CStyle | CommentStyle::DoubleSlash => cursor.looking_at("//"),
            CommentStyle::Hash => cursor.looking_at("#"),
            CommentStyle::DoubleDash | CommentStyle::Lua | CommentStyle::Vhdl => {
                cursor.looking_at("--")
            }
            CommentStyle::Semicolon | CommentStyle::Llvm => cursor.looking_at(";"),
            CommentStyle::VisualBasic => cursor.looking_at("'"),
            CommentStyle::Percent => cursor.looking_at("%"),
            CommentStyle::None | CommentStyle::Block => false,
        }
    }

    /// Whether `/* … */` is a comment in this style.
    pub(super) fn has_blocks(self) -> bool {
        matches!(self, Self::CStyle | Self::Block | Self::Vhdl | Self::Llvm)
    }
}

#[cfg(test)]
mod tests {
    use crate::generic::testing::comment_lines;
    use crate::generic::tokenize_generic;
    use cpd_core::models::TokenKind;

    #[test]
    fn python_hash_comment_marked_as_comment() {
        let tokens = tokenize_generic("# this is a comment\nx = 1\n", "python");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment, "Python # comments must be Comment kind");
    }

    #[test]
    fn lisp_family_semicolon_comment_marked_as_comment() {
        for format in ["lisp", "clojure", "scheme", "racket"] {
            let tokens = tokenize_generic(";; a comment\n(def x 1)\n", format);
            let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
            assert!(has_comment, "{format} ; comments must be Comment kind");
        }
    }

    #[test]
    fn go_c_style_comment_recognized() {
        let tokens = tokenize_generic("// hello\nfunc main() {}\n", "go");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
    }

    #[test]
    fn sql_double_dash_comment_recognized() {
        let tokens = tokenize_generic("-- a comment\nSELECT * FROM foo;\n", "sql");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
    }

    #[test]
    fn c_block_comment_recognized() {
        let tokens = tokenize_generic("/* block */\nint x = 1;\n", "c");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(has_comment);
    }

    #[test]
    fn markdown_has_no_block_comment() {
        // A glob in prose holds `/*`. Markdown has no block comment, so the
        // text after it must stay ordinary code tokens.
        let tokens = tokenize_generic("Ignore `docs/**` here.\nThe next line.\n", "markdown");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(
            !has_comment,
            "Markdown has no block comment, so `/*` must not open one"
        );
        let last = tokens.last().expect("at least one token");
        assert_eq!(
            last.start.line, 2,
            "text after `/*` must still produce tokens"
        );
    }

    #[test]
    fn markdown_has_no_line_comment() {
        let tokens = tokenize_generic("A URL like https://example.com/x\n", "markdown");
        let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
        assert!(!has_comment, "`//` must not open a comment in Markdown");
    }

    #[test]
    fn plain_text_formats_have_no_comments() {
        for format in ["txt", "log", "csv"] {
            let tokens = tokenize_generic(
                "Skip `docs/**` and see https://example.com/x
The next line.
",
                format,
            );
            let has_comment = tokens.iter().any(|t| t.kind == TokenKind::Comment);
            assert!(!has_comment, "{format} has no comment syntax");
            let last = tokens.last().expect("at least one token");
            assert_eq!(
                last.start.line, 2,
                "{format}: text after `/*` must still produce tokens"
            );
        }
    }

    #[test]
    fn dockerfile_comments_are_hash_comments() {
        // `src/*` used to open a C block comment that hid the rest of the file.
        let source = "# build stage\nCOPY src/* /app/\nRUN make\n";
        assert_eq!(comment_lines(source, "docker"), [1]);
        let tokens = tokenize_generic(source, "docker");
        assert_eq!(tokens.last().map(|t| t.start.line), Some(3));
    }

    #[test]
    fn erlang_and_matlab_comments_start_with_percent() {
        // `src/*` inside a `%` comment used to open a C block comment.
        let source = "%% records for src/* modules\n-record(user, {id}).\n";
        assert_eq!(comment_lines(source, "erlang"), [1]);
        assert_eq!(comment_lines("% total\nx = sum(a);\n", "matlab"), [1]);
    }

    #[test]
    fn a_dockerfile_format_from_a_mapping_reads_hash_comments() {
        let source = "# build stage\nCOPY src/* /app/\nRUN make\n";
        assert_eq!(comment_lines(source, "dockerfile"), [1]);
    }

    #[test]
    fn nix_update_operator_is_not_a_comment() {
        assert_eq!(
            comment_lines("# defaults\nbase // { x = 1; }\n", "nix"),
            [1]
        );
    }

    #[test]
    fn line_comments_of_newly_mapped_formats() {
        for (format, source) in [
            ("nginx", "# c\nlisten 80;\n"),
            ("rego", "# c\nallow { true }\n"),
            ("wasm", ";; c\n(module)\n"),
            ("autohotkey", "; c\nx := 1\n"),
            ("dns-zone-file", "; c\n@ IN A 10.0.0.1\n"),
            ("dhall", "-- c\nlet x = 1\n"),
            ("applescript", "-- c\nset x to 1\n"),
            ("monkey", "' c\nLocal x:Int\n"),
            ("graphql", "# c\ntype Query { a: Int }\n"),
            ("gettext", "# c\nmsgid \"a\"\n"),
            ("vhdl", "-- c\nsignal a : bit;\n"),
            ("eiffel", "-- c\nx := 1\n"),
            ("purescript", "-- c\nx = 1\n"),
            ("idris", "-- c\nx = 1\n"),
            ("llvm", "; c\nret void\n"),
            ("xojo", "' c\nDim x As Integer\n"),
        ] {
            assert_eq!(comment_lines(source, format), [1], "{format}");
        }
    }

    #[test]
    fn a_dash_in_a_string_or_a_name_starts_no_comment() {
        for (format, source, comment) in [
            ("eiffel", r#"s := "a %" -- b" + '%"'.out -- c"#, "-- c"),
            ("vhdl", r#"s <= "a\" & '"'; -- c"#, "-- c"),
            ("vhdl", r"signal \a--b /*\ : bit; -- c", "-- c"),
            ("vhdl", r"signal \a : bit; -- c", "-- c"),
        ] {
            let tokens = tokenize_generic(source, format);
            let comments: Vec<_> = tokens
                .iter()
                .filter(|t| t.kind == TokenKind::Comment)
                .map(|t| t.value.as_str())
                .collect();
            assert_eq!(comments, [comment], "{source}");
        }
    }

    #[test]
    fn vhdl_and_llvm_have_block_comments_too() {
        for (format, line) in [("vhdl", "--"), ("llvm", ";")] {
            // `src/*` in a line comment opens no block comment.
            let source = format!("{line} src/*\na\nb /* c\n*/ d\n{line} e\n");
            assert_eq!(comment_lines(&source, format), [1, 3, 4, 5], "{format}");
        }
    }

    #[test]
    fn formats_without_a_comment_rule_keep_urls_and_globs() {
        for format in [
            "batch",
            "django",
            "erb",
            "liquid",
            "ftl",
            "vim",
            "cobol",
            "asciidoc",
            "rest",
            "wiki",
            "markup",
            "html",
            "aspnet",
            "cfml",
            "haml",
            "handlebars",
            "smarty",
            "tt2",
            "twig",
            "velocity",
            "fortran",
            "smalltalk",
            "wolfram",
            "xquery",
            "ocaml",
            "latex",
            "turtle",
            "sparql",
            "gherkin",
            "robotframework",
            "diff",
            "textile",
        ] {
            let source = "see https://example.com/x and src/*.txt\nnext line\n";
            assert!(comment_lines(source, format).is_empty(), "{format}");
            let tokens = tokenize_generic(source, format);
            assert_eq!(tokens.last().map(|t| t.start.line), Some(2), "{format}");
        }
    }
}
