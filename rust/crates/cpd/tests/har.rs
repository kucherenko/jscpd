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
    // Windows writes these names with backslashes, as it does for files.
    let name = |side: &str| {
        let name = duplicates[0][side]["name"].as_str().unwrap();
        name.replace('\\', "/")
    };
    let mut names = [name("firstFile"), name("secondFile")];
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

/// `SHARED` is a small part of two bundles of one line each, so all lines
/// count as duplicated and few tokens do.
#[test]
fn threshold_is_a_share_of_tokens() {
    let bundle = |url: &str, name: &str| {
        let own: String = (0..400)
            .map(|i| format!("var {name}{i}=\"{name}-{i}\";"))
            .collect();
        entry(url, "text/javascript", &format!("{SHARED}{own}"), 300)
    };
    let har = json!({"log": {"version": "1.2", "entries": [
        bundle("https://cdn.example/a.js", "a"),
        bundle("https://cdn.example/b.js", "b"),
    ]}});
    let dir = folder("tokens", &har);
    let run = |limit: &str| {
        let args = ["--threshold", limit, "--reporters", "json,sarif"];
        cpd(&dir, &[&args[..], &["--output", "out"]].concat())
    };
    let level = || {
        let file = std::fs::read(dir.join("out/jscpd-report.sarif")).unwrap();
        let sarif: Value = serde_json::from_slice(&file).unwrap();
        sarif["runs"][0]["results"][0]["level"].clone()
    };

    let passed = run("20");
    assert!(passed.status.success(), "{}", text(&passed.stderr));
    assert_eq!(level(), "warning");
    let total = &report(&dir)["statistics"]["total"];
    assert!(total["percentage"].as_f64().unwrap() > 20.0, "{total}");

    let failed = run("0.5");
    assert_eq!(failed.status.code(), Some(1));
    let stderr = text(&failed.stderr);
    assert!(stderr.contains("% of tokens) over threshold"), "{stderr}");
    assert_eq!(level(), "error");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn filters_apply_to_the_repeated_responses_too() {
    let mut page = page();
    let entries = page["log"]["entries"].as_array_mut().unwrap();
    entries.push(entry(
        "https://a.example/a.css",
        "text/css",
        "p{margin:0}",
        50,
    ));
    entries.push(entry(
        "https://b.example/b.css",
        "text/css",
        "p{margin:0}",
        60,
    ));
    entries.push(entry(
        "https://a.example/a.css",
        "text/css",
        "p{margin:0}",
        70,
    ));
    let dir = folder("repeat-filters", &page);
    let repeats = |args: &[&str]| {
        let output = cpd(
            &dir,
            &[&["--reporters", "json", "--output", "out"], args].concat(),
        );
        assert!(output.status.success(), "{}", text(&output.stderr));
        let mut report = report(&dir);
        report["repeatedResponses"].take()
    };
    let script = json!({"count": 2, "files": ["cdn.example/home.js"], "size": page["log"]["entries"][1]["response"]["content"]["size"], "transferred": 300});
    let styles = |count: usize, files: &[&str], transferred: u64| json!({"count": count, "files": files, "size": 11, "transferred": transferred});
    let both = ["a.example/a.css", "b.example/b.css"];
    assert_eq!(repeats(&[]), json!([script, styles(3, &both, 180)]));
    // What is left of a body counts alone, and once is no repeat.
    assert_eq!(
        repeats(&["--ignore", "**/b.example/**"]),
        json!([script, styles(2, &both[..1], 120)])
    );
    assert_eq!(
        repeats(&["--ignore", "**/a.example/**,**/home.js"]),
        json!([])
    );
    assert_eq!(
        repeats(&["--pattern", "**/*.css"]),
        json!([styles(3, &both, 180)])
    );
    assert_eq!(repeats(&["--format", "javascript"]), json!([script]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// How many files of each format a scan of `entries` compared.
fn scanned(test: &str, entries: &[Value], args: &[&str]) -> Value {
    let dir = folder(test, &json!({"log": {"entries": entries}}));
    let output = cpd(
        &dir,
        &[&["--reporters", "json", "--output", "out"], args].concat(),
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    let report = report(&dir);
    let formats = report["statistics"]["formats"].as_object().unwrap();
    let counts = formats
        .iter()
        .map(|(format, rows)| (format.clone(), rows["sources"].clone()));
    let _ = std::fs::remove_dir_all(&dir);
    Value::Object(counts.collect())
}

#[test]
fn formats_mapped_by_the_user_and_known_file_names_are_scanned() {
    let twice = SHARED.repeat(2);
    let rules = "app.o: app.c app.h\n\t$(CC) $(CFLAGS) -c app.c -o app.o\n".repeat(20);
    let entries = [
        entry("https://a.example/one.widget", "text/plain", SHARED, 1),
        entry("https://a.example/loader?v=1", "text/plain", SHARED, 1),
        entry("https://a.example/loader?v=2", "text/plain", &twice, 1),
        entry("https://a.example/Makefile", "text/plain", &rules, 1),
        entry("https://a.example/notes", "text/plain", "nothing", 1),
    ];
    let mappings = [
        "--formats-exts",
        "javascript:widget",
        "--formats-names",
        "javascript:loader",
    ];
    assert_eq!(
        scanned("mapped", &entries, &mappings),
        json!({"javascript": 3, "makefile": 1})
    );
}

#[test]
fn an_extension_in_capitals_is_scanned_by_its_mime_type() {
    let entries = [entry(
        "https://a.example/APP.JS",
        "text/javascript",
        SHARED,
        1,
    )];
    assert_eq!(scanned("capitals", &entries, &[]), json!({"javascript": 1}));
}

#[test]
fn a_mapping_of_the_name_with_an_extension_added_changes_nothing() {
    let entries = [entry(
        "https://a.example/app.js",
        "text/javascript",
        SHARED,
        1,
    )];
    let args = [
        "--formats-names",
        "python:app.js.js",
        "--format",
        "javascript",
    ];
    assert_eq!(scanned("added", &entries, &args), json!({"javascript": 1}));
}

#[test]
fn a_mapping_of_an_extension_holds_for_the_mime_type_too() {
    let entries = [
        entry("https://a.example/app.js", "text/javascript", SHARED, 1),
        entry("https://a.example/loader", "text/javascript", SHARED, 1),
    ];
    let args = ["--formats-exts", "typescript:js"];
    assert_eq!(
        scanned("remapped", &entries, &args),
        json!({"typescript": 2})
    );
}

#[test]
fn every_numbered_name_keeps_the_format() {
    let bodies = [SHARED.to_string(), SHARED.repeat(2), SHARED.repeat(3)];
    let entries = bodies
        .each_ref()
        .map(|body| entry("https://a.example/loader", "text/plain", body, 1));
    let args = [
        "--formats-names",
        "javascript:loader,loader-2",
        "--format",
        "javascript",
    ];
    assert_eq!(
        scanned("numbered", &entries, &args),
        json!({"javascript": 3})
    );
}

#[test]
fn a_response_cannot_hide_the_others_from_the_walk() {
    // A shebang gives a file without an extension its format.
    let ignore = format!("#!/bin/sh\n*.js\n{}", "folder/\n".repeat(60));
    let entries = [
        entry("https://a.example/.ignore", "text/plain", &ignore, 1),
        entry("https://a.example/.gitignore", "text/plain", &ignore, 1),
        entry("https://a.example/app.js", "text/javascript", SHARED, 1),
        entry(
            "https://a.example/.git/hook.js",
            "text/javascript",
            SHARED,
            1,
        ),
    ];
    assert_eq!(
        scanned("hidden", &entries, &[]),
        json!({"bash": 2, "javascript": 2})
    );
}

#[test]
fn a_long_path_below_a_file_is_scanned() {
    let long = format!("https://a.example/app.js/{}chunk.js", "folder/".repeat(50));
    let entries = [
        entry("https://a.example/app.js", "text/javascript", SHARED, 1),
        entry(&long, "text/javascript", SHARED, 1),
    ];
    assert_eq!(scanned("long", &entries, &[]), json!({"javascript": 2}));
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
