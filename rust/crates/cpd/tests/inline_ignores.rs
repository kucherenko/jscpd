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
