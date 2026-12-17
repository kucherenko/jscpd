use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CODE: &str = "const value = buildWidget('example', 25);\nprocessWidget(value, 'complete');\n";
const START: &str = "// jscpd:ignore-start Generated example\n";
const END: &str = "// jscpd:ignore-end\n";

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("jscpd-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn scan(dir: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_jscpd"))
        .current_dir(dir)
        .args([
            ".",
            "--min-tokens",
            "8",
            "--min-lines",
            "1",
            "--reporters",
            "silent",
        ])
        .args(options)
        .output()
        .unwrap()
}

#[test]
fn reason_is_opt_in_and_checked_from_config() {
    let dir = fixture("require-ignore-reason");
    fs::write(
        dir.join("a.js"),
        format!("/* jscpd:ignore-start */\n{CODE}{END}"),
    )
    .unwrap();
    assert!(scan(&dir, &[]).status.success());
    fs::write(dir.join(".jscpd.json"), r#"{"requireIgnoreReason":true}"#).unwrap();
    let result = scan(&dir, &[]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("requires a reason"));
}

#[test]
fn audit_counts_both_marked_copies_as_used() {
    let dir = fixture("audit-ignores");
    let a = dir.join("a.js");
    let b = dir.join("b.js");
    fs::write(&a, format!("{START}{CODE}{END}")).unwrap();
    fs::write(&b, CODE).unwrap();
    let result = scan(
        &dir,
        &["--fail-on-unused-ignores", "--require-ignore-reason"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::write(&b, format!("{START}{CODE}{END}")).unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    fs::write(
        &b,
        format!("{START}{CODE}{END}{START}throw new Error('unique');\n{END}"),
    )
    .unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(
        stderr.matches("unused jscpd:ignore region").count(),
        1,
        "{stderr}"
    );
    assert!(stderr.contains("b.js:5:"), "{stderr}");
}

#[test]
fn audit_removes_generic_marker_comments_from_the_token_stream() {
    let dir = fixture("audit-python-comments");
    fs::write(dir.join("a.py"), "alpha = 1\n# jscpd:ignore-start Generated\nbeta = 2\ngamma = 3\n# jscpd:ignore-end\ndelta = 4\n").unwrap();
    fs::write(
        dir.join("b.py"),
        "alpha = 1\nbeta = 2\ngamma = 3\ndelta = 4\n",
    )
    .unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn audit_does_not_call_a_region_unused_if_its_peer_cannot_be_restored() {
    let dir = fixture("audit-unverified-peer");
    fs::write(dir.join("a.js"), format!("{START}{CODE}{END}")).unwrap();
    fs::write(
        dir.join("b.js"),
        format!("/* jscpd:ignore-start Generated */ {CODE}/* jscpd:ignore-end */"),
    )
    .unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert!(
        stderr.contains("unable to verify jscpd:ignore region"),
        "{stderr}"
    );
    assert!(!stderr.contains("unused jscpd:ignore region"), "{stderr}");
}

#[test]
fn an_unverified_ignore_only_blocks_compatible_pools() {
    let dir = fixture("audit-separate-pools");
    fs::write(
        dir.join("a.py"),
        "# jscpd:ignore-start Generated\na = 1\nb = 2\nc = 3\nd = 4\n# jscpd:ignore-end\n",
    )
    .unwrap();
    fs::write(
        dir.join("b.js"),
        format!("/* jscpd:ignore-start Generated */ {CODE}/* jscpd:ignore-end */"),
    )
    .unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "{stderr}");
    assert!(
        stderr.contains("a.py:1: unused jscpd:ignore region"),
        "{stderr}"
    );
}

#[test]
fn an_inert_js_opening_marker_does_not_require_a_reason() {
    let dir = fixture("inert-js-ignore");
    fs::write(
        dir.join("a.js"),
        format!("const diagnostic = \"jscpd:ignore-start\";\n{CODE}"),
    )
    .unwrap();
    let result = scan(&dir, &["--require-ignore-reason"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn expectations_keep_unlisted_pairs_and_distinguish_stale_paths() {
    let dir = fixture("scoped-expectations");
    let marked = dir.join("b.js");
    fs::write(dir.join("a,legacy.js"), CODE).unwrap();
    fs::write(dir.join("c.js"), CODE).unwrap();
    fs::write(dir.join("changed.js"), "throw new Error('different');\n").unwrap();
    fs::write(
        &marked,
        format!("// jscpd:expect-start [\"./a,legacy.js\", changed.js, ./missing.js] Generated from a schema\n{CODE}// jscpd:expect-end\n"),
    ).unwrap();
    let result = scan(
        &dir,
        &[
            "--audit-expects",
            "--require-expect-reason",
            "--reporters",
            "json",
        ],
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert!(
        stderr.contains("no matching exact clone in") && stderr.contains("changed.js"),
        "{stderr}"
    );
    assert!(
        stderr.contains("unverified expected path") && stderr.contains("missing.js"),
        "{stderr}"
    );
    assert!(!stderr.contains("legacy.js"), "{stderr}");
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("report/jscpd-report.json")).unwrap()).unwrap();
    let pairs: Vec<_> = report["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|clone| {
            let first = clone["firstFile"]["name"].as_str().unwrap();
            let second = clone["secondFile"]["name"].as_str().unwrap();
            let mut pair = [first, second];
            pair.sort_unstable();
            pair
        })
        .collect();
    assert!(pairs.contains(&["b.js", "c.js"]), "{pairs:?}");
    let one_sided = report["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|clone| {
            clone["firstFile"]["name"] == "a,legacy.js" && clone["secondFile"]["name"] == "b.js"
        })
        .unwrap();
    assert_eq!(one_sided["secondFile"]["expected"], true);
}

#[test]
fn expectations_validate_paths_and_reasons_independently() {
    let dir = fixture("require-expect-reason");
    let file = dir.join("a.js");
    fs::write(
        &file,
        format!("// jscpd:expect-start [./b.js]\n{CODE}// jscpd:expect-end\n"),
    )
    .unwrap();
    assert!(scan(&dir, &["--require-ignore-reason"]).status.success());
    let result = scan(&dir, &["--require-expect-reason"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("expect-start requires a reason"));
    fs::write(
        &file,
        format!("// jscpd:expect-start [./b.js,]\n{CODE}// jscpd:expect-end\n"),
    )
    .unwrap();
    assert!(!scan(&dir, &[]).status.success());
}

#[test]
fn expectations_ignore_directive_like_text_in_literals() {
    let dir = fixture("expect-literal");
    fs::write(
        dir.join("a.js"),
        "const text = `\n// jscpd:expect-start [broken\n// jscpd:expect-end\n`;\n",
    )
    .unwrap();
    let result = scan(&dir, &["--require-expect-reason"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn reciprocal_generic_expectations_do_not_match_the_marker_comments() {
    let dir = fixture("reciprocal-expectations");
    let body = "alpha = 1\nbeta = 2\ngamma = 3\ndelta = 4\n";
    for (file, peer) in [("a.py", "b.py"), ("b.py", "a.py")] {
        fs::write(
            dir.join(file),
            format!("# jscpd:expect-start [./{peer}] Generated\n{body}# jscpd:expect-end\n"),
        )
        .unwrap();
    }
    let result = scan(&dir, &["--audit-expects", "--exit-code", "1"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!String::from_utf8_lossy(&result.stderr).contains("no matching"));
}

#[test]
fn one_sided_expectation_reports_only_the_unmarked_location() {
    let dir = fixture("one-sided-expectation");
    fs::write(
        dir.join("a.js"),
        format!("// jscpd:expect-start [./b.js] Generated\n{CODE}// jscpd:expect-end\n"),
    )
    .unwrap();
    fs::write(dir.join("b.js"), CODE).unwrap();
    let result = scan(
        &dir,
        &["--reporters", "json,sarif,codeclimate", "--exit-code", "1"],
    );
    assert_eq!(result.status.code(), Some(1));
    let report = |name| -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join("report").join(name)).unwrap()).unwrap()
    };
    let json = report("jscpd-report.json");
    let matches = json["duplicates"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0]["firstFile"]["name"], "b.js");
    assert_eq!(matches[0]["secondFile"]["name"], "a.js");
    assert_eq!(matches[0]["secondFile"]["expected"], true);
    let sarif = report("jscpd-report.sarif");
    let findings = sarif["runs"][0]["results"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "b.js"
    );
    assert_eq!(
        findings[0]["relatedLocations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "a.js"
    );
    let code_quality = report("gl-code-quality-report.json");
    let findings = code_quality.as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["location"]["path"], "b.js");
}

#[test]
fn nesting_an_ignore_and_an_expectation_is_an_error_in_either_order() {
    let dir = fixture("overlapping-ignore-and-expect");
    let file = dir.join("a.js");
    let expect_start = "// jscpd:expect-start [./b.js] Generated\n";
    let expect_end = "// jscpd:expect-end\n";
    for source in [
        format!("{START}{expect_start}{CODE}{expect_end}{END}"),
        format!("{expect_start}{START}{CODE}{END}{expect_end}"),
    ] {
        fs::write(&file, source).unwrap();
        let result = scan(&dir, &[]);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{stderr}");
        assert!(
            stderr.contains("expect and jscpd:ignore regions must not overlap"),
            "{stderr}"
        );
    }
    fs::write(
        &file,
        format!("{START}{CODE}{END}{expect_start}{CODE}{expect_end}"),
    )
    .unwrap();
    let result = scan(&dir, &[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn expectations_do_not_disable_the_unused_ignore_gate() {
    let dir = fixture("expectations-with-unused-ignore");
    fs::write(
        dir.join("a.js"),
        format!("// jscpd:expect-start [./b.js] Generated\n{CODE}// jscpd:expect-end\n{START}throw new Error('unique');\n{END}"),
    ).unwrap();
    fs::write(dir.join("b.js"), CODE).unwrap();
    let result = scan(&dir, &["--fail-on-unused-ignores"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "{stderr}");
    assert!(
        stderr.contains("a.js:5: unused jscpd:ignore region"),
        "{stderr}"
    );
}

#[test]
fn a_block_comment_marker_cannot_remove_code_on_its_line() {
    let dir = fixture("expectation-inline-block-comment");
    fs::write(
        dir.join("a.js"),
        format!("/* jscpd:expect-start [./b.js] */ const outside = 123; /* tail */\n{CODE}// jscpd:expect-end\n"),
    ).unwrap();
    let result = scan(&dir, &[]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "{stderr}");
    assert!(
        stderr.contains("expect-end has no opening marker"),
        "{stderr}"
    );
}

#[test]
fn first_line_expectation_can_follow_a_bom() {
    let dir = fixture("expectation-bom");
    fs::write(
        dir.join("a.js"),
        format!("\u{feff}// jscpd:expect-start [./b.js] Generated\n{CODE}// jscpd:expect-end\n"),
    )
    .unwrap();
    let result = scan(&dir, &["--require-expect-reason"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn expectations_count_each_actionable_line_and_token_once() {
    let dir = fixture("expectations-duplication-totals");
    fs::write(dir.join("000.js"), CODE).unwrap();
    for i in 1..25 {
        fs::write(
            dir.join(format!("{i:03}.js")),
            format!("// jscpd:expect-start [./000.js] Generated\n{CODE}// jscpd:expect-end\n"),
        )
        .unwrap();
    }
    let result = scan(&dir, &["--reporters", "json", "--audit-expects"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert!(!stderr.contains("no matching exact clone"), "{stderr}");
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("report/jscpd-report.json")).unwrap()).unwrap();
    let total = &report["statistics"]["total"];
    assert_eq!(report["duplicates"].as_array().unwrap().len(), 300);
    assert_eq!(total["duplicatedLines"], 48);
    assert_eq!(total["duplicatedTokens"], 408);
    assert!(total["percentage"].as_f64().unwrap() <= 100.0, "{total}");
    assert!(
        total["percentageTokens"].as_f64().unwrap() <= 100.0,
        "{total}"
    );
}

#[test]
fn an_expected_span_does_not_change_accounting_for_disjoint_matches_in_its_file() {
    let dir = fixture("expectations-disjoint-stats");
    let other = "let output = renderChart('plot', 73);\nfinalizeChart(output, 'ready');\n";
    fs::write(dir.join("000.js"), format!("{CODE}{other}")).unwrap();
    for i in 1..5 {
        fs::write(dir.join(format!("{i:03}.js")), CODE).unwrap();
    }
    let peer = dir.join("z.js");
    let duplicated_lines = || {
        let result = scan(&dir, &["--format", "javascript", "--reporters", "json"]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("report/jscpd-report.json")).unwrap())
                .unwrap();
        report["statistics"]["total"]["duplicatedLines"]
            .as_u64()
            .unwrap()
    };
    fs::write(&peer, other).unwrap();
    let before = duplicated_lines();
    assert!(before > 4);
    fs::write(
        &peer,
        format!("// jscpd:expect-start [./000.js] Generated\n{other}// jscpd:expect-end\n"),
    )
    .unwrap();
    assert_eq!(duplicated_lines(), before);
}
