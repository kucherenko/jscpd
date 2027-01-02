# inline-tests demo

Shows `--skip-inline-tests`, which leaves out the tests that Rust files keep
next to their code (issue #1104). Run the commands from the repository root;
they use the default limits.

| Directory | Contents | Default scan | With `--skip-inline-tests` |
|-----------|----------|--------------|----------------------------|
| `src/` | Two files that share a function and a test | 18 duplicated lines of 54 | 10 duplicated lines of 24 |

`celsius.rs` and `fahrenheit.rs` both have a `parse_reading`, and their
`mod tests` are nearly the same. A default scan reports one clone that goes
from the function into the tests:

```bash
jscpd fixtures/inline-tests-demo/src
# Clone found (rust)
#  - celsius.rs [3:1 - 20:23] (18 lines, 125 tokens)
#    fahrenheit.rs [3:1 - 20:23]
# Found 1 clones.
```

With `--skip-inline-tests` only the function is left:

```bash
jscpd fixtures/inline-tests-demo/src --skip-inline-tests
# Clone found (rust)
#  - celsius.rs [3:1 - 12:2] (10 lines, 95 tokens)
#    fahrenheit.rs [3:1 - 12:2]
# Found 1 clones.
```

The tests leave the total line count as well, so here the percentage goes up,
from 33.33% to 41.67%.

In a config file the option is `"skipInlineTests": true`.
