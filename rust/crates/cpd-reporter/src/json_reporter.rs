use crate::context::ReportContext;
use crate::reporter::{Reporter, ReporterError, ReporterOptions};
use crate::shared::{
    SourceText, Style, fragment_text, read_file_cached, resolve_fragment_path,
    write_report_file_with,
};
use cpd_core::models::CpdClone;
use cpd_finder::orchestrate::host_file;
use serde::Serialize;
use serde::ser::{SerializeSeq, Serializer};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

pub struct JsonReporter {
    blame: bool,
    style: Style,
    /// `--report-name` with this report's extension.
    file_name: String,
}

impl JsonReporter {
    pub fn new(opts: &ReporterOptions) -> Self {
        Self {
            blame: opts.blame,
            style: Style::new(opts.no_colors),
            file_name: opts.report_file("json"),
        }
    }
}

fn location_to_json(loc: &cpd_core::models::Location) -> serde_json::Value {
    json!({
        "line": loc.line,
        "column": loc.column,
        "position": loc.offset,
    })
}

/// One entry of `duplicates` in `jscpd-report.json`. The language server
/// (`--lsp`) answers `jscpd/clones` with the same entries. A side names the
/// file to open: a clone in a Markdown code block or a component's script
/// names the file that holds it, and the block's language is `format`.
pub fn clone_to_dup(
    clone: &CpdClone,
    include_blame: bool,
    file_cache: &mut HashMap<String, SourceText>,
) -> serde_json::Value {
    let fragment = fragment_text(file_cache, &clone.fragment_a);

    let mut first_file = json!({
        "name": host_file(&clone.fragment_a.source_id),
        "start": clone.fragment_a.start.line,
        "end": clone.fragment_a.end.line,
        "startLoc": location_to_json(&clone.fragment_a.start),
        "endLoc": location_to_json(&clone.fragment_a.end),
    });
    let mut second_file = json!({
        "name": host_file(&clone.fragment_b.source_id),
        "start": clone.fragment_b.start.line,
        "end": clone.fragment_b.end.line,
        "startLoc": location_to_json(&clone.fragment_b.start),
        "endLoc": location_to_json(&clone.fragment_b.end),
    });

    // A `--similarity` pair: the size of each normalized tree.
    if let Some(structure) = &clone.structure {
        first_file["nodes"] = json!(structure.nodes[0]);
        second_file["nodes"] = json!(structure.nodes[1]);
    }

    if include_blame {
        if let Some(ref blame) = clone.fragment_a.blame {
            first_file["blame"] = json!({
                "commitSha": blame.commit_sha,
                "author": blame.author,
            });
        }
        if let Some(ref blame) = clone.fragment_b.blame {
            second_file["blame"] = json!({
                "commitSha": blame.commit_sha,
                "author": blame.author,
            });
        }
    }

    let mut duplicate = json!({
        "format": clone.format,
        "lines": clone.reported_lines(),
        "fragment": fragment,
        "tokens": clone.token_count,
        "firstFile": first_file,
        "secondFile": second_file,
        "isNew": clone.is_new,
        "kind": clone.kind.as_str(),
    });
    add_near_miss(&mut duplicate, clone);
    duplicate
}

/// The keys of a near-miss clone: its `similarity` and the `method` that
/// found it. The MCP server writes them the same way.
pub fn add_near_miss(value: &mut serde_json::Value, clone: &CpdClone) {
    if let Some(similarity) = clone.similarity_rounded() {
        value["similarity"] = json!(similarity);
    }
    if let Some(method) = clone.similarity_method {
        value["method"] = json!(method.as_str());
    }
}

/// The report file. The keys are in alphabetical order, the order of a
/// `serde_json::Value`.
#[derive(Serialize)]
struct JsonReport<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    boundaries: Option<serde_json::Value>,
    duplicates: Duplicates<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<serde_json::Value>,
    #[serde(rename = "repeatedResponses", skip_serializing_if = "Option::is_none")]
    repeated_responses: Option<serde_json::Value>,
    statistics: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<serde_json::Value>,
}

/// The entries of `duplicates`, each made when it is written: on a big tree
/// all of them together take more than a gigabyte.
struct Duplicates<'a> {
    clones: &'a [CpdClone],
    blame: bool,
    /// What [`overwritten_sources`] found.
    overwritten: HashMap<String, SourceText>,
}

impl Serialize for Duplicates<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut entries = serializer.serialize_seq(Some(self.clones.len()))?;
        // Clones of one first file mostly come together, so only the last file
        // is kept; another run of them reads it again.
        let mut file_cache = HashMap::new();
        for clone in self.clones {
            let path = resolve_fragment_path(&clone.fragment_a);
            if !file_cache.contains_key(&path) {
                file_cache.clear();
                if let Some(text) = self.overwritten.get(&path) {
                    file_cache.insert(path, text.clone());
                }
            }
            entries.serialize_element(&clone_to_dup(clone, self.blame, &mut file_cache))?;
        }
        entries.end()
    }
}

/// The text of the report an earlier run left at `report`, if that file was
/// scanned and holds a clone: writing the new report empties it before its
/// fragments are read.
fn overwritten_sources(clones: &[CpdClone], report: &Path) -> HashMap<String, SourceText> {
    let mut texts = HashMap::new();
    let Ok(report) = report.canonicalize() else {
        return texts;
    };
    let mut last = String::new();
    for clone in clones {
        let path = resolve_fragment_path(&clone.fragment_a);
        if path == last {
            continue;
        }
        if Path::new(&path).canonicalize().is_ok_and(|p| p == report) {
            read_file_cached(&mut texts, &clone.fragment_a);
        }
        last = path;
    }
    texts
}

fn to_value<T: Serialize>(value: &T) -> Result<serde_json::Value, ReporterError> {
    serde_json::to_value(value).map_err(|e| ReporterError::Format(e.to_string()))
}

impl Reporter for JsonReporter {
    fn name(&self) -> &str {
        "json"
    }

    fn report(
        &self,
        clones: &[CpdClone],
        ctx: &ReportContext,
        output_dir: &Path,
    ) -> Result<(), ReporterError> {
        let report = JsonReport {
            // Additive only: these four keys are absent unless the config
            // has boundary rules, or --har, --history or --summary was
            // requested, so the report schema is unchanged for existing
            // consumers.
            boundaries: ctx
                .boundaries
                .map(crate::boundaries_render::boundaries_json),
            history: ctx.history.map(to_value).transpose()?,
            repeated_responses: ctx.repeats.map(|r| to_value(&r)).transpose()?,
            summary: ctx.summary.map(to_value).transpose()?,
            statistics: to_value(ctx.stats)?,
            duplicates: Duplicates {
                clones,
                blame: self.blame,
                overwritten: overwritten_sources(clones, &output_dir.join(&self.file_name)),
            },
        };
        write_report_file_with(output_dir, &self.file_name, &self.style, "JSON", |out| {
            Ok(serde_json::to_writer_pretty(out, &report)?)
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reporter::ReporterOptions;
    use crate::shared::fixtures::{
        empty_ctx, empty_stats, make_clone, make_clone_with_locations, report_to_file, tmp_dir,
    };
    use cpd_core::models::{BlameEntry, Location, Statistics};

    #[test]
    fn json_output_is_valid_json() {
        let dir = tmp_dir("json");
        let opts = ReporterOptions::new(dir.clone());
        let reporter = JsonReporter::new(&opts);
        let ctx = empty_ctx();
        reporter.report(&[], &ctx, &dir).unwrap();
        let content = std::fs::read_to_string(dir.join("jscpd-report.json")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert!(parsed.get("statistics").is_some());
        assert!(parsed.get("duplicates").is_some());
    }

    fn run_json_report(clones: &[CpdClone], blame: bool) -> String {
        run_json_report_with_stats(clones, &empty_stats(), blame)
    }

    #[test]
    fn json_uses_first_file_second_file_keys() {
        let content = run_json_report(&[make_clone("src/a.js", "src/b.js", 42)], false);
        assert!(content.contains("\"firstFile\""), "must use firstFile key");
        assert!(
            content.contains("\"secondFile\""),
            "must use secondFile key"
        );
        assert!(content.contains("\"lines\""), "must include lines field");
        assert!(content.contains("\"tokens\""), "must include tokens field");
    }

    #[test]
    fn json_names_the_file_that_holds_a_block() {
        // A Markdown fence or a component's script is a source of its own,
        // named after its file and its language.
        let content = run_json_report(
            &[make_clone(
                "docs/guide.md:markup",
                "src/App.vue:typescript",
                42,
            )],
            false,
        );
        let parsed = parse_json_report(&content);
        assert_eq!(
            parsed["duplicates"][0]["firstFile"]["name"],
            "docs/guide.md"
        );
        assert_eq!(parsed["duplicates"][0]["secondFile"]["name"], "src/App.vue");
    }

    #[test]
    fn json_with_blame_includes_sha() {
        let blame = BlameEntry {
            commit_sha: "abc123".to_string(),
            author: "Alice".to_string(),
            timestamp: 1_700_000_000,
        };
        let loc = Location {
            line: 1,
            column: 0,
            offset: 0,
        };
        let mut clone = make_clone_with_locations("a.js", "b.js", loc.clone(), loc, 50);
        clone.fragment_a.blame = Some(blame);
        let content = run_json_report(&[clone], true);
        assert!(
            content.contains("abc123"),
            "JSON output must contain blame SHA"
        );
    }

    #[test]
    fn json_without_blame_omits_field() {
        let content = run_json_report(&[make_clone("a.js", "b.js", 10)], false);
        assert!(
            !content.contains("commitSha"),
            "without blame, should not contain blame fields"
        );
    }

    #[test]
    fn json_reporter_name_is_json() {
        let opts = ReporterOptions::new(std::path::PathBuf::from("/tmp"));
        assert_eq!(JsonReporter::new(&opts).name(), "json");
    }

    fn run_json_report_with_stats(clones: &[CpdClone], stats: &Statistics, blame: bool) -> String {
        report_to_file(
            "json",
            "jscpd-report.json",
            clones,
            stats,
            |opts| opts.blame = blame,
            JsonReporter::new,
        )
    }

    fn parse_json_report(content: &str) -> serde_json::Value {
        serde_json::from_str(content).unwrap()
    }

    #[test]
    fn json_duplicate_includes_fragment_field() {
        let content = run_json_report(
            &[make_clone("nonexistent_file.js", "also_nonexistent.js", 10)],
            false,
        );
        let parsed = parse_json_report(&content);
        let dup = &parsed["duplicates"][0];
        assert!(
            dup.get("fragment").is_some(),
            "duplicate must include fragment field"
        );
    }

    #[test]
    fn json_duplicate_includes_start_loc_end_loc() {
        let start = Location {
            line: 10,
            column: 5,
            offset: 100,
        };
        let end = Location {
            line: 20,
            column: 3,
            offset: 500,
        };
        let clone =
            make_clone_with_locations("nonexistent.py", "also_nonexistent.py", start, end, 25);
        let content = run_json_report(&[clone], false);
        let parsed = parse_json_report(&content);
        let first_file = &parsed["duplicates"][0]["firstFile"];
        assert!(
            first_file.get("startLoc").is_some(),
            "firstFile must include startLoc"
        );
        assert!(
            first_file.get("endLoc").is_some(),
            "firstFile must include endLoc"
        );
        let start_loc = &first_file["startLoc"];
        assert_eq!(start_loc["line"], 10);
        assert_eq!(start_loc["column"], 5);
        assert_eq!(start_loc["position"], 100);
    }

    #[test]
    fn json_statistics_uses_camel_case() {
        let mut stats = empty_stats();
        stats.total.duplicated_lines = 100;
        stats.total.duplicated_tokens = 500;
        let content = run_json_report_with_stats(&[], &stats, false);
        let parsed = parse_json_report(&content);
        let total = &parsed["statistics"]["total"];
        assert!(
            total.get("duplicatedLines").is_some(),
            "statistics must use camelCase: duplicatedLines"
        );
        assert!(
            total.get("duplicatedTokens").is_some(),
            "statistics must use camelCase: duplicatedTokens"
        );
        assert!(
            total.get("percentageTokens").is_some(),
            "statistics must use camelCase: percentageTokens"
        );
        assert!(
            total.get("detectionDate").is_some()
                || parsed["statistics"].get("detectionDate").is_some(),
            "statistics must use camelCase: detectionDate"
        );
        assert!(
            total.get("duplicated_lines").is_none(),
            "statistics must NOT use snake_case: duplicated_lines"
        );
        assert!(
            total.get("duplicated_tokens").is_none(),
            "statistics must NOT use snake_case: duplicated_tokens"
        );
        assert!(
            total.get("newDuplicatedLines").is_some(),
            "statistics must include newDuplicatedLines"
        );
        assert!(
            total.get("newClones").is_some(),
            "statistics must include newClones"
        );
    }

    #[test]
    fn json_duplicate_includes_is_new() {
        let mut new_clone = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        new_clone.is_new = true;
        let known_clone = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        let content = run_json_report(&[new_clone, known_clone], false);
        let parsed = parse_json_report(&content);
        assert_eq!(parsed["duplicates"][0]["isNew"], true);
        assert_eq!(parsed["duplicates"][1]["isNew"], false);
    }

    #[test]
    fn json_duplicate_includes_similarity_only_for_similar_clones() {
        let mut similar = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        similar.kind = cpd_core::models::CloneKind::Similar;
        similar.similarity = Some(0.851_063_8);
        similar.similarity_method = Some(cpd_core::models::SimilarityMethod::Gap);
        let exact = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        let content = run_json_report(&[similar, exact], false);
        let parsed = parse_json_report(&content);
        assert_eq!(parsed["duplicates"][0]["kind"], "similar");
        assert_eq!(parsed["duplicates"][0]["similarity"], 0.851);
        assert_eq!(parsed["duplicates"][0]["method"], "gap");
        assert!(parsed["duplicates"][1].get("method").is_none());
        assert!(parsed["duplicates"][1].get("similarity").is_none());
    }

    #[test]
    fn json_duplicate_includes_kind() {
        let mut renamed = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        renamed.kind = cpd_core::models::CloneKind::Renamed;
        let exact = make_clone("nonexistent.js", "also_nonexistent.js", 10);
        let content = run_json_report(&[renamed, exact], false);
        let parsed = parse_json_report(&content);
        assert_eq!(parsed["duplicates"][0]["kind"], "renamed");
        assert_eq!(parsed["duplicates"][1]["kind"], "exact");
    }

    #[test]
    fn json_duplicate_lines_leaves_out_unmatched_lines() {
        let exact = make_clone("nonexistent.js", "also_nonexistent.js", 50);
        let span = exact.reported_lines();
        let mut gapped = exact.clone();
        gapped.unmatched_lines = [1, 0];
        let mut pair = exact.clone();
        pair.similarity_method = Some(cpd_core::models::SimilarityMethod::Ast);
        // Other clones hold every line of it, it shows them all the same.
        pair.unmatched_lines = [span as u32; 2];
        let parsed = parse_json_report(&run_json_report(&[exact, gapped, pair], false));
        let lines = |i: usize| parsed["duplicates"][i]["lines"].as_u64().unwrap();
        assert_eq!([lines(0), lines(1), lines(2)], [span, span - 1, span]);
    }

    #[test]
    fn json_duplicate_tokens_uses_token_count() {
        let content = run_json_report_with_stats(
            &[make_clone("nonexistent.js", "also_nonexistent.js", 42)],
            &empty_stats(),
            false,
        );
        let parsed = parse_json_report(&content);
        let tokens = &parsed["duplicates"][0]["tokens"];
        assert_eq!(tokens.as_i64(), Some(42), "tokens must match token_count");
    }

    #[test]
    fn json_report_is_laid_out_like_a_json_value() {
        let dir = tmp_dir("json-layout");
        let mut clones = Vec::new();
        for name in ["a.js", "b.js"] {
            let path = dir.join(name);
            std::fs::write(&path, format!("// {name}\nlet s = \"\u{e9}\\n\";\n")).unwrap();
            let path = path.to_string_lossy().into_owned();
            clones.push(make_clone(&path, "c.js", 10));
            clones.push(make_clone(&path, "d.js", 20));
        }
        // Back to the first file, which is no longer the cached one.
        clones.push(clones[0].clone());
        for clones in [&clones[..], &[]] {
            let content = run_json_report(clones, false);
            let parsed = parse_json_report(&content);
            assert_eq!(content, serde_json::to_string_pretty(&parsed).unwrap());
            let mut cache = HashMap::new();
            let expected: Vec<_> = clones
                .iter()
                .map(|c| clone_to_dup(c, false, &mut cache))
                .collect();
            assert_eq!(parsed["duplicates"], json!(expected));
        }
    }

    #[test]
    fn json_keeps_the_fragment_of_a_scanned_report_it_overwrites() {
        let dir = tmp_dir("json-overwrite");
        let old = dir.join("jscpd-report.json");
        std::fs::write(&old, "{\n  \"old\": 1\n}").unwrap();
        let clone = make_clone(&old.to_string_lossy(), "copy.json", 10);
        let reporter = JsonReporter::new(&ReporterOptions::new(dir.clone()));
        reporter.report(&[clone], &empty_ctx(), &dir).unwrap();
        let parsed = parse_json_report(&std::fs::read_to_string(&old).unwrap());
        assert_eq!(parsed["duplicates"][0]["fragment"], "{\n  \"old\": 1\n}");
    }
}
