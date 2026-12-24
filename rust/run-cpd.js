#!/usr/bin/env node
"use strict";

const fs = require("fs");
const path = require("path");
const { spawnSync } = require("child_process");
const {
  getPlatformKeys,
  PLATFORM_MAP,
  describeHost,
  supportedPlatforms,
} = require("./platform-map");

const keys = getPlatformKeys();
if (keys.length === 0) {
  console.error(
    `cpd: no prebuilt binary for this platform: ${describeHost()}`
  );
  console.error(
    `cpd: supported platforms: ${supportedPlatforms().join(", ")}`
  );
  console.error(
    "cpd: build from source instead with `cargo install jscpd` " +
      "(https://github.com/kucherenko/jscpd/tree/master/rust)"
  );
  process.exit(1);
}

const entry = PLATFORM_MAP[keys[0]];
const binaryName = process.platform === "win32" ? "jscpd.exe" : "jscpd";

// The other libc's build is the fallback: see getPlatformKeys.
const binaries = [];
for (const key of keys) {
  try {
    const pkgJson = require.resolve(`${PLATFORM_MAP[key].packageName}/package.json`, {
      paths: [path.resolve(__dirname, ".."), __dirname],
    });
    binaries.push(path.join(path.dirname(pkgJson), "bin", binaryName));
  } catch {
    // Not installed: try the next build for this host.
  }
}
if (binaries.length === 0) {
  const localBuild = path.join(
    __dirname,
    "target",
    "release",
    binaryName
  );
  if (fs.existsSync(localBuild)) {
    binaries.push(localBuild);
  } else {
    console.error(
      `cpd: Platform package "${entry.packageName}" not installed.` +
        ` Install it with: npm install ${entry.packageName}`
    );
    console.error(
      "Alternatively, build from source: cargo build --release -p jscpd"
    );
    process.exit(1);
  }
}

let binaryPath;
let result;
for (binaryPath of binaries) {
  result = spawnSync(binaryPath, process.argv.slice(2), { stdio: "inherit" });
  // ENOENT for a file that is there means its loader is missing, as for
  // the glibc build on NixOS. The next build may start.
  if (!(result.error && result.error.code === "ENOENT" && fs.existsSync(binaryPath))) {
    break;
  }
}

if (result.error) {
  if (result.error.code === "ENOENT") {
    if (process.platform === "linux" && fs.existsSync(binaryPath)) {
      // The file is there, its loader is not: the glibc build on NixOS.
      console.error(
        `cpd: cannot start ${binaryPath}: this system has no glibc loader for it.\n` +
          "cpd: install the static musl build instead: npm install cpd --libc=musl"
      );
    } else {
      console.error(`cpd: binary not found: ${binaryPath}`);
    }
    process.exit(1);
  }
  throw result.error;
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 0);
