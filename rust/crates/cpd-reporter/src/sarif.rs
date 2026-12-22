// sarif.rs
// SARIF 2.1.0 reporter: writes jscpd-report.sarif.

use crate::context::ReportContext;
use crate::reporter::{Reporter, ReporterError, ReporterOptions};
use crate::rules::{self, rule_id};
use crate::shared::{Style, clean_source_id, clone_pair_hash, print_saved_report};
use cpd_core::models::CpdClone;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// The description of each rule: `(id, short, full)`, in the order the
/// driver declares them.
const RULES: [(&str, &str, &str); 5] = [
    (
        rules::DUPLICATE,
        "Duplicated code detected",
        "Duplicate sections of code increase the risk of development errors, especially if fixes are made to one code block but not the other. Duplicates that share the same abstractions should be refactored into reusable helper methods as an application of the Don't Repeat Yourself principle.",
    ),
    (
        rules::RENAMED,
        "Renamed duplicate code detected",
        "Code blocks that are identical after renaming identifiers, literals or annotations (Type-2 clones). They carry the same maintenance risk as exact duplicates and usually indicate a missing abstraction.",
    ),
    (
        rules::SIMILAR,
        "Similar code detected",
        "Code blocks that match except for a few inserted, removed or changed lines (Type-3 clones): exact matches merged across a gap of at most --max-gap-lines lines. The similarity property holds the matched tokens over the merged span.",
    ),
    (
        rules::SIMILAR_FUNCTION,
        "Functions with a similar structure detected",
        "Functions and methods whose normalized syntax trees share at least --similarity of their subtrees (Type-3 clones found by structure rather than by a token run). The names of the functions and methods they call and their operators count; local names, field names and literals do not, as long as each name stands for one name on the other side. The similarity property holds the Jaccard index of the two trees' subtree fingerprints, and the nodes property the size of each tree.",
    ),
    (
        rules::SEMANTIC,
        "Semantically similar code detected",
        "Functions that appear to do the same thing written differently, possibly in different languages (Type-4 clones, --semantic, experimental). Found by comparing embeddings of the functions' code: each function is the other's closest match and their cosine similarity, held in the similarity property, reaches the configured threshold. Review before refactoring; an embedding model can pair functions that are related without being duplicates.",
    ),
];

fn rule_json(id: &str, short: &str, full: &str) -> Value {
    json!({
        "id": id,
        "name": id,
        "shortDescription": { "text": short },
        "fullDescription": { "text": full },
        "defaultConfiguration": { "enabled": true, "level": "warning" },
        "helpUri": "https://github.com/kucherenko/jscpd/",
        "properties": { "tags": [ "quality" ], "problem.severity": "warning" }
    })
}

pub struct SarifReporter {
    blame: bool,
    style: Style,
    tool_version: String,
    error_tokens: Option<u32>,
    threshold: Option<f64>,
    /// `--report-name` with this report's extension.
    file_name: String,
    /// The folder URIs start from when a scan path lies inside it, from
    /// [`ReporterOptions::sarif_root`]. GitHub code scanning reads a relative
    /// URI from the repository root, so `jscpd ./src` must write `src/a.ts`,
    /// not `a.ts`.
    base: Option<PathBuf>,
}

impl SarifReporter {
    pub fn new(opts: &ReporterOptions) -> Self {
        Self {
            blame: opts.blame,
            style: Style::new(opts.no_colors),
            tool_version: opts.tool_version.clone(),
            error_tokens: opts.sarif_error_tokens,
            threshold: opts.threshold,
            file_name: opts.report_file("sarif"),
            base: opts.sarif_root.clone(),
        }
    }

    /// The root a fragment's URI starts from and the URI itself: the scan
    /// path's folder under `base` followed by the file's path, when the scan
    /// path lies inside `base`; the scan path and the file's path otherwise.
    fn artifact_uri(&self, frag: &cpd_core::models::Fragment) -> (Option<String>, String) {
        let uri = clean_source_id(&frag.source_id).to_string();
        let Some(root) = &frag.source_root else {
            return (None, uri);
        };
        let inside = self
            .base
            .as_ref()
            .and_then(|base| Some((base, Path::new(root).strip_prefix(base).ok()?)));
        match inside {
            Some((base, folder)) => {
                let mut parts: Vec<String> = folder
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                parts.push(uri);
                (Some(base.to_string_lossy().into_owned()), parts.join("/"))
            }
            None => (Some(root.clone()), uri),
        }
    }

    /// Severity for one clone: "error" when the clone is new relative to the
    /// baseline, when it reaches the configured token cutoff, or when the run
    /// as a whole exceeded the duplication threshold (`over_threshold` — same
    /// strictly-greater comparison the ThresholdReporter fails the build
    /// with); "warning" otherwise.
    /// `path:line` for a message, with the whole path the URI is made from:
    /// basenames like mod.rs or index.ts are ambiguous.
    fn file_and_line(&self, frag: &cpd_core::models::Fragment) -> String {
        format!("{}:{}", self.artifact_uri(frag).1, frag.start.line)
    }

    fn level(&self, clone: &CpdClone, over_threshold: bool) -> &'static str {
        if over_threshold || clone.is_new {
            return "error";
        }
        match self.error_tokens {
            Some(cutoff) if clone.token_count >= cutoff => "error",
            _ => "warning",
        }
    }
}

/// A scan root as the `file:` URI of a folder, with the trailing slash
/// SARIF wants in `originalUriBaseIds`: `/repo` is `file:///repo/`, and on
/// Windows `C:\repo` and its canonical form `\\?\C:\repo` are
/// `file:///C:/repo/`, a share `\\server\x` or `\\?\UNC\server\x` is
/// `file://server/x/`.
fn folder_file_uri(root: &str) -> String {
    let path = root.replace('\\', "/");
    let path = if let Some(share) = path.strip_prefix("//?/UNC/") {
        format!("//{share}")
    } else if let Some(local) = path.strip_prefix("//?/") {
        local.to_string()
    } else {
        path
    };
    let path = uri_path(&path);
    let mut uri = if let Some(share) = path.strip_prefix("//") {
        format!("file://{share}")
    } else if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    };
    if !uri.ends_with('/') {
        uri.push('/');
    }
    uri
}

fn make_region(frag: &cpd_core::models::Fragment) -> Value {
    json!({
        "startLine": frag.start.line,
        "startColumn": frag.start.column + 1,
        "endLine": frag.end.line,
        "endColumn": frag.end.column + 1,
    })
}

/// A path as SARIF's `artifactLocation.uri`: the bytes a URI cannot carry as
/// they are (RFC 3986), `#`, `?` and `%` among them, are percent-encoded.
fn uri_path(path: &str) -> String {
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    let mut uri = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

impl Reporter for SarifReporter {
    fn name(&self) -> &str {
        "sarif"
    }

    fn report(
        &self,
        clones: &[CpdClone],
        ctx: &ReportContext,
        output_dir: &Path,
    ) -> Result<(), ReporterError> {
        fs::create_dir_all(output_dir)?;
        let path = output_dir.join(&self.file_name);

        let over_threshold = self
            .threshold
            .is_some_and(|t| ctx.stats.total.percentage > t);

        // Artifact identity: (URI root, URI) so that the same relative path
        // under two scan roots outside `base` gets distinct artifact entries.
        let mut seen_artifacts: Vec<(Option<String>, String)> = Vec::new();
        let mut root_to_base_id: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        // `%SRCROOT%` is the folder URIs start from; scan paths outside it
        // get `%SRCROOT1%`, `%SRCROOT2%`, ... When no URI starts there, the
        // first scan path seen gets `%SRCROOT%`.
        let base_root = self
            .base
            .as_ref()
            .map(|b| b.to_string_lossy().into_owned())
            .filter(|base| {
                clones
                    .iter()
                    .flat_map(|c| [&c.fragment_a, &c.fragment_b])
                    .any(|f| self.artifact_uri(f).0.as_ref() == Some(base))
            });

        let make_artifact_loc = |frag: &cpd_core::models::Fragment,
                                 seen: &mut Vec<(Option<String>, String)>,
                                 roots: &mut std::collections::HashMap<String, String>|
         -> Value {
            let (root, uri) = self.artifact_uri(frag);
            let key = (root.clone(), uri.clone());
            let idx = match seen.iter().position(|k| *k == key) {
                Some(i) => i,
                None => {
                    seen.push(key);
                    seen.len() - 1
                }
            };
            let mut loc = json!({ "uri": uri_path(&uri), "index": idx });
            if let Some(root) = root {
                let is_base = match &base_root {
                    Some(base) => *base == root,
                    None => roots.is_empty(),
                };
                let others = roots.values().filter(|id| *id != "%SRCROOT%").count();
                let base_id = roots
                    .entry(root)
                    .or_insert_with(|| match is_base {
                        true => "%SRCROOT%".to_string(),
                        false => format!("%SRCROOT{}%", others + 1),
                    })
                    .clone();
                loc["uriBaseId"] = json!(base_id);
            }
            loc
        };
        let mut file_cache: HashMap<String, String> = HashMap::new();

        let results: Vec<Value> = clones.iter().map(|clone| {
            let loc_a = make_artifact_loc(&clone.fragment_a, &mut seen_artifacts, &mut root_to_base_id);
            let loc_b = make_artifact_loc(&clone.fragment_b, &mut seen_artifacts, &mut root_to_base_id);

            let clone_hash = clone_pair_hash(&mut file_cache, clone);
            let mut props = json!({
                "token_count": clone.token_count,
            });
            if let Some(similarity) = clone.similarity_rounded() {
                props["similarity"] = json!(similarity);
            }
            if let Some(method) = clone.similarity_method {
                props["similarity_method"] = json!(method.as_str());
            }
            if let Some(structure) = &clone.structure {
                props["nodes"] = json!(structure.nodes);
            }
            if let Some(hash) = &clone_hash {
                props["clone_hash"] = json!(hash);
            }
            if self.blame
                && let Some(blame) = &clone.fragment_a.blame {
                    props["blame"] = json!({
                        "sha": blame.commit_sha,
                        "author": blame.author,
                        "timestamp": blame.timestamp,
                    });
                }

            let mut result = json!({
                "ruleId": rule_id(clone),
                "level": self.level(clone, over_threshold),
                // The embedded link [text](0) references relatedLocations id 0 —
                // GitHub code scanning only surfaces related locations that the
                // primary message links to this way.
                "message": { "text": format!(
                    "Duplicated code block ({} tokens), duplicated at [{}](0)",
                    clone.token_count,
                    self.file_and_line(&clone.fragment_b)
                ) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": loc_a,
                        "region": make_region(&clone.fragment_a),
                    }
                }],
                "relatedLocations": [{
                    "id": 0,
                    "message": { "text": format!("Duplicated at {}", self.file_and_line(&clone.fragment_b)) },
                    "physicalLocation": {
                        "artifactLocation": loc_b,
                        "region": make_region(&clone.fragment_b),
                    }
                }],
                "properties": props,
            });
            // GitHub code scanning and other SARIF consumers use partialFingerprints
            // for result identity across runs; the properties bag alone is opaque to them.
            if let Some(hash) = clone_hash {
                result["partialFingerprints"] = json!({ "jscpdCloneHash/v1": hash });
            }
            result
        }).collect();

        let artifacts: Vec<Value> = seen_artifacts
            .iter()
            .map(|(root, uri)| {
                let mut loc = json!({ "uri": uri_path(uri) });
                if let Some(root) = root
                    && let Some(base_id) = root_to_base_id.get(root)
                {
                    loc["uriBaseId"] = json!(base_id);
                }
                json!({ "location": loc })
            })
            .collect();

        let mut original_uri_base_ids = json!({});
        for (root, base_id) in &root_to_base_id {
            original_uri_base_ids[base_id] = json!({ "uri": folder_file_uri(root) });
        }

        // The duplicate-code rule is always declared; the others only when a
        // clone references them, so default runs keep their single-rule driver.
        let rules: Vec<Value> = RULES
            .iter()
            .filter(|(id, _, _)| {
                *id == rules::DUPLICATE || clones.iter().any(|c| rule_id(c) == *id)
            })
            .map(|(id, short, full)| rule_json(id, short, full))
            .collect();
        let mut run = json!({
            "tool": {
                "driver": {
                    "name": "jscpd",
                    "version": self.tool_version,
                    "informationUri": "https://github.com/kucherenko/jscpd/",
                    "rules": rules
                }
            },
            "artifacts": artifacts,
            "results": results,
        });
        if !root_to_base_id.is_empty() {
            run["originalUriBaseIds"] = original_uri_base_ids;
        }

        let sarif = json!({
            "version": "2.1.0",
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "runs": [run]
        });

        let content = serde_json::to_string_pretty(&sarif)
            .map_err(|e| ReporterError::Format(e.to_string()))?;
        fs::write(&path, content)?;
        print_saved_report(&self.style, "SARIF", &path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reporter::ReporterOptions;
    use crate::shared::fixtures::{empty_ctx, report_to_file, stats_with_pct, tmp_dir};
    use cpd_core::models::{BlameEntry, CloneKind, CpdClone, Fragment, Location, SimilarityMethod};

    fn make_clone() -> CpdClone {
        let loc = Location {
            line: 10,
            column: 0,
            offset: 0,
        };
        let end = Location {
            line: 20,
            column: 0,
            offset: 0,
        };
        let blame = BlameEntry {
            commit_sha: "deadbeef".to_string(),
            author: "Bob".to_string(),
            timestamp: 1_700_000_000,
        };
        CpdClone::exact(
            "rust".to_string(),
            Fragment::new("src/foo.rs", loc.clone(), end.clone(), [0, 100]).with_blame(blame),
            Fragment::new("src/bar.rs", loc, end, [0, 100]),
            80,
        )
    }

    /// Write source fixtures into a fresh temp dir and point the clone's
    /// fragments at them via absolute paths, so tests never touch the
    /// crate's real `src/` tree and parallel tests cannot race on files.
    fn write_test_sources(clone: &mut CpdClone, num_lines: u32) {
        let dir = tmp_dir("sarif-src");
        let lines = (1..=num_lines)
            .map(|i| format!("line {}", i))
            .collect::<Vec<_>>()
            .join("\n");

        for fragment in [&mut clone.fragment_a, &mut clone.fragment_b] {
            let name = std::path::Path::new(&fragment.source_id)
                .file_name()
                .unwrap()
                .to_owned();
            let path = dir.join(name);
            fs::write(&path, &lines).unwrap();
            fragment.source_id = path.to_string_lossy().into_owned();
        }
    }

    /// Rule ids declared by the run, in order.
    fn rule_ids(parsed: &serde_json::Value) -> Vec<String> {
        parsed["runs"][0]["tool"]["driver"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect()
    }

    /// `properties` of the first result of a report over `clones`.
    fn first_result_properties(clones: &[CpdClone]) -> serde_json::Value {
        let content = run_sarif_report(clones, false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        parsed["runs"][0]["results"][0]["properties"].clone()
    }

    fn run_sarif_report(clones: &[CpdClone], blame: bool) -> String {
        let dir = tmp_dir("sarif");
        let mut opts = ReporterOptions::new(dir.clone());
        opts.blame = blame;
        let reporter = SarifReporter::new(&opts);
        let ctx = empty_ctx();
        reporter.report(clones, &ctx, &dir).unwrap();
        std::fs::read_to_string(dir.join("jscpd-report.sarif")).unwrap()
    }

    #[test]
    fn sarif_version_is_2_1_0() {
        let content = run_sarif_report(&[], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed["version"], "2.1.0");
    }

    #[test]
    fn sarif_output_has_runs_and_results() {
        let content = run_sarif_report(&[make_clone()], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert!(parsed["runs"][0]["results"].is_array());
        assert_eq!(parsed["runs"][0]["results"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn sarif_renamed_clone_uses_renamed_code_rule_and_declares_it() {
        let mut renamed = make_clone();
        renamed.kind = CloneKind::Renamed;
        let content = run_sarif_report(&[renamed, make_clone()], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let results = parsed["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results[0]["ruleId"], "jscpd/renamed-code");
        assert_eq!(results[1]["ruleId"], "jscpd/duplicate-code");
        assert_eq!(
            rule_ids(&parsed),
            ["jscpd/duplicate-code", "jscpd/renamed-code"]
        );
    }

    /// A `similar` clone found by `method`, with `similarity`.
    fn similar_clone(method: SimilarityMethod, similarity: f32) -> CpdClone {
        let mut similar = make_clone();
        similar.kind = CloneKind::Similar;
        similar.similarity = Some(similarity);
        similar.similarity_method = Some(method);
        similar
    }

    #[test]
    fn sarif_merged_clone_uses_similar_code_rule_with_similarity_property() {
        let content = run_sarif_report(&[similar_clone(SimilarityMethod::Gap, 0.85)], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let result = &parsed["runs"][0]["results"][0];
        assert_eq!(result["ruleId"], "jscpd/similar-code");
        assert_eq!(result["properties"]["similarity"], 0.85);
        assert_eq!(result["properties"]["similarity_method"], "gap");
        assert_eq!(
            rule_ids(&parsed),
            ["jscpd/duplicate-code", "jscpd/similar-code"]
        );
    }

    #[test]
    fn sarif_similar_functions_use_their_own_rule() {
        let content = run_sarif_report(&[similar_clone(SimilarityMethod::Ast, 0.9)], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let result = &parsed["runs"][0]["results"][0];
        assert_eq!(result["ruleId"], "jscpd/similar-function");
        assert_eq!(result["properties"]["similarity"], 0.9);
        assert_eq!(result["properties"]["similarity_method"], "ast");
        assert_eq!(
            rule_ids(&parsed),
            ["jscpd/duplicate-code", "jscpd/similar-function"]
        );
    }

    #[test]
    fn sarif_declares_both_similar_rules_when_both_mechanisms_found_clones() {
        let content = run_sarif_report(
            &[
                similar_clone(SimilarityMethod::Ast, 0.9),
                similar_clone(SimilarityMethod::Gap, 0.85),
            ],
            false,
        );
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            rule_ids(&parsed),
            [
                "jscpd/duplicate-code",
                "jscpd/similar-code",
                "jscpd/similar-function"
            ]
        );
    }

    #[test]
    fn sarif_semantic_clone_uses_semantic_code_rule_with_similarity_property() {
        let mut semantic = make_clone();
        semantic.kind = CloneKind::Semantic;
        semantic.similarity = Some(0.781);
        let content = run_sarif_report(&[semantic], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let result = &parsed["runs"][0]["results"][0];
        assert_eq!(result["ruleId"], "jscpd/semantic-code");
        assert_eq!(result["properties"]["similarity"], 0.781);
        assert!(result["properties"].get("similarity_method").is_none());
        assert_eq!(
            rule_ids(&parsed),
            ["jscpd/duplicate-code", "jscpd/semantic-code"]
        );
    }

    #[test]
    fn sarif_exact_only_run_declares_a_single_rule() {
        let content = run_sarif_report(&[make_clone()], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let rules = parsed["runs"][0]["tool"]["driver"]["rules"]
            .as_array()
            .unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["id"], "jscpd/duplicate-code");
    }

    #[test]
    fn sarif_new_clone_is_error_level() {
        let mut clone = make_clone();
        clone.is_new = true;
        let content = run_sarif_report(&[clone, make_clone()], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let results = parsed["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results[0]["level"], "error", "new clone must be error");
        assert_eq!(results[1]["level"], "warning", "known clone stays warning");
    }

    #[test]
    fn sarif_related_locations_have_messages_that_reference_the_location() {
        let content = run_sarif_report(&[make_clone()], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();

        let result = &parsed["runs"][0]["results"][0];
        let message = &result["relatedLocations"][0]["message"];
        assert!(
            message.is_object(),
            "related location should include a message"
        );
        assert_eq!(
            message["text"], "Duplicated at src/bar.rs:10",
            "related location message should use the full relative path"
        );
        let primary = result["message"]["text"].as_str().unwrap();
        assert!(
            primary.contains("duplicated at [src/bar.rs:10](0)"),
            "primary message must reference relatedLocations id 0 via an embedded link, got: {primary}"
        );
    }

    /// A report over `clone` with `base` as the folder URIs start from.
    fn sarif_with_base(clone: CpdClone, base: &str) -> serde_json::Value {
        let content = report_to_file(
            "sarif-base",
            "jscpd-report.sarif",
            &[clone],
            &stats_with_pct(0.0, 0),
            |opts| opts.sarif_root = Some(PathBuf::from(base)),
            SarifReporter::new,
        );
        serde_json::from_str(&content).unwrap()
    }

    #[test]
    fn the_folder_uris_start_from_is_srcroot_whatever_root_comes_first() {
        let mut clone = make_clone();
        clone.fragment_a.source_root = Some("/elsewhere".to_string());
        clone.fragment_b.source_root = Some("/repo/lib".to_string());
        let parsed = sarif_with_base(clone, "/repo");
        let bases = &parsed["runs"][0]["originalUriBaseIds"];
        assert_eq!(bases["%SRCROOT%"]["uri"], "file:///repo/", "{bases}");
        assert_eq!(bases["%SRCROOT1%"]["uri"], "file:///elsewhere/", "{bases}");
    }

    #[test]
    fn scan_roots_become_folder_file_uris() {
        for (root, uri) in [
            ("/repo", "file:///repo/"),
            ("/repo/", "file:///repo/"),
            (r"C:\work\repo", "file:///C:/work/repo/"),
            (r"\\?\C:\work\repo", "file:///C:/work/repo/"),
            (r"\\server\share\repo", "file://server/share/repo/"),
            (r"\\?\UNC\server\share\repo", "file://server/share/repo/"),
        ] {
            assert_eq!(folder_file_uri(root), uri, "{root}");
        }
    }

    #[test]
    fn sarif_uris_are_percent_encoded_and_messages_keep_the_path() {
        let mut clone = make_clone();
        clone.fragment_a.source_id = "my dir/a#1 100%?[x].rs".to_string();
        clone.fragment_b.source_id = "my dir/b c;é.rs".to_string();
        for frag in [&mut clone.fragment_a, &mut clone.fragment_b] {
            frag.source_root = Some("/work tree".to_string());
        }

        let parsed: serde_json::Value =
            serde_json::from_str(&run_sarif_report(&[clone], false)).unwrap();
        let run = &parsed["runs"][0];
        let primary = &run["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"];
        assert_eq!(primary["uri"], "my%20dir/a%231%20100%25%3F%5Bx%5D.rs");
        assert_eq!(run["artifacts"][0]["location"]["uri"], primary["uri"]);
        assert_eq!(
            run["artifacts"][1]["location"]["uri"],
            "my%20dir/b%20c;%C3%A9.rs"
        );
        assert_eq!(
            run["originalUriBaseIds"]["%SRCROOT%"]["uri"],
            "file:///work%20tree/"
        );
        assert_eq!(
            run["results"][0]["relatedLocations"][0]["message"]["text"],
            "Duplicated at my dir/b c;é.rs:10"
        );
    }

    #[test]
    fn sarif_uri_starts_at_the_working_directory_when_the_scan_path_is_inside_it() {
        // #1353: `jscpd ./src` from the repository root wrote `foo.rs`, and
        // GitHub code scanning looked for it at the root of the repository.
        let mut clone = make_clone();
        clone.fragment_a.source_root = Some("/repo/src".to_string());
        clone.fragment_b.source_root = Some("/repo/src".to_string());
        let parsed = sarif_with_base(clone, "/repo");
        let run = &parsed["runs"][0];
        let primary = &run["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"];
        assert_eq!(primary["uri"], "src/src/foo.rs");
        assert_eq!(primary["uriBaseId"], "%SRCROOT%");
        assert_eq!(run["artifacts"][0]["location"]["uri"], "src/src/foo.rs");
        assert_eq!(
            run["originalUriBaseIds"]["%SRCROOT%"]["uri"],
            "file:///repo/"
        );
        assert_eq!(
            run["results"][0]["relatedLocations"][0]["message"]["text"],
            "Duplicated at src/src/bar.rs:10"
        );
    }

    #[test]
    fn sarif_uri_starts_at_the_scan_path_outside_the_working_directory() {
        let mut clone = make_clone();
        clone.fragment_a.source_root = Some("/elsewhere".to_string());
        clone.fragment_b.source_root = Some("/repo/lib".to_string());
        let parsed = sarif_with_base(clone, "/repo");
        let run = &parsed["runs"][0];
        let result = &run["results"][0];
        let a = &result["locations"][0]["physicalLocation"]["artifactLocation"];
        let b = &result["relatedLocations"][0]["physicalLocation"]["artifactLocation"];
        assert_eq!(a["uri"], "src/foo.rs");
        assert_eq!(b["uri"], "lib/src/bar.rs");
        let base_a = a["uriBaseId"].as_str().unwrap();
        let base_b = b["uriBaseId"].as_str().unwrap();
        assert_ne!(base_a, base_b);
        assert_eq!(
            run["originalUriBaseIds"][base_a]["uri"],
            "file:///elsewhere/"
        );
        assert_eq!(run["originalUriBaseIds"][base_b]["uri"], "file:///repo/");
    }

    #[test]
    fn sarif_blame_included_when_flag_set() {
        let content = run_sarif_report(&[make_clone()], true);
        assert!(
            content.contains("deadbeef"),
            "SARIF must include blame SHA when blame=true"
        );
    }

    #[test]
    fn sarif_result_includes_clone_hash_property() {
        let mut clone = make_clone();
        write_test_sources(&mut clone, 25);

        let content = run_sarif_report(&[clone], false);
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        let result = &parsed["runs"][0]["results"][0];
        let properties = &result["properties"];
        assert!(
            properties["clone_hash"].is_string(),
            "clone_hash must be present and be a string"
        );
        let hash = properties["clone_hash"].as_str().unwrap();
        assert_eq!(hash.len(), 16, "clone_hash must be 16-char hex string");
        assert!(
            hash.chars().all(|c| c.is_ascii_hexdigit()),
            "clone_hash must be hex"
        );
        assert_eq!(
            result["partialFingerprints"]["jscpdCloneHash/v1"], *hash,
            "partialFingerprints must carry the same hash"
        );
    }

    #[test]
    fn sarif_clone_hash_is_stable_across_fragment_order() {
        let mut clone = make_clone();
        write_test_sources(&mut clone, 25);
        let mut swapped = clone.clone();
        std::mem::swap(&mut swapped.fragment_a, &mut swapped.fragment_b);

        let extract_hash = |content: &str| -> String {
            let parsed: serde_json::Value = serde_json::from_str(content).unwrap();
            parsed["runs"][0]["results"][0]["properties"]["clone_hash"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let hash_ab = extract_hash(&run_sarif_report(&[clone], false));
        let hash_ba = extract_hash(&run_sarif_report(&[swapped], false));
        assert_eq!(
            hash_ab, hash_ba,
            "clone_hash must not depend on which copy is fragment A"
        );
    }

    #[test]
    fn sarif_result_excludes_clone_hash_when_snippets_empty() {
        let mut clone = make_clone();
        clone.fragment_a.source_id = "nonexistent-a.rs".to_string();
        clone.fragment_b.source_id = "nonexistent-b.rs".to_string();

        let properties = first_result_properties(&[clone]);
        assert!(
            properties["clone_hash"].is_null(),
            "clone_hash must not be present when snippet is empty"
        );
    }

    #[test]
    fn sarif_result_includes_token_count_property() {
        let properties = first_result_properties(&[make_clone()]);

        assert!(
            properties["token_count"].is_number(),
            "token_count must be present and be a number"
        );
        assert_eq!(
            properties["token_count"], 80,
            "token_count must match clone token count"
        );
    }

    fn result_level_with_ctx(
        clones: &[CpdClone],
        error_tokens: Option<u32>,
        threshold: Option<f64>,
        total_pct: f64,
    ) -> String {
        let content = report_to_file(
            "sarif",
            "jscpd-report.sarif",
            clones,
            &stats_with_pct(total_pct, total_pct as u64),
            |opts| {
                opts.sarif_error_tokens = error_tokens;
                opts.threshold = threshold;
            },
            SarifReporter::new,
        );
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        parsed["runs"][0]["results"][0]["level"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn result_level(clones: &[CpdClone], error_tokens: Option<u32>) -> String {
        result_level_with_ctx(clones, error_tokens, None, 0.0)
    }

    #[test]
    fn sarif_level_is_warning_without_error_cutoff() {
        // make_clone() has 80 tokens
        assert_eq!(result_level(&[make_clone()], None), "warning");
    }

    #[test]
    fn sarif_level_is_error_at_or_above_cutoff() {
        assert_eq!(
            result_level(&[make_clone()], Some(80)),
            "error",
            "a clone exactly at the cutoff must be an error"
        );
        assert_eq!(result_level(&[make_clone()], Some(10)), "error");
    }

    #[test]
    fn sarif_level_stays_warning_below_cutoff() {
        assert_eq!(result_level(&[make_clone()], Some(81)), "warning");
    }

    #[test]
    fn sarif_level_is_error_when_threshold_exceeded() {
        // 25% duplication > 20% threshold: every result escalates,
        // even though the clone is below the token cutoff.
        assert_eq!(
            result_level_with_ctx(&[make_clone()], Some(1000), Some(20.0), 25.0),
            "error"
        );
        assert_eq!(
            result_level_with_ctx(&[make_clone()], None, Some(20.0), 25.0),
            "error"
        );
    }

    #[test]
    fn sarif_level_stays_warning_at_or_below_threshold() {
        // Same strictly-greater semantics as the ThresholdReporter:
        // equal to the threshold does not fail the build, so it must
        // not escalate severity either.
        assert_eq!(
            result_level_with_ctx(&[make_clone()], None, Some(20.0), 20.0),
            "warning"
        );
        assert_eq!(
            result_level_with_ctx(&[make_clone()], None, Some(20.0), 10.0),
            "warning"
        );
    }

    #[test]
    fn sarif_tool_version_comes_from_options() {
        let dir = tmp_dir("sarif");
        let mut opts = ReporterOptions::new(dir.clone());
        opts.tool_version = "9.9.9-test".to_string();
        let reporter = SarifReporter::new(&opts);
        reporter.report(&[], &empty_ctx(), &dir).unwrap();
        let content = std::fs::read_to_string(dir.join("jscpd-report.sarif")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            parsed["runs"][0]["tool"]["driver"]["version"], "9.9.9-test",
            "driver.version must come from ReporterOptions.tool_version, not a hardcoded string"
        );
    }

    #[test]
    fn sarif_reporter_name_is_sarif() {
        let opts = ReporterOptions::new(std::path::PathBuf::from("/tmp"));
        assert_eq!(SarifReporter::new(&opts).name(), "sarif");
    }
}
