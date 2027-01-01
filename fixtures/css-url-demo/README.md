# Addresses without quotes in style sheets

`url(//cdn.example.com/a.svg)` needs no quotes in CSS, SCSS and Less. The `//`
in it starts no line comment, and the `/*` in `url(https://a.b/*.png)` starts
no block comment.

- `shop.css` and `blog.css` are minified. Each begins with a rule of its own
  that has an address, the rest of the line is the same.
- `icons-copy.scss` is a copy of `icons.scss`, where every rule is one line with
  an address near its start. The line comment on top is still a comment.

Run it from the repository root. The minified files have one line each, so the
demo needs `--min-lines 1`.

```bash
jscpd fixtures/css-url-demo --min-lines 1
# Clone found (css)
#  - blog.css [1:68 - 1:324] (1 lines, 98 tokens)
#    shop.css [1:98 - 1:354]
# Clone found (scss)
#  - icons-copy.scss [2:1 - 6:164] (5 lines, 275 tokens)
#    icons.scss [1:1 - 5:164]
# Found 2 clones.
```

jscpd 5.5.0 read everything after the `//` as a comment. Too few tokens were
left in each file, so it reported that it analyzed no files.
