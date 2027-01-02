# Regexes in a file that does not parse

`links-merge.js` is a copy of `links.js` with the end of another function left
on top, as after a bad merge. The parser gives up on such a file, and the lexer
alone reads it. A regex is one token there too, as in a file that parses:

- the `/*` in `/[/*]+/g` opens no comment,
- the `9a` in `/^[0-9a-f]{40}$/` is no broken number.

Run it from the repository root, at default thresholds.

```bash
jscpd fixtures/unparsed-regex-demo
# Clone found (javascript)
#  - links-merge.js [5:1 - 17:2] (13 lines, 141 tokens)
#    links.js [1:1 - 13:2]
# Found 1 clones.
```

jscpd 5.5.0 lost the code after the first regex of `links-merge.js`, and
reported no clones.
