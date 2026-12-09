# Monorepos and Turborepo

jscpd can run once at the repository root or once per package. The two answer different questions, and in Turborepo each needs its own cache settings.

The behavior below was checked with jscpd 5.4.3 and Turborepo 2.11.14 in an npm workspaces repository; other package managers were not tested.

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

Declare the report directory as an output. Without `outputs`, a cache hit replays the console log but does not restore the report files:

```json
{
  "tasks": {
    "dup": { "outputs": ["report/**"] }
  }
}
```

```json
{ "scripts": { "dup": "jscpd src --reporters console,json --output report" } }
```

| `outputs` | After a cache hit with `report/` deleted |
|---|---|
| not set | `report/jscpd-report.json` is missing |
| `["report/**"]` | `report/jscpd-report.json` is restored |

Editing one package re-runs only that package.

### Root task for cross-package clones

Define the task on the root package with the `//#` prefix and add a script to the root `package.json`:

```json
{ "scripts": { "dup:all": "jscpd packages --reporters console,json --output jscpd-report" } }
```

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

Keep the report directory in `.gitignore`: jscpd skips ignored files, so it does not scan its own output.
