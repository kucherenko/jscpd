# Changelog

All notable changes to **cpd (Rust)** are documented here. Releases follow [Semantic Versioning](https://semver.org).

---

## Unreleased

### New Features

- **`--har` finds duplicated code in a recorded page.** `jscpd --har page.har` scans the text responses of a HAR file, exported from DevTools or written by Playwright's `recordHar`, as files named by their URLs. Formats come from the MIME type, or from the URL when it says nothing, as for a file. Filters, reporters and `--baseline` work as on files, and `--threshold` is compared with the percentage of duplicated tokens, since a minified bundle is one line. A body received more than once is listed with its count, size and bytes over the network, in the console and under `repeatedResponses` in the JSON report. See [Recorded pages](../docs/rust.md#recorded-pages). ([#1280](https://github.com/kucherenko/jscpd/issues/1280), [#1413](https://github.com/kucherenko/jscpd/pull/1413), thanks [@jssrom](https://github.com/jssrom))

- **`--no-prose` keeps documentation out of a code duplication gate.** Since 5.0.14 the prose of Markdown files is compared too, so editing a README could move the percentage that `--threshold` checks. With `--no-prose`, or `"markdownProse": false` in the config, only the YAML front matter and the code fences of a Markdown file are read, except fences of Markdown, and the lines and tokens of its prose are not counted. The percentage can go up, since the prose leaves the total too. Prose stays on by default. By [@leninworld](https://github.com/leninworld). ([#1004](https://github.com/kucherenko/jscpd/issues/1004), [#1438](https://github.com/kucherenko/jscpd/pull/1438))

- **jscpd reads [Blood](https://blood-lang.org).** `.blood` files are scanned as the format `blood`, until now they were skipped. Strings are read by the rules of the language: `"""` blocks and raw `r#"..."#` over several lines, and `"${...}"` with strings inside. Only `//` and `///` start a comment, since the compiler refuses `/*`. `--ignore-annotations` leaves out attributes such as `@derive(...)`. ([#1443](https://github.com/kucherenko/jscpd/issues/1443))

### Security

- **A config file could still make jscpd write into a git folder.** 5.5.0 refuses an `output` inside `.git`, but `missing/../report` with `report` linked to `.git` passed when `missing` did not exist, and so did a link to the git folder of a worktree or of a repository made with `--separate-git-dir`, which has another name. jscpd now follows the path the way the system does and knows a git folder by its content. `baseline` had no such check, and `--changed` with `"baseline": ".git/config"` replaced that file. Only a config file is limited, `--output` and `--baseline` work as before. ([#1437](https://github.com/kucherenko/jscpd/pull/1437))

### Bug Fixes

- **The config keys of `--summary` were reported as unknown.** `summary`, `summaryTop` and `summaryBy` in `.jscpd.json` were applied, with the warning `unknown field 'summary'` on every run. The kebab-case spellings and `fail-on-empty` had the same warning. All of them are now known. ([#1455](https://github.com/kucherenko/jscpd/pull/1455), thanks [@arturict](https://github.com/arturict))

- **The GitHub Action passed when a gate failed.** The step wrote jscpd's exit code to the `exit-code` output and then exited with 0, so `threshold`, `fail-on-new-clones`, `fail-on-empty` and `exit-code` never failed a job, though the docs say they do. The step now exits with the code of jscpd. **A workflow on `kucherenko/jscpd@v5` that is over its own limit turns red with this release**, a workflow without a gate stays green whatever clones it has. The reports are uploaded and the outputs are set as before. To only look at the numbers, add `continue-on-error: true` to the step. ([#1158](https://github.com/kucherenko/jscpd/pull/1158), thanks [@capt1nedev](https://github.com/capt1nedev))

- **On Windows a report replaced in 5.5.0 lost its access rules.** The new file took those of the folder, so a report kept private became readable for everyone who can read the folder. A replaced report, badge or baseline keeps the rules of the old file now. ([#1437](https://github.com/kucherenko/jscpd/pull/1437))

- **The GitHub Action could show the numbers of an earlier run.** When jscpd could not write its report and the output folder still had an old one, the outputs came from the old file, and an old SARIF file was uploaded to code scanning. The Action now reads only the files this run wrote. ([#1437](https://github.com/kucherenko/jscpd/pull/1437))

- **`jscpd --lsp` dropped the project config when the editor spelled a key differently.** With `minTokens` in `.jscpd.json` and `min-tokens` in the editor's settings, or `deadCode` and `basta`, the config was refused with "duplicate field" and the project ran on the defaults. Both spellings are one setting now and the editor's value wins, also for `followSymlinks` over `noSymlinks`. ([#1441](https://github.com/kucherenko/jscpd/pull/1441))

- **A Vue template was cut at the first `<template>` inside it.** The template block ended at the first `</template>`, also when that one closed a `<template v-if>` or a `<template #slot>`, and the markup after it was left out of the scan. Two copies of a component with a `<template v-if>` near the top gave `Found 0 clones`. The block now ends where Vue ends it. A project with such components can report more clones, so a `--threshold` may need a look. ([#1435](https://github.com/kucherenko/jscpd/pull/1435), thanks [@ardazeybek-dev](https://github.com/ardazeybek-dev))

- **A `>` in an attribute ended the opening tag of a Vue or Svelte block.** In `<script setup generic="T extends Item<string>" lang="ts">` the tag ended inside `generic`, so the script was read as JavaScript and began with the rest of the tag. The tag now ends at the first `>` outside a quoted value. ([#1440](https://github.com/kucherenko/jscpd/pull/1440), thanks [@ardazeybek-dev](https://github.com/ardazeybek-dev))

- **A glob in a raw or multi-line string hid the rest of the file.** In a Go string over several lines the `/*` of `src/*.go` opened a block comment that no `*/` closed. `--mode weak` dropped the code below it, the other modes compared that code character by character, so a few short lines passed `--min-tokens`. No comment starts in such a string now, and the string ends where the language ends it, also after a backslash as in `@"C:\dir\"`. A string with expressions, such as `"""${f("a")}/*"""` in Kotlin, is read up to its own end. This covers Go, Rust, Java, C++, C#, Kotlin, Swift, Scala, Groovy (with `Jenkinsfile`, but not its `/.../` and `$/.../$` strings) and Dart. Projects with such strings can report fewer clones, and more with `--mode weak`. ([#1450](https://github.com/kucherenko/jscpd/issues/1450), [#1451](https://github.com/kucherenko/jscpd/pull/1451), [#1454](https://github.com/kucherenko/jscpd/pull/1454), thanks [@mansur-akhmadi](https://github.com/mansur-akhmadi))

- **`jscpd --dead-code` resolved `paths` from the wrong folder when `baseUrl` was in another config.** With `baseUrl` in `tsconfig.json` and `paths` in the config it extends, or the other way round, the `baseUrl` was ignored, and files imported through those `paths` were listed as unused. The nearest `baseUrl` of the `extends` chain counts now, as in TypeScript. ([#1457](https://github.com/kucherenko/jscpd/pull/1457), thanks [@arturict](https://github.com/arturict))

- **A colon in the name of a folder or a file cut its path in reports.** `src:gen/a.js` became `src` in the SARIF, CodeClimate and HTML reports, and `a:b.js` became `a`, so code scanning could not find the file and `--blame` had nothing to show. Only the format of a code block, as in `README.md:javascript`, is taken off the path now. ([#1431](https://github.com/kucherenko/jscpd/pull/1431), thanks [@metraflaxtech-png](https://github.com/metraflaxtech-png))

- **A Rust lifetime was read as the start of a string.** In `fn name<'a>(input: &'a str) -> &'a str { // note` both `'a>(input: &'` and `'a str { // note` were string literals. `--ignore-identifiers` missed renamed copies of such code, `--mode weak` compared the comments on such lines, and `--ignore-literals` treated all `&'static` fields as equal, whatever their type. Lifetimes and loop labels are names now, and `'static` is kept like a keyword. Rust files that use them have more tokens. ([#1448](https://github.com/kucherenko/jscpd/pull/1448), thanks [@Galaxy-ghost](https://github.com/Galaxy-ghost))

- **An address in a style sheet hid the rest of its line.** In `url(https://example.com/a.png)` without quotes the `//` opened a line comment that took the rest of the line, in a minified file nearly all of it. `--mode weak` dropped that code, the other modes compared it as one token. No comment starts in such an address now, in CSS, SCSS and Less. CSS has no line comments at all, so `//` is code there. ([#1452](https://github.com/kucherenko/jscpd/pull/1452), thanks [@karthikodes](https://github.com/karthikodes))

- **A regex could hide the rest of a JavaScript or TypeScript file that does not parse.** Such a file is read by the lexer alone, which takes a regex for a division. In `/[/*]+/g` the `/*` opened a comment, and in `/[0-9a-f]+/` the `9a` was a broken number, so the code after it was not compared. A regex is one token there now, as in a file that parses. ([#1453](https://github.com/kucherenko/jscpd/pull/1453), thanks [@kamalbuilds](https://github.com/kamalbuilds))

- **A file that is not UTF-8 was left out of the scan without a word.** One `ö` in Windows-1252 was enough: two copies of such a file gave `Found 0 clones` and passed any `--threshold`, while v4 reads them. UTF-16 files with a byte-order mark are now decoded, and any other file is read as Windows-1252, or only its stray bytes if it is mostly UTF-8. In a Cyrillic or Japanese file these are the wrong letters, but the code is compared, and strings that differ stay different. Reports, `--lsp` and `--mcp` read these files the same way. Binary files are still left out. A project with such files can report more clones, so a `--threshold` may need a look. ([#1464](https://github.com/kucherenko/jscpd/pull/1464), thanks [@Mort1d](https://github.com/Mort1d))

- **The JSON report counted lines of a clone that do not match.** For a clone over two code blocks of a Markdown file, or one found with `--max-gap-lines`, `lines` was the whole span, while the console, the XML report and `duplicatedLines` in the same JSON file left out the lines in between. It is the same count now, also in the answers of `jscpd --lsp`. ([#1466](https://github.com/kucherenko/jscpd/pull/1466), thanks [@HaseebUllahButt](https://github.com/HaseebUllahButt))

- **`skipIsolated` in a config file did nothing when jscpd ran from another folder.** The folders were looked up in the working directory, so `jscpd --config ../.jscpd.json` reported the clones they leave out. For a file passed with `--config` they are resolved against the folder of that file now, like `path` and `baseline`, and as `jscpd --lsp` already does. A folder that is not there is looked up in the working directory as before, so a `.github/linters/.jscpd.json` that names `packages/a` keeps working. A config that jscpd finds itself, also one in `.config/`, still names them from the working directory. ([#1469](https://github.com/kucherenko/jscpd/pull/1469), thanks [@HaseebUllahButt](https://github.com/HaseebUllahButt))

- **`jscpd --dead-code` did not follow `"extends": "./tsconfig.base"`.** TypeScript adds `.json` to a name that has no file of its own, jscpd did so only when the name had no dot in it. The `paths` of `tsconfig.base.json` were not read then, and files imported through them were listed as unused. A name that ends in `.json`, as in `./tsconfig.base.json`, worked before. ([#1456](https://github.com/kucherenko/jscpd/pull/1456), thanks [@arturict](https://github.com/arturict))

- **With `--similarity` duplicated tokens were counted twice.** A pair of similar functions often holds exact clones, and the totals added the tokens of both, so `percentageTokens` could pass 100%. Lines were counted once already. Tokens are too now, in the totals of every report, in `--summary` and in the MCP server. `tokens` of a pair itself is the same as before. ([#1470](https://github.com/kucherenko/jscpd/pull/1470))

- **A boundary counted lines of a copy that do not match.** For a copy over two code blocks of a Markdown file the `Boundaries` list and `boundaries` in the JSON report gave the whole span, text between the blocks included, while the clone list gave the lines that match. A boundary counts only the matching lines of the copy now. ([#1470](https://github.com/kucherenko/jscpd/pull/1470))

- **A glob or an address hid the rest of an HTML, XML or template file.** These formats had no comment rule and were read like C. In a `pom.xml` the `/*` of `<include>**/*.java</include>` opened a block comment that no `*/` closed, and a copy of the file without that line gave `Found 0 clones`. `//` and `/*` are code now in `markup`, `aspnet`, `cfml`, `haml`, `handlebars`, `smarty`, `tt2`, `twig`, `velocity`, `diff`, `fortran`, `gherkin`, `latex`, `ocaml`, `robotframework`, `smalltalk`, `sparql`, `textile`, `turtle`, `wolfram` and `xquery`, and in the template of a Vue, Svelte or Astro file. `graphql` and `gettext` have `#` comments, `eiffel`, `idris`, `purescript` and `vhdl` `--`, and `llvm` `;`. VHDL and LLVM keep `/* */` as well, and a `#` in a `"""` description of GraphQL is no comment. With `--mode weak`, a comment in a `<script>` of an HTML file is code too. ([#1477](https://github.com/kucherenko/jscpd/pull/1477), thanks [@nadirbakri](https://github.com/nadirbakri))

### Performance

- **The SARIF report takes almost no time or memory of its own.** For both sides of every clone the reporter went through the list of all files named so far, so the time grew with the clones times the files, and it held several copies of all results until the file was written. It now looks the files up in a hash map and writes the results one at a time. On the PostHog tree (80,026 clones, a 141 MB report) a run with `--reporters sarif` went from 31.5 s to 20.9 s, where a run without a report takes 19.1 s, and the peak from 6.3 GB to 3.6 GB, the same as without a report. The report is the same. ([#1391](https://github.com/kucherenko/jscpd/issues/1391), [#1414](https://github.com/kucherenko/jscpd/pull/1414), thanks [@lkjsxc](https://github.com/lkjsxc))

### Other

- The `cpd-tokenizer` crate is split into smaller modules: `tokenizer`, `javascript`, `generic`, `embedded` and `formats` are folders now, each file with its own tests. jscpd finds the same clones as before. `push_token`, `markdown::{line_spans, LineSpan, tokens_to_detection, offset_detection_tokens}` and `embedded::blank_ranges_preserve_newlines` are no longer public. `fixtures/tokenizer-demo` shows comment markers in strings, Rust lifetimes and C# in Razor views. ([#1465](https://github.com/kucherenko/jscpd/pull/1465))
- The [moon recipe](../docs/monorepos.md#moon) shows how to scan all packages or one at a time, restore JSON reports from the cache and check new clones against a Git ref. ([#1014](https://github.com/kucherenko/jscpd/issues/1014), [#1449](https://github.com/kucherenko/jscpd/pull/1449), thanks [@zzylos](https://github.com/zzylos))

---

## 5.5.0

### Less memory, faster reports

A scan needs about half the memory, and big repositories save even more. The clones and the reports are the same.

| Peak memory | Before | After |
|---|---|---|
| PostHog, 91 million tokens, on a GitHub runner with 16 GB | does not fit | 3.5 GB |
| Another project, 78,000 TypeScript files | 10.7 GB | 4.9 GB |

| Time to scan PostHog and write the report | Before | After |
|---|---|---|
| `--reporters json` | 17.8 s | 16.3 s |
| `--reporters xml` | 33.1 s | 26.3 s |
| `--reporters sarif` | 35.6 s | 31.1 s |
| `--reporters codeclimate` | 25.8 s | 21.9 s |

What changed:

- **A scan needs about half the memory.** jscpd kept the text of every token of every scanned file until the end of the run, though after a file is read only its counts are used: tokens, lines and complexity. It now keeps the counts and drops the tokens. On a TypeScript codebase of 78,000 files the peak went from 10.7 GB to 4.9 GB with the same report. Rust callers of the crates: `RunResult.sources` and `compute_summary` now work with `SourceStats` instead of `SourceFile`. ([#1391](https://github.com/kucherenko/jscpd/issues/1391), [#1305](https://github.com/kucherenko/jscpd/pull/1305), thanks [@md384](https://github.com/md384))

- **Matching clones takes less memory on big trees.** Detection kept a table entry for every run of `--min-tokens` tokens in the scan, though most of them occur once and can match nothing. It now finds the runs that repeat first, in two bits per slot, and stores only those. On the PostHog tree (91 million tokens, 66,765 sources) the peak went from 16.5 GB to 14.1 GB with the same clones; the rest is mostly the display tokens of the scanned files. ([#1391](https://github.com/kucherenko/jscpd/issues/1391), [#1407](https://github.com/kucherenko/jscpd/pull/1407), thanks [@lkjsxc](https://github.com/lkjsxc))

- **The JSON report takes almost no memory of its own.** The reporter held every clone with its fragment, every file it read them from and the finished text until the file was written. It now writes the clones one at a time and keeps one source file. On the PostHog tree (80,026 clones, a 244 MB report) the peak with `--reporters json` went from 4.9 GB to 3.5 GB, the same as without a report, and the report is the same. ([#1391](https://github.com/kucherenko/jscpd/issues/1391), [#1409](https://github.com/kucherenko/jscpd/pull/1409), thanks [@lkjsxc](https://github.com/lkjsxc))

- **Big reports are written faster.** For every fragment the JSON, XML, SARIF and CodeClimate reporters walked its file from the first line, and all but JSON copied the whole file first. They now note where its lines start when they read a file, as the HTML report does. On the PostHog tree (80,026 clones) a run with `--reporters xml` went from 33.1 s to 26.3 s, `sarif` from 35.6 s to 31.1 s, `codeclimate` from 25.8 s to 21.9 s and `json` from 17.8 s to 16.3 s, with the same reports. ([#1412](https://github.com/kucherenko/jscpd/pull/1412), thanks [@lkjsxc](https://github.com/lkjsxc))

### Security

- **A scanned repository could make a report overwrite a file outside the report folder, and git then ran its command.** Reports were written through any link already at their path. A repository could commit `report/jscpd-report.csv` as a link into `.git` and choose part of the text through `.jscpd.json`, so the next `git status` after `jscpd .` ran a command of the repository's author. Reports, badges and the baseline now go to a new temporary file that is renamed into place, so a link is replaced and never followed. A config file can no longer set an `output` inside a `.git` folder; `--output` still can. Reported by Adam Palmer ([@adam-palmer1](https://github.com/adam-palmer1), [CWA Security](https://cwasec.com)). ([GHSA-x7fq-hvcv-7m6q](https://github.com/kucherenko/jscpd/security/advisories/GHSA-x7fq-hvcv-7m6q))

### Bug Fixes

- **Markdown prose no longer matches merely because its words can be renamed.** Both `--ignore-identifiers` modes preserve words outside fenced code, while exact prose copies and renamed code in fenced blocks remain detectable. Reported by [@abrahamguo](https://github.com/abrahamguo). ([#1403](https://github.com/kucherenko/jscpd/issues/1403), [#1404](https://github.com/kucherenko/jscpd/pull/1404), thanks [@himanshujain112](https://github.com/himanshujain112))

- **`--ignore` split a glob at the commas inside its braces.** `--ignore '**/*.{test,spec}.ts'` was read as the globs `**/*.{test` and `spec}.ts`; neither is valid, so both were dropped without a word and the tests were scanned. A comma inside braces now belongs to the glob, as it always did in the `ignore` list of `.jscpd.json`. An `--ignore` or `--pattern` glob that is not valid prints a warning, as `--ignore-pattern` does. ([#1417](https://github.com/kucherenko/jscpd/pull/1417), thanks [@arturict](https://github.com/arturict))

- **GitLab could not find the files of a CodeClimate report over a subfolder.** `jscpd ./src -r codeclimate` wrote each file's path from the scanned folder (`a.ts`), and GitLab looks for it from the root of the repository. The paths now start where those of the SARIF report do: at the working directory when the scanned folder is inside it (`src/a.ts`), or at the repository root with `--git-root`. The fingerprints of the issues stay the same. ([#1406](https://github.com/kucherenko/jscpd/pull/1406), thanks [@arturict](https://github.com/arturict))

- **`--dead-code` reports named files from the scanned folder, and mixed up files of several folders.** `jscpd --dead-code packages/a/src -r sarif,codeclimate` wrote `util.ts`, so GitHub and GitLab could not find the file. The paths now start at the working directory, or at the repository root with `--git-root`, as in the reports of a clone run. With several folders every report named each file from its own folder, so `packages/a/src/util.ts` and `packages/b/src/util.ts` were both `util.ts` with the same fingerprint. They are now named from the folder that holds all the scanned ones (`a/src/util.ts` and `b/src/util.ts`), so the fingerprints of such a run change once. Those of a run over one folder stay the same. The SARIF and CodeClimate reports of both kinds of runs now start the path of a file inside the working directory there also when another scanned folder is outside: `jscpd . ../b` in `packages/a` writes `src/util.ts`, not `a/src/util.ts`. ([#1410](https://github.com/kucherenko/jscpd/issues/1410), [#1411](https://github.com/kucherenko/jscpd/pull/1411))

- **SARIF file paths were not percent-encoded.** A file name with a space, `#`, `?` or `%` went into `artifactLocation.uri` as it was, which is not a valid URI, and a reader takes what follows `#` for a fragment. URIs are now percent-encoded, in the `--dead-code` report too; messages still show the path as it is. ([#1405](https://github.com/kucherenko/jscpd/pull/1405), thanks [@Kernel-Hunter](https://github.com/Kernel-Hunter))

- **`--dead-code` over a subfolder reported used files as dead.** `jscpd --dead-code src scripts` read configs only inside the scanned folders, so a script named in `package.json` or a plugin imported by `astro.config.mjs` next to them was an unused file. The run now also reads the manifests and configs of the folders above, up to the root of the repository, or up to the working directory outside a repository, and a config that `--ignore` or `.gitignore` leaves out of the scan. What such a config imports or names by path counts as used, also through a helper file outside the scan, and the other exports of the same file are still reported. The configs themselves are neither reported nor counted. ([#1361](https://github.com/kucherenko/jscpd/issues/1361), [#1386](https://github.com/kucherenko/jscpd/pull/1386), [#1425](https://github.com/kucherenko/jscpd/pull/1425), thanks [@Manoj7ar](https://github.com/Manoj7ar))

- **`--ignore` with the name of a folder left nothing out.** `jscpd src --ignore node_modules`, `--ignore src/gen` and `--ignore './src/gen/**'` skipped the folder in 4.x, while 5.x scanned it without a word: a glob was only compared with whole file paths, and a leading `./` never matched. A glob now also leaves out the files of a folder it matches below the scan path. A folder given as the scan path is still scanned, as in 4.x. An empty glob, as in `--ignore "$UNSET"` or after a trailing comma, no longer leaves out every file. An absolute glob matches a relative scan path too: `jscpd src --ignore "$PWD/src/gen"`. ([#1416](https://github.com/kucherenko/jscpd/pull/1416), [#1426](https://github.com/kucherenko/jscpd/pull/1426), thanks [@arturict](https://github.com/arturict))

- **The XML report counted one line too few per clone.** A clone of lines 2 to 5 was written as `<duplication lines="3">`, while the console and JSON reports say 4. The XML report now uses the same count as the console, so lines inside a clone that do not match are left out as well. A `--similarity` pair shows all its lines. ([#1428](https://github.com/kucherenko/jscpd/pull/1428), thanks [@arturict](https://github.com/arturict))

- **Xcode warnings counted one line too few.** `--reporters xcode` wrote `Found 14 lines (2-16)` for a clone that the console and the statistics count as 15 lines. ([#1415](https://github.com/kucherenko/jscpd/pull/1415), thanks [@DaniilPak](https://github.com/DaniilPak))

- **`--blame` named the wrong author.** `git blame --porcelain` gives the author only on the first line of each commit, and jscpd kept the last author it had read. A line of an older commit below a line of a newer one was put down to the newer commit's author and date, though with the right commit hash. Every line now has its own author. ([#1427](https://github.com/kucherenko/jscpd/pull/1427), thanks [@arturict](https://github.com/arturict))

- **The console header of a `--similarity` clone gave too few lines.** It printed only the lines no other clone covers, such as `a.ts [1:8 - 36:2] (3 lines, 259 tokens)`, while the JSON report gives `"lines": 36` for the same clone and `--kind ast` printed 36. The header now gives the lines of the clone, and so does `lines` in the clone lists of the MCP server; the statistics still count a line covered by several clones once. ([#1357](https://github.com/kucherenko/jscpd/issues/1357), [#1385](https://github.com/kucherenko/jscpd/pull/1385), thanks [@robin11030o](https://github.com/robin11030o))

- **The Markdown report wrote the total row twice.** The table ended with `| Total: | 4 | 138 | ...` and then `| **Total:** | 4 | 138 | ...`. It now ends with one `**Total:**` row, as in 4.x. ([#1357](https://github.com/kucherenko/jscpd/issues/1357), [#1385](https://github.com/kucherenko/jscpd/pull/1385), thanks [@robin11030o](https://github.com/robin11030o))

- **`newDuplicatedLines` was one line short per new clone.** The JSON report counted the lines of a new clone as its last line minus its first, while `duplicatedLines` counts both ends, so two new clones of 30 and 39 lines gave `newDuplicatedLines` 67 next to `duplicatedLines` 69. A new clone now adds the lines it adds to `duplicatedLines`, in the JSON report and in the `jscpd_new_duplicated_lines` gauge of `openmetrics`. With `--similarity` the number was too high instead, because a line held by a function pair and by another clone counted twice. A script that compares the number with a limit may need a new limit. ([#1357](https://github.com/kucherenko/jscpd/issues/1357), [#1385](https://github.com/kucherenko/jscpd/pull/1385), thanks [@robin11030o](https://github.com/robin11030o))

- **An absolute scan path could make `--ignore` drop every file.** The folders above the scan path counted too: in a folder `proj`, `jscpd $PWD/src --ignore 'proj/**'` scanned no file and exited 0, while `jscpd src --ignore 'proj/**'` scanned them all. A `.jscpd.json` with `"path": ["crates"]` and `"ignore": [".worktrees/**"]` scanned nothing in a checkout under `.worktrees/`. A glob now sees the path of a file from the working directory, or from the scan path outside it, and an absolute glob around the scan path, such as `--ignore "$PWD/**"` with `$PWD/src`, no longer empties the scan. ([#1354](https://github.com/kucherenko/jscpd/issues/1354), [#1384](https://github.com/kucherenko/jscpd/pull/1384), thanks [@robin11030o](https://github.com/robin11030o))

- **`--ignore-identifiers` did not rename some JavaScript and TypeScript names.** A variable named `from`, `type`, `get`, `string`, `end` or `match` was kept as if it were a keyword, so it matched no other name and cut the clone: the same function with `[from, to]` in one file and `[first, last]` in the other was not found. Such a word is now renamed where it is a name and kept where it is a keyword, as in `import a from 'b'`. In JavaScript and TypeScript, `--ignore-annotations` now also drops a decorator with a name such as `@match`. ([#1430](https://github.com/kucherenko/jscpd/pull/1430), thanks [@abrahamguo](https://github.com/abrahamguo))

### Other

- [`docs/monorepos.md`](../docs/monorepos.md) has an Nx recipe: a target per project and one at the root, the `inputs` and `outputs` that keep the Nx cache right, and a gate for new clones with `nx affected` and `--baseline-from-ref`. ([#1429](https://github.com/kucherenko/jscpd/pull/1429), thanks [@ds1s1s1](https://github.com/ds1s1s1))

### Dependencies

- `tree-sitter-c-sharp` 0.25.0, which reads C# 15. Its grammar parses only the first branch of an `#if`, so `--similarity` and `--semantic` now read the `#elif` and `#else` branches in rounds of their own, and the methods in them are still compared. ([#1422](https://github.com/kucherenko/jscpd/pull/1422))

### Thank You ❤️

- [@adam-palmer1](https://github.com/adam-palmer1) (Adam Palmer, [CWA Security](https://cwasec.com)) for the private report of the reports written through links, with a full reproduction
- [@arturict](https://github.com/arturict) for the `--ignore` globs, the CodeClimate paths, the XML line count and the `--blame` authors ([#1406](https://github.com/kucherenko/jscpd/pull/1406), [#1416](https://github.com/kucherenko/jscpd/pull/1416), [#1417](https://github.com/kucherenko/jscpd/pull/1417), [#1427](https://github.com/kucherenko/jscpd/pull/1427), [#1428](https://github.com/kucherenko/jscpd/pull/1428))
- [@robin11030o](https://github.com/robin11030o) for absolute scan paths with `--ignore` and the line counts of the console, Markdown and JSON reports ([#1384](https://github.com/kucherenko/jscpd/pull/1384), [#1385](https://github.com/kucherenko/jscpd/pull/1385))
- [@lkjsxc](https://github.com/lkjsxc) for less memory in clone matching and the JSON report, and for faster reports ([#1407](https://github.com/kucherenko/jscpd/pull/1407), [#1409](https://github.com/kucherenko/jscpd/pull/1409), [#1412](https://github.com/kucherenko/jscpd/pull/1412))
- [@md384](https://github.com/md384) for halving the memory of a scan ([#1305](https://github.com/kucherenko/jscpd/pull/1305))
- [@Manoj7ar](https://github.com/Manoj7ar) for `--dead-code` over a subfolder ([#1386](https://github.com/kucherenko/jscpd/pull/1386))
- [@Kernel-Hunter](https://github.com/Kernel-Hunter) for the percent-encoded SARIF paths ([#1405](https://github.com/kucherenko/jscpd/pull/1405))
- [@DaniilPak](https://github.com/DaniilPak) for the Xcode line count ([#1415](https://github.com/kucherenko/jscpd/pull/1415))
- [@himanshujain112](https://github.com/himanshujain112) for Markdown prose with `--ignore-identifiers` ([#1404](https://github.com/kucherenko/jscpd/pull/1404))
- [@abrahamguo](https://github.com/abrahamguo) for the names `--ignore-identifiers` did not rename and the Markdown report ([#1403](https://github.com/kucherenko/jscpd/issues/1403), [#1430](https://github.com/kucherenko/jscpd/pull/1430))
- [@ds1s1s1](https://github.com/ds1s1s1) for the Nx recipe ([#1429](https://github.com/kucherenko/jscpd/pull/1429))

---

## 5.4.4

### New Features

- **`--new-only` lists only the new clones of a baseline run.** With `--baseline`, `--baseline-from-ref` or `--changed`, the reports used to list every clone and mark the new ones, so a script or an agent had to read the JSON to find what a change added. `--new-only` (config key `newOnly`) leaves the known clones out of every report. The totals, `--threshold` and the exit code still count every clone. The `ai` report now marks a new clone with `[new]` and counts them in its total, and the `markdown` report has a `New clones` line. ([#1359](https://github.com/kucherenko/jscpd/issues/1359), [#1392](https://github.com/kucherenko/jscpd/pull/1392))

- **`getJscpdReport()` returns the JSON report in Node.js.** With `runJscpd()` a caller still had to add `--reporters json --output <dir>`, find and parse `jscpd-report.json`, tell a failed gate from a failed run and remove the folder. `getJscpdReport(args, options)` in the `jscpd` npm package does all of it and returns the parsed report, also when a gate such as `--threshold` fails the run. Flags that write no JSON report, such as `--output` or `--dead-code`, throw an `Error` with `code === "JSCPD_UNSUPPORTED_ARG"` before anything runs, and a run that ends without a report throws `JSCPD_NO_REPORT` with its exit status and stderr. By [@abrahamguo](https://github.com/abrahamguo). ([#1288](https://github.com/kucherenko/jscpd/pull/1288), [#1292](https://github.com/kucherenko/jscpd/pull/1292))

### Bug Fixes

- **Files over `--max-size` or `--max-lines` were left out without a word.** The default `--max-size` is 1 MB, so two copies of a 1.1 MB file next to a small one gave `Found 0 clones`, and nothing said that two files were not scanned. `--help` and the docs also called `--max-lines` a limit per block, while it skips every file with more lines, and `docs/rust.md` said `--max-size` has no limit. A scan now prints a warning on stderr for each limit, with the number of files and the first five names: `Warning: jscpd skipped 2 files larger than --max-size 1mb: big1.js, big2.js`. A file without a known format, a file `--ignore` leaves out and a file under `--min-lines` are not counted. `--help`, the Action and the docs now describe both options as they work, fixed by [@jayspyroyale](https://github.com/jayspyroyale). ([#1351](https://github.com/kucherenko/jscpd/issues/1351), [#1388](https://github.com/kucherenko/jscpd/pull/1388))

- **A baseline marked an old clone new after an edit outside it.** The fingerprint was a hash of the whole lines of both copies, so changing code before the clone on its first line or after it on its last line, re-indenting both copies or adding a comment inside them made the clone new, and `--fail-on-new-clones` failed. The fingerprint is now a hash of the code tokens of the clone only, without whitespace and comments. It covers `--baseline`, `--baseline-from-ref` and `--changed`. Baseline files are `"version": 2` now: a version 1 file is still read by the old hash, with a hint to run `--update-baseline` once, and jscpd 5.4.3 and older can't read version 2. The SARIF and Code Climate fingerprints did not change. By [@a2499123744-del](https://github.com/a2499123744-del). ([#1358](https://github.com/kucherenko/jscpd/issues/1358), [#1339](https://github.com/kucherenko/jscpd/issues/1339), [#1387](https://github.com/kucherenko/jscpd/pull/1387))

- **`--similarity` paired functions differently from run to run.** With one scan path the files came in the order the walker threads found them, and a function with many look-alikes is linked to the first eight of them only, so on Linux an unchanged tree could report other pairs on the next run and `--baseline` failed with new clones nobody wrote. The files are now sorted by path for one scan path too, and the look-alikes of a function by their place in the files, so the pairs are the same on every run and with any `--workers`. Reported by [@Armontex](https://github.com/Armontex), fixed by [@hackandtoss](https://github.com/hackandtoss). ([#1302](https://github.com/kucherenko/jscpd/issues/1302), [#1389](https://github.com/kucherenko/jscpd/pull/1389))

- **A piece of JavaScript or TypeScript cut across functions matched nothing.** When the oxc parser gives up on a file, such as code copied from the middle of one function into another file or a file with a syntax error, the file went to the plain word tokenizer, and its tokens never matched the parsed files. A 21-line copy of a function was not reported. Such a file is now tokenized by the oxc lexer alone, so its tokens match the parsed files. Two limits stay: TypeScript types are not stripped in that file, so it does not match JavaScript files, and a regular expression in it is read as division, so the code next to it may not match. Operators such as `>=` and `>>` and template strings with any number of `${}` come out as in a parsed file. Repos with JS or TS files that don't parse can report more clones after the upgrade. By [@craftogrammer](https://github.com/craftogrammer). ([#1393](https://github.com/kucherenko/jscpd/issues/1393), [#1394](https://github.com/kucherenko/jscpd/pull/1394))

- **`--workers 0` held `--history` and `--dashboard` to one thread.** The main scan reads `--workers 0` as "pick the count", but `--history` and `--dashboard` read it as one thread and ran the clone and dead-code scans one after the other. `--workers 0` now means the same as no `--workers` everywhere. The docs no longer say the default is all CPU cores: it is the CPUs jscpd may use, and on Linux a container CPU limit already counts. A new section in [docs/monorepos.md](../docs/monorepos.md#large-monorepos-and-memory-limits) covers pods without a CPU limit and trees too large for one run. By [@hackandtoss](https://github.com/hackandtoss). ([#1363](https://github.com/kucherenko/jscpd/issues/1363), [#1390](https://github.com/kucherenko/jscpd/pull/1390))

- **`pip install jscpd` found nothing on glibc older than 2.34, and the npm package could not start on NixOS ([#1362](https://github.com/kucherenko/jscpd/issues/1362)).** The Linux wheels for glibc were tagged `manylinux_2_34`, so Debian 11, Ubuntu 20.04 and RHEL 8 had no wheel to install, and the pre-commit hook failed there. The static musl wheels are now tagged `manylinux_2_17` too, and pip and uv take them where the glibc wheel can't be installed. On npm, `npm install jscpd --libc=musl` installs the static build, on NixOS and on glibc older than 2.34. The `jscpd` and `cpd` commands now run it when the glibc build is not installed, or when its loader is missing, as on NixOS. When only the glibc build is there and it can't start, the command says so and names this install, not `binary not found`. ([#1374](https://github.com/kucherenko/jscpd/pull/1374))

- **GitHub code scanning could not find the files of a SARIF report over a subfolder.** `jscpd ./src -r sarif` wrote each file's path from the scanned folder (`a.ts`), and GitHub reads a relative path from the root of the repository, so the alerts pointed at files that don't exist. A path in the SARIF report now starts at the working directory when the scanned folder is inside it: `src/a.ts`. A run inside a package of a monorepo can start the paths at the repository root with the new `--git-root` flag (config `gitRoot: true`): `cd packages/app && jscpd src --git-root` writes `packages/app/src/a.ts`. A scan path outside that folder keeps its own base, as before. On Windows the folders in `originalUriBaseIds` are `file:///C:/...` URIs now, not paths like `\\?\C:\...`. The other reports are unchanged. By [@OnurrUgur](https://github.com/OnurrUgur). ([#1353](https://github.com/kucherenko/jscpd/issues/1353), [#1371](https://github.com/kucherenko/jscpd/pull/1371))

- **`NO_COLOR` and redirected output kept the colors.** `NO_COLOR=1 jscpd src > out.txt` wrote escape codes, which CI jobs that parse the console output had to strip. Colors are now off when `NO_COLOR` is set or stdout is not a terminal, as in 4.x. `FORCE_COLOR` turns them back on, and `FORCE_COLOR=0` turns them off on a terminal too. A GitHub Actions log is not a terminal either, so the console output there is plain now; set `FORCE_COLOR=1` to keep the colors. The "Badge saved to" line of the badge reporter follows `--no-colors` too. By [@jmichelsen](https://github.com/jmichelsen). ([#1352](https://github.com/kucherenko/jscpd/issues/1352), [#1372](https://github.com/kucherenko/jscpd/pull/1372))

- **`--min-lines N` dropped clones of exactly N lines.** Since 5.3.2 a clone from line 1 to line 5 is reported as 5 lines, but `--min-lines` still counted it as 4, so a clone had to be one line longer than the option asked. The token, `--similarity` and `--semantic` filters now count lines the way the reports do. A run with the default `--min-lines 5` can report 5-line clones it skipped before, so a baseline written by an older version shows them as new: run `--update-baseline` once after the upgrade. A copy cut to exactly N lines by an edit was dropped too, so a third copy of the code could take the place of the old clone and pass `--fail-on-new-clones`, as [@AlinJiang](https://github.com/AlinJiang) reported. By [@jmichelsen](https://github.com/jmichelsen). ([#1356](https://github.com/kucherenko/jscpd/issues/1356), [#1339](https://github.com/kucherenko/jscpd/issues/1339), [#1375](https://github.com/kucherenko/jscpd/pull/1375))

- **A `.jscpd.json` that is not valid JSON was skipped.** A config file jscpd found in the working directory and could not parse printed one line, and the run went on with the defaults, without the file's threshold and ignores, and exited 0. A CI gate passed after a typo such as a trailing comma. Now a broken file is passed over with a warning for the next config file, `.config/jscpd.json` or the `jscpd` key in `package.json`, and when no config file found can be used the run stops with exit code 1, as it does with `--config`. A file jscpd cannot read, such as a `.jscpd.json` saved in UTF-16, counts as broken; before, it was skipped without a word. An empty `.jscpd.json` is broken too. A `package.json` that is not valid JSON is still only a warning, because it may hold no `jscpd` key. By [@OnurrUgur](https://github.com/OnurrUgur). ([#1355](https://github.com/kucherenko/jscpd/issues/1355), [#1370](https://github.com/kucherenko/jscpd/pull/1370))

- **`--fail-on-new-clones .` failed with exit 2.** The baseline recipe in the docs, `jscpd --baseline .jscpd-baseline.json --fail-on-new-clones .`, stopped with `invalid value '.' for '--fail-on-new-clones [<N>]'`: the flag's number is optional, and the path after it was read as the number. `--exit-code src` failed the same way. Like `--similarity`, these flags now take a value after a space only when it is a number, so a path after them stays a path; `--fail-on-new-clones 3` and `--exit-code=7` work as before. The GitHub Action passes these values after `=`, and `false` in its `fail-on-new-clones` and `exit-code` inputs leaves the flag off. By [@OnurrUgur](https://github.com/OnurrUgur). ([#1350](https://github.com/kucherenko/jscpd/issues/1350), [#1369](https://github.com/kucherenko/jscpd/pull/1369))

- **A list of colors in a style sheet matched itself under `--ignore-identifiers`.** The tokenizer read a color such as `#fee3c909` as `#` and a name, and `--ignore-identifiers` renamed the name, so `--tint-a1: #e0f2fe0a;` and the next line looked the same. In CSS, Less, Sass, SCSS and Stylus a color in a declaration value is now one literal: `#` and 3, 4, 6 or 8 hex digits. An id selector such as `#add` or `#cafe` stays `#` and a name. A color keeps its value under `--ignore-identifiers`, so two rules that differ only in colors, or in the case of a color (`#FFF`, `#fff`), are no longer a renamed clone; add `--ignore-literals` to fold colors like numbers. A style sheet has fewer tokens now (a color is one token instead of two or three), so token counts and some clone ranges change even without these flags: run `--update-baseline` after upgrading if you keep a baseline of style sheets. By [@abrahamguo](https://github.com/abrahamguo). ([#1322](https://github.com/kucherenko/jscpd/pull/1322))

- **Two scan paths could show two files under one name.** A file was named by its path from the scan path it was found in, so with `dir-a` and `dir-b` as two paths, `dir-a/b.ts` and `dir-b/b.ts` both showed as `b.ts`. With several scan paths a file is now named from the folder that holds them all: `dir-a/b.ts` and `dir-b/b.ts`. A single scan path is shown as before, and `--absolute` is unchanged. Names in the reports of a scan with several paths change, so a tool that matches them by name sees new names once. Reported by [@holynewbie](https://github.com/holynewbie). ([#1324](https://github.com/kucherenko/jscpd/issues/1324), [#1325](https://github.com/kucherenko/jscpd/pull/1325))

- **A long list of files named on the command line was slow.** Pre-commit hooks, lint-staged and Bazel pass jscpd the files one by one, and every file started its own pool of walker threads. 3,000 files took about 8 s, while their folder took 0.05 s. A file you name is now read without the walker, and the same list takes about 0.3 s. It gets the same rules as before: the format filters, `--pattern`, `--ignore` and `--max-size` apply, the ignore files don't. Reported by [@atlas-loadbudget](https://github.com/atlas-loadbudget). ([#1306](https://github.com/kucherenko/jscpd/issues/1306), [#1307](https://github.com/kucherenko/jscpd/pull/1307))

- **Another file in the scan could move the start of a clone.** Detection keeps the first copy of every run of tokens it has seen. When a file scanned earlier held the start of the code two other files share, those tokens were taken by it, and the clone of the two files started a few tokens later, sometimes in the middle of a line. Adding, removing or renaming an unrelated file changed the clone's range and its fingerprint, so `--baseline` reported it as new. A clone now starts where its two files start to match, whatever else is scanned. Clones that were cut short get longer, so duplicated lines and percentages can go up, and a baseline saved by an earlier version reports each such clone as new once: run `--update-baseline` after upgrading. Reported by [@Emkej](https://github.com/Emkej). ([#1319](https://github.com/kucherenko/jscpd/issues/1319), [#1320](https://github.com/kucherenko/jscpd/pull/1320))

- **A jj workspace was scanned like a plain folder.** jscpd looked for `.git` only, so in a jj workspace the file walk, the language server and `--dead-code` read the hook samples of the git store inside `.jj` as Bash and Perl, and `--changed` said the folder is not inside a git repository. A folder with `.jj` now counts as a repository, `.jj` is skipped like `.git`, and `--changed`, `--changed-only`, `--baseline-from-ref` and `--history` say that the workspace needs `.git` (`jj git colocation enable`). `--blame` warns and runs without blame. Running these options through jj itself in a workspace without `.git` is still to do. ([#1275](https://github.com/kucherenko/jscpd/issues/1275), [#1277](https://github.com/kucherenko/jscpd/pull/1277))

### Other

- A new guide on jscpd.dev, [Baseline step by step](https://jscpd.dev/guides/baseline-workflow), shows how to run a baseline in a large project: the options to fix in `.jscpd.json`, recording the file, gating pull requests with `--fail-on-new-clones --new-only`, checking a change before a commit with `--changed`, accepting a clone and moving the file to version 2. [The baseline page](https://jscpd.dev/guides/baseline) covers the 5.4.4 changes.
- [`docs/monorepos.md`](../docs/monorepos.md) has a Turborepo recipe: a run from the root or from each package, what `--skip-isolated` hides, and the `outputs` and `inputs` that keep the Turborepo cache right. By [@oth54477](https://github.com/oth54477). ([#1368](https://github.com/kucherenko/jscpd/pull/1368))
- The v4 to v5 migration notes in [`docs/rust.md`](../docs/rust.md#migrating-from-jscpd-v4) say that v5 counts fewer tokens (no whitespace or newlines, about 60% of the v4 count on TypeScript and Python) while clone detection and the `--min-tokens` cut stay the same, list the 10 v4 flag spellings v5 no longer takes, and note that `sources` in the JSON statistics is a number now. By [@stan270](https://github.com/stan270). ([#1360](https://github.com/kucherenko/jscpd/issues/1360), [#1364](https://github.com/kucherenko/jscpd/pull/1364))

### Dependencies

- jscpd uses `jiff` instead of `chrono`, which is unmaintained (RUSTSEC-2026-0543). The report date prints as before, and the build loses 14 crates. ([#1309](https://github.com/kucherenko/jscpd/issues/1309), [#1310](https://github.com/kucherenko/jscpd/pull/1310), [#1347](https://github.com/kucherenko/jscpd/pull/1347))
- `url` 2.5.9 (RUSTSEC-2026-0592, [#1321](https://github.com/kucherenko/jscpd/pull/1321)), `cookie` 0.18.3 (RUSTSEC-2026-0594, [#1336](https://github.com/kucherenko/jscpd/pull/1336)), `serde_json` 1.0.157 (RUSTSEC-2026-0649 and RUSTSEC-2026-0650, [#1367](https://github.com/kucherenko/jscpd/pull/1367)) and `rustix` 1.1.6 (RUSTSEC-2026-0486, [#1291](https://github.com/kucherenko/jscpd/pull/1291)).
- `oxc` 0.162, `ruff`, `tree-sitter` 0.27.2, `tree-sitter-c-sharp` 0.24.0, `tree-sitter-php` 0.25.2, `tree-sitter-scala` 0.26.9, `serde-saphyr` 3.0.0, `clap` 4.6.10, `ureq` 3.6.0, `ignore` 0.4.35, `globset` 0.4.21, `sha2` 0.11.3, `xxhash-rust` 0.8.21, `env_logger` 0.11.12 and `rustc-hash` 2.1.4.

### Thank You ❤️

- [@OnurrUgur](https://github.com/OnurrUgur) for the SARIF paths, the config file check and a path after `--fail-on-new-clones` ([#1369](https://github.com/kucherenko/jscpd/pull/1369), [#1370](https://github.com/kucherenko/jscpd/pull/1370), [#1371](https://github.com/kucherenko/jscpd/pull/1371))
- [@jmichelsen](https://github.com/jmichelsen) for `NO_COLOR` and the `--min-lines` count ([#1372](https://github.com/kucherenko/jscpd/pull/1372), [#1375](https://github.com/kucherenko/jscpd/pull/1375))
- [@a2499123744-del](https://github.com/a2499123744-del) for the baseline fingerprint from code tokens ([#1387](https://github.com/kucherenko/jscpd/pull/1387))
- [@jayspyroyale](https://github.com/jayspyroyale) for the `--max-size` and `--max-lines` docs and help ([#1388](https://github.com/kucherenko/jscpd/pull/1388))
- [@hackandtoss](https://github.com/hackandtoss) for stable `--similarity` pairs and `--workers 0` ([#1389](https://github.com/kucherenko/jscpd/pull/1389), [#1390](https://github.com/kucherenko/jscpd/pull/1390))
- [@craftogrammer](https://github.com/craftogrammer) for the report and the first fix of JS and TS pieces that don't parse ([#1393](https://github.com/kucherenko/jscpd/issues/1393), [#1394](https://github.com/kucherenko/jscpd/pull/1394))
- [@abrahamguo](https://github.com/abrahamguo) for `getJscpdReport()` and the CSS colors ([#1288](https://github.com/kucherenko/jscpd/pull/1288), [#1322](https://github.com/kucherenko/jscpd/pull/1322))
- [@oth54477](https://github.com/oth54477) for the Turborepo recipe and [@stan270](https://github.com/stan270) for the migration notes ([#1368](https://github.com/kucherenko/jscpd/pull/1368), [#1364](https://github.com/kucherenko/jscpd/pull/1364))
- [@Armontex](https://github.com/Armontex), [@atlas-loadbudget](https://github.com/atlas-loadbudget), [@Emkej](https://github.com/Emkej), [@holynewbie](https://github.com/holynewbie) and [@AlinJiang](https://github.com/AlinJiang) for bug reports with the steps to reproduce them ([#1302](https://github.com/kucherenko/jscpd/issues/1302), [#1306](https://github.com/kucherenko/jscpd/issues/1306), [#1319](https://github.com/kucherenko/jscpd/issues/1319), [#1324](https://github.com/kucherenko/jscpd/issues/1324), [#1339](https://github.com/kucherenko/jscpd/issues/1339))

---

## 5.4.3

### New Features

- **`runJscpd()` runs the jscpd binary from Node.js.** `require("jscpd")` and `import { runJscpd } from "jscpd"` now export `runJscpd(args, options)`. It finds the platform binary the way the `jscpd` command does and returns the result of `spawnSync`, so a script no longer starts a second Node.js process to run the command, and tools such as knip see that the script uses `jscpd`. Where the command prints an error and exits, the function throws an `Error` with the same message. The types are in `index.d.ts`. Detection still runs only in the Rust binary, and nothing parses or returns clones in JavaScript. By [@abrahamguo](https://github.com/abrahamguo). ([#1238](https://github.com/kucherenko/jscpd/pull/1238))

- **The HTML report shows both fragments of a clone and highlights the code.** "Show code" used to open only the first fragment. Now it opens both side by side, or one above the other on a narrow screen, each under its file with line numbers in a gutter, and a long line scrolls inside its pane. The report highlights the code with Prism 1.30.0 again, as the v4 report did, and inlines only the languages it shows. A block inside another file, such as `guide.md:typescript`, keeps the lines that detection gives it. ([#1263](https://github.com/kucherenko/jscpd/issues/1263), [#1265](https://github.com/kucherenko/jscpd/pull/1265))

### Bug Fixes

- **The GitHub Action installed the newest jscpd, whatever ref you pinned.** The `version` input defaulted to `latest`, so `kucherenko/jscpd@v5.4.1` installed 5.4.2 once it came out. Now an empty `version` installs the release that the action's own ref belongs to, so pinning the action pins jscpd, and a Dependabot bump of the action updates both. `version: latest` still installs the newest release. This works from v5.4.3 on: older tags still install the newest jscpd. Reported by [@dannystaple](https://github.com/dannystaple), fixed by [@sarankumar1325](https://github.com/sarankumar1325). ([#1240](https://github.com/kucherenko/jscpd/issues/1240), [#1249](https://github.com/kucherenko/jscpd/pull/1249))

- **A `/*` or `//` inside a JS or TS string ended a `jscpd:ignore` region.** The tokenizer looked for the markers with a byte scan that took every `/*` and `//` for a comment, so `'a /* b'` inside a marked region opened a comment that ran to the end marker, and the code after the string came back as clones. The markers are now found by their text, as in the other languages, so a region runs from `jscpd:ignore-start` to the next `jscpd:ignore-end`. Markers inside template literals, such as the CSS of a styled component, keep working. Reported by [@bauchdj](https://github.com/bauchdj), fixed by [@sarankumar1325](https://github.com/sarankumar1325). ([#1257](https://github.com/kucherenko/jscpd/issues/1257), [#1258](https://github.com/kucherenko/jscpd/pull/1258))

- **"Ignore this clone" in the language server broke JSX.** It wrote `// jscpd:ignore-start` among JSX children, where the page shows it as text, and could put a marker inside a tag, such as `< /* jscpd:ignore-end *//ul>`, which TypeScript can't parse. Now it writes `{/* jscpd:ignore-start */}` among children and never puts a marker inside a tag. The start goes before the tag and the end after it, so the region still covers the clone. Each copy of a `--cross-formats` clone gets the comment of its own format, JSX in the `<script lang="tsx">` of a Vue, Svelte or Astro component gets the JSX markers, and a marker after `/` gets a space so it doesn't turn into a line comment. ([#1260](https://github.com/kucherenko/jscpd/pull/1260), [#1264](https://github.com/kucherenko/jscpd/pull/1264))

- **`--dead-code` reported a file loaded with ``import(`./x`)`` or `import('$lib/x')` as unused.** `import()` read only quoted specifiers and turned away any specifier with a `$` in it, so a backtick `import()` with nothing interpolated and SvelteKit's `$lib` alias were never followed. The importing file also lost 30 points of confidence on every finding. jscpd dropped ``import.meta.glob(`./pages/*.ts`)`` the same way. Now only `${` inside backticks counts as interpolation. On six repositories nothing new was reported. Reported with the cause by [@abrahamguo](https://github.com/abrahamguo). ([#1239](https://github.com/kucherenko/jscpd/issues/1239), [#1251](https://github.com/kucherenko/jscpd/pull/1251))

- **`--dead-code` reported constructors and dunder methods as unused members.** `constructor` in JavaScript and `__init__` or `__repr__` in Python are called by the runtime, not by name, and the unused-member check didn't skip them. It does now. Reported by [@abrahamguo](https://github.com/abrahamguo), fixed by [@sarankumar1325](https://github.com/sarankumar1325). ([#1253](https://github.com/kucherenko/jscpd/issues/1253), [#1254](https://github.com/kucherenko/jscpd/pull/1254))

- **`--dead-code` reported knip's `knip.ts` and `knip.js` as unused files.** They are knip's config, but no rule knew them. The new knip framework entry keeps them as entry points, and knip shows up in the console's `Frameworks:` line. Reported with the fix by [@abrahamguo](https://github.com/abrahamguo). ([#1255](https://github.com/kucherenko/jscpd/issues/1255), [#1256](https://github.com/kucherenko/jscpd/pull/1256))

- **The Linux binaries accepted certificates from the leaked emSign intermediate CAs.** rustls-webpki moved to 0.103.16 and webpki-roots and webpki-root-certs to 1.0.10, so they reject them. This matters for `--semantic-url` with a remote API on Linux. Model downloads are pinned by SHA-256, and macOS and Windows use the system TLS stack. (RUSTSEC-2026-0381, 0382, 0383, [#1236](https://github.com/kucherenko/jscpd/pull/1236))

- **`nix run github:kucherenko/jscpd` didn't build.** The flake built the dependencies without the workspace's `paste` shim and left out files that the crates include at compile time. It takes the whole `rust/` folder now, and a new Nix workflow builds and runs the package on Linux and macOS. ([#1272](https://github.com/kucherenko/jscpd/pull/1272))

### Other

- The release pipeline asks npmmirror to sync every npm package after a release, because the mirror never copied `jscpd-linux-x64-gnu@5.4.2`, and pnpm installs from it lost the Linux binary without a warning. Reported by [@icret](https://github.com/icret). ([#1261](https://github.com/kucherenko/jscpd/issues/1261), [#1262](https://github.com/kucherenko/jscpd/pull/1262))
- The release pipeline waits up to 30 minutes for npm to serve a new version, and the release tag now points at the release commit. ([#1232](https://github.com/kucherenko/jscpd/pull/1232), [#1250](https://github.com/kucherenko/jscpd/pull/1250))
- The Super Linter section of [`docs/ci-and-hooks.md`](../docs/ci-and-hooks.md#using-jscpd-with-super-linter) shows where the config file goes and how to gate on new clones only, with Super Linter v9.0.0 or later. ([#994](https://github.com/kucherenko/jscpd/issues/994))
- The README's "Who Uses jscpd" lists 28 projects and the file in each one that runs jscpd. ([#1287](https://github.com/kucherenko/jscpd/pull/1287))

### Dependencies

- `candle` moved to 0.11.1 and `zip` to 9.3.0, which fixes RUSTSEC-2026-0429 and the three zip advisories that were ignored until now ([#1278](https://github.com/kucherenko/jscpd/issues/1278), [#1279](https://github.com/kucherenko/jscpd/pull/1279))
- `askama` builds without its `config` feature, so the unmaintained `basic-toml` leaves the build (RUSTSEC-2026-0374, [#1230](https://github.com/kucherenko/jscpd/pull/1230))
- `oxc`, `ruff`, `tree-sitter` 0.27.1, `tree-sitter-scala` 0.26.4, `serde-saphyr` 2.0.0, `ureq` 3.5.1, `ignore` 0.4.34, `memmap2` 0.9.12 and `log` 0.4.35 moved to newer releases

### Thank You ❤️

- [@abrahamguo](https://github.com/abrahamguo) for `runJscpd()` and for three dead-code reports that came with the cause and the fix ([#1238](https://github.com/kucherenko/jscpd/pull/1238), [#1239](https://github.com/kucherenko/jscpd/issues/1239), [#1253](https://github.com/kucherenko/jscpd/issues/1253), [#1255](https://github.com/kucherenko/jscpd/issues/1255))
- [@sarankumar1325](https://github.com/sarankumar1325) for the Action version pin, the ignore markers and the dead-code member fix ([#1249](https://github.com/kucherenko/jscpd/pull/1249), [#1254](https://github.com/kucherenko/jscpd/pull/1254), [#1258](https://github.com/kucherenko/jscpd/pull/1258))
- [@dannystaple](https://github.com/dannystaple), [@bauchdj](https://github.com/bauchdj), [@crystalfp](https://github.com/crystalfp) and [@icret](https://github.com/icret) for the reports ([#1240](https://github.com/kucherenko/jscpd/issues/1240), [#1257](https://github.com/kucherenko/jscpd/issues/1257), [#1263](https://github.com/kucherenko/jscpd/issues/1263), [#1261](https://github.com/kucherenko/jscpd/issues/1261))

---

## 5.4.2

The post [What's new in jscpd 5.4.2](https://jscpd.dev/blog/jscpd-5-4-2) shows the new features with commands and real output.

### New Features

- **Boundaries keep the code of a module inside it.** The new `boundaries` key of the config file lists rules. A rule names the code it protects (`code`: a folder, a file, a glob, or a method as `path#name`), where copies of it must not show up (`notIn`, or every file outside `code` when it is left out) and where they may after all (`allow`). Every clone run checks the rules, and a copy of protected code outside its boundary fails the run with exit code 1. Import linters miss such copies, because a copied function imports nothing.
  - jscpd looks for copies three ways, and a rule can set its own bars in `thresholds`. Token clones find copy-paste, the structure comparison of `--similarity` finds an edited copy, and the `--semantic` model finds the same logic written again, often in another language. `disable` turns kinds off by their `--kind` names. Without a downloaded model, jscpd prints a warning and checks the rules without the semantic search.
  - A mistake in a rule, such as an unknown key or a glob that doesn't compile, stops the run with an error that names the rule. A rule that checks nothing in a run, after a typo in a path or a method name for example, gets a warning.
  - The console, console-full, ai and json reporters show the violations, the json one under `boundaries`. Baselines and `--changed` don't apply to violations yet, and SARIF, the language server and the MCP server don't report them.
  - [`fixtures/boundaries-demo`](../fixtures/boundaries-demo/README.md) is a small shop whose web app copies the backend's pricing and loan code. ([#1225](https://github.com/kucherenko/jscpd/issues/1225), [#1227](https://github.com/kucherenko/jscpd/pull/1227))

- **`--ignore-identifiers` pairs a name with one name.** Every name used to match every other name, so `x = x + x * x` was a clone of `d = a + b * c`, although its data flows another way. Now a name on one side has to stand for the same name on the other side every time, and two names can't stand for one, as in Baker's parameterized matching and NiCad's consistent renaming. On 24 projects in 11 languages, 6,942 of the 14,501 renamed clones that the old matching reported had no such mapping.
  - jscpd cuts a clone where a name starts to stand for two and still reports every part of `--min-tokens` tokens or more.
  - A name reached as a member, after `.` or `?.`, and after `->` in C, C++, PHP and Perl, is another name than a local of the same text. A constructor that sets `this.url = url` still matches its copy that sets `this.url = link` ([#1220](https://github.com/kucherenko/jscpd/pull/1220)).
  - `--ignore-identifiers` and `--ignore-identifiers=consistent` give the new matching, `--ignore-identifiers=blind` the old one. The config takes `"ignoreIdentifiers": true`, `"consistent"` or `"blind"`, and the Action input takes `consistent` or `blind`. The value goes after `=` only, so `--ignore-identifiers src/` still scans `src/`.
  - [`fixtures/type2-demo`](../fixtures/type2-demo/README.md) has the `consistent` and `members` examples. ([#1217](https://github.com/kucherenko/jscpd/issues/1217), [#1218](https://github.com/kucherenko/jscpd/pull/1218))

- **`--similarity` pairs a name with one name too.** The fingerprint of a subtree now records how its names repeat, so `x = x + x * x` no longer scores 1.0 against `d = a + b * c`, and a renamed copy still does. Members, labels such as keyword arguments and object keys, and types each have names of their own, so `self.url = url` still matches `self.url = link`. A function's own name matches any name. Kotlin's `true`, `false` and `null` and Clojure's `true`, `false` and `nil` are literals now. On the same 24 projects, 15 of 23,530 pairs fell below 0.8, and runs take 2 to 9% longer. `--ignore-identifiers=blind` brings back the old scores and also turns on renamed token clones. [`fixtures/similarity-demo/names`](../fixtures/similarity-demo/names) scores a renamed copy at 1.00 and a mirrored function at 0.74. ([#1219](https://github.com/kucherenko/jscpd/pull/1219))

- **`--history` tracks the health score, and a bare `--history` walks the last 30 commits.** Every commit of the series gets the score that `jscpd --health` gives its tree. The console draws a health chart under the duplication chart and adds HEALTH and CHANGE columns, and every point of the JSON report has `health`. `--health` and `--dashboard` take `--history` now: the badge or the dashboard comes first, then the series, in the markdown and html reports too.
  - `jscpd --history` used to fail with "a value is required". Without a value the flag takes the config's `history`, or else the newest 30 commits of HEAD (`--history-limit`). `--history-every N` spaces them N commits apart, and the Action's `history` input takes `true`.
  - jscpd scans a commit the way it scans the working tree: `--ignore` and `--pattern` see its files at their working-tree paths, and the checkout runs none of the repository's hooks. A walk that stops at the edge of a shallow clone prints a warning that names the commit.
  - The last 30 commits of axios take about 5.4 seconds, against 4.9 without the health score. ([#1199](https://github.com/kucherenko/jscpd/pull/1199))

- **jscpd knows 73 more formats by extension, and files by name.** 94 of 224 formats had no built-in extension, a gap that came from v4, so `jscpd .` skipped Dockerfiles, Makefiles, `go.mod`, Elixir and Nix files unless you mapped them. The new extensions come from GitHub Linguist, and a table of file names maps `Dockerfile`, `Containerfile`, `Makefile`, `go.mod`, `CMakeLists.txt`, `Gemfile`, `Jenkinsfile` and others. Existing formats got more suffixes, such as `.zsh`, `.jsonc`, `.tfvars` and `.sbt`. A Markdown fence such as ` ```dockerfile ` takes its format from the same table, and `--formats-exts` and `--formats-names` still win over every built-in mapping. [`FORMATS.md`](../FORMATS.md) lists the file names too. ([#1174](https://github.com/kucherenko/jscpd/issues/1174), [#1192](https://github.com/kucherenko/jscpd/pull/1192))

### Changes

- **`jscpd .` scans more files.** On 22 repositories the new file associations picked up 1 to 5 more files each, mostly Dockerfiles, `.editorconfig`, `.jsonc`, Makefiles and `go.mod`, and jscpd scans the `.rst` files of Sphinx docs like Markdown. The duplication percentage can move, and a `--threshold` gate can fail. ([#1192](https://github.com/kucherenko/jscpd/pull/1192))

- **`--ignore-identifiers` reports fewer renamed clones, and some of them are shorter.** A baseline that 5.4 made with `--ignore-identifiers` is a blind one. Keep `--ignore-identifiers=blind` with it or update the baseline, or `--fail-on-new-clones` reports the cut clones as new. ([#1218](https://github.com/kucherenko/jscpd/pull/1218))

- **`--history` walks first parents.** A merged branch counts as its merge commit, so a range across merged branches gives fewer points than before. jscpd builds a series only when a reporter shows it (console, console-full, ai or json, and markdown or html with `--health` or `--dashboard`), so a badge-only `--health` job no longer walks the range. The ai lines read `37be780 2026-08-08 2/1/47.6 +47.6 health 72 -2` now, and a wrong health or dead-code option no longer fails a clone run. ([#1199](https://github.com/kucherenko/jscpd/pull/1199))

### Bug Fixes

- **jscpd aborted on a Markdown page whose front matter ran into a code fence.** A page that opens with a horizontal rule and later shows a Python stub had front matter from the rule down to the stub's `...`, across the fence, and the scan panicked: `jscpd` exited with 134, and `jscpd --mcp` and `jscpd --lsp` died. A `---` on the first line now opens front matter only when the next line isn't blank, as Pandoc reads it, and only a `---` or `...` line before the first code fence closes it. The frontmatter of an Astro component follows the same rule. A page of code fences that never close used to take quadratic time, 3.9 seconds for 100 KB, and takes 0.04 seconds now. ([#1223](https://github.com/kucherenko/jscpd/issues/1223), [#1226](https://github.com/kucherenko/jscpd/pull/1226))

- **A Razor view was read out of order.** jscpd tokenized the HTML of a whole view and then the C# of its blocks, so a clone across that seam ended before it started: release builds printed ranges such as `[48:48 - 5:35]`, and debug builds panicked. A view is now one stream in the order of its text. Two identical views count as duplicated from the first line to the last, and markup in an `@if` or `@foreach` block matches the same markup outside one. ([#1221](https://github.com/kucherenko/jscpd/issues/1221), [#1222](https://github.com/kucherenko/jscpd/pull/1222))

- **The MCP server's `check_duplication` never matched a Vue, Svelte or Astro snippet.** It tokenized a snippet as one stream, while a scan splits a component into its blocks and a Markdown file into its prose and fences. A component snippet met only the components inside Markdown fences, by meaning it found nothing, and the fences of a Markdown snippet matched nothing either. The server now splits a snippet the way a scan splits a file of its format. Each match has `format` and `lines`, and the note names every block too short to match. #1228 also fixed how jscpd counts the duplicated lines of a clone whose two fragments swap places, so the statistics of a `--cross-formats` run can change a little. ([#1224](https://github.com/kucherenko/jscpd/issues/1224), [#1228](https://github.com/kucherenko/jscpd/pull/1228), [#1229](https://github.com/kucherenko/jscpd/pull/1229))

- **`--history` failed when git's `log.showSignature` was on.** git printed the signature check of each signed commit before the commit, and jscpd took that line for a commit hash. jscpd now passes `--no-show-signature` and reads only lines that start with a commit hash. Reported with an exact reproduction by [@vitorcsbrito](https://github.com/vitorcsbrito). ([#1195](https://github.com/kucherenko/jscpd/issues/1195), [#1196](https://github.com/kucherenko/jscpd/pull/1196))

- **`--compare` paired a function with every near-best lookalike.** It took the rule of `--semantic`, where a group of near-equal functions all pair with each other, but in a port a function has one counterpart. A pair now stays only when it is the best match of one of its two functions, and a near tie goes to the partner in a file of the same name. On the analysis modules of Lucene and Lucene.NET the pairs went from 2,219 to 1,392, and the share of pairs between files of the same name from 46% to 73%. Analysis and numbers by [@MysterionRise](https://github.com/MysterionRise). ([#1162](https://github.com/kucherenko/jscpd/issues/1162), [#1194](https://github.com/kucherenko/jscpd/pull/1194))

- **`--semantic` reported a page and the component it renders as a clone.** It skips a pair when one function calls the other, but it didn't count a JSX element such as `<EditUserForm />` as a call. It does now, and so does the call graph of `--compare`. Reported by [@Rosenblad](https://github.com/Rosenblad), fixed by [@cristianchiriac](https://github.com/cristianchiriac). ([#1210](https://github.com/kucherenko/jscpd/issues/1210), [#1211](https://github.com/kucherenko/jscpd/pull/1211))

- **Reports named a clone in a Markdown block or a component like `guide.md:markup`.** The VS Code extension opened that name as a file and failed. The JSON `name`, the language server's `jscpd/clones` and `jscpd/semantic`, the XML `path` and the xcode location now name the file, and the JSON keeps the block's language in `format`. The console, ai and HTML reports still name the block. ([#1200](https://github.com/kucherenko/jscpd/pull/1200))

- **Every repository counted the hook samples in `.git/hooks`.** The walk takes hidden files, so it went into `.git` too, and the 9 bash files and 1 perl file that `git init` writes counted in the file count, the line totals and the health score. jscpd now skips `.git` folders. ([#1193](https://github.com/kucherenko/jscpd/pull/1193))

### Other

- jscpd depends on basta 0.3.2. basta reads YAML with serde-saphyr now, since its old parser, serde_yaml_ng, sits on the unmaintained unsafe-libyaml (RUSTSEC-2024-0449) ([#1198](https://github.com/kucherenko/jscpd/pull/1198)), and it gives `--history` the dead-code report without the compiler's Rust findings ([#1199](https://github.com/kucherenko/jscpd/pull/1199)).
- The README shows the duplication of jscpd's own Rust code and a badge to follow the author on X ([#1197](https://github.com/kucherenko/jscpd/pull/1197)).

### Dependencies

- rustls moved to 0.23.46 for RUSTSEC-2026-0346 to 0349 ([#1201](https://github.com/kucherenko/jscpd/pull/1201)). cargo deny and cargo audit ignore three advisories about extracting zip archives, RUSTSEC-2026-0367 to 0369: jscpd extracts no archive, and candle-core 0.11 still needs zip 8 ([#1215](https://github.com/kucherenko/jscpd/pull/1215), [#1216](https://github.com/kucherenko/jscpd/pull/1216)).
- ruff moved to 0.0.17 ([#1202](https://github.com/kucherenko/jscpd/pull/1202)), tree-sitter-php to 0.25.1 ([#1204](https://github.com/kucherenko/jscpd/pull/1204)), tree-sitter-language to 0.1.9 ([#1205](https://github.com/kucherenko/jscpd/pull/1205)), sha2 to 0.11.1 ([#1207](https://github.com/kucherenko/jscpd/pull/1207)) and serde_json to 1.0.154 ([#1208](https://github.com/kucherenko/jscpd/pull/1208)).
- In CI, actions/setup-node moved to 7.1.0 ([#1203](https://github.com/kucherenko/jscpd/pull/1203)), actions/download-artifact to 8.0.2 ([#1206](https://github.com/kucherenko/jscpd/pull/1206)) and taiki-e/install-action to 2.87.28 ([#1209](https://github.com/kucherenko/jscpd/pull/1209)).

### Thank You ❤️

- [@soodoku](https://github.com/soodoku) for the issue behind the new `--ignore-identifiers`, with numbers from Django and scikit-learn ([#1217](https://github.com/kucherenko/jscpd/issues/1217))
- [@MysterionRise](https://github.com/MysterionRise) for the analysis of `--compare` on Lucene and Lucene.NET ([#1162](https://github.com/kucherenko/jscpd/issues/1162))
- [@cristianchiriac](https://github.com/cristianchiriac) for the JSX fix in `--semantic` ([#1211](https://github.com/kucherenko/jscpd/pull/1211)), and [@Rosenblad](https://github.com/Rosenblad) for the report ([#1210](https://github.com/kucherenko/jscpd/issues/1210))
- [@vitorcsbrito](https://github.com/vitorcsbrito) for the `log.showSignature` report and its reproduction ([#1195](https://github.com/kucherenko/jscpd/issues/1195))
- [@pygarap](https://github.com/pygarap) for the file associations issue ([#1174](https://github.com/kucherenko/jscpd/issues/1174))

---

## 5.4.1

### New Features

- **`--similarity` compares the structure of functions in 15 languages.** jscpd parses every function and method and normalizes its syntax tree: the names of the functions it calls and its operators stay, local names, field names and literals become markers, and comments and the parentheses around one expression drop out. Every subtree of that tree is a fingerprint, and two functions score the Jaccard index of their two fingerprint sets, so a renamed copy scores 1 and an edited statement lowers the score.
  - It reads JavaScript, TypeScript, Python, Java, Kotlin, Scala, C#, Go, Rust, C, C++, PHP, Ruby, Swift and Clojure, and the code blocks of Markdown files and the scripts of Vue, Svelte and Astro components. 5.4.0 compared JavaScript and TypeScript only.
  - The search is exact: it finds every pair at or above the ratio. A function nested in another is part of it, and test files and Rust `mod tests` are left out. Code between `jscpd:ignore-start` and `jscpd:ignore-end`, or matched by `--ignore-pattern`, adds nothing to a function ([#1144](https://github.com/kucherenko/jscpd/pull/1144)).
  - `--similarity` alone compares at 0.8. `--min-nodes` (config key `minNodes`, 20 by default) sets the smallest normalized tree that takes part, `--min-lines` applies as before and `--min-tokens` does not. The JSON report gives the node count of both functions as `nodes`.
  - While the method was built, a check on 100 open-source repositories against a brute-force implementation of it, which scores every pair, found the same 58,405 pairs with the same scores, and jscpd's runs took 64.8 seconds on one thread against 498.
  - [`fixtures/similarity-demo`](../fixtures/similarity-demo/README.md) has a runnable example in every language. ([#1129](https://github.com/kucherenko/jscpd/issues/1129), [#1132](https://github.com/kucherenko/jscpd/issues/1132), [#1134](https://github.com/kucherenko/jscpd/issues/1134), [#1136](https://github.com/kucherenko/jscpd/issues/1136), [#1139](https://github.com/kucherenko/jscpd/issues/1139), [#1147](https://github.com/kucherenko/jscpd/issues/1147), [#1148](https://github.com/kucherenko/jscpd/issues/1148), [#1149](https://github.com/kucherenko/jscpd/issues/1149), [#1150](https://github.com/kucherenko/jscpd/issues/1150), [#1152](https://github.com/kucherenko/jscpd/issues/1152), [#1155](https://github.com/kucherenko/jscpd/issues/1155), [#1138](https://github.com/kucherenko/jscpd/pull/1138), [#1141](https://github.com/kucherenko/jscpd/pull/1141), [#1142](https://github.com/kucherenko/jscpd/pull/1142), [#1143](https://github.com/kucherenko/jscpd/pull/1143), [#1145](https://github.com/kucherenko/jscpd/pull/1145), [#1146](https://github.com/kucherenko/jscpd/pull/1146), [#1156](https://github.com/kucherenko/jscpd/pull/1156))

- **An `edn` reporter.** `-r edn` writes `jscpd-report.edn` with `{:candidates [...] :clones [...]}`. The candidates are every pair `--similarity` found, most similar first, with their score, language, both locations and node counts, also the pairs a token clone already reports. The clones are the ones the other passes found, with their kind, method and score. ([#1151](https://github.com/kucherenko/jscpd/issues/1151), [#1153](https://github.com/kucherenko/jscpd/issues/1153), [#1156](https://github.com/kucherenko/jscpd/pull/1156))

- **`--changed` reports the clones of the files you are working on.** The changed files are the ones `git status` lists: staged, unstaged and untracked files, and a renamed file under its new name. jscpd still scans every file and reports a clone when one of its fragments is in a changed file, so a new file that copies an unchanged one shows up.
  - The first run saves the clones of HEAD to `.jscpd-baseline.json` at the repository root, or to the `--baseline` file, with the commit and a hash of the scan paths and options. Later runs read it and mark the clones HEAD did not have as `[NEW]`, so `--fail-on-new-clones` works with it. jscpd builds the file again after a commit or for other paths or options. A baseline file without a commit, such as one `--update-baseline` wrote, is used as it is.
  - `--changed-only` scans the changed files alone, and they match only one another.
  - Both flags are command line only. [`fixtures/changed-demo`](../fixtures/changed-demo/README.md) walks through five steps. ([#1154](https://github.com/kucherenko/jscpd/issues/1154), [#1172](https://github.com/kucherenko/jscpd/pull/1172))

- **`--report-name` sets the base name of the report files.** Linter aggregators such as MegaLinter run several tools into one reports folder, and two jscpd runs there overwrote each other's `jscpd-report.json`. `--report-name megalinter-jscpd` (config key `reportName`) names the `json`, `xml`, `csv`, `html`, `markdown`, `sarif` and `edn` reports, and the GitHub Action takes it as the `report-name` input. The badge, OpenMetrics and CodeClimate files keep their names. The name must be a plain file name: a path, an extension or an empty name is an error. Contributed by [@MannXo](https://github.com/MannXo). ([#1015](https://github.com/kucherenko/jscpd/issues/1015), [#1058](https://github.com/kucherenko/jscpd/pull/1058))

- **The MCP server finds every type of clone and compares folders.** Every tool takes `kinds`: `exact`, `renamed`, `similar` and `semantic`, or `type1` to `type4`. Without it, a tool reports what `jscpd` reports with the server's options. `compare_folders(left, right)` returns the JSON report of `--compare` for two folders. The server speaks the MCP revision 2026-07-28, and clients of the older revisions keep working. `check_duplication` now finds every copy of a snippet, where it used to match one of two, and `--mcp` no longer ignores `--semantic`. ([#1135](https://github.com/kucherenko/jscpd/pull/1135), [#1137](https://github.com/kucherenko/jscpd/pull/1137))

### Changes

- **`--similarity` scores differ from 5.4.0.** The method is new, so a pair that scored 0.85 before can score lower now. Refresh a `--threshold` or a baseline that was set on the old results. `--similarity 1` now reports functions with the same structure; up to 5.4.0 a ratio of 1 turned the search off, and jscpd prints a warning that says so. The options that the method replaced never reached a release. ([#1156](https://github.com/kucherenko/jscpd/pull/1156))

### Bug Fixes

- **`--semantic` and `--compare` found functions named `if` in C, C++ and C# code.** Around `#if` and `#ifdef`, the grammars read `else if (…) { }` as a function named `if`, or `while` or `await`, and every `if (` in the scan counted as a call to it, so in `--compare` one such branch could collect thousands of callers. jscpd now drops a function whose type is the keyword `else`. A word such as `if`, `while` or `catch` before a parenthesis counts as a call only as a member, as in `promise.catch(f)`. Reported by [@MysterionRise](https://github.com/MysterionRise), fixed by [@mvanhorn](https://github.com/mvanhorn). ([#1163](https://github.com/kucherenko/jscpd/issues/1163), [#1188](https://github.com/kucherenko/jscpd/pull/1188))

- **Three `--compare` fixes found on Apache Lucene and Lucene.NET**, all by [@MysterionRise](https://github.com/MysterionRise):
  - Test helpers now count toward the namesakes of a call. A private `assertEquals` in Lucene's benchmark code took all 6,127 calls to the name, 6,126 of them from tests. ([#1165](https://github.com/kucherenko/jscpd/pull/1165))
  - The HTML map cuts a long folder label in its middle, so the folders of one module no longer read alike. ([#1166](https://github.com/kucherenko/jscpd/pull/1166))
  - A .NET test project counts as tests wherever `Tests` sits in its dotted name, as in `Lucene.Net.Tests.Analysis.Common`. Before, 6,736 functions in 771 files of such projects counted as code. ([#1167](https://github.com/kucherenko/jscpd/pull/1167))

- **The `--compare` reports disagreed.** The console and the HTML map now round a share the same way, so 60 of 147 functions read 41% in both. A Tests block appears only when a side has a test that counts, and a declaration without a body no longer counts as a function. ([#1130](https://github.com/kucherenko/jscpd/pull/1130))

- **`--dead-code` reported an import used only in a TSDoc link as unused.** `{@link X}`, `{@linkcode X}` and `{@linkplain X}` now count as uses of `X`, as TypeScript counts them, and in JavaScript files the JSDoc types of `@param`, `@returns`, `@type` and the like count too. A name in the docs credits the import only, so a function that only a link names is still reported. ([#1170](https://github.com/kucherenko/jscpd/issues/1170), [#1171](https://github.com/kucherenko/jscpd/pull/1171))

- **`--ignore-pattern` dropped the wrong tokens in code blocks.** jscpd computed the ranges on the host file but tokenized Markdown fences, component scripts and Razor blocks from the block's own offsets. The ranges now move to the block. ([#1144](https://github.com/kucherenko/jscpd/pull/1144))

- **git commands run from a hook acted on the hook's repository.** jscpd's git subprocesses now drop the variables git exports to hooks, such as `GIT_DIR` and `GIT_INDEX_FILE`; before, `--baseline-from-ref` in a pre-commit hook wrote the base tree into the commit's index. A `--history` range or a `--baseline-from-ref` ref that starts with `-` is refused, so a scanned repository's config can no longer pass git an option such as `--output=<file>`. The worktree cleanup no longer prunes the user's other worktrees, and an API key that an embeddings API echoes in an error is redacted. ([#1169](https://github.com/kucherenko/jscpd/pull/1169))

- **The Nix flake warned about `stdenv.isDarwin`.** It uses `stdenv.hostPlatform.isDarwin` now. Contributed by [@mlavrinenko](https://github.com/mlavrinenko). ([#1133](https://github.com/kucherenko/jscpd/pull/1133))

### Other

- **The minimum Rust version is 1.97.** oxc 0.153 and ruff 0.0.16 need it. ([#1187](https://github.com/kucherenko/jscpd/pull/1187))
- jscpd depends on basta 0.3.1, which has the dead-code fixes above.
- The tests check behavior instead of implementation details, and CI measures line coverage ([#1168](https://github.com/kucherenko/jscpd/pull/1168)). The release retries `cargo publish` while the crates.io index catches up ([#1123](https://github.com/kucherenko/jscpd/pull/1123)), and the `compare-codebases` skill keeps vendored and build folders out of a comparison ([#1124](https://github.com/kucherenko/jscpd/pull/1124)).

### Dependencies

- oxc moved to 0.153 ([#1125](https://github.com/kucherenko/jscpd/pull/1125), [#1184](https://github.com/kucherenko/jscpd/pull/1184)), ruff to 0.0.16 ([#1185](https://github.com/kucherenko/jscpd/pull/1185)) and tree-sitter-swift to 0.7.4 ([#1186](https://github.com/kucherenko/jscpd/pull/1186)), together in [#1187](https://github.com/kucherenko/jscpd/pull/1187). The new Swift grammar reads `nil` as a node of its own, and `--similarity` treats it as a literal.
- xxhash-rust moved to 0.8.19 ([#1126](https://github.com/kucherenko/jscpd/pull/1126), [#1140](https://github.com/kucherenko/jscpd/pull/1140)), and yoke-derive to 0.8.4 because 0.8.3 was yanked.
- In CI, taiki-e/install-action moved to 2.87.26 ([#1127](https://github.com/kucherenko/jscpd/pull/1127), [#1183](https://github.com/kucherenko/jscpd/pull/1183)) and dorny/test-reporter to 3.2.0 ([#1182](https://github.com/kucherenko/jscpd/pull/1182)).

### Thank You ❤️

- [@pygarap](https://github.com/pygarap) for the issues that shaped the new `--similarity`, the `edn` reporter and `--changed`: [#1129](https://github.com/kucherenko/jscpd/issues/1129), [#1131](https://github.com/kucherenko/jscpd/issues/1131), [#1132](https://github.com/kucherenko/jscpd/issues/1132), [#1134](https://github.com/kucherenko/jscpd/issues/1134), [#1136](https://github.com/kucherenko/jscpd/issues/1136), [#1139](https://github.com/kucherenko/jscpd/issues/1139), [#1147](https://github.com/kucherenko/jscpd/issues/1147), [#1148](https://github.com/kucherenko/jscpd/issues/1148), [#1149](https://github.com/kucherenko/jscpd/issues/1149), [#1150](https://github.com/kucherenko/jscpd/issues/1150), [#1151](https://github.com/kucherenko/jscpd/issues/1151), [#1152](https://github.com/kucherenko/jscpd/issues/1152), [#1153](https://github.com/kucherenko/jscpd/issues/1153), [#1154](https://github.com/kucherenko/jscpd/issues/1154)
- [@MannXo](https://github.com/MannXo) for `--report-name` ([#1058](https://github.com/kucherenko/jscpd/pull/1058))
- [@mvanhorn](https://github.com/mvanhorn) for the fix of phantom C# functions ([#1188](https://github.com/kucherenko/jscpd/pull/1188))
- [@MysterionRise](https://github.com/MysterionRise) for three `--compare` fixes ([#1165](https://github.com/kucherenko/jscpd/pull/1165), [#1166](https://github.com/kucherenko/jscpd/pull/1166), [#1167](https://github.com/kucherenko/jscpd/pull/1167)) and the report of phantom functions ([#1163](https://github.com/kucherenko/jscpd/issues/1163))
- [@mlavrinenko](https://github.com/mlavrinenko) for the Nix flake fix ([#1133](https://github.com/kucherenko/jscpd/pull/1133))
- The readers of the [DOU.ua discussion](https://dou.ua/forums/topic/62369/) who reported the TSDoc false positive ([#1170](https://github.com/kucherenko/jscpd/issues/1170))
- [@emanuelb](https://github.com/emanuelb) ([#357](https://github.com/kucherenko/jscpd/issues/357)), [@jonim8or](https://github.com/jonim8or) ([#411](https://github.com/kucherenko/jscpd/issues/411), [#412](https://github.com/kucherenko/jscpd/issues/412)), [@JiangWeixian](https://github.com/JiangWeixian) ([#449](https://github.com/kucherenko/jscpd/issues/449)) and [@umair2602](https://github.com/umair2602) ([#519](https://github.com/kucherenko/jscpd/issues/519)), whose older reports this cycle's triage closed

---

## 5.4.0

### New Features

- **A language server: `jscpd --lsp`.** An editor starts jscpd for a workspace, and the files you edit get what jscpd finds as diagnostics that follow the text in the editor, saved or not. After 300 ms without typing, the server tokenizes the file again from the buffer and searches its detection pool again from the tokens it keeps for the rest of the project.
  - The server runs five analyses: clones (exact, renamed and near-miss copies), similar functions (`--similarity`), semantic clones (`--semantic`), dead code (`--dead-code`) and complexity, with a limit of 15 per function and the complex-file bar of the health score per file. Only clones are on unless you turn the others on, with `--lsp-analyses`, with the `lsp` section of `.jscpd.json`, or from the editor's settings, and each place wins over the one before it.
  - The code of each diagnostic is the id of its rule, the one the SARIF reporters write for clones and dead code. A clone is a warning, as in SARIF, and `lsp.clones.warningTokens` lowers the smaller ones to information. Dead code is a hint that editors fade.
  - Each `.jscpd.json` in the workspace makes its folder a project of its own, and clones are found within a project. A workspace with no config is one project across all its folders.
  - A clone comes with "Go to the other copy" and "Ignore this clone", which wraps the fragment in `jscpd:ignore-start` and `jscpd:ignore-end` comments. Dead code and semantic clones run in the background after a save, and the progress of each run ends with what it found, such as `94 files, 13 clones`.
  - Editor clients can ask for the whole project's clones, semantic pairs, dead code, complexity and statistics with custom requests.
  - [docs/editors.md](../docs/editors.md) has the setup for Neovim, Helix, Sublime Text, Emacs and JetBrains IDEs, and [`fixtures/lsp-demo`](../fixtures/lsp-demo/README.md) is a project that shows each analysis. ([#1120](https://github.com/kucherenko/jscpd/issues/1120), [#1121](https://github.com/kucherenko/jscpd/pull/1121), [#1122](https://github.com/kucherenko/jscpd/pull/1122))

- **Comparing two codebases, experimental: `--compare`.** `jscpd --compare source target` pairs the functions of two folders with the `--semantic` model and reports which functions of each side have a counterpart in the other. During a port to another language or platform, that is what is still to port; for two implementations of one app, it is what only one of them has.
  - A function pairs with its counterpart when the model finds them each other's closest match. A short function the model cannot place pairs by name when the names match once case and underscores are ignored and the code is similar enough. Every pair has its similarity and a level, `high`, `medium` or `low`, and the report lists the pairs under other names on their own.
  - Tests and code are measured apart, and a test pairs only with a test. jscpd tells a test by the conventions of its language, such as `*_test.go`, `test_*.py`, `*.test.ts` or Rust's `#[cfg(test)]`, and JavaScript test cases take part under their titles.
  - The console, JSON and Markdown reporters print the totals per side and per file, the functions with no counterpart and the pairs. `-r html` writes a migration map: both sides as dependency graphs with the pairs bridging them, a table of the same pairs, and the functions ready to port, whose callees all have a counterpart already. The JSON report lists those as `readyToPort`.
  - On the Java and Python versions of nayuki/QR-Code-generator, it paired 30 of 41 Java functions with no wrong pair. [`fixtures/compare-demo`](../fixtures/compare-demo/README.md) is a runnable example. ([#1115](https://github.com/kucherenko/jscpd/pull/1115), [#1118](https://github.com/kucherenko/jscpd/pull/1118), [#1119](https://github.com/kucherenko/jscpd/pull/1119))

- **Agent skills for ports.** `compare-codebases` explains how `--compare` pairs functions and how to check a comparison. `code-migration` ports a codebase tests first, binds tests to code by coverage, and takes the next function to port from `--compare`. Install them with `npx skills add kucherenko/jscpd --skill <name>`. ([#1115](https://github.com/kucherenko/jscpd/pull/1115), [#1117](https://github.com/kucherenko/jscpd/pull/1117))

### Changes

- **Pairs from `--similarity` have a SARIF rule of their own, `jscpd/similar-function`.** The `similar` kind comes from two mechanisms that find different things, and SARIF filed both under `jscpd/similar-code`. That rule now keeps the copies merged across a gap (`--max-gap-lines`), and Code Climate's `check_name` follows. GitHub code scanning matches alerts by rule, so the first upload of `--similarity` results after the update closes the old alerts and opens the same findings under the new rule. ([#1121](https://github.com/kucherenko/jscpd/pull/1121))

### Other

- A failed `cargo publish` now fails the release job instead of passing it. ([#1116](https://github.com/kucherenko/jscpd/pull/1116))

---

## 5.3.3

### New Features

- **Semantic clones, experimental: `--semantic`.** The token passes match runs of tokens, so they miss two functions that do the same job with different code. Such a function may be renamed and restructured, or written in another language, like a validation rule that a Rust backend enforces and a Svelte frontend repeats (Type-4 clones). `--semantic` (config key `semantic`) embeds every function with a code embedding model and reports the pairs whose vectors point the same way as clones of kind `semantic`.
  - jscpd embeds the functions of JavaScript, TypeScript, JSX, TSX, Vue, Svelte, Astro, Python, Rust, Go, Java, Kotlin, C#, C, C++, PHP, Ruby, Scala and Swift files that clear `--min-tokens` and `--min-lines`. It embeds each function's code without comments, starting at the name the function is declared under.
  - Two functions pair only if they are in different files, neither calls the other, and the clones already found do not cover both. Each must be the other's closest match among the functions of its language; a function that is only close to the best match needs a higher similarity. The cosine must reach `--semantic-threshold` for a pair across languages, or `--semantic-same-threshold` for a pair within one language (0.4125 and 0.6375 with the default model), and it must stand at least 3 standard deviations above each function's background. `--semantic-scope same` keeps the pairs within one language, and `--semantic-scope cross` keeps the pairs across languages.
  - The default model, [CodeRankEmbed](https://huggingface.co/nomic-ai/CodeRankEmbed) (MIT), runs inside jscpd on the CPU once `jscpd --semantic-download` has fetched it (548 MB, pinned by revision and SHA-256), and a scan makes no network call. In a comparison of nine open models, it found more known clones than jina-embeddings-v2-base-code at the same precision, and reviewers judged more of its pairs to be duplicates. jscpd also runs jina-embeddings-v2-base-code, which is faster: `jscpd --semantic-download jina-embeddings-v2-base-code` fetches it (324 MB), and `--semantic-model jina-embeddings-v2-base-code` scans with it.
  - `--semantic-url` sends the functions to an OpenAI-compatible embeddings API instead, such as Ollama, llama.cpp, text-embeddings-inference or a hosted API. jscpd reads the API key only from `JSCPD_SEMANTIC_API_KEY`, and sends it only to a URL given on the command line or to a server on this machine. A config file can neither hold a key nor send code to another host on its own.
  - jscpd caches the vectors, so a repeat run embeds only the functions whose code changed. Each set of scanned paths has its own cache file. Once the vectors of changed and deleted functions make up more than a quarter of that file, the next run that embeds something rewrites it without them. `--semantic-rebuild-cache` embeds everything again and replaces the file at once.
  - Each model scores similarity on its own scale, so each model gets its own thresholds. `jscpd --semantic-models` lists the nine models jscpd has calibrated, with their thresholds, licenses and where they run. `--semantic-model` takes any of them by the name in that list (`CodeRankEmbed`), by Hugging Face id or by Ollama name, and the thresholds follow the model. The rule for groups of copies has two more settings, tuned with jina-embeddings-v2-base-code: a near-best margin of 0.05 and a floor of 0.8. jscpd scales both for every other model by the model's gap between its two thresholds, which gives 0.075 and 0.7125 for CodeRankEmbed. Qwen3-Embedding-0.6B and jina-code-embeddings-0.5b expect an instruction before the text, and jscpd puts the one they were calibrated with before every function; the config key `prefix` replaces it. A model that jscpd has not calibrated gets 0.6 and 0.75, and the run warns about it.
  - The console prints `Clone found (rust, semantic ~0.78)`, `-r ai` prints `[~0.78 semantic]`, JSON carries `"kind": "semantic"` and `similarity`, and SARIF uses the rule `jscpd/semantic-code`. `--kind semantic` keeps only these clones. The code lives in a new crate, `cpd-semantic`, and a run without `--semantic` works as before.
  - [`fixtures/semantic-demo`](../fixtures/semantic-demo/README.md) is a runnable example: a Rust API and a SvelteKit frontend with 8 rules written on both sides and 2 features written twice in one language. ([#1101](https://github.com/kucherenko/jscpd/pull/1101), [#1103](https://github.com/kucherenko/jscpd/pull/1103), [#1105](https://github.com/kucherenko/jscpd/pull/1105), [#1108](https://github.com/kucherenko/jscpd/pull/1108), [#1110](https://github.com/kucherenko/jscpd/pull/1110))

### Bug Fixes

- **A scan path inside another scanned its files twice.** With `jscpd . src`, or a config file that lists `src` next to `src/generated`, jscpd walked every file under the inner path once for each path and reported each of those files as a clone of itself. `--semantic` embedded their functions twice and paired each one with itself. Version 4 read those files once, and so does jscpd now, as it already did with `--follow-symlinks`. See [`fixtures/nested-paths-demo`](../fixtures/nested-paths-demo/README.md). ([#1106](https://github.com/kucherenko/jscpd/pull/1106))

- **Svelte components lost two kinds of use to `--dead-code`.** Svelte reads a store as `$name`, in the script and in the markup, and that is often the only use that `import { page } from '$app/stores'` gets, so `--dead-code` reported the import as unused with 100% confidence. It also reported a name as an unused symbol when the markup read it only inside the `${…}` of a template literal, as in ``href={(p) => `/?${base}&page=${p}`}``, because the markup scan skipped template literals the way it skips plain strings. `$name` now counts as a read of `name` (runes such as `$state` and `$props`, and `$$props`, do not), and jscpd reads the placeholders of a template literal as code in every component format. On two SvelteKit apps, sshx and the RealWorld example, the six and three findings of basta 0.3.0 were all of these two kinds, and neither app has a finding now. See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#components). ([#1102](https://github.com/kucherenko/jscpd/pull/1102))

- **Positions in files with Windows line endings drifted.** The generic tokenizer, which reads Python, Go, Java, C# and most other formats, moved one byte forward per line where a CRLF line ends in two bytes, so every position was short by the number of lines above it. The `position` values in the JSON report were off, and an `--ignore-pattern` match removed tokens a byte behind per line, which changed the token counts of the clones around it. Files with CRLF endings now report true byte offsets, and where a pattern applies, their clones can count different tokens than before. Files with LF endings are unaffected. See [`fixtures/crlf-demo`](../fixtures/crlf-demo/README.md). ([#1101](https://github.com/kucherenko/jscpd/pull/1101))

### Dependencies

- **`paste` is gone from the build.** The crate is unmaintained (RUSTSEC-2024-0436), and candle's matrix kernels, `pulp` and `tokenizers` still depend on it. The workspace now patches it with a small local crate that hands its one macro to `pastey`, its maintained successor, so `cargo audit` and `cargo deny` pass without an ignore for the advisory. The patch goes away once those crates release their switch to `pastey`. `sha2` moved to 0.11, and every other dependency to its latest compatible release. ([#1107](https://github.com/kucherenko/jscpd/issues/1107), [#1109](https://github.com/kucherenko/jscpd/pull/1109))
- oxc moved to 0.151 and ruff to 0.0.15, each as one family of crates ([#1098](https://github.com/kucherenko/jscpd/pull/1098)), and clap to 4.6.7 ([#1097](https://github.com/kucherenko/jscpd/pull/1097)).

### Deprecations

- **`--min-duplicated-lines` never did anything, and now says so.** Since the first 5.x release, the docs described it as a minimum percentage of duplication to report, but no code ever read it: a scan with `--min-duplicated-lines 100` found the same clones as one without it. jscpd now hides the flag from `--help` and prints a warning when it is passed, and a later release will remove it. The flag is still accepted, so a script that passes it keeps working. To fail a run on too much duplication, use `--threshold`; to set the smallest clone worth reporting, use `--min-lines` or `--min-tokens`. ([#1100](https://github.com/kucherenko/jscpd/pull/1100))

---

## 5.3.2

### New Features

- **Rust dead code, read from the compiler.** jscpd does not parse Rust, and does not need to. Every `cargo build` already prints lines like `function `reprint` is never used`, with real name resolution, trait dispatch and macro expansion behind them. The dead-code run now reads that output, from the JSON of `cargo check` (or `build`, `clippy`, `test --no-run`), and reports it next to everything else, through the same categories, reporters and `--min-confidence`, at 100% confidence.
  - `basta` takes `--rust-diagnostics <file>`, or `-` for a pipe: `cargo check --all-targets --message-format=json | basta . --rust-diagnostics -`.
  - jscpd takes the same flag for `--dead-code`, `--dashboard` and `--health`, so a Rust project gets its health badge from the check it already runs: `cargo check --all-targets --message-format=json | jscpd . --health --rust-diagnostics - --reporters badge`. The dead-code section of the config file takes the file as `rustDiagnostics`.
  - Neither tool runs cargo itself, because that would execute the project's build scripts and procedural macros.
  - The compiler's span covers only the name, so the item's real size is read from the source. An item that `--all-targets` reports twice is counted once. A diagnostic inside a macro expansion, or for a crate outside the scanned paths, is left out.
  - A finding from a test target is handled like a test file in any other language: reported only with `--include-tests`, at 85%.
  - In a workspace, cargo writes paths relative to the workspace root, and they are resolved as such. A relative `manifest_path` in a hand-edited or copied file is resolved from where the file lives.
  - The compiler never reports a `pub` item of a library, and it has no notion of an unused file, so jscpd reports neither for Rust.
  - The dashboard's dead-code heading no longer names three languages, and a project with no language the run could read says so in its health score.
  - See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#rust-from-the-compiler). ([#1089](https://github.com/kucherenko/jscpd/pull/1089))

### Bug Fixes

- **Text around an embedded code block was counted as code.** A `ts` block in a markdown file, a `<script>` in a single-file component: jscpd scans these under the embedded language's own format, and the block keeps the line numbers of the file it lives in. The statistics read those numbers as if the block ran the whole way, which put the markdown prose and the component templates into the embedded language's line counts — both the total and the duplicated lines. On a repository with about 3600 markdown files the typescript row said 51.30% of lines were duplicated where the same code, scanned with `-f typescript`, said 3.37%. Neither number was a typo and both came from the same run.

  An embedded source now counts the lines its blocks occupy, and a clone counts the block lines it covers rather than everything its fragment reaches across. The two percentage columns agree again, which is the quickest way to check a run: they measure the same duplication, so when the line column sits far below the token column it is counting text that holds no code. Ordinary files are counted exactly as before. See [`fixtures/embedded-stats-demo`](../fixtures/embedded-stats-demo/README.md). ([#1091](https://github.com/kucherenko/jscpd/pull/1091), closes [#1090](https://github.com/kucherenko/jscpd/issues/1090))

- **Every clone was one line short.** Duplicated lines came from `end - start`, so a clone covering lines 10 through 19 counted nine — while the console printed `10 lines` for it, from its own arithmetic. Line counts are inclusive now, and the header and the table come from one place. Expect duplicated-line totals to rise by about one line per clone, and percentages with them. ([#1091](https://github.com/kucherenko/jscpd/pull/1091))

### Other

- The dead-code engine in this release is basta 0.3.0, which is also published on its own: [`basta` on npm](https://www.npmjs.com/package/basta), [crates.io](https://crates.io/crates/basta) and [GitHub](https://github.com/kucherenko/basta/releases/tag/v0.3.0).

---

## 5.3.1

### New Features

- **`--dashboard` lists the largest code files.** The Project section now ranks files by lines, with their tokens and size, next to the largest formats — the files worth splitting, beside the most complex ones further down. Only code is ranked: a lockfile, a changelog or a long HTML page is often the longest file in a repository and nothing anyone would refactor, so prose, data and markup files are left out, as they are from the complexity list. `--summary-top` sets the rows, and the `json`, `markdown` and `html` reporters carry the same list (`project.largestFiles` in `jscpd-dashboard.json`, an added key). See [`fixtures/dashboard-demo`](../fixtures/dashboard-demo/README.md). ([#1086](https://github.com/kucherenko/jscpd/pull/1086))

- **basta now detects which frameworks a project uses.** A framework runs files that nothing imports: a router's pages, a runtime's plugin directories, handlers it finds by convention. basta used to know three such cases, hard-coded: Nuxt, Nitro and WXT. It now reads them from a list of about fifty definitions built into the binary, [`frameworks.yaml`](crates/basta/frameworks.yaml). The list covers Next.js, Nuxt, Nitro, WXT, Plasmo, Remix, React Router, SvelteKit, Astro, SolidStart, TanStack Start, Qwik City, Gatsby, RedwoodJS, Angular, NestJS, AdonisJS, Sails, `@fastify/autoload`, Strapi, Medusa, Ember, Quasar, React Native, Expo, Cloudflare Workers, Vercel, Netlify, Serverless, Trigger.dev, Docusaurus, VitePress, Eleventy, Storybook, Histoire, Jest, Vitest, Mocha, AVA, Playwright, Cypress, Cucumber, Prisma, Knex, Sequelize, TypeORM, Hardhat and Create React App.
  - A framework counts as present when basta finds any one of three things: its config file, its package among the `package.json` dependencies, or its section in `package.json`. basta checks every directory that holds scanned files, so each package of a monorepo is treated as its own project.
  - Several frameworks can apply at once, and each one keeps its own files alive. A Next.js application with Storybook, Vitest and Prisma counts as four.
  - The files and directories a framework loads are matched relative to the directory where the framework was found. basta also reads the framework's config for the settings that move directories: `srcDir`, `entrypointsDir`, `appDirectory`, `sourceRoot` in `nest-cli.json`, and `imports: false`.
  - The console report lists what was detected, for example `Frameworks: next (apps/web), vitest`. Both `basta` and `jscpd --dead-code` print it.
  - New `basta` flags: `--list-frameworks` prints the list. `--framework <name>` treats a framework as present, which helps when the scan starts below its `package.json`. `--no-frameworks` turns detection off. `--frameworks-config <file>` loads your own definitions, in YAML or JSON, in the same shape as the built-in list. basta also picks up `basta.frameworks.{yaml,yml,json}` from the working directory. Your definitions can add a framework basta does not know, or replace a built-in one that has the same name. If the file fails to load, basta stops with an error, because running without it would report as dead the very files the definitions protect.
  - A definition can also list the names its framework looks up in your code, under `globals`. The built-in list has `getServerSideProps`, `generateMetadata` and the route segment config for Next; `loader`, `action` and `meta` for Remix and React Router; `load`, `actions`, `prerender` and the hooks for SvelteKit; `getStaticPaths` for Astro; the Gatsby Node, browser and SSR APIs; the lifecycle methods of Angular and Nest; `onRequest*` for Cloudflare Pages Functions; `handler` for Netlify and Serverless functions; and more. basta treats a declaration with such a name as used. It never reports it, including under `--include-entry-exports` and as an unused member, and everything the declaration calls stays reachable.
  - A plain name in `globals` applies to every file of the project. The `{ names, files }` form limits names to the files the framework reads them from, so `loader` counts for Remix under the app directory and is an ordinary name everywhere else. This also fixes a React Router route named from `routes.ts`. basta reaches that file through a string, so it is not an entry point, and its `loader` used to be reported as an unused export.
  - Nitro now follows `srcDir` and treats `tasks/` as loaded by the framework.
  - See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#frameworks). ([#1087](https://github.com/kucherenko/jscpd/pull/1087))

- **`.jscpd.json` can hold dead-code settings in a section of their own.** The `deadCode` key (also spelled `dead-code` or `basta`) used to be a boolean that turned the mode on. It can now also be an object with these keys: `enabled`, `categories`, `minConfidence`, `minLines`, `entry`, `ignore`, `includeTests`, `includeEntryExports`, `threshold`, and the framework settings `frameworks` (definitions written inline, in the shape of `frameworks.yaml`), `frameworksConfig`, `framework` and `noFrameworks`.
  - The object only supplies settings. It turns the mode on only when it says `"enabled": true`, so you can keep clone settings and dead-code settings in one file and choose the run on the command line. `"deadCode": true` still works as the switch.
  - A flag wins over the section. The section wins over the older top-level keys (`minConfidence`, `entry`, `deadCodeCategories`, …), which still work.
  - `minLines` and `threshold` exist only inside the section, because the top-level keys with those names are about clones. The top-level `minLines` is the smallest clone to report and is never applied to a dead-code run. The top-level `threshold` is a limit for duplicated lines. A dead-code run still falls back to it when the section sets no `threshold`, as before.
  - A misspelled key inside the section is reported by name.
  - `jscpd --dead-code` and `--dashboard` now also pick up `basta.frameworks.{yaml,yml,json}` from the working directory.
  - The standalone `basta` binary reads the same section from the same file. It has a new `-c, --config <file>` flag. Without it, basta looks in the working directory for `.jscpd.json`, `.config/jscpd.json` or `package.json`. Both tools give the same result when you start them in the same directory.
  - See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md#in-the-config-file). ([#1087](https://github.com/kucherenko/jscpd/pull/1087))

### Fixes

We ran basta next to knip and fallow on 55 repositories: the GitHub trending lists for JavaScript, TypeScript, Vue, Svelte and Astro, plus the source code of Nuxt, Next.js, Svelte, Gatsby and Astro. The run found these problems in basta, all fixed in [#1087](https://github.com/kucherenko/jscpd/pull/1087:

- **`--dead-code` was very slow on projects with many path aliases.** basta tested every import against every alias in the project, and it did the slow check first: comparing the importer's path with the directory of the config that declared the alias, one path segment at a time. A monorepo with 150 packages, each listing a few hundred `paths`, took 198 s (ever-gauzy). Next.js took 83 s. basta now checks first whether the alias pattern matches the import at all, which fails on the first character for almost every alias. The same two projects now take 3.3 s and 4.4 s, and the findings are byte for byte the same.
- **A catch-all alias made every package import slow.** With `"*": ["./*", "../../node_modules/*"]`, an import of `react` went through the resolver from every file, and each miss built and hashed about twenty candidate paths. The module index can now tell in two lookups whether a path could name any module, under any extension or as a directory index, and the answer is exact. LibreChat went from 4.0 s to 0.86 s with identical findings.
- **Vite's `'@': '/src'` alias was read as the root of the file system.** In a Vite alias target a leading `/` means the project root, as it does in a URL, and many projects write the alias that way. basta lost every `@/` import in such a project and reported its components as unused files at 95% confidence. MoeKoeMusic went from 55 unused files to 0.
- **``require(`./x`)`` with backticks was ignored.** A template literal with nothing interpolated is as static as a quoted string, and Gatsby writes every string that way. Gatsby went from 584 unused files to 352.
- **An arrow function in a Svelte or Astro attribute broke parsing.** In `<script on:load={() => { … }} src=…>`, basta took the `>` of `=>` for the end of the tag and passed the rest of the attribute to the JavaScript parser as the component's script. The file failed to parse, and everything it imports was reported as unused. cobalt went from 37 unused files to 8.
- **Django migrations and management commands were reported as unused files.** So were `admin.py`, `apps.py`, template tags, and the modules that settings name by dotted path. Django, Alembic and Scrapy are now in the framework list, detected by `manage.py`, `alembic.ini` and `scrapy.cfg`. AdventureLog went from 144 unused Python files to 6.
- **A file named only by a path string without an extension is no longer reported at full confidence.** `resolve(distDir, 'runtime/handlers/island')` is how a framework registers a file it loads itself. It is not an import, and basta does not treat it as one. But a file whose own path ends the same way now gets a new reason, `path-appears-in-string` ("its path appears in a string literal"), which costs 40 points. That puts the file under the default threshold of 60, and it still shows up with `--min-confidence 0`. Nuxt went from 83 unused files to 46. The reason is a new possible value of `reasons` in the JSON report.
- `--dead-code` read a [WXT](https://wxt.dev) browser extension as almost entirely dead ([#1082](https://github.com/kucherenko/jscpd/issues/1082)): the framework's `entrypoints/` directory — background, content scripts, popup pages — was not recognized as entry points, and its `@`/`~` → `srcDir`, `@@`/`~~` → root aliases live only in the generated `.wxt/tsconfig.json`, which no repository commits, so the whole tree dangled and cascaded (Tencent/BrowserSkill: 27.9% "unused", 115 unused files — now 0.4% and 5). A `wxt.config.*` now marks the entrypoints and auto-import directories as entries, honoring `srcDir`, `entrypointsDir` and `imports: false`, and declares the conventional aliases, the same way `nuxt.config.*` roots Nuxt's directories and `svelte.config.*` supplies `$lib`. ([#1083](https://github.com/kucherenko/jscpd/pull/1083))
- Markup, stylesheet and template files (HTML, XML, SVG, CSS, Handlebars, …) were assigned a complexity, counting words like `if`, `for` or a media query's `and` as branches — an HTML page could top the "Most complex files" list. These formats now have complexity `0`, like prose and data files already did, and are therefore no longer counted as code by the health score: an all-markup project reports "no code files" instead of being scored on its markup. Component formats (Vue, Svelte, Astro) still count in full through their script blocks. The markup block of a component file (tokenized as `html`) is now also excluded from the duplication share, matching the `css`/`scss` blocks that already were. ([#1081](https://github.com/kucherenko/jscpd/pull/1081)) ([#1084](https://github.com/kucherenko/jscpd/pull/1084))

### Other

- The dead-code engine in this release is basta 0.2.0, which is also published on its own: [`basta` on npm](https://www.npmjs.com/package/basta), [crates.io](https://crates.io/crates/basta) and [GitHub](https://github.com/kucherenko/basta/releases/tag/v0.2.0).

---

## 5.3.0

### New Features

- **`--dashboard` shows the whole project on one screen**: size and largest formats, duplication (clone count per kind, breakdown by format), complexity (most complex files), and dead code (JavaScript/TypeScript/Python, largest findings), all under a health badge. It runs the clone and dead-code scans side by side, so it costs about as long as the slower one, not their sum; `--workers` budgets the pair. `--summary-top` sets rows per list; detection options (`--min-tokens`, `--kind`, `--ignore`, …) and dead-code options (`--entry`, `--dead-code-categories`, `--min-confidence`) apply to their own sections. Reporters: `console`, `json` (`jscpd-dashboard.json`), `badge` (`jscpd-health-badge.svg`), `markdown`/`html` (`jscpd-dashboard.md`/`.html`). Clone-run exit gates apply (`--threshold`, `--exit-code`, `--fail-on-empty`); the baseline family needs a clone report this mode doesn't write, so `--baseline`/`--baseline-from-ref`/`--update-baseline` warn and are ignored, and `--fail-on-new-clones` is refused. See [`fixtures/dashboard-demo`](../fixtures/dashboard-demo/README.md).

- **`--health` scores a codebase from 0 to 100.** Duplication, dead code and complexity — each a share of code lines — are mixed with a "typical project" prior, scored on a half-life curve, and combined into one weighted geometric mean and a letter grade. Duplication skips markup, stylesheet and template blocks (HTML, CSS, Handlebars, …), since a repeating style rule isn't the same maintenance problem as repeating logic; component/script languages (Vue, Svelte, Astro, GraphQL) still count in full. The console line names what it measured and, when relevant, what it left out (`5.4% in typescript (no text)`). A dimension that can't be measured — no JavaScript/TypeScript/Python for dead code, no complex files — is left out and named (`dead code n/a`) rather than scored as clean. `--health-input FILE` (config key `healthInput`) folds in metrics from other tools; the same object can live under a `health` key in `.jscpd.json` to tune the built-in dimensions' half-life and weight. Reporters: `console` (badge), `ai` (one line), `json`, `badge`, `markdown`/`html`. See [`fixtures/dashboard-demo`](../fixtures/dashboard-demo/README.md#health).

- **`--complexity` runs the complexity half of `--summary` without the clone scan**: same walk, same tokenizing, same filters, but detection — the part that scales with codebase size — never starts. Reporters: `console`, `ai`, `json` (`jscpd-complexity.json`). Can't combine with `--dead-code`, `--dashboard` or `--mcp`, and warns instead of silently ignoring options it has nothing to apply to (`--threshold`, `--exit-code`, the baseline family, `--history`, `--kind`).

- **`--kind` filters clones by how they were found**: `exact`, `renamed`, `similar`, or one of the two mechanisms behind `similar` — `gap` (`--max-gap-lines`) and `ast` (`--similarity`). Statistics, `--threshold` and every reporter see the filtered list. It never turns a detector on by itself: `--kind ast` without `--similarity` warns that no such clones can be found, and an unknown kind is an error rather than a typo that silently reports a clean scan.

- **`--summary --summary-by complexity` now reads like real cyclomatic complexity** — the old estimate was one path per *file* plus every branch keyword it could see, matching neither the name nor any language consistently. Detection, tokenization and clone output are untouched; everything below is scoped to the summary.

  Short-circuit operators now count: only the JavaScript tokenizer emitted `&&` as one token, so for the other 200-odd formats `&&`/`||` were unreachable branch entries — the most common branch operator in C, C++, C#, Java, Go, Rust, PHP, Swift and Kotlin contributed nothing. Adjacent punctuation is now joined before matching, which also stops `??` being counted twice.

  A branch is counted the way its language spells it — Rust's `match` arms by their `=>` (one branch fewer than arm count), Swift's `guard` and Go's `select` added, `?` counted as a ternary only where it actually opens one (told apart from `String?`/`x?.y` by the preceding token), and `?:` read as Elvis in Kotlin/Groovy but as an optional property in TypeScript. One global keyword list couldn't have handled all of that at once.

  Complexity is now one path per function, not per file: where a language has a reliable marker (`def`, `fn`, `func`, `function`, `fun`, `=>` for JS arrow functions) the baseline is the function count; elsewhere it stays at one, as before. A docstring no longer adds branches either — the tokenizer now closes a `"""` string against the literal it actually arrives in (so a three-line docstring doesn't get read as three branch-bearing words), for the nine languages where `"""` is a real delimiter (Python, Kotlin, Scala, Groovy, Swift, Java, Julia, Elixir, Dart) and not where it's an escape (C# verbatim strings, VB.NET, SQL, Pascal).

  A word a file binds as a name is that file's name, not a branch keyword: `case`, `when` and `cond` are keywords in some languages and ordinary identifiers in others, and the tokenizer can't tell — but what a file assigns to, reads off an object, or lists as a parameter is now excluded, so `case = 3` or `f(case, when)` no longer counts as a branch.

  C, C++, Java, Objective-C and C# declare a function with no keyword at all (`head(args) {`), told apart from an `if`/`switch`/`for`'s closing `) {` by tracking what preceded the open paren — so those languages now count functions like the rest instead of falling back to one path per file.

  Measured against [lizard](https://github.com/terryyin/lizard) on ten GitHub-trending projects across nine languages, agreement on file ranking rose from 0.83 to 0.92 (median Spearman) and the median ratio to lizard's own figure went from 0.75 to 1.00, every project improving. C++ moved from 0.71 to 0.94, C# from 0.82 to 0.99. Remaining differences are intentional: lizard counts a `match` once regardless of arm count, and doesn't count `??`. [`fixtures/summary-demo`](../fixtures/summary-demo/README.md) has one file per language whose complexity can be counted by hand.

- **`--dead-code`: find code nothing runs** — a new engine (**basta**) that ships inside the jscpd binary and also stands alone as a `basta` command. It builds the import graph from a project's entry points and walks it, reporting unused files, exports, module-private declarations, imports and (opt-in) unused class members, across JavaScript, TypeScript, JSX, TSX, Vue, Svelte, Astro and Python.

  Entry points come from `package.json` (`main`, `module`, `bin`, `exports`, `scripts`), `pyproject.toml` (`[project.scripts]` and entry-point tables) and conventions (`src/index.ts`, `__main__.py`, framework routes, `*.config.ts`, `.d.ts`, shebangs, `if __name__ == "__main__"`, every `__init__.py`); a manifest naming a built file is mapped back to its source. `--entry <glob>` adds more.

  It's a graph traversal, not a reference count, so dead code cascades: a helper whose only caller is dead is reported too. Every finding carries a confidence score (0-100) and, below 100, a reason it might be wrong — an `eval`/`getattr` call, an unrecognised decorator, a wildcard re-export, a name that only appears in a string literal, a file that failed to parse. `--min-confidence` sets the floor (default 60).

  CommonJS is read alongside ESM (`require`, destructured `require`, `module.exports`, `exports.a`, dynamic `import()`), so a Node project that never touched `import` isn't read as a pile of dead files. Import aliases resolve through `tsconfig.json`/`jsconfig.json` `paths`/`baseUrl`, including monorepo `extends` chains, so a Next.js `@/components/x` alias reaches its file instead of looking missing. A path named only as a string — `new URL('./w.ts', import.meta.url)`, a build entry, a `vitest.config.ts` setup file — counts as used. Python honors quoted type annotations under `TYPE_CHECKING` and resolves `src/`-layout imports; files that fail to parse are listed under `statistics.unparsedFiles`.

  Single-file components (`.vue`/`.svelte`/`.astro`) are read whole, script and markup together — the script is masked in place rather than extracted, so reported positions stay real, and the markup is scanned for kebab-case component names, `{{ … }}` interpolations, actions/transitions and attribute expressions. Skipping this would report every component import as dead and every module a component alone imports as unused. Framework directory conventions (Nuxt's `components/`, `composables/`, etc., in both v3 and v4 layouts) are read from the project's own config rather than guessed from names, so a real import isn't silenced.

  Import paths are read the way the project's own build reads them: `vite.config.*`/`svelte.config.*` aliases join `tsconfig.json` paths, SvelteKit's `$lib` convention is read directly since its generated tsconfig isn't committed, computed specifiers (`` import(`./services/${type}.vue`) ``) resolve as globs, `import.meta.glob()` patterns are followed, and markup-expression `import()` counts as an edge while the same text in a comment doesn't. Nitro's `api/`/`routes/`/`middleware/` are read as file-system routes like Nuxt's.

  Monorepo package names (`@acme/ui`, `@acme/ui/date`) now resolve through the owning `package.json`'s `exports`/`main`/`module`, found by walking up to the workspace root (`pnpm-workspace.yaml`, `lerna.json`, `turbo.json`, or a root `workspaces` manifest) rather than stopping at the package directory.

  Measured on thirty Vue, Svelte and Astro trending projects against the previous release, reported unused files fell from 1093 to 481, and the share with a real importer in the tree dropped from 83% to 62%. Components imported only from `.mdx` are still reported — basta doesn't read MDX, so use `--entry` to mark them used.

  It ships on npm and crates.io as [`basta`](https://www.npmjs.com/package/basta) ([crates.io](https://crates.io/crates/basta)), version 0.1.0, with its own `basta-<platform>` packages and its own release trigger (a `basta-v*` tag, not the push to master that releases jscpd), so neither release drags on the other. Inside the jscpd binary, the same engine answers to `jscpd --dead-code`. Languages plug in through one trait (`basta::lang::Analyzer`); [`docs/basta-extending.md`](../docs/basta-extending.md) walks through adding one.

  The mode reuses what a jscpd user already knows — the same walker and filters (`--ignore`, `--format`, `.gitignore`, `--max-size`, `--follow-symlinks`), the same fifteen reporter names, the same `--threshold`/`--exit-code` gates. `--dead-code-categories` narrows what's reported; `--include-tests` and `--include-entry-exports` widen it. See [`fixtures/dead-code-demo`](../fixtures/dead-code-demo/README.md) and [the docs](../docs/rust.md#dead-code-detection---dead-code).

### Fixes

- A single wrong-typed field in `.jscpd.json` (`"entry": "src/index.js"` where an array was expected) discarded the whole config instead of just that field. Each top-level key is now checked in isolation, so only the ones that actually fail to parse are stripped and reported.
- A hostile file path, custom format name or external health-metric id could break a Markdown table, inject raw HTML into a rendered dashboard, or forge extra console table rows, since `--dashboard`, `--health` and their `markdown`/`html` reporters didn't sanitize untrusted strings before interpolating them. Every such value is now escaped for its destination.
- `--dashboard`/`--health` refused the whole report when `--format` excluded every language the dead-code engine analyzes, instead of dropping just that section like a project with none of those files already does; a bad `--dead-code-categories` or `--min-confidence` could also skip validation entirely when combined with such a format. Both are fixed: an unsupported format drops the dead-code section, and its options are always validated first.
- `--complexity --fail-on-empty` on an empty scan skipped writing reports (e.g. `-r json`) instead of writing them and then failing, unlike every other mode's `--fail-on-empty`.
- `--min-confidence` above 100 was accepted by `--dashboard`/`--health` even though standalone `--dead-code` already clamped it with a warning; the clamp now applies everywhere the option is read.
- A health-score regression: markup-format duplication (HTML, CSS, templates, …) was weighted down but still counted in full toward the denominator, so excluding it barely moved the score. It's now a hard exclusion on both sides, and a project whose code is entirely markup skips the duplication dimension instead of scoring it from the size prior alone.
- Windows report paths used backslashes (`src\route.js`) where every other output already normalized to forward slashes.
- `basta` bumped its `oxc_*` parser crates to 0.150 (from 0.147).

---

## 5.2.1

### New Features

- **`--history`: duplication trend over git history** — `jscpd src --history v5.0.0..HEAD` scans every commit in the range in a detached worktree and prints a bar chart, a per-commit table, the overall trend, and how far `--threshold` could be tightened without failing the build. `--history-since`, `--history-every N` and `--history-limit N` narrow the range; the JSON reporter carries the points under `history` and the GitHub Action takes a `history` input. ([#1002](https://github.com/kucherenko/jscpd/issues/1002), [#1050](https://github.com/kucherenko/jscpd/pull/1050), [#1052](https://github.com/kucherenko/jscpd/pull/1052))
- **Exit codes you can gate on, and `--fail-on-empty`** — an unknown `--format`, a missing scan path, or a reporter that can't write now print an error and exit 1 instead of passing with an empty report. `--fail-on-empty` (config `failOnEmpty`, action input `fail-on-empty`) turns "analyzed no files" into a failure, so a mistyped path or an over-broad ignore can't look like a clean run. ([#1047](https://github.com/kucherenko/jscpd/issues/1047), [#1049](https://github.com/kucherenko/jscpd/pull/1049))
- **PyPI: `pip install jscpd`** — eight platform wheels built from the same prebuilt binaries as npm and the GitHub release, so `pip install jscpd`/`uvx jscpd` get the Rust engine with no Python code and no Node.js involved. The repository pre-commit hook now installs from PyPI instead of npm. ([#1037](https://github.com/kucherenko/jscpd/issues/1037), [#1039](https://github.com/kucherenko/jscpd/pull/1039))

### Bug Fixes

- **An open clone could be stretched past the file it started in** — growing a clone accepted a continuation from *any* stored occurrence of the next window, so a third file sharing the same text but continuing differently could extend a fragment beyond its own file (`fixtures/haxe` reported mismatched ends between two files). The match now checks whether the clone's own anchor continues before extending, so N-way copies no longer lose pairs. ([#1033](https://github.com/kucherenko/jscpd/issues/1033), [#1034](https://github.com/kucherenko/jscpd/pull/1034))
- **The XML report could be rejected by every parser** — a byte XML 1.0 can't represent was written verbatim (`xmllint` refused with `PCDATA invalid Char value 27`), `]]>` inside a fragment closed the CDATA section early, and attributes were escaped twice. Such characters are now replaced with U+FFFD, `]]>` is split across two CDATA sections, and paths are escaped once. ([#375](https://github.com/kucherenko/jscpd/issues/375), [#1055](https://github.com/kucherenko/jscpd/pull/1055))
- **`--follow-symlinks` renamed and double-counted linked files** — a symlinked file was reported by its resolved real path (sometimes outside the scan root), so the report and `--ignore` disagreed about its name; a file reachable two ways counted twice, and a symlink beside its target reported as a clone of itself. Files now keep the path they were found at, and each real file is scanned once. ([#1059](https://github.com/kucherenko/jscpd/issues/1059), [#1060](https://github.com/kucherenko/jscpd/pull/1060))

### Other

- **Symlinks are skipped by default in v5** — v4 followed them unless `--noSymlinks` was set; v5 needs `--follow-symlinks` (config `followSymlinks`). True in every 5.x release but undocumented until now, and it silently drops a corpus mounted through a symlink. ([#1059](https://github.com/kucherenko/jscpd/issues/1059))
- **`CITATION.cff` and a Citation section** — GitHub's "Cite this repository" button and a BibTeX entry, version and date kept in step by `sync-version.mjs`. ([#1051](https://github.com/kucherenko/jscpd/pull/1051))
- **Docs: jscpd is language-aware** — detection runs on language tokens with per-format comment/string syntax and the oxc parser for JS/TS, not on raw text. ([#1048](https://github.com/kucherenko/jscpd/pull/1048))
- **Agent skills know about clone kinds, the summary and their noise** — the bundled `jscpd` and `dry-refactoring` skills document `--summary` and the Type-2/Type-3 flags, and warn that normalized passes surface look-alike code, with conservative defaults and a triage step. ([#1056](https://github.com/kucherenko/jscpd/pull/1056), [#1057](https://github.com/kucherenko/jscpd/pull/1057))
- **`console-full` prints the `--history` block** like `console` does; test scaffolding behind the CLI, MCP, reporter and finder suites was deduplicated. ([#1053](https://github.com/kucherenko/jscpd/pull/1053))
- **CI: the npm platform-package gate polls a 5-minute deadline** instead of a fixed sleep, so a slow registry no longer fails a release that would have succeeded. ([#1032](https://github.com/kucherenko/jscpd/pull/1032))

### Dependencies

- Bump `askama` from 0.16.0 to 0.16.1 in `/rust` ([#1045](https://github.com/kucherenko/jscpd/pull/1045))
- Bump `taiki-e/install-action` from 2.87.3 to 2.87.8 in `/.github/workflows` ([#1046](https://github.com/kucherenko/jscpd/pull/1046))

### Thank You ❤️

- [@mnahkies](https://github.com/mnahkies) for correcting the ignore examples in the README — `--ignore-pattern` has no short flag, and a bare `node_modules` doesn't match since globs match against the whole path ([#1038](https://github.com/kucherenko/jscpd/pull/1038))

---

## 5.2.0

### New Features

- **Type-2 clone detection: `--ignore-identifiers`, `--ignore-literals`, `--ignore-annotations`** — three opt-in flags that normalize token classes before hashing, so blocks differing only in names, literal values or annotations are found. Identifiers hash as one class while keywords keep their value, strings/numbers stay distinct, and `@Name(...)` runs are dropped in Java, Kotlin, Scala, Groovy, Python, Dart, Swift, JS and TS (`@interface` kept). Every clone now carries a `kind`: `exact` or `renamed`. A run without the flags is unchanged apart from the additive `"kind": "exact"` field. See [`fixtures/type2-demo`](https://github.com/kucherenko/jscpd/blob/master/fixtures/type2-demo/README.md). ([#998](https://github.com/kucherenko/jscpd/issues/998), [#1019](https://github.com/kucherenko/jscpd/pull/1019))
- **Near-miss clone merging with `--max-gap-lines N`** — a copy with a line inserted, removed or changed in the middle used to show up as two shorter clones; now, clones of one file pair whose fragments follow each other with at most N unmatched lines between them merge into one clone of kind `similar` with a `similarity` value. A merge below `0.5` similarity is refused, duplicated-line stats count only matched lines, and a merge of renamed halves reports as `similar`. See [`fixtures/type3-demo`](https://github.com/kucherenko/jscpd/blob/master/fixtures/type3-demo/README.md). ([#999](https://github.com/kucherenko/jscpd/issues/999), [#1020](https://github.com/kucherenko/jscpd/pull/1020), [#1030](https://github.com/kucherenko/jscpd/pull/1030))
- **Function-level similarity for JavaScript and TypeScript with `--similarity RATIO`** — compares every function/method/arrow function by the bag of 4-grams over its syntax-tree node types (MinHash-indexed), reporting pairs at or above the ratio as `similar` clones spanning whole functions. Names and literals don't count: a renamed copy scores `1.0`, one inserted line about `0.9`, two inserted statements plus renames about `0.75`. Each `similar` clone records its `method` (`gap` or `ast`) since the two scores aren't on the same scale. The MCP `check_duplication` tool accepts the same argument. ([#999](https://github.com/kucherenko/jscpd/issues/999), [#727](https://github.com/kucherenko/jscpd/issues/727), [#1021](https://github.com/kucherenko/jscpd/pull/1021))
- **Clone kinds in every reporter** — console prints `Clone found (javascript, renamed)`/`similar (gap) ~0.91`, `ai` appends `(renamed)`/`[~0.91 gap]`, JSON adds `kind`/`similarity`/`method` plus `renamedClones`/`similarClones` stats, XML/HTML/Xcode show the same, and SARIF/Code Climate add rules `jscpd/renamed-code` and `jscpd/similar-code`. ([#1019](https://github.com/kucherenko/jscpd/pull/1019), [#1021](https://github.com/kucherenko/jscpd/pull/1021), [#1030](https://github.com/kucherenko/jscpd/pull/1030))
- **Tips are skipped when stdout is not a terminal** — a pipe, file, CI log or agent hook no longer gets the tips/sponsor lines. `JSCPD_NO_TIPS` joins `CI` as an environment switch; `--no-tips` stays the explicit one. ([#1008](https://github.com/kucherenko/jscpd/issues/1008), [#1029](https://github.com/kucherenko/jscpd/pull/1029), thanks [@7487](https://github.com/7487))
- **MCP: fully described tool definitions** — the four tools now carry a title, read-only annotations, parameter examples/defaults, and descriptions of when to use each and what it returns; names and schemas are unchanged. ([#1028](https://github.com/kucherenko/jscpd/pull/1028))

### Bug Fixes

- **Config-file `ignorePattern` entries without `*` or `?` silently did nothing** — treated as relative paths and joined onto the config directory, so a plain string matched nothing while the same value via `--ignore-pattern` worked. Entries are now applied verbatim, and an invalid regex warns instead of being dropped silently. See [`fixtures/ignore-demo`](https://github.com/kucherenko/jscpd/blob/master/fixtures/ignore-demo/README.md). ([#997](https://github.com/kucherenko/jscpd/pull/997))
- **JavaScript/TypeScript files with a recoverable parse error could not match clean files** — any parser diagnostic sent the file to the word-split fallback tokenizer, so it never paired with a well-formed file. Tokens now come from the lexer whenever the parser didn't fail outright; clone counts on such codebases change as a result. ([#1023](https://github.com/kucherenko/jscpd/issues/1023), [#1024](https://github.com/kucherenko/jscpd/pull/1024))
- **Markdown inherited the C comment style** — a `/*` (a glob like `docs/**`) or `//` (a URL) in prose opened a comment that swallowed the rest of the file. Markdown now has no comment syntax. ([#1026](https://github.com/kucherenko/jscpd/pull/1026), thanks [@kwesolowski](https://github.com/kwesolowski))
- **Vue template clones were reported with wrong ranges** — wrapper tags and template body were appended to the html token stream out of source order. The stream is now in source order and wrapper tags are excluded from it, so a template clone gets the template's own range. See [`fixtures/sfc-demo`](https://github.com/kucherenko/jscpd/blob/master/fixtures/sfc-demo/README.md). ([#1031](https://github.com/kucherenko/jscpd/pull/1031), thanks [@zero-stroke](https://github.com/zero-stroke))

### Other

- **Runnable demos under `fixtures/`** — every feature and fix above ships a demo directory whose README lists each command and its expected output; the same files feed the pull-request smoke scan.
- **Docs: ignore patterns and inline markers** — `--ignore-pattern`/`ignorePattern` and the `jscpd:ignore-start`/`-end` markers, with license-header recipes and a Rust regex note. ([#993](https://github.com/kucherenko/jscpd/issues/993), [#996](https://github.com/kucherenko/jscpd/pull/996), thanks [@w3lld1](https://github.com/w3lld1))
- **GitHub Action inputs** `ignore-identifiers`, `ignore-literals`, `ignore-annotations`, `max-gap-lines`, `similarity` for the features above.

### Dependencies

- Add `regex` 1 to the `jscpd` crate for `--ignore-pattern` validation ([#997](https://github.com/kucherenko/jscpd/pull/997))
- Bump `taiki-e/install-action` from 2.87.2 to 2.87.3 in `/.github/workflows` ([#995](https://github.com/kucherenko/jscpd/pull/995))

### Thank You ❤️

- [@7487](https://github.com/7487) for skipping the tips on a non-terminal stdout ([#1029](https://github.com/kucherenko/jscpd/pull/1029))
- [@zero-stroke](https://github.com/zero-stroke) for the Vue template clone ranges ([#1031](https://github.com/kucherenko/jscpd/pull/1031))
- [@kwesolowski](https://github.com/kwesolowski) for the Markdown comment-style fix ([#1026](https://github.com/kucherenko/jscpd/pull/1026))
- [@w3lld1](https://github.com/w3lld1) for documenting ignore patterns and inline markers ([#996](https://github.com/kucherenko/jscpd/pull/996))

---

## 5.1.2

### New Features

- **Linux ARM64 musl prebuilt binaries** — npm installs on Alpine and other musl-based ARM64 Linux systems now get a native binary from `jscpd-linux-arm64-musl`, bringing the prebuilt platform count to 8. The GitHub release ships the matching `.tar.gz`. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **`cargo binstall jscpd`** — the crate now carries `cargo-binstall` metadata for every supported target, so `cargo binstall jscpd` downloads a prebuilt binary instead of compiling the `oxc` parser stack from source. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **Docker image `ghcr.io/kucherenko/jscpd`** — a multi-arch (amd64/arm64) distroless image published with every release, tagged `latest`, `5`, `5.1` and the exact version, with SLSA provenance and an SBOM. Run as `docker run --rm -v "$PWD:/src" ghcr.io/kucherenko/jscpd`; see [docs/ci-and-hooks.md](https://github.com/kucherenko/jscpd/blob/master/docs/ci-and-hooks.md). ([#988](https://github.com/kucherenko/jscpd/pull/988))

### Bug Fixes

- **`jscpd --version` and `jscpd --help` now say `jscpd`** — both binaries share source and the command name was hardcoded to `cpd`, so `jscpd --version` printed `cpd 5.1.1`. The name now follows the invoked executable. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **Windows: drive-anchored `--pattern` values are treated as absolute** — the Windows check for patterns like `C:\src\**\*.ts` compared the wrong character and could never match. Now a platform-independent helper with a unit test that runs everywhere. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **pre-commit hook passed v4-only flags** — `.pre-commit-hooks.yaml` still invoked `--gitignore --exitCode '1'`, which v5 rejects. The hook now passes `--exit-code 1`. ([#989](https://github.com/kucherenko/jscpd/pull/989))
- **Unsupported-platform error is actionable** — the npm launchers now name the host (`os/arch (libc)`), list supported platforms, and point to `cargo install jscpd` instead of a bare "Unsupported platform". ([#988](https://github.com/kucherenko/jscpd/pull/988))

### Other

- **Repository split: `master` is v5-only** — the TypeScript v4 engine moved to [`master-v4`](https://github.com/kucherenko/jscpd/tree/master-v4), releasing under the `latest-4` npm dist-tag. `master` keeps the Rust workspace, `fixtures/`, the Action, Dockerfile and flake. `README-v4.md` covers TypeScript in one page; `FORMATS.md` is now generated from the Rust tokenizer (224 formats). ([#989](https://github.com/kucherenko/jscpd/pull/989), [#990](https://github.com/kucherenko/jscpd/pull/990))
- **Floating `v5` tag for the GitHub Action** — `uses: kucherenko/jscpd@v5` follows the latest 5.x release. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **crates.io metadata** — every crate declares `repository`, `documentation`, `keywords`, `categories`; `jscpd` excludes `tests/` from the package and ships an expanded docs.rs README; npm packages carry `funding`. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **Signed release assets** — each archive and `checksums.txt` now has a Sigstore keyless signature, verifiable with `cosign verify-blob`. ([#988](https://github.com/kucherenko/jscpd/pull/988))
- **CI** — Windows joined the pull-request build matrix, a smoke test runs the release binary against `fixtures/` on every push, and a nightly job runs `cargo audit`/`cargo deny`. ([#988](https://github.com/kucherenko/jscpd/pull/988), [#989](https://github.com/kucherenko/jscpd/pull/989))

### Dependencies

- Bump `quick-xml` to 0.42.0 in `/rust` ([#991](https://github.com/kucherenko/jscpd/pull/991))

---

## 5.1.1

### Bug Fixes

- **`jscpd` on npm installed the 5.0.16 engine instead of 5.1.0** — the `jscpd` wrapper's `optionalDependencies` were pinned to the `5.0.16` platform binaries, so `npm i jscpd@5.1.0` resolved a binary one release behind. Everything 5.1.0 fixed was absent for `jscpd` users, including the Windows `--baseline-from-ref` fix; the `cpd` package and the platform packages were unaffected.

  Cause: `scripts/sync-version.mjs` updated the wrapper's version and its platform pins behind one `version !== npmVersion` guard, so once anything set `version` first, the guard read "already up to date" and skipped the pins. The two now update independently, and the script verifies every npm version and platform pin matches the release version before finishing — this is the same defect that produced the 5.0.13 republish, this time covering the `jscpd` wrapper too.

### Other

- **Declared MSRV corrected to 1.96** — the workspace advertised `rust-version = "1.87"` on crates.io, a floor it couldn't actually build on (the `oxc` crates need 1.96.0). CI now derives the toolchain from `rust-version` and builds at exactly that version.

---

## 5.1.0

### New Features

- **Windows on ARM support** — npm installs select a native `aarch64-pc-windows-msvc` binary from `jscpd-windows-arm64-msvc`.
- **Clone baseline (`--baseline`, `--update-baseline`, `--fail-on-new-clones`)** — gate CI on *new* duplication only. A committed baseline file records content-hash fingerprints of accepted clones; clones absent from it are new, and `--fail-on-new-clones[=N]` exits 1 past N (default 0) — independent of `--threshold`, so legacy duplication is tolerated while regressions fail the build. `--update-baseline` rewrites the file and prints added/removed counts. New-clone info flows through the reporters: `[NEW]` markers in console, `isNew`/`newClones`/`newDuplicatedLines` in JSON, level `error` in SARIF, matching gauges in OpenMetrics. ([#944](https://github.com/kucherenko/jscpd/issues/944))
- **Ephemeral baseline from a git ref (`--baseline-from-ref`)** — stateless PR gating without a committed file: checks the base ref out into a temporary worktree, scans it, and compares in memory. Costs a second scan where the committed file needs only one; fails with a clear hint when the ref is missing in a shallow checkout. ([#944](https://github.com/kucherenko/jscpd/issues/944))
- **OpenMetrics reporter (`--reporters openmetrics`)** — writes `jscpd-metrics.txt`, ready for a GitLab CI `artifacts:reports:metrics` artifact. ([#422](https://github.com/kucherenko/jscpd/issues/422))
- **CodeClimate / GitLab Code Quality reporter (`--reporters codeclimate`, alias `gitlab`)** — writes `gl-code-quality-report.json` for `artifacts:reports:codequality`, with a deterministic per-fingerprint id so GitLab can tell new issues from old ones across runs. Severity is `minor`, escalating to `major` past a baseline or `--threshold`. ([#958](https://github.com/kucherenko/jscpd/issues/958))
- **Config discovery in `.config/`** — also checks `.config/jscpd.json` per the [dot-config convention](https://dot-config.github.io/), between the root `.jscpd.json` and `package.json`'s `jscpd` key. A root file still wins. ([#979](https://github.com/kucherenko/jscpd/issues/979))

### Bug Fixes

- **Unknown `--format` values warn instead of silently matching nothing** — a typo like `cs` used to scan 0 files and exit 0. Now prints a stderr warning naming the value and pointing to `--list`. ([#964](https://github.com/kucherenko/jscpd/issues/964))
- **Nix flake builds again** — the flake pinned a mutable manifest hash that broke on a Rust point release. Now pinned to the exact patch version. ([#976](https://github.com/kucherenko/jscpd/issues/976))
- **Windows: `--baseline-from-ref` no longer reports every clone as new** — the format-suffix stripper mistook the drive colon in Windows verbatim paths for a format suffix, truncating source ids and breaking every fingerprint lookup silently. A colon before a separator is now read as structural; fingerprints are also line-ending agnostic (CR stripped before hashing).

### Other

- **Glama MCP listing** — a `glama.json` manifest and a `Dockerfile` for the stdio MCP server, used by [Glama](https://glama.ai/mcp/servers/kucherenko/jscpd) for its server listing.
- **Signed releases** — SLSA provenance on release artifacts; piped downloads in workflows are pinned (OpenSSF Scorecard).

### Dependencies

- Bump Rust toolchain to 1.97.1 and `oxc` crates to 0.147 in `/rust`
- Bump `thiserror` to 2.0.20, `globset` to 0.4.20, `ignore` to 0.4.33, `log` to 0.4.34 in `/rust`

### Thank You ❤️

- [@luchsamapparat](https://github.com/luchsamapparat) for contributing Windows on ARM support ([#963](https://github.com/kucherenko/jscpd/pull/963))
- [@dmromanov](https://github.com/dmromanov) for proposing the OpenMetrics reporter ([#422](https://github.com/kucherenko/jscpd/issues/422))
- [@beanaroo](https://github.com/beanaroo) for proposing the GitLab / CodeClimate Code Quality report format ([#958](https://github.com/kucherenko/jscpd/issues/958))
- [@MRDGH2821](https://github.com/MRDGH2821) for proposing config discovery from the `.config/` subfolder ([#979](https://github.com/kucherenko/jscpd/issues/979))
- [@zbcoding](https://github.com/zbcoding) for reporting the silent unknown-`--format` behavior ([#964](https://github.com/kucherenko/jscpd/issues/964))
- [@eaves-dropper](https://github.com/eaves-dropper) for reporting the Nix build failure ([#976](https://github.com/kucherenko/jscpd/issues/976))

---

## 5.0.16

### New Features

- **MCP server over stdio (`--mcp`)** — `cpd --mcp /path/to/project` serves MCP on stdin/stdout, no port or network policy needed. The project is scanned once at startup and kept in memory, so `check_duplication` snippet checks answer in milliseconds. Tools: `check_duplication`, `get_file_clones`, `get_statistics`, `check_current_directory`; all lists sorted biggest-first, capped by an optional `limit` (default 100). Implements protocol `2025-06-18`, accepting older clients; standard detection options apply to snippet checks too. ([#891](https://github.com/kucherenko/jscpd/issues/891))
- **Codebase summary (`--summary`)** — opt-in hotspot overview: top files/folders by tokens, lines, size, or a token-based complexity estimate, each with its duplication share. `--summary-top <n>` and `--summary-by tokens|lines|size|complexity` control it. Renders in console, compactly in `ai`, and as an additive `summary` JSON key (absent when off). ([#934](https://github.com/kucherenko/jscpd/issues/934))
- **Isolated folder groups (`--skip-isolated`)** — skip duplication between monorepo folders owned by different teams (`--skip-isolated "packages/team-a|packages/team-b,libs/a|libs/b"`); duplication inside one folder or against shared code is still reported. Ports [#628](https://github.com/kucherenko/jscpd/pull/628) to the Rust engine. ([#942](https://github.com/kucherenko/jscpd/pull/942))

### Security

- **Supply-chain hardening (OpenSSF Scorecard)** — every Action pinned to a commit SHA, least-privilege workflow tokens, and a `SECURITY.md` with private disclosure.

### Bug Fixes

- **GitHub "Latest" release badge stays on v5** — Rust v5 releases use `--latest`; v4 and `cpd v*` releases opt out, so a v4 maintenance release can't steal the badge.

### Other

- **npm package page polish** — README links are absolute so they resolve on npmjs.com; description and keywords improved.

### Dependencies

- Bump Rust toolchain to 1.97 and `oxc` crates to 0.144 in `/rust`
- Bump `serde` to 1.0.229, `clap` to 4.6.6, `memchr` to 2.8.3, `xxhash-rust` to 0.8.18 in `/rust`

### Thank You ❤️

- [@hanzhangyu](https://github.com/hanzhangyu) for proposing isolated folder groups and the original `skipIsolated` implementation ([#628](https://github.com/kucherenko/jscpd/pull/628)), ported here to the Rust engine

---

## 5.0.15

### New Features

- **SARIF: size-based severity** — `--sarif-error-tokens <N>`: clones with at least N tokens report at level `error`, smaller ones stay `warning`; past `--threshold`, all results become `error`. ([#908](https://github.com/kucherenko/jscpd/issues/908))
- **SARIF: clone fingerprints** — each result carries a `partialFingerprints` entry (`jscpdCloneHash/v1`), order-insensitive, for cross-run identity in tools like GitHub code scanning. ([#909](https://github.com/kucherenko/jscpd/issues/909))
- **SARIF: related-location messages** — the counterpart location gets a message and an embedded link so GitHub code scanning displays it. ([#911](https://github.com/kucherenko/jscpd/issues/911))
- **SARIF: richer rule metadata** — `jscpd/duplicate-code` now has a display name, description and quality tags for SARIF viewers and Azure DevOps. ([#914](https://github.com/kucherenko/jscpd/pull/914))

### Bug Fixes

- **Scan-root-relative report paths** — fragments store their scan root separately, so paths are relative to the scanned directory again while reporters can still resolve source files. Fixes empty snippets and unresolvable paths on multi-root scans. ([#872](https://github.com/kucherenko/jscpd/issues/872), [#892](https://github.com/kucherenko/jscpd/issues/892))
- **Report version stamping** — SARIF and HTML report versions now match `cpd --version`. ([#915](https://github.com/kucherenko/jscpd/issues/915))
- **Multi-root blame attribution** — git blame data is now keyed by resolved path, so a second scan root no longer inherits the first root's authors.
- **Git root discovery** — walking up from a relative scan path no longer stops short of the repository root.

### Dependencies

- Bump `serde_json` to 1.0.151, `ignore` to 0.4.32, `anyhow` to 1.0.104 in `/rust`

### Thank You ❤️

This release was shaped by community contributions:

- [@chrisc-onaorg](https://github.com/chrisc-onaorg) for SARIF clone fingerprints ([#910](https://github.com/kucherenko/jscpd/pull/910)), related-location messages ([#912](https://github.com/kucherenko/jscpd/pull/912)), richer rule metadata ([#914](https://github.com/kucherenko/jscpd/pull/914)), plus reporting #909, #911, #915
- [@darronz](https://github.com/darronz) for the scan-root-relative paths fix ([#913](https://github.com/kucherenko/jscpd/pull/913))
- [@nvuillam](https://github.com/nvuillam) for proposing size-based SARIF severity ([#908](https://github.com/kucherenko/jscpd/issues/908))

---

## 5.0.14

### New Features

- `--cross-formats` — detect clones across related formats sharing one comparison pool, e.g. `"javascript,typescript"` or the `js-ts` preset. When a group mixes TS with JS, TS files compare with erasable types stripped, so `function f(a: number): void` matches `function f(a)`. Also configurable as `crossFormats` in `.jscpd.json`/`package.json`. ([#810](https://github.com/kucherenko/jscpd/issues/810))

### Bug Fixes

- **Prose-only Markdown files are now analyzed** — the tokenizer only extracted fenced code blocks, so `.md` files without fences produced zero tokens and were silently skipped. Prose is now tokenized too. ([#883](https://github.com/kucherenko/jscpd/issues/883))

### Dependencies

- Bump `regex` to 1.13.1, `globset` to 0.4.19, `ignore` to 0.4.28, `xxhash-rust` to 0.8.16 in `/rust`

---

## 5.0.13

npm-only release: republished `cpd` so its `optionalDependencies` point at the 5.0.12 platform binaries (it still referenced 5.0.11's). No code changes; the version sync script now keeps these in sync automatically.

---

## 5.0.12

### Dependencies

- Bump `askama` to 0.16.0, `log` to 0.4.33, `env_logger` to 0.11.11, `rustc-hash` to 2.1.3 in `/rust`

---

## 5.0.11

### New Features

- **Razor (.razor) support** — new tokenizer parsing HTML content and Razor keyword blocks (thanks [@chrisc-onaorg](https://github.com/chrisc-onaorg) in [#829](https://github.com/kucherenko/jscpd/pull/829))

### Bug Fixes

- Fix `cargo test` on Windows via `CARGO_BIN_EXE_cpd`/`.exe` suffix to locate the test binary
- Fix `cargo fmt` formatting across the workspace

### Refactoring

- Extract methods and optimize intervals in `cpd-core` (bumped to 0.1.6)

### Dependencies

- `cpd-core` to 0.1.6, `cpd-tokenizer` to 0.1.7 across dependent crates

---

## 5.0.10

### Bug Fixes

- Emit scan-root-relative paths in all reporters by default. `jscpd /abs/path` from another CWD used to leave absolute paths in every report, and Windows/macOS canonicalization could leave `\\?\` or `./` prefixes. Paths now normalize against the canonicalized scan root and strip any leading `./`. Fixes [#827](https://github.com/kucherenko/jscpd/issues/827)
- Fix `--skip-local` to match v4 semantics: filters clones where both fragments share a scan root, not just a parent directory

### Refactoring

- DRY duplication in reporters: shared helpers moved into `cpd-reporter/src/shared.rs`, reused by console, console-full, CSV, JSON, HTML, Markdown, silent, XML and SARIF — cutting the monorepo's own reported duplication from 5.0% to 0.56% and fixing a latent `--absolute` bug along the way
- Move blame enrichment from `gitoxide` to `git blame --porcelain`
- Resolve `needless_borrow` clippy warnings in CSV and Markdown reporters

### Documentation

- Add Nix and Homebrew install instructions. [#818](https://github.com/kucherenko/jscpd/issues/818)
- Point project homepage URLs at `https://jscpd.dev`, add curl install instructions, clean up outdated badges
- Remove defunct Universal Analytics tracking pixels from READMEs

---

## 5.0.9

### New Features

- GitHub Action for jscpd (Rust v5) on the Actions Marketplace: `uses: kucherenko/jscpd/.github/workflows/action.yml@v5`

### Bug Fixes

- Resolve platform binary resolution when `cpd` is installed as a nested dependency. Fixes [#816](https://github.com/kucherenko/jscpd/issues/816)

---

## 5.0.8

### Bug Fixes

- Prevent mmap exhaustion when scanning repos with more files than `vm.max_map_count` (default 131,072 on Linux): each worker now opens and drops its mapping within its own closure instead of holding one live per file. Fixes [#813](https://github.com/kucherenko/jscpd/issues/813)
- Fix `--pattern` not matching relative paths when the scan root is absolute. Fixes [#811](https://github.com/kucherenko/jscpd/issues/811)
- Fix trailing-newline off-by-one in the line-count filter

---

## 5.0.7

### Bug Fixes

- Prevent stack overflow on deeply-nested JS/TS files (e.g. Bun's `test/bundler`): OXC's recursive-descent parser allocates one stack frame per nesting level, exceeding the default 8 MiB thread stack. Fixed with a local 64 MiB-stack thread pool
- Default `--max-size` to `1mb`, matching v4, so OXC never sees megabyte-scale generated files
- `--workers N` now takes effect on every `run()` call, not just the first

---

## 5.0.6

### New Features

- v4 config backward compatibility for `.jscpd.json` fields `path`, `pattern`, `ignore`, `ignorePattern`
- `ignore` and `ignorePattern` are now distinct: file-level globs vs. code-level regex (previously conflated)
- `.jscpd.json` `path` field support, resolved against the config file's directory
- `jscpd` npm wrapper package, publishing the same binary under a second name
- `--exit-code` now matches v4: optional integer value, independent of `--threshold`
- Performance: memory-mapped file I/O, SIMD line counting, `flat_map` detection pipeline, no source-string cloning in the JS tokenizer (thanks [@auterium](https://github.com/auterium), [#808](https://github.com/kucherenko/jscpd/pull/808))

### Bug Fixes

- Fixed `--exit-code` to match v4's optional-integer behavior
- Fixed unique temp dir generation in reporter tests under parallel runners

---

## 5.0.4

### New Features

- CLI alignment with v4: `--absolute`, `--ignore-case`, `--formats-exts`, `--formats-names`; fixed `--threshold`, improved `--max-size`
- Detection and statistics aligned with jscpd v4
- Side-by-side blame comparison in console-full
- Clone list display in console

### Bug Fixes

- HTML reporter now outputs `jscpd-report.html` at the `output_dir` root
- Resolved all clippy warnings across the workspace
- Fixed unique temp dir generation in tests

---

## 5.0.3

### New Features

- Rust-based cpd CLI with full feature parity to TypeScript jscpd
- Cross-platform npm binaries (linux-x64-gnu, linux-arm64-gnu, linux-x64-musl, darwin-arm64, darwin-x64, windows-x64-msvc)
- 13 reporters: json, console, xml, csv, html, markdown, sarif, ai, badge, xcode, threshold, silent, console-full
- Time reporter, CLI short-form aliases, ReportContext data structure, crates.io Trusted Publishing via OIDC

---

## 5.0.2

### Bug Fixes

- Fixed Vue SFC tokenization to dispatch each block to its own sub-format
- Fixed entire-file duplicates silently dropped by RabinKarp store flush logic
- Fixed ReDoS hang on Lisp/Elisp files
- Fixed crash on malformed package.json when reading config

---

## 5.0.1

### New Features

- Initial Rust workspace with cpd-core, cpd-tokenizer, cpd-finder, cpd-reporter, jscpd crates
- Cross-format detection for Vue SFC, Svelte, Astro, Markdown
- Shebang detection for extensionless scripts

---

## 5.0.0

### Breaking Changes

- First stable Rust release — replaces the TypeScript CLI with a native binary
- Reporter trait signature changed to use ReportContext instead of Statistics directly
