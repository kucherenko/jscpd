// walker.rs

use std::{
    collections::{HashMap, HashSet},
    io::BufRead,
};

use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Debug, Clone, Default)]
pub struct WalkConfig {
    pub paths: Vec<PathBuf>,
    pub extensions: Vec<String>, // empty = all supported formats
    pub ignore_patterns: Vec<String>,
    pub max_size: Option<u64>,
    pub follow_symlinks: bool,
    pub no_gitignore: bool,
    pub formats_exts: HashMap<String, Vec<String>>,
    pub formats_names: HashMap<String, Vec<String>>,
    pub pattern: Option<String>,
    /// The path each root of `paths` stands for when it is a copy of
    /// another tree, such as a commit checked out in a temporary worktree
    /// for the working tree. `--ignore` and `--pattern` see a file of the
    /// copy at its place in that tree, so a pattern that happens to match
    /// where the copy lives (`**/tmp/**`) leaves it alone. Empty: every root
    /// stands for itself.
    pub match_as: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct DiscoveredFile {
    /// The path the walker found the file at, anchored at the canonical scan
    /// root. This is the source id: what reports show and what `--ignore`
    /// matched. A file reached through a symlink keeps its walked name here.
    pub path: PathBuf,
    pub format: String,
    /// Canonical path of the file: where its bytes are read from, how files
    /// reachable through several paths are recognised as one, and the
    /// `--skip-isolated` fallback for symlinked group folders. Equal to `path`
    /// unless `--follow-symlinks` walked through a link (issue #1059).
    pub real_path: PathBuf,
    // File content is intentionally NOT stored here.  Each rayon worker
    // opens and memory-maps its file in the processing step, so at most
    // `num_threads` mmaps are live simultaneously — safe for any repo size
    // regardless of vm.max_map_count.
}

/// What a walk found: the files it takes, and the files it leaves out only
/// because they are over `--max-size`, which a scan names in a warning
/// (issue #1351). Both are anchored at the canonical scan root.
#[derive(Debug, Default)]
pub struct Walk {
    pub files: Vec<DiscoveredFile>,
    pub too_big: Vec<PathBuf>,
}

/// What a walk makes of one path.
enum Verdict<T> {
    Take(T),
    /// Every rule but the size limit takes it: the path, anchored.
    TooBig(PathBuf),
    Skip,
}

/// Build a GlobSet for the positive `--pattern` filter.
///
/// Relative patterns (those not starting with `/` or a Windows drive letter)
/// get an additional `**/` prefix variant so they match at any depth —
/// matching the behaviour of the ignore-pattern handling and of jscpd v4.
fn build_positive_glob_set(pattern: &str) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    if let Ok(g) = Glob::new(pattern) {
        builder.add(g);
    }
    // For relative patterns, add a `**/` variant so `src/**/*.ts` also
    // matches when the walked path is `subdir/src/foo.ts`, and bare
    // patterns like `*.ts` match at any depth.
    let anchored = pattern.starts_with('/') || (cfg!(windows) && is_windows_drive_path(pattern));
    if !anchored {
        let prefixed = format!("**/{}", pattern.trim_start_matches("./"));
        if let Ok(g) = Glob::new(&prefixed) {
            builder.add(g);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

/// True for paths anchored at a Windows drive root: `C:\src`, `c:/src`.
///
/// Pure string inspection so it can be unit-tested on every platform; the
/// caller decides whether the host treats such paths as absolute.
fn is_windows_drive_path(p: &str) -> bool {
    let mut chars = p.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(drive), Some(':'), Some('\\' | '/')) if drive.is_ascii_alphabetic()
    )
}

/// Build a pre-compiled GlobSet from ignore pattern strings.
///
/// Falls back gracefully — patterns that fail to parse as globs are skipped
/// with a debug log. This is a correctness improvement over the previous
/// substring-contains check: glob semantics are strictly more precise.
fn build_ignore_glob_set(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        // Walked paths have no leading `./` and folders no trailing slash.
        let mut p = pattern.as_str();
        while let Some(rest) = p
            .strip_prefix('.')
            .and_then(|rest| rest.strip_prefix(std::path::is_separator))
        {
            p = rest;
        }
        let p = p.trim_matches(std::path::is_separator);
        if p.is_empty() {
            continue;
        }
        // Try as-is first; also add a `**/prefix` variant so bare directory
        // names like "node_modules" match at any depth.
        if let Ok(g) = Glob::new(p) {
            builder.add(g);
        }
        let glob_any_depth = format!("**/{}", p);
        if let Ok(g) = Glob::new(&glob_any_depth) {
            builder.add(g);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

/// The absolute globs of `patterns`. A relative one must not see the folders
/// above the working directory, so they are kept apart.
fn build_absolute_glob_set(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = pattern.trim_end_matches(std::path::is_separator);
        if !Path::new(glob).is_absolute() {
            continue;
        }
        let mut globs = vec![glob.to_string()];
        // A canonical Windows path has `\\?\` before the drive.
        #[cfg(windows)]
        globs.push(format!("**/{glob}"));
        // The canonical path of a folder named through a link above it, for
        // the part of the glob before any wildcard. A glob that names a link
        // is about the link, not about what it points to.
        let plain = Path::new(glob).ancestors().find(|part| {
            part.to_str()
                .is_some_and(|part| globset::escape(part) == part)
        });
        if let Some(plain) = plain
            && let (Some(parent), Some(name)) = (plain.parent(), plain.file_name())
            && let Ok(real) = std::fs::canonicalize(parent)
        {
            let real = globset::escape(&real.join(name).to_string_lossy());
            globs.push(match Path::new(glob).strip_prefix(plain) {
                Ok(rest) if !rest.as_os_str().is_empty() => {
                    format!("{real}/{}", rest.to_string_lossy())
                }
                _ => real,
            });
        }
        for glob in globs.iter().filter_map(|glob| Glob::new(glob).ok()) {
            builder.add(glob);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

pub fn walk(config: &WalkConfig) -> Vec<DiscoveredFile> {
    walk_excluding(config, &[])
}

/// [`walk_all`], the files only.
pub fn walk_excluding(config: &WalkConfig, exclude_dirs: &[PathBuf]) -> Vec<DiscoveredFile> {
    walk_all(config, exclude_dirs).files
}

/// [`walk`], leaving out the folders `exclude_dirs` whole: `--lsp` gives each
/// nested project a scan of its own. The folders are absolute paths,
/// compared with the walked paths of an absolute root. The files left out
/// for `--max-size` alone come back in [`Walk::too_big`].
pub fn walk_all(config: &WalkConfig, exclude_dirs: &[PathBuf]) -> Walk {
    let rules = Rules::new(config);
    let mut results = Vec::new();
    let mut too_big = Vec::new();
    for (i, given) in config.paths.iter().enumerate() {
        let root = Root::new(given, config.match_as.get(i));
        // A file root is taken as the walker would take it: the walker hands
        // a root to the callback without checking the ignore files or
        // `filter_entry`, but it starts a thread pool for every root, which
        // made a list of 3,000 files a hundred times slower than their
        // folder (issue #1306).
        if given.is_file() {
            match rules.take(given, &root) {
                Verdict::Take(file) => results.push(file),
                Verdict::TooBig(path) => too_big.push(path),
                Verdict::Skip => {}
            }
        } else {
            walk_dir(&root, &rules, exclude_dirs, &mut results, &mut too_big);
        }
    }
    if config.follow_symlinks || config.paths.len() > 1 {
        dedup_by_real_path(&mut results);
    } else {
        // Keep parallel walk output deterministic across runs regardless of
        // channel arrival order.
        results.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.format.cmp(&b.format)));
    }
    too_big.sort();
    too_big.dedup();
    Walk {
        files: results,
        too_big,
    }
}

/// One file can be reached through several paths: from two scan roots when
/// one lies inside the other, and with `--follow-symlinks` through a file
/// symlink next to its target, a directory symlink into the scan root or two
/// scan roots linked to each other. Keep one entry per real file so it is
/// neither counted twice nor reported as a clone of itself (issue #1059).
/// The entry that *is* the real file wins over one reached through a link;
/// between links the lexicographically first walked path wins, so the result
/// does not depend on the parallel walk order.
fn dedup_by_real_path(results: &mut Vec<DiscoveredFile>) {
    results.sort_by(|a, b| {
        (a.path != a.real_path, &a.path, &a.format).cmp(&(
            b.path != b.real_path,
            &b.path,
            &b.format,
        ))
    });
    let mut seen: HashSet<PathBuf> = HashSet::with_capacity(results.len());
    results.retain(|f| seen.insert(f.real_path.clone()));
}

/// The walked path re-anchored at the canonical scan root: `root_canon` plus
/// the components the walker appended below `root`. The root's own resolution
/// (a relative root, macOS `/var` → `/private/var`) is applied once, so
/// scan-root-relative display works; symlinks *below* the root are not
/// resolved, so a file keeps the name it was found by.
fn anchor_at_root(path: &Path, root: &Path, root_canon: &Path) -> PathBuf {
    match path.strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => root_canon.to_path_buf(),
        Ok(rel) => root_canon.join(rel),
        Err(_) => path.to_path_buf(),
    }
}

/// What a walk with one config takes, its globs compiled once for all the
/// roots and files it looks at: the format filters, `--pattern`, `--ignore`
/// and the size limit.
pub struct Rules<'a> {
    config: &'a WalkConfig,
    ignore_set: GlobSet,
    /// The absolute `--ignore` globs, for the folders of an absolute path.
    absolute_ignore_set: GlobSet,
    /// The canonical working directory.
    cwd: Option<PathBuf>,
    /// The positive `--pattern` filter, if set. In v4, `pattern` (e.g.
    /// `**/*.ts`) was appended to each scan path to form the glob passed to
    /// fast-glob; here files are filtered as they are walked.
    pattern_set: Option<GlobSet>,
}

/// One scan root as the walk sees it.
struct Root {
    /// The root as given: the walked paths start with it.
    given: PathBuf,
    /// The root resolved once, for the ids of its files.
    canon: PathBuf,
    /// The tree the patterns see when the root stands for another one
    /// (`WalkConfig::match_as`), as given and canonical.
    stand_in: Option<(PathBuf, PathBuf)>,
}

impl Root {
    fn new(given: &Path, match_as: Option<&PathBuf>) -> Self {
        let canonical =
            |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Self {
            given: given.to_path_buf(),
            canon: canonical(given),
            stand_in: match_as.map(|tree| (tree.clone(), canonical(tree))),
        }
    }
}

impl<'a> Rules<'a> {
    pub fn new(config: &'a WalkConfig) -> Self {
        Self {
            config,
            ignore_set: build_ignore_glob_set(&config.ignore_patterns),
            absolute_ignore_set: build_absolute_glob_set(&config.ignore_patterns),
            cwd: std::env::current_dir().and_then(std::fs::canonicalize).ok(),
            pattern_set: config.pattern.as_deref().map(build_positive_glob_set),
        }
    }

    /// Whether `--pattern` lets `path` through. Both the path relative to
    /// `root` and the whole path are tried, so relative patterns (e.g.
    /// `src/**/*.ts`) and absolute ones (e.g. `/project/src/**/*.ts`) work.
    fn pattern_allows(&self, path: &Path, root: &Path) -> bool {
        match &self.pattern_set {
            Some(set) if !set.is_empty() => {
                let relative = path.strip_prefix(root).unwrap_or(path);
                set.is_match(relative) || set.is_match(path)
            }
            _ => true,
        }
    }

    /// Whether `--ignore` leaves out `path`: a glob matches the file or a
    /// folder it is in, so `node_modules` and `src/gen` leave out what the
    /// folder holds, as in v4. `anchored` is the path below the canonical
    /// scan root `root`, so the folders are the same however the path was
    /// written; `given` is that root as it was written. Only the folders below the scan root count: one that is
    /// scanned by name, or lies further up, must not empty the scan. A file
    /// given by name, as a pre-commit hook does, has its folders below the
    /// working directory checked.
    fn ignored(&self, path: &Path, given: &Path, anchored: &Path, root: &Path) -> bool {
        if self.ignore_set.is_empty() {
            return false;
        }
        // A relative path as it was written. The folders at the start of an
        // absolute one are not part of what the scan was asked for (#1354).
        let written = match path.is_absolute() {
            true => self
                .cwd
                .as_deref()
                .and_then(|cwd| path.strip_prefix(cwd).ok()),
            false => Some(path),
        };
        if written.is_some_and(|path| self.ignore_set.is_match(path)) {
            return true;
        }
        let depth = |base: &Path| {
            let below = anchored.strip_prefix(base).ok()?;
            Some(below.components().count().saturating_sub(1))
        };
        let in_cwd = self.cwd.as_deref().filter(|cwd| anchored.starts_with(cwd));
        let folders = match in_cwd {
            Some(cwd) if anchored == root => depth(cwd),
            _ => depth(root),
        }
        .unwrap_or(0);
        // The path of a folder starts at the working directory, or at the
        // scan root outside it, where a file given by name goes by its name.
        let start = in_cwd.or(match anchored == root {
            true => root.parent(),
            false => Some(root),
        });
        let relative = start
            .and_then(|start| anchored.strip_prefix(start).ok())
            .unwrap_or(anchored);
        // The file itself and its folders.
        if relative
            .ancestors()
            .take(folders + 1)
            .any(|entry| self.ignore_set.is_match(entry))
        {
            return true;
        }
        // Outside the working directory a file given by name has no folder
        // that the scan starts from.
        let base = match in_cwd {
            Some(cwd) if anchored == root => Some(cwd),
            _ => (anchored != root).then_some(root),
        };
        // The same folder in the path as it was written. A file named through
        // a link from elsewhere has none, and all its folders count.
        let written_base = base.and_then(|base| {
            if anchored != root {
                return Some(given);
            }
            if self.absolute_ignore_set.is_empty() {
                return None;
            }
            path.ancestors()
                .skip(1)
                .find(|dir| std::fs::canonicalize(dir).is_ok_and(|dir| dir == base))
                .or(path.ancestors().last())
        });
        self.ignored_below(path, written_base) || self.ignored_below(anchored, base)
    }

    /// Whether an absolute glob leaves out `path` or a folder it is in, below
    /// the folder `base`. A glob that takes in `base` itself, as `/tmp/**`
    /// does for a project in `/tmp`, is not about what lies below it. Without
    /// `base` only `path` itself is looked at.
    fn ignored_below(&self, path: &Path, base: Option<&Path>) -> bool {
        let globs = &self.absolute_ignore_set;
        if globs.is_empty() {
            return false;
        }
        let Some(base) = base else {
            return globs.is_match(path);
        };
        let whole = globs.matches(base);
        path.ancestors()
            .take_while(|entry| *entry != base && entry.starts_with(base))
            .any(|entry| {
                globs
                    .matches(entry)
                    .iter()
                    .any(|glob| !whole.contains(glob))
            })
    }

    /// Over the size limit; a file not on disk is not.
    fn too_big(&self, path: &Path) -> bool {
        self.config
            .max_size
            .is_some_and(|max| std::fs::metadata(path).is_ok_and(|meta| meta.len() > max))
    }

    /// The format of `path`; a file without a known name or extension is
    /// read for its shebang only when `read` allows it.
    fn format(&self, path: &Path, read: bool) -> Option<String> {
        detect_format(
            path,
            &self.config.extensions,
            &self.config.formats_exts,
            &self.config.formats_names,
            || match read {
                true => first_line(path),
                false => None,
            },
        )
    }

    /// The format a walk gives a file named `path` that holds `text`, or
    /// None when no rule names one. `--format` has no say in it.
    pub fn format_of_text(&self, path: &Path, text: &str) -> Option<String> {
        self.detect_in_text(path, &[], text)
    }

    /// Whether `--pattern`, `--ignore` and `--format` let through a file
    /// called `name` in `tree`, whose canonical path is `root`. It holds
    /// `text` and may not be on disk.
    pub fn selects_text(&self, name: &Path, tree: &Path, root: &Path, text: &str) -> bool {
        let formats = &self.config.extensions;
        let path = tree.join(name);
        self.pattern_allows(&path, root)
            && !self.ignored(&path, tree, &root.join(name), root)
            && (formats.is_empty() || self.detect_in_text(&path, formats, text).is_some())
    }

    fn detect_in_text(&self, path: &Path, filter: &[String], text: &str) -> Option<String> {
        detect_format(
            path,
            filter,
            &self.config.formats_exts,
            &self.config.formats_names,
            || text.lines().next().map(str::to_string),
        )
    }

    /// The file a walk of `root` found at `path`, if the walk takes it. The
    /// ignore files are the walker's to apply, before it gets here.
    fn take(&self, path: &Path, root: &Root) -> Verdict<DiscoveredFile> {
        if !path.is_file() {
            return Verdict::Skip;
        }
        let follow_symlinks = self.config.follow_symlinks;
        if !follow_symlinks
            && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return Verdict::Skip;
        }
        // Metadata only: the format detection does not read a file over the
        // limit.
        let too_big = self.too_big(path);
        // The path the patterns match, and the root it is relative to: the
        // file's place in the tree the root stands for, if any.
        let (matched, matched_root, matched_given) = match &root.stand_in {
            Some((tree, tree_canon)) => (
                match path.strip_prefix(&root.given) {
                    Ok(rel) if !rel.as_os_str().is_empty() => tree.join(rel),
                    _ => tree.clone(),
                },
                tree_canon,
                tree,
            ),
            None => (path.to_path_buf(), &root.canon, &root.given),
        };
        if !self.pattern_allows(&matched, matched_root) {
            return Verdict::Skip;
        }
        let Some(format) = self.format(path, !too_big) else {
            return Verdict::Skip;
        };
        let anchored = anchor_at_root(&matched, matched_given, matched_root);
        if self.ignored(&matched, matched_given, &anchored, matched_root) {
            return Verdict::Skip;
        }
        if too_big {
            return Verdict::TooBig(anchor_at_root(path, &root.given, &root.canon));
        }
        // Only a walk that follows links can reach a file by a name that is
        // not its own; keep the default walk free of the extra syscall.
        let real_path = match follow_symlinks {
            true => std::fs::canonicalize(path).ok(),
            false => None,
        };
        let path = anchor_at_root(path, &root.given, &root.canon);
        let real_path = real_path.unwrap_or_else(|| path.clone());
        Verdict::Take(DiscoveredFile {
            path,
            format,
            real_path,
        })
    }

    /// [`accepts`] with these rules, telling a file over the size limit
    /// apart.
    fn accepts(&self, path: &Path, root: &Path) -> Verdict<String> {
        if in_vcs_dir(path, root) || !self.pattern_allows(path, root) {
            return Verdict::Skip;
        }
        let too_big = self.too_big(path);
        let Some(format) = self.format(path, !too_big) else {
            return Verdict::Skip;
        };
        if self.ignored(path, root, path, root)
            || ignored_by_files(path, root, false, self.config.no_gitignore)
        {
            return Verdict::Skip;
        }
        match too_big {
            true => Verdict::TooBig(path.to_path_buf()),
            false => Verdict::Take(format),
        }
    }
}

/// Walk the folder `root` in parallel, appending the files `rules` take.
fn walk_dir(
    root: &Root,
    rules: &Rules,
    exclude_dirs: &[PathBuf],
    results: &mut Vec<DiscoveredFile>,
    too_big: &mut Vec<PathBuf>,
) {
    let config = rules.config;
    let mut builder = WalkBuilder::new(&root.given);
    builder.follow_links(config.follow_symlinks);
    builder.git_ignore(!config.no_gitignore);
    builder.hidden(false);
    let excluded = exclude_dirs.to_vec();
    builder.filter_entry(move |entry| {
        let vcs_dir =
            is_vcs_dir(entry.file_name()) && entry.file_type().is_some_and(|t| t.is_dir());
        !vcs_dir && !excluded.iter().any(|dir| entry.path() == dir)
    });

    // Use mpsc::channel for collection — cheaper than Arc<Mutex<Vec>> under parallelism.
    let (tx, rx) = mpsc::channel::<Verdict<DiscoveredFile>>();
    builder.build_parallel().run(|| {
        let tx = tx.clone();
        Box::new(move |entry| {
            if let Ok(entry) = entry {
                match rules.take(entry.path(), root) {
                    Verdict::Skip => {}
                    verdict => {
                        let _ = tx.send(verdict);
                    }
                }
            }
            ignore::WalkState::Continue
        })
    });
    drop(tx);

    // Drain the channel.
    for verdict in rx {
        match verdict {
            Verdict::Take(file) => results.push(file),
            Verdict::TooBig(path) => too_big.push(path),
            Verdict::Skip => {}
        }
    }
}

/// The files of `files`, canonical paths, that a walk with `config` would
/// take: those under a scan path that [`accepts`] lets through. Cheaper than
/// a walk for a few files of a large tree.
pub fn take_files<'a>(
    files: impl IntoIterator<Item = &'a PathBuf>,
    config: &WalkConfig,
) -> Vec<DiscoveredFile> {
    take_all_files(files, config).files
}

/// [`take_files`], with the files over `--max-size` (see [`Walk`]).
pub fn take_all_files<'a>(
    files: impl IntoIterator<Item = &'a PathBuf>,
    config: &WalkConfig,
) -> Walk {
    let rules = Rules::new(config);
    let roots: Vec<PathBuf> = config
        .paths
        .iter()
        .map(|root| std::fs::canonicalize(root).unwrap_or_else(|_| root.clone()))
        .collect();
    let mut walk = Walk::default();
    for file in files {
        // With one scan path inside another, a file one of them leaves out
        // can be taken from the other, as in a walk of both.
        let verdict = roots
            .iter()
            .filter(|root| file.starts_with(root))
            .map(|root| rules.accepts(file, root))
            .find(|verdict| !matches!(verdict, Verdict::Skip))
            .unwrap_or(Verdict::Skip);
        match verdict {
            Verdict::Take(format) => walk.files.push(DiscoveredFile {
                path: file.clone(),
                format,
                real_path: file.clone(),
            }),
            Verdict::TooBig(path) => walk.too_big.push(path),
            Verdict::Skip => {}
        }
    }
    walk.files.sort_by(|a, b| a.path.cmp(&b.path));
    walk.too_big.sort();
    walk
}

/// Whether `name` is the folder of a version control system's own files:
/// `.git`, or `.jj` of a jj workspace, which keeps its git store inside. A
/// walk skips those folders whole although it walks other hidden ones: no
/// project source lives there, and the hook samples of a git store start
/// with a shebang, so they would be scanned as shell and Perl scripts.
pub fn is_vcs_dir(name: &std::ffi::OsStr) -> bool {
    name == ".git" || name == ".jj"
}

/// Whether `path` lies below `root` in a folder [`is_vcs_dir`] names.
fn in_vcs_dir(path: &Path, root: &Path) -> bool {
    let below = path.strip_prefix(root).unwrap_or(path);
    below
        .parent()
        .is_some_and(|dir| dir.components().any(|c| is_vcs_dir(c.as_os_str())))
}

/// Whether a walk with `config` would take the file at `path`, under the scan
/// root `root`, and in which format: the format filters, `--pattern`,
/// `--ignore`, the ignore files (see [`ignored_by_files`]) and, for a file on
/// disk, the size limit. A language server asks this about a file an editor
/// has open, which may not be on disk yet, and about files that appear
/// while it runs.
pub fn accepts(path: &Path, root: &Path, config: &WalkConfig) -> Option<String> {
    match Rules::new(config).accepts(path, root) {
        Verdict::Take(format) => Some(format),
        Verdict::TooBig(_) | Verdict::Skip => None,
    }
}

/// Whether the ignore files leave `path` out of a walk from `root`, as they
/// do in the walk itself: `.ignore` files, and inside a git repository or a
/// jj workspace its `.gitignore` files and `.git/info/exclude` (unless
/// `no_gitignore`). A
/// walk checks every entry below its root and skips an ignored folder whole,
/// so the folders between `root` and `path` count as well as `path`; `root`
/// itself and the folders above it do not. The nearest ignore file decides,
/// and `.ignore` beats `.gitignore` in one folder.
pub fn ignored_by_files(path: &Path, root: &Path, is_dir: bool, no_gitignore: bool) -> bool {
    use ignore::gitignore::{Gitignore, GitignoreBuilder};
    let Ok(below) = path.strip_prefix(root) else {
        return false;
    };
    let repo = root
        .ancestors()
        .find(|dir| dir.join(".git").exists() || dir.join(".jj").exists())
        .filter(|_| !no_gitignore);
    let mut loaded: HashMap<PathBuf, Option<Gitignore>> = HashMap::new();
    let mut load = |file: PathBuf, dir: &Path| -> Option<Gitignore> {
        loaded
            .entry(file.clone())
            .or_insert_with(|| {
                if !file.is_file() {
                    return None;
                }
                let mut builder = GitignoreBuilder::new(dir);
                builder.add(&file);
                builder.build().ok().filter(|gi| !gi.is_empty())
            })
            .clone()
    };
    let mut entry = root.to_path_buf();
    let names: Vec<_> = below.components().collect();
    for (i, name) in names.iter().enumerate() {
        entry.push(name);
        let entry_is_dir = is_dir || i + 1 < names.len();
        let mut decided = None;
        // The folders above the entry, nearest first.
        for dir in entry.ancestors().skip(1) {
            let mut files = vec![dir.join(".ignore")];
            if repo.is_some_and(|repo| dir.starts_with(repo)) {
                files.push(dir.join(".gitignore"));
            }
            for file in files {
                if let Some(gi) = load(file, dir) {
                    let matched = gi.matched(&entry, entry_is_dir);
                    if matched.is_ignore() || matched.is_whitelist() {
                        decided = Some(matched.is_ignore());
                        break;
                    }
                }
            }
            if decided.is_some() {
                break;
            }
        }
        if decided.is_none()
            && let Some(repo) = repo
            && let Some(gi) = load(repo.join(".git/info/exclude"), repo)
        {
            let matched = gi.matched(&entry, entry_is_dir);
            if matched.is_ignore() || matched.is_whitelist() {
                decided = Some(matched.is_ignore());
            }
        }
        if decided == Some(true) {
            return true;
        }
    }
    false
}

fn detect_format(
    path: &Path,
    filter: &[String],
    formats_exts: &HashMap<String, Vec<String>>,
    formats_names: &HashMap<String, Vec<String>>,
    first_line: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let allowed = |format: &str| filter.is_empty() || filter.iter().any(|e| e == format);

    // Priority 1 and 2: the user's mappings, by file name and then by
    // extension. A file one of them names is decided here. When the format
    // filter leaves its format out, the file is skipped and the built-in
    // rules below never see it: `--formats-names "txt:Dockerfile" --format
    // docker` scans no Dockerfile.
    for mapped in [
        user_formats(formats_names, file_name),
        user_formats(formats_exts, ext),
    ] {
        if !mapped.is_empty() {
            return mapped.into_iter().find(|f| allowed(f)).cloned();
        }
    }

    // Priority 3: built-in format detection. A conventional file name
    // (`Makefile`, `CMakeLists.txt`) comes first, then the extension, then
    // the shebang line.
    let fmt = cpd_tokenizer::formats::get_format_by_file_name(file_name)
        .or_else(|| cpd_tokenizer::formats::get_format_by_extension(ext))
        .or_else(|| {
            let line = first_line()?;
            if line.starts_with("#!") {
                cpd_tokenizer::formats::get_format_by_shebang(&line)
            } else {
                None
            }
        })?;

    allowed(fmt).then(|| fmt.to_string())
}

fn first_line(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    std::io::BufReader::new(file).lines().next()?.ok()
}

/// The formats a user mapping (`--formats-names` or `--formats-exts`) gives
/// to `key`, a file name or an extension.
fn user_formats<'a>(mappings: &'a HashMap<String, Vec<String>>, key: &str) -> Vec<&'a String> {
    if key.is_empty() {
        return Vec::new();
    }
    mappings
        .iter()
        .filter(|(_, keys)| keys.iter().any(|k| k == key))
        .map(|(format, _)| format)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty temp directory for one test.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cpd-walker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// `(file name, format)` of every walked file, sorted.
    fn names_and_formats(config: &WalkConfig) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = walk(config)
            .into_iter()
            .map(|f| {
                let name = f.path.file_name().unwrap().to_string_lossy().into_owned();
                (name, f.format)
            })
            .collect();
        found.sort();
        found
    }

    fn names(config: &WalkConfig) -> Vec<String> {
        names_and_formats(config)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(n, f)| (n.to_string(), f.to_string()))
            .collect()
    }

    #[test]
    fn taken_files_are_the_ones_the_walk_takes() {
        let dir = temp_dir("take-files");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        write(&dir, ".gitignore", "*.gen.js\n");
        let code = "export const a = 1;\n";
        let files: Vec<PathBuf> = [
            "src/a.js",
            "src/b.py",
            "src/c.txt-unknown",
            "src/d.gen.js",
            "other/e.js",
        ]
        .iter()
        .map(|rel| std::fs::canonicalize(write(&dir, rel, code)).unwrap())
        .collect();
        let root = std::fs::canonicalize(&dir).unwrap();
        let config = WalkConfig {
            paths: vec![root.join("src")],
            extensions: vec!["javascript".to_string(), "python".to_string()],
            ignore_patterns: vec!["**/*.py".to_string()],
            ..Default::default()
        };
        let taken: Vec<String> = take_files(&files, &config)
            .into_iter()
            .map(|f| {
                assert_eq!(f.path, f.real_path);
                f.path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        // b.py by --ignore, c by its format, d.gen.js by .gitignore, e.js
        // by the scan paths.
        assert_eq!(taken, ["src/a.js"]);
        let walked: Vec<String> = names(&config);
        assert_eq!(walked, ["a.js"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignore_files_leave_a_path_out_as_the_walk_does() {
        let dir = temp_dir("ignored-by-files");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("src/keep")).unwrap();
        std::fs::write(dir.join(".gitignore"), "dist/\n*.gen.js\n").unwrap();
        std::fs::write(dir.join("src/.gitignore"), "!keep.gen.js\n").unwrap();
        let root = std::fs::canonicalize(&dir).unwrap();
        let ignored = |path: &str| ignored_by_files(&root.join(path), &root, false, false);
        assert!(ignored("dist/a.js"), "a file in an ignored folder");
        assert!(ignored("dist/deep/a.js"), "and deeper");
        assert!(ignored("src/x.gen.js"));
        assert!(!ignored("src/keep.gen.js"), "a nearer file wins");
        assert!(!ignored("src/a.js"));
        assert!(
            !ignored_by_files(&root.join("dist/a.js"), &root, false, true),
            "no_gitignore"
        );
        // The root itself is never ignored, as a walk never skips its root.
        let dist = root.join("dist");
        std::fs::create_dir_all(&dist).unwrap();
        assert!(!ignored_by_files(&dist.join("a.js"), &dist, false, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignored_by_files_agrees_with_the_walk() {
        // Whatever the walk leaves out, ignored_by_files says is ignored, and
        // the other way round: the language server relies on the two agreeing.
        let dir = temp_dir("ignored-agrees");
        std::fs::create_dir_all(dir.join(".git/info")).unwrap();
        write(&dir, ".git/info/exclude", "local/\n");
        write(&dir, ".ignore", "vendor/\n");
        write(&dir, ".gitignore", "build/\n");
        for f in ["src/a.js", "local/b.js", "vendor/c.js", "build/d.js"] {
            write(&dir, f, "let x = 1;\n");
        }
        let root = std::fs::canonicalize(&dir).unwrap();
        let walked = names(&WalkConfig {
            paths: vec![root.clone()],
            ..Default::default()
        });
        assert_eq!(walked, ["a.js"]);
        for (rel, ignored) in [
            ("src/a.js", false),
            ("local/b.js", true),
            ("vendor/c.js", true),
            ("build/d.js", true),
        ] {
            assert_eq!(
                ignored_by_files(&root.join(rel), &root, false, false),
                ignored,
                "{rel}"
            );
        }
        // A path outside the root is not the root's business.
        assert!(!ignored_by_files(
            Path::new("/elsewhere/x.js"),
            &root,
            false,
            false
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_jj_folder_is_left_out_like_git() {
        // A jj workspace that is not colocated keeps its git store under
        // .jj, hook samples included, and jj writes no .gitignore there.
        let dir = temp_dir("jj-folder");
        let hook = write(
            &dir,
            ".jj/repo/store/git/hooks/pre-commit.sample",
            "#!/bin/sh\nexec git diff-index --check HEAD --\n",
        );
        write(&dir, "src/a.js", "let x = 1;\n");
        let config = WalkConfig {
            paths: vec![dir.clone()],
            ..Default::default()
        };
        assert_eq!(names_and_formats(&config), pairs(&[("a.js", "javascript")]));
        let root = std::fs::canonicalize(&dir).unwrap();
        let hook = root.join(hook.strip_prefix(&dir).unwrap());
        assert_eq!(accepts(&hook, &root, &config), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignore_files_count_in_a_jj_workspace_without_git() {
        // The walk takes a folder with .jj for a repository, so .gitignore
        // applies below it, and ignored_by_files has to say the same.
        // Outside any repository both leave .gitignore alone.
        let dir = temp_dir("jj-gitignore");
        write(&dir, ".gitignore", "dist/\n");
        for f in ["src/a.js", "dist/b.js"] {
            write(&dir, f, "let x = 1;\n");
        }
        let root = std::fs::canonicalize(&dir).unwrap();
        let config = WalkConfig {
            paths: vec![root.clone()],
            ..Default::default()
        };
        let ignored = |path: &str| ignored_by_files(&root.join(path), &root, false, false);
        let in_a_repo = root
            .ancestors()
            .any(|dir| dir.join(".git").exists() || dir.join(".jj").exists());
        if !in_a_repo {
            assert_eq!(names(&config), ["a.js", "b.js"]);
            assert!(!ignored("dist/b.js"));
        }
        std::fs::create_dir_all(dir.join(".jj/repo/store")).unwrap();
        assert_eq!(names(&config), ["a.js"]);
        assert!(ignored("dist/b.js"));
        assert!(!ignored("src/a.js"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn fixtures() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walker");
        assert!(dir.is_dir(), "missing fixture folder {}", dir.display());
        dir
    }

    #[test]
    fn windows_drive_path_detection() {
        for anchored in ["C:\\src\\**\\*.ts", "c:/src/**/*.ts", "D:\\"] {
            assert!(is_windows_drive_path(anchored), "{anchored}");
        }
        for relative in [
            "src/**/*.ts",
            "C:",
            "C:src",
            ":\\src",
            "/abs/path",
            "",
            "1:\\x",
        ] {
            assert!(!is_windows_drive_path(relative), "{relative}");
        }
    }

    #[test]
    fn walks_every_supported_file_with_its_format() {
        let config = WalkConfig {
            paths: vec![fixtures()],
            ..Default::default()
        };
        assert_eq!(
            names_and_formats(&config),
            pairs(&[
                ("file1.js", "javascript"),
                ("file2.ts", "typescript"),
                ("file3.py", "python"),
            ])
        );
    }

    #[test]
    fn walked_paths_are_anchored_at_the_canonical_root() {
        let root = std::fs::canonicalize(fixtures()).unwrap();
        let config = WalkConfig {
            paths: vec![fixtures()],
            ..Default::default()
        };
        for file in walk(&config) {
            assert!(file.path.starts_with(&root), "{}", file.path.display());
            assert!(file.path.is_file(), "{}", file.path.display());
            assert_eq!(file.real_path, file.path, "no links were followed");
        }
    }

    #[test]
    fn a_single_file_root_is_walked_as_itself() {
        let file = fixtures().join("subdir_a/file1.js");
        let found = walk(&WalkConfig {
            paths: vec![file.clone()],
            ..Default::default()
        });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, std::fs::canonicalize(&file).unwrap());
        assert_eq!(found[0].format, "javascript");
    }

    /// `(path, format, real path)` of the files found, sorted.
    fn found(files: &[DiscoveredFile]) -> Vec<(PathBuf, String, PathBuf)> {
        let mut found: Vec<_> = files
            .iter()
            .map(|f| (f.path.clone(), f.format.clone(), f.real_path.clone()))
            .collect();
        found.sort();
        found
    }

    /// A file root skips the parallel walker (issue #1306) and is taken as
    /// the walker takes it: the rules of the config apply, the ignore files
    /// do not, and a symlink counts only when links are followed.
    #[test]
    fn a_file_root_is_taken_as_the_walker_takes_it() {
        let dir = temp_dir("file-roots");
        write(&dir, ".gitignore", "ignored.js\n");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let mut files = vec![
            write(&dir, "src/kept.js", "let a = 1;\n"),
            write(&dir, "src/other.ts", "let b = 2;\n"),
            write(&dir, "ignored.js", "let c = 3;\n"),
            write(&dir, "gen/skip.js", "let d = 4;\n"),
            write(&dir, "big.js", &"let e = 5;\n".repeat(100)),
            write(&dir, "notes.unknown", "text\n"),
            write(&dir, "script", "#!/usr/bin/env python3\nprint(1)\n"),
            dir.join("missing.js"),
            dir.join("src"),
        ];
        #[cfg(unix)]
        {
            let link = dir.join("link.js");
            std::os::unix::fs::symlink(dir.join("src/kept.js"), &link).unwrap();
            files.push(link);
        }
        // The same file by a path relative to the working directory, as a
        // pre-commit hook passes it.
        #[cfg(unix)]
        {
            let cwd = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
            let up: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
            let canonical = std::fs::canonicalize(&dir).unwrap();
            let relative = up.join(canonical.strip_prefix("/").unwrap());
            assert!(relative.is_relative() && relative.join("src/kept.js").is_file());
            files.push(relative.join("src/kept.js"));
        }
        // Where the files really are, for a rule that a stand-in tree escapes.
        let here = format!("**/{}/**", dir.file_name().unwrap().to_string_lossy());
        let configs = [
            WalkConfig::default(),
            WalkConfig {
                ignore_patterns: vec!["**/gen/**".into()],
                max_size: Some(100),
                ..Default::default()
            },
            WalkConfig {
                pattern: Some("src/**/*.js".into()),
                follow_symlinks: true,
                ..Default::default()
            },
            WalkConfig {
                follow_symlinks: true,
                ..Default::default()
            },
            WalkConfig {
                extensions: vec!["typescript".into()],
                ..Default::default()
            },
            WalkConfig {
                ignore_patterns: vec!["**/elsewhere/src/**".into()],
                match_as: vec![PathBuf::from("/elsewhere/src/kept.js")],
                ..Default::default()
            },
            WalkConfig {
                ignore_patterns: vec![here.clone()],
                ..Default::default()
            },
            WalkConfig {
                ignore_patterns: vec![here.clone()],
                match_as: vec![PathBuf::from("/elsewhere/src/kept.js")],
                ..Default::default()
            },
        ];
        let (mut taken, mut cases) = (0, 0);
        for config in configs {
            for file in &files {
                let config = WalkConfig {
                    paths: vec![file.clone()],
                    ..config.clone()
                };
                let rules = Rules::new(&config);
                let root = Root::new(file, config.match_as.first());
                let mut walked = Vec::new();
                walk_dir(&root, &rules, &[], &mut walked, &mut Vec::new());
                (taken, cases) = (taken + walked.len(), cases + 1);
                assert_eq!(
                    found(&walk(&config)),
                    found(&walked),
                    "{} with {config:?}",
                    file.display()
                );
            }
        }
        // Some files are taken and some left out.
        assert!(taken > 0 && taken < cases, "{taken} of {cases}");
        let one = |path: &Path, config: WalkConfig| {
            let found = walk(&WalkConfig {
                paths: vec![path.to_path_buf()],
                ..config
            });
            assert_eq!(found.len(), 1, "{}", path.display());
            found.into_iter().next().unwrap()
        };
        // The rules see a copy at the place of the tree it stands for.
        one(
            &dir.join("src/kept.js"),
            WalkConfig {
                ignore_patterns: vec![here],
                match_as: vec![PathBuf::from("/elsewhere/src/kept.js")],
                ..Default::default()
            },
        );
        // A followed link reads the file it points to. A root is resolved
        // whole, so a link named as one goes by its target's path too.
        #[cfg(unix)]
        {
            let linked = one(
                &dir.join("link.js"),
                WalkConfig {
                    follow_symlinks: true,
                    ..Default::default()
                },
            );
            let target = std::fs::canonicalize(dir.join("src/kept.js")).unwrap();
            assert_eq!(linked.real_path, target);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Files and folders named together, as `jscpd . src/a.js` or a hook
    /// passing the same file twice: one copy of each file, as when every
    /// root is walked.
    #[test]
    fn file_roots_mixed_with_folders_find_each_file_once() {
        let dir = temp_dir("mixed-roots");
        let kept = write(&dir, "src/kept.js", "let a = 1;\n");
        let other = write(&dir, "src/other.ts", "let b = 2;\n");
        write(&dir, "lib/third.js", "let c = 3;\n");
        let src = dir.join("src");
        let cases = [
            (vec![dir.clone(), kept.clone()], 3),
            (vec![kept.clone(), other.clone()], 2),
            (vec![kept.clone(), src.clone()], 2),
            (vec![src.clone(), kept.clone(), kept.clone()], 2),
        ];
        for (paths, count) in cases {
            for follow_symlinks in [false, true] {
                let config = WalkConfig {
                    paths: paths.clone(),
                    follow_symlinks,
                    ..Default::default()
                };
                let rules = Rules::new(&config);
                let mut walked = Vec::new();
                for given in &paths {
                    walk_dir(
                        &Root::new(given, None),
                        &rules,
                        &[],
                        &mut walked,
                        &mut Vec::new(),
                    );
                }
                dedup_by_real_path(&mut walked);
                let found_now = found(&walk(&config));
                assert_eq!(found_now, found(&walked), "{paths:?}");
                assert_eq!(found_now.len(), count, "{paths:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scan_root_inside_another_adds_no_second_copy() {
        let dir = fixtures();
        let config = WalkConfig {
            paths: vec![dir.clone(), dir.join("subdir_a")],
            ..Default::default()
        };
        assert_eq!(names(&config), ["file1.js", "file2.ts", "file3.py"]);
    }

    #[test]
    fn excluded_folders_are_left_out_whole() {
        let root = std::fs::canonicalize(fixtures()).unwrap();
        let config = WalkConfig {
            paths: vec![root.clone()],
            ..Default::default()
        };
        let mut found: Vec<String> = walk_excluding(&config, &[root.join("subdir_a")])
            .into_iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        assert_eq!(found, ["file3.py"]);
    }

    #[test]
    fn nonexistent_path_returns_empty() {
        let config = WalkConfig {
            paths: vec![PathBuf::from("/tmp/cpd-nonexistent-xyz")],
            ..Default::default()
        };
        assert!(walk(&config).is_empty());
    }

    #[test]
    fn max_size_keeps_files_up_to_the_limit() {
        let dir = temp_dir("max-size");
        write(&dir, "small.js", "a;\n");
        write(&dir, "large.js", &"let x = 1;\n".repeat(100));
        let config = |max_size| WalkConfig {
            paths: vec![dir.clone()],
            max_size,
            ..Default::default()
        };
        assert_eq!(names(&config(Some(0))), Vec::<String>::new());
        assert_eq!(
            names(&config(Some(3))),
            ["small.js"],
            "exactly at the limit"
        );
        assert_eq!(names(&config(None)), ["large.js", "small.js"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_over_max_size_is_named_when_nothing_else_leaves_it_out() {
        let dir = temp_dir("max-size-named");
        let big = "let x = 1;\n".repeat(100);
        write(&dir, "small.js", "a;\n");
        write(&dir, "large.js", &big);
        write(&dir, "ignored.js", &big);
        write(&dir, "data.bin", &big);
        let config = WalkConfig {
            paths: vec![dir.clone()],
            max_size: Some(100),
            ignore_patterns: vec!["**/ignored.js".to_string()],
            ..Default::default()
        };
        let named = |walk: Walk| -> Vec<String> {
            walk.too_big
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        // No format and `--ignore` leave a file out whatever its size.
        assert_eq!(named(walk_all(&config, &[])), ["large.js"]);
        let canon = std::fs::canonicalize(&dir).unwrap();
        let files = [
            canon.join("small.js"),
            canon.join("large.js"),
            canon.join("ignored.js"),
        ];
        let taken = take_all_files(&files, &config);
        assert_eq!(taken.files.len(), 1);
        assert_eq!(named(taken), ["large.js"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extension_filter_limits_to_the_listed_formats() {
        let config = WalkConfig {
            paths: vec![fixtures()],
            extensions: vec!["javascript".to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["file1.js"]);
        let config = WalkConfig {
            extensions: vec!["javascript".to_string(), "python".to_string()],
            ..config
        };
        assert_eq!(names(&config), ["file1.js", "file3.py"]);
    }

    #[test]
    fn ignore_glob_pattern_excludes_matching_paths() {
        let config = WalkConfig {
            paths: vec![fixtures()],
            ignore_patterns: vec!["*.js".to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["file2.ts", "file3.py"]);
        // A bare folder name leaves the folder out at any depth.
        let config = WalkConfig {
            ignore_patterns: vec!["**/subdir_a/**".to_string()],
            ..config
        };
        assert_eq!(names(&config), ["file3.py"]);
    }

    #[test]
    fn ignore_globs_do_not_see_the_folders_above_the_scan_root() {
        // #1354: a scan of an absolute path inside a folder that an
        // `--ignore` glob names took no file.
        let dir = temp_dir("ignore-above-root");
        let root = dir.join("proj/src");
        write(&root, "a.js", "let a = 1;\n");
        write(&root, "gen/b.js", "let b = 1;\n");
        let config = |ignore: String| WalkConfig {
            paths: vec![root.clone()],
            ignore_patterns: vec![ignore],
            ..Default::default()
        };
        assert_eq!(names(&config("proj/**".into())), ["a.js", "b.js"]);
        assert_eq!(names(&config("**/proj/**".into())), ["a.js", "b.js"]);
        assert_eq!(names(&config("gen/**".into())), ["a.js"], "below the root");
        let absolute = format!("{}/gen/**", root.display());
        assert_eq!(names(&config(absolute)), ["a.js"], "an absolute glob");
        // A named file is the root itself: its name still counts.
        let file = WalkConfig {
            paths: vec![root.join("a.js")],
            ..config("*.js".into())
        };
        assert!(names(&file).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_absolute_glob_around_an_absolute_scan_path_is_not_about_it() {
        let dir = temp_dir("ignore-absolute-around");
        let root = dir.join("proj/src");
        write(&root, "a.js", "let a = 1;\n");
        write(&root, "gen/b.js", "let b = 1;\n");
        let found = |path: &Path, globs: &[&str]| {
            names(&WalkConfig {
                paths: vec![path.to_path_buf()],
                ignore_patterns: globs
                    .iter()
                    .map(|glob| dir.join(glob).to_str().unwrap().to_string())
                    .collect(),
                ..Default::default()
            })
        };
        assert_eq!(found(&root, &["proj/**"]), ["a.js", "b.js"]);
        // The other globs still count.
        assert_eq!(found(&root, &["proj/**", "proj/src/gen"]), ["a.js"]);
        assert!(found(&root, &["proj/src/**"]).is_empty());
        // A file given by name outside the working directory.
        assert!(found(&root.join("a.js"), &["proj/**"]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_given_by_its_absolute_name_is_seen_from_the_working_directory() {
        // Cargo runs the tests in the folder of the crate.
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let above = here.file_name().unwrap().to_str().unwrap();
        let relative = PathBuf::from("tests/fixtures/walker/subdir_a/file1.js");
        for path in [here.join(&relative), relative] {
            let config = |glob: String| WalkConfig {
                paths: vec![path.clone()],
                ignore_patterns: vec![glob],
                ..Default::default()
            };
            assert_eq!(names(&config(format!("{above}/**"))), ["file1.js"]);
            assert!(names(&config("tests/**".into())).is_empty(), "{path:?}");
        }
    }

    #[test]
    fn an_ignore_glob_that_names_a_folder_leaves_out_its_files() {
        // Cargo runs the tests in the folder of the crate.
        let relative = PathBuf::from("tests/fixtures/walker");
        for root in [relative, std::fs::canonicalize(fixtures()).unwrap()] {
            for glob in [
                "subdir_a",
                "subdir_a/",
                "**/subdir_a",
                "tests/fixtures/walker/subdir_a",
                "./tests/fixtures/walker/subdir_a/**",
            ] {
                let config = WalkConfig {
                    paths: vec![root.clone()],
                    ignore_patterns: vec![glob.to_string()],
                    ..Default::default()
                };
                assert_eq!(names(&config), ["file3.py"], "{glob} in {root:?}");
                let file = std::fs::canonicalize(&root)
                    .unwrap()
                    .join("subdir_a/file1.js");
                assert!(take_files([&file], &config).is_empty(), "{glob}: one file");
            }
        }
    }

    #[test]
    fn an_ignored_folder_counts_the_same_for_a_relative_and_an_absolute_path() {
        // The scan path lies inside the folder: `fixtures` is above it, but
        // below the working directory.
        let relative = PathBuf::from("tests/fixtures/walker/subdir_a/file1.js");
        let absolute = std::fs::canonicalize(&relative).unwrap();
        for path in [&relative, &absolute] {
            let config = WalkConfig {
                paths: vec![path.clone()],
                ignore_patterns: vec!["fixtures".to_string()],
                ..Default::default()
            };
            assert!(names(&config).is_empty(), "{path:?}");
            // As `--changed-only` asks, with canonical paths.
            assert!(take_files([&absolute], &config).is_empty(), "{path:?}");
        }
    }

    #[test]
    fn a_folder_left_again_with_dots_is_not_an_ignored_folder() {
        let path = "src/../tests/fixtures/walker/subdir_a/file1.js";
        let config = WalkConfig {
            paths: vec![PathBuf::from(path)],
            ignore_patterns: vec!["src".to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["file1.js"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_ignored_folder_counts_for_a_path_through_a_link() {
        // The absolute path does not start with the canonical working
        // directory, as a `C:/` path on Windows does not.
        let dir = temp_dir("ignored-through-link");
        let link = dir.join("link");
        std::os::unix::fs::symlink(env!("CARGO_MANIFEST_DIR"), &link).unwrap();
        let config = WalkConfig {
            paths: vec![link.join("tests/fixtures/walker/subdir_a/file1.js")],
            ignore_patterns: vec!["fixtures".to_string()],
            ..Default::default()
        };
        assert!(names(&config).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_scanned_by_name_is_not_an_ignored_folder() {
        let folder = PathBuf::from("tests/fixtures/walker/subdir_a");
        let parent = PathBuf::from("tests/fixtures/walker");
        let absolute = std::fs::canonicalize(&folder).unwrap();
        let file = absolute.join("file1.js");
        for (paths, glob) in [
            (vec![folder.clone()], "subdir_a"),
            (vec![folder.clone()], "fixtures"),
            (vec![absolute.clone()], "subdir_a"),
            (vec![absolute.clone()], "tests/fixtures/walker/subdir_a"),
            // The folder is left out below its parent, and scanned by name.
            (vec![parent, folder], "subdir_a"),
        ] {
            let config = WalkConfig {
                paths,
                ignore_patterns: vec![glob.to_string()],
                ..Default::default()
            };
            let names = names(&config);
            assert!(names.contains(&"file1.js".to_string()), "{config:?}");
            // As `--changed-only` asks.
            assert_eq!(take_files([&file], &config).len(), 1, "{config:?}");
        }
    }

    #[test]
    fn an_absolute_ignore_glob_that_names_a_folder_leaves_out_its_files() {
        let dir = temp_dir("ignored-absolute-folder");
        write(&dir, "a.js", "let a = 1;\n");
        write(&dir, "gen/b.js", "let b = 1;\n");
        for glob in [dir.join("gen"), dir.join("gen/")] {
            let config = WalkConfig {
                paths: vec![dir.clone()],
                ignore_patterns: vec![glob.to_str().unwrap().to_string()],
                ..Default::default()
            };
            assert_eq!(names(&config), ["a.js"], "{glob:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_absolute_ignore_glob_sees_a_relative_and_a_canonical_path() {
        // Cargo runs the tests in the folder of the crate. On Windows its
        // path is `C:\...`, and a canonical one `\\?\C:\...`.
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walker");
        let root = PathBuf::from("tests/fixtures/walker");
        let file = std::fs::canonicalize(root.join("subdir_a/file1.js")).unwrap();
        for glob in ["subdir_a", "subdir_a/", "subdir_a/**", "*_a"] {
            let config = WalkConfig {
                paths: vec![root.clone()],
                ignore_patterns: vec![here.join(glob).to_str().unwrap().to_string()],
                ..Default::default()
            };
            assert_eq!(names(&config), ["file3.py"], "{glob}");
            // As `--changed-only` asks.
            assert!(take_files([&file], &config).is_empty(), "{glob}: one file");
        }
        // A glob over everything around the scan path is not about it.
        let config = WalkConfig {
            paths: vec![root.clone()],
            ignore_patterns: vec![format!("{}/**", env!("CARGO_MANIFEST_DIR"))],
            ..Default::default()
        };
        assert_eq!(names(&config).len(), 3);
        // A folder scanned by name stays.
        let config = WalkConfig {
            paths: vec![root.join("subdir_a")],
            ignore_patterns: vec![here.join("subdir_a").to_str().unwrap().to_string()],
            ..Default::default()
        };
        assert_eq!(take_files([&file], &config).len(), 1);
        assert!(names(&config).contains(&"file1.js".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_ignore_glob_can_name_a_folder_through_a_link() {
        // `$PWD` in a linked folder, as `/tmp` is on macOS.
        let dir = temp_dir("ignored-absolute-link");
        let link = dir.join("link");
        std::os::unix::fs::symlink(env!("CARGO_MANIFEST_DIR"), &link).unwrap();
        let glob = link.join("tests/fixtures/walker/subdir_a");
        let config = WalkConfig {
            paths: vec![PathBuf::from("tests/fixtures/walker")],
            ignore_patterns: vec![glob.to_str().unwrap().to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["file3.py"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_ignore_glob_of_a_link_keeps_the_folder_it_points_to() {
        let dir = temp_dir("ignored-absolute-link-itself");
        write(&dir, "v3/a.js", "let a = 1;\n");
        write(&dir, "b.js", "let b = 1;\n");
        std::os::unix::fs::symlink(dir.join("v3"), dir.join("latest")).unwrap();
        std::os::unix::fs::symlink(dir.join("b.js"), dir.join("c.js")).unwrap();
        for link in ["latest", "c.js"] {
            let config = WalkConfig {
                paths: vec![dir.clone()],
                ignore_patterns: vec![dir.join(link).to_str().unwrap().to_string()],
                ..Default::default()
            };
            let mut found = names(&config);
            found.sort();
            assert_eq!(found, ["a.js", "b.js"], "{link}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_wildcard_glob_can_start_with_a_link() {
        // `--absolute` scans `/private/tmp/...` while the glob says `/tmp/...`.
        let dir = temp_dir("ignored-wildcard-link");
        write(&dir, "real/src/a.js", "let a = 1;\n");
        write(&dir, "real/src/gen/b.js", "let b = 1;\n");
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        let root = std::fs::canonicalize(dir.join("real/src")).unwrap();
        for glob in ["link/src/gen/**", "link/src/g*/**", "link/src/gen/*.js"] {
            let config = WalkConfig {
                paths: vec![root.clone()],
                ignore_patterns: vec![dir.join(glob).to_str().unwrap().to_string()],
                ..Default::default()
            };
            assert_eq!(names(&config), ["a.js"], "{glob}");
        }
        // The link itself is not the folder it points to.
        let config = WalkConfig {
            paths: vec![dir.clone()],
            ignore_patterns: vec![dir.join("link/**").to_str().unwrap().to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["a.js", "b.js"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_glob_sees_the_link_a_file_was_named_through() {
        // Its folders are not as many as those of the file it leads to.
        let dir = temp_dir("ignored-named-through-link");
        let link = dir.join("x/link");
        std::fs::create_dir_all(dir.join("x")).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        std::os::unix::fs::symlink(src, &link).unwrap();
        for glob in [dir.join("x"), link.clone(), link.join("**")] {
            let config = WalkConfig {
                paths: vec![link.join("walker.rs")],
                ignore_patterns: vec![glob.to_str().unwrap().to_string()],
                ..Default::default()
            };
            assert!(names(&config).is_empty(), "{glob:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_ignore_glob_leaves_out_nothing() {
        for glob in ["", "/", "./"] {
            let config = WalkConfig {
                paths: vec![PathBuf::from("tests/fixtures/walker")],
                ignore_patterns: vec![glob.to_string()],
                ..Default::default()
            };
            assert_eq!(names(&config).len(), 3, "{glob:?}");
        }
    }

    #[test]
    fn a_folder_above_the_scan_root_is_not_an_ignored_folder() {
        let dir = temp_dir("ignored-name-above-root");
        let root = dir.join("build/src");
        write(&root, "a.js", "let a = 1;\n");
        write(&root, "build/b.js", "let b = 1;\n");
        let config = WalkConfig {
            paths: vec![root],
            ignore_patterns: vec!["build".to_string()],
            ..Default::default()
        };
        assert_eq!(names(&config), ["a.js"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pattern_with_absolute_path_matches_relative_subdirs() {
        // Issue #811: a relative pattern must match under an absolute root,
        // whose walked paths are absolute.
        let config = WalkConfig {
            paths: vec![std::fs::canonicalize(fixtures()).unwrap()],
            pattern: Some("subdir_a/**/*.js".to_string()),
            ..Default::default()
        };
        assert_eq!(names(&config), ["file1.js"]);
    }

    #[test]
    fn an_absolute_pattern_matches_the_full_path() {
        let root = std::fs::canonicalize(fixtures()).unwrap();
        let pattern = format!("{}/subdir_b/*.py", root.display());
        let config = WalkConfig {
            paths: vec![root],
            pattern: Some(pattern),
            ..Default::default()
        };
        assert_eq!(names(&config), ["file3.py"]);
    }

    #[test]
    fn pattern_star_dot_ts_matches_at_any_depth() {
        let config = WalkConfig {
            paths: vec![fixtures()],
            pattern: Some("*.ts".to_string()),
            ..Default::default()
        };
        assert_eq!(names(&config), ["file2.ts"]);
    }

    #[test]
    fn custom_extensions_and_file_names_map_to_formats() {
        let dir = temp_dir("custom-formats");
        write(&dir, "page.vuex", "let x = 1;\n");
        write(
            &dir,
            "Tiltfile",
            "load('ext://restart_process', 'docker_build')\n",
        );
        write(&dir, "plain.js", "let y = 2;\n");
        let config = WalkConfig {
            paths: vec![dir.clone()],
            formats_exts: HashMap::from([("javascript".to_string(), vec!["vuex".to_string()])]),
            formats_names: HashMap::from([("python".to_string(), vec!["Tiltfile".to_string()])]),
            ..Default::default()
        };
        assert_eq!(
            names_and_formats(&config),
            pairs(&[
                ("Tiltfile", "python"),
                ("page.vuex", "javascript"),
                ("plain.js", "javascript"),
            ])
        );
        // A format filter applies to the custom mappings too.
        let config = WalkConfig {
            extensions: vec!["python".to_string()],
            ..config
        };
        assert_eq!(names(&config), ["Tiltfile"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conventional_file_names_are_recognised_without_a_mapping() {
        let dir = temp_dir("file-names");
        write(&dir, "Makefile", "all:\n\techo all\n");
        write(&dir, "Dockerfile", "FROM alpine:3.20\n");
        write(&dir, "go.mod", "module example.com/demo\n");
        write(&dir, "CMakeLists.txt", "project(demo)\n");
        write(&dir, "notes.txt", "plain text\n");
        write(&dir, "lib.ex", "defmodule Demo do\nend\n");
        let config = WalkConfig {
            paths: vec![dir.clone()],
            ..Default::default()
        };
        assert_eq!(
            names_and_formats(&config),
            pairs(&[
                ("CMakeLists.txt", "cmake"),
                ("Dockerfile", "docker"),
                ("Makefile", "makefile"),
                ("go.mod", "go-module"),
                ("lib.ex", "elixir"),
                ("notes.txt", "txt"),
            ])
        );

        // The user's mapping wins over the built-in one.
        let mapped = WalkConfig {
            formats_names: HashMap::from([("txt".to_string(), vec!["CMakeLists.txt".to_string()])]),
            ..config.clone()
        };
        assert!(
            names_and_formats(&mapped).contains(&("CMakeLists.txt".to_string(), "txt".to_string()))
        );
        // Also when the format filter leaves the user's format out: the file
        // is skipped, not detected by its built-in name.
        let filtered = WalkConfig {
            extensions: vec!["cmake".to_string()],
            ..mapped
        };
        assert!(names_and_formats(&filtered).is_empty());

        // A file named on the command line, and one a change list hands
        // over, resolve the same way as a walked one.
        let one = WalkConfig {
            paths: vec![dir.join("Dockerfile")],
            ..Default::default()
        };
        assert_eq!(names_and_formats(&one), pairs(&[("Dockerfile", "docker")]));
        let root = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(
            accepts(&root.join("Makefile"), &root, &config).as_deref(),
            Some("makefile")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_git_folder_is_left_out() {
        let dir = temp_dir("git-folder");
        let hook = write(
            &dir,
            ".git/hooks/pre-commit.sample",
            "#!/bin/sh\nexec git diff-index --check HEAD --\n",
        );
        write(&dir, ".github/deploy", "#!/bin/sh\necho deploy\n");
        let config = WalkConfig {
            paths: vec![dir.clone()],
            ..Default::default()
        };
        assert_eq!(names_and_formats(&config), pairs(&[("deploy", "bash")]));
        let root = std::fs::canonicalize(&dir).unwrap();
        let hook = root.join(hook.strip_prefix(&dir).unwrap());
        assert_eq!(accepts(&hook, &root, &config), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_without_extension_is_recognised_by_its_shebang() {
        let dir = temp_dir("shebang");
        write(&dir, "deploy", "#!/usr/bin/env python3\nprint('hi')\n");
        write(&dir, "notes", "just some text\n");
        let found = names_and_formats(&WalkConfig {
            paths: vec![dir.clone()],
            ..Default::default()
        });
        assert_eq!(found, pairs(&[("deploy", "python")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepts_answers_as_the_walk_does() {
        let dir = temp_dir("accepts");
        write(&dir, ".ignore", "generated/\n");
        let app = write(&dir, "src/app.ts", "let x = 1;\n");
        let gen_file = write(&dir, "generated/out.ts", "let x = 1;\n");
        let big = write(&dir, "src/big.ts", &"let x = 1;\n".repeat(50));
        let root = std::fs::canonicalize(&dir).unwrap();
        let at = |p: &Path| root.join(p.strip_prefix(&dir).unwrap());
        let config = WalkConfig {
            max_size: Some(100),
            ..Default::default()
        };

        assert_eq!(
            accepts(&at(&app), &root, &config).as_deref(),
            Some("typescript")
        );
        assert_eq!(
            accepts(&at(&gen_file), &root, &config),
            None,
            "an .ignore file"
        );
        assert_eq!(accepts(&at(&big), &root, &config), None, "over max_size");
        assert_eq!(
            accepts(&root.join("README"), &root, &config),
            None,
            "no format"
        );
        // A file the editor has open but which is not on disk yet.
        assert_eq!(
            accepts(&root.join("src/new.ts"), &root, &config).as_deref(),
            Some("typescript")
        );

        let only_js = WalkConfig {
            pattern: Some("*.js".to_string()),
            ..Default::default()
        };
        assert_eq!(accepts(&at(&app), &root, &only_js), None, "pattern");
        let ignore_src = WalkConfig {
            ignore_patterns: vec!["src/**".to_string()],
            ..Default::default()
        };
        assert_eq!(accepts(&at(&app), &root, &ignore_src), None, "--ignore");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_of_a_tree_is_matched_where_the_tree_is() {
        // A commit checked out under a `tmp` folder: `**/tmp/**` is meant
        // for the project's own tmp folders, not for where the copy lives.
        let dir = temp_dir("match-as");
        let copy = dir.join("tmp/copy/src");
        write(&copy, "a.js", "let a = 1;\n");
        write(&copy, "skip/b.js", "let b = 1;\n");
        // The tree the copy stands for, away from any tmp folder; only its
        // path counts.
        let tree = PathBuf::from(if cfg!(windows) {
            "C:/project/src"
        } else {
            "/project/src"
        });
        let tree_skip = format!("{}/skip/**", tree.to_string_lossy());
        let config = |match_as: Vec<PathBuf>| WalkConfig {
            paths: vec![copy.clone()],
            ignore_patterns: vec!["**/tmp/**".to_string(), tree_skip.clone()],
            match_as,
            ..Default::default()
        };
        assert_eq!(
            names(&config(vec![])),
            ["a.js", "b.js"],
            "a tmp folder above the copy is not one of its folders"
        );
        assert_eq!(
            names(&config(vec![tree.clone()])),
            ["a.js"],
            "matched as the tree, where skip/ is ignored"
        );
        let pattern = |match_as| WalkConfig {
            pattern: Some(format!("{}/skip/*.js", tree.to_string_lossy())),
            ignore_patterns: vec![],
            ..config(match_as)
        };
        assert!(names(&pattern(vec![])).is_empty());
        assert_eq!(
            names(&pattern(vec![tree.clone()])),
            ["b.js"],
            "--pattern too"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn walk_is_deterministic_across_repeated_runs() {
        let dir = temp_dir("deterministic-walk");
        for i in 0..24 {
            let sub = match i % 3 {
                0 => "a",
                1 => "b",
                _ => "c",
            };
            write(&dir, &format!("{sub}/file_{i:02}.py"), "def f(): pass\n");
        }
        let config = WalkConfig {
            paths: vec![dir.clone()],
            ..Default::default()
        };
        let baseline: Vec<PathBuf> = walk(&config).into_iter().map(|f| f.path).collect();
        assert_eq!(baseline.len(), 24);
        assert!(baseline.windows(2).all(|w| w[0] <= w[1]));
        for run in 0..20 {
            let current: Vec<PathBuf> = walk(&config).into_iter().map(|f| f.path).collect();
            assert_eq!(current, baseline, "walk order drifted on run {run}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
