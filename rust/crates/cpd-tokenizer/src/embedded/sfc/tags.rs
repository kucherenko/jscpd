//! Where the tags of a component start and end.

use super::lang::extract_lang_attr_value;

pub(super) fn find_tag_bounds(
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
pub(super) fn unquoted_bytes(tag: &str) -> impl Iterator<Item = (usize, u8)> + '_ {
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

#[cfg(test)]
mod tests {
    use crate::embedded::sfc::embedded_blocks;
    use crate::embedded::sfc::testing::vue_template_body;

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
}
