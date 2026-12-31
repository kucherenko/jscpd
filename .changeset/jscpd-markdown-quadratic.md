---
"@jscpd/tokenizer": patch
---

Fix quadratic tokenization of Markdown files with unterminated fenced code blocks. `tokenizeMarkdown` rescanned the rest of the file for a closing fence on every line that opened a fence but never closed, so a small crafted `.md` file could block the event loop for seconds. An unterminated fence now runs to the end of the document (CommonMark), and the tokenizer refuses sources longer than 5,000,000 characters, matching the Astro and Svelte tokenizers.
