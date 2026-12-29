# no-prose demo

Shows `--no-prose`, which reads only the code fences and the YAML front matter
of Markdown files (issue #1004). Run the commands from the repository root;
they use the default limits.

| Directory | Contents | Default scan | With `--no-prose` |
|-----------|----------|--------------|-------------------|
| `pages/` | Two pages that share a paragraph and a script | 2 clones, 25.25% of lines | 1 clone, 23.61% of lines |

`nightly-import.md` and `manual-import.md` repeat both the paragraph about the
ledger and the script below it. A default scan reports the two:

```bash
jscpd fixtures/no-prose-demo/pages
# Clone found (javascript)
# Clone found (markdown)
# Found 2 clones.
```

With `--no-prose` the paragraph is gone and the script stays, at the same lines:

```bash
jscpd fixtures/no-prose-demo/pages --no-prose
# Clone found (javascript)
#  - manual-import.md:javascript [15:1 - 32:2] (17 lines, 116 tokens)
#    nightly-import.md:javascript [13:1 - 30:2]
# Found 1 clones.
```

So copied documentation does not fail a gate:

```bash
jscpd fixtures/no-prose-demo/pages --threshold 24
# (exit 1)

jscpd fixtures/no-prose-demo/pages --threshold 24 --no-prose
# (exit 0)
```

The prose leaves the total line count as well. Here the percentage goes down,
but in a project where the prose holds few clones it goes up.

In a config file the option is `"markdownProse": false`.
