use cpd_core::models::{BlameEntry, CpdClone};
use cpd_core::paths::resolve_fragment_path;
use std::collections::HashMap;
use std::path::Path;

pub type BlameMap = HashMap<String, HashMap<u32, (String, String, i64)>>;

fn blame_file(file_path: &str, repo_root: &Path) -> Option<HashMap<u32, (String, String, i64)>> {
    let absolute = std::path::Path::new(file_path).canonicalize().ok()?;
    let relative = absolute.strip_prefix(repo_root.canonicalize().ok()?).ok()?;

    let output = crate::git::command(repo_root)
        .args(["blame", "--porcelain", "--", &relative.to_string_lossy()])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut result: HashMap<u32, (String, String, i64)> = HashMap::new();

    let mut sha = String::new();
    let mut author = String::new();
    let mut timestamp: i64 = 0;
    let mut result_line: u32 = 0;

    for line in stdout.lines() {
        if line.starts_with('\t') {
            if !sha.is_empty() && result_line > 0 {
                result.insert(result_line, (sha.clone(), author.clone(), timestamp));
            }
        } else if let Some(rest) = line.strip_prefix("author ") {
            author = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("author-time ") {
            timestamp = rest.parse().unwrap_or(0);
        } else if line.starts_with("summary ")
            || line.starts_with("author-mail")
            || line.starts_with("author-tz")
            || line.starts_with("committer")
            || line.starts_with("previous")
            || line.starts_with("filename")
        {
            // skip metadata lines
        } else {
            let parts: Vec<&str> = line.splitn(4, ' ').collect();
            if parts.len() >= 3 {
                sha = parts[0].to_string();
                if sha.len() > 40 {
                    sha.truncate(40);
                }
                result_line = parts[2].parse().unwrap_or(0);
            }
        }
    }

    Some(result)
}

fn blame_file_jj(
    file_path: &str,
    workspace_root: &Path,
    canon_root: &Path,
) -> Option<HashMap<u32, (String, String, i64)>> {
    let absolute = std::path::Path::new(file_path).canonicalize().ok()?;
    let relative = absolute.strip_prefix(canon_root).ok()?;
    crate::jj::annotate_file(workspace_root, relative)
}

/// Enrich clone fragments using `jj file annotate` in a non-colocated `jj`
/// workspace. Snapshots the working copy once before annotating files.
pub fn enrich_jj(
    clones: &mut [CpdClone],
    workspace_root: &Path,
) -> Result<BlameMap, std::io::Error> {
    if clones.is_empty() {
        return Ok(HashMap::new());
    }
    crate::jj::snapshot(workspace_root)?;
    let canon_root = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    Ok(enrich_with(clones, |resolved| {
        blame_file_jj(resolved, workspace_root, &canon_root)
    }))
}

/// Enrich clone fragments with git (or non-colocated jj) blame data.
/// Uses `git blame --porcelain` for git repositories and `jj file annotate`
/// for non-colocated jj workspaces.
/// Safe to call on non-VCS directories (returns empty BlameMap).
/// Returns a BlameMap with per-file per-line blame data for use by reporters.
pub fn enrich(clones: &mut [CpdClone], repo_root: &Path) -> BlameMap {
    if crate::jj::is_jj_only_root(repo_root) {
        return enrich_jj(clones, repo_root).unwrap_or_default();
    }
    if crate::git::command(repo_root)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_err()
    {
        return HashMap::new();
    }
    enrich_with(clones, |resolved| blame_file(resolved, repo_root))
}

fn enrich_with(
    clones: &mut [CpdClone],
    mut blame_one: impl FnMut(&str) -> Option<HashMap<u32, (String, String, i64)>>,
) -> BlameMap {
    let mut files_to_blame: BlameMap = HashMap::new();

    for clone in clones.iter() {
        for frag in [&clone.fragment_a, &clone.fragment_b] {
            // Key the map by the resolved path (source_root + cleaned
            // source_id): with multiple scan roots the same relative
            // source_id can name different files, so the cleaned id alone
            // is not a unique key. Reporters look up by the same resolution.
            let resolved = resolve_fragment_path(frag);
            if files_to_blame.contains_key(&resolved) {
                continue;
            }
            let blame_data = blame_one(&resolved).unwrap_or_default();
            files_to_blame.insert(resolved, blame_data);
        }
    }

    for clone in clones.iter_mut() {
        for frag in [&mut clone.fragment_a, &mut clone.fragment_b] {
            let resolved = resolve_fragment_path(frag);
            if let Some(blame_data) = files_to_blame.get(&resolved) {
                let line = frag.start.line;
                if let Some((sha, author, timestamp)) = blame_data.get(&line) {
                    frag.blame = Some(BlameEntry {
                        commit_sha: sha.clone(),
                        author: author.clone(),
                        timestamp: *timestamp,
                    });
                }
            }
        }
    }

    files_to_blame
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::{CpdClone, Fragment, Location};
    use cpd_core::paths::clean_source_id;

    // Blame read from a real repository is checked in
    // tests/blame_git_integration.rs.

    fn make_clone(source_id: &str, start_line: u32) -> CpdClone {
        let loc = Location {
            line: start_line,
            column: 0,
            offset: 0,
        };
        let frag = Fragment {
            source_id: source_id.to_string(),
            source_root: None,
            start: loc.clone(),
            end: loc,
            range: [0, 10],
            blame: None,
        };
        CpdClone::exact("rust".to_string(), frag.clone(), frag, 20)
    }

    #[test]
    fn multi_root_same_source_id_gets_distinct_keys() {
        // Two scan roots both containing src/a.js: the map must not collapse
        // them onto one key, or the second root inherits the first's blame.
        let mut clone = make_clone("src/a.js", 1);
        clone.fragment_a.source_root = Some("/nonexistent/alpha".to_string());
        clone.fragment_b.source_root = Some("/nonexistent/beta".to_string());
        let mut clones = vec![clone];
        let map = enrich(&mut clones, Path::new("/tmp"));
        assert_eq!(
            map.len(),
            2,
            "same source_id under two roots must produce two blame entries"
        );
    }

    #[test]
    fn clean_source_id_strips_format_suffix() {
        assert_eq!(clean_source_id("file.md:markdown"), "file.md");
        assert_eq!(clean_source_id("file.rs"), "file.rs");
        assert_eq!(
            clean_source_id("path/to/file.tsx:typescript"),
            "path/to/file.tsx"
        );
    }
}
