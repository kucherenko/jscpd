mod baseline_ref;
mod boundaries;
mod changed;
mod cli;
mod compare;
mod complexity;
mod dashboard;
mod dead_code;
mod har;
mod history;
mod index;
mod lsp;
mod mcp;
mod options;
#[cfg(test)]
mod testing;

use cli::{Cli, load_config, print_diagnostics};
use cpd_core::models::{CpdClone, KindFilter, Statistics};
use cpd_core::repeats::RepeatedResponse;
use cpd_finder::blame::BlameMap;
use cpd_finder::orchestrate::{RunConfig, run, walk_config};
use cpd_reporter::context::ReportContext;
use cpd_reporter::reporter::{ReporterError, ReporterOptions, create_reporter};
use cpd_semantic::embed::catalog;
use options::Options;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

fn normalize_reporter_name(name: &str) -> &str {
    match name {
        "full" | "consoleFull" => "console-full",
        other => other,
    }
}

fn is_console_reporter(name: &str) -> bool {
    matches!(
        normalize_reporter_name(name),
        "ai" | "console" | "console-full" | "silent" | "xcode"
    )
}

/// The reporters of a clone run that show a `--history` series.
const HISTORY_REPORTERS: &[&str] = &["console", "console-full", "ai", "json"];

/// Whether one of this run's reporters is one of `reporters`, those of its
/// mode that show a `--history` series, and is not silenced: a series no
/// report shows is not worth a scan per commit. A series asked for on the
/// command line and shown by none is said to be ignored; one the config
/// file asks for, for every kind of run, is left out quietly.
fn history_shown(cli: &Cli, opts: &Options, reporters: &[&str]) -> bool {
    let shown = opts.reporters.iter().any(|name| {
        let name = normalize_reporter_name(name);
        reporters.contains(&name) && !(opts.silent && is_console_reporter(name))
    });
    if !shown && (cli.history.is_some() || cli.history_since.is_some()) {
        let (last, rest) = reporters.split_last().unwrap_or((&"", &[]));
        eprintln!(
            "Warning: --history is ignored: no reporter of this run shows it ({} and {last} do)",
            rest.join(", ")
        );
    }
    shown
}

#[derive(serde::Serialize)]
struct MergedConfig {
    paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    har: Option<String>,
    min_tokens: usize,
    min_lines: usize,
    max_lines: Option<usize>,
    max_gap_lines: usize,
    similarity: Option<f64>,
    min_nodes: u32,
    semantic: Option<cpd_semantic::SemanticOptions>,
    kind: Vec<String>,
    mode: String,
    formats: Vec<String>,
    ignore: Vec<String>,
    ignore_patterns: Vec<String>,
    reporters: Vec<String>,
    output_dir: String,
    report_name: String,
    exit_code: Option<i32>,
    threshold: Option<f64>,
    baseline: Option<String>,
    update_baseline: bool,
    fail_on_new_clones: Option<u64>,
    fail_on_empty: bool,
    new_only: bool,
    baseline_from_ref: Option<String>,
    changed: bool,
    changed_only: bool,
    blame: bool,
    no_gitignore: bool,
    follow_symlinks: bool,
    max_size: Option<u64>,
    workers: Option<usize>,
    no_colors: bool,
    absolute: bool,
    ignore_case: bool,
    ignore_identifiers: bool,
    blind_identifiers: bool,
    ignore_literals: bool,
    ignore_annotations: bool,
    no_prose: bool,
    formats_exts: std::collections::HashMap<String, Vec<String>>,
    formats_names: std::collections::HashMap<String, Vec<String>>,
    cross_formats: Vec<Vec<String>>,
    skip_local: bool,
    skip_isolated: Vec<Vec<String>>,
    no_tips: bool,
    silent: bool,
    pattern: Option<String>,
    summary: bool,
    summary_top: usize,
    summary_by: String,
    history: Option<String>,
    history_since: Option<String>,
    history_every: usize,
    history_limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    boundaries: Option<serde_json::Value>,
}

impl MergedConfig {
    fn from_options(opts: &Options) -> Self {
        Self {
            paths: opts
                .paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            har: opts.har.as_ref().map(|p| p.to_string_lossy().to_string()),
            min_tokens: opts.min_tokens,
            min_lines: opts.min_lines,
            max_lines: opts.max_lines,
            max_gap_lines: opts.max_gap_lines,
            similarity: opts.similarity,
            min_nodes: opts.min_nodes,
            semantic: opts.semantic.clone(),
            kind: opts.kind.clone(),
            mode: format!("{:?}", opts.mode).to_lowercase(),
            formats: opts.formats.clone(),
            ignore: opts.ignore.clone(),
            ignore_patterns: opts.ignore_patterns.clone(),
            reporters: opts.reporters.clone(),
            output_dir: opts.output_dir.to_string_lossy().to_string(),
            report_name: opts.report_name.clone(),
            exit_code: opts.exit_code,
            threshold: opts.threshold,
            baseline: opts
                .baseline
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            update_baseline: opts.update_baseline,
            fail_on_new_clones: opts.fail_on_new_clones,
            fail_on_empty: opts.fail_on_empty,
            new_only: opts.new_only,
            baseline_from_ref: opts.baseline_from_ref.clone(),
            changed: opts.changed,
            changed_only: opts.changed_only,
            blame: opts.blame,
            no_gitignore: opts.no_gitignore,
            follow_symlinks: opts.follow_symlinks,
            max_size: opts.max_size,
            workers: opts.workers,
            no_colors: opts.no_colors,
            absolute: opts.absolute,
            ignore_case: opts.ignore_case,
            ignore_identifiers: opts.ignore_identifiers,
            blind_identifiers: opts.blind_identifiers,
            ignore_literals: opts.ignore_literals,
            ignore_annotations: opts.ignore_annotations,
            no_prose: opts.no_prose,
            formats_exts: opts.formats_exts.clone(),
            formats_names: opts.formats_names.clone(),
            cross_formats: opts.cross_formats.clone(),
            skip_local: opts.skip_local,
            skip_isolated: opts.skip_isolated.clone(),
            no_tips: opts.no_tips,
            silent: opts.silent,
            pattern: opts.pattern.clone(),
            summary: opts.summary,
            summary_top: opts.summary_top,
            summary_by: opts.summary_by.to_string(),
            history: opts.history.clone(),
            history_since: opts.history_since.clone(),
            history_every: opts.history_every,
            history_limit: opts.history_limit,
            boundaries: opts.boundaries.as_ref().map(|setting| setting.raw.clone()),
        }
    }
}

/// Where a run stops early: the exit code the process finishes with. Only
/// `main` exits the process, so every phase below can be read, and tested,
/// as a function that either succeeds or says how the run ends.
struct Exit(i32);

/// A similarity threshold for a message, with at most four decimals: the
/// sum 0.5 + 0.225 prints as 0.725.
fn ratio(value: f32) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Print `Error: {message}` and end the run with exit code 1.
fn fatal(message: impl std::fmt::Display) -> Exit {
    eprintln!("Error: {message}");
    Exit(1)
}

fn main() {
    let cli = Cli::parse_invoked();
    if let Err(Exit(code)) = run_cli(&cli) {
        std::process::exit(code);
    }
}

fn run_cli(cli: &Cli) -> Result<(), Exit> {
    if cli.list {
        let mut formats = cpd_tokenizer::formats::list_formats();
        formats.sort();
        for f in formats {
            println!("{}", f);
        }
        return Err(Exit(0));
    }
    if cli.semantic_models {
        print!("{}", cpd_semantic::model_list());
        return Err(Exit(0));
    }
    if cli.store.is_some() {
        eprintln!(
            "Warning: External stores not supported, use jscpd v4.x instead. --store flag ignored."
        );
    }
    if cli.min_duplicated_lines.is_some() {
        eprintln!(
            "Warning: --min-duplicated-lines has never had an effect and will be removed. \
             Use --threshold to fail on too much duplication, or --min-lines to set the smallest clone."
        );
    }

    // --lsp: each project of the workspace reads its own config, so the
    // working directory's is not loaded, and stdout is the protocol's.
    if cli.lsp {
        return Err(Exit(lsp::serve(cli)));
    }

    let mut opts = load_options(cli)?;
    if cli.debug {
        match serde_json::to_string_pretty(&MergedConfig::from_options(&opts)) {
            Ok(json) => println!("{}", json),
            Err(e) => eprintln!("Error serializing config: {}", e),
        }
        return Err(Exit(0));
    }
    validate_baseline_flags(&opts)?;
    // Held to the end of the run: the reporters read the files again.
    let recording = match &opts.har {
        Some(har) => {
            let walk = walk_config(&run_config(&opts, &[]));
            let recording = har::Recording::open(har, &walk);
            Some(recording.map_err(|e| fatal(format!("--har: {e}")))?)
        }
        None => None,
    };
    if let Some(recording) = &recording {
        opts.paths = vec![recording.path().to_path_buf()];
    }
    let paths = scan_paths(&opts)?;
    let run_config = run_config(&opts, &paths);

    if let Some(settings) = &opts.semantic_download {
        cpd_semantic::download(settings, opts.silent)
            .map_err(|e| fatal(format!("--semantic-download: {e}")))?;
        if opts.semantic.is_none() {
            return Err(Exit(0));
        }
    }
    warn_semantic_ignored(cli, &opts);
    warn_changed_ignored(cli, &opts);
    warn_report_name_ignored(cli, &opts);
    warn_history_ignored(cli, &opts);

    // --dead-code: a different question about the same tree. It walks with the
    // same filters and reports through the same reporter names, so everything
    // a user knows about `jscpd` carries over — but a clone report and a
    // dead-code report share no data, so the two modes do not share a run.
    if opts.dead_code {
        if cli.complexity || cli.dashboard || cli.health || cli.compare {
            return Err(fatal(
                "--dead-code cannot be combined with --complexity, --dashboard, --health or --compare",
            ));
        }
        return Err(Exit(dead_code::run(cli, &opts, &paths)));
    }
    if cli.compare {
        return compare::run(&opts, &paths, &run_config);
    }
    if cli.complexity {
        return Err(Exit(complexity::run(&opts, &paths, &run_config)));
    }
    if cli.dashboard {
        return dashboard::run(cli, &opts, &paths, &run_config);
    }
    if cli.health {
        return dashboard::run_health(cli, &opts, &paths, &run_config);
    }
    // --mcp: serve the Model Context Protocol over stdio instead of running a
    // one-shot detection. stdout carries protocol messages only, so this must
    // branch before any reporter output.
    if cli.mcp {
        return Err(Exit(mcp::serve(mcp::Settings::new(&opts, run_config))));
    }
    let repeats = recording.as_ref().map(|r| r.repeats.as_slice());
    detect_and_report(cli, &opts, &paths, &run_config, repeats)
}

/// The merged options, after reporting the config file used, its
/// diagnostics, and every flag value that is ignored or corrected.
fn load_options(cli: &Cli) -> Result<Options, Exit> {
    let config_result = load_config(cli.config.as_deref());
    if let Some(source) = &config_result.source {
        eprintln!("Using config from {}", source.path().display());
    }
    print_diagnostics(&config_result.diagnostics);
    // Exit 1 when the config in use, or every config file found, cannot be
    // read, and on a credential in it. Unknown fields and invalid values,
    // and a broken file passed over for a good one, are warnings.
    if config_result.stops_cli_run() {
        return Err(Exit(1));
    }

    if let Some(mode) = cli.mode.as_deref()
        && !matches!(mode, "mild" | "weak" | "strict")
    {
        eprintln!(
            "Warning: invalid mode '{}': must be one of: mild, weak, strict (defaulting to mild)",
            mode
        );
    }
    if let Some(metric) = cli.summary_by.as_deref()
        && let Err(e) = metric.parse::<cpd_core::summary::SummaryMetric>()
    {
        eprintln!("Warning: --summary-by: {} (defaulting to tokens)", e);
    }

    let mut opts = Options::from_cli_and_config(cli, &config_result.config);
    if opts.har.is_some() {
        opts.leave_project();
    }
    // --similarity is a ratio in (0, 1]; anything else is a typo, not a request.
    if let Some(similarity) = opts.similarity
        && !(similarity > 0.0 && similarity <= 1.0)
    {
        eprintln!(
            "Warning: --similarity: {similarity} is outside (0, 1]; similar functions are not looked for"
        );
        opts.similarity = None;
    }
    if opts.similarity == Some(1.0) {
        eprintln!(
            "Warning: --similarity 1 reports functions with the same structure; up to jscpd 5.4.0 a ratio of 1 turned the search off, so leave the option out to keep it off"
        );
    }
    // Only the flag typed on this command line: a config can set it for the
    // language server, whose ast analysis runs without --similarity, and the
    // MCP server runs the search for the requests that ask for it.
    if opts.similarity.is_none() && !cli.mcp && cli.min_nodes.is_some() {
        eprintln!("Warning: --min-nodes has no effect without --similarity");
    }
    let mut threshold_reset = false;
    if let Some(semantic) = &mut opts.semantic
        && !(semantic.threshold > 0.0 && semantic.threshold <= 1.0)
    {
        let default = catalog::thresholds(&semantic.model, None, None).across;
        eprintln!(
            "Warning: --semantic-threshold: {} is outside (0, 1]; using {default}",
            semantic.threshold,
        );
        semantic.threshold = default;
        threshold_reset = true;
    }
    if let Some(semantic) = &mut opts.semantic
        && let Some(same) = semantic.same_threshold
        && !(same > 0.0 && same <= 1.0)
    {
        semantic.same_threshold = None;
        eprintln!(
            "Warning: --semantic-same-threshold: {same} is outside (0, 1]; using {}",
            ratio(semantic.thresholds().within)
        );
    }
    // A threshold the user set (and that was not replaced) means they have
    // taken charge of the scale; without one the fallback is a guess.
    let threshold_set = !threshold_reset
        && (cli.semantic_threshold.is_some()
            || config_result
                .config
                .semantic
                .as_ref()
                .is_some_and(|s| s.threshold.is_some()));
    if let Some(semantic) = &opts.semantic
        && semantic.provider == cpd_semantic::Provider::Http
        && catalog::find(&semantic.model).is_none()
        && !threshold_set
    {
        let bars = semantic.thresholds();
        let (uses, flags) = match semantic.same_threshold {
            Some(_) => (
                format!("{} across languages", ratio(bars.across)),
                "--semantic-threshold",
            ),
            None => (
                format!(
                    "{} across languages and {} within one",
                    ratio(bars.across),
                    ratio(bars.within)
                ),
                "--semantic-threshold and --semantic-same-threshold",
            ),
        };
        eprintln!(
            "Warning: --semantic: jscpd has no calibrated thresholds for {}, so it uses {uses}. Check the scores of a few pairs you know and set {flags}; --semantic-models lists the models jscpd has calibrated",
            semantic.model,
        );
    }
    // The boundary rules run the model without --semantic, with every
    // setting of it but the scope.
    let idle_flags: Vec<&str> = opts
        .semantic_flags
        .iter()
        .copied()
        .filter(|flag| opts.boundaries.is_none() || *flag == "--semantic-scope")
        .collect();
    if opts.semantic.is_none() && !idle_flags.is_empty() {
        let (last, rest) = idle_flags.split_last().unwrap_or((&"", &[]));
        let flags = match rest {
            [] => format!("{last} has"),
            _ => format!("{} and {last} have", rest.join(", ")),
        };
        eprintln!("Warning: {flags} no effect without --semantic");
    }
    if let Some(semantic) = &opts.semantic
        && semantic.rebuild_cache
        && !semantic.cache
    {
        eprintln!(
            "Warning: --semantic-rebuild-cache has no effect: the config file turns the cache off (\"cache\": false)"
        );
    }
    // The walk skips a glob that fails to compile: the files --ignore was to
    // leave out are scanned, and --pattern lets every file through.
    let (ignore, added) = opts.ignore.split_at(opts.ignore.len() - opts.ignore_added);
    let globs = ignore
        .iter()
        .map(|glob| ("--ignore", glob))
        .chain(added.iter().map(|glob| ("--ignore-add", glob)));
    for (flag, glob) in globs.chain(opts.pattern.iter().map(|glob| ("--pattern", glob))) {
        if let Err(e) = globset::Glob::new(glob) {
            eprintln!(
                "Warning: {flag}: invalid glob '{glob}' is skipped: {}",
                e.kind()
            );
        }
    }
    // The tokenizer skips an --ignore-pattern that fails to compile, so a
    // typo would otherwise disable the pattern with no feedback.
    for pattern in &opts.ignore_patterns {
        if let Err(e) = regex::Regex::new(pattern) {
            eprintln!(
                "Warning: --ignore-pattern: invalid regex '{}' is skipped: {}",
                pattern,
                e.to_string().lines().last().unwrap_or_default()
            );
        }
    }
    check_format_names(&opts)?;
    check_kinds(&opts, cli.mcp)?;
    if let Some(problem) = options::report_name_problem(&opts.report_name) {
        return Err(fatal(format!("--report-name: {problem}")));
    }
    if cli.output.is_none() && options::is_inside_git_dir(&opts.output_dir) {
        return Err(fatal(format!(
            "output: {:?} is inside a .git folder, and a config file cannot send reports there; use another folder",
            opts.output_dir
        )));
    }
    // --changed writes the baseline without --update-baseline.
    if let Some(baseline) = &opts.baseline
        && cli.baseline.is_none()
        && (options::is_inside_git_dir(baseline)
            // A link at the path itself is replaced where it stands.
            || baseline.parent().is_some_and(options::is_inside_git_dir))
    {
        return Err(fatal(format!(
            "baseline: {baseline:?} is inside a .git folder, and a config file cannot put it there; use another path"
        )));
    }
    Ok(opts)
}

/// An unknown `--kind` is an error: a typo would otherwise filter out every
/// clone and report a clean scan. A kind whose detector is off is a warning —
/// the filter never switches detection on behind the user's back. `--mcp`
/// is the exception: there `--kind` names the kinds its tools look for by
/// default, and the server switches on what they need.
fn check_kinds(opts: &Options, mcp: bool) -> Result<(), Exit> {
    let kinds = parse_kinds(&opts.kind).map_err(|e| fatal(format!("--kind: {e}")))?;
    if mcp {
        return Ok(());
    }
    let normalizing = opts.ignore_identifiers || opts.ignore_literals || opts.ignore_annotations;
    let gap = opts.max_gap_lines > 0;
    let ast = opts.similarity.is_some();
    for kind in kinds {
        let missing = match kind {
            KindFilter::Renamed if !normalizing => {
                "--ignore-identifiers, --ignore-literals or --ignore-annotations"
            }
            KindFilter::Gap if !gap => "--max-gap-lines",
            KindFilter::Ast if !ast => "--similarity",
            KindFilter::Similar if !gap && !ast => "--max-gap-lines or --similarity",
            KindFilter::Semantic if opts.semantic.is_none() => "--semantic",
            _ => continue,
        };
        eprintln!(
            "Warning: --kind {}: no such clones are found without {missing}",
            kind.as_str()
        );
    }
    Ok(())
}

fn parse_kinds(raw: &[String]) -> Result<Vec<KindFilter>, String> {
    raw.iter().map(|k| k.parse()).collect()
}

/// Unknown names in --format are an error: a typo like 'cs' would otherwise
/// match 0 files and report a clean scan with exit 0 (#964, #1047). In
/// --cross-formats they are a warning. Custom formats from --formats-exts
/// (and, for --format, --formats-names) are legal in both.
fn check_format_names(opts: &Options) -> Result<(), Exit> {
    let known = cpd_tokenizer::formats::list_formats();
    let unknown: Vec<&str> = opts
        .formats
        .iter()
        .map(String::as_str)
        .filter(|f| {
            !known.contains(f)
                && !opts.formats_exts.contains_key(*f)
                && !opts.formats_names.contains_key(*f)
        })
        .collect();
    if !unknown.is_empty() {
        eprintln!(
            "Error: --format: '{}' is not a supported format (run with --list to see supported formats)",
            unknown.join("', '")
        );
        return Err(Exit(1));
    }
    for format in opts.cross_formats.iter().flatten() {
        if !known.contains(&format.as_str()) && !opts.formats_exts.contains_key(format) {
            eprintln!("Warning: --cross-formats: unknown format '{}'", format);
        }
    }
    Ok(())
}

/// The dependent baseline flags are gates and must not silently no-op without
/// a baseline source. Clap already rejects CLI-level combinations of
/// --baseline-from-ref with --baseline/--update-baseline; this catches
/// config-file/CLI mixes too.
fn validate_baseline_flags(opts: &Options) -> Result<(), Exit> {
    let has_baseline = opts.baseline.is_some();
    let has_ref = opts.baseline_from_ref.is_some();
    // --changed keeps a baseline file of its own unless a ref gives one.
    let has_file = has_baseline || (opts.changed && !has_ref);
    let problem = if has_baseline && has_ref {
        Some("use either --baseline or --baseline-from-ref, not both")
    } else if opts.update_baseline && !has_file {
        Some("--update-baseline requires --baseline <file> or --changed")
    } else if opts.changed_only && opts.update_baseline {
        Some(
            "--update-baseline writes the clones of every file, and --changed-only scans the changed ones only",
        )
    } else if opts.changed_only && (opts.history.is_some() || opts.history_since.is_some()) {
        Some("--history needs a scan of every file, and --changed-only scans the changed ones only")
    } else if opts.fail_on_new_clones.is_some() && !has_file && !has_ref {
        Some(
            "--fail-on-new-clones requires --baseline <file>, --baseline-from-ref <ref> or --changed",
        )
    } else if opts.new_only && !has_file && !has_ref {
        Some("--new-only requires --baseline <file>, --baseline-from-ref <ref> or --changed")
    } else {
        None
    };
    problem.map_or(Ok(()), |message| Err(fatal(message)))
}

/// The paths to scan: the current directory when none are given, each one
/// required to exist, canonicalized under --absolute.
fn scan_paths(opts: &Options) -> Result<Vec<PathBuf>, Exit> {
    let paths = if opts.paths.is_empty() {
        vec![std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))]
    } else {
        opts.paths.clone()
    };
    // A scan path that does not exist is an error, not an empty scan (#1047):
    // the walker would otherwise skip it and report a clean run with exit 0.
    let missing: Vec<&PathBuf> = paths.iter().filter(|p| !p.exists()).collect();
    if !missing.is_empty() {
        for p in &missing {
            eprintln!("Error: path does not exist: {}", p.display());
        }
        return Err(Exit(1));
    }
    Ok(match opts.absolute {
        true => paths
            .into_iter()
            .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
            .collect(),
        false => paths,
    })
}

fn run_config(opts: &Options, paths: &[PathBuf]) -> RunConfig {
    RunConfig {
        paths: paths.to_vec(),
        min_tokens: opts.min_tokens,
        min_lines: opts.min_lines,
        max_lines: opts.max_lines,
        max_gap_lines: opts.max_gap_lines,
        similarity: opts.similarity,
        min_nodes: opts.min_nodes,
        // Only the boundary check reads tests; see `boundaries`.
        similarity_tests: false,
        all_similar: opts.reporters.iter().any(|r| r == "edn"),
        mode: opts.mode,
        formats: opts.formats.clone(),
        ignore: opts.ignore.clone(),
        code_ignore_patterns: opts.ignore_patterns.clone(),
        max_size: opts.max_size,
        no_gitignore: opts.no_gitignore,
        follow_symlinks: opts.follow_symlinks,
        skip_local: opts.skip_local,
        skip_isolated: opts
            .skip_isolated
            .iter()
            .map(|group| group.iter().map(PathBuf::from).collect())
            .collect(),
        blame: opts.blame,
        workers: opts.workers,
        ignore_case: opts.ignore_case,
        ignore_identifiers: opts.ignore_identifiers,
        blind_identifiers: opts.blind_identifiers,
        ignore_literals: opts.ignore_literals,
        ignore_annotations: opts.ignore_annotations,
        no_prose: opts.no_prose,
        formats_exts: opts.formats_exts.clone(),
        formats_names: opts.formats_names.clone(),
        pattern: opts.pattern.clone(),
        cross_formats: opts.cross_formats.clone(),
        // Validated by check_kinds while the options were loaded.
        kinds: parse_kinds(&opts.kind).unwrap_or_default(),
        // Only the detection run embeds; see `with_semantic`.
        passes: Vec::new(),
        // Only the detection run narrows; see `detect_and_report`.
        only_files: None,
        skip_files: Vec::new(),
        // The patterns see a recording's files under the HAR file, not in
        // the temporary folder they were written to.
        match_as: opts.har.iter().cloned().collect(),
    }
}

/// `--semantic` only changes the one-shot detection run (and the base-ref
/// scan it is compared with) and the MCP server's tools: the other modes
/// read percentages that must not move because an embedding model was asked,
/// and scanning every commit of `--history` through a model would take
/// hours.
fn warn_semantic_ignored(cli: &Cli, opts: &Options) {
    if opts.semantic.is_none() {
        return;
    }
    let mode = if opts.dead_code {
        "--dead-code"
    } else if cli.complexity {
        "--complexity"
    } else if cli.dashboard {
        "--dashboard"
    } else if cli.health {
        "--health"
    } else {
        return;
    };
    eprintln!("Warning: --semantic is ignored by {mode}");
}

/// `--changed` picks among the clones of the detection run, which the other
/// modes do not make. On the command line clap refuses the pair; this is for
/// a config file that turns it on.
fn warn_changed_ignored(cli: &Cli, opts: &Options) {
    if !opts.changed {
        return;
    }
    let mode = if opts.dead_code {
        "--dead-code"
    } else if cli.compare {
        "--compare"
    } else if cli.complexity {
        "--complexity"
    } else if cli.dashboard {
        "--dashboard"
    } else if cli.health {
        "--health"
    } else if cli.mcp {
        "--mcp"
    } else {
        return;
    };
    let flag = match opts.changed_only {
        true => "--changed-only",
        false => "--changed",
    };
    eprintln!("Warning: {flag} is ignored by {mode}");
}

/// `--history` scans every commit as a clone run, a dashboard or a health
/// badge does, which `--dead-code`, `--compare` and the MCP server do not.
/// `--complexity` says so itself; clap refuses `--lsp` with it.
fn warn_history_ignored(cli: &Cli, opts: &Options) {
    if history::HistorySpec::from_options(opts).is_none() {
        return;
    }
    let mode = if opts.dead_code {
        "--dead-code"
    } else if cli.compare {
        "--compare"
    } else if cli.mcp {
        "--mcp"
    } else {
        return;
    };
    eprintln!("Warning: --history is ignored by {mode}");
}

/// `--report-name` names the files of a clone report. The other modes write
/// files of their own names, and say so rather than ignore it quietly.
fn warn_report_name_ignored(cli: &Cli, opts: &Options) {
    if opts.report_name == cpd_reporter::reporter::DEFAULT_REPORT_NAME {
        return;
    }
    let (mode, files) = if opts.dead_code {
        ("--dead-code", "basta-report.*")
    } else if cli.compare {
        ("--compare", "jscpd-compare.*")
    } else if cli.dashboard {
        ("--dashboard", "jscpd-dashboard.*")
    } else if cli.health {
        ("--health", "jscpd-health.*")
    } else {
        return;
    };
    eprintln!("Warning: --report-name is ignored by {mode}, which writes {files}");
}

/// The detection run with the semantic pass switched on when `--semantic`
/// asks for it. Fails before the scan when the embedder cannot work: the
/// local model is missing, say.
fn with_semantic(opts: &Options, run_config: &RunConfig) -> Result<RunConfig, Exit> {
    let mut config = run_config.clone();
    if let Some(options) = &opts.semantic {
        let embedder = cpd_semantic::embedder(options, &opts.paths, opts.silent)
            .map_err(|e| fatal(format!("--semantic: {e}")))?;
        config
            .passes
            .push(std::sync::Arc::new(cpd_semantic::SemanticPass::new(
                embedder,
                options.thresholds(),
                options.scope,
            )));
    }
    Ok(config)
}

fn detect_and_report(
    cli: &Cli,
    opts: &Options,
    paths: &[PathBuf],
    run_config: &RunConfig,
    repeats: Option<&[RepeatedResponse]>,
) -> Result<(), Exit> {
    let timer = std::time::Instant::now();
    // --history: the commits are chosen before the scan, so that a range
    // git cannot read fails at once, and every point is scored for health
    // as far as the options of this run allow.
    let series = match history::HistorySpec::from_options(opts) {
        Some(spec) if history_shown(cli, opts, HISTORY_REPORTERS) => Some((
            history::select(&spec, paths).map_err(fatal)?,
            history_health(cli, opts, paths),
        )),
        _ => None,
    };
    let changed = match opts.changed {
        true => Some(changed::Changed::list(paths, opts.baseline.as_deref()).map_err(fatal)?),
        false => None,
    };
    let mut semantic_config = with_semantic(opts, run_config)?;
    if let Some(changed) = &changed {
        // The baseline file is jscpd's, not code to compare.
        semantic_config
            .skip_files
            .push(changed.baseline_path().to_path_buf());
    }
    // The boundary rules and their model, before the scan: a rule that is
    // wrong or a model that is missing stops the run here.
    let boundaries = match &opts.boundaries {
        Some(setting) => Some(
            boundaries::Checker::new(setting, paths, opts.silent)
                .map_err(|e| fatal(format!("boundaries: {e}")))?,
        ),
        None => None,
    };
    // --changed-only scans the changed files alone; a baseline of HEAD still
    // takes every file.
    let narrowed = changed
        .as_ref()
        .filter(|_| opts.changed_only)
        .map(|changed| RunConfig {
            only_files: Some(changed.files()),
            ..semantic_config.clone()
        });
    // The working tree's dead code, for the health of the series' last
    // point: analyzed beside the clone scan as a commit's is, unless
    // --workers holds the run to its threads; then after the run is timed.
    let tree_health = series
        .as_ref()
        .and_then(|(_, health)| health.as_ref())
        .filter(|health| health.reads_dead_code());
    let beside = opts
        .workers
        .is_none()
        .then(|| history::series_workers(None).1)
        .flatten();
    let (run_result, dead_code_beside) = std::thread::scope(|scope| {
        let dead_code = tree_health
            .zip(beside)
            .map(|(health, workers)| scope.spawn(move || health.dead_code(paths, Some(workers))));
        let result = run(narrowed.as_ref().unwrap_or(&semantic_config));
        let dead_code = dead_code.map(|analysis| {
            analysis.join().unwrap_or_else(|_| {
                eprintln!(
                    "Warning: dead-code analysis failed; the working tree's health goes without dead code"
                );
                None
            })
        });
        (result, dead_code)
    });
    let run_result = run_result.map_err(fatal)?;
    let mut clones = run_result.clones;
    let mut similar = run_result.similar;
    let mut statistics = run_result.statistics;

    let canonical_roots = canonical_roots(paths);
    display_paths(&mut clones, opts.absolute, &canonical_roots);
    display_paths(&mut similar, opts.absolute, &canonical_roots);
    apply_baseline(
        opts,
        &semantic_config,
        changed.as_ref(),
        &mut clones,
        &mut statistics,
    )?;
    // The clones and totals of the last point of --history: the whole tree
    // under --changed too, and no semantic clone, as the commits are
    // scanned without the semantic pass.
    let tree = series.as_ref().map(|_| {
        let plain: Vec<CpdClone> = clones
            .iter()
            .filter(|c| !c.kind.is_semantic())
            .cloned()
            .collect();
        let totals = match opts.semantic {
            Some(_) => cpd_finder::statistics::compute(&run_result.sources, &plain),
            None => statistics.clone(),
        };
        (plain, totals)
    });
    // The files are those of the whole scan, every one of them compared; the
    // clones are those of the changed files.
    if let Some(changed) = &changed {
        changed.retain(&mut clones);
        changed.retain(&mut similar);
        // A line only the dropped token clones held counts again.
        cpd_similarity::discount_token_clones(&mut clones);
        statistics = cpd_finder::statistics::compute(&run_result.sources, &clones);
        cpd_reporter::baseline::apply_to_stats(&clones, &mut statistics);
    }
    let blame_data = blame(opts, paths, &mut clones);
    // Every file of the scan, whatever --changed reports of the clones.
    let boundary_report = match &boundaries {
        Some(checker) => {
            let mut report = checker
                .check(opts, &semantic_config)
                .map_err(|e| fatal(format!("boundaries: {e}")))?;
            for fragment in report.fragments_mut() {
                display_path(fragment, opts.absolute, &canonical_roots);
            }
            Some(report)
        }
        None => None,
    };
    // Captured after blame and the boundary rules, so their time is
    // included.
    let elapsed = timer.elapsed();

    // Opt-in codebase summary. Computed after detection from data already in
    // memory; when --summary is off this is a no-op and detection output is
    // byte-identical to previous releases.
    let summary = opts.summary.then(|| {
        cpd_core::summary::compute_summary(
            &run_result.sources,
            &clones,
            opts.summary_top,
            opts.summary_by,
            |id| display_source_path(id, opts.absolute, &canonical_roots),
        )
    });
    let history = match (series, tree) {
        (Some((selection, health)), Some((plain, totals))) => {
            let dead_code = match dead_code_beside {
                Some(dead_code) => dead_code,
                None => health
                    .as_ref()
                    .filter(|health| health.reads_dead_code())
                    .and_then(|health| health.dead_code(paths, opts.workers)),
            };
            let working_tree = working_tree_point(
                opts,
                health.as_ref(),
                dead_code.as_ref(),
                &run_result.sources,
                &plain,
                &totals,
                &canonical_roots,
            );
            // The commits are scanned as the working tree was, the files
            // the scan leaves out included, but without the semantic pass.
            let config = RunConfig {
                skip_files: semantic_config.skip_files.clone(),
                ..run_config.clone()
            };
            Some(history(
                opts,
                &config,
                &selection,
                health.as_ref(),
                working_tree,
            )?)
        }
        _ => None,
    };

    let reporter_opts = ReporterOptions {
        output_dir: opts.output_dir.clone(),
        threshold: opts.threshold,
        // Responses are mostly minified, one line each.
        threshold_by_tokens: opts.har.is_some(),
        blame: opts.blame,
        no_colors: opts.no_colors,
        blame_data,
        absolute: opts.absolute,
        // Bundled at build time; matches what `cpd --version` prints (#915).
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        sarif_error_tokens: opts.sarif_error_tokens,
        report_name: opts.report_name.clone(),
        sarif_root: sarif_root(opts),
    };
    let plan = plan_reporters(opts);
    let ctx = ReportContext::new(&statistics, elapsed)
        .with_summary(summary.as_ref())
        .with_history(history.as_ref())
        .with_similar(&similar)
        .with_boundaries(boundary_report.as_ref())
        .with_repeats(repeats);
    // The totals, the threshold and the exit code stay those of every clone.
    let new_clones: Vec<CpdClone>;
    let listed = match opts.new_only {
        true => {
            new_clones = clones.iter().filter(|c| c.is_new).cloned().collect();
            &new_clones
        }
        false => &clones,
    };
    let outcome = run_reporters(&plan, &reporter_opts, listed, &ctx, &opts.output_dir);
    if !plan.silent {
        print_time_and_tips(opts, elapsed);
    }
    warn_skipped(opts, &run_result.skipped, &canonical_roots);
    exit_status(
        opts,
        &statistics,
        clones.is_empty(),
        boundary_report.as_ref(),
        outcome,
    )
}

/// Canonical scan roots, a file's being its directory, so fragment paths can
/// be stripped of them (macOS /var → /private/var included). Several roots
/// give way to the folder that holds them all, so `dir-a/b.ts` and
/// `dir-b/b.ts` don't both show as `b.ts` (#1324).
fn canonical_roots(paths: &[PathBuf]) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = paths
        .iter()
        .map(|p| {
            let canonical = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
            match canonical.is_file() {
                true => canonical
                    .parent()
                    .map(|d| d.to_path_buf())
                    .unwrap_or(canonical),
                false => canonical,
            }
        })
        .collect();
    match cpd_core::paths::common_ancestor(&roots) {
        Some(common) => vec![common],
        None => roots,
    }
}

/// Make source ids scan-root-relative for display and SARIF, keeping the scan
/// root on each fragment so reporters can still read the file; or absolute
/// under --absolute.
///
/// Source ids arrive from the finder as the walked path anchored at the
/// canonical scan root: a file reached through a symlink keeps the name it
/// was found by (#1059).
fn display_paths(clones: &mut [CpdClone], absolute: bool, canonical_roots: &[PathBuf]) {
    for clone in clones {
        for fragment in [&mut clone.fragment_a, &mut clone.fragment_b] {
            display_path(fragment, absolute, canonical_roots);
        }
    }
}

/// [`display_paths`] for one fragment.
fn display_path(
    fragment: &mut cpd_core::models::Fragment,
    absolute: bool,
    canonical_roots: &[PathBuf],
) {
    match absolute {
        true => make_path_absolute(&mut fragment.source_id),
        false => relativize_to_scan_root(fragment, canonical_roots),
    }
}

/// Mark clones absent from the baseline as new and fill the newClones and
/// newDuplicatedLines statistics (#944). Runs after path relativization so
/// fingerprint file reads resolve.
fn apply_baseline(
    opts: &Options,
    run_config: &RunConfig,
    changed: Option<&changed::Changed>,
    clones: &mut [CpdClone],
    statistics: &mut Statistics,
) -> Result<(), Exit> {
    use cpd_reporter::baseline;
    if let Some(changed) = changed {
        return apply_changed_baseline(opts, run_config, changed, clones, statistics);
    }
    if let Some(baseline_path) = &opts.baseline {
        let outcome = baseline::apply(clones, statistics, baseline_path, opts.update_baseline)
            .map_err(fatal)?;
        if let Some(update) = outcome.update {
            print_baseline_update(baseline_path, &update);
        }
        if outcome.old_format && !opts.silent {
            eprintln!(
                "Baseline {} has the fingerprints of jscpd 5.4.3 and older, rewrite it with --update-baseline once, then edits of whitespace, comments and code next to a clone keep it known",
                baseline_path.display()
            );
        }
    } else if let Some(base_ref) = &opts.baseline_from_ref {
        // Stateless variant: scan the base ref's tree with the same
        // configuration and compare against that ephemeral baseline.
        let base = baseline_ref::baseline_from_ref(base_ref, run_config).map_err(fatal)?;
        baseline::apply_in_memory(clones, statistics, &base);
    }
    Ok(())
}

/// [`apply_baseline`] under --changed: the baseline comes from a ref, from
/// the working tree with --update-baseline, or else is the baseline of HEAD
/// the file keeps. Every clone of the scan counts against it, and the
/// clones of the changed files take the new marks of their fingerprint
/// first, since the others are about to be dropped.
fn apply_changed_baseline(
    opts: &Options,
    run_config: &RunConfig,
    changed: &changed::Changed,
    clones: &mut [CpdClone],
    statistics: &mut Statistics,
) -> Result<(), Exit> {
    use cpd_reporter::baseline::{self, BaselineError, BaselineFile};
    let path = changed.baseline_path();
    let fingerprints = baseline::compute_fingerprints(clones);
    let base = if let Some(base_ref) = &opts.baseline_from_ref {
        baseline_ref::baseline_from_ref(base_ref, run_config).map_err(fatal)?
    } else if opts.update_baseline {
        match baseline::load(path) {
            Ok(file) => file,
            Err(BaselineError::Missing { .. }) => BaselineFile::empty(),
            Err(e) => return Err(fatal(e)),
        }
    } else {
        let key = changed.scan_key(&scan_options(opts));
        let own = (!opts.changed_only).then_some((&*clones, fingerprints.as_slice()));
        changed.baseline(run_config, &key, own).map_err(fatal)?
    };
    let first = changed.touching(clones);
    let matching = baseline::matching_fingerprints(clones, &base, &fingerprints);
    baseline::mark_new_first(clones, &matching, &base, &first);
    baseline::apply_to_stats(clones, statistics);
    if opts.update_baseline {
        // The user's baseline: no commit in it, so it is kept as it is.
        let rebuilt = baseline::build(&fingerprints);
        baseline::save(path, &rebuilt).map_err(fatal)?;
        print_baseline_update(
            changed::from_working_dir(path),
            &baseline::diff(&base, &baseline::build(&matching)),
        );
    }
    Ok(())
}

fn print_baseline_update(path: &Path, update: &cpd_reporter::baseline::UpdateSummary) {
    eprintln!(
        "Baseline {} updated: {} fingerprints added, {} removed ({} total)",
        path.display(),
        update.added,
        update.removed,
        update.total
    );
}

/// The options a --changed baseline is built with: those --debug prints,
/// without the ones that change only the report or the exit code.
fn scan_options(opts: &Options) -> serde_json::Value {
    const REPORT_ONLY: &[&str] = &[
        "paths",
        "har",
        "reporters",
        "output_dir",
        "report_name",
        "exit_code",
        "threshold",
        "baseline",
        "update_baseline",
        "fail_on_new_clones",
        "fail_on_empty",
        "new_only",
        "baseline_from_ref",
        "changed",
        "changed_only",
        "blame",
        "workers",
        "no_colors",
        "absolute",
        "git_root",
        "no_tips",
        "silent",
        "summary",
        "summary_top",
        "summary_by",
        "history",
        "history_since",
        "history_every",
        "history_limit",
        // The rules judge the clones; they change none of them.
        "boundaries",
    ];
    let mut options = serde_json::to_value(MergedConfig::from_options(opts)).unwrap_or_default();
    if let Some(fields) = options.as_object_mut() {
        for key in REPORT_ONLY {
            fields.remove(*key);
        }
    }
    options
}

/// Git blame for every fragment, when --blame asks for it.
fn blame(opts: &Options, paths: &[PathBuf], clones: &mut [CpdClone]) -> BlameMap {
    if !opts.blame {
        return BlameMap::new();
    }
    let Some(first) = paths.first() else {
        return BlameMap::new();
    };
    let repo_root = match find_vcs_root(first) {
        Some((root, Vcs::Git)) => root,
        Some((_, Vcs::Jj)) => {
            eprintln!(
                "Warning: --blame: {} is a jj workspace that is not colocated with git, the report gets no blame",
                first.display()
            );
            return BlameMap::new();
        }
        None => PathBuf::from("."),
    };
    cpd_finder::blame::enrich(clones, &repo_root)
}

/// The duplication and health trend over git history (#1002): one scan per
/// selected commit in a temporary worktree, then `working_tree`, the point
/// of the current run.
fn history(
    opts: &Options,
    run_config: &RunConfig,
    selection: &history::Selection,
    health: Option<&history::HealthScan>,
    working_tree: cpd_core::history::HistoryPoint,
) -> Result<cpd_core::history::History, Exit> {
    let mut points =
        history::collect_history(selection, run_config, health, !opts.silent).map_err(fatal)?;
    points.push(working_tree);
    Ok(cpd_core::history::History {
        range: selection.range.clone(),
        sampled_from: selection.sampled_from,
        threshold: opts.threshold,
        points,
    })
}

/// How a clone run's `--history` scores each point for health: as
/// `--health` scores the same tree, with the dead-code options of the run.
/// What describes the working tree alone stays out, unread: the metrics of
/// --health-input and the compiler's Rust diagnostics. These options are
/// not the clone run's own, so one that is wrong costs the series its
/// health scores, or their dead code, with a warning, not the run.
fn history_health(cli: &Cli, opts: &Options, paths: &[PathBuf]) -> Option<history::HealthScan> {
    let config = cpd_core::health::HealthConfig {
        metrics: Vec::new(),
        ..opts.health.clone()
    };
    if let Err(e) = cpd_core::health::validate(&config) {
        eprintln!("Warning: health: {e}; the --history series goes without health scores");
        return None;
    }
    let mut notes = Vec::new();
    let dead_code = dead_code::config_noting(cli, opts, paths, false, false, &mut notes);
    for note in notes {
        match note.strip_prefix("Error: ") {
            Some(problem) => eprintln!("Warning: {problem}"),
            None => eprintln!("{note}"),
        }
    }
    let dead_code = dead_code.unwrap_or_else(|()| {
        eprintln!("Warning: --history: the health of the series is scored without dead code");
        None
    });
    let health = history::HealthScan::new(dead_code, config);
    // As --health and --dashboard say: dead-code analysis needs whole files.
    if health.reads_dead_code() && opts.max_lines.is_some() {
        eprintln!(
            "Warning: --max-lines applies to duplication and complexity, not to the dead code of the --history health scores"
        );
    }
    Some(health)
}

/// The last point of a `--history` series: the totals of the tree this run
/// scanned, from its `clones` and their `statistics`, and its health, from
/// those and its `dead_code`.
fn working_tree_point(
    opts: &Options,
    health: Option<&history::HealthScan>,
    dead_code: Option<&cpd_core::deadcode::Report>,
    sources: &[cpd_core::models::SourceStats],
    clones: &[CpdClone],
    statistics: &Statistics,
    canonical_roots: &[PathBuf],
) -> cpd_core::history::HistoryPoint {
    let point = health.map(|health| {
        let summary = dashboard::full_summary(sources, clones, |id| {
            display_source_path(id, opts.absolute, canonical_roots)
        });
        health.score(&summary, clones, dead_code.map(|report| &report.statistics))
    });
    history::working_tree_point(statistics, point)
}

/// Which reporters run, in which order.
#[derive(Debug, PartialEq)]
struct ReporterPlan {
    /// Print to stdout: ai, console, console-full, silent, xcode.
    console: Vec<String>,
    /// Write files and print "saved to": badge, csv, html, json, markdown,
    /// sarif, xml.
    files: Vec<String>,
    /// The threshold check runs last, and once.
    threshold: bool,
    /// No timing line or tips.
    silent: bool,
}

/// `time` is dropped (timing is automatic); --silent swaps console reporters
/// for `silent`; `threshold` is pulled out to run last, and added whenever
/// --threshold is set.
fn plan_reporters(opts: &Options) -> ReporterPlan {
    let mut names: Vec<String> = opts
        .reporters
        .iter()
        .filter(|r| *r != "time")
        .cloned()
        .collect();
    if opts.silent {
        names.retain(|r| !is_console_reporter(r));
        names.push("silent".to_string());
    }
    names.retain(|r| r != "threshold");
    let threshold = opts.threshold.is_some() || opts.reporters.iter().any(|r| r == "threshold");
    // The threshold reporter prints, so it counts against silence; with no
    // reporter at all, or only `silent`, there is nothing to time.
    let silent = opts.silent || (!threshold && names.iter().all(|r| r == "silent"));
    let (console, files) = names.into_iter().partition(|r| is_console_reporter(r));
    ReporterPlan {
        console,
        files,
        threshold,
        silent,
    }
}

/// What running the reporters found.
struct ReportOutcome {
    threshold_exceeded: bool,
    failed: bool,
}

fn run_reporters(
    plan: &ReporterPlan,
    reporter_opts: &ReporterOptions,
    clones: &[CpdClone],
    ctx: &ReportContext,
    output_dir: &Path,
) -> ReportOutcome {
    let threshold = ["threshold".to_string()];
    let last: &[String] = if plan.threshold { &threshold } else { &[] };
    let mut outcome = ReportOutcome {
        threshold_exceeded: false,
        failed: false,
    };
    for reporter_name in plan.console.iter().chain(&plan.files).chain(last) {
        let Some(reporter) = create_reporter(normalize_reporter_name(reporter_name), reporter_opts)
        else {
            eprintln!("Warning: unknown reporter '{}'", reporter_name);
            continue;
        };
        match reporter.report(clones, ctx, output_dir) {
            Ok(()) => {}
            Err(ReporterError::ThresholdExceeded { actual, threshold }) => {
                let unit = if reporter_opts.threshold_by_tokens {
                    " of tokens"
                } else {
                    ""
                };
                eprintln!(
                    "ERROR: jscpd found too many duplicates ({actual:.1}%{unit}) over threshold ({threshold:.1}%)"
                );
                outcome.threshold_exceeded = true;
            }
            Err(e) => {
                eprintln!("Reporter '{}' error: {}", reporter_name, e);
                outcome.failed = true;
            }
        }
    }
    outcome
}

fn print_time_and_tips(opts: &Options, elapsed: std::time::Duration) {
    let duration_ms = elapsed.as_secs_f64() * 1000.0;
    let (prefix, suffix) = if opts.no_colors {
        ("", "")
    } else {
        ("\x1b[90m", "\x1b[39m")
    };
    if duration_ms < 1000.0 {
        println!("{}time: {:.3}ms{}", prefix, duration_ms, suffix);
    } else {
        println!("{}time: {:.2}s{}", prefix, elapsed.as_secs_f64(), suffix);
    }

    // Tips are interactive hints: skip them when stdout is a pipe or a file
    // (CI logs, agent hooks, `| grep`), like npm and cargo do.
    if opts.no_tips || !std::io::stdout().is_terminal() {
        return;
    }
    let (bold, bold_off) = if opts.no_colors {
        ("", "")
    } else {
        ("\x1b[1m", "\x1b[22m")
    };
    println!();
    println!(
        "{}\u{1f4a1} Auto-refactor with AI: {}{}npx skills add https://github.com/kucherenko/jscpd --skill dry-refactoring{}{}",
        prefix, bold, suffix, prefix, bold_off
    );
    println!(
        "{}\u{1f3a9} New: Gangsta Agents \u{2014} discipline your AI coding \u{2192} gangsta.page{}",
        prefix, suffix
    );
    println!(
        "{}\u{1f496} Support jscpd project \u{2192} https://opencollective.com/jscpd{}",
        prefix, suffix
    );
}

/// Names the files the scan left out for `--max-size` and `--max-lines`,
/// on stderr: nothing in the reports says they were not scanned (#1351).
fn warn_skipped(
    opts: &Options,
    skipped: &cpd_finder::orchestrate::Skipped,
    canonical_roots: &[PathBuf],
) {
    let limit = |bytes: u64| match bytes {
        b if b >= 1 << 20 && b % (1 << 20) == 0 => format!("{}mb", b >> 20),
        b if b >= 1 << 10 && b % (1 << 10) == 0 => format!("{}kb", b >> 10),
        b => format!("{b} bytes"),
    };
    let warnings = [
        (
            &skipped.too_big,
            format!(
                "larger than --max-size {}",
                limit(opts.max_size.unwrap_or_default())
            ),
        ),
        (
            &skipped.too_long,
            format!(
                "with more than --max-lines {} lines",
                opts.max_lines.unwrap_or_default()
            ),
        ),
    ];
    for (ids, why) in warnings {
        if !ids.is_empty() {
            let names: Vec<String> = ids
                .iter()
                .map(|id| display_source_path(id, opts.absolute, canonical_roots))
                .collect();
            eprintln!("{}", skipped_warning(&names, &why));
        }
    }
}

/// One warning line for the files `names` skipped for `why`: the first few
/// names, and how many more.
fn skipped_warning(names: &[String], why: &str) -> String {
    const SHOWN: usize = 5;
    let count = match names.len() {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    };
    let mut listed = names
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        listed.push_str(&format!(" and {} more", names.len() - SHOWN));
    }
    format!("Warning: jscpd skipped {count} {why}: {listed}")
}

/// How a completed run exits, after its reports were written.
fn exit_status(
    opts: &Options,
    statistics: &Statistics,
    no_clones: bool,
    boundaries: Option<&cpd_core::boundaries::BoundaryReport>,
    outcome: ReportOutcome,
) -> Result<(), Exit> {
    // Empty scans (#1047): every path exists, but nothing was analyzed — the
    // --format, --ignore or --pattern filters matched no file, or every file
    // was below --min-tokens. Warn by default so an intentionally empty tree
    // still passes; --fail-on-empty makes it fatal for CI jobs where an empty
    // result means a misconfigured scan. Reports were already written, so a
    // CI job can still inspect them.
    // --changed-only with no changed file it reads has nothing to scan.
    let empty_scan = statistics.total.sources == 0 && !opts.changed_only;
    if empty_scan && opts.fail_on_empty {
        eprintln!(
            "ERROR: jscpd analyzed no files (--fail-on-empty): check the paths and the --format, --ignore and --pattern filters"
        );
    } else if empty_scan {
        eprintln!(
            "Warning: jscpd analyzed no files: check the paths and the --format, --ignore and --pattern filters"
        );
    }
    if outcome.failed {
        eprintln!("ERROR: a reporter failed to write its output (see the message above)");
    }
    if outcome.failed || (empty_scan && opts.fail_on_empty) {
        return Err(Exit(1));
    }

    let new_clones_exceeded = match opts.fail_on_new_clones {
        // --update-baseline absorbs the current state; gating a run that just
        // accepted its clones would always fail on the pre-update state.
        Some(max_new) if !opts.update_baseline && statistics.total.new_clones > max_new => {
            eprintln!(
                "ERROR: jscpd found {} new clones not in the baseline (allowed: {})",
                statistics.total.new_clones, max_new
            );
            true
        }
        _ => false,
    };
    // A copy outside its boundary fails the run, whatever the duplication.
    let boundaries_broken = boundaries.is_some_and(|report| report.violations() > 0);
    if let Some(report) = boundaries.filter(|_| boundaries_broken) {
        eprintln!("ERROR: {}", boundaries_error(report));
    }
    if outcome.threshold_exceeded || new_clones_exceeded || boundaries_broken {
        return Err(Exit(1));
    }
    match opts.exit_code {
        Some(code) if !no_clones => Err(Exit(code)),
        _ => Ok(()),
    }
}

/// The error line of a run whose boundary rules found copies: how many, and
/// the rules they break.
fn boundaries_error(report: &cpd_core::boundaries::BoundaryReport) -> String {
    let total = report.violations();
    let rules: Vec<String> = report
        .rules
        .iter()
        .filter(|rule| !rule.violations.is_empty())
        .map(|rule| format!("{}: {}", rule.name, rule.violations.len()))
        .collect();
    let (copies, boundaries) = match total {
        1 => ("copy", "its boundary"),
        _ => ("copies", "their boundaries"),
    };
    format!(
        "jscpd found {total} {copies} of protected code outside {boundaries} ({})",
        rules.join(", ")
    )
}

/// Convert a source_id path to absolute if it isn't already.
fn make_path_absolute(source_id: &mut String) {
    let path = std::path::Path::new(source_id);
    if !path.is_absolute()
        && let Ok(abs) = std::fs::canonicalize(path)
    {
        *source_id = abs.to_string_lossy().into_owned();
    }
}

/// Display path for a summary entry: the same relativization applied to clone
/// fragments in `relativize_to_scan_root`, so per-file duplication matching
/// works on identical strings. Separators are normalized to `/` so a report
/// reads the same on Windows as everywhere else.
fn display_source_path(id: &str, absolute: bool, canonical_roots: &[std::path::PathBuf]) -> String {
    if absolute {
        return id.replace('\\', "/");
    }
    let path = std::path::Path::new(id);
    for root in canonical_roots {
        if let Ok(stripped) = path.strip_prefix(root) {
            return strip_dot_prefix(&stripped.to_string_lossy().replace('\\', "/"));
        }
    }
    strip_dot_prefix(&id.replace('\\', "/"))
}

/// Strip a leading `./` or `.\` component so paths are not dot-prefixed.
fn strip_dot_prefix(s: &str) -> String {
    s.strip_prefix("./")
        .or_else(|| s.strip_prefix(".\\"))
        .unwrap_or(s)
        .to_string()
}

/// Relativize a canonicalized `source_id` to its scan root and store the root
/// on the fragment so reporters can reconstruct the absolute path for file I/O.
///
/// The first matching canonical scan root is used. If no root matches, the
/// source_id is left unchanged (absolute) and source_root is set to None.
fn relativize_to_scan_root(
    fragment: &mut cpd_core::models::Fragment,
    canonical_roots: &[std::path::PathBuf],
) {
    let path = std::path::Path::new(&fragment.source_id);
    for root in canonical_roots {
        if let Ok(stripped) = path.strip_prefix(root) {
            fragment.source_root = Some(root.to_string_lossy().into_owned());
            fragment.source_id = strip_dot_prefix(&stripped.to_string_lossy());
            return;
        }
    }
    fragment.source_id = strip_dot_prefix(&fragment.source_id);
}

/// The folder SARIF and CodeClimate file paths start from when a scan path
/// lies inside it (#1353): the working directory, or with --git-root the root of the
/// repository that holds it, so a run inside a package of a monorepo writes
/// `packages/app/src/a.ts` where GitHub code scanning and GitLab look for it.
/// None when a scan path is above that folder or all are outside it, and for
/// a recording: its files are named by their URLs wherever the temporary
/// folder is.
fn sarif_root(opts: &Options) -> Option<PathBuf> {
    if opts.har.is_some() {
        return None;
    }
    let cwd = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .ok()?;
    let base = match find_vcs_root(&cwd).filter(|_| opts.git_root) {
        Some((root, _)) => root,
        None if !opts.git_root => cwd,
        None => {
            if opts
                .reporters
                .iter()
                .any(|r| matches!(r.as_str(), "sarif" | "codeclimate" | "gitlab"))
            {
                eprintln!(
                    "Warning: --git-root: {} is not in a git repository, report paths start there",
                    cwd.display()
                );
            }
            cwd
        }
    };
    cpd_core::paths::report_base(base, &opts.paths)
}

/// What the nearest version control folder above a path belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Vcs {
    /// A `.git` directory or file: a git checkout, a jj workspace colocated
    /// with git among them.
    Git,
    /// A `.jj` directory without `.git`: a jj workspace that is not
    /// colocated, its git store inside `.jj` and of no use to `git`.
    Jj,
}

/// Walk up from path to find the nearest folder with `.git` or `.jj`.
///
/// Canonicalizes `start` first: walking up a relative path terminates at the
/// empty path (e.g. parent of `pkg` is `""`), which both mis-reports a repo
/// rooted at the CWD as `""` and breaks the callers that canonicalize the
/// returned root.
pub(crate) fn find_vcs_root(start: &std::path::Path) -> Option<(std::path::PathBuf, Vcs)> {
    let start = std::fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let mut current = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start
    };

    loop {
        if current.join(".git").exists() {
            return Some((current, Vcs::Git));
        }
        if current.join(".jj").exists() {
            return Some((current, Vcs::Jj));
        }
        current = current.parent()?.to_path_buf();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(args: &[&str]) -> ReporterPlan {
        use clap::Parser;
        let argv: Vec<&str> = ["cpd"]
            .into_iter()
            .chain(args.iter().copied())
            .chain(["."])
            .collect();
        let cli = Cli::parse_from(argv);
        plan_reporters(&Options::from_cli_and_config(
            &cli,
            &cli::ConfigFile::default(),
        ))
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reporters_run_console_first_then_files_then_the_threshold() {
        let plan = plan(&["--reporters", "json,full,html,threshold,time"]);
        assert_eq!(plan.console, names(&["full"]));
        assert_eq!(plan.files, names(&["json", "html"]));
        assert!(plan.threshold, "listed as a reporter");
        assert!(!plan.silent);
    }

    #[test]
    fn silent_replaces_every_console_reporter() {
        let plan = plan(&["--silent", "--reporters", "console,ai,json"]);
        assert_eq!(plan.console, names(&["silent"]));
        assert_eq!(plan.files, names(&["json"]));
        assert!(plan.silent);
    }

    #[test]
    fn a_threshold_check_is_output_so_the_run_is_not_silent() {
        // `--reporters silent` alone prints nothing, not even the timing line;
        // adding --threshold adds a reporter that prints.
        assert!(plan(&["--reporters", "silent"]).silent);
        let with_threshold = plan(&["--reporters", "silent", "--threshold", "5"]);
        assert!(with_threshold.threshold);
        assert!(!with_threshold.silent);
        // --silent itself stays silent either way.
        assert!(plan(&["--silent", "--threshold", "5"]).silent);
    }

    #[test]
    fn normalize_reporter_name_full() {
        assert_eq!(normalize_reporter_name("full"), "console-full");
    }

    #[test]
    fn normalize_reporter_name_consolefull() {
        assert_eq!(normalize_reporter_name("consoleFull"), "console-full");
    }

    #[test]
    fn normalize_reporter_name_console_full() {
        assert_eq!(normalize_reporter_name("console-full"), "console-full");
    }

    #[test]
    fn normalize_reporter_name_console() {
        assert_eq!(normalize_reporter_name("console"), "console");
    }

    #[test]
    fn normalize_reporter_name_json() {
        assert_eq!(normalize_reporter_name("json"), "json");
    }

    #[test]
    fn is_console_reporter_aliases() {
        assert!(is_console_reporter("full"));
        assert!(is_console_reporter("consoleFull"));
        assert!(is_console_reporter("console-full"));
        assert!(is_console_reporter("console"));
        assert!(is_console_reporter("ai"));
        assert!(is_console_reporter("xcode"));
        assert!(is_console_reporter("silent"));
        assert!(!is_console_reporter("json"));
        assert!(!is_console_reporter("html"));
    }

    #[test]
    fn strip_dot_prefix_unix() {
        assert_eq!(strip_dot_prefix("./src/foo.rs"), "src/foo.rs");
        assert_eq!(strip_dot_prefix("src/foo.rs"), "src/foo.rs");
        assert_eq!(strip_dot_prefix(".hidden"), ".hidden");
    }

    #[test]
    fn strip_dot_prefix_windows() {
        assert_eq!(strip_dot_prefix(".\\src\\foo.rs"), "src\\foo.rs");
        assert_eq!(strip_dot_prefix(".\\foo.rs"), "foo.rs");
    }

    fn make_fragment(source_id: &str) -> cpd_core::models::Fragment {
        cpd_core::models::Fragment {
            source_id: source_id.to_string(),
            source_root: None,
            start: cpd_core::models::Location {
                line: 1,
                column: 0,
                offset: 0,
            },
            end: cpd_core::models::Location {
                line: 1,
                column: 0,
                offset: 0,
            },
            range: [0, 0],
            blame: None,
        }
    }

    #[test]
    fn relativize_strips_scan_root_prefix_and_sets_root() {
        let mut frag = make_fragment("/project/frontend/src/foo.rs");
        let roots = vec![std::path::PathBuf::from("/project/frontend")];
        relativize_to_scan_root(&mut frag, &roots);
        assert_eq!(frag.source_id, "src/foo.rs");
        assert_eq!(frag.source_root.as_deref(), Some("/project/frontend"));
    }

    #[test]
    fn relativize_keeps_absolute_when_outside_all_roots() {
        let mut frag = make_fragment("/elsewhere/src/foo.rs");
        let roots = vec![std::path::PathBuf::from("/project")];
        relativize_to_scan_root(&mut frag, &roots);
        assert_eq!(frag.source_id, "/elsewhere/src/foo.rs");
        assert!(frag.source_root.is_none());
    }

    #[test]
    fn relativize_uses_first_matching_root() {
        let mut frag = make_fragment("/project/frontend/src/foo.rs");
        let roots = vec![
            std::path::PathBuf::from("/project"),
            std::path::PathBuf::from("/project/frontend"),
        ];
        relativize_to_scan_root(&mut frag, &roots);
        assert_eq!(frag.source_id, "frontend/src/foo.rs");
        assert_eq!(frag.source_root.as_deref(), Some("/project"));
    }

    #[test]
    fn relativize_strips_dot_prefix() {
        let mut frag = make_fragment("./src/foo.rs");
        let roots = vec![std::path::PathBuf::from("/project")];
        relativize_to_scan_root(&mut frag, &roots);
        assert_eq!(frag.source_id, "src/foo.rs");
    }
}
