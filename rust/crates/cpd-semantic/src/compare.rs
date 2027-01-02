//! Two codebases compared function by function (`--compare`): a project and
//! its port to another language, or two implementations of one app, such as
//! the iOS and the Android one. Every function of one side is paired with
//! the functions of the other side that do the same job; what stays unpaired
//! on a side is what the other side lacks.
//!
//! Functions pair up in two steps.
//!
//! 1. The rule of `--semantic` (see [`crate::search`]), between the two
//!    sides only: mutual near-best matches that reach the threshold and stand
//!    out from their backgrounds, where a function's background is the other
//!    side. Functions smaller than `--min-tokens` or `--min-lines` stay out
//!    of this step, as they do in `--semantic`: a short function resembles
//!    too many others. Lines are counted with the first and the last, one
//!    more than `--semantic` counts, so a function of exactly `--min-lines`
//!    lines takes part here and not there. That rule pairs a function with
//!    every near-best lookalike; a port has one counterpart, so a pair stays
//!    only when it is the best match of at least one of its two functions
//!    (see [`best_counterparts`]).
//! 2. Names. A function the first step left unpaired pairs with an unpaired
//!    function of the other side under the same name, once case,
//!    underscores, spaces and punctuation are ignored (`encodeBinary`,
//!    `encode_binary`; the test titled `rounds cents` and `rounds_cents`), when their
//!    similarity reaches the `medium` level (see [`Level`]): a name pair
//!    skips the mutual-best and z-score checks of step 1, so it needs more
//!    than step 1's threshold, or every `load` and `init` of two flat
//!    codebases would pair. Here size does not matter:
//!    a port often makes a function shorter, and a short function is exactly
//!    the one step 1 cannot see. Names repeat across a codebase (`load`,
//!    `checkPermissions` in every plugin), so a name pair has to stay within
//!    the modules step 1 has linked: a module is the folder right under the
//!    deepest folder all files of a side share (`notification` in
//!    `android/notification/…`), descending while one folder holds nearly all
//!    files of a side, and two modules are linked when one of
//!    them holds the most of the other's step-1 pairs, so a single stray
//!    pair links nothing. Two modules step 1 paired nothing in may pair by
//!    name too. Namesakes in two files that step 1 has linked go first, then
//!    the most similar; a name carried by more than [`MAX_CALL_TARGETS`]
//!    functions on either side is too common to pair outside linked files.
//!
//! Tests and code are told apart ([`crate::test_code`]): a test pairs only
//! with a test and code only with code, in both steps, so a test that calls
//! a function never stands in for it.
//!
//! Only functions of at least `--min-tokens` tokens and `--min-lines` lines
//! (counting the first and the last) count toward a side's totals; a smaller one shows up only as the partner of one that
//! counts. Anonymous functions (callbacks, closures) take no part: they are
//! pieces of the function around them, not something to port on their own.

use crate::search::{
    Embedder, Item, SemanticScope, SemanticUnit, Thresholds, UnitSource, VectorSpace, call_family,
    call_pairs, called_names, dot, grammar_ids, matched_pairs,
};
use cpd_core::paths::clean_source_id;
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Component, Path};

/// Settings of a comparison.
#[derive(Debug, Clone, Copy)]
pub struct CompareParams {
    /// The similarities the rules need, on the scale of the embedder's model.
    pub thresholds: Thresholds,
    /// Functions with fewer detection tokens do not count and do not take
    /// part in step 1.
    pub min_tokens: usize,
    /// Functions of fewer lines, the first and the last included, do not
    /// count and do not take part in step 1.
    pub min_lines: usize,
}

/// A function of one side: `sides[side][source].units[unit]` of the sources
/// given to [`compare`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionRef {
    pub side: usize,
    pub source: usize,
    pub unit: usize,
    /// Whether the function is big enough to count toward its side's totals.
    pub counted: bool,
    /// A test, not code (see [`crate::test_code`]); it pairs with tests only.
    pub test: bool,
}

/// How a pair was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedBy {
    /// The code: step 1 of the module docs.
    Code,
    /// The name, with enough similarity: step 2.
    Name,
}

impl MatchedBy {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchedBy::Code => "code",
            MatchedBy::Name => "name",
        }
    }
}

/// How close a pair's code is, on the scale of the model that scored it:
/// a cosine of 0.6 is high for one model and low for another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Below the middle of the pair's threshold and the high bar: related
    /// code pairs here too, so read both functions.
    Low,
    /// Between the two.
    Medium,
    /// At least the group floor of the rules (0.7125 with CodeRankEmbed, 0.8
    /// with jina-embeddings-v2-base-code), and at least the pair's
    /// threshold: almost always the same function.
    High,
}

impl Level {
    /// The level of `similarity` for a pair within one language or across
    /// two, under `bars`.
    pub fn of(similarity: f32, same_language: bool, bars: &Thresholds) -> Self {
        let (medium, high) = Self::floors(same_language, bars);
        if similarity >= high {
            Level::High
        } else if similarity >= medium {
            Level::Medium
        } else {
            Level::Low
        }
    }

    /// The lowest similarities of the `medium` and the `high` level.
    pub fn floors(same_language: bool, bars: &Thresholds) -> (f32, f32) {
        let threshold = bars.for_pair(same_language);
        let high = bars.group_floor.max(threshold);
        ((threshold + high) / 2.0, high)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
        }
    }
}

/// Two functions that do the same job, one on each side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pair {
    /// Indexes into [`Comparison::functions`]: `a` on side 0, `b` on side 1.
    pub a: usize,
    pub b: usize,
    /// Cosine similarity of their vectors.
    pub similarity: f32,
    pub level: Level,
    pub matched_by: MatchedBy,
}

/// The result of [`compare`].
#[derive(Debug, Clone, Default)]
pub struct Comparison {
    /// The named functions of both sides, side 0 first, in source order.
    pub functions: Vec<FunctionRef>,
    /// Every pair, in the order of their side-0 function.
    pub pairs: Vec<Pair>,
    /// Calls within each side, `(caller, callee)` as indexes into
    /// [`Self::functions`], each once (see [`call_graph`]).
    pub calls: Vec<(usize, usize)>,
}

impl Comparison {
    /// For each function of [`Self::functions`], whether it is ready to
    /// port: it counts, it has no partner yet, and every function it calls
    /// has one. Porting these first means no port waits for a helper. Two
    /// unpaired functions that call each other wait for each other, so
    /// neither is ready.
    pub fn ready(&self) -> Vec<bool> {
        let paired = self.paired();
        let mut blocked = vec![false; self.functions.len()];
        for &(caller, callee) in &self.calls {
            if !paired[callee] {
                blocked[caller] = true;
            }
        }
        self.functions
            .iter()
            .enumerate()
            .map(|(i, f)| f.counted && !paired[i] && !blocked[i])
            .collect()
    }

    /// Whether the function at `index` of [`Self::functions`] has a partner.
    pub fn paired(&self) -> Vec<bool> {
        let mut paired = vec![false; self.functions.len()];
        for pair in &self.pairs {
            paired[pair.a] = true;
            paired[pair.b] = true;
        }
        paired
    }
}

/// Pair the functions of `sides[0]` with those of `sides[1]`; see the
/// module docs. The two sides must not share a file. Fails only when the
/// embedder does.
pub fn compare(
    sides: [&[UnitSource]; 2],
    embedder: &dyn Embedder,
    params: &CompareParams,
) -> Result<Comparison, String> {
    let flat: Vec<(usize, usize, &UnitSource)> = sides
        .iter()
        .enumerate()
        .flat_map(|(side, sources)| {
            sources
                .iter()
                .enumerate()
                .map(move |(index, source)| (side, index, source))
        })
        .collect();
    let module_names = sides.map(|sources| {
        modules(
            &sources
                .iter()
                .map(|s| clean_source_id(&s.id))
                .collect::<Vec<_>>(),
        )
    });
    let mut files: FxHashMap<(usize, &str), u32> = FxHashMap::default();
    let mut module_ids: FxHashMap<(usize, &str), u32> = FxHashMap::default();
    let mut items = Vec::new();
    let mut module_of = Vec::new();
    let mut functions = Vec::new();
    for (flat_index, &(side, source_index, source)) in flat.iter().enumerate() {
        let next = files.len() as u32;
        let file = *files
            .entry((side, clean_source_id(&source.id)))
            .or_insert(next);
        let next = module_ids.len() as u32;
        let module = *module_ids
            .entry((side, module_names[side][source_index].as_str()))
            .or_insert(next);
        for (unit_index, unit) in source.units.iter().enumerate() {
            if unit.name.starts_with('<') {
                continue;
            }
            module_of.push(module);
            items.push(Item {
                source: flat_index,
                unit: unit_index,
                file,
            });
            functions.push(FunctionRef {
                side,
                source: source_index,
                unit: unit_index,
                counted: (unit.token_count as usize) >= params.min_tokens
                    && (unit.line_span() as usize) + 1 >= params.min_lines,
                test: unit.test,
            });
        }
    }
    let mut file_keys = vec![String::new(); files.len()];
    for (&(_, path), &id) in &files {
        file_keys[id as usize] = file_key(path);
    }
    let unit = |item: &Item| -> &SemanticUnit { &flat[item.source].2.units[item.unit] };
    // The calls need no model, so a port not started yet has them too: with
    // nothing paired, they alone say which functions to port first.
    let calls = call_graph(&items, unit, |i| functions[i].side);
    let both_sides = [0, 1].map(|side| functions.iter().any(|f| f.side == side));
    if both_sides.contains(&false) {
        return Ok(Comparison {
            functions,
            pairs: Vec::new(),
            calls,
        });
    }

    let texts: Vec<&str> = items.iter().map(|item| unit(item).text.as_str()).collect();
    let vectors = embedder.embed(&texts)?;
    let space = VectorSpace::new(&vectors, texts.len())?;
    let grammars = grammar_ids(&items, |item| unit(item).grammar);
    let related = call_pairs(&items, unit);

    // Step 1: the rule of --semantic, across the sides, between functions
    // that count.
    let side_of = |i: usize| functions[i].side;
    let all: Vec<usize> = (0..items.len()).collect();
    let rows = space.scan_rows(
        &all,
        &items,
        &grammars.of_item,
        grammars.count,
        &related,
        |i, j| {
            side_of(i) != side_of(j)
                && functions[i].counted
                && functions[j].counted
                && functions[i].test == functions[j].test
        },
    );
    let pairs: Vec<Pair> = matched_pairs(
        &rows,
        &grammars.of_item,
        &params.thresholds,
        SemanticScope::All,
    )
    .into_iter()
    .map(|(i, j, similarity)| {
        let (a, b) = if side_of(i) == 0 { (i, j) } else { (j, i) };
        let same_language = grammars.of_item[i] == grammars.of_item[j];
        Pair {
            a,
            b,
            similarity: similarity.min(1.0),
            level: Level::of(similarity, same_language, &params.thresholds),
            matched_by: MatchedBy::Code,
        }
    })
    .collect();
    // A function has one counterpart in a port, not every lookalike. The
    // module links of step 2 come from these pairs, so lookalikes do not
    // link modules either.
    let mut pairs = best_counterparts(pairs, &items, &file_keys);

    // Step 2: namesakes among the functions left unpaired.
    let mut paired = vec![false; functions.len()];
    let mut linked_files: FxHashSet<(u32, u32)> = FxHashSet::default();
    // Step-1 pairs per module and module of the other side, for tests and
    // for code apart: tests often sit in folders of their own (`tests/`),
    // and their pairs must not decide which code modules match.
    let mut links: FxHashMap<(bool, u32), FxHashMap<u32, usize>> = FxHashMap::default();
    for pair in &pairs {
        paired[pair.a] = true;
        paired[pair.b] = true;
        let kind = functions[pair.a].test;
        let (ma, mb) = (module_of[pair.a], module_of[pair.b]);
        *links.entry((kind, ma)).or_default().entry(mb).or_default() += 1;
        *links.entry((kind, mb)).or_default().entry(ma).or_default() += 1;
        linked_files.insert((items[pair.a].file, items[pair.b].file));
    }
    // Whether `other` holds the most pairs of `module` (ties count).
    let main_link = |kind: bool, module: u32, other: u32| {
        links.get(&(kind, module)).is_some_and(|counts| {
            let most = counts.values().copied().max().unwrap_or(0);
            counts.get(&other) == Some(&most)
        })
    };
    let may_pair = |a: usize, b: usize| {
        let kind = functions[a].test;
        let (ma, mb) = (module_of[a], module_of[b]);
        main_link(kind, ma, mb)
            || main_link(kind, mb, ma)
            || !(links.contains_key(&(kind, ma)) || links.contains_key(&(kind, mb)))
    };
    let mut name_counts: FxHashMap<(bool, String), [usize; 2]> = FxHashMap::default();
    let mut by_name: FxHashMap<(bool, String), [Vec<usize>; 2]> = FxHashMap::default();
    for (i, item) in items.iter().enumerate() {
        let kind = functions[i].test;
        let key = name_key(&unit(item).name, kind);
        if key.is_empty() {
            continue;
        }
        name_counts.entry((kind, key.clone())).or_default()[side_of(i)] += 1;
        if !paired[i] {
            by_name.entry((kind, key)).or_default()[side_of(i)].push(i);
        }
    }
    let mut by_name: Vec<_> = by_name.into_iter().collect();
    by_name.sort_unstable_by(|x, y| x.0.cmp(&y.0));
    for (group_key, [left, right]) in by_name {
        let too_common = name_counts
            .get(&group_key)
            .is_some_and(|counts| counts[0] > MAX_CALL_TARGETS || counts[1] > MAX_CALL_TARGETS);
        let mut candidates: Vec<(bool, f32, usize, usize)> = Vec::new();
        for &a in &left {
            for &b in &right {
                let files = linked_files.contains(&(items[a].file, items[b].file));
                let counts = functions[a].counted || functions[b].counted;
                if !counts
                    || (too_common && !files)
                    || !may_pair(a, b)
                    || related[a].binary_search(&b).is_ok()
                {
                    continue;
                }
                let same_language = grammars.of_item[a] == grammars.of_item[b];
                let (medium, _) = Level::floors(same_language, &params.thresholds);
                let similarity = dot(space.row(a), space.row(b));
                if similarity >= medium {
                    candidates.push((files, similarity, a, b));
                }
            }
        }
        // Linked files first, then the most similar; a tie goes to the
        // earlier functions.
        candidates.sort_by(|x, y| {
            (y.0.cmp(&x.0))
                .then(y.1.total_cmp(&x.1))
                .then((x.2, x.3).cmp(&(y.2, y.3)))
        });
        for (_, similarity, a, b) in candidates {
            if paired[a] || paired[b] {
                continue;
            }
            paired[a] = true;
            paired[b] = true;
            let same_language = grammars.of_item[a] == grammars.of_item[b];
            pairs.push(Pair {
                a,
                b,
                similarity: similarity.min(1.0),
                level: Level::of(similarity, same_language, &params.thresholds),
                matched_by: MatchedBy::Name,
            });
        }
    }
    pairs.sort_by_key(|pair| (pair.a, pair.b));
    Ok(Comparison {
        functions,
        pairs,
        calls,
    })
}

/// Similarities closer than this are a tie in [`best_counterparts`]. The
/// copies of one function embed to almost the same vector: the eight stem
/// filters of Lucene differ in a class name and score within a few
/// thousandths of each other against each port, which is noise next to
/// the file name that tells them apart.
const TIE: f32 = 0.005;

/// File names that say nothing about what a file holds, because every
/// module has one: for these the folder tells files apart.
const GENERIC_FILE_NAMES: &[&str] = &[
    "index", "mod", "main", "lib", "init", "utils", "util", "helpers", "common", "types",
];

/// The name of the file at `path` without folders and extension, compared
/// the way function names are (`ArabicStemFilter`), to break ties in step
/// 1; a generic name such as `index` or `mod` takes its folder along
/// (`auth/index`), so it does not match the `index` of another module.
fn file_key(path: &str) -> String {
    let path = Path::new(path);
    let stem = name_key(
        &path.file_stem().unwrap_or_default().to_string_lossy(),
        false,
    );
    if !GENERIC_FILE_NAMES.contains(&stem.as_str()) {
        return stem;
    }
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .map(|f| name_key(&f.to_string_lossy(), false))
        .unwrap_or_default();
    format!("{folder}/{stem}")
}

/// The step-1 pairs that are the best of at least one of their two
/// functions. The rule of `--semantic` pairs every near-best lookalike,
/// which is the point when looking for clones; in a port a function has one
/// counterpart, and the lookalikes from other classes (the
/// `incrementToken` of eight stem filters) only crowd it. Every function
/// keeps its best pair, so what step 1 paired stays paired and every share
/// stays as it was.
///
/// Partners within [`TIE`] of a function's best count as equal, and among
/// them the function takes the one in a file of the same name
/// (`TermQuery.java` and `TermQuery.cs`), then the one whose file shares
/// the most pairs with the function's own file, then one that no function
/// took yet, then the earlier function. Only pairs that are the closest
/// match of both their functions count as shared, so the lookalikes do not
/// vote. The functions choose in order and a partner one of them took
/// steps back, so equal lookalikes with nothing else to tell them apart
/// pair one to one instead of all with the first.
fn best_counterparts(pairs: Vec<Pair>, items: &[Item], file_keys: &[String]) -> Vec<Pair> {
    let mut of: FxHashMap<usize, Vec<(usize, f32)>> = FxHashMap::default();
    for pair in &pairs {
        of.entry(pair.a)
            .or_default()
            .push((pair.b, pair.similarity));
        of.entry(pair.b)
            .or_default()
            .push((pair.a, pair.similarity));
    }
    let top: FxHashMap<usize, f32> = of
        .iter()
        .map(|(&f, partners)| {
            let best = partners
                .iter()
                .map(|&(_, s)| s)
                .fold(f32::NEG_INFINITY, f32::max);
            (f, best)
        })
        .collect();
    let mut file_pairs: FxHashMap<(u32, u32), usize> = FxHashMap::default();
    for pair in &pairs {
        if pair.similarity >= top[&pair.a] && pair.similarity >= top[&pair.b] {
            *file_pairs
                .entry((items[pair.a].file, items[pair.b].file))
                .or_default() += 1;
        }
    }
    let shared = |x: u32, y: u32| {
        file_pairs
            .get(&(x, y))
            .or(file_pairs.get(&(y, x)))
            .copied()
            .unwrap_or(0)
    };
    let mut functions: Vec<usize> = of.keys().copied().collect();
    functions.sort_unstable();
    let mut taken: FxHashSet<usize> = FxHashSet::default();
    let mut best: FxHashMap<usize, usize> = FxHashMap::default();
    for f in functions {
        let file = items[f].file;
        let key = &file_keys[file as usize];
        let rank = |p: usize| {
            let other = items[p].file;
            let same_name = !key.is_empty() && *key == file_keys[other as usize];
            (
                same_name,
                shared(file, other),
                !taken.contains(&p),
                std::cmp::Reverse(p),
            )
        };
        let chosen = of[&f]
            .iter()
            .filter(|&&(_, s)| s >= top[&f] - TIE)
            .map(|&(p, _)| p)
            .max_by_key(|&p| rank(p))
            .expect("a function in a pair has a partner");
        taken.insert(chosen);
        best.insert(f, chosen);
    }
    pairs
        .into_iter()
        .filter(|pair| best.get(&pair.a) == Some(&pair.b) || best.get(&pair.b) == Some(&pair.a))
        .collect()
}

/// A called name that more functions of one side carry than this is too
/// common to tell which of them is meant (`render`, `update`), so the call
/// resolves to none of them, unless one is in the caller's own file.
const MAX_CALL_TARGETS: usize = 3;

/// The calls between the functions of each side, `(caller, callee)` as
/// indexes into `items`, found by name the way `--semantic` finds them (see
/// [`call_pairs`]), short names included: a name followed by `(`, type
/// arguments allowed in between (`fetchAll<Order>(url)`), or a JSX element
/// of a component (`<EditUserForm />`) in the caller's code calls the
/// functions of the caller's side that carry that name, in a language the
/// caller's language calls into. A function in the caller's own file
/// wins over the others; past [`MAX_CALL_TARGETS`] candidates the call is
/// left out.
///
/// Nothing calls a test. A test calls the helpers of the tests first, so
/// when a function of the tests declares the name (`assertEquals` or
/// `newSearcher` in a test base class, a helper in the test's own file),
/// the call resolves to none of the code functions of that name. A test
/// that goes by a title, `it('rounds cents', …)`, declares no name.
fn call_graph<'u>(
    items: &[Item],
    unit: impl Fn(&Item) -> &'u SemanticUnit,
    side_of: impl Fn(usize) -> usize,
) -> Vec<(usize, usize)> {
    /// The functions of one side that carry one name.
    #[derive(Default)]
    struct Namesakes {
        code: Vec<usize>,
        tests: Vec<usize>,
    }
    let titled: Vec<bool> = items.iter().map(|item| goes_by_title(unit(item))).collect();
    let mut by_name: FxHashMap<(usize, &str), Namesakes> = FxHashMap::default();
    for (i, item) in items.iter().enumerate() {
        let u = unit(item);
        if titled[i] {
            continue;
        }
        let namesakes = by_name.entry((side_of(i), u.name.as_str())).or_default();
        if u.test {
            namesakes.tests.push(i);
        } else {
            namesakes.code.push(i);
        }
    }
    let mut calls = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let own = unit(item);
        let family = call_family(own.grammar);
        let callable = |&j: &usize| j != i && call_family(unit(&items[j]).grammar) == family;
        let mut seen: FxHashSet<&str> = FxHashSet::default();
        for callee in called_names(&own.text).map(|c| c.name) {
            // Its own name is the header or recursion, except for a test
            // that goes by a title.
            if (callee == own.name && !titled[i]) || !seen.insert(callee) {
                continue;
            }
            let Some(named) = by_name.get(&(side_of(i), callee)) else {
                continue;
            };
            let candidates: Vec<usize> = named.code.iter().copied().filter(callable).collect();
            let local: Vec<usize> = candidates
                .iter()
                .copied()
                .filter(|&j| items[j].file == item.file)
                .collect();
            let targets = if !local.is_empty() {
                local
            } else if own.test && named.tests.iter().any(callable) {
                Vec::new()
            } else if candidates.len() <= MAX_CALL_TARGETS {
                candidates
            } else {
                Vec::new()
            };
            calls.extend(targets.into_iter().map(|j| (i, j)));
        }
    }
    calls.sort_unstable();
    calls.dedup();
    calls
}

/// Whether `u` goes by a title rather than a name it declares: a
/// JavaScript test case, named after its title, whose text starts at the
/// call that quotes it (`it('rounds cents', () => …)`).
fn goes_by_title(u: &SemanticUnit) -> bool {
    u.test
        && ['\'', '"', '`']
            .iter()
            .any(|q| u.text.contains(&format!("{q}{}{q}", u.name)))
}

/// The module of each of `files`, the paths of one side: the folder right
/// under the deepest folder they share, or `""` for a file in that folder
/// itself. Files that sit higher than the rest, such as a build script next
/// to `app/src/main/java/<module>/…`, do not pull the shared folder up to
/// them: they get `""`, and the others their modules below. Likewise, when
/// a single folder holds at least 90% of the active files (e.g. `lucene/`
/// next to `dev-tools/`) and splits into subfolders, the search descends
/// into it while minority folders keep their own module name.
fn modules(files: &[&str]) -> Vec<String> {
    let dirs: Vec<Vec<Component<'_>>> = files
        .iter()
        .map(|f| {
            let mut parts: Vec<Component<'_>> = Path::new(f).components().collect();
            parts.pop();
            parts
        })
        .collect();
    // The length of the folder all of `among` share.
    let shared_by = |among: &[usize]| {
        let Some((&first, rest)) = among.split_first() else {
            return 0;
        };
        rest.iter().fold(dirs[first].len(), |n, &i| {
            n.min(
                dirs[first]
                    .iter()
                    .zip(&dirs[i])
                    .take_while(|(x, y)| x == y)
                    .count(),
            )
        })
    };
    let mut names = vec![String::new(); dirs.len()];
    let mut active: Vec<usize> = (0..dirs.len()).collect();
    let mut shared = shared_by(&active);
    loop {
        // Files in the shared folder itself step aside when the rest go
        // down one more shared folder.
        let deeper: Vec<usize> = active
            .iter()
            .copied()
            .filter(|&i| dirs[i].len() > shared)
            .collect();
        let below = shared_by(&deeper);
        if deeper.len() < active.len() && deeper.len() >= 2 && below > shared {
            active = deeper;
            shared = below;
            continue;
        }
        let mut by_child: FxHashMap<&std::ffi::OsStr, Vec<usize>> = FxHashMap::default();
        for &i in &active {
            if let Some(c) = dirs[i].get(shared) {
                by_child.entry(c.as_os_str()).or_default().push(i);
            }
        }
        let dominant = by_child
            .into_iter()
            .find(|(_, group)| group.len() < active.len() && group.len() * 10 >= active.len() * 9);
        let Some((dom_key, dom)) = dominant else {
            break;
        };
        let below = shared_by(&dom);
        if !dom.iter().any(|&i| dirs[i].len() > below) {
            break;
        }
        for &i in &active {
            if let Some(c) = dirs[i].get(shared)
                && c.as_os_str() != dom_key
            {
                names[i] = c.as_os_str().to_string_lossy().into_owned();
            }
        }
        active = dom;
        shared = below;
    }
    for i in active {
        if let Some(c) = dirs[i].get(shared) {
            names[i] = c.as_os_str().to_string_lossy().into_owned();
        }
    }
    names
}

/// A function name with case, underscores, spaces and punctuation ignored,
/// so the names one function gets in different languages meet:
/// `encodeBinary`, `encode_binary`, `_encode_binary` and `EncodeBinary` are
/// all `encodebinary`. For a `test`, a leading `test` marker goes too, the
/// mark of a test in pytest, Go, XCTest and JUnit 3 that a JavaScript test
/// title does not carry: `test_rounds_cents`, `TestRoundsCents` and the
/// test titled `rounds cents` are all `roundscents`. The marker is `test`
/// followed by `_` or a capital, so the title `tests the rounding` keeps
/// its words, and a code function such as `testConnection` keeps its name.
pub fn name_key(name: &str, test: bool) -> String {
    let name = match test {
        true => strip_test_marker(name),
        false => name,
    };
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// `name` without a leading `test_`, `test` before a capital, or `Test`.
fn strip_test_marker(name: &str) -> &str {
    let Some(rest) = name
        .strip_prefix("test")
        .or_else(|| name.strip_prefix("Test"))
    else {
        return name;
    };
    match rest.chars().next() {
        Some('_') if rest.len() > 1 => &rest[1..],
        Some(c) if c.is_uppercase() => rest,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::Location;
    use std::collections::HashMap;

    /// A function on lines `line..line + lines` of `tokens` tokens whose
    /// text starts with the key of its vector.
    fn unit(grammar: &'static str, name: &str, line: u32, lines: u32, tokens: u32) -> SemanticUnit {
        SemanticUnit {
            grammar,
            name: name.to_string(),
            start: Location::new(line, 0, line * 100),
            end: Location::new(line + lines, 0, line * 100 + 90),
            range: [line * 10, line * 10 + tokens - 1],
            token_count: tokens,
            text: format!("{name} body"),
            test: false,
        }
    }

    fn source(id: &str, format: &str, units: Vec<SemanticUnit>) -> UnitSource {
        UnitSource {
            id: id.to_string(),
            format: format.to_string(),
            units,
            path_label: Default::default(),
        }
    }

    const PARAMS: CompareParams = CompareParams {
        thresholds: Thresholds::REFERENCE,
        min_tokens: 50,
        min_lines: 5,
    };

    /// Embeds a text as the vector registered for its first word.
    struct Table(HashMap<String, Vec<f32>>);

    impl Embedder for Table {
        fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, String> {
            texts
                .iter()
                .map(|t| {
                    let key = t.split_whitespace().next().unwrap_or_default();
                    self.0
                        .get(key)
                        .cloned()
                        .ok_or(format!("no vector for {key}"))
                })
                .collect()
        }
    }

    /// A unit vector along `axis` blended with `noise` of `noise_axis`.
    fn axis_vec(axis: usize, noise_axis: usize, noise: f32) -> Vec<f32> {
        let mut v = vec![0.0; 128];
        v[axis] = 1.0;
        v[noise_axis] += noise;
        v
    }

    /// Unrelated functions on both sides, so every background is big
    /// enough for a z-score.
    fn fillers(side: &str, grammar: &'static str, format: &str) -> Vec<UnitSource> {
        (0..30)
            .map(|k| {
                source(
                    &format!("{side}/filler{k}.x"),
                    format,
                    vec![unit(grammar, &format!("{side}filler{k}"), 1, 9, 60)],
                )
            })
            .collect()
    }

    /// An embedder knowing `named` and the fillers of both sides, which lie
    /// mostly on axes of their own.
    fn table(named: &[(&str, Vec<f32>)]) -> Table {
        let mut table: HashMap<String, Vec<f32>> = named
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        for (side, offset) in [("java", 64), ("python", 96)] {
            for k in 0..30 {
                let mut v = axis_vec(offset + k, 0, 0.15);
                v[1] = 0.15;
                table.insert(format!("{side}filler{k}"), v);
            }
        }
        Table(table)
    }

    /// The names of each pair, side 0 first, and how it was found.
    fn pair_names<'a>(
        sides: [&'a [UnitSource]; 2],
        result: &Comparison,
    ) -> Vec<(&'a str, &'a str, MatchedBy)> {
        let name = |index: usize| {
            let f = result.functions[index];
            sides[f.side][f.source].units[f.unit].name.as_str()
        };
        result
            .pairs
            .iter()
            .map(|p| (name(p.a), name(p.b), p.matched_by))
            .collect()
    }

    #[test]
    fn a_ported_function_pairs_by_its_code_and_a_missing_one_stays_unpaired() {
        let mut java = vec![source(
            "java/QrCode.java",
            "java",
            vec![
                unit("java", "drawVersion", 10, 20, 120),
                unit("java", "makeKanji", 40, 20, 120),
            ],
        )];
        java.extend(fillers("java", "java", "java"));
        let mut python = vec![source(
            "python/qrcodegen.py",
            "python",
            vec![unit("python", "draw_version_bits", 10, 15, 90)],
        )];
        python.extend(fillers("python", "python", "python"));
        let embedder = table(&[
            ("drawVersion", axis_vec(0, 2, 0.4)),
            ("draw_version_bits", axis_vec(0, 3, 0.5)),
            ("makeKanji", axis_vec(1, 2, 0.1)),
        ]);
        let sides = [java.as_slice(), python.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(
            pair_names(sides, &result),
            vec![("drawVersion", "draw_version_bits", MatchedBy::Code)]
        );
        let paired = result.paired();
        let missing: Vec<&str> = result
            .functions
            .iter()
            .zip(&paired)
            .filter(|(f, p)| f.counted && !**p && f.source == 0)
            .map(|(f, _)| sides[f.side][f.source].units[f.unit].name.as_str())
            .collect();
        assert_eq!(missing, vec!["makeKanji"]);
    }

    #[test]
    fn functions_of_one_side_never_pair() {
        let java = vec![
            source("java/A.java", "java", vec![unit("java", "twinA", 1, 9, 60)]),
            source("java/B.java", "java", vec![unit("java", "twinB", 1, 9, 60)]),
        ];
        let python = fillers("python", "python", "python");
        let embedder = table(&[
            ("twinA", axis_vec(0, 1, 0.1)),
            ("twinB", axis_vec(0, 1, 0.2)),
        ]);
        let result = compare([&java, &python], &embedder, &PARAMS).unwrap();
        assert!(result.pairs.is_empty(), "{:?}", result.pairs);
    }

    #[test]
    fn a_short_port_pairs_by_its_name() {
        // The Python version is under --min-tokens, so step 1 does not see
        // it; the name and the similarity pair it.
        let mut java = vec![source(
            "java/QrCode.java",
            "java",
            vec![unit("java", "finderPenaltyAddHistory", 10, 8, 70)],
        )];
        java.extend(fillers("java", "java", "java"));
        let mut python = vec![source(
            "python/qrcodegen.py",
            "python",
            vec![unit("python", "_finder_penalty_add_history", 10, 3, 25)],
        )];
        python.extend(fillers("python", "python", "python"));
        let embedder = table(&[
            ("finderPenaltyAddHistory", axis_vec(0, 2, 0.5)),
            ("_finder_penalty_add_history", axis_vec(0, 3, 0.6)),
        ]);
        let sides = [java.as_slice(), python.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(
            pair_names(sides, &result),
            vec![(
                "finderPenaltyAddHistory",
                "_finder_penalty_add_history",
                MatchedBy::Name
            )]
        );
        let python_fn = result.functions[result.pairs[0].b];
        assert!(!python_fn.counted, "a short partner does not count");
    }

    #[test]
    fn namesakes_that_do_different_things_do_not_pair() {
        let java = vec![source(
            "java/Reader.java",
            "java",
            vec![unit("java", "status", 1, 9, 60)],
        )];
        let python = vec![source(
            "python/writer.py",
            "python",
            vec![unit("python", "Status", 1, 9, 60)],
        )];
        let embedder = table(&[
            ("status", axis_vec(0, 2, 0.1)),
            ("Status", axis_vec(1, 3, 0.1)),
        ]);
        let result = compare([&java, &python], &embedder, &PARAMS).unwrap();
        assert!(result.pairs.is_empty(), "{:?}", result.pairs);
    }

    #[test]
    fn namesakes_pair_best_first_and_once() {
        // Two `toString`s per side, the Kotlin ones too short for step 1:
        // each pairs with the one it resembles.
        let java = vec![
            source(
                "java/A.java",
                "java",
                vec![unit("java", "toString", 1, 9, 60)],
            ),
            source(
                "java/B.java",
                "java",
                vec![unit("java", "toString", 20, 9, 60)],
            ),
        ];
        let kotlin = vec![
            source(
                "kt/A.kt",
                "kotlin",
                vec![unit("kotlin", "toString", 1, 2, 20)],
            ),
            source(
                "kt/B.kt",
                "kotlin",
                vec![unit("kotlin", "toString", 20, 2, 20)],
            ),
        ];
        // Vectors by position: the table keys on the first word, so give
        // each function a text of its own.
        let mut sides = [java, kotlin];
        for (s, prefix) in sides.iter_mut().zip(["j", "k"]) {
            for (k, src) in s.iter_mut().enumerate() {
                src.units[0].text = format!("{prefix}{k} body");
            }
        }
        let embedder = table(&[
            ("j0", axis_vec(0, 2, 0.3)),
            ("j1", axis_vec(1, 2, 0.3)),
            ("k0", axis_vec(1, 3, 0.4)),
            ("k1", axis_vec(0, 3, 0.4)),
        ]);
        let result = compare([&sides[0], &sides[1]], &embedder, &PARAMS).unwrap();
        let files: Vec<(&str, &str)> = result
            .pairs
            .iter()
            .map(|p| {
                let file = |i: usize| {
                    let f = result.functions[i];
                    sides[f.side][f.source].id.as_str()
                };
                (file(p.a), file(p.b))
            })
            .collect();
        assert_eq!(
            files,
            vec![("java/A.java", "kt/B.kt"), ("java/B.java", "kt/A.kt")]
        );
    }

    #[test]
    fn a_function_keeps_its_counterpart_not_every_lookalike() {
        // Three stem filters per side with the same `incrementToken`: the
        // rule of --semantic pairs each with all three of the other side,
        // a port has one counterpart, here the one in the file of the same
        // name (#1162).
        let filters = ["Arabic", "Czech", "Greek"];
        let mut java: Vec<UnitSource> = filters
            .iter()
            .map(|f| {
                source(
                    &format!("java/{f}StemFilter.java"),
                    "java",
                    vec![unit("java", "incrementToken", 10, 20, 120)],
                )
            })
            .collect();
        java.extend(fillers("java", "java", "java"));
        let mut csharp: Vec<UnitSource> = filters
            .iter()
            .rev()
            .map(|f| {
                source(
                    &format!("csharp/{f}StemFilter.cs"),
                    "csharp",
                    vec![unit("csharp", "IncrementToken", 10, 20, 120)],
                )
            })
            .collect();
        csharp.extend(fillers("python", "csharp", "csharp"));
        let embedder = table(&[
            ("incrementToken", axis_vec(0, 2, 0.3)),
            ("IncrementToken", axis_vec(0, 3, 0.3)),
        ]);
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        let file = |i: usize| {
            let f = result.functions[i];
            sides[f.side][f.source].id.as_str()
        };
        let mut files: Vec<(&str, &str)> = result
            .pairs
            .iter()
            .map(|p| (file(p.a), file(p.b)))
            .collect();
        files.sort_unstable();
        assert_eq!(
            files,
            vec![
                ("java/ArabicStemFilter.java", "csharp/ArabicStemFilter.cs"),
                ("java/CzechStemFilter.java", "csharp/CzechStemFilter.cs"),
                ("java/GreekStemFilter.java", "csharp/GreekStemFilter.cs"),
            ]
        );
    }

    /// Three `incrementToken`s per side in files named after `java` and
    /// `cs`, with the vector of each function given by `vector(side, k)`.
    fn stem_filters(
        names: [&[&str]; 2],
        vector: impl Fn(usize, usize) -> Vec<f32>,
    ) -> (Vec<UnitSource>, Vec<UnitSource>, Table) {
        let mut named = Vec::new();
        let mut sides = [Vec::new(), Vec::new()];
        for (side, (folder, ext, grammar)) in [("java", "java", "java"), ("csharp", "cs", "csharp")]
            .into_iter()
            .enumerate()
        {
            for (k, name) in names[side].iter().enumerate() {
                let mut u = unit(grammar, "incrementToken", 10, 20, 120);
                u.text = format!("{grammar}{k} body");
                named.push((format!("{grammar}{k}"), vector(side, k)));
                sides[side].push(source(&format!("{folder}/{name}.{ext}"), grammar, vec![u]));
            }
        }
        let [mut java, mut csharp] = sides;
        java.extend(fillers("java", "java", "java"));
        csharp.extend(fillers("python", "csharp", "csharp"));
        let named: Vec<(&str, Vec<f32>)> =
            named.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        (java, csharp, table(&named))
    }

    fn pair_files(sides: [&[UnitSource]; 2], result: &Comparison) -> Vec<(String, String)> {
        let file = |i: usize| {
            let f = result.functions[i];
            sides[f.side][f.source].id.clone()
        };
        let mut files: Vec<(String, String)> = result
            .pairs
            .iter()
            .map(|p| (file(p.a), file(p.b)))
            .collect();
        files.sort_unstable();
        files
    }

    #[test]
    fn equal_lookalikes_without_a_telling_name_pair_one_to_one() {
        // Nothing tells the three apart: no file names in common, the same
        // vectors. Each still gets one partner, not all three the first.
        let (java, csharp, embedder) = stem_filters(
            [&["Alpha", "Beta", "Gamma"], &["One", "Two", "Three"]],
            |side, _| axis_vec(0, 2 + side, 0.3),
        );
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(result.pairs.len(), 3, "{:?}", pair_files(sides, &result));
        let paired = result.paired();
        assert_eq!(paired.iter().filter(|p| **p).count(), 6);
    }

    #[test]
    fn a_near_tie_goes_to_the_file_of_the_same_name() {
        // Arabic.java scores a little higher with Greek.cs than with its own
        // port, as two copies that differ in a class name do.
        let filters: &[&str] = &["ArabicStemFilter", "GreekStemFilter"];
        let (java, csharp, embedder) = stem_filters([filters, filters], |side, k| {
            let mut v = axis_vec(0, 2 + side, 0.3);
            v[10 + k] = if side == 0 { 0.02 } else { 0.0 };
            if side == 1 && k == 1 {
                v[10] = 0.03;
            }
            v
        });
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(
            pair_files(sides, &result),
            vec![
                (
                    "java/ArabicStemFilter.java".to_string(),
                    "csharp/ArabicStemFilter.cs".to_string()
                ),
                (
                    "java/GreekStemFilter.java".to_string(),
                    "csharp/GreekStemFilter.cs".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_generic_file_name_takes_its_folder_along() {
        assert_eq!(file_key("src/auth/index.ts"), "auth/index");
        assert_eq!(file_key("rust/auth/mod.rs"), "auth/mod");
        assert_ne!(
            file_key("src/billing/index.ts"),
            file_key("rust/auth/index.rs")
        );
        assert_eq!(
            file_key("lucene/TermQuery.java"),
            file_key("net/TermQuery.cs")
        );
        assert_eq!(file_key("pkg/__init__.py"), "pkg/init");
    }

    #[test]
    fn a_lookalike_without_a_better_partner_keeps_its_pair() {
        // `parse` of Parser.java is the best match of `Parse` in Parser.cs
        // and of `Scan` in Lexer.cs. `Scan` has nothing better, so it keeps
        // its pair: what counts as ported does not change.
        let mut java = vec![source(
            "java/Parser.java",
            "java",
            vec![unit("java", "parse", 10, 20, 120)],
        )];
        java.extend(fillers("java", "java", "java"));
        let mut csharp = vec![
            source(
                "csharp/Parser.cs",
                "csharp",
                vec![unit("csharp", "Parse", 10, 20, 120)],
            ),
            source(
                "csharp/Lexer.cs",
                "csharp",
                vec![unit("csharp", "Scan", 10, 20, 120)],
            ),
        ];
        csharp.extend(fillers("python", "csharp", "csharp"));
        let embedder = table(&[
            ("parse", axis_vec(0, 2, 0.2)),
            ("Parse", axis_vec(0, 3, 0.2)),
            ("Scan", axis_vec(0, 4, 0.3)),
        ]);
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        let mut names = pair_names(sides, &result);
        names.sort_unstable_by_key(|n| n.1);
        assert_eq!(
            names,
            vec![
                ("parse", "Parse", MatchedBy::Code),
                ("parse", "Scan", MatchedBy::Code)
            ]
        );
    }

    #[test]
    fn anonymous_functions_take_no_part() {
        let java = vec![source(
            "java/A.java",
            "java",
            vec![
                unit("java", "<lambda>", 1, 9, 60),
                unit("java", "run", 20, 9, 60),
            ],
        )];
        let python = vec![source(
            "python/a.py",
            "python",
            vec![unit("python", "<lambda>", 1, 9, 60)],
        )];
        let result = compare([&java, &python], &table(&[]), &PARAMS).unwrap();
        assert_eq!(result.functions.len(), 1);
        assert!(result.pairs.is_empty());
    }

    #[test]
    fn a_namesake_in_another_module_does_not_take_the_pair() {
        // Two plugins per side. `load` pairs by code in both, which links
        // android/camera with ios/camera and android/nfc with ios/nfc; the
        // short `checkPermissions` of the nfc plugin pairs with its own
        // namesake, even though camera's is more similar, and camera's
        // `status`, alone on the Android side, finds no partner in nfc.
        let android = vec![
            source(
                "android/camera/src/Camera.kt",
                "kotlin",
                vec![unit("kotlin", "cameraLoad", 1, 9, 60)],
            ),
            source(
                "android/nfc/src/Nfc.kt",
                "kotlin",
                vec![
                    unit("kotlin", "nfcLoad", 1, 9, 60),
                    unit("kotlin", "checkPermissions", 20, 9, 60),
                ],
            ),
            source(
                "android/camera/src/Status.kt",
                "kotlin",
                vec![unit("kotlin", "status", 1, 9, 60)],
            ),
        ];
        let ios = vec![
            source(
                "ios/camera/Sources/Camera.swift",
                "swift",
                vec![
                    unit("swift", "cameraLoadIos", 1, 9, 60),
                    unit("swift", "checkPermissions", 20, 2, 20),
                ],
            ),
            source(
                "ios/nfc/Sources/Nfc.swift",
                "swift",
                vec![
                    unit("swift", "nfcLoadIos", 1, 9, 60),
                    unit("swift", "checkPermissions", 20, 2, 20),
                    unit("swift", "status", 40, 2, 20),
                ],
            ),
        ];
        let mut sides = [android, ios];
        // Distinct texts for the namesakes, keyed by file.
        for (side, prefix) in sides.iter_mut().zip(["a", "i"]) {
            for (k, src) in side.iter_mut().enumerate() {
                for u in &mut src.units {
                    if matches!(u.name.as_str(), "checkPermissions" | "status") {
                        u.text = format!("{prefix}{k}{} body", u.name);
                    }
                }
            }
        }
        let embedder = table(&[
            ("cameraLoad", axis_vec(0, 5, 0.2)),
            ("cameraLoadIos", axis_vec(0, 6, 0.2)),
            ("nfcLoad", axis_vec(1, 5, 0.2)),
            ("nfcLoadIos", axis_vec(1, 6, 0.2)),
            ("a1checkPermissions", axis_vec(2, 5, 0.2)),
            ("i0checkPermissions", axis_vec(2, 6, 0.1)),
            ("i1checkPermissions", axis_vec(2, 6, 0.6)),
            ("a2status", axis_vec(3, 5, 0.2)),
            ("i1status", axis_vec(3, 6, 0.2)),
        ]);
        let result = compare([&sides[0], &sides[1]], &embedder, &PARAMS).unwrap();
        let described: Vec<(&str, &str, MatchedBy)> = result
            .pairs
            .iter()
            .map(|p| {
                let file = |i: usize| {
                    let f = result.functions[i];
                    sides[f.side][f.source].id.as_str()
                };
                (file(p.a), file(p.b), p.matched_by)
            })
            .collect();
        assert_eq!(
            described,
            vec![
                (
                    "android/camera/src/Camera.kt",
                    "ios/camera/Sources/Camera.swift",
                    MatchedBy::Code
                ),
                (
                    "android/nfc/src/Nfc.kt",
                    "ios/nfc/Sources/Nfc.swift",
                    MatchedBy::Code
                ),
                (
                    "android/nfc/src/Nfc.kt",
                    "ios/nfc/Sources/Nfc.swift",
                    MatchedBy::Name
                ),
            ]
        );
    }

    #[test]
    fn one_stray_code_pair_does_not_link_two_modules_for_names() {
        // android/notify pairs by code twice with ios/notify and once with
        // ios/scan, whose own pairs go mostly to android/scan. The `status`
        // of android/notify has a namesake only in ios/scan, which neither
        // module pairs with most, so the two stay unpaired.
        let android = vec![
            source(
                "android/notify/src/Notify.kt",
                "kotlin",
                vec![
                    unit("kotlin", "show", 1, 9, 60),
                    unit("kotlin", "cancel", 20, 9, 60),
                    unit("kotlin", "permission", 40, 9, 60),
                    unit("kotlin", "status", 60, 9, 60),
                ],
            ),
            source(
                "android/scan/src/Scan.kt",
                "kotlin",
                vec![
                    unit("kotlin", "start", 1, 9, 60),
                    unit("kotlin", "stop", 20, 9, 60),
                ],
            ),
        ];
        let ios = vec![
            source(
                "ios/notify/Sources/Notify.swift",
                "swift",
                vec![
                    unit("swift", "showIos", 1, 9, 60),
                    unit("swift", "cancelIos", 20, 9, 60),
                ],
            ),
            source(
                "ios/scan/Sources/Scan.swift",
                "swift",
                vec![
                    unit("swift", "permissionIos", 1, 9, 60),
                    unit("swift", "Status", 20, 2, 20),
                    unit("swift", "startIos", 40, 9, 60),
                    unit("swift", "stopIos", 60, 9, 60),
                ],
            ),
        ];
        let embedder = table(&[
            ("show", axis_vec(0, 5, 0.2)),
            ("showIos", axis_vec(0, 6, 0.2)),
            ("cancel", axis_vec(1, 5, 0.2)),
            ("cancelIos", axis_vec(1, 6, 0.2)),
            ("permission", axis_vec(2, 5, 0.2)),
            ("permissionIos", axis_vec(2, 6, 0.2)),
            ("status", axis_vec(3, 5, 0.2)),
            ("Status", axis_vec(3, 6, 0.2)),
            ("start", axis_vec(7, 5, 0.2)),
            ("startIos", axis_vec(7, 6, 0.2)),
            ("stop", axis_vec(8, 5, 0.2)),
            ("stopIos", axis_vec(8, 6, 0.2)),
        ]);
        let sides = [android.as_slice(), ios.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(
            pair_names(sides, &result),
            vec![
                ("show", "showIos", MatchedBy::Code),
                ("cancel", "cancelIos", MatchedBy::Code),
                ("permission", "permissionIos", MatchedBy::Code),
                ("start", "startIos", MatchedBy::Code),
                ("stop", "stopIos", MatchedBy::Code),
            ]
        );
    }

    #[test]
    fn modules_are_the_folders_under_the_shared_one() {
        assert_eq!(
            modules(&[
                "/r/android/nfc/src/main/Nfc.kt",
                "/r/android/camera/src/Camera.kt",
                "/r/android/Root.kt",
            ]),
            vec!["nfc", "camera", ""]
        );
        assert_eq!(modules(&["/r/java/A.java", "/r/java/B.java"]), vec!["", ""]);
        // A build script next to the app does not merge the modules.
        assert_eq!(
            modules(&[
                "/r/android/build.gradle.kts",
                "/r/android/app/src/main/java/camera/Camera.kt",
                "/r/android/app/src/main/java/nfc/Nfc.kt",
            ]),
            vec!["", "camera", "nfc"]
        );
        assert_eq!(modules(&["/r/java/x/A.java"]), vec![""]);
        assert!(modules(&[]).is_empty());
    }

    #[test]
    fn modules_descend_while_one_folder_holds_nearly_all_files() {
        // 9 files under `lucene/` (core, analysis, codecs) + 1 in `dev-tools/`:
        // 90% in one folder descends into its sub-modules while keeping the
        // minority folder distinct.
        let mut files = vec![
            "/r/lucene/core/A.java",
            "/r/lucene/core/B.java",
            "/r/lucene/core/C.java",
            "/r/lucene/analysis/D.java",
            "/r/lucene/analysis/E.java",
            "/r/lucene/analysis/F.java",
            "/r/lucene/codecs/G.java",
            "/r/lucene/codecs/H.java",
            "/r/lucene/codecs/I.java",
            "/r/dev-tools/Tool.java",
        ];
        assert_eq!(
            modules(&files),
            vec![
                "core",
                "core",
                "core",
                "analysis",
                "analysis",
                "analysis",
                "codecs",
                "codecs",
                "codecs",
                "dev-tools",
            ]
        );

        // Nested dominant folders (`src/java/` holding >= 90%) descend
        // repeatedly until sub-modules split below 90%.
        files.push("/r/lucene/core/J.java");
        let nested = [
            "/r/src/java/core/A.java",
            "/r/src/java/core/B.java",
            "/r/src/java/core/C.java",
            "/r/src/java/core/D.java",
            "/r/src/java/core/E.java",
            "/r/src/java/analysis/F.java",
            "/r/src/java/analysis/G.java",
            "/r/src/java/analysis/H.java",
            "/r/src/java/codecs/I.java",
            "/r/websites/Site.java",
        ];
        assert_eq!(
            modules(&nested),
            vec![
                "core", "core", "core", "core", "core", "analysis", "analysis", "analysis",
                "codecs", "websites",
            ]
        );

        // Below 90% (8 of 9 = 88.9%) stays at the shared folder.
        assert_eq!(
            modules(&[
                "/r/lucene/core/A.java",
                "/r/lucene/core/B.java",
                "/r/lucene/core/C.java",
                "/r/lucene/core/D.java",
                "/r/lucene/analysis/E.java",
                "/r/lucene/analysis/F.java",
                "/r/lucene/analysis/G.java",
                "/r/lucene/codecs/H.java",
                "/r/dev-tools/Tool.java",
            ]),
            vec![
                "lucene",
                "lucene",
                "lucene",
                "lucene",
                "lucene",
                "lucene",
                "lucene",
                "lucene",
                "dev-tools",
            ]
        );

        // A dominant folder with no subfolders of its own does not descend
        // (or it would collapse into "" alongside the other files).
        assert_eq!(
            modules(&[
                "/r/a/F1.java",
                "/r/a/F2.java",
                "/r/a/F3.java",
                "/r/a/F4.java",
                "/r/a/F5.java",
                "/r/a/F6.java",
                "/r/a/F7.java",
                "/r/a/F8.java",
                "/r/a/F9.java",
                "/r/b/Other.java",
            ]),
            vec!["a", "a", "a", "a", "a", "a", "a", "a", "a", "b"]
        );
    }

    #[test]
    fn a_giant_folder_does_not_merge_its_submodules_for_name_pairing() {
        // Side 0 has 9 files under `lucene/` (core, codecs) + 1 in `dev-tools/`;
        // side 1 has 9 files under `src/` (core, codecs) + 1 in `websites/`.
        // Step 1 links `core` <-> `core` and `codecs` <-> `codecs`, so a
        // namesake in `lucene/core` and `src/codecs` must stay unpaired.
        let mut java = Vec::new();
        let mut csharp = Vec::new();
        let mut vectors: Vec<(String, Vec<f32>)> = Vec::new();

        for k in 0..4 {
            let jname = format!("coreFn{k}");
            let cname = format!("CoreFn{k}");
            java.push(source(
                &format!("lucene/core/Core{k}.java"),
                "java",
                vec![unit("java", &jname, 1, 9, 60)],
            ));
            csharp.push(source(
                &format!("src/core/Core{k}.cs"),
                "csharp",
                vec![unit("csharp", &cname, 1, 9, 60)],
            ));
            vectors.push((jname, axis_vec(k, 40, 0.1)));
            vectors.push((cname, axis_vec(k, 41, 0.1)));
        }
        for k in 0..4 {
            let jname = format!("codecsFn{k}");
            let cname = format!("CodecsFn{k}");
            java.push(source(
                &format!("lucene/codecs/Codec{k}.java"),
                "java",
                vec![unit("java", &jname, 1, 9, 60)],
            ));
            csharp.push(source(
                &format!("src/codecs/Codec{k}.cs"),
                "csharp",
                vec![unit("csharp", &cname, 1, 9, 60)],
            ));
            vectors.push((jname, axis_vec(10 + k, 40, 0.1)));
            vectors.push((cname, axis_vec(10 + k, 41, 0.1)));
        }

        // The two misplaced namesakes: one in lucene/core, one in src/codecs.
        java.push(source(
            "lucene/core/Extra.java",
            "java",
            vec![unit("java", "flushBuffer", 1, 9, 60)],
        ));
        csharp.push(source(
            "src/codecs/Extra.cs",
            "csharp",
            vec![unit("csharp", "FlushBuffer", 1, 2, 20)],
        ));
        vectors.push(("flushBuffer".to_string(), axis_vec(20, 40, 0.2)));
        vectors.push(("FlushBuffer".to_string(), axis_vec(20, 41, 0.2)));

        // Minority folders keeping `lucene` and `src` at >= 90%.
        java.push(source(
            "dev-tools/Tool.java",
            "java",
            vec![unit("java", "toolTask", 1, 9, 60)],
        ));
        csharp.push(source(
            "websites/Site.cs",
            "csharp",
            vec![unit("csharp", "siteTask", 1, 9, 60)],
        ));
        vectors.push(("toolTask".to_string(), axis_vec(21, 40, 0.1)));
        vectors.push(("siteTask".to_string(), axis_vec(22, 41, 0.1)));

        let refs: Vec<(&str, Vec<f32>)> = vectors
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let embedder = table(&refs);
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        let names = pair_names(sides, &result);
        assert!(
            !names.iter().any(|&(a, _, _)| a == "flushBuffer"),
            "namesake across sub-modules must not pair: {names:?}"
        );
    }

    #[test]
    fn common_names_pair_only_between_linked_files() {
        // `close` appears on more than MAX_CALL_TARGETS (4) functions on side 0,
        // all inside the same module `core`. Side 1 links `A.cs` to `A.java`
        // via step 1, and also has an unlinked `Unrelated.cs` with `close`.
        // `A.java:close` pairs with `A.cs:close`, while `D.java:close` must NOT
        // pair with `Unrelated.cs:close`. Meanwhile `rareHelper` (<= MAX_CALL_TARGETS)
        // still pairs across unlinked files in the same module.
        let mut java = vec![
            source(
                "core/A.java",
                "java",
                vec![
                    unit("java", "alphaWork", 1, 9, 60),
                    with_text(unit("java", "close", 20, 9, 60), "jcloseA body"),
                ],
            ),
            source(
                "core/B.java",
                "java",
                vec![with_text(unit("java", "close", 1, 9, 60), "jcloseB body")],
            ),
            source(
                "core/C.java",
                "java",
                vec![with_text(unit("java", "close", 1, 9, 60), "jcloseC body")],
            ),
            source(
                "core/D.java",
                "java",
                vec![
                    with_text(unit("java", "close", 1, 9, 60), "jcloseD body"),
                    unit("java", "rareHelper", 20, 9, 60),
                ],
            ),
        ];
        java.extend(fillers("java", "java", "java"));
        let mut csharp = vec![
            source(
                "net/A.cs",
                "csharp",
                vec![
                    unit("csharp", "AlphaWork", 1, 9, 60),
                    with_text(unit("csharp", "Close", 20, 2, 20), "ccloseA body"),
                ],
            ),
            source(
                "net/Unrelated.cs",
                "csharp",
                vec![
                    with_text(unit("csharp", "Close", 1, 2, 20), "ccloseU body"),
                    unit("csharp", "RareHelper", 10, 2, 20),
                ],
            ),
        ];
        csharp.extend(fillers("python", "csharp", "csharp"));
        let embedder = table(&[
            ("alphaWork", axis_vec(0, 2, 0.2)),
            ("AlphaWork", axis_vec(0, 3, 0.2)),
            ("jcloseA", axis_vec(4, 2, 0.3)),
            ("jcloseB", axis_vec(5, 2, 0.1)),
            ("jcloseC", axis_vec(6, 2, 0.1)),
            ("jcloseD", axis_vec(7, 2, 0.3)),
            ("ccloseA", axis_vec(4, 3, 0.3)),
            ("ccloseU", axis_vec(7, 3, 0.3)),
            ("rareHelper", axis_vec(8, 2, 0.3)),
            ("RareHelper", axis_vec(8, 3, 0.3)),
        ]);
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        let file_pairs = pair_files(sides, &result);
        assert!(
            file_pairs.contains(&("core/A.java".to_string(), "net/A.cs".to_string())),
            "linked files must pair common name: {file_pairs:?}"
        );
        assert!(
            !result.pairs.iter().any(|p| {
                let f = result.functions[p.a];
                sides[f.side][f.source].id == "core/D.java"
                    && sides[f.side][f.source].units[f.unit].name == "close"
            }),
            "common name must not pair across unlinked files: {file_pairs:?}"
        );
        assert!(
            pair_names(sides, &result).contains(&("rareHelper", "RareHelper", MatchedBy::Name)),
            "rare name may still pair across unlinked files in the same module"
        );
    }

    #[test]
    fn common_name_count_includes_step_1_pairs_and_keeps_tests_apart() {
        // Side 0 has 2 `parse` functions that pair in step 1 and 2 left
        // unpaired (4 total > MAX_CALL_TARGETS), so the remaining unpaired
        // `parse` does not pair with an unlinked file on side 1. Meanwhile
        // `rareHelper` appears once in code and 4 times in tests: the tests do
        // not block the code function from pairing across unlinked files.
        let test = |u: SemanticUnit| SemanticUnit { test: true, ..u };
        let mut java = vec![
            source(
                "core/P1.java",
                "java",
                vec![with_text(unit("java", "parse", 1, 9, 60), "jparse1 body")],
            ),
            source(
                "core/P2.java",
                "java",
                vec![with_text(unit("java", "parse", 1, 9, 60), "jparse2 body")],
            ),
            source(
                "core/P3.java",
                "java",
                vec![with_text(unit("java", "parse", 1, 9, 60), "jparse3 body")],
            ),
            source(
                "core/P4.java",
                "java",
                vec![
                    with_text(unit("java", "parse", 1, 9, 60), "jparse4 body"),
                    unit("java", "rareHelper", 20, 9, 60),
                ],
            ),
            source(
                "core/T1.java",
                "java",
                vec![
                    test(with_text(
                        unit("java", "test_rare_helper", 1, 9, 60),
                        "trare1 body",
                    )),
                    test(with_text(
                        unit("java", "test_rare_helper", 20, 9, 60),
                        "trare2 body",
                    )),
                    test(with_text(
                        unit("java", "test_rare_helper", 40, 9, 60),
                        "trare3 body",
                    )),
                    test(with_text(
                        unit("java", "test_rare_helper", 60, 9, 60),
                        "trare4 body",
                    )),
                ],
            ),
        ];
        java.extend(fillers("java", "java", "java"));
        let mut csharp = vec![
            source(
                "net/P1.cs",
                "csharp",
                vec![with_text(unit("csharp", "Parse", 1, 9, 60), "cparse1 body")],
            ),
            source(
                "net/P2.cs",
                "csharp",
                vec![with_text(unit("csharp", "Parse", 1, 9, 60), "cparse2 body")],
            ),
            source(
                "net/Other.cs",
                "csharp",
                vec![
                    with_text(unit("csharp", "Parse", 1, 2, 20), "cparseO body"),
                    unit("csharp", "RareHelper", 10, 2, 20),
                ],
            ),
        ];
        csharp.extend(fillers("python", "csharp", "csharp"));
        let embedder = table(&[
            ("jparse1", axis_vec(0, 2, 0.2)),
            ("cparse1", axis_vec(0, 3, 0.2)),
            ("jparse2", axis_vec(1, 2, 0.2)),
            ("cparse2", axis_vec(1, 3, 0.2)),
            ("jparse3", axis_vec(4, 2, 0.1)),
            ("jparse4", axis_vec(5, 2, 0.3)),
            ("cparseO", axis_vec(5, 3, 0.3)),
            ("rareHelper", axis_vec(6, 2, 0.3)),
            ("RareHelper", axis_vec(6, 3, 0.3)),
            ("trare1", axis_vec(7, 2, 0.1)),
            ("trare2", axis_vec(8, 2, 0.1)),
            ("trare3", axis_vec(9, 2, 0.1)),
            ("trare4", axis_vec(10, 2, 0.1)),
        ]);
        let sides = [java.as_slice(), csharp.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        let names = pair_names(sides, &result);
        assert!(
            !names
                .iter()
                .any(|&(a, _, by)| a == "parse" && by == MatchedBy::Name),
            "step-1 pairs still count toward common-name limit: {names:?}"
        );
        assert!(
            names.contains(&("rareHelper", "RareHelper", MatchedBy::Name)),
            "test functions sharing the name must not block code pairing: {names:?}"
        );
    }

    #[test]
    fn a_test_pairs_only_with_a_test() {
        // The Python test is closer to the Java code than to the Java
        // test, but tests and code never pair: the tests pair with each
        // other, the Java code stays unpaired.
        let mut java = vec![source(
            "java/Money.java",
            "java",
            vec![
                unit("java", "roundCents", 10, 9, 60),
                SemanticUnit {
                    test: true,
                    ..unit("java", "roundsCentsTest", 30, 9, 60)
                },
            ],
        )];
        java.extend(fillers("java", "java", "java"));
        let mut python = vec![source(
            "python/test_money.py",
            "python",
            vec![SemanticUnit {
                test: true,
                ..unit("python", "test_rounds_cents", 10, 9, 60)
            }],
        )];
        python.extend(fillers("python", "python", "python"));
        let embedder = table(&[
            ("roundCents", axis_vec(0, 2, 0.1)),
            ("roundsCentsTest", axis_vec(0, 3, 0.9)),
            ("test_rounds_cents", axis_vec(0, 4, 0.2)),
        ]);
        let sides = [java.as_slice(), python.as_slice()];
        let result = compare(sides, &embedder, &PARAMS).unwrap();
        assert_eq!(
            pair_names(sides, &result),
            vec![("roundsCentsTest", "test_rounds_cents", MatchedBy::Code)]
        );
        assert!(result.functions[result.pairs[0].a].test);
    }

    /// `unit` with `text` for its code.
    fn with_text(u: SemanticUnit, text: &str) -> SemanticUnit {
        SemanticUnit {
            text: text.to_string(),
            ..u
        }
    }

    #[test]
    fn calls_resolve_by_name_within_a_side() {
        let items: Vec<Item> = [0u32, 0, 1, 2, 3, 4, 5]
            .iter()
            .enumerate()
            .map(|(k, &file)| Item {
                source: 0,
                unit: k,
                file,
            })
            .collect();
        let units = [
            // 0: calls a helper in its own file, one in another file, a
            // name five files carry, and itself.
            with_text(
                unit("rust", "main", 1, 9, 60),
                "fn main() { local(); shared(); render(); main(); }",
            ),
            with_text(unit("rust", "local", 20, 9, 60), "fn local() {}"),
            with_text(unit("rust", "shared", 1, 9, 60), "fn shared() {}"),
            with_text(unit("rust", "render", 1, 9, 60), "fn render() {}"),
            with_text(unit("rust", "render", 1, 9, 60), "fn render() {}"),
            with_text(unit("rust", "render", 1, 9, 60), "fn render() {}"),
            with_text(unit("rust", "render", 1, 9, 60), "fn render() {}"),
        ];
        // `render` is in four files: too common, no edge.
        let calls = call_graph(&items, |item| &units[item.unit], |_| 0);
        assert_eq!(calls, vec![(0, 1), (0, 2)]);
        // On another side nothing resolves.
        let calls = call_graph(&items, |item| &units[item.unit], |i| usize::from(i > 0));
        assert!(calls.is_empty(), "{calls:?}");
    }

    #[test]
    fn a_local_namesake_wins_and_tests_are_callers_not_callees() {
        let items: Vec<Item> = [0u32, 0, 1, 2]
            .iter()
            .enumerate()
            .map(|(k, &file)| Item {
                source: 0,
                unit: k,
                file,
            })
            .collect();
        let units = [
            with_text(unit("oxc", "run", 1, 9, 60), "function run() { parse(1) }"),
            with_text(unit("oxc", "parse", 20, 9, 60), "function parse(x) {}"),
            with_text(unit("oxc", "parse", 1, 9, 60), "function parse(x) {}"),
            SemanticUnit {
                test: true,
                ..with_text(unit("oxc", "run", 1, 9, 60), "it('run', () => { run () })")
            },
        ];
        let calls = call_graph(&items, |item| &units[item.unit], |_| 0);
        assert_eq!(
            calls,
            vec![(0, 1), (3, 0)],
            "the test titled `run` calls `run`"
        );
    }

    /// `items` in `files`, one function each.
    fn items_in(files: &[u32]) -> Vec<Item> {
        files
            .iter()
            .enumerate()
            .map(|(k, &file)| Item {
                source: 0,
                unit: k,
                file,
            })
            .collect()
    }

    #[test]
    fn a_test_calls_the_helpers_of_the_tests_first() {
        // `assertEquals` is a helper of a test base class and a private
        // helper of a benchmark in the code; `newSearcher` a helper in the
        // test's own file and a factory method in the code; `hits` is code
        // alone. A helper's own header is no call.
        let items = items_in(&[0, 1, 2, 0, 3, 4]);
        let test = |u: SemanticUnit| SemanticUnit { test: true, ..u };
        let units = [
            test(with_text(
                unit("java", "testSearch", 1, 9, 60),
                "void testSearch() { assertEquals(1, hits(newSearcher())); }",
            )),
            test(with_text(
                unit("java", "assertEquals", 1, 9, 60),
                "void assertEquals(int a, int b) {}",
            )),
            with_text(
                unit("java", "assertEquals", 1, 9, 60),
                "private static void assertEquals(int a, int b) {}",
            ),
            test(with_text(
                unit("java", "newSearcher", 20, 9, 60),
                "Searcher newSearcher() { return null; }",
            )),
            with_text(
                unit("java", "newSearcher", 1, 9, 60),
                "Searcher newSearcher() { return null; }",
            ),
            with_text(
                unit("java", "hits", 1, 9, 60),
                "int hits(Searcher s) { return 0; }",
            ),
        ];
        let calls = call_graph(&items, |item| &units[item.unit], |_| 0);
        assert_eq!(calls, vec![(0, 5)]);
    }

    #[test]
    fn code_calls_code_however_many_tests_share_its_name() {
        // `flush` calls the one `put` of the code; three fakes in the tests
        // carry the name too.
        let items = items_in(&[0, 1, 2, 3, 4]);
        let test = |u: SemanticUnit| SemanticUnit { test: true, ..u };
        let units = [
            with_text(
                unit("java", "flush", 1, 9, 60),
                "void flush() { put(key, value); }",
            ),
            with_text(unit("java", "put", 1, 9, 60), "void put(K k, V v) {}"),
            test(with_text(
                unit("java", "put", 1, 9, 60),
                "void put(K k, V v) {}",
            )),
            test(with_text(
                unit("java", "put", 1, 9, 60),
                "void put(K k, V v) {}",
            )),
            test(with_text(
                unit("java", "put", 1, 9, 60),
                "void put(K k, V v) {}",
            )),
        ];
        let calls = call_graph(&items, |item| &units[item.unit], |_| 0);
        assert_eq!(calls, vec![(0, 1)]);
    }

    #[test]
    fn a_port_not_started_yet_is_ready_from_its_leaves() {
        // The target is empty, so nothing pairs; the function that calls
        // nothing is ready and its caller waits for it.
        let java = vec![source(
            "java/A.java",
            "java",
            vec![
                with_text(unit("java", "run", 1, 9, 60), "void run() { helper(); }"),
                with_text(unit("java", "helper", 20, 9, 60), "void helper() {}"),
            ],
        )];
        let result = compare([&java, &[]], &table(&[]), &PARAMS).unwrap();
        assert_eq!(result.calls, vec![(0, 1)]);
        assert_eq!(result.ready(), vec![false, true]);
    }

    #[test]
    fn a_page_waits_for_the_components_it_renders() {
        // A JSX element calls the component, short name or not; the
        // components render no other and are ready.
        let page = "function EditUserPage() { return <EditUserForm><Row /></EditUserForm>; }";
        let tsx = vec![
            source(
                "web/page.tsx",
                "tsx",
                vec![with_text(unit("oxc", "EditUserPage", 1, 9, 60), page)],
            ),
            source(
                "web/EditUserForm.tsx",
                "tsx",
                vec![with_text(
                    unit("oxc", "EditUserForm", 1, 9, 60),
                    "function EditUserForm() { return <form />; }",
                )],
            ),
            source(
                "web/Row.tsx",
                "tsx",
                vec![with_text(
                    unit("oxc", "Row", 1, 9, 60),
                    "function Row() { return <tr />; }",
                )],
            ),
        ];
        let result = compare([&tsx, &[]], &table(&[]), &PARAMS).unwrap();
        assert_eq!(result.calls, vec![(0, 1), (0, 2)]);
        assert_eq!(result.ready(), vec![false, true, true]);
    }

    #[test]
    fn a_function_is_ready_when_all_it_calls_is_ported() {
        let f = |side, counted| FunctionRef {
            side,
            source: 0,
            unit: 0,
            counted,
            test: false,
        };
        let pair = |a, b| Pair {
            a,
            b,
            similarity: 0.9,
            level: Level::High,
            matched_by: MatchedBy::Code,
        };
        // Side 0: 0 calls 1 (ported) -> ready; 2 calls 3 (not ported) ->
        // blocked; 3 calls nothing -> ready; 4 and 5 call each other ->
        // neither; 6 is too small to count.
        let comparison = Comparison {
            functions: vec![
                f(0, true),
                f(0, true),
                f(0, true),
                f(0, true),
                f(0, true),
                f(0, true),
                f(0, false),
                f(1, true),
            ],
            pairs: vec![pair(1, 7)],
            calls: vec![(0, 1), (2, 3), (4, 5), (5, 4)],
        };
        assert_eq!(
            comparison.ready(),
            vec![true, false, false, true, false, false, false, false]
        );
    }

    #[test]
    fn levels_follow_the_model_scale() {
        // CodeRankEmbed: 0.4125 across, 0.6375 within, group floor 0.7125.
        let bars = Thresholds {
            across: 0.4125,
            within: 0.6375,
            near_best: 0.075,
            group_floor: 0.7125,
        };
        let level = |s, same| Level::of(s, same, &bars);
        assert_eq!(level(0.45, false), Level::Low);
        assert_eq!(level(0.5625, false), Level::Medium);
        assert_eq!(level(0.69, false), Level::Medium);
        assert_eq!(level(0.7125, false), Level::High);
        // Within one language the middle moves up with the threshold.
        assert_eq!(level(0.66, true), Level::Low);
        assert_eq!(level(0.68, true), Level::Medium);
        assert_eq!(level(0.9, true), Level::High);
        // jina-embeddings-v2-base-code: the group floor is 0.8.
        assert_eq!(
            Level::of(0.75, false, &Thresholds::REFERENCE),
            Level::Medium
        );
        assert_eq!(Level::of(0.8, false, &Thresholds::REFERENCE), Level::High);
    }

    #[test]
    fn name_keys_ignore_case_and_underscores() {
        for name in [
            "encodeBinary",
            "encode_binary",
            "_encode_binary",
            "EncodeBinary",
        ] {
            assert_eq!(name_key(name, false), "encodebinary");
        }
        assert_eq!(name_key("__init__", false), "init");
        // Test titles, as the JavaScript extractor names test callbacks.
        assert_eq!(
            name_key("rounds cents", true),
            name_key("rounds_cents", true)
        );
        for name in ["test_rounds_cents", "TestRoundsCents", "testRoundsCents"] {
            assert_eq!(name_key(name, true), "roundscents");
        }
        assert_eq!(name_key("test", true), "test", "a bare `test` stays");
        assert_eq!(name_key("tests the rounding", true), "teststherounding");
        assert_eq!(name_key("testing", true), "testing");
        // Code keeps its `test`: `testConnection` is not `connection`.
        assert_eq!(name_key("testConnection", false), "testconnection");
        assert_eq!(name_key("handles `null` input!", true), "handlesnullinput");
    }
}
