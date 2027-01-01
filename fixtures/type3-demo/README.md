# Type-3 clones (near-miss)

A near-miss clone is a copy with a few lines inserted, removed or changed in
the middle. A token-window detector sees it as two shorter exact clones with
a gap between them. `--max-gap-lines N` (config key `maxGapLines`, off at
`0`) merges clones of the same file pair whose fragments follow each other in
both files with at most `N` unmatched lines between them, and reports one
clone of kind `similar` with a `similarity` value (matched tokens over the
tokens of the longer merged span).

Commands run from the repository root at default thresholds; the lines after
`#` are what the console reporter prints.

| Directory | Gap | Default scan | `--max-gap-lines 1` | `--max-gap-lines 2` |
|-----------|-----|--------------|---------------------|---------------------|
| `inserted-line/` | 1 line | 2 exact clones | 1 similar clone | 1 similar clone |
| `wide-gap/` | 2 lines | 2 exact clones | 2 exact clones | 1 similar clone |
| `long-line/` | 1 line of 300 tokens | 2 exact clones | 2 exact clones | 2 exact clones |
| `renamed-halves/` | 1 line, names differ | 0 clones | see below | see below |

`similar-functions/` demonstrates the second mechanism, `--similarity`, which
compares whole functions by the structure of their syntax trees instead of
joining token runs (see below, and
[`similarity-demo`](../similarity-demo/README.md) for more).

## `inserted-line/` — one inserted guard

`save-account.js` is `save-user.js` with one `if (...) throw` line added in
the middle.

```bash
jscpd fixtures/type3-demo/inserted-line
# Clone found (javascript)
#  - save-account.js [1:1 - 5:57] (5 lines, 60 tokens)
#    save-user.js [1:1 - 5:57]
# Clone found (javascript)
#  - save-account.js [6:66 - 12:2] (7 lines, 100 tokens)
#    save-user.js [5:55 - 11:2]
# Found 2 clones.

jscpd fixtures/type3-demo/inserted-line --max-gap-lines 1
# Clone found (javascript, similar (gap) ~0.92)
#  - save-account.js [1:1 - 12:2] (12 lines, 158 tokens)
#    save-user.js [1:1 - 11:2]
# Found 1 clones.
```

The two exact windows overlap by two tokens at the boundary (the end of
`save-user.js` line 5 is where the second window starts), so the merged
clone matches 158 tokens, not 160.

## `wide-gap/` — a three-line block, three lines of gap

`place-order-guarded.js` is `place-order.js` with a three-line `if` block
inserted. The first exact clone ends on the line before the `if` and the second
starts on the `const payment` line right after the block, leaving the three
lines of the block unmatched between them, so a limit of 2 keeps the halves
apart and a limit of 3 merges them.

```bash
jscpd fixtures/type3-demo/wide-gap --max-gap-lines 2
# Found 2 clones.

jscpd fixtures/type3-demo/wide-gap --max-gap-lines 3
# Clone found (javascript, similar (gap) ~0.91)
#  - place-order-guarded.js [1:1 - 15:2] (12 lines, 173 tokens)
#    place-order.js [1:1 - 12:2]
# Found 1 clones.
```

The statistics table under the clone counts the matched lines only: the
merged clone spans 15 lines of `place-order-guarded.js`, but its three gap
lines are not duplicated code, so `Duplicated lines` reads `12`, not `15`,
and `--threshold` does not get stricter because merging is on.

The JSON report gives the same count in `lines`, while `start` and `end` are
the first and the last line of the whole span:

```bash
jscpd fixtures/type3-demo/wide-gap --max-gap-lines 3 --reporters json,silent --output report
jq -c '.duplicates[] | [.lines, .firstFile.start, .firstFile.end]' report/jscpd-report.json
# [12,1,15]
```

## `long-line/` — a gap wider than the match is not a near-miss

`theme-branded.js` is `theme-default.js` with one line inserted: a 150-entry
colour array, about 300 tokens on a single line. Measured in lines the gap is
1, so `--max-gap-lines 1` would join the halves; measured in tokens the
merged span would be `498` tokens of which at most `195` match, a similarity
under `0.4`. A merge whose similarity would fall below `0.5` is refused and
the halves stay separate, whatever the line limit.

```bash
jscpd fixtures/type3-demo/long-line
# Clone found (javascript)
#  - theme-branded.js [1:1 - 8:8] (8 lines, 78 tokens)
#    theme-default.js [1:1 - 8:8]
# Clone found (javascript)
#  - theme-branded.js [8:1670 - 15:2] (8 lines, 117 tokens)
#    theme-default.js [7:72 - 14:2]
# Found 2 clones.

jscpd fixtures/type3-demo/long-line --max-gap-lines 1
# Found 2 clones.

jscpd fixtures/type3-demo/long-line --max-gap-lines 5
# Found 2 clones.
```

## `renamed-halves/` — `similar` takes precedence over `renamed`

`sync-leads.js` is `sync-contacts.js` with every identifier renamed and one
early-return line inserted. A default scan sees nothing; `--ignore-identifiers`
finds the two halves as `renamed` clones; adding `--max-gap-lines 1` merges
them, and the result is reported as `similar`, not `renamed`: a merged clone
is no longer identical even after normalization, so `similar` wins.

```bash
jscpd fixtures/type3-demo/renamed-halves
# Found 0 clones.

jscpd fixtures/type3-demo/renamed-halves --ignore-identifiers
# Clone found (javascript, renamed)
#  - sync-contacts.js [1:1 - 6:80] (6 lines, 102 tokens)
#    sync-leads.js [1:1 - 6:74]
# Clone found (javascript, renamed)
#  - sync-contacts.js [6:79 - 13:2] (8 lines, 78 tokens)
#    sync-leads.js [7:61 - 14:2]
# Found 2 clones.

jscpd fixtures/type3-demo/renamed-halves --ignore-identifiers --max-gap-lines 1
# Clone found (javascript, similar (gap) ~0.91)
#  - sync-contacts.js [1:1 - 13:2] (13 lines, 179 tokens)
#    sync-leads.js [1:1 - 14:2]
# Found 1 clones.
```

`--similarity` does not report this pair: it keeps the names of the methods a
function calls, and the copy calls `readCheckpoint` and `putLead` where the
original calls `readMarker` and `putContact`, so the pair scores `0.47`.

## `similar-functions/` — edits spread through a function

`credit-note.js` is `invoice.js` after a realistic second use: every name
changed, one `continue` guard and one logging call inserted. No two token
runs are long enough to clear the default thresholds, so neither a default
scan nor `--max-gap-lines` reports anything. `--similarity` normalizes the
syntax tree of each function, local names and literals become markers while
called names and operators stay, and scores the share of subtrees two trees
have in common, so the pair scores by how much structure survived.

```bash
jscpd fixtures/type3-demo/similar-functions
# Found 0 clones.

jscpd fixtures/type3-demo/similar-functions --max-gap-lines 3
# Found 0 clones.

jscpd fixtures/type3-demo/similar-functions --similarity 0.85
# Found 0 clones.

jscpd fixtures/type3-demo/similar-functions --similarity 0.6
# Clone found (javascript, similar (ast) ~0.67)
#  - credit-note.js [1:8 - 19:2] (19 lines, 126 tokens)
#    invoice.js [1:8 - 17:2]
# Found 1 clones.
```

`--similarity` without a ratio reports pairs from `0.8` up. Calibration: a
copy that only renames things and changes literals scores `1.00` (try
`jscpd fixtures/type2-demo/identifiers --similarity`), one inserted statement
in a function of about ten scores about `0.85`, and two inserted statements
plus another called function, as here, score `0.67`. Functions must clear
`--min-nodes` (20 nodes of the normalized tree) and `--min-lines` on their
own, and a pair already reported as an exact or merged clone is not reported
again.

## Whole directory

```bash
jscpd fixtures/type3-demo
# Found 6 clones.   (two exact halves each in inserted-line/, wide-gap/ and long-line/)

jscpd fixtures/type3-demo --max-gap-lines 3
# Found 4 clones.   (inserted-line/ and wide-gap/ merge; long-line/ is refused and keeps its halves)

jscpd fixtures/type3-demo --similarity 0.6
# Found 10 clones.  (the six exact halves and four function pairs)

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6
# Found 6 clones.   (two merged, two refused halves and two function pairs)

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --reporters json,silent --output report
jq -c '[.duplicates[] | [.kind, .method]] | unique' report/jscpd-report.json
# [["exact",null],["similar","ast"],["similar","gap"]]
```

Every merged or function-level entry in `duplicates` has a `similarity` value
too. The two scores are not on the same scale.

The function pairs of the second command are those of `inserted-line/`,
`wide-gap/`, `long-line/` and `similar-functions/`; `renamed-halves/` calls
other methods. The third command leaves out the first two: their merged clones
already cover the whole functions.

## Keeping one kind: `--kind`

`--kind` (config key `kind`) reports only the clones of the kinds it lists:
`exact`, `renamed`, `similar`, or one of the two ways a `similar` clone is
found, `gap` (`--max-gap-lines`) and `ast` (`--similarity`). Statistics are
computed after the filter, so the percentages describe the clones shown.

```bash
jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --kind exact
# Found 2 clones.   (the long-line/ halves)

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --kind gap
# Found 2 clones.   (inserted-line/ and wide-gap/ merged)

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --kind ast
# Found 2 clones.   (the function pairs of long-line/ and similar-functions/)

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --kind gap,ast
# Found 4 clones.

jscpd fixtures/type3-demo --max-gap-lines 3 --similarity 0.6 --ignore-identifiers --kind renamed
# Found 2 clones.
```

The filter never turns a detector on. A kind that cannot occur is a warning,
and a kind that does not exist is an error:

```bash
jscpd fixtures/type3-demo --kind ast
# Warning: --kind ast: no such clones are found without --similarity
# Found 0 clones.

jscpd fixtures/type3-demo --kind near-miss
# Error: --kind: unknown clone kind 'near-miss': must be one of: exact, renamed, similar, gap, ast, semantic
# (exit 1)
```

In SARIF the clones merged across a gap use the rule `jscpd/similar-code`,
and the functions that `--similarity` pairs use `jscpd/similar-function`
(renamed clones use `jscpd/renamed-code`, exact ones `jscpd/duplicate-code`);
Code Climate uses the same names as `check_name`.

Merging only joins clones the exact run already reported, so it never adds a
match that was not there. Merged spans differ from the exact fragments, so a
run with `--max-gap-lines` needs its own `--baseline` file.
