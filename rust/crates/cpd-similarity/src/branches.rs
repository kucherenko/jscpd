//! The `#elif` and `#else` branches of a C# file.
//!
//! The C# grammar parses the first branch of an `#if` and takes the rest, up
//! to the `#endif`, as one `preproc_else` token: the branches of one
//! conditional need not fit into one tree. The code in them is still code of
//! the file, so it is read in further rounds, each with the next branch in
//! the place of the first one.

use std::ops::Range;
use tree_sitter::Node;

/// Rounds for one file. A file needs one per branch and level of nesting, so
/// only a generated one gets here.
const MAX_ROUNDS: usize = 64;

/// Calls `parse` with `source` and, for C#, again for the branches the
/// grammar left out, until every branch was read. `parse` gets a text with
/// the byte offsets and lines of `source`, and hands the tree of it to the
/// [`Round`], which tells the functions that are new in this round.
pub fn each_round(source: &str, csharp: bool, mut parse: impl FnMut(&str, &mut Round)) {
    let mut round = Round {
        csharp,
        new: None,
        next: None,
    };
    parse(source, &mut round);
    for _ in 1..MAX_ROUNDS {
        let Some((text, new)) = round.next.take() else {
            return;
        };
        round.new = Some(new);
        parse(&text, &mut round);
    }
}

/// One parse of a file (see [`each_round`]).
pub struct Round {
    csharp: bool,
    /// The branches this round reads first; the whole file when `None`.
    new: Option<Vec<Range<usize>>>,
    next: Option<(String, Vec<Range<usize>>)>,
}

impl Round {
    /// Whether `node` was not in the rounds before. A function that only
    /// starts in a branch and shares its body with the others is not new.
    pub fn is_new(&self, node: Node) -> bool {
        self.new.as_ref().is_none_or(|branches| {
            branches
                .iter()
                .any(|b| b.start <= node.start_byte() && node.end_byte() <= b.end)
        })
    }

    /// Finds the branches that the tree under `root`, parsed from `text`,
    /// left out.
    pub fn finish(&mut self, root: Node, text: &str) {
        if self.csharp {
            self.next = next_branches(root, text);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    If,
    Elif,
    Else,
    Endif,
}

/// A line with a conditional directive.
struct Directive {
    kind: Kind,
    line: Range<usize>,
    /// Where its name starts, after the `#`.
    name: usize,
}

fn directives(text: &str) -> Vec<Directive> {
    let mut start = 0;
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        let range = start..start + line.len();
        start = range.end;
        let Some(rest) = line.trim_start().strip_prefix('#') else {
            continue;
        };
        let name = rest.trim_start();
        let word = name
            .split(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default();
        let kind = match word {
            "if" => Kind::If,
            "elif" => Kind::Elif,
            "else" => Kind::Else,
            "endif" => Kind::Endif,
            _ => continue,
        };
        found.push(Directive {
            kind,
            name: range.end - name.len(),
            line: range,
        });
    }
    found
}

/// `text` with the next branch of its conditionals in the place of the first
/// one, and where these branches are; `None` when the tree holds them all.
fn next_branches(root: Node, text: &str) -> Option<(String, Vec<Range<usize>>)> {
    let skipped = skipped(root);
    if skipped.is_empty() {
        return None;
    }
    let directives = directives(text);
    // The conditionals with a branch left out: the `#if`, the directive that
    // starts the branch, and the `#endif`.
    let mut groups: Vec<(usize, usize, Option<usize>, Range<usize>)> = Vec::new();
    // The open conditionals: the `#if`, and its place in `groups`.
    let mut open: Vec<(usize, Option<usize>)> = Vec::new();
    let mut skipped = skipped.into_iter().peekable();
    for (i, directive) in directives.iter().enumerate() {
        match directive.kind {
            Kind::If => open.push((i, None)),
            Kind::Elif | Kind::Else => {
                while skipped.next_if(|s| s.end <= directive.name).is_some() {}
                if let Some((opener, group @ None)) = open.last_mut()
                    && let Some(branch) = skipped.next_if(|s| s.start < directive.line.end)
                {
                    *group = Some(groups.len());
                    groups.push((*opener, i, None, branch));
                }
            }
            Kind::Endif => {
                if let Some((_, Some(group))) = open.pop() {
                    groups[group].2 = Some(i);
                }
            }
        }
    }
    let mut out = text.as_bytes().to_vec();
    let mut blank = |range: Range<usize>| {
        for byte in &mut out[range] {
            if !matches!(byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    };
    let mut elifs = Vec::new();
    let mut new = Vec::new();
    for (i, (opener, next, end, branch)) in groups.iter().enumerate() {
        // A conditional nested in the first branch goes first: its other
        // branches would go with this one. `groups` is in the order of the
        // second branches, so it is the one before.
        if i > 0 && groups[i - 1].0 > *opener {
            continue;
        }
        let next = &directives[*next];
        blank(directives[*opener].line.start..next.line.start);
        if next.kind == Kind::Elif {
            elifs.push(next.name);
        } else {
            blank(next.line.clone());
            if let Some(end) = end {
                blank(directives[*end].line.clone());
            }
        }
        new.push(branch.clone());
    }
    for name in elifs {
        out[name..name + 4].copy_from_slice(b"if  ");
    }
    (!new.is_empty()).then(|| (String::from_utf8_lossy(&out).into_owned(), new))
}

/// The `preproc_else` tokens under `root`, in order.
fn skipped(root: Node) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut cursor = root.walk();
    loop {
        if cursor.node().kind() == "preproc_else" {
            found.push(cursor.node().byte_range());
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}
