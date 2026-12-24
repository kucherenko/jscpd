// rust/crates/cpd/tests/har.rs — `--har` end to end: a recorded page load
// scanned as the files its responses are.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Two functions on one line, as a bundler writes them.
const SHARED: &str = "function buildInvoice(o,c,t){const l=[];for(const i of o.items){const n=i.price*i.quantity;l.push({sku:i.sku,quantity:i.quantity,net:n})}const s=l.reduce((a,b)=>a+b.net,0);const x=Math.round(s*t*100)/100;return{number:nextInvoice(),customer:c.id,lines:l,subtotal:s,tax:x,total:s+x}}";

fn entry(url: &str, mime: &str, text: &str, transferred: i64) -> Value {
    json!({
        "request": {"method": "GET", "url": url},
        "response": {
            "status": 200,
            "content": {"size": text.len(), "mimeType": mime, "text": text},
            "_transferSize": transferred,
        },
    })
}

/// A page with two bundles that hold the same function, one of them loaded
/// a second time from the cache, and an image.
fn page() -> Value {
    let home = format!("{SHARED}function home(){{return render(\"home\")}}");
    let cart = format!("function cart(){{return render(\"cart\")}}{SHARED}");
    json!({"log": {"version": "1.2", "entries": [
        entry("https://shop.example/", "text/html", "<p>Shop</p>", 200),
        entry("https://cdn.example/home.js?v=1", "text/javascript", &home, 300),
        entry("https://cdn.example/cart.js", "text/javascript", &cart, 310),
        entry("https://cdn.example/home.js?v=1", "text/javascript", &home, 0),
        entry("https://shop.example/logo.png", "image/png", "iVBORw0KGgo=", 90),
    ]}})
}

/// A folder of its own for one test, holding `page.har`.
fn folder(test: &str, har: &Value) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cpd-har-test-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("page.har"), har.to_string()).unwrap();
    dir
}

fn cpd(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cpd"))
        .current_dir(dir)
        .args(["--har", "page.har", "--no-tips", "--no-colors"])
        .args(args)
        .output()
        .expect("failed to run cpd")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn report(dir: &Path) -> Value {
    let file = std::fs::read(dir.join("out/jscpd-report.json")).unwrap();
    serde_json::from_slice(&file).unwrap()
}

#[test]
fn clones_between_responses_are_named_by_their_urls() {
    let dir = folder("clones", &page());
    let output = cpd(&dir, &["--reporters", "json", "--output", "out"]);
    assert!(output.status.success(), "{}", text(&output.stderr));

    let report = report(&dir);
    let duplicates = report["duplicates"].as_array().unwrap();
    assert_eq!(duplicates.len(), 1, "{report}");
    let mut names = [
        duplicates[0]["firstFile"]["name"].as_str().unwrap(),
        duplicates[0]["secondFile"]["name"].as_str().unwrap(),
    ];
    names.sort_unstable();
    assert_eq!(names, ["cdn.example/cart.js", "cdn.example/home.js"]);
    // The fragment is read from the file while the folder is still there.
    assert!(
        duplicates[0]["fragment"]
            .as_str()
            .unwrap()
            .contains("buildInvoice")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_reports_for_ci_do_not_name_the_temporary_folder() {
    let dir = folder("ci", &page());
    // A temporary folder inside the working directory, where the paths of
    // these reports would start otherwise.
    let mut command = Command::new(env!("CARGO_BIN_EXE_cpd"));
    for variable in ["TMPDIR", "TMP", "TEMP"] {
        command.env(variable, &dir);
    }
    let output = command
        .current_dir(&dir)
        .args(["--har", "page.har", "--reporters", "sarif,codeclimate"])
        .args(["--output", "out"])
        .output()
        .expect("failed to run cpd");
    assert!(output.status.success(), "{}", text(&output.stderr));
    for name in ["jscpd-report.sarif", "gl-code-quality-report.json"] {
        let report = std::fs::read_to_string(dir.join("out").join(name)).unwrap();
        assert!(report.contains("\"cdn.example/home.js\""), "{report}");
        assert!(!report.contains("cpd-har-"), "{report}");
        assert!(!report.contains("file://"), "{report}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_response_received_twice_is_listed_with_its_bytes() {
    let dir = folder("repeats", &page());
    let output = cpd(&dir, &["--reporters", "console,json", "--output", "out"]);
    let stdout = text(&output.stdout);
    assert!(stdout.contains("Repeated responses:"), "{stdout}");
    assert!(stdout.contains("2x cdn.example/home.js, "), "{stdout}");
    assert!(stdout.contains("300 over the network"), "{stdout}");

    let report = report(&dir);
    let repeats = report["repeatedResponses"].as_array().unwrap();
    assert_eq!(repeats.len(), 1, "{report}");
    assert_eq!(repeats[0]["count"], 2);
    assert_eq!(repeats[0]["files"], json!(["cdn.example/home.js"]));
    assert_eq!(repeats[0]["transferred"], 300);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn threshold_ignore_and_baseline_work_as_on_files() {
    let dir = folder("gates", &page());
    let failed = cpd(&dir, &["--threshold", "0"]);
    assert_eq!(failed.status.code(), Some(1), "{}", text(&failed.stdout));

    let ignored = cpd(&dir, &["--threshold", "0", "--ignore", "**/cart.js"]);
    assert!(ignored.status.success(), "{}", text(&ignored.stdout));
    // The temporary folder is no part of what a pattern sees.
    let elsewhere = cpd(&dir, &["--threshold", "0", "--ignore", "**/cpd-har-*/**"]);
    assert_eq!(elsewhere.status.code(), Some(1));

    let saved = cpd(&dir, &["--baseline", "base.json", "--update-baseline"]);
    assert!(saved.status.success(), "{}", text(&saved.stderr));
    let known = cpd(&dir, &["--baseline", "base.json", "--fail-on-new-clones"]);
    assert!(known.status.success(), "{}", text(&known.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_config_of_the_project_does_not_break_the_scan() {
    let dir = folder("config", &page());
    std::fs::write(
        dir.join(".jscpd.json"),
        r#"{"path": ["src"], "absolute": true, "blame": true, "baselineFromRef": "main"}"#,
    )
    .unwrap();
    let output = cpd(&dir, &["--reporters", "json", "--output", "out"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(report(&dir)["duplicates"].as_array().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_is_no_recording_and_one_without_bodies_fail() {
    let dir = folder("errors", &json!({"name": "package"}));
    let output = cpd(&dir, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("page.har is not a HAR file"));

    std::fs::write(dir.join("page.har"), r#"{"log":{"entries":[]}}"#).unwrap();
    let output = cpd(&dir, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("holds no response bodies"));
    let _ = std::fs::remove_dir_all(&dir);
}
