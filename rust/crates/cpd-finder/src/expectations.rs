use crate::ignore_audit::{IgnoreDiagnostic, standalone_comment};
use crate::orchestrate::{RunConfig, pool_key};
use crate::walker::DiscoveredFile;
use cpd_core::detect::{PathFilters, PreparedSource, detect_prepared};
use cpd_core::hash::{base_pow, hash_window, roll};
use cpd_core::models::{CloneKind, CpdClone, Fragment};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

const START: &str = "jscpd:expect-start";
const END: &str = "jscpd:expect-end";

#[derive(Debug, Clone, Default)]
pub struct ExpectOptions {
    pub require_reason: bool,
    pub audit: bool,
    pub root: Option<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct Expectation {
    path: PathBuf,
    line: usize,
    span: [usize; 2],
    marker_lines: [[usize; 2]; 2],
    paths: BTreeSet<PathBuf>,
    matched: HashSet<PathBuf>,
}

fn paths_and_reason(mut text: &str) -> Option<(Vec<String>, &str)> {
    text = text.trim_start().strip_prefix('[')?.trim_start();
    let mut paths = Vec::new();
    loop {
        let path = if text.starts_with('"') {
            let mut parser = serde_json::Deserializer::from_str(text).into_iter::<String>();
            let path = parser.next()?.ok()?;
            text = &text[parser.byte_offset()..];
            path
        } else {
            let end = text.find([',', ']'])?;
            let path = text[..end].trim();
            if path.contains(['[', '"']) {
                return None;
            }
            text = &text[end..];
            path.to_owned()
        };
        if path.is_empty() || Path::new(&path).is_absolute() || path.contains('\0') {
            return None;
        }
        paths.push(path);
        text = text.trim_start();
        if let Some(reason) = text.strip_prefix(']') {
            return Some((paths, reason.trim()));
        }
        text = text.strip_prefix(',')?.trim_start();
    }
}

fn canonical(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

pub(crate) fn inspect(
    options: &ExpectOptions,
    scan_roots: &[PathBuf],
    file: &DiscoveredFile,
    content: &str,
    diagnostics: &mut Vec<IgnoreDiagnostic>,
) -> Vec<Expectation> {
    if !content.contains("jscpd:expect-") {
        return Vec::new();
    }
    let spans = cpd_similarity::comment_ranges(content, &file.format);
    if spans.is_empty() {
        return Vec::new();
    }
    let directory = file.path.parent().unwrap_or_else(|| Path::new("."));
    let root = options
        .root
        .as_deref()
        .or_else(|| {
            directory.ancestors().find(|dir| {
                let git = dir.join(".git");
                git.is_file() || git.join("HEAD").is_file()
            })
        })
        .or_else(|| {
            scan_roots
                .iter()
                .filter(|root| directory.starts_with(root))
                .max_by_key(|root| root.components().count())
                .map(PathBuf::as_path)
        })
        .unwrap_or(directory);
    let mut result = Vec::new();
    let mut opening = None;
    let mut offset = 0;
    let mut invalid_region = false;
    let mut error = |line, message: &str| {
        diagnostics.push(IgnoreDiagnostic {
            path: file.path.to_string_lossy().into_owned(),
            line,
            message: message.into(),
            error: true,
            unverified_format: None,
        });
    };
    for (index, line) in content.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let Some(body) = standalone_comment(line) else {
            continue;
        };
        if !body.starts_with("jscpd:expect-") {
            continue;
        }
        let marker = start + line.find("jscpd:expect-").unwrap();
        if !spans
            .iter()
            .any(|&[begin, end]| begin <= marker && marker < end)
        {
            continue;
        }
        if let Some(tail) = body.strip_prefix(START) {
            if !tail.starts_with(char::is_whitespace) && !tail.starts_with('[') && !tail.is_empty()
            {
                continue;
            }
            if opening.is_some() {
                error(index + 1, "nested jscpd:expect-start");
                invalid_region = true;
                continue;
            }
            let paths = match paths_and_reason(tail) {
                Some((paths, reason)) => {
                    if options.require_reason && reason.is_empty() {
                        error(index + 1, "jscpd:expect-start requires a reason");
                    }
                    paths
                        .into_iter()
                        .map(|path| {
                            let base = if path.starts_with("./") || path.starts_with("../") {
                                directory
                            } else {
                                root
                            };
                            canonical(base.join(path))
                        })
                        .collect()
                }
                None => {
                    error(
                        index + 1,
                        "jscpd:expect-start requires a nonempty bracketed list of relative paths",
                    );
                    invalid_region = true;
                    BTreeSet::new()
                }
            };
            opening = Some((index + 1, start, offset, paths));
        } else if body == END {
            match opening.take() {
                Some((line, marker_start, begin, paths)) if !invalid_region => {
                    result.push(Expectation {
                        path: file.real_path.clone(),
                        line,
                        span: [begin, start],
                        marker_lines: [[marker_start, begin], [start, offset]],
                        paths,
                        matched: HashSet::new(),
                    });
                }
                Some(_) => {}
                None => error(index + 1, "jscpd:expect-end has no opening marker"),
            }
            invalid_region = false;
        }
    }
    if let Some((line, _, _, _)) = opening {
        error(line, "jscpd:expect-start has no closing marker");
    }
    if !result.is_empty() && content.contains("jscpd:ignore") {
        let ignored = cpd_tokenizer::tokenizer::ignored_ranges(&file.format, content);
        result.retain(|region| {
            let [[start, _], [_, end]] = region.marker_lines;
            if ignored
                .iter()
                .any(|&[left, right]| left < end && right > start)
            {
                error(
                    region.line,
                    "jscpd:expect and jscpd:ignore regions must not overlap",
                );
                false
            } else {
                true
            }
        });
    }
    result
}

pub(crate) fn marker_lines(regions: &[Expectation]) -> Vec<[usize; 2]> {
    regions
        .iter()
        .flat_map(|region| region.marker_lines)
        .collect()
}

fn contains(region: &Expectation, fragment: &Fragment) -> bool {
    fragment.start.offset as usize >= region.span[0]
        && fragment.end.offset as usize <= region.span[1]
}

fn overlaps(region: &Expectation, fragment: &Fragment) -> bool {
    (fragment.start.offset as usize) < region.span[1]
        && (fragment.end.offset as usize) > region.span[0]
}

/// Exact clones must share a window of raw token hashes. A hit is only
/// a candidate; the detector still verifies the pair.
fn exact_windows(source: &PreparedSource, width: usize, power: u64) -> HashSet<u64> {
    let hashes = if source.raw_hashes.is_empty() {
        &source.hashes
    } else {
        &source.raw_hashes
    };
    let Some(first) = hashes.get(..width) else {
        return HashSet::new();
    };
    let mut hash = hash_window(first);
    let mut windows = HashSet::from([hash]);
    for (&outgoing, &incoming) in hashes.iter().zip(&hashes[width..]) {
        hash = roll(hash, outgoing, incoming, power);
        windows.insert(hash);
    }
    windows
}

pub(crate) struct Scan<'a> {
    pub config: &'a RunConfig,
    pub filters: &'a PathFilters<'a>,
    pub sources: &'a [PreparedSource],
    pub hosts: &'a HashMap<String, PathBuf>,
    pub scanned: &'a HashSet<PathBuf>,
}

pub(crate) fn apply(
    scan: Scan<'_>,
    mut regions: Vec<Expectation>,
    clones: &mut Vec<CpdClone>,
    diagnostics: &mut Vec<IgnoreDiagnostic>,
) -> crate::statistics::ExpectationSpans {
    let Scan {
        config,
        filters,
        sources,
        hosts,
        scanned,
    } = scan;
    let mut by_host: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (index, region) in regions.iter().enumerate() {
        by_host.entry(region.path.clone()).or_default().push(index);
    }
    let original_count = clones.len();
    let mut seen: HashSet<_> = clones.iter().map(crate::ignore_audit::clone_key).collect();
    let pools: Vec<_> = sources
        .iter()
        .map(|source| pool_key(&source.format, &config.cross_formats))
        .collect();

    let width = config.min_tokens.max(1);
    let power = base_pow(width - 1);
    let windows: Vec<_> = sources
        .iter()
        .map(|source| exact_windows(source, width, power))
        .collect();

    // The full scan caps the number of repeated windows it follows. Compare
    // annotated files with each peer so an allowed pair cannot hide an
    // unexpected pairing that the full scan would otherwise omit.
    for (index, source) in sources.iter().enumerate() {
        let Some(host) = hosts.get(&source.id) else {
            continue;
        };
        let Some(indices) = by_host.get(host) else {
            continue;
        };
        for (peer_index, peer) in sources.iter().enumerate() {
            if pools[index] != pools[peer_index] || index == peer_index {
                continue;
            }
            let Some(peer_host) = hosts.get(&peer.id) else {
                continue;
            };
            let peer_indices = by_host.get(peer_host);
            if peer_indices.is_some() && index > peer_index {
                continue;
            }
            if filters
                .should_skip_sources((&source.id, &source.real_path), (&peer.id, &peer.real_path))
                || windows[index].is_disjoint(&windows[peer_index])
            {
                continue;
            }
            let mut pair = vec![source.clone(), peer.clone()];
            pair.sort_unstable_by(|a, b| a.format.cmp(&b.format).then(a.id.cmp(&b.id)));
            for clone in detect_prepared(vec![pair], config.min_tokens, config.min_lines, filters) {
                if clone.kind != CloneKind::Exact
                    || clone.fragment_a.source_id == clone.fragment_b.source_id
                {
                    continue;
                }
                let touches = [&clone.fragment_a, &clone.fragment_b]
                    .iter()
                    .any(|fragment| {
                        let applicable = if fragment.source_id == source.id {
                            Some(indices)
                        } else {
                            peer_indices
                        };
                        applicable.is_some_and(|indices| {
                            indices.iter().any(|&i| overlaps(&regions[i], fragment))
                        })
                    });
                if touches && seen.insert(crate::ignore_audit::clone_key(&clone)) {
                    clones.push(clone);
                }
            }
        }
    }
    let mut affected = crate::statistics::ExpectationSpans::new();
    let mut index = 0;
    clones.retain_mut(|clone| {
        let added = index >= original_count;
        index += 1;
        if clone.kind != CloneKind::Exact {
            return true;
        }
        let mut expected = |fragment: &Fragment, other: &Fragment| {
            let Some((indices, peer)) = hosts
                .get(&fragment.source_id)
                .and_then(|host| by_host.get(host))
                .zip(hosts.get(&other.source_id))
            else {
                return false;
            };
            for &index in indices {
                let region = &mut regions[index];
                if contains(region, fragment) && region.paths.contains(peer) {
                    region.matched.insert(peer.clone());
                    return true;
                }
            }
            false
        };
        clone.fragment_a.expected = expected(&clone.fragment_a, &clone.fragment_b);
        clone.fragment_b.expected = expected(&clone.fragment_b, &clone.fragment_a);
        if clone.fragment_a.expected && clone.fragment_b.expected {
            return false;
        }
        if clone.fragment_a.expected {
            // Keep the actionable location primary for one-location reporters
            // and for the aggregate duplication totals.
            std::mem::swap(&mut clone.fragment_a, &mut clone.fragment_b);
            clone.unmatched_lines.swap(0, 1);
        }
        if added || clone.fragment_b.expected {
            affected
                .entry(crate::statistics::source_id(&clone.fragment_a).into_owned())
                .or_default()
                .push(clone.fragment_a.range);
        }
        true
    });
    clones.sort_by(|a, b| a.position_key().cmp(&b.position_key()));
    if config.expect.audit {
        for region in regions {
            for path in region
                .paths
                .iter()
                .filter(|path| !region.matched.contains(*path))
            {
                let status = if scanned.contains(path) {
                    "no matching exact clone in"
                } else {
                    "unverified expected path"
                };
                diagnostics.push(IgnoreDiagnostic {
                    path: region.path.to_string_lossy().into_owned(),
                    line: region.line,
                    message: format!("{status} {}", path.display()),
                    error: false,
                    unverified_format: None,
                });
            }
        }
    }
    for spans in affected.values_mut() {
        spans.sort_unstable();
        spans.dedup();
    }
    affected
}

pub(crate) fn host_path(path: &str, real_path: &str) -> PathBuf {
    PathBuf::from(if real_path.is_empty() {
        path
    } else {
        real_path
    })
}
