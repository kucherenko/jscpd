import assert from "node:assert/strict";
import { test } from "node:test";
import { checkStep, findJscpd, parseReadme } from "./check-fixtures.mjs";

const step = (...expected) => ({ line: 1, code: "", expected: expected.map((text, i) => ({ line: i + 2, text })) });
const printed = (stdout, { stderr = "", code = 0 } = {}) => ({ stdout, stderr, code });

test("a block is split into commands and the comments below them", () => {
  const [block] = parseReadme(
    ["```bash", "# a note", "jscpd a \\", "  --flag", "# Found 1 clones.", "# (exit 1)", "", "# a note", "jscpd b", "```"].join("\n"),
  );
  assert.deepEqual(
    block.steps.map(({ line, code, expected }) => [line, code, expected.map((e) => e.text)]),
    [
      [3, "jscpd a \\\n  --flag\n", ["Found 1 clones.", "(exit 1)"]],
      [9, "jscpd b\n", []],
    ],
  );
});

test("a # line inside a heredoc belongs to the command", () => {
  const [block] = parseReadme(["```bash", "cat > a <<'EOF'", "# title", "", "EOF", "jscpd a", "# out", "```"].join("\n"));
  assert.equal(block.steps.length, 1);
  assert.equal(block.steps[0].code, "cat > a <<'EOF'\n# title\n\nEOF\njscpd a\n");
});

test("needs, sh and text output fences", () => {
  const blocks = parseReadme(
    ["```bash needs=model", "a", "```", "```sh", "b", "```", "```text", "old", "```", "```text output", "new", "```"].join("\n"),
  );
  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].needs, "model");
  assert.deepEqual(blocks[0].steps[0].expected.map((e) => e.text), ["new"]);
});

test("the expected lines come in order, other lines may stand between them", () => {
  const output = printed("Clone found (js)\n - a.js\n   b.js\nFound 1 clones.\n");
  assert.equal(checkStep(step("Clone found (js)", "...", "Found 1 clones.  (a note)"), output), null);
  assert.equal(checkStep(step("Found 1 clones.", "Clone found (js)"), output).line, 3);
});

test("a number is compared whole", () => {
  assert.ok(checkStep(step("Found 2 clones."), printed("Found 12 clones.\n")));
  assert.ok(checkStep(step("0/100"), printed("80/1000\n")));
});

test("placeholders stand for any text and stderr counts as output", () => {
  assert.equal(checkStep(step("saved from HEAD <sha>: 1"), printed("", { stderr: "saved from HEAD 1a2b: 1\n" })), null);
});

test("an exit code the README does not mention is a failure", () => {
  assert.match(checkStep(step("x"), printed("x\n", { code: 1 })).problem, /exit code 1/);
  assert.equal(checkStep(step("x", "(exit code 1)"), printed("x\n", { code: 1 })), null);
  assert.match(checkStep(step("(exit 1)"), printed("")).problem, /exit code 0/);
});

test("--jscpd takes the sources, a version from npm or a path", () => {
  const calls = [];
  const exec = (command, args) => calls.push([command, args.at(-1)]);
  assert.match(findJscpd("source", "/tmp/x", exec), /release$/);
  assert.equal(findJscpd("5.4.0", "/tmp/x", exec), "/tmp/x/node_modules/.bin");
  assert.equal(findJscpd("/opt/bin/jscpd", "/tmp/x", exec), "/opt/bin");
  assert.deepEqual(calls, [["cargo", "basta"], ["npm", "jscpd@5.4.0"]]);
});
