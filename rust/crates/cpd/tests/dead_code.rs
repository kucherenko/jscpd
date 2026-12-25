// rust/crates/cpd/tests/dead_code.rs — the `--dead-code` mode end to end.
//
// These drive the real binary over the demo fixtures, so they check the thing
// a user actually runs: flag parsing, the mode switch, reporter selection and
// the exit code, not just the engine underneath.

mod common;

use common::repo_root;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cpd_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cpd"))
}

fn demo(sub: &str) -> PathBuf {
    repo_root().join("fixtures/dead-code-demo").join(sub)
}

fn run(args: &[&str]) -> Output {
    Command::new(cpd_bin())
        .args(args)
        .output()
        .expect("failed to run cpd")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn dead_code_reports_every_category_on_the_typescript_demo() {
    let path = demo("typescript");
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]);
    let text = stdout(&out);
    for expected in [
        "Unused files",
        "src/legacy-export.ts",
        "Unused exports",
        "renderReceipt",
        "Unused symbols",
        "describeTotal",
        "Unused imports",
        "roundToCents",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(
        text.contains("Found 4 dead code findings"),
        "the demo is pinned at four findings:\n{text}"
    );
}

#[test]
fn subfolder_scans_use_project_manifests_and_framework_configs() {
    let tree = TempDir::new("subfolders");
    let root = tree.path();
    std::fs::create_dir_all(root.join("src/content")).unwrap();
    std::fs::create_dir_all(root.join("src/plugins")).unwrap();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(
        root.join("package.json"),
        r#"{"scripts":{"check":"tsx scripts/check.ts"}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("astro.config.mjs"),
        "import plugin from './src/plugins/remark.mjs';\nexport default { markdown: { remarkPlugins: [plugin] } };\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/plugins/remark.mjs"),
        "export default function plugin() { return () => {}; }\n",
    )
    .unwrap();
    for file in ["scripts/check.ts", "src/content/config.ts", "src/orphan.ts"] {
        std::fs::write(root.join(file), "export function run() { return 42; }\n").unwrap();
    }

    let scan = |cwd: &Path, paths: &[&str]| {
        let out = Command::new(cpd_bin())
            .current_dir(cwd)
            .args([
                "--dead-code",
                "--dead-code-categories",
                "unused-file",
                "--no-colors",
                "--no-tips",
            ])
            .args(paths)
            .output()
            .expect("failed to run cpd");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        stdout(&out)
    };
    let whole = scan(root, &["."]);
    let from_project = scan(root, &["src", "scripts"]);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let from_subfolder = scan(&root.join("src"), &[".", "../scripts"]);

    for text in [whole, from_project, from_subfolder] {
        assert!(text.contains("orphan.ts"), "{text}");
        assert!(!text.contains("check.ts"), "{text}");
        assert!(
            text.contains("Frameworks") && text.contains("astro"),
            "{text}"
        );
        assert!(!text.contains("content/config.ts"), "{text}");
        assert!(!text.contains("plugins/remark.mjs"), "{text}");
    }
}

#[test]
fn dead_code_reports_the_python_demo() {
    let path = demo("python");
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]);
    let text = stdout(&out);
    for expected in ["shop/legacy.py", "refund_order", "_unused_rounding"] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(
        !text.contains("complete_order"),
        "a name __init__.py re-exports and __main__.py calls is not dead:\n{text}"
    );
}

#[test]
fn the_basta_alias_runs_the_same_mode() {
    let path = demo("typescript");
    let with_flag = stdout(&run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]));
    let with_alias = stdout(&run(&[
        "--basta",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]));
    assert_eq!(
        with_flag.lines().filter(|l| l.starts_with(" - ")).count(),
        with_alias.lines().filter(|l| l.starts_with(" - ")).count(),
    );
}

#[test]
fn without_the_flag_jscpd_still_looks_for_duplicates() {
    let path = demo("typescript");
    let text = stdout(&run(&[
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
        "-r",
        "console",
    ]));
    assert!(
        !text.contains("dead code findings"),
        "dead-code detection must be opt-in:\n{text}"
    );
}

#[test]
fn raising_the_confidence_floor_drops_the_uncertain_findings() {
    let path = demo("typescript");
    let strict = stdout(&run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--min-confidence",
        "90",
        "--no-colors",
        "--no-tips",
    ]));
    assert!(
        !strict.contains("renderReceipt"),
        "an export something outside the scan could call is not a 90 finding:\n{strict}"
    );
    assert!(strict.contains("describeTotal"), "{strict}");
}

#[test]
fn categories_can_be_narrowed() {
    let path = demo("typescript");
    let text = stdout(&run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--dead-code-categories",
        "unused-import",
        "--no-colors",
        "--no-tips",
    ]));
    assert!(text.contains("roundToCents"), "{text}");
    assert!(!text.contains("Unused files"), "{text}");
    assert!(text.contains("Found 1 dead code finding"), "{text}");
}

#[test]
fn an_unknown_category_fails_with_a_message_rather_than_scanning() {
    let path = demo("typescript");
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--dead-code-categories",
        "unused-everything",
        "--no-colors",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown category"), "{stderr}");
}

/// `fixtures/dead-code-demo/config`: a project whose `.jscpd.json` carries a
/// dead-code section — an inline framework, an entry glob, a confidence floor
/// and a threshold of its own.
fn run_config_demo(extra: &[&str]) -> Output {
    let path = demo("config");
    let config = path.join(".jscpd.json");
    let mut args = vec![
        "--dead-code",
        path.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ];
    args.extend_from_slice(extra);
    run(&args)
}

#[test]
fn the_config_files_dead_code_section_configures_the_run() {
    let out = run_config_demo(&[]);
    let text = stdout(&out);
    assert!(
        text.contains("Frameworks: job-runner"),
        "the section defines a framework inline:\n{text}"
    );
    assert!(
        !text.contains("nightly-reprint.job.js"),
        "which starts the job:\n{text}"
    );
    assert!(
        !text.contains("seed-labels.js"),
        "the section's `entry` roots the tool:\n{text}"
    );
    assert!(
        !text.contains("drainQueue"),
        "the section's minConfidence of 90 drops the 85% export:\n{text}"
    );
    assert!(text.contains("Found 1 dead code findings"), "{text}");
    assert!(
        out.status.success(),
        "14% dead is under the section's own threshold of 40, whatever the \
         clone threshold of 10 beside it says:\n{text}"
    );
}

#[test]
fn a_flag_overrides_the_section() {
    let text = stdout(&run_config_demo(&["--min-confidence", "60"]));
    assert!(text.contains("drainQueue"), "{text}");
    assert!(text.contains("Found 2 dead code findings"), "{text}");

    let out = run_config_demo(&["--threshold", "5"]);
    assert!(
        !out.status.success(),
        "--threshold beats the section's: 14% is over 5"
    );
}

#[test]
fn without_the_section_the_same_project_reads_as_mostly_dead() {
    let path = demo("config");
    let text = stdout(&run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]));
    assert!(text.contains("Found 4 dead code findings"), "{text}");
}

#[test]
fn an_unknown_framework_in_the_section_is_refused() {
    let dir = std::env::temp_dir().join(format!("jscpd-dead-code-section-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.json");
    std::fs::write(&config, r#"{"deadCode": {"framework": ["nextjs"]}}"#).unwrap();
    let path = demo("typescript");
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(out.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(errors.contains("'nextjs' is not a framework"), "{errors}");
}

#[test]
fn rust_dead_code_comes_from_the_compilers_diagnostics_named_in_the_config() {
    // `fixtures/dead-code-demo/rust` commits the output of `cargo check
    // --message-format=json`, so this needs no Rust toolchain at test time.
    let path = demo("rust");
    let out = Command::new(cpd_bin())
        .current_dir(&path)
        .args(["--dead-code", ".", "--no-colors", "--no-tips"])
        .output()
        .expect("failed to run cpd");
    let text = stdout(&out);
    for expected in [
        "reprint",
        "render_return",
        "HashMap",
        "fits",
        "Found 6 dead code findings",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(
        !text.contains("labels_for"),
        "a public function of a library is not reported:\n{text}"
    );

    // Without the section there is nothing to read, and nothing to report.
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]);
    assert!(
        stdout(&out).contains("No dead code found"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn the_dashboard_and_health_score_take_the_compilers_diagnostics_too() {
    let path = demo("rust");
    let file = path.join("cargo-check.json");
    let health = stdout(&run(&[
        "--health",
        path.to_str().unwrap(),
        "--rust-diagnostics",
        file.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]));
    assert!(health.contains("dead code"), "{health}");
    assert!(
        health.contains("40.5%"),
        "the six findings are the dead-code share:\n{health}"
    );
    assert!(!health.contains("n/a"), "{health}");

    // Piped, the way the README shows it.
    let mut child = Command::new(cpd_bin())
        .args([
            "--dashboard",
            path.to_str().unwrap(),
            "--rust-diagnostics",
            "-",
            "--no-colors",
            "--no-tips",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("failed to run cpd");
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        &std::fs::read(&file).unwrap(),
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    let dashboard = stdout(&out);
    assert!(dashboard.contains("6 findings in 2 files"), "{dashboard}");
    assert!(dashboard.contains("reprint"), "{dashboard}");

    // Without diagnostics there is nothing to read, and the score says so.
    let none = stdout(&run(&[
        "--health",
        path.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]));
    assert!(none.contains("n/a"), "{none}");
}

#[test]
fn an_entry_glob_makes_a_file_live() {
    let path = demo("typescript");
    let text = stdout(&run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--entry",
        "src/legacy-export.ts",
        "--no-colors",
        "--no-tips",
    ]));
    assert!(
        !text.contains("Unused files"),
        "a project says once that a file is an entry point:\n{text}"
    );
}

#[test]
fn file_reporters_write_a_dead_code_report() {
    let path = demo("python");
    let out_dir = std::env::temp_dir().join(format!("basta-cli-{}", std::process::id()));
    std::fs::remove_dir_all(&out_dir).ok();
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "-r",
        "json,sarif",
        "-o",
        out_dir.to_str().unwrap(),
        "--no-colors",
        "--no-tips",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let json = std::fs::read_to_string(out_dir.join("basta-report.json")).expect("json report");
    assert!(json.contains("\"unused-file\""), "{json}");
    assert!(out_dir.join("basta-report.sarif").is_file());
    std::fs::remove_dir_all(&out_dir).ok();
}

#[test]
fn exit_code_is_returned_when_something_is_found() {
    let path = demo("python");
    let found = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--exit-code",
        "7",
        "-r",
        "silent",
    ]);
    assert_eq!(found.status.code(), Some(7));
}

#[test]
fn a_format_dead_code_cannot_analyze_is_refused_rather_than_scanning_nothing() {
    let path = demo("typescript");
    let out = run(&[
        "--dead-code",
        path.to_str().unwrap(),
        "--format",
        "java",
        "--no-colors",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("selected no format"), "{stderr}");
}

/// An empty folder in the temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        // Tests run at the same time in one process, and may use one name.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let process = std::process::id();
        let dir = std::env::temp_dir().join(format!("basta-cli-{name}-{process}-{number}"));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Two packages, each with a dead export in its own `src/util.ts`.
fn two_packages(test: &str) -> TempDir {
    let tree = TempDir::new(test);
    std::fs::create_dir(tree.path().join(".git")).unwrap();
    for package in ["a", "b"] {
        let src = tree.path().join("packages").join(package).join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("index.ts"), "import './util';\n").unwrap();
        std::fs::write(
            src.join("util.ts"),
            format!("export function dead() {{\n  return '{package}';\n}}\n"),
        )
        .unwrap();
    }
    tree
}

/// The file paths and fingerprints of the CodeClimate report, and the file
/// paths of the SARIF one, for a run in `cwd`.
fn ci_reports(cwd: &std::path::Path, args: &[&str]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let out_dir = TempDir(cwd.join("report"));
    let out = Command::new(cpd_bin())
        .current_dir(cwd)
        .args(["--dead-code", "--no-tips", "-r", "codeclimate,sarif", "-o"])
        .arg(out_dir.path())
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(out_dir.path().join(name)).unwrap()).unwrap()
    };
    let strings = |values: &serde_json::Value, pointer: &str| -> Vec<String> {
        let values = values.as_array().unwrap().iter();
        values
            .map(|v| v.pointer(pointer).unwrap().as_str().unwrap().to_string())
            .collect()
    };
    let climate = read("basta-codeclimate.json");
    let sarif = read("basta-report.sarif");
    (
        strings(&climate, "/location/path"),
        strings(&climate, "/fingerprint"),
        strings(
            &sarif["runs"][0]["results"],
            "/locations/0/physicalLocation/artifactLocation/uri",
        ),
    )
}

#[test]
fn ci_reports_name_files_from_the_working_directory_or_the_git_root() {
    let tree = two_packages("roots");
    let root = tree.path();
    let package = &root.join("packages/a");
    for (cwd, args, expected) in [
        (root, vec!["packages/a/src"], "packages/a/src/util.ts"),
        (package, vec!["src"], "src/util.ts"),
        (package, vec!["src", "--git-root"], "packages/a/src/util.ts"),
        // No path is the working directory.
        (package, vec![], "src/util.ts"),
        (package, vec!["--git-root"], "packages/a/src/util.ts"),
        // Outside the working directory: the path from the scan root.
        (package, vec!["../b"], "src/util.ts"),
    ] {
        let (climate, fingerprints, sarif) = ci_reports(cwd, &args);
        assert_eq!(climate, [expected], "{args:?}");
        assert_eq!(sarif, [expected], "{args:?}");
        // The alerts a code host already has stay the same alerts.
        let path = if args.iter().all(|a| *a != "src" && *a != "packages/a/src") {
            "src/util.ts"
        } else {
            "util.ts"
        };
        assert_eq!(fingerprints, [format!("unused-export:{path}::dead")]);
    }
}

#[test]
fn findings_of_several_paths_are_told_apart() {
    let tree = two_packages("paths");
    let paths: [&str; 2] = ["packages/a/src", "packages/b/src"];
    let (climate, fingerprints, sarif) = ci_reports(tree.path(), &paths);
    let expected = ["packages/a/src/util.ts", "packages/b/src/util.ts"];
    assert_eq!(climate, expected);
    assert_eq!(sarif, expected);
    assert_ne!(fingerprints[0], fingerprints[1]);

    // The source shown is that of the finding's own file, also when the
    // working directory has a file at the same relative path.
    std::fs::create_dir_all(tree.path().join("a/src")).unwrap();
    std::fs::write(tree.path().join("a/src/util.ts"), "// decoy\n\n\n").unwrap();
    let out = Command::new(cpd_bin())
        .current_dir(tree.path())
        .args([
            "--dead-code",
            "--no-tips",
            "--no-colors",
            "-r",
            "console-full",
        ])
        .args(paths)
        .output()
        .unwrap();
    let text = stdout(&out);
    let (_, a) = text.split_once("a/src/util.ts").expect(&text);
    let (a, b) = a.split_once("b/src/util.ts").expect(&text);
    assert!(
        a.contains("return 'a'") && !a.contains("return 'b'"),
        "{text}"
    );
    assert!(
        b.contains("return 'b'") && !b.contains("return 'a'"),
        "{text}"
    );

    // One of the folders outside the working directory.
    let package = tree.path().join("packages/a");
    let (climate, _, sarif) = ci_reports(&package, &[".", "../b"]);
    assert_eq!(climate, ["src/util.ts", "b/src/util.ts"]);
    assert_eq!(sarif, climate);
    // A folder above it: every path starts at that folder.
    let above = ["a/src/util.ts", "b/src/util.ts"];
    for args in [vec![".."], vec!["..", "."]] {
        let (climate, _, sarif) = ci_reports(&package, &args);
        assert_eq!(climate, above, "{args:?}");
        assert_eq!(sarif, above, "{args:?}");
    }
    let (climate, _, sarif) = ci_reports(&package, &[".", "../b", "--git-root"]);
    assert_eq!(climate, expected);
    assert_eq!(sarif, expected);
}

#[test]
fn an_entry_glob_still_matches_from_each_path() {
    let tree = two_packages("entry");
    let (climate, _, _) = ci_reports(
        tree.path(),
        &["packages/a/src", "packages/b/src", "--entry", "util.ts"],
    );
    assert!(climate.is_empty(), "{climate:?}");
}

#[test]
fn clone_reports_of_a_folder_above_the_working_directory_start_there() {
    let tree = TempDir::new("above");
    let body: String = (0..40)
        .map(|i| format!("export const value{i} = compute({i}, 'name{i}');\n"))
        .collect();
    for folder in ["src", "tools/src"] {
        std::fs::create_dir_all(tree.path().join(folder)).unwrap();
        std::fs::write(tree.path().join(folder).join("a.ts"), &body).unwrap();
    }
    let out_dir = TempDir::new("above-report");
    let out = Command::new(cpd_bin())
        .current_dir(tree.path().join("tools"))
        .args(["..", "--no-tips", "-r", "codeclimate", "-o"])
        .arg(out_dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let report =
        std::fs::read_to_string(out_dir.path().join("gl-code-quality-report.json")).unwrap();
    assert!(report.contains("\"tools/src/a.ts\""), "{report}");
    assert!(report.contains("\"src/a.ts\""), "{report}");
}

/// The findings of a run in `cwd`: category, file name and declaration, the
/// same whichever folder the paths start from. Also the files counted.
fn findings_of(cwd: &Path, args: &[&str]) -> (Vec<String>, u64) {
    let out_dir = TempDir::new("findings");
    let out = Command::new(cpd_bin())
        .current_dir(cwd)
        .args(["--dead-code", "--silent", "--no-tips", "-r", "json", "-o"])
        .arg(out_dir.path())
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let json = std::fs::read_to_string(out_dir.path().join("basta-report.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut found: Vec<String> = json["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let file = f["path"].as_str().unwrap().rsplit('/').next().unwrap();
            format!("{} {file} {}", f["category"].as_str().unwrap(), f["name"])
        })
        .collect();
    found.sort();
    (found, json["statistics"]["files"].as_u64().unwrap())
}

#[test]
fn configs_outside_the_scan_count_as_in_a_scan_of_the_project() {
    const PLUGIN: &str = "export default function plugin() { return 1; }\n";
    const NAMED: &str = "export function used() { return 1; }\n";
    const ASTRO: &str = "import plugin from './src/used.mjs';\nexport default { plugin };\n";
    // What the config is, the files around `src`, and the ones in it.
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);
    let cases: [Case; 16] = [
        (
            "only the imported name is used",
            &[
                (
                    "vite.config.ts",
                    "import { used } from './src/used';\nused();\n",
                ),
                (
                    "src/used.ts",
                    "export function used() { return 1; }\nexport function dead() { return 2; }\n",
                ),
            ],
            &["src"],
        ),
        (
            "a path without ./",
            &[
                (
                    "vitest.config.ts",
                    "export default { setupFiles: ['src/support/used.ts'] };\n",
                ),
                ("src/support/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "a file next to the folder",
            &[
                ("astro.config.mjs", ASTRO),
                ("src/used.mjs", PLUGIN),
                ("cli.ts", "console.log(1);\n"),
            ],
            &["src", "cli.ts"],
        ),
        (
            "a config left out of the scan",
            &[("astro.config.mjs", ASTRO), ("src/used.mjs", PLUGIN)],
            &[".", "--ignore", "**/*.config.*"],
        ),
        (
            "a second config of a framework",
            &[
                (".storybook/main.ts", "export default {};\n"),
                (
                    ".storybook/preview.ts",
                    "import { used } from '../src/theme/used';\nused();\n",
                ),
                ("src/theme/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "through a file outside the scan",
            &[
                (
                    "astro.config.mjs",
                    "import m from './config/m.mjs';\nexport default { m };\n",
                ),
                (
                    "config/m.mjs",
                    "import plugin from '../src/used.mjs';\nexport default { plugin };\n",
                ),
                ("src/used.mjs", PLUGIN),
            ],
            &["src"],
        ),
        (
            "a path without an extension",
            &[
                (
                    "vitest.config.ts",
                    "export default { setupFiles: ['./src/used'] };\n",
                ),
                ("src/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "a story next to the folder is a test",
            &[
                (".storybook/main.ts", "export default {};\n"),
                (
                    "a.stories.ts",
                    "import { used } from './src/used';\nused();\n",
                ),
                ("src/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "a file outside the scan with a namesake in it",
            &[
                ("astro.config.mjs", "import './shared/task.mjs';\n"),
                ("shared/task.mjs", "console.log(1);\n"),
                ("src/shared/task.mjs", "console.log(2);\n"),
            ],
            &["src"],
        ),
        (
            "a pattern over the scanned folder",
            &[
                (
                    "astro.config.mjs",
                    "const load = (name) => import(`./src/${name}.mjs`);\nexport default { load };\n",
                ),
                ("src/used.mjs", PLUGIN),
            ],
            &["src"],
        ),
        (
            "a helper named by an alias and one named from the project",
            &[
                (
                    "tsconfig.json",
                    r#"{"compilerOptions":{"paths":{"@cfg/*":["./config/*"]}}}"#,
                ),
                ("vite.config.ts", "import '@cfg/a';\nimport 'config/b';\n"),
                ("config/a.ts", "import '../src/used';\n"),
                ("config/b.ts", "import '../src/also';\n"),
                ("src/used.ts", "console.log(1);\n"),
                ("src/also.ts", "console.log(1);\n"),
            ],
            &["src"],
        ),
        (
            "a config that does not parse",
            &[("vite.config.ts", "export default {{{ ;\n")],
            &["src"],
        ),
        (
            "a config folder without framework detection",
            &[
                (".jscpd.json", r#"{"deadCode":{"noFrameworks":true}}"#),
                (
                    ".storybook/main.ts",
                    "import { used } from '../src/theme/used';\nused();\n",
                ),
                ("src/theme/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "a scanned config with a helper outside the scan",
            &[
                ("src/vite.config.ts", "import '../tools/plugin';\n"),
                (
                    "tools/plugin.ts",
                    "import { used } from '../src/used';\nused();\n",
                ),
                ("src/used.ts", NAMED),
            ],
            &["src"],
        ),
        (
            "a helper named from the folder of a config read later",
            &[
                (".jscpd.json", r#"{"deadCode":{"noFrameworks":true}}"#),
                (".storybook/main.ts", "import 'config/b';\n"),
                ("config/b.ts", "import '../src/used';\n"),
                ("vite.config.ts", "export default {};\n"),
                ("src/used.ts", "console.log(1);\n"),
            ],
            &["src"],
        ),
        (
            "no framework detection",
            &[
                (".jscpd.json", r#"{"deadCode":{"noFrameworks":true}}"#),
                ("astro.config.mjs", ASTRO),
                ("src/used.mjs", PLUGIN),
            ],
            &["src"],
        ),
    ];
    for (case, files, args) in cases {
        let tree = TempDir::new("external");
        std::fs::create_dir(tree.path().join(".git")).unwrap();
        for (path, text) in files.iter().chain(&[
            ("package.json", "{}"),
            ("src/index.ts", "console.log(1);\n"),
            ("src/orphan.ts", "export const orphan = 1;\n"),
        ]) {
            let path = tree.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let (whole, _) = findings_of(tree.path(), &["."]);
        let (part, counted) = findings_of(tree.path(), args);
        assert_eq!(part, whole, "{case}");
        assert!(part.iter().any(|f| f.contains("orphan.ts")), "{case}");
        let has_dead = files.iter().any(|(_, text)| text.contains("function dead"));
        assert_eq!(part.iter().any(|f| f.contains("dead")), has_dead, "{case}");
        let scanned = files.iter().filter(|(path, _)| {
            path.starts_with("src/") || (args.contains(path) && !path.contains("config"))
        });
        assert_eq!(
            counted,
            scanned.count() as u64 + 2,
            "{case}: configs are not counted"
        );
    }
}

#[cfg(unix)]
#[test]
fn links_around_a_config_do_not_multiply_the_files_read() {
    let tree = TempDir::new("links");
    let write = |path: &str, text: &str| std::fs::write(tree.path().join(path), text).unwrap();
    for folder in [".git", "src"] {
        std::fs::create_dir(tree.path().join(folder)).unwrap();
    }
    for link in ["a", "b"] {
        std::os::unix::fs::symlink(".", tree.path().join(link)).unwrap();
    }
    write(
        "vite.config.ts",
        "import './a/vite.config';\nimport './b/vite.config';\nimport './src/used';\n",
    );
    write("src/used.ts", "console.log(1);\n");
    write("src/orphan.ts", "export const orphan = 1;\n");
    for args in [&["src"][..], &["src", "--follow-symlinks"]] {
        let (found, _) = findings_of(tree.path(), args);
        assert_eq!(found, ["unused-file orphan.ts \"\""], "{args:?}");
    }
}

#[test]
fn a_config_import_over_the_size_limit_is_not_its_namesake_in_the_scan() {
    let tree = TempDir::new("namesake");
    for folder in [".git", "shared", "src/shared"] {
        std::fs::create_dir_all(tree.path().join(folder)).unwrap();
    }
    let write = |path: &str, text: &str| std::fs::write(tree.path().join(path), text).unwrap();
    write("vite.config.ts", "import './shared/task';\n");
    write("shared/task.ts", &"console.log(1);\n".repeat(200));
    write("src/shared/task.ts", "console.log(2);\n");
    write("src/index.ts", "console.log(3);\n");
    for args in [["."], ["src"]] {
        let (found, _) = findings_of(
            tree.path(),
            &[args[0], "--max-size", "1kb", "--min-confidence", "0"],
        );
        assert_eq!(found, ["unused-file task.ts \"\""], "{args:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_linked_config_is_read_by_the_name_of_the_link() {
    let tree = TempDir::new("linked-config");
    for folder in [".git", "configs", "src"] {
        std::fs::create_dir(tree.path().join(folder)).unwrap();
    }
    let write = |path: &str, text: &str| std::fs::write(tree.path().join(path), text).unwrap();
    write("configs/vite", "import '../src/used';\n");
    std::os::unix::fs::symlink("configs/vite", tree.path().join("vite.config.ts")).unwrap();
    write("src/used.ts", "console.log(1);\n");
    write("src/orphan.ts", "export const orphan = 1;\n");
    for path in [".", "src"] {
        let (found, _) = findings_of(tree.path(), &[path, "--follow-symlinks"]);
        assert_eq!(found, ["unused-file orphan.ts \"\""], "{path}");
    }

    // A file with an extension of its own is read by that one.
    write(
        "configs/build.ts",
        "interface Options { a: string }\nexport const o = {} as Options;\nimport '../src/used';\n",
    );
    std::fs::remove_file(tree.path().join("vite.config.ts")).unwrap();
    std::os::unix::fs::symlink("configs/build.ts", tree.path().join("vite.config.js")).unwrap();
    let (found, _) = findings_of(tree.path(), &["src", "--follow-symlinks"]);
    assert_eq!(found, ["unused-file orphan.ts \"\""]);
    std::fs::remove_file(tree.path().join("vite.config.js")).unwrap();
    std::os::unix::fs::symlink("configs/vite", tree.path().join("vite.config.ts")).unwrap();

    // Paths in it may also start at the folder of the file itself.
    std::fs::create_dir(tree.path().join("configs/support")).unwrap();
    write("configs/vite", "import 'support/plugin';\n");
    write("configs/support/plugin.ts", "import '../../src/used';\n");
    let (found, _) = findings_of(tree.path(), &["src", "--follow-symlinks"]);
    assert_eq!(found, ["unused-file orphan.ts \"\""]);
}

#[cfg(unix)]
#[test]
fn a_path_from_the_project_in_a_config_wins_over_a_file_left_out_of_the_scan() {
    let tree = TempDir::new("context");
    for folder in [".git", "config", "src"] {
        std::fs::create_dir(tree.path().join(folder)).unwrap();
    }
    let write = |path: &str, text: &str| std::fs::write(tree.path().join(path), text).unwrap();
    write(
        "config/webpack.config.js",
        "module.exports = { entry: './src/start.ts' };\n",
    );
    write("src/start.ts", "console.log(1);\n");
    std::os::unix::fs::symlink("../src", tree.path().join("config/src")).unwrap();
    let args = [".", "--min-confidence", "0"];
    assert_eq!(findings_of(tree.path(), &args).0, [""; 0]);
    std::fs::remove_file(tree.path().join("config/src")).unwrap();
    std::fs::create_dir(tree.path().join("config/src")).unwrap();
    write("config/src/start.ts", "console.log(2);\n");
    write(".gitignore", "config/src\n");
    assert_eq!(findings_of(tree.path(), &args).0, [""; 0]);
}
