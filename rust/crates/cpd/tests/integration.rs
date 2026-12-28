// rust/crates/cpd/tests/integration.rs

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Output;

fn cpd_bin() -> PathBuf {
    // Compile-time CARGO_BIN_EXE_cpd: cargo guarantees the bin target is
    // built before integration tests run, with the correct target dir and
    // executable suffix. Do NOT shell out to `cargo build` here — each test
    // process doing so raced: cargo refreshes target/debug/cpd by removing
    // and re-creating a hardlink, and a parallel test spawning the binary in
    // that window failed with NotFound (flaked on macOS CI).
    PathBuf::from(env!("CARGO_BIN_EXE_cpd"))
}

fn maybe_bin() -> Option<PathBuf> {
    let bin = cpd_bin();
    if bin.exists() { Some(bin) } else { None }
}

fn run_cpd<I, S>(args: I) -> Option<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let bin = maybe_bin()?;
    Some(
        Command::new(&bin)
            .args(args)
            .output()
            .expect("failed to run cpd"),
    )
}

fn run_cpd_config(fixture: &str) -> Option<Output> {
    let config_path = fixtures_dir().join(fixture);
    run_cpd([
        "--config",
        config_path.to_str().unwrap(),
        "--reporters",
        "silent",
        ".",
    ])
}

fn assert_config_loads_successfully(fixture: &str) {
    let output = run_cpd_config(fixture).expect("cpd binary must exist");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("config file"),
        "config {} should not have config errors, got: {}",
        fixture,
        stderr
    );
    assert!(
        stderr.contains("Using config from"),
        "config {} should load config file, got: {}",
        fixture,
        stderr
    );
}

fn fixtures_dir() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests/fixtures");
    path
}

#[test]
fn help_exits_zero() {
    let output = run_cpd(["--help"]).expect("cpd binary must exist");
    assert!(output.status.success(), "--help must exit 0");
}

#[test]
fn list_prints_formats() {
    let output = run_cpd(["--list"]).expect("cpd binary must exist");
    assert!(output.status.success(), "--list must exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("javascript"),
        "--list must include 'javascript'"
    );
    assert!(stdout.contains("python"), "--list must include 'python'");
}

/// Run cpd in a given working directory (for config auto-discovery tests).
fn run_cpd_in_dir(dir: &std::path::Path) -> Option<Output> {
    let bin = maybe_bin()?;
    Some(
        Command::new(&bin)
            .args(["--reporters", "silent", "."])
            .current_dir(dir)
            .output()
            .expect("failed to run cpd"),
    )
}

/// Two files sharing one small function: the smallest clone that clears
/// `--min-tokens 10`, used by the reporter and path-handling tests below.
const GREET_DUP: &str = "function greet(name) {\n  const message = \"Hello, \" + name + \"!\";\n  console.log(message);\n  console.log(\"Welcome to the system\");\n  console.log(\"Have a nice day now\");\n  return message;\n}\n";

fn write_greet_pair(dir: &std::path::Path) {
    std::fs::write(dir.join("a.js"), GREET_DUP).expect("write a.js");
    std::fs::write(dir.join("b.js"), GREET_DUP).expect("write b.js");
}

/// Fresh temp root named after `name` with `subdir` (or the root itself when
/// empty) holding the greet pair. Returns (root, scan dir).
fn greet_root(name: &str, subdir: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("cpd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = if subdir.is_empty() {
        root.clone()
    } else {
        root.join(subdir)
    };
    std::fs::create_dir_all(&dir).expect("create scan dir");
    write_greet_pair(&dir);
    (root, dir)
}

/// Run cpd with `args` from `cwd` and assert it exited successfully.
fn run_ok_in(cwd: &std::path::Path, args: &[&str]) -> Output {
    let output = Command::new(cpd_bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("failed to run cpd");
    assert!(
        output.status.success(),
        "cpd must succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn read_json(path: &std::path::Path) -> serde_json::Value {
    let content = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()));
    serde_json::from_str(&content).expect("valid JSON")
}

/// Scan `dir` with `args` plus the json+silent reporters writing to `out`;
/// returns the parsed report and stderr.
/// Kind, similarity and matched tokens of every duplicate in a JSON report.
fn duplicate_shapes(report: &serde_json::Value) -> Vec<(String, Option<f64>, u64)> {
    report["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["kind"].as_str().unwrap().to_string(),
                d["similarity"].as_f64(),
                d["tokens"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn scan_json(
    dir: &std::path::Path,
    out: &std::path::Path,
    args: &[&str],
) -> (serde_json::Value, String) {
    let output = Command::new(cpd_bin())
        .args(args)
        .args([
            "--reporters",
            "json,silent",
            "--output",
            out.to_str().unwrap(),
        ])
        .arg(dir)
        .output()
        .expect("failed to run cpd");
    assert!(output.status.success(), "scan failed: {}", output.status);
    (
        read_json(&out.join("jscpd-report.json")),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

/// Run cpd on a scratch directory with `args`, delete the directory, and
/// return the exit code with stderr.
fn run_scratch(dir: &std::path::Path, args: &[&str]) -> (Option<i32>, String) {
    let mut full: Vec<std::ffi::OsString> = vec![dir.as_os_str().to_owned()];
    full.extend(args.iter().map(std::ffi::OsString::from));
    let output = run_cpd(full).expect("cpd binary must exist");
    std::fs::remove_dir_all(dir).ok();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

/// Temp dir named `name` holding the given (relative path, content) files.
fn config_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cpd-{name}-{}", std::process::id()));
    for (rel, content) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dir
}

/// Scan a temp dir named `name` that holds `files` with `args`, write the
/// report outside it and return the report. Both dirs go before the exit is
/// checked, so a scan that fails leaves nothing behind.
fn scan_scratch_json(name: &str, files: &[(&str, &str)], args: &[&str]) -> serde_json::Value {
    let root = config_dir(name, files);
    let out = std::env::temp_dir().join(format!("cpd-{name}-report-{}", std::process::id()));
    let output = Command::new(cpd_bin())
        .args(args)
        .args([
            "--reporters",
            "json,silent",
            "--output",
            out.to_str().unwrap(),
        ])
        .arg(&root)
        .output()
        .expect("failed to run cpd");
    let report = std::fs::read_to_string(out.join("jscpd-report.json"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&out);
    assert!(output.status.success(), "scan failed: {}", output.status);
    serde_json::from_str(&report.expect("the report")).expect("valid JSON")
}

/// Run cpd inside `dir` (config auto-discovery), delete it, return stderr.
fn stderr_in_dir(dir: &std::path::Path) -> String {
    let output = run_cpd_in_dir(dir).expect("cpd binary must exist");
    std::fs::remove_dir_all(dir).ok();
    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn dot_config_subfolder_is_discovered() {
    let dir = config_dir(
        "dotconfig",
        &[(".config/jscpd.json", r#"{"minTokens": 42}"#)],
    );

    let stderr = stderr_in_dir(&dir);
    assert!(
        stderr.contains("Using config from .config/jscpd.json"),
        "must discover .config/jscpd.json, got stderr: {}",
        stderr
    );
}

#[test]
fn root_config_wins_over_dot_config_subfolder() {
    let dir = config_dir(
        "dotconfig-prec",
        &[
            (".jscpd.json", r#"{"minTokens": 42}"#),
            (".config/jscpd.json", r#"{"minTokens": 99}"#),
        ],
    );

    let stderr = stderr_in_dir(&dir);
    assert!(
        stderr.contains("Using config from .jscpd.json"),
        "root .jscpd.json must take precedence, got stderr: {}",
        stderr
    );
}

#[test]
fn a_discovered_config_that_does_not_parse_stops_the_run() {
    // Going on with defaults would drop the file's threshold and ignores, and
    // a CI gate would pass without them, so this exits 1 like --config does.
    let dir = config_dir(
        "broken-discovered-config",
        &[
            (".jscpd.json", "{\n  \"threshold\": 0,\n}\n"),
            ("a.js", "const a = 1;\n"),
        ],
    );
    let Some(output) = run_cpd_in_dir(&dir) else {
        return;
    };
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("config file .jscpd.json"),
        "stderr: {stderr}"
    );
}

#[test]
fn a_broken_config_passed_over_for_a_good_one_is_only_a_warning() {
    // The run uses the first config file that reads, and names the broken one.
    let broken = "{\n  \"threshold\": 0,\n}\n";
    for (name, good, used) in [
        (
            "broken-then-dot-config",
            (".config/jscpd.json", "{ \"minTokens\": 10 }\n"),
            ".config/jscpd.json",
        ),
        (
            "broken-then-package-json",
            ("package.json", "{ \"jscpd\": { \"minTokens\": 10 } }\n"),
            "package.json",
        ),
    ] {
        let dir = config_dir(
            name,
            &[(".jscpd.json", broken), good, ("a.js", "const a = 1;\n")],
        );
        let Some(output) = run_cpd_in_dir(&dir) else {
            return;
        };
        std::fs::remove_dir_all(&dir).ok();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!("Using config from {used}"))
                && stderr.contains("config file .jscpd.json line 3"),
            "{name}: {stderr}"
        );
    }
}

#[test]
fn config_files_that_all_fail_to_read_stop_the_run() {
    // A .jscpd.json in UTF-16, as Windows PowerShell 5 writes `echo '{}' >
    // .jscpd.json`, cannot be read; it is not a missing file.
    let dir = config_dir(
        "unreadable-configs",
        &[
            (".config/jscpd.json", "{ \"minTokens\": 10, }\n"),
            ("a.js", "const a = 1;\n"),
        ],
    );
    std::fs::write(dir.join(".jscpd.json"), b"\xff\xfe{\x00}\x00").unwrap();
    let Some(output) = run_cpd_in_dir(&dir) else {
        return;
    };
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("config file .jscpd.json:")
            && stderr.contains("config file .config/jscpd.json line 1"),
        "stderr: {stderr}"
    );
}

#[test]
fn console_colors_follow_the_terminal_no_color_and_force_color() {
    // The test reads cpd's stdout through a pipe, so it is not a terminal.
    let (root, dir) = greet_root("console-colors", "src");
    let run = |env: &[(&str, &str)]| {
        let mut command = Command::new(cpd_bin());
        command
            .args([
                "--min-tokens",
                "10",
                "--reporters",
                "console,badge",
                "--output",
            ])
            .arg(root.join("report"))
            .arg(&dir)
            .env_remove("NO_COLOR")
            .env_remove("FORCE_COLOR");
        for (key, value) in env {
            command.env(key, value);
        }
        let output = command.output().expect("failed to run cpd");
        assert!(output.status.success(), "{env:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let piped = run(&[]);
    let forced = run(&[("FORCE_COLOR", "1")]);
    let forced_off = run(&[("FORCE_COLOR", "0"), ("NO_COLOR", "")]);
    let no_color_forced = run(&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")]);
    let flag_wins = {
        let mut command = Command::new(cpd_bin());
        let output = command
            .args(["--min-tokens", "10", "--no-colors"])
            .arg(&dir)
            .env("FORCE_COLOR", "1")
            .output()
            .expect("failed to run cpd");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    std::fs::remove_dir_all(&root).ok();
    for (name, text) in [
        ("piped", &piped),
        ("FORCE_COLOR=0", &forced_off),
        ("--no-colors", &flag_wins),
    ] {
        assert!(text.contains("Found 1"), "{name}: {text}");
        assert!(!text.contains('\x1b'), "{name}: {text}");
    }
    for (name, text) in [
        ("FORCE_COLOR=1", &forced),
        ("NO_COLOR=1 FORCE_COLOR=1", &no_color_forced),
    ] {
        assert!(text.contains("\x1b[1m"), "{name}: {text}");
        assert!(text.contains("\x1b[32mBadge saved to"), "{name}: {text}");
    }
}

#[test]
fn a_package_json_that_does_not_parse_is_only_a_warning() {
    // It may hold no jscpd section at all, so the run goes on.
    let dir = config_dir(
        "broken-package-json",
        &[
            ("package.json", "{ \"name\": \"x\", }\n"),
            ("a.js", "const a = 1;\n"),
        ],
    );
    let Some(output) = run_cpd_in_dir(&dir) else {
        return;
    };
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("config file package.json"),
        "stderr: {stderr}"
    );
}

#[test]
fn a_config_beside_the_scanned_path_is_not_read() {
    // `npx jscpd ../project` reads config from the working directory only; a
    // `.jscpd.json` inside the scanned project (fixtures/ has one with
    // `"silent": true`) must not silence `-r ai`.
    let dir = config_dir(
        "scanned-path-config",
        &[
            ("project/.jscpd.json", r#"{"silent": true}"#),
            ("project/a.js", "const a = 1;\n"),
            ("elsewhere/keep.txt", "no config here\n"),
        ],
    );
    let Some(bin) = maybe_bin() else { return };
    let output = Command::new(&bin)
        .args(["--reporters", "silent", "../project"])
        .current_dir(dir.join("elsewhere"))
        .output()
        .expect("failed to run cpd");
    let stderr = String::from_utf8_lossy(&output.stderr);
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        !stderr.contains("Using config from"),
        "only the working directory is searched, got stderr: {stderr}"
    );
}

#[test]
fn unknown_format_is_an_error() {
    // #964 made this a warning; #1047 makes it fatal, because a scan that
    // matches no files otherwise reports a clean run with exit 0.
    let output = run_cpd(["--format", "zzzznotalang", "--reporters", "silent", "."])
        .expect("cpd binary must exist");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {}", stderr);
    assert!(
        stderr.contains("Error: --format: 'zzzznotalang' is not a supported format"),
        "unknown --format must be an error, got stderr: {}",
        stderr
    );
}

#[test]
fn custom_format_from_formats_names_is_accepted() {
    let output = run_cpd([
        "--format",
        "zzzzcustom",
        "--formats-names",
        "zzzzcustom:Zzzzfile",
        "--reporters",
        "silent",
        ".",
    ])
    .expect("cpd binary must exist");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("not a supported format"),
        "a format introduced by --formats-names must be accepted, got stderr: {}",
        stderr
    );
}

#[test]
fn known_format_prints_no_warning() {
    let output = run_cpd(["--format", "csharp", "--reporters", "silent", "."])
        .expect("cpd binary must exist");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("not a supported format"),
        "known --format must not warn, got stderr: {}",
        stderr
    );
}

/// Run cpd over a scratch copy of the greet pair with `args`; returns
/// (exit code, stdout, stderr).
fn run_on_greet_pair(name: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let dir = config_dir(name, &[("a.js", GREET_DUP), ("b.js", GREET_DUP)]);
    let output = Command::new(cpd_bin())
        .args(args)
        .args(["--min-tokens", "10"])
        .arg(&dir)
        .output()
        .expect("failed to run cpd");
    std::fs::remove_dir_all(&dir).ok();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn store_flag_prints_warning() {
    let (code, _, stderr) = run_on_greet_pair(
        "store-flag",
        &["--store", "leveldb", "--reporters", "silent"],
    );
    assert_eq!(code, Some(0), "the flag is ignored, not refused: {stderr}");
    assert!(
        stderr.contains("Warning: External stores not supported")
            && stderr.contains("--store flag ignored"),
        "--store must print warning, got stderr: {}",
        stderr
    );
}

#[test]
fn time_printed_automatically() {
    let (_, stdout, _) =
        run_on_greet_pair("time-console", &["--reporters", "console", "--no-colors"]);
    let time = stdout
        .lines()
        .find_map(|l| l.strip_prefix("time: "))
        .unwrap_or_else(|| panic!("timing should be printed automatically, got: {stdout}"));
    let number = time.trim_end_matches("ms").trim_end_matches('s');
    assert!(
        number.parse::<f64>().is_ok() && number != time,
        "a duration in ms or s, got: {time}"
    );
}

#[test]
fn time_not_printed_for_silent() {
    let (_, stdout, _) = run_on_greet_pair("time-silent", &["--reporters", "silent"]);
    assert!(
        !stdout.contains("time:"),
        "timing should NOT be printed for silent reporter, got: {}",
        stdout
    );
}

#[test]
fn explicit_config_malformed_json_exits_with_error() {
    let output = run_cpd_config("malformed_json.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "malformed config must exit non-zero, got: {}",
        output.status
    );
    assert!(
        stderr.contains("config file"),
        "stderr must mention 'config file', got: {}",
        stderr
    );
    assert!(
        stderr.contains("ParseError")
            || stderr.contains("parse")
            || stderr.contains("trailing comma")
            || stderr.contains("expected"),
        "stderr must mention JSON parse error, got: {}",
        stderr
    );
}

#[test]
fn explicit_config_unknown_field_warns() {
    let output = run_cpd_config("unknown_fields.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "unknown field must not be fatal, got: {}",
        output.status
    );
    assert!(
        stderr.contains("minTokenz"),
        "stderr must mention the unknown field 'minTokenz', got: {}",
        stderr
    );
    assert!(
        stderr.contains("unknown field"),
        "stderr must contain 'unknown field', got: {}",
        stderr
    );
}

#[test]
fn explicit_config_invalid_mode_warns() {
    let output = run_cpd_config("invalid_mode.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "invalid mode must not be fatal, got: {}",
        output.status
    );
    assert!(
        stderr.contains("mode"),
        "stderr must mention 'mode', got: {}",
        stderr
    );
    assert!(
        stderr.contains("fast"),
        "stderr must mention 'fast', got: {}",
        stderr
    );
    assert!(
        stderr.contains("mild") || stderr.contains("weak") || stderr.contains("strict"),
        "stderr must mention valid modes, got: {}",
        stderr
    );
}

#[test]
fn explicit_config_valid_succeeds() {
    let output = run_cpd_config("valid.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "valid config must exit 0, got: {}",
        output.status
    );
    assert!(
        stderr.contains("Using config from"),
        "should load config file, got: {}",
        stderr
    );
}

#[test]
fn explicit_config_type_mismatch_exits_with_error() {
    let output = run_cpd_config("type_mismatch.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "type mismatch config must exit non-zero, got: {}",
        output.status
    );
    assert!(
        stderr.contains("config file") || stderr.contains("invalid type"),
        "stderr must mention config/type error, got: {}",
        stderr
    );
}

#[test]
fn explicit_config_v4_fields_warns() {
    let output = run_cpd_config("v4_fields.jscpd.json").expect("cpd binary must exist");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "v4 removed fields must not be fatal, got: {}",
        output.status
    );
    assert!(
        stderr.contains("removed from config file in v5"),
        "stderr must warn about removed v4 fields, got: {}",
        stderr
    );
}

#[test]
fn config_with_ignore_and_ignore_pattern_succeeds() {
    assert_config_loads_successfully("v4_ignore_and_pattern.jscpd.json");
}

#[test]
fn config_with_ignore_pattern_regex_succeeds() {
    assert_config_loads_successfully("v4_ignore_pattern_regex.jscpd.json");
}

#[test]
fn config_with_mixed_v4_fields_and_ignore_succeeds() {
    assert_config_loads_successfully("v4_mixed_ignore_fields.jscpd.json");
}

#[test]
fn config_with_jsonc_comments_and_ignore_succeeds() {
    assert_config_loads_successfully("v4_ignore_with_jsonc.jscpd.json");
}

#[test]
fn cli_ignore_flag_accepted() {
    let output = run_cpd([
        "--ignore",
        "*.test.js,*.spec.ts",
        "--reporters",
        "silent",
        ".",
    ])
    .expect("cpd binary must exist");

    assert!(
        output.status.success(),
        "--ignore flag must be accepted, got: {}",
        output.status
    );
}

/// `--ignore` sees an absolute scan path, and the path of a config, as it
/// sees the relative one: the folders above the working directory don't
/// count (#1354).
#[test]
fn ignore_globs_see_an_absolute_scan_path_as_its_relative_form() {
    let Some(_) = maybe_bin() else { return };
    let (root, src) = greet_root("ignore-absolute-path", "proj/src");
    let proj = root.join("proj");
    let out = root.join("report");
    let sources = |args: &[&str]| {
        let _ = std::fs::remove_dir_all(&out);
        let report = [
            "--min-tokens",
            "10",
            "--reporters",
            "json,silent",
            "--output",
            out.to_str().unwrap(),
        ];
        run_ok_in(&proj, &[args, &report].concat());
        read_json(&out.join("jscpd-report.json"))["statistics"]["total"]["sources"].as_u64()
    };
    let absolute = src.to_str().unwrap();
    assert_eq!(sources(&["src", "--ignore", "proj/**"]), Some(2));
    assert_eq!(sources(&[absolute, "--ignore", "proj/**"]), Some(2));
    assert_eq!(
        sources(&[absolute, "--ignore", "src/b.js"]),
        Some(1),
        "a glob from the working directory still counts"
    );
    std::fs::write(
        proj.join(".jscpd.json"),
        r#"{"path": ["src"], "ignore": ["proj/**"]}"#,
    )
    .unwrap();
    assert_eq!(sources(&[]), Some(2), "a path from the config");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ignore_add_keeps_the_ignore_list_of_the_config() {
    let Some(_) = maybe_bin() else { return };
    let (root, src) = greet_root("ignore-add", "proj/src");
    std::fs::write(src.join("c.js"), GREET_DUP).unwrap();
    let proj = root.join("proj");
    std::fs::write(
        proj.join(".jscpd.json"),
        r#"{"path": ["src"], "ignore": ["**/b.js"]}"#,
    )
    .unwrap();
    let out = root.join("report");
    let sources = |args: &[&str]| {
        let _ = std::fs::remove_dir_all(&out);
        let report = [
            "--min-tokens",
            "10",
            "--reporters",
            "json,silent",
            "--output",
            out.to_str().unwrap(),
        ];
        run_ok_in(&proj, &[args, &report].concat());
        read_json(&out.join("jscpd-report.json"))["statistics"]["total"]["sources"].as_u64()
    };
    assert_eq!(sources(&[]), Some(2));
    assert_eq!(sources(&["--ignore-add", "**/c.js"]), Some(1));
    assert_eq!(sources(&["--ignore", "**/c.js"]), Some(2));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cli_ignore_pattern_flag_accepted() {
    let output = run_cpd(["--ignore-pattern", "function", "--reporters", "silent", "."])
        .expect("cpd binary must exist");

    assert!(
        output.status.success(),
        "--ignore-pattern flag must be accepted, got: {}",
        output.status
    );
}

#[test]
fn cli_invalid_ignore_pattern_regex_warns() {
    let output = run_cpd(["--ignore-pattern", "(", "--reporters", "silent", "."])
        .expect("cpd binary must exist");

    assert!(
        output.status.success(),
        "an invalid --ignore-pattern must not abort the scan, got: {}",
        output.status
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Warning: --ignore-pattern: invalid regex '(' is skipped"),
        "invalid regex must produce a warning, got: {}",
        stderr
    );
}

#[test]
fn cli_ignore_takes_a_glob_with_alternatives_in_braces() {
    let code = "function f(a, b) { return a * 2 + b; }\n".repeat(12);
    let files = [
        ("a.ts", code.as_str()),
        ("a.test.ts", code.as_str()),
        ("a.spec.ts", code.as_str()),
        ("gen/b.ts", code.as_str()),
    ];
    let report = scan_scratch_json(
        "ignore-braces",
        &files,
        &["--ignore", "**/*.{test,spec}.ts,**/gen/**"],
    );
    assert_eq!(report["statistics"]["total"]["sources"], 1);
}

#[test]
fn cli_invalid_glob_warns() {
    for flag in ["--ignore", "--ignore-add", "--pattern"] {
        let output =
            run_cpd([flag, "src/{a", "--reporters", "silent", "."]).expect("cpd binary must exist");
        assert!(output.status.success(), "{flag}: got {}", output.status);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "Warning: {flag}: invalid glob 'src/{{a' is skipped"
            )),
            "{flag}: got: {stderr}"
        );
    }
}

/// Regression: config-file `ignorePattern` entries without glob characters used
/// to be resolved against the config directory as if they were paths, which
/// silently disabled plain regexes such as `Copyright 2026 Example Authors`.
#[test]
fn config_ignore_pattern_without_glob_chars_is_applied() {
    let Some(bin) = maybe_bin() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("cpd-ignore-pattern-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let header = "// Copyright 2026 Example Authors\n// Licensed under the Example License\n// you may not use this file except in compliance\n// You may obtain a copy of the License\n";
    for (name, body) in [("a.cs", "int alpha = 1;"), ("b.cs", "int beta = 2;")] {
        std::fs::write(dir.join(name), format!("{header}{body}\n")).unwrap();
    }
    let config = dir.join("plain.jscpd.json");
    std::fs::write(
        &config,
        r#"{"ignorePattern": ["Copyright 2026 Example Authors", "Licensed under the Example License", "you may not use this file", "You may obtain a copy"]}"#,
    )
    .unwrap();

    let scan = |extra: &[&str]| {
        let output = Command::new(&bin)
            .args([
                "--min-tokens",
                "4",
                "--min-lines",
                "2",
                "--reporters",
                "console",
                "--no-colors",
            ])
            .args(extra)
            .arg(&dir)
            .output()
            .expect("failed to run cpd");
        assert!(output.status.success(), "scan failed: {}", output.status);
        String::from_utf8_lossy(&output.stdout).to_string()
    };

    let without = scan(&[]);
    assert!(
        without.contains("Found 1 clones."),
        "the shared header must be a clone without ignorePattern, got: {without}"
    );
    let with = scan(&["--config", config.to_str().unwrap()]);
    assert!(
        with.contains("Found 0 clones."),
        "plain ignorePattern entries from the config file must remove the clone, got: {with}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A clone that reaches back to where its two files start to agree (issue
/// #1319) is not reported a second time by the windows inside it: the two
/// protobuf fixtures, which differ in names only, give two clones that don't
/// overlap under `--ignore-identifiers`.
#[test]
fn a_clone_is_not_reported_again_over_its_own_lines() {
    if maybe_bin().is_none() {
        return;
    }
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/protobuf");
    let dir = std::env::temp_dir().join(format!("cpd-reach-back-{}", std::process::id()));
    let out = std::env::temp_dir().join(format!("cpd-reach-back-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["file1.proto", "file2.proto"] {
        std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
    let (json, _) = scan_json(&dir, &out, &["--min-tokens", "50", "--ignore-identifiers"]);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
    let lines: Vec<(u64, u64)> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["firstFile"]["start"].as_u64().unwrap(),
                d["firstFile"]["end"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(lines, [(1, 44), (49, 103)]);
}

/// Two scan paths with a file of one name each: the report tells them apart
/// by their folders (#1324).
#[test]
fn files_of_one_name_in_two_scan_paths_keep_their_folders() {
    if maybe_bin().is_none() {
        return;
    }
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/same-name-demo");
    let out = std::env::temp_dir().join(format!("cpd-same-name-{}", std::process::id()));
    let billing = demo.join("billing");
    let (json, _) = scan_json(&demo.join("returns"), &out, &[billing.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&out);
    // Windows writes its own separator.
    let name = |file: &serde_json::Value| file["name"].as_str().unwrap().replace('\\', "/");
    let names: Vec<(String, String)> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (name(&d["firstFile"]), name(&d["secondFile"])))
        .collect();
    assert_eq!(
        names,
        [("billing/rates.js".into(), "returns/rates.js".into())]
    );
}

/// Type-2 detection (issue #998): renamed identifiers are only a clone with
/// `--ignore-identifiers`, and such a clone is reported as `kind: renamed`
/// while an exact copy in the same run stays `kind: exact`.
#[test]
fn ignore_identifiers_reports_renamed_and_exact_kinds() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cpd-type2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let body = |f: &str, p: &str, acc: &str| {
        format!(
            "export function {f}({p}, rate) {{\n  let {acc} = 0;\n  for (const it of {p}) {{\n    {acc} += it.price * it.quantity;\n  }}\n  const tax = {acc} * rate;\n  return {{ {acc}, tax, total: {acc} + tax }};\n}}\n"
        )
    };
    std::fs::write(dir.join("a.js"), body("cartTotal", "items", "subtotal")).unwrap();
    std::fs::write(dir.join("b.js"), body("basketTotal", "entries", "net")).unwrap();
    std::fs::write(dir.join("c.js"), body("cartTotal", "items", "subtotal")).unwrap();
    // The report must not land inside the scanned directory: the JSON file
    // itself would be scanned on the next run and its repeated snippets
    // would show up as exact clones.
    let out = std::env::temp_dir().join(format!("cpd-type2-report-{}", std::process::id()));
    let scan = |extra: &[&str]| {
        let (json, _) = scan_json(
            &dir,
            &out,
            &[&["--min-tokens", "20", "--min-lines", "3"][..], extra].concat(),
        );
        let mut kinds: Vec<String> = json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["kind"].as_str().unwrap().to_string())
            .collect();
        kinds.sort();
        kinds
    };

    assert_eq!(
        scan(&[]),
        vec!["exact"],
        "only the verbatim copy is a clone by default"
    );
    assert_eq!(
        scan(&["--ignore-identifiers"]),
        vec!["exact", "renamed"],
        "the renamed pair joins as a renamed clone; the copy stays exact"
    );
    assert_eq!(
        scan(&["--ignore-identifiers", "--kind", "renamed"]),
        vec!["renamed"],
        "--kind keeps only the kinds it names"
    );
    assert_eq!(
        scan(&["--ignore-identifiers", "--kind", "exact,renamed"]),
        vec!["exact", "renamed"]
    );
    let (json, _) = scan_json(
        &dir,
        &out,
        &[
            "--min-tokens",
            "20",
            "--min-lines",
            "3",
            "--ignore-identifiers",
            "--kind",
            "exact",
        ],
    );
    assert_eq!(
        json["statistics"]["total"]["clones"], 1,
        "statistics count the clones reported, not the ones filtered out"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
}

/// Consistent matching (issue #1217), in every language of
/// `fixtures/type2-demo/consistent`: `two` renames every name of `one`, one
/// for one, and `three` has `x` where `one` has `a`, `b` and `c`.
/// `--ignore-identifiers` pairs `one` with `two` only, as `=consistent`
/// does; `=blind` pairs it with both.
#[test]
fn consistent_identifiers_pair_one_name_with_one_name_in_every_language() {
    if maybe_bin().is_none() {
        return;
    }
    let demo = common::repo_root().join("fixtures/type2-demo/consistent");
    let out = std::env::temp_dir().join(format!("cpd-consistent-report-{}", std::process::id()));
    for language in [
        "python",
        "javascript",
        "typescript",
        "java",
        "csharp",
        "go",
        "rust",
        "markdown",
    ] {
        let pairs = |matching: &str| {
            let (json, _) = scan_json(&demo.join(language), &out, &[matching]);
            let stem = |side: &serde_json::Value| {
                let name = side["name"].as_str().unwrap();
                let stem = Path::new(name).file_stem().unwrap().to_string_lossy();
                stem.to_lowercase()
            };
            let mut pairs: Vec<(String, String)> = json["duplicates"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| {
                    let (a, b) = (stem(&d["firstFile"]), stem(&d["secondFile"]));
                    if a <= b { (a, b) } else { (b, a) }
                })
                .collect();
            pairs.sort();
            pairs
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            pairs("--ignore-identifiers=blind"),
            [pair("one", "three"), pair("one", "two")],
            "{language}: blind matching pairs any names"
        );
        for matching in ["--ignore-identifiers", "--ignore-identifiers=consistent"] {
            assert_eq!(
                pairs(matching),
                [pair("one", "two")],
                "{language}: {matching}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&out);
}

/// `fixtures/type2-demo/members`: `server.js` renames the parameters of
/// `client.js` and keeps its fields, `this.url = address` for
/// `this.url = url`. A member is another name than a local of its text, so
/// the class is one clone; with one name for both it fell apart.
#[test]
fn consistent_identifiers_tell_a_member_from_a_local() {
    if maybe_bin().is_none() {
        return;
    }
    let demo = common::repo_root().join("fixtures/type2-demo/members");
    let out = std::env::temp_dir().join(format!("cpd-members-report-{}", std::process::id()));
    let (json, _) = scan_json(&demo, &out, &["--ignore-identifiers"]);
    let clones: Vec<(u64, u64, u64)> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let lines =
                |f: &serde_json::Value| (f["start"].as_u64().unwrap(), f["end"].as_u64().unwrap());
            let ((a_start, a_end), (b_start, b_end)) =
                (lines(&d["firstFile"]), lines(&d["secondFile"]));
            assert_eq!((a_start, a_end), (b_start, b_end), "{d}");
            (a_start, a_end, d["tokens"].as_u64().unwrap())
        })
        .collect();
    assert_eq!(clones, [(1, 15, 81)], "the whole class");
    let _ = std::fs::remove_dir_all(&out);
}

/// Where a member's name comes from does not cut identical text: a copy
/// whose first name is a member on one side only, an HTML section in a Vue
/// template and in Svelte markup, and `this.` that `--ignore-pattern` drops.
#[test]
fn consistent_identifiers_keep_identical_text_whole_around_members() {
    if maybe_bin().is_none() {
        return;
    }
    // The names one run finds a clone of, with its tokens.
    let clones = |name: &str, files: &[(&str, &str)], args: &[&str]| -> Vec<u64> {
        scan_scratch_json(name, files, args)["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["tokens"].as_u64().unwrap())
            .collect()
    };
    // `url` is a local in one and a member in the other, and the copies of
    // `options.url` lie further on than a window reaches.
    let steps: String = (0..6)
        .map(|i| format!("  const step{i} = compute(limit, {i}) + offset * {i};\n"))
        .collect();
    let parts: String = (0..6)
        .map(|i| format!("  const part{i} = options.url + '/{i}' + options.port * {i};\n"))
        .collect();
    let a = format!(
        "function a(options) {{\n  const target = url;\n{steps}{parts}  return target;\n}}\n"
    );
    let b = format!(
        "function b(options) {{\n  const target = this.url;\n{steps}{parts}  return target;\n}}\n"
    );
    let files = [("a.js", a.as_str()), ("b.js", b.as_str())];
    let blind = clones(
        "member-start-blind",
        &files,
        &["--ignore-identifiers=blind"],
    );
    let consistent = clones("member-start", &files, &["--ignore-identifiers"]);
    // The clone does not show the dot before the first `url`, so it is a
    // local on both sides.
    assert_eq!(consistent, blind);
    assert_eq!(consistent.len(), 1, "{consistent:?}");

    let section: String = (0..10)
        .map(|i| {
            format!(
                "    <p>We ship worldwide. We pack every order by hand. Item {i} is ready.</p>\n"
            )
        })
        .collect();
    let vue = format!("<template>\n  <section>\n{section}  </section>\n</template>\n");
    let svelte = format!("<section>\n{section}</section>\n");
    let markup = clones(
        "member-html",
        &[("Faq.vue", vue.as_str()), ("Faq.svelte", svelte.as_str())],
        &["--ignore-identifiers"],
    );
    assert_eq!(markup.len(), 1, "{markup:?}");

    let pattern = clones(
        "member-pattern",
        &[
            (
                "a.js",
                "function setup(url, port) {\n  this.url = url;\n  this.port = port;\n  connect(url, port);\n  log(url, port);\n  return url + port;\n}\n",
            ),
            (
                "b.js",
                "function setup(url, port) {\n  url = url;\n  port = port;\n  connect(url, port);\n  log(url, port);\n  return url + port;\n}\n",
            ),
        ],
        &[
            "--ignore-identifiers",
            "--ignore-pattern",
            "this\\.",
            "--min-tokens",
            "20",
            "--min-lines",
            "3",
        ],
    );
    assert_eq!(
        pattern,
        [36],
        "the whole function, as without --ignore-identifiers"
    );
}

/// A Markdown page that starts with a horizontal rule and documents a
/// Python stub (issue #1223): the `...` of the stub closed front matter that
/// never opened, the two regions overlapped and the scan aborted. The fence
/// is Python like any other.
#[test]
fn a_page_that_starts_with_a_rule_keeps_its_fences() {
    if maybe_bin().is_none() {
        return;
    }
    let page = "---\n\nThe protocol a store implements.\n\n```python\nclass Store(Protocol):\n    def get(self, key: str) -> bytes:\n        ...\n\n    def put(self, key: str, value: bytes) -> None:\n        ...\n```\n";
    let json = scan_scratch_json(
        "front-matter",
        &[("store.md", page), ("cache.md", page)],
        &["--min-tokens", "20", "--min-lines", "2"],
    );
    let formats: Vec<&str> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["format"].as_str().unwrap())
        .collect();
    assert_eq!(formats, ["python"], "{json}");
}

/// A file copied into two fences of a Markdown page, matched across formats.
/// The page's block comes first in the pool, and the clone, put in path
/// order, gave the file the page's lines between the fences: 6 of its 13
/// lines counted as duplicated.
#[test]
fn a_file_copied_into_fences_keeps_its_own_duplicated_lines() {
    if maybe_bin().is_none() {
        return;
    }
    let code = "export function subtotal(items) {\n  let sum = 0;\n  for (const item of items) {\n    sum += item.price * item.count;\n  }\n  return sum;\n}\n\nexport function discount(sum, rate) {\n  const off = Math.round(sum * rate);\n  console.log('discount', sum, rate, off);\n  return sum - off;\n}\n";
    let (subtotal, discount) = code.split_once("\n\n").unwrap();
    let page = format!(
        "# Totals\n\nFirst we add up the items:\n\n```js\n{subtotal}\n```\n\nThen we take a discount off the sum\nand say so in the log, which is\nhandy when you debug the cart.\n\n```js\n{discount}```\n"
    );
    let json = scan_scratch_json(
        "fenced-copy",
        &[("a.ts", code), ("z.md", &page)],
        &[
            "--min-tokens",
            "15",
            "--cross-formats",
            "javascript,typescript",
        ],
    );
    let typescript = &json["statistics"]["formats"]["typescript"];
    assert_eq!(
        (&typescript["lines"], &typescript["duplicatedLines"]),
        (&serde_json::json!(13), &serde_json::json!(13)),
        "{json}"
    );
}

/// A Razor view is one stream of its HTML and of the C# of its `@` blocks,
/// in the order of the text (issue #1221). The HTML and then the C# went
/// back to line 1 where the C# began, and a clone across that seam ended
/// before it started; a debug build panicked on it.
#[test]
fn a_razor_view_is_read_in_the_order_of_its_text() {
    if maybe_bin().is_none() {
        return;
    }
    // The lines of the first file of every clone; no fragment goes back.
    let clones = |json: &serde_json::Value| -> Vec<(u64, u64)> {
        let mut clones: Vec<_> = json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                assert_eq!(d["format"], "razor", "{d}");
                for side in ["firstFile", "secondFile"] {
                    assert!(d[side]["start"].as_u64() <= d[side]["end"].as_u64(), "{d}");
                }
                let line = |key: &str| d["firstFile"][key].as_u64().unwrap();
                (line("start"), line("end"))
            })
            .collect();
        clones.sort_unstable();
        clones
    };
    let demo = common::repo_root().join("fixtures/razor");
    let out = std::env::temp_dir().join(format!("cpd-razor-report-{}", std::process::id()));
    let (json, _) = scan_json(
        &demo,
        &out,
        &[
            "--ignore-identifiers",
            "--min-tokens",
            "10",
            "--min-lines",
            "2",
        ],
    );
    let _ = std::fs::remove_dir_all(&out);
    assert!(!clones(&json).is_empty(), "{json}");

    // Two copies of a view, one changed in its C# on line 5 and in its HTML
    // on line 48: the text before the first change, between the two and
    // after the second.
    let page = std::fs::read_to_string(demo.join("page1.cshtml")).unwrap();
    let changed = page
        .replacen("Model.Count();", "Model.Count() + 0;", 1)
        .replacen(
            "<p class=\"summary\">Showing",
            "<p class=\"total\">Listing",
            1,
        );
    let json = scan_scratch_json(
        "razor-seam",
        &[("a.cshtml", page.as_str()), ("b.cshtml", changed.as_str())],
        &["--min-tokens", "20", "--min-lines", "2"],
    );
    assert_eq!(clones(&json), [(1, 5), (5, 48), (48, 71)], "{json}");
}

#[test]
fn an_unknown_kind_is_an_error() {
    let dir = config_dir("kind-typo", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--kind", "exact,renamd"]);
    assert_eq!(
        code,
        Some(1),
        "a typo must not filter out every clone: {stderr}"
    );
    assert!(stderr.contains("unknown clone kind 'renamd'"), "{stderr}");
}

#[test]
fn a_kind_whose_detector_is_off_warns() {
    for (kind, missing) in [
        ("ast", "--similarity"),
        ("gap", "--max-gap-lines"),
        ("similar", "--max-gap-lines or --similarity"),
        (
            "renamed",
            "--ignore-identifiers, --ignore-literals or --ignore-annotations",
        ),
        ("semantic", "--semantic"),
    ] {
        let dir = config_dir(&format!("kind-off-{kind}"), &[("a.js", GREET_DUP)]);
        let (code, stderr) = run_scratch(&dir, &["--kind", kind, "--reporters", "silent"]);
        assert_eq!(code, Some(0), "{kind}: {stderr}");
        let warning = format!("--kind {kind}: no such clones are found without {missing}");
        assert!(stderr.contains(&warning), "{kind}: {stderr}");
    }
}

/// `--complexity` (no clone detection): the summary ranked by complexity,
/// written as `jscpd-complexity.json` next to where a clone report would go.
#[test]
fn complexity_reports_without_detecting_clones() {
    if maybe_bin().is_none() {
        return;
    }
    let branchy = "export function route(req) {\n  if (req.a && req.b) {\n    return 1;\n  }\n  for (const x of req.items) {\n    if (x || req.c) { return 2; }\n  }\n  return 3;\n}\n";
    let flat = "export function name(user) {\n  const first = user.first;\n  const last = user.last;\n  return first + ' ' + last;\n}\n";
    let dir = config_dir(
        "complexity-mode",
        &[
            ("src/route.js", branchy),
            ("src/name.js", flat),
            ("src/copy.js", flat),
        ],
    );
    let out = dir.join("out");
    let output = run_ok_in(
        &dir,
        &[
            "src",
            "--complexity",
            "--min-tokens",
            "5",
            "-r",
            "json,console",
            "-o",
            "out",
            "--no-colors",
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = read_json(&out.join("jscpd-complexity.json"));
    std::fs::remove_dir_all(&dir).ok();

    assert!(
        stdout.contains("Complexity (by complexity; 3 files"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("DUP%") && !stdout.contains("Clone"),
        "no clone output: {stdout}"
    );
    let files = report["summary"]["files"].as_array().unwrap();
    assert_eq!(report["summary"]["by"], "complexity");
    assert_eq!(files[0]["path"], "route.js", "{report}");
    assert_eq!(
        files[0]["complexity"], 6,
        "1 function + if, &&, for, if, ||"
    );
    assert!(files.iter().all(|f| f["duplicatedLines"] == 0), "{report}");
}

/// `--dashboard`: one screen with every section, filled from one run.
#[test]
fn dashboard_shows_duplication_complexity_and_dead_code() {
    if maybe_bin().is_none() {
        return;
    }
    let branchy = "export function route(req) {\n  if (req.a && req.b) {\n    return 1;\n  }\n  for (const x of req.items) {\n    if (x || req.c) { return 2; }\n  }\n  return 3;\n}\n";
    let dir = config_dir(
        "dashboard",
        &[
            (
                "package.json",
                r#"{"name": "demo", "main": "src/index.js"}"#,
            ),
            (
                "src/index.js",
                "import { route } from './route.js';\nroute({ items: [] });\n",
            ),
            ("src/route.js", branchy),
            ("src/a.js", GREET_DUP),
            ("src/b.js", GREET_DUP),
        ],
    );
    let output = run_ok_in(&dir, &["--dashboard", "--no-colors", "--min-tokens", "20"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    std::fs::remove_dir_all(&dir).ok();

    for section in [
        "── Project",
        "── Duplication",
        "── Complexity",
        "── Dead code",
    ] {
        assert!(stdout.contains(section), "missing {section}: {stdout}");
    }
    assert!(stdout.contains("1 clone (1 exact)"), "{stdout}");
    assert!(
        stdout.contains("src/a.js") || stdout.contains("a.js"),
        "{stdout}"
    );
    assert!(
        stdout.contains("unused-file"),
        "a.js and b.js are never imported: {stdout}"
    );
}

/// The dashboard is subject to the same exit gates as a clone run, and
/// refuses the same bad options as `--dead-code`.
#[test]
fn dashboard_applies_exit_gates() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = config_dir(
        "dashboard-gates",
        &[("src/a.js", GREET_DUP), ("src/b.js", GREET_DUP)],
    );
    let code = |args: &[&str]| {
        Command::new(cpd_bin())
            .args(args)
            .args(["--min-tokens", "20", "src"])
            .current_dir(&dir)
            .output()
            .expect("failed to run cpd")
            .status
            .code()
    };
    assert_eq!(code(&["--dashboard", "--no-colors"]), Some(0));
    assert_eq!(
        code(&["--dashboard", "--threshold", "0", "--no-colors"]),
        Some(1),
        "--threshold gates a dashboard run too"
    );
    assert_eq!(
        code(&["--dashboard", "--exit-code", "7", "--no-colors"]),
        Some(7)
    );
    assert_eq!(
        code(&["--dashboard", "--dead-code-categories", "nope"]),
        Some(1),
        "a bad dead-code option is a refusal, not a clean screen"
    );
    assert_eq!(
        code(&["--dashboard", "--fail-on-new-clones"]),
        Some(1),
        "a gate that cannot work here must not pass silently"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `--complexity` ranks by complexity unless a metric was asked for — by the
/// flag or by the config file.
#[test]
fn complexity_honours_a_configured_summary_by() {
    if maybe_bin().is_none() {
        return;
    }
    let rows = "  'row',\n".repeat(30);
    let dir = config_dir(
        "complexity-summary-by",
        &[
            (".jscpd.json", r#"{"summaryBy": "lines", "minTokens": 5}"#),
            (
                "src/short-branchy.js",
                "export function f(a) {\n  if (a) { return 1; }\n  return a ? 2 : 3;\n}\n",
            ),
            (
                "src/long-flat.js",
                &format!("export const rows = [\n{rows}];\n"),
            ),
        ],
    );
    let output = run_ok_in(&dir, &["src", "--complexity", "--no-colors", "--no-tips"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    std::fs::remove_dir_all(&dir).ok();
    assert!(stdout.contains("Complexity (by lines"), "{stdout}");
    let first_row = stdout
        .lines()
        .skip_while(|l| !l.contains("PATH"))
        .nth(1)
        .unwrap_or_default();
    assert!(
        first_row.contains("long-flat.js"),
        "the configured metric ranks the rows: {stdout}"
    );
}

/// A small project with one clone, one unused file and one branchy function.
fn health_project(name: &str) -> PathBuf {
    let branchy = "export function route(req) {\n  if (req.a && req.b) {\n    return 1;\n  }\n  for (const x of req.items) {\n    if (x || req.c) { return 2; }\n  }\n  return 3;\n}\n";
    config_dir(
        name,
        &[
            (
                "package.json",
                r#"{"name": "demo", "main": "src/index.js"}"#,
            ),
            (
                "src/index.js",
                "import { route } from './route.js';\nroute({ items: [] });\n",
            ),
            ("src/route.js", branchy),
            ("src/a.js", GREET_DUP),
            ("src/b.js", GREET_DUP),
        ],
    )
}

/// `--health` prints the badge alone; `json` and `badge` write their files.
#[test]
fn health_prints_the_badge_and_writes_json_and_svg() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("health-badge");
    let output = run_ok_in(
        &dir,
        &[
            "src",
            "--health",
            "--min-tokens",
            "20",
            "--no-colors",
            "-r",
            "console,json,badge",
            "-o",
            "out",
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = read_json(&dir.join("out/jscpd-health.json"));
    let svg = std::fs::read_to_string(dir.join("out/jscpd-health-badge.svg")).unwrap();
    std::fs::remove_dir_all(&dir).ok();

    assert!(stdout.starts_with("Health "), "{stdout}");
    assert!(
        stdout.contains("/100") && stdout.contains("lines of code"),
        "{stdout}"
    );
    assert!(!stdout.contains("── Project"), "the badge only: {stdout}");
    let health = &report["health"];
    let ids: Vec<&str> = health["dimensions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["duplication", "dead-code", "complexity"], "{report}");
    let score = health["score"].as_f64().unwrap();
    assert!((0.0..=100.0).contains(&score), "{report}");
    assert_eq!(health["size"]["class"], "XS");
    assert!(svg.contains("health") && svg.contains(health["grade"].as_str().unwrap()));
}

/// Metrics from other tools join the score through `--health-input` or the
/// `health` config object, and a metric that cannot be scored is refused.
#[test]
fn health_takes_external_metrics() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("health-input");
    std::fs::write(
        dir.join(".jscpd.json"),
        r#"{"minTokens": 20, "health": {"metrics": [{"id": "security", "score": 100, "weight": 2}]}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("metrics.json"),
        r#"{"metrics": [{"id": "coverage", "value": 60, "direction": "higher", "halfLife": 40}]}"#,
    )
    .unwrap();
    std::fs::write(dir.join("bad.json"), r#"{"metrics": [{"id": "tests"}]}"#).unwrap();

    let args = ["src", "--health", "-r", "json", "-o", "out"];
    run_ok_in(
        &dir,
        &[&args[..], &["--health-input", "metrics.json"]].concat(),
    );
    let report = read_json(&dir.join("out/jscpd-health.json"));
    let bad = Command::new(cpd_bin())
        .args(args)
        .args(["--health-input", "bad.json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).ok();

    let dimensions = report["health"]["dimensions"].as_array().unwrap();
    let find = |id: &str| dimensions.iter().find(|d| d["id"] == id).unwrap();
    assert_eq!(
        find("coverage")["score"],
        50.0,
        "40 short of 100, half-life 40"
    );
    assert_eq!(find("coverage")["source"], "external");
    assert_eq!(find("security")["weight"], 2.0, "from the config file");
    assert_eq!(bad.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("metric 'tests'"), "{stderr}");
}

/// The dashboard carries the health badge on top, and its JSON report holds
/// every section the console shows.
#[test]
fn dashboard_has_the_health_badge_and_a_json_report() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("dashboard-json");
    let output = run_ok_in(
        &dir,
        &[
            "--dashboard",
            "--min-tokens",
            "20",
            "--no-colors",
            "-r",
            "console,json",
            "-o",
            "out",
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report = read_json(&dir.join("out/jscpd-dashboard.json"));
    std::fs::remove_dir_all(&dir).ok();

    assert!(
        stdout.starts_with("Health "),
        "the badge comes first: {stdout}"
    );
    assert!(stdout.contains("── Project"), "{stdout}");
    assert!(stdout.contains("Largest code files:"), "{stdout}");
    for key in ["health", "project", "duplication", "complexity", "deadCode"] {
        assert!(!report[key].is_null(), "missing {key}: {report}");
    }
    assert_eq!(report["duplication"]["clones"], 1, "{report}");
    assert_eq!(report["duplication"]["exact"], 1);
    // route.js is the longest file; package.json is data and never listed.
    assert_eq!(report["project"]["largestFiles"][0]["path"], "src/route.js");
    assert_eq!(report["complexity"]["files"][0]["path"], "src/route.js");
    assert_eq!(
        report["deadCode"]["byCategory"][0]["category"],
        "unused-file"
    );
}

/// `markdown` and `html` write the same content as the console, under the
/// mode's own file names; `ai` prints the one-line health; a reporter these
/// modes lack is named rather than silently skipped.
#[test]
fn dashboard_and_health_write_markdown_and_html_and_print_the_ai_line() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("dashboard-markdown");
    let dashboard = run_ok_in(
        &dir,
        &[
            "src",
            "--dashboard",
            "--min-tokens",
            "20",
            "--workers",
            "1",
            "-r",
            "ai,markdown,html,xml",
            "-o",
            "out",
        ],
    );
    let health = run_ok_in(
        &dir,
        &[
            "src",
            "--health",
            "--min-tokens",
            "20",
            "-r",
            "markdown,html",
            "-o",
            "health",
        ],
    );
    let read = |rel: &str| std::fs::read_to_string(dir.join(rel)).unwrap_or_default();
    let (dashboard_md, dashboard_html) = (
        read("out/jscpd-dashboard.md"),
        read("out/jscpd-dashboard.html"),
    );
    let (health_md, health_html) = (
        read("health/jscpd-health.md"),
        read("health/jscpd-health.html"),
    );
    std::fs::remove_dir_all(&dir).ok();

    let stdout = String::from_utf8_lossy(&dashboard.stdout);
    let first = stdout.lines().next().unwrap_or_default();
    assert!(
        first.starts_with("health ") && first.contains("duplication"),
        "the ai line comes first: {stdout}"
    );
    let stderr = String::from_utf8_lossy(&dashboard.stderr);
    assert!(
        stderr.contains("reporter 'xml' is not available with --dashboard"),
        "{stderr}"
    );
    for section in ["## Health", "## Project", "## Duplication", "## Dead code"] {
        assert!(
            dashboard_md.contains(section),
            "missing {section}: {dashboard_md}"
        );
    }
    assert!(dashboard_md.contains("1 clone"), "{dashboard_md}");
    assert!(
        dashboard_html.contains("a.js") && dashboard_html.contains("route.js"),
        "{dashboard_html}"
    );
    // `--health` writes the badge alone, not the dashboard's sections.
    assert!(health_md.contains("**Score:**"), "{health_md}");
    assert!(!health_md.contains("## Duplication"), "{health_md}");
    assert!(health_html.contains("duplication"), "{health_html}");
    assert!(
        String::from_utf8_lossy(&health.stdout).contains("jscpd-health.md"),
        "the saved file is announced"
    );
}

/// These modes build no clone report, so the baseline family cannot act:
/// the baseline itself is ignored with a warning, its gate is refused.
#[test]
fn dashboard_ignores_a_baseline_and_refuses_its_gate() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("dashboard-baseline");
    let run = |args: &[&str]| {
        Command::new(cpd_bin())
            .args(["--dashboard", "--min-tokens", "20", "-r", "silent"])
            .args(args)
            .arg("src")
            .current_dir(&dir)
            .output()
            .expect("failed to run cpd")
    };
    let ignored = run(&["--baseline", "missing.json"]);
    let gated = run(&["--fail-on-new-clones", "--baseline", "missing.json"]);
    std::fs::remove_dir_all(&dir).ok();

    let stderr = String::from_utf8_lossy(&ignored.stderr);
    assert_eq!(ignored.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains("--dashboard and --health ignore --baseline"),
        "{stderr}"
    );
    let stderr = String::from_utf8_lossy(&gated.stderr);
    assert_eq!(gated.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("--fail-on-new-clones needs a baseline"),
        "{stderr}"
    );
}

#[test]
fn dashboard_report_write_failure_exits_one() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = health_project("dashboard-write-fail");
    // A regular file where the output directory should be.
    std::fs::write(dir.join("blocker"), "").unwrap();
    let output = Command::new(cpd_bin())
        .args([
            "src",
            "--dashboard",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "blocker/out",
        ])
        .current_dir(&dir)
        .output()
        .expect("failed to run cpd");
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Reporter 'json' error:"), "{stderr}");
}

#[test]
fn dashboard_and_dead_code_cannot_be_combined() {
    let dir = config_dir("dashboard-dead-code", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--dashboard", "--dead-code"]);
    assert_ne!(code, Some(0), "{stderr}");
}

#[test]
fn complexity_and_dead_code_cannot_be_combined() {
    let dir = config_dir("complexity-dead-code", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--complexity", "--dead-code"]);
    assert_ne!(code, Some(0), "{stderr}");
}

/// `--dead-code` alone refuses a `--format` that excludes every language it
/// reads, because that is the whole point of the run; `--dashboard` and
/// `--health` must not, since dead code is only one of several sections —
/// they drop that section instead, the same way a project with none of
/// those files already does.
#[test]
fn dashboard_drops_dead_code_rather_than_refusing_an_unsupported_format() {
    let dir = config_dir(
        "dashboard-format-css",
        &[
            ("a.css", ".a { color: red; }\n"),
            ("b.css", ".b { color: red; }\n"),
        ],
    );
    let (code, stderr) = run_scratch(&dir, &["--dashboard", "--format", "css"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("--format selected no format"), "{stderr}");

    let dir = config_dir("dead-code-format-css", &[("a.css", ".a { color: red; }\n")]);
    let (code, stderr) = run_scratch(&dir, &["--dead-code", "--format", "css"]);
    assert_ne!(
        code,
        Some(0),
        "--dead-code alone must still refuse: {stderr}"
    );
}

/// Dropping the dead-code section for an unsupported `--format` must not
/// also drop validation of the dead-code options that are still the same
/// option misused regardless: a bad `--dead-code-categories` stays a
/// refusal even though there is no dead-code section to build.
/// (Copilot review, PR #1076.)
#[test]
fn dashboard_still_validates_dead_code_categories_when_dropping_the_section() {
    let dir = config_dir(
        "dashboard-format-css-bad-category",
        &[("a.css", ".a { color: red; }\n")],
    );
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--dashboard",
            "--format",
            "css",
            "--dead-code-categories",
            "not-a-category",
        ],
    );
    assert_ne!(code, Some(0), "{stderr}");
    assert!(stderr.contains("--dead-code-categories"), "{stderr}");
}

/// The "does not analyze" warning is about the dead-code section
/// specifically; a dashboard/health run that never asked for a dead-code
/// report alone should not print it either.
#[test]
fn dashboard_does_not_warn_about_formats_dead_code_cannot_analyze() {
    let dir = config_dir(
        "dashboard-mixed-formats",
        &[
            ("a.css", ".a { color: red; }\n"),
            ("b.js", "function f() { return 1; }\n"),
        ],
    );
    let (code, stderr) = run_scratch(&dir, &["--dashboard", "--format", "css,javascript"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("does not analyze"), "{stderr}");
}

#[test]
fn dead_code_and_complexity_conflict_with_mcp() {
    let dir = config_dir("dead-code-mcp", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--dead-code", "--mcp"]);
    assert_ne!(code, Some(0), "{stderr}");

    let dir = config_dir("complexity-mcp", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--complexity", "--mcp"]);
    assert_ne!(code, Some(0), "{stderr}");
}

/// `--complexity` never detects clones, so the gates that measure or act on
/// them (#1047's --fail-on-empty included) have nothing to do; it must warn
/// about that rather than silently accepting and ignoring them.
#[test]
fn complexity_warns_about_gates_it_cannot_apply_and_still_honours_fail_on_empty() {
    let dir = config_dir("complexity-gates", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--complexity",
            "--threshold",
            "0",
            "--exit-code",
            "3",
            "--fail-on-empty",
            "--format",
            "java",
        ],
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("ignores --threshold"), "{stderr}");
    assert!(stderr.contains("analyzed no files"), "{stderr}");
}

/// `--fail-on-empty` changes the exit code, not whether a CI job can
/// inspect what ran: the clone-detection and dead-code paths write reports
/// before applying the gate, and `--complexity` returning early skipped
/// that. (Copilot review, PR #1076.)
#[test]
fn complexity_fail_on_empty_still_writes_reports() {
    let dir = config_dir(
        "complexity-fail-on-empty-json",
        &[("a.css", ".a { color: red; }\n")],
    );
    let out = dir.join("out");
    let output = Command::new(cpd_bin())
        .args([
            "--complexity",
            "--fail-on-empty",
            "--format",
            "java",
            "-r",
            "json",
            "-o",
            out.to_str().unwrap(),
        ])
        .arg(&dir)
        .output()
        .expect("failed to run cpd");
    let report_path = out.join("jscpd-complexity.json");
    let report_exists = report_path.exists();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(report_exists, "the report must still be written");
}

/// basta's standalone CLI already clamps an out-of-range `--min-confidence`
/// with a warning; jscpd's `--dead-code` builds `BastaConfig` directly and
/// must clamp the same way instead of silently hiding every finding.
#[test]
fn dead_code_clamps_an_out_of_range_min_confidence() {
    let dir = config_dir(
        "dead-code-min-confidence",
        &[
            (
                "index.js",
                "import { unused } from './lib.js';\nconsole.log('hi');\n",
            ),
            ("lib.js", "export function unused() { return 1; }\n"),
            ("package.json", r#"{"main": "index.js"}"#),
        ],
    );
    let output = run_ok_in(
        &dir,
        &["--dead-code", "--min-confidence", "200", "--no-colors"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("above 100"), "{stderr}");
    assert!(
        stdout.contains("Found 1 dead code finding"),
        "the clamp should let a real, 100%-confidence finding through: {stdout}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// basta needs whole files for an accurate import graph, so `--max-lines`
/// cannot reach the dead-code section the way it reaches duplication and
/// complexity; `--dashboard` must say so rather than let the sections
/// quietly disagree about what was scanned.
#[test]
fn dashboard_warns_that_max_lines_does_not_reach_dead_code() {
    let dir = config_dir("dashboard-max-lines", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(&dir, &["--dashboard", "--max-lines", "1"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("--max-lines applies to duplication and complexity"),
        "{stderr}"
    );
}

/// `--formats-exts` lets a user name a format anything, and the console
/// "By format" table used to print that name raw: an embedded newline
/// forged an extra table row out of nothing. (Copilot review, PR #1076.)
#[test]
fn dashboard_console_survives_a_hostile_format_name() {
    let js = GREET_DUP;
    let dir = config_dir(
        "dashboard-hostile-format",
        &[("a.weirdext", js), ("b.weirdext", js)],
    );
    let hostile_ext_map = "evil\nFORGED ROW:weirdext";
    let output = run_ok_in(
        &dir,
        &[
            "--dashboard",
            "--no-colors",
            "--min-tokens",
            "5",
            "--formats-exts",
            hostile_ext_map,
        ],
    );
    std::fs::remove_dir_all(&dir).ok();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("evil FORGED ROW"),
        "the format name should still appear, just sanitized: {stdout}"
    );
    assert!(
        !stdout.contains("evil\nFORGED ROW"),
        "a newline in a format name must not survive into a table row: {stdout}"
    );
}

/// Near-miss detection (issue #999, stage 1): two exact halves around an
/// inserted line stay separate by default and merge into one `similar` clone
/// with `--max-gap-lines 1`.
#[test]
fn max_gap_lines_merges_near_miss_clones_only_when_set() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cpd-type3-{}", std::process::id()));
    let out = std::env::temp_dir().join(format!("cpd-type3-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let head = "export function saveUser(user, db) {\n  const row = toRow(user);\n  row.updatedAt = Date.now();\n  row.version = (row.version || 0) + 1;\n";
    let tail = "  db.put('users', row.id, row);\n  audit('save', row.id, row.version);\n  notify(user.email, 'profile-updated');\n  return row;\n}\n";
    std::fs::write(dir.join("a.js"), format!("{head}{tail}")).unwrap();
    std::fs::write(
        dir.join("b.js"),
        format!("{head}  if (!row.id) throw new Error('missing id');\n{tail}"),
    )
    .unwrap();
    let scan = |extra: &[&str]| {
        let (json, _) = scan_json(
            &dir,
            &out,
            &[&["--min-tokens", "15", "--min-lines", "2"][..], extra].concat(),
        );
        duplicate_shapes(&json)
    };

    let default = scan(&[]);
    assert_eq!(default.len(), 2, "two exact halves by default: {default:?}");
    assert!(default.iter().all(|(k, s, _)| k == "exact" && s.is_none()));
    assert_eq!(scan(&["--max-gap-lines", "0"]), default, "0 is the default");

    let merged = scan(&["--max-gap-lines", "1"]);
    assert_eq!(merged.len(), 1, "one similar clone: {merged:?}");
    let (kind, similarity, tokens) = &merged[0];
    assert_eq!(kind, "similar");
    let similarity = similarity.expect("similar clones carry a similarity");
    assert!(similarity > 0.7 && similarity < 1.0, "got {similarity}");
    assert!(
        *tokens > default[0].2 && *tokens < default[0].2 + default[1].2,
        "matched tokens cover both halves minus the shared boundary token"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
}

/// `--similarity` (issue #999): a pair with renames and two inserted
/// statements is invisible to exact detection and to gap merging, and
/// appears as one `similar` clone when its score reaches the threshold.
#[test]
fn similarity_reports_structurally_similar_functions_only_when_set() {
    if maybe_bin().is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cpd-similarity-{}", std::process::id()));
    let out = std::env::temp_dir().join(format!("cpd-similarity-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("invoice.js"), common::INVOICE_JS).unwrap();
    std::fs::write(dir.join("credit-note.js"), common::CREDIT_NOTE_JS).unwrap();
    let scan = |extra: &[&str]| {
        let (json, stderr) = scan_json(&dir, &out, extra);
        (duplicate_shapes(&json), stderr)
    };

    assert!(scan(&[]).0.is_empty(), "no exact clone");
    assert!(
        scan(&["--max-gap-lines", "3"]).0.is_empty(),
        "no run long enough to merge"
    );
    assert!(
        scan(&["--similarity"]).0.is_empty(),
        "below 0.8, the ratio without a value"
    );
    let (loose, _) = scan(&["--similarity", "0.6"]);
    assert_eq!(loose.len(), 1, "{loose:?}");
    assert_eq!(loose[0].0, "similar");
    let sim = loose[0].1.expect("similarity present");
    assert!(sim > 0.6 && sim < 0.7, "got {sim}");
    let (identical, stderr) = scan(&["--similarity", "1"]);
    assert!(identical.is_empty(), "1 asks for the same structure");
    assert!(
        stderr.contains("up to jscpd 5.4.0 a ratio of 1 turned the search off"),
        "1 is valid and says what changed: {stderr}"
    );
    let (none, stderr) = scan(&["--similarity", "1.5"]);
    assert!(none.is_empty());
    assert!(stderr.contains("Warning: --similarity"), "got: {stderr}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
}

const EXPORT_PY: &str = "def export_report(storage, report_id):\n    report = storage.reports.get(report_id)\n    if report is None:\n        raise LookupError(report_id)\n    storage.files.upload(report.path)\n    storage.audit.record('export', report_id)\n    storage.reports.touch(report_id)\n    return report\n";
const CLEANUP_PY: &str = "def delete_report(store, rid):\n    found = store.reports.get(rid)\n    if found is None:\n        raise LookupError(rid)\n    store.files.unlink(found.path)\n    store.audit.record('delete', rid)\n    store.reports.drop(rid)\n    return found\n";

// Two Python functions whose literals have other values of the same kinds,
// and two whose literals are of other kinds.
const RETRY_PY: &str = "def retry_request(url: str, session: Session) -> Response:\n    \"\"\"Fetch a URL and retry once when the server is busy.\"\"\"\n    headers = {\"Accept\": \"application/json\", \"X-Client\": \"jscpd/5\"}\n    response = session.get(url, headers=headers, timeout=10.0, attempts=3)\n    if response.status_code == 503:\n        response = session.get(url, headers=headers, timeout=30.0, attempts=1)\n    log.info(\"fetched %s with status %d\", url, response.status_code)\n    return response\n";
const REPORT_PY: &str = "def fetch_report(link: str, client: Client) -> Report:\n    \"\"\"Download a report, and try again when throttled.\"\"\"\n    extra = {\"Accept\": \"text/csv\", \"X-Trace\": \"reports/2\"}\n    result = client.get(link, headers=extra, timeout=5.0, attempts=7)\n    if result.status_code == 429:\n        result = client.get(link, headers=extra, timeout=60.0, attempts=2)\n    log.info(\"report %s answered %d\", link, result.status_code)\n    return result\n";
const STATE_PY: &str = "def set_state(user: User, state: Literal[\"active\", \"blocked\"]) -> Literal[\"ok\", \"noop\"]:\n    if user.state == state:\n        return \"noop\"\n    user.state = state\n    audit.write(\"state\", user.id, state, 1.5)\n    store.save(user, retries=3)\n    return \"ok\"\n";
const LEVEL_PY: &str = "def set_level(account: Account, level: Literal[1, 2]) -> Literal[True, False]:\n    if account.level == level:\n        return False\n    account.level = level\n    audit.write(None, account.id, level, 2)\n    store.save(account, retries=None)\n    return True\n";
const GROW_PY: &str = "def grow(total, step, rate):\n    if total > 0 and step != 0:\n        total = total + step * rate\n        total += 1\n    return total + step\n";

/// What a function calls counts, and its operators; its own names and its
/// literals, of whatever kind, do not. Two code blocks of a guide pair at
/// their places in it.
#[test]
fn similarity_counts_calls_and_operators_but_not_names_or_literals() {
    if maybe_bin().is_none() {
        return;
    }
    let guide = format!(
        "# States\n\n```python\n{STATE_PY}```\n\nLevels work the same.\n\n```python\n{LEVEL_PY}```\n"
    );
    let root = config_dir(
        "similarity-rules",
        &[
            ("values/retry.py", RETRY_PY),
            ("values/report.py", REPORT_PY),
            ("kinds/guide.md", &guide),
            ("calls/export.py", EXPORT_PY),
            ("calls/cleanup.py", CLEANUP_PY),
            ("operators/grow.py", GROW_PY),
            (
                "operators/shrink.py",
                &GROW_PY.replace("grow", "shrink").replace(" > 0", " < 0"),
            ),
        ],
    );
    let out = root.join("report");
    let pairs = |dir: &str, args: &[&str]| -> Vec<(String, u64, String, u64, f64)> {
        let (json, _) = scan_json(&root.join(dir), &out, args);
        json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let side = |f: &serde_json::Value| {
                    let name = f["name"].as_str().unwrap();
                    let name = name.rsplit(['/', '\\']).next().unwrap().to_string();
                    (name, f["start"].as_u64().unwrap())
                };
                let ((a, at), (b, bt)) = (side(&d["firstFile"]), side(&d["secondFile"]));
                (a, at, b, bt, d["similarity"].as_f64().unwrap())
            })
            .collect()
    };
    let same = ["--similarity", "1"];
    assert_eq!(
        pairs("values", &same),
        [("report.py".to_string(), 1, "retry.py".to_string(), 1, 1.0)],
        "other values"
    );
    assert_eq!(
        pairs("kinds", &same),
        [("guide.md".to_string(), 4, "guide.md".to_string(), 16, 1.0)],
        "other kinds of literal, in the blocks of a guide"
    );
    assert!(pairs("calls", &["--similarity"]).is_empty(), "other calls");
    let calls = pairs("calls", &["--similarity", "0.6"]);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].4 < 0.7, "{calls:?}");
    let operators = pairs("operators", &["--similarity", "0.5", "--min-lines", "3"]);
    assert_eq!(operators.len(), 1, "{operators:?}");
    assert!(operators[0].4 < 1.0, "an operator counts: {operators:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `fixtures/similarity-demo/names`: `limit_low` renames every name of
/// `clamp_low`, and `clamp_high` compares the ceiling with the value where
/// `clamp_low` compares the value with the floor. Consistent names keep the
/// mirrored one below a renamed copy (issue #1217); `=blind` does not.
#[test]
fn similarity_pairs_a_name_with_one_name_unless_blind() {
    if maybe_bin().is_none() {
        return;
    }
    let names = common::repo_root().join("fixtures/similarity-demo/names");
    let out = std::env::temp_dir().join(format!("cpd-similarity-names-{}", std::process::id()));
    let pairs = |args: &[&str]| -> Vec<(String, String, f64)> {
        let (json, _) = scan_json(&names, &out, args);
        let name = |f: &serde_json::Value| {
            f["name"]
                .as_str()
                .unwrap()
                .rsplit(['/', '\\'])
                .next()
                .unwrap()
                .to_string()
        };
        let mut pairs: Vec<_> = json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let score = (d["similarity"].as_f64().unwrap() * 100.0).round() / 100.0;
                (name(&d["firstFile"]), name(&d["secondFile"]), score)
            })
            .collect();
        pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        pairs
    };
    let pair = |a: &str, b: &str, score: f64| (a.to_string(), b.to_string(), score);
    assert_eq!(
        pairs(&["--similarity", "0.7"]),
        [
            pair("clamp_high.py", "clamp_low.py", 0.74),
            pair("clamp_low.py", "limit_low.py", 1.0),
        ]
    );
    assert_eq!(
        pairs(&["--similarity", "--ignore-identifiers=blind"]),
        [
            pair("clamp_high.py", "clamp_low.py", 1.0),
            pair("clamp_high.py", "limit_low.py", 1.0),
        ]
    );
    let _ = std::fs::remove_dir_all(&out);
}

const ROUTES_PY: &str = "@router.get(\"/orders/{order_id}\")\n@cached(ttl=60)\ndef read_order(order_id: int, db: Session):\n    order = db.get(Order, order_id)\n    if order is None:\n        raise HTTPException(status_code=404)\n    return order.to_dict()\n";
const NESTED_PY: &str = "def export(orders, path):\n    def to_row(order):\n        total = sum(line.price * line.count for line in order.lines)\n        tax = round(total * 0.2, 2)\n        return [order.id, order.customer, total, tax]\n    rows = [to_row(order) for order in orders]\n    write_csv(path, rows)\n    return len(rows)\n";
const HELPER_PY: &str = "def to_line(invoice):\n    total = sum(row.price * row.count for row in invoice.rows)\n    tax = round(total * 0.2, 2)\n    return [invoice.id, invoice.customer, total, tax]\n";

/// A Python function starts at `def`, its decorators are no part of it; a
/// function in another one is part of it, not a unit of its own; and
/// functions in test files are not compared.
#[test]
fn similarity_leaves_out_decorators_nested_functions_and_test_files() {
    if maybe_bin().is_none() {
        return;
    }
    let invoices = ROUTES_PY
        .replace(
            "@router.get(\"/orders/{order_id}\")\n@cached(ttl=60)\n",
            "@admin.route(\"/invoices\")\n",
        )
        .replace("order", "invoice")
        .replace("Order", "Invoice");
    let root = config_dir(
        "similarity-units",
        &[
            ("routes/orders.py", ROUTES_PY),
            ("routes/invoices.py", &invoices),
            ("nested/export.py", NESTED_PY),
            ("nested/lines.py", HELPER_PY),
            ("tests/test_orders.py", ROUTES_PY),
            ("tests/test_invoices.py", &invoices),
        ],
    );
    let out = root.join("report");
    let starts = |dir: &str| -> Vec<(u64, u64)> {
        let (json, _) = scan_json(&root.join(dir), &out, &["--similarity", "--min-lines", "3"]);
        json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                (
                    d["firstFile"]["start"].as_u64().unwrap(),
                    d["secondFile"]["start"].as_u64().unwrap(),
                )
            })
            .collect()
    };
    assert_eq!(starts("routes"), [(2, 3)], "each pair starts at def");
    assert!(
        starts("nested").is_empty(),
        "the helper in export is part of it"
    );
    assert!(starts("tests").is_empty(), "test files are left out");
    let _ = std::fs::remove_dir_all(&root);
}

/// A project in a folder named `tests`, scanned by a relative path, is no
/// test; a path right after a bare `--similarity` stays a path; files too
/// small for the token passes count in the statistics of their pairs; and a
/// ratio of 1, which turned the search off up to 5.4.0, says so.
#[test]
fn similarity_reads_a_project_below_a_tests_folder_and_counts_small_files() {
    if maybe_bin().is_none() {
        return;
    }
    let small = "def total(order):\n    amount = price(order) * 2\n    return round(amount, 2)\n";
    let renamed = small
        .replace("total", "fee")
        .replace("order", "item")
        .replace("amount", "cost");
    let root = config_dir(
        "similarity-tests-root",
        &[
            ("tests/proj/src/a.py", small),
            ("tests/proj/src/b.py", &renamed),
        ],
    );
    let out = root.join("report");
    let output = Command::new(cpd_bin())
        .current_dir(&root)
        .args(["--similarity", "tests/proj", "--min-lines", "1"])
        .args([
            "--reporters",
            "json,silent",
            "--output",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run cpd");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = read_json(&out.join("jscpd-report.json"));
    assert_eq!(json["duplicates"].as_array().unwrap().len(), 1, "{json}");
    let total = &json["statistics"]["total"];
    assert_eq!(total["sources"], 2, "{total}");
    assert!(total["percentage"].as_f64().unwrap() <= 100.0, "{total}");
    let output = Command::new(cpd_bin())
        .args(["--similarity", "1", "--reporters", "silent"])
        .arg(root.join("tests/proj"))
        .output()
        .expect("failed to run cpd");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("up to jscpd 5.4.0"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(&root);
}

const ORDERS_ROUTE_PY: &str = "from fastapi import APIRouter, Depends, HTTPException\n\nrouter = APIRouter()\n\n\n@router.get(\"/orders/{order_id}\")\ndef read_order(order_id: int, db=Depends(get_db)):\n    order = db.query(Order).filter(Order.id == order_id).first()\n    if order is None:\n        raise HTTPException(status_code=404, detail=\"Order not found\")\n    order.views += 1\n    db.commit()\n    return order\n";
const INVOICES_ROUTE_PY: &str = "from fastapi import APIRouter, Depends, HTTPException\n\nrouter = APIRouter()\n\n\n@router.delete(\"/invoices/{invoice_id}\", status_code=204)\ndef drop_invoice(invoice_id: int, db=Depends(get_db)):\n    invoice = db.query(Invoice).filter(Invoice.id == invoice_id).first()\n    if invoice is None:\n        raise HTTPException(status_code=404, detail=\"Invoice not found\")\n    invoice.deleted += 1\n    db.commit()\n    return invoice\n";

/// The code of a `jscpd:ignore` block and of an `--ignore-pattern` match
/// inside a function is no part of it for `--similarity`, as for the token
/// passes.
#[test]
fn similarity_leaves_out_ignored_code() {
    if maybe_bin().is_none() {
        return;
    }
    let invoices = INVOICES_ROUTE_PY.replace(
        "    invoice.deleted += 1\n",
        "    # jscpd:ignore-start\n    for attempt in range(3):\n        audit.write(invoice_id, attempt)\n    # jscpd:ignore-end\n    invoice.deleted += 1\n    log.debug(\"dropped %s\", invoice_id)\n",
    );
    let root = config_dir(
        "similarity-ignored",
        &[
            ("code/orders.py", ORDERS_ROUTE_PY),
            ("code/invoices.py", &invoices),
        ],
    );
    let (code, out) = (root.join("code"), root.join("report"));
    let score = |args: &[&str]| {
        let (json, _) = scan_json(&code, &out, args);
        let duplicates = json["duplicates"].as_array().unwrap();
        assert_eq!(duplicates.len(), 1, "{json}");
        duplicates[0]["similarity"].as_f64().unwrap()
    };
    let logged = score(&["--similarity", "0.5"]);
    assert!(logged < 1.0, "the log call counts: {logged}");
    let quiet = score(&[
        "--similarity",
        "0.5",
        "--ignore-pattern",
        r"log\.debug\(.*\)",
    ]);
    assert_eq!(quiet, 1.0, "the loop and the log call are left out");
    let _ = std::fs::remove_dir_all(&root);
}

const ORDERS_JAVA: &str = "class Orders {\n    int total(List<Line> lines, Rate rate) {\n        int sum = 0;\n        for (Line line : lines) {\n            if (line.active()) {\n                sum += line.price() * line.count();\n            }\n        }\n        return rate.apply(sum, 100);\n    }\n}\n";
const ORDERS_GO: &str = "package shop\n\nfunc Total(lines []Line, rate Rate) int {\n\tsum := 0\n\tfor _, line := range lines {\n\t\tif line.Active {\n\t\t\tsum += line.Price * line.Count\n\t\t}\n\t}\n\treturn rate.Apply(sum, 100)\n}\n";
const ORDERS_RS: &str = "pub fn total(lines: &[Line], rate: &Rate) -> i64 {\n    let mut sum = 0;\n    for line in lines {\n        if line.active {\n            sum += line.price * line.count;\n        }\n    }\n    rate.apply(sum, 100)\n}\n";
const ORDERS_CLJ: &str = "(ns shop.orders)\n\n(defn total [lines rate]\n  (let [active (filter :active lines)\n        sum (reduce + (map #(* (:price %) (:count %)) active))]\n    (apply-rate rate sum 100)))\n";

/// Java, Go, Rust and Clojure functions pair as Python and TypeScript ones
/// do. The edn report lists every pair, the one an exact clone covers too,
/// with its score and the size of both trees.
#[test]
fn similarity_reads_java_go_rust_and_clojure_and_writes_every_pair_to_edn() {
    let Some(bin) = maybe_bin() else {
        return;
    };
    let rename = |code: &str| {
        code.replace("Orders", "Invoices")
            .replace("orders", "invoices")
            .replace("total", "amount")
            .replace("Total", "Amount")
            .replace("lines", "rows")
            .replace("sum", "acc")
            .replace(" rate", " tax")
            .replace("(rate", "(tax")
    };
    let root = config_dir(
        "similarity-languages",
        &[
            ("src/Orders.java", ORDERS_JAVA),
            ("src/Invoices.java", &rename(ORDERS_JAVA)),
            ("src/orders.go", ORDERS_GO),
            ("src/invoices.go", &rename(ORDERS_GO)),
            ("src/copy.go", ORDERS_GO),
            ("src/orders.rs", ORDERS_RS),
            ("src/invoices.rs", &rename(ORDERS_RS)),
            ("src/orders.clj", ORDERS_CLJ),
            ("src/invoices.clj", &rename(ORDERS_CLJ)),
        ],
    );
    let out = root.join("report");
    let output = Command::new(&bin)
        .args([
            "--similarity",
            "--min-lines",
            "3",
            "--reporters",
            "edn,json,silent",
        ])
        .args(["--output", out.to_str().unwrap()])
        .arg(root.join("src"))
        .output()
        .expect("failed to run cpd");
    assert!(output.status.success());
    let edn = std::fs::read_to_string(out.join("jscpd-report.edn")).unwrap();
    let languages: Vec<&str> = edn
        .lines()
        .filter_map(|line| line.trim().strip_prefix(":language "))
        .collect();
    assert_eq!(
        languages,
        [
            "\"clojure\"",
            "\"go\"",
            "\"go\"",
            "\"go\"",
            "\"java\"",
            "\"rust\""
        ],
        "{edn}"
    );
    assert!(edn.starts_with("{:candidates [\n {:score 1.0\n"), "{edn}");
    assert!(edn.contains(":left-nodes "), "{edn}");
    assert!(
        edn.contains(":clones [\n {:kind :exact\n  :format \"go\""),
        "{edn}"
    );
    // The report links each function to its closest match once: copy.go is
    // an exact clone of orders.go, so its pair with invoices.go is implied.
    let json = read_json(&out.join("jscpd-report.json"));
    let kinds: Vec<&str> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == "similar").count(),
        4,
        "{kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == "exact").count(),
        1,
        "{kinds:?}"
    );
    let similar = &json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "similar")
        .unwrap();
    assert!(
        similar["firstFile"]["nodes"].as_u64().unwrap() > 20,
        "{similar}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

const ORDERS_ASTRO: &str = "---\ninterface Props { items: Item[] }\nconst { items } = Astro.props;\nfunction total(items: Item[]): number {\n  let sum = 0;\n  for (const item of items) {\n    if (item.active) {\n      sum += item.price * item.count;\n    }\n  }\n  return Math.round(sum * 100) / 100;\n}\n---\n<div class=\"p-4 text-lg\">{total(items)}</div>\n";
const INVOICES_ASTRO: &str = "---\ninterface Props { lines: Line[] }\nconst { lines } = Astro.props;\nfunction amount(lines: Line[]): number {\n  let acc = 0;\n  for (const line of lines) {\n    if (line.active) {\n      acc += line.price * line.count;\n    }\n  }\n  return Math.round(acc * 100) / 100;\n}\n---\n<div class=\"p-4 text-lg\">{amount(lines)}</div>\n";

/// Function pairs follow `--skip-local` as token clones do, and an Astro
/// page whose code is all in its frontmatter is scanned.
#[test]
fn similarity_follows_path_filters_and_reads_astro_frontmatter() {
    if maybe_bin().is_none() {
        return;
    }
    let base = std::env::temp_dir().join(format!("cpd-similarity-filters-{}", std::process::id()));
    let out = std::env::temp_dir().join(format!(
        "cpd-similarity-filters-report-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let (local, astro) = (base.join("local"), base.join("astro"));
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&astro).unwrap();
    std::fs::write(local.join("export.py"), EXPORT_PY).unwrap();
    std::fs::write(local.join("cleanup.py"), CLEANUP_PY).unwrap();
    std::fs::write(astro.join("Orders.astro"), ORDERS_ASTRO).unwrap();
    std::fs::write(astro.join("Invoices.astro"), INVOICES_ASTRO).unwrap();
    let count = |dir: &std::path::Path, args: &[&str]| {
        let (json, _) = scan_json(dir, &out, args);
        json["duplicates"].as_array().unwrap().len()
    };
    let loose = ["--similarity", "0.6"];
    assert_eq!(count(&local, &loose), 1, "one pair of functions");
    let mut skip = loose.to_vec();
    skip.push("--skip-local");
    assert_eq!(
        count(&local, &skip),
        0,
        "both files are under the one scan root"
    );
    assert_eq!(
        count(&astro, &["--similarity"]),
        1,
        "the frontmatter functions pair at the default thresholds"
    );
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&out);
}

/// Issue #1023: a JS file with a redeclaration error used to fall back to the
/// word-split tokenizer and could no longer match any oxc-tokenized file, so
/// every a↔b clone vanished and only b's self-clone remained.
#[test]
fn js_file_with_parse_diagnostics_still_matches_other_files() {
    let Some(bin) = maybe_bin() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("cpd-1023-{}", std::process::id()));
    let out = std::env::temp_dir().join(format!("cpd-1023-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = "export function saveUser(user, db) {\n  const row = toRow(user);\n  row.updatedAt = Date.now();\n  row.version = (row.version || 0) + 1;\n";
    let q = "  db.put('users', row.id, row);\n  audit('save', row.id, row.version);\n  notify(user.email, 'profile-updated');\n  return row;\n}\n";
    std::fs::write(dir.join("a.js"), format!("{p}{q}")).unwrap();
    // b: P, an inserted line, Q, then a second copy of P (a redeclaration).
    std::fs::write(
        dir.join("b.js"),
        format!("{p}  if (!row.id) throw new Error('missing id');\n{q}\n{p}  return null;\n}}\n"),
    )
    .unwrap();
    let output = Command::new(&bin)
        .args([
            "--min-tokens",
            "15",
            "--min-lines",
            "2",
            "--reporters",
            "json,silent",
        ])
        .args(["--output", out.to_str().unwrap()])
        .arg(&dir)
        .output()
        .expect("failed to run cpd");
    assert!(output.status.success());
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("jscpd-report.json")).unwrap())
            .unwrap();
    let pairs: Vec<(String, String)> = json["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let name = |v: &serde_json::Value| {
                v["name"]
                    .as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string()
            };
            (name(&d["firstFile"]), name(&d["secondFile"]))
        })
        .collect();
    let cross = pairs.iter().filter(|(x, y)| x != y).count();
    assert!(
        cross >= 2,
        "a↔b clones for both halves must survive b's redeclaration: {pairs:?}"
    );
    // b's own repeated half now pairs with a's copy instead (the primary pass
    // keeps the first stored occurrence); grouping all copies is #221.
    assert!(pairs.len() >= 3, "{pairs:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
}

// --- snippet regression test (scan root != CWD) --------------------------------

#[test]
fn report_snippets_populated_when_scan_root_differs_from_cwd() {
    if maybe_bin().is_none() {
        return;
    }

    let (root, _) = greet_root("snippet-test", "pkg");

    let out = root.join("report");

    run_ok_in(
        &root,
        &[
            "pkg",
            "--min-tokens",
            "10",
            "--reporters",
            "json,html",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let marker = "Welcome to the system";

    let json = std::fs::read_to_string(out.join("jscpd-report.json")).expect("json report exists");
    assert!(
        json.contains(marker),
        "JSON fragment must contain snippet text, not be empty"
    );

    let html = std::fs::read_to_string(out.join("jscpd-report.html")).expect("html report exists");
    assert!(
        html.contains(marker),
        "HTML report must contain snippet text, not be empty"
    );

    // source_id should be scan-root-relative (just "a.js", not "pkg/a.js")
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    let first_name = parsed["duplicates"][0]["firstFile"]["name"]
        .as_str()
        .unwrap_or("");
    assert!(
        first_name == "a.js" || first_name == "b.js",
        "source path must be scan-root-relative (a.js or b.js), got: {}",
        first_name
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sarif_paths_start_at_the_repository_root_with_git_root() {
    // #1353: a run inside a package of a monorepo wrote `src/a.js`, and
    // GitHub code scanning looked for it at the root of the repository.
    if maybe_bin().is_none() {
        return;
    }
    let (root, package) = greet_root("sarif-git-root", "packages/app/src");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let package = package.parent().unwrap();
    let uris = |extra: &[&str]| {
        let out = root.join(format!("report{}", extra.len()));
        let mut args = vec!["src", "--min-tokens", "10", "--reporters", "sarif"];
        args.extend_from_slice(extra);
        args.extend(["--output", out.to_str().unwrap()]);
        run_ok_in(package, &args);
        let parsed = read_json(&out.join("jscpd-report.sarif"));
        let mut uris: Vec<String> = parsed["runs"][0]["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["location"]["uri"].as_str().unwrap().to_string())
            .collect();
        uris.sort();
        uris
    };
    let from_package = uris(&[]);
    let from_root = uris(&["--git-root"]);
    std::fs::remove_dir_all(&root).ok();
    assert_eq!(from_package, ["src/a.js", "src/b.js"]);
    assert_eq!(
        from_root,
        ["packages/app/src/a.js", "packages/app/src/b.js"]
    );
}

#[test]
fn codeclimate_paths_start_where_gitlab_looks_for_them() {
    // `jscpd ./src` wrote `a.js`, and GitLab looks for a path at the root of
    // the repository, so the merge request widget had no file to annotate.
    if maybe_bin().is_none() {
        return;
    }
    let (root, package) = greet_root("codeclimate-paths", "packages/app/src");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let package = package.parent().unwrap();
    let paths = |extra: &[&str]| {
        let out = root.join(format!("report{}", extra.len()));
        let mut args = vec!["src", "--min-tokens", "10", "--reporters", "codeclimate"];
        args.extend_from_slice(extra);
        args.extend(["--output", out.to_str().unwrap()]);
        run_ok_in(package, &args);
        let issues = read_json(&out.join("gl-code-quality-report.json"));
        let mut paths: Vec<String> = issues
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["location"]["path"].as_str().unwrap().to_string())
            .collect();
        paths.sort();
        paths
    };
    let from_package = paths(&[]);
    let from_root = paths(&["--git-root"]);
    std::fs::remove_dir_all(&root).ok();
    assert_eq!(from_package, ["src/a.js", "src/b.js"]);
    assert_eq!(
        from_root,
        ["packages/app/src/a.js", "packages/app/src/b.js"]
    );
}

#[test]
fn sarif_includes_original_uri_base_ids() {
    if maybe_bin().is_none() {
        return;
    }

    let (root, _) = greet_root("sarif-root", "pkg");

    let out = root.join("report");

    run_ok_in(
        &root,
        &[
            "pkg",
            "--min-tokens",
            "10",
            "--reporters",
            "sarif",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let parsed = read_json(&out.join("jscpd-report.sarif"));
    let run = &parsed["runs"][0];

    assert!(
        run.get("originalUriBaseIds").is_some(),
        "SARIF must include originalUriBaseIds when source_root is set"
    );

    // #915: tool.driver.version must match what `cpd --version` prints,
    // bundled from this crate's version at build time.
    assert_eq!(
        run["tool"]["driver"]["version"],
        env!("CARGO_PKG_VERSION"),
        "SARIF driver.version must match the cpd crate version"
    );

    let uri = run["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
        .as_str()
        .unwrap_or("");
    // #1353: the URI starts at the working directory, where GitHub code
    // scanning looks for it, not at the scanned folder.
    assert!(
        uri == "pkg/a.js" || uri == "pkg/b.js",
        "SARIF artifact URI must be relative to the working directory, got: {}",
        uri
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn codeclimate_reporter_writes_code_quality_report() {
    if maybe_bin().is_none() {
        return;
    }

    let (root, _) = greet_root("codeclimate", "src");

    let out = root.join("report");
    run_ok_in(
        &root,
        &[
            "src",
            "--min-tokens",
            "10",
            "--reporters",
            "codeclimate",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let report = std::fs::read_to_string(out.join("gl-code-quality-report.json"))
        .expect("gl-code-quality-report.json exists");
    let parsed: serde_json::Value = serde_json::from_str(&report).expect("valid JSON");
    let issues = parsed.as_array().expect("report must be a JSON array");
    assert_eq!(
        issues.len(),
        2,
        "one clone must yield an issue per fragment"
    );

    for issue in issues {
        assert_eq!(issue["type"], "issue");
        assert_eq!(issue["check_name"], "jscpd/duplicate-code");
        assert_eq!(issue["severity"], "minor");
        let path = issue["location"]["path"].as_str().unwrap_or("");
        assert!(
            path == "src/a.js" || path == "src/b.js",
            "path must be relative to the working directory, got: {}",
            path
        );
        assert!(issue["location"]["lines"]["begin"].is_u64());
        let fp = issue["fingerprint"].as_str().unwrap_or("");
        assert!(
            fp.len() == 16 && fp.chars().all(|c| c.is_ascii_hexdigit()),
            "fingerprint must be 16-char hex, got: {}",
            fp
        );
    }
    assert_ne!(
        issues[0]["fingerprint"], issues[1]["fingerprint"],
        "the two issues of one clone must have distinct fingerprints"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sarif_error_tokens_flag_controls_result_level() {
    let bin = match maybe_bin() {
        Some(b) => b,
        None => return,
    };

    let (root, _) = greet_root("sarif-level", "src");

    let run_and_get_level = |extra_args: &[&str]| -> String {
        let out = root.join("report");
        let _ = std::fs::remove_dir_all(&out);
        let mut args = vec![
            "src",
            "--min-tokens",
            "10",
            "--reporters",
            "sarif",
            "--output",
            out.to_str().unwrap(),
        ];
        args.extend_from_slice(extra_args);
        run_ok_in(&root, &args);
        let parsed = read_json(&out.join("jscpd-report.sarif"));
        parsed["runs"][0]["results"][0]["level"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };

    // #908: default stays warning; a low cutoff turns the clone into an error,
    // and a cutoff above the clone size leaves it a warning.
    assert_eq!(run_and_get_level(&[]), "warning");
    assert_eq!(run_and_get_level(&["--sarif-error-tokens", "10"]), "error");
    assert_eq!(
        run_and_get_level(&["--sarif-error-tokens", "100000"]),
        "warning"
    );

    // Exceeding --threshold escalates every result to error. This run exits
    // non-zero (ThresholdExceeded), so check the report without asserting
    // success — reporters run before the threshold check fails the build.
    let out = root.join("report");
    let _ = std::fs::remove_dir_all(&out);
    let output = Command::new(&bin)
        .args([
            "src",
            "--min-tokens",
            "10",
            "--reporters",
            "sarif",
            "--threshold",
            "0",
            "--output",
            out.to_str().unwrap(),
        ])
        .current_dir(&root)
        .output()
        .expect("failed to run cpd");
    assert!(
        !output.status.success(),
        "cpd must exit non-zero when duplication exceeds --threshold"
    );
    let parsed = read_json(&out.join("jscpd-report.sarif"));
    assert_eq!(
        parsed["runs"][0]["results"][0]["level"], "error",
        "results must be errors when duplication exceeds --threshold"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cli_both_ignore_flags_work_together() {
    let output = run_cpd([
        "--ignore",
        "*.test.js",
        "--ignore-pattern",
        "function",
        "--reporters",
        "silent",
        ".",
    ])
    .expect("cpd binary must exist");

    assert!(
        output.status.success(),
        "both --ignore and --ignore-pattern must work together, got: {}",
        output.status
    );
}

#[test]
fn blame_populated_when_scan_root_differs_from_cwd() {
    if maybe_bin().is_none() {
        return;
    }
    // Requires git on PATH; skip quietly if unavailable.
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }

    let (root, _) = greet_root("blame-subdir", "pkg");

    // Init a git repo at `root` and commit, so `git blame` has data.
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git command failed to spawn");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Blame Tester"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);

    let out = root.join("report");

    // Scan the `pkg` subdirectory from the repo root (scan root != file dirs
    // relative to CWD after scan-root relativization).
    run_ok_in(
        &root,
        &[
            "pkg",
            "--min-tokens",
            "10",
            "--blame",
            "--reporters",
            "json",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let parsed = read_json(&out.join("jscpd-report.json"));
    let first_file = &parsed["duplicates"][0]["firstFile"];
    assert!(
        first_file.get("blame").is_some(),
        "blame data must be populated when scan root differs from CWD, got: {}",
        first_file
    );
    assert_eq!(
        first_file["blame"]["author"].as_str().unwrap_or(""),
        "Blame Tester",
        "blame author must come from git history"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn single_file_scan_preserves_filename() {
    if maybe_bin().is_none() {
        return;
    }

    let (root, _) = greet_root("single-file", "");

    let out = root.join("report");
    let a_path = root.join("a.js");
    let b_path = root.join("b.js");

    run_ok_in(
        &root,
        &[
            a_path.to_str().unwrap(),
            b_path.to_str().unwrap(),
            "--min-tokens",
            "10",
            "--reporters",
            "json",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let parsed = read_json(&out.join("jscpd-report.json"));
    let first_name = parsed["duplicates"][0]["firstFile"]["name"]
        .as_str()
        .unwrap_or("");
    assert!(
        first_name == "a.js" || first_name == "b.js",
        "source_id must be the filename (not empty), got: '{}'",
        first_name
    );

    let fragment = parsed["duplicates"][0]["fragment"].as_str().unwrap_or("");
    assert!(
        fragment.contains("Welcome to the system"),
        "snippet must be populated for single-file scan"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sarif_multi_root_distinct_artifact_indexes() {
    if maybe_bin().is_none() {
        return;
    }

    let root = std::env::temp_dir().join(format!("cpd-multi-sarif-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir_a = root.join("alpha/src");
    let dir_b = root.join("beta/src");
    std::fs::create_dir_all(&dir_a).expect("create alpha");
    std::fs::create_dir_all(&dir_b).expect("create beta");

    let dup = "function greet(name) {\n  \
        const message = \"Hello, \" + name + \"!\";\n  \
        console.log(message);\n  \
        console.log(\"Welcome to the system\");\n  \
        console.log(\"Have a nice day now\");\n  \
        return message;\n}\n";
    // Same relative path under two different roots
    std::fs::write(dir_a.join("a.js"), dup).expect("write alpha/src/a.js");
    std::fs::write(dir_b.join("a.js"), dup).expect("write beta/src/a.js");

    let out = root.join("report");

    run_ok_in(
        &root,
        &[
            "alpha",
            "beta",
            "--min-tokens",
            "10",
            "--reporters",
            "sarif",
            "--output",
            out.to_str().unwrap(),
        ],
    );

    let parsed = read_json(&out.join("jscpd-report.sarif"));
    let artifacts = parsed["runs"][0]["artifacts"]
        .as_array()
        .expect("artifacts array");

    assert!(
        artifacts.len() >= 2,
        "same relative path under different roots must produce distinct artifacts, got {}",
        artifacts.len()
    );

    let _ = std::fs::remove_dir_all(&root);
}

// --- cross-formats e2e -------------------------------------------------------

fn cross_formats_fixture_dir() -> PathBuf {
    fixtures_dir().join("cross_formats")
}

fn run_cross_formats(extra_args: &[&str]) -> Output {
    let dir = cross_formats_fixture_dir();
    let mut args: Vec<&str> = vec![
        "--min-tokens",
        "20",
        "--min-lines",
        "1",
        "--reporters",
        "console",
    ];
    args.extend_from_slice(extra_args);
    let dir_str = dir.to_str().unwrap();
    args.push(dir_str);
    run_cpd(args).expect("cpd binary must exist")
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn cross_formats_off_no_ts_js_clone() {
    let output = run_cross_formats(&[]);
    let stdout = stdout_of(&output);
    assert!(
        !(stdout.contains("a.ts") && stdout.contains("b.js")),
        "without --cross-formats the TS/JS pair must not be reported, got: {stdout}"
    );
}

#[test]
fn cross_formats_flag_detects_ts_js_clone() {
    let output = run_cross_formats(&["--cross-formats", "javascript,typescript"]);
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("a.ts") && stdout.contains("b.js"),
        "--cross-formats must report the TS/JS pair, got: {stdout}"
    );
}

#[test]
fn cross_formats_preset_detects_ts_js_clone() {
    let output = run_cross_formats(&["--cross-formats", "js-ts"]);
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("a.ts") && stdout.contains("b.js"),
        "--cross-formats js-ts preset must report the TS/JS pair, got: {stdout}"
    );
}

#[test]
fn cross_formats_from_config_file() {
    let config_path = fixtures_dir().join("cross_formats.jscpd.json");
    let dir = cross_formats_fixture_dir();
    let output = run_cpd([
        "--config",
        config_path.to_str().unwrap(),
        "--reporters",
        "console",
        dir.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("a.ts") && stdout.contains("b.js"),
        "crossFormats from config file must report the TS/JS pair, got: {stdout}"
    );
}

#[test]
fn cross_formats_shown_in_debug_output() {
    let output = run_cpd(["--cross-formats", "javascript,typescript", "--debug", "."])
        .expect("cpd binary must exist");
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("cross_formats"),
        "--debug must include cross_formats in merged config, got: {stdout}"
    );
    assert!(
        stdout.contains("typescript"),
        "--debug must show the configured group, got: {stdout}"
    );
}

// --- tips ---

#[test]
fn tips_are_not_printed_when_stdout_is_not_a_tty() {
    // Command::output() pipes stdout, so this is the CI-log / `| grep` case.
    // Clear the env vars that also disable tips so only the TTY check applies.
    let dir = cross_formats_fixture_dir();
    let output = Command::new(cpd_bin())
        .env_remove("CI")
        .env_remove("JSCPD_NO_TIPS")
        .args(["--min-tokens", "20", "--min-lines", "1", "--no-colors"])
        .arg(&dir)
        .output()
        .expect("failed to run cpd");
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("time:"),
        "run must still print the timing line, got: {stdout}"
    );
    assert!(
        !stdout.contains("opencollective.com/jscpd"),
        "tips must not be printed to a non-TTY stdout, got: {stdout}"
    );
}

// --- --summary ---

fn run_summary(extra_args: &[&str]) -> Output {
    let dir = cross_formats_fixture_dir();
    let mut args: Vec<&str> = vec![
        "--min-tokens",
        "20",
        "--min-lines",
        "1",
        "--no-colors",
        "--no-tips",
    ];
    args.extend_from_slice(extra_args);
    let dir_str = dir.to_str().unwrap();
    args.push(dir_str);
    run_cpd(args).expect("cpd binary must exist")
}

#[test]
fn summary_flag_prints_summary_block() {
    let output = run_summary(&["--summary", "--reporters", "console"]);
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("Summary") && stdout.contains("Top files:"),
        "--summary must print the summary block, got: {stdout}"
    );
    assert!(
        stdout.contains("Top folders:"),
        "--summary must print the folder rollup, got: {stdout}"
    );
    assert!(
        stdout.contains("a.ts"),
        "summary must list scanned files, got: {stdout}"
    );
}

#[test]
fn summary_absent_by_default() {
    let output = run_summary(&["--reporters", "console"]);
    let stdout = stdout_of(&output);
    assert!(
        !stdout.contains("Top files:"),
        "summary must be opt-in; default output changed: {stdout}"
    );
}

#[test]
fn summary_ai_reporter_prints_compact_block() {
    let output = run_summary(&["--summary", "--reporters", "ai"]);
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("files (tokens/lines/size/cx/dup%):"),
        "ai reporter must print the compact summary, got: {stdout}"
    );
}

#[test]
fn summary_json_key_present_only_when_enabled() {
    let out_on = std::env::temp_dir().join("cpd-summary-json-on");
    let _ = std::fs::remove_dir_all(&out_on);
    run_summary(&[
        "--summary",
        "--reporters",
        "json",
        "--output",
        out_on.to_str().unwrap(),
    ]);
    let report = std::fs::read_to_string(out_on.join("jscpd-report.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&report).unwrap();
    let summary = parsed
        .get("summary")
        .expect("--summary must add a summary key to the JSON report");
    assert!(summary.get("files").is_some(), "summary.files expected");
    assert!(summary.get("folders").is_some(), "summary.folders expected");
    assert!(
        summary.get("totalFiles").is_some(),
        "summary.totalFiles expected (camelCase)"
    );

    let out_off = std::env::temp_dir().join("cpd-summary-json-off");
    let _ = std::fs::remove_dir_all(&out_off);
    run_summary(&["--reporters", "json", "--output", out_off.to_str().unwrap()]);
    let report = std::fs::read_to_string(out_off.join("jscpd-report.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert!(
        parsed.get("summary").is_none(),
        "without --summary the JSON schema must be unchanged"
    );
}

#[test]
fn summary_by_invalid_value_warns_and_defaults() {
    let output = run_summary(&[
        "--summary",
        "--summary-by",
        "bogus",
        "--reporters",
        "console",
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("summary-by") && stderr.contains("bogus"),
        "invalid --summary-by must warn, got: {stderr}"
    );
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("(by tokens;"),
        "invalid metric must fall back to tokens, got: {stdout}"
    );
}

#[test]
fn summary_top_limits_file_and_folder_lists() {
    let output = run_summary(&["--summary", "--summary-top", "1", "--reporters", "console"]);
    let stdout = stdout_of(&output);
    let rows_after = |heading: &str| {
        stdout
            .split(heading)
            .nth(1)
            .unwrap_or("")
            .lines()
            .skip(2) // empty remainder of the heading line, then the column header
            .take_while(|l| l.starts_with("  "))
            .count()
    };
    assert_eq!(
        rows_after("Top files:"),
        1,
        "--summary-top 1 must list exactly one file, got: {stdout}"
    );
    assert_eq!(
        rows_after("Top folders:"),
        1,
        "--summary-top 1 must list exactly one folder, got: {stdout}"
    );
}

// ---------------------------------------------------------------------------
// Baseline (--baseline / --update-baseline / --fail-on-new-clones, issue #944)
// ---------------------------------------------------------------------------

/// Unique scratch dir per call: parallel test threads must not share files.
fn baseline_tmp_dir(suffix: &str) -> PathBuf {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "cpd-it-baseline-{}-{}-{}",
        suffix,
        std::process::id(),
        NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn dup_function(name: &str) -> String {
    format!(
        r#"function {name}(alpha, beta, gamma) {{
  const first = alpha * beta + gamma;
  const second = first - alpha / beta;
  const third = second + gamma * gamma;
  const fourth = third - first + alpha;
  const fifth = fourth * second - beta;
  console.log(first, second, third, fourth, fifth);
  return fifth + fourth + third + second + first;
}}
"#
    )
}

/// Temp root whose `src/` holds a.js and b.js sharing one duplicated
/// function. Returns (root, src).
fn baseline_root_with_pair(suffix: &str) -> (PathBuf, PathBuf) {
    let root = baseline_tmp_dir(suffix);
    let scan = root.join("src");
    std::fs::create_dir_all(&scan).unwrap();
    std::fs::write(scan.join("a.js"), dup_function("known")).unwrap();
    std::fs::write(scan.join("b.js"), dup_function("known")).unwrap();
    (root, scan)
}

/// Scan dir with one duplicated function shared by a.js and b.js.
/// Returns (scan_dir, baseline_path); the baseline file lives outside the
/// scan dir so it is never scanned itself.
fn setup_baseline_scan(suffix: &str) -> (PathBuf, PathBuf) {
    let (root, scan) = baseline_root_with_pair(suffix);
    (scan, root.join("baseline.json"))
}

/// Add a second, distinct duplicated pair to the scan dir.
fn add_new_duplicate(scan: &std::path::Path) {
    let body = dup_function("fresh")
        .replace("alpha", "omega")
        .replace("fifth", "sixth");
    std::fs::write(scan.join("c.js"), &body).unwrap();
    std::fs::write(scan.join("d.js"), &body).unwrap();
}

fn run_baseline_cpd(scan: &std::path::Path, baseline: &std::path::Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "--min-tokens",
        "20",
        "--baseline",
        baseline.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    args.push(scan.to_str().unwrap());
    run_cpd(args).expect("cpd binary must exist")
}

/// #1339: a comment that cuts one copy of a clone to exactly `--min-lines`
/// lines, and a third copy in the same change. The cut clone was dropped,
/// the third copy took the old clone's place and the gate passed.
#[test]
fn a_third_copy_does_not_take_the_place_of_a_cut_clone() {
    let root = baseline_tmp_dir("third-copy");
    let scan = root.join("src");
    std::fs::create_dir_all(&scan).unwrap();
    let baseline = root.join("baseline.json");
    let block = |comment_on: Option<usize>| -> String {
        (0..8)
            .map(|i| {
                let comment = if comment_on == Some(i) {
                    "  # note"
                } else {
                    ""
                };
                format!(
                    "print(\"row-{i}\", sum(range({})), hex({})){comment}\n",
                    i + 1,
                    i + 100
                )
            })
            .collect()
    };
    let args = ["--format", "python", "--mode", "mild"];
    std::fs::write(scan.join("a.py"), block(None)).unwrap();
    std::fs::write(scan.join("b.py"), block(None)).unwrap();
    let update = [&args[..], &["--update-baseline", "--reporters", "silent"]].concat();
    assert!(run_baseline_cpd(&scan, &baseline, &update).status.success());

    std::fs::write(scan.join("b.py"), block(Some(4))).unwrap();
    std::fs::write(scan.join("c.py"), block(None)).unwrap();
    let gate = [
        &args[..],
        &["--fail-on-new-clones", "--reporters", "silent"],
    ]
    .concat();
    let output = run_baseline_cpd(&scan, &baseline, &gate);
    assert!(
        !output.status.success(),
        "a third copy must fail the gate, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn update_baseline_creates_file_and_prints_counts() {
    let (scan, baseline) = setup_baseline_scan("create");
    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    assert!(output.status.success(), "update run must exit 0");
    assert!(baseline.exists(), "baseline file must be created");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("1 fingerprints added, 0 removed (1 total)"),
        "update must print added/removed counts, got: {stderr}"
    );
    let content = std::fs::read_to_string(&baseline).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
    assert_eq!(parsed["version"], 2);
    assert_eq!(parsed["fingerprints"].as_object().unwrap().len(), 1);
}

#[test]
fn baseline_gate_passes_when_no_new_clones() {
    let (scan, baseline) = setup_baseline_scan("pass");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "no new clones must exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn baseline_gate_fails_on_new_clones() {
    let (scan, baseline) = setup_baseline_scan("fail");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    add_new_duplicate(&scan);
    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "new clones must exit 1, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("new clones not in the baseline"),
        "gate must explain the failure, got: {stderr}"
    );
}

#[test]
fn baseline_gate_allows_n_new_clones() {
    let (scan, baseline) = setup_baseline_scan("allow-n");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    add_new_duplicate(&scan);
    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "1", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "one new clone within --fail-on-new-clones 1 must exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn missing_baseline_file_errors_with_update_hint() {
    let (scan, baseline) = setup_baseline_scan("missing");
    let output = run_baseline_cpd(&scan, &baseline, &["--reporters", "silent"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not found") && stderr.contains("--update-baseline"),
        "missing baseline must hint at --update-baseline, got: {stderr}"
    );
}

#[test]
fn fail_on_new_clones_requires_baseline() {
    let output =
        run_cpd(["--fail-on-new-clones", "--reporters", "silent", "."]).expect("cpd binary");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--fail-on-new-clones requires --baseline"),
        "got: {stderr}"
    );
}

#[test]
fn update_baseline_requires_baseline() {
    let output = run_cpd(["--update-baseline", "--reporters", "silent", "."]).expect("cpd binary");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--update-baseline requires --baseline"),
        "got: {stderr}"
    );
}

#[test]
fn json_report_marks_new_clones_and_statistics() {
    let (scan, baseline) = setup_baseline_scan("json");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    add_new_duplicate(&scan);
    let report_dir = scan.parent().unwrap().join("report");
    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &[
            "--reporters",
            "json",
            "--output",
            report_dir.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let content = std::fs::read_to_string(report_dir.join("jscpd-report.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
    assert_eq!(parsed["statistics"]["total"]["newClones"], 1);
    let dups = parsed["duplicates"].as_array().unwrap();
    assert_eq!(dups.len(), 2);
    assert_eq!(
        dups.iter().filter(|d| d["isNew"] == true).count(),
        1,
        "exactly the added pair must be new: {content}"
    );
}

#[test]
fn console_marks_new_clones() {
    let (scan, baseline) = setup_baseline_scan("console");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    add_new_duplicate(&scan);
    let output = run_baseline_cpd(&scan, &baseline, &["--reporters", "console", "--no-colors"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("[NEW]"),
        "console must flag new clones, got: {stdout}"
    );
    assert!(
        stdout.contains("Found 2 clones (1 new)."),
        "found-count must include new count, got: {stdout}"
    );
}

#[test]
fn baseline_ignores_edit_before_clone_on_start_line() {
    let root = baseline_tmp_dir("edge-start");
    let scan = root.join("src");
    std::fs::create_dir_all(&scan).unwrap();
    let baseline = root.join("baseline.json");

    let shared_body = concat!(
        "} function shared(alpha: number, beta: number) {\n",
        "  const first = alpha * beta + 1;\n",
        "  const second = first - alpha / beta;\n",
        "  const third = second + beta * beta;\n",
        "  const fourth = third - first + alpha;\n",
        "  return fourth + third + second + first;\n",
        "}\n",
    );
    std::fs::write(
        scan.join("a.ts"),
        format!("function leadA(x: number) {{ return x + 1; {shared_body}"),
    )
    .unwrap();
    std::fs::write(
        scan.join("b.ts"),
        format!("function leadB(z: number) {{ return z * 9; {shared_body}"),
    )
    .unwrap();

    let init = run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    assert!(init.status.success());

    // Edit only the code on line 1 that sits *before* the clone starts.
    std::fs::write(
        scan.join("a.ts"),
        format!("function leadA(x: number) {{ return x + 2; {shared_body}"),
    )
    .unwrap();

    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "edit before clone on its start line must not mark it new, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn baseline_ignores_edit_after_clone_on_end_line() {
    let root = baseline_tmp_dir("edge-end");
    let scan = root.join("src");
    std::fs::create_dir_all(&scan).unwrap();
    let baseline = root.join("baseline.json");

    let shared_body = concat!(
        "function shared(alpha: number, beta: number) {\n",
        "  const first = alpha * beta + 1;\n",
        "  const second = first - alpha / beta;\n",
        "  const third = second + beta * beta;\n",
        "  const fourth = third - first + alpha;\n",
        "  return fourth + third + second + first;\n",
        "}",
    );
    std::fs::write(
        scan.join("a.ts"),
        format!("{shared_body} const tailA = y.trim();\n"),
    )
    .unwrap();
    std::fs::write(
        scan.join("b.ts"),
        format!("{shared_body} const tailB = other.toLowerCase();\n"),
    )
    .unwrap();

    let init = run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    assert!(init.status.success());

    // Edit only the code on the last line that sits *after* the clone ends.
    std::fs::write(
        scan.join("a.ts"),
        format!("{shared_body} const tailA = y.trimEnd();\n"),
    )
    .unwrap();

    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "edit after clone on its end line must not mark it new, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn baseline_ignores_reindentation_of_both_copies() {
    let (scan, baseline) = setup_baseline_scan("reindent");
    let init = run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    assert!(init.status.success());

    let indented: String = dup_function("known")
        .lines()
        .map(|l| format!("    {l}\n"))
        .collect();
    std::fs::write(scan.join("a.js"), &indented).unwrap();
    std::fs::write(scan.join("b.js"), &indented).unwrap();

    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "re-indenting both copies must not mark the clone new, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn baseline_ignores_comments_inside_clone() {
    let root = baseline_tmp_dir("comments");
    let scan = root.join("src");
    std::fs::create_dir_all(&scan).unwrap();
    let baseline = root.join("baseline.json");

    let base_py = concat!(
        "def compute(alpha, beta, gamma):\n",
        "    first = alpha * beta + gamma\n",
        "    second = first - alpha / beta\n",
        "    third = second + gamma * gamma\n",
        "    fourth = third - first + alpha\n",
        "    fifth = fourth * second - beta\n",
        "    return fifth + fourth + third + second + first\n",
    );
    std::fs::write(scan.join("a.py"), base_py).unwrap();
    std::fs::write(scan.join("b.py"), base_py).unwrap();

    let init = run_baseline_cpd(
        &scan,
        &baseline,
        &[
            "--mode",
            "weak",
            "--update-baseline",
            "--reporters",
            "silent",
        ],
    );
    assert!(init.status.success());

    let commented_py = base_py.replace(
        "    second = first - alpha / beta\n",
        "    second = first - alpha / beta  # explain why\n",
    );
    std::fs::write(scan.join("a.py"), &commented_py).unwrap();
    std::fs::write(scan.join("b.py"), &commented_py).unwrap();

    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &[
            "--mode",
            "weak",
            "--fail-on-new-clones",
            "--reporters",
            "silent",
        ],
    );
    assert!(
        output.status.success(),
        "adding comments inside a clone must not mark it new, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn baseline_still_marks_real_code_edit_inside_clone_as_new() {
    let (scan, baseline) = setup_baseline_scan("real-edit");
    let init = run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    assert!(init.status.success());

    let edited = dup_function("known").replace("alpha * beta + gamma", "alpha * beta - gamma");
    std::fs::write(scan.join("a.js"), &edited).unwrap();
    std::fs::write(scan.join("b.js"), &edited).unwrap();

    let output = run_baseline_cpd(
        &scan,
        &baseline,
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "changing a real code token inside the clone must mark it new"
    );
}

/// #1359: the ai report marks the new clones, --new-only lists them alone
/// and keeps the totals and the gate of every clone.
#[test]
fn new_only_lists_the_new_clones_and_ai_marks_them() {
    let (scan, baseline) = setup_baseline_scan("new-only");
    run_baseline_cpd(
        &scan,
        &baseline,
        &["--update-baseline", "--reporters", "silent"],
    );
    add_new_duplicate(&scan);

    let ai = run_baseline_cpd(&scan, &baseline, &["--reporters", "ai", "--no-colors"]);
    let stdout = String::from_utf8_lossy(&ai.stdout);
    let marked: Vec<&str> = stdout.lines().filter(|l| l.ends_with(" [new]")).collect();
    assert_eq!(marked.len(), 1, "ai must mark the new clone, got: {stdout}");
    assert!(marked[0].contains("c.js"), "got: {stdout}");
    assert!(stdout.contains("2 clones (1 new)"), "got: {stdout}");

    let only = run_baseline_cpd(
        &scan,
        &baseline,
        &[
            "--new-only",
            "--fail-on-new-clones",
            "--reporters",
            "console,json",
            "--no-colors",
            "--output",
            scan.parent().unwrap().join("report").to_str().unwrap(),
        ],
    );
    let stdout = String::from_utf8_lossy(&only.stdout);
    assert_eq!(
        only.status.code(),
        Some(1),
        "the gate still counts: {stdout}"
    );
    assert_eq!(stdout.matches("[NEW]").count(), 1, "got: {stdout}");
    assert!(
        !stdout.contains("a.js"),
        "the known clone is left out: {stdout}"
    );
    let report =
        std::fs::read_to_string(scan.parent().unwrap().join("report/jscpd-report.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(json["duplicates"].as_array().unwrap().len(), 1);
    assert_eq!(
        json["statistics"]["total"]["clones"], 2,
        "totals count every clone"
    );
}

#[test]
fn new_only_without_a_baseline_is_an_error() {
    let (scan, _baseline) = setup_baseline_scan("new-only-alone");
    let output = run_cpd(["--new-only", scan.to_str().unwrap()]).expect("cpd binary must exist");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--new-only requires"),
        "got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// ---------------------------------------------------------------------------
// Ephemeral baseline from a git ref (--baseline-from-ref, issue #944 phase 2)
// ---------------------------------------------------------------------------

use common::git_in;

/// Git repo whose HEAD commit contains src/a.js and src/b.js sharing one
/// duplicated function. Returns the repo root.
fn setup_git_baseline_repo(suffix: &str) -> PathBuf {
    let (root, _scan) = baseline_root_with_pair(suffix);
    assert!(git_in(&root, &["init", "-q"]).status.success());
    assert!(git_in(&root, &["add", "-A"]).status.success());
    let commit = git_in(&root, &["commit", "-q", "-m", "base"]);
    assert!(
        commit.status.success(),
        "git commit failed: {}",
        String::from_utf8_lossy(&commit.stderr)
    );
    root
}

fn run_from_ref_cpd(root: &std::path::Path, git_ref: &str, extra: &[&str]) -> Output {
    let scan = root.join("src");
    let mut args = vec!["--min-tokens", "20", "--baseline-from-ref", git_ref];
    args.extend_from_slice(extra);
    args.push(scan.to_str().unwrap());
    run_cpd(args).expect("cpd binary must exist")
}

#[test]
fn baseline_from_ref_passes_when_no_new_clones() {
    let root = setup_git_baseline_repo("ref-pass");
    let output = run_from_ref_cpd(
        &root,
        "HEAD",
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert!(
        output.status.success(),
        "clones present in the base ref must not fail the gate, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    // The temporary worktree must be cleaned up and unregistered.
    let list = git_in(&root, &["worktree", "list"]);
    let worktrees = String::from_utf8_lossy(&list.stdout);
    assert_eq!(
        worktrees.lines().count(),
        1,
        "no leftover worktrees expected, got: {worktrees}"
    );
}

#[test]
fn baseline_from_ref_fails_on_new_uncommitted_pair() {
    let root = setup_git_baseline_repo("ref-fail");
    add_new_duplicate(&root.join("src"));
    let output = run_from_ref_cpd(
        &root,
        "HEAD",
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "a clone absent from the base ref must fail the gate, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("1 new clones not in the baseline"),
        "got: {stderr}"
    );
}

#[test]
fn baseline_from_ref_unknown_ref_errors_with_fetch_hint() {
    let root = setup_git_baseline_repo("ref-missing");
    let output = run_from_ref_cpd(&root, "no-such-ref", &["--reporters", "silent"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not found") && stderr.contains("fetch"),
        "missing ref must mention fetching in shallow checkouts, got: {stderr}"
    );
}

#[test]
fn baseline_from_ref_conflicts_with_baseline_flag() {
    let output = run_cpd([
        "--baseline",
        "b.json",
        "--baseline-from-ref",
        "HEAD",
        "--reporters",
        "silent",
        ".",
    ])
    .expect("cpd binary must exist");
    assert!(
        !output.status.success(),
        "--baseline and --baseline-from-ref must conflict"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used with") || stderr.contains("not both"),
        "got: {stderr}"
    );
}

#[test]
fn baseline_from_ref_marks_new_clone_in_console() {
    let root = setup_git_baseline_repo("ref-console");
    add_new_duplicate(&root.join("src"));
    let output = run_from_ref_cpd(&root, "HEAD", &["--reporters", "console", "--no-colors"]);
    assert!(output.status.success(), "no gate requested, must exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Found 2 clones (1 new)."),
        "known pair stays known, added pair is new, got: {stdout}"
    );
}

#[test]
fn baseline_from_ref_outside_a_git_repository_is_an_error() {
    let dir = scratch_dir("ref-nogit");
    std::fs::write(dir.join("a.js"), dup_function("x")).unwrap();
    let (code, stderr) = run_scratch(
        &dir,
        &["--baseline-from-ref", "HEAD", "--reporters", "silent"],
    );
    assert_eq!(code, Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("--baseline-from-ref") && stderr.contains("is not inside a git repository"),
        "{stderr}"
    );
}

#[test]
fn baseline_from_ref_refuses_a_scan_path_outside_the_repository() {
    let root = setup_git_baseline_repo("ref-outside");
    let elsewhere = scratch_dir("ref-outside-elsewhere");
    std::fs::write(elsewhere.join("c.js"), dup_function("x")).unwrap();
    let output = run_cpd([
        "--min-tokens",
        "20",
        "--baseline-from-ref",
        "HEAD",
        "--reporters",
        "silent",
        root.join("src").to_str().unwrap(),
        elsewhere.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    let worktrees =
        String::from_utf8_lossy(&git_in(&root, &["worktree", "list"]).stdout).into_owned();
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&elsewhere).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains("is outside the git repository"), "{stderr}");
    assert_eq!(
        worktrees.lines().count(),
        1,
        "cleaned up after the error: {worktrees}"
    );
}

#[test]
fn baseline_from_ref_counts_every_clone_of_a_folder_the_ref_lacks_as_new() {
    let root = setup_git_baseline_repo("ref-new-folder");
    // A folder that does not exist at HEAD: nothing in it can be known.
    let fresh = root.join("fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    std::fs::write(fresh.join("a.js"), dup_function("known")).unwrap();
    std::fs::write(fresh.join("b.js"), dup_function("known")).unwrap();
    let output = run_cpd([
        "--min-tokens",
        "20",
        "--baseline-from-ref",
        "HEAD",
        "--fail-on-new-clones",
        "--reporters",
        "silent",
        fresh.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("1 new clones not in the baseline"),
        "{stderr}"
    );
}

/// Whether the current user can write into `dir` despite its permissions
/// (root can): permission-based failures cannot be staged then.
#[cfg(unix)]
fn writable_despite_permissions(dir: &std::path::Path) -> bool {
    let probe = dir.join("probe");
    let writable = std::fs::write(&probe, "").is_ok();
    std::fs::remove_file(&probe).ok();
    writable
}

#[cfg(unix)]
#[test]
fn baseline_from_ref_reports_a_worktree_git_cannot_add() {
    use std::os::unix::fs::PermissionsExt;
    let root = setup_git_baseline_repo("ref-add-fails");
    // git registers every worktree under .git/worktrees: a read-only one
    // makes `git worktree add` fail after the ref was verified.
    let admin = root.join(".git/worktrees");
    std::fs::create_dir_all(&admin).unwrap();
    std::fs::set_permissions(&admin, std::fs::Permissions::from_mode(0o555)).unwrap();
    if writable_despite_permissions(&admin) {
        std::fs::set_permissions(&admin, std::fs::Permissions::from_mode(0o755)).ok();
        std::fs::remove_dir_all(&root).ok();
        return;
    }
    let output = run_from_ref_cpd(
        &root,
        "HEAD",
        &["--fail-on-new-clones", "--reporters", "silent"],
    );
    std::fs::set_permissions(&admin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "a baseline that could not be built must not pass the gate: {stderr}"
    );
    assert!(
        stderr.contains("--baseline-from-ref: could not check out 'HEAD':"),
        "{stderr}"
    );
}

/// A second repository whose HEAD has no clone at all, for the tests that
/// point git's environment somewhere else.
fn other_repo(suffix: &str) -> PathBuf {
    let other = baseline_tmp_dir(suffix);
    std::fs::write(other.join("readme.txt"), "unrelated\n").unwrap();
    assert!(git_in(&other, &["init", "-q"]).status.success());
    assert!(git_in(&other, &["add", "-A"]).status.success());
    assert!(
        git_in(&other, &["commit", "-q", "-m", "other"])
            .status
            .success()
    );
    other
}

#[test]
fn baseline_from_ref_reads_the_scanned_repository_whatever_git_dir_says() {
    let root = setup_git_baseline_repo("ref-git-dir");
    let other = other_repo("ref-git-dir-other");
    let output = Command::new(cpd_bin())
        .args(["--min-tokens", "20", "--baseline-from-ref", "HEAD"])
        .args(["--fail-on-new-clones", "--reporters", "silent"])
        .arg(root.join("src"))
        .env("GIT_DIR", other.join(".git"))
        .output()
        .expect("failed to run cpd");
    let other_log = String::from_utf8_lossy(&git_in(&other, &["reflog"]).stdout).into_owned();
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&other).ok();
    assert!(
        output.status.success(),
        "the pair is in the scanned repository's HEAD, so it is known: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        other_log.lines().count(),
        1,
        "the other repository is untouched: {other_log}"
    );
}

#[test]
fn a_baseline_ref_that_looks_like_a_git_option_is_refused() {
    let root = setup_git_baseline_repo("ref-option");
    std::fs::write(
        root.join(".jscpd.json"),
        serde_json::json!({ "baselineFromRef": "--output=planted.txt" }).to_string(),
    )
    .unwrap();
    let output = Command::new(cpd_bin())
        .args(["--min-tokens", "20", "--reporters", "silent", "src"])
        .current_dir(&root)
        .output()
        .expect("failed to run cpd");
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(
        stderr.contains("--baseline-from-ref: '--output=planted.txt' is not a git revision"),
        "{stderr}"
    );
}

#[test]
fn baseline_from_ref_leaves_the_index_of_git_index_file_alone() {
    let root = setup_git_baseline_repo("ref-index");
    // What a pre-commit hook of `git commit -a` sees: an index of its own.
    let index = root.join(".git/hook-index");
    std::fs::copy(root.join(".git/index"), &index).unwrap();
    let before = std::fs::read(&index).unwrap();
    let output = Command::new(cpd_bin())
        .args(["--min-tokens", "20", "--baseline-from-ref", "HEAD"])
        .args(["--fail-on-new-clones", "--reporters", "silent"])
        .arg(root.join("src"))
        .env("GIT_INDEX_FILE", &index)
        .output()
        .expect("failed to run cpd");
    let after = std::fs::read(&index).unwrap();
    std::fs::remove_dir_all(&root).ok();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(before == after, "the hook's index was rewritten");
}

// ── Binary name follows the invoked executable ──────────────────────────────
//
// `cpd` and `jscpd` are two bin targets built from the same main.rs. The clap
// command name used to be the literal "cpd", so `jscpd --version` printed
// `cpd 5.x.y`. The name is now taken from argv[0] at runtime.

fn run_named_bin(bin: &str, args: &[&str]) -> Output {
    Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {bin}: {e}"))
}

#[test]
fn version_output_uses_invoked_binary_name() {
    let jscpd = run_named_bin(env!("CARGO_BIN_EXE_jscpd"), &["--version"]);
    let stdout = String::from_utf8_lossy(&jscpd.stdout);
    assert!(
        stdout.starts_with("jscpd "),
        "jscpd --version should start with 'jscpd ', got: {stdout:?}"
    );
    assert!(
        stdout.trim().ends_with(env!("CARGO_PKG_VERSION")),
        "jscpd --version should end with the crate version, got: {stdout:?}"
    );

    let cpd = run_named_bin(env!("CARGO_BIN_EXE_cpd"), &["--version"]);
    let stdout = String::from_utf8_lossy(&cpd.stdout);
    assert!(
        stdout.starts_with("cpd "),
        "cpd --version should start with 'cpd ', got: {stdout:?}"
    );
}

#[test]
fn help_usage_line_uses_invoked_binary_name() {
    let jscpd = run_named_bin(env!("CARGO_BIN_EXE_jscpd"), &["--help"]);
    let stdout = String::from_utf8_lossy(&jscpd.stdout);
    assert!(
        stdout.contains("Usage: jscpd"),
        "jscpd --help usage line should name jscpd, got: {stdout}"
    );

    let cpd = run_named_bin(env!("CARGO_BIN_EXE_cpd"), &["--help"]);
    let stdout = String::from_utf8_lossy(&cpd.stdout);
    assert!(
        stdout.contains("Usage: cpd"),
        "cpd --help usage line should name cpd, got: {stdout}"
    );
}

// ── exit codes (#1047) ───────────────────────────────────────────────────

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cpd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A JavaScript file whose only content is comments: JS comments produce no
/// detection tokens, so the directory exists but nothing gets analyzed.
fn write_comment_only_js(dir: &std::path::Path) {
    std::fs::write(
        dir.join("only-comments.js"),
        "// nothing to analyze here\n// just comments\n// and more comments\n",
    )
    .unwrap();
}

#[test]
fn nonexistent_path_is_an_error() {
    let missing = std::env::temp_dir().join(format!("cpd-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&missing);
    let (code, stderr) = run_scratch(&missing, &["--reporters", "silent"]);
    assert_eq!(code, Some(1), "stderr: {}", stderr);
    assert!(
        stderr.contains("Error: path does not exist:"),
        "missing path must be an error, got stderr: {}",
        stderr
    );
}

#[test]
fn empty_scan_warns_and_exits_zero() {
    let dir = scratch_dir("empty-warn");
    write_comment_only_js(&dir);
    let (code, stderr) = run_scratch(&dir, &["--reporters", "silent"]);
    assert_eq!(code, Some(0), "stderr: {}", stderr);
    assert!(
        stderr.contains("Warning: jscpd analyzed no files"),
        "empty scan must warn, got stderr: {}",
        stderr
    );
}

#[test]
fn fail_on_empty_exits_one_when_nothing_analyzed() {
    let dir = scratch_dir("empty-fail");
    write_comment_only_js(&dir);
    let (code, stderr) = run_scratch(&dir, &["--fail-on-empty", "--reporters", "silent"]);
    assert_eq!(code, Some(1), "stderr: {}", stderr);
    assert!(
        stderr.contains("ERROR: jscpd analyzed no files (--fail-on-empty)"),
        "got stderr: {}",
        stderr
    );
}

#[test]
fn fail_on_empty_from_config_file() {
    let dir = scratch_dir("empty-config");
    write_comment_only_js(&dir);
    let config = dir.join("jscpd.json");
    std::fs::write(&config, r#"{"failOnEmpty": true}"#).unwrap();
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--reporters",
            "silent",
        ],
    );
    assert_eq!(code, Some(1), "stderr: {}", stderr);
    assert!(
        !stderr.contains("unknown field"),
        "failOnEmpty must be a known config key, got stderr: {}",
        stderr
    );
}

#[test]
fn fail_on_empty_passes_when_files_are_analyzed() {
    let dir = scratch_dir("empty-pass");
    let body: String = (0..12)
        .map(|i| {
            format!("function f{i}(a, b) {{\n  const x{i} = a * {i} + b;\n  return x{i} - a;\n}}\n")
        })
        .collect();
    std::fs::write(dir.join("code.js"), body).unwrap();
    let (code, stderr) = run_scratch(&dir, &["--fail-on-empty", "--reporters", "silent"]);
    assert_eq!(code, Some(0), "stderr: {}", stderr);
    assert!(
        !stderr.contains("analyzed no files"),
        "got stderr: {}",
        stderr
    );
}

#[test]
fn reporter_write_failure_exits_one() {
    let dir = scratch_dir("reporter-fail");
    write_comment_only_js(&dir);
    // A regular file where the output directory should be: creating the
    // directory fails on every platform, so the json reporter cannot write.
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, "not a directory").unwrap();
    let out_dir = blocker.join("report");
    let (code, stderr) = run_scratch(
        &dir,
        &["--reporters", "json", "--output", out_dir.to_str().unwrap()],
    );
    assert_eq!(code, Some(1), "stderr: {}", stderr);
    assert!(
        stderr.contains("Reporter 'json' error:")
            && stderr.contains("ERROR: a reporter failed to write its output"),
        "got stderr: {}",
        stderr
    );
}

// ── --history: duplication trend over git history (#1002) ─────────────────

/// Repo with four commits: no clone, one clone (b.js copies a.js), two
/// clones (c.js copies too), one clone again (b.js rewritten). Dates are
/// fixed so the series is deterministic.
/// Commit everything in `root` as `message`, written and committed at
/// `date`; with `merge`, as the merge of that branch.
fn commit_at(root: &std::path::Path, message: &str, date: &str, merge: Option<&str>) {
    assert!(git_in(root, &["add", "-A"]).status.success());
    let mut git = Command::new("git");
    git.arg("-C").arg(root).args([
        "-c",
        "user.email=cpd-test@example.com",
        "-c",
        "user.name=cpd-test",
        "-c",
        "commit.gpgsign=false",
    ]);
    match merge {
        Some(branch) => git.args(["merge", "-q", "--no-ff", "-m", message, branch]),
        None => git.args(["commit", "-q", "-m", message]),
    };
    let out = git
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .expect("failed to run git");
    assert!(
        out.status.success(),
        "git commit failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn setup_history_repo() -> PathBuf {
    let root = baseline_tmp_dir("history");
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    assert!(git_in(&root, &["init", "-q"]).status.success());
    let commit = |msg: &str, date: &str| commit_at(&root, msg, date, None);
    std::fs::write(src.join("a.js"), dup_function("total")).unwrap();
    commit("initial", "2026-08-01T10:00:00");
    std::fs::write(src.join("b.js"), dup_function("total")).unwrap();
    commit("copy into b", "2026-08-08T10:00:00");
    std::fs::write(src.join("c.js"), dup_function("total")).unwrap();
    commit("copy into c", "2026-08-15T10:00:00");
    std::fs::write(src.join("b.js"), "export const rate = (n) => n * 7;\n").unwrap();
    commit("rewrite b", "2026-08-22T10:00:00");
    root
}

/// Dates of the committed points of a `history` report, working tree excluded.
fn commit_dates(report: &serde_json::Value) -> Vec<String> {
    report["history"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["commit"] != "working tree")
        .map(|p| p["date"].as_str().unwrap().to_string())
        .collect()
}

/// Stdout of a history run over a fresh repository that must succeed.
fn history_stdout(extra: &[&str]) -> String {
    let root = setup_history_repo();
    let output = run_history_cpd(&root, extra);
    std::fs::remove_dir_all(&root).ok();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn run_history_cpd(root: &std::path::Path, extra: &[&str]) -> Output {
    let scan = root.join("src");
    let mut args = vec!["--min-tokens", "20", "--no-colors", "--no-tips"];
    args.extend_from_slice(extra);
    args.push(scan.to_str().unwrap());
    run_cpd(args).expect("cpd binary must exist")
}

#[test]
fn history_json_has_one_point_per_commit_plus_working_tree() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--history-since",
            "2026-01-01",
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stderr: {stderr}");
    let report = read_json(&out_dir.join("jscpd-report.json"));
    std::fs::remove_dir_all(&root).ok();
    let history = &report["history"];
    assert_eq!(history["range"], "since 2026-01-01");
    let points = history["points"].as_array().unwrap();
    assert_eq!(points.len(), 5, "4 commits + working tree: {points:?}");
    let clones: Vec<u64> = points
        .iter()
        .map(|p| p["clones"].as_u64().unwrap())
        .collect();
    assert_eq!(clones, vec![0, 1, 2, 1, 1]);
    let dates: Vec<&str> = points.iter().map(|p| p["date"].as_str().unwrap()).collect();
    assert_eq!(
        &dates[..4],
        &["2026-08-01", "2026-08-08", "2026-08-15", "2026-08-22"]
    );
    assert_eq!(points[1]["subject"], "copy into b");
    assert_eq!(points[4]["commit"], "working tree");
    assert!(points[2]["percentage"].as_f64().unwrap() > points[1]["percentage"].as_f64().unwrap());
}

#[test]
fn history_console_prints_chart_table_and_threshold_hint() {
    let Some(_) = maybe_bin() else { return };
    let stdout = history_stdout(&["--history", "HEAD~3..HEAD", "--threshold", "80"]);
    assert!(
        stdout.contains("History (HEAD~3..HEAD: 3 commits + working tree)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("min ") && stdout.contains("now "),
        "{stdout}"
    );
    assert!(
        stdout.chars().any(|c| "▁▂▃▄▅▆▇█".contains(c)),
        "sparkline missing: {stdout}"
    );
    assert!(stdout.contains("CHANGE  SUBJECT"), "{stdout}");
    assert!(stdout.contains("(uncommitted changes)"), "{stdout}");
    assert!(stdout.contains("Trend: "), "{stdout}");
    assert!(stdout.contains("tighten it with --threshold"), "{stdout}");
}

#[test]
fn history_block_is_printed_by_console_full_too() {
    let Some(_) = maybe_bin() else { return };
    let stdout = history_stdout(&["--history", "HEAD~1..HEAD", "--reporters", "console-full"]);
    assert!(
        stdout.contains("History (HEAD~1..HEAD: 1 commit + working tree)"),
        "{stdout}"
    );
    assert!(stdout.contains("CHANGE  SUBJECT"), "{stdout}");
}

#[test]
fn history_every_and_limit_thin_the_series() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--history-since",
            "2026-01-01",
            "--history-every",
            "2",
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success());
    let report = read_json(&out_dir.join("jscpd-report.json"));
    let dates = commit_dates(&report);
    assert_eq!(
        dates,
        vec!["2026-08-08", "2026-08-22"],
        "every 2nd, newest kept"
    );

    let output = run_history_cpd(
        &root,
        &[
            "--history-since",
            "2026-01-01",
            "--history-limit",
            "2",
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success());
    let report = read_json(&out_dir.join("jscpd-report.json"));
    std::fs::remove_dir_all(&root).ok();
    let dates = commit_dates(&report);
    assert_eq!(
        dates,
        vec!["2026-08-01", "2026-08-22"],
        "limit keeps both ends"
    );
}

#[test]
fn history_without_matching_commits_is_an_error() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let output = run_history_cpd(&root, &["--history", "nosuchref..HEAD"]);
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("--history: git log nosuchref..HEAD failed"),
        "{stderr}"
    );
}

#[test]
fn history_outside_a_git_repository_is_an_error() {
    let Some(_) = maybe_bin() else { return };
    let dir = scratch_dir("history-nogit");
    std::fs::write(dir.join("a.js"), dup_function("x")).unwrap();
    let (code, stderr) = run_scratch(&dir, &["--history", "HEAD", "--reporters", "ai"]);
    assert_eq!(code, Some(1), "stderr: {}", stderr);
    assert!(
        stderr.contains("is not inside a git repository"),
        "{stderr}"
    );
}

#[test]
fn history_since_a_date_without_commits_is_an_error() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let output = run_history_cpd(
        &root,
        &["--history-since", "2099-01-01", "--reporters", "ai"],
    );
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("--history: no commits match since 2099-01-01"),
        "{stderr}"
    );
}

#[test]
fn history_counts_zero_for_commits_before_the_scanned_folder_existed() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    // `lib/` is added after the four commits of the series: none has it.
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("a.js"), dup_function("total")).unwrap();
    std::fs::write(lib.join("b.js"), dup_function("total")).unwrap();
    let out_dir = root.join("report");
    let output = run_cpd([
        "--min-tokens",
        "20",
        "--history",
        "HEAD~1..HEAD",
        "--reporters",
        "json",
        "--output",
        out_dir.to_str().unwrap(),
        lib.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_json(&out_dir.join("jscpd-report.json"));
    std::fs::remove_dir_all(&root).ok();
    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "{points:?}");
    assert_eq!(
        (&points[0]["sources"], &points[0]["clones"]),
        (&serde_json::json!(0), &serde_json::json!(0)),
        "the folder did not exist then: {points:?}"
    );
    assert_eq!(points[1]["commit"], "working tree");
    assert_eq!(points[1]["clones"], 1);
    assert_eq!(
        points[0]["health"]["score"],
        serde_json::Value::Null,
        "no code to score then: {points:?}"
    );
    assert!(points[1]["health"]["score"].is_number(), "{points:?}");
}

/// The dimensions of a point's health score, in order.
fn dimension_ids(point: &serde_json::Value) -> Vec<String> {
    point["health"]["dimensions"]
        .as_array()
        .unwrap_or_else(|| panic!("no health dimensions: {point}"))
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_bare_history_flag_walks_the_newest_commits() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    // The dates of the commits, the range the series names and how many
    // commits it was sampled from.
    let series = |extra: &[&str]| {
        let mut args = extra.to_vec();
        args.extend(["--reporters", "json", "--output", out_dir.to_str().unwrap()]);
        let output = run_history_cpd(&root, &args);
        assert!(
            output.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report = read_json(&out_dir.join("jscpd-report.json"));
        (
            commit_dates(&report),
            report["history"]["range"].as_str().unwrap().to_string(),
            report["history"]["sampledFrom"].as_u64(),
        )
    };
    let all = series(&["--history"]);
    let newest = series(&["--history", "--history-limit", "2"]);
    let apart = series(&["--history", "--history-limit", "2", "--history-every", "2"]);
    let sampled = series(&["--history=HEAD", "--history-limit", "2"]);
    let huge = series(&["--history", "--history-limit", "3000000000"]);
    std::fs::remove_dir_all(&root).ok();
    let dates = |dates: &[&str]| dates.iter().map(|d| d.to_string()).collect::<Vec<_>>();
    assert_eq!(
        all,
        (
            dates(&["2026-08-01", "2026-08-08", "2026-08-15", "2026-08-22"]),
            "HEAD".to_string(),
            None
        ),
        "fewer commits than the limit: all of them"
    );
    assert_eq!(
        newest,
        (
            dates(&["2026-08-15", "2026-08-22"]),
            "HEAD~2..HEAD".to_string(),
            None
        ),
        "one after another, named by the range that holds them"
    );
    assert_eq!(
        apart,
        (
            dates(&["2026-08-08", "2026-08-22"]),
            "HEAD~3..HEAD".to_string(),
            Some(3)
        ),
        "every 2nd"
    );
    assert_eq!(
        sampled,
        (
            dates(&["2026-08-01", "2026-08-22"]),
            "HEAD".to_string(),
            Some(4)
        ),
        "a range is sampled over its whole length"
    );
    assert_eq!(huge, all, "a limit past what git counts");
}

#[test]
fn a_path_after_a_bare_history_flag_is_explained() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let output = Command::new(cpd_bin())
        .args([
            "--min-tokens",
            "20",
            "--reporters",
            "ai",
            "--history",
            "src",
        ])
        .current_dir(&root)
        .output()
        .expect("failed to run cpd");
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("'src' is a path, not a git revision")
            && stderr.contains("jscpd src --history"),
        "{stderr}"
    );
}

#[test]
fn history_in_a_shallow_clone_says_where_the_series_starts() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let shallow = baseline_tmp_dir("history-shallow").join("clone");
    // A local clone ignores --depth unless it goes through the transport.
    let clone = Command::new("git")
        .args(["clone", "-q", "--no-local", "--depth", "2"])
        .arg(&root)
        .arg(&shallow)
        .output()
        .expect("failed to run git");
    assert!(
        clone.status.success(),
        "{}",
        String::from_utf8_lossy(&clone.stderr)
    );
    let output = run_history_cpd(&shallow, &["--history", "--reporters", "ai"]);
    let fetched = run_history_cpd(
        &shallow,
        &["--history", "--history-limit", "2", "--reporters", "ai"],
    );
    let full = run_history_cpd(&root, &["--history", "--reporters", "ai"]);
    std::fs::remove_dir_all(shallow.parent().unwrap()).ok();
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("the repository is a shallow clone and the walk stops at")
            && stderr.contains("(2026-08-15)"),
        "{stderr}"
    );
    let fetched = String::from_utf8_lossy(&fetched.stderr);
    assert!(
        !fetched.contains("shallow"),
        "the clone has the 2 newest commits asked for: {fetched}"
    );
    let full = String::from_utf8_lossy(&full.stderr);
    assert!(!full.contains("shallow"), "{full}");
}

/// A run of the binary in `root`, as a user in that folder would start it.
fn cpd_in(root: &std::path::Path, args: &[&str]) -> Output {
    Command::new(cpd_bin())
        .args(args)
        .current_dir(root)
        .output()
        .expect("failed to run cpd")
}

#[test]
fn a_series_no_reporter_shows_is_not_walked() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out = root.join("report");
    let out = out.to_str().unwrap();
    // The config's range is for clone runs, and this checkout lacks it.
    std::fs::write(root.join(".jscpd.json"), r#"{"history": "v1.0.0..HEAD"}"#).unwrap();
    let badge = cpd_in(
        &root,
        &[
            "--min-tokens",
            "20",
            "--health",
            "-r",
            "badge",
            "-o",
            out,
            "src",
        ],
    );
    let badge_written = root.join("report/jscpd-health-badge.svg").is_file();
    let sarif = cpd_in(
        &root,
        &[
            "--min-tokens",
            "20",
            "--history",
            "HEAD~1..HEAD",
            "-r",
            "sarif",
            "-o",
            out,
            "src",
        ],
    );
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&badge.stderr);
    assert!(badge.status.success() && badge_written, "{stderr}");
    assert!(!stderr.contains("--history"), "left out quietly: {stderr}");
    let stderr = String::from_utf8_lossy(&sarif.stderr);
    assert!(sarif.status.success(), "{stderr}");
    assert!(
        stderr.contains("Warning: --history is ignored: no reporter of this run shows it"),
        "{stderr}"
    );
}

#[test]
fn a_series_goes_without_what_its_health_cannot_read() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out = root.join("report");
    let run = |config: serde_json::Value| {
        std::fs::write(root.join(".jscpd.json"), config.to_string()).unwrap();
        let output = cpd_in(
            &root,
            &[
                "--min-tokens",
                "20",
                "--history",
                "HEAD~1..HEAD",
                "-r",
                "json",
                "-o",
                out.to_str().unwrap(),
                "src",
            ],
        );
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{config}: {stderr}");
        let report = read_json(&out.join("jscpd-report.json"));
        (report["history"]["points"][0].clone(), stderr)
    };
    // The metrics of other tools are left out of a series: their file,
    // which only a coverage job writes, is not even read.
    let (head, stderr) = run(serde_json::json!({ "healthInput": "coverage/health.json" }));
    assert!(head["health"]["score"].is_number(), "{head}");
    assert!(!stderr.contains("coverage"), "{stderr}");
    // A wrong option costs the series its health, not the clone report.
    let (head, stderr) = run(serde_json::json!({ "health": { "duplication": { "weight": -1 } } }));
    assert!(head["health"].is_null(), "{head}");
    assert!(
        stderr.contains("Warning: health: ") && stderr.contains("without health scores"),
        "{stderr}"
    );
    // A wrong dead-code option costs it its dead code.
    let (head, stderr) = run(serde_json::json!({ "deadCodeCategories": ["bogus"] }));
    std::fs::remove_dir_all(&root).ok();
    assert!(head["health"]["score"].is_number(), "{head}");
    assert!(
        !dimension_ids(&head).iter().any(|id| id == "dead-code"),
        "{head}"
    );
    assert!(
        stderr.contains("Warning: --dead-code-categories") && !stderr.contains("Error:"),
        "{stderr}"
    );
}

#[test]
fn a_series_follows_the_first_parent_of_a_merge() {
    let Some(_) = maybe_bin() else { return };
    let root = baseline_tmp_dir("history-merge");
    std::fs::create_dir_all(root.join("src")).unwrap();
    assert!(
        git_in(&root, &["init", "-q", "-b", "main"])
            .status
            .success()
    );
    std::fs::write(root.join("src/a.js"), dup_function("total")).unwrap();
    commit_at(&root, "main one", "2026-08-01T10:00:00", None);
    assert!(
        git_in(&root, &["checkout", "-q", "-b", "feature"])
            .status
            .success()
    );
    std::fs::write(root.join("src/b.js"), dup_function("total")).unwrap();
    commit_at(&root, "copy on a branch", "2026-08-02T10:00:00", None);
    assert!(git_in(&root, &["checkout", "-q", "main"]).status.success());
    std::fs::write(root.join("src/c.js"), "export const c = 1;\n").unwrap();
    commit_at(&root, "main two", "2026-08-03T10:00:00", None);
    commit_at(
        &root,
        "merge the branch",
        "2026-08-04T10:00:00",
        Some("feature"),
    );
    let out = root.join("report");
    let output = cpd_in(
        &root,
        &[
            "--min-tokens",
            "20",
            "--history",
            "-r",
            "json",
            "-o",
            out.to_str().unwrap(),
            "src",
        ],
    );
    let report = read_json(&out.join("jscpd-report.json"));
    std::fs::remove_dir_all(&root).ok();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        commit_dates(&report),
        ["2026-08-01", "2026-08-03", "2026-08-04"],
        "the branch's commit counts as its merge"
    );
}

#[test]
fn a_range_that_is_also_a_path_is_walked_with_a_warning() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    assert!(git_in(&root, &["branch", "src"]).status.success());
    let output = cpd_in(
        &root,
        &["--min-tokens", "20", "-r", "ai", "--history", "src"],
    );
    std::fs::remove_dir_all(&root).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("'src' is a git revision and a path")
            && stderr.contains("jscpd src --history"),
        "{stderr}"
    );
}

/// The `history.points` of a JSON report written by a run in `root`.
fn history_points(root: &std::path::Path, args: &[&str]) -> Vec<serde_json::Value> {
    let out = root.join("report");
    let mut all = vec![
        "--min-tokens",
        "20",
        "-r",
        "json",
        "-o",
        out.to_str().unwrap(),
    ];
    all.extend_from_slice(args);
    let output = cpd_in(root, &all);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    read_json(&out.join("jscpd-report.json"))["history"]["points"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn a_commit_is_scanned_as_the_working_tree_wherever_it_is_checked_out() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    // A pattern that takes in every temporary worktree, and nothing of a
    // scan of `src` from the repository.
    let temp = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    let ignore = format!("{}/**", temp.trim_end_matches('/'));
    let points = history_points(
        &root,
        &["--ignore", &ignore, "--history", "HEAD~1..HEAD", "src"],
    );
    std::fs::remove_dir_all(&root).ok();
    let (head, working) = (&points[0], &points[1]);
    assert!(head["sources"].as_u64() > Some(0), "{points:?}");
    assert_eq!(
        head["sources"], working["sources"],
        "HEAD is the working tree"
    );
    assert_eq!(head["health"], working["health"], "dead code too");
}

#[test]
fn a_commit_keeps_the_runs_isolated_folders_and_skipped_files() {
    let Some(_) = maybe_bin() else { return };
    let root = baseline_tmp_dir("history-isolated");
    std::fs::create_dir_all(root.join("packages/a")).unwrap();
    std::fs::create_dir_all(root.join("packages/b")).unwrap();
    assert!(git_in(&root, &["init", "-q"]).status.success());
    std::fs::write(root.join("packages/a/x.js"), dup_function("total")).unwrap();
    std::fs::write(root.join("packages/b/y.js"), dup_function("total")).unwrap();
    commit_at(&root, "two packages", "2026-08-01T10:00:00", None);
    let isolated = history_points(
        &root,
        &[
            "--skip-isolated",
            "packages/a|packages/b",
            "--history",
            "HEAD",
            "packages",
        ],
    );
    let clones: Vec<&serde_json::Value> = isolated.iter().map(|p| &p["clones"]).collect();
    assert_eq!(
        clones,
        [&serde_json::json!(0), &serde_json::json!(0)],
        "{isolated:?}"
    );

    // --changed keeps its baseline file out of the scan, and out of the
    // commits that have it.
    let first = cpd_in(
        &root,
        &[
            "--min-tokens",
            "20",
            "--changed",
            "-r",
            "silent",
            "packages",
        ],
    );
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    std::fs::rename(
        root.join(".jscpd-baseline.json"),
        root.join("packages/.jscpd-baseline.json"),
    )
    .unwrap();
    commit_at(&root, "the baseline", "2026-08-02T10:00:00", None);
    let changed = history_points(
        &root,
        &[
            "--changed",
            "--baseline",
            "packages/.jscpd-baseline.json",
            "--history",
            "HEAD",
            "packages",
        ],
    );
    std::fs::remove_dir_all(&root).ok();
    let sources: Vec<&serde_json::Value> = changed.iter().map(|p| &p["sources"]).collect();
    assert_eq!(
        sources,
        [
            &serde_json::json!(2),
            &serde_json::json!(2),
            &serde_json::json!(2)
        ],
        "{changed:?}"
    );
}

#[test]
fn history_scores_each_point_as_health_scores_the_same_tree() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--history-since",
            "2026-01-01",
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_json(&out_dir.join("jscpd-report.json"));
    let health_dir = root.join("health");
    let badge = run_history_cpd(
        &root,
        &[
            "--health",
            "--reporters",
            "json",
            "--output",
            health_dir.to_str().unwrap(),
        ],
    );
    assert!(badge.status.success());
    let badge = read_json(&health_dir.join("jscpd-health.json"));
    std::fs::remove_dir_all(&root).ok();

    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 5, "{points:?}");
    for point in points {
        assert!(point["health"]["score"].is_number(), "{point}");
        assert_eq!(
            dimension_ids(point),
            ["duplication", "dead-code", "complexity"]
        );
    }
    let last = &points[4]["health"];
    assert_eq!(
        (&last["score"], &last["grade"]),
        (&badge["health"]["score"], &badge["health"]["grade"]),
        "the working tree scores as --health scores it"
    );
    // One copy, two copies, one again: the duplication sub-score follows.
    let duplication: Vec<f64> = points
        .iter()
        .map(|p| p["health"]["dimensions"][0]["score"].as_f64().unwrap())
        .collect();
    assert!(
        duplication[0] > duplication[1] && duplication[1] > duplication[2],
        "{duplication:?}"
    );
    assert!(duplication[3] > duplication[2], "{duplication:?}");
}

#[test]
fn history_console_charts_health_and_gives_its_column_and_trend() {
    let Some(_) = maybe_bin() else { return };
    let stdout = history_stdout(&["--history", "HEAD~3..HEAD"]);
    assert!(stdout.contains("\n  health, 0-100: min "), "{stdout}");
    assert!(
        stdout.contains("DUP%  CHANGE  HEALTH  CHANGE  SUBJECT"),
        "{stdout}"
    );
    assert!(stdout.contains("\nHealth: "), "{stdout}");
    let ai = history_stdout(&["--history", "HEAD~3..HEAD", "--reporters", "ai"]);
    assert!(
        ai.contains("(commit/date/files/clones/dup%, then health)"),
        "{ai}"
    );
    assert!(ai.contains("\nhistory health "), "{ai}");
    assert!(
        ai.lines()
            .any(|line| line.ends_with("3/2/66.7 +16.7 health 70 -2")),
        "each change beside its value: {ai}"
    );
}

#[test]
fn health_with_history_follows_the_badge_with_the_series() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--health",
            "--history",
            "HEAD~1..HEAD",
            "--reporters",
            "console,json,markdown,html",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let badge = stdout.find("Health ").expect("the badge");
    let series = stdout
        .find("History (HEAD~1..HEAD: 1 commit + working tree)")
        .expect("the series");
    assert!(badge < series, "{stdout}");
    let report = read_json(&out_dir.join("jscpd-health.json"));
    let markdown = std::fs::read_to_string(out_dir.join("jscpd-health.md")).unwrap();
    let html = std::fs::read_to_string(out_dir.join("jscpd-health.html")).unwrap();
    std::fs::remove_dir_all(&root).ok();
    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "{report}");
    assert_eq!(points[1]["health"]["score"], report["health"]["score"]);
    assert!(markdown.contains("## History"), "{markdown}");
    assert!(markdown.contains("| Health | Change |"), "{markdown}");
    assert!(html.contains("<h2>History</h2>"), "{html}");
    assert!(html.contains("<svg class=\"bars\""), "{html}");
}

#[test]
fn dashboard_with_history_adds_the_series_to_its_reports() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--dashboard",
            "--history",
            "HEAD~2..HEAD",
            "--reporters",
            "console,json,markdown",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_json(&out_dir.join("jscpd-dashboard.json"));
    let markdown = std::fs::read_to_string(out_dir.join("jscpd-dashboard.md")).unwrap();
    std::fs::remove_dir_all(&root).ok();
    let dead_code = stdout.find("── Dead code").expect("the last section");
    let history = stdout.find("── History").expect("the series");
    assert!(dead_code < history, "{stdout}");
    assert!(
        stdout.contains("HEAD~2..HEAD: 2 commits + working tree"),
        "{stdout}"
    );
    assert!(stdout.contains("health, 0-100"), "{stdout}");
    assert_eq!(report["history"]["points"].as_array().unwrap().len(), 3);
    assert!(markdown.contains("## History"), "{markdown}");
}

#[test]
fn a_series_leaves_the_metrics_of_health_input_out_of_every_point() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let input = root.join("metrics.json");
    std::fs::write(&input, r#"{"metrics": [{"id": "coverage", "score": 10}]}"#).unwrap();
    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--health",
            "--history",
            "HEAD~1..HEAD",
            "--health-input",
            input.to_str().unwrap(),
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_json(&out_dir.join("jscpd-health.json"));
    std::fs::remove_dir_all(&root).ok();
    let badge: Vec<&str> = report["health"]["dimensions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert!(badge.contains(&"coverage"), "{report}");
    let points = report["history"]["points"].as_array().unwrap();
    for point in points {
        assert!(
            !dimension_ids(point).contains(&"coverage".to_string()),
            "{point}"
        );
    }
    let (series, badge) = (
        points[1]["health"]["score"].as_f64().unwrap(),
        report["health"]["score"].as_f64().unwrap(),
    );
    assert!(
        series > badge,
        "a coverage of 10 lowers the badge only: {report}"
    );
}

#[test]
fn the_modes_without_a_series_say_they_ignore_history() {
    let Some(_) = maybe_bin() else { return };
    let dir = config_dir("history-ignored-dead-code", &[("a.js", GREET_DUP)]);
    let (_, stderr) = run_scratch(
        &dir,
        &["--dead-code", "--history", "HEAD", "--reporters", "silent"],
    );
    assert!(
        stderr.contains("Warning: --history is ignored by --dead-code"),
        "{stderr}"
    );
    let dir = config_dir("history-ignored-complexity", &[("a.js", GREET_DUP)]);
    let (_, stderr) = run_scratch(
        &dir,
        &[
            "--complexity",
            "--history-since",
            "2026-01-01",
            "--reporters",
            "silent",
        ],
    );
    assert!(
        stderr.contains("--complexity ignores --history"),
        "--history-since asks for a series too: {stderr}"
    );
}

#[test]
fn a_history_value_that_looks_like_a_git_option_is_refused() {
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let planted = root.join("planted.txt");
    std::fs::write(
        root.join(".jscpd.json"),
        serde_json::json!({ "history": format!("--output={}", planted.display()) }).to_string(),
    )
    .unwrap();
    let output = Command::new(cpd_bin())
        .args(["--min-tokens", "20", "--reporters", "ai", "src"])
        .current_dir(&root)
        .output()
        .expect("failed to run cpd");
    let created = planted.exists();
    std::fs::remove_dir_all(&root).ok();
    assert!(!created, "git log wrote a file named by the config");
    assert_eq!(
        output.status.code(),
        Some(1),
        "a revision range cannot start with '-': {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// With `log.showSignature`, `git log` prints a signature check before each
/// signed commit (#1195). A commit with an SSH signature header gets "No
/// signature" when no allowed-signers file is configured, which takes
/// neither gpg nor ssh-keygen.
#[test]
fn history_reads_signed_commits_whatever_log_show_signature_says() {
    use std::io::Write as _;
    let Some(_) = maybe_bin() else { return };
    let root = setup_history_repo();
    let rev = |rev: &str| {
        let out = git_in(&root, &["rev-parse", rev]);
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let head = rev("HEAD");
    // A SHA-256 repository (`init.defaultObjectFormat`) reads its own header.
    let header = if head.len() == 64 {
        "gpgsig-sha256"
    } else {
        "gpgsig"
    };
    let object = format!(
        "tree {}\nparent {head}\n\
         author cpd-test <cpd-test@example.com> 1787997600 +0000\n\
         committer cpd-test <cpd-test@example.com> 1787997600 +0000\n\
         {header} -----BEGIN SSH SIGNATURE-----\n AAAA\n -----END SSH SIGNATURE-----\n\
         \n\
         signed\n",
        rev("HEAD^{tree}")
    );
    let mut hash_object = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["hash-object", "-t", "commit", "-w", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("failed to run git");
    hash_object
        .stdin
        .take()
        .unwrap()
        .write_all(object.as_bytes())
        .unwrap();
    let signed = hash_object.wait_with_output().unwrap();
    assert!(signed.status.success());
    let signed = String::from_utf8_lossy(&signed.stdout).trim().to_string();
    assert!(
        git_in(&root, &["update-ref", "HEAD", &signed])
            .status
            .success()
    );
    assert!(
        git_in(&root, &["config", "log.showSignature", "true"])
            .status
            .success()
    );
    let log = git_in(&root, &["log", "-1", "--format=%H"]);
    assert!(
        String::from_utf8_lossy(&log.stdout).lines().count() > 1,
        "git log must print a signature check before the commit"
    );

    let out_dir = root.join("report");
    let output = run_history_cpd(
        &root,
        &[
            "--history",
            "HEAD~2..HEAD",
            "--reporters",
            "json",
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report = output
        .status
        .success()
        .then(|| read_json(&out_dir.join("jscpd-report.json")));
    std::fs::remove_dir_all(&root).ok();
    let report = report.unwrap_or_else(|| panic!("stderr: {stderr}"));
    let points = report["history"]["points"].as_array().unwrap();
    let commits: Vec<(&str, &str)> = points
        .iter()
        .map(|p| {
            (
                p["commit"].as_str().unwrap(),
                p["subject"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(commits.len(), 3, "2 commits + working tree: {points:?}");
    assert_eq!(commits[1], (signed.as_str(), "signed"));
}

// --- --follow-symlinks (issue #1059) -------------------------------------

/// One source and no clone: the symlinked copy was not read. Removes the
/// layout afterwards.
#[cfg(unix)]
fn assert_only_the_real_file_was_scanned(report: &serde_json::Value, root: &std::path::Path) {
    assert_eq!(report["statistics"]["total"]["sources"], 1, "{report}");
    assert_eq!(report["statistics"]["total"]["clones"], 0, "{report}");
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

/// The layout from issue #1059 under a scratch dir; returns the scan root.
#[cfg(unix)]
fn symlink_layout(name: &str) -> PathBuf {
    let dir = scratch_dir(name);
    std::fs::create_dir_all(dir.join("root/candidate")).unwrap();
    std::fs::create_dir_all(dir.join("outside/S1")).unwrap();
    std::fs::write(dir.join("root/candidate/app.js"), GREET_DUP).unwrap();
    std::fs::write(dir.join("outside/S1/app.js"), GREET_DUP).unwrap();
    std::os::unix::fs::symlink("../outside", dir.join("root/corpus")).unwrap();
    std::os::unix::fs::symlink("candidate/app.js", dir.join("root/linked.js")).unwrap();
    dir.join("root")
}

#[cfg(unix)]
fn clone_names(report: &serde_json::Value) -> Vec<String> {
    let mut names: Vec<String> = report["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|d| {
            [
                d["firstFile"]["name"].as_str().unwrap().to_string(),
                d["secondFile"]["name"].as_str().unwrap().to_string(),
            ]
        })
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn follow_symlinks_reports_walked_paths_and_counts_each_file_once() {
    let Some(_) = maybe_bin() else { return };
    let root = symlink_layout("symlinks-report");
    let out = root.join(".r");
    let (report, _) = scan_json(&root, &out, &["--min-tokens", "20", "--follow-symlinks"]);
    assert_eq!(report["statistics"]["total"]["sources"], 2, "{report}");
    assert_eq!(report["statistics"]["total"]["lines"], 14, "{report}");
    assert_eq!(
        clone_names(&report),
        ["candidate/app.js", "corpus/S1/app.js"]
    );

    let (report, _) = scan_json(
        &root,
        &out,
        &["--min-tokens", "20", "--follow-symlinks", "--absolute"],
    );
    let canonical_root = std::fs::canonicalize(&root).unwrap();
    for name in clone_names(&report) {
        assert!(
            std::path::Path::new(&name).starts_with(&canonical_root) && !name.contains("outside"),
            "absolute paths stay under the scan root: {name}"
        );
    }
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

#[cfg(unix)]
#[test]
fn follow_symlinks_ignore_sees_the_reported_path() {
    let Some(_) = maybe_bin() else { return };
    let root = symlink_layout("symlinks-ignore");
    let out = root.join(".r");
    let (report, _) = scan_json(
        &root,
        &out,
        &[
            "--min-tokens",
            "20",
            "--follow-symlinks",
            "--ignore",
            "corpus/**",
        ],
    );
    assert_only_the_real_file_was_scanned(&report, &root);
}

#[cfg(unix)]
#[test]
fn symlinks_are_skipped_without_the_flag() {
    let Some(_) = maybe_bin() else { return };
    let root = symlink_layout("symlinks-default");
    let out = root.join(".r");
    let (report, _) = scan_json(&root, &out, &["--min-tokens", "20"]);
    assert_only_the_real_file_was_scanned(&report, &root);
}

// `--min-duplicated-lines` was documented until 5.3.2 but no code ever read
// it. Scripts that pass it must keep working, and must be told it does nothing.
#[test]
fn min_duplicated_lines_is_accepted_and_warns_that_it_does_nothing() {
    let dir = config_dir(
        "min-duplicated-lines",
        &[("a.js", common::INVOICE_JS), ("b.js", common::INVOICE_JS)],
    );
    let (code, stderr) = run_scratch(&dir, &["--min-duplicated-lines", "50", "--silent"]);
    assert_eq!(code, Some(0), "the flag must not fail the run: {stderr}");
    assert!(
        stderr.contains("--min-duplicated-lines has never had an effect"),
        "expected the deprecation warning, got: {stderr}"
    );
}

#[test]
fn min_duplicated_lines_is_hidden_from_help() {
    let output = run_cpd(["--help"]).expect("cpd binary must exist");
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(
        !help.contains("min-duplicated-lines"),
        "a flag that does nothing should not be offered in --help"
    );
}

#[test]
fn max_lines_help_says_it_skips_files() {
    let output = run_cpd(["--help"]).expect("cpd binary must exist");
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(
        help.contains("Skip files with more than MAX_LINES lines"),
        "--max-lines drops whole files, --help should say so, got: {help}"
    );
}

#[test]
fn files_over_max_size_and_max_lines_are_named_in_a_warning() {
    let long = format!("{GREET_DUP}{}", "let x = 1;\n".repeat(30));
    let mut files = vec![
        ("a.js", GREET_DUP),
        ("b.js", GREET_DUP),
        ("long.js", long.as_str()),
    ];
    let big: Vec<(String, String)> = (0..7)
        .map(|i| (format!("big{i}.js"), "let y = 2;\n".repeat(200)))
        .collect();
    files.extend(
        big.iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    );
    let dir = config_dir("skipped-warning", &files);
    let output = run_cpd([
        dir.to_str().unwrap(),
        "--max-size",
        "1kb",
        "--max-lines",
        "20",
        "--reporters",
        "silent",
    ])
    .expect("cpd binary must exist");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(
            "Warning: jscpd skipped 7 files larger than --max-size 1kb: big0.js, big1.js, big2.js, big3.js, big4.js and 2 more"
        ),
        "{stderr}"
    );
    assert!(
        stderr
            .contains("Warning: jscpd skipped 1 file with more than --max-lines 20 lines: long.js"),
        "{stderr}"
    );
}

#[test]
fn a_scan_within_the_limits_has_no_skipped_warning() {
    let dir = config_dir(
        "no-skipped-warning",
        &[("a.js", GREET_DUP), ("b.js", GREET_DUP)],
    );
    let output =
        run_cpd([dir.to_str().unwrap(), "--reporters", "silent"]).expect("cpd binary must exist");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("skipped"), "{stderr}");
}

#[test]
fn an_invalid_mode_warns_and_the_scan_runs_in_mild_mode() {
    let dir = config_dir("mode-invalid", &[("a.js", GREET_DUP), ("b.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--mode",
            "fast",
            "--min-tokens",
            "10",
            "--reporters",
            "silent",
        ],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("invalid mode 'fast'") && stderr.contains("defaulting to mild"),
        "{stderr}"
    );
}

#[test]
fn an_unknown_reporter_is_named_and_the_others_still_run() {
    let dir = config_dir(
        "reporter-unknown",
        &[("a.js", GREET_DUP), ("b.js", GREET_DUP)],
    );
    let out = dir.join("out");
    let output = run_cpd([
        dir.to_str().unwrap(),
        "--min-tokens",
        "10",
        "--reporters",
        ",nope,json",
        "--output",
        out.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    let report = read_json(&out.join("jscpd-report.json"));
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("unknown reporter 'nope'"), "{stderr}");
    assert!(
        stderr.contains("unknown reporter ''"),
        "an empty name too: {stderr}"
    );
    assert_eq!(report["duplicates"].as_array().unwrap().len(), 1);
}

#[test]
fn semantic_models_lists_the_models_and_exits() {
    let output = run_cpd(["--semantic-models"]).expect("cpd binary must exist");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("CodeRankEmbed"), "{stdout}");
    assert!(stdout.contains("jina-embeddings-v2-base-code"), "{stdout}");
}

#[test]
fn an_unknown_cross_format_warns() {
    let dir = config_dir("cross-unknown", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--cross-formats",
            "javascript,nosuchformat",
            "--reporters",
            "silent",
        ],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("--cross-formats: unknown format 'nosuchformat'"),
        "{stderr}"
    );
}

#[test]
fn a_config_baseline_and_a_baseline_ref_flag_conflict() {
    let dir = config_dir(
        "baseline-config-and-ref",
        &[
            (".jscpd.json", r#"{"baseline": "b.json"}"#),
            ("a.js", GREET_DUP),
        ],
    );
    let output = Command::new(cpd_bin())
        .args(["--baseline-from-ref", "HEAD", "--reporters", "silent", "."])
        .current_dir(&dir)
        .output()
        .expect("failed to run cpd");
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("use either --baseline or --baseline-from-ref, not both"),
        "{stderr}"
    );
}

/// `--complexity` names each option it cannot act on, and reports that an
/// empty scan analyzed nothing even without `--fail-on-empty`.
#[test]
fn complexity_names_every_option_it_ignores() {
    let dir = config_dir("complexity-ignored", &[("a.js", GREET_DUP)]);
    let (code, stderr) = run_scratch(
        &dir,
        &[
            "--complexity",
            "--baseline",
            "b.json",
            "--history",
            "HEAD",
            "--kind",
            "exact",
            "-r",
            "console,xml",
            "--format",
            "java",
        ],
    );
    assert_eq!(code, Some(0), "an empty scan alone is no failure: {stderr}");
    for warning in [
        "--complexity ignores the baseline family",
        "--complexity ignores --history",
        "--complexity ignores --kind",
        "reporter 'xml' is not available with --complexity",
        "Warning: jscpd analyzed no files",
    ] {
        assert!(stderr.contains(warning), "missing {warning:?}: {stderr}");
    }
}

#[test]
fn complexity_report_write_failure_exits_one() {
    let dir = config_dir(
        "complexity-write-fail",
        &[("a.js", GREET_DUP), ("blocker", "")],
    );
    let out = dir.join("blocker/out");
    let (code, stderr) = run_scratch(
        &dir,
        &["--complexity", "-r", "json", "-o", out.to_str().unwrap()],
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("Reporter 'json' error:"), "{stderr}");
}

/// `--absolute` with a relative scan path: clone fragments and the summary
/// rows name the same absolute files, so the two can be matched up.
#[test]
#[cfg_attr(
    windows,
    ignore = "known bug: on Windows the summary keys a file by its '/' path while the clone keeps the verbatim \\\\?\\ id with backslashes, so under --absolute no clone matches its summary row"
)]
fn absolute_paths_reach_the_clones_and_the_summary_alike() {
    let dir = config_dir(
        "absolute-summary",
        &[("src/a.js", GREET_DUP), ("src/b.js", GREET_DUP)],
    );
    run_ok_in(
        &dir,
        &[
            "src",
            "--absolute",
            "--summary",
            "--min-tokens",
            "10",
            "-r",
            "json",
            "-o",
            "out",
        ],
    );
    let report = read_json(&dir.join("out/jscpd-report.json"));
    let src = std::fs::canonicalize(dir.join("src")).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let a = src.join("a.js").to_string_lossy().replace('\\', "/");
    let first = report["duplicates"][0]["firstFile"]["name"]
        .as_str()
        .unwrap();
    assert_eq!(first.replace('\\', "/"), a, "{report}");
    let rows: Vec<&str> = report["summary"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert!(rows.contains(&a.as_str()), "{rows:?}");
    let row = report["summary"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == a.as_str())
        .unwrap();
    assert_eq!(row["duplicatedLines"], 7, "matched to its clone: {row}");
}

// ---------------------------------------------------------------------------
// --report-name (#1015)
// ---------------------------------------------------------------------------

/// The files a scan of the clone fixture writes into a fresh folder with
/// `args`, sorted.
fn report_files(suffix: &str, args: &[&str]) -> (Output, Vec<String>) {
    let out = baseline_tmp_dir(suffix);
    let mut all = vec!["--min-tokens", "20", "--output", out.to_str().unwrap()];
    all.extend_from_slice(args);
    let scan = setup_baseline_scan(&format!("{suffix}-scan")).0;
    all.push(scan.to_str().unwrap());
    let output = run_cpd(all).expect("cpd binary must exist");
    let mut files: Vec<String> = std::fs::read_dir(&out)
        .map(|dir| {
            dir.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    (output, files)
}

#[test]
fn report_name_names_the_report_files() {
    let (output, files) = report_files(
        "report-name",
        &[
            "--reporters",
            "json,sarif,badge",
            "--report-name",
            "megalinter-jscpd",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        files,
        [
            "jscpd-badge.svg",
            "jscpd-lines-badge.svg",
            "megalinter-jscpd.json",
            "megalinter-jscpd.sarif"
        ]
    );
}

#[test]
fn report_name_comes_from_the_config_file() {
    let dir = baseline_tmp_dir("report-name-config");
    let config = dir.join(".jscpd.json");
    std::fs::write(&config, r#"{"reportName": "from-config"}"#).unwrap();
    let (output, files) = report_files(
        "report-name-config-run",
        &["--reporters", "json", "--config", config.to_str().unwrap()],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(files, ["from-config.json"]);
}

#[test]
fn a_report_name_with_a_folder_is_refused() {
    let (output, files) = report_files(
        "report-name-path",
        &["--reporters", "json", "--report-name", "../escape"],
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--report-name: '../escape' is a path"),
        "{stderr}"
    );
    assert!(files.is_empty(), "{files:?}");
}

#[test]
fn the_dashboard_says_it_ignores_the_report_name() {
    let scan = setup_baseline_scan("report-name-dashboard").0;
    let output = run_cpd([
        "--dashboard",
        "--report-name",
        "x",
        "--reporters",
        "silent",
        scan.to_str().unwrap(),
    ])
    .expect("cpd binary must exist");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "Warning: --report-name is ignored by --dashboard, which writes jscpd-dashboard.*"
        ),
        "{stderr}"
    );
}

/// Issue #1302: `--similarity` must produce the exact same clone pairs across
/// repeated runs and worker counts so `--baseline` never reports spurious new
/// clones on an unchanged tree.
#[test]
fn similarity_and_baseline_stay_deterministic_across_runs_and_workers() {
    if maybe_bin().is_none() {
        return;
    }
    let root = std::env::temp_dir().join(format!("cpd-1302-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();

    let same_a = ["_a1 a1 T1", "_a2 a2 T2", "_a3 a3 T3", "_c c C", "_a4 a4 T4"];
    let same_b = [
        "_b1 b1 U1",
        "_b2 b2 U2",
        "_b3 b3 U3",
        "_b4 b4 U4",
        "_b5 b5 U5",
    ];
    let constructors: Vec<[&str; 5]> = vec![
        ["_p1 p1 P1", "_p2 p2 P2", "_c c C", "_p3 p3 P3", "_p4 p4 P4"],
        same_a,
        same_a,
        [
            "_d1 d1 D1",
            "_d2 d2 D2",
            "_d3 d3 D3",
            "_d4 d4 D4",
            "_d5 d5 D5",
        ],
        [
            "_d1 d1 D1",
            "_e2 e2 E2",
            "_e3 e3 E3",
            "_d4 d4 D4",
            "_e5 e5 E5",
        ],
        same_b,
        same_b,
        same_b,
        same_b,
        ["_p1 p1 Q1", "_q2 q2 Q2", "_q3 q3 Q3", "_c c C", "_a4 a4 T4"],
    ];
    for (index, rows) in constructors.iter().enumerate() {
        let fields: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.split_whitespace().collect())
            .collect();
        let params = fields
            .iter()
            .map(|f| format!("{}: {}", f[1], f[2]))
            .collect::<Vec<_>>()
            .join(", ");
        let body = fields
            .iter()
            .map(|f| format!("        self.{} = {}\n", f[0], f[1]))
            .collect::<String>();
        std::fs::write(
            src.join(format!("service_{index}.py")),
            format!("class Service{index}:\n    def __init__(self, *, {params}) -> None:\n{body}"),
        )
        .unwrap();
    }

    let baseline_path = root.join(".jscpd-baseline.json");
    let report_dir = root.join("report");
    let config_path = root.join(".jscpd.json");
    std::fs::write(
        &config_path,
        serde_json::json!({
            "format": ["python"],
            "similarity": 1,
            "minNodes": 50,
            "kind": ["ast"],
            "reporters": ["json", "silent"],
            "output": report_dir,
            "baseline": baseline_path,
            "failOnNewClones": 0
        })
        .to_string(),
    )
    .unwrap();

    let run_once = |extra: &[&str]| -> (Output, serde_json::Value) {
        let report_file = report_dir.join("jscpd-report.json");
        let _ = std::fs::remove_file(&report_file);
        let mut cmd = Command::new(maybe_bin().unwrap());
        cmd.current_dir(&root)
            .arg("--config")
            .arg(&config_path)
            .args(extra)
            .arg(&src);
        let out = cmd.output().expect("failed to run cpd");
        let json = serde_json::from_str(&std::fs::read_to_string(&report_file).unwrap()).unwrap();
        (out, json)
    };

    let pair_signatures = |json: &serde_json::Value| -> Vec<serde_json::Value> {
        json["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "format": d["format"],
                    "kind": d["kind"],
                    "method": d["method"],
                    "similarity": d["similarity"],
                    "first": {
                        "name": d["firstFile"]["name"],
                        "startLoc": d["firstFile"]["startLoc"],
                        "endLoc": d["firstFile"]["endLoc"],
                        "nodes": d["firstFile"]["nodes"],
                    },
                    "second": {
                        "name": d["secondFile"]["name"],
                        "startLoc": d["secondFile"]["startLoc"],
                        "endLoc": d["secondFile"]["endLoc"],
                        "nodes": d["secondFile"]["nodes"],
                    },
                })
            })
            .collect()
    };

    let (init_out, init_json) = run_once(&["--workers", "1", "--update-baseline"]);
    assert!(
        init_out.status.success(),
        "initial --update-baseline failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert_eq!(init_json["duplicates"].as_array().unwrap().len(), 5);
    let expected_baseline = std::fs::read_to_string(&baseline_path).unwrap();

    let (first_check_out, first_check_json) = run_once(&["--workers", "1"]);
    assert!(
        first_check_out.status.success(),
        "initial baseline check failed: {}",
        String::from_utf8_lossy(&first_check_out.stderr)
    );
    assert_eq!(
        pair_signatures(&init_json),
        pair_signatures(&first_check_json),
        "similarity partners changed between baseline creation and first baseline check"
    );
    let expected_dups = first_check_json["duplicates"].clone();
    assert_eq!(expected_dups.as_array().unwrap().len(), 5);
    assert_eq!(first_check_json["statistics"]["total"]["newClones"], 0);

    for (workers, runs) in [("1", 15), ("4", 5)] {
        for run_idx in 0..runs {
            let (out, json) = run_once(&["--workers", workers]);
            assert!(
                out.status.success(),
                "workers={workers} run={run_idx} failed baseline gate: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                json["duplicates"], expected_dups,
                "workers={workers} run={run_idx} duplicates drifted"
            );
            assert_eq!(
                json["statistics"]["total"]["newClones"], 0,
                "workers={workers} run={run_idx} reported new clones"
            );
        }
    }
    assert_eq!(
        std::fs::read_to_string(&baseline_path).unwrap(),
        expected_baseline
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// A scanned repository can commit links where the reports go; no reporter
/// writes through them (GHSA-x7fq-hvcv-7m6q).
#[cfg(unix)]
#[test]
fn no_report_is_written_through_a_link() {
    let root = std::env::temp_dir().join(format!("cpd-report-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let report = root.join("report");
    std::fs::create_dir_all(&report).unwrap();
    std::fs::write(root.join("a.js"), "const a = 1;\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(cpd_bin())
            .args(args)
            .current_dir(&root)
            .output()
            .expect("failed to run cpd")
    };
    let runs: [&[&str]; 3] = [
        &[
            ".",
            "-r",
            "json,csv,xml,html,markdown,sarif,badge,edn,codeclimate,openmetrics",
        ],
        &[".", "--dead-code", "-r", "json,csv,xml,html,markdown,sarif"],
        &[".", "--dashboard", "-r", "json,html,markdown"],
    ];
    // The first pass shows which files the reports are; each of them is then
    // a link to the same target.
    let run_all = || {
        for args in runs {
            let out = run(args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{args:?}: {stderr}");
        }
    };
    run_all();
    let files: Vec<PathBuf> = std::fs::read_dir(&report)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(files.len() >= 15, "{files:?}");
    let target = root.join("target");
    std::fs::write(&target, "mine").unwrap();
    for file in &files {
        std::fs::remove_file(file).unwrap();
        std::os::unix::fs::symlink(&target, file).unwrap();
    }
    run_all();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
    for file in &files {
        let meta = std::fs::symlink_metadata(file).unwrap();
        assert!(meta.is_file(), "{} is still a link", file.display());
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The config file comes with the scanned repository, the flag does not.
#[test]
fn only_the_flag_can_send_reports_into_a_git_folder() {
    let root = std::env::temp_dir().join(format!("cpd-report-in-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join("a.js"), "const a = 1;\n").unwrap();
    std::fs::write(
        root.join(".jscpd.json"),
        r#"{"reporters": ["json"], "output": ".git/x"}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(cpd_bin())
            .args(args)
            .current_dir(&root)
            .output()
            .expect("failed to run cpd")
    };
    // From inside `.git`, a folder that doesn't exist yet has no `.git` in
    // its own path.
    std::fs::write(
        root.join(".git/.jscpd.json"),
        r#"{"reporters": ["json"], "output": "report"}"#,
    )
    .unwrap();
    let inside = Command::new(cpd_bin())
        .arg("../a.js")
        .current_dir(root.join(".git"))
        .output()
        .expect("failed to run cpd");
    assert!(!inside.status.success());
    assert!(!root.join(".git/report").exists());

    let refused = run(&["."]);
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("inside a .git folder"), "{stderr}");
    assert!(!root.join(".git/x").exists());
    assert!(run(&[".", "--output", ".git/x"]).status.success());
    assert!(root.join(".git/x/jscpd-report.json").is_file());

    // --changed writes the baseline file without another flag.
    let config = r#"{"reporters": ["silent"], "baseline": ".git/config"}"#;
    std::fs::write(root.join(".jscpd.json"), config).unwrap();
    std::fs::write(root.join(".git/config"), "mine").unwrap();
    let refused = run(&[".", "--changed"]);
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("baseline: "), "{stderr}");
    assert_eq!(refused.status.code(), Some(1), "{stderr}");
    let kept = std::fs::read_to_string(root.join(".git/config")).unwrap();
    assert_eq!(kept, "mine");
    // The file is replaced where it stands, so a link to a harmless one from
    // inside `.git` doesn't make it harmless.
    #[cfg(unix)]
    {
        std::fs::rename(root.join(".git/config"), root.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink("../elsewhere", root.join(".git/config")).unwrap();
        std::os::unix::fs::symlink(".git", root.join("alias")).unwrap();
        std::fs::write(root.join(".jscpd.json"), config.replace(".git", "alias")).unwrap();
        let refused = run(&[".", "--changed"]);
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(stderr.contains("baseline: "), "{stderr}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
