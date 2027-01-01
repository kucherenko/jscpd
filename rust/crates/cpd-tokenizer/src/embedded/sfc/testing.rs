//! What the tests of components share.

use super::{embedded_blocks, extract_blocks};

pub(super) const VUE_FILE: &str = r#"<template>
  <div>Hello</div>
</template>

<script>
export default { name: 'Foo' }
</script>

<style>
.foo { color: red; }
</style>
"#;

pub(super) const VUE_TS_FILE: &str = r#"<template>
  <div>Hello</div>
</template>

<script lang="ts">
const x: number = 5;
</script>

<style lang="scss">
.foo { color: red; }
</style>
"#;

/// The body of the template block of a Vue file, which both the detection
/// and the display path must give.
pub(super) fn vue_template_body(source: &str) -> &str {
    let (_, range) = embedded_blocks(source, "vue").swap_remove(0);
    let shown = extract_blocks(source, "vue").swap_remove(0);
    assert_eq!(shown.content, source[range.clone()]);
    &source[range]
}
