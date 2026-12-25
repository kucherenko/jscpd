// rust/crates/cpd/tests/jj_workspaces.rs — end-to-end coverage of non-colocated
// Jujutsu (`jj`) workspaces (`.jj` without `.git`, plus secondary workspaces
// from `jj workspace add`) across `--changed`, `--changed-only`,
// `--baseline-from-ref`, `--history` and `--blame` (issue #1275).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cpd_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cpd"))
}

fn jj_installed() -> bool {
    Command::new("jj")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

struct JjFixture {
    parent: PathBuf,
    home: PathBuf,
    root: PathBuf,
}

impl JjFixture {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let parent = std::env::temp_dir().join(format!(
            "cpd-it-jj-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&parent);
        let home = parent.join("home");
        let root = parent.join("main");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let parent = cpd_finder::jj::strip_verbatim_prefix(std::fs::canonicalize(parent).unwrap());
        let home = parent.join("home");
        let root = parent.join("main");
        Self { parent, home, root }
    }

    fn jj_as(&self, dir: &Path, author: &str, args: &[&str]) -> String {
        let email = format!("{}@example.com", author.to_lowercase());
        let output = Command::new("jj")
            .args(["--color=never", "--no-pager", "--quiet"])
            .args(["--config", &format!("user.name=\"{author}\"")])
            .args(["--config", &format!("user.email=\"{email}\"")])
            .args(args)
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("JJ_CONFIG", "")
            .output()
            .expect("failed to run jj");
        assert!(
            output.status.success(),
            "jj {args:?} in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn jj(&self, args: &[&str]) -> String {
        self.jj_as(&self.root, "Alice", args)
    }

    fn run_cpd(&self, dir: &Path, args: &[&str]) -> Output {
        Command::new(cpd_bin())
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("JJ_CONFIG", "")
            .args(args)
            .output()
            .expect("failed to run cpd")
    }

    fn head_short(&self, dir: &Path) -> String {
        let cid = self.jj_as(
            dir,
            "Alice",
            &[
                "log",
                "--no-graph",
                "-r",
                "first_parent(@)",
                "-T",
                "commit_id",
            ],
        );
        cid.chars().take(7).collect()
    }
}

impl Drop for JjFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.parent);
    }
}

fn function(name: &str) -> String {
    match name {
        "known" => r#"export function known(rows, limit, label) {
  const picked = rows.filter((row) => row.size > limit);
  const total = picked.reduce((sum, row) => sum + row.size, 0);
  const average = picked.length ? total / picked.length : 0;
  const report = `${label}: ${picked.length} rows, ${average} on average`;
  console.log(report);
  return { picked, total, average, report };
}
"#
        .to_string(),
        "extra" => r#"export function summarizeOrders(orders, threshold) {
  const large = orders.filter((order) => order.total >= threshold);
  const sum = large.reduce((acc, order) => acc + order.total, 0);
  const count = large.length;
  const mean = count > 0 ? sum / count : 0;
  return { count, sum, mean, threshold };
}
"#
        .to_string(),
        _ => r#"export class Queue {
  constructor(capacity) {
    this.items = new Array(capacity);
    this.head = 0;
    this.tail = 0;
  }
  push(item) {
    if (this.tail - this.head === this.items.length) throw new Error("full");
    this.items[this.tail++ % this.items.length] = item;
  }
  shift() {
    if (this.tail === this.head) return undefined;
    return this.items[this.head++ % this.items.length];
  }
}
"#
        .to_string(),
    }
}

fn setup_repo(name: &str) -> JjFixture {
    let fx = JjFixture::new(name);
    fx.jj(&["git", "init", "--no-colocate", "."]);
    assert!(!fx.root.join(".git").exists(), "must be non-colocated");
    assert!(fx.root.join(".jj/repo/store/git").is_dir());

    std::fs::create_dir_all(fx.root.join("src")).unwrap();
    std::fs::create_dir_all(fx.root.join("docs")).unwrap();
    std::fs::write(fx.root.join("src/a.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("src/b.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("src/lib.js"), function("helper")).unwrap();
    std::fs::write(fx.root.join("docs/note.js"), function("extra")).unwrap();
    std::fs::write(fx.root.join(".gitignore"), "out/\n.jscpd-baseline.json\n").unwrap();
    fx.jj(&["describe", "-m", "base commit"]);
    fx.jj(&["new"]);
    fx.jj(&["bookmark", "create", "main", "-r", "@-"]);
    fx
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn clones(root: &Path) -> Vec<(String, String, bool)> {
    let text = std::fs::read_to_string(root.join("out/jscpd-report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut found: Vec<(String, String, bool)> = report["duplicates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|clone| {
            let mut names = [
                clone["firstFile"]["name"].as_str().unwrap().to_string(),
                clone["secondFile"]["name"].as_str().unwrap().to_string(),
            ];
            names.sort();
            let [a, b] = names;
            (a, b, clone["isNew"].as_bool().unwrap_or(false))
        })
        .collect();
    found.sort();
    found
}

fn fingerprints(path: &Path) -> u64 {
    let text = std::fs::read_to_string(path).unwrap();
    let val: serde_json::Value = serde_json::from_str(&text).unwrap();
    val["fingerprints"]
        .as_object()
        .unwrap()
        .values()
        .map(|count| count.as_u64().unwrap())
        .sum()
}

fn files_analyzed(root: &Path) -> u64 {
    let text = std::fs::read_to_string(root.join("out/jscpd-report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    report["statistics"]["total"]["sources"].as_u64().unwrap()
}

#[test]
fn changed_saves_reads_and_rebuilds_baseline_in_non_colocated_jj_workspace() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = setup_repo("changed-flow");
    std::fs::write(fx.root.join("src/copy [1].js"), function("helper")).unwrap();

    // First run saves baseline from @- and reports only the changed file's clone.
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let baseline = fx.root.join(".jscpd-baseline.json");
    let saved = format!(
        "Baseline .jscpd-baseline.json saved from HEAD {}: 1 fingerprints",
        fx.head_short(&fx.root)
    );
    assert!(stderr(&output).contains(&saved), "{}", stderr(&output));
    assert_eq!(fingerprints(&baseline), 1);
    assert_eq!(
        clones(&fx.root),
        [("copy [1].js".to_string(), "lib.js".to_string(), true)]
    );

    // Second run reads the saved baseline without rebuilding; editing b.js
    // surfaces the known a.js/b.js pair as not-new.
    let saved_text = std::fs::read_to_string(&baseline).unwrap();
    std::fs::write(
        fx.root.join("src/b.js"),
        format!("{}\nexport const v = 2;\n", function("known")),
    )
    .unwrap();
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "--fail-on-new-clones",
            "0",
            "src",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("1 new clones not in the baseline"),
        "{}",
        stderr(&output)
    );
    assert!(!stderr(&output).contains("saved from HEAD"));
    assert_eq!(std::fs::read_to_string(&baseline).unwrap(), saved_text);
    assert_eq!(
        clones(&fx.root),
        [
            ("a.js".to_string(), "b.js".to_string(), false),
            ("copy [1].js".to_string(), "lib.js".to_string(), true),
        ]
    );

    // Committing advances @- and rebuilds the baseline.
    let before = fx.head_short(&fx.root);
    fx.jj(&["describe", "-m", "commit copy"]);
    fx.jj(&["new"]);
    std::fs::write(
        fx.root.join("src/b.js"),
        format!("{}\nexport const v = 3;\n", function("known")),
    )
    .unwrap();
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "--fail-on-new-clones",
            "0",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let rebuilt = format!(
        "Baseline .jscpd-baseline.json rebuilt for HEAD {} (was {before}): 2 fingerprints",
        fx.head_short(&fx.root)
    );
    assert!(stderr(&output).contains(&rebuilt), "{}", stderr(&output));
    assert_eq!(
        clones(&fx.root),
        [("a.js".to_string(), "b.js".to_string(), false)]
    );
}

#[test]
fn changed_clean_tree_subfolder_filter_and_changed_only_work_in_jj() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = setup_repo("changed-clean");

    // Edit only docs/ while scanning src/ -> src/ is clean, baseline built from
    // tracked files without a worktree checkout.
    std::fs::write(
        fx.root.join("docs/note.js"),
        format!("{}\nexport const edited = true;\n", function("extra")),
    )
    .unwrap();
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(clones(&fx.root).is_empty());
    assert_eq!(fingerprints(&fx.root.join(".jscpd-baseline.json")), 1);

    // Clean --changed-only scans nothing and passes --fail-on-empty.
    std::fs::remove_file(fx.root.join(".jscpd-baseline.json")).unwrap();
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed-only",
            "--fail-on-empty",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(files_analyzed(&fx.root), 0);

    // Two new files copying helper: --changed-only compares them with each other.
    std::fs::write(fx.root.join("src/c1.js"), function("helper")).unwrap();
    std::fs::write(fx.root.join("src/c2.js"), function("helper")).unwrap();
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed-only",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(files_analyzed(&fx.root), 2);
    assert_eq!(
        clones(&fx.root),
        [("c1.js".to_string(), "c2.js".to_string(), true)]
    );
}

#[test]
fn changed_handles_cross_folder_rename_deletion_and_unignored_baseline_at_repo_root() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = JjFixture::new("rename-delete-root");
    fx.jj(&["git", "init", "--no-colocate", "."]);
    std::fs::create_dir_all(fx.root.join("src")).unwrap();
    std::fs::create_dir_all(fx.root.join("docs")).unwrap();
    std::fs::write(fx.root.join("src/a.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("src/b.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("docs/note.js"), function("extra")).unwrap();
    // Intentionally omit `.jscpd-baseline.json` from `.gitignore`.
    std::fs::write(fx.root.join(".gitignore"), "out/\n").unwrap();
    fx.jj(&["describe", "-m", "base"]);
    fx.jj(&["new"]);

    // Clean scan at `.`: run 1 saves baseline, run 2 reuses it without rebuilding
    // or scanning `.jscpd-baseline.json` as JSON even though jj auto-tracks it.
    let run1 = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            ".",
        ],
    );
    assert!(run1.status.success(), "{}", stderr(&run1));
    assert_eq!(fingerprints(&fx.root.join(".jscpd-baseline.json")), 1);

    let run2 = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            ".",
        ],
    );
    assert!(run2.status.success(), "{}", stderr(&run2));
    assert!(!stderr(&run2).contains("Baseline"), "{}", stderr(&run2));
    let report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fx.root.join("out/jscpd-report.json")).unwrap(),
    )
    .unwrap();
    assert!(
        report["statistics"]["formats"].get("json").is_none(),
        "baseline file must not be scanned as json: {report}"
    );

    // Move src/a.js -> docs/a_moved.js: scanning `src` must mark `src` dirty
    // (rebuilding baseline of 1 fingerprint from HEAD, not 0 from the working tree),
    // and scanning `.` must report the moved file under its new name.
    std::fs::remove_file(fx.root.join(".jscpd-baseline.json")).unwrap();
    std::fs::rename(fx.root.join("src/a.js"), fx.root.join("docs/a_moved.js")).unwrap();
    let sub = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(sub.status.success(), "{}", stderr(&sub));
    assert_eq!(
        fingerprints(&fx.root.join(".jscpd-baseline.json")),
        1,
        "moving src/a.js out of src must mark src dirty"
    );
    let whole = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            ".",
        ],
    );
    assert!(whole.status.success(), "{}", stderr(&whole));
    assert_eq!(
        clones(&fx.root),
        [("docs/a_moved.js".to_string(), "src/b.js".to_string(), false)]
    );

    // Deleting a file under `src` marks `src` dirty without crashing.
    std::fs::remove_file(fx.root.join(".jscpd-baseline.json")).unwrap();
    std::fs::remove_file(fx.root.join("src/b.js")).unwrap();
    let del = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(del.status.success(), "{}", stderr(&del));
    assert_eq!(fingerprints(&fx.root.join(".jscpd-baseline.json")), 1);
}

#[test]
fn merge_working_copy_does_not_poison_baseline_and_reports_second_parent_clones_as_new() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = JjFixture::new("merge-wc");
    fx.jj(&["git", "init", "--no-colocate", "."]);
    std::fs::create_dir_all(fx.root.join("src")).unwrap();
    std::fs::write(fx.root.join("src/base.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("src/shared.js"), function("extra")).unwrap();
    std::fs::write(fx.root.join(".gitignore"), "out/\n.jscpd-baseline.json\n").unwrap();
    fx.jj(&["describe", "-m", "base"]);
    fx.jj(&["bookmark", "create", "base", "-r", "@"]);

    // Branch A adds a1/a2 duplicate (1 clone); shared.js stays unique.
    fx.jj(&["new", "base", "-m", "branch A"]);
    std::fs::write(fx.root.join("src/a1.js"), function("helper")).unwrap();
    std::fs::write(fx.root.join("src/a2.js"), function("helper")).unwrap();
    fx.jj(&["bookmark", "create", "branchA", "-r", "@"]);

    // Branch B edits shared.js to duplicate base.js (adds a new clone relative to branchA).
    fx.jj(&["new", "base", "-m", "branch B"]);
    std::fs::write(fx.root.join("src/shared.js"), function("known")).unwrap();
    fx.jj(&["bookmark", "create", "branchB", "-r", "@"]);

    // Clean merge working copy `@` with parents (branchA, branchB).
    fx.jj(&["new", "branchA", "branchB", "-m", "merge A and B"]);

    // `--changed` must diff against `first_parent(@)` (branchA), NOT the auto-merge
    // of both parents: baseline must have 1 fingerprint (a1/a2) and shared.js/base.js
    // must be reported as a new clone, failing `--fail-on-new-clones 0`.
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "--fail-on-new-clones",
            "0",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(fingerprints(&fx.root.join(".jscpd-baseline.json")), 1);
    assert_eq!(
        clones(&fx.root),
        [("base.js".to_string(), "shared.js".to_string(), true)]
    );

    // `@-` matches 2 parents -> ambiguous error cleanly surfaced.
    let amb = fx.run_cpd(
        &fx.root,
        &["--baseline-from-ref", "@-", "-r", "silent", "src"],
    );
    assert_eq!(amb.status.code(), Some(1));
    assert!(
        stderr(&amb).contains("matched multiple commits"),
        "{}",
        stderr(&amb)
    );
}

#[test]
fn empty_jj_workspace_before_first_commit_builds_empty_baseline() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = JjFixture::new("empty-jj");
    fx.jj(&["git", "init", "--no-colocate", "."]);
    std::fs::create_dir_all(fx.root.join("src")).unwrap();
    std::fs::write(fx.root.join("src/a.js"), function("known")).unwrap();
    std::fs::write(fx.root.join("src/b.js"), function("known")).unwrap();
    std::fs::write(fx.root.join(".gitignore"), "out/\n").unwrap();

    let output = fx.run_cpd(
        &fx.root,
        &[
            "--changed",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!fx.root.join(".jscpd-baseline.json").exists());
    assert_eq!(
        clones(&fx.root),
        [("a.js".to_string(), "b.js".to_string(), true)]
    );
}

#[test]
fn baseline_from_ref_works_with_head_at_minus_slash_bookmark_and_git_offset_in_jj() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = setup_repo("baseline-ref");
    // Also create a local bookmark with `/` (requires quoting in jj revsets).
    fx.jj(&["bookmark", "create", "release/v1", "-r", "@-"]);

    // Second commit adds a duplicate of helper, then third working copy is clean.
    std::fs::write(fx.root.join("src/copy.js"), function("helper")).unwrap();
    fx.jj(&["describe", "-m", "second commit"]);
    fx.jj(&["new"]);
    fx.jj(&["bookmark", "create", "feat/auth", "-r", "@-"]);

    // Against commit 1: copy.js/lib.js is new.
    for rev in ["main", "release/v1", "HEAD~1", "feat/auth~1", "@--"] {
        let output = fx.run_cpd(
            &fx.root,
            &[
                "--baseline-from-ref",
                rev,
                "--min-tokens",
                "20",
                "--fail-on-new-clones",
                "0",
                "-r",
                "json",
                "-o",
                "out",
                "src",
            ],
        );
        assert_eq!(
            output.status.code(),
            Some(1),
            "rev {rev} should see 1 new clone: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains("1 new clones not in the baseline"),
            "rev {rev}: {}",
            stderr(&output)
        );
    }

    // Against commit 2: both clones are already known.
    for rev in ["HEAD", "@-", "feat/auth"] {
        let output = fx.run_cpd(
            &fx.root,
            &[
                "--baseline-from-ref",
                rev,
                "--min-tokens",
                "20",
                "--fail-on-new-clones",
                "0",
                "-r",
                "silent",
                "src",
            ],
        );
        assert!(
            output.status.success(),
            "rev {rev} should have 0 new clones: {}",
            stderr(&output)
        );
    }

    // Leading-dash ref is still refused before calling jj or git.
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--baseline-from-ref=--output=bad.txt",
            "-r",
            "silent",
            "src",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("is not a git revision"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn history_walks_commits_slash_bookmarks_limit_and_path_hint_in_jj() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = setup_repo("history");
    fx.jj(&["bookmark", "create", "release/v1", "-r", "@-"]);
    // Commit 2: add another duplicate.
    std::fs::write(fx.root.join("src/copy.js"), function("helper")).unwrap();
    fx.jj(&["describe", "-m", "add copy"]);
    fx.jj(&["new"]);
    fx.jj(&["bookmark", "create", "feat/tip", "-r", "@-"]);

    // Bare --history walks @- (2 commits + working tree = 3 points).
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--history",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fx.root.join("out/jscpd-report.json")).unwrap(),
    )
    .unwrap();
    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 3, "{points:?}");
    assert_eq!(points[0]["clones"].as_u64(), Some(1));
    assert_eq!(points[1]["clones"].as_u64(), Some(2));
    assert_eq!(points[2]["commit"].as_str(), Some("working tree"));
    assert_eq!(points[2]["short"].as_str(), Some("working"));

    // Explicit slash-bookmark range `release/v1..feat/tip` walks commit 2 + working tree.
    let output = fx.run_cpd(
        &fx.root,
        &[
            "--history=release/v1..feat/tip",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fx.root.join("out/jscpd-report.json")).unwrap(),
    )
    .unwrap();
    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "{points:?}");
    assert_eq!(points[0]["subject"].as_str(), Some("add copy"));

    // `--history-limit 1` exercises `has_ancestor` -> range header `HEAD~1..HEAD`.
    let limited = fx.run_cpd(
        &fx.root,
        &[
            "--history",
            "--history-limit",
            "1",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(limited.status.success(), "{}", stderr(&limited));
    let report: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fx.root.join("out/jscpd-report.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(report["history"]["range"].as_str(), Some("HEAD~1..HEAD"));

    // Mistaking a path for a range preserves the helpful CLI hint.
    let bad = fx.run_cpd(&fx.root, &["--history", "src", "-r", "ai"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(
        stderr(&bad).contains("jscpd src --history"),
        "{}",
        stderr(&bad)
    );
}

#[test]
fn secondary_jj_workspace_supports_changed_baseline_history_and_blame() {
    if !jj_installed() {
        eprintln!("skipping jj integration test: jj is not installed");
        return;
    }
    let fx = setup_repo("secondary");
    let ws2 = fx.parent.join("ws2");
    fx.jj_as(
        &fx.root,
        "Bob",
        &["workspace", "add", ws2.to_str().unwrap(), "-r", "main"],
    );
    assert!(!ws2.join(".git").exists(), "ws2 must be non-colocated");
    assert!(
        ws2.join(".jj/repo").is_file(),
        "secondary workspace .jj/repo must be a pointer file"
    );

    // Edit in ws2 only: add a duplicate of helper authored by Bob.
    std::fs::write(ws2.join("src/ws2_copy.js"), function("helper")).unwrap();

    // --changed + --blame (console-full + json) in ws2
    let output = fx.run_cpd(
        &ws2,
        &[
            "--changed",
            "--blame",
            "--min-tokens",
            "20",
            "-r",
            "console-full,json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Alice") && stdout.contains("Bob"),
        "console-full should show both blame authors: {stdout}"
    );
    assert_eq!(
        clones(&ws2),
        [("lib.js".to_string(), "ws2_copy.js".to_string(), true)]
    );
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ws2.join("out/jscpd-report.json")).unwrap())
            .unwrap();
    let dup = &report["duplicates"][0];
    let authors = [
        dup["firstFile"]["blame"]["author"].as_str().unwrap_or(""),
        dup["secondFile"]["blame"]["author"].as_str().unwrap_or(""),
    ];
    assert!(
        authors.contains(&"Alice") && authors.contains(&"Bob"),
        "expected Alice and Bob in blame output, got: {dup}"
    );

    // --baseline-from-ref main in ws2
    let output = fx.run_cpd(
        &ws2,
        &[
            "--baseline-from-ref",
            "main",
            "--fail-on-new-clones",
            "0",
            "--min-tokens",
            "20",
            "-r",
            "silent",
            "src",
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("1 new clones not in the baseline"),
        "{}",
        stderr(&output)
    );

    // --history in ws2
    let output = fx.run_cpd(
        &ws2,
        &[
            "--history",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ws2.join("out/jscpd-report.json")).unwrap())
            .unwrap();
    let points = report["history"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "base commit + working tree: {points:?}");
}
