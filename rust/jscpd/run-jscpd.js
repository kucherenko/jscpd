#!/usr/bin/env node
"use strict";

const fs = require("fs");
const { runJscpd } = require("./index");

let result;
try {
  result = runJscpd(process.argv.slice(2), { stdio: "inherit" });
} catch (error) {
  // Only the lookup errors are expected here. Anything else is a bug and
  // keeps its stack.
  if (error.code !== "JSCPD_NO_BINARY") {
    throw error;
  }
  console.error(error.message);
  process.exit(1);
}

if (result.error) {
  if (result.error.code === "ENOENT") {
    if (process.platform === "linux" && fs.existsSync(result.error.path)) {
      // The file is there, its loader is not: the glibc build on NixOS.
      console.error(
        `jscpd: cannot start ${result.error.path}: this system has no glibc loader for it.\n` +
          "jscpd: install the static musl build instead: npm install jscpd --libc=musl"
      );
    } else {
      console.error(`jscpd: binary not found: ${result.error.path}`);
    }
    process.exit(1);
  }
  throw result.error;
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 0);
