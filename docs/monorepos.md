# Monorepos and Turborepo

jscpd can run once at the repository root or once per package. The two answer different questions, and in Turborepo each needs its own cache settings.

The behavior below was checked with jscpd 5.4.3 and Turborepo 2.11.14 in an npm workspaces repository. Other package managers were not tested.

## Root run or per-package run

A per-package run only sees the files of one package, so it cannot report a clone between two packages:

```bash
# two packages holding the same function
(cd packages/a && jscpd .)          # Found 0 clones.
jscpd packages                      # Found 1 clones.
```

Run from the root to catch cross-package clones. Run per package when you want a separate threshold or report for each team.

### Allow some packages to duplicate each other

`--skip-isolated` drops clones **between** the folders of one group. It hides exactly the cross-package clones the root run exists to find, so list only packages that are allowed to share code:

```bash
jscpd packages --skip-isolated "packages/a|packages/b"   # Found 0 clones.
```

In a config file the groups are nested arrays: `"skipIsolated": [["packages/a", "packages/b"]]`.

## Turborepo

### Per-package task

Declare the report directory as an output. Without `outputs`, a cache hit replays the console log but does not restore the report files.

`turbo.json`:

```json
{
  "tasks": {
    "dup": { "outputs": ["report/**"] }
  }
}
```

`package.json` of each package:

```json
{ "scripts": { "dup": "jscpd src --reporters console,json --output report" } }
```

| `outputs` | After a cache hit with `report/` deleted |
|---|---|
| not set | `report/jscpd-report.json` is missing |
| `["report/**"]` | `report/jscpd-report.json` is restored |

Editing one package re-runs only that package.

### Share one config between packages

Turborepo runs a package task in the package folder, and jscpd reads `.jscpd.json` from the current folder only. A per-package run does not see the config at the repository root and silently uses the defaults. Pass the root config to each package and add it to the task inputs.

`package.json` of each package:

```json
{ "scripts": { "dup": "jscpd src --config ../../.jscpd.json --reporters console,json --output report" } }
```

`turbo.json`:

```json
{
  "tasks": {
    "dup": {
      "inputs": ["$TURBO_DEFAULT$", "$TURBO_ROOT$/.jscpd.json"],
      "outputs": ["report/**"]
    }
  }
}
```

Without `$TURBO_ROOT$/.jscpd.json` in `inputs`, a change to the root config is a cache hit and the old result is replayed.

### SARIF from a package run

GitHub code scanning reads the file paths of a SARIF report from the repository root. A per-package run starts them at the package folder, `src/a.ts`, and the alerts point at files that are not there. Add `--git-root`, or `"gitRoot": true` to the shared config, so the paths start at the repository root.

`package.json` of each package:

```json
{ "scripts": { "dup": "jscpd src --git-root --reporters console,sarif --output report" } }
```

| Run in `packages/app` | Path in `report/jscpd-report.sarif` |
|---|---|
| `jscpd src` | `src/a.ts` |
| `jscpd src --git-root` | `packages/app/src/a.ts` |

### Root task for cross-package clones

Define the task on the root package with the `//#` prefix and add a script to the root `package.json`. This run starts at the root, so it reads the root `.jscpd.json` as is.

Root `package.json`:

```json
{ "scripts": { "dup:all": "jscpd packages --reporters console,json --output jscpd-report" } }
```

`turbo.json`:

```json
{
  "tasks": {
    "//#dup:all": { "outputs": ["jscpd-report/**"] }
  }
}
```

With no `inputs`, editing a file in any package re-runs the task.

If you narrow `inputs`, include the jscpd config file. Otherwise changing the thresholds is a cache hit and the old result is replayed:

```json
{
  "tasks": {
    "//#dup:all": {
      "inputs": ["packages/**/src/**", ".jscpd.json"],
      "outputs": ["jscpd-report/**"]
    }
  }
}
```

| `inputs` | Change `.jscpd.json` |
|---|---|
| `["packages/**/src/**"]` | cache hit (stale) |
| `["packages/**/src/**", ".jscpd.json"]` | cache miss, re-runs |

Keep the report folders in `.gitignore`. They are build outputs that Turborepo restores from its cache, so they don't belong in git, and a scan of `.` skips them, because jscpd leaves out ignored files.
