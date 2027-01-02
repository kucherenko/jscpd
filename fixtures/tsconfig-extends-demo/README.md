# tsconfig extends demo

Two TypeScript projects whose import aliases are split over two configs. `--dead-code` has to join them the way TypeScript does, or files that are in use are reported as unused.

Run the commands from the repository root.

## An extends without .json, and a baseUrl in the project

`shop/tsconfig.json` extends `./tsconfig.base`, which is the file `tsconfig.base.json`. The base has the `paths`, the project has the `baseUrl`, so `@lib/price` is `src/lib/price.ts`. Nothing imports `src/lib/old-price.ts`, it is the only unused file.

```bash
jscpd --dead-code fixtures/tsconfig-extends-demo/shop --no-colors
# Unused files (1)
#  - src/lib/old-price.ts  certain 95%  3 lines
```

## A shared config with ${configDir}

`blog/config/shared.json` sets `"baseUrl": "${configDir}/src"`. `${configDir}` is the folder of the project that extends the config, so `@lib/slug` is `blog/src/lib/slug.ts` and not a file below `blog/config`.

```bash
jscpd --dead-code fixtures/tsconfig-extends-demo/blog --no-colors
# No dead code found.
```
