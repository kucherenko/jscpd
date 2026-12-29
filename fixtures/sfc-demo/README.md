# Single-file components

Vue, Svelte and Astro files are split into blocks, and each block is scanned
in its own language: the `<script>` body as JavaScript or TypeScript, the
`<style>` body as CSS, SCSS or Less, the markup as HTML. A clone inside a
block is reported with the block's language after the file name
(`Card.vue:html`). Commands run from the repository root at default
thresholds; the `Found N clones.` line is the console reporter's.

| Directory | What it shows | Default scan |
|-----------|---------------|--------------|
| `template-range/` | a shared `<template>` between two Vue files with different scripts and styles | 1 html clone, template lines only |
| `nested-template/` | markup shared after a `<template v-if>` in one file and a `<template #title>` in the other | 1 html clone |
| `generic-attribute/` | a script shared by two components with a `>` in their `generic` attribute | 1 typescript clone |

## `template-range/` — the clone stops at the template

`TicketCard.vue` and `TicketPreview.vue` render the same `<template>`; one
uses `<script setup>` with scoped styles, the other the options API with
global styles. The only duplicate is the markup, and the report says so: the
html clone starts on the first line inside `<template>` and ends on the last
one, and the script and style bodies are not counted as duplicated lines.

```bash
jscpd fixtures/sfc-demo/template-range
# Clone found (html)
#  - TicketCard.vue:html [2:3 - 15:13] (14 lines, 156 tokens)
#    TicketPreview.vue:html [2:3 - 15:13]
# Found 1 clones.
```

The wrapper tags of a Vue file (`<template>`, `</template>`, `<script ...>`,
`</script>`, `<style ...>`, `</style>`) are never part of the html stream,
with or without a template block. They are identical in every Vue file and
sit at both ends of it, so scanning them would stretch every template clone
to the last `</style>` and add the script and style bodies to the
duplicated-line count. Svelte and Astro have no
template wrapper: their top-level markup is the html stream and is scanned
as a whole.

## `nested-template/`: the scan goes on after an inner `<template>`

`ShipmentPanel.vue` has a `<template v-if>` near the top, `ShipmentDialog.vue`
a `<template #title>`. The list of facts, the stops and the tracking link below
them are the same. The template block of a Vue file ends at the `</template>`
that closes it, so this markup is scanned:

```bash
jscpd fixtures/sfc-demo/nested-template
# Clone found (html)
#  - ShipmentDialog.vue:html [3:52 - 17:5] (15 lines, 143 tokens)
#    ShipmentPanel.vue:html [5:5 - 19:5]
# Found 1 clones.
```

jscpd 5.5.0 and earlier stop at the first `</template>` and report
`Found 0 clones.` here.

## `generic-attribute/`: a `>` in an attribute value

`ItemPicker.vue` starts with
`<script setup generic="T extends Item<string>" lang="ts">`, `ItemMenu.vue` has
the same attributes in the other order. The `>` of `Item<string>` is in a
quoted value and does not end the tag, so both scripts are read as TypeScript:

```bash
jscpd fixtures/sfc-demo/generic-attribute
# Clone found (typescript)
#  - ItemMenu.vue:typescript [5:31 - 20:2] (13 lines, 137 tokens)
#    ItemPicker.vue:typescript [3:35 - 18:2]
# Found 1 clones.
```

jscpd 5.5.0 and earlier end the first tag inside `generic`, read that script as
JavaScript and report `Found 0 clones.` here.
