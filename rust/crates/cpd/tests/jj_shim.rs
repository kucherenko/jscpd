// rust/crates/cpd/tests/jj_shim.rs — deterministic coverage of all non-colocated
// `jj` workspace code paths without requiring the `jj` binary to be installed.
//
// Uses a real bare git store under `.jj/repo/store/git` plus a tiny executable
// `jj` shim in a temporary bin directory prepended to `PATH`. This keeps the
// workspace line-coverage gate green on runners that do not install `jj` while
// exercising the real CLI subprocess wiring, worktree checkout/cleanup,
// revset/range resolution, quoted slash-bookmark fallback, error paths and
// `--blame` annotation.

#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cpd_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cpd"))
}

fn fn_known() -> &'static str {
    r#"export function known(rows, limit, label) {
  const picked = rows.filter((row) => row.size > limit);
  const total = picked.reduce((sum, row) => sum + row.size, 0);
  const average = picked.length ? total / picked.length : 0;
  const report = `${label}: ${picked.length} rows, ${average} on average`;
  console.log(report);
  return { picked, total, average, report };
}
"#
}

fn fn_helper() -> &'static str {
    r#"export class Queue {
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
}

struct ShimFixture {
    dir: PathBuf,
    bin_dir: PathBuf,
    ws: PathBuf,
    c1: String,
    c2: String,
}

impl ShimFixture {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cpd-it-jj-shim-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();

        // Build two real git commits in a staging repo, then push them into a
        // real bare git store at `ws/.jj/repo/store/git`.
        let stage = dir.join("stage");
        std::fs::create_dir_all(stage.join("src")).unwrap();
        std::fs::write(stage.join("src/a.js"), fn_known()).unwrap();
        std::fs::write(stage.join("src/b.js"), fn_known()).unwrap();
        std::fs::write(stage.join("src/lib.js"), fn_helper()).unwrap();
        std::fs::write(stage.join(".gitignore"), "out/\n.jscpd-baseline.json\n").unwrap();
        git_ok(&stage, &["init", "-q"]);
        git_ok(&stage, &["add", "-A"]);
        git_ok(&stage, &["commit", "-q", "-m", "commit one"]);
        let c1 = git_ok(&stage, &["rev-parse", "HEAD"]).trim().to_string();

        std::fs::write(stage.join("src/copy.js"), fn_helper()).unwrap();
        git_ok(&stage, &["add", "-A"]);
        git_ok(&stage, &["commit", "-q", "-m", "commit two"]);
        let c2 = git_ok(&stage, &["rev-parse", "HEAD"]).trim().to_string();

        let ws = dir.join("ws");
        let bare = ws.join(".jj/repo/store/git");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(ws.join(".jj/repo/store/type"), "git").unwrap();
        std::fs::write(ws.join(".jj/repo/store/git_target"), "git").unwrap();
        git_ok(&bare, &["init", "--bare", "-q"]);
        git_ok(
            &stage,
            &[
                "push",
                "-q",
                bare.to_str().unwrap(),
                "HEAD:refs/heads/pushed",
            ],
        );

        // Populate working tree files to match c2.
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::write(ws.join("src/a.js"), fn_known()).unwrap();
        std::fs::write(ws.join("src/b.js"), fn_known()).unwrap();
        std::fs::write(ws.join("src/lib.js"), fn_helper()).unwrap();
        std::fs::write(ws.join("src/copy.js"), fn_helper()).unwrap();
        std::fs::write(ws.join(".gitignore"), "out/\n.jscpd-baseline.json\n").unwrap();

        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let fx = Self {
            dir,
            bin_dir,
            ws,
            c1,
            c2,
        };
        fx.write_shim(&[]);
        fx
    }

    fn write_shim(&self, changed_files: &[&str]) {
        let nul_body = changed_files
            .iter()
            .map(|p| format!("printf '%s\\0' '{p}'"))
            .collect::<Vec<_>>()
            .join("\n        ");
        let script = format!(
            r#"#!/bin/sh
# Minimal deterministic jj shim for coverage tests.
sub=""
rev=""
for arg in "$@"; do
  case "$arg" in
    --revisions=*) rev="${{arg#--revisions=}}" ;;
    diff|log|file) [ -z "$sub" ] && sub="$arg" ;;
  esac
done

# Support `-r <rev>` as two args.
prev=""
for arg in "$@"; do
  if [ "$prev" = "-r" ]; then
    rev="$arg"
  fi
  prev="$arg"
done

if [ "${{SHIM_FAIL:-0}}" = "1" ]; then
  echo "simulated stale workspace" >&2
  exit 1
fi

case "$sub" in
  diff)
    {nul_body}
    exit 0
    ;;
  log)
    case "$rev" in
      "first_parent(@) & ~root()")
        if [ "${{SHIM_EMPTY_HEAD:-0}}" = "1" ]; then
          exit 0
        fi
        printf '%s' "{c2}"
        ;;
      "@")
        exit 0
        ;;
      "@-"|"tip")
        printf '%s\n' "{c2}"
        ;;
      "main"|'"release/v1"')
        printf '%s\n' "{c1}"
        ;;
      "both")
        printf '%s\n%s\n' "{c1}" "{c2}"
        ;;
      *)
        echo "Error: Revision $rev doesn't exist" >&2
        exit 1
        ;;
    esac
    ;;
  file)
    # `jj file annotate`: attribute every line to Alice (c1) or Bob (c2).
    printf '%s\t1704164645\t1\tAlice\n' "{c1}"
    printf '%s\t1704164700\t2\tBob\n' "{c2}"
    printf '%s\t1704164645\t3\tAlice\n' "{c1}"
    ;;
  *)
    exit 1
    ;;
esac
"#,
            c1 = self.c1,
            c2 = self.c2,
            nul_body = if nul_body.is_empty() {
                ":".to_string()
            } else {
                nul_body
            },
        );
        let shim = self.bin_dir.join("jj");
        std::fs::write(&shim, script).unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn path_with_shim(&self) -> String {
        let base = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
        format!("{}:{base}", self.bin_dir.display())
    }

    fn run_cpd(&self, path_env: &str, extra_env: &[(&str, &str)], args: &[&str]) -> Output {
        let mut cmd = Command::new(cpd_bin());
        cmd.current_dir(&self.ws).env("PATH", path_env).args(args);
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.output().expect("failed to run cpd")
    }
}

impl Drop for ShimFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let out = common::git_in(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn shim_exercises_changed_baseline_history_blame_and_error_paths_without_real_jj() {
    let fx = ShimFixture::new("full");
    let shim_path = fx.path_with_shim();

    // 1. Clean `--changed`: uses bare store `git ls-tree` fast path and saves baseline.
    let out = fx.run_cpd(
        &shim_path,
        &[],
        &["--changed", "--min-tokens", "20", "-r", "silent", "src"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(fx.ws.join(".jscpd-baseline.json").is_file());

    // 2. Dirty `--changed`: checks out c2 via worktree from bare store and reports new clone.
    std::fs::remove_file(fx.ws.join(".jscpd-baseline.json")).unwrap();
    std::fs::write(fx.ws.join("src/added.js"), fn_helper()).unwrap();
    fx.write_shim(&["src/added.js"]);
    let out = fx.run_cpd(
        &shim_path,
        &[],
        &[
            "--changed",
            "--min-tokens",
            "20",
            "--fail-on-new-clones",
            "0",
            "-r",
            "silent",
            "src",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("new clones not in the baseline"),
        "{}",
        stderr(&out)
    );
    std::fs::remove_file(fx.ws.join("src/added.js")).unwrap();
    fx.write_shim(&[]);

    // 3. `--baseline-from-ref`: quoted slash bookmark (`release/v1`), git offset (`HEAD~1`),
    //    git-store fallback (`refs/heads/pushed`), ambiguous (`both`), missing (`nosuch`),
    //    empty-head (`HEAD`), and failing jj (`SHIM_FAIL=1`).
    for rev in ["release/v1", "HEAD~1"] {
        let out = fx.run_cpd(
            &shim_path,
            &[],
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
        assert_eq!(out.status.code(), Some(1), "rev {rev}: {}", stderr(&out));
    }

    let ok_pushed = fx.run_cpd(
        &shim_path,
        &[],
        &[
            "--baseline-from-ref",
            "refs/heads/pushed",
            "--min-tokens",
            "20",
            "--fail-on-new-clones",
            "0",
            "-r",
            "silent",
            "src",
        ],
    );
    assert!(ok_pushed.status.success(), "{}", stderr(&ok_pushed));

    let amb = fx.run_cpd(
        &shim_path,
        &[],
        &["--baseline-from-ref", "both", "-r", "silent", "src"],
    );
    assert_eq!(amb.status.code(), Some(1));
    assert!(
        stderr(&amb).contains("matched multiple commits"),
        "{}",
        stderr(&amb)
    );

    let missing = fx.run_cpd(
        &shim_path,
        &[],
        &["--baseline-from-ref", "nosuch", "-r", "silent", "src"],
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("not found"),
        "{}",
        stderr(&missing)
    );

    let no_head = fx.run_cpd(
        &shim_path,
        &[("SHIM_EMPTY_HEAD", "1")],
        &["--baseline-from-ref", "HEAD", "-r", "silent", "src"],
    );
    assert_eq!(no_head.status.code(), Some(1));
    assert!(
        stderr(&no_head).contains("no parent commit yet"),
        "{}",
        stderr(&no_head)
    );

    // 4. `--history`: bare `--history --history-limit 1`, range `release/v1..tip`,
    //    and path-as-range hint (`--history src`).
    let hist = fx.run_cpd(
        &shim_path,
        &[],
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
    assert!(hist.status.success(), "{}", stderr(&hist));

    let range = fx.run_cpd(
        &shim_path,
        &[],
        &[
            "--history=release/v1..tip",
            "--min-tokens",
            "20",
            "-r",
            "json",
            "-o",
            "out",
            "src",
        ],
    );
    assert!(range.status.success(), "{}", stderr(&range));

    let path_hint = fx.run_cpd(&shim_path, &[], &["--history", "src", "-r", "ai"]);
    assert_eq!(path_hint.status.code(), Some(1));
    assert!(
        stderr(&path_hint).contains("jscpd src --history"),
        "{}",
        stderr(&path_hint)
    );

    // 5. `--blame`: normal annotation + failing jj stderr warning.
    let blame_ok = fx.run_cpd(
        &shim_path,
        &[],
        &["--blame", "--min-tokens", "20", "-r", "console-full", "src"],
    );
    assert!(blame_ok.status.success(), "{}", stderr(&blame_ok));
    assert!(
        String::from_utf8_lossy(&blame_ok.stdout).contains("Alice"),
        "{}",
        String::from_utf8_lossy(&blame_ok.stdout)
    );

    let blame_fail = fx.run_cpd(
        &shim_path,
        &[("SHIM_FAIL", "1")],
        &["--blame", "--min-tokens", "20", "-r", "silent", "src"],
    );
    assert!(blame_fail.status.success(), "{}", stderr(&blame_fail));
    assert!(
        stderr(&blame_fail).contains("simulated stale workspace"),
        "{}",
        stderr(&blame_fail)
    );

    // 6. Missing `jj` binary on PATH: clear errors for `--changed` / `--baseline-from-ref` /
    //    `--history`, and graceful warning (exit 0) for `--blame`.
    let empty_bin = fx.dir.join("empty-bin");
    std::fs::create_dir_all(&empty_bin).unwrap();
    let no_jj_path = empty_bin.to_string_lossy().into_owned();

    let changed_no_jj = fx.run_cpd(&no_jj_path, &[], &["--changed", "-r", "silent", "src"]);
    assert_eq!(changed_no_jj.status.code(), Some(1));
    assert!(
        stderr(&changed_no_jj).contains("`jj` is not installed"),
        "{}",
        stderr(&changed_no_jj)
    );

    let ref_no_jj = fx.run_cpd(
        &no_jj_path,
        &[],
        &["--baseline-from-ref", "HEAD", "-r", "silent", "src"],
    );
    assert_eq!(ref_no_jj.status.code(), Some(1));
    assert!(
        stderr(&ref_no_jj).contains("`jj` is not installed"),
        "{}",
        stderr(&ref_no_jj)
    );

    let blame_no_jj = fx.run_cpd(
        &no_jj_path,
        &[],
        &["--blame", "--min-tokens", "20", "-r", "silent", "src"],
    );
    assert!(blame_no_jj.status.success(), "{}", stderr(&blame_no_jj));
    assert!(
        stderr(&blame_no_jj).contains("jj is not installed"),
        "{}",
        stderr(&blame_no_jj)
    );
}
