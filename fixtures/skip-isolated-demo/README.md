# skipIsolated demo

`packages/a` and `packages/b` have the same file. `skipIsolated` says that the two packages belong to different teams, so clones between them are left out.

Run the commands from the repository root.

Without the groups there is one clone:

```bash
jscpd fixtures/skip-isolated-demo/packages
# Found 1 clones.
```

## A config file from another folder

The folders in a file passed with `--config` start at the folder of that file, so the groups count wherever jscpd runs:

```bash
jscpd --config fixtures/skip-isolated-demo/.jscpd.json fixtures/skip-isolated-demo/packages
# Found 0 clones.
```

## A config file in .github/linters

`.github/linters/.jscpd.json` names `packages/a` too, and there is no such folder next to it. Then the folder in the working directory is used:

```bash
cd fixtures/skip-isolated-demo && jscpd --config .github/linters/.jscpd.json packages
# Found 0 clones.
```
