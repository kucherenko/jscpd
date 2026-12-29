# har demo

`--har` scans what a web page sent to the browser: every text response of a
HAR file is a file named by its URL. Both recordings here are small and
written by hand, in the form DevTools and Playwright use. Run the commands
from the repository root, at default thresholds.

| Recording | What it shows | Without `--har` | With `--har` |
|-----------|---------------|-----------------|--------------|
| `shop.har` | copies between the bundles of a shop page, one library received three times | no files analyzed | 2 clones, 3 with `--ignore-identifiers` |
| `no-bodies.har` | an export that left the contents out | no files analyzed | error, exit code 1 |

## shop.har

| Response | Content |
|----------|---------|
| `shop.example/assets/home.js` | price helpers, then the code of the home page |
| `shop.example/assets/cart.js` | the code of the cart, then the same helpers; the body is base64 |
| `shop.example/assets/account.js` | the helpers from another build, with other variable names |
| `cdn.example/bus.js` | an event library, received twice, the second time from the cache |
| `widgets.example/vendor/bus.js` | the same library from another host |
| `shop.example/`, `site.css`, `logo.png`, `cart?_rsc=1` | a page, a style sheet, an image (skipped) and a type jscpd has no format for |

```bash
jscpd --har fixtures/har-demo/shop.har
# Warning: --har: skipped 1 text response of a type jscpd has no format for: text/x-component (1)
# Clone found (javascript)
#  - cdn.example/bus.js [1:1 - 1:231] (1 lines, 140 tokens)
#    widgets.example/vendor/bus.js [1:1 - 1:231]
# Clone found (javascript)
#  - shop.example/assets/cart.js [1:140 - 1:509] (1 lines, 165 tokens)
#    shop.example/assets/home.js [1:1 - 1:370]
# Found 2 clones.
#
# Repeated responses:
#   3x cdn.example/bus.js and 1 more URL, 230 each, 775 over the network
```

The library came three times and cost two downloads: 380 bytes from the CDN,
395 from the other host and none from the cache.

A minifier picks new names in every build, so the copy in `account.js` shows
up only when names may differ:

```bash
jscpd --har fixtures/har-demo/shop.har --ignore-identifiers
# Found 3 clones.
```

Filters see the names the report prints:

```bash
jscpd --har fixtures/har-demo/shop.har --ignore "**/widgets.example/**"
# Found 1 clones.
#   2x cdn.example/bus.js, 230 each, 380 over the network
```

As a gate in CI:

```bash
jscpd --har fixtures/har-demo/shop.har --threshold 10
# ERROR: jscpd found too many duplicates (30.7% of tokens) over threshold (10.0%)
# exit code 1
```

With `--har` the limit is compared with the share of duplicated tokens. A
minified bundle is one line, so by lines a small clone makes all of it a
duplicate.

## no-bodies.har

DevTools can export a recording without the contents. It fails, so that a
gate doesn't pass on an empty scan:

```bash
jscpd --har fixtures/har-demo/no-bodies.har
# Error: --har: fixtures/har-demo/no-bodies.har holds no response bodies. ...
# exit code 1
```
