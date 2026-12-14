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

## Large monorepos and memory limits

Without `--workers`, jscpd uses `RAYON_NUM_THREADS` (or legacy `RAYON_RS_NUM_CPUS`) if set to a positive integer, else the host's available CPU cores, capped on Linux by the container's cgroup CPU quota (`cpu.max` on cgroup v2, `cpu.cfs_quota_us` / `cpu.cfs_period_us` on cgroup v1), with fractional quotas rounded up (`ceil`) and a minimum of `1` (for example, a 1.5-CPU quota permits `2` workers). Passing a positive `--workers N` explicitly overrides all of these, while `--workers 0` uses the automatic default. Note that a Linux cgroup namespace hides ancestor quotas above the container's visible mount root.

- **Containers without a CPU limit:** The scan pool requests a 64 MiB stack per worker to accommodate deeply nested JS/TS files. Actual memory consumption depends on stack usage and scan data. In memory-limited pods without a CPU quota, consider setting `--workers 1` or `--workers 2`.
- **Peak memory across large polyglot trees:** Threads are only part of memory usage because tokenized streams for all scanned files stay in memory together during matching. When a single full-tree run approaches a runner's RAM limit, run formats separately or scan packages individually, and exclude generated or oversized files:

```bash
# Scan one language group at a time to reduce peak memory
jscpd . --format python --workers 2
jscpd . --format typescript,tsx --workers 2

# Or scan individual directories when cross-package clones are not needed
jscpd packages/app --workers 2

# Skip build outputs and oversized files
jscpd . --ignore "**/dist/**,**/build/**,**/*.min.js" --max-size 500kb
```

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
