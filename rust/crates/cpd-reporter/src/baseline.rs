// baseline.rs — clone-fingerprint baseline (issue #944, phase 1).
//
// A committed baseline file records fingerprints of accepted clones so CI can
// gate on *new* duplication only. A clone's fingerprint is a hash of the code
// tokens of its two fragments: no whitespace, no comments and nothing of the
// first and last lines outside the clone (#1358). It does not change when the
// lines move, the file is renamed or re-indented, a comment is edited or a
// neighbour on the same line changes, while any code edit inside a duplicated
// fragment gives a new fingerprint.
//
// Fingerprints carry a multiplicity count: removing one instance of a clone
// and adding an identical one elsewhere keeps the count unchanged, while a
// genuinely new occurrence exceeds the recorded count and is marked new.
//
// File format: a sorted map that pretty-prints one fingerprint per line —
// merge-friendly and reviewable in PRs. A baseline `--changed` built from
// HEAD also names that commit (`head`) and the scan it took (`scan`), so it
// is rebuilt when either changes. Version 1 files hold the hashes of the
// whole lines of both fragments (the SARIF `jscpdCloneHash/v1`); they are
// still read, by that hash, until `--update-baseline` writes version 2.

use crate::shared::{FingerprintCache, identity_texts};
use cpd_core::hash::snippet_pair_hash;
use cpd_core::models::{CpdClone, Statistics};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub const BASELINE_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineFile {
    pub version: u32,
    /// The commit the clones were taken from, when `--changed` built the
    /// file from HEAD. `None` in a file `--update-baseline` wrote, which is
    /// used as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// A hash of the paths and options of the scan `--changed` built the
    /// file with: another scan finds other clones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan: Option<String>,
    pub fingerprints: BTreeMap<String, u64>,
}

impl BaselineFile {
    pub fn empty() -> Self {
        Self {
            version: BASELINE_VERSION,
            head: None,
            scan: None,
            fingerprints: BTreeMap::new(),
        }
    }
}

#[derive(Debug)]
pub enum BaselineError {
    /// The baseline file does not exist and `--update-baseline` was not given.
    Missing {
        path: String,
    },
    Io {
        path: String,
        error: std::io::Error,
    },
    Parse {
        path: String,
        error: String,
    },
    UnsupportedVersion {
        path: String,
        version: u32,
    },
}

impl std::fmt::Display for BaselineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { path } => write!(
                f,
                "baseline file {} not found — run with --update-baseline to create it",
                path
            ),
            Self::Io { path, error } => write!(f, "baseline file {}: {}", path, error),
            Self::Parse { path, error } => write!(f, "baseline file {}: {}", path, error),
            Self::UnsupportedVersion { path, version } => write!(
                f,
                "baseline file {}: unsupported version {} (this cpd supports version {}) — regenerate it with --update-baseline",
                path, version, BASELINE_VERSION
            ),
        }
    }
}

impl std::error::Error for BaselineError {}

/// Counts of fingerprint instances added to / removed from the baseline by
/// `--update-baseline` (with multiplicity), for non-silent regeneration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateSummary {
    pub added: u64,
    pub removed: u64,
    /// Total fingerprint instances in the updated baseline.
    pub total: u64,
}

/// Result of applying a baseline to a detection run.
#[derive(Debug, Clone, Copy)]
pub struct BaselineOutcome {
    /// Number of clones marked new (absent from the baseline).
    pub new_clones: u64,
    /// Present when the baseline file was rewritten (`--update-baseline`).
    pub update: Option<UpdateSummary>,
    /// The file read was version 1 and was not rewritten.
    pub old_format: bool,
}

pub fn load(path: &Path) -> Result<BaselineFile, BaselineError> {
    let display = path.display().to_string();
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BaselineError::Missing { path: display });
        }
        Err(e) => {
            return Err(BaselineError::Io {
                path: display,
                error: e,
            });
        }
    };
    let file: BaselineFile = serde_json::from_str(&content).map_err(|e| BaselineError::Parse {
        path: display.clone(),
        error: e.to_string(),
    })?;
    if file.version > BASELINE_VERSION {
        return Err(BaselineError::UnsupportedVersion {
            path: display,
            version: file.version,
        });
    }
    Ok(file)
}

pub fn save(path: &Path, baseline: &BaselineFile) -> Result<(), BaselineError> {
    let display = path.display().to_string();
    // BTreeMap keys serialize sorted; pretty-printing puts one fingerprint per
    // line so baseline diffs stay reviewable and merge conflicts trivial.
    let content = serde_json::to_string_pretty(baseline).map_err(|e| BaselineError::Parse {
        path: display.clone(),
        error: e.to_string(),
    })?;
    // A temporary file renamed into place: a run stopped halfway leaves the
    // old file whole, and a symlink at `path` is replaced, not followed.
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written =
        std::fs::write(&temporary, content + "\n").and_then(|()| std::fs::rename(&temporary, path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        BaselineError::Io {
            path: display,
            error: e,
        }
    })
}

/// Compute one fingerprint per clone, in clone order. Reads fragment spans
/// from disk with a shared per-call file/token cache and hashes their code tokens.
pub fn compute_fingerprints(clones: &[CpdClone]) -> Vec<String> {
    let cache = FingerprintCache::new(clones);
    clones
        .iter()
        .map(|clone| {
            cache
                .clone_pair_hash(clone)
                .unwrap_or_else(|| format!("{:016x}", snippet_pair_hash("", "")))
        })
        .collect()
}

/// The fingerprints of `clones` in the form `baseline` keeps them: `current`
/// (from [`compute_fingerprints`]) for a version 2 file, the hashes of whole
/// lines for a version 1 file, so an old baseline keeps its clones.
pub fn matching_fingerprints(
    clones: &[CpdClone],
    baseline: &BaselineFile,
    current: &[String],
) -> Vec<String> {
    if baseline.version >= BASELINE_VERSION {
        return current.to_vec();
    }
    let mut file_cache: HashMap<String, String> = HashMap::new();
    clones
        .iter()
        .map(|clone| {
            let (a, b) = identity_texts(&mut file_cache, clone).unwrap_or_default();
            format!("{:016x}", snippet_pair_hash(&a, &b))
        })
        .collect()
}

/// Build a baseline from the fingerprints of the current run.
pub fn build(fingerprints: &[String]) -> BaselineFile {
    let mut map: BTreeMap<String, u64> = BTreeMap::new();
    for fp in fingerprints {
        *map.entry(fp.clone()).or_insert(0) += 1;
    }
    BaselineFile {
        version: BASELINE_VERSION,
        head: None,
        scan: None,
        fingerprints: map,
    }
}

/// Mark clones absent from the baseline as new, honoring multiplicity: with N
/// recorded instances of a fingerprint, the first N occurrences (in clone
/// order) stay known and any further occurrence is new. Returns the number of
/// clones marked new.
pub fn mark_new(clones: &mut [CpdClone], fingerprints: &[String], baseline: &BaselineFile) -> u64 {
    mark_new_first(clones, fingerprints, baseline, &vec![false; clones.len()])
}

/// [`mark_new`], where the clones `first` picks take the new marks of their
/// fingerprint before the others do. `--changed` picks the clones of the
/// changed files: of three copies where HEAD had two, the new one is the
/// copy in a changed file, whatever the clone order.
pub fn mark_new_first(
    clones: &mut [CpdClone],
    fingerprints: &[String],
    baseline: &BaselineFile,
    first: &[bool],
) -> u64 {
    debug_assert_eq!(clones.len(), fingerprints.len());
    debug_assert_eq!(clones.len(), first.len());
    // How many occurrences of each fingerprint the baseline has no room for.
    let mut excess: HashMap<&str, u64> = HashMap::new();
    for fp in fingerprints {
        *excess.entry(fp.as_str()).or_insert(0) += 1;
    }
    for (fp, count) in excess.iter_mut() {
        let allowed = baseline.fingerprints.get(*fp).copied().unwrap_or(0);
        *count = count.saturating_sub(allowed);
    }
    // The last occurrences are the new ones, those `first` picks before.
    let mut new_count = 0u64;
    for picked in [true, false] {
        for index in (0..clones.len()).rev().filter(|&i| first[i] == picked) {
            if let Some(left) = excess.get_mut(fingerprints[index].as_str())
                && *left > 0
            {
                *left -= 1;
                clones[index].is_new = true;
                new_count += 1;
            }
        }
    }
    new_count
}

/// Fill `newClones` / `newDuplicatedLines` on the total and per-format stat
/// rows from the `is_new` markers. Line counting mirrors `duplicated_lines`
/// in cpd-finder statistics (fragment A end line minus start line).
pub fn apply_to_stats(clones: &[CpdClone], stats: &mut Statistics) {
    stats.total.new_clones = 0;
    stats.total.new_duplicated_lines = 0;
    for row in stats.formats.values_mut() {
        row.new_clones = 0;
        row.new_duplicated_lines = 0;
    }
    for clone in clones.iter().filter(|c| c.is_new) {
        let lines = clone
            .fragment_a
            .end
            .line
            .saturating_sub(clone.fragment_a.start.line) as u64;
        stats.total.new_clones += 1;
        stats.total.new_duplicated_lines += lines;
        if let Some(row) = stats.formats.get_mut(&clone.format) {
            row.new_clones += 1;
            row.new_duplicated_lines += lines;
        }
    }
}

/// Instance-level added/removed counts between two baselines (with multiplicity).
pub fn diff(old: &BaselineFile, new: &BaselineFile) -> UpdateSummary {
    let mut added = 0u64;
    let mut removed = 0u64;
    for (fp, &new_count) in &new.fingerprints {
        let old_count = old.fingerprints.get(fp).copied().unwrap_or(0);
        added += new_count.saturating_sub(old_count);
    }
    for (fp, &old_count) in &old.fingerprints {
        let new_count = new.fingerprints.get(fp).copied().unwrap_or(0);
        removed += old_count.saturating_sub(new_count);
    }
    UpdateSummary {
        added,
        removed,
        total: new.fingerprints.values().sum(),
    }
}

/// Apply an in-memory baseline to a detection run: mark new clones and fill
/// the new-clone statistics. Used by `--baseline-from-ref`, where the baseline
/// is built from the base ref's tree instead of loaded from a file. Returns
/// the number of clones marked new.
pub fn apply_in_memory(
    clones: &mut [CpdClone],
    stats: &mut Statistics,
    baseline: &BaselineFile,
) -> u64 {
    let fingerprints = compute_fingerprints(clones);
    let matching = matching_fingerprints(clones, baseline, &fingerprints);
    let new_clones = mark_new(clones, &matching, baseline);
    apply_to_stats(clones, stats);
    new_clones
}

/// Apply the baseline at `path` to a detection run: mark new clones, fill the
/// new-clone statistics, and — when `update` is set — rewrite the baseline
/// from the current run (creating it if missing) and report what changed.
pub fn apply(
    clones: &mut [CpdClone],
    stats: &mut Statistics,
    path: &Path,
    update: bool,
) -> Result<BaselineOutcome, BaselineError> {
    let old = match load(path) {
        Ok(file) => file,
        Err(BaselineError::Missing { .. }) if update => BaselineFile::empty(),
        Err(e) => return Err(e),
    };

    let fingerprints = compute_fingerprints(clones);
    let matching = matching_fingerprints(clones, &old, &fingerprints);
    let new_clones = mark_new(clones, &matching, &old);
    apply_to_stats(clones, stats);

    let update_summary = if update {
        save(path, &build(&fingerprints))?;
        // Counted by the hash the old file keeps, so a version 1 file
        // rewritten as version 2 adds and removes only what really changed.
        Some(diff(&old, &build(&matching)))
    } else {
        None
    };

    Ok(BaselineOutcome {
        new_clones,
        update: update_summary,
        old_format: !update && old.version < BASELINE_VERSION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::fixtures::{make_clone_with_lines, one_clone_stats, tmp_dir};
    use cpd_core::models::CpdClone;

    /// Two files whose lines 1-10 are identical, so a clone spanning them has
    /// real on-disk snippets to fingerprint.
    fn make_real_clone(dir: &std::path::Path, name_a: &str, name_b: &str) -> CpdClone {
        let body: String = (1..=10)
            .map(|i| format!("const value{} = compute({});\n", i, i))
            .collect();
        let path_a = dir.join(name_a);
        let path_b = dir.join(name_b);
        std::fs::write(&path_a, &body).unwrap();
        std::fs::write(&path_b, &body).unwrap();
        make_clone_with_lines(
            path_a.to_str().unwrap(),
            path_b.to_str().unwrap(),
            1,
            10,
            50,
        )
    }

    #[test]
    fn fingerprint_is_stable_across_fragment_order() {
        let dir = tmp_dir("baseline-fp");
        let clone = make_real_clone(&dir, "a.js", "b.js");
        let mut swapped = clone.clone();
        std::mem::swap(&mut swapped.fragment_a, &mut swapped.fragment_b);
        let fps = compute_fingerprints(&[clone, swapped]);
        assert_eq!(fps[0], fps[1], "fragment order must not change fingerprint");
        assert_eq!(fps[0].len(), 16, "fingerprint is 16 hex chars");
    }

    #[test]
    fn mark_new_flags_clones_absent_from_baseline() {
        let dir = tmp_dir("baseline-mark");
        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let fps = compute_fingerprints(&clones);
        let known = build(&fps);

        let count = mark_new(&mut clones, &fps, &known);
        assert_eq!(count, 0);
        assert!(!clones[0].is_new);

        let count = mark_new(&mut clones, &fps, &BaselineFile::empty());
        assert_eq!(count, 1);
        assert!(clones[0].is_new);
    }

    #[test]
    fn mark_new_honors_multiplicity() {
        let dir = tmp_dir("baseline-mult");
        let clone = make_real_clone(&dir, "a.js", "b.js");
        // Baseline knows ONE instance; the current run has two identical ones.
        let one = compute_fingerprints(std::slice::from_ref(&clone));
        let known = build(&one);

        let mut clones = vec![clone.clone(), clone];
        let fps = compute_fingerprints(&clones);
        let count = mark_new(&mut clones, &fps, &known);
        assert_eq!(count, 1, "second identical instance must be new");
        assert!(!clones[0].is_new);
        assert!(clones[1].is_new);
    }

    #[test]
    fn apply_to_stats_fills_total_and_format_rows() {
        let dir = tmp_dir("baseline-stats");
        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        clones[0].is_new = true;
        let mut stats = one_clone_stats();
        apply_to_stats(&clones, &mut stats);
        assert_eq!(stats.total.new_clones, 1);
        assert_eq!(stats.total.new_duplicated_lines, 9);
        assert_eq!(stats.formats["javascript"].new_clones, 1);
        assert_eq!(stats.formats["javascript"].new_duplicated_lines, 9);
    }

    #[test]
    fn diff_counts_added_and_removed_with_multiplicity() {
        let old = build(&["aa".into(), "aa".into(), "bb".into()]);
        let new = build(&["aa".into(), "cc".into()]);
        let summary = diff(&old, &new);
        assert_eq!(summary.added, 1, "cc is added");
        assert_eq!(summary.removed, 2, "one aa instance and bb are removed");
        assert_eq!(summary.total, 2);
    }

    #[test]
    fn save_load_roundtrip_and_line_per_fingerprint() {
        let dir = tmp_dir("baseline-io");
        let path = dir.join("baseline.json");
        let baseline = build(&["cafe".into(), "beef".into(), "cafe".into()]);
        save(&path, &baseline).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, baseline);
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("\"beef\": 1"));
        assert!(content.contains("\"cafe\": 2"));
        let beef = content.find("\"beef\"").unwrap();
        let cafe = content.find("\"cafe\"").unwrap();
        assert!(beef < cafe, "fingerprints serialize sorted");
        assert!(content.ends_with("}\n"));
    }

    #[test]
    fn load_missing_file_is_missing_error() {
        let dir = tmp_dir("baseline-missing");
        let err = load(&dir.join("nope.json")).unwrap_err();
        assert!(matches!(err, BaselineError::Missing { .. }));
        assert!(err.to_string().contains("--update-baseline"));
    }

    #[test]
    fn load_rejects_unsupported_version() {
        let dir = tmp_dir("baseline-version");
        let path = dir.join("baseline.json");
        std::fs::write(&path, r#"{"version": 99, "fingerprints": {}}"#).unwrap();
        let err = load(&path).unwrap_err();
        assert!(matches!(
            err,
            BaselineError::UnsupportedVersion { version: 99, .. }
        ));
    }

    #[test]
    fn the_picked_clones_take_the_new_marks_first() {
        let dir = tmp_dir("baseline-first");
        let mut clones = vec![
            make_real_clone(&dir, "a.js", "b.js"),
            make_real_clone(&dir, "a.js", "c.js"),
            make_real_clone(&dir, "d.js", "e.js"),
        ];
        let fingerprints = compute_fingerprints(&clones);
        // Three clones of one fingerprint, one known: without a pick the
        // last two are new, with a pick the picked one and the last are.
        let baseline = build(&fingerprints[..1]);
        let mut plain = clones.clone();
        assert_eq!(mark_new(&mut plain, &fingerprints, &baseline), 2);
        assert_eq!(
            plain.iter().map(|c| c.is_new).collect::<Vec<_>>(),
            [false, true, true]
        );
        let picked = mark_new_first(&mut clones, &fingerprints, &baseline, &[true, false, false]);
        assert_eq!(picked, 2);
        assert_eq!(
            clones.iter().map(|c| c.is_new).collect::<Vec<_>>(),
            [true, false, true]
        );
    }

    #[test]
    fn a_save_leaves_no_temporary_file_and_replaces_a_symlink() {
        let dir = tmp_dir("baseline-atomic");
        let path = dir.join("baseline.json");
        save(&path, &build(&["cafe".to_string()])).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["baseline.json"]);
        #[cfg(unix)]
        {
            let target = dir.join("elsewhere.json");
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&target, &path).unwrap();
            save(&path, &build(&["beef".to_string()])).unwrap();
            assert!(!target.exists(), "the link's target is not written");
            assert!(!std::fs::symlink_metadata(&path).unwrap().is_symlink());
        }
    }

    #[test]
    fn the_head_commit_is_kept_and_left_out_when_there_is_none() {
        let dir = tmp_dir("baseline-head");
        let path = dir.join("baseline.json");
        let mut baseline = build(&["cafe".to_string()]);
        save(&path, &baseline).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("head"));
        assert_eq!(load(&path).unwrap().head, None);

        baseline.head = Some("0123abcd".to_string());
        baseline.scan = Some("feed".to_string());
        save(&path, &baseline).unwrap();
        assert_eq!(load(&path).unwrap(), baseline);
    }

    #[test]
    fn load_rejects_malformed_json() {
        let dir = tmp_dir("baseline-parse");
        let path = dir.join("baseline.json");
        std::fs::write(&path, "{not json").unwrap();
        assert!(matches!(
            load(&path).unwrap_err(),
            BaselineError::Parse { .. }
        ));
    }

    #[test]
    fn apply_update_creates_baseline_and_reports_counts() {
        let dir = tmp_dir("baseline-apply");
        let path = dir.join("baseline.json");
        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let mut stats = one_clone_stats();

        // First run with --update-baseline: file created, clone is new
        // relative to the (empty) previous state.
        let outcome = apply(&mut clones, &mut stats, &path, true).unwrap();
        assert_eq!(outcome.new_clones, 1);
        let summary = outcome.update.unwrap();
        assert_eq!(summary.added, 1);
        assert_eq!(summary.removed, 0);
        assert_eq!(summary.total, 1);

        // Second run against the recorded baseline: nothing new.
        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let mut stats = one_clone_stats();
        let outcome = apply(&mut clones, &mut stats, &path, false).unwrap();
        assert_eq!(outcome.new_clones, 0);
        assert!(outcome.update.is_none());
        assert!(!clones[0].is_new);
        assert_eq!(stats.total.new_clones, 0);
    }

    #[test]
    fn apply_in_memory_marks_and_fills_stats() {
        let dir = tmp_dir("baseline-mem");
        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let mut stats = one_clone_stats();
        let new_count = apply_in_memory(&mut clones, &mut stats, &BaselineFile::empty());
        assert_eq!(new_count, 1);
        assert!(clones[0].is_new);
        assert_eq!(stats.total.new_clones, 1);

        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let known = build(&compute_fingerprints(&clones));
        let mut stats = one_clone_stats();
        let new_count = apply_in_memory(&mut clones, &mut stats, &known);
        assert_eq!(new_count, 0);
        assert!(!clones[0].is_new);
        assert_eq!(stats.total.new_clones, 0);
    }

    #[test]
    fn a_version_1_file_keeps_its_clones_and_update_writes_version_2() {
        let dir = tmp_dir("baseline-v1");
        let path = dir.join("baseline.json");
        let clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        // What jscpd 5.4.3 wrote: the hash of the whole lines of both copies.
        let mut old = build(&matching_fingerprints(
            &clones,
            &BaselineFile {
                version: 1,
                ..BaselineFile::empty()
            },
            &[],
        ));
        old.version = 1;
        save(&path, &old).unwrap();
        assert_ne!(old, build(&compute_fingerprints(&clones)));

        let mut clones = vec![make_real_clone(&dir, "a.js", "b.js")];
        let outcome = apply(&mut clones, &mut one_clone_stats(), &path, false).unwrap();
        assert_eq!(outcome.new_clones, 0);
        assert!(outcome.old_format);

        let outcome = apply(&mut clones, &mut one_clone_stats(), &path, true).unwrap();
        let summary = outcome.update.unwrap();
        assert_eq!((summary.added, summary.removed, summary.total), (0, 0, 1));
        assert!(!outcome.old_format);
        let written = load(&path).unwrap();
        assert_eq!(written.version, BASELINE_VERSION);
        assert_eq!(written, build(&compute_fingerprints(&clones)));
    }

    #[test]
    fn apply_without_update_on_missing_file_errors() {
        let dir = tmp_dir("baseline-apply-missing");
        let mut clones: Vec<CpdClone> = vec![];
        let mut stats = one_clone_stats();
        let err = apply(&mut clones, &mut stats, &dir.join("nope.json"), false).unwrap_err();
        assert!(matches!(err, BaselineError::Missing { .. }));
    }

    #[test]
    fn fingerprint_ignores_whitespace_comments_crlf_and_outer_line_tokens() {
        use cpd_core::models::{Fragment, Location};

        let dir = tmp_dir("baseline-token-fp");
        let make_span_clone = |name_a: &str,
                               body_a: &str,
                               range_a: (usize, usize),
                               name_b: &str,
                               body_b: &str,
                               range_b: (usize, usize)| {
            let path_a = dir.join(name_a);
            let path_b = dir.join(name_b);
            std::fs::write(&path_a, body_a).unwrap();
            std::fs::write(&path_b, body_b).unwrap();
            let loc = |content: &str, off: usize| {
                let prefix = &content[..off];
                let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
                let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
                Location::new(line, (off - line_start) as u32, off as u32)
            };
            let frag_a = Fragment::new(
                path_a.to_string_lossy().into_owned(),
                loc(body_a, range_a.0),
                loc(body_a, range_a.1),
                [0, 10],
            );
            let frag_b = Fragment::new(
                path_b.to_string_lossy().into_owned(),
                loc(body_b, range_b.0),
                loc(body_b, range_b.1),
                [0, 10],
            );
            CpdClone::exact("typescript", frag_a, frag_b, 20)
        };

        let base_a = "function leadA(x: number) { return x + 1; } const v = a + b;\nconst w = v * 2; y.trim();\n";
        let base_b = "function leadB(z: number) { return z + 9; } const v = a + b;\nconst w = v * 2; q.slice(0);\n";
        let start_a = base_a.find('}').unwrap();
        let end_a = base_a.find(" y.trim").unwrap();
        let start_b = base_b.find('}').unwrap();
        let end_b = base_b.find(" q.slice").unwrap();
        let base_clone = make_span_clone(
            "a1.ts",
            base_a,
            (start_a, end_a),
            "b1.ts",
            base_b,
            (start_b, end_b),
        );

        // Same clone tokens with outer edits, re-indentation, comments, and CRLF.
        let edited_a = "function leadA(x: number) { return x + 2; }   const v = a + b; // note\r\n    /* block */ const w = v * 2; y.trimEnd();\r\n";
        let edited_b = "function leadB(z: number) { return z + 9; } const v = a + b;\r\n\tconst w = v * 2; q.slice(0);\r\n";
        let e_start_a = edited_a.find('}').unwrap();
        let e_end_a = edited_a.find(" y.trimEnd").unwrap();
        let e_start_b = edited_b.find('}').unwrap();
        let e_end_b = edited_b.find(" q.slice").unwrap();
        let edited_clone = make_span_clone(
            "a2.ts",
            edited_a,
            (e_start_a, e_end_a),
            "b2.ts",
            edited_b,
            (e_start_b, e_end_b),
        );

        // Real code change inside the clone must produce a different fingerprint.
        let changed_a = "function leadA(x: number) { return x + 1; } const v = a - b;\nconst w = v * 2; y.trim();\n";
        let c_start_a = changed_a.find('}').unwrap();
        let c_end_a = changed_a.find(" y.trim").unwrap();
        let changed_clone = make_span_clone(
            "a3.ts",
            changed_a,
            (c_start_a, c_end_a),
            "b3.ts",
            base_b,
            (start_b, end_b),
        );

        let fps = compute_fingerprints(&[base_clone, edited_clone, changed_clone]);
        assert_eq!(
            fps[0], fps[1],
            "outer edits, whitespace, comments and CRLF must keep the fingerprint stable"
        );
        assert_ne!(
            fps[0], fps[2],
            "real token change inside clone must change the fingerprint"
        );
    }
}
