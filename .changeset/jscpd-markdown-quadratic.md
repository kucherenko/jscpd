---
"@jscpd/tokenizer": patch
---

Fix quadratic tokenization of Markdown files with fenced code blocks that never close. `tokenizeMarkdown` searched the rest of the file for a closing fence on every such line, so a crafted `.md` file could block the event loop for seconds. The closing fences are now found in one pass, and the result for every file is the same as before.
