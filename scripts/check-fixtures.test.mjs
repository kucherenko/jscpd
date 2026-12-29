import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { checkStep, findJscpd, parseReadme } from "./check-fixtures.mjs";

const step = (...expected) => ({ line: 1, commands: ["a\n"], expected: expected.map((text, i) => ({ line: i + 2, text })) });
const printed = (stdout, { stderr = "", codes = [0] } = {}) => ({ stdout, stderr, codes });

test("a block is split into commands and the comments below them", () => {
  const [block] = parseReadme(
    ["```bash", "# a note", "jscpd a \\", "  --flag", "# Found 1 clones.", "# (exit 1)", "", "# a note", "jscpd b", "```"].join("\n"),
  );
  assert.deepEqual(
    block.steps.map(({ line, commands, expected }) => [line, commands, expected.map((e) => e.text)]),
    [
      [3, ["jscpd a \\\n  --flag\n"], ["Found 1 clones.", "(exit 1)"]],
      [9, ["jscpd b\n"], []],
    ],
  );
});

test("a # line inside a heredoc belongs to the command", () => {
  const [block] = parseReadme(["```bash", "cat > a <<'EOF'", "# title", "", "EOF", "jscpd a", "# out", "```"].join("\n"));
  assert.equal(block.steps.length, 1);
  assert.deepEqual(block.steps[0].commands, ["cat > a <<'EOF'\n# title\n\nEOF\n", "jscpd a\n"]);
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
  assert.match(checkStep(step("x"), printed("x\n", { codes: [1] })).problem, /exit code 1/);
  assert.equal(checkStep(step("x", "(exit code 1)"), printed("x\n", { codes: [1] })), null);
  assert.match(checkStep(step("(exit 1)"), printed("")).problem, /exit code 0/);
});

test("a command that fails before the last one is a failure", () => {
  const [block] = parseReadme("```bash\njscpd a\ncat report\n# text\n```");
  assert.deepEqual(block.steps[0].commands, ["jscpd a\n", "cat report\n"]);
  assert.match(checkStep(block.steps[0], printed("text\n", { codes: [1, 0] })).problem, /exit code 1 of jscpd a/);
});

test("loops and functions stay one command", () => {
  const code = "for a in 1 2; do\n  echo $a\ndone\nf() {\n  echo\n}\nx |\ny\n";
  const [block] = parseReadme("```bash\n" + code + "```");
  assert.deepEqual(block.steps[0].commands.map((c) => c.split("\n")[0]), ["for a in 1 2; do", "f() {", "x |"]);
});

test("indentation alone does not join commands", () => {
  const [block] = parseReadme("```bash\nfalse\n  echo 'if (a'\necho \"two\nlines\"\n```");
  assert.deepEqual(block.steps[0].commands, ["false\n", "  echo 'if (a'\n", 'echo "two\nlines"\n']);
});

test("a # line after an empty line is a note, also below a command without output", () => {
  const [block] = parseReadme("```bash\njscpd a\n\n# a note\njscpd b\n```");
  assert.deepEqual(block.steps.map((s) => s.expected.length), [0, 0]);
});

test("the text of a heredoc is no shell code", () => {
  const [block] = parseReadme("```bash\ncat > a.js <<'EOF'\nif (a) it's\nEOF\ngit add a.js\n```");
  assert.deepEqual(block.steps[0].commands, ["cat > a.js <<'EOF'\nif (a) it's\nEOF\n", "git add a.js\n"]);
});

test("a block ends at a longer fence too", () => {
  const [block] = parseReadme("```bash\njscpd a\n````\ntext\n");
  assert.deepEqual(block.steps[0].commands, ["jscpd a\n"]);
});

test("... at the start of a line does not hide the rest of it", () => {
  assert.equal(checkStep(step("  ... 27  src/a.js"), printed("1 2 27 src/a.js\n")), null);
  assert.ok(checkStep(step("  ... 27  src/a.js"), printed("1 2 5 src/a.js\n")));
});

test("--jscpd takes the sources, a version from npm or a path", () => {
  const tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "find-jscpd-")));
  try {
    const built = JSON.stringify({ target: { name: "jscpd" }, executable: "/shared/release/jscpd" });
    assert.equal(findJscpd("source", tmp, () => `{"reason":"x"}\n${built}\n`), "/shared/release");
    const calls = [];
    assert.equal(findJscpd("5.4.0", tmp, (command, args) => calls.push([command, args.at(-1)])), `${tmp}/node_modules/.bin`);
    assert.deepEqual(calls, [["npm", "jscpd@5.4.0"]]);
    fs.writeFileSync(path.join(tmp, "jscpd-5.4.0"), "");
    const bin = findJscpd(path.join(tmp, "jscpd-5.4.0"), path.join(tmp, "bin"));
    assert.equal(fs.realpathSync(path.join(bin, "jscpd")), path.join(tmp, "jscpd-5.4.0"));
    assert.throws(() => findJscpd(`${tmp}/`, path.join(tmp, "bin2")), /not a file/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
