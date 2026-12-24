"use strict";

const { platform, arch } = process;

const PLATFORM_MAP = {
  "linux-x64-gnu": {
    packageName: "jscpd-linux-x64-gnu",
    os: "linux",
    cpu: "x64",
    libc: "glibc",
    rustTarget: "x86_64-unknown-linux-gnu",
    runner: "ubuntu-latest",
  },
  "linux-arm64-gnu": {
    packageName: "jscpd-linux-arm64-gnu",
    os: "linux",
    cpu: "arm64",
    libc: "glibc",
    rustTarget: "aarch64-unknown-linux-gnu",
    runner: "ubuntu-latest",
  },
  "linux-x64-musl": {
    packageName: "jscpd-linux-x64-musl",
    os: "linux",
    cpu: "x64",
    libc: "musl",
    rustTarget: "x86_64-unknown-linux-musl",
    runner: "ubuntu-latest",
  },
  "linux-arm64-musl": {
    packageName: "jscpd-linux-arm64-musl",
    os: "linux",
    cpu: "arm64",
    libc: "musl",
    rustTarget: "aarch64-unknown-linux-musl",
    runner: "ubuntu-22.04-arm",
  },
  "darwin-arm64": {
    packageName: "jscpd-darwin-arm64",
    os: "darwin",
    cpu: "arm64",
    rustTarget: "aarch64-apple-darwin",
    runner: "macos-latest",
  },
  "darwin-x64": {
    packageName: "jscpd-darwin-x64",
    os: "darwin",
    cpu: "x64",
    rustTarget: "x86_64-apple-darwin",
    runner: "macos-13",
  },
  "windows-x64-msvc": {
    packageName: "jscpd-windows-x64-msvc",
    os: "win32",
    cpu: "x64",
    rustTarget: "x86_64-pc-windows-msvc",
    runner: "windows-latest",
  },
  "windows-arm64-msvc": {
    packageName: "jscpd-windows-arm64-msvc",
    os: "win32",
    cpu: "arm64",
    rustTarget: "aarch64-pc-windows-msvc",
    runner: "windows-11-arm",
  },
};

function detectLinuxLibc() {
  if (platform !== "linux") {
    return undefined;
  }

  const report =
    process.report && typeof process.report.getReport === "function"
      ? process.report.getReport()
      : undefined;
  if (report && report.header && report.header.glibcVersionRuntime) {
    return "glibc";
  }
  return "musl";
}

/**
 * The platform keys for this host, the best first. On Linux the other libc's
 * build comes second: the musl one is static and runs on any Linux, so a
 * glibc host that has only it (`npm install jscpd --libc=musl`, e.g. NixOS,
 * whose glibc build can't start) still runs (#1362).
 */
function getPlatformKeys() {
  const libc = detectLinuxLibc();
  return Object.keys(PLATFORM_MAP)
    .filter((key) => PLATFORM_MAP[key].os === platform && PLATFORM_MAP[key].cpu === arch)
    .sort((a, b) => (PLATFORM_MAP[b].libc === libc) - (PLATFORM_MAP[a].libc === libc));
}

function getPlatformKey() {
  return getPlatformKeys()[0];
}

/**
 * Human-readable description of the host, e.g. "linux/arm64 (musl)", for
 * error messages.
 */
function describeHost() {
  const libc = detectLinuxLibc();
  return `${platform}/${arch}${libc ? ` (${libc})` : ""}`;
}

/** Supported platform keys, e.g. ["linux-x64-gnu", ...]. */
function supportedPlatforms() {
  return Object.keys(PLATFORM_MAP);
}

module.exports = {
  PLATFORM_MAP,
  getPlatformKey,
  getPlatformKeys,
  detectLinuxLibc,
  describeHost,
  supportedPlatforms,
};
