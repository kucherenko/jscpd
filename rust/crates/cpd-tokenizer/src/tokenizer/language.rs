//! Which tokenizer reads a format.

/// The formats by the way they are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Language {
    /// JavaScript and TypeScript, by their own parser.
    Script,
    /// Vue, Svelte and Astro: markup around scripts and styles.
    Component,
    /// Razor: markup around C#.
    Razor,
    /// Markdown: prose around code fences.
    Markdown,
    /// All the others, by the generic tokenizer.
    Generic,
}

impl Language {
    pub(crate) fn of(format: &str) -> Self {
        match format {
            "javascript" | "typescript" | "jsx" | "tsx" => Self::Script,
            "vue" | "svelte" | "astro" => Self::Component,
            "razor" => Self::Razor,
            "markdown" | "md" => Self::Markdown,
            _ => Self::Generic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_formats_with_a_tokenizer_of_their_own_are_not_generic() {
        let mut own: Vec<&str> = crate::formats::list_formats()
            .into_iter()
            .filter(|format| Language::of(format) != Language::Generic)
            .collect();
        own.sort_unstable();
        let expected = [
            "astro",
            "javascript",
            "jsx",
            "markdown",
            "razor",
            "svelte",
            "tsx",
            "typescript",
            "vue",
        ];
        assert_eq!(own, expected);
    }
}
