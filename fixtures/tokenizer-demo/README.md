# Where text is not code

A tokenizer that takes a string for a comment, or a name for a character,
compares the wrong thing. Each folder has two files with the same code and one
construct that is easy to misread. Commands run from the repository root at
default thresholds.

## Comment markers in strings

`strings/walk.go` has `src/*.go` in a raw string over two lines, and
`strings/Report.kt` has `src/*.kt` in a `"""` block. Neither `/*` opens a
comment, so the functions below match those of `scan.go` and `Invoice.kt`.

```bash
jscpd fixtures/tokenizer-demo/strings
# Clone found (kotlin)
#  - Invoice.kt [3:1 - 8:2] (6 lines, 68 tokens)
#    Report.kt [8:1 - 13:2]
# Clone found (go)
#  - scan.go [3:1 - 15:2] (13 lines, 71 tokens)
#    walk.go [6:1 - 18:2]
# Found 2 clones.
```

jscpd 5.5.0 read the rest of both files as a comment and reported no clones.

## Rust lifetimes

`lifetimes/reader.rs` is `lifetimes/cursor.rs` with other names. The lifetime
`'a` is a name too, and became `'src`. Its quote opens no character.

```bash
jscpd fixtures/tokenizer-demo/lifetimes --ignore-identifiers
# Clone found (rust, renamed)
#  - cursor.rs [1:1 - 13:2] (13 lines, 107 tokens)
#    reader.rs [1:1 - 13:2]
# Found 1 clones.
```

jscpd 5.5.0 took the code between two lifetimes for a string, and the clone
began at line 8.

## C# in a Razor view

Two views with the same table. `@foreach (...) {` goes on to its `}`, over the
HTML and the expressions in it. `@@` in `orders@@example.com` is an `@` in the
text and starts no code.

```bash
jscpd fixtures/tokenizer-demo/razor
# Clone found (razor)
#  - History.cshtml [4:20 - 16:9] (13 lines, 139 tokens)
#    Orders.cshtml [4:46 - 16:9]
# Found 1 clones.
```
