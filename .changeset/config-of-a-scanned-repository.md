---
"jscpd": patch
"jscpd-server": patch
"@jscpd/finder": patch
"@jscpd/html-reporter": patch
"@jscpd/badge-reporter": patch
"jscpd-sarif-reporter": patch
---

Security: the `.jscpd.json` or `package.json` of a scanned repository could run its author's code.

- `reporters` and `store` accept only package names. A name with a path in it made jscpd load a JavaScript file from the scanned repository. Reported by Adam Palmer (@adam-palmer1, CWA Security, https://cwasec.com), GHSA-5hqx-2736-gjcr.
- Reports are written to a new temporary file that is renamed into place, so a link at the path of a report is replaced and never followed. Reported by Adam Palmer (@adam-palmer1, CWA Security, https://cwasec.com), GHSA-x7fq-hvcv-7m6q.
- The `path` of the badge must end in `.svg`.
