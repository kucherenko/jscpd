# Files that are not UTF-8

A file in an older encoding is scanned like any other. UTF-16 is known by its
byte-order mark, and every other file that is not UTF-8 is read as
Windows-1252. Commands run from the repository root at default thresholds.

Keep the encodings when you edit these files: an editor that saves them as
UTF-8 takes the point out of the demo.

## Windows-1252

`orders.js` has `Größe` in Windows-1252 in its first line, `returns.js` has it
in UTF-8. The function below is the same.

```bash
jscpd fixtures/encodings-demo/windows-1252
# Clone found (javascript)
#  - orders.js [2:1 - 12:2] (11 lines, 80 tokens)
#    returns.js [2:1 - 12:2]
# Found 1 clones.
```

jscpd 5.5.0 left `orders.js` out without a word and reported no clones.

## UTF-16

`orders.js` is UTF-16 with a byte-order mark, `returns.js` is UTF-8.

```bash
jscpd fixtures/encodings-demo/utf-16
# Clone found (javascript)
#  - orders.js [2:1 - 12:2] (11 lines, 80 tokens)
#    returns.js [2:1 - 12:2]
# Found 1 clones.
```

## Different words stay different

Both files are Windows-1251, a Cyrillic encoding, with the same calls and
other words. Nothing in a file names its encoding, so the letters in a report
are wrong, but two words that differ still differ. Both files are read, and
there is no clone.

```bash
jscpd fixtures/encodings-demo/words --reporters json,silent --output report
jq -c '.statistics.total | [.sources, .clones]' report/jscpd-report.json
# [2,0]
```
