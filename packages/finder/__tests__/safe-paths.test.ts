import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {chmodSync, lstatSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync} from 'fs';
import {tmpdir} from 'os';
import {join} from 'path';
import {isPluginName, replaceFileSync} from '../src';

describe('isPluginName', () => {
  it('accepts plain package names', () => {
    for (const name of ['full', 'badge', 'my-team.v2', 'x_1']) {
      expect(isPluginName(name), name).toBe(true);
    }
  });

  it('refuses paths and anything that is not a name', () => {
    for (const name of ['../demo', '../../proc/self/cwd/demo', 'a/b', 'a\\b', '/tmp/x', '.', '..', '', 'x\n', 1, null, {}]) {
      expect(isPluginName(name), String(name)).toBe(false);
    }
  });
});

describe('replaceFileSync', () => {
  let dir: string;
  beforeEach(() => { dir = mkdtempSync(join(tmpdir(), 'jscpd-replace-')); });
  afterEach(() => rmSync(dir, {recursive: true, force: true}));

  it('replaces a file and leaves no temporary one', () => {
    const path = join(dir, 'report.csv');
    writeFileSync(path, 'old');
    replaceFileSync(path, 'new');
    expect(readFileSync(path, 'utf8')).toBe('new');
    expect(readdirSync(dir)).toEqual(['report.csv']);
  });

  it.skipIf(process.platform === 'win32')('does not follow links at the path or at the temporary name', () => {
    const target = join(dir, 'target');
    const path = join(dir, 'report.csv');
    writeFileSync(target, 'mine');
    symlinkSync(target, path);
    symlinkSync(target, join(dir, `.jscpd-${process.pid}-0.tmp`));
    replaceFileSync(path, 'report');
    expect(readFileSync(target, 'utf8')).toBe('mine');
    expect(readFileSync(path, 'utf8')).toBe('report');
    expect(lstatSync(path).isSymbolicLink()).toBe(false);
  });

  it.skipIf(process.platform === 'win32')('keeps the permissions of a private file', () => {
    const path = join(dir, 'report.csv');
    writeFileSync(path, 'old');
    chmodSync(path, 0o600);
    replaceFileSync(path, 'new');
    expect(lstatSync(path).mode & 0o777).toBe(0o600);
    expect(readFileSync(path, 'utf8')).toBe('new');
  });
});
