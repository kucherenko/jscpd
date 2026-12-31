// paths.rs — shared source-id path helpers.
//
// Source ids may carry a `:format` suffix (multi-format files, e.g.
// `README.md:javascript`) and, since scan-root relativization, fragments may
// store their scan root separately in `Fragment.source_root`. These helpers
// are the single source of truth for turning a fragment back into a real
// filesystem path; cpd-finder (blame) and cpd-reporter both rely on them.

use crate::models::Fragment;
use std::path::PathBuf;

/// Strip a `:format` suffix from a source id so it can be used as a real path.
///
/// Format-qualified IDs look like `README.md:javascript`. A bare colon inside
/// a Windows drive letter (`C:\…`) or after a path separator is NOT a format
/// suffix. Neither is one in the name of a folder or a file (`src:gen/a.js`,
/// `a:b.js`): format names have no path separator and no dot.
pub fn clean_source_id(source_id: &str) -> &str {
    match source_id.rfind(':') {
        Some(pos) if pos > 0 => {
            let bytes = source_id.as_bytes();
            let before = bytes[pos - 1];
            // A colon right after a single drive letter (e.g. `C:`) or after
            // a path separator (`/`, `\`) is structural, not a format suffix.
            if pos == 1 && before.is_ascii_alphabetic() {
                return source_id;
            }
            if before == b'/' || before == b'\\' {
                return source_id;
            }
            // The separator also keeps the drive of a Windows verbatim path
            // (`\\?\C:\...`), the dot the extension of `a:b.js`.
            if source_id[pos + 1..].contains(['/', '\\', '.']) {
                return source_id;
            }
            &source_id[..pos]
        }
        _ => source_id,
    }
}

/// Resolve a fragment's filesystem path by joining `source_root` (if set) with
/// the cleaned `source_id`. Falls back to the bare `source_id` when no root is
/// stored (absolute paths, `--absolute` mode, or legacy data).
pub fn resolve_fragment_path(fragment: &Fragment) -> String {
    let clean = clean_source_id(&fragment.source_id);
    match &fragment.source_root {
        Some(root) => {
            let joined = std::path::Path::new(root).join(clean);
            joined.to_string_lossy().into_owned()
        }
        None => clean.to_string(),
    }
}

/// The deepest folder that holds every root; none for roots on two drives.
pub fn common_ancestor(roots: &[PathBuf]) -> Option<PathBuf> {
    let (first, rest) = roots.split_first()?;
    let mut common = first.clone();
    for root in rest {
        while !root.starts_with(&common) {
            if !common.pop() {
                return None;
            }
        }
    }
    Some(common)
}

/// `base` when report paths can start there: a scan path lies inside it and
/// none is a folder above it. A scan of `..` has files on both sides of the
/// working directory, and `tools/src/a.ts` cut to `src/a.ts` would read as
/// the `src/a.ts` next to `tools`. No scan paths mean the working directory.
pub fn report_base(base: PathBuf, scan_paths: &[PathBuf]) -> Option<PathBuf> {
    let default = [PathBuf::from(".")];
    let paths: Vec<PathBuf> = match scan_paths {
        [] => &default,
        _ => scan_paths,
    }
    .iter()
    .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
    .collect();
    let above = |p: &PathBuf| *p != base && base.starts_with(p);
    (paths.iter().any(|p| p.starts_with(&base)) && !paths.iter().any(above)).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Location;

    #[test]
    fn several_roots_show_paths_from_the_folder_that_holds_them() {
        let roots =
            |paths: &[&str]| common_ancestor(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(roots(&["/p/dir-a", "/p/dir-b"]), Some(PathBuf::from("/p")));
        assert_eq!(roots(&["/p", "/p/src"]), Some(PathBuf::from("/p")));
        assert_eq!(roots(&["/p/src"]), Some(PathBuf::from("/p/src")));
        assert_eq!(roots(&["/a/x", "/b/y"]), Some(PathBuf::from("/")));
        assert_eq!(roots(&[]), None);
    }

    fn frag(source_id: &str, source_root: Option<&str>) -> Fragment {
        let loc = Location {
            line: 1,
            column: 0,
            offset: 0,
        };
        Fragment {
            source_id: source_id.to_string(),
            source_root: source_root.map(str::to_string),
            start: loc.clone(),
            end: loc,
            range: [0, 0],
            blame: None,
        }
    }

    #[test]
    fn clean_source_id_strips_format_suffix() {
        assert_eq!(clean_source_id("README.md:javascript"), "README.md");
    }

    #[test]
    fn clean_source_id_preserves_bare_path() {
        assert_eq!(clean_source_id("src/a.js"), "src/a.js");
    }

    #[test]
    fn clean_source_id_preserves_colon_in_file_name() {
        assert_eq!(clean_source_id("src/a:b.js"), "src/a:b.js");
        assert_eq!(clean_source_id("src/a:b.md:c-header"), "src/a:b.md");
    }

    #[test]
    fn clean_source_id_preserves_colon_in_directory_name() {
        assert_eq!(clean_source_id("src:generated/a.rs"), "src:generated/a.rs");
        assert_eq!(
            clean_source_id("src:generated/doc.md:javascript"),
            "src:generated/doc.md"
        );
        let expected = std::path::Path::new("/repo")
            .join("src:generated/a.rs")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            resolve_fragment_path(&frag("src:generated/a.rs", Some("/repo"))),
            expected
        );
    }

    #[test]
    fn clean_source_id_preserves_windows_drive() {
        assert_eq!(clean_source_id(r"C:\scan\a.rs"), r"C:\scan\a.rs");
    }

    #[test]
    fn clean_source_id_strips_format_from_windows_path() {
        assert_eq!(clean_source_id(r"C:\scan\a.md:javascript"), r"C:\scan\a.md");
    }

    #[test]
    fn clean_source_id_preserves_windows_verbatim_path() {
        // std::fs::canonicalize on Windows returns verbatim paths whose drive
        // colon sits at position 5; it must not be mistaken for a format
        // suffix (which truncated the id to `\\?\C` and broke every snippet
        // read behind --baseline-from-ref).
        assert_eq!(clean_source_id(r"\\?\C:\scan\a.rs"), r"\\?\C:\scan\a.rs");
    }

    #[test]
    fn clean_source_id_strips_format_from_windows_verbatim_path() {
        assert_eq!(
            clean_source_id(r"\\?\C:\scan\a.md:javascript"),
            r"\\?\C:\scan\a.md"
        );
    }

    #[test]
    fn resolve_fragment_path_joins_root() {
        // Build the expectation via Path::join too: on Windows the joined
        // separator is a backslash, so a hardcoded "/project/src/a.js" fails.
        let expected = std::path::Path::new("/project")
            .join("src/a.js")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            resolve_fragment_path(&frag("src/a.js", Some("/project"))),
            expected
        );
    }

    #[test]
    fn resolve_fragment_path_falls_back_to_source_id() {
        assert_eq!(
            resolve_fragment_path(&frag("/absolute/path/a.js", None)),
            "/absolute/path/a.js"
        );
    }

    #[test]
    fn resolve_fragment_path_cleans_format_suffix() {
        let expected = std::path::Path::new("/repo")
            .join("doc.md")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            resolve_fragment_path(&frag("doc.md:javascript", Some("/repo"))),
            expected
        );
    }
}
