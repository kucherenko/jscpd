// workers.rs — Default worker thread resolution with Linux container cgroup CPU quota support.

use std::sync::OnceLock;

/// Resolve the default worker thread count for this process.
///
/// Uses `RAYON_NUM_THREADS` (when set to a positive integer), falling back to
/// deprecated `RAYON_RS_NUM_CPUS`, or `std::thread::available_parallelism()`,
/// capped by the Linux container's cgroup v2 (`cpu.max`) or cgroup v1
/// (`cpu.cfs_quota_us` / `cpu.cfs_period_us`) CPU quota when present, always
/// returning at least `1`.
///
/// Cached for the process lifetime via `OnceLock`.
pub fn default_workers() -> usize {
    static DEFAULT_WORKERS: OnceLock<usize> = OnceLock::new();
    *DEFAULT_WORKERS.get_or_init(|| {
        let rayon_env = std::env::var("RAYON_NUM_THREADS").ok();
        let rayon_legacy_env = std::env::var("RAYON_RS_NUM_CPUS").ok();
        resolve_auto_workers_with_env(
            host_parallelism(),
            rayon_env.as_deref(),
            rayon_legacy_env.as_deref(),
            detect_cgroup_cpu_quota(),
        )
    })
}

/// Resolve the worker count from an optional explicit `--workers` override.
///
/// Positive explicit values take precedence over `RAYON_NUM_THREADS`,
/// `RAYON_RS_NUM_CPUS`, host parallelism, and cgroup quota. `None` and
/// `Some(0)` resolve to [`default_workers()`] (preserving Rayon's `0 => auto`
/// semantics).
pub fn resolve_workers(workers: Option<usize>) -> usize {
    match workers {
        Some(0) | None => default_workers(),
        Some(n) => n,
    }
}

/// Parse `RAYON_NUM_THREADS` and lower-priority deprecated `RAYON_RS_NUM_CPUS`
/// using Rayon's direct `str::parse::<usize>()` semantics: positive integers
/// override the base count; `RAYON_NUM_THREADS=0` explicitly selects automatic
/// resolution; negative, whitespace-padded, malformed, or overflowing values
/// fall through.
fn parse_rayon_env(
    rayon_num_threads: Option<&str>,
    rayon_rs_num_cpus: Option<&str>,
) -> Option<usize> {
    if let Some(raw) = rayon_num_threads
        && let Ok(n) = raw.parse::<usize>()
    {
        return (n > 0).then_some(n);
    }
    if let Some(raw) = rayon_rs_num_cpus
        && let Ok(n) = raw.parse::<usize>()
    {
        return (n > 0).then_some(n);
    }
    None
}

/// Pure automatic worker resolution including `RAYON_NUM_THREADS` and
/// `RAYON_RS_NUM_CPUS`.
fn resolve_auto_workers_with_env(
    host_cpus: usize,
    rayon_num_threads: Option<&str>,
    rayon_rs_num_cpus: Option<&str>,
    cgroup_cpus: Option<usize>,
) -> usize {
    let base = parse_rayon_env(rayon_num_threads, rayon_rs_num_cpus).unwrap_or(host_cpus);
    effective_workers(base, cgroup_cpus)
}

/// Cap host CPU count by an optional container CPU quota, returning at least `1`.
fn effective_workers(host_cpus: usize, cgroup_cpus: Option<usize>) -> usize {
    let host = host_cpus.max(1);
    match cgroup_cpus {
        Some(quota) => host.min(quota.max(1)),
        None => host,
    }
}

fn host_parallelism() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

#[cfg(target_os = "linux")]
fn detect_cgroup_cpu_quota() -> Option<usize> {
    cgroup::detect_linux()
}

#[cfg(not(target_os = "linux"))]
fn detect_cgroup_cpu_quota() -> Option<usize> {
    None
}

#[cfg(any(target_os = "linux", test))]
mod cgroup {
    use std::path::{Path, PathBuf};

    #[cfg(target_os = "linux")]
    pub(super) fn detect_linux() -> Option<usize> {
        let proc_cgroup = match std::fs::read("/proc/self/cgroup") {
            Ok(contents) => contents,
            Err(_) => {
                // Restricted environments without /proc: still probe standard mount points.
                return detect_cgroup_quota_from_proc_bytes(b"0::/\n1:cpu,cpuacct:/\n", b"", None);
            }
        };
        let proc_mountinfo = std::fs::read("/proc/self/mountinfo").unwrap_or_default();
        detect_cgroup_quota_from_proc_bytes(&proc_cgroup, &proc_mountinfo, None)
    }

    fn quota_to_cpus(quota: u64, period: u64) -> Option<usize> {
        if quota == 0 || period == 0 {
            return None;
        }
        let cpus = quota.div_ceil(period);
        Some(usize::try_from(cpus).unwrap_or(usize::MAX).max(1))
    }

    /// Parse a cgroup v2 `cpu.max` file (`"<quota> <period>"` or `"max <period>"`).
    pub(super) fn parse_cgroup_v2_cpu_max(contents: &str) -> Option<usize> {
        let mut parts = contents.split_whitespace();
        let quota_str = parts.next()?;
        let period_str = parts.next()?;
        if parts.next().is_some() || quota_str == "max" {
            return None;
        }
        let quota: u64 = quota_str.parse().ok()?;
        let period: u64 = period_str.parse().ok()?;
        quota_to_cpus(quota, period)
    }

    /// Parse cgroup v1 `cpu.cfs_quota_us` and `cpu.cfs_period_us` files.
    pub(super) fn parse_cgroup_v1_cpu_quota(
        quota_contents: &str,
        period_contents: &str,
    ) -> Option<usize> {
        let quota: i64 = quota_contents.trim().parse().ok()?;
        if quota <= 0 {
            return None;
        }
        let period: u64 = period_contents.trim().parse().ok()?;
        quota_to_cpus(quota as u64, period)
    }

    #[derive(Debug, Default, PartialEq, Eq)]
    pub(super) struct CgroupPaths {
        pub(super) v2: Option<Vec<u8>>,
        pub(super) v1_cpu: Option<Vec<u8>>,
    }

    pub(super) fn parse_proc_cgroup_bytes(contents: &[u8]) -> CgroupPaths {
        let mut paths = CgroupPaths::default();
        for line in contents.split(|&b| b == b'\n') {
            if line.is_empty() {
                continue;
            }
            let mut fields = line.splitn(3, |&b| b == b':');
            let (Some(hierarchy), Some(controllers), Some(path)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if hierarchy == b"0" && controllers.is_empty() {
                paths.v2 = Some(path.to_vec());
            } else if controllers.split(|&b| b == b',').any(|c| c == b"cpu") {
                paths.v1_cpu = Some(path.to_vec());
            }
        }
        paths
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct CgroupMount {
        root: Vec<u8>,
        mount_point: Vec<u8>,
    }

    #[derive(Debug, Default, PartialEq, Eq)]
    struct CgroupMounts {
        v2: Vec<CgroupMount>,
        v1_cpu: Vec<CgroupMount>,
    }

    fn unescape_mountinfo_path_bytes(raw: &[u8]) -> Vec<u8> {
        if !raw.contains(&b'\\') {
            return raw.to_vec();
        }
        let mut out = Vec::with_capacity(raw.len());
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'\\'
                && i + 3 < raw.len()
                && raw[i + 1..i + 4].iter().all(|b| (b'0'..=b'7').contains(b))
            {
                let val = u16::from(raw[i + 1] - b'0') * 64
                    + u16::from(raw[i + 2] - b'0') * 8
                    + u16::from(raw[i + 3] - b'0');
                if let Ok(byte) = u8::try_from(val) {
                    out.push(byte);
                    i += 4;
                    continue;
                }
            }
            out.push(raw[i]);
            i += 1;
        }
        out
    }

    fn split_once_bytes<'a>(haystack: &'a [u8], needle: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
        let pos = haystack.windows(needle.len()).position(|w| w == needle)?;
        Some((&haystack[..pos], &haystack[pos + needle.len()..]))
    }

    fn split_ascii_ws(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
        bytes
            .split(|b| matches!(b, b' ' | b'\t'))
            .filter(|s| !s.is_empty())
    }

    fn parse_proc_mountinfo_bytes(contents: &[u8]) -> CgroupMounts {
        let mut mounts = CgroupMounts::default();
        for line in contents.split(|&b| b == b'\n') {
            let Some((pre, post)) = split_once_bytes(line, b" - ") else {
                continue;
            };
            let mut pre_fields = split_ascii_ws(pre);
            let (Some(_id), Some(_parent), Some(_dev), Some(root_raw), Some(mp_raw)) = (
                pre_fields.next(),
                pre_fields.next(),
                pre_fields.next(),
                pre_fields.next(),
                pre_fields.next(),
            ) else {
                continue;
            };
            let mut post_fields = split_ascii_ws(post);
            let (Some(fs_type), Some(_source)) = (post_fields.next(), post_fields.next()) else {
                continue;
            };
            let super_opts = post_fields.next().unwrap_or(b"");

            if fs_type == b"cgroup2" {
                mounts.v2.push(CgroupMount {
                    root: unescape_mountinfo_path_bytes(root_raw),
                    mount_point: unescape_mountinfo_path_bytes(mp_raw),
                });
            } else if fs_type == b"cgroup" && super_opts.split(|&b| b == b',').any(|o| o == b"cpu")
            {
                mounts.v1_cpu.push(CgroupMount {
                    root: unescape_mountinfo_path_bytes(root_raw),
                    mount_point: unescape_mountinfo_path_bytes(mp_raw),
                });
            }
        }
        mounts
    }

    fn trim_trailing_slashes(bytes: &[u8]) -> &[u8] {
        let mut end = bytes.len();
        while end > 0 && bytes[end - 1] == b'/' {
            end -= 1;
        }
        &bytes[..end]
    }

    fn trim_leading_slashes(bytes: &[u8]) -> &[u8] {
        let mut start = 0;
        while start < bytes.len() && bytes[start] == b'/' {
            start += 1;
        }
        &bytes[start..]
    }

    pub(super) fn strip_cgroup_prefix_bytes<'a>(
        cgroup_path: &'a [u8],
        mount_root: &[u8],
    ) -> Option<&'a [u8]> {
        let mount_root = trim_trailing_slashes(mount_root);
        let cgroup_trimmed = trim_trailing_slashes(cgroup_path);
        if mount_root.is_empty() {
            return Some(trim_leading_slashes(cgroup_trimmed));
        }
        if cgroup_trimmed == mount_root {
            return Some(b"");
        }
        let rest = cgroup_trimmed.strip_prefix(mount_root)?;
        rest.strip_prefix(b"/")
    }

    #[cfg(unix)]
    fn push_unix_segment(out: &mut PathBuf, seg: &[u8]) -> Option<()> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        out.push(OsStr::from_bytes(seg));
        Some(())
    }

    #[cfg(not(unix))]
    fn push_unix_segment(out: &mut PathBuf, seg: &[u8]) -> Option<()> {
        let s = std::str::from_utf8(seg).ok()?;
        if s.contains('\\') || s.contains(':') {
            return None;
        }
        out.push(s);
        Some(())
    }

    pub(super) fn join_relative_unix_bytes(base: &Path, rel: &[u8]) -> Option<PathBuf> {
        let mut out = base.to_path_buf();
        for seg in rel
            .split(|&b| b == b'/')
            .filter(|s| !s.is_empty() && *s != b".")
        {
            if seg == b".." {
                return None;
            }
            push_unix_segment(&mut out, seg)?;
        }
        Some(out)
    }

    fn mount_dir_on_fs(mount_point: &[u8], fs_prefix: Option<&Path>) -> Option<PathBuf> {
        match fs_prefix {
            Some(prefix) => join_relative_unix_bytes(prefix, trim_leading_slashes(mount_point)),
            None => {
                #[cfg(unix)]
                {
                    use std::ffi::OsStr;
                    use std::os::unix::ffi::OsStrExt;
                    Some(PathBuf::from(OsStr::from_bytes(mount_point)))
                }
                #[cfg(not(unix))]
                {
                    std::str::from_utf8(mount_point).ok().map(PathBuf::from)
                }
            }
        }
    }

    fn read_contained_file(dir: &Path, canon_mount: &Path, name: &str) -> Option<String> {
        let file_path = dir.join(name);
        let meta = std::fs::symlink_metadata(&file_path).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return None;
        }
        let canon_file = std::fs::canonicalize(&file_path).ok()?;
        if !canon_file.starts_with(canon_mount) {
            return None;
        }
        std::fs::read_to_string(&file_path).ok()
    }

    fn read_v2_dir_quota(dir: &Path, canon_mount: &Path) -> Option<usize> {
        let contents = read_contained_file(dir, canon_mount, "cpu.max")?;
        parse_cgroup_v2_cpu_max(&contents)
    }

    fn read_v1_dir_quota(dir: &Path, canon_mount: &Path) -> Option<usize> {
        let quota = read_contained_file(dir, canon_mount, "cpu.cfs_quota_us")?;
        let period = read_contained_file(dir, canon_mount, "cpu.cfs_period_us")?;
        parse_cgroup_v1_cpu_quota(&quota, &period)
    }

    fn walk_mount_quota(
        mount: &CgroupMount,
        cgroup_path: &[u8],
        fs_prefix: Option<&Path>,
        read_dir: fn(&Path, &Path) -> Option<usize>,
    ) -> Option<usize> {
        let rel = strip_cgroup_prefix_bytes(cgroup_path, &mount.root)?;
        let segments: Vec<&[u8]> = rel
            .split(|&b| b == b'/')
            .filter(|s| !s.is_empty() && *s != b".")
            .collect();
        // Validate all `..` components before descending so an earlier missing
        // directory cannot mask a later traversal segment.
        if segments.contains(&b"..".as_slice()) {
            return None;
        }

        let mount_dir = mount_dir_on_fs(&mount.mount_point, fs_prefix)?;
        let canon_mount = std::fs::canonicalize(&mount_dir).ok()?;

        // Walk down segment-by-segment checking symlink_metadata so we stop
        // before descending into a symlinked/unsafe cgroup directory while
        // preserving already-validated ancestors.
        let mut dirs = vec![mount_dir.clone()];
        let mut cur_dir = mount_dir;
        for seg in segments {
            push_unix_segment(&mut cur_dir, seg)?;
            let Ok(meta) = std::fs::symlink_metadata(&cur_dir) else {
                break;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                break;
            }
            let Ok(canon_dir) = std::fs::canonicalize(&cur_dir) else {
                break;
            };
            if !canon_dir.starts_with(&canon_mount) {
                break;
            }
            dirs.push(cur_dir.clone());
        }

        let mut best: Option<usize> = None;
        for dir in dirs.into_iter().rev() {
            if let Some(cpus) = read_dir(&dir, &canon_mount) {
                best = Some(best.map_or(cpus, |prev| prev.min(cpus)));
            }
        }
        best
    }

    fn min_opt(a: Option<usize>, b: Option<usize>) -> Option<usize> {
        match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        }
    }

    fn min_across_matching_mounts(
        mounts: &[CgroupMount],
        cgroup_path: &[u8],
        fs_prefix: Option<&Path>,
        read_dir: fn(&Path, &Path) -> Option<usize>,
    ) -> Option<usize> {
        // Check every matching mount for this hierarchy so a stricter ancestor quota
        // visible only through a broader mount (or when a specific mount is
        // unreadable) is never discarded.
        let mut best: Option<usize> = None;
        for mount in mounts {
            best = min_opt(
                best,
                walk_mount_quota(mount, cgroup_path, fs_prefix, read_dir),
            );
        }
        best
    }

    /// Detect the container CPU quota from raw `/proc/self/cgroup` and
    /// `/proc/self/mountinfo` bytes.
    ///
    /// When `fs_prefix` is `Some(root)`, mount points such as `/sys/fs/cgroup` are
    /// resolved relative to `root` so tests can run portably on any OS.
    pub(super) fn detect_cgroup_quota_from_proc_bytes(
        proc_cgroup: &[u8],
        proc_mountinfo: &[u8],
        fs_prefix: Option<&Path>,
    ) -> Option<usize> {
        let paths = parse_proc_cgroup_bytes(proc_cgroup);
        let has_mountinfo = proc_mountinfo
            .iter()
            .any(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'));
        let parsed_mounts = parse_proc_mountinfo_bytes(proc_mountinfo);

        let fallback_v2 = [CgroupMount {
            root: b"/".to_vec(),
            mount_point: b"/sys/fs/cgroup".to_vec(),
        }];
        let fallback_v1 = [
            CgroupMount {
                root: b"/".to_vec(),
                mount_point: b"/sys/fs/cgroup/cpu,cpuacct".to_vec(),
            },
            CgroupMount {
                root: b"/".to_vec(),
                mount_point: b"/sys/fs/cgroup/cpu".to_vec(),
            },
        ];

        let v2_mounts = if has_mountinfo {
            parsed_mounts.v2.as_slice()
        } else {
            &fallback_v2
        };
        let v1_mounts = if has_mountinfo {
            parsed_mounts.v1_cpu.as_slice()
        } else {
            &fallback_v1
        };

        let mut best: Option<usize> = None;
        if let Some(cg_path) = &paths.v2 {
            best = min_opt(
                best,
                min_across_matching_mounts(v2_mounts, cg_path, fs_prefix, read_v2_dir_quota),
            );
        }
        if let Some(cg_path) = &paths.v1_cpu {
            best = min_opt(
                best,
                min_across_matching_mounts(v1_mounts, cg_path, fs_prefix, read_v1_dir_quota),
            );
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::cgroup::*;
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "cpd-workers-test-{}-{}-{}",
                std::process::id(),
                label,
                id
            ));
            std::fs::create_dir_all(&root).expect("create temp dir");
            Self { root }
        }

        fn write(&self, rel: &str, contents: &str) {
            let path =
                join_relative_unix_bytes(&self.root, rel.as_bytes()).expect("valid rel path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create parent dir");
            }
            std::fs::write(path, contents).expect("write test file");
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn detect_str(
        proc_cgroup: &str,
        proc_mountinfo: &str,
        fs_prefix: Option<&Path>,
    ) -> Option<usize> {
        detect_cgroup_quota_from_proc_bytes(
            proc_cgroup.as_bytes(),
            proc_mountinfo.as_bytes(),
            fs_prefix,
        )
    }

    #[test]
    fn parse_cgroup_v2_valid_and_fractional() {
        assert_eq!(parse_cgroup_v2_cpu_max("200000 100000\n"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu_max("100000 100000\n"), Some(1));
        assert_eq!(parse_cgroup_v2_cpu_max("50000 100000\n"), Some(1));
        assert_eq!(parse_cgroup_v2_cpu_max("150000 100000\n"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu_max("1 100000"), Some(1));
    }

    #[test]
    fn parse_cgroup_v2_unlimited_and_malformed() {
        assert_eq!(parse_cgroup_v2_cpu_max("max 100000\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("200000 0\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("0 100000\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max(""), None);
        assert_eq!(parse_cgroup_v2_cpu_max("200000\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("abc 100000\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("-1 100000\n"), None);
        assert_eq!(parse_cgroup_v2_cpu_max("200000 100000 extra\n"), None);
    }

    #[test]
    fn parse_cgroup_v1_valid_unlimited_and_malformed() {
        assert_eq!(parse_cgroup_v1_cpu_quota("200000\n", "100000\n"), Some(2));
        assert_eq!(parse_cgroup_v1_cpu_quota("50000\n", "100000\n"), Some(1));
        assert_eq!(parse_cgroup_v1_cpu_quota("150000\n", "100000\n"), Some(2));
        assert_eq!(parse_cgroup_v1_cpu_quota("-1\n", "100000\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("-2\n", "100000\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("0\n", "100000\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("200000\n", "0\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("bad\n", "100000\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("200000\n", "bad\n"), None);
        assert_eq!(parse_cgroup_v1_cpu_quota("", "100000\n"), None);
    }

    #[test]
    fn rounding_and_overflow_table() {
        let base = 8;
        assert_eq!(parse_cgroup_v2_cpu_max("10000 100000"), Some(1));
        assert_eq!(parse_cgroup_v2_cpu_max("100000 100000"), Some(1));
        assert_eq!(parse_cgroup_v2_cpu_max("101000 100000"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu_max("150000 100000"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu_max("200000 100000"), Some(2));

        let huge = format!("{} 100000", u64::MAX);
        let expected_huge = usize::try_from(u64::MAX.div_ceil(100_000)).unwrap_or(usize::MAX);
        assert_eq!(parse_cgroup_v2_cpu_max(&huge), Some(expected_huge));

        assert_eq!(
            effective_workers(base, parse_cgroup_v2_cpu_max("10000 100000")),
            1
        );
        assert_eq!(
            effective_workers(base, parse_cgroup_v2_cpu_max("101000 100000")),
            2
        );
        assert_eq!(
            effective_workers(base, parse_cgroup_v2_cpu_max(&huge)),
            base
        );
    }

    #[test]
    fn rayon_env_vars_match_rayon_parsing_and_respect_cgroup_cap() {
        assert_eq!(parse_rayon_env(None, None), None);
        assert_eq!(parse_rayon_env(Some("0"), None), None);
        // RAYON_NUM_THREADS=0 explicitly means auto; does not fall back to RAYON_RS_NUM_CPUS.
        assert_eq!(parse_rayon_env(Some("0"), Some("4")), None);
        // Whitespace-padded env strings are invalid in Rayon's direct str::parse.
        assert_eq!(parse_rayon_env(Some(" 8 "), Some("2")), Some(2));
        assert_eq!(parse_rayon_env(Some("0 "), Some("3")), Some(3));
        assert_eq!(parse_rayon_env(None, Some(" 4 ")), None);
        assert_eq!(parse_rayon_env(Some("-2"), None), None);
        assert_eq!(parse_rayon_env(Some("abc"), None), None);
        assert_eq!(
            parse_rayon_env(Some("999999999999999999999999999999"), None),
            None
        );
        assert_eq!(parse_rayon_env(Some("4"), Some("2")), Some(4));
        assert_eq!(parse_rayon_env(None, Some("3")), Some(3));
        assert_eq!(parse_rayon_env(Some("bad"), Some("3")), Some(3));
        assert_eq!(parse_rayon_env(None, Some("0")), None);

        // RAYON_NUM_THREADS and RAYON_RS_NUM_CPUS override host count when uncapped,
        // but cannot exceed finite cgroup quota.
        assert_eq!(resolve_auto_workers_with_env(8, Some("4"), None, None), 4);
        assert_eq!(
            resolve_auto_workers_with_env(8, Some("6"), None, Some(2)),
            2
        );
        assert_eq!(
            resolve_auto_workers_with_env(8, Some("2"), None, Some(6)),
            2
        );
        assert_eq!(
            resolve_auto_workers_with_env(8, None, Some("6"), Some(2)),
            2
        );
        assert_eq!(resolve_auto_workers_with_env(8, None, Some("3"), None), 3);
        assert_eq!(
            resolve_auto_workers_with_env(8, Some("0"), Some("3"), Some(4)),
            4
        );
        assert_eq!(
            resolve_auto_workers_with_env(8, Some("bad"), Some("3"), Some(5)),
            3
        );

        // Production resolve_workers(): explicit positive N overrides default; 0 and None use default.
        assert_eq!(resolve_workers(Some(6)), 6);
        assert_eq!(resolve_workers(Some(1)), 1);
        assert_eq!(resolve_workers(Some(0)), default_workers());
        assert_eq!(resolve_workers(None), default_workers());
    }

    #[test]
    fn min_host_and_cgroup() {
        assert_eq!(effective_workers(16, Some(2)), 2);
        assert_eq!(effective_workers(4, Some(8)), 4);
        assert_eq!(effective_workers(16, None), 16);
        assert_eq!(effective_workers(0, None), 1);
    }

    #[test]
    fn proc_cgroup_does_not_confuse_cpuset_or_cpuacct_and_preserves_raw_bytes() {
        let cgroup = b"\
5:cpuset:/kubepods/pod1\n\
4:cpuacct:/other\n\
3:cpu,cpuacct:/kubepods/pod1/ctr1\n\
0::/user slice \t\r\n";
        let parsed = parse_proc_cgroup_bytes(cgroup);
        assert_eq!(parsed.v2.as_deref(), Some(b"/user slice \t\r".as_slice()));
        assert_eq!(
            parsed.v1_cpu.as_deref(),
            Some(b"/kubepods/pod1/ctr1".as_slice())
        );

        let cpuset_only = b"5:cpuset:/kubepods\n4:cpuacct:/kubepods\n";
        assert_eq!(parse_proc_cgroup_bytes(cpuset_only).v1_cpu, None);
    }

    #[test]
    fn end_to_end_cgroup_v2_mountinfo_and_ancestor_walk() {
        let tree = TempTree::new("v2-walk");
        // Stricter quota above mount_dir must NOT be read.
        tree.write("sys/fs/cpu.max", "100000 100000\n");
        tree.write("sys/fs/cgroup/cpu.max", "max 100000\n");
        tree.write("sys/fs/cgroup/kubepods.slice/cpu.max", "400000 100000\n");
        tree.write(
            "sys/fs/cgroup/kubepods.slice/pod123.slice/cpu.max",
            "200000 100000\n",
        );
        tree.write(
            "sys/fs/cgroup/kubepods.slice/pod123.slice/ctr.scope/cpu.max",
            "max 100000\n",
        );

        let proc_cgroup = "0::/kubepods.slice/pod123.slice/ctr.scope\n";
        let proc_mountinfo = "\
29 23 0:25 / /sys/fs/cgroup rw,nosuid,nodev,noexec,relatime shared:4 - cgroup2 cgroup2 rw,nsdelegate
";
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(2)
        );
    }

    #[test]
    fn multi_mount_takes_minimum_regardless_of_order() {
        let tree = TempTree::new("multi-finite-order");
        tree.write(
            "sys/fs/cgroup_broad/kubepods/pod1/cpu.max",
            "500000 100000\n",
        );
        tree.write("sys/fs/cgroup/cpu.max", "200000 100000\n");

        let proc_cgroup = "0::/kubepods/pod1\n";
        let broad_then_specific = "\
28 23 0:25 / /sys/fs/cgroup_broad rw - cgroup2 cgroup2 rw
29 23 0:25 /kubepods/pod1 /sys/fs/cgroup rw - cgroup2 cgroup2 rw
";
        let specific_then_broad = "\
29 23 0:25 /kubepods/pod1 /sys/fs/cgroup rw - cgroup2 cgroup2 rw
28 23 0:25 / /sys/fs/cgroup_broad rw - cgroup2 cgroup2 rw
";
        // Specific stricter (2 < 5) wins in both mountinfo orders.
        assert_eq!(
            detect_str(proc_cgroup, broad_then_specific, Some(&tree.root)),
            Some(2)
        );
        assert_eq!(
            detect_str(proc_cgroup, specific_then_broad, Some(&tree.root)),
            Some(2)
        );

        // Inverse: broad stricter (1 < 4) wins in both mountinfo orders.
        tree.write(
            "sys/fs/cgroup_broad/kubepods/pod1/cpu.max",
            "100000 100000\n",
        );
        tree.write("sys/fs/cgroup/cpu.max", "400000 100000\n");
        assert_eq!(
            detect_str(proc_cgroup, broad_then_specific, Some(&tree.root)),
            Some(1)
        );
        assert_eq!(
            detect_str(proc_cgroup, specific_then_broad, Some(&tree.root)),
            Some(1)
        );
    }

    #[test]
    fn broader_mount_exposes_stricter_ancestor_than_bind_mount() {
        let tree = TempTree::new("broader-stricter");
        tree.write("sys/fs/cgroup/container1/cpu.max", "max 100000\n");
        tree.write("sys/fs/cgroup/cpu.max", "max 100000\n");
        tree.write("sys/fs/cgroup_broad/kubepods/cpu.max", "200000 100000\n");

        let proc_cgroup = "0::/kubepods/pod1/container1\n";
        let proc_mountinfo = "\
28 23 0:25 / /sys/fs/cgroup_broad rw - cgroup2 cgroup2 rw
29 23 0:25 /kubepods/pod1 /sys/fs/cgroup rw - cgroup2 cgroup2 rw
";
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(2)
        );
    }

    #[test]
    fn unreadable_specific_mount_falls_back_to_broader_matching_mount() {
        let tree = TempTree::new("broader-fallback");
        // Specific bind-mount path has no readable files, while broader mount has quota 3.
        tree.write(
            "sys/fs/cgroup_broad/kubepods/pod1/cpu.max",
            "300000 100000\n",
        );

        let proc_cgroup = "0::/kubepods/pod1\n";
        let proc_mountinfo = "\
28 23 0:25 / /sys/fs/cgroup_broad rw - cgroup2 cgroup2 rw
29 23 0:25 /kubepods/pod1 /sys/fs/cgroup_unreadable rw - cgroup2 cgroup2 rw
";
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(3)
        );
    }

    #[test]
    fn end_to_end_cgroup_v2_namespaced_bind_mount() {
        let tree = TempTree::new("v2-ns");
        tree.write("sys/fs/cgroup/cpu.max", "50000 100000\n");

        let proc_cgroup = "0::/kubepods/pod123/ctr456\n";
        let proc_mountinfo = "\
29 23 0:25 /kubepods/pod123/ctr456 /sys/fs/cgroup rw,nosuid - cgroup2 cgroup2 rw
";
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(1)
        );
    }

    #[test]
    fn end_to_end_cgroup_v1_hybrid_and_cross_version_minimum() {
        let tree = TempTree::new("v1-hybrid-min");
        tree.write(
            "sys/fs/cgroup/unified/docker/abc/cpu.max",
            "400000 100000\n",
        );
        tree.write(
            "sys/fs/cgroup/cpu,cpuacct/docker/abc/cpu.cfs_quota_us",
            "200000\n",
        );
        tree.write(
            "sys/fs/cgroup/cpu,cpuacct/docker/abc/cpu.cfs_period_us",
            "100000\n",
        );

        let proc_cgroup = "\
11:cpu,cpuacct:/docker/abc
0::/docker/abc
";
        let proc_mountinfo = "\
31 24 0:28 / /sys/fs/cgroup/unified rw,nosuid - cgroup2 cgroup2 rw
35 24 0:32 / /sys/fs/cgroup/cpu,cpuacct rw,nosuid - cgroup cgroup rw,cpu,cpuacct
";
        // min(v2=4, v1=2) == 2
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(2)
        );

        // Reverse: min(v2=2, v1=4) == 2
        tree.write(
            "sys/fs/cgroup/unified/docker/abc/cpu.max",
            "200000 100000\n",
        );
        tree.write(
            "sys/fs/cgroup/cpu,cpuacct/docker/abc/cpu.cfs_quota_us",
            "400000\n",
        );
        assert_eq!(
            detect_str(proc_cgroup, proc_mountinfo, Some(&tree.root)),
            Some(2)
        );
    }

    #[test]
    fn end_to_end_empty_mountinfo_uses_standard_paths_for_finite_and_unlimited() {
        let tree = TempTree::new("fallback-finite");
        tree.write("sys/fs/cgroup/cpu.max", "max 100000\n");
        tree.write("sys/fs/cgroup/cpu/cpu.cfs_quota_us", "-1\n");
        tree.write("sys/fs/cgroup/cpu/cpu.cfs_period_us", "100000\n");
        assert_eq!(detect_str("1:cpu:/\n0::/\n", "", Some(&tree.root)), None);

        // Finite v2 via empty mountinfo fallback.
        tree.write("sys/fs/cgroup/cpu.max", "200000 100000\n");
        assert_eq!(detect_str("0::/\n", "", Some(&tree.root)), Some(2));

        // Finite v1 via empty mountinfo fallback.
        tree.write("sys/fs/cgroup/cpu.max", "max 100000\n");
        tree.write("sys/fs/cgroup/cpu/cpu.cfs_quota_us", "300000\n");
        tree.write("sys/fs/cgroup/cpu/cpu.cfs_period_us", "100000\n");
        assert_eq!(detect_str("1:cpu:/\n", "", Some(&tree.root)), Some(3));
    }

    #[test]
    fn mountinfo_invalid_utf8_in_unrelated_line_and_escaped_paths_work() {
        let tree = TempTree::new("utf8-and-escapes");
        tree.write("sys/fs/cgroup dir/sub/cpu.max", "200000 100000\n");

        let proc_cgroup = b"0::/my slice/sub\n";
        let mut proc_mountinfo = Vec::new();
        proc_mountinfo.extend_from_slice(b"20 1 8:1 / /mnt/bad");
        proc_mountinfo.push(0xFF);
        proc_mountinfo.extend_from_slice(b"path rw - ext4 /dev/sda1 rw\n");
        proc_mountinfo.extend_from_slice(
            b"29 23 0:25 /my\\040slice /sys/fs/cgroup\\040dir rw - cgroup2 cgroup2 rw\n",
        );

        assert_eq!(
            detect_cgroup_quota_from_proc_bytes(proc_cgroup, &proc_mountinfo, Some(&tree.root)),
            Some(2)
        );
    }

    #[test]
    fn rejects_parent_traversal_and_checks_segment_boundaries() {
        let tree = TempTree::new("traversal");
        tree.write("secret/cpu.max", "100000 100000\n");
        tree.write("sys/fs/cgroup/cpu.max", "400000 100000\n");

        let proc_mountinfo = "29 23 0:25 / /sys/fs/cgroup rw - cgroup2 cgroup2 rw\n";
        assert_eq!(
            detect_str("0::/../../../secret\n", proc_mountinfo, Some(&tree.root)),
            None
        );
        // Missing first segment must not hide a later `..` traversal component.
        assert_eq!(
            detect_str(
                "0::/missing/../../secret\n",
                proc_mountinfo,
                Some(&tree.root)
            ),
            None
        );

        assert_eq!(
            strip_cgroup_prefix_bytes(b"/docker/abc", b"/"),
            Some(b"docker/abc".as_slice())
        );
        assert_eq!(
            strip_cgroup_prefix_bytes(b"/docker/abc", b"/docker/abc"),
            Some(b"".as_slice())
        );
        assert_eq!(
            strip_cgroup_prefix_bytes(b"/docker/abc", b"/docker"),
            Some(b"abc".as_slice())
        );
        assert_eq!(strip_cgroup_prefix_bytes(b"/docker2/abc", b"/docker"), None);
    }

    #[test]
    fn ignores_symlinked_quota_file_and_symlinked_cgroup_dir_outside_mount() {
        let tree = TempTree::new("symlink-escape");
        tree.write("outside/cpu.max", "100000 100000\n");
        tree.write("outside_dir/cpu.max", "100000 100000\n");
        tree.write("sys/fs/cgroup/cpu.max", "400000 100000\n");
        std::fs::create_dir_all(tree.root.join("sys/fs/cgroup/pod1")).expect("create pod1");

        let outside_file = tree.root.join("outside/cpu.max");
        let link_file = tree.root.join("sys/fs/cgroup/pod1/cpu.max");
        let outside_dir = tree.root.join("outside_dir");
        let link_dir = tree.root.join("sys/fs/cgroup/pod_link");

        let proc_mountinfo = "29 23 0:25 / /sys/fs/cgroup rw - cgroup2 cgroup2 rw\n";

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_file, &link_file).expect("create file symlink");
            std::os::unix::fs::symlink(&outside_dir, &link_dir).expect("create dir symlink");
            // Symlinked cpu.max under pod1 must be ignored; parent quota (4) applies.
            assert_eq!(
                detect_str("0::/pod1\n", proc_mountinfo, Some(&tree.root)),
                Some(4)
            );
            // Symlinked cgroup directory must stop descent and keep validated parent quota (4).
            assert_eq!(
                detect_str("0::/pod_link\n", proc_mountinfo, Some(&tree.root)),
                Some(4)
            );
        }

        #[cfg(windows)]
        match (
            std::os::windows::fs::symlink_file(&outside_file, &link_file),
            std::os::windows::fs::symlink_dir(&outside_dir, &link_dir),
        ) {
            (Ok(()), Ok(())) => {
                assert_eq!(
                    detect_str("0::/pod1\n", proc_mountinfo, Some(&tree.root)),
                    Some(4)
                );
                assert_eq!(
                    detect_str("0::/pod_link\n", proc_mountinfo, Some(&tree.root)),
                    Some(4)
                );
            }
            (Err(e), _) | (_, Err(e))
                if e.kind() == std::io::ErrorKind::PermissionDenied
                    || e.raw_os_error() == Some(1314) =>
            {
                // Unprivileged Windows hosts without Developer Mode forbid creating symlinks.
            }
            (Err(e), _) | (_, Err(e)) => panic!("unexpected symlink error: {e}"),
        }
    }
}
