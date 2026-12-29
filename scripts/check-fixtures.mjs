#!/usr/bin/env node
// Runs the demos in fixtures/ and compares what jscpd prints with what their
// READMEs promise. See "Fixtures" in CONTRIBUTING.md for the rules.
//
//   node scripts/check-fixtures.mjs                 every fixture
//   node scripts/check-fixtures.mjs type2 go        only these
//   node scripts/check-fixtures.mjs --with model    also the blocks marked needs=model
//   node scripts/check-fixtures.mjs --update        rewrite the counts of the folders without a README
//   node scripts/check-fixtures.mjs --verbose       print every command as it is checked
//   node scripts/check-fixtures.mjs --jscpd source   build this checkout and check it (the default)
//   node scripts/check-fixtures.mjs --jscpd 5.5.0    a version from npm, or a tag such as latest
//   node scripts/check-fixtures.mjs --jscpd <path>   a binary that is already there

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const COUNTS = path.join(ROOT, "scripts/fixture-counts.json");
const TIMEOUT_MS = 120_000;
// Embedding on a slow machine takes minutes.
const MODEL_TIMEOUT_MS = 30 * 60_000;

/// The `bash` blocks of a README and the `text output` blocks after them:
/// [{ line, needs, steps: [{ line, commands: [code], expected: [{ line, text }] }] }]
export function parseReadme(markdown) {
  const blocks = [];
  const lines = markdown.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const fence = lines[i].match(/^(`{3,})\s*(\S*)\s*(.*)$/);
    if (!fence) continue;
    const [, ticks, lang, info] = fence;
    const body = [];
    const line = i + 2;
    const closing = new RegExp("^" + ticks + "`*\\s*$");
    while (++i < lines.length && !closing.test(lines[i])) body.push(lines[i]);
    if (lang === "bash") {
      const needs = info.match(/\bneeds=(\S+)/)?.[1];
      blocks.push({ line, needs, steps: parseSteps(body, line) });
    } else if (lang === "text" && /\boutput\b/.test(info)) {
      const step = blocks.at(-1)?.steps.at(-1);
      if (!step) throw new Error(`line ${line - 1}: "text output" has no command above it`);
      step.expected.push(...body.map((text, n) => ({ line: line + n, text })));
    }
  }
  return blocks;
}

/// Whether a command goes on in the next line: after an operator, inside
/// quotes, and until a loop, a condition or a function is closed.
function isOpen(command) {
  const code = command
    .replace(/(<<-?\s*['"]?(\w+)['"]?.*\n)[\s\S]*?^\s*\2$/gm, "$1")
    .replace(/\\\n/g, " ").replace(/'[^']*'|"(\\.|[^"\\])*"/g, "''").trimEnd();
  const count = (pattern) => (code.match(pattern) ?? []).length;
  return (
    /(\\|\||&&)\s*$/.test(command) ||
    /['"]/.test(code.replaceAll("''", "")) ||
    count(/\b(do|if|case)\b/g) > count(/\b(done|fi|esac)\b/g) ||
    count(/[{(]$/gm) > count(/^\s*[})]/gm)
  );
}

/// Splits a block into steps, the commands up to an output. The comment lines right below a command are
/// its output; a comment after a blank line is a note for the reader.
function parseSteps(body, firstLine) {
  const steps = [];
  let step = null;
  let heredoc = null;
  body.forEach((text, n) => {
    const line = firstLine + n;
    if (heredoc) {
      step.commands[step.commands.length - 1] += `${text}\n`;
      if (text.trim() === heredoc) heredoc = null;
    } else if (text.startsWith("#")) {
      if (step) step.expected.push({ line, text: text.replace(/^# ?/, "") });
    } else if (!text.trim()) {
      if (!step || !isOpen(step.commands.at(-1))) step = null;
    } else {
      if (!step || step.expected.length) {
        step = { line, commands: [], expected: [] };
        steps.push(step);
      }
      const last = step.commands.length - 1;
      if (last >= 0 && isOpen(step.commands[last])) step.commands[last] += `${text}\n`;
      else step.commands.push(`${text}\n`);
      heredoc = text.match(/<<-?\s*['"]?(\w+)['"]?/)?.[1] ?? null;
    }
  });
  return steps;
}

const squeeze = (text) => text.replace(/\s+/g, " ").trim();

/// `...` and `<placeholder>` in an expected line stand for any text.
function lineMatcher(expected) {
  const source = squeeze(expected)
    .split(/(\.\.\.|<[a-z][\w -]*>)/)
    .map((part, i) => (i % 2 ? ".*" : part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")))
    .join("");
  return new RegExp(`(^|[^\\w.])${source}(?![\\w])`);
}

/// What is wrong with the result of a step, or null.
export function checkStep(step, { stdout, stderr, codes }) {
  let wantedCode = 0;
  // Two streams have no common order, so each keeps its own place.
  const streams = [stdout, stderr].map((text) => ({
    lines: text.replace(/\x1b\[[0-9;]*m/g, "").split("\n").map(squeeze),
    next: 0,
  }));
  for (const { line, text } of step.expected) {
    const exit = text.trim().match(/^\(?exit (?:code )?(\d+)\)?$/);
    if (exit) {
      wantedCode = Number(exit[1]);
      continue;
    }
    if (/^(\.\.\.|…)?$/.test(text.trim())) continue;
    // "Found 1 clones.   (a note)" is the line and a note.
    const wanted = [text, text.replace(/\s{2,}\(.*\)$/, "")].map(lineMatcher);
    const found = streams.some((stream) => {
      const at = stream.lines.findIndex((l, i) => i >= stream.next && wanted.some((w) => w.test(l)));
      if (at >= 0) stream.next = at + 1;
      return at >= 0;
    });
    if (!found) return { line, problem: `not in the output: ${text.trim()}` };
  }
  // Only the last command has an output to say (exit N) in.
  const wrong = codes.findIndex((code, i) => code !== (i === codes.length - 1 ? wantedCode : 0));
  if (wrong < 0) return null;
  const says = wrong === codes.length - 1 ? wantedCode : 0;
  const command = codes.length > 1 ? ` of ${step.commands[wrong].split("\n")[0]}` : "";
  return { line: step.line, problem: `exit code ${codes[wrong]}${command}, the README says ${says}` };
}

function run(command, args, { timeout = TIMEOUT_MS, ...options }) {
  return new Promise((resolve) => {
    // Its own process group, so that the timeout also ends what bash started.
    const child = spawn(command, args, { stdio: ["ignore", "pipe", "pipe"], detached: true, ...options });
    let output = "";
    const timer = setTimeout(() => {
      output += `stopped after ${timeout / 1000} s`;
      process.kill(-child.pid, "SIGKILL");
    }, timeout);
    child.stdout.on("data", (d) => (output += d));
    child.stderr.on("data", (d) => (output += d));
    child.on("error", (error) => resolve({ code: 1, output: String(error) }));
    child.on("close", (code) => {
      clearTimeout(timer);
      resolve({ code, output });
    });
  });
}

/// The fixtures and the root config as git sees them, so that a command can
/// write next to a demo without touching the checkout.
function copyRepo(target, env) {
  const files = execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "fixtures", ".jscpd.json", ".gitignore"],
    { cwd: ROOT, env, encoding: "utf8", maxBuffer: 1 << 28 },
  );
  for (const file of new Set(files.split("\0").filter(Boolean))) {
    const from = path.join(ROOT, file);
    if (!fs.existsSync(from)) continue;
    fs.cpSync(from, path.join(target, file), { recursive: true, verbatimSymlinks: true });
  }
  execFileSync("git", ["init", "-q"], { cwd: target, env });
}

/// The folder with the jscpd to check: built from this checkout, installed
/// from npm into `tmp`, or a link to the file of a path.
export function findJscpd(spec, tmp, exec = execFileSync) {
  if (spec === "source") {
    // cargo says where it put them: the target folder can be set in many places.
    const args = ["build", "--release", "--locked", "-p", "jscpd", "-p", "basta", "--message-format=json-render-diagnostics"];
    const messages = exec("cargo", args, {
      cwd: path.join(ROOT, "rust"),
      encoding: "utf8",
      maxBuffer: 1 << 28,
      stdio: ["ignore", "pipe", "inherit"],
    });
    const built = messages.split("\n").filter(Boolean).map((line) => JSON.parse(line));
    return path.dirname(built.find((m) => m.executable && m.target.name === "jscpd").executable);
  }
  if (spec.includes("/")) {
    const file = fs.realpathSync(spec);
    if (!fs.statSync(file).isFile()) throw new Error("not a file");
    fs.mkdirSync(tmp, { recursive: true });
    fs.symlinkSync(file, path.join(tmp, "jscpd"));
    const basta = path.join(path.dirname(file), "basta");
    if (fs.existsSync(basta)) fs.symlinkSync(basta, path.join(tmp, "basta"));
    return tmp;
  }
  const flags = ["--prefix", tmp, "--ignore-scripts", "--no-audit", "--no-fund", "--loglevel=error"];
  exec("npm", ["install", ...flags, `jscpd@${spec}`], { stdio: ["ignore", "ignore", "inherit"] });
  return path.join(tmp, "node_modules/.bin");
}

/// Runs a README as one shell session that starts at the repository root.
async function checkReadme(demo, { env, tmp, features, verbose }) {
  const readme = `fixtures/${demo}/README.md`;
  const blocks = parseReadme(fs.readFileSync(path.join(ROOT, readme), "utf8"));
  // basta is a package of its own, a jscpd from npm comes without it.
  const runsBasta = ({ steps }) => steps.some(({ commands }) => /(^|[|;&(])\s*basta\s/m.test(commands.join("")));
  if (!features.has("basta")) blocks.filter(runsBasta).forEach((b) => (b.needs ??= "basta"));
  const skipped = blocks.filter((b) => b.needs && !features.has(b.needs));
  const steps = blocks.filter((b) => !skipped.includes(b)).flatMap((b) => b.steps);

  const repo = path.join(tmp, demo, "repo");
  const out = path.join(tmp, demo, "out");
  fs.mkdirSync(repo, { recursive: true });
  // Where the mktemp of a demo goes, so that it is removed with the rest.
  const demoTmp = path.join(tmp, demo, "tmp");
  fs.mkdirSync(out);
  fs.mkdirSync(demoTmp);
  copyRepo(repo, env);
  // mktemp of macOS looks at TMPDIR only when the template names it.
  const mktemp =
    'mktemp() { case "$*" in *XXX*) command mktemp "$@" ;; *) command mktemp "$@" "$TMPDIR/XXXXXX" ;; esac; }\n';
  const script = steps
    .flatMap(({ commands }, i) =>
      commands.map((code) => `{\n${code}} >>"$OUT/${i}.out" 2>>"$OUT/${i}.err"\necho $? >>"$OUT/${i}.codes"\n`),
    )
    .join("");
  const timeout = features.has("model") ? MODEL_TIMEOUT_MS : TIMEOUT_MS;
  const session = await run("bash", ["-c", mktemp + script], { cwd: repo, env: { ...env, OUT: out, TMPDIR: demoTmp }, timeout });

  const read = (i, kind) => {
    const file = path.join(out, `${i}.${kind}`);
    return fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
  };
  const failures = [];
  steps.forEach((step, i) => {
    const codes = read(i, "codes").split("\n").filter(Boolean).map(Number);
    const result = { stdout: read(i, "out"), stderr: read(i, "err"), codes };
    const failure = codes.length === step.commands.length
      ? checkStep(step, result)
      : { line: step.line, problem: `the session ended before this command finished. ${session.output}` };
    if (verbose) console.log(`${failure ? "FAIL" : "  ok"} ${readme}:${step.line} ${step.commands[0].split("\n")[0]}`);
    if (failure) failures.push({ ...failure, readme, step, result });
  });
  return { steps: steps.length, skipped, failures };
}

/// { format: "2 files, 1 clones" } of a folder scanned at the default limits.
async function countFolder(folder, { env, tmp }) {
  const output = path.join(tmp, folder);
  const args = [`fixtures/${folder}`, "--reporters", "json", "--output", output, "--silent"];
  const { code, output: log } = await run(path.join(env.BIN, "jscpd"), args, { cwd: ROOT, env });
  if (code !== 0) return { error: `exit code ${code}: ${log.trim()}` };
  const report = JSON.parse(fs.readFileSync(path.join(output, "jscpd-report.json"), "utf8"));
  const formats = Object.entries(report.statistics.formats).sort(([a], [b]) => (a < b ? -1 : 1));
  return Object.fromEntries(
    formats.map(([name, { sources, clones }]) => [name, `${sources} files, ${clones} clones`]),
  );
}

/// Calls `work` for every item, as many at a time as there are CPUs.
async function forEachParallel(items, work) {
  const queue = [...items];
  const worker = async () => {
    while (queue.length) await work(queue.shift());
  };
  await Promise.all(Array.from({ length: Math.min(4, os.availableParallelism()) }, worker));
}

function printFailure({ readme, line, problem, step, result }) {
  console.log(`\nFAIL ${readme}:${line}\n  ${problem}\n  command:`);
  console.log(step.commands.join("").trimEnd().replace(/^/gm, "    "));
  const output = `${result.stdout}${result.stderr}`.trimEnd().split("\n");
  console.log(`  output (exit code ${result.codes.at(-1)}):`);
  console.log(output.slice(0, 40).join("\n").replace(/^/gm, "    "));
  if (output.length > 40) console.log(`    ... ${output.length - 40} more lines`);
}

async function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      jscpd: { type: "string", default: "source" },
      with: { type: "string", multiple: true, default: [] },
      update: { type: "boolean", default: false },
      verbose: { type: "boolean", default: false },
    },
  });
  if (values.update && values.jscpd !== "source") {
    console.error("--update records what this checkout does, so it works without --jscpd only");
    process.exit(2);
  }

  const folders = fs
    .readdirSync(path.join(ROOT, "fixtures"), { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  const wanted = positionals.map((name) => path.basename(name));
  const unknown = wanted.filter((name) => !folders.includes(name) && !folders.includes(`${name}-demo`));
  if (unknown.length) {
    console.error(`no such fixture: ${unknown.join(", ")}`);
    process.exit(2);
  }
  const selected = folders.filter(
    (name) => !wanted.length || wanted.includes(name) || wanted.includes(name.replace(/-demo$/, "")),
  );
  const hasReadme = (name) => fs.existsSync(path.join(ROOT, "fixtures", name, "README.md"));

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "jscpd-fixtures-"));
  process.on("exit", () => fs.rmSync(tmp, { recursive: true, force: true }));
  // A git hook runs with GIT_DIR and the like, which would point the git
  // commands of the demos at the repository of the hook.
  const env = { ...process.env };
  const gitVariables = execFileSync("git", ["rev-parse", "--local-env-vars"], { encoding: "utf8" });
  for (const name of gitVariables.split("\n")) delete env[name];
  let bin;
  try {
    bin = findJscpd(values.jscpd, path.join(tmp, "jscpd"));
    const version = execFileSync(path.join(bin, "jscpd"), ["--version"], { encoding: "utf8" }).trim();
    console.log(`Checking ${version.replace(/^(jscpd )?/, "jscpd ")} (${values.jscpd})`);
  } catch (error) {
    console.error(`no jscpd to check for --jscpd ${values.jscpd}: ${error.message}`);
    process.exit(2);
  }
  const features = new Set(values.with);
  if (features.has("model")) {
    // Once, before the demos ask for it side by side.
    execFileSync(path.join(bin, "jscpd"), ["--semantic-download"], { stdio: "inherit" });
  }
  if (fs.existsSync(path.join(bin, "basta"))) features.add("basta");
  const context = {
    tmp,
    verbose: values.verbose,
    features,
    env: { ...env, BIN: bin, PATH: `${bin}${path.delimiter}${process.env.PATH}`, NO_COLOR: "1" },
  };
  let failed = 0;
  let unreadable = 0;
  let commands = 0;
  const skipped = [];
  const demos = selected.filter(hasReadme);
  await forEachParallel(demos, async (demo) => {
    const result = await checkReadme(demo, context);
    commands += result.steps;
    failed += result.failures.length;
    result.failures.forEach(printFailure);
    skipped.push(...result.skipped.map((b) => `fixtures/${demo}/README.md:${b.line} needs ${b.needs}`));
  });

  const plain = selected.filter((name) => !hasReadme(name));
  const known = fs.existsSync(COUNTS) ? JSON.parse(fs.readFileSync(COUNTS, "utf8")) : {};
  const counts = {};
  await forEachParallel(plain, async (folder) => {
    counts[folder] = await countFolder(folder, context);
    const [was, now] = [known[folder], counts[folder]].map((c) => JSON.stringify(c));
    if (now === was || (values.update && !counts[folder].error)) return;
    failed++;
    if (counts[folder].error) unreadable++;
    console.log(`\nFAIL fixtures/${folder}\n  expected ${was ?? "nothing, run --update to add it"}\n  got      ${now}`);
  });
  if (values.update && !unreadable) {
    const all = Object.entries({ ...known, ...counts })
      .filter(([name]) => folders.includes(name) && !hasReadme(name))
      .sort(([a], [b]) => (a < b ? -1 : 1));
    const rows = all.map(([name, value]) => `  ${JSON.stringify(name)}: ${JSON.stringify(value)}`);
    fs.writeFileSync(COUNTS, `{\n${rows.join(",\n")}\n}\n`);
  }

  if (skipped.length) console.log(`\nSkipped:\n  ${skipped.sort().join("\n  ")}`);
  console.log(
    `\n${demos.length} READMEs with ${commands} commands, ${plain.length} folders without a README: ` +
      (failed ? `${failed} failed` : "all as described"),
  );
  process.exitCode = failed ? 1 : 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === fs.realpathSync(process.argv[1])) await main();
