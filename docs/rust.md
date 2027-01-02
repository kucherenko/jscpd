# jscpd v5 (Rust Engine)

jscpd v5 is a Rust engine shipped as a self-contained binary: no runtime required, same CLI flags, reporters and `.jscpd.json` config as the earlier Node.js versions.

It is distributed under three names:

| Package | Installs commands | Notes |
|---------|-------------------|-------|
| [`jscpd`](https://www.npmjs.com/package/jscpd) | `jscpd` | Default install; installs the `jscpd` command |
| [`cpd`](https://www.npmjs.com/package/cpd) | `cpd` | Lighter package, shorter command only |
| [`jscpd` (crates.io)](https://crates.io/crates/jscpd) | `jscpd` **and** `cpd` | Rust-native install; both binaries |

All three install the identical Rust binary and accept the same CLI options. Only the crates.io install exposes both command names from a single package.

## Performance

A comparison against other copy/paste detectors (jscpd-rs, Duplo, Fallow, Simian, PMD CPD) on the repository's `fixtures/` corpus — timing, detection counts, cross-format detection and AI-token efficiency — is in [benchmark/BENCHMARK.md](../benchmark/BENCHMARK.md).

## Installation

```bash
# npm — installs the jscpd command
npm install -g jscpd
jscpd /path/to/code

# npm — installs only the cpd command (lighter)
npm install -g cpd
cpd /path/to/code

# crates.io — Rust-native install (exposes both jscpd and cpd commands)
cargo install jscpd
jscpd /path/to/code
cpd /path/to/code

# Nix — run without installing
nix run github:kucherenko/jscpd -- /path/to/code

# Nix — install permanently
nix profile install github:kucherenko/jscpd

# Homebrew (macOS/Linux)
brew install jscpd

# PyPI — platform wheels with the same binary (pip, pipx, uv)
pip install jscpd
uvx jscpd /path/to/code
```

The npm packages ship prebuilt binaries for 8 platforms — no Node.js runtime is required, the binary is self-contained:

| Platform | npm package | Rust target |
|----------|-------------|-------------|
| macOS arm64 | `jscpd-darwin-arm64` | `aarch64-apple-darwin` |
| macOS x64 | `jscpd-darwin-x64` | `x86_64-apple-darwin` |
| Linux arm64 (glibc) | `jscpd-linux-arm64-gnu` | `aarch64-unknown-linux-gnu` |
| Linux arm64 (musl) | `jscpd-linux-arm64-musl` | `aarch64-unknown-linux-musl` |
| Linux x64 (glibc) | `jscpd-linux-x64-gnu` | `x86_64-unknown-linux-gnu` |
| Linux x64 (musl) | `jscpd-linux-x64-musl` | `x86_64-unknown-linux-musl` |
| Windows arm64 | `jscpd-windows-arm64-msvc` | `aarch64-pc-windows-msvc` |
| Windows x64 | `jscpd-windows-x64-msvc` | `x86_64-pc-windows-msvc` |

The musl builds are static and run on any Linux. The glibc builds need glibc 2.34 or newer and the standard loader path, so on NixOS, and on Debian 11, Ubuntu 20.04 or RHEL 8 with npm, install the musl build:

```bash
npm install -g jscpd --libc=musl
```

The `jscpd` and `cpd` commands run the musl build when the glibc one is not installed, or when its loader is missing, as on NixOS. `pip install jscpd` picks the musl wheel by itself where glibc is older than 2.34.

The same binaries are attached to every [GitHub Release](https://github.com/kucherenko/jscpd/releases) as `jscpd-<platform>.tar.gz` with a `checksums.txt` and SLSA provenance, and packaged as a multi-arch Docker image at `ghcr.io/kucherenko/jscpd` (see [CI docs](ci-and-hooks.md#docker)).

## CLI Usage

The `jscpd` command is available after installing `jscpd` from npm; the `cpd` command is available after installing either `cpd` (npm) or `jscpd` (crates.io). Both commands accept the same options and are identical:

```bash
jscpd [OPTIONS] [PATH]...
jscpd [OPTIONS] [PATH]...
```

jscpd scans several paths together, as one project. When one path lies inside another, jscpd reads each file under it once. See [`fixtures/nested-paths-demo`](../fixtures/nested-paths-demo/README.md). Reports name a file by its path from the folder that holds all the scan paths, so `dir-a/b.ts` and `dir-b/b.ts` stay apart. See [`fixtures/same-name-demo`](../fixtures/same-name-demo/README.md).

A path can be a file, as in a pre-commit hook that passes the staged files. A file you name gets the format filters, `--pattern`, `--ignore` and `--max-size`, but not the ignore files: jscpd reads it even when `.gitignore` lists it. A named symlink is skipped unless `--follow-symlinks` is set, as in a walk. With it, the report names the file the link points to, while a link found in a folder keeps its own name. See [`fixtures/file-list-demo`](../fixtures/file-list-demo/README.md) for the rules and for timings of a long file list.

### Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--min-tokens` | `-k` | Minimum tokens in a clone | 50 |
| `--min-lines` | `-l` | Minimum lines in a clone | 5 |
| `--max-lines` | `-x` | Skip files with more than N lines; a warning names them | — |
| `--max-size` | `-z` | Skip files larger than SIZE (e.g. `1kb`, `1mb`, `100kb`); a warning names them | `1mb` |
| `--mode` | `-m` | Detection mode: `mild`, `weak`, `strict` | `mild` |
| `--ignore` | `-i` | Comma-separated globs of files and folders to leave out, e.g. `"**/dist/**,node_modules"`; a folder is left out with everything in it | — |
| `--ignore-pattern` | | Comma-separated regular expressions; source text matched by a pattern is excluded from clone detection. See [Ignoring source regions](#ignoring-source-regions) | — |
| `--workers` | | Number of worker threads for parallel tokenization/detection | auto: the CPUs jscpd may use, a container CPU limit included on Linux. `0` is auto too. See [Large monorepos and memory limits](monorepos.md#large-monorepos-and-memory-limits) |
| `--no-colors` | | Disable ANSI color output. Colors are also off when `NO_COLOR` is set or stdout is not a terminal (a pipe, a file, a CI log). `FORCE_COLOR` decides over both: `0` or `false` turns colors off, any other value on | off |
| `--absolute` | `-a` | Use absolute paths in reports | off |
| `--git-root` | | Start the file paths of the SARIF and CodeClimate reports at the root of the git repository that holds the working directory, not at the working directory: `cd packages/app && jscpd src --git-root -r sarif` writes `packages/app/src/a.ts`, where GitHub code scanning looks for it. Applies to `--dead-code` too. Config `gitRoot: true` | off |
| `--follow-symlinks` | | Follow symbolic links while walking. A file reached through a link is reported by the path it was found at (relative to the scan root, like any other file), and a file reachable through several paths is scanned once. v4 followed links by default | off |
| `--ignore-case` | | Ignore case of symbols in code (experimental) | off |
| `--ignore-identifiers[=MATCHING]` | | Treat identifiers as equal, so clones that differ only in variable, function or type names are found. Alone or as `=consistent`, two fragments match only when every name stands for one name on the other side; `=blind` lets any name match any other, in `--similarity` too, as jscpd 5.4 did. See [Type-2 clones](#type-2-clones-renamed-identifiers-literals-and-annotations) | off |
| `--ignore-literals` | | Treat all string literals as equal and all numeric literals as equal | off |
| `--ignore-annotations` | | Skip annotations and decorators (`@Name`, `@Name(...)`) before detection | off |
| `--no-prose` | | Leave the prose of Markdown files out of detection and of the line and token counts. See [Markdown prose](#markdown-prose) | off |
| `--skip-inline-tests` | | Leave the tests inside Rust files out of detection and of the line and token counts. See [Tests inside Rust files](#tests-inside-rust-files) | off |
| `--max-gap-lines` | | Merge clones of one file pair separated by at most N unmatched lines in both files into one near-miss clone reported as `similar`. See [Type-3 clones](#type-3-clones-near-miss-merging-with---max-gap-lines) | 0 (off) |
| `--similarity` | | Report pairs of functions whose structure is similar as `similar` clones: the share of subtrees their normalized syntax trees have in common reaches RATIO, a number in `(0, 1]`, 0.8 when the flag has no value. Covers JavaScript, TypeScript, Python, Java, Kotlin, Scala, C#, Go, Rust, C, C++, PHP, Ruby, Swift and Clojure, including the code blocks of Markdown files and the scripts of Vue, Svelte and Astro files. See [function similarity](#function-level-similarity-with---similarity) | off |
| `--min-nodes` | | The fewest nodes of a normalized syntax tree a function needs for `--similarity` to compare it | 20 |
| `--semantic` | | Find semantic clones (Type-4, experimental): functions that do the same thing written differently, in one language or across languages, compared by a code embedding model. See [Semantic clones](#semantic-clones-with---semantic-experimental) | off |
| `--semantic-download [MODEL]` | | Download a local embedding model into the jscpd cache directory, checked against its pinned SHA-256: `MODEL`, the one `--semantic-model` names, or CodeRankEmbed (548 MB). Alone it exits after the download; with `--semantic` it goes on to scan with that model | — |
| `--semantic-rebuild-cache` | | With `--semantic`, embed every function again and replace the cached vectors of the model in use | off |
| `--semantic-scope` | | Which semantic clones to report: `all`, `same` (within one language) or `cross` (across languages) | `all` |
| `--semantic-threshold` | | Lowest cosine similarity of a semantic clone across languages, in `(0, 1]` | the model's calibrated value: 0.4125 for CodeRankEmbed, 0.6 for a model jscpd has not calibrated |
| `--semantic-same-threshold` | | Lowest cosine similarity of a semantic clone within one language, in `(0, 1]` | the model's calibrated value: 0.6375 for CodeRankEmbed. With `--semantic-threshold` set, that value plus the model's gap between the two (0.225 for CodeRankEmbed, 0.15 for a model jscpd has not calibrated) |
| `--semantic-provider` | | Where embeddings come from: `local` (the model run inside jscpd) or `http` (an embeddings API) | `local`; `http` when a URL is given |
| `--semantic-model` | | Embedding model for `--semantic`: a name from `--semantic-models` (`CodeRankEmbed`), its Hugging Face id, or any name an API serves. See [Embedding models](#embedding-models) | `CodeRankEmbed` (local), `unclemusclez/jina-embeddings-v2-base-code` (http, Ollama's name for jina-embeddings-v2-base-code) |
| `--semantic-models` | | List the embedding models jscpd has calibrated thresholds for, with their licenses and where they run, and exit | — |
| `--semantic-url` | | OpenAI-compatible embeddings API, e.g. `http://localhost:11434/v1` for Ollama; selects the `http` provider. A key it needs is read from `JSCPD_SEMANTIC_API_KEY`, and is sent only to a URL given here or to a server on this machine | — |
| `--kind` | | Report only clones of these kinds, comma-separated: `exact`, `renamed`, `similar`, `gap`, `ast`, `semantic`. See [Filtering by kind](#filtering-by-kind-with---kind) | all |
| `--formats-exts` | | Custom format-to-extension mapping (e.g. `javascript:es,es6;dart:dt`) | — |
| `--formats-names` | | Custom format-to-filename mapping | — |
| `--cross-formats` | | Detect clones across formats: `;`-separated groups of `,`-separated formats (e.g. `javascript,typescript`). Preset `js-ts` = `javascript,jsx,typescript,tsx` | — |
| `--list` | | List all supported formats and exit | — |
| `--skip-local` | | Skip clones where both fragments are in the same directory | off |
| `--skip-isolated` | | Skip clones between different folders of the same isolation group: `,`-separated groups of `\|`-separated folders (e.g. `packages/a\|packages/b`). Useful in monorepos where teams own separate packages | — |
| `--report-name` | | Base name of the report files, without the extension: the `json`, `xml`, `csv`, `html`, `markdown`, `sarif` and `edn` reports (e.g. `megalinter-jscpd` writes `megalinter-jscpd.json`). A plain file name; a path, an extension or an empty name is an error. Config key `reportName` | `jscpd-report` |
| `--baseline` | | Clone baseline file (e.g. `.jscpd-baseline.json`): clones whose fingerprint is absent from it are reported as new. See [Baseline](#baseline) | — |
| `--update-baseline` | | Rewrite the baseline file from the current run, creating it if missing (requires `--baseline` or `--changed`) | off |
| `--fail-on-new-clones` | | Exit 1 when more than N new clones are found (`--fail-on-new-clones` alone means N=0; requires `--baseline`, `--baseline-from-ref` or `--changed`) | — |
| `--new-only` | | List only the new clones in the reports. The totals, `--threshold` and the exit code still count every clone (requires `--baseline`, `--baseline-from-ref` or `--changed`) | off |
| `--fail-on-empty` | | Exit 1 when the scan analyzes no files: the paths exist but nothing matched the `--format`, `--ignore` and `--pattern` filters, or every file was below `--min-tokens`. See [Exit codes](#exit-codes) | off |
| `--baseline-from-ref` | | Compare against an ephemeral baseline built from a git ref's tree (e.g. `origin/main`). Conflicts with `--baseline` | — |
| `--changed` | | Report only the clones of the files git lists as changed, compared with every file of the scan. The first run saves the clones of HEAD as the baseline. See [Changed files](#changed-files) | off |
| `--changed-only` | | Like `--changed`, with only the changed files scanned: they are compared with one another. See [Changed files](#changed-files) | off |
| `--har` | | Scan the responses of a recorded page load, a HAR file, instead of files on disk. See [Recorded pages](#recorded-pages) | — |
| `--sarif-error-tokens` | | Report SARIF results as `error` for clones with at least this many tokens (smaller clones stay `warning`). When overall duplication exceeds `--threshold`, all SARIF results become `error` regardless of size. | — (all `warning`) |
| `--mcp` | | Serve the [Model Context Protocol over stdio](ai-ready.md#stdio-transport-rust-v5): scan PATHs, then answer an assistant's tool calls (`check_duplication`, `get_file_clones`, `get_statistics`, `check_current_directory`, `compare_folders`). By default the tools report what `jscpd` reports with the same options, and a call can ask for any of the four types of clone (see [Clone types](ai-ready.md#clone-types)) | off |
| `--lsp` | | Serve the Language Server Protocol over stdio: an editor starts jscpd for its workspace and gets clones, similar functions, semantic clones, dead code and complexity as diagnostics in the files it edits. See [Editors](#editors-with---lsp) | off |
| `--lsp-analyses` | | The analyses `--lsp` runs, comma-separated: `clones`, `ast`, `semantic`, `dead-code`, `complexity`, or `all` | `clones` |
| `--summary` | | Print a codebase summary: top files and folders by tokens, lines, size, and a complexity estimate. See [Summary](#summary) | off |
| `--summary-top` | | Number of entries in each summary top list | 10 |
| `--summary-by` | | Summary sort metric: `tokens`, `lines`, `size`, `complexity` | `tokens` |
| `--compare` | | Compare two folders function by function: which functions of each have a counterpart in the other, for a port to another language or two implementations of one app. See [Comparing two codebases](#comparing-two-codebases-with---compare-experimental) | off |
| `--complexity` | | Print the summary tables ranked by complexity without running clone detection. See [Complexity only](#complexity-only) | off |
| `--dashboard` | | Print one screen with the health score, project size, duplication, complexity and dead code. See [Dashboard](#dashboard) | off |
| `--health` | | Print only the project health badge: one 0-100 score with a grade. See [Health score](#health-score) | off |
| `--health-input` | | JSON file with metrics from other tools (coverage, tests, security) to include in the health score | — |
| `--history [RANGE]` | | Duplication and health trend over git history: scan the commits of RANGE (e.g. `v5.0.0..HEAD`) with the same configuration and print charts and a table. Without RANGE, the config's `history` or the newest `--history-limit` commits (30) of the current branch. See [History](#history) | — |
| `--history-since` | | Select commits since DATE (e.g. `2026-01-01`); alone it walks `HEAD`, with `--history` it bounds the range | — |
| `--history-every` | | Keep every Nth commit of the series, counted from the newest | 1 |
| `--history-limit` | | Maximum number of commits in the series: a range is sampled evenly with both ends kept, a bare `--history` takes the newest | 30 |
| `--silent` | `-s` | Suppress console output | off |
| `--no-tips` | | Suppress tips and promotional messages. Tips are also skipped automatically when stdout is not a terminal (a pipe, a file, a CI log) or when `CI` or `JSCPD_NO_TIPS` is set; `NO_COLOR` only removes the colours | off |
| `--version` | `-V` | Print version | — |
| `--help` | `-h` | Print help | — |

### Reporters

15 built-in reporters:

| Reporter | Output |
|----------|--------|
| `console` | Clone list + statistics table (default) |
| `console-full` | Clone list with source snippets; with `--blame` shows side-by-side author comparison |
| `json` | `report/jscpd-report.json` |
| `xml` | `report/jscpd-report.xml` |
| `csv` | `report/jscpd-report.csv` |
| `html` | `report/jscpd-report.html` |
| `markdown` | `report/jscpd-report.md` |
| `badge` | `report/jscpd-badge.svg` + `report/jscpd-lines-badge.svg` |
| `sarif` | `report/jscpd-report.sarif` (GitHub Code Scanning). File paths start at the working directory when the scanned path is inside it (`jscpd ./src` writes `src/a.ts`), so code scanning finds them when jscpd runs at the repository root; add `--git-root` for a run in a subfolder |
| `codeclimate` (alias `gitlab`) | `report/gl-code-quality-report.json` — CodeClimate issue format, ready for GitLab `artifacts:reports:codequality`. File paths start where those of `sarif` do |
| `openmetrics` | `report/jscpd-metrics.txt` — OpenMetrics text format, ready for GitLab `artifacts:reports:metrics` |
| `ai` | Token-efficient output for LLM pipelines |
| `xcode` | Xcode-compatible warnings |
| `threshold` | Exit 1 if duplication percentage exceeds `--threshold` |
| `silent` | No console output |

The `xml` report is always well-formed XML 1.0: a `]]>` inside a snippet is split across two CDATA sections, and characters XML cannot represent at all (NUL, ANSI escapes, form feeds and other control bytes, U+FFFE/U+FFFF) are replaced with U+FFFD in snippets and file paths, so `xmllint` and XML parsers accept reports built from files that contain them. See [`fixtures/xml-report-demo`](../fixtures/xml-report-demo/README.md).

The `html` report is one page with its styles and scripts inside. "Show code" opens the two fragments of a clone side by side, or one above the other on a narrow screen, each under its file with its line numbers. A long line scrolls inside its pane, so the numbers stay next to their lines. Prism highlights the code in the browser when a clone is opened, and the page carries only the Prism languages of the code it shows. A fragment of a block in another file, such as a TypeScript fence in a Markdown file, highlights the lines of its blocks and leaves the text between two blocks plain. A fragment of Markdown prose, or of the markup of a Vue, Svelte or Astro file, shows that text in its language and each block in it in the block's language.

File reporters write into the `--output` directory (default `report/`) using the `jscpd-report.*` prefix (e.g. `jscpd-report.json`, `jscpd-report.sarif`), or the name `--report-name` gives, so several tools can write into one directory. The badge (`jscpd-badge.svg`, `jscpd-lines-badge.svg`), OpenMetrics (`jscpd-metrics.txt`) and CodeClimate (`gl-code-quality-report.json`) files keep their names, and so do the reports of `--dashboard`, `--health`, `--dead-code` and `--compare`, which warn when the flag is given.

### Summary

`--summary` appends a codebase summary to the run output — the statistics jscpd already collects while scanning, aggregated to answer "where should I refactor first":

```
Summary (by tokens; 321 files, 129 folders analyzed)
Top files:
  TOKENS  LINES   SIZE  CX  DUP%  PATH
    2052    363  11.4K  80   0.0  files.ts
    ...
Top folders:
  FILES  TOKENS  LINES   SIZE  CX  PATH
      8    5264    843  26.5K  15  src/core
      ...
```

- **Top files** lists the top `--summary-top` files ranked by the `--summary-by` metric. Every row carries all metrics, so re-ranking by another lens is a `--summary-by size` (or `lines`, `complexity`) away.
- **Top folders** aggregates files into their direct parent directory (each file counted exactly once; no cumulative ancestor totals).
- **CX** is a cyclomatic-complexity estimate computed from the token stream, without parsing: one path per function plus one per branch. For folders it is the per-file mean.
  - *Branches* are the decision-point tokens `if`, `elif`/`elsif`/`elseif`, `unless`, `for`, `foreach`, `while`, `until`, `case`, `cond`, `when`, `catch`, `rescue`, `except`, `and`, `or`, `andalso`, `orelse`, `&&`, `||`, `?` and `??`, matched case-insensitively so uppercase-keyword languages (SQL, PL/SQL, Fortran, COBOL, BASIC) count too. Some languages add their own: each Rust `match` arm (every `=>`, less one per `match`, since three arms are three paths), Swift's `guard`, Go's `select`. Where `?` also marks an optional — TypeScript, JavaScript, Swift, Kotlin, Groovy, C# — it counts only when it opens a ternary, not in `String?` or `x?.y`.
  - *Functions* are counted by their declaring keyword (`def`, `fn`, `func`, `function`, `fun`, and `=>` for JavaScript arrow functions) and, in C, C++, Java, Objective-C and C#, by the `head(args) {` shape told apart from an `if (…) {`. A language with neither keeps a baseline of one path per file.
  - *Not counted:* the body of a `"""` or `'''` string in the languages that have one (Python, Kotlin, Scala, Groovy, Swift, Java, Julia, Elixir, Dart), so a docstring saying "if the value is big" is not three branches; and a keyword-shaped word the file itself binds as a name — `case = 3`, `x.case`, `f(case, when)`.

  Languages that branch without such tokens (Smalltalk `ifTrue:` messages, Prolog clauses) still read low, so treat CX as a ranking signal first. See [`fixtures/summary-demo`](../fixtures/summary-demo/README.md) for one file per language whose complexity can be counted by hand.
- **DUP%** is the share of the file's lines covered by detected clone fragments (both fragments of a clone count toward their files; display is capped at 100%).

The summary is fully opt-in and computed after detection from data already in memory, so runs without `--summary` are unaffected. It integrates with:

- `console` / `console-full` — the block shown above
- `ai` — a compact, LLM-token-efficient variant (one line per file/folder)
- `json` — an additive `summary` key in `jscpd-report.json` (absent when the flag is off, so the schema is unchanged for existing consumers)

Config file equivalents: `"summary": true`, `"summaryTop": 10`, `"summaryBy": "tokens"`.

```bash
# Refactoring hotspots: biggest files by tokens plus duplication share
jscpd ./src --summary

# Agent-friendly: compact clone list + compact summary
jscpd ./src --summary --reporters ai --no-tips

# Focus on the most complex files, top 5 lists, machine-readable
jscpd ./src --summary --summary-by complexity --summary-top 5 --reporters json
```

### Complexity only

`--complexity` answers the complexity half of the summary without the clone run: files are walked and tokenized with the same filters, complexity is counted, and detection never starts (about 2.5 times faster than a clone run on a 565 MB `node_modules`). The tables are the ones above, ranked by complexity unless `--summary-by` or the `summaryBy` config key names another metric, and without the `DUP%` column. Reporters: `console`, `ai` (compact) and `json`, which writes `jscpd-complexity.json` with the same `summary` object as the clone report. It cannot be combined with `--dead-code` or `--dashboard`.

```bash
jscpd ./src --complexity --summary-top 20
jscpd ./src --complexity --reporters ai --no-tips
```

Prose, data and markup files (markdown, reStructuredText, AsciiDoc, text, logs, CSV, JSON, YAML, TOML, INI, properties, HTML/XML, CSS and the stylesheet and template languages built on markup) have complexity `0` in both `--complexity` and `--summary`: an "if" in a README or an HTML attribute is a word and `||` in a lock file is a version range. Component formats such as Vue, Svelte and Astro still count — their script blocks are code.

### Dashboard

`--dashboard` prints the whole picture of a project on one screen, under its [health badge](#health-score): its size with the largest formats and the largest code files (by lines; prose, data and markup files are left out), duplication with the clone count per kind and a breakdown by format, total and mean complexity with the most complex files, and, for JavaScript, TypeScript and Python, dead code by category with the largest findings. `--summary-top N` sets the rows per list (default 5). Detection options (`--min-tokens`, `--ignore-identifiers`, `--kind`, `--ignore`, …) apply as in a normal run, and the dead-code options (`--entry`, `--dead-code-categories`, `--min-confidence`, `--rust-diagnostics`) apply to its dead-code section. Reporters: `console` (the default), `json`, which writes every section of the screen to `jscpd-dashboard.json`, `badge`, which writes `jscpd-health-badge.svg`, and `markdown`/`html`, which write the same sections to `jscpd-dashboard.md`/`jscpd-dashboard.html`. With [`--history`](#history), the trend of duplication and health over a range of commits is the last section.

```
── Duplication ─────────────────────────────────────────────
  1.78% duplicated lines · 1 clone (1 exact)
  By format:
    DUP%  LINES  CLONES  FORMAT
    45.5      5       1  typescript
```

The format breakdown leaves out prose/data formats (markdown, JSON, YAML, …) and markup formats (HTML, CSS, templates, …): neither counts toward the health score's duplication share, so a row for them here would describe a number the score does not have.

The dashboard runs a clone scan and a dead-code scan side by side, so it takes about as long as the slower of the two on a small project and close to their sum on a very large one. `--workers N` is a budget for the whole run: the two scans get half of it each, and `--workers 1` runs them one after the other.

The exit gates of a clone run apply: `--threshold` compares the duplication percentage as usual, `--exit-code` is returned when clones were found, and `--fail-on-empty` fails a scan that analyzed nothing. The baseline family does not: `--baseline`, `--baseline-from-ref` and `--update-baseline` need a clone report the dashboard does not write, so they warn and are ignored, and `--fail-on-new-clones` is refused rather than passing silently. Bad dead-code options (`--dead-code-categories`, `--min-confidence`) are refused exactly as in `--dead-code`. See [`fixtures/dashboard-demo`](../fixtures/dashboard-demo/README.md) for a runnable example.

### Health score

`--health` prints one number for the state of a codebase, and `--dashboard` shows it on top:

```
Health  B   74/100  █████████████████▊░░░░░░  93 lines of code (XS)
  duplication   75  █████████░░░  5.4% in typescript (no text)
  dead code     72  ████████▋░░░  14.0%
  complexity    76  █████████▏░░  0.0% in complex files
```

How it is calculated:

1. **Three shares of the code lines.** *Duplication* is jscpd's duplication percentage over code files, and does not count a duplicated markup, stylesheet or template block (HTML, CSS, Handlebars, …): a repeating template or style rule is not the maintenance problem repeating programming logic is. Component/script languages such as Vue, Svelte, Astro and GraphQL still count in full — the exclusion follows the clone's own format, not the file it lives in, so a `.svelte` or `.vue` file's style or template block is left out of the duplication share even though the component itself counts. The console line names what it actually measured (`5.4% in typescript`) and, only when the project has files in that category, what it left out (`(no text)`, `(no markup/data)`, …) rather than a fixed disclaimer. *Dead code* is the share of lines nothing runs (JavaScript, TypeScript, Python). *Complexity* is the share of code lines that sit in complex files, those with a complexity of 50 or more — complexity hurts when it piles up, and a mean would hide that. Prose, data and markup files (markdown, JSON, YAML, HTML, CSS, templates, …) are not the project's code and are left out entirely, so a folder of copied JSON snapshots or HTML pages does not lower the score. Because every dimension is a share, a project is not penalized for being large.
2. **A sub-score per dimension** on a half-life curve, `100 · 2^(−share / halfLife)`: 100 at zero, 50 at one half-life, 25 at two, with no cliff and no dead zone. The half-lives — 8.5% duplication, 7.5% dead code, 50% in complex files — are calibrated on 42 open-source projects so that the median project scores 75 in each dimension.
3. **Size** enters once more: in a small project one finding is a large share, so each share is mixed with 2000 lines of "typical project" before it is scored. At 300 lines that prior dominates; at 50,000 it no longer matters. The report shows both the measured `value` and the `adjusted` one.
4. **One score**: the weighted geometric mean of the sub-scores, so a project that is 40% dead code is not rescued by its low duplication. Grades: `A` from 85, `B` from 70, `C` from 55, `D` from 40, then `E`.

A dimension that cannot be measured is left out and named (`dead code n/a`) rather than scored as perfect: dead code is skipped when JavaScript, TypeScript and Python are under 5% of the code, and weighs as much as the share of the code it could read otherwise. Two scores are comparable only when they are built from the same dimensions.

**Other tools.** `--health-input FILE` (config key `healthInput`) adds metrics from coverage, test or security tools. A metric is either a ready 0-100 `score`, or a `value` with the `halfLife` that turns it into one; `"direction": "higher"` scores the distance to `max` (default 100):

```json
{
  "metrics": [
    { "id": "coverage", "value": 81, "direction": "higher", "halfLife": 40 },
    { "id": "security", "score": 100, "weight": 2 }
  ]
}
```

The same object can live under `health` in `.jscpd.json`, together with the tuning of the built-in dimensions: `"health": { "duplication": { "halfLife": 5, "weight": 2 }, "deadCode": { "weight": 0 }, "complexFile": 80 }`. A weight of `0` leaves a dimension out. A metric that cannot be scored, or an unknown key, is an error.

Reporters: `console` (the badge), `ai` (one line: `health 74 B (duplication 75, dead-code 72, complexity 76; 93 code lines)`), `json` (`jscpd-health.json`: score, grade, size, and for each dimension its value, adjusted value, lines, half-life, weight and score), `badge` (`jscpd-health-badge.svg`), and `markdown`/`html` (`jscpd-health.md`/`jscpd-health.html`, the same score and dimension table). The exit gates of a clone run apply as they do to the dashboard. With [`--history`](#history), the score of every commit of a range follows the badge, as a chart and a table. See [`fixtures/dashboard-demo`](../fixtures/dashboard-demo/README.md#health) for a runnable example, and [`fixtures/health-markup-demo`](../fixtures/health-markup-demo/README.md) for the markup exclusion in a single-file-component project.

### History

`--history [range]` answers "is the code getting better or worse?" without a hosted dashboard. Every commit `git log --first-parent` yields for the range is checked out into a temporary detached worktree (the same machinery as `--baseline-from-ref`), scanned with the run's own configuration, and becomes one point of a series: its duplication totals and its [health score](#health-score), the one `--health` gives the same tree. The current run is the last point. The walk follows the first parents, the states the branch itself went through, so a merged branch counts as its merge commit rather than as its own commits in between. The commits are chosen before the working tree is scanned, so a range git cannot read fails at once.

A commit is scanned as the working tree is: `--ignore` and `--pattern` see its files at their place in the working tree, not in the temporary folder, and the `--skip-isolated` folders and the files a run leaves out, such as the baseline file of `--changed`, are the commit's own. The checkout runs none of the repository's hooks and leaves Git LFS files as pointers. Commits are scanned one after another, since each scan is already parallel across files, and the dead-code scan of a commit runs beside its clone scan: without `--workers`, the clone scan takes every core and the dead-code scan half as many threads, and `--workers N` is a budget the two share, as in `--dashboard`. On a terminal, a line on stderr says which commit is being scanned.

```bash
jscpd --history                                  # the current folder over the last 30 commits of the branch
jscpd src --history v5.0.0..HEAD                 # every commit in the range
jscpd src --history-since 2026-01-01             # every commit since a date, up to HEAD
jscpd src --history main --history-since 2026-06-01 --history-every 5 --history-limit 12
jscpd src --health --history-since 2026-01-01    # the health badge, then the series
```

The `console` and `console-full` reporters append a block with a bar chart of the duplication percentage and one of the health score (each y-axis spans the series' own min and max, so small drifts stay visible), the table, the change from the previous point (red when duplication rose or health fell, green the other way), the trends, and, when `--threshold` is set and the latest value sits below it, the headroom:

```
History (since 2026-01-01: 4 commits + working tree)
  duplicated lines, % of all lines: min 0.0%  max 64.5%  now 47.6%
    64.5% ┤       ██
          │       ██
          │    ▇▇ ██ ▇▇ ▇▇
    32.3% ┤    ██ ██ ██ ██
          │    ██ ██ ██ ██
          │    ██ ██ ██ ██
          │    ██ ██ ██ ██
     0.0% ┤ ▁▁ ██ ██ ██ ██
          └────────────────
            1  2  3  4  5

  health, 0-100: min 70  max 74  now 72 B
       74 ┤ ██
          │ ██
          │ ██
       72 ┤ ██
          │ ██ ██    ██ ██
          │ ██ ██    ██ ██
          │ ██ ██    ██ ██
       70 ┤ ██ ██ ▁▁ ██ ██
          └────────────────
            1  2  3  4  5

  #  COMMIT   DATE        FILES  LINES  CLONES  DUP LINES   DUP%  CHANGE  HEALTH  CHANGE  SUBJECT
  1  6a7a547  2026-08-01      1     11       0          0   0.0%            74 B          initial helpers
  2  37be780  2026-08-08      2     21       1         10  47.6%   +47.6    72 B      -2  copy total() into b.js
  3  dee3a52  2026-08-15      3     31       2         20  64.5%   +16.9    70 B      -2  and again into c.js
  4  1b85697  2026-08-22      2     21       1         10  47.6%   -16.9    72 B      +2  b.js imports total() instead
  5  working  2026-10-12      2     21       1         10  47.6%       =    72 B       =  (uncommitted changes)
Trend: +47.6 points since 6a7a547 (2026-08-01)
Health: -2 since 6a7a547 (2026-08-01), 74 B → 72 B: duplication 75 → 72, dead code 72 → 68, complexity 75 → 75
Threshold 50.0% has 2.4 points of headroom: the series never needed it, tighten it with --threshold 47.6
```

The `Health:` line gives the score of every dimension at both ends of the series, so it says what moved the score. A project of a few dozen lines barely moves: the [prior](#health-score) of 2000 typical lines outweighs it. The threshold line is the manual form of a ratchet: jscpd reports how far the threshold could be tightened and leaves the change to you.

Each point is scored as `--health` scores the tree, with the `health` tuning of the config (half-lives, weights, `complexFile`) and the dead-code options of the run (`--entry`, `--dead-code-categories`, `--min-confidence`, the `deadCode` section). The metrics of `--health-input` (coverage, tests, security) and the compiler's Rust diagnostics (`--rust-diagnostics`) describe the working tree alone, so no point is scored with them, the working tree's included, and with either of them the last point of the series can differ from the badge. A point is scored on the dimensions it can measure: a commit made before the project had enough JavaScript, TypeScript or Python is scored without dead code. Its score is marked `*`, with a note under the table, because a score built on other dimensions than the latest one does not compare with it. A commit where the scan paths did not exist has no score (`n/a`). Scoring health adds a dead-code scan to every commit, beside its clone scan: the last 30 commits of axios take about 5.4 s instead of 4.9 s. A `deadCode` weight of 0 leaves dead code out of the score, and out of the scans.

A clone run does not need the health options to be right: with a wrong `health` option the series goes without health scores, and with a wrong dead-code option without dead code, each with a warning instead of a refusal, and the file of `--health-input` is not read at all. `--max-lines` does not apply to dead code, as `--health` and `--dashboard` warn too.

`--health --history` prints the badge and then the series, and `--dashboard --history` adds the series as the last section of the dashboard. Their `json`, `markdown` and `html` reports carry it too: a `history` object in `jscpd-health.json` and `jscpd-dashboard.json`, a `History` section with the table in the Markdown, and bar charts of the health score and of the duplication percentage above the table in the HTML. In a clone run, the `json` reporter adds the `history` object (`range`, `sampledFrom` when the series samples its range, `threshold`, `points[]` with `commit`, `short`, `date`, `subject`, `sources`, `lines`, `tokens`, `clones`, `duplicatedLines`, `percentage` and `health`, which has the `score`, `grade`, `codeLines` and the `dimensions` the point was scored on, each with its `id`, measured `value` and `score`), and the `ai` reporter prints one compact line per point: commit, date, files/clones/dup%, the change of the duplication, then the word `health`, the score and its change (`37be780 2026-08-08 2/1/47.6 +47.6 health 72 -2`). Every chart and sparkline of the score moves in the whole points the table prints.

The series is built only when a reporter of the run shows it: in a clone run `console`, `console-full` and `ai`, unless `--silent` mutes them, and `json`; with `--health` and `--dashboard`, every reporter but `badge`. When none does, a `--history` on the command line is ignored with a warning, and a `history` from the config file quietly, so a badge-only CI job does not walk the range a config keeps for clone runs. `--dead-code`, `--compare`, `--complexity` and `--mcp` warn that they ignore `--history`.

Without a range, `--history` takes the `history` of the config file, or the newest commits of the current branch: the last `--history-limit` (30), one after another, or with `--history-every N` the last 30 points N commits apart. The header names the range that holds them, `HEAD~30..HEAD`. `--history=HEAD` samples the whole branch instead, and the header says how many commits the points were taken from: `HEAD: 30 of 412 commits`. A value after the flag is read as the range, so `jscpd --history src` is refused with a hint: write the paths first (`jscpd src --history`) or a range with an equals sign (`jscpd --history=v5.0.0..HEAD src`). A word that is both a path and a revision, such as a folder and a branch named `docs`, is walked as the revision, with a warning. `--history-every N` keeps every Nth commit counted back from the newest, `--history-limit N` (default 30) samples a longer range evenly while keeping both ends. Paths that did not exist at a commit count as zero. The commits must be there locally: in a shallow CI checkout fetch them first (`fetch-depth: 0`, or for a bare `--history` at least as many commits as the series takes); when the walk stops at the edge of a shallow clone, a warning names the commit it stops at. Config keys: `history`, `historySince`, `historyEvery`, `historyLimit`. See [`fixtures/history-demo`](../fixtures/history-demo/README.md) for a runnable example.

### Baseline

Gate CI on *new* duplication only, tolerating clones that already exist. A baseline file records a fingerprint per accepted clone; clones absent from it are reported as new.

The fingerprint is a hash of the code tokens of both copies. Whitespace, comments and code on the first and last lines outside the clone are not part of it, so moving the clone, renaming or re-indenting the file, editing a comment or changing a neighbour on the same line keeps the clone known. A code change inside either copy makes it new. Files written by jscpd 5.4.3 and older (`"version": 1`) hold a hash of the whole lines of both copies, the one the SARIF reporter emits as `partialFingerprints["jscpdCloneHash/v1"]`. jscpd still reads them by that hash and asks to run `--update-baseline` once; the rewritten file is `"version": 2`, which jscpd 5.4.3 and older can't read.

```bash
# Create or refresh the committed baseline
jscpd --baseline .jscpd-baseline.json --update-baseline .

# Fail when new clones appear (independent of --threshold)
jscpd --baseline .jscpd-baseline.json --fail-on-new-clones .

# Allow up to 3 new clones
jscpd --baseline .jscpd-baseline.json --fail-on-new-clones 3 .

# Stateless variant for PR gates: compare against a git ref instead of a file
jscpd --baseline-from-ref origin/main --fail-on-new-clones .

# Show only what the change added, e.g. for an agent
jscpd --baseline-from-ref origin/main --new-only --reporters ai .
```

`--baseline-from-ref` checks the base ref's tree out into a temporary detached worktree, scans it with the same configuration, and compares fingerprints in memory. It costs a second scan of the corpus; the committed file needs only one. In CI, fetch the ref first (`fetch-depth: 0` or `git fetch origin main`).

New-clone information flows through the reporters: `[NEW]` markers in `console`/`console-full`, `[new]` after the clone and `(N new)` in the total in `ai`, a `New clones` line in `markdown`, per-clone `isNew` plus `newClones` / `newDuplicatedLines` statistics in `json`, level `error` in `sarif`, severity `major` in `codeclimate`, and `jscpd_new_clones` / `jscpd_new_duplicated_lines` gauges in `openmetrics`. With `--new-only` the reports list the new clones alone, while the totals, `--threshold` and the exit code still count every clone.

Config file keys: `baseline`, `baselineFromRef`, `failOnNewClones`, `newOnly`. A relative `baseline` is resolved against the folder of the config file. For Super Linter, which reads `.github/linters/.jscpd.json`, see [Using jscpd with Super Linter](ci-and-hooks.md#using-jscpd-with-super-linter).

### Changed files

`--changed` reports the clones of the files you are working on. The changed files are the ones `git status` lists under the scan paths: staged, unstaged and untracked files, and a renamed file under its new name. Deleted files are left out. Every file is still scanned, and a clone is reported when one of its fragments is in a changed file, so a new file that copies a function from an old one is caught too.

```bash
# First run: saves the clones of HEAD to .jscpd-baseline.json
jscpd --changed .

# Next runs: the clones of the changed files, the ones HEAD did not have marked [NEW]
jscpd --changed --fail-on-new-clones .

# Only the changed files, compared with one another
jscpd --changed-only .
```

On the first run the baseline file does not exist yet. jscpd builds it from HEAD the way `--baseline-from-ref HEAD` does, saves it with the commit and the scan it was built from and prints `Baseline <file> saved from HEAD <commit>: N fingerprints`. Later runs read the file and don't scan HEAD again. After a commit HEAD names another commit, so the next run builds the file again and prints `Baseline <file> rebuilt for HEAD <commit> (was <commit>): N fingerprints`. Other scan paths or options that change what jscpd finds (`--min-tokens`, `--format`, `--ignore`, `--mode` and the like) build it again too, with `rebuilt for other paths or options`, and so does another jscpd version. If nothing under the scan paths has changed, the working tree is HEAD, and the run gives the baseline without a checkout from the clones between files git tracks. In a repository without commits every clone is new and no file is written.

The baseline file is `.jscpd-baseline.json` at the repository root, or the one `--baseline` names. jscpd neither scans it nor counts it as a changed file. Add it to `.gitignore` anyway, since it changes with every commit. It's the same file `--baseline` reads. A file without a commit in it, such as a committed CI baseline or one `--update-baseline` wrote, is used as it is and never rebuilt. `--update-baseline` rewrites the file from the working tree, which accepts the clones you have now; delete the file to go back to the baseline of HEAD. A broken file, say from a run stopped while writing it, is built again with a warning. With `--baseline-from-ref <ref>` the baseline comes from that ref and no file is written.

When a fingerprint occurs more often than the baseline allows, the clones of the changed files are the new ones. Of three copies where HEAD had two, the copy you added is reported `[NEW]`.

`--changed-only` scans the changed files alone, and they match only one another: a new file that copies an unchanged one is not reported. The `--format`, `--ignore`, `--pattern`, `.gitignore` and size filters apply as usual. The baseline of HEAD still takes every file, so the file is the same for both flags. That has one blind spot: when HEAD already has the same code in an unchanged file, a new copy of it between two changed files is not marked new. With nothing changed `--changed-only` scans no file, builds no baseline and doesn't fail `--fail-on-empty`. It does not go with `--update-baseline` or `--history`, which need every file.

With `--changed`, the statistics count the files of the whole scan and the clones of the changed files. With `--changed-only`, they count the changed files only. `--threshold`, `--exit-code` and `--fail-on-new-clones` look at the clones reported. The paths must be inside a git repository (a jj workspace counts when it is colocated with git, jscpd runs git there), and git runs without taking its index lock, so a commit at the same time doesn't fail. Both flags are command line only, like `--update-baseline`: a `.jscpd.json` shared with CI can't narrow a CI run to the changed files of a clean checkout. See [`fixtures/changed-demo`](../fixtures/changed-demo/README.md) for a runnable example.

### Recorded pages

`--har` finds duplicated code in what a page sends to the browser: the same helper compiled into two bundles, or one library loaded from two places. It reads a HAR file, which DevTools exports from the Network panel ("Export HAR (with content)") and Playwright writes with `recordHar`:

```bash
jscpd --har page.har

# The page's own bundles, as a gate in CI
jscpd --har page.har --ignore "**/cdn.example.com/**" --threshold 10 --reporters console,json
```

Every response with a text body is a file named by its URL, such as `example.com/js/app.js`. The query string is left out, since it often carries tokens; when two responses of one path differ, the second is `app-2.js`. The MIME type gives the format, and the URL when the MIME type names none (`text/plain`, `application/octet-stream`): by its file name or extension, `--formats-names` and `--formats-exts` included, as for a file. A mapping of an extension holds for its MIME type too: `--formats-exts typescript:js` scans every JavaScript response as TypeScript. Images, fonts and media are skipped, and a warning names the text types jscpd has no format for. Filters, reporters and `--baseline` work as they do on files, and `--ignore`, `--pattern` and `--format` apply to the repeated responses below too. The options that need a project (scan paths, `--changed`, `--blame`, `--history`, `--baseline-from-ref`, `--absolute` and the other modes) cannot be combined with `--har`, and their config keys and `boundaries` are ignored.

A minified bundle is one long line, so `--min-lines` is 0 and `--max-size` has no limit here, unless the command line or the config file sets them. For the same reason `--threshold` is compared with the percentage of duplicated tokens, not lines: one small clone makes all of a one-line bundle duplicated lines.

A body received more than once is listed after the clones, with the number of responses, its size and the bytes all of them took over the network, when the recording says. A response from the browser's cache takes none:

```
Repeated responses:
  4x example.com/js/lib.js, 120.5K each, 241.0K over the network
  2x example.com/app.css and 1 more URL, 8.0K each
```

The JSON report has all of them under `repeatedResponses`, each with `count`, `files`, `size` and `transferred` (`null` when unknown).

The recording needs its response bodies: jscpd exits 1 when it has none. Playwright embeds them with `content: 'embed'`; bodies it stores beside the HAR file (`content: 'attach'`) or in a `.zip` are not read. See [`fixtures/har-demo`](../fixtures/har-demo/README.md) for a runnable example.

### Blame Output

With `--blame --reporters console-full`, clones are displayed with a side-by-side author comparison:

```
176 │ Andrii Kucherenko │ <= │ 196 │ Josh Soref │ ## TODO
177 │ Andrii Kucherenko │ <= │ 197 │ Josh Soref │
180 │ Andrii Kucherenko │ == │ 200 │ Andrii Kucherenko │ ## License
```

`==` means both lines were written by the same author; `<=` means different authors (potential copy).

### Exit codes

| Code | When |
|------|------|
| 0 | The scan ran and no gate fired; clones may still have been found and reported |
| 1 | `--threshold` exceeded; `--fail-on-new-clones` exceeded; `--fail-on-empty` and no file was analyzed; a reporter failed to write its output; a scan path does not exist; `--format` names a format that is not supported; an invalid flag combination or an unreadable `--config` file |
| N | `--exit-code N` (default 1) when at least one clone was found |
| 2 | Command-line parse errors: an unknown flag or a missing value |

A scan that analyzes no files, because the paths exist but nothing matched the `--format`, `--ignore` and `--pattern` filters or every file was below `--min-tokens`, prints `Warning: jscpd analyzed no files` and still exits 0, so an intentionally empty tree does not break a pipeline. `--fail-on-empty` (config key `failOnEmpty`) turns that into an error for CI jobs where an empty result means a misconfigured scan. Reports are written before the check, so the empty report is still there to inspect. Unknown reporter names remain a warning. See [`fixtures/fail-on-empty-demo`](../fixtures/fail-on-empty-demo/README.md) for a runnable example.

### Examples

```bash
# Scan a directory
jscpd /path/to/source
# or
jscpd /path/to/source

# Tune sensitivity and pick reporters
jscpd /path/to/source --min-tokens 30 --min-lines 3 --reporters console,json,html

# Git blame with side-by-side author comparison
jscpd /path/to/source --blame --reporters console-full

# List supported formats
jscpd --list

# Use multiple reporters with custom output
jscpd ./src -r console,json,sarif -o ./reports

# Skip clones within the same directory
jscpd --skip-local /path/to/source

# Monorepo: don't compare team-owned packages with each other
jscpd . --skip-isolated "packages/team-a|packages/team-b"

# A pod without a CPU limit, or a large monorepo: fewer threads, one language at a time
jscpd . --workers 2 --format typescript,tsx
```

For large monorepos and memory-constrained containers, see [Large monorepos and memory limits](monorepos.md#large-monorepos-and-memory-limits).

### Config File

Options can also come from a `.jscpd.json` config file (camelCase keys; existing v4 config files work unchanged):

```json
{
  "path": ["./src"],
  "reporters": ["console", "json"],
  "minLines": 5,
  "minTokens": 50,
  "threshold": 0,
  "format": ["javascript", "typescript"],
  "ignore": ["**/node_modules/**"],
  "ignorePattern": ["generated by .*"],
  "ignoreIdentifiers": false,
  "ignoreLiterals": false,
  "ignoreAnnotations": false,
  "markdownProse": true,
  "skipInlineTests": false,
  "maxGapLines": 0,
  "gitignore": true,
  "mode": "mild"
}
```

Isolation groups use the nested-array form in the config file: `"skipIsolated": [["packages/a", "packages/b"]]`.

The `boundaries` key holds rules that keep the code of a module, a folder, a file or a method out of other places; see [Boundaries](#boundaries).

Config discovery order: `--config <path>` → `.jscpd.json` → `.config/jscpd.json` (the [dot-config convention](https://dot-config.github.io/), also accepts `.config/.jscpd.json`) → the `jscpd` key in `package.json`. A found config file that cannot be read or is not valid JSON is passed over with a warning for the next one in this order; when every config file found is broken, the run stops with exit code 1, as it does for a broken `--config` file. A `package.json` that is not valid JSON is only a warning, since it may hold no `jscpd` key.

### Markdown prose

A Markdown file is read as its prose, compared with other Markdown, and its blocks: each code fence and the YAML front matter is compared with the code of its own language. With `--no-prose` (or `"markdownProse": false` in `.jscpd.json`) only the blocks are read, so a gate on duplicated code does not count documentation:

```bash
jscpd --no-prose --threshold 5 .
```

A file without blocks is then not analyzed, and the lines and tokens of the prose are not counted. A fence of Markdown (` ```md `) is left out like the prose around it. jscpd reads a fence as a block only when it starts in the first column and is closed; any other, such as one indented in a list item, is part of the prose. `--min-lines` and `--max-lines` still count every line: those of the whole file, and for `--min-lines` those between the first and the last line of a clone that spans several fences.

The prose leaves the total line count too, so the percentage can go up when most of the duplication is in code. Check your `--threshold` after you turn `--no-prose` on. See [`fixtures/no-prose-demo`](../fixtures/no-prose-demo/README.md) for a runnable example.

### Tests inside Rust files

Rust keeps unit tests in the file they test, where no `--ignore` glob can reach them. With `--skip-inline-tests` (or `"skipInlineTests": true` in `.jscpd.json`) jscpd leaves them out and compares the rest of the file:

```bash
jscpd --skip-inline-tests --ignore "**/tests/**" .
```

Left out are items under a `#[cfg(...)]` that needs `test`, such as `#[cfg(test)] mod tests { ... }` or `#[cfg(all(test, unix))]`, functions under `#[test]`, `#[tokio::test]`, `#[rstest]` or `#[test_case(...)]`, and files that start with `#![cfg(test)]`. Code that is also built without tests stays, as under `#[cfg(any(test, feature = "testing"))]`. So does an attribute on something smaller than an item, such as a field or a match arm. A module in a file of its own (`#[cfg(test)] mod tests;`) is not followed: leave `tests.rs` out with `--ignore`.

The tests leave the total line count too, so check your `--threshold` after you turn the option on. See [`fixtures/inline-tests-demo`](../fixtures/inline-tests-demo/README.md) for a runnable example.

### Ignoring source regions

Use `--ignore-pattern` (or `ignorePattern` in `.jscpd.json`) when only part of a file should be excluded. Each regular expression is matched against the raw source text before tokenization, and tokens that overlap a match are omitted from clone detection. This matches the v4 behavior; v5 uses [Rust regex syntax](https://docs.rs/regex/latest/regex/#syntax), which does not support look-around or backreferences. A pattern that fails to compile is skipped with a warning. Files with Windows line endings (CRLF) are matched at the same positions as any other; see [`fixtures/crlf-demo`](../fixtures/crlf-demo/README.md).

The CLI flag splits its value on commas, so a regular expression that itself contains a comma (a `{1,3}` repetition, a character class such as `[,;]`) must be set in the config file instead.

For a one-off region, place `jscpd:ignore-start` and `jscpd:ignore-end` in comments that are valid for the source language:

```javascript
// jscpd:ignore-start
const generatedLookup = {
  alpha: 1,
  beta: 2,
};
// jscpd:ignore-end
```

All source between the markers is excluded during tokenization. This works in every detection mode.

License headers are a common use case in languages whose comments are tokenized: C#, Java, Go, Python and every other format handled by the generic tokenizer. JavaScript and TypeScript comments never produce tokens, so a header in those files is never part of a clone and needs no exception. Mark a header explicitly when only a few files need it:

```csharp
// jscpd:ignore-start
/*
 * Copyright 2026 Example Authors
 * Licensed under the Example License
 */
// jscpd:ignore-end
```

For the same block-comment header across many files, configure one anchored, dot-all regular expression instead:

```json
{
  "ignorePattern": ["(?s)\\A/\\*.*?\\*/"]
}
```

The JSON escaping above produces the Rust regular expression `(?s)\A/\*.*?\*/`, which matches the first block comment only when it starts at the beginning of the file. Adjust the expression to the comment style and exact license text used by the project.

`--mode weak` is a blunter alternative: it drops every comment from detection in every language, so duplicated comments elsewhere in the code are ignored too.

### Type-2 clones: renamed identifiers, literals and annotations

By default two blocks are a clone only when their tokens are identical. Three opt-in flags normalize token classes before hashing so that blocks which differ only in names or values match as well (Type-2 clones, the same idea as PMD CPD's `--ignore-identifiers` / `--ignore-literals` / `--ignore-annotations`):

| Flag | Config key | What is normalized |
|------|------------|--------------------|
| `--ignore-identifiers` | `ignoreIdentifiers` | Every identifier hashes as `$id`, and a name must stand for one name on the other side (see below). Keywords are kept, so `if` never matches `while`: the JavaScript/TypeScript tokenizer classifies keywords itself, so `from` is kept in `import a from 'b'` and renamed in `[from, to]`, other languages use a built-in list of common keywords |
| `--ignore-literals` | `ignoreLiterals` | String literals hash as `$str`, numeric literals and the hex colors of style sheets (`#fee3c909`) as `$num`; `true`, `null` and regex literals keep their value |
| `--ignore-annotations` | `ignoreAnnotations` | `@Name`, `@a.b.Name` and `@Name(...)` runs are dropped in Java, Kotlin, Scala, Groovy, Python, Dart, Swift, JavaScript and TypeScript. Formats where `@` prefixes a variable or directive (Ruby, Perl, Razor, T-SQL, CSS) are untouched |

Positions in reports still point at the original source. Each clone carries a `kind`: `exact` when the raw tokens of both fragments are identical, `renamed` when they match only after normalization. The console prints `Clone found (javascript, renamed)`, the `ai` reporter appends `(renamed)`, the JSON report adds `"kind": "renamed"` to each duplicate, SARIF reports renamed clones under the rule `jscpd/renamed-code` (exact ones stay `jscpd/duplicate-code`), and Code Climate uses the same two `check_name` values. A run without these flags reports only `exact` clones and its output is unchanged. When `--max-gap-lines` merges two renamed halves, the result is `similar`: a merged clone is no longer identical even after normalization, so `similar` takes precedence over `renamed`.

```bash
jscpd --ignore-identifiers src/                       # function a(x) {…} matches function b(y) {…}, not x = x + x against d = a + b
jscpd --ignore-identifiers=blind src/                 # …and x = x + x matches d = a + b, as jscpd 5.4 did
jscpd --ignore-identifiers --ignore-literals src/     # …and 10 matches 25, 'dev' matches 'prod'
jscpd --ignore-annotations src/main/java/             # @Override / @Deprecated no longer split a clone
```

`--ignore-identifiers` (config `true` or `"consistent"`) matches two fragments only when every name stands for one name on the other side and no two names for the same one (consistent renaming, as in NiCad; Baker's parameterized matching): `d = a + b * c` matches `s = p + q * r` but not `x = x + x * x`, whose data flows another way. A clone that keeps to one mapping only in parts is reported as those parts, each of at least `--min-tokens` tokens, and a part whose tokens are the same on both sides is `exact`; `--max-gap-lines` does not join the parts back. Names keep their case, except in languages that ignore it, such as SQL, PowerShell, Visual Basic, Pascal, Fortran and Ada, where `Customer` and `customer` are one name. `--ignore-identifiers=blind` (config `"blind"`) lets any name match any other, as PMD CPD does and jscpd did up to 5.4, and so does [`--similarity`](#function-level-similarity-with---similarity) then. On 24 open-source projects in 11 languages, almost half of the renamed clones blind matching reported had no one-to-one mapping between their names: lists of imports, a list of names against itself shifted by one, statements that only look alike. Without a value, `--ignore-identifiers` takes the config's matching when the config names one. Literals stay blind: `--ignore-literals` lets any value match any other.

In Markdown, both identifier matching modes keep words outside fenced code blocks unchanged. Identical prose can still match, and fenced code and front matter keep their own language’s identifier matching. Other normalization options still apply.

A field or a method reached through what holds it is a name of its own: a name after `.` or `?.`, in the languages where `.` reaches a member, or after `->` in C, C++, Objective-C, Perl and PHP, is another name than a local of the same text. A constructor that sets `this.url = url` still matches its copy that sets `this.url = link`, with the field `url` standing for the field and the parameter `url` for `link`. `.` reaches no member in PHP and Perl, where it joins strings, in Fortran, Haskell, Erlang or Lisp, or in prose and markup; nor do `..` and `...`, ranges, spreads, varargs and Dart's cascades. A field read without `this.` is not told from a local of its name, and in C++ a return type after `->` counts as a member. A clone that starts right after the dot does not show it, so there its first name counts as a local, and a copy whose first name is a member on one side only is reported whole.

Normalized runs report other clones than exact runs, most often more and longer ones, so their fingerprints differ from an exact run's. Keep a separate `--baseline` file per configuration, blind and consistent matching included: a clone that consistent matching cuts has other tokens, so a baseline of blind matching would report its parts as new. A baseline that jscpd 5.4 wrote with `--ignore-identifiers` is one of blind matching: keep `--ignore-identifiers=blind` with it, or update it. See [`fixtures/type2-demo`](../fixtures/type2-demo/README.md) for a runnable example of each flag.

### Type-3 clones: near-miss merging with `--max-gap-lines`

A copy with a line inserted, removed or changed in the middle shows up as two shorter exact clones with a gap between them, each of which must clear `--min-tokens` and `--min-lines` on its own. `--max-gap-lines N` (config key `maxGapLines`) merges clones of the same file pair whose fragments follow each other in *both* files with at most `N` unmatched lines in between, and reports the result as one clone of kind `similar`:

```bash
jscpd src/                       # a.js 1-4 ↔ b.js 1-4, a.js 4-9 ↔ b.js 5-10: two exact clones
jscpd --max-gap-lines 1 src/     # Clone found (javascript, similar (gap) ~0.85): a.js 1-9 ↔ b.js 1-10
```

A merged clone's `tokens` is the number of matched tokens and `similarity` is that number divided by the tokens of the longer merged span, so a single inserted line in a 60-token block gives roughly `0.9`. Chains of matches merge transitively, and the merge is applied after every other filter (`--min-lines`, `--skip-local`, `--skip-isolated`). Because merging only ever joins clones the exact run already reported, it cannot introduce a match that was not there; it removes fragmentation. It applies to every language.

Reporting: the console prints `Clone found (javascript, similar (gap) ~0.85)`, the `ai` reporter appends `[~0.85 gap]`, the JSON report adds `"kind": "similar"`, a `"similarity"` value and `"method": "gap"`, SARIF files merged clones under `jscpd/similar-code` with `similarity` and `similarity_method` properties, and Code Climate uses the same `check_name`. The method is shown because the two near-miss mechanisms score on different scales: `gap` is matched tokens over the merged span, `ast` (from `--similarity`, below) is structural overlap of whole functions. A merge is refused when its similarity would fall below `0.5`, that is when the gap holds more tokens than the halves match (one very long inserted line, say); the halves are then reported separately as before. Duplicated-line statistics count only the matched lines of a merged clone, so enabling the merge does not move `--threshold`. With the default `0` the merge pass is skipped entirely and output is identical to earlier releases. See [`fixtures/type3-demo`](../fixtures/type3-demo/README.md) for a runnable example.

### Filtering by kind with `--kind`

`--kind` (config key `kind`) keeps only the clones of the kinds it lists: `exact`, `renamed`, `similar`, one of the two mechanisms behind `similar`, `gap` (`--max-gap-lines`) and `ast` (`--similarity`), or `semantic` (`--semantic`). Statistics, `--threshold` and every reporter see the filtered list. The filter never switches a detector on: `--kind ast` without `--similarity` warns that no such clones can be found, and an unknown kind is an error, so a typo cannot turn a scan silently clean.

```bash
jscpd --ignore-identifiers --kind renamed src/          # only the renamed copies
jscpd --max-gap-lines 2 --similarity 0.8 --kind gap,ast src/   # only near-miss clones
```

See [`fixtures/type3-demo`](../fixtures/type3-demo/README.md#keeping-one-kind---kind) for a runnable example.

### Function-level similarity with `--similarity`

Edits spread through a function rather than concentrated in one gap still escape a token window. `--similarity` (config key `similarity`) compares whole functions instead. Each function's syntax tree is normalized first: the names of the functions and methods it calls stay, and so do its operators, while local names, parameter and field names and literals become markers, and comments, punctuation and parentheses around a single expression drop out. Every subtree of the normalized tree is a fingerprint, and two functions score the Jaccard index of their fingerprint sets: the fingerprints they share over all the fingerprints either one has. A copy with other names and other literals scores `1.0`, as long as each name stands for one name on the other side, as with [`--ignore-identifiers`](#type-2-clones-renamed-identifiers-literals-and-annotations): the fingerprint of a subtree also tells how the names in it repeat, so `x = x + x * x` does not share the fingerprints of `d = a + b * c`, and two functions that swap the roles of two names, a `min` and a `max`, lose the fingerprints of the subtrees that hold both. A field, a keyword argument, the key of an initializer and a type are names of their own, so `self.url = url`, `f(url=url)`, `{ id: user.id }` and `storage storage.Storage` still match `self.url = link`, `f(url=link)`, `{ id: account.key }` and `store storage.Storage`; the function's own name matches any name. A score counts distinct subtrees, so a pair whose names repeat in several ways can also score a little higher than when names match blindly. `--ignore-identifiers=blind` lets any name match any other here too, as jscpd 5.4 did; it also turns on `--ignore-identifiers` for token clones, which then report some of those pairs as `renamed`. One inserted statement in a function of about ten scores about `0.85`. A copy that calls other methods scores lower, `0.66` for two different calls in a function of eight lines. A ratio after the flag, a number in `(0, 1]`, sets the lowest score reported. Without one it is the config's `similarity`, else `0.8`. The ratio can follow the flag after a space or after `=`; a path after the bare flag stays a path.

```bash
jscpd --similarity src/          # 0.8: renames, other literals, a one-line edit
jscpd --similarity 0.7 src/      # looser: a couple of added or removed statements
jscpd --similarity=1 src/        # the same structure only
```

Up to 5.4.0 a ratio of `1` turned the search off. Now it asks for functions with the same structure, and jscpd prints a warning about the change: leave the option out to keep the search off.

The units it compares, per language:

| Language | Units |
|---|---|
| Python | Functions and methods. A function in a function is part of it; a method of a class declared in a function is a unit of its own. A stub, whose body is a docstring and `...` only, as an `@overload` signature or a `Protocol` member has, is none. |
| JavaScript, TypeScript | Functions, generators and methods outside every function, with the variable or field a function is assigned to there, and the functions passed as callbacks, assigned to `exports` or a prototype, or held by an object literal at the top of a module. Callbacks inside a function are part of it. A function that only wraps a module, an immediately invoked one or the factory of a UMD or AMD module, is no unit, and the functions in it are units. |
| Java | Methods with a body, not constructors and not the methods of classes declared in a method. |
| Kotlin, Scala, C#, PHP, Swift | Functions and methods with a body outside every function. Constructors are left out. |
| C, C++ | Function definitions outside every function, read with the C++ grammar, so a C function and its copy in a header or a `.cpp` file read alike. Lambdas are part of the function around them. |
| Ruby | Methods, `def self.` ones too, outside every method. |
| Go | Functions and methods with a body. |
| Rust | Functions with a body, not those in a function, in a `mod tests` or a module under `#[cfg(test)]`, or marked `#[test]` or `#[tokio::test]`. |
| Clojure | Every top-level form except `ns`, read with the `:clj` branch of reader conditionals and the `#+clj` forms of `.cljx` files. A form keeps its own lines inside a reader conditional and ends where its last part ends. |

The code blocks of Markdown files and the scripts of Vue, Svelte and Astro components count too, each parsed as its own language, and a pair there is reported at the lines of the host file, as in `guide.md:python [7:1 - 14:28]`. Units pair only within one language, JavaScript with TypeScript and C with C++. Test files are left out by the conventions of each language (`test_*.py`, `*_test.go`, `*.test.ts`, a `tests/` or `__tests__/` folder, a .NET test project such as `MyApp.Tests.Integration/` and the like, as listed under `--compare` below). The path is read below the scanned folder, so a project kept in a folder named `tests` is still compared. Python's `.pyi` stubs and Clojure's `.edn` data are not read. PHP code without a `<?php` tag, as in a Markdown block or a snippet, is read as PHP.

A unit must have at least `--min-nodes` nodes in its normalized tree (config key `minNodes`, 20 by default) and span at least `--min-lines` lines. `--min-tokens` does not apply to it. Code that the token passes skip is no part of a unit either: what lies between `jscpd:ignore-start` and `jscpd:ignore-end` or matches `--ignore-pattern` adds nothing to its tree, and a unit inside such code is not compared. See [`fixtures/ignore-demo/similarity`](../fixtures/ignore-demo/similarity).

The search is exact: it finds every pair whose score reaches the ratio. Each set of fingerprints is indexed by its rarest fingerprints, so most pairs are never compared, and functions with the same fingerprints are compared once. A group of look-alike functions is reported as the pairs that link it, each function with its closest match, as detection pairs every copy of a fragment with the first one: ten copies of one getter are nine clones, not forty-five. Functions that an exact, renamed or merged clone already connects are not linked again, and a function never pairs with one nested inside it. `--skip-local` and `--skip-isolated` drop function pairs as they drop token clones. Reporting is the same as for merged clones except for the method and the rule. The console prints `Clone found (python, similar (ast) ~0.85)` and the `ai` reporter `[~0.85 ast]`. JSON carries `"method": "ast"` and the size of each normalized tree as `"nodes"` in `firstFile` and `secondFile`. SARIF and Code Climate file these pairs under the rule `jscpd/similar-function`, with `similarity_method` and `nodes` in SARIF. `tokens` is the smaller function's token count, and the fragments span the whole functions. Values outside `(0, 1]` print a warning and turn the search off.

The `edn` reporter writes `jscpd-report.edn` (or the name `--report-name` gives). It lists every pair the search found under `:candidates`, the ones a token clone covers and the ones a group's links imply too, most similar first, and the clones of the other passes under `:clones`:

```edn
{:candidates [
 {:score 0.890909090909
  :language "python"
  :left {:file "src/billing/invoice.py", :start-line 3, :end-line 13}
  :right {:file "src/billing/receipt.py", :start-line 3, :end-line 14}
  :left-nodes 158
  :right-nodes 166}
]
 :clones [
 {:kind :exact
  :format "go"
  :left {:file "src/a.go", :start-line 1, :end-line 11}
  :right {:file "src/b.go", :start-line 1, :end-line 11}
  :tokens 55}
]}
```

`:score` is the Jaccard index with up to 12 decimals. A function in a code block of a Markdown file or a component is named by the host file. A run with no pairs writes `{:candidates []` and an empty `:clones []`. `jscpd --similarity -r console,edn -o .metrics` keeps the file at `.metrics/jscpd-report.edn` next to the console report.

The MCP server finds these pairs when a tool call asks for them, at 0.8 unless `--similarity` sets another ratio, and its `check_duplication` tool takes a `similarity` argument for the functions of a snippet (see [Clone types](ai-ready.md#clone-types)). The language server shows them with its `ast` analysis.

Releases up to 5.4.0 compared only JavaScript and TypeScript functions, by the sequence of their node types, and scored more loosely. A pair that scored `0.85` there can score lower now, so refresh a baseline or a `--threshold` that was set on the old results. See [`fixtures/similarity-demo`](../fixtures/similarity-demo/README.md) for a runnable example in every language.

#### Adding a language

Each language is a tree-sitter grammar and a few tables in `cpd-similarity` (`syntax.rs`): the nodes that are units, and what the grammar calls its names, literals, calls, member accesses and paths. The normalizer reads every grammar through those tables, so a new language needs no change to the scoring, the CLI, the MCP tool or the reporters. Clojure has a reader of its own (`clojure.rs`). Formats without a grammar are a silent no-op.

### Semantic clones with `--semantic` (experimental)

Some functions do the same thing but are written differently: renamed, restructured, or in another language, like a validation rule a Rust backend enforces and a Svelte frontend repeats, or two helpers two people wrote for the same job. They share no token run and no syntax tree for the passes above to match (Type-4 clones). `--semantic` (config key `semantic`) looks for them with a code embedding model. It embeds every function of a JavaScript, TypeScript, JSX, TSX, Vue, Svelte, Astro, Python, Rust, Go, Java, Kotlin, C#, C, C++, PHP, Ruby, Scala or Swift file that clears `--min-tokens` and `--min-lines`, as the function's code without comments, starting at the name the function is declared under (a method's key, the variable an arrow function is assigned to, or the test-case call a callback is passed to, as in `it('rounds cents', () => …)`). jscpd skips declarations without a body, which have no code to compare: TypeScript overload signatures and `declare function`, the functions of a `.d.ts` file, interface and abstract methods, a Swift protocol's `init`, a Go function written in assembly and a C++ `= default`. Two functions are reported as one `semantic` clone when

- they are in different files, neither calls the other by name, the clones the token passes found do not already cover both (90% of each function's lines), and `--skip-local` / `--skip-isolated` allow the pair. A function and the helper it calls are related, not duplicated, and a copy that is already reported does not take the place of a function's real match. A call counts only between languages that can call each other (one language, C with C++, Java with Kotlin and Scala), so `JSON.parse(` in TypeScript does not rule out a Python `parse`. Type arguments may stand between the name and the `(`, as in `fetchAll<Order>(url)` and Rust's `parse::<Config>(s)`. A name shorter than five characters, such as `get(` or `run(`, is too common to count. A JSX element of a component counts as a call of it, however short the name: `<EditUserForm ... />` calls `EditUserForm` and `<Row />` calls `Row`;
- each is the other's closest match among the functions of its language (the Rust functions, the Python ones, or the JavaScript-family ones), or close to it: within 0.05 with jina-embeddings-v2-base-code, and within as much more as the model's scores are spread wider (0.075 with CodeRankEmbed). A feature written three times makes three pairs, while a function that resembles many others (a request handler, a getter) pairs once per language at most;
- their cosine similarity reaches `--semantic-threshold` for a pair across languages, or `--semantic-same-threshold` for a pair within one language. Both default to the values calibrated for the model (see [Embedding models](#embedding-models)): 0.4125 and 0.6375 for the default model, CodeRankEmbed. Two functions in one language resemble each other more easily, whatever they do, and below the higher bar most such pairs are related code, such as two implementations of one interface, not duplicates. A pair that is not each other's very best match, such as a third copy of a feature, needs more, whatever the threshold: 0.8 with jina-embeddings-v2-base-code and 0.7125 with CodeRankEmbed; and
- the similarity stands out from each function's own background: at least 3 standard deviations above its mean similarity to the other function's language, not counting its 8 closest matches. Code in two languages scores lower than code in one, whatever it does, and a family of generated look-alikes scores high among itself. Measuring each pair against everything else its functions resemble lets the same rule work for a Rust/Svelte pair, a TypeScript/TypeScript pair and a folder of generated code.

`--semantic-scope same` keeps the pairs within one language (several implementations of one feature), `--semantic-scope cross` keeps the pairs across languages, and the default, `all`, reports both. Each kind has a threshold of its own: `--semantic-threshold` for pairs across languages and `--semantic-same-threshold` for pairs within one (`threshold` and `sameThreshold` in the config file). Given only `--semantic-threshold`, the bar within one language keeps the model's gap above it: 0.225 for CodeRankEmbed, 0.15 for a model jscpd has not calibrated.

```bash
jscpd --semantic-download                                   # once: the model, 548 MB
jscpd --semantic src/                                       # every Type-4 pair
jscpd --semantic --semantic-scope same src/                 # the same feature implemented twice in one language
jscpd --semantic --semantic-threshold 0.5 --semantic-same-threshold 0.7 src/   # a bar for each kind of pair
jscpd --semantic-models                                     # the models jscpd has thresholds for
jscpd --semantic --skip-local backend frontend             # only pairs across the two halves
jscpd --semantic --kind semantic -r ai .                    # only semantic clones, one line each
```

The default model is [CodeRankEmbed](https://huggingface.co/nomic-ai/CodeRankEmbed), a 137M code model from Nomic AI under the MIT license. jscpd compared nine open models on Rosetta Code, on pairs that reviewers had judged and on 14 open-source projects ([Embedding Models](https://jscpd.dev/benchmarks/embedding-models)). At the same precision CodeRankEmbed found more known clones than jina-embeddings-v2-base-code, the default before it, and reviewers judged more of its pairs to be duplicates: 93% against 83%. jscpd runs it on the CPU (with Apple's Accelerate framework on macOS) once `--semantic-download` has fetched it into the jscpd cache directory, pinned by revision and SHA-256. Its vectors match those of the reference implementation (sentence-transformers) to six decimals, and a scan makes no network call. `HF_ENDPOINT` points the download at a Hugging Face mirror. A scan with the model missing fails before it starts, with the download command in the message.

jscpd also runs [jina-embeddings-v2-base-code](https://huggingface.co/jinaai/jina-embeddings-v2-base-code) (Apache-2.0, 324 MB) with `--semantic-model jina-embeddings-v2-base-code`. It is faster: the demo below takes 6 seconds with it and 8 with CodeRankEmbed.

The `http` provider sends the functions to an OpenAI-compatible embeddings API instead: `--semantic-url http://localhost:11434/v1` for Ollama, LM Studio, `llama-server --embedding`, text-embeddings-inference or a hosted API. Ollama has no copy of CodeRankEmbed, so the default model of an API is jina-embeddings-v2-base-code under its Ollama name, `unclemusclez/jina-embeddings-v2-base-code`; it gives the same pairs as jscpd's own copy. A key the API needs is read from `JSCPD_SEMANTIC_API_KEY`, never from a flag or a config file. The config file takes `"semantic": true`, or an object with the settings above and what only some APIs need:

```json
{
  "semantic": {
    "enabled": true,
    "scope": "all",
    "provider": "http",
    "model": "jina-code-embeddings-0.5b",
    "dimensions": 256,
    "prefix": "",
    "params": { "task": "code2code.passage" },
    "cache": true
  }
}
```

#### Embedding models

Models score similarity on different scales: two functions that one model scores 0.9 another scores 0.5. So each model needs thresholds of its own, and `jscpd --semantic-models` lists the nine that jscpd has calibrated:

```
MODEL                         CROSS   SAME    LICENSE       RUNS
CodeRankEmbed (default)       0.4125  0.6375  MIT           in jscpd, 548 MB
jina-embeddings-v2-base-code  0.6     0.75    Apache-2.0    in jscpd, 324 MB
jina-code-embeddings-0.5b     0.5625  0.7125  CC-BY-NC-4.0  API
Qwen3-Embedding-0.6B          0.5875  0.7625  Apache-2.0    API (Ollama: qwen3-embedding:0.6b)
SFR-Embedding-Code-400M_R     0.7375  0.8375  CC-BY-NC-4.0  API
gte-modernbert-base           0.6875  0.85    Apache-2.0    API
codesage-small-v2             0.3125  0.5625  Apache-2.0    API
granite-embedding-english-r2  0.8625  0.925   Apache-2.0    API
bge-m3                        0.7     0.8375  MIT           API (Ollama: bge-m3)
```

`CROSS` is the default `--semantic-threshold` and `SAME` the default `--semantic-same-threshold` for the model. On Rosetta Code, where the pairs to find are known, these thresholds give each model the precision that jina-embeddings-v2-base-code has at 0.6 and 0.75. `--semantic-model` takes a model's name from the list or its Hugging Face id, in any letter case (`--semantic-model CodeRankEmbed`, `--semantic-model nomic-ai/CodeRankEmbed`), and knows the Ollama names in the list. A model of another owner under the same name, such as a fine-tuned copy, is not one of these models.

The rules have two more settings: how close to a function's best match another match may score and still count as one, and how similar a pair must be when it is not each other's best match. Both were tuned with jina-embeddings-v2-base-code only (0.05 and 0.8). For the other models jscpd scales them by the model's gap between its two thresholds, which shows how widely its scores spread: CodeRankEmbed, with a gap of 0.225 against 0.15, gets 0.075 and 0.7125. These two are derived, not calibrated. jscpd runs the first two models itself, once `jscpd --semantic-download <model>` has fetched them; the others need an embeddings API. jina-code-embeddings-0.5b and SFR-Embedding-Code-400M_R are licensed for non-commercial use only.

An API gets the model name as typed, so give the name the server knows:

```bash
ollama pull qwen3-embedding:0.6b
jscpd . --semantic --semantic-url http://localhost:11434/v1 --semantic-model qwen3-embedding:0.6b
```

The calibration put the prompt from the model card before every function where the card has one for code: `Candidate code snippet:` and a new line for jina-code-embeddings-0.5b, and an instruction to find code that implements the same functionality for Qwen3-Embedding-0.6B. jscpd puts the same text before every function it sends; the config key `prefix` replaces it.

For a model that is not in the list, jscpd uses 0.6 across languages and 0.75 within one, and warns that these are not calibrated. Check the scores of a few pairs you know, then set both thresholds.

A config file is shared and can arrive with the code being scanned, for example in a pull request, so it cannot send that code or your key anywhere on its own. A `url` in it that is not on this machine (`localhost`, `127.0.0.1`, `::1`) is used only when `--semantic` itself is on the command line, and it never receives the key. Pass a hosted API's URL on the command line instead. The key goes with it there, over https only:

```bash
JSCPD_SEMANTIC_API_KEY=jina_… jscpd . --semantic-url https://api.jina.ai/v1
```

`dimensions` and `params` matter only for an embeddings API (the `http` provider), and `prefix` for either provider:

- `dimensions` asks the API for shorter vectors. That works with models trained with [Matryoshka Representation Learning](https://arxiv.org/abs/2205.13147), which packs the most information into the first numbers of a vector, so that its beginning is a usable embedding on its own. [jina-code-embeddings-0.5b](https://huggingface.co/jinaai/jina-code-embeddings-0.5b), for one, is trained for 64, 128, 256, 512 and 896 numbers. Shorter vectors take less memory and less room in the cache. When a server ignores the setting and sends the full vector, as `llama-server` does, jscpd cuts it to `dimensions`.
- `params` go into every request as they are, for an API that needs more than the model name. The Jina API takes the task the vectors are for and puts the model's prompt for that task before every text: `"task": "code2code.passage"` adds the prompt jscpd was calibrated with.
- `prefix` is the text jscpd puts before every function. A model jscpd has calibrated gets the prompt of its calibration (see [Embedding models](#embedding-models)); set `prefix` for a model jscpd does not know that expects one, or to `""` when the API adds the prompt itself, as in the example above.

jscpd caches the vectors, keyed by provider, model, request parameters, prefix and function text, so a second run embeds only the functions whose code changed. A change to a comment embeds nothing. The cache lives in the user cache directory, or in `JSCPD_CACHE_DIR` when that is set:

| System | Directory |
|--------|-----------|
| macOS | `~/Library/Caches/jscpd` |
| Linux | `$XDG_CACHE_HOME/jscpd`, or `~/.cache/jscpd` when the variable is not set ([XDG base directories](https://specifications.freedesktop.org/basedir/latest/)) |
| Windows | `%LOCALAPPDATA%\jscpd\cache` |

Inside it, the `embeddings` folder has a folder for each set of scanned paths, and each of those has one file per model and request settings. So `jscpd .` and `jscpd src` keep separate files, and jscpd embeds a function they share once for each. A path inside another scanned path does not count, so `jscpd . src` uses the folder of `jscpd .`. The `models` folder next to `embeddings` holds the downloaded models, one folder for each model and revision.

The vectors of a function that changed or was deleted stay in the file for a while. When a run embeds something new and more than a quarter of the vectors in its file went unused, jscpd rewrites the file with only the vectors that run used. jscpd cleans the folder of each set of paths separately, so a run over a subfolder never drops the vectors of a run over the whole project. `--semantic-rebuild-cache` embeds every function again and replaces the file right away, and `"cache": false` in the config file turns the cache off. To remove the cache altogether, delete the `embeddings` folder, or the folder of one set of paths in it. Deleting `models` removes the models as well, and `--semantic-download` would have to fetch them again.

With an API, the code of every function goes to that API. When the code must not leave the machine, run the API on the machine itself, such as [Ollama](https://ollama.com) on `localhost`, or use the local provider.

If the server cannot be reached, the model is missing or the key is rejected, the run fails with exit code 1 and a hint: the `ollama pull …` command to run, or the variable the key belongs in. It never reports such a run as a clean scan.

Reporting follows the other kinds: the console prints `Clone found (rust, semantic ~0.78)`, the `ai` reporter `[~0.78 semantic]`, JSON `"kind": "semantic"` with the cosine as `"similarity"`, SARIF the rule `jscpd/semantic-code`, Code Climate the same `check_name`; `tokens` is the smaller function's token count. Semantic clones count in the statistics like any clone, so `--threshold` and `--exit-code` see them, `--kind` separates them, and a baseline records them. Only the detection run embeds: `--history`, `--dashboard`, `--health`, `--complexity` and `--mcp` ignore `--semantic`, and a history series leaves semantic clones out of the working-tree point too.

The pass is experimental. Its rules and defaults come from a demo and from open-source projects that pair a Rust or Python half with a Svelte or TypeScript one. Besides real ports and real repeats, expect related pairs that are not duplicates, such as a client function and the server endpoint it talks to, or a route and its test, and review a pair before merging code. See [`fixtures/semantic-demo`](../fixtures/semantic-demo/README.md) for a runnable example: a Rust backend and a SvelteKit frontend with eight rules written on both sides and two features written twice within one language.

### Comparing two codebases with `--compare` (experimental)

`--compare` answers two questions with one report. During a port, such as a library moving to another language or an iOS app moving to Android, which functions of the source already have a version in the target, and which are still to port? For two implementations of one app, such as the Android and the iOS one, what do both have, and what does only one of them have? It takes exactly two paths:

```bash
jscpd --compare python typescript                  # a port: the source first, the target second
jscpd --compare ios android                        # two implementations of one app
jscpd --compare python typescript -r console-full  # also list every pair with its similarity
```

```text
Code
 71% 5 of 7 functions in python have a counterpart in typescript
 80% 4 of 5 functions in typescript have a counterpart in python

python
  file         paired  similarity  counterpart
  billing.py   4 / 5   0.89        billing.ts
  shipping.py  1 / 2   0.91        shipping.ts

Paired under other names (1):
  python                        typescript              similarity
  billing.py:28 tax_for_region  billing.ts:27 salesTax  0.87 high

Only in python (2):
  billing.py (1)
    46  due_date                6 lines
  shipping.py (1)
    18  estimate_delivery_days  8 lines

Tests
 75% 3 of 4 tests in python have a counterpart in typescript
100% 3 of 3 tests in typescript have a counterpart in python

Only in python (1):
  test_billing.py (1)
    30  test_due_date_skips_the_weekend  7 lines
```

The report has a block for the code and one for the tests, and each shows both directions. A port reads the first line of a block as its progress and "Only in python", the source, as the work left. A parity check reads both lines and both "Only in" lists. Each file gets the number of its functions that have a counterpart, the mean similarity of their pairs, and the file on the other side that holds most of them.

jscpd measures tests and code apart and pairs a test only with a test, so a port's tests and its code each get a percentage of their own. It tells a test by the conventions of its language.

A file is a test file when its name or a folder on its path says so. The names are `*_test.go`, `test_*.py`, `*_test.py`, `*.test.ts`, `*.spec.js`, `*Tests.swift`, `*Tests.cs`, `*_spec.rb` and Rust's `tests.rs`. The folders are `tests/`, `__tests__/`, `spec/`, `src/test/`, `androidTest/`, and test targets such as `MyAppTests/`, `MyApp.Tests/` and `MyApp.Tests.Integration/`. Among the dotted parts of a project name only the plural counts, so `MSTest.TestAdapter/` and `Microsoft.NET.Test.Sdk/` stay code. Java, Kotlin and Scala keep their tests in `src/test/`, so jscpd finds them by the folder and ignores a singular `Test` or `Spec` at the end of a file name: `ABTest.java` and `OpenApiSpec.ts` are usually code. The folder given on the command line counts too, so `jscpd --compare node/test rust/tests` compares tests.

Inside a code file, jscpd counts a Rust function as a test when it sits in a `#[cfg(test)]` module or in a file that starts with `#![cfg(test)]`, or when it has a test attribute such as `#[test]`, `#[tokio::test]` or `#[rstest]`. A `#[cfg(not(test))]` module stays code. A JavaScript or TypeScript test case such as `it('rounds cents', () => …)` is a test wherever it lives. Playwright's `test.describe` and `test.step` are not test cases, and neither is a method that happens to be named `test`.

When neither side has a test that counts, the report has no headings and reads as the code alone. A test counts the way a function does, by `--min-tokens` and `--min-lines` (see below), so the template test of a new Android module adds no block of zeros. When only the tests count, the report is the tests block alone.

"Paired under other names" lists the pairs whose names differ even once case and underscores are ignored: renamed ports, constructors (`QrCode` and `__init__`), and platform names (`startWatch` and `watchPosition`). These are the pairs nobody finds by searching for a name, so the default console report shows them, and `console-full` lists every pair.

Every pair has its cosine similarity and a level on the scale of the model, since a cosine that is high for one model is low for another:

| Level | Similarity | Meaning |
|---|---|---|
| `high` | at least the group floor of the rules (0.7125 with CodeRankEmbed, 0.8 with jina-embeddings-v2-base-code), and at least the pair's threshold | almost always the same function |
| `medium` | from the middle of the pair's threshold and that bar up to the bar (0.5625 to 0.7125 with CodeRankEmbed across languages) | usually the same function, restructured |
| `low` | from the pair's threshold to the middle | read both: related code pairs here too, such as a function that counts UTF-8 bytes and one that converts a string to them |

A file whose pairs include `low` ones says how many, as in `0.62, 1 low`.

The "Only in" lists group the functions by file, each with its first line, name and length. In a terminal the report is in colour: levels are green for `high`, yellow for `medium` and red for `low`; the shares and the `paired` counts are green when every function has a counterpart, yellow when some do and red when none do; file paths are green and function names bold. `--no-colors` prints the same text without colours.

jscpd pairs the functions of the two paths with the model of `--semantic`, so `--semantic-download` has to fetch it first, and every `--semantic-*` option applies except `--semantic-scope`. The walk is the one of a clone run (`--ignore`, `--format`, `--pattern`, `.gitignore`), limited to the formats jscpd finds functions in unless `--format` names others, but no clone detection runs, and functions of one side are never compared with each other. Pairs are found in two steps:

- the rule of `--semantic` between the two sides: each function is the other's closest match (or close to it, above the group floor), the similarity reaches the threshold, and it stands out from the function's background, which is the other side. Functions under `--min-tokens` or `--min-lines` stay out of this step. That rule pairs a function with every lookalike close to its best match, such as the `incrementToken` of eight stem filters, so a pair stays only when it is the best match of at least one of its two functions. Partners within 0.005 of a function's best match count as a tie, and a tie goes to the function in a file of the same name (`TermQuery.java` and `TermQuery.cs`; a generic name such as `index` or `mod` must match its folder too), then to the file that shares the most pairs with the function's own, then to a partner no other function took. Every function this step pairs keeps its pair;
- names, for the functions left over: two functions pair when their names match once case and underscores are ignored (`encodeBinary`, `encode_binary`, `_encode_binary`) and their similarity reaches the `medium` level (see below; 0.5625 across languages with CodeRankEmbed). A name pair skips the closest-match and stand-out checks of the first step, so it needs more than that step's threshold, or namesakes such as `load` and `init` would pair whatever they do. This step takes functions of any size, since a port often makes a function shorter. A name pair stays within modules the first step has linked: a module is the folder right under the deepest folder all files of a side share, such as `notification` in `android/notification/...`, and a file that sits higher than the rest, such as a build script, does not move that folder up. Two modules are linked when one of them holds the most of the other's code pairs, so a single stray code pair links nothing. Two modules in which the first step paired nothing may pair by name with each other. Among the candidates, two files the first step has linked go first.

A side's totals count the functions of at least `--min-tokens` tokens and `--min-lines` lines, the first and the last line included. That is one line more than `--semantic` counts, so a function of exactly `--min-lines` lines counts here and not there. With `--compare` the default `--min-tokens` is 30 instead of 50, because a function worth porting is often shorter than a clone worth reporting. A smaller function only shows up as the partner of one that counts. Declarations without a body, such as TypeScript overload signatures and interface or abstract methods, take no part, as in `--semantic`. Anonymous functions, such as callbacks and closures, take no part either, with one exception. A JavaScript or TypeScript test case, `it('rounds cents', () => …)`, goes by its title. So do test cases written with `test`, `specify`, `fit`, `xit`, `xtest` and `bench`, also with `.only`, `.skip` or `.each(table)` after them, when the title is a plain string. Suites (`describe`) and hooks (`beforeEach`) stay anonymous. For tests, jscpd compares names without case, underscores, spaces, punctuation and a leading `test_` marker, so the title `rounds cents` meets a Rust test `rounds_cents` and a pytest function `test_rounds_cents`.

Reporters: `console` (the default), `console-full` (adds the list of every pair, those found by name marked `by name`), `json` (`jscpd-compare.json`, with a `code` and a `tests` section of the same shape; each has, for each side, its `path`, `functions`, `matched`, `percentage`, `files` with `similarity` and `lowPairs`, `unmatched` and `readyToPort`, then the `pairs`, each with its two functions, `similarity`, `level`, `renamed` and `matchedBy`), `markdown` (`jscpd-compare.md`, with the same tables) and `html` (`jscpd-compare.html`, a migration map; see below). Other reporters are ignored with a warning. The exit code is 0 unless the run fails.

A function is ready to port when it has no counterpart yet and everything it calls has one, so porting it waits for nothing. The JSON report lists these per side as `readyToPort`, each with the number of functions that call it, most called first. jscpd finds calls by name, the way `--semantic` does, short names included: a name followed by `(` in a function's code, with type arguments in between or not (`fetchAll<Order>(url)`), or a JSX element of a component, `<EditUserForm ... />`, calls the functions of the same side with that name, in a language that can call it. A function in the caller's own file wins, and a name that more than three functions carry is too common to follow. Nothing calls a test, and a test calls the helpers of the tests first: when a function of the tests declares the name, as `assertEquals` in a test base class does, the test's call goes to none of the code functions with that name. A JavaScript test case goes by its title, `it('rounds cents', …)`, and declares no name. Two unported functions that call each other wait for each other, so neither is ready.

`-r html` writes `jscpd-compare.html`, a page that works offline, with its styles, script and data in the one file. Two tabs at the top show the comparison as a map or as a table, and the filters under them apply to both: code, tests, or both; one mark per folder, file or function; and a search. The address keeps the tab, so a link that ends in `#table` opens the table. The map draws the two sides as dependency graphs facing each other across a channel, the source in orange on the left and the target in green on the right, with a dotted bridge for every pair. A mark is a folder, a file or a function; the page picks the level by size, and a control switches it. Past 1,500 marks the map asks for bigger marks or the table rather than drawing them. Code is a circle and tests are a square. With both shown, thin lines tie each test to the code it calls; the page opens with both when there are tests. A mark fills from the bottom as its functions find counterparts: it is empty when none has one and full when all have. Its place says the same: a ported mark lines the channel, facing its counterpart, and one with nothing ported keeps to the far edge. Thin gray lines are calls within a side. The color of a bridge is the mean similarity of its pairs, light blue at 0.40 and dark blue at 1.00, and a bridge is thicker for more pairs. The dark theme turns the blue scale around, so the closest pairs stay the easiest to see. A dark ring marks the source functions ready to port. Hovering a mark lights up what it calls and what it pairs with, and clicking it lists its functions with their counterparts, calls and callers. The table lists the same bridges as rows: the source mark on the left, the similarity of the bridge in the middle, the target mark on the right, and a status (ported, partly ported, ready to port, not ported, or only in the target). A mark with no bridge gets a row of its own. In the order of one side, the rows of a mark form a group, so its name shows once. A click on a column header sorts the table by it, and a click on a row opens the pairs behind it with what its source mark still lacks, or, for a function, its pairs, calls and callers. Below both views, the page lists the functions ready to port, charts the similarity of the pairs by level, and shows the progress of every folder on both sides, all for what the filters select.

A side with no functions is fine: at the start of a port the target is empty. jscpd then embeds nothing, and the console prints the other side's total and a note instead of a table of zeros:

```text
  0% 0 of 115 functions in node-fs-extra/ have a counterpart in rust-fs-extra/
rust-fs-extra/ has no functions yet
```

The JSON and Markdown reports still list every function of the other side as unmatched, so they can track the port from its first day.

Checked on two codebases. On the Java, Python, Rust and TypeScript versions of [nayuki/QR-Code-generator](https://github.com/nayuki/QR-Code-generator), which one author wrote in each language, Java against Python paired 30 of 41 Java functions with no wrong pair, and each of the 11 left over is missing from the Python version. One of them, `BitBuffer.getBit`, reads a bit of the buffer; the Python `_get_bit` reads a bit of an integer and matches Java's one-line `QrCode.getBit`, which is too short to count. On the ten Tauri plugins with both an Android (Kotlin) and an iOS (Swift) implementation in [tauri-apps/plugins-workspace](https://github.com/tauri-apps/plugins-workspace), it found 63 pairs, and 17 of them join functions named differently on the two platforms, such as `startWatch` and `watchPosition`. One pair joins two plugins: the permission-state functions of notification on Android and of barcode-scanner on iOS, at a similarity of 0.485, marked `low`. Of the 63 pairs, 38 are `high`, 16 `medium` and 9 `low`, and all 9 `low` ones join differently named functions.

Limits: only functions are compared, not types, constants or UI markup. Similarity does not see small differences in behavior, so two versions that drifted apart still pair. The more the target is restructured, the fewer of its functions pair by code. Related code may pair too, such as a function that counts UTF-8 bytes and one that converts a string to them. See [`fixtures/compare-demo`](../fixtures/compare-demo/README.md) for a runnable example: a Python billing module halfway through its port to TypeScript.

An AI assistant gets the same comparison from the MCP server's `compare_folders` tool, as JSON; see [Comparing two folders](ai-ready.md#comparing-two-folders).

### Boundaries

A boundary rule keeps the code of a module, a folder, a file or a method inside its boundary. The `boundaries` key of the config file lists the rules, and every clone run checks them. A copy of protected code in a place a rule keeps it out of is a violation, whether someone copied the code, edited a copy, or wrote the same logic again in another language: a fee that only the backend may calculate and the frontend calculates too, say. A violation fails the run with exit code 1. Import linters such as dependency-cruiser, eslint-plugin-boundaries or ArchUnit check who imports whom. A copied function imports nothing, so they don't see it.

```json
{
  "boundaries": [
    {
      "name": "money",
      "code": [
        "backend/billing",
        "backend/core/src/main/kotlin/Money.kt",
        "backend/loans/**/*Payment*.kt",
        "backend/loans/src/main/kotlin/Interest.kt#monthlyPayment",
        "backend/loans/src/main/kotlin/Interest.kt#(*Payments)"
      ],
      "notIn": ["web/**", "mobile/**"],
      "allow": ["web/e2e/**"],
      "thresholds": { "minTokens": 30, "similarity": 0.7, "semanticThreshold": 0.35 }
    },
    { "name": "auth", "code": ["packages/auth"], "disable": ["semantic"] }
  ]
}
```

| Key | Meaning |
|---|---|
| `name` | The rule's name in reports; two rules can't share one |
| `code` | What the rule protects. A path or a glob takes files: a module or a folder (`backend/billing` stands for everything in it), a file, or files by pattern. `path#name` takes one method of the files, and `path#(pattern)` every method whose name matches, with `*`, `?` and `{a,b}`. A plain function counts as a method |
| `notIn` | Where copies must not show up. Without it, every file outside `code` counts |
| `allow` | Where copies may show up after all, such as tests or generated API clients |
| `thresholds` | The bars of this rule, each in place of the project's: `minTokens`, `minLines`, `minNodes`, `similarity`, `semanticThreshold`, `semanticSameThreshold` |
| `disable` | The kinds of copy the rule doesn't look for, by the names of `--kind`: `exact`, `renamed`, `gap`, `ast`, `similar` for both `gap` and `ast`, and `semantic`. A rule that disables `semantic` needs no model |

Paths start in the folder of a config file given with `--config`, and in the working directory for a config jscpd finds there (`.jscpd.json`, `.config/jscpd.json`, `package.json`). An absolute path matches as it is. In a glob, `*` stays in one folder and `**` crosses folders. Square brackets match as written too, so `web/app/[orderId]` is the folder of a Next.js or SvelteKit route as well as a set of characters. The files of a rule's `code` are never a place its copies break it: two copies inside one module are duplication, not a leak. So a `notIn` of `backend/**` around a `code` of `backend/billing` keeps billing logic out of the other backend modules. A copy breaks a method rule when it holds the whole method or a line inside it: a token clone that starts on the method's last line, or ends on its first, copies the code around it. jscpd finds methods in the languages of `--semantic`: JavaScript, TypeScript and their components, Python, Rust, Go, Java, Kotlin, C#, C, C++, PHP, Ruby, Scala and Swift. In other formats `code` takes whole files.

A mistake in a rule stops the run with an error that names the rule: an unknown key, an empty `code` or `notIn`, a glob that doesn't compile, a `#` with no method after it, or a threshold out of range. A rule that is not checked must not look as if it passed. A rule that checks nothing in a run gets a warning, `--silent` or not: when it protects no code of the scan, because no file matches its `code` or no method has the name it gives; when it keeps copies out of no file, because no file matches its `notIn` or `allow` takes them all; and when it looks only for kinds the run can't find: `renamed` without `--ignore-identifiers`, `--ignore-literals` or `--ignore-annotations`, `gap` without `--max-gap-lines`, `semantic` without the model.

jscpd looks for copies with every method it has, minus the kinds the rule's `disable` names, with the rule's bars, after the scan of the clone report:

- token clones: `exact`, and `renamed` or merged across a gap when `--ignore-identifiers`, `--ignore-literals`, `--ignore-annotations` or `--max-gap-lines` ask for them. This finds copy-paste within one language;
- functions of the same structure, as `--similarity` compares them, at its ratio, or 0.8 when the run sets none. This finds a copy someone edited;
- functions that do the same job, paired the way `--compare` pairs two folders, with the protected functions on one side and the functions of the places the rule keeps them out of on the other. This finds the logic written again, often in another language.

The search runs whatever the clone report asks for: `--similarity` and `--semantic` need not be on, and `--kind`, `--skip-local` and `--skip-isolated` narrow the report but not the rules. Test files count, unlike in `--similarity`: a copy in a test is a copy, and `allow` takes the tests where copies are fine. jscpd reports a copy that two methods find once, by the surer method: exact, then renamed, then merged across a gap, then the same structure, then the same job. When a rule disables the surer method, the next one reports the copy: with `exact` off a copied function shows up as one of the same structure, and with `gap` off the parts of a merged clone show up as exact clones. Each rule searches on its own. Detection pairs every copy of a fragment with the first one it reads, so jscpd reads the rule's protected files first: a second copy outside a boundary pairs with the protected code, not with the first copy. The structure search compares only protected functions with the functions outside the boundary. The clone list, the statistics and `--threshold` stay as they are.

The functions are compared with the model of `--semantic`, with the settings of the `semantic` config section and the `--semantic-*` flags except `--semantic-scope`. jscpd embeds the functions of every rule in one call, and caches the vectors. When no rule disables `semantic` and the local model is not downloaded, or there is no cache folder to keep it in, jscpd prints a warning with what to do about it and checks the rules without the model: token clones and functions of the same structure still count, and the logic written again in another language goes unseen. Any other problem with the model, such as an embeddings API that can't be reached, stops the run, as it does for `--semantic`. A rule's `semanticThreshold` and `semanticSameThreshold` replace `--semantic-threshold` and `--semantic-same-threshold` for that rule. A rule can look for smaller and looser copies than the clone report does, since for a rule such as `money` a missed copy is worse than a false alarm.

The `console` and `console-full` reporters list each rule after the table, each copy above the code it copies:

```text
Boundaries:
money: 3 copies outside the boundary
  web/src/checkout/discount.ts:8-17 applyDiscount
    copy of backend/pricing/discount.ts:6-15 applyDiscount (exact, 10 lines)
  web/src/checkout/tax.ts:6-15 estimateTax
    looks like backend/pricing/tax.ts:5-13 salesTax (similar (ast) ~0.84)
  web/src/loan/payment.ts:4-14 monthlyPayment
    looks like backend/loans/Interest.kt:8-15 monthlyPayment (semantic ~0.82)
```

The run then prints `ERROR: jscpd found 3 copies of protected code outside their boundaries (money: 3)` on stderr and exits with code 1. The `ai` reporter prints one line per copy, the copy first: `money: web/src/loan/payment.ts:4-14 ~ backend/loans/Interest.kt:8-15 [~0.82 semantic]`. The JSON report gets a `boundaries` key with every rule, its `name` and its `violations`. A violation has `kind`, plus `method` and `similarity` where they apply, `lines`, `tokens`, and the `copy` and `protected` sides. Each side has the `name` of its file, `start`, `end`, `startLoc`, `endLoc`, and the `function` it lies in when the function has a name.

Limits: violations don't go through `--baseline`, `--changed` doesn't narrow them, and the reporters other than `console`, `console-full`, `ai` and `json`, the language server and the MCP server don't show them. Only a clone run checks the rules. `--mcp`, `--lsp`, `--compare`, `--dead-code`, `--complexity`, `--dashboard` and `--health` don't, and neither do the commits of `--history`. The semantic search finds only code that looks like the protected code: money math in a frontend with no twin in the backend is a job for a linter. See [`fixtures/boundaries-demo`](../fixtures/boundaries-demo/README.md) for a runnable example.

### Editors with `--lsp`

`jscpd --lsp` runs jscpd as a language server on stdio, for any editor that speaks the Language Server Protocol. The editor starts it for a workspace, and the files you edit get their findings as diagnostics, updated as you type. Each `.jscpd.json` in the workspace makes its folder a project of its own, and the server looks for clones within each project.

The server runs five analyses, and only clones are on by default. `--lsp-analyses` sets the defaults, and the `lsp` section of `.jscpd.json` or the editor's settings switch each analysis on or off for a project:

```json
{
  "lsp": {
    "ast": { "enabled": true },
    "deadCode": { "enabled": true },
    "complexity": { "enabled": true, "functionLimit": 15 }
  }
}
```

The code of each diagnostic is the id of its rule, such as `jscpd/duplicate-code` for a clone, `jscpd/similar-function` for a pair from the `ast` analysis, `unused-import` for an import nothing uses or `jscpd/complex-function` for a function over the limit. For clones and dead code, these are the ids the SARIF reporters write. [Editors](editors.md) has the setup for Neovim, Helix, Sublime Text, Emacs and JetBrains IDEs, every key of the `lsp` section, and the requests an editor client can send. See [`fixtures/lsp-demo`](../fixtures/lsp-demo/README.md) for a runnable example.

## How detection works

jscpd is a token-based detector, but the tokens come from each language's own syntax rather than from splitting text on whitespace. A scan goes through these stages:

1. **Format detection.** A conventional file name (`Makefile`, `Dockerfile`, `go.mod`, `CMakeLists.txt`) or else the file extension selects one of the 225 formats, and the format selects the tokenizer. [FORMATS.md](../FORMATS.md) lists every built-in extension and file name; `--formats-exts` and `--formats-names` add mappings and win over the built-in ones. See [`fixtures/file-names-demo`](../fixtures/file-names-demo/README.md) for a runnable example.
2. **Tokenization.** Every format has its comment style (`//` and `/* */`, `#`, `--`, Lua's `--[[ ]]`, `;`, Visual Basic's `'`, none for Markdown) and string-literal rules, so a comment marker inside a string, or a `/*` in Markdown prose, does not swallow the rest of the file. Each token is classified as identifier, literal, punctuation, comment or whitespace.
   - **JavaScript, TypeScript, JSX, TSX** are tokenized by the [oxc](https://oxc.rs) parser: template literals, regular expressions, JSX and decorators come out as the tokens the language defines, and a recoverable parse error does not change the stream. With `--cross-formats`, erasable TypeScript-only syntax (type annotations, interfaces, type aliases, generics, access modifiers) is removed via the syntax tree so the remaining tokens match the equivalent JavaScript; constructs with runtime meaning (`enum`, non-declare `namespace`, parameter properties) are kept.
   - **Vue, Svelte, Astro** files are split into `<template>`, `<script>` and `<style>` blocks, and each block is tokenized as the language its `lang` attribute names. **Markdown** fences are tokenized as the language of the fence. **Razor** views tokenize the C# of their `@` expressions and blocks as C# and the rest as HTML, in one `razor` stream in the order of the text. Clones are reported with the line range of the block, and a `<script lang="ts">` block matches `.ts` files. The console, `ai` and HTML reports name a block by its file and language, as in `guide.md:markup`; the reports that tools read (JSON, XML, xcode, SARIF, Code Climate, EDN) and the language server name the file itself, so an editor opens it, and JSON gives the block's language as the clone's `format`.
3. **What counts.** `--mode mild` (default) drops whitespace tokens, `--mode weak` also drops comments, `--mode strict` keeps every token. `jscpd:ignore-start` / `jscpd:ignore-end` comments exclude a region and `--ignore-pattern` regular expressions exclude whatever they match; skipped tokens leave the stream without shifting the positions reported for the rest.
4. **Normalization (opt-in).** `--ignore-identifiers` hashes every identifier as the same placeholder but leaves keywords alone (the oxc token kinds and syntax tree for JS/TS, a shared keyword table for other languages); `--ignore-literals` does the same for strings and numbers; `--ignore-annotations` drops `@Name` and `@Name(...)` sequences only in the languages where `@` means an annotation or decorator (Java, Kotlin, Scala, Groovy, Python, Dart, Swift, JavaScript, TypeScript), never in Ruby, Perl, T-SQL, Razor or CSS, where it means something else. Unless `--ignore-identifiers=blind` asks for any name to match any other, a window hashes a name together with the distance back to its previous occurrence in the window, so two windows match only when their names repeat alike; sliding the window changes that distance for one token at most, so the rolling hash stays one step per token, and a clone longer than a window is cut where a name would stand for two. A name after `.` (and `->` in C, C++ and PHP) is a member's, another name than a local's of the same text.
5. **Matching.** A rolling [Rabin-Karp](https://en.wikipedia.org/wiki/Rabin%E2%80%93Karp_algorithm) hash over the token stream finds every repeated window of at least `--min-tokens` tokens and `--min-lines` lines, within a format and across the formats that share a pool.
6. **Near-miss passes (opt-in).** `--max-gap-lines` merges clone pieces separated by a few edited lines into one `similar` clone; `--similarity` normalizes the syntax tree of every function, keeping the names of what it calls and its operators and dropping its own names and literals, and compares the subtrees of two trees, so two functions with the same structure match regardless of literal values or scattered edits, and of local names as long as each stands for one name on the other side (a subtree's fingerprint tells how its names repeat, Baker's parameterized matching with the subtree as its window).
7. **Semantic pass (opt-in, experimental).** `--semantic` embeds whole functions with a code model, run inside jscpd or behind an embeddings API, and pairs the functions that are each other's closest match, within one language and across languages.

Token matching cannot find two functions that compute the same result with different code (Type-4 clones). The experimental `--semantic` pass looks for them with embeddings, which give a similarity score rather than a proof: see [Semantic clones](#semantic-clones-with---semantic-experimental), and [Types of Code Clones](https://jscpd.dev/guides/clone-types) for where the lines between the clone types sit.

## Dead code detection (`--dead-code`)

jscpd answers two questions about a codebase. `jscpd .` asks what is written
twice; `jscpd --dead-code .` asks what is never run. The second is a separate
engine — **basta** — that ships inside the same binary and also stands alone
as a `basta` command.

```bash
# Anything nothing runs, in the current project
jscpd --dead-code .

# `--basta` is the same flag
jscpd --basta src

# Or the standalone binary, with no duplication half
basta src
```

It supports **JavaScript, TypeScript, JSX, TSX, Vue, Svelte, Astro and Python** — ESM and
CommonJS alike: `require('./x')`, `const { a } = require('./x')`,
`module.exports = { a, b }`, `exports.a = …` and a literal `import('./x')`
are all edges in the graph, not just `import` and `export`. A run walks with
the same filters as a duplication run — `--ignore`, `--format`, `.gitignore`
handling, `--max-size`, `--follow-symlinks` — and reports through the same
reporter names, so `-r sarif -o report` means the same thing in both modes.

When you scan a subfolder, basta also reads the manifests and configs
(`package.json`, `vite.config.ts`, `.storybook/*`) in its parent directories
up to the repository root, or up to the working directory outside a
repository. What they import or name by path counts as used, also through a helper file
outside the scan. These files are not reported or counted. Other code outside
the scan is not read, so a file used only from there is still reported.

### What it reports

| Category         | What it means                                                     |
| ---------------- | ----------------------------------------------------------------- |
| `unused-file`    | No entry point reaches the file through the import graph           |
| `unused-export`  | An exported name no reachable module imports                       |
| `unused-symbol`  | A module-private declaration nothing reaches                       |
| `unused-import`  | An import binding with no references                               |
| `unused-member`  | A class or enum member whose name is never read (opt-in)           |

Pick a subset with `--dead-code-categories`, or ask for everything:

```bash
jscpd --dead-code src --dead-code-categories unused-export,unused-import
jscpd --dead-code src --dead-code-categories all
```

`unused-member` is off by default: without type information, `x.render()`
could be a call to any `render` in the project, so the rule is the least
certain of the five.

A member the language calls for you is never reported: a constructor,
Python's `__init__` and `__repr__`, JavaScript's `toString` and `then`. A
class nothing uses is reported as the class. A member that is only named like
a hook a library calls, such as `dispose` or `__tablename__`, may be called
from outside the code, so it is reported under the default confidence floor,
with that reason.

### How it decides

Everything rests on the entry points, because every finding is the answer to
*nothing reaches this*. They come from five places, in decreasing order of
authority:

1. **Manifests.** `package.json`'s `main`, `module`, `bin`, `exports`,
   `files` and `scripts`; `pyproject.toml`'s `[project.scripts]` and
   entry-point tables. A manifest that names a built file (`./dist/index.js`)
   is mapped back to the source it was built from, since that is what the
   repository holds. A source file listed under `files` ships to every
   consumer, so it is a public surface whether or not the package's own entry
   imports it.
2. **Frameworks.** A router that turns `pages/` into URLs, a runtime that
   loads `plugins/` whole, a WXT extension's `entrypoints/`. Which framework
   is at work is detected per directory — so per package, in a monorepo — from
   its config file by name (`next.config.mjs`, `wxt.config.ts`), from the
   dependencies of `package.json`, or from its section there (`"jest": {…}`);
   every framework that matches is in force at once, each rooting its own
   files; what one starts comes from a table of some fifty frameworks
   (Django, Alembic and Scrapy among them — the table is not about JavaScript),
   [`frameworks.yaml`](../rust/crates/basta/frameworks.yaml), and the config
   is read for the literals that move directories (`srcDir`,
   `entrypointsDir`, `appDirectory`, `imports: false`). A definition also
   lists the names its framework reads out of the code — `getServerSideProps`
   in a Next page, `loader` in a Remix route, `ngOnInit` on an Angular class —
   and a declaration under one of them is used: never reported, and what it
   calls stays reachable. The console report
   names what was detected (`Frameworks: next (apps/web), vitest`). The
   table is extended from a `basta.frameworks.{yaml,yml,json}` in the working
   directory, or from the [dead-code section](#in-the-config-file) of
   `.jscpd.json` (`frameworks`, `frameworksConfig`, `framework`,
   `noFrameworks`); the standalone `basta` binary has the flags as well
   (`--frameworks-config <file>`, `--framework <name>`, `--no-frameworks`,
   `--list-frameworks`). See
   [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#frameworks)
   for a runnable example.
3. **Conventions.** `src/index.ts`, `__main__.py`, `manage.py`, `pages/` and
   `app/` routes wherever they sit, `*.config.ts`, a `.d.ts` ambient
   declaration, a file with a shebang, a Python `if __name__ == "__main__"`
   guard, and a package's `__init__.py`.
4. **Scripts.** A shell script, a CI workflow, a Makefile or a Dockerfile in
   the tree that names a source file by path runs it, copies it or ships it.
   Those files are not JavaScript or Python, so nothing imports *from* them —
   but `publish.sh` requiring `./platform-map.js` is as real a use as any
   `import`, and the file it names is an entry point.
5. **You.** `--entry <glob>`, repeatable, which adds entry points and never
   removes one.

Import paths are then read the way the project's own build reads them, since
that is where a real project keeps half its graph:

- **Aliases** from `tsconfig.json`/`jsconfig.json` `paths`, from
  `vite.config.*` `resolve.alias`, and from `svelte.config.*` `kit.alias`.
  SvelteKit's `$lib` needs no config: the `.svelte-kit/tsconfig.json` that
  declares it is generated at build time and never committed. WXT's `@`/`~`
  (its `srcDir`) and `@@`/`~~` (the project root) are the same story —
  declared only in the generated `.wxt/tsconfig.json`, so they come from the
  convention the moment a `wxt.config.*` is present.
- **Globs.** ``import(`./pages/${name}.vue`)`` and
  `import.meta.glob('./locales/*.js')` reach every file their pattern matches,
  as a bundler expands them: `pages/*.vue` includes `pages/home.vue` but not
  `pages/archive/old.vue`.
- **Workspace packages.** In a monorepo, `@acme/ui/date` resolves through
  that package's own `package.json` — `exports` subpath by subpath, preferring
  source conditions over `./dist` — wherever in the workspace it is imported
  from.
- **Markup.** A `.vue`, `.svelte` or `.astro` file is read whole: `<Foo />`,
  `{{ … }}`, directive and `{…}` attribute expressions and
  `{#await import('./x.svelte')}` are uses too, and an Astro client `<script>`
  is read as the module Astro bundles it into.
- **Doc comments.** A `{@link Cart}`, `{@linkcode Cart.total}` or
  `{@linkplain Cart | the cart}` in a JSDoc or TSDoc comment reads the import
  `Cart`, as TypeScript counts it, so an `import type { Cart }` that only the
  docs link to is not an unused import. In a JavaScript file, where JSDoc is
  the type syntax, so does the type of `@param {Cart}`, `@returns`, `@type`,
  `@typedef`, `@template` and the like, but not of `@throws` or `@yields`,
  which TypeScript does not count either. The docs only keep imports: a
  function that only a link names still never runs and is reported. A URL in
  a link names nothing.

From there it is two breadth-first walks: over import edges to decide which
files run, and over reference edges to decide which declarations run. Because
it is a traversal and not a reference count, dead code cascades — a helper
whose only caller is dead is reported too.

Test files are always entry points, so a test file is never "unused". Dead
code *inside* one is off by default; `--include-tests` turns it on. An export
only the test suite imports is reported separately, and says so.

### Confidence

Static analysis of JavaScript and Python cannot be certain, so basta does not
pretend. Every finding carries a score from 0 to 100 and, below 100, the
reasons it might be wrong:

```
Unused exports (1)
 - function src/registry.ts:12:17 registerPlugin  medium 60%  14 lines
   ↳ carries an unrecognised decorator; the name appears in a string literal
```

The score starts from a base set by how much inference the rule needs — an
unreferenced import binding is a fact, an unused class member is a guess —
and loses points for each piece of contrary evidence: a file that calls
`eval` or `getattr`, a decorator the analyzer does not recognise, a wildcard
re-export, a name that appears in a string, a member named like a hook a
library calls, a file in the scan that did not parse. A file whose own path ends a string literal somewhere, extension left
off — `resolve(distDir, 'runtime/handlers/island')`, the way a framework names
a file it loads by itself — loses 40 points, which takes it under the default
floor: the string is no import and creates no edge, but it is reason enough
not to call the file dead without looking.

`--min-confidence` sets the floor; the default is 60.

```bash
# Only what basta is sure of
jscpd --dead-code src --min-confidence 90

# Everything, including the guesses, with their reasons
jscpd --dead-code src --min-confidence 0
```

Raising the floor is the first thing to try on a codebase that does something
unusual, and `--entry` is the second.

A file that fails to parse lowers the confidence of every finding in the run,
because its references are unknown. The console trailer names such files (up
to ten; the JSON report carries the full list under
`statistics.unparsedFiles`), so a broken test fixture can be told apart from
a real gap in the parser.

### In the config file

A project that keeps a `.jscpd.json` says its dead-code settings there once,
in a section of their own. The section goes by `deadCode`, `dead-code` or
`basta` — one key, three spellings — and every key in it is optional:

```json
{
  "threshold": 10,
  "deadCode": {
    "minConfidence": 80,
    "categories": ["unused-file", "unused-export", "unused-symbol", "unused-import"],
    "minLines": 0,
    "entry": ["tools/*.js"],
    "ignore": ["**/generated/**"],
    "includeTests": false,
    "includeEntryExports": false,
    "threshold": 5,
    "framework": ["next"],
    "noFrameworks": false,
    "frameworksConfig": "tools/frameworks.yaml",
    "frameworks": [
      {
        "name": "job-runner",
        "detect": { "packageJsonKeys": ["jobRunner"] },
        "entry": ["jobs/**/*.job.js"],
        "globals": [{ "names": ["schedule"], "files": ["jobs/**/*.job.js"] }]
      }
    ]
  }
}
```

| Key | Same as |
| --- | --- |
| `enabled` | `--dead-code`: run this mode when `jscpd` is started with no mode flag |
| `categories` | `--dead-code-categories` |
| `minConfidence` | `--min-confidence` |
| `minLines` | the smallest declaration worth reporting. The top-level `minLines` is about clones and is never carried into a dead-code run; this one is |
| `entry` | `--entry` |
| `ignore` | globs skipped in a dead-code run only, on top of the top-level `ignore` |
| `includeTests`, `includeEntryExports` | the flags of the same name |
| `threshold` | a dead-code budget of its own. The top-level `threshold` is a share of duplicated lines; without this key a dead-code run falls back to it |
| `frameworks` | framework definitions inline, in the shape of [`frameworks.yaml`](../rust/crates/basta/frameworks.yaml); they add to the built-in ones or replace them by name |
| `frameworksConfig` | a file of such definitions, instead of `basta.frameworks.{yaml,yml,json}` in the working directory |
| `framework` | frameworks to take as present at the scan roots |
| `noFrameworks` | turn framework detection off |
| `rustDiagnostics` | `--rust-diagnostics`: a file of `cargo check --message-format=json` output, read for Rust dead code (see below). A relative path is resolved the way `baseline` is |

The section does not switch the mode on unless it says `"enabled": true`, so
clone settings and dead-code settings live side by side and the command line
picks the run. `"deadCode": true` is still the short form of that switch. A
flag beats the section, and the section beats the flat top-level keys
(`minConfidence`, `entry`, `deadCodeCategories`, `includeTests`,
`includeEntryExports`) that predate it and keep working. A misspelled key
inside the section is reported by name and the section is left out, like any
other invalid value; a framework that cannot be loaded, or a `framework` name
nobody defined, stops the run.

The standalone `basta` binary reads the same section from the same file —
`--config <file>`, or the `.jscpd.json`, `.config/jscpd.json` or
`package.json` (`jscpd` key) of the working directory — so the two tools
started in one directory agree. `--dashboard` applies it to its dead-code
part. See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#in-the-config-file)
for a runnable example.

### Rust

jscpd does not parse Rust. The compiler already finds unused code and prints
it on every build, with real name resolution, trait dispatch and macro
expansion behind it, so the dead-code run reads the compiler's output instead
of guessing. You run cargo and hand over its JSON output. jscpd never runs
cargo itself, because that would execute the project's build scripts.

Name the file in the dead-code section:

```json
{ "deadCode": { "rustDiagnostics": "target/check.json" } }
```

```bash
cargo check --all-targets --message-format=json > target/check.json
jscpd --dead-code .
```

Or give the file on the command line. `--rust-diagnostics <file>` works
with `--dead-code`, `--dashboard` and `--health`, and `-` reads a pipe, so
the health badge for a Rust project is one line:

```bash
cargo check --all-targets --message-format=json | jscpd . --health --rust-diagnostics - --reporters badge
cargo check --all-targets --message-format=json | jscpd . --dashboard --rust-diagnostics -
```

The standalone `basta` binary takes the same flag:

```bash
cargo check --all-targets --message-format=json | basta . --rust-diagnostics -
```

The findings go through the same categories, reporters and `--min-confidence`
as every other language, at 100% confidence. `dead_code` on a function,
struct, enum, constant or trait is an unused symbol. On a method, field or
variant it is an unused member. `unused_imports` is an unused import. The
compiler's span covers only the name, so jscpd reads each item's real size
from the source, and it counts the Rust files and lines into the report's
totals.

Test code is handled the same way as in every other language. The compiler
says which target a diagnostic came from, and `cargo check --all-targets`
checks the test harness too. A finding from a test target is reported only
with `--include-tests`, at 85% rather than 100%, because a test helper is
often kept for the next test.

jscpd reports only what the compiler reports. A `pub` item of a library is
never reported, because a crate outside the workspace may use it. Code that
only exists under a feature or a target the check did not build is reported
as dead, because for that build it is, so check with the features and targets
you ship. `#[allow(dead_code)]` hides an item from cargo and so from jscpd.
`RUSTFLAGS="--force-warn dead_code"` shows it anyway. Diagnostics for crates
outside the scanned paths are left out. See
[`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#rust-from-the-compiler)
for a runnable example with a committed diagnostics file.

### In CI

```bash
# Fail when dead code exceeds 2% of the codebase
jscpd --dead-code src --threshold 2

# Fail on any finding at all
jscpd --dead-code src --exit-code 1

# Publish to GitHub code scanning
jscpd --dead-code src -r sarif -o report
```

See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md) for a
runnable example of every category in TypeScript, Python and single-file
components, plus a Vite project and a pnpm workspace whose imports only their
build can resolve.

### What it does not do

- **No type inference.** A member access matches members by name across the
  whole project, which is why `unused-member` is opt-in.
- **No runtime resolution.** `getattr(obj, name)`, an `import(expr)` with no
  static directory to expand over, and a module object passed as a parameter
  are recorded as uncertainty, not resolved.
- **No Markdown or MDX.** An `import` written in an `.mdx` page is not an
  edge, so a component used only from content reads as unused; `--entry`
  says otherwise.
- **An export used only inside its own file is not reported.** The `export`
  keyword is then unnecessary, but the code is not dead, and the two are
  different conversations.
- **Only the five categories above.** Unused dependencies, unused files in
  other languages, and unused local variables are out of scope; a linter
  already finds the last of those. Rust has no unused-file or unused-export
  category: the compiler does not report either, and jscpd does not guess.

## Format Support

JavaScript, TypeScript, JSX and TSX are tokenized by the [oxc](https://oxc.rs) lexer; a parse diagnostic (a redeclaration, a recoverable syntax error) does not change the token stream, so such files still match files that parse cleanly. Only a source the parser gives up on entirely falls back to a word-split tokenizer, and that file then matches only other fallback-tokenized files. See [`fixtures/parse-errors-demo`](../fixtures/parse-errors-demo/README.md).

jscpd supports **225 formats**. Use `jscpd --list` to see the full list, or see [FORMATS.md](../FORMATS.md) for names, file extensions and descriptions.

### Cross-Format Detection

Vue SFC (`.vue`), Svelte (`.svelte`), Astro (`.astro`), and Markdown (`.md`) files are tokenized per-block/per-section, enabling duplicate detection across file types. In a Vue file only the block bodies are scanned; the wrapper tags around `<template>`, `<script>` and `<style>` are left out, so a template clone is reported with the template's own line range. See [`fixtures/sfc-demo`](../fixtures/sfc-demo/README.md) for a runnable example.

### Cross-Format Groups (`--cross-formats`)

By default every format is compared in its own isolated pool, so a TypeScript file never matches a near-identical JavaScript file. `--cross-formats` declares format equivalence groups that share one comparison pool — useful for finding leftover `.js` copies during a TypeScript migration:

```bash
jscpd --cross-formats "javascript,typescript" ./src
jscpd --cross-formats js-ts ./src                      # preset: javascript,jsx,typescript,tsx
jscpd --cross-formats "js-ts;css,scss" ./src           # multiple groups
```

When a group mixes TypeScript (`typescript`/`tsx`) with JavaScript (`javascript`/`jsx`), TypeScript files are compared with erasable type syntax stripped from the detection token stream — type annotations, generics, `interface`/`type` declarations, `as`/`satisfies`, `?`/`!` markers, access modifiers, `implements` clauses, type-only imports/exports, overload signatures, and `declare` statements. Reported clone positions always reference the original sources.

Config file equivalents (all three shapes are accepted):

```json
{ "crossFormats": "javascript,typescript;css,scss" }
{ "crossFormats": ["javascript,typescript", "css,scss"] }
{ "crossFormats": [["javascript", "typescript"], ["css", "scss"]] }
```

Notes:

- TypeScript syntax with runtime semantics is not erased and will not cross-match: `enum`, non-declare `namespace`, parameter properties (`constructor(private x)`), `import x = require()`, `export =`.
- A cross-format clone is attributed to one member format in the per-format statistics.
- Overlapping groups are merged; groups with fewer than two formats are ignored.

## Migrating from jscpd v4

jscpd v4 (TypeScript engine) is maintained on the [`master-v4`](https://github.com/kucherenko/jscpd/tree/master-v4) branch and published as `jscpd@4`. Moving to v5 needs no config changes in most projects, but some v4 flag spellings were removed: passing one exits with code 2 and writes no report. The differences:

| Feature | jscpd v4 (Node.js) | jscpd v5 (Rust) |
|---------|--------------------|-----------------|
| `--blame` | Calls `git` CLI for each file | Same output (`==`/`<=` markers), calls `git blame --porcelain` per file |
| `--store` (LevelDB/Redis) | Persistent store for large repos | Not supported; the flag is ignored with a warning. Available on the `master-v4` line. |
| `--formats-exts` | Custom format-to-extension mapping | Same flag name, same behavior |
| `--formats-names` | Custom format-to-filename mapping | Same flag name, same behavior |
| Programming API | `jscpd()` Promise API, `detectClones()` | Rust API via `cpd-finder` crate; from Node.js, `runJscpd()` in the `jscpd` package runs the binary and `getJscpdReport()` returns its JSON report, no in-process API |
| Config file | `.jscpd.json` with camelCase keys | Same — `.jscpd.json` with camelCase keys |
| Cross-format detection | Vue SFC, Svelte, Astro, Markdown | Same — per-block tokenization |
| Token counts | Varies by tokenizer; counts include whitespace and newline tokens | Lower. v5 does not count whitespace and newline tokens, so the printed counts are about 60% of v4's on TypeScript and Python. `--min-tokens` still cuts at the same place and finds the same clones, so keep your `minTokens` value |
| File encodings | Every file is read as UTF-8, a byte that is not UTF-8 becomes `�` | UTF-8, and UTF-16 with a byte-order mark. Any other file is read as Windows-1252, so strings that differ stay different; if it is mostly UTF-8, only the other bytes are. A binary file is left out |
| `--reporters` | All v4 reporters | All v4 reporters except `full` (use `console-full`) |
| `--no-gitignore` | Default respects `.gitignore` | Same behavior, same flag name |
| Symbolic links | Followed by default; `--noSymlinks` to skip them | Skipped by default; `--follow-symlinks` (config `followSymlinks: true`) to follow them. A v4 config with `noSymlinks: false` still maps to following |
| `--workers` | Not available | Available — control parallelism for file tokenization/detection |
| Output filenames | `jscpd-report.json`, `html/` directory | `jscpd-report.json`, `jscpd-report.html`, `jscpd-report.sarif`, `jscpd-report.csv`, `jscpd-report.md`, `jscpd-badge.svg`, `jscpd-lines-badge.svg` |
| Removed v4 flag spellings | `--gitignore`, `-g`, `--exitCode`, `--minLines`, `--maxLines`, `--noSymlinks`, `--ignoreCase`, `--formatsExts`, `--noTips`, `--verbose` | Not accepted: the run exits with code 2 and writes no report. Use the kebab-case forms `--exit-code`, `--min-lines`, `--max-lines`, `--ignore-case`, `--formats-exts` and `--no-tips`. `.gitignore` is respected by default (`--no-gitignore` turns it off) and symlinks are skipped unless `--follow-symlinks` is set, so `--gitignore`, `-g` and `--noSymlinks` can be dropped. `--verbose` has no v5 equivalent |
| JSON statistics | `statistics.formats.<format>.sources` is an object keyed by file, each row with lines/tokens/percentage | `sources` is a number, the count of source files in the format. A parser written for the v4 shape needs updating |

## Rust API

For integration in Rust applications:

```rust
use cpd_finder::orchestrate::{RunConfig, run};

let config = RunConfig {
    paths: vec!["./src".into()],
    min_tokens: 50,
    ..Default::default()
};

let result = run(&config).unwrap();
println!("Found {} clones", result.clones.len());
println!("Analyzed {} files", result.statistics.total.sources);
```

## Architecture

```
cpd / jscpd (CLI binary)        basta (CLI binary)
 ├── cpd-core      — Detection algorithm (Rabin-Karp rolling hash), report models
 ├── cpd-tokenizer — Language tokenization (225 formats)
 ├── cpd-finder    — File walking, orchestration, git blame
 ├── cpd-reporter  — Output formatting (15 reporters, for both modes)
 └── basta         — Dead code: per-language analyzers, module graph, reachability
```

Both binaries walk with `cpd-finder` and report through `cpd-reporter`; the
finding types live in `cpd-core` beside the clone models, so a reporter can
render a dead-code run without linking the analyzer that produced it.

Inside `basta`, one file per language under `src/lang/` implements the
`Analyzer` trait: it turns a source file into declarations, imports and
references, resolves the language's import specifiers against the index of
scanned modules, and declares the language's entry-point conventions,
manifests and path traits. Nothing outside `lang/` knows a language.
`graph.rs` merges every file's facts into one address space and runs the two
reachability passes, `confidence.rs` scores what is left, and `classify.rs`
decides what is worth saying. Adding a language is a new file under `lang/`
plus an entry in the `ANALYZERS` registry — see
[`docs/basta-extending.md`](basta-extending.md).
