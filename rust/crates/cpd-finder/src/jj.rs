//! Interacting with non-colocated Jujutsu (`jj`) workspaces.
//!
//! A `jj` workspace that is not colocated with git has a `.jj` directory and
//! no `.git`. Its commits live in an internal bare git repository (typically
//! `.jj/repo/store/git`; in a secondary workspace created by `jj workspace
//! add`, `.jj/repo` is a file pointing to the main workspace's `.jj/repo`).
//! Because that store is bare and has no working-tree index or `HEAD`, working
//! copy changes, revision resolution and per-line annotation go through the
//! `jj` binary, while temporary worktrees and commit-graph walks run `git`
//! against the bare store.

#[cfg(any(windows, test))]
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Template for `jj diff --from first_parent(@) --to @` that prints
/// NUL-separated workspace-relative paths. Renames emit both old and new paths
/// so callers scanning a subfolder still detect files moved out of it,
/// matching `git status --no-renames`.
const DIFF_TEMPLATE: &str = r#"if(status == "renamed", source.path().display() ++ "\0" ++ path.display() ++ "\0", path.display() ++ "\0")"#;

/// Template for `jj file annotate`: tab-separated `sha`, UTC epoch seconds,
/// 1-based line number, and author name (last, so unusual characters in the
/// author name cannot shift earlier fields).
const ANNOTATE_TEMPLATE: &str = r#"commit.commit_id() ++ "\t" ++ commit.author().timestamp().utc().format("%s") ++ "\t" ++ line_number ++ "\t" ++ commit.author().name() ++ "\n""#;

/// Result of resolving a revision expression through `jj`.
#[derive(Debug, PartialEq, Eq)]
pub enum ResolveCommit {
    /// Exactly one non-root git commit hash.
    Found(String),
    /// The expression did not resolve to a single commit (unknown symbol,
    /// non-jj syntax, or only the virtual `root()` commit).
    Missing(String),
    /// The revset matched more than one non-root commit.
    Ambiguous,
    /// The `jj` binary could not be executed.
    Unavailable(String),
}

/// Whether `root` is a non-colocated `jj` workspace (`.jj` without `.git`).
pub fn is_jj_only_root(root: &Path) -> bool {
    !root.join(".git").exists() && root.join(".jj").exists()
}

/// Strip a Windows verbatim (`\\?\` or `\\?\UNC\`) prefix from a path string
/// so external binaries (`git`, `jj`) and `CreateProcessW` receive standard
/// paths.
pub fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        match strip_verbatim_str(&text) {
            Cow::Borrowed(_) => path,
            Cow::Owned(cleaned) => PathBuf::from(cleaned),
        }
    }
    #[cfg(not(windows))]
    {
        path
    }
}

#[cfg(any(windows, test))]
fn strip_verbatim_str(text: &str) -> Cow<'_, str> {
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return Cow::Owned(format!(r"\\{unc}"));
    }
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        return Cow::Owned(stripped.to_string());
    }
    Cow::Borrowed(text)
}

/// A `jj` command targeting `workspace_root` with deterministic, non-paged,
/// uncolored output and repo-root-relative paths.
pub fn command(workspace_root: &Path) -> Command {
    let root = strip_verbatim_prefix(workspace_root.to_path_buf());
    let mut cmd = Command::new("jj");
    cmd.current_dir(&root)
        .args(["--color=never", "--no-pager", "--quiet", "-R"])
        .arg(&root);
    cmd
}

/// Locate the underlying bare git repository of a `jj` workspace.
///
/// Handles both default workspaces (where `.jj/repo` is a directory) and
/// secondary workspaces added with `jj workspace add` (where `.jj/repo` is a
/// file containing a path to the main workspace's `.jj/repo`, resolved
/// relative to `.jj`). Respects `store/git_target` when present.
pub fn git_store(workspace_root: &Path) -> Result<PathBuf, String> {
    let jj_dir = workspace_root.join(".jj");
    let repo_entry = jj_dir.join("repo");
    let jj_repo = if repo_entry.is_dir() {
        repo_entry
    } else if repo_entry.is_file() {
        let raw = std::fs::read_to_string(&repo_entry).map_err(|e| {
            format!(
                "{} is a jj workspace whose .jj/repo pointer could not be read: {e}",
                workspace_root.display()
            )
        })?;
        let target = raw.trim_end_matches(['\r', '\n']);
        if target.is_empty() {
            return Err(format!(
                "{} is a jj workspace with an empty .jj/repo pointer",
                workspace_root.display()
            ));
        }
        let target_path = PathBuf::from(target);
        if target_path.is_absolute() {
            target_path
        } else {
            jj_dir.join(target_path)
        }
    } else {
        return Err(format!(
            "{} is a jj workspace without a .jj/repo directory or pointer",
            workspace_root.display()
        ));
    };

    let store_dir = jj_repo.join("store");
    let type_file = store_dir.join("type");
    if type_file.is_file() {
        let backend = std::fs::read_to_string(&type_file).map_err(|e| {
            format!(
                "could not read jj store type in {}: {e}",
                workspace_root.display()
            )
        })?;
        let backend = backend.trim();
        if backend != "git" {
            return Err(format!(
                "{} is a jj workspace using the '{backend}' backend; a git-backed jj workspace is required",
                workspace_root.display()
            ));
        }
    }

    let git_target = store_dir.join("git_target");
    let git_dir = if git_target.is_file() {
        let raw = std::fs::read_to_string(&git_target).map_err(|e| {
            format!(
                "could not read jj git_target in {}: {e}",
                workspace_root.display()
            )
        })?;
        let target = raw.trim_end_matches(['\r', '\n']);
        if target.is_empty() {
            store_dir.join("git")
        } else {
            let target_path = PathBuf::from(target);
            if target_path.is_absolute() {
                target_path
            } else {
                store_dir.join(target_path)
            }
        }
    } else {
        store_dir.join("git")
    };

    if !git_dir.is_dir() || !git_dir.join("HEAD").exists() {
        return Err(format!(
            "{} is a jj workspace without a git store at {}; run `jj git colocation enable` or use a git-backed jj workspace",
            workspace_root.display(),
            git_dir.display()
        ));
    }

    let resolved = std::fs::canonicalize(&git_dir).unwrap_or(git_dir);
    Ok(strip_verbatim_prefix(resolved))
}

fn spawn_error(flag: &str, err: std::io::Error) -> String {
    if err.kind() == std::io::ErrorKind::NotFound {
        format!(
            "{flag}: `jj` is not installed; install jj to scan a non-colocated jj workspace, \
             or colocate it with `jj git colocation enable`"
        )
    } else {
        format!("{flag}: failed to run jj: {err}")
    }
}

/// Run `jj` in `workspace_root` and return stdout bytes.
fn run_jj(
    workspace_root: &Path,
    args: &[&str],
    ignore_working_copy: bool,
    flag: &str,
) -> Result<Vec<u8>, String> {
    let mut cmd = command(workspace_root);
    if ignore_working_copy {
        cmd.arg("--ignore-working-copy");
    }
    cmd.args(args);
    let output = cmd.output().map_err(|e| spawn_error(flag, e))?;
    if !output.status.success() {
        let sub = args.first().copied().unwrap_or("");
        return Err(format!(
            "{flag}: jj {sub} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

/// First parent commit of the working-copy commit `@`, or `None` when `@` sits
/// directly on `root()` (before any commit exists).
pub fn head_commit(
    workspace_root: &Path,
    ignore_working_copy: bool,
    flag: &str,
) -> Result<Option<String>, String> {
    let stdout = run_jj(
        workspace_root,
        &[
            "log",
            "--no-graph",
            "-r",
            "first_parent(@) & ~root()",
            "-T",
            "commit_id",
        ],
        ignore_working_copy,
        flag,
    )?;
    let commit = String::from_utf8_lossy(&stdout).trim().to_string();
    if commit.is_empty() || is_root_commit(&commit) {
        Ok(None)
    } else {
        Ok(Some(commit))
    }
}

/// Workspace-relative paths that differ between `first_parent(@)` and `@`.
/// Comparing against `first_parent(@)` (rather than `jj diff -r @`, which
/// diffs against the auto-merge of all parents) keeps `clean` aligned with
/// [`head_commit`] on merge working-copy commits. Snapshots the working copy
/// first so edits on disk are seen.
pub fn changed_paths(workspace_root: &Path, flag: &str) -> Result<Vec<PathBuf>, String> {
    let stdout = run_jj(
        workspace_root,
        &[
            "diff",
            "--from",
            "first_parent(@)",
            "--to",
            "@",
            "-T",
            DIFF_TEMPLATE,
        ],
        false,
        flag,
    )?;
    Ok(parse_nul_paths(&stdout))
}

/// Resolve a `jj` revset expression (or literal bookmark name containing
/// characters such as `/`) to a single non-root commit hash.
pub fn resolve_revset_single(
    workspace_root: &Path,
    rev: &str,
    ignore_working_copy: bool,
    flag: &str,
) -> ResolveCommit {
    match resolve_revset_once(workspace_root, rev, ignore_working_copy, flag) {
        ResolveCommit::Missing(err) if !rev.is_empty() && !rev.contains('"') => {
            // Bookmarks containing `/` or revset operators (e.g. `feat/auth`)
            // require quoting in jj revsets.
            let quoted = format!("\"{}\"", rev.replace('\\', r"\\"));
            match resolve_revset_once(workspace_root, &quoted, true, flag) {
                ResolveCommit::Missing(_) => ResolveCommit::Missing(err),
                other => other,
            }
        }
        other => other,
    }
}

fn resolve_revset_once(
    workspace_root: &Path,
    rev: &str,
    ignore_working_copy: bool,
    flag: &str,
) -> ResolveCommit {
    let mut cmd = command(workspace_root);
    if ignore_working_copy {
        cmd.arg("--ignore-working-copy");
    }
    // `-n 3` caps output on broad revsets (e.g. `all()`) while still
    // distinguishing 0, 1 (plus optional root), and >=2 non-root commits.
    cmd.args([
        "log",
        "--no-graph",
        "-n",
        "3",
        "-T",
        r#"commit_id ++ "\n""#,
        &format!("--revisions={rev}"),
    ]);
    let output = match cmd.output() {
        Ok(output) => output,
        Err(e) => return ResolveCommit::Unavailable(spawn_error(flag, e)),
    };
    if !output.status.success() {
        return ResolveCommit::Missing(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    parse_single_commit(&String::from_utf8_lossy(&output.stdout))
}

/// Snapshot the working copy once (e.g. before annotating multiple files with
/// `--ignore-working-copy`). Returns `Err` with the underlying stderr if `jj`
/// cannot run or fails.
pub fn snapshot(workspace_root: &Path) -> Result<(), std::io::Error> {
    let output = command(workspace_root)
        .args(["log", "--no-graph", "-r", "@", "-T", ""])
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let msg = if stderr.is_empty() {
            "jj snapshot failed".to_string()
        } else {
            stderr
        };
        Err(std::io::Error::other(msg))
    }
}

/// Per-line blame data (`line -> (sha, author, unix_timestamp)`) for a single
/// workspace-relative path using `jj file annotate`.
pub fn annotate_file(
    workspace_root: &Path,
    relative_path: &Path,
) -> Option<HashMap<u32, (String, String, i64)>> {
    let output = command(workspace_root)
        .args([
            "--ignore-working-copy",
            "file",
            "annotate",
            "-T",
            ANNOTATE_TEMPLATE,
            "--",
        ])
        .arg(relative_path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(parse_annotate_output(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

fn is_root_commit(sha: &str) -> bool {
    !sha.is_empty() && sha.bytes().all(|b| b == b'0')
}

fn parse_single_commit(stdout: &str) -> ResolveCommit {
    let commits: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_root_commit(line))
        .collect();
    match commits.as_slice() {
        [] => ResolveCommit::Missing("revision resolved to no non-root commit".to_string()),
        [only] => ResolveCommit::Found((*only).to_string()),
        _ => ResolveCommit::Ambiguous,
    }
}

fn parse_nul_paths(bytes: &[u8]) -> Vec<PathBuf> {
    bytes
        .split(|&b| b == 0)
        .filter(|entry| !entry.is_empty())
        .map(path_from_bytes)
        .collect()
}

#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

fn parse_annotate_output(stdout: &str) -> HashMap<u32, (String, String, i64)> {
    let mut result = HashMap::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '\t');
        let Some(raw_sha) = parts.next() else {
            continue;
        };
        let Some(raw_ts) = parts.next() else {
            continue;
        };
        let Some(raw_line) = parts.next() else {
            continue;
        };
        let Some(author) = parts.next() else {
            continue;
        };
        let Ok(line_no) = raw_line.trim().parse::<u32>() else {
            continue;
        };
        if raw_sha.is_empty() || line_no == 0 {
            continue;
        }
        let sha = raw_sha.get(..40).unwrap_or(raw_sha).to_string();
        let timestamp = raw_ts.trim().parse::<i64>().unwrap_or(0);
        result.insert(line_no, (sha, author.to_string(), timestamp));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "cpd-jj-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn init_fake_store(jj_repo: &Path, target: Option<&str>) -> PathBuf {
        let store = jj_repo.join("store");
        std::fs::create_dir_all(&store).unwrap();
        let git_rel = target.filter(|t| !t.is_empty()).unwrap_or("git");
        let git_dir = if Path::new(git_rel).is_absolute() {
            PathBuf::from(git_rel)
        } else {
            store.join(git_rel)
        };
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(store.join("type"), "git").unwrap();
        if let Some(t) = target {
            std::fs::write(store.join("git_target"), t).unwrap();
        }
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        strip_verbatim_prefix(std::fs::canonicalize(&git_dir).unwrap())
    }

    #[test]
    fn strip_verbatim_str_handles_drive_and_unc_paths() {
        assert_eq!(strip_verbatim_str(r"\\?\C:\repo\src"), r"C:\repo\src");
        assert_eq!(
            strip_verbatim_str(r"\\?\UNC\server\share\repo"),
            r"\\server\share\repo"
        );
        assert_eq!(strip_verbatim_str("/tmp/repo"), "/tmp/repo");
    }

    #[test]
    fn is_jj_only_root_distinguishes_non_colocated_from_colocated_and_git() {
        let dir = TempDir::new("jj-only");
        assert!(!is_jj_only_root(dir.path()));

        let jj_only = dir.path().join("jj_only");
        std::fs::create_dir_all(jj_only.join(".jj")).unwrap();
        assert!(is_jj_only_root(&jj_only));

        let colocated = dir.path().join("colocated");
        std::fs::create_dir_all(colocated.join(".jj")).unwrap();
        std::fs::create_dir_all(colocated.join(".git")).unwrap();
        assert!(!is_jj_only_root(&colocated));

        let git_only = dir.path().join("git_only");
        std::fs::create_dir_all(git_only.join(".git")).unwrap();
        assert!(!is_jj_only_root(&git_only));
    }

    #[test]
    fn git_store_resolves_default_custom_and_empty_git_target() {
        let ws = TempDir::new("default-store");
        let expected = init_fake_store(&ws.path().join(".jj/repo"), Some("git"));
        assert_eq!(git_store(ws.path()).unwrap(), expected);

        let ws2 = TempDir::new("fallback-store");
        let expected2 = init_fake_store(&ws2.path().join(".jj/repo"), None);
        assert_eq!(git_store(ws2.path()).unwrap(), expected2);

        let ws3 = TempDir::new("empty-target");
        let expected3 = init_fake_store(&ws3.path().join(".jj/repo"), Some(""));
        assert_eq!(git_store(ws3.path()).unwrap(), expected3);

        let ws4 = TempDir::new("abs-target");
        let external = ws4.path().join("external.git");
        let expected4 = init_fake_store(
            &ws4.path().join("repo/.jj/repo"),
            Some(&external.to_string_lossy()),
        );
        assert_eq!(git_store(&ws4.path().join("repo")).unwrap(), expected4);
    }

    #[test]
    fn git_store_follows_secondary_workspace_repo_pointer_file() {
        let parent = TempDir::new("secondary-ws");
        let main = parent.path().join("main");
        let ws2 = parent.path().join("ws2");
        let expected = init_fake_store(&main.join(".jj/repo"), Some("git"));

        // Relative pointer (what `jj workspace add ../ws2` writes).
        std::fs::create_dir_all(ws2.join(".jj")).unwrap();
        std::fs::write(ws2.join(".jj/repo"), "../../main/.jj/repo\n").unwrap();
        assert_eq!(git_store(&ws2).unwrap(), expected);

        // Absolute pointer.
        let abs_repo = std::fs::canonicalize(main.join(".jj/repo")).unwrap();
        std::fs::write(ws2.join(".jj/repo"), abs_repo.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(git_store(&ws2).unwrap(), expected);
    }

    #[test]
    fn git_store_rejects_missing_repo_empty_pointer_non_git_backend_and_missing_store() {
        let no_repo = TempDir::new("no-repo");
        std::fs::create_dir_all(no_repo.path().join(".jj")).unwrap();
        let err = git_store(no_repo.path()).unwrap_err();
        assert!(err.contains("without a .jj/repo"), "{err}");

        let empty_ptr = TempDir::new("empty-ptr");
        std::fs::create_dir_all(empty_ptr.path().join(".jj")).unwrap();
        std::fs::write(empty_ptr.path().join(".jj/repo"), "\n").unwrap();
        let err = git_store(empty_ptr.path()).unwrap_err();
        assert!(err.contains("empty .jj/repo pointer"), "{err}");

        let native = TempDir::new("native-backend");
        std::fs::create_dir_all(native.path().join(".jj/repo/store")).unwrap();
        std::fs::write(native.path().join(".jj/repo/store/type"), "native").unwrap();
        let err = git_store(native.path()).unwrap_err();
        assert!(err.contains("native"), "{err}");

        let empty = TempDir::new("missing-git");
        std::fs::create_dir_all(empty.path().join(".jj/repo/store")).unwrap();
        let err = git_store(empty.path()).unwrap_err();
        assert!(err.contains("without a git store"), "{err}");
    }

    #[test]
    fn spawn_error_formats_missing_binary_and_other_io_errors() {
        let not_found = spawn_error(
            "--changed",
            std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"),
        );
        assert!(not_found.contains("`jj` is not installed"), "{not_found}");
        assert!(
            not_found.contains("jj git colocation enable"),
            "{not_found}"
        );

        let denied = spawn_error(
            "--history",
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        );
        assert!(denied.contains("--history: failed to run jj"), "{denied}");
    }

    #[test]
    fn parse_nul_paths_keeps_spaces_brackets_and_skips_empty() {
        let raw = b"src/a.js\0docs/new file [1].js\0\0src/moved.js\0";
        assert_eq!(
            parse_nul_paths(raw),
            vec![
                PathBuf::from("src/a.js"),
                PathBuf::from("docs/new file [1].js"),
                PathBuf::from("src/moved.js"),
            ]
        );
        assert!(parse_nul_paths(b"").is_empty());
    }

    #[test]
    fn parse_single_commit_distinguishes_one_empty_root_and_multiple() {
        let sha = "ed96d75cf70164665cbb7f5c75073dc0beca59a9";
        let sha2 = "78484d11f0e3c18e0c89ec2fe808834569522b93";
        assert_eq!(
            parse_single_commit(&format!("{sha}\n")),
            ResolveCommit::Found(sha.to_string())
        );
        assert!(matches!(
            parse_single_commit("0000000000000000000000000000000000000000\n"),
            ResolveCommit::Missing(_)
        ));
        assert!(matches!(parse_single_commit(""), ResolveCommit::Missing(_)));
        assert_eq!(
            parse_single_commit(&format!("{sha}\n{sha2}\n")),
            ResolveCommit::Ambiguous
        );
    }

    #[test]
    fn parse_annotate_output_keeps_interleaved_authors_truncates_sha_and_skips_bad_lines() {
        let sha_a = "dd400b4e865a7e36a2fb45808687bb006c528e4c";
        let sha_b = "69f9fb8e8e0b1467f2ebaa86d6b7d926790a5208";
        let sha_long = format!("{sha_b}deadbeef");
        let out = format!(
            "{sha_a}\t1704164645\t1\tAlice\r\n\
             {sha_long}\t1704164700\t2\tBob\n\
             {sha_a}\t1704164645\t3\tAlice\n\
             {sha_b}\t1704164700\t4\t\n\
             malformed\n\
             {sha_a}\t1704164645\tnotnum\tAlice\n\
             {sha_a}\t1704164645\t0\tAlice\n\
             \t1704164645\t5\tAlice\n"
        );
        let parsed = parse_annotate_output(&out);
        assert_eq!(parsed.len(), 4);
        assert_eq!(
            parsed[&1],
            (sha_a.to_string(), "Alice".to_string(), 1704164645)
        );
        assert_eq!(
            parsed[&2],
            (sha_b.to_string(), "Bob".to_string(), 1704164700)
        );
        assert_eq!(
            parsed[&3],
            (sha_a.to_string(), "Alice".to_string(), 1704164645)
        );
        assert_eq!(parsed[&4], (sha_b.to_string(), String::new(), 1704164700));
    }
}
