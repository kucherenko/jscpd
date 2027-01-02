# Lines and tokens in reports

Every report counts a clone the same way: the lines that match, and each
token once in the totals. Commands run from the repository root at default
thresholds.

## A copy over two code blocks

`core/pricing.md` and `web/checkout.md` have the same two functions, with
different text between them. The clone goes from the first block to the
second, and the text is not part of it. `.jscpd.json` keeps the code of
`core/` out of `web/`, so the copy is listed twice, both times with 14 lines.

```bash
jscpd --config fixtures/report-counts-demo/boundary/.jscpd.json fixtures/report-counts-demo/boundary
# (exit 1)
# Clone found (javascript)
#  - core/pricing.md:javascript [4:1 - 22:2] (14 lines, 93 tokens)
#    web/checkout.md:javascript [4:1 - 25:2]
# Found 1 clones.
# pricing: 1 copy outside the boundary
#   web/checkout.md:4-25
#     copy of core/pricing.md:4-22 (exact, 14 lines)
```

jscpd 5.5.0 said `exact, 22 lines` in the boundary, with the text.

## Functions that hold other clones

`overlap/` has one function three times, two of the copies with a line of
their own. The exact clones are the code around those lines. `--similarity`
adds two pairs of whole functions, which hold that code again.

```bash
jscpd fixtures/report-counts-demo/overlap --similarity --reporters json,silent --output report
jq -c '.statistics.total | [.clones, .tokens, .duplicatedTokens]' report/jscpd-report.json
# [7,502,408]
jq -c '[.duplicates[] | select(.kind == "similar") | .tokens]' report/jscpd-report.json
# [171,157]
```

The pairs keep their own size, and the total takes only the 12 tokens that no
exact clone has. jscpd 5.5.0 counted all tokens of the pairs: 724 duplicated
tokens out of 502, or 144%.
