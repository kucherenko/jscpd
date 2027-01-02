# Monorepos

jscpd can run once at the repository root or once per package. The two answer different questions, and task runners like Turborepo, Nx and moon each need their own cache settings.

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

In a config file the groups are nested arrays: `"skipIsolated": [["packages/a", "packages/b"]]`. A relative folder is resolved against the folder of a file passed with `--config`, or against the working directory when it is not there. In a config file that jscpd finds itself, also one in `.config/`, it is resolved against the working directory.

## Large monorepos and memory limits

Without `--workers`, jscpd starts one thread for every CPU it may use. On Linux that count already takes the container's CPU limit into account (`cpu.max` on cgroup v2, `cpu.cfs_quota_us` / `cpu.cfs_period_us` on cgroup v1) and the CPUs the process is pinned to, so a pod limited to 2 CPUs on a 16-core node gets 2 threads. A limit of 1.5 CPUs gives 1 thread. `RAYON_NUM_THREADS=N` sets the count too, and `--workers N` wins over both; `--workers 0` is the same as leaving it out.

- **Containers without a CPU limit:** a pod with a memory limit but no CPU limit sees every core of the node and starts a thread for each. Every thread gets a 64 MiB stack for deeply nested JS and TS files, though only the part a thread uses counts against the limit. Set `--workers 1` or `--workers 2` in such pods.
- **Large trees in several languages:** threads are the smaller part of the memory. The tokens of every scanned file stay in memory while clones are matched, so peak memory grows with the size of the tree. When one run gets close to the runner's memory, scan one language or one package at a time, and leave out generated and minified files:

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

The behavior below was checked with jscpd 5.4.3 and Turborepo 2.11.14 in an npm workspaces repository. Other package managers were not tested.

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

GitHub code scanning reads the file paths of a SARIF report from the repository root, and GitLab those of a `codeclimate` report. A per-package run starts them at the package folder, `src/a.ts`, and the alerts point at files that are not there. Add `--git-root`, or `"gitRoot": true` to the shared config, so the paths start at the repository root.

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

## Nx

The behavior below was checked with jscpd 5.4.4 and Nx 24.2.1 in an npm workspaces repository. Other package managers were not tested.

### Per-project target

Caching is opt-in in Nx: without `"cache": true`, Nx runs jscpd every time. Declare `"outputs"` as well; without it, a cache hit replays the console log but does not restore the report files.

`nx:run-commands` runs at the workspace root by default. Using `{projectRoot}` in `command` keeps it there, so jscpd reads the root `.jscpd.json` as is and SARIF or CodeClimate paths already start at the repository root (`packages/a/src/billing.ts`, with no `--git-root` needed). Include `"{workspaceRoot}/.jscpd.json"` in `inputs` so config changes invalidate the cache.

`nx.json`:

```json
{
  "targetDefaults": {
    "dup": {
      "executor": "nx:run-commands",
      "cache": true,
      "inputs": ["default", "{workspaceRoot}/.jscpd.json"],
      "outputs": ["{projectRoot}/report"],
      "options": {
        "command": "jscpd {projectRoot}/src --reporters console,json --output {projectRoot}/report"
      }
    }
  }
}
```

`targetDefaults` only sets defaults for projects that declare the target, so opt each package in via its `project.json`:

`packages/a/project.json`:

```json
{
  "name": "@repo/a",
  "targets": {
    "dup": {}
  }
}
```

| `outputs` | After a cache hit with `packages/a/report/` deleted |
|---|---|
| not set | `packages/a/report/jscpd-report.json` is missing |
| `["{projectRoot}/report"]` | `packages/a/report/jscpd-report.json` is restored |

| `inputs` | Change `.jscpd.json` |
|---|---|
| `["default"]` | cache hit (stale) |
| `["default", "{workspaceRoot}/.jscpd.json"]` | cache miss, re-runs |

### Package scripts or `cwd: "{projectRoot}"`

If you define `"dup"` in each package's `package.json` `"scripts"`, or set `"cwd": "{projectRoot}"` on `nx:run-commands`, jscpd runs inside the package folder. It reads `.jscpd.json` from the current folder only, so it ignores the root config unless you pass `--config`. Add `--git-root` (or `"gitRoot": true` in `.jscpd.json`) so SARIF and CodeClimate paths start at the repository root instead of `src/...`.

`packages/a/package.json`:

```json
{
  "scripts": {
    "dup": "jscpd src --config ../../.jscpd.json --git-root --reporters console,sarif --output report"
  }
}
```

Do not write `--config {workspaceRoot}/.jscpd.json` inside `nx:run-commands` `options.command`: Nx only accepts `{workspaceRoot}` at the start of an option value. Keep `"{workspaceRoot}/.jscpd.json"` in `targetDefaults.dup.inputs` so edits to the shared config still bust the cache.

### Task dependencies (`dependsOn`)

jscpd scans source files directly, so `dup` does not need `"dependsOn": ["^build"]` (setting it forces upstream builds before scanning). Add `"dependsOn"` only when a project generates code that should exist before the scan:

`packages/a/project.json`:

```json
{
  "name": "@repo/a",
  "targets": {
    "dup": {
      "dependsOn": ["codegen"]
    }
  }
}
```

### Root target for cross-package clones

Define a root `project.json` to scan across packages. Unlike Turborepo, leaving `inputs` unset on a root `project.json` target does not track files owned by child projects (`packages/*`), so editing a package file replays a stale cache hit. List both the scanned package paths and `"{workspaceRoot}/.jscpd.json"` in `inputs`.

Root `project.json`:

```json
{
  "name": "workspace",
  "targets": {
    "dup:all": {
      "executor": "nx:run-commands",
      "cache": true,
      "inputs": ["{workspaceRoot}/packages/**/*", "{workspaceRoot}/.jscpd.json"],
      "outputs": ["{workspaceRoot}/jscpd-report"],
      "options": {
        "command": "jscpd packages --reporters console,json --output jscpd-report"
      }
    }
  }
}
```

| `inputs` | Edit `packages/a/src/...` | Change `.jscpd.json` |
|---|---|---|
| not set | cache hit (stale) | cache miss, re-runs |
| `["{workspaceRoot}/packages/**/*"]` | cache miss, re-runs | cache hit (stale) |
| `["{workspaceRoot}/packages/**/*", "{workspaceRoot}/.jscpd.json"]` | cache miss, re-runs | cache miss, re-runs |

Keep the report folders (`report/`, `jscpd-report/`) in `.gitignore` so Nx cache outputs stay out of git and a scan of `.` skips them.

### `nx affected` and `--baseline-from-ref`

Combining `nx affected` with `--baseline-from-ref origin/main --fail-on-new-clones` gates pull requests on new duplication without failing on clones that were already on `origin/main`:

- A per-project `dup-pr` target (`nx affected -t dup-pr --base=origin/main`) runs only on changed packages and catches new clones within each changed package. It still scans one package at a time, so copying a function from an unchanged package into a changed one reports `0` new clones.
- A root `dup:pr` target (`nx run workspace:dup:pr`, or `nx affected -t dup:pr --base=origin/main`) scans `packages` across the workspace, tolerating clones already on `origin/main` while catching new cross-package clones.

Do not cache a `--baseline-from-ref` target with file `inputs` alone: if `origin/main` moves (for example after a clone is removed on `main`) while the working tree stays the same, Nx replays a stale passing cache hit. Either disable caching (`"cache": false`) or add a `runtime` input for the base ref's commit SHA:

Root `project.json`:

```json
{
  "name": "workspace",
  "targets": {
    "dup:pr": {
      "executor": "nx:run-commands",
      "cache": true,
      "inputs": [
        "{workspaceRoot}/packages/**/*",
        "{workspaceRoot}/.jscpd.json",
        { "runtime": "git rev-parse origin/main" }
      ],
      "outputs": ["{workspaceRoot}/jscpd-report"],
      "options": {
        "command": "jscpd packages --baseline-from-ref origin/main --fail-on-new-clones --reporters console,json --output jscpd-report"
      }
    }
  }
}
```

| `inputs` on a cached `--baseline-from-ref` target | After `origin/main` moves (working tree unchanged) |
|---|---|
| file `inputs` only | cache hit (stale) |
| file `inputs` + `{ "runtime": "git rev-parse origin/main" }` | cache miss, re-runs |

In CI, fetch the base ref first (`fetch-depth: 0` on `actions/checkout`, or `git fetch origin main:refs/remotes/origin/main`), because both `nx affected` and `--baseline-from-ref` need it locally.

## moon

These examples use moon 2.6.10 and jscpd 5.5.0 on `PATH` in a Git repository with two packages. Put `.jscpd.json` at the root (`{}` uses the defaults) and add `.moon/cache/`, `report/` and `jscpd-report/` to `.gitignore`.

The recipe was not tested with moon 3. The moon docs are at [titon.dev/moon](https://titon.dev/moon).

Register the root and both packages in `.moon/workspace.yml`. Replace `main` with your default branch.

```yaml
projects:
  root: '.'
  a: 'packages/a'
  b: 'packages/b'
vcs:
  defaultBranch: main
```

### Root and per-project tasks

To find clones between packages, add `dupAll` to the root `moon.yml`. Its inputs cover everything it scans under `packages`. Without explicit inputs, adding a copy of a file in `packages/a/src` left the root task with a cached report that missed the new clone.

```yaml
tasks:
  dupAll:
    command: 'jscpd packages --reporters console,json --output jscpd-report'
    inputs: ['packages/**/*', '.jscpd.json', '.gitignore']
    outputs: ['jscpd-report/jscpd-report.json']
```

For separate reports, put this task in both `packages/a/moon.yml` and `packages/b/moon.yml`. Each command runs inside its package, so `--config` reaches the shared config with `../../.jscpd.json`. In a moon input, the leading `/` means the workspace root.

```yaml
tasks:
  dup:
    command: 'jscpd src --config ../../.jscpd.json --reporters console,json --output report'
    inputs: ['src/**/*', '/.jscpd.json', '/.gitignore']
    outputs: ['report/jscpd-report.json']
```

Here the two `src` directories contain the same function, long enough to pass the detection thresholds.

```bash
moon run root:dupAll  # 1 clone
moon run :dup         # 0 clones in each package
```

| Change after the first run | `root:dupAll` | `a:dup` | `b:dup` |
|---|---|---|---|
| Edit a tracked file under `packages/a/src/` | re-runs | re-runs | cache hit |
| Edit the root `.jscpd.json` or `.gitignore` | re-runs | re-runs | re-runs |
| Delete the JSON reports, keep the folders | restored | restored | restored |

List the JSON file itself in `outputs`. With only the folder listed, moon restored a deleted folder but skipped the restore when the folder still existed. If `.jscpd.json` sets `"reportName": "custom"`, use `jscpd-report/custom.json` for `dupAll` and `report/custom.json` for `dup`.

Include other ignore files or shared settings that affect the scan in `inputs` too. With `--no-gitignore` or `"noGitignore": true`, jscpd can scan files that moon skips when hashing globs. For an ignored `packages/a/src/generated.ts`, add that exact path to the root task's inputs and `src/generated.ts` to the inputs in `packages/a/moon.yml`, or run with `--force`. Include `**/report/**` in the config's `ignore` list so the root task skips the package reports.

### Affected projects and new clones

Fetch the base branch first (here `origin/main`). When a commit copied a function from `b` into `a`, `moon run :dup --affected --base origin/main --head HEAD` ran only `a:dup`. It missed the copy because it never scanned `b`.

To catch new cross-package clones, pass the baseline flags to the root task after `--`. Use `--force` to bypass the cache. If `origin/main` moves while the input files stay the same, moon can replay a passing result from the old base.

```bash
moon run root:dupAll --force -- --baseline-from-ref origin/main --fail-on-new-clones
```
