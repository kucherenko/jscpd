//! Components of Vue, Svelte and Astro: markup around scripts and styles.
//!
//! `tags` finds the blocks, `lang` their languages.

mod display;
mod lang;
mod tags;
#[cfg(test)]
mod testing;

pub use display::{Block, extract_blocks, tokenize_sfc};
use lang::detect_block_format;
use tags::find_tag_bounds;

use super::markup_maps;
use crate::tokenizer::{TokenMap, TokenizeOptions};

/// The detection tokens of a component, one map for each of its languages.
pub fn tokenize_sfc_maps(
    source: &str,
    file_format: &str,
    options: &TokenizeOptions,
) -> Vec<TokenMap> {
    let found = find_sfc_blocks(source, file_format);
    // A Vue file is top-level blocks only: all markup lives inside
    // `<template>`, so what remains outside the blocks is just the wrapper
    // tags: `<template>`, `</template>`, `<script ...>`, `</script>`,
    // `<style ...>`, `</style>`. Those tags are identical in every Vue file
    // and sit at both ends of it; fed into the html stream they would stretch
    // every template clone to the last `</style>` and count the script and
    // style bodies as duplicated html lines. That holds with or without a
    // template block (a script-only component has nothing but wrapper tags
    // outside its blocks). Svelte and Astro have no template wrapper: their
    // top-level markup is the skeleton and is kept.
    let keeps_markup = file_format != "vue" || found.is_empty();
    let blocks: Vec<_> = found
        .iter()
        .filter(|b| b.inner_start < b.inner_end)
        .map(|b| (b.block_format.as_str(), b.inner_start..b.inner_end))
        .collect();
    markup_maps(source, &blocks, keeps_markup, options)
}

/// The code blocks of a Vue, Svelte or Astro file that functions live in —
/// `<script>` blocks and Astro frontmatter — with their format and the byte
/// range of their content in `source`.
pub fn script_blocks(source: &str, file_format: &str) -> Vec<(String, std::ops::Range<usize>)> {
    embedded_blocks(source, file_format)
        .into_iter()
        .filter(|(format, _)| !matches!(format.as_str(), "html" | "pug" | "css" | "scss" | "less"))
        .collect()
}

/// Every block of a Vue, Svelte or Astro file that [`tokenize_sfc_maps`]
/// tokenizes in a language of its own, with its format and the byte range of
/// its content in `source`: templates, scripts, styles and Astro's
/// frontmatter. Empty blocks are left out.
pub fn embedded_blocks(source: &str, file_format: &str) -> Vec<(String, std::ops::Range<usize>)> {
    find_sfc_blocks(source, file_format)
        .into_iter()
        .filter(|b| b.inner_start < b.inner_end)
        .map(|b| (b.block_format, b.inner_start..b.inner_end))
        .collect()
}

struct SfcBlock {
    block_format: String,
    block_start: usize,
    inner_start: usize,
    inner_end: usize,
    block_end: usize,
}

fn find_sfc_blocks(source: &str, file_format: &str) -> Vec<SfcBlock> {
    let source_lower = source.to_ascii_lowercase();
    let mut blocks = Vec::new();

    if file_format == "astro"
        && let Some(fm) = astro_frontmatter_block(source)
    {
        blocks.push(fm);
    }

    for tag in sfc_tag_names(file_format) {
        let mut search_from = 0usize;
        while let Some(block) = find_sfc_tag_block(source, &source_lower, tag, search_from) {
            search_from = block.block_end;
            blocks.push(block);
        }
    }

    blocks.sort_by_key(|b| b.block_start);
    let mut deduped = Vec::new();
    for block in blocks {
        let nested = deduped.iter().any(|existing: &SfcBlock| {
            block.block_start >= existing.block_start && block.block_start < existing.block_end
        });
        if !nested {
            deduped.push(block);
        }
    }
    deduped
}

fn sfc_tag_names(file_format: &str) -> &[&'static str] {
    match file_format {
        "svelte" | "astro" => &["script", "style"],
        _ => &["template", "script", "style"],
    }
}

fn find_sfc_tag_block(
    source: &str,
    source_lower: &str,
    tag: &str,
    from: usize,
) -> Option<SfcBlock> {
    let (open_start, tag_end, close_start) = find_tag_bounds(source, source_lower, tag, from)?;
    let close_needle = format!("</{}>", tag);

    let attrs = &source[open_start + 1 + tag.len()..tag_end];
    let inner_start = tag_end;
    let inner_end = close_start;
    let block_end = source_lower[close_start..]
        .find('>')
        .map(|i| close_start + i + 1)
        .unwrap_or(close_start + close_needle.len());
    let block_end = block_end.min(source.len());

    let block_format = detect_block_format(attrs, tag, true);

    Some(SfcBlock {
        block_format,
        block_start: open_start,
        inner_start,
        inner_end: inner_end.max(inner_start),
        block_end,
    })
}

fn astro_frontmatter_block(source: &str) -> Option<SfcBlock> {
    if !(source.starts_with("---\n") || source.starts_with("---\r\n")) {
        return None;
    }
    let lines = crate::line_index::line_spans(source);
    let close_idx = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, span)| source[span.start..span.end].trim_end() == "---")
        .map(|(idx, _)| idx)?;
    let inner_start = lines.get(1)?.start;
    let inner_end = source[..lines[close_idx].start]
        .strip_suffix('\n')
        .map(|prefix: &str| prefix.len())
        .unwrap_or(lines[close_idx].start);
    let block_end = lines[close_idx].next_start.min(source.len());
    Some(SfcBlock {
        block_format: "typescript".to_string(),
        block_start: 0,
        inner_start,
        inner_end: inner_end.max(inner_start),
        block_end,
    })
}

#[cfg(test)]
mod tests {
    use super::testing::{VUE_FILE, VUE_TS_FILE};
    use super::*;
    use crate::tokenizer::Mode;

    #[test]
    fn vue_sfc_maps_produces_multiple_formats() {
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_sfc_maps(VUE_FILE, "vue", &options);
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(formats.contains(&"javascript"), "must have javascript map");
        assert!(formats.contains(&"css"), "must have css map");
        assert!(formats.contains(&"html"), "must have html map");
    }

    #[test]
    fn vue_html_map_tokens_remain_in_source_order() {
        let maps = tokenize_sfc_maps(VUE_FILE, "vue", &TokenizeOptions::new(Mode::Mild));
        let html = maps.iter().find(|map| map.format == "html").unwrap();

        assert!(
            html.tokens
                .windows(2)
                .all(|pair| pair[0].range[0] <= pair[1].range[0]),
            "HTML tokens must remain in source order"
        );
    }

    #[test]
    fn vue_html_map_holds_only_the_template_body() {
        let maps = tokenize_sfc_maps(VUE_FILE, "vue", &TokenizeOptions::new(Mode::Mild));
        let html = maps.iter().find(|map| map.format == "html").unwrap();
        let template_start = VUE_FILE.find("<template>").unwrap() + "<template>".len();
        let template_end = VUE_FILE.find("</template>").unwrap();
        assert!(
            html.tokens
                .iter()
                .all(|t| t.range[0] >= template_start && t.range[1] <= template_end),
            "wrapper tags must not enter the html stream: {:?}",
            html.tokens.iter().map(|t| t.range).collect::<Vec<_>>()
        );
        assert_eq!(html.tokens.first().unwrap().start.line, 2);
        assert_eq!(html.tokens.last().unwrap().end.line, 2);
    }

    #[test]
    fn vue_without_template_has_no_html_map() {
        let source = "<script>\nexport default { render: (h) => h('div', 'x') }\n</script>\n<style>\n.x { margin: 0; }\n</style>\n";
        let maps = tokenize_sfc_maps(source, "vue", &TokenizeOptions::new(Mode::Mild));
        assert!(
            maps.iter().all(|map| map.format != "html"),
            "wrapper tags alone must not form an html map: {:?}",
            maps.iter().map(|m| m.format.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn svelte_keeps_top_level_markup() {
        let source = "<script>\nlet n = 1;\n</script>\n<h1>Count {n}</h1>\n<button on:click={() => n++}>add</button>\n";
        let maps = tokenize_sfc_maps(source, "svelte", &TokenizeOptions::new(Mode::Mild));
        let html = maps.iter().find(|map| map.format == "html").unwrap();
        assert!(
            html.tokens.iter().any(|t| t.start.line == 4),
            "top-level markup is the html map"
        );
    }

    #[test]
    fn vue_ts_maps_produces_typescript() {
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_sfc_maps(VUE_TS_FILE, "vue", &options);
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(formats.contains(&"typescript"), "must have typescript map");
        assert!(formats.contains(&"scss"), "must have scss map");
    }

    #[test]
    fn empty_sfc_returns_empty() {
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_sfc_maps("", "vue", &options);
        assert!(maps.is_empty());
    }

    #[test]
    fn svelte_sfc_maps_produces_multiple_formats() {
        let source = r#"<script>
  let count = 0;
</script>

<style>
  .count { color: blue; }
</style>
"#;
        let options = TokenizeOptions::new(Mode::Mild);
        let maps = tokenize_sfc_maps(source, "svelte", &options);
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(
            formats.contains(&"javascript"),
            "svelte must have javascript map"
        );
        assert!(formats.contains(&"css"), "svelte must have css map");
        assert!(
            formats.contains(&"html"),
            "svelte must have html markup map"
        );
    }

    #[test]
    fn svelte_script_containing_style_text_no_panic() {
        let source = r#"<script>
  const x = "<style>.red{color:red}</style>";
</script>

<style>
  .blue { color: blue; }
</style>
"#;
        let result = std::panic::catch_unwind(|| {
            let options = TokenizeOptions::new(Mode::Mild);
            tokenize_sfc_maps(source, "svelte", &options)
        });
        assert!(
            result.is_ok(),
            "must not panic when <style> text appears inside <script>"
        );
        let maps = result.unwrap();
        let formats: Vec<&str> = maps.iter().map(|m| m.format.as_str()).collect();
        assert!(
            formats.contains(&"javascript"),
            "must have javascript block"
        );
        assert!(formats.contains(&"css"), "must have real css block");
        assert!(formats.contains(&"html"), "must have html markup");
    }

    #[test]
    fn astro_frontmatter_closes_at_a_fence_from_the_first_column() {
        // A `---` inside a template string is no fence: Astro and basta close
        // the frontmatter only at a line that starts with it.
        let source = "---\nconst help = `\n  ---\n`;\nfunction summarize(total: number) {\n  return total + 1;\n}\n---\n<p>{help}</p>\n";
        let maps = tokenize_sfc_maps(source, "astro", &TokenizeOptions::new(Mode::Mild));
        let script = maps
            .iter()
            .find(|m| m.format == "typescript")
            .expect("the frontmatter");
        let texts: Vec<&str> = script
            .tokens
            .iter()
            .map(|t| &source[t.range[0]..t.range[1]])
            .collect();
        assert!(texts.contains(&"summarize"), "{texts:?}");
    }
}
