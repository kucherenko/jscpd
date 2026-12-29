use std::collections::BTreeMap;

use cpd_core::models::{DetectionToken, Token};

use crate::embedded::{blank_ranges_preserve_newlines, html_only_maps, tokenize_blocks_shifted};
use crate::line_index::LineIndex;
use crate::markdown::{offset_detection_tokens, tokens_to_detection};
use crate::tokenizer::{Mode, NameRules, TokenMap, TokenizeOptions, tokenize_block_to_detection};

#[derive(Debug, Clone)]
pub struct Block {
    pub block_format: String,
    pub content: String,
    pub start_offset: usize,
    pub start_line: u32,
}

struct SfcBlock {
    block_format: String,
    block_start: usize,
    inner_start: usize,
    inner_end: usize,
    block_end: usize,
}

pub fn tokenize_sfc_maps(
    source: &str,
    file_format: &str,
    options: &TokenizeOptions,
) -> Vec<TokenMap> {
    if source.is_empty() {
        return Vec::new();
    }

    let blocks = find_sfc_blocks(source, file_format);
    if blocks.is_empty() {
        return html_only_maps(source, options);
    }

    let blank_ranges: Vec<[usize; 2]> = blocks
        .iter()
        .filter_map(|b| {
            if b.inner_start < b.inner_end {
                Some([b.inner_start, b.inner_end])
            } else {
                None
            }
        })
        .collect();

    let sanitized = blank_ranges_preserve_newlines(source, &blank_ranges);
    let line_index = LineIndex::new(source.as_bytes());

    let mut grouped: BTreeMap<String, Vec<DetectionToken>> = BTreeMap::new();

    // A Vue file is top-level blocks only: all markup lives inside
    // `<template>`, so what remains outside the blocks is just the wrapper
    // tags — `<template>`, `</template>`, `<script ...>`, `</script>`,
    // `<style ...>`, `</style>`. Those tags are identical in every Vue file
    // and sit at both ends of it; fed into the html stream they would stretch
    // every template clone to the last `</style>` and count the script and
    // style bodies as duplicated html lines. That holds with or without a
    // template block (a script-only component has nothing but wrapper tags
    // outside its blocks). Svelte and Astro have no template wrapper: their
    // top-level markup is the skeleton and is kept.
    let wrapper_tags_only = file_format == "vue";

    let markup_tokens = crate::generic::tokenize_generic(&sanitized, "html");
    let mut markup_detection = tokens_to_detection(markup_tokens, options, NameRules::default());
    markup_detection.retain(|t| t.range[0] < t.range[1]);
    if !markup_detection.is_empty() && !wrapper_tags_only {
        grouped
            .entry("html".to_string())
            .or_default()
            .extend(markup_detection);
    }

    for block in &blocks {
        if block.inner_start >= block.inner_end {
            continue;
        }
        let inner = &source[block.inner_start..block.inner_end];
        let inner_start_loc = line_index.location(block.inner_start);

        let mut inner_tokens =
            tokenize_block_to_detection(&block.block_format, inner, block.inner_start, options);
        offset_detection_tokens(&mut inner_tokens, block.inner_start, &inner_start_loc);

        grouped
            .entry(block.block_format.clone())
            .or_default()
            .extend(inner_tokens);
    }

    // Skeleton and block-inner tokens are collected separately — restore
    // source order so clone endpoints follow the file.
    if let Some(tokens) = grouped.get_mut("html") {
        tokens.sort_by_key(|token| token.range[0]);
    }

    grouped
        .into_iter()
        .filter(|(_, tokens)| !tokens.is_empty())
        .map(|(format, tokens)| TokenMap { format, tokens })
        .collect()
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

fn sfc_tag_names(file_format: &str) -> &[&'static str] {
    match file_format {
        "svelte" | "astro" => &["script", "style"],
        _ => &["template", "script", "style"],
    }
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

fn find_tag_bounds(
    source: &str,
    source_lower: &str,
    tag: &str,
    from: usize,
) -> Option<(usize, usize, usize)> {
    let open_needle = format!("<{}", tag);
    let close_needle = format!("</{}>", tag);

    let open_start = source_lower[from..].find(&open_needle)? + from;
    let after_tag_name = open_start + 1 + tag.len();
    if source_lower
        .as_bytes()
        .get(after_tag_name)
        .is_some_and(|b| b.is_ascii_alphabetic())
    {
        return None;
    }
    // A `>` in a value does not end the tag, as in `generic="T extends Foo<Bar>"`.
    let open_tag = &source_lower[open_start..];
    let tag_end = well_formed_tag_end(open_tag).or_else(|| open_tag.find('>'))? + open_start + 1;
    // Only an HTML template nests: Vue reads one in another language as text
    // up to the first closing tag.
    let html_template = tag == "template"
        && matches!(
            extract_lang_attr_value(&source[after_tag_name..tag_end]).as_deref(),
            None | Some("" | "html")
        );
    let close_start = if html_template {
        find_template_close(source_lower, tag_end)?
    } else {
        source_lower[tag_end..].find(&close_needle)? + tag_end
    };

    Some((open_start, tag_end, close_start))
}

/// Start of the `</template>` that closes the block whose body begins at
/// `from`, past the ones of the `<template v-if>` and `<template #slot>`
/// elements inside it. When the markup is broken, the last `</template>`.
fn find_template_close(source_lower: &str, from: usize) -> Option<usize> {
    nested_template_close(source_lower, from)
        .or_else(|| Some(source_lower[from..].rfind("</template>")? + from))
}

/// `None` when the tags do not balance or a comment, a tag, an interpolation
/// or a raw text element has no end. Stopping there keeps the scan linear.
fn nested_template_close(source_lower: &str, from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut pos = from;
    loop {
        pos += source_lower[pos..].find(['<', '{'])?;
        let rest = &source_lower[pos..];
        if rest.starts_with("{{") {
            pos += rest.find("}}")? + "}}".len();
        } else if rest.starts_with("<!--") {
            pos += rest.find("-->")? + "-->".len();
        } else if let Some(name) = rest.strip_prefix("</").map(tag_name) {
            if name == "template" {
                if depth == 0 {
                    return Some(pos);
                }
                depth -= 1;
            }
            pos += "</".len() + name.len();
        } else if rest.starts_with('{') {
            pos += 1;
        } else {
            let name = tag_name(&rest[1..]);
            if name.is_empty() {
                pos += 1;
                continue;
            }
            let end = open_tag_end(rest)?;
            pos += end + 1;
            if rest[..end].ends_with('/') {
                continue;
            }
            match name {
                "template" => depth += 1,
                // Their content is text, a tag in it opens and closes nothing.
                "textarea" | "title" | "script" | "style" => {
                    pos += source_lower[pos..]
                        .match_indices("</")
                        .map(|(at, _)| at)
                        .find(|at| tag_name(&source_lower[pos + at + 2..]) == name)?;
                }
                _ => {}
            }
        }
    }
}

/// The tag name `text` starts with, empty when it does not start with a letter.
fn tag_name(text: &str) -> &str {
    if !text.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return "";
    }
    let end = text.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'));
    &text[..end.unwrap_or(text.len())]
}

/// Offset of the `>` that ends the opening tag `tag` starts with, past any
/// `>` in a quoted attribute value.
fn open_tag_end(tag: &str) -> Option<usize> {
    unquoted_bytes(tag).find_map(|(at, b)| (b == b'>').then_some(at))
}

/// [`open_tag_end`], `None` when a quote is out of place. An unclosed quote,
/// as while the tag is being typed, pairs up with one in the code below, and
/// the tag would go on to a `>` or a `=>` there.
fn well_formed_tag_end(tag: &str) -> Option<usize> {
    let mut next = 0;
    for (at, b) in unquoted_bytes(tag) {
        let after_value = at > next;
        next = at + 1;
        if after_value && !(b.is_ascii_whitespace() || matches!(b, b'/' | b'>')) {
            return None;
        }
        match b {
            b'>' => return Some(at),
            // Another tag, such as the closing one.
            b'<' if at > 0 => return None,
            b'"' | b'\'' if !tag[..at].trim_ascii_end().ends_with('=') => return None,
            _ => {}
        }
    }
    None
}

/// The bytes of a tag outside its quoted attribute values, with their offsets.
/// A quote opens a value only after `=`.
fn unquoted_bytes(tag: &str) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut quote = None;
    let mut after_equals = false;
    tag.bytes().enumerate().filter(move |&(_, b)| {
        let quoted = quote.is_some();
        match quote {
            Some(q) if b == q => quote = None,
            None if after_equals && matches!(b, b'"' | b'\'') => quote = Some(b),
            _ => {}
        }
        after_equals = !quoted && (b == b'=' || (after_equals && b.is_ascii_whitespace()));
        !quoted
    })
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

    let block_format = detect_sfc_block_format(attrs, tag);

    Some(SfcBlock {
        block_format,
        block_start: open_start,
        inner_start,
        inner_end: inner_end.max(inner_start),
        block_end,
    })
}

fn detect_block_format(attrs: &str, tag: &str, strict: bool) -> String {
    let lang = extract_lang_attr_value(attrs);
    match tag {
        "script" => match lang.as_deref() {
            Some("ts" | "typescript") => "typescript".to_string(),
            Some("js" | "javascript") => "javascript".to_string(),
            Some(other) if strict => {
                if crate::formats::get_format_by_extension(other).is_some()
                    || crate::formats::SUPPORTED_FORMATS
                        .iter()
                        .any(|e| e.name == other)
                {
                    other.to_string()
                } else {
                    "javascript".to_string()
                }
            }
            _ => "javascript".to_string(),
        },
        "style" => match lang.as_deref() {
            Some("scss" | "sass") => "scss".to_string(),
            Some("less") => "less".to_string(),
            _ => "css".to_string(),
        },
        "template" => match lang.as_deref() {
            Some(v) if v == "pug" || v == "jade" => "pug".to_string(),
            _ => "html".to_string(),
        },
        _ => "html".to_string(),
    }
}

fn detect_sfc_block_format(attrs: &str, tag: &str) -> String {
    detect_block_format(attrs, tag, true)
}

fn detect_display_block_format(attrs: &str, tag: &str) -> String {
    detect_block_format(attrs, tag, false)
}

fn astro_frontmatter_block(source: &str) -> Option<SfcBlock> {
    if !(source.starts_with("---\n") || source.starts_with("---\r\n")) {
        return None;
    }
    let lines = crate::markdown::line_spans(source);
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

fn extract_lang_attr_value(attrs: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    // Not the end of another name, as in `data-lang`, and not in a value.
    let (lang_pos, _) = unquoted_bytes(&lower).find(|&(at, _)| {
        lower.as_bytes()[at..].starts_with(b"lang=")
            && lower[..at].ends_with(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''))
    })?;
    let rest = &attrs[lang_pos + 5..];
    let quote = if rest.starts_with('"') {
        '"'
    } else if rest.starts_with('\'') {
        '\''
    } else {
        return None;
    };
    let value_start = 1;
    let value_end = rest[value_start..].find(quote)? + value_start;
    Some(rest[value_start..value_end].to_ascii_lowercase())
}

/// Extract blocks from a Vue/Svelte/Astro file (display path).
pub fn extract_blocks(source: &str, file_format: &str) -> Vec<Block> {
    let source_lower = source.to_ascii_lowercase();
    let mut blocks = Vec::new();
    for tag in sfc_tag_names(file_format) {
        let mut search_from = 0;
        while let Some((block, next_from)) =
            find_display_block(source, &source_lower, tag, search_from)
        {
            search_from = next_from;
            blocks.push(block);
        }
    }
    blocks.sort_by_key(|b: &Block| b.start_offset);
    blocks
}

fn find_display_block(
    source: &str,
    source_lower: &str,
    tag: &str,
    from: usize,
) -> Option<(Block, usize)> {
    let (open_start, tag_end, close_start) = find_tag_bounds(source, source_lower, tag, from)?;

    let attrs = &source[open_start + 1 + tag.len()..tag_end];
    let content = source[tag_end..close_start].to_string();
    let content_len = content.len();
    let start_line = source[..tag_end].lines().count() as u32 + 1;
    let block_format = detect_display_block_format(attrs, tag);

    Some((
        Block {
            block_format,
            content,
            start_offset: tag_end,
            start_line,
        },
        tag_end + content_len,
    ))
}

pub fn tokenize_sfc(source: &str, file_format: &str, mode: Mode) -> Vec<Token> {
    let blocks = extract_blocks(source, file_format);
    tokenize_blocks_shifted(
        source,
        blocks
            .iter()
            .map(|b| (b.block_format.as_str(), b.content.as_str(), b.start_offset)),
        mode,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const VUE_FILE: &str = r#"<template>
  <div>Hello</div>
</template>

<script>
export default { name: 'Foo' }
</script>

<style>
.foo { color: red; }
</style>
"#;

    const VUE_TS_FILE: &str = r#"<template>
  <div>Hello</div>
</template>

<script lang="ts">
const x: number = 5;
</script>

<style lang="scss">
.foo { color: red; }
</style>
"#;

    #[test]
    fn vue_file_extracts_three_blocks() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        assert_eq!(blocks.len(), 3, "must find template, script, style blocks");
    }

    #[test]
    fn script_block_default_format_is_javascript() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        let script = blocks.iter().find(|b| b.block_format == "javascript");
        assert!(script.is_some(), "plain <script> must be javascript format");
    }

    #[test]
    fn script_lang_ts_produces_typescript_format() {
        let blocks = extract_blocks(VUE_TS_FILE, "vue");
        let ts_block = blocks.iter().find(|b| b.block_format == "typescript");
        assert!(
            ts_block.is_some(),
            "<script lang=\"ts\"> must produce typescript format"
        );
    }

    #[test]
    fn unknown_lang_does_not_panic() {
        let source = "<script lang=\"unknownlang123\">\nconst x = 1;\n</script>\n";
        let result = std::panic::catch_unwind(|| extract_blocks(source, "vue"));
        assert!(result.is_ok(), "unknown lang must not panic");
    }

    #[test]
    fn no_blocks_returns_empty() {
        let source = "just plain text no tags";
        let blocks = extract_blocks(source, "vue");
        assert!(blocks.is_empty());
    }

    #[test]
    fn start_offset_is_after_opening_tag() {
        let blocks = extract_blocks(VUE_FILE, "vue");
        for block in &blocks {
            assert!(block.start_offset > 0);
        }
    }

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

    /// The body of the template block of a Vue file, which both the detection
    /// and the display path must give.
    fn vue_template_body(source: &str) -> &str {
        let (_, range) = embedded_blocks(source, "vue").swap_remove(0);
        let shown = extract_blocks(source, "vue").swap_remove(0);
        assert_eq!(shown.content, source[range.clone()]);
        &source[range]
    }

    #[test]
    fn vue_template_runs_past_the_templates_nested_in_it() {
        for body in [
            r#"<a/><template v-if="x"><b/></template><c/>"#,
            r#"<template #a><template #b>1</template></template><c/>"#,
            r#"<template #a>1</template><template #b>2</template><c/>"#,
            r#"<template v-if="n > 1">1</template><c/>"#,
            r#"<template v-if="n > 1" /><c/>"#,
            r#"<TEMPLATE #a>1</TEMPLATE ><c/>"#,
            "<!-- <template> --><c/>",
            "<!-- </template> --><c/>",
            "<template-card>1</template-card><c/>",
            "<p>{{ '</template>' }}</p><c/>",
            r#"<template v-if="x">{{ a <b }}</template><c/>"#,
            r#"<p title="</template>">1</p><c/>"#,
            r#"<p title = '<template>'>1</p><c/>"#,
            "<p title=it's>1</p><template #a>it's</template><c/>",
            "<textarea></template></textarea><c/>",
            "<textarea /><template #a>1</template><c/>",
            "<textarea></textareax></template></textarea><c/>",
            "<p>1 < 2 { 3</p><template #a>1</template><c/>",
        ] {
            let source = format!("<template>{body}</template>\n<script>\nlet a = 1;\n</script>\n");
            assert_eq!(vue_template_body(&source), body);
            assert_eq!(embedded_blocks(&source, "vue").len(), 2, "{body}");
        }
    }

    #[test]
    fn vue_template_that_does_not_balance_ends_at_the_last_closing_tag() {
        let source = "<template><template #a><b/></template>\n<script>\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "<template #a><b/>");
        assert_eq!(embedded_blocks(source, "vue").len(), 2);
    }

    #[test]
    fn vue_template_with_broken_markup_ends_at_the_last_closing_tag() {
        for body in [
            "<!-- <a/>",
            "{{ a <a/>",
            "<p title=\"a>1</p>",
            "<textarea>1",
        ] {
            let source = format!("<template>{body}</template>\n<script>\nlet a = 1;\n</script>\n");
            assert_eq!(vue_template_body(&source), body);
            assert_eq!(embedded_blocks(&source, "vue").len(), 2, "{body}");
        }
    }

    #[test]
    fn data_lang_is_not_the_language_of_a_block() {
        let source = "<template data-lang=\"md\"><template #a>1</template><c/></template>\n<script data-lang=\"md\" lang=\"ts\">\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "<template #a>1</template><c/>");
        assert_eq!(embedded_blocks(source, "vue")[1].0, "typescript");
    }

    #[test]
    fn a_bracket_in_an_attribute_value_does_not_end_the_opening_tag() {
        let cases = [
            (
                "vue",
                r#"<script setup generic="T extends Item<string>" lang="ts">"#,
            ),
            (
                "vue",
                r#"<script setup lang="ts" generic="K, V extends Map<K, Set<K>>">"#,
            ),
            (
                "svelte",
                r#"<script generics="T extends Record<string, unknown>" lang='ts'>"#,
            ),
            (
                "vue",
                r#"<script title="a </script> b" data-a = "" lang="ts">"#,
            ),
        ];
        for (format, open) in cases {
            let source = format!("{open}\nlet a = 1;\n</script>\n");
            let blocks = embedded_blocks(&source, format);
            assert_eq!(blocks.len(), 1, "{open}");
            let (language, range) = &blocks[0];
            assert_eq!(language, "typescript", "{open}");
            assert_eq!(&source[range.clone()], "\nlet a = 1;\n", "{open}");
        }
    }

    #[test]
    fn an_opening_tag_with_an_open_quote_ends_at_the_first_bracket() {
        for body in [
            "\nlet a = 1;\n",
            "\nlet a = \"hello\";\n",
            "\n// \"\nlet a = 1;\n",
            "\nlet a = \"\"; const f = () => 1;\n",
            "\nlet a = \" x\"; const f = () => 1;\n",
            "\nimport b from \"b\"; const a = \"x\"; if (a > b) f();\n",
            "\nconst t = '<b class=\"x\">'; const u = \"y\";\n",
        ] {
            let source = format!(
                "<script lang=\"ts>{body}</script>\n<style lang=\"scss\">\na {{}}\n</style>\n"
            );
            let blocks = embedded_blocks(&source, "vue");
            assert_eq!(blocks.len(), 2, "{source}");
            assert_eq!(&source[blocks[0].1.clone()], body);
        }
    }

    #[test]
    fn lang_in_an_attribute_value_is_not_the_language() {
        let source = "<template title=\"é > lang='pug'\"><template #a>one</template>two</template>\n<script title=\"a lang='ts'\">\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "<template #a>one</template>two");
        let blocks = embedded_blocks(source, "vue");
        assert_eq!(blocks[1].0, "javascript");
    }

    #[test]
    fn vue_template_in_another_language_does_not_nest() {
        let source = "<template lang=\"md\">\na `<template>` tag\n</template>\n<script>\nlet a = '</template>';\n</script>\n";
        assert_eq!(vue_template_body(source), "\na `<template>` tag\n");
        assert_eq!(embedded_blocks(source, "vue").len(), 2);
    }

    #[test]
    fn vue_pug_template_is_text_up_to_the_first_closing_tag() {
        let source = "<template lang=\"pug\">\np a <template> tag\n</template>\n<script>\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "\np a <template> tag\n");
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
