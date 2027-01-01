//! Which language a block of a component is in.

use super::tags::unquoted_bytes;

/// The format of a block by its tag and the `lang` of its attributes. A
/// script in a language jscpd has no name for is read as JavaScript; so is
/// every script that is not TypeScript, unless `strict`.
pub(super) fn detect_block_format(attrs: &str, tag: &str, strict: bool) -> String {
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

pub(super) fn extract_lang_attr_value(attrs: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedded::sfc::embedded_blocks;
    use crate::embedded::sfc::testing::vue_template_body;

    #[test]
    fn a_block_is_in_the_language_of_its_attribute_or_tag() {
        for (attrs, tag, format) in [
            ("", "script", "javascript"),
            (r#" setup lang="ts""#, "script", "typescript"),
            (" lang='js'", "script", "javascript"),
            (r#" lang="coffee""#, "script", "coffee"),
            (r#" lang="nothing""#, "script", "javascript"),
            ("", "style", "css"),
            (r#" lang="sass""#, "style", "scss"),
            (r#" lang="less""#, "style", "less"),
            ("", "template", "html"),
            (r#" lang="jade""#, "template", "pug"),
        ] {
            assert_eq!(detect_block_format(attrs, tag, true), format, "{attrs}");
        }
        let coffee = r#" lang="coffee""#;
        assert_eq!(detect_block_format(coffee, "script", false), "javascript");
    }

    #[test]
    fn data_lang_is_not_the_language_of_a_block() {
        let source = "<template data-lang=\"md\"><template #a>1</template><c/></template>\n<script data-lang=\"md\" lang=\"ts\">\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "<template #a>1</template><c/>");
        assert_eq!(embedded_blocks(source, "vue")[1].0, "typescript");
    }

    #[test]
    fn lang_in_an_attribute_value_is_not_the_language() {
        let source = "<template title=\"é > lang='pug'\"><template #a>one</template>two</template>\n<script title=\"a lang='ts'\">\nlet a = 1;\n</script>\n";
        assert_eq!(vue_template_body(source), "<template #a>one</template>two");
        let blocks = embedded_blocks(source, "vue");
        assert_eq!(blocks[1].0, "javascript");
    }
}
